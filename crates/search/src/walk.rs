//! Deterministic directory traversal that never follows symbolic links.
//!
//! The walker is used by both the internal search engine and the analysis
//! functions. It visits entries sorted by their raw name bytes, skips hidden
//! entries unless requested and pushes unreadable directories as errors
//! instead of aborting the whole operation.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use rcommander_core::{FileKind, FileMetadata};

use crate::error::SearchError;

/// Number of leading bytes inspected when detecting binary files.
pub(crate) const BINARY_SNIFF_BYTES: usize = 8192;

/// True when a name starts with a dot.
pub(crate) fn is_hidden_name(name: &OsStr) -> bool {
    name.as_bytes().first() == Some(&b'.')
}

/// Converts standard metadata into the core [`FileMetadata`] shape.
///
/// `path` must point at `metadata`; it is only used to read symbolic link
/// targets and to check whether a link resolves to a directory.
pub(crate) fn metadata_from_metadata(path: &Path, metadata: &fs::Metadata) -> FileMetadata {
    let file_type = metadata.file_type();
    let kind = if file_type.is_symlink() {
        FileKind::Symlink
    } else if file_type.is_dir() {
        FileKind::Directory
    } else if file_type.is_file() {
        FileKind::Regular
    } else {
        FileKind::Other
    };

    let link_target = if kind == FileKind::Symlink {
        fs::read_link(path).ok()
    } else {
        None
    };
    let target_is_directory = match kind {
        FileKind::Directory => true,
        FileKind::Symlink => fs::metadata(path).is_ok_and(|target| target.is_dir()),
        FileKind::Regular | FileKind::Other => false,
    };

    FileMetadata {
        kind,
        size: metadata.len(),
        modified: metadata.modified().ok(),
        permissions: metadata.mode() & 0o7777,
        uid: metadata.uid(),
        gid: metadata.gid(),
        link_target,
        target_is_directory,
    }
}

/// Reads metadata for `path` without following the final symbolic link.
pub(crate) fn metadata_for_path(path: &Path) -> Result<FileMetadata, SearchError> {
    let metadata = fs::symlink_metadata(path).map_err(|error| SearchError::io(path, error))?;
    Ok(metadata_from_metadata(path, &metadata))
}

/// Whether the walker should continue or stop early.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WalkControl {
    /// Keep visiting entries.
    Continue,
    /// Stop the traversal immediately.
    Stop,
}

/// Walks `root` recursively or only its direct children.
///
/// Symbolic links are reported as entries but never treated as directories,
/// so directory symlink cycles cannot recurse. Errors are appended to
/// `errors` with the exact path that failed.
pub(crate) fn walk_tree<F>(
    root: &Path,
    recursive: bool,
    include_hidden: bool,
    errors: &mut Vec<SearchError>,
    mut visit: F,
) where
    F: FnMut(&Path, &OsStr, &FileMetadata) -> WalkControl,
{
    let mut directories = vec![root.to_path_buf()];

    while let Some(directory) = directories.pop() {
        let entries = match fs::read_dir(&directory) {
            Ok(read_dir) => read_dir,
            Err(error) => {
                errors.push(SearchError::io(&directory, error));
                continue;
            }
        };

        let mut children = Vec::new();
        for entry in entries {
            match entry {
                Ok(entry) => children.push(entry),
                Err(error) => errors.push(SearchError::io(&directory, error)),
            }
        }
        children.sort_by(|left, right| {
            left.file_name()
                .as_bytes()
                .cmp(right.file_name().as_bytes())
        });

        let mut subdirectories = Vec::new();
        for entry in children {
            let name = entry.file_name();
            if !include_hidden && is_hidden_name(&name) {
                continue;
            }

            let path = entry.path();
            let metadata = match entry.metadata() {
                Ok(metadata) => metadata_from_metadata(&path, &metadata),
                Err(error) => {
                    errors.push(SearchError::io(&path, error));
                    continue;
                }
            };

            if recursive && metadata.kind == FileKind::Directory {
                subdirectories.push(path.clone());
            }

            if visit(&path, &name, &metadata) == WalkControl::Stop {
                return;
            }
        }

        // Push in reverse so the lexicographically first directory is visited
        // first while still avoiding recursion on the Rust call stack.
        for subdirectory in subdirectories.into_iter().rev() {
            directories.push(subdirectory);
        }
    }
}
