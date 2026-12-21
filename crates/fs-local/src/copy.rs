//! Safe local copy implementation (features 023, 041 and 049).
//!
//! A copied file never writes directly into its final target. It is first
//! written into a temporary sibling file (or directory tree for directories)
//! and only then installed with an atomic rename. A failure removes the
//! temporary data and leaves an existing target untouched.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, FileTimes, OpenOptions, Permissions};
use std::io;
use std::io::Write;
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

    if let Err(error) = install_temp(&temp_path, target, replace) {
        remove_temp(&temp_path);
        return Err(error);
    }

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

    if let Err(error) = install_temp(&temp_path, target, replace) {
        remove_temp(&temp_path);
        return Err(error);
    }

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

    if let Err(error) = install_directory(&temp_directory, target, parent, replace) {
        remove_temp(&temp_directory);
        return Err(error);
    }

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
