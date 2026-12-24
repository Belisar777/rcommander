//! Server-to-server transfers between two `FileBackend` implementations
//! (feature 124).
//!
//! The source is never modified until a complete copy exists in the
//! destination backend and its tree structure, entry types, sizes and content
//! have been verified. Destination writes happen in a unique temporary entry
//! inside the destination directory; an existing target is replaced only after
//! the temporary copy passed verification, and is moved aside until the final
//! target is verified as well. A failed transfer cleans up temporary data and
//! leaves both the source and the previous target untouched.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use rcommander_core::Result;
use rcommander_core::backend::{
    FileBackend, FileEntry, FileKind, FileMetadata, validate_entry_name,
};
use rcommander_core::{CoreError, MoveOutcome, RenameAttempt, move_with_copy_fallback};

const STAGING_PREFIX: &str = ".rcommander-transfer-tmp-";
const BACKUP_PREFIX: &str = ".rcommander-transfer-bak-";

static NAME_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Whether a transfer leaves the source in place or removes it after the copy
/// has been verified.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransferMode {
    /// Copy the source and keep it unchanged.
    #[default]
    Copy,
    /// Copy and verify the source, then remove it.
    Move,
}

/// Options for [`transfer_entry`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TransferOptions {
    /// Collision handling for an existing destination entry.
    ///
    /// With `false` an existing target is refused before any write. With
    /// `true` the previous target is kept aside until the new copy verifies,
    /// then replaced and cleaned up.
    pub replace: bool,
    /// Copy-only or copy-verify-remove.
    pub mode: TransferMode,
}

impl TransferOptions {
    /// Copy and keep the source.
    #[must_use]
    pub const fn copy() -> Self {
        Self {
            replace: false,
            mode: TransferMode::Copy,
        }
    }

    /// Copy, verify and only then remove the source.
    #[must_use]
    pub const fn move_entry() -> Self {
        Self {
            replace: false,
            mode: TransferMode::Move,
        }
    }

    /// Overwrite an existing target after the new copy verifies.
    #[must_use]
    pub const fn with_replace(mut self, replace: bool) -> Self {
        self.replace = replace;
        self
    }
}

/// Verifies that both backends may safely resume an interrupted transfer
/// (feature 126).
///
/// Pausing and resuming a live transfer keeps the staging entry in place and
/// continues at the next safe checkpoint, so it does not depend on this
/// capability. Restarting after an interruption (process exit, cancellation
/// or failed write) is only safe when the source and destination backends
/// explicitly advertise [`Capabilities::resume`]. Callers must not restart
/// an interrupted transfer when this returns an error; all built-in backends
/// currently report `resume = false`.
pub fn ensure_resume_supported(
    source_backend: &dyn FileBackend,
    destination_backend: &dyn FileBackend,
) -> Result<()> {
    let source = source_backend.capabilities();
    let destination = destination_backend.capabilities();
    let mut missing = Vec::new();
    if !source.resume {
        missing.push("source");
    }
    if !destination.resume {
        missing.push("destination");
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(CoreError::Unsupported {
            operation: format!(
                "resume interrupted transfer: {} backend does not advertise safe resume",
                missing.join(" and ")
            ),
        })
    }
}

/// Summary of a completed transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TransferReport {
    /// Regular files transferred (including a single-file root).
    pub files: usize,
    /// Directories created (including a directory root).
    pub directories: usize,
    /// Symbolic links transferred.
    pub symlinks: usize,
    /// Total file payload bytes copied.
    pub bytes: u64,
    /// True only when the mode was [`TransferMode::Move`] and the source was
    /// removed after the destination verified.
    pub source_removed: bool,
}

/// Stage of a transfer reported through [`transfer_entry_with_progress`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransferPhase {
    /// Source metadata and the tree are being inspected before any write.
    #[default]
    Scanning,
    /// Data is being written to the temporary staging entry.
    Copying,
    /// The staged copy is being compared with the source.
    Verifying,
    /// The verified copy is replacing or being installed at the target.
    Installing,
    /// The verified copy is installed and the source is being removed.
    RemovingSource,
}

impl TransferPhase {
    /// Short human-readable label used by progress displays.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Scanning => "scanning",
            Self::Copying => "copying",
            Self::Verifying => "verifying",
            Self::Installing => "installing",
            Self::RemovingSource => "removing source",
        }
    }
}

/// Progress snapshot delivered by [`transfer_entry_with_progress`].
///
/// Totals are known after the preflight scan; `transferred_bytes` grows as
/// complete files are written to the staging entry. An error returned by the
/// progress callback cancels the transfer and cleans up temporary data.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TransferProgress {
    /// Current transfer phase.
    pub phase: TransferPhase,
    /// Regular files known to be part of the transfer.
    pub total_files: usize,
    /// Regular files already written to the staging entry.
    pub completed_files: usize,
    /// Total payload bytes of regular files from the preflight scan.
    pub total_bytes: u64,
    /// Payload bytes already written to the staging entry.
    pub transferred_bytes: u64,
}

/// Transfers one entry (file, directory tree or symlink) between two backends.
///
/// `source` is a path in `source_backend`; the result is placed at
/// `destination_parent`/`name` in `destination_backend`. Both backends are
/// only accessed through [`FileBackend`], so local and remote backends can be
/// mixed. Source trees containing entry types the destination cannot create
/// (for example symlinks when `capabilities().symlink` is false) are refused
/// during a preflight pass before any destination write.
///
/// The source is removed only in [`TransferMode::Move`] after the installed
/// target was verified against the source. If removing the source fails, the
/// verified target remains in place and the error is returned.
pub fn transfer_entry(
    source_backend: &dyn FileBackend,
    source: &Path,
    destination_backend: &dyn FileBackend,
    destination_parent: &Path,
    name: &OsStr,
    options: TransferOptions,
) -> Result<TransferReport> {
    transfer_entry_with_progress(
        source_backend,
        source,
        destination_backend,
        destination_parent,
        name,
        options,
        &mut |_| Ok(()),
    )
}

/// Transfers one entry like [`transfer_entry`] while reporting progress.
///
/// `on_progress` is called before any write with [`TransferPhase::Scanning`],
/// after the preflight scan, after every completed regular file and before
/// installing/removing the source. Returning an error from the callback
/// cancels the transfer: staging data is cleaned up and both the source and
/// any previous destination target are preserved. Progress notifications are
/// delivered at file boundaries because [`FileBackend`] currently exposes
/// whole-file `read_file`/`write_file` operations.
pub fn transfer_entry_with_progress(
    source_backend: &dyn FileBackend,
    source: &Path,
    destination_backend: &dyn FileBackend,
    destination_parent: &Path,
    name: &OsStr,
    options: TransferOptions,
    on_progress: &mut dyn FnMut(&TransferProgress) -> Result<()>,
) -> Result<TransferReport> {
    validate_entry_name(name)?;
    if source.file_name().is_none() {
        return Err(CoreError::Refused {
            reason: format!(
                "source path '{}' has no entry name",
                source.to_string_lossy()
            ),
        });
    }

    let mut progress = TransferProgress::default();
    on_progress(&progress)?;

    let source_entry = source_backend.stat(source)?;
    let source_metadata = metadata_or_refuse(&source_entry, source)?;
    let root_is_dir = source_metadata.kind == FileKind::Directory;
    let target = destination_parent.join(name);

    if same_backend(source_backend, destination_backend) {
        if target == source {
            return Err(CoreError::Refused {
                reason: "cannot transfer an entry onto itself".to_owned(),
            });
        }
        if root_is_dir && target.starts_with(source) {
            return Err(CoreError::Refused {
                reason: "cannot transfer a directory into itself or its descendant".to_owned(),
            });
        }
    }

    let destination_supports_symlinks = destination_backend.capabilities().symlink;
    let mut stats = PreflightStats::default();
    preflight(
        source_backend,
        source,
        &source_metadata,
        destination_supports_symlinks,
        &mut stats,
    )?;
    progress.phase = TransferPhase::Copying;
    progress.total_files = stats.files;
    progress.total_bytes = stats.bytes;
    on_progress(&progress)?;

    if let Some(_existing) = optional_stat(destination_backend, &target)? {
        if !options.replace {
            return Err(CoreError::io(
                &target,
                io::Error::from(io::ErrorKind::AlreadyExists),
            ));
        }
    }

    let staging_name = choose_unused_name(destination_backend, destination_parent, STAGING_PREFIX)?;
    let staging_path = destination_parent.join(&staging_name);
    let mut report = TransferReport::default();

    let staging_result =
        (|| -> Result<()> {
            match source_metadata.kind {
                FileKind::Regular => {
                    let content = source_backend.read_file(source)?;
                    destination_backend.write_file(
                        destination_parent,
                        &staging_name,
                        &content,
                        false,
                    )?;
                    report.files = 1;
                    report.bytes = content.len() as u64;
                    progress.completed_files += 1;
                    progress.transferred_bytes += content.len() as u64;
                    on_progress(&progress)?;
                }
                FileKind::Directory => {
                    destination_backend.create_dir(destination_parent, &staging_name)?;
                    report.directories = 1;
                    copy_tree(
                        source_backend,
                        source,
                        destination_backend,
                        &staging_path,
                        &mut report,
                        &mut progress,
                        on_progress,
                    )?;
                }
                FileKind::Symlink => {
                    let link_target = source_metadata.link_target.as_deref().ok_or_else(|| {
                        CoreError::Refused {
                            reason: format!(
                                "symbolic link '{}' has no stored target",
                                source.to_string_lossy()
                            ),
                        }
                    })?;
                    destination_backend.create_symlink(
                        link_target,
                        destination_parent,
                        &staging_name,
                        true,
                    )?;
                    report.symlinks = 1;
                }
                FileKind::Other => {
                    return Err(CoreError::Unsupported {
                        operation: "transfer special file".to_owned(),
                    });
                }
            }
            progress.phase = TransferPhase::Verifying;
            on_progress(&progress)?;
            verify_tree(
                source_backend,
                source,
                destination_backend,
                &staging_path,
                &target,
                source_metadata.kind,
            )?;
            progress.phase = TransferPhase::Installing;
            on_progress(&progress)?;
            Ok(())
        })();

    if let Err(error) = staging_result {
        cleanup_entry(destination_backend, &staging_path, root_is_dir);
        return Err(error);
    }

    let backup = match optional_stat(destination_backend, &target)? {
        None => None,
        Some(_) if !options.replace => {
            cleanup_entry(destination_backend, &staging_path, root_is_dir);
            return Err(CoreError::io(
                &target,
                io::Error::from(io::ErrorKind::AlreadyExists),
            ));
        }
        Some(_) => {
            let backup_name =
                choose_unused_name(destination_backend, destination_parent, BACKUP_PREFIX)?;
            let backup_path = destination_parent.join(&backup_name);
            if let Err(error) = destination_backend.rename(&target, &backup_name, false) {
                cleanup_entry(destination_backend, &staging_path, root_is_dir);
                return Err(error);
            }
            Some((backup_name, backup_path))
        }
    };

    if let Err(error) = destination_backend.rename(&staging_path, name, false) {
        cleanup_entry(destination_backend, &staging_path, root_is_dir);
        if let Some((_, backup_path)) = &backup {
            if let Err(restore_error) = destination_backend.rename(backup_path, name, false) {
                let _ = restore_error;
                return Err(CoreError::Refused {
                    reason: format!(
                        "failed to install transferred entry at '{}': {error}; restoring the previous target failed; it remains at '{}'",
                        target.to_string_lossy(),
                        backup_path.to_string_lossy()
                    ),
                });
            }
        }
        return Err(error);
    }

    if let Err(verify_error) = verify_tree(
        source_backend,
        source,
        destination_backend,
        &target,
        &target,
        source_metadata.kind,
    ) {
        cleanup_entry(destination_backend, &target, root_is_dir);
        if let Some((_backup_name, backup_path)) = &backup {
            if let Err(restore_error) = destination_backend.rename(backup_path, name, false) {
                return Err(CoreError::Refused {
                    reason: format!(
                        "verified transfer failed at '{}': {verify_error}; restoring the previous target failed: {restore_error}; it remains at '{}'",
                        target.to_string_lossy(),
                        backup_path.to_string_lossy()
                    ),
                });
            }
        }
        return Err(verify_error);
    }

    if let Some((_backup_name, backup_path)) = &backup {
        destination_backend.remove_entry(backup_path, true)?;
    }

    if options.mode == TransferMode::Move {
        progress.phase = TransferPhase::RemovingSource;
        on_progress(&progress)?;
        let copy_ready = move_with_copy_fallback(
            || Ok(RenameAttempt::CrossDevice),
            || Ok(()),
            || Ok(()),
            || source_backend.remove_entry(source, root_is_dir),
        )?;
        debug_assert_eq!(copy_ready, MoveOutcome::CopiedAndRemoved);
        report.source_removed = true;
    }

    Ok(report)
}

fn same_backend(left: &dyn FileBackend, right: &dyn FileBackend) -> bool {
    std::ptr::eq(
        left as *const dyn FileBackend as *const (),
        right as *const dyn FileBackend as *const (),
    )
}

fn metadata_or_refuse(entry: &FileEntry, path: &Path) -> Result<FileMetadata> {
    entry.metadata.clone().ok_or_else(|| {
        CoreError::io(
            path,
            io::Error::new(io::ErrorKind::InvalidData, "source metadata is unavailable"),
        )
    })
}

fn optional_stat(backend: &dyn FileBackend, path: &Path) -> Result<Option<FileEntry>> {
    match backend.stat(path) {
        Ok(entry) => Ok(Some(entry)),
        Err(CoreError::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn list_sorted(backend: &dyn FileBackend, directory: &Path) -> Result<Vec<FileEntry>> {
    let mut entries = backend.list(directory)?;
    entries.sort_by(|left, right| left.name.as_bytes().cmp(right.name.as_bytes()));
    Ok(entries)
}

fn entry_metadata(backend: &dyn FileBackend, entry: &FileEntry) -> Result<FileMetadata> {
    match &entry.metadata {
        Some(metadata) => Ok(metadata.clone()),
        None => {
            let path = entry.path.clone();
            metadata_or_refuse(&backend.stat(&path)?, &path)
        }
    }
}

#[derive(Debug, Default)]
struct PreflightStats {
    files: usize,
    bytes: u64,
}

fn preflight(
    source_backend: &dyn FileBackend,
    source: &Path,
    metadata: &FileMetadata,
    destination_supports_symlinks: bool,
    stats: &mut PreflightStats,
) -> Result<()> {
    match metadata.kind {
        FileKind::Regular => {
            stats.files += 1;
            stats.bytes = stats.bytes.saturating_add(metadata.size);
            Ok(())
        }
        FileKind::Symlink => {
            if !destination_supports_symlinks {
                return Err(CoreError::Unsupported {
                    operation: "transfer symbolic link".to_owned(),
                });
            }
            if metadata.link_target.is_none() {
                return Err(CoreError::Refused {
                    reason: format!(
                        "symbolic link '{}' has no stored target",
                        source.to_string_lossy()
                    ),
                });
            }
            Ok(())
        }
        FileKind::Directory => {
            let entries = list_sorted(source_backend, source)?;
            for entry in entries {
                validate_entry_name(&entry.name)?;
                let metadata = entry_metadata(source_backend, &entry)?;
                preflight(
                    source_backend,
                    &entry.path,
                    &metadata,
                    destination_supports_symlinks,
                    stats,
                )?;
            }
            Ok(())
        }
        FileKind::Other => Err(CoreError::Unsupported {
            operation: "transfer special file".to_owned(),
        }),
    }
}

#[allow(clippy::too_many_arguments)]
fn copy_tree(
    source_backend: &dyn FileBackend,
    source_directory: &Path,
    destination_backend: &dyn FileBackend,
    destination_directory: &Path,
    report: &mut TransferReport,
    progress: &mut TransferProgress,
    on_progress: &mut dyn FnMut(&TransferProgress) -> Result<()>,
) -> Result<()> {
    let entries = list_sorted(source_backend, source_directory)?;
    for entry in entries {
        validate_entry_name(&entry.name)?;
        let metadata = entry_metadata(source_backend, &entry)?;
        let source_path = source_directory.join(&entry.name);
        match metadata.kind {
            FileKind::Regular => {
                let content = source_backend.read_file(&source_path)?;
                destination_backend.write_file(
                    destination_directory,
                    &entry.name,
                    &content,
                    false,
                )?;
                report.files += 1;
                report.bytes += content.len() as u64;
                progress.completed_files += 1;
                progress.transferred_bytes += content.len() as u64;
                on_progress(progress)?;
            }
            FileKind::Directory => {
                destination_backend.create_dir(destination_directory, &entry.name)?;
                report.directories += 1;
                let destination_child = destination_directory.join(&entry.name);
                copy_tree(
                    source_backend,
                    &source_path,
                    destination_backend,
                    &destination_child,
                    report,
                    progress,
                    on_progress,
                )?;
            }
            FileKind::Symlink => {
                let link_target =
                    metadata
                        .link_target
                        .as_deref()
                        .ok_or_else(|| CoreError::Refused {
                            reason: format!(
                                "symbolic link '{}' has no stored target",
                                source_path.to_string_lossy()
                            ),
                        })?;
                destination_backend.create_symlink(
                    link_target,
                    destination_directory,
                    &entry.name,
                    true,
                )?;
                report.symlinks += 1;
            }
            FileKind::Other => {
                return Err(CoreError::Unsupported {
                    operation: "transfer special file".to_owned(),
                });
            }
        }
    }
    Ok(())
}

fn verify_tree(
    source_backend: &dyn FileBackend,
    source: &Path,
    destination_backend: &dyn FileBackend,
    destination: &Path,
    reported: &Path,
    expected_kind: FileKind,
) -> Result<()> {
    let source_entry = source_backend.stat(source)?;
    let destination_entry = destination_backend.stat(destination)?;
    let source_metadata = metadata_or_refuse(&source_entry, source)?;
    let destination_metadata = metadata_or_refuse(&destination_entry, destination)?;
    if destination_metadata.kind != expected_kind || source_metadata.kind != expected_kind {
        return Err(mismatch(
            reported,
            format!(
                "expected entry type {expected_kind:?}, destination has {:?}",
                destination_metadata.kind
            ),
        ));
    }

    match expected_kind {
        FileKind::Regular => {
            if source_metadata.size != destination_metadata.size {
                return Err(mismatch(
                    reported,
                    format!(
                        "size differs (source {}, destination {})",
                        source_metadata.size, destination_metadata.size
                    ),
                ));
            }
            let source_content = source_backend.read_file(source)?;
            let destination_content = destination_backend.read_file(destination)?;
            if source_content != destination_content {
                return Err(mismatch(reported, "file content differs from the source"));
            }
            Ok(())
        }
        FileKind::Symlink => {
            if source_metadata.link_target != destination_metadata.link_target {
                return Err(mismatch(
                    reported,
                    "symbolic link target differs from the source",
                ));
            }
            Ok(())
        }
        FileKind::Directory => {
            let source_entries = list_sorted(source_backend, source)?;
            let destination_entries = list_sorted(destination_backend, destination)?;
            if source_entries.len() != destination_entries.len() {
                return Err(mismatch(
                    reported,
                    format!(
                        "directory has {} entries, source has {}",
                        destination_entries.len(),
                        source_entries.len()
                    ),
                ));
            }
            for (source_entry, destination_entry) in
                source_entries.iter().zip(destination_entries.iter())
            {
                validate_entry_name(&source_entry.name)?;
                if source_entry.name != destination_entry.name {
                    return Err(mismatch(
                        destination,
                        format!(
                            "entry name differs (source {:?}, destination {:?})",
                            source_entry.name, destination_entry.name
                        ),
                    ));
                }
                let source_child = source.join(&source_entry.name);
                let destination_child = destination.join(&destination_entry.name);
                let source_metadata = entry_metadata(source_backend, source_entry)?;
                verify_tree(
                    source_backend,
                    &source_child,
                    destination_backend,
                    &destination_child,
                    &reported.join(&source_entry.name),
                    source_metadata.kind,
                )?;
            }
            Ok(())
        }
        FileKind::Other => Err(CoreError::Unsupported {
            operation: "verify special file".to_owned(),
        }),
    }
}

fn mismatch(path: &Path, detail: impl Into<String>) -> CoreError {
    CoreError::io(
        path,
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("transfer verification failed: {}", detail.into()),
        ),
    )
}

fn choose_unused_name(backend: &dyn FileBackend, parent: &Path, prefix: &str) -> Result<OsString> {
    let pid = std::process::id();
    for _ in 0..1024 {
        let counter = NAME_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = format!("{prefix}{pid}-{counter}");
        let path = parent.join(&candidate);
        if optional_stat(backend, &path)?.is_none() {
            return Ok(OsString::from(candidate));
        }
    }
    Err(CoreError::Refused {
        reason: format!(
            "cannot allocate a unique temporary name in '{}'",
            parent.to_string_lossy()
        ),
    })
}

fn cleanup_entry(backend: &dyn FileBackend, path: &Path, recursive: bool) {
    if let Err(error) = backend.remove_entry(path, recursive) {
        tracing::warn!(
            path = %path.display(),
            %error,
            "failed to clean up transfer staging data"
        );
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::ffi::OsString;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    use rcommander_core::backend::Capabilities;

    use super::*;

    #[derive(Debug, Clone)]
    enum Node {
        File(Vec<u8>),
        Dir,
        Symlink(PathBuf),
    }

    #[derive(Debug, Default)]
    struct FakeState {
        entries: BTreeMap<String, Node>,
        fail_write_containing: Option<String>,
        fail_rename_to: Option<String>,
        corrupt_writes: bool,
        deny_remove: bool,
    }

    #[derive(Debug, Clone)]
    struct FakeBackend {
        state: Arc<Mutex<FakeState>>,
        symlink: bool,
        resume: bool,
        streaming: bool,
    }

    impl FakeBackend {
        fn new(symlink: bool) -> Self {
            let mut entries = BTreeMap::new();
            entries.insert("/".to_owned(), Node::Dir);
            Self {
                state: Arc::new(Mutex::new(FakeState {
                    entries,
                    ..FakeState::default()
                })),
                symlink,
                resume: false,
                streaming: true,
            }
        }

        fn with_resume(mut self, resume: bool) -> Self {
            self.resume = resume;
            self
        }

        fn with_streaming(mut self, streaming: bool) -> Self {
            self.streaming = streaming;
            self
        }

        fn add_dir(&self, path: &str) {
            let parent = parent_path(path);
            {
                let mut state = self.state.lock().expect("state");
                let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
                let mut current = String::new();
                for part in parts {
                    current.push('/');
                    current.push_str(part);
                    state.entries.entry(current.clone()).or_insert(Node::Dir);
                }
            }
            let _ = parent;
        }

        fn add_file(&self, path: &str, content: &[u8]) {
            let parent = parent_path(path);
            self.add_dir(&parent);
            self.state
                .lock()
                .expect("state")
                .entries
                .insert(path.to_owned(), Node::File(content.to_vec()));
        }

        fn add_symlink(&self, path: &str, target: &str) {
            let parent = parent_path(path);
            self.add_dir(&parent);
            self.state
                .lock()
                .expect("state")
                .entries
                .insert(path.to_owned(), Node::Symlink(PathBuf::from(target)));
        }

        fn file(&self, path: &str) -> Option<Vec<u8>> {
            match self.state.lock().expect("state").entries.get(path) {
                Some(Node::File(content)) => Some(content.clone()),
                _ => None,
            }
        }

        fn exists(&self, path: &str) -> bool {
            self.state.lock().expect("state").entries.contains_key(path)
        }

        fn names(&self, directory: &str) -> Vec<String> {
            let state = self.state.lock().expect("state");
            let prefix = if directory == "/" {
                "/".to_owned()
            } else {
                format!("{directory}/")
            };
            let mut names: Vec<String> = state
                .entries
                .keys()
                .filter_map(|path| path.strip_prefix(&prefix))
                .filter(|rest| !rest.is_empty() && !rest.contains('/'))
                .map(str::to_owned)
                .collect();
            names.sort();
            names
        }

        fn set_fail_write_containing(&self, pattern: Option<&str>) {
            self.state.lock().expect("state").fail_write_containing = pattern.map(str::to_owned);
        }

        fn set_fail_rename_to(&self, pattern: Option<&str>) {
            self.state.lock().expect("state").fail_rename_to = pattern.map(str::to_owned);
        }

        fn set_corrupt_writes(&self, corrupt: bool) {
            self.state.lock().expect("state").corrupt_writes = corrupt;
        }

        fn set_deny_remove(&self, deny: bool) {
            self.state.lock().expect("state").deny_remove = deny;
        }

        fn metadata_for(node: &Node) -> FileMetadata {
            match node {
                Node::File(content) => FileMetadata {
                    kind: FileKind::Regular,
                    size: content.len() as u64,
                    modified: None,
                    permissions: 0o644,
                    uid: 0,
                    gid: 0,
                    link_target: None,
                    target_is_directory: false,
                },
                Node::Dir => FileMetadata {
                    kind: FileKind::Directory,
                    size: 0,
                    modified: None,
                    permissions: 0o755,
                    uid: 0,
                    gid: 0,
                    link_target: None,
                    target_is_directory: true,
                },
                Node::Symlink(target) => FileMetadata {
                    kind: FileKind::Symlink,
                    size: target.as_os_str().as_bytes().len() as u64,
                    modified: None,
                    permissions: 0o777,
                    uid: 0,
                    gid: 0,
                    link_target: Some(target.clone()),
                    target_is_directory: false,
                },
            }
        }

        fn key(path: &Path) -> Result<String> {
            path.to_str()
                .map(str::to_owned)
                .ok_or_else(|| CoreError::Refused {
                    reason: "fake backend paths must be UTF-8".to_owned(),
                })
        }
    }

    fn parent_path(path: &str) -> String {
        match path.rfind('/') {
            Some(0) | None => "/".to_owned(),
            Some(index) => path[..index].to_owned(),
        }
    }

    impl FileBackend for FakeBackend {
        fn capabilities(&self) -> Capabilities {
            Capabilities {
                symlink: self.symlink,
                resume: self.resume,
                streaming: self.streaming,
                ..Capabilities::default()
            }
        }

        fn list(&self, directory: &Path) -> Result<Vec<FileEntry>> {
            let directory = Self::key(directory)?;
            let state = self.state.lock().expect("state");
            if !matches!(state.entries.get(&directory), Some(Node::Dir)) {
                return Err(CoreError::io(
                    directory,
                    io::Error::from(io::ErrorKind::NotFound),
                ));
            }
            let prefix = if directory == "/" {
                "/".to_owned()
            } else {
                format!("{directory}/")
            };
            let mut result = Vec::new();
            for (path, node) in &state.entries {
                let Some(rest) = path.strip_prefix(&prefix) else {
                    continue;
                };
                if rest.is_empty() || rest.contains('/') {
                    continue;
                }
                result.push(FileEntry::new(
                    OsString::from(rest),
                    PathBuf::from(path),
                    Some(Self::metadata_for(node)),
                ));
            }
            Ok(result)
        }

        fn stat(&self, path: &Path) -> Result<FileEntry> {
            let key = Self::key(path)?;
            let state = self.state.lock().expect("state");
            let node = state
                .entries
                .get(&key)
                .ok_or_else(|| CoreError::io(&key, io::Error::from(io::ErrorKind::NotFound)))?;
            let name = key
                .rsplit('/')
                .next()
                .filter(|name| !name.is_empty())
                .unwrap_or("/");
            Ok(FileEntry::new(
                OsString::from(name),
                PathBuf::from(&key),
                Some(Self::metadata_for(node)),
            ))
        }

        fn create_dir(&self, parent: &Path, name: &OsStr) -> Result<PathBuf> {
            validate_entry_name(name)?;
            let parent = Self::key(parent)?;
            let name = name.to_str().ok_or_else(|| CoreError::Refused {
                reason: "fake backend names must be UTF-8".to_owned(),
            })?;
            let target = if parent == "/" {
                format!("/{name}")
            } else {
                format!("{parent}/{name}")
            };
            let mut state = self.state.lock().expect("state");
            if !matches!(state.entries.get(&parent), Some(Node::Dir)) {
                return Err(CoreError::io(
                    &parent,
                    io::Error::from(io::ErrorKind::NotFound),
                ));
            }
            if state.entries.contains_key(&target) {
                return Err(CoreError::io(
                    &target,
                    io::Error::from(io::ErrorKind::AlreadyExists),
                ));
            }
            state.entries.insert(target.clone(), Node::Dir);
            Ok(PathBuf::from(target))
        }

        fn create_file(&self, parent: &Path, name: &OsStr) -> Result<PathBuf> {
            let path = self.create_dir(parent, name)?;
            let mut state = self.state.lock().expect("state");
            state
                .entries
                .insert(path.to_string_lossy().into_owned(), Node::File(Vec::new()));
            Ok(path)
        }

        fn read_file(&self, path: &Path) -> Result<Vec<u8>> {
            let key = Self::key(path)?;
            let state = self.state.lock().expect("state");
            match state.entries.get(&key) {
                Some(Node::File(content)) => Ok(content.clone()),
                _ => Err(CoreError::io(key, io::Error::from(io::ErrorKind::NotFound))),
            }
        }

        fn write_file(
            &self,
            parent: &Path,
            name: &OsStr,
            content: &[u8],
            replace: bool,
        ) -> Result<PathBuf> {
            validate_entry_name(name)?;
            let parent = Self::key(parent)?;
            let name = name.to_str().ok_or_else(|| CoreError::Refused {
                reason: "fake backend names must be UTF-8".to_owned(),
            })?;
            let target = if parent == "/" {
                format!("/{name}")
            } else {
                format!("{parent}/{name}")
            };
            let mut state = self.state.lock().expect("state");
            if let Some(pattern) = &state.fail_write_containing {
                if target.contains(pattern) {
                    return Err(CoreError::io(
                        &target,
                        io::Error::other("simulated write failure"),
                    ));
                }
            }
            if !matches!(state.entries.get(&parent), Some(Node::Dir)) {
                return Err(CoreError::io(
                    &parent,
                    io::Error::from(io::ErrorKind::NotFound),
                ));
            }
            if state.entries.contains_key(&target) {
                if !replace {
                    return Err(CoreError::io(
                        &target,
                        io::Error::from(io::ErrorKind::AlreadyExists),
                    ));
                }
                state.entries.remove(&target);
            }
            let stored = if state.corrupt_writes {
                content[..content.len().saturating_sub(1)].to_vec()
            } else {
                content.to_vec()
            };
            state.entries.insert(target.clone(), Node::File(stored));
            Ok(PathBuf::from(target))
        }

        fn rename(&self, source: &Path, new_name: &OsStr, replace: bool) -> Result<PathBuf> {
            validate_entry_name(new_name)?;
            let source_key = Self::key(source)?;
            let new_name = new_name.to_str().ok_or_else(|| CoreError::Refused {
                reason: "fake backend names must be UTF-8".to_owned(),
            })?;
            let parent = parent_path(&source_key);
            let target = if parent == "/" {
                format!("/{new_name}")
            } else {
                format!("{parent}/{new_name}")
            };
            let mut state = self.state.lock().expect("state");
            let Some(node) = state.entries.get(&source_key).cloned() else {
                return Err(CoreError::io(
                    source_key,
                    io::Error::from(io::ErrorKind::NotFound),
                ));
            };
            if state.fail_rename_to.as_deref() == Some(target.as_str()) {
                state.fail_rename_to = None;
                return Err(CoreError::io(
                    &target,
                    io::Error::other("simulated rename failure"),
                ));
            }
            if state.entries.contains_key(&target) {
                if !replace {
                    return Err(CoreError::io(
                        &target,
                        io::Error::from(io::ErrorKind::AlreadyExists),
                    ));
                }
                remove_key(&mut state.entries, &target);
            }
            if matches!(node, Node::Dir) {
                let prefix = format!("{source_key}/");
                let moved: Vec<(String, Node)> = state
                    .entries
                    .iter()
                    .filter(|(path, _)| path.starts_with(&prefix))
                    .map(|(path, node)| (path.clone(), node.clone()))
                    .collect();
                for (path, node) in moved {
                    state.entries.remove(&path);
                    let suffix = path.strip_prefix(&source_key).expect("prefix");
                    state.entries.insert(format!("{target}{suffix}"), node);
                }
            }
            state.entries.remove(&source_key);
            state.entries.insert(target.clone(), node);
            Ok(PathBuf::from(target))
        }

        fn copy(
            &self,
            source: &Path,
            parent: &Path,
            name: &OsStr,
            replace: bool,
        ) -> Result<PathBuf> {
            let content = self.read_file(source)?;
            self.write_file(parent, name, &content, replace)
        }

        fn move_entry(
            &self,
            source: &Path,
            parent: &Path,
            name: &OsStr,
            replace: bool,
        ) -> Result<PathBuf> {
            let target = parent.join(name);
            let source_key = Self::key(source)?;
            let target_key = Self::key(&target)?;
            if parent_path(&source_key) != parent_path(&target_key) {
                self.copy(source, parent, name, replace)?;
                self.remove_entry(source, true)?;
                return Ok(target);
            }
            self.rename(source, name, replace)
        }

        fn remove_entry(&self, path: &Path, recursive: bool) -> Result<()> {
            let key = Self::key(path)?;
            let mut state = self.state.lock().expect("state");
            if state.deny_remove {
                return Err(CoreError::io(
                    &key,
                    io::Error::from(io::ErrorKind::PermissionDenied),
                ));
            }
            let Some(node) = state.entries.get(&key) else {
                return Err(CoreError::io(
                    &key,
                    io::Error::from(io::ErrorKind::NotFound),
                ));
            };
            if matches!(node, Node::Dir) && !recursive {
                let has_children = state
                    .entries
                    .keys()
                    .any(|candidate| candidate.starts_with(&format!("{key}/")));
                if has_children {
                    return Err(CoreError::Refused {
                        reason: "directory removal requires recursive".to_owned(),
                    });
                }
            }
            remove_key(&mut state.entries, &key);
            Ok(())
        }

        fn create_symlink(
            &self,
            target: &Path,
            parent: &Path,
            name: &OsStr,
            allow_dangling: bool,
        ) -> Result<PathBuf> {
            if !self.symlink {
                return Err(CoreError::Unsupported {
                    operation: "symbolic link".to_owned(),
                });
            }
            validate_entry_name(name)?;
            let parent = Self::key(parent)?;
            let name = name.to_str().ok_or_else(|| CoreError::Refused {
                reason: "fake backend names must be UTF-8".to_owned(),
            })?;
            let link = if parent == "/" {
                format!("/{name}")
            } else {
                format!("{parent}/{name}")
            };
            let mut state = self.state.lock().expect("state");
            if state.entries.contains_key(&link) {
                return Err(CoreError::io(
                    &link,
                    io::Error::from(io::ErrorKind::AlreadyExists),
                ));
            }
            if !allow_dangling
                && !state
                    .entries
                    .contains_key(&target.to_string_lossy().into_owned())
            {
                return Err(CoreError::dangling_symlink(target));
            }
            state
                .entries
                .insert(link.clone(), Node::Symlink(target.to_path_buf()));
            Ok(PathBuf::from(link))
        }

        fn create_hardlink(&self, _: &Path, _: &Path, _: &OsStr) -> Result<PathBuf> {
            Err(CoreError::Unsupported {
                operation: "hard link".to_owned(),
            })
        }

        fn chmod(&self, _: &Path, _: u32) -> Result<()> {
            Err(CoreError::Unsupported {
                operation: "chmod".to_owned(),
            })
        }

        fn chown(&self, _: &Path, _: u32, _: u32) -> Result<()> {
            Err(CoreError::Unsupported {
                operation: "chown".to_owned(),
            })
        }
    }

    fn remove_key(entries: &mut BTreeMap<String, Node>, key: &str) {
        let prefix = format!("{key}/");
        let descendants: Vec<String> = entries
            .keys()
            .filter(|path| path.starts_with(&prefix))
            .cloned()
            .collect();
        for path in descendants {
            entries.remove(&path);
        }
        entries.remove(key);
    }

    fn has_internal_entries(backend: &FakeBackend) -> bool {
        backend
            .state
            .lock()
            .expect("state")
            .entries
            .keys()
            .any(|path| path.contains(".rcommander-transfer-"))
    }

    #[test]
    fn copies_single_file_and_keeps_the_source() {
        let source = FakeBackend::new(false);
        let destination = FakeBackend::new(false).with_streaming(false);
        source.add_file("/src/note.txt", b"hello transfer");
        destination.add_dir("/dst");

        let report = transfer_entry(
            &source,
            Path::new("/src/note.txt"),
            &destination,
            Path::new("/dst"),
            OsStr::new("copy.txt"),
            TransferOptions::copy(),
        )
        .expect("file copy");

        assert_eq!(
            report,
            TransferReport {
                files: 1,
                directories: 0,
                symlinks: 0,
                bytes: 14,
                source_removed: false,
            }
        );
        assert_eq!(
            destination.file("/dst/copy.txt").as_deref(),
            Some(&b"hello transfer"[..])
        );
        assert_eq!(
            source.file("/src/note.txt").as_deref(),
            Some(&b"hello transfer"[..])
        );
        assert!(!has_internal_entries(&destination));
    }

    #[test]
    fn moves_a_tree_including_symlinks_and_removes_source_only_after_verification() {
        let source = FakeBackend::new(true);
        let destination = FakeBackend::new(true);
        source.add_file("/src/tree/a.txt", b"alpha");
        source.add_file("/src/tree/sub/b.txt", b"beta");
        source.add_symlink("/src/tree/link", "a.txt");
        destination.add_dir("/dst");

        let report = transfer_entry(
            &source,
            Path::new("/src/tree"),
            &destination,
            Path::new("/dst"),
            OsStr::new("moved"),
            TransferOptions::move_entry(),
        )
        .expect("tree move");

        assert_eq!(
            report,
            TransferReport {
                files: 2,
                directories: 2,
                symlinks: 1,
                bytes: 9,
                source_removed: true,
            }
        );
        assert!(!source.exists("/src/tree"));
        assert_eq!(
            destination.file("/dst/moved/a.txt").as_deref(),
            Some(&b"alpha"[..])
        );
        assert_eq!(
            destination.file("/dst/moved/sub/b.txt").as_deref(),
            Some(&b"beta"[..])
        );
        assert!(destination.exists("/dst/moved/link"));
        assert!(!has_internal_entries(&destination));
    }

    #[test]
    fn collision_without_replace_is_refused_without_touching_the_target() {
        let source = FakeBackend::new(false);
        let destination = FakeBackend::new(false);
        source.add_file("/src/new.txt", b"new-data");
        destination.add_file("/dst/target.txt", b"old-data");

        let error = transfer_entry(
            &source,
            Path::new("/src/new.txt"),
            &destination,
            Path::new("/dst"),
            OsStr::new("target.txt"),
            TransferOptions::move_entry(),
        )
        .expect_err("collision must be refused");

        match error {
            CoreError::Io { source, .. } => {
                assert_eq!(source.kind(), io::ErrorKind::AlreadyExists);
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert_eq!(
            destination.file("/dst/target.txt").as_deref(),
            Some(&b"old-data"[..])
        );
        assert_eq!(
            source.file("/src/new.txt").as_deref(),
            Some(&b"new-data"[..])
        );
        assert!(!has_internal_entries(&destination));
    }

    #[test]
    fn failure_in_the_middle_cleans_staging_and_keeps_old_target_and_source() {
        let source = FakeBackend::new(false);
        let destination = FakeBackend::new(false);
        source.add_file("/src/tree/a.txt", b"first");
        source.add_file("/src/tree/boom.txt", b"second");
        destination.add_file("/dst/target", b"previous");
        destination.set_fail_write_containing(Some("boom.txt"));

        let error = transfer_entry(
            &source,
            Path::new("/src/tree"),
            &destination,
            Path::new("/dst"),
            OsStr::new("target"),
            TransferOptions::move_entry().with_replace(true),
        )
        .expect_err("write failure must abort the transfer");

        assert!(
            error.to_string().contains("simulated write failure"),
            "{error}"
        );
        assert_eq!(
            destination.file("/dst/target").as_deref(),
            Some(&b"previous"[..])
        );
        assert!(source.exists("/src/tree/a.txt"));
        assert!(source.exists("/src/tree/boom.txt"));
        assert_eq!(destination.names("/dst"), vec!["target".to_owned()]);
        assert!(!has_internal_entries(&destination));
    }

    #[test]
    fn content_verification_failure_blocks_install_and_source_removal() {
        let source = FakeBackend::new(false);
        let destination = FakeBackend::new(false);
        source.add_file("/src/data.bin", b"exact-bytes");
        destination.add_file("/dst/target.bin", b"previous");
        destination.set_corrupt_writes(true);

        let error = transfer_entry(
            &source,
            Path::new("/src/data.bin"),
            &destination,
            Path::new("/dst"),
            OsStr::new("target.bin"),
            TransferOptions::move_entry().with_replace(true),
        )
        .expect_err("corrupted copy must fail verification");

        let rendered = error.to_string();
        assert!(rendered.contains("verification"), "{rendered}");
        assert!(
            rendered.contains("/dst/target.bin") && rendered.contains("size differs"),
            "{rendered}"
        );
        assert_eq!(
            destination.file("/dst/target.bin").as_deref(),
            Some(&b"previous"[..])
        );
        assert_eq!(
            source.file("/src/data.bin").as_deref(),
            Some(&b"exact-bytes"[..])
        );
        assert!(!has_internal_entries(&destination));
    }

    #[test]
    fn replace_installs_the_verified_copy_and_cleans_the_backup() {
        let source = FakeBackend::new(false);
        let destination = FakeBackend::new(false);
        source.add_file("/src/new.txt", b"new-content");
        destination.add_file("/dst/target.txt", b"old-content");

        let report = transfer_entry(
            &source,
            Path::new("/src/new.txt"),
            &destination,
            Path::new("/dst"),
            OsStr::new("target.txt"),
            TransferOptions::copy().with_replace(true),
        )
        .expect("confirmed replace");

        assert_eq!(report.files, 1);
        assert_eq!(
            destination.file("/dst/target.txt").as_deref(),
            Some(&b"new-content"[..])
        );
        assert_eq!(destination.names("/dst"), vec!["target.txt".to_owned()]);
        assert_eq!(
            source.file("/src/new.txt").as_deref(),
            Some(&b"new-content"[..])
        );
        assert!(!has_internal_entries(&destination));
    }

    #[test]
    fn destination_without_symlink_support_refuses_the_tree_before_writing() {
        let source = FakeBackend::new(true);
        let destination = FakeBackend::new(false);
        source.add_file("/src/tree/file.txt", b"data");
        source.add_symlink("/src/tree/link", "file.txt");
        destination.add_dir("/dst");

        let error = transfer_entry(
            &source,
            Path::new("/src/tree"),
            &destination,
            Path::new("/dst"),
            OsStr::new("copy"),
            TransferOptions::move_entry(),
        )
        .expect_err("unsupported symlink must be refused");

        assert!(
            matches!(
                error,
                CoreError::Unsupported { ref operation } if operation.contains("symbolic link")
            ),
            "{error:?}"
        );
        assert_eq!(destination.names("/dst"), Vec::<String>::new());
        assert!(source.exists("/src/tree/file.txt"));
        assert!(source.exists("/src/tree/link"));
    }

    #[test]
    fn source_removal_failure_keeps_the_verified_copy_and_reports_the_error() {
        let source = FakeBackend::new(false);
        let destination = FakeBackend::new(false);
        source.add_file("/src/file.txt", b"payload");
        destination.add_dir("/dst");
        source.set_deny_remove(true);

        let error = transfer_entry(
            &source,
            Path::new("/src/file.txt"),
            &destination,
            Path::new("/dst"),
            OsStr::new("file.txt"),
            TransferOptions::move_entry(),
        )
        .expect_err("removing the source must fail");

        match error {
            CoreError::Io { source, .. } => {
                assert_eq!(source.kind(), io::ErrorKind::PermissionDenied);
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert_eq!(
            destination.file("/dst/file.txt").as_deref(),
            Some(&b"payload"[..])
        );
        assert_eq!(
            source.file("/src/file.txt").as_deref(),
            Some(&b"payload"[..])
        );
        assert!(!has_internal_entries(&destination));
    }

    #[test]
    fn install_rename_failure_restores_the_previous_target_and_cleans_staging() {
        let source = FakeBackend::new(false);
        let destination = FakeBackend::new(false);
        source.add_file("/src/new.txt", b"new-content");
        destination.add_file("/dst/target.txt", b"old-content");
        destination.set_fail_rename_to(Some("/dst/target.txt"));

        let error = transfer_entry(
            &source,
            Path::new("/src/new.txt"),
            &destination,
            Path::new("/dst"),
            OsStr::new("target.txt"),
            TransferOptions::move_entry().with_replace(true),
        )
        .expect_err("install rename failure must abort the transfer");

        assert!(
            error.to_string().contains("simulated rename failure"),
            "{error}"
        );
        assert_eq!(
            destination.file("/dst/target.txt").as_deref(),
            Some(&b"old-content"[..])
        );
        assert_eq!(
            source.file("/src/new.txt").as_deref(),
            Some(&b"new-content"[..])
        );
        assert_eq!(destination.names("/dst"), vec!["target.txt".to_owned()]);
        assert!(!has_internal_entries(&destination));
    }

    #[test]
    fn transferring_an_entry_onto_itself_in_one_backend_is_refused() {
        let backend = FakeBackend::new(false);
        backend.add_file("/work/file.txt", b"content");

        let error = transfer_entry(
            &backend,
            Path::new("/work/file.txt"),
            &backend,
            Path::new("/work"),
            OsStr::new("file.txt"),
            TransferOptions::move_entry(),
        )
        .expect_err("self transfer must fail");

        assert!(matches!(error, CoreError::Refused { .. }), "{error:?}");
        assert_eq!(
            backend.file("/work/file.txt").as_deref(),
            Some(&b"content"[..])
        );
    }

    #[test]
    fn progress_reports_totals_phases_and_transferred_bytes() {
        let source = FakeBackend::new(true);
        let destination = FakeBackend::new(true);
        source.add_file("/src/tree/a.txt", b"12345");
        source.add_file("/src/tree/sub/b.txt", b"1234567");
        source.add_symlink("/src/tree/link", "a.txt");
        destination.add_dir("/dst");
        let mut snapshots = Vec::new();

        let report = transfer_entry_with_progress(
            &source,
            Path::new("/src/tree"),
            &destination,
            Path::new("/dst"),
            OsStr::new("moved"),
            TransferOptions::move_entry(),
            &mut |snapshot| {
                snapshots.push(snapshot.clone());
                Ok(())
            },
        )
        .expect("tree move with progress");

        assert_eq!(report.files, 2);
        assert_eq!(report.bytes, 12);
        assert!(report.source_removed);
        assert_eq!(snapshots[0].phase, TransferPhase::Scanning);
        assert_eq!(snapshots[0].total_bytes, 0);
        assert_eq!(snapshots[0].completed_files, 0);
        let copying: Vec<&TransferProgress> = snapshots
            .iter()
            .filter(|snapshot| snapshot.phase == TransferPhase::Copying)
            .collect();
        assert!(copying.len() >= 3, "snapshots: {snapshots:?}");
        assert_eq!(copying[0].total_files, 2);
        assert_eq!(copying[0].total_bytes, 12);
        assert_eq!(copying[0].transferred_bytes, 0);
        assert_eq!(copying[1].completed_files, 1);
        assert_eq!(copying[1].transferred_bytes, 5);
        assert_eq!(copying[2].completed_files, 2);
        assert_eq!(copying[2].transferred_bytes, 12);
        let phases: Vec<TransferPhase> = snapshots.iter().map(|s| s.phase).collect();
        assert!(phases.contains(&TransferPhase::Verifying), "{phases:?}");
        assert!(phases.contains(&TransferPhase::Installing), "{phases:?}");
        assert!(
            phases.contains(&TransferPhase::RemovingSource),
            "{phases:?}"
        );
        assert!(snapshots.windows(2).all(|pair| {
            pair[0].transferred_bytes <= pair[1].transferred_bytes
                && pair[0].completed_files <= pair[1].completed_files
        }));
        assert!(!has_internal_entries(&destination));
    }

    #[test]
    fn cancellation_during_copy_cleans_up_and_preserves_source_and_target() {
        let source = FakeBackend::new(false);
        let destination = FakeBackend::new(false);
        source.add_file("/src/tree/a.txt", b"first");
        source.add_file("/src/tree/b.txt", b"second");
        destination.add_file("/dst/target", b"previous");

        let error = transfer_entry_with_progress(
            &source,
            Path::new("/src/tree"),
            &destination,
            Path::new("/dst"),
            OsStr::new("target"),
            TransferOptions::move_entry().with_replace(true),
            &mut |snapshot| {
                if snapshot.phase == TransferPhase::Copying && snapshot.completed_files == 1 {
                    return Err(CoreError::Refused {
                        reason: "transfer cancelled by test".to_owned(),
                    });
                }
                Ok(())
            },
        )
        .expect_err("cancellation must abort the transfer");

        assert!(error.to_string().contains("cancelled"), "{error}");
        assert_eq!(
            destination.file("/dst/target").as_deref(),
            Some(&b"previous"[..])
        );
        assert_eq!(destination.names("/dst"), vec!["target".to_owned()]);
        assert_eq!(
            source.file("/src/tree/a.txt").as_deref(),
            Some(&b"first"[..])
        );
        assert_eq!(
            source.file("/src/tree/b.txt").as_deref(),
            Some(&b"second"[..])
        );
        assert!(!has_internal_entries(&destination));
    }

    #[test]
    fn cancellation_before_install_cleans_staging_and_keeps_the_old_target() {
        let source = FakeBackend::new(false);
        let destination = FakeBackend::new(false);
        source.add_file("/src/data.txt", b"new-data");
        destination.add_file("/dst/target.txt", b"old-data");

        let error = transfer_entry_with_progress(
            &source,
            Path::new("/src/data.txt"),
            &destination,
            Path::new("/dst"),
            OsStr::new("target.txt"),
            TransferOptions::move_entry().with_replace(true),
            &mut |snapshot| {
                if snapshot.phase == TransferPhase::Installing {
                    return Err(CoreError::Refused {
                        reason: "transfer cancelled by test".to_owned(),
                    });
                }
                Ok(())
            },
        )
        .expect_err("cancellation before install must abort");

        assert!(error.to_string().contains("cancelled"), "{error}");
        assert_eq!(
            destination.file("/dst/target.txt").as_deref(),
            Some(&b"old-data"[..])
        );
        assert_eq!(destination.names("/dst"), vec!["target.txt".to_owned()]);
        assert_eq!(
            source.file("/src/data.txt").as_deref(),
            Some(&b"new-data"[..])
        );
        assert!(!has_internal_entries(&destination));
    }

    #[test]
    fn interrupted_resume_is_refused_without_mutating_target_or_source() {
        let source = FakeBackend::new(false);
        let destination = FakeBackend::new(false);
        source.add_file("/src/data.txt", b"new source");
        destination.add_file("/dst/data.txt", b"old target");

        let error = ensure_resume_supported(&source, &destination)
            .expect_err("built-in capabilities do not support resume");
        assert!(
            matches!(error, CoreError::Unsupported { ref operation } if operation.contains("resume")),
            "error: {error:?}"
        );
        let message = error.to_string();
        assert!(message.contains("source"), "message: {message}");
        assert!(message.contains("destination"), "message: {message}");
        assert!(message.contains("resume"), "message: {message}");
        assert_eq!(
            source.file("/src/data.txt").as_deref(),
            Some(&b"new source"[..])
        );
        assert_eq!(
            destination.file("/dst/data.txt").as_deref(),
            Some(&b"old target"[..])
        );

        let resume_source = FakeBackend::new(false).with_resume(true);
        let resume_destination = FakeBackend::new(false).with_resume(true);
        assert!(ensure_resume_supported(&resume_source, &resume_destination).is_ok());
        assert_eq!(
            resume_source.capabilities(),
            Capabilities {
                resume: true,
                streaming: true,
                ..Capabilities::default()
            }
        );
        assert_eq!(
            resume_destination.capabilities(),
            Capabilities {
                resume: true,
                streaming: true,
                ..Capabilities::default()
            }
        );

        let only_source = FakeBackend::new(false).with_resume(true);
        let message = ensure_resume_supported(&only_source, &destination)
            .expect_err("destination without resume must be refused")
            .to_string();
        assert!(message.contains("destination"), "message: {message}");
        assert!(!message.contains("source"), "message: {message}");

        let only_destination = FakeBackend::new(false).with_resume(true);
        let message = ensure_resume_supported(&source, &only_destination)
            .expect_err("source without resume must be refused")
            .to_string();
        assert!(message.contains("source"), "message: {message}");
        assert!(!message.contains("destination"), "message: {message}");
        assert_eq!(
            source.file("/src/data.txt").as_deref(),
            Some(&b"new source"[..])
        );
        assert_eq!(
            destination.file("/dst/data.txt").as_deref(),
            Some(&b"old target"[..])
        );
    }
}
