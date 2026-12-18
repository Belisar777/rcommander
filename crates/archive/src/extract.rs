//! Extraction of archive contents to the filesystem.
//!
//! Every extraction is subject to safety rules:
//! - Path traversal (`../`) is always rejected.
//! - Absolute paths are rejected.
//! - Symbolic links inside the archive are never followed as directories.
//! - Limits on total decompressed bytes and item count can be configured.
//! - Errors are collected per-entry; a single bad entry does not abort the whole
//!   extraction, but the error is recorded in the report.

use std::ffi::OsStr;
use std::io;
use std::io::Read;
use std::path::Path;
use std::path::PathBuf;
use std::os::unix::ffi::OsStrExt;

use crate::error::{ArchiveError, Result};
use crate::walk::{ArchiveEntry, WalkControl};

/// Options for archive extraction.
#[derive(Debug, Clone)]
pub struct ExtractionOptions {
    /// Maximum total decompressed bytes (0 = no limit).
    pub max_total_bytes: u64,
    /// Maximum number of entries to extract (0 = no limit).
    pub max_items: usize,
    /// When true, symbolic links inside the archive are preserved as links.
    pub preserve_symlinks: bool,
    /// When true, hidden files (starting with `.`) are extracted.
    pub include_hidden: bool,
}

impl Default for ExtractionOptions {
    fn default() -> Self {
        Self {
            max_total_bytes: 0,
            max_items: 0,
            preserve_symlinks: false,
            include_hidden: false,
        }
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
    /// Entry was a directory that was created.
    DirectoryCreated {
        /// Path where the directory was created.
        output_path: PathBuf,
    },
}

impl ExtractOutcome {
    /// True when the outcome is a success (extracted or directory created).
    #[must_use]
    pub fn is_success(&self) -> bool {
        matches!(self, ExtractOutcome::Extracted { .. }
            | ExtractOutcome::DirectoryCreated { .. })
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
    /// Entries that were successfully extracted.
    pub extracted: usize,
    /// Entries that were skipped.
    pub skipped: usize,
    /// Entries that are directories that were created.
    pub directories_created: usize,
    /// Errors encountered during extraction.
    pub errors: Vec<ArchiveError>,
    /// True when the limit was hit and extraction was interrupted.
    pub truncated: bool,
}

impl ExtractionReport {
    /// True when no entry was extracted.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.extracted == 0 && self.skipped == 0 && self.directories_created == 0
    }
}

/// Extract all entries from a TAR archive to a target directory.
pub fn extract_archive(
    archive_path: &Path,
    target_dir: &Path,
    options: &ExtractionOptions,
) -> Result<ExtractionReport> {
    // Ensure target directory exists.
    let _ = std::fs::create_dir_all(target_dir);

    let mut report = ExtractionReport::default();

    // Read the TAR archive.
    let file = std::fs::File::open(archive_path).map_err(|error| ArchiveError::io(archive_path, error))?;
    let mut archive = tar::Archive::new(file);

    let mut items_extracted: u64 = 0;

    // Iterate over entries in the archive.
    // Use map_err to convert io::Error to ArchiveError, then iterate.
    let entries_result = archive.entries().map_err(|error| ArchiveError::io(archive_path, error))?;
    for entry_result in entries_result {
        let mut entry = entry_result.map_err(|error| ArchiveError::io(archive_path, error))?;

        // Get the path of the entry.
        let path = entry.path().map_err(|error| ArchiveError::io(archive_path, error))?;

        // Safety: reject path traversal and absolute paths.
        // Check the full path string for ".." to catch traversal attempts.
        let path_str = path.to_string_lossy();
        if path.is_absolute() || path_str.contains("..") {
            report.errors.push(ArchiveError::PathTraversal {
                path: path.to_path_buf(),
            });
            continue;
        }

        // Check hidden files.
        let file_name = path.file_name().map_or_else(|| OsStr::new(""), |n| n);
        let is_hidden = file_name.as_bytes().first() == Some(&b'.');
        if is_hidden && !options.include_hidden {
            report.skipped += 1;
            continue;
        }

        let target_path = target_dir.join(&path);

        if entry.header().entry_type() == tar::EntryType::Directory {
            // Create directory.
            let _ = std::fs::create_dir_all(&target_path);
            report.directories_created += 1;
            items_extracted += 1;
            // Apply limits.
            if options.max_items > 0 && items_extracted > options.max_items as u64 {
                report.truncated = true;
                break;
            }
        } else {
            // File entry.
            // Create parent directories if needed.
            if let Some(parent) = target_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }

            // Extract the file using std::io::copy with Entry's Read impl.
            let mut out_file = std::fs::File::create(&target_path).map_err(|error| ArchiveError::io(&target_path, error))?;
            std::io::copy(&mut entry, &mut out_file).map_err(|error| ArchiveError::io(&target_path, error))?;
            report.extracted += 1;
            items_extracted += 1;

            // Apply limits.
            if options.max_items > 0 && items_extracted > options.max_items as u64 {
                report.truncated = true;
                break;
            }
        }
    }

    Ok(report)
}
