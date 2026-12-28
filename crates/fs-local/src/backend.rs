//! Read-only local filesystem backend.
//!
//! Listing never follows the final symlink when classifying an entry, so a
//! link is shown as a link and a broken link stays visible. Symlinks that
//! resolve to a directory are flagged for navigation. Errors always carry the
//! path they happened on.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use rcommander_core::backend::{
    Capabilities, FileBackend, FileEntry, FileKind, FileMetadata, validate_entry_name,
};
use rcommander_core::{CoreError, Result};
use rustix::fs::{CWD, RenameFlags};

/// Backend over the local filesystem.
#[derive(Debug, Clone, Copy, Default)]
pub struct LocalBackend;

impl LocalBackend {
    /// Creates the stateless local backend.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl FileBackend for LocalBackend {
    fn capabilities(&self) -> Capabilities {
        // Only features this crate actually implements are marked. Resume
        // arrives with the transfer queue in stage 7.
        Capabilities {
            atomic_rename: true,
            chmod: true,
            chown: true,
            symlink: true,
            hardlink: true,
            resume: false,
            streaming: true,
        }
    }

    fn list(&self, directory: &Path) -> Result<Vec<FileEntry>> {
        let reader = fs::read_dir(directory).map_err(|error| CoreError::io(directory, error))?;
        let mut entries = Vec::new();

        for item in reader {
            let item = item.map_err(|error| CoreError::io(directory, error))?;
            let path = item.path();
            let name = item.file_name();
            let metadata = match read_metadata(&path) {
                Ok(metadata) => Some(metadata),
                Err(error) => {
                    // The entry stays visible so the user can inspect or
                    // remove it; the reason is logged instead of invented.
                    tracing::warn!(
                        path = %path.display(),
                        %error,
                        "directory entry metadata could not be read"
                    );
                    None
                }
            };
            entries.push(FileEntry::new(name, path, metadata));
        }

        Ok(entries)
    }

    fn stat(&self, path: &Path) -> Result<FileEntry> {
        let metadata = read_metadata(path).map_err(|error| CoreError::io(path, error))?;
        let name = path.file_name().map_or_else(
            || path.as_os_str().to_os_string(),
            |name| name.to_os_string(),
        );

        Ok(FileEntry::new(name, path.to_path_buf(), Some(metadata)))
    }

    fn create_dir(&self, parent: &Path, name: &OsStr) -> Result<PathBuf> {
        validate_entry_name(name)?;
        let path = parent.join(name);
        fs::create_dir(&path).map_err(|error| CoreError::io(&path, error))?;
        Ok(path)
    }

    fn create_file(&self, parent: &Path, name: &OsStr) -> Result<PathBuf> {
        validate_entry_name(name)?;
        let path = parent.join(name);
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|error| CoreError::io(&path, error))?;
        Ok(path)
    }

    fn read_file(&self, path: &Path) -> Result<Vec<u8>> {
        fs::read(path).map_err(|error| CoreError::io(path, error))
    }

    fn write_file(
        &self,
        parent: &Path,
        name: &OsStr,
        content: &[u8],
        replace: bool,
    ) -> Result<PathBuf> {
        crate::copy::write_file_content(parent, name, content, replace)
    }

    fn rename(&self, source: &Path, new_name: &OsStr, replace: bool) -> Result<PathBuf> {
        validate_entry_name(new_name)?;
        let parent = source.parent().ok_or_else(|| CoreError::Refused {
            reason: "the source has no parent directory".to_owned(),
        })?;
        let target = parent.join(new_name);

        if target == source {
            return Ok(target);
        }

        if replace {
            fs::rename(source, &target).map_err(|error| CoreError::io(source, error))?;
        } else {
            // renameat2 with RENAME_NOREPLACE is atomic: if a target appears
            // between validation and the call, the filesystem refuses instead
            // of overwriting it.
            rustix::fs::renameat_with(CWD, source, CWD, &target, RenameFlags::NOREPLACE)
                .map_err(|error| CoreError::io(source, io::Error::from(error)))?;
        }

        Ok(target)
    }

    fn copy(&self, source: &Path, parent: &Path, name: &OsStr, replace: bool) -> Result<PathBuf> {
        crate::copy::copy_entry(source, parent, name, replace)
    }

    fn move_entry(
        &self,
        source: &Path,
        parent: &Path,
        name: &OsStr,
        replace: bool,
    ) -> Result<PathBuf> {
        crate::move_entry::move_local_entry(source, parent, name, replace)
    }

    fn remove_entry(&self, path: &Path, recursive: bool) -> Result<()> {
        validate_deletable_path(path)?;
        let metadata = fs::symlink_metadata(path).map_err(|error| CoreError::io(path, error))?;

        if metadata.file_type().is_dir() {
            if !recursive {
                return Err(CoreError::Refused {
                    reason: format!(
                        "{} is a directory; recursive deletion was not confirmed",
                        path.display()
                    ),
                });
            }
            crate::move_entry::remove_tree(path)
        } else {
            // remove_file unlinks symbolic links without following them.
            fs::remove_file(path).map_err(|error| CoreError::io(path, error))
        }
    }

    fn create_symlink(
        &self,
        target: &Path,
        parent: &Path,
        name: &OsStr,
        allow_dangling: bool,
    ) -> Result<PathBuf> {
        validate_entry_name(name)?;
        if target.as_os_str().is_empty() {
            return Err(CoreError::Refused {
                reason: "the symbolic link target is empty".to_owned(),
            });
        }
        let link = parent.join(name);

        // Check before resolving the target so an existing entry (including a
        // broken link) gets a clear AlreadyExists error. symlink() enforces the
        // same rule atomically if an entry appears between check and call.
        match fs::symlink_metadata(&link) {
            Ok(_) => {
                return Err(CoreError::io(
                    &link,
                    io::Error::from(io::ErrorKind::AlreadyExists),
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(CoreError::io(&link, error)),
        }

        if !allow_dangling {
            let resolved = if target.is_absolute() {
                target.to_path_buf()
            } else {
                parent.join(target)
            };
            match fs::metadata(&resolved) {
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    return Err(CoreError::dangling_symlink(target));
                }
                Err(error) => return Err(CoreError::io(&resolved, error)),
            }
        }

        symlink(target, &link).map_err(|error| CoreError::io(&link, error))?;
        Ok(link)
    }

    fn create_hardlink(&self, source: &Path, parent: &Path, name: &OsStr) -> Result<PathBuf> {
        validate_entry_name(name)?;
        let link = parent.join(name);
        let metadata =
            fs::symlink_metadata(source).map_err(|error| CoreError::io(source, error))?;

        if metadata.file_type().is_dir() {
            return Err(CoreError::Refused {
                reason: format!(
                    "cannot create a hard link to directory {}",
                    source.display()
                ),
            });
        }

        match fs::symlink_metadata(&link) {
            Ok(_) => {
                return Err(CoreError::io(
                    &link,
                    io::Error::from(io::ErrorKind::AlreadyExists),
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(CoreError::io(&link, error)),
        }

        fs::hard_link(source, &link).map_err(|error| {
            if error.kind() == io::ErrorKind::CrossesDevices {
                CoreError::Refused {
                    reason: format!(
                        "hard links cannot cross filesystems: {} -> {}",
                        source.display(),
                        link.display()
                    ),
                }
            } else {
                CoreError::io(&link, error)
            }
        })?;
        Ok(link)
    }

    fn chmod(&self, path: &Path, mode: u32) -> Result<()> {
        if mode > 0o7777 {
            return Err(CoreError::Refused {
                reason: format!("permission mode {mode:#o} is outside 0..=0o7777"),
            });
        }
        // set_permissions follows a final symbolic link, so the target's
        // permissions change while the link itself stays untouched.
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
            .map_err(|error| CoreError::io(path, error))
    }

    fn chown(&self, path: &Path, uid: u32, gid: u32) -> Result<()> {
        // chown(2) follows a final symbolic link, matching the documented
        // behaviour: the target owner changes, not the link.
        std::os::unix::fs::chown(path, Some(uid), Some(gid))
            .map_err(|error| CoreError::io(path, error))
    }
}

/// Rejects paths that must never be passed to a deletion call.
///
/// The final component must be an ordinary name, so `/`, `.`, `..` and empty
/// paths cannot remove a directory tree by accident. Non-UTF-8 names pass
/// unchanged because the check only inspects path components.
fn validate_deletable_path(path: &Path) -> Result<()> {
    use std::path::Component;

    let valid = path
        .components()
        .next_back()
        .is_some_and(|component| matches!(component, Component::Normal(_)));

    if !valid {
        return Err(CoreError::Refused {
            reason: format!(
                "{} is not a deletable entry path",
                path.as_os_str().to_string_lossy()
            ),
        });
    }

    Ok(())
}

/// Reads metadata without following the final symbolic link.
fn read_metadata(path: &Path) -> io::Result<FileMetadata> {
    let link_metadata = fs::symlink_metadata(path)?;
    let file_type = link_metadata.file_type();

    let (kind, target_is_directory) = if file_type.is_symlink() {
        let resolves_to_directory = fs::metadata(path).is_ok_and(|target| target.is_dir());
        (FileKind::Symlink, resolves_to_directory)
    } else if file_type.is_dir() {
        (FileKind::Directory, true)
    } else if file_type.is_file() {
        (FileKind::Regular, false)
    } else {
        (FileKind::Other, false)
    };

    let link_target = if kind == FileKind::Symlink {
        fs::read_link(path).ok()
    } else {
        None
    };

    Ok(FileMetadata {
        kind,
        size: link_metadata.len(),
        modified: link_metadata.modified().ok(),
        permissions: link_metadata.mode() & 0o7777,
        uid: link_metadata.uid(),
        gid: link_metadata.gid(),
        link_target,
        target_is_directory,
    })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::fs::{self, File, FileTimes, Permissions};
    use std::os::unix::ffi::OsStringExt;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use super::*;

    fn backend() -> LocalBackend {
        LocalBackend::new()
    }

    fn entry<'a>(entries: &'a [FileEntry], name: &str) -> &'a FileEntry {
        entries
            .iter()
            .find(|entry| entry.name.as_os_str() == std::ffi::OsStr::new(name))
            .unwrap_or_else(|| panic!("entry {name} not found"))
    }

    #[test]
    fn capabilities_are_honest() {
        let capabilities = backend().capabilities();

        assert!(capabilities.atomic_rename);
        assert!(capabilities.chmod);
        assert!(capabilities.chown);
        assert!(capabilities.symlink);
        assert!(capabilities.hardlink);
        assert!(!capabilities.resume);
        assert!(capabilities.streaming);
    }

    #[test]
    fn empty_directory_has_no_dot_entries() {
        let temp = tempfile::tempdir().expect("temp dir");
        let entries = backend().list(temp.path()).expect("listing");

        assert!(entries.is_empty(), "entries: {entries:?}");
    }

    #[test]
    fn list_reports_hidden_and_regular_files_with_metadata() {
        let temp = tempfile::tempdir().expect("temp dir");
        fs::write(temp.path().join("visible.txt"), b"hello").expect("visible");
        fs::write(temp.path().join(".hidden"), b"hidden").expect("hidden");
        let executable = temp.path().join("run.sh");
        fs::write(&executable, b"#!/bin/sh\n").expect("executable");
        fs::set_permissions(&executable, Permissions::from_mode(0o755)).expect("chmod");

        let entries = backend().list(temp.path()).expect("listing");

        assert_eq!(entries.len(), 3);
        let visible = entry(&entries, "visible.txt");
        assert_eq!(visible.kind(), Some(FileKind::Regular));
        assert_eq!(visible.path, temp.path().join("visible.txt"));
        assert_eq!(
            visible.metadata.as_ref().expect("metadata").size,
            5,
            "size of visible.txt"
        );
        assert!(!visible.is_directory());
        assert!(
            visible
                .metadata
                .as_ref()
                .expect("metadata")
                .modified
                .is_some()
        );

        let hidden = entry(&entries, ".hidden");
        assert_eq!(hidden.kind(), Some(FileKind::Regular));

        let executable = entry(&entries, "run.sh");
        let metadata = executable.metadata.as_ref().expect("metadata");
        assert!(metadata.is_executable());
        assert_eq!(metadata.permissions, 0o755);
    }

    #[test]
    fn directories_are_flagged_for_navigation() {
        let temp = tempfile::tempdir().expect("temp dir");
        fs::create_dir(temp.path().join("subdir")).expect("subdir");

        let entries = backend().list(temp.path()).expect("listing");
        let directory = entry(&entries, "subdir");

        assert_eq!(directory.kind(), Some(FileKind::Directory));
        assert!(directory.is_directory());
        assert_eq!(
            directory.metadata.as_ref().expect("metadata").permissions & 0o700,
            0o700
        );
    }

    #[test]
    fn symlink_to_directory_is_a_link_that_can_be_entered() {
        let temp = tempfile::tempdir().expect("temp dir");
        fs::create_dir(temp.path().join("target")).expect("target");
        symlink("target", temp.path().join("link")).expect("symlink");

        let entries = backend().list(temp.path()).expect("listing");
        let link = entry(&entries, "link");
        let metadata = link.metadata.as_ref().expect("metadata");

        assert_eq!(metadata.kind, FileKind::Symlink);
        assert!(metadata.target_is_directory);
        assert!(link.is_directory());
        assert_eq!(metadata.link_target, Some(PathBuf::from("target")));
        assert!(!metadata.is_executable());
    }

    #[test]
    fn broken_symlink_stays_visible_without_a_target_type() {
        let temp = tempfile::tempdir().expect("temp dir");
        symlink("missing", temp.path().join("broken")).expect("symlink");

        let entries = backend().list(temp.path()).expect("listing");
        let broken = entry(&entries, "broken");
        let metadata = broken.metadata.as_ref().expect("metadata");

        assert_eq!(metadata.kind, FileKind::Symlink);
        assert!(!metadata.target_is_directory);
        assert!(!broken.is_directory());
        assert_eq!(metadata.link_target, Some(PathBuf::from("missing")));
    }

    #[test]
    fn non_utf8_names_survive_listing() {
        let temp = tempfile::tempdir().expect("temp dir");
        let name = OsString::from_vec(b"data-\xff.bin".to_vec());
        File::create(temp.path().join(&name)).expect("file");

        let entries = backend().list(temp.path()).expect("listing");
        let raw = entries
            .iter()
            .find(|entry| entry.name == name)
            .expect("raw entry");

        assert_eq!(raw.path, temp.path().join(&name));
        assert!(raw.display_name().starts_with("data-"));
        assert_eq!(raw.kind(), Some(FileKind::Regular));
    }

    #[test]
    fn deep_paths_survive_listing_and_rename() {
        let temp = tempfile::tempdir().expect("temp dir");
        let mut directory = temp.path().to_path_buf();
        for index in 0..24 {
            directory.push(format!("d{index}-{}", "x".repeat(125)));
            fs::create_dir(&directory).expect("create deep component");
        }
        let source = directory.join("before.txt");
        fs::write(&source, b"payload").expect("deep file");
        assert!(source.as_os_str().len() > 3_000);

        let listed = backend().list(&directory).expect("list deep directory");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].path, source);

        let renamed = backend()
            .rename(&source, OsStr::new("after.txt"), false)
            .expect("rename deep file");
        assert_eq!(renamed, directory.join("after.txt"));
        assert_eq!(fs::read(renamed).expect("read renamed file"), b"payload");
    }

    #[test]
    fn stat_reads_a_single_entry_and_keeps_the_link_target() {
        let temp = tempfile::tempdir().expect("temp dir");
        fs::write(temp.path().join("file.txt"), b"abc").expect("file");
        symlink("file.txt", temp.path().join("link")).expect("symlink");

        let entry = backend().stat(&temp.path().join("link")).expect("stat");
        let metadata = entry.metadata.as_ref().expect("metadata");

        assert_eq!(entry.name, OsString::from("link"));
        assert_eq!(metadata.kind, FileKind::Symlink);
        assert_eq!(metadata.link_target, Some(PathBuf::from("file.txt")));
        assert_eq!(metadata.size, "file.txt".len() as u64);
    }

    #[test]
    fn missing_path_reports_the_path_and_cause() {
        let temp = tempfile::tempdir().expect("temp dir");
        let missing = temp.path().join("missing");

        let error = backend().stat(&missing).expect_err("stat must fail");

        match error {
            CoreError::Io { path, source } => {
                assert_eq!(path, missing);
                assert_eq!(source.kind(), io::ErrorKind::NotFound);
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn listing_a_file_reports_the_path() {
        let temp = tempfile::tempdir().expect("temp dir");
        let file = temp.path().join("file.txt");
        fs::write(&file, b"x").expect("file");

        let error = backend().list(&file).expect_err("listing must fail");

        match error {
            CoreError::Io { path, .. } => assert_eq!(path, file),
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn unreadable_directory_reports_the_path() {
        let temp = tempfile::tempdir().expect("temp dir");
        let locked = temp.path().join("locked");
        fs::create_dir(&locked).expect("locked dir");
        fs::set_permissions(&locked, Permissions::from_mode(0o000)).expect("chmod");

        // Running with CAP_DAC_OVERRIDE (for example as root) bypasses the
        // permission check; in that case the scenario cannot be simulated.
        if fs::read_dir(&locked).is_ok() {
            fs::set_permissions(&locked, Permissions::from_mode(0o700)).expect("restore");
            return;
        }

        let error = backend().list(&locked).expect_err("listing must fail");
        fs::set_permissions(&locked, Permissions::from_mode(0o700)).expect("restore");

        match error {
            CoreError::Io { path, source } => {
                assert_eq!(path, locked);
                assert_eq!(source.kind(), io::ErrorKind::PermissionDenied);
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn create_dir_makes_one_directory_and_returns_its_path() {
        let temp = tempfile::tempdir().expect("temp dir");

        let path = backend()
            .create_dir(temp.path(), OsStr::new("new dir"))
            .expect("create dir");

        assert_eq!(path, temp.path().join("new dir"));
        assert!(path.is_dir());
        assert_eq!(
            fs::read_dir(temp.path()).expect("listing").count(),
            1,
            "only the new directory exists"
        );
    }

    #[test]
    fn create_file_makes_an_empty_file_and_returns_its_path() {
        let temp = tempfile::tempdir().expect("temp dir");

        let path = backend()
            .create_file(temp.path(), OsStr::new("empty.txt"))
            .expect("create file");

        assert_eq!(path, temp.path().join("empty.txt"));
        assert!(path.is_file());
        assert_eq!(fs::read(&path).expect("read"), b"");
    }

    #[test]
    fn create_file_never_overwrites_an_existing_file() {
        let temp = tempfile::tempdir().expect("temp dir");
        let existing = temp.path().join("keep.txt");
        fs::write(&existing, b"important").expect("existing file");

        let error = backend()
            .create_file(temp.path(), OsStr::new("keep.txt"))
            .expect_err("existing target must fail");

        match error {
            CoreError::Io { path, source } => {
                assert_eq!(path, existing);
                assert_eq!(source.kind(), io::ErrorKind::AlreadyExists);
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert_eq!(fs::read(&existing).expect("read"), b"important");
    }

    #[test]
    fn read_file_returns_exact_bytes_and_reports_missing_path() {
        let temp = tempfile::tempdir().expect("temp dir");
        let file = temp.path().join("data.bin");
        fs::write(&file, [0u8, 1, 2, 255]).expect("file");

        assert_eq!(
            backend().read_file(&file).expect("read"),
            vec![0, 1, 2, 255]
        );

        let missing = temp.path().join("missing.bin");
        match backend()
            .read_file(&missing)
            .expect_err("missing must fail")
        {
            CoreError::Io { path, source } => {
                assert_eq!(path, missing);
                assert_eq!(source.kind(), io::ErrorKind::NotFound);
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn write_file_creates_and_replaces_through_a_temporary_sibling() {
        let temp = tempfile::tempdir().expect("temp dir");
        let path = backend()
            .write_file(temp.path(), OsStr::new("note.txt"), b"first", false)
            .expect("write new");
        assert_eq!(path, temp.path().join("note.txt"));
        assert_eq!(fs::read(&path).expect("read"), b"first");

        let error = backend()
            .write_file(temp.path(), OsStr::new("note.txt"), b"second", false)
            .expect_err("existing target must fail");
        match error {
            CoreError::Io {
                path: failed,
                source,
            } => {
                assert_eq!(failed, path);
                assert_eq!(source.kind(), io::ErrorKind::AlreadyExists);
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert_eq!(fs::read(&path).expect("read"), b"first");

        backend()
            .write_file(temp.path(), OsStr::new("note.txt"), b"second", true)
            .expect("replace");
        assert_eq!(fs::read(&path).expect("read"), b"second");
        assert_eq!(
            fs::read_dir(temp.path()).expect("listing").count(),
            1,
            "no temporary files may remain"
        );
    }

    #[test]
    fn write_file_failure_keeps_the_existing_target_and_cleans_up() {
        let temp = tempfile::tempdir().expect("temp dir");
        let target = temp.path().join("target");
        fs::create_dir(&target).expect("existing directory target");

        // Replacing a directory with a file must fail at the atomic install.
        assert!(
            backend()
                .write_file(temp.path(), OsStr::new("target"), b"data", true)
                .is_err()
        );
        assert!(target.is_dir(), "original target must stay untouched");
        assert_eq!(
            fs::read_dir(temp.path()).expect("listing").count(),
            1,
            "temporary file must be removed"
        );
    }

    #[test]
    fn write_file_refuses_invalid_names() {
        let temp = tempfile::tempdir().expect("temp dir");

        for name in ["", ".", "..", "a/b", "bad\0name"] {
            let error = backend()
                .write_file(temp.path(), OsStr::new(name), b"x", true)
                .expect_err("invalid name must fail");
            assert!(
                matches!(error, CoreError::Refused { .. }),
                "name {name:?}: unexpected error {error:?}"
            );
        }
        assert_eq!(fs::read_dir(temp.path()).expect("listing").count(), 0);
    }

    #[test]
    fn create_dir_refuses_an_existing_target() {
        let temp = tempfile::tempdir().expect("temp dir");
        fs::create_dir(temp.path().join("taken")).expect("existing dir");

        let error = backend()
            .create_dir(temp.path(), OsStr::new("taken"))
            .expect_err("existing target must fail");

        match error {
            CoreError::Io { path, source } => {
                assert_eq!(path, temp.path().join("taken"));
                assert_eq!(source.kind(), io::ErrorKind::AlreadyExists);
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn invalid_names_are_refused_before_any_write() {
        let temp = tempfile::tempdir().expect("temp dir");

        for name in ["", ".", "..", "sub/file", "bad\0name"] {
            let error = backend()
                .create_file(temp.path(), OsStr::new(name))
                .expect_err("invalid name must fail");
            assert!(
                matches!(error, CoreError::Refused { .. }),
                "name {name:?}: unexpected error {error:?}"
            );
            let error = backend()
                .create_dir(temp.path(), OsStr::new(name))
                .expect_err("invalid name must fail");
            assert!(
                matches!(error, CoreError::Refused { .. }),
                "name {name:?}: unexpected error {error:?}"
            );
        }

        assert_eq!(
            fs::read_dir(temp.path()).expect("listing").count(),
            0,
            "invalid names must not create anything"
        );
    }

    #[test]
    fn missing_write_permission_reports_the_target_path() {
        let temp = tempfile::tempdir().expect("temp dir");
        let locked = temp.path().join("locked");
        fs::create_dir(&locked).expect("locked dir");
        fs::set_permissions(&locked, Permissions::from_mode(0o500)).expect("chmod");

        // CAP_DAC_OVERRIDE (for example as root) bypasses the check.
        if fs::write(locked.join("probe"), b"").is_ok() {
            fs::set_permissions(&locked, Permissions::from_mode(0o700)).expect("restore");
            return;
        }

        let error = backend()
            .create_file(&locked, OsStr::new("denied.txt"))
            .expect_err("write must fail");
        fs::set_permissions(&locked, Permissions::from_mode(0o700)).expect("restore");

        match error {
            CoreError::Io { path, source } => {
                assert_eq!(path, locked.join("denied.txt"));
                assert_eq!(source.kind(), io::ErrorKind::PermissionDenied);
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn rename_moves_a_file_and_keeps_its_content() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("old.txt");
        fs::write(&source, b"content").expect("source");

        let target = backend()
            .rename(&source, OsStr::new("new.txt"), false)
            .expect("rename");

        assert_eq!(target, temp.path().join("new.txt"));
        assert!(!source.exists());
        assert_eq!(fs::read(&target).expect("read"), b"content");
    }

    #[test]
    fn rename_works_for_directories_and_their_contents() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("old-dir");
        fs::create_dir(&source).expect("source dir");
        fs::write(source.join("inside.txt"), b"x").expect("inside");

        let target = backend()
            .rename(&source, OsStr::new("new-dir"), false)
            .expect("rename");

        assert_eq!(target, temp.path().join("new-dir"));
        assert!(!source.exists());
        assert_eq!(fs::read(target.join("inside.txt")).expect("read"), b"x");
    }

    #[test]
    fn rename_without_replace_refuses_an_existing_target() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source.txt");
        let target = temp.path().join("target.txt");
        fs::write(&source, b"source").expect("source");
        fs::write(&target, b"target").expect("target");

        let error = backend()
            .rename(&source, OsStr::new("target.txt"), false)
            .expect_err("existing target must fail");

        match error {
            CoreError::Io {
                path,
                source: cause,
            } => {
                assert_eq!(path, source);
                assert_eq!(cause.kind(), io::ErrorKind::AlreadyExists, "error: {cause}");
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert_eq!(fs::read(&source).expect("source read"), b"source");
        assert_eq!(fs::read(&target).expect("target read"), b"target");
    }

    #[test]
    fn replace_rename_overwrites_only_after_explicit_request() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source.txt");
        let target = temp.path().join("target.txt");
        fs::write(&source, b"source").expect("source");
        fs::write(&target, b"target").expect("target");

        let new_path = backend()
            .rename(&source, OsStr::new("target.txt"), true)
            .expect("replace rename");

        assert_eq!(new_path, target);
        assert!(!source.exists());
        assert_eq!(fs::read(&target).expect("read"), b"source");
    }

    #[test]
    fn renaming_to_the_same_name_is_a_no_op() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("same.txt");
        fs::write(&source, b"same").expect("source");

        let target = backend()
            .rename(&source, OsStr::new("same.txt"), false)
            .expect("same name");

        assert_eq!(target, source);
        assert_eq!(fs::read(&source).expect("read"), b"same");
    }

    #[test]
    fn rename_refuses_invalid_names_and_a_missing_source() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source.txt");
        fs::write(&source, b"x").expect("source");

        for name in ["", ".", "..", "sub/file", "bad\0name"] {
            let error = backend()
                .rename(&source, OsStr::new(name), false)
                .expect_err("invalid name must fail");
            assert!(
                matches!(error, CoreError::Refused { .. }),
                "name {name:?}: unexpected error {error:?}"
            );
        }
        assert!(source.exists(), "invalid names must keep the source");

        let missing = temp.path().join("missing.txt");
        let error = backend()
            .rename(&missing, OsStr::new("other.txt"), false)
            .expect_err("missing source must fail");
        assert!(matches!(error, CoreError::Io { .. }));
    }

    #[test]
    fn rename_without_write_permission_reports_the_source() {
        let temp = tempfile::tempdir().expect("temp dir");
        let locked = temp.path().join("locked");
        fs::create_dir(&locked).expect("locked dir");
        let source = locked.join("source.txt");
        fs::write(&source, b"x").expect("source");
        fs::set_permissions(&locked, Permissions::from_mode(0o500)).expect("chmod");

        // CAP_DAC_OVERRIDE (for example as root) bypasses the check.
        if fs::rename(&source, locked.join("probe.txt")).is_ok() {
            fs::rename(locked.join("probe.txt"), &source).expect("restore name");
            fs::set_permissions(&locked, Permissions::from_mode(0o700)).expect("restore");
            return;
        }

        let error = backend()
            .rename(&source, OsStr::new("other.txt"), false)
            .expect_err("rename must fail");
        fs::set_permissions(&locked, Permissions::from_mode(0o700)).expect("restore");

        match error {
            CoreError::Io {
                path,
                source: cause,
            } => {
                assert_eq!(path, source);
                assert_eq!(cause.kind(), io::ErrorKind::PermissionDenied);
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert!(source.exists(), "failed rename must keep the source");
    }

    fn fixed_time() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_600_000_000)
    }

    fn set_mtime(path: &Path, time: SystemTime) {
        let file = fs::OpenOptions::new()
            .write(true)
            .open(path)
            .or_else(|_| File::open(path))
            .expect("open for times");
        file.set_times(FileTimes::new().set_modified(time))
            .expect("set times");
    }

    fn no_temp_leftovers(directory: &Path) {
        let leftovers: Vec<String> = fs::read_dir(directory)
            .expect("listing")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(".rcommander_copy_tmp_"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "temporary copy entries left behind: {leftovers:?}"
        );
    }

    #[test]
    fn copy_regular_file_preserves_content_permissions_and_times() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source.bin");
        fs::write(&source, b"payload").expect("source");
        fs::set_permissions(&source, Permissions::from_mode(0o751)).expect("chmod");
        let modified = fixed_time();
        set_mtime(&source, modified);

        let target = backend()
            .copy(&source, temp.path(), OsStr::new("copy.bin"), false)
            .expect("copy");

        assert_eq!(target, temp.path().join("copy.bin"));
        assert!(source.exists(), "source must stay in place");
        assert_eq!(fs::read(&target).expect("read"), b"payload");
        let metadata = fs::metadata(&target).expect("metadata");
        assert_eq!(metadata.permissions().mode() & 0o7777, 0o751);
        assert_eq!(metadata.modified().expect("modified"), modified);
        assert_eq!(
            fs::read_dir(temp.path()).expect("listing").count(),
            2,
            "only source and copy exist"
        );
        no_temp_leftovers(temp.path());
    }

    #[test]
    fn copy_refuses_existing_target_without_replace_and_keeps_it() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source.txt");
        let target = temp.path().join("target.txt");
        fs::write(&source, b"source").expect("source");
        fs::write(&target, b"keep").expect("target");

        let error = backend()
            .copy(&source, temp.path(), OsStr::new("target.txt"), false)
            .expect_err("existing target must fail");

        match error {
            CoreError::Io { path, source } => {
                assert_eq!(path, target);
                assert_eq!(source.kind(), io::ErrorKind::AlreadyExists);
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert_eq!(fs::read(&source).expect("source read"), b"source");
        assert_eq!(fs::read(&target).expect("target read"), b"keep");
        no_temp_leftovers(temp.path());
    }

    #[test]
    fn copy_with_replace_overwrites_only_after_confirmation() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source.txt");
        let target = temp.path().join("target.txt");
        fs::write(&source, b"new").expect("source");
        fs::write(&target, b"old").expect("target");

        let path = backend()
            .copy(&source, temp.path(), OsStr::new("target.txt"), true)
            .expect("replace copy");

        assert_eq!(path, target);
        assert_eq!(fs::read(&source).expect("source read"), b"new");
        assert_eq!(fs::read(&target).expect("target read"), b"new");
        no_temp_leftovers(temp.path());
    }

    #[test]
    fn copy_directory_recursively_preserves_structure_permissions_and_times() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("tree");
        fs::create_dir(&source).expect("source dir");
        fs::write(source.join("a.txt"), b"alpha").expect("a");
        let nested = source.join("sub");
        fs::create_dir(&nested).expect("nested");
        fs::write(nested.join("run.sh"), b"#!/bin/sh\n").expect("run");
        symlink("../a.txt", nested.join("link")).expect("symlink");

        let file_time = fixed_time();
        let dir_time = fixed_time() + Duration::from_secs(60);
        fs::set_permissions(source.join("a.txt"), Permissions::from_mode(0o640)).expect("chmod a");
        fs::set_permissions(nested.join("run.sh"), Permissions::from_mode(0o755))
            .expect("chmod run");
        set_mtime(&source.join("a.txt"), file_time);
        set_mtime(&nested.join("run.sh"), file_time);
        set_mtime(&nested, dir_time);
        fs::set_permissions(&nested, Permissions::from_mode(0o750)).expect("chmod nested");
        set_mtime(&source, dir_time);
        fs::set_permissions(&source, Permissions::from_mode(0o750)).expect("chmod tree");

        let target = backend()
            .copy(&source, temp.path(), OsStr::new("copy"), false)
            .expect("copy directory");

        assert_eq!(target, temp.path().join("copy"));
        assert_eq!(fs::read(target.join("a.txt")).expect("read a"), b"alpha");
        assert_eq!(
            fs::read(target.join("sub").join("run.sh")).expect("read run"),
            b"#!/bin/sh\n"
        );
        assert_eq!(
            fs::metadata(target.join("a.txt"))
                .expect("metadata")
                .permissions()
                .mode()
                & 0o7777,
            0o640
        );
        assert_eq!(
            fs::metadata(target.join("sub").join("run.sh"))
                .expect("metadata")
                .permissions()
                .mode()
                & 0o7777,
            0o755
        );
        assert_eq!(
            fs::metadata(target.join("a.txt"))
                .expect("metadata")
                .modified()
                .expect("modified"),
            file_time
        );
        let target_tree = fs::metadata(&target).expect("tree metadata");
        assert_eq!(target_tree.permissions().mode() & 0o7777, 0o750);
        assert_eq!(target_tree.modified().expect("modified"), dir_time);
        let link_path = target.join("sub").join("link");
        let link_metadata = fs::symlink_metadata(&link_path).expect("link metadata");
        assert!(link_metadata.file_type().is_symlink());
        assert_eq!(
            fs::read_link(&link_path).expect("link target"),
            PathBuf::from("../a.txt")
        );
        assert!(source.exists(), "source tree must stay in place");
        no_temp_leftovers(temp.path());
    }

    #[test]
    fn copy_symlink_copies_the_link_not_its_target() {
        let temp = tempfile::tempdir().expect("temp dir");
        fs::write(temp.path().join("target.txt"), b"original").expect("target");
        let link = temp.path().join("link");
        symlink("target.txt", &link).expect("symlink");

        let target = backend()
            .copy(&link, temp.path(), OsStr::new("copy-link"), false)
            .expect("copy symlink");

        let metadata = fs::symlink_metadata(&target).expect("metadata");
        assert!(metadata.file_type().is_symlink());
        assert_eq!(
            fs::read_link(&target).expect("link target"),
            PathBuf::from("target.txt")
        );
        assert_eq!(fs::read(&link).expect("read through link"), b"original");

        let broken = temp.path().join("broken");
        symlink("missing", &broken).expect("broken symlink");
        let broken_copy = backend()
            .copy(&broken, temp.path(), OsStr::new("broken-copy"), false)
            .expect("copy broken symlink");
        assert!(
            fs::symlink_metadata(&broken_copy)
                .expect("metadata")
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            fs::read_link(&broken_copy).expect("link target"),
            PathBuf::from("missing")
        );
        no_temp_leftovers(temp.path());
    }

    #[test]
    fn copy_directory_into_itself_is_refused_before_writing() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("dir");
        fs::create_dir(&source).expect("dir");
        fs::write(source.join("file.txt"), b"x").expect("file");
        let nested = source.join("sub");
        fs::create_dir(&nested).expect("nested");

        let error = backend()
            .copy(&source, &source, OsStr::new("inside"), false)
            .expect_err("copy into direct child must fail");
        assert!(matches!(error, CoreError::Refused { .. }));
        assert!(!source.join("inside").exists());

        let error = backend()
            .copy(&source, &nested, OsStr::new("inside"), false)
            .expect_err("copy into nested child must fail");
        assert!(matches!(error, CoreError::Refused { .. }));
        assert!(!nested.join("inside").exists());

        let error = backend()
            .copy(&source, temp.path(), OsStr::new("dir"), false)
            .expect_err("copy onto itself must fail");
        assert!(matches!(error, CoreError::Refused { .. }));
        no_temp_leftovers(temp.path());
        assert_eq!(
            fs::read_dir(&source).expect("listing").count(),
            2,
            "source directory is unchanged"
        );
    }

    #[test]
    fn copy_missing_source_reports_its_path() {
        let temp = tempfile::tempdir().expect("temp dir");
        let missing = temp.path().join("missing.txt");

        let error = backend()
            .copy(&missing, temp.path(), OsStr::new("copy.txt"), false)
            .expect_err("missing source must fail");

        match error {
            CoreError::Io { path, source } => {
                assert_eq!(path, missing);
                assert_eq!(source.kind(), io::ErrorKind::NotFound);
            }
            other => panic!("unexpected error: {other:?}"),
        }
        no_temp_leftovers(temp.path());
    }

    #[test]
    fn copy_invalid_name_is_refused_before_any_write() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source.txt");
        fs::write(&source, b"x").expect("source");

        for name in ["", ".", "..", "sub/file", "bad\0name"] {
            let error = backend()
                .copy(&source, temp.path(), OsStr::new(name), false)
                .expect_err("invalid name must fail");
            assert!(
                matches!(error, CoreError::Refused { .. }),
                "name {name:?}: unexpected error {error:?}"
            );
        }
        assert_eq!(
            fs::read_dir(temp.path()).expect("listing").count(),
            1,
            "only the source exists"
        );
    }

    #[test]
    fn copy_failure_during_directory_leaves_no_target_or_temp() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("tree");
        fs::create_dir(&source).expect("tree");
        fs::write(source.join("good.txt"), b"ok").expect("good");
        let locked = source.join("locked.txt");
        fs::write(&locked, b"secret").expect("locked");
        fs::set_permissions(&locked, Permissions::from_mode(0o000)).expect("chmod locked");

        if fs::read(&locked).is_ok() {
            fs::set_permissions(&locked, Permissions::from_mode(0o600)).expect("restore");
            return;
        }

        let error = backend()
            .copy(&source, temp.path(), OsStr::new("copy"), false)
            .expect_err("unreadable entry must fail the directory copy");
        fs::set_permissions(&locked, Permissions::from_mode(0o600)).expect("restore");

        assert!(matches!(error, CoreError::Io { .. }), "error: {error:?}");
        assert!(
            !temp.path().join("copy").exists(),
            "failed copy must not appear"
        );
        assert_eq!(fs::read(source.join("good.txt")).expect("good"), b"ok");
        no_temp_leftovers(temp.path());
    }

    #[test]
    fn copy_failure_preserves_existing_target_and_cleans_temp_file() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source.txt");
        let target = temp.path().join("target.txt");
        fs::write(&source, b"new").expect("source");
        fs::write(&target, b"old").expect("target");
        fs::set_permissions(&source, Permissions::from_mode(0o000)).expect("chmod source");

        if fs::read(&source).is_ok() {
            fs::set_permissions(&source, Permissions::from_mode(0o600)).expect("restore");
            return;
        }

        let error = backend()
            .copy(&source, temp.path(), OsStr::new("target.txt"), true)
            .expect_err("unreadable source must fail");
        fs::set_permissions(&source, Permissions::from_mode(0o600)).expect("restore");

        assert!(matches!(error, CoreError::Io { .. }), "error: {error:?}");
        assert_eq!(fs::read(&target).expect("target read"), b"old");
        assert_eq!(fs::read(&source).expect("source read"), b"new");
        no_temp_leftovers(temp.path());
    }

    #[test]
    fn replace_directory_replaces_the_whole_target_without_merging() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("new");
        let target = temp.path().join("dest");
        fs::create_dir(&source).expect("source dir");
        fs::write(source.join("new.txt"), b"new").expect("new file");
        fs::create_dir(&target).expect("target dir");
        fs::write(target.join("old.txt"), b"old").expect("old file");

        backend()
            .copy(&source, temp.path(), OsStr::new("dest"), true)
            .expect("replace directory");

        assert_eq!(fs::read(target.join("new.txt")).expect("new"), b"new");
        assert!(
            !target.join("old.txt").exists(),
            "old target must not be merged"
        );
        assert!(source.exists());
        no_temp_leftovers(temp.path());
    }

    #[test]
    fn copy_non_utf8_names_keep_their_bytes() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp
            .path()
            .join(OsString::from_vec(b"bad-\xff.txt".to_vec()));
        fs::write(&source, b"raw").expect("source");
        let new_name = OsString::from_vec(b"copy-\xfe.txt".to_vec());

        let target = backend()
            .copy(&source, temp.path(), &new_name, false)
            .expect("copy non-utf8");

        assert_eq!(target.file_name(), Some(new_name.as_os_str()));
        assert_eq!(fs::read(&target).expect("read"), b"raw");
    }

    #[test]
    fn move_renames_a_file_within_one_filesystem_and_removes_the_source() {
        let temp = tempfile::tempdir().expect("temp dir");
        let from = temp.path().join("from");
        let to = temp.path().join("to");
        fs::create_dir(&from).expect("from");
        fs::create_dir(&to).expect("to");
        let source = from.join("item.txt");
        fs::write(&source, b"payload").expect("source");

        let target = backend()
            .move_entry(&source, &to, OsStr::new("item.txt"), false)
            .expect("move");

        assert_eq!(target, to.join("item.txt"));
        assert!(!source.exists(), "source must be gone after the move");
        assert_eq!(fs::read(&target).expect("target"), b"payload");
        assert!(from.exists(), "the source directory must stay");
        assert_eq!(fs::read_dir(&from).expect("listing").count(), 0);
        no_temp_leftovers(&to);
    }

    #[test]
    fn move_directory_recursively_keeps_contents_symlinks_and_removes_source() {
        let temp = tempfile::tempdir().expect("temp dir");
        let from = temp.path().join("from");
        let to = temp.path().join("to");
        fs::create_dir(&from).expect("from");
        fs::create_dir(&to).expect("to");
        let source = from.join("tree");
        fs::create_dir(&source).expect("tree");
        fs::write(source.join("a.txt"), b"alpha").expect("a");
        let nested = source.join("sub");
        fs::create_dir(&nested).expect("nested");
        symlink("../a.txt", nested.join("link")).expect("symlink");

        let target = backend()
            .move_entry(&source, &to, OsStr::new("tree"), false)
            .expect("move dir");

        assert!(!source.exists(), "source tree must be gone");
        assert_eq!(fs::read(target.join("a.txt")).expect("a"), b"alpha");
        assert_eq!(
            fs::read_link(target.join("sub").join("link")).expect("link"),
            PathBuf::from("../a.txt")
        );
        no_temp_leftovers(&to);
    }

    #[test]
    fn move_refuses_collision_without_replace_and_keeps_both_entries() {
        let temp = tempfile::tempdir().expect("temp dir");
        let from = temp.path().join("from");
        let to = temp.path().join("to");
        fs::create_dir(&from).expect("from");
        fs::create_dir(&to).expect("to");
        let source = from.join("item.txt");
        let target = to.join("item.txt");
        fs::write(&source, b"new").expect("source");
        fs::write(&target, b"old").expect("target");

        let error = backend()
            .move_entry(&source, &to, OsStr::new("item.txt"), false)
            .expect_err("collision must fail without replace");

        match error {
            CoreError::Io { path, source } => {
                assert_eq!(path, target);
                assert_eq!(source.kind(), io::ErrorKind::AlreadyExists);
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert_eq!(fs::read(&source).expect("source"), b"new");
        assert_eq!(fs::read(&target).expect("target"), b"old");
        no_temp_leftovers(&to);

        backend()
            .move_entry(&source, &to, OsStr::new("item.txt"), true)
            .expect("confirmed replacement");
        assert!(!source.exists());
        assert_eq!(fs::read(&target).expect("target"), b"new");
        no_temp_leftovers(&to);
    }

    #[test]
    fn move_refuses_a_directory_into_itself_or_its_descendant() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("tree");
        let nested = source.join("sub");
        fs::create_dir(&source).expect("tree");
        fs::create_dir(&nested).expect("sub");
        fs::write(nested.join("keep.txt"), b"keep").expect("keep");
        let alias = temp.path().join("alias");
        symlink(&source, &alias).expect("alias");

        for parent in [&source, &nested, &alias.join("sub")] {
            let error = backend()
                .move_entry(&source, parent, OsStr::new("tree"), false)
                .expect_err("directory must not move into itself");
            assert!(
                matches!(error, CoreError::Refused { .. }),
                "parent {}: unexpected error {error:?}",
                parent.display()
            );
            assert!(source.exists(), "source must stay intact");
            assert_eq!(fs::read(nested.join("keep.txt")).expect("keep"), b"keep");
        }

        let error = backend()
            .move_entry(&source, temp.path(), OsStr::new("tree"), false)
            .expect_err("moving onto itself must be refused");
        assert!(matches!(error, CoreError::Refused { .. }));
    }

    #[test]
    fn move_refuses_invalid_names_and_a_missing_source() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source.txt");
        fs::write(&source, b"x").expect("source");

        for name in ["", ".", "..", "sub/file", "bad\0name"] {
            let error = backend()
                .move_entry(&source, temp.path(), OsStr::new(name), false)
                .expect_err("invalid name must fail");
            assert!(
                matches!(error, CoreError::Refused { .. }),
                "name {name:?}: unexpected error {error:?}"
            );
        }
        assert!(source.exists());

        let missing = temp.path().join("missing.txt");
        let error = backend()
            .move_entry(&missing, temp.path(), OsStr::new("other.txt"), false)
            .expect_err("missing source must fail");
        assert!(matches!(error, CoreError::Io { .. }));
    }

    #[test]
    fn move_non_utf8_names_keep_their_bytes() {
        let temp = tempfile::tempdir().expect("temp dir");
        let from = temp.path().join("from");
        let to = temp.path().join("to");
        fs::create_dir(&from).expect("from");
        fs::create_dir(&to).expect("to");
        let name = OsString::from_vec(b"raw-\xff.txt".to_vec());
        let source = from.join(&name);
        fs::write(&source, b"raw").expect("source");

        let target = backend()
            .move_entry(&source, &to, &name, false)
            .expect("move non-utf8");

        assert_eq!(target.file_name(), Some(name.as_os_str()));
        assert!(!source.exists());
        assert_eq!(fs::read(&target).expect("read"), b"raw");
    }

    #[test]
    fn move_across_filesystems_copies_verifies_and_then_removes_source() {
        use std::os::unix::fs::MetadataExt;

        let from = tempfile::tempdir().expect("temp dir");
        let Ok(to) = tempfile::tempdir_in("/dev/shm") else {
            return;
        };
        let from_meta = fs::metadata(from.path()).expect("from metadata");
        let to_meta = fs::metadata(to.path()).expect("to metadata");
        if from_meta.dev() == to_meta.dev() {
            return;
        }
        let source = from.path().join("cross.txt");
        fs::write(&source, b"cross-device payload").expect("source");
        fs::set_permissions(&source, Permissions::from_mode(0o640)).expect("chmod");

        let target = backend()
            .move_entry(&source, to.path(), OsStr::new("cross.txt"), false)
            .expect("cross-device move");

        assert_eq!(target, to.path().join("cross.txt"));
        assert!(
            !source.exists(),
            "source must be removed after verified copy"
        );
        assert_eq!(fs::read(&target).expect("target"), b"cross-device payload");
        let target_meta = fs::metadata(&target).expect("target metadata");
        assert_eq!(target_meta.permissions().mode() & 0o7777, 0o640);
        no_temp_leftovers(to.path());
    }

    #[test]
    fn move_refuses_a_target_that_is_the_same_entry_through_another_name() {
        let temp = tempfile::tempdir().expect("temp dir");
        let from = temp.path().join("from");
        let to = temp.path().join("to");
        fs::create_dir(&from).expect("from");
        fs::create_dir(&to).expect("to");
        let source = from.join("item.txt");
        let alias = to.join("alias.txt");
        fs::write(&source, b"payload").expect("source");
        fs::hard_link(&source, &alias).expect("hard link");

        let error = backend()
            .move_entry(&source, &to, OsStr::new("alias.txt"), true)
            .expect_err("moving onto the same entry must be refused even with replace");

        assert!(matches!(error, CoreError::Refused { .. }));
        assert_eq!(fs::read(&source).expect("source"), b"payload");
        assert_eq!(fs::read(&alias).expect("alias"), b"payload");
    }

    #[test]
    fn move_across_filesystems_copy_failure_keeps_the_source() {
        use std::os::unix::fs::MetadataExt;

        let from = tempfile::tempdir().expect("temp dir");
        let Ok(to) = tempfile::tempdir_in("/dev/shm") else {
            return;
        };
        let from_meta = fs::metadata(from.path()).expect("from metadata");
        let to_meta = fs::metadata(to.path()).expect("to metadata");
        if from_meta.dev() == to_meta.dev() {
            return;
        }
        // A socket is a special file the copier refuses to copy. It forces a
        // cross-device move to fail in the copy phase after the rename
        // attempt reported a different filesystem.
        let source = from.path().join("socket");
        let listener = std::os::unix::net::UnixListener::bind(&source).expect("socket");

        let error = backend()
            .move_entry(&source, to.path(), OsStr::new("socket"), false)
            .expect_err("special file must not be copied");

        assert!(
            matches!(error, CoreError::Refused { .. }),
            "unexpected error: {error:?}"
        );
        assert!(
            fs::symlink_metadata(&source).is_ok(),
            "source must survive a failed copy"
        );
        assert!(!to.path().join("socket").exists());
        no_temp_leftovers(to.path());
        drop(listener);
    }

    #[test]
    fn move_across_filesystems_requires_confirmation_before_replacing() {
        use std::os::unix::fs::MetadataExt;

        let from = tempfile::tempdir().expect("temp dir");
        let Ok(to) = tempfile::tempdir_in("/dev/shm") else {
            return;
        };
        let from_meta = fs::metadata(from.path()).expect("from metadata");
        let to_meta = fs::metadata(to.path()).expect("to metadata");
        if from_meta.dev() == to_meta.dev() {
            return;
        }
        let source = from.path().join("same.txt");
        let target = to.path().join("same.txt");
        fs::write(&source, b"new").expect("source");
        fs::write(&target, b"old").expect("target");

        let error = backend()
            .move_entry(&source, to.path(), OsStr::new("same.txt"), false)
            .expect_err("collision must fail without replace");
        assert!(matches!(error, CoreError::Io { .. }));
        assert_eq!(fs::read(&source).expect("source"), b"new");
        assert_eq!(fs::read(&target).expect("target"), b"old");
        no_temp_leftovers(to.path());

        backend()
            .move_entry(&source, to.path(), OsStr::new("same.txt"), true)
            .expect("confirmed replacement");
        assert!(!source.exists());
        assert_eq!(fs::read(&target).expect("target"), b"new");
        no_temp_leftovers(to.path());
    }

    #[test]
    fn move_across_filesystems_handles_a_directory_tree() {
        use std::os::unix::fs::MetadataExt;

        let from = tempfile::tempdir().expect("temp dir");
        let Ok(to) = tempfile::tempdir_in("/dev/shm") else {
            return;
        };
        let from_meta = fs::metadata(from.path()).expect("from metadata");
        let to_meta = fs::metadata(to.path()).expect("to metadata");
        if from_meta.dev() == to_meta.dev() {
            return;
        }
        let source = from.path().join("tree");
        let nested = source.join("sub");
        fs::create_dir_all(&nested).expect("tree");
        fs::write(source.join("a.txt"), b"alpha").expect("a");
        fs::write(nested.join("b.txt"), b"beta").expect("b");
        symlink("../a.txt", nested.join("link")).expect("symlink");

        let target = backend()
            .move_entry(&source, to.path(), OsStr::new("tree"), false)
            .expect("cross-device directory move");

        assert!(!source.exists(), "source tree must be removed");
        assert_eq!(fs::read(target.join("a.txt")).expect("a"), b"alpha");
        assert_eq!(
            fs::read(target.join("sub").join("b.txt")).expect("b"),
            b"beta"
        );
        assert_eq!(
            fs::read_link(target.join("sub").join("link")).expect("link"),
            PathBuf::from("../a.txt")
        );
        no_temp_leftovers(to.path());
    }

    #[test]
    fn remove_entry_deletes_a_regular_file() {
        let temp = tempfile::tempdir().expect("temp dir");
        let file = temp.path().join("gone.txt");
        fs::write(&file, b"payload").expect("file");

        backend().remove_entry(&file, false).expect("file removal");

        assert!(!file.exists());
        assert_eq!(
            fs::read_dir(temp.path()).expect("listing").count(),
            0,
            "nothing else may be removed"
        );
    }

    #[test]
    fn remove_entry_deletes_a_non_empty_directory_recursively() {
        let temp = tempfile::tempdir().expect("temp dir");
        let tree = temp.path().join("tree");
        let nested = tree.join("sub");
        fs::create_dir_all(&nested).expect("tree");
        fs::write(tree.join("a.txt"), b"alpha").expect("a");
        fs::write(nested.join("b.txt"), b"beta").expect("b");
        symlink("../a.txt", nested.join("link")).expect("symlink");

        let error = backend()
            .remove_entry(&tree, false)
            .expect_err("directory needs explicit recursive confirmation");
        assert!(matches!(error, CoreError::Refused { .. }));
        assert!(
            tree.exists(),
            "refused deletion must not touch the directory"
        );
        assert_eq!(fs::read(tree.join("a.txt")).expect("a"), b"alpha");

        backend()
            .remove_entry(&tree, true)
            .expect("recursive removal");

        assert!(!tree.exists());
        assert_eq!(fs::read_dir(temp.path()).expect("listing").count(), 0);
    }

    #[test]
    fn remove_entry_unlinks_symbolic_links_without_following_them() {
        let temp = tempfile::tempdir().expect("temp dir");
        let outside = temp.path().join("outside");
        fs::create_dir(&outside).expect("outside");
        let keep = outside.join("keep.txt");
        fs::write(&keep, b"keep").expect("keep");
        let tree = temp.path().join("tree");
        fs::create_dir(&tree).expect("tree");
        symlink(&outside, tree.join("link-to-outside")).expect("symlink in tree");
        let top_link = temp.path().join("top-link");
        symlink(&outside, &top_link).expect("top link");

        backend()
            .remove_entry(&top_link, false)
            .expect("top symlink removal");
        assert!(!top_link.exists(), "the link itself must be gone");
        assert_eq!(fs::read(&keep).expect("keep"), b"keep");

        backend()
            .remove_entry(&tree, true)
            .expect("recursive tree removal");
        assert!(!tree.exists());
        assert!(outside.exists(), "symlink target must survive");
        assert_eq!(fs::read(&keep).expect("keep"), b"keep");
    }

    #[test]
    fn remove_entry_refuses_root_and_non_entry_paths() {
        let temp = tempfile::tempdir().expect("temp dir");
        let keep = temp.path().join("keep.txt");
        fs::write(&keep, b"keep").expect("keep");

        for path in [
            Path::new(""),
            Path::new("/"),
            Path::new("."),
            Path::new(".."),
            &temp.path().join(".."),
        ] {
            let error = backend()
                .remove_entry(path, true)
                .expect_err("unsafe path must be refused");
            assert!(
                matches!(error, CoreError::Refused { .. }),
                "path {path:?}: unexpected error {error:?}"
            );
        }
        assert_eq!(fs::read(&keep).expect("keep"), b"keep");
    }

    #[test]
    fn remove_entry_reports_a_missing_target_with_its_path() {
        let temp = tempfile::tempdir().expect("temp dir");
        let missing = temp.path().join("missing.txt");

        let error = backend()
            .remove_entry(&missing, false)
            .expect_err("missing target must fail");

        match error {
            CoreError::Io { path, source } => {
                assert_eq!(path, missing);
                assert_eq!(source.kind(), io::ErrorKind::NotFound);
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn remove_entry_reports_permission_denied_with_the_exact_path() {
        let temp = tempfile::tempdir().expect("temp dir");
        let locked = temp.path().join("locked");
        fs::create_dir(&locked).expect("locked dir");
        let file = locked.join("keep.txt");
        fs::write(&file, b"keep").expect("file");
        fs::set_permissions(&locked, Permissions::from_mode(0o500)).expect("chmod");

        // CAP_DAC_OVERRIDE (for example as root) bypasses the check.
        if fs::write(locked.join("probe"), b"").is_ok() {
            fs::set_permissions(&locked, Permissions::from_mode(0o700)).expect("restore");
            return;
        }

        let error = backend()
            .remove_entry(&file, false)
            .expect_err("removal must fail");
        fs::set_permissions(&locked, Permissions::from_mode(0o700)).expect("restore");

        match error {
            CoreError::Io {
                path,
                source: cause,
            } => {
                assert_eq!(path, file);
                assert_eq!(cause.kind(), io::ErrorKind::PermissionDenied);
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert!(file.exists(), "failed removal must keep the file");
    }

    #[test]
    fn remove_entry_handles_a_non_utf8_name() {
        let temp = tempfile::tempdir().expect("temp dir");
        let name = OsString::from_vec(b"bad-\xff.bin".to_vec());
        let path = temp.path().join(&name);
        fs::write(&path, b"x").expect("non-UTF-8 file");

        backend()
            .remove_entry(&path, false)
            .expect("non-UTF-8 removal");

        assert!(!path.exists());
    }

    #[test]
    fn symlink_accepts_relative_and_absolute_targets() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("target.txt");
        fs::write(&source, b"payload").expect("target");

        let relative = backend()
            .create_symlink(
                Path::new("target.txt"),
                temp.path(),
                OsStr::new("rel"),
                false,
            )
            .expect("relative symlink");
        let absolute = backend()
            .create_symlink(&source, temp.path(), OsStr::new("abs"), false)
            .expect("absolute symlink");

        assert_eq!(relative, temp.path().join("rel"));
        assert_eq!(absolute, temp.path().join("abs"));
        assert_eq!(
            fs::read_link(&relative).expect("relative target"),
            PathBuf::from("target.txt")
        );
        assert_eq!(fs::read_link(&absolute).expect("absolute target"), source);
        assert_eq!(fs::read(&relative).expect("read through link"), b"payload");
        assert_eq!(fs::read(&absolute).expect("read through link"), b"payload");
    }

    #[test]
    fn symlink_never_overwrites_an_existing_entry_including_a_broken_link() {
        let temp = tempfile::tempdir().expect("temp dir");
        fs::write(temp.path().join("target.txt"), b"new").expect("target");
        fs::write(temp.path().join("existing.txt"), b"keep").expect("existing");
        symlink("missing", temp.path().join("broken")).expect("broken link");

        for name in ["existing.txt", "broken"] {
            let error = backend()
                .create_symlink(
                    Path::new("target.txt"),
                    temp.path(),
                    OsStr::new(name),
                    false,
                )
                .expect_err("existing path must be refused");
            match error {
                CoreError::Io { path, source } => {
                    assert_eq!(path, temp.path().join(name));
                    assert_eq!(source.kind(), io::ErrorKind::AlreadyExists);
                }
                other => panic!("unexpected error: {other:?}"),
            }
        }

        assert_eq!(
            fs::read(temp.path().join("existing.txt")).expect("existing"),
            b"keep"
        );
        assert_eq!(
            fs::read_link(temp.path().join("broken")).expect("broken target"),
            PathBuf::from("missing")
        );
    }

    #[test]
    fn dangling_symlink_requires_explicit_permission() {
        let temp = tempfile::tempdir().expect("temp dir");

        let error = backend()
            .create_symlink(
                Path::new("does-not-exist"),
                temp.path(),
                OsStr::new("broken"),
                false,
            )
            .expect_err("dangling link must be refused by default");
        assert!(
            matches!(
                &error,
                CoreError::DanglingSymlink { target } if target == Path::new("does-not-exist")
            ),
            "unexpected error: {error:?}"
        );
        assert!(!temp.path().join("broken").exists());

        let link = backend()
            .create_symlink(
                Path::new("does-not-exist"),
                temp.path(),
                OsStr::new("broken"),
                true,
            )
            .expect("allowed dangling link");
        assert_eq!(
            fs::read_link(&link).expect("link target"),
            PathBuf::from("does-not-exist")
        );
        assert!(!link.exists(), "broken link has no resolvable target");
    }

    #[test]
    fn symlink_rejects_invalid_names_and_empty_targets() {
        let temp = tempfile::tempdir().expect("temp dir");
        fs::write(temp.path().join("target.txt"), b"x").expect("target");

        for name in ["", ".", "..", "sub/link"] {
            assert!(
                backend()
                    .create_symlink(
                        Path::new("target.txt"),
                        temp.path(),
                        OsStr::new(name),
                        false
                    )
                    .is_err(),
                "name {name:?} must be rejected"
            );
        }
        let error = backend()
            .create_symlink(Path::new(""), temp.path(), OsStr::new("link"), false)
            .expect_err("empty target must be refused");
        assert!(matches!(error, CoreError::Refused { .. }));
        assert_eq!(
            fs::read_dir(temp.path()).expect("listing").count(),
            1,
            "no link may be created for invalid input"
        );
    }

    #[test]
    fn symlink_reports_permission_denied_with_the_link_path() {
        let temp = tempfile::tempdir().expect("temp dir");
        fs::write(temp.path().join("target.txt"), b"x").expect("target");
        let locked = temp.path().join("locked");
        fs::create_dir(&locked).expect("locked dir");
        fs::set_permissions(&locked, Permissions::from_mode(0o500)).expect("chmod");

        if fs::write(locked.join("probe"), b"").is_ok() {
            fs::set_permissions(&locked, Permissions::from_mode(0o700)).expect("restore");
            return;
        }

        let error = backend()
            .create_symlink(
                temp.path().join("target.txt").as_path(),
                &locked,
                OsStr::new("link"),
                false,
            )
            .expect_err("creating in a read-only directory must fail");
        fs::set_permissions(&locked, Permissions::from_mode(0o700)).expect("restore");

        match error {
            CoreError::Io { path, source } => {
                assert_eq!(path, locked.join("link"));
                assert_eq!(source.kind(), io::ErrorKind::PermissionDenied);
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert!(!locked.join("link").exists());
    }

    #[test]
    fn symlink_and_hardlink_preserve_non_utf8_names() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source.txt");
        fs::write(&source, b"data").expect("source");
        let symlink_name = OsString::from_vec(b"link-\xff".to_vec());
        let hardlink_name = OsString::from_vec(b"hard-\xfe".to_vec());

        let symlink_path = backend()
            .create_symlink(&source, temp.path(), &symlink_name, false)
            .expect("non-UTF-8 symlink");
        let hardlink_path = backend()
            .create_hardlink(&source, temp.path(), &hardlink_name)
            .expect("non-UTF-8 hard link");

        assert_eq!(symlink_path.file_name(), Some(symlink_name.as_os_str()));
        assert_eq!(hardlink_path.file_name(), Some(hardlink_name.as_os_str()));
        assert_eq!(fs::read(&symlink_path).expect("symlink content"), b"data");
        assert_eq!(
            fs::read(&hardlink_path).expect("hard link content"),
            b"data"
        );
    }

    #[test]
    fn hardlink_creates_a_second_name_for_the_same_file() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source.txt");
        let link = temp.path().join("hard.txt");
        fs::write(&source, b"payload").expect("source");

        let created = backend()
            .create_hardlink(&source, temp.path(), OsStr::new("hard.txt"))
            .expect("hard link");

        assert_eq!(created, link);
        let source_meta = fs::metadata(&source).expect("source metadata");
        let link_meta = fs::metadata(&link).expect("link metadata");
        assert_eq!(source_meta.dev(), link_meta.dev());
        assert_eq!(source_meta.ino(), link_meta.ino());
        assert_eq!(source_meta.nlink(), 2);
        assert_eq!(fs::read(&link).expect("link content"), b"payload");
    }

    #[test]
    fn hardlink_refuses_a_directory_before_writing() {
        let temp = tempfile::tempdir().expect("temp dir");
        let directory = temp.path().join("tree");
        fs::create_dir(&directory).expect("directory");

        let error = backend()
            .create_hardlink(&directory, temp.path(), OsStr::new("hard"))
            .expect_err("directory hard link must be refused");

        match error {
            CoreError::Refused { reason } => {
                assert!(reason.contains("directory"), "reason: {reason}");
                assert!(
                    reason.contains(&directory.display().to_string()),
                    "reason: {reason}"
                );
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert!(!temp.path().join("hard").exists());
    }

    #[test]
    fn hardlink_never_overwrites_an_existing_entry() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source.txt");
        let existing = temp.path().join("existing.txt");
        fs::write(&source, b"new").expect("source");
        fs::write(&existing, b"keep").expect("existing");

        let error = backend()
            .create_hardlink(&source, temp.path(), OsStr::new("existing.txt"))
            .expect_err("existing target must be refused");

        match error {
            CoreError::Io { path, source } => {
                assert_eq!(path, existing);
                assert_eq!(source.kind(), io::ErrorKind::AlreadyExists);
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert_eq!(fs::read(&existing).expect("existing"), b"keep");
        assert_eq!(fs::metadata(&source).expect("meta").nlink(), 1);
    }

    #[test]
    fn hardlink_rejects_missing_source_and_invalid_names() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source.txt");
        fs::write(&source, b"x").expect("source");

        let missing = temp.path().join("missing.txt");
        let error = backend()
            .create_hardlink(&missing, temp.path(), OsStr::new("link"))
            .expect_err("missing source must fail");
        match error {
            CoreError::Io { path, source } => {
                assert_eq!(path, missing);
                assert_eq!(source.kind(), io::ErrorKind::NotFound);
            }
            other => panic!("unexpected error: {other:?}"),
        }

        for name in ["", ".", "..", "sub/link"] {
            assert!(
                backend()
                    .create_hardlink(&source, temp.path(), OsStr::new(name))
                    .is_err(),
                "name {name:?} must be rejected"
            );
        }
        assert_eq!(fs::read_dir(temp.path()).expect("listing").count(), 1);
    }

    #[test]
    fn hardlink_across_filesystems_reports_a_clear_refusal() {
        use std::os::unix::fs::MetadataExt;

        let from = tempfile::tempdir().expect("temp dir");
        let Ok(to) = tempfile::tempdir_in("/dev/shm") else {
            return;
        };
        let from_meta = fs::metadata(from.path()).expect("from metadata");
        let to_meta = fs::metadata(to.path()).expect("to metadata");
        if from_meta.dev() == to_meta.dev() {
            return;
        }
        let source = from.path().join("source.txt");
        fs::write(&source, b"cross").expect("source");

        let error = backend()
            .create_hardlink(&source, to.path(), OsStr::new("hard.txt"))
            .expect_err("hard link across filesystems must fail");

        match error {
            CoreError::Refused { reason } => {
                assert!(reason.contains("cross filesystems"), "reason: {reason}");
                assert!(reason.contains("source.txt"), "reason: {reason}");
                assert!(reason.contains("hard.txt"), "reason: {reason}");
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert!(!to.path().join("hard.txt").exists());
    }

    #[test]
    fn hardlink_reports_permission_denied_with_the_link_path() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source.txt");
        fs::write(&source, b"x").expect("source");
        let locked = temp.path().join("locked");
        fs::create_dir(&locked).expect("locked dir");
        fs::set_permissions(&locked, Permissions::from_mode(0o500)).expect("chmod");

        if fs::write(locked.join("probe"), b"").is_ok() {
            fs::set_permissions(&locked, Permissions::from_mode(0o700)).expect("restore");
            return;
        }

        let error = backend()
            .create_hardlink(&source, &locked, OsStr::new("hard.txt"))
            .expect_err("creating in a read-only directory must fail");
        fs::set_permissions(&locked, Permissions::from_mode(0o700)).expect("restore");

        match error {
            CoreError::Io { path, source } => {
                assert_eq!(path, locked.join("hard.txt"));
                assert_eq!(source.kind(), io::ErrorKind::PermissionDenied);
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert!(!locked.join("hard.txt").exists());
    }

    #[test]
    fn chmod_changes_file_and_directory_permissions() {
        let temp = tempfile::tempdir().expect("temp dir");
        let file = temp.path().join("file.txt");
        let directory = temp.path().join("tree");
        fs::write(&file, b"x").expect("file");
        fs::create_dir(&directory).expect("dir");

        backend().chmod(&file, 0o640).expect("chmod file");
        backend().chmod(&directory, 0o750).expect("chmod dir");

        assert_eq!(
            fs::metadata(&file).expect("file meta").permissions().mode() & 0o7777,
            0o640
        );
        assert_eq!(
            fs::metadata(&directory)
                .expect("dir meta")
                .permissions()
                .mode()
                & 0o7777,
            0o750
        );
    }

    #[test]
    fn chmod_accepts_zero_and_refuses_modes_above_7777() {
        let temp = tempfile::tempdir().expect("temp dir");
        let file = temp.path().join("file.txt");
        fs::write(&file, b"x").expect("file");
        fs::set_permissions(&file, Permissions::from_mode(0o644)).expect("initial mode");

        let error = backend()
            .chmod(&file, 0o10000)
            .expect_err("out-of-range mode must be refused");
        assert!(
            matches!(error, CoreError::Refused { .. }),
            "error: {error:?}"
        );
        assert_eq!(
            fs::metadata(&file).expect("meta").permissions().mode() & 0o7777,
            0o644,
            "invalid mode must not change permissions"
        );

        backend().chmod(&file, 0o000).expect("zero mode");
        assert_eq!(
            fs::metadata(&file).expect("meta").permissions().mode() & 0o7777,
            0o000
        );
        backend().chmod(&file, 0o644).expect("restore");
    }

    #[test]
    fn chmod_reports_missing_path_with_exact_path() {
        let temp = tempfile::tempdir().expect("temp dir");
        let missing = temp.path().join("missing.txt");

        let error = backend()
            .chmod(&missing, 0o644)
            .expect_err("missing path must fail");
        match error {
            CoreError::Io { path, source } => {
                assert_eq!(path, missing);
                assert_eq!(source.kind(), io::ErrorKind::NotFound);
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn chmod_on_symlink_changes_the_target_not_the_link() {
        let temp = tempfile::tempdir().expect("temp dir");
        let target = temp.path().join("target.txt");
        let link = temp.path().join("alias");
        fs::write(&target, b"data").expect("target");
        fs::set_permissions(&target, Permissions::from_mode(0o644)).expect("initial mode");
        symlink("target.txt", &link).expect("symlink");

        backend().chmod(&link, 0o600).expect("chmod through link");

        assert_eq!(
            fs::metadata(&target)
                .expect("target meta")
                .permissions()
                .mode()
                & 0o7777,
            0o600
        );
        let link_meta = fs::symlink_metadata(&link).expect("link meta");
        assert!(link_meta.file_type().is_symlink());
        assert_eq!(
            fs::read_link(&link).expect("link target"),
            PathBuf::from("target.txt")
        );
    }

    #[test]
    fn chmod_on_dangling_symlink_follows_and_fails() {
        let temp = tempfile::tempdir().expect("temp dir");
        let link = temp.path().join("broken");
        symlink("missing.txt", &link).expect("symlink");

        let error = backend()
            .chmod(&link, 0o600)
            .expect_err("dangling link target does not exist");
        match error {
            CoreError::Io { path, source } => {
                assert_eq!(path, link);
                assert_eq!(source.kind(), io::ErrorKind::NotFound);
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn chown_accepts_current_owner_and_reports_missing_path() {
        let temp = tempfile::tempdir().expect("temp dir");
        let file = temp.path().join("file.txt");
        fs::write(&file, b"x").expect("file");
        let meta = fs::metadata(&file).expect("meta");
        let (uid, gid) = (meta.uid(), meta.gid());

        backend()
            .chown(&file, uid, gid)
            .expect("chown to same owner");
        let after = fs::metadata(&file).expect("meta");
        assert_eq!((after.uid(), after.gid()), (uid, gid));

        let missing = temp.path().join("missing.txt");
        let error = backend()
            .chown(&missing, uid, gid)
            .expect_err("missing path must fail");
        match error {
            CoreError::Io { path, source } => {
                assert_eq!(path, missing);
                assert_eq!(source.kind(), io::ErrorKind::NotFound);
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn chown_permission_error_reports_the_exact_path() {
        let temp = tempfile::tempdir().expect("temp dir");
        let file = temp.path().join("file.txt");
        fs::write(&file, b"x").expect("file");
        let meta = fs::metadata(&file).expect("meta");
        if meta.uid() == 0 {
            // Running as root: permission denial cannot be simulated without
            // touching system files, so skip this scenario.
            return;
        }

        let error = backend()
            .chown(&file, 0, 0)
            .expect_err("changing owner to root must be denied for an unprivileged user");
        match error {
            CoreError::Io { path, source } => {
                assert_eq!(path, file);
                assert_eq!(source.kind(), io::ErrorKind::PermissionDenied);
            }
            other => panic!("unexpected error: {other:?}"),
        }
        let after = fs::metadata(&file).expect("meta");
        assert_eq!((after.uid(), after.gid()), (meta.uid(), meta.gid()));
    }

    #[test]
    fn chown_on_symlink_follows_and_changes_target() {
        let temp = tempfile::tempdir().expect("temp dir");
        let target = temp.path().join("target.txt");
        let link = temp.path().join("alias");
        fs::write(&target, b"data").expect("target");
        symlink("target.txt", &link).expect("symlink");
        let meta = fs::metadata(&target).expect("meta");
        let (uid, gid) = (meta.uid(), meta.gid());

        backend()
            .chown(&link, uid, gid)
            .expect("chown through link");

        let after = fs::metadata(&target).expect("meta");
        assert_eq!((after.uid(), after.gid()), (uid, gid));
        assert!(
            fs::symlink_metadata(&link)
                .expect("link meta")
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            fs::read_link(&link).expect("link target"),
            PathBuf::from("target.txt")
        );
    }

    #[test]
    fn chown_on_dangling_symlink_follows_and_fails() {
        let temp = tempfile::tempdir().expect("temp dir");
        let link = temp.path().join("broken");
        symlink("missing.txt", &link).expect("symlink");
        let meta = fs::metadata(temp.path()).expect("temp metadata");

        let error = backend()
            .chown(&link, meta.uid(), meta.gid())
            .expect_err("chown follows the dangling link and fails");
        match error {
            CoreError::Io { path, source } => {
                assert_eq!(path, link);
                assert_eq!(source.kind(), io::ErrorKind::NotFound);
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn chmod_and_chown_accept_non_utf8_names() {
        let temp = tempfile::tempdir().expect("temp dir");
        let name = OsString::from_vec(b"raw-\xff.txt".to_vec());
        let path = temp.path().join(&name);
        fs::write(&path, b"x").expect("file");
        let meta = fs::metadata(&path).expect("meta");

        backend().chmod(&path, 0o600).expect("chmod non-UTF-8 path");
        backend()
            .chown(&path, meta.uid(), meta.gid())
            .expect("chown non-UTF-8 path");

        assert_eq!(
            fs::metadata(&path).expect("meta").permissions().mode() & 0o7777,
            0o600
        );
    }
}
