//! Safe local copy implementation (features 023, 041 and 049).
//!
//! A copied file never writes directly into its final target. It is first
//! written into a temporary sibling file (or directory tree for directories)
//! and only then installed with an atomic rename. A failure removes the
//! temporary data and leaves an existing target untouched.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, FileTimes, OpenOptions, Permissions};
use std::io;
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use rcommander_core::backend::validate_entry_name;
use rcommander_core::{CoreError, Result};
use rustix::fs::{CWD, RenameFlags};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Copies `source` to `parent`/`name`, returning the final target path.
///
/// With `replace == false` an existing target (including a broken symbolic
/// link) is never overwritten. With `replace == true` the caller has already
/// confirmed replacing exactly this target.
pub(crate) fn copy_entry(
    source: &Path,
    parent: &Path,
    name: &OsStr,
    replace: bool,
) -> Result<PathBuf> {
    validate_entry_name(name)?;
    let target = parent.join(name);
    let source_metadata =
        fs::symlink_metadata(source).map_err(|error| CoreError::io(source, error))?;

    if target == source {
        return Err(CoreError::Refused {
            reason: "cannot copy an entry onto itself".to_owned(),
        });
    }

    let source_is_directory = source_metadata.file_type().is_dir();
    if source_is_directory {
        if parent == source || parent.starts_with(source) {
            return Err(CoreError::Refused {
                reason: "cannot copy a directory into itself".to_owned(),
            });
        }
        // Also catch aliases through symlinks or non-normalized components.
        let canonical_source =
            fs::canonicalize(source).map_err(|error| CoreError::io(source, error))?;
        let canonical_parent =
            fs::canonicalize(parent).map_err(|error| CoreError::io(parent, error))?;
        if canonical_parent == canonical_source || canonical_parent.starts_with(&canonical_source) {
            return Err(CoreError::Refused {
                reason: "cannot copy a directory into itself".to_owned(),
            });
        }
    }

    // symlink_metadata catches an existing broken symbolic link too.
    match fs::symlink_metadata(&target) {
        Ok(_) if !replace => {
            return Err(CoreError::io(
                &target,
                io::Error::from(io::ErrorKind::AlreadyExists),
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(CoreError::io(&target, error)),
    }

    if source_is_directory {
        copy_directory(source, &source_metadata, &target, parent, replace)
    } else if source_metadata.file_type().is_symlink() {
        copy_symlink(source, &target, parent, replace)
    } else if source_metadata.file_type().is_file() {
        copy_regular_file(source, &source_metadata, &target, parent, replace)
    } else {
        Err(CoreError::Refused {
            reason: "special files cannot be copied".to_owned(),
        })
    }
}

/// Writes `content` to `parent`/`name` through a temporary sibling and an
/// atomic install. An existing target is only replaced when `replace` is true;
/// a failure removes the temporary file and keeps the original target.
pub(crate) fn write_file_content(
    parent: &Path,
    name: &OsStr,
    content: &[u8],
    replace: bool,
) -> Result<PathBuf> {
    validate_entry_name(name)?;
    let target = parent.join(name);

    // symlink_metadata catches an existing broken symbolic link too.
    match fs::symlink_metadata(&target) {
        Ok(_) if !replace => {
            return Err(CoreError::io(
                &target,
                io::Error::from(io::ErrorKind::AlreadyExists),
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(CoreError::io(&target, error)),
    }

    let (temp_path, mut temp_file) = create_temp_file(parent)?;
    let result = temp_file
        .write_all(content)
        .map_err(|error| CoreError::io(&temp_path, error));
    drop(temp_file);
    if let Err(error) = result {
        remove_temp(&temp_path);
        return Err(error);
    }

    if let Err(error) = install_temp(&temp_path, &target, replace) {
        remove_temp(&temp_path);
        return Err(error);
    }

    Ok(target)
}

fn copy_regular_file(
    source: &Path,
    source_metadata: &fs::Metadata,
    target: &Path,
    parent: &Path,
    replace: bool,
) -> Result<PathBuf> {
    let (temp_path, mut temp_file) = create_temp_file(parent)?;
    let result = (|| -> Result<()> {
        let mut source_file = File::open(source).map_err(|error| CoreError::io(source, error))?;
        io::copy(&mut source_file, &mut temp_file)
            .map_err(|error| CoreError::io(&temp_path, error))?;
        apply_file_metadata(&temp_file, &temp_path, source_metadata)?;
        Ok(())
    })();
    // Close the handle before renaming or cleaning up.
    drop(temp_file);
    if let Err(error) = result {
        remove_temp(&temp_path);
        return Err(error);
    }

    commit_staged(source, &temp_path, target, replace)?;
    Ok(target.to_path_buf())
}

fn copy_symlink(source: &Path, target: &Path, parent: &Path, replace: bool) -> Result<PathBuf> {
    let link_target = fs::read_link(source).map_err(|error| CoreError::io(source, error))?;
    let mut temp_path = None;

    for _ in 0..64 {
        let candidate = parent.join(temp_name());
        match symlink(&link_target, &candidate) {
            Ok(()) => {
                temp_path = Some(candidate);
                break;
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(CoreError::io(&candidate, error)),
        }
    }

    let Some(temp_path) = temp_path else {
        return Err(CoreError::Refused {
            reason: "could not allocate a temporary symbolic link".to_owned(),
        });
    };

    commit_staged(source, &temp_path, target, replace)?;
    Ok(target.to_path_buf())
}

fn copy_directory(
    source: &Path,
    source_metadata: &fs::Metadata,
    target: &Path,
    parent: &Path,
    replace: bool,
) -> Result<PathBuf> {
    let temp_directory = create_temp_directory(parent)?;
    let result = (|| -> Result<()> {
        copy_directory_contents(source, &temp_directory)?;
        apply_directory_metadata(&temp_directory, source_metadata)?;
        Ok(())
    })();
    if let Err(error) = result {
        remove_temp(&temp_directory);
        return Err(error);
    }

    commit_staged_directory(source, &temp_directory, target, parent, replace)?;
    Ok(target.to_path_buf())
}

fn copy_directory_contents(source: &Path, target: &Path) -> Result<()> {
    let entries = fs::read_dir(source).map_err(|error| CoreError::io(source, error))?;
    for item in entries {
        let item = item.map_err(|error| CoreError::io(source, error))?;
        let name = item.file_name();
        let source_entry = source.join(&name);
        let target_entry = target.join(&name);
        copy_new_entry(&source_entry, &target_entry)?;
    }
    Ok(())
}

/// Copies one entry to a fresh path inside an already temporary tree.
fn copy_new_entry(source: &Path, target: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(source).map_err(|error| CoreError::io(source, error))?;
    let file_type = metadata.file_type();

    if file_type.is_dir() {
        fs::create_dir(target).map_err(|error| CoreError::io(target, error))?;
        copy_directory_contents(source, target)?;
        apply_directory_metadata(target, &metadata)?;
        Ok(())
    } else if file_type.is_symlink() {
        let link_target = fs::read_link(source).map_err(|error| CoreError::io(source, error))?;
        symlink(&link_target, target).map_err(|error| CoreError::io(target, error))?;
        Ok(())
    } else if file_type.is_file() {
        let mut source_file = File::open(source).map_err(|error| CoreError::io(source, error))?;
        let mut target_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(target)
            .map_err(|error| CoreError::io(target, error))?;
        io::copy(&mut source_file, &mut target_file)
            .map_err(|error| CoreError::io(target, error))?;
        apply_file_metadata(&target_file, target, &metadata)?;
        Ok(())
    } else {
        Err(CoreError::Refused {
            reason: format!("cannot copy special file {}", source.display()),
        })
    }
}

fn apply_file_metadata(file: &File, path: &Path, metadata: &fs::Metadata) -> Result<()> {
    file.set_times(times_from(metadata))
        .map_err(|error| CoreError::io(path, error))?;
    file.set_permissions(Permissions::from_mode(metadata.mode() & 0o7777))
        .map_err(|error| CoreError::io(path, error))?;
    Ok(())
}

fn apply_directory_metadata(directory: &Path, metadata: &fs::Metadata) -> Result<()> {
    let file = File::open(directory).map_err(|error| CoreError::io(directory, error))?;
    file.set_times(times_from(metadata))
        .map_err(|error| CoreError::io(directory, error))?;
    fs::set_permissions(directory, Permissions::from_mode(metadata.mode() & 0o7777))
        .map_err(|error| CoreError::io(directory, error))?;
    Ok(())
}

fn times_from(metadata: &fs::Metadata) -> FileTimes {
    let mut times = FileTimes::new();
    if let Ok(accessed) = metadata.accessed() {
        times = times.set_accessed(accessed);
    }
    if let Ok(modified) = metadata.modified() {
        times = times.set_modified(modified);
    }
    times
}

/// Verifies the staged copy before it may replace the target.
fn commit_staged(source: &Path, staged: &Path, target: &Path, replace: bool) -> Result<()> {
    if let Err(error) = verify_copy(source, staged) {
        remove_temp(staged);
        return Err(error);
    }
    if let Err(error) = install_temp(staged, target, replace) {
        remove_temp(staged);
        return Err(error);
    }
    Ok(())
}

/// Verifies a staged directory tree before installing it over the target.
fn commit_staged_directory(
    source: &Path,
    staged: &Path,
    target: &Path,
    parent: &Path,
    replace: bool,
) -> Result<()> {
    if let Err(error) = verify_copy(source, staged) {
        remove_temp(staged);
        return Err(error);
    }
    if let Err(error) = install_directory(staged, target, parent, replace) {
        remove_temp(staged);
        return Err(error);
    }
    Ok(())
}

/// Verifies a completed copy against its source without invoking external
/// tools or hashing: structure, entry types, sizes, symlink targets and full
/// regular-file contents are compared directly.
pub(crate) fn verify_copy(source: &Path, target: &Path) -> Result<()> {
    let source_metadata =
        fs::symlink_metadata(source).map_err(|error| CoreError::io(source, error))?;
    let target_metadata = match fs::symlink_metadata(target) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(verification_failed(target, "entry is missing"));
        }
        Err(error) => return Err(CoreError::io(target, error)),
    };
    let source_type = source_metadata.file_type();
    let target_type = target_metadata.file_type();

    if source_type.is_dir() {
        if !target_type.is_dir() {
            return Err(verification_failed(
                target,
                format!(
                    "entry type differs from the source (expected {:?})",
                    rcommander_core::FileKind::Directory
                ),
            ));
        }
        let source_names = directory_names(source)?;
        let target_names = directory_names(target)?;
        if source_names != target_names {
            return Err(verification_failed(
                target,
                "directory entries differ from the source",
            ));
        }
        for name in source_names {
            verify_copy(&source.join(&name), &target.join(&name))?;
        }
        return Ok(());
    }

    if source_type.is_file() {
        if !target_type.is_file() {
            return Err(verification_failed(
                target,
                "entry type differs from the source (expected regular file)",
            ));
        }
        if source_metadata.len() != target_metadata.len() {
            return Err(verification_failed(
                target,
                format!(
                    "size differs (source {}, destination {})",
                    source_metadata.len(),
                    target_metadata.len()
                ),
            ));
        }
        return verify_file_content(source, target);
    }

    if source_type.is_symlink() {
        if !target_type.is_symlink() {
            return Err(verification_failed(
                target,
                "entry type differs from the source (expected symbolic link)",
            ));
        }
        let source_target = fs::read_link(source).map_err(|error| CoreError::io(source, error))?;
        let target_target = fs::read_link(target).map_err(|error| CoreError::io(target, error))?;
        if source_target != target_target {
            return Err(verification_failed(
                target,
                "symbolic link target differs from the source",
            ));
        }
        return Ok(());
    }

    Err(CoreError::Refused {
        reason: format!("cannot verify special file {}", source.display()),
    })
}

fn verify_file_content(source: &Path, target: &Path) -> Result<()> {
    let mut source_file = File::open(source).map_err(|error| CoreError::io(source, error))?;
    let mut target_file = File::open(target).map_err(|error| CoreError::io(target, error))?;
    let mut source_buffer = [0_u8; 64 * 1024];
    let mut target_buffer = [0_u8; 64 * 1024];
    loop {
        let source_read = source_file
            .read(&mut source_buffer)
            .map_err(|error| CoreError::io(source, error))?;
        let target_read = target_file
            .read(&mut target_buffer)
            .map_err(|error| CoreError::io(target, error))?;
        if source_read != target_read
            || source_buffer[..source_read] != target_buffer[..target_read]
        {
            return Err(verification_failed(
                target,
                "file content differs from the source",
            ));
        }
        if source_read == 0 {
            return Ok(());
        }
    }
}

fn directory_names(directory: &Path) -> Result<std::collections::BTreeSet<OsString>> {
    let mut names = std::collections::BTreeSet::new();
    let entries = fs::read_dir(directory).map_err(|error| CoreError::io(directory, error))?;
    for entry in entries {
        let entry = entry.map_err(|error| CoreError::io(directory, error))?;
        names.insert(entry.file_name());
    }
    Ok(names)
}

fn verification_failed(target: &Path, detail: impl AsRef<str>) -> CoreError {
    CoreError::io(
        target,
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("copy verification failed: {}", detail.as_ref()),
        ),
    )
}

fn install_temp(temp: &Path, target: &Path, replace: bool) -> Result<()> {
    let result = if replace {
        fs::rename(temp, target)
    } else {
        rename_noreplace(temp, target)
    };

    result.map_err(|error| CoreError::io(target, error))
}

fn install_directory(temp: &Path, target: &Path, parent: &Path, replace: bool) -> Result<()> {
    if !replace {
        return rename_noreplace(temp, target).map_err(|error| CoreError::io(target, error));
    }

    match fs::symlink_metadata(target) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return fs::rename(temp, target).map_err(|error| CoreError::io(target, error));
        }
        Ok(_) => {}
        Err(error) => return Err(CoreError::io(target, error)),
    }

    // Move the old target aside first, so a failed swap can restore it.
    let backup = move_target_aside(target, parent)?;

    match fs::rename(temp, target) {
        Ok(()) => {
            remove_temp(&backup);
            Ok(())
        }
        Err(error) => {
            if let Err(restore_error) = fs::rename(&backup, target) {
                tracing::error!(
                    path = %backup.display(),
                    %restore_error,
                    "failed to restore the original directory after a failed copy"
                );
            }
            Err(CoreError::io(target, error))
        }
    }
}

fn rename_noreplace(source: &Path, target: &Path) -> io::Result<()> {
    rustix::fs::renameat_with(CWD, source, CWD, target, RenameFlags::NOREPLACE)
        .map_err(io::Error::from)
}

fn create_temp_file(parent: &Path) -> Result<(PathBuf, File)> {
    for _ in 0..64 {
        let path = parent.join(temp_name());
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(CoreError::io(&path, error)),
        }
    }

    Err(CoreError::Refused {
        reason: "could not allocate a temporary file".to_owned(),
    })
}

fn create_temp_directory(parent: &Path) -> Result<PathBuf> {
    for _ in 0..64 {
        let path = parent.join(temp_name());
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(CoreError::io(&path, error)),
        }
    }

    Err(CoreError::Refused {
        reason: "could not allocate a temporary directory".to_owned(),
    })
}

fn move_target_aside(target: &Path, parent: &Path) -> Result<PathBuf> {
    for _ in 0..64 {
        let candidate = parent.join(temp_name());
        match rename_noreplace(target, &candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(CoreError::io(target, error)),
        }
    }

    Err(CoreError::Refused {
        reason: "could not allocate a temporary backup path".to_owned(),
    })
}

fn temp_name() -> OsString {
    let sequence = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    OsString::from(format!(
        ".rcommander_copy_tmp_{}.{}",
        std::process::id(),
        sequence
    ))
}

fn remove_temp(path: &Path) {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return;
    };

    if !metadata.file_type().is_dir() {
        let _ = fs::remove_file(path);
        return;
    }

    // A copied directory may already carry restrictive source permissions.
    let _ = fs::set_permissions(path, Permissions::from_mode(0o700));
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            remove_temp(&entry.path());
        }
    }
    let _ = fs::remove_dir(path);
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io;
    use std::os::unix::fs::{PermissionsExt, symlink};

    use rcommander_core::CoreError;

    use super::*;

    #[test]
    fn matching_copy_passes_internal_verification() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source");
        fs::create_dir(&source).expect("source dir");
        fs::write(source.join("data.txt"), b"same bytes").expect("data");
        fs::create_dir(source.join("nested")).expect("nested");
        symlink("../data.txt", source.join("nested").join("link")).expect("link");

        let target = temp.path().join("target");
        let copied = copy_entry(&source, temp.path(), OsStr::new("target"), false).expect("copy");
        assert_eq!(copied, target);
        verify_copy(&source, &target).expect("faithful copy must verify");
    }

    #[test]
    fn verification_detects_same_size_corruption_and_truncation() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source.bin");
        let target = temp.path().join("target.bin");
        fs::write(&source, b"abcdef").expect("source");

        fs::write(&target, b"abcxef").expect("corrupt target");
        let error = verify_copy(&source, &target).expect_err("different content must fail");
        let rendered = error.to_string();
        assert!(rendered.contains("copy verification failed"), "{rendered}");
        assert!(rendered.contains("content differs"), "{rendered}");
        assert!(matches!(
            error,
            CoreError::Io { ref path, ref source }
                if path == &target && source.kind() == io::ErrorKind::InvalidData
        ));

        fs::write(&target, b"abc").expect("truncated target");
        let error = verify_copy(&source, &target).expect_err("truncated file must fail");
        let rendered = error.to_string();
        assert!(rendered.contains("size differs"), "{rendered}");
        assert!(rendered.contains("source 6"), "{rendered}");
    }

    #[test]
    fn verification_detects_missing_entries_and_type_changes() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source");
        let target = temp.path().join("target");
        fs::create_dir(&source).expect("source dir");
        fs::create_dir(&target).expect("target dir");
        fs::write(source.join("present.txt"), b"data").expect("source entry");

        let error = verify_copy(&source, &target).expect_err("missing entry must fail");
        let rendered = error.to_string();
        assert!(rendered.contains("copy verification failed"), "{rendered}");
        assert!(rendered.contains("directory entries differ"), "{rendered}");

        fs::create_dir(target.join("present.txt")).expect("wrong target type");
        let error = verify_copy(&source, &target).expect_err("type change must fail");
        assert!(error.to_string().contains("entry type differs"), "{error}");

        fs::remove_dir(target.join("present.txt")).expect("remove wrong type");
        fs::remove_file(source.join("present.txt")).expect("remove source file");
        fs::remove_dir(&target).expect("remove target dir");
        let error = verify_copy(&source.join("present.txt"), &target)
            .expect_err("missing source or target must fail");
        assert!(matches!(error, CoreError::Io { .. }), "{error:?}");
    }

    #[test]
    fn verification_detects_symlink_target_changes() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source-link");
        let target = temp.path().join("target-link");
        symlink("first", &source).expect("source link");
        symlink("second", &target).expect("target link");

        let error = verify_copy(&source, &target).expect_err("changed symlink must fail");
        let rendered = error.to_string();
        assert!(
            rendered.contains("symbolic link target differs"),
            "{rendered}"
        );
        assert!(matches!(
            error,
            CoreError::Io { ref path, ref source }
                if path == &target && source.kind() == io::ErrorKind::InvalidData
        ));
    }

    #[test]
    fn verification_reports_target_read_errors_with_the_exact_path() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source.txt");
        let target = temp.path().join("target.txt");
        fs::write(&source, b"content").expect("source");
        fs::write(&target, b"content").expect("target");
        fs::set_permissions(&target, fs::Permissions::from_mode(0o000)).expect("chmod target");

        if File::open(&target).is_ok() {
            fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).expect("restore");
            return;
        }

        let error = verify_copy(&source, &target).expect_err("unreadable target must fail");
        fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).expect("restore");
        match error {
            CoreError::Io { path, source } => {
                assert_eq!(path, target);
                assert_eq!(source.kind(), io::ErrorKind::PermissionDenied);
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn mismatched_staged_file_keeps_existing_target_and_cleans_staging() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source.txt");
        let staged = temp.path().join(".staged");
        let target = temp.path().join("target.txt");
        fs::write(&source, b"expected").expect("source");
        fs::write(&staged, b"tampered").expect("staged");
        fs::write(&target, b"old target").expect("old target");

        let error = commit_staged(&source, &staged, &target, true)
            .expect_err("mismatched staging must not replace the target");
        assert!(
            error.to_string().contains("content differs"),
            "error: {error}"
        );
        assert_eq!(fs::read(&target).expect("target"), b"old target");
        assert!(!staged.exists(), "failed staging must be cleaned up");
    }

    #[test]
    fn mismatched_staged_directory_keeps_existing_target_and_cleans_staging() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source");
        let staged = temp.path().join(".staged-tree");
        let target = temp.path().join("target");
        fs::create_dir(&source).expect("source dir");
        fs::write(source.join("a.txt"), b"alpha").expect("source file");
        fs::write(source.join("b.txt"), b"beta").expect("second source file");
        fs::create_dir(&staged).expect("staged dir");
        fs::write(staged.join("a.txt"), b"alpha").expect("staged file");
        fs::create_dir(&target).expect("target dir");
        fs::write(target.join("old.txt"), b"old").expect("old target file");

        let error = commit_staged_directory(&source, &staged, &target, temp.path(), true)
            .expect_err("missing staged entry must not replace the target");
        assert!(
            error.to_string().contains("copy verification failed"),
            "error: {error}"
        );
        assert_eq!(
            fs::read(target.join("old.txt")).expect("old target"),
            b"old"
        );
        assert!(!staged.exists(), "failed staging tree must be cleaned up");
    }
}
