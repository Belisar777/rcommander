//! Safe extraction of archive contents to the filesystem.
//!
//! Every extraction is subject to safety rules:
//! - Path traversal (`../`) and absolute paths are rejected before any write.
//! - Symbolic links inside the archive are validated before extraction; they
//!   are only created when `preserve_symlinks` is enabled.
//! - Existing target files are never overwritten unless `overwrite` is set.
//! - Parent components inside the target directory must be real directories,
//!   never symbolic links.
//! - Limits on total decompressed bytes, item count and archive size are
//!   enforced before writing and continuously while streaming data.
//! - Files are written to a temporary file in the target directory and
//!   committed atomically; failed entries leave no partial file behind.

use std::collections::{HashMap, VecDeque};
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::thread;

use flate2::read::GzDecoder;
use lzma_rust2::XzReader;

use crate::error::{
    ArchiveError, Result, looks_like_password_failure, password_failure, redact_password,
};
use crate::temp::{create_temp_file, create_temp_symlink};
use crate::walk::{
    ArchiveEntry, ArchiveFormat, ArchiveLimits, archive_entries_with_password, detect_format,
    external_password_arg, is_tar_metadata, normalize_entry_path, open_zip_entry, spawn_with_retry,
    validate_symlink_target,
};

/// Options for archive extraction.
#[derive(Clone, Default)]
pub struct ExtractionOptions {
    /// Maximum total decompressed bytes (0 = no limit).
    pub max_total_bytes: u64,
    /// Maximum number of entries to extract (0 = no limit).
    pub max_items: usize,
    /// Maximum archive file size in bytes (0 = no limit).
    pub max_archive_size: u64,
    /// When true, symbolic links inside the archive are preserved as links.
    pub preserve_symlinks: bool,
    /// When true, hidden files and directories (starting with `.`) are extracted.
    pub include_hidden: bool,
    /// When true, existing files may be replaced atomically on success.
    pub overwrite: bool,
    /// When true, all extraction writes are refused (read-only mode 198).
    pub read_only: bool,
    /// Optional password for encrypted archives (ZIP, 7z, RAR).
    pub password: Option<String>,
}

impl fmt::Debug for ExtractionOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExtractionOptions")
            .field("max_total_bytes", &self.max_total_bytes)
            .field("max_items", &self.max_items)
            .field("max_archive_size", &self.max_archive_size)
            .field("preserve_symlinks", &self.preserve_symlinks)
            .field("include_hidden", &self.include_hidden)
            .field("overwrite", &self.overwrite)
            .field("read_only", &self.read_only)
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

/// Result of attempting to extract one archive entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtractOutcome {
    /// Entry was extracted successfully.
    Extracted {
        /// Path where the entry was written.
        output_path: PathBuf,
    },
    /// Entry was skipped (e.g., hidden file when include_hidden is false).
    Skipped {
        /// Reason for skipping.
        reason: String,
    },
    /// Symbolic link was created after validating its target.
    SymlinkCreated {
        /// Path where the symbolic link was created.
        output_path: PathBuf,
    },
    /// Entry was a directory that was created.
    DirectoryCreated {
        /// Path where the directory was created.
        output_path: PathBuf,
    },
}

impl ExtractOutcome {
    /// True when the outcome is a success (extracted, symlink or directory).
    #[must_use]
    pub fn is_success(&self) -> bool {
        matches!(
            self,
            ExtractOutcome::Extracted { .. }
                | ExtractOutcome::SymlinkCreated { .. }
                | ExtractOutcome::DirectoryCreated { .. }
        )
    }

    /// True when the outcome means the entry was skipped.
    #[must_use]
    pub fn is_skipped(&self) -> bool {
        matches!(self, ExtractOutcome::Skipped { .. })
    }
}

/// Report of one extraction run.
#[derive(Debug, Default)]
pub struct ExtractionReport {
    /// Regular files that were successfully extracted.
    pub extracted: usize,
    /// Symbolic links that were created.
    pub symlinks_created: usize,
    /// Entries that were skipped (hidden or symlinks not preserved).
    pub skipped: usize,
    /// Directories that were newly created.
    pub directories_created: usize,
    /// Per-entry target errors encountered during extraction.
    pub errors: Vec<ArchiveError>,
    /// Kept for API compatibility; limit violations are reported as errors.
    pub truncated: bool,
}

impl ExtractionReport {
    /// True when no entry was extracted.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.extracted == 0
            && self.symlinks_created == 0
            && self.skipped == 0
            && self.directories_created == 0
    }
}

/// Extract all entries from an archive to a target directory.
///
/// The archive format is detected from its contents. Any structural problem
/// (unsafe path, escaping symlink, missing external tool, exceeded limit) is
/// returned as an error before any entry is written. Per-entry target errors
/// (for example an existing file without `overwrite`) are collected in
/// [`ExtractionReport::errors`] with their exact path.
pub fn extract_archive(
    archive_path: &Path,
    target_dir: &Path,
    options: &ExtractionOptions,
) -> Result<ExtractionReport> {
    extract_with_format(archive_path, None, target_dir, None, options)
}

/// Extract only selected entries (and their descendants) from an archive.
///
/// Paths in `selected` are relative to the archive root and are normalized
/// the same way as archive entry paths. Selecting a directory extracts all
/// entries beneath it. An empty selection is a no-op; a missing selection
/// path fails with [`ArchiveError::EntryNotFound`] before writing anything.
pub fn extract_selected_entries(
    archive_path: &Path,
    target_dir: &Path,
    selected: &[PathBuf],
    options: &ExtractionOptions,
) -> Result<ExtractionReport> {
    extract_with_format(archive_path, None, target_dir, Some(selected), options)
}

pub(crate) fn extract_with_format(
    archive_path: &Path,
    format: Option<ArchiveFormat>,
    target_dir: &Path,
    selected: Option<&[PathBuf]>,
    options: &ExtractionOptions,
) -> Result<ExtractionReport> {
    if options.read_only {
        return Err(ArchiveError::ReadOnly);
    }

    let format = match format {
        Some(format) => format,
        None => detect_format(archive_path)?,
    };

    let list_limits = ArchiveLimits {
        max_items: 0,
        max_total_bytes: 0,
        max_archive_size: options.max_archive_size,
    };
    let entries = archive_entries_with_password(
        archive_path,
        format,
        &list_limits,
        options.password.as_deref(),
    )?;

    let selection = match selected {
        Some(paths) => {
            let normalized = normalize_selection(paths)?;
            if normalized.is_empty() {
                return Ok(ExtractionReport::default());
            }
            for path in &normalized {
                if !entries.iter().any(|entry| {
                    entry.relative_path == *path || entry.relative_path.starts_with(path)
                }) {
                    return Err(ArchiveError::EntryNotFound { path: path.clone() });
                }
            }
            Some(normalized)
        }
        None => None,
    };

    let mut report = ExtractionReport::default();
    let mut plan = Vec::new();
    for entry in entries {
        if let Some(selection) = &selection {
            let selected_entry = selection
                .iter()
                .any(|path| entry.relative_path == *path || entry.relative_path.starts_with(path));
            if !selected_entry {
                continue;
            }
        }
        if is_hidden_path(&entry.relative_path) && !options.include_hidden {
            report.skipped += 1;
            continue;
        }
        if entry.is_symlink && !options.preserve_symlinks {
            report.skipped += 1;
            continue;
        }
        plan.push(entry);
    }

    if options.max_items > 0 && plan.len() > options.max_items {
        return Err(ArchiveError::LimitError {
            message: format!(
                "archive extraction selects {} entries, limit is {}",
                plan.len(),
                options.max_items
            ),
        });
    }

    let mut planned_bytes = 0u64;
    for entry in &plan {
        if entry.is_directory || entry.is_symlink {
            continue;
        }
        planned_bytes =
            planned_bytes
                .checked_add(entry.size)
                .ok_or_else(|| ArchiveError::LimitError {
                    message: "total extracted size overflows u64".to_owned(),
                })?;
        if options.max_total_bytes > 0 && planned_bytes > options.max_total_bytes {
            return Err(ArchiveError::LimitError {
                message: format!(
                    "archive extraction needs at least {} bytes, limit is {}",
                    planned_bytes, options.max_total_bytes
                ),
            });
        }
    }

    ensure_target_root(target_dir)?;
    if plan.is_empty() {
        return Ok(report);
    }

    let mut total_written = 0u64;
    match format {
        ArchiveFormat::Tar => {
            let file =
                File::open(archive_path).map_err(|error| ArchiveError::io(archive_path, error))?;
            extract_tar_archive(
                archive_path,
                file,
                target_dir,
                &plan,
                options,
                &mut report,
                &mut total_written,
            )?;
        }
        ArchiveFormat::TarGz => {
            let file =
                File::open(archive_path).map_err(|error| ArchiveError::io(archive_path, error))?;
            extract_tar_archive(
                archive_path,
                GzDecoder::new(file),
                target_dir,
                &plan,
                options,
                &mut report,
                &mut total_written,
            )?;
        }
        ArchiveFormat::TarXz => {
            let file =
                File::open(archive_path).map_err(|error| ArchiveError::io(archive_path, error))?;
            extract_tar_archive(
                archive_path,
                XzReader::new(file, false),
                target_dir,
                &plan,
                options,
                &mut report,
                &mut total_written,
            )?;
        }
        ArchiveFormat::Zip => {
            extract_zip_archive_impl(
                archive_path,
                target_dir,
                &plan,
                options,
                &mut report,
                &mut total_written,
            )?;
        }
        ArchiveFormat::SevenZ => {
            extract_external_archive(
                ExternalTool::seven_z(),
                archive_path,
                target_dir,
                &plan,
                options,
                &mut report,
                &mut total_written,
            )?;
        }
        ArchiveFormat::Rar => {
            extract_external_archive(
                ExternalTool::unrar(),
                archive_path,
                target_dir,
                &plan,
                options,
                &mut report,
                &mut total_written,
            )?;
        }
    }

    Ok(report)
}

fn normalize_selection(paths: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut normalized = Vec::with_capacity(paths.len());
    for path in paths {
        let raw = path.as_os_str().as_bytes();
        match normalize_entry_path(raw)? {
            Some(path) => normalized.push(path),
            None => {
                return Err(ArchiveError::InvalidEntryName {
                    path: path.clone(),
                    reason: "selection path has no components".to_owned(),
                });
            }
        }
    }
    Ok(normalized)
}

fn is_hidden_path(path: &Path) -> bool {
    path.components().any(|component| match component {
        Component::Normal(part) => part.as_bytes().first() == Some(&b'.'),
        _ => false,
    })
}

fn ensure_target_root(target_dir: &Path) -> Result<()> {
    match fs::metadata(target_dir) {
        Ok(metadata) if metadata.is_dir() => Ok(()),
        Ok(_) => Err(ArchiveError::UnsafeTargetPath {
            path: target_dir.to_path_buf(),
            reason: "extraction target is not a directory".to_owned(),
        }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(target_dir).map_err(|error| ArchiveError::io(target_dir, error))
        }
        Err(error) => Err(ArchiveError::io(target_dir, error)),
    }
}

fn ensure_safe_directory(target_dir: &Path, relative: &Path) -> Result<bool> {
    let mut current = target_dir.to_path_buf();
    let mut created = false;
    for component in relative.components() {
        match component {
            Component::Normal(part) => current.push(part),
            _ => {
                return Err(ArchiveError::InvalidEntryName {
                    path: relative.to_path_buf(),
                    reason: "path contains a non-normal component".to_owned(),
                });
            }
        }
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(ArchiveError::UnsafeTargetPath {
                        path: current.clone(),
                        reason: "existing symbolic link in extraction target".to_owned(),
                    });
                }
                if !metadata.is_dir() {
                    return Err(ArchiveError::UnsafeTargetPath {
                        path: current.clone(),
                        reason: "existing non-directory component in extraction target".to_owned(),
                    });
                }
                created = false;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => match fs::create_dir(&current)
            {
                Ok(()) => created = true,
                Err(create_error) if create_error.kind() == io::ErrorKind::AlreadyExists => {
                    let metadata = fs::symlink_metadata(&current)
                        .map_err(|error| ArchiveError::io(&current, error))?;
                    if metadata.file_type().is_symlink() || !metadata.is_dir() {
                        return Err(ArchiveError::UnsafeTargetPath {
                            path: current.clone(),
                            reason: "existing non-directory component in extraction target"
                                .to_owned(),
                        });
                    }
                    created = false;
                }
                Err(create_error) => return Err(ArchiveError::io(&current, create_error)),
            },
            Err(error) => return Err(ArchiveError::io(&current, error)),
        }
    }
    Ok(created)
}

#[derive(Debug)]
enum EntryOutcome {
    Extracted,
    SymlinkCreated,
    DirectoryCreated(bool),
}

fn handle_entry_result(result: Result<EntryOutcome>, report: &mut ExtractionReport) -> Result<()> {
    match result {
        Ok(EntryOutcome::Extracted) => report.extracted += 1,
        Ok(EntryOutcome::SymlinkCreated) => report.symlinks_created += 1,
        Ok(EntryOutcome::DirectoryCreated(created)) => {
            if created {
                report.directories_created += 1;
            }
        }
        Err(error) if is_fatal_error(&error) => return Err(error),
        Err(error) => report.errors.push(error),
    }
    Ok(())
}

fn is_fatal_error(error: &ArchiveError) -> bool {
    !matches!(
        error,
        ArchiveError::Io { .. }
            | ArchiveError::AlreadyExists { .. }
            | ArchiveError::UnsafeTargetPath { .. }
    )
}

fn process_directory(target_dir: &Path, entry: &ArchiveEntry) -> Result<EntryOutcome> {
    let created = ensure_safe_directory(target_dir, &entry.relative_path)?;
    Ok(EntryOutcome::DirectoryCreated(created))
}

fn process_symlink(
    target_dir: &Path,
    entry: &ArchiveEntry,
    options: &ExtractionOptions,
) -> Result<EntryOutcome> {
    let link_target =
        entry
            .symlink_target
            .as_ref()
            .ok_or_else(|| ArchiveError::InvalidEntryName {
                path: entry.relative_path.clone(),
                reason: "symbolic link has no target".to_owned(),
            })?;
    validate_symlink_target(&entry.relative_path, link_target.as_os_str().as_bytes())?;

    let parent = entry
        .relative_path
        .parent()
        .unwrap_or_else(|| Path::new(""));
    ensure_safe_directory(target_dir, parent)?;
    let target_path = target_dir.join(&entry.relative_path);

    match fs::symlink_metadata(&target_path) {
        Ok(metadata) => {
            if metadata.is_dir() || !options.overwrite {
                return Err(ArchiveError::AlreadyExists { path: target_path });
            }
            let parent_dir = target_path.parent().ok_or_else(|| {
                ArchiveError::io(
                    &target_path,
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "target has no parent directory",
                    ),
                )
            })?;
            let temp_path = create_temp_symlink(parent_dir, link_target)
                .map_err(|error| ArchiveError::io(&target_path, error))?;
            if let Err(error) = fs::rename(&temp_path, &target_path) {
                let _ = fs::remove_file(&temp_path);
                return Err(ArchiveError::io(&target_path, error));
            }
            Ok(EntryOutcome::SymlinkCreated)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            match std::os::unix::fs::symlink(link_target, &target_path) {
                Ok(()) => Ok(EntryOutcome::SymlinkCreated),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    Err(ArchiveError::AlreadyExists { path: target_path })
                }
                Err(error) => Err(ArchiveError::io(&target_path, error)),
            }
        }
        Err(error) => Err(ArchiveError::io(&target_path, error)),
    }
}

struct TempFileTarget {
    target_path: PathBuf,
    temp_path: PathBuf,
    file: Option<File>,
    committed: bool,
}

impl TempFileTarget {
    fn create(
        target_dir: &Path,
        entry: &ArchiveEntry,
        options: &ExtractionOptions,
    ) -> Result<Self> {
        let target_path = target_dir.join(&entry.relative_path);
        let parent_relative = entry
            .relative_path
            .parent()
            .unwrap_or_else(|| Path::new(""));
        ensure_safe_directory(target_dir, parent_relative)?;

        match fs::symlink_metadata(&target_path) {
            Ok(metadata) => {
                if metadata.is_dir() || !options.overwrite {
                    return Err(ArchiveError::AlreadyExists { path: target_path });
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(ArchiveError::io(&target_path, error)),
        }

        let parent = target_path.parent().ok_or_else(|| {
            ArchiveError::io(
                &target_path,
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "target has no parent directory",
                ),
            )
        })?;
        let (temp_path, file) =
            create_temp_file(parent).map_err(|error| ArchiveError::io(&target_path, error))?;
        Ok(Self {
            target_path,
            temp_path,
            file: Some(file),
            committed: false,
        })
    }

    fn write_from<R: Read>(
        &mut self,
        reader: &mut R,
        archive_path: &Path,
        entry: &ArchiveEntry,
        options: &ExtractionOptions,
        total_written: &mut u64,
    ) -> Result<()> {
        let file = match self.file.as_mut() {
            Some(file) => file,
            None => {
                return Err(ArchiveError::io(
                    &self.target_path,
                    io::Error::other("temporary target is closed"),
                ));
            }
        };
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let count = match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    return Err(ArchiveError::read(
                        archive_path,
                        format!("cannot extract {}: {error}", entry.relative_path.display()),
                    ));
                }
            };
            let new_total = total_written.checked_add(count as u64).ok_or_else(|| {
                ArchiveError::LimitError {
                    message: "total extracted size overflows u64".to_owned(),
                }
            })?;
            if options.max_total_bytes > 0 && new_total > options.max_total_bytes {
                return Err(ArchiveError::LimitError {
                    message: format!("extracted data exceeds {} bytes", options.max_total_bytes),
                });
            }
            file.write_all(&buffer[..count])
                .map_err(|error| ArchiveError::io(&self.target_path, error))?;
            *total_written = new_total;
        }
        Ok(())
    }

    fn finish(mut self, entry: &ArchiveEntry, options: &ExtractionOptions) -> Result<()> {
        if let Some(mut file) = self.file.take() {
            file.flush()
                .map_err(|error| ArchiveError::io(&self.target_path, error))?;
        }
        let mode = entry.mode.map_or(0o644, |mode| mode & 0o777);
        fs::set_permissions(&self.temp_path, fs::Permissions::from_mode(mode))
            .map_err(|error| ArchiveError::io(&self.target_path, error))?;
        if options.overwrite {
            fs::rename(&self.temp_path, &self.target_path)
                .map_err(|error| ArchiveError::io(&self.target_path, error))?;
        } else {
            match fs::hard_link(&self.temp_path, &self.target_path) {
                Ok(()) => {
                    fs::remove_file(&self.temp_path)
                        .map_err(|error| ArchiveError::io(&self.target_path, error))?;
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    return Err(ArchiveError::AlreadyExists {
                        path: self.target_path.clone(),
                    });
                }
                Err(error) => return Err(ArchiveError::io(&self.target_path, error)),
            }
        }
        self.committed = true;
        Ok(())
    }
}

impl Drop for TempFileTarget {
    fn drop(&mut self) {
        if !self.committed {
            drop(self.file.take());
            let _ = fs::remove_file(&self.temp_path);
        }
    }
}

fn process_file_from_reader<R: Read>(
    archive_path: &Path,
    target_dir: &Path,
    entry: &ArchiveEntry,
    reader: &mut R,
    options: &ExtractionOptions,
    total_written: &mut u64,
) -> Result<EntryOutcome> {
    let mut target = TempFileTarget::create(target_dir, entry, options)?;
    target.write_from(reader, archive_path, entry, options, total_written)?;
    target.finish(entry, options)?;
    Ok(EntryOutcome::Extracted)
}

fn plan_queues(plan: &[ArchiveEntry]) -> HashMap<PathBuf, VecDeque<ArchiveEntry>> {
    let mut queues: HashMap<PathBuf, VecDeque<ArchiveEntry>> = HashMap::new();
    for entry in plan {
        queues
            .entry(entry.relative_path.clone())
            .or_default()
            .push_back(entry.clone());
    }
    queues
}

fn pop_planned(
    queues: &mut HashMap<PathBuf, VecDeque<ArchiveEntry>>,
    path: &Path,
) -> Option<ArchiveEntry> {
    let queue = queues.get_mut(path)?;
    let entry = queue.pop_front();
    if queue.is_empty() {
        queues.remove(path);
    }
    entry
}

fn ensure_all_planned_seen(
    remaining: &HashMap<PathBuf, VecDeque<ArchiveEntry>>,
    archive_path: &Path,
) -> Result<()> {
    if let Some(path) = remaining.keys().min() {
        return Err(ArchiveError::read(
            archive_path,
            format!(
                "archive entry {} disappeared during extraction",
                path.display()
            ),
        ));
    }
    Ok(())
}

fn extract_tar_archive<R: Read>(
    archive_path: &Path,
    reader: R,
    target_dir: &Path,
    plan: &[ArchiveEntry],
    options: &ExtractionOptions,
    report: &mut ExtractionReport,
    total_written: &mut u64,
) -> Result<()> {
    let mut remaining = plan_queues(plan);
    let mut archive = tar::Archive::new(reader);
    let entries = archive.entries().map_err(|error| {
        ArchiveError::read(archive_path, format!("cannot list TAR archive: {error}"))
    })?;

    for entry_result in entries {
        let mut tar_entry = entry_result.map_err(|error| {
            ArchiveError::read(archive_path, format!("cannot read TAR entry: {error}"))
        })?;
        let entry_type = tar_entry.header().entry_type();
        if is_tar_metadata(entry_type) {
            continue;
        }
        let raw_path = tar_entry.path_bytes().to_vec();
        let Some(relative_path) = normalize_entry_path(&raw_path)? else {
            continue;
        };
        let Some(plan_entry) = pop_planned(&mut remaining, &relative_path) else {
            continue;
        };

        let result = if plan_entry.is_directory {
            if entry_type.is_dir() {
                process_directory(target_dir, &plan_entry)
            } else {
                Err(changed_type_error(archive_path, &plan_entry))
            }
        } else if plan_entry.is_symlink {
            if entry_type.is_symlink() {
                process_symlink(target_dir, &plan_entry, options)
            } else {
                Err(changed_type_error(archive_path, &plan_entry))
            }
        } else if entry_type.is_file() || entry_type.is_contiguous() {
            process_file_from_reader(
                archive_path,
                target_dir,
                &plan_entry,
                &mut tar_entry,
                options,
                total_written,
            )
        } else {
            Err(changed_type_error(archive_path, &plan_entry))
        };
        handle_entry_result(result, report)?;
    }
    ensure_all_planned_seen(&remaining, archive_path)
}

fn extract_zip_archive_impl(
    archive_path: &Path,
    target_dir: &Path,
    plan: &[ArchiveEntry],
    options: &ExtractionOptions,
    report: &mut ExtractionReport,
    total_written: &mut u64,
) -> Result<()> {
    let file = File::open(archive_path).map_err(|error| ArchiveError::io(archive_path, error))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| {
        ArchiveError::read(archive_path, format!("cannot open ZIP archive: {error}"))
    })?;
    let mut remaining = plan_queues(plan);

    for index in 0..archive.len() {
        let mut zip_entry = open_zip_entry(
            &mut archive,
            index,
            archive_path,
            options.password.as_deref(),
        )?;
        let raw_path = zip_entry.name_raw().to_vec();
        let Some(relative_path) = normalize_entry_path(&raw_path)? else {
            continue;
        };
        let Some(plan_entry) = pop_planned(&mut remaining, &relative_path) else {
            continue;
        };
        let is_dir = zip_entry.is_dir();
        let is_symlink = zip_entry.is_symlink();

        let result = if plan_entry.is_directory {
            if is_dir {
                process_directory(target_dir, &plan_entry)
            } else {
                Err(changed_type_error(archive_path, &plan_entry))
            }
        } else if plan_entry.is_symlink {
            if is_symlink {
                process_symlink(target_dir, &plan_entry, options)
            } else {
                Err(changed_type_error(archive_path, &plan_entry))
            }
        } else if is_dir || is_symlink {
            Err(changed_type_error(archive_path, &plan_entry))
        } else {
            process_file_from_reader(
                archive_path,
                target_dir,
                &plan_entry,
                &mut zip_entry,
                options,
                total_written,
            )
        };
        handle_entry_result(result, report)?;
    }
    ensure_all_planned_seen(&remaining, archive_path)
}

fn changed_type_error(archive_path: &Path, entry: &ArchiveEntry) -> ArchiveError {
    ArchiveError::read(
        archive_path,
        format!(
            "archive entry {} changed type during extraction",
            entry.relative_path.display()
        ),
    )
}

#[derive(Clone, Copy)]
enum ExternalToolKind {
    SevenZ,
    Unrar,
}

#[derive(Clone, Copy)]
struct ExternalTool<'a> {
    kind: ExternalToolKind,
    program: &'a OsStr,
}

impl<'a> ExternalTool<'a> {
    fn seven_z() -> Self {
        Self {
            kind: ExternalToolKind::SevenZ,
            program: OsStr::new("7z"),
        }
    }

    fn unrar() -> Self {
        Self {
            kind: ExternalToolKind::Unrar,
            program: OsStr::new("unrar"),
        }
    }

    #[cfg(test)]
    fn with_program(kind: ExternalToolKind, program: &'a OsStr) -> Self {
        Self { kind, program }
    }

    fn extraction_args(
        self,
        archive_path: &Path,
        entry: &ArchiveEntry,
        password: Option<&str>,
    ) -> Vec<OsString> {
        match self.kind {
            ExternalToolKind::SevenZ => vec![
                OsString::from("x"),
                OsString::from("-so"),
                OsString::from("-y"),
                OsString::from("-spd"),
                external_password_arg(password),
                OsString::from("--"),
                archive_path.as_os_str().to_os_string(),
                entry.source_path.as_os_str().to_os_string(),
            ],
            ExternalToolKind::Unrar => vec![
                OsString::from("p"),
                OsString::from("-inul"),
                external_password_arg(password),
                OsString::from("--"),
                archive_path.as_os_str().to_os_string(),
                entry.source_path.as_os_str().to_os_string(),
            ],
        }
    }
}

fn extract_external_archive(
    tool: ExternalTool<'_>,
    archive_path: &Path,
    target_dir: &Path,
    plan: &[ArchiveEntry],
    options: &ExtractionOptions,
    report: &mut ExtractionReport,
    total_written: &mut u64,
) -> Result<()> {
    for entry in plan {
        let result = if entry.is_directory {
            process_directory(target_dir, entry)
        } else if entry.is_symlink {
            process_symlink(target_dir, entry, options)
        } else {
            extract_external_file(
                tool,
                archive_path,
                target_dir,
                entry,
                options,
                total_written,
            )
        };
        handle_entry_result(result, report)?;
    }
    Ok(())
}

fn extract_external_file(
    tool: ExternalTool<'_>,
    archive_path: &Path,
    target_dir: &Path,
    entry: &ArchiveEntry,
    options: &ExtractionOptions,
    total_written: &mut u64,
) -> Result<EntryOutcome> {
    let mut target = TempFileTarget::create(target_dir, entry, options)?;
    let program_name = tool.program.to_string_lossy().into_owned();
    let args = tool.extraction_args(archive_path, entry, options.password.as_deref());
    let mut command = Command::new(tool.program);
    command
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child =
        spawn_with_retry(&mut command).map_err(|error| spawn_error(&program_name, error))?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| ArchiveError::ExtractionFailed {
            program: program_name.clone(),
            message: "missing stdout pipe".to_owned(),
        })?;
    let stderr_handle = child.stderr.take().map(|mut stderr| {
        thread::spawn(move || {
            let mut buffer = Vec::new();
            let _ = stderr.read_to_end(&mut buffer);
            buffer
        })
    });

    if let Err(error) = target.write_from(&mut stdout, archive_path, entry, options, total_written)
    {
        let _ = child.kill();
        let _ = child.wait();
        if let Some(handle) = stderr_handle {
            let _ = handle.join();
        }
        return Err(error);
    }
    drop(stdout);
    let status = child
        .wait()
        .map_err(|error| ArchiveError::ExtractionFailed {
            program: program_name.clone(),
            message: format!("cannot wait for {program_name}: {error}"),
        })?;
    let stderr = stderr_handle
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    if !status.success() {
        let detail = format_external_failure(&stderr, &status, options.password.as_deref());
        if looks_like_password_failure(&detail) {
            return Err(password_failure(archive_path, options.password.is_some()));
        }
        return Err(ArchiveError::ExtractionFailed {
            program: program_name,
            message: format!("{}: {detail}", entry.relative_path.display()),
        });
    }
    target.finish(entry, options)?;
    Ok(EntryOutcome::Extracted)
}

fn spawn_error(program: &str, error: io::Error) -> ArchiveError {
    if error.kind() == io::ErrorKind::NotFound {
        ArchiveError::ExternalProgramNotFound {
            program: program.to_owned(),
        }
    } else {
        ArchiveError::ExtractionFailed {
            program: program.to_owned(),
            message: format!("cannot start {program}: {error}"),
        }
    }
}

fn format_external_failure(stderr: &[u8], status: &ExitStatus, password: Option<&str>) -> String {
    let text = String::from_utf8_lossy(stderr);
    let mut detail = text.trim().lines().take(4).collect::<Vec<_>>().join(" | ");
    if detail.chars().count() > 300 {
        detail = detail.chars().take(300).collect();
    }
    let detail = redact_password(&detail, password);
    let status = status.code().map_or_else(
        || "terminated by signal".to_owned(),
        |code| format!("exit code {code}"),
    );
    if detail.is_empty() {
        status
    } else {
        format!("{status}: {detail}")
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use tempfile::TempDir;

    use super::*;

    fn entry(path: &str, size: u64) -> ArchiveEntry {
        ArchiveEntry {
            relative_path: PathBuf::from(path),
            source_path: PathBuf::from(path),
            name: OsString::from(path),
            is_directory: false,
            is_symlink: false,
            symlink_target: None,
            size,
            mode: Some(0o644),
        }
    }

    fn write_script(directory: &Path, name: &str, body: &str) -> PathBuf {
        let path = directory.join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write script");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod script");
        path
    }

    #[test]
    fn missing_external_extractor_is_a_typed_error_and_leaves_no_temp_file() {
        let temp = TempDir::new().expect("tempdir");
        let missing = temp.path().join("missing-7z");
        let target = temp.path().join("target");
        fs::create_dir(&target).expect("target dir");
        let options = ExtractionOptions::default();
        let mut written = 0;
        let error = extract_external_file(
            ExternalTool::with_program(ExternalToolKind::SevenZ, missing.as_os_str()),
            Path::new("archive.7z"),
            &target,
            &entry("file.txt", 4),
            &options,
            &mut written,
        )
        .expect_err("missing extractor");
        assert!(
            matches!(
                error,
                ArchiveError::ExternalProgramNotFound { ref program }
                    if program == &missing.to_string_lossy().into_owned()
            ),
            "unexpected error: {error}"
        );
        let leftovers: Vec<_> = fs::read_dir(&target)
            .expect("read target")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert!(leftovers.is_empty(), "leftover files: {leftovers:?}");
    }

    #[test]
    fn failing_external_extractor_leaves_no_partial_file() {
        let temp = TempDir::new().expect("tempdir");
        let script = write_script(temp.path(), "fake-extractor", "printf 'partial'; exit 3");
        let target = temp.path().join("target");
        fs::create_dir(&target).expect("target dir");
        let options = ExtractionOptions::default();
        let mut written = 0;
        let error = extract_external_file(
            ExternalTool::with_program(ExternalToolKind::SevenZ, script.as_os_str()),
            Path::new("archive.7z"),
            &target,
            &entry("file.txt", 7),
            &options,
            &mut written,
        )
        .expect_err("failing extractor");
        assert!(
            matches!(error, ArchiveError::ExtractionFailed { .. }),
            "unexpected error: {error}"
        );
        let leftovers: Vec<_> = fs::read_dir(&target)
            .expect("read target")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert!(leftovers.is_empty(), "leftover files: {leftovers:?}");
    }

    #[test]
    fn external_password_failures_are_typed_and_redacted() {
        let temp = TempDir::new().expect("tempdir");
        let script = write_script(
            temp.path(),
            "fake-extractor",
            "echo \"wrong password: $*\" >&2; exit 3",
        );
        let target = temp.path().join("target");
        fs::create_dir(&target).expect("target dir");
        let secret = "super-secret-extract";
        let options = ExtractionOptions {
            password: Some(secret.to_owned()),
            ..ExtractionOptions::default()
        };
        let mut written = 0;
        let error = extract_external_file(
            ExternalTool::with_program(ExternalToolKind::SevenZ, script.as_os_str()),
            Path::new("archive.7z"),
            &target,
            &entry("file.txt", 4),
            &options,
            &mut written,
        )
        .expect_err("wrong password");
        assert!(
            matches!(error, ArchiveError::InvalidPassword { ref path } if path == Path::new("archive.7z")),
            "unexpected error: {error}"
        );
        let message = error.to_string();
        assert!(!message.contains(secret), "password leaked: {message}");
        let leftovers: Vec<_> = fs::read_dir(&target)
            .expect("read target")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert!(leftovers.is_empty(), "leftover files: {leftovers:?}");

        let mut written = 0;
        let error = extract_external_file(
            ExternalTool::with_program(ExternalToolKind::SevenZ, script.as_os_str()),
            Path::new("archive.7z"),
            &target,
            &entry("file.txt", 4),
            &ExtractionOptions::default(),
            &mut written,
        )
        .expect_err("missing password");
        assert!(
            matches!(error, ArchiveError::PasswordRequired { ref path } if path == Path::new("archive.7z")),
            "unexpected error: {error}"
        );

        let args = ExternalTool::with_program(ExternalToolKind::Unrar, script.as_os_str())
            .extraction_args(
                Path::new("archive.rar"),
                &entry("file.txt", 4),
                Some(secret),
            );
        assert!(
            args.iter()
                .any(|arg| arg == &OsString::from(format!("-p{secret}"))),
            "password argument missing: {args:?}"
        );
        assert!(
            !args.iter().any(|arg| arg == "sh" || arg == "-c"),
            "no shell may be used: {args:?}"
        );
    }

    #[test]
    fn successful_external_extractor_streams_and_commits_atomically() {
        let temp = TempDir::new().expect("tempdir");
        let script = write_script(temp.path(), "fake-extractor", "printf 'data'");
        let target = temp.path().join("target");
        fs::create_dir(&target).expect("target dir");
        let options = ExtractionOptions::default();
        let mut written = 0;
        let outcome = extract_external_file(
            ExternalTool::with_program(ExternalToolKind::Unrar, script.as_os_str()),
            Path::new("archive.rar"),
            &target,
            &entry("nested/file.txt", 4),
            &options,
            &mut written,
        )
        .expect("extract");
        assert!(matches!(outcome, EntryOutcome::Extracted));
        assert_eq!(written, 4);
        assert_eq!(
            fs::read_to_string(target.join("nested/file.txt")).expect("read file"),
            "data"
        );
        let leftovers: Vec<_> = fs::read_dir(target.join("nested"))
            .expect("read nested")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(leftovers, vec![OsString::from("file.txt")]);
    }
}
