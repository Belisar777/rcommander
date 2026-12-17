//! Safe local move implementation (feature 024).
//!
//! Moving within one filesystem is a single rename. If the filesystem reports
//! that source and target live on different filesystems (EXDEV), the entry is
//! copied through the safe copy implementation, the completed copy is
//! verified, and only then is the source removed. A failed copy or
//! verification never removes the source.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use rcommander_core::backend::validate_entry_name;
use rcommander_core::operation::{RenameAttempt, move_with_copy_fallback};
use rcommander_core::{CoreError, Result};
use rustix::fs::{CWD, RenameFlags};

/// Moves `source` to `parent`/`name`, returning the final target path.
///
/// With `replace == false` an existing target (including a broken symbolic
/// link) is never overwritten. With `replace == true` the caller has already
/// confirmed replacing exactly this target.
pub(crate) fn move_local_entry(
    source: &Path,
    parent: &Path,
    name: &OsStr,
    replace: bool,
) -> Result<PathBuf> {
    validate_entry_name(name)?;
    let target = parent.join(name);

    if target == source {
        return Err(CoreError::Refused {
            reason: "cannot move an entry onto itself".to_owned(),
        });
    }

    let source_metadata =
        fs::symlink_metadata(source).map_err(|error| CoreError::io(source, error))?;
    if source_metadata.file_type().is_dir() {
        if parent == source || parent.starts_with(source) {
            return Err(directory_into_itself());
        }
        // Also catch aliases through symlinks or non-normalized components.
        let canonical_source =
            fs::canonicalize(source).map_err(|error| CoreError::io(source, error))?;
        let canonical_parent =
            fs::canonicalize(parent).map_err(|error| CoreError::io(parent, error))?;
        if canonical_parent == canonical_source || canonical_parent.starts_with(&canonical_source) {
            return Err(directory_into_itself());
        }
    }

    // symlink_metadata catches an existing broken symbolic link too.
    match fs::symlink_metadata(&target) {
        Ok(target_metadata) => {
            if target_metadata.dev() == source_metadata.dev()
                && target_metadata.ino() == source_metadata.ino()
            {
                return Err(CoreError::Refused {
                    reason: "cannot move an entry onto itself".to_owned(),
                });
            }
            if !replace {
                return Err(CoreError::io(
                    &target,
                    io::Error::from(io::ErrorKind::AlreadyExists),
                ));
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(CoreError::io(&target, error)),
    }

    move_with_copy_fallback(
        || try_rename(source, &target, replace),
        || crate::copy::copy_entry(source, parent, name, replace).map(|_| ()),
        || verify_copy(source, &source_metadata, &target),
        || remove_tree(source),
    )?;

    Ok(target)
}

fn directory_into_itself() -> CoreError {
    CoreError::Refused {
        reason: "cannot move a directory into itself".to_owned(),
    }
}

fn try_rename(source: &Path, target: &Path, replace: bool) -> Result<RenameAttempt> {
    let result = if replace {
        fs::rename(source, target)
    } else {
        rustix::fs::renameat_with(CWD, source, CWD, target, RenameFlags::NOREPLACE)
            .map_err(io::Error::from)
    };

    match result {
        Ok(()) => Ok(RenameAttempt::Renamed),
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            Ok(RenameAttempt::CrossDevice)
        }
        Err(error) => Err(CoreError::io(if replace { target } else { source }, error)),
    }
}

fn verify_copy(source: &Path, source_metadata: &fs::Metadata, target: &Path) -> Result<()> {
    let target_metadata =
        fs::symlink_metadata(target).map_err(|error| CoreError::io(target, error))?;
    let source_type = source_metadata.file_type();
    let target_type = target_metadata.file_type();

    if source_type.is_dir() != target_type.is_dir()
        || source_type.is_file() != target_type.is_file()
        || source_type.is_symlink() != target_type.is_symlink()
    {
        return Err(verification_failed(target));
    }

    if source_type.is_file() && source_metadata.len() != target_metadata.len() {
        return Err(verification_failed(target));
    }

    if source_type.is_symlink() {
        let source_link = fs::read_link(source).map_err(|error| CoreError::io(source, error))?;
        let target_link = fs::read_link(target).map_err(|error| CoreError::io(target, error))?;
        if source_link != target_link {
            return Err(verification_failed(target));
        }
        return Ok(());
    }

    if source_type.is_dir() {
        verify_directory(source, target)?;
    }

    Ok(())
}

/// Checks that the copied tree has the same names, entry types, file sizes
/// and symbolic link targets as its source at every level.
fn verify_directory(source: &Path, target: &Path) -> Result<()> {
    let source_names = directory_names(source)?;
    let target_names = directory_names(target)?;
    if source_names != target_names {
        return Err(verification_failed(target));
    }

    for name in source_names {
        let source_child = source.join(&name);
        let target_child = target.join(&name);
        let source_metadata = fs::symlink_metadata(&source_child)
            .map_err(|error| CoreError::io(&source_child, error))?;
        verify_copy(&source_child, &source_metadata, &target_child)?;
    }

    Ok(())
}

fn directory_names(directory: &Path) -> Result<BTreeSet<OsString>> {
    let mut names = BTreeSet::new();
    let entries = fs::read_dir(directory).map_err(|error| CoreError::io(directory, error))?;
    for entry in entries {
        let entry = entry.map_err(|error| CoreError::io(directory, error))?;
        names.insert(entry.file_name());
    }
    Ok(names)
}

fn verification_failed(target: &Path) -> CoreError {
    CoreError::Refused {
        reason: format!("copy verification failed for {}", target.display()),
    }
}

/// Removes a source entry without following symbolic links.
pub(crate) fn remove_tree(path: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(path).map_err(|error| CoreError::io(path, error))?;

    if metadata.file_type().is_dir() {
        let entries = fs::read_dir(path).map_err(|error| CoreError::io(path, error))?;
        for item in entries {
            let item = item.map_err(|error| CoreError::io(path, error))?;
            remove_tree(&item.path())?;
        }
        fs::remove_dir(path).map_err(|error| CoreError::io(path, error))
    } else {
        fs::remove_file(path).map_err(|error| CoreError::io(path, error))
    }
}
