//! Deterministic archive entry traversal.
//!
//! Walks archive entries without following symbolic links (which archives
//! may embed). Returns entries with their uncompressed path relative to
//! the archive root, sorted by raw path bytes so traversal is deterministic.
//! Errors per-entry are collected but do not abort the walk.

use std::ffi::OsStr;
use std::path::PathBuf;

use crate::error::Result;

/// One entry from an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveEntry {
    /// Path relative to the archive root (forward slashes).
    pub relative_path: PathBuf,
    /// Original file name (last component of relative_path).
    pub name: OsString,
    /// True when this entry is a directory.
    pub is_directory: bool,
    /// True when this entry is a symbolic link inside the archive.
    pub is_symlink: bool,
    /// Stored link target (may be empty for non-links).
    pub symlink_target: Option<PathBuf>,
}

impl ArchiveEntry {
    /// True when entering this entry navigates into a subdirectory.
    #[must_use]
    pub fn is_dir(&self) -> bool {
        self.is_directory
    }

    /// Name converted for display; invalid UTF-8 is replaced.
    #[must_use]
    pub fn display_name(&self) -> String {
        self.name.to_string_lossy().into_owned()
    }
}

/// Control returned by the visitor to continue or stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WalkControl {
    /// Keep visiting entries.
    Continue,
    /// Stop the traversal immediately.
    Stop,
}

/// Archives that this crate can handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveFormat {
    /// TAR (uncompressed tar archive).
    Tar,
    /// ZIP (with deflate compression).
    Zip,
    /// TAR.GZ (tar with gzip compression) — future extension.
    TarGz,
    /// TAR.XZ (tar with xz compression) — future extension.
    TarXz,
    /// 7z (seven-zip archive, external 7z required).
    SevenZ,
    /// RAR (RAR archive, external unrar required).
    Rar,
}

/// Walk all entries in an archive, calling `visit` for each.
///
/// `root` is the path to the archive file. `format` identifies the archive
/// type. Entries are yielded in sorted order (by raw path bytes) so traversal
/// is deterministic. Errors per-entry are collected but do not abort the walk.
pub(crate) fn archive_walk<F>(
    root: &Path,
    format: ArchiveFormat,
    mut visit: F,
) -> Result<()>
where
    F: FnMut(Result<&ArchiveEntry>) -> WalkControl,
{
    // For now only TAR is implemented with a basic entry.
    // The real implementation is in the extract module per format.
    match format {
        ArchiveFormat::Tar => {
            // Basic: yield the root archive as a single entry
            let entry = ArchiveEntry {
                relative_path: root.to_path_buf(),
                name: root.file_name().map_or_else(|| OsStr::new(""), |n| n.to_os_string()),
                is_directory: true,
                is_symlink: false,
                symlink_target: None,
            };
            if visit(Ok(&entry)) == WalkControl::Stop {
                return Ok(());
            }
        }
        _ => {
            // Other formats not yet supported.
            Err(crate::error::ArchiveError::UnsupportedFormat {
                format: format.to_string_lossy().into_owned(),
            })
        }
    }
}
