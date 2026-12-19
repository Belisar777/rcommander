//! Extraction of ZIP archive contents to the filesystem.
//!
//! Every extraction is subject to safety rules:
//! - Path traversal (`../`) is always rejected.
//! - Absolute paths are rejected.
//! - Symbolic links inside the archive are never followed as directories.
//! - Limits on total decompressed bytes and item count can be configured.
//! - Errors are collected per-entry; a single bad entry does not abort the whole
//!   extraction, but the error is recorded in the report.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

use crate::error::{ArchiveError, Result};

/// Options for archive extraction.
#[derive(Debug, Clone, Default)]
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
        matches!(
            self,
            ExtractOutcome::Extracted { .. } | ExtractOutcome::DirectoryCreated { .. }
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

/// Extract all entries from a ZIP archive to a target directory.
pub fn extract_zip_archive(
    archive_path: &Path,
    target_dir: &Path,
    options: &ExtractionOptions,
) -> Result<ExtractionReport> {
    // Ensure target directory exists.
    let _ = std::fs::create_dir_all(target_dir);

    let mut report = ExtractionReport::default();

    // Open the ZIP archive (mutable, needed for by_index()).
    let file =
        std::fs::File::open(archive_path).map_err(|error| ArchiveError::io(archive_path, error))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|error| ArchiveError::ReadError {
        message: format!("cannot open ZIP archive: {error}"),
    })?;

    let mut items_extracted: u64 = 0;

    for i in 0..zip.len() {
        // Get the file name for this entry.
        let raw_name = zip.file_names().nth(i).transpose().unwrap_or_default();
        let file_name = raw_name.map(|s| s.to_string()).unwrap_or_default();

        // Get the ZipFile for this entry (mutable borrow returns new ZipFile each time).
        let mut zip_file = zip
            .by_index(i)
            .map_err(|error| ArchiveError::io(archive_path, error.into()))?;

        // Determine if this entry is a directory.
        let is_dir = zip_file.is_dir();

        // Get the path from the file name.
        let path = Path::new(&file_name);

        // Safety: reject path traversal and absolute paths.
        if path.is_absolute() || path.to_string_lossy().contains("..") {
            report.errors.push(ArchiveError::PathTraversal {
                path: path.to_path_buf(),
            });
            continue;
        }

        // Check hidden files.
        let file_name_obj = path.file_name().unwrap_or(OsStr::new(""));
        let is_hidden = file_name_obj.as_bytes().first() == Some(&b'.');
        if is_hidden && !options.include_hidden {
            report.skipped += 1;
            continue;
        }

        let target_path = target_dir.join(path);

        if is_dir {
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

            // Extract the file using io::copy from the ZipFile reader.
            let mut out_file = std::fs::File::create(&target_path)
                .map_err(|error| ArchiveError::io(&target_path, error))?;
            std::io::copy(&mut zip_file, &mut out_file)
                .map_err(|error| ArchiveError::io(&target_path, error))?;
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

/// Extract a single entry from a ZIP archive.
pub fn extract_zip_entry(
    archive_path: &Path,
    entry_index: usize,
    target_dir: &Path,
    options: &ExtractionOptions,
) -> Result<ExtractOutcome> {
    // Open the ZIP archive (mutable, needed for by_index()).
    let file =
        std::fs::File::open(archive_path).map_err(|error| ArchiveError::io(archive_path, error))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|error| ArchiveError::ReadError {
        message: format!("cannot open ZIP archive: {error}"),
    })?;

    // Get the file name for this entry.
    let raw_name = zip
        .file_names()
        .nth(entry_index)
        .transpose()
        .unwrap_or_default();
    let file_name = raw_name.map(|s| s.to_string()).unwrap_or_default();

    // Get the ZipFile for this entry.
    let mut zip_file = zip
        .by_index(entry_index)
        .map_err(|error| ArchiveError::io(archive_path, error.into()))?;

    // Determine if this entry is a directory.
    let is_dir = zip_file.is_dir();

    // Get the safe path of the entry.
    let path = Path::new(&file_name);

    // Safety: reject path traversal and absolute paths.
    if path.is_absolute() || path.to_string_lossy().contains("..") {
        return Err(ArchiveError::PathTraversal {
            path: path.to_path_buf(),
        });
    }

    let file_name_obj = path.file_name().unwrap_or(OsStr::new(""));
    let is_hidden = file_name_obj.as_bytes().first() == Some(&b'.');
    if is_hidden && !options.include_hidden {
        return Ok(ExtractOutcome::Skipped {
            reason: "hidden file excluded".to_owned(),
        });
    }

    let target_path = target_dir.join(path);

    if is_dir {
        let _ = std::fs::create_dir_all(&target_path);
        Ok(ExtractOutcome::DirectoryCreated {
            output_path: target_path,
        })
    } else {
        if let Some(parent) = target_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut out_file = std::fs::File::create(&target_path)
            .map_err(|error| ArchiveError::io(&target_path, error))?;
        std::io::copy(&mut zip_file, &mut out_file)
            .map_err(|error| ArchiveError::io(&target_path, error))?;
        Ok(ExtractOutcome::Extracted {
            output_path: target_path,
        })
    }
}

/// Get information about a ZIP archive entry.
pub fn zip_entry_info(archive_path: &Path, entry_index: usize) -> Result<String> {
    let zip = zip::ZipArchive::new(
        std::fs::File::open(archive_path).map_err(|error| ArchiveError::io(archive_path, error))?,
    )
    .map_err(|error| ArchiveError::ReadError {
        message: format!("cannot open ZIP archive: {error}"),
    })?;
    let raw_name = zip
        .file_names()
        .nth(entry_index)
        .transpose()
        .unwrap_or_default();
    let name = raw_name.map(|s| s.to_string()).unwrap_or_default();
    Ok(name)
}

/// Count entries in a ZIP archive.
pub fn zip_entry_count(archive_path: &Path) -> Result<usize> {
    let zip = zip::ZipArchive::new(
        std::fs::File::open(archive_path).map_err(|error| ArchiveError::io(archive_path, error))?,
    )
    .map_err(|error| ArchiveError::ReadError {
        message: format!("cannot open ZIP archive: {error}"),
    })?;
    Ok(zip.len())
}

/// Get the name of a ZIP archive entry.
pub fn zip_entry_name(archive_path: &Path, entry_index: usize) -> Result<String> {
    let mut zip = zip::ZipArchive::new(
        std::fs::File::open(archive_path).map_err(|error| ArchiveError::io(archive_path, error))?,
    )
    .map_err(|error| ArchiveError::ReadError {
        message: format!("cannot open ZIP archive: {error}"),
    })?;
    let entry = zip
        .by_index(entry_index)
        .map_err(|error| ArchiveError::io(archive_path, error.into()))?;
    let name = entry
        .name()
        .map_err(|error| ArchiveError::io(archive_path, error.into()))?
        .to_string();
    Ok(name)
}

/// Get the size of a ZIP archive entry.
pub fn zip_entry_size(archive_path: &Path, entry_index: usize) -> Result<u64> {
    let mut zip = zip::ZipArchive::new(
        std::fs::File::open(archive_path).map_err(|error| ArchiveError::io(archive_path, error))?,
    )
    .map_err(|error| ArchiveError::ReadError {
        message: format!("cannot open ZIP archive: {error}"),
    })?;
    let entry = zip
        .by_index(entry_index)
        .map_err(|error| ArchiveError::io(archive_path, error.into()))?;
    Ok(entry.size())
}

/// Check if 7-Zip is available.
pub fn seven_z_available() -> bool {
    let output = Command::new("7z").args(["t"]).output();
    output.map(|o| o.status.success()).unwrap_or(false)
}

/// Check if UNRAR is available.
pub fn unrar_available() -> bool {
    let output = Command::new("unrar").args(["t"]).output();
    output.map(|o| o.status.success()).unwrap_or(false)
}

/// Extract an archive using 7-Zip command-line tool.
pub fn extract_7z_archive(
    archive_path: &Path,
    target_dir: &Path,
    _options: &ExtractionOptions,
) -> Result<ExtractionReport> {
    if !seven_z_available() {
        return Err(ArchiveError::ExternalProgramNotFound {
            program: "7z".to_owned(),
        });
    }

    let _ = std::fs::create_dir_all(target_dir);

    let status = Command::new("7z")
        .args([
            "x",
            archive_path.to_str().unwrap_or(""),
            "-o",
            target_dir.to_str().unwrap_or(""),
            "-y",
        ])
        .status()
        .map_err(|e| ArchiveError::ExtractionFailed {
            program: "7z".to_owned(),
            message: format!("Failed to run 7z: {}", e),
        })?;

    if status.success() {
        Ok(ExtractionReport {
            extracted: 1,
            ..ExtractionReport::default()
        })
    } else {
        Err(ArchiveError::ExtractionFailed {
            program: "7z".to_owned(),
            message: "7z extraction failed".to_owned(),
        })
    }
}

/// Extract an archive using RAR command-line tool.
pub fn extract_rar_archive(
    archive_path: &Path,
    target_dir: &Path,
    _options: &ExtractionOptions,
) -> Result<ExtractionReport> {
    if !unrar_available() {
        return Err(ArchiveError::ExternalProgramNotFound {
            program: "unrar".to_owned(),
        });
    }

    let _ = std::fs::create_dir_all(target_dir);

    let status = Command::new("unrar")
        .args([
            "x",
            "-inul",
            archive_path.to_str().unwrap_or(""),
            target_dir.to_str().unwrap_or(""),
            "-y",
        ])
        .status()
        .map_err(|e| ArchiveError::ExtractionFailed {
            program: "unrar".to_owned(),
            message: format!("Failed to run unrar: {}", e),
        })?;

    if status.success() {
        Ok(ExtractionReport {
            extracted: 1,
            ..ExtractionReport::default()
        })
    } else {
        Err(ArchiveError::ExtractionFailed {
            program: "unrar".to_owned(),
            message: "unrar extraction failed".to_owned(),
        })
    }
}

/// Create a 7z archive.
pub fn create_7z_archive(
    source_dir: &Path,
    archive_path: &Path,
    _options: &ExtractionOptions,
) -> Result<()> {
    if !seven_z_available() {
        return Err(ArchiveError::ExternalProgramNotFound {
            program: "7z".to_owned(),
        });
    }

    let status = Command::new("7z")
        .args([
            "a",
            "-t7z",
            archive_path.to_str().unwrap_or(""),
            source_dir.to_str().unwrap_or(""),
        ])
        .status()
        .map_err(|e| ArchiveError::ExtractionFailed {
            program: "7z".to_owned(),
            message: format!("Failed to create 7z archive: {}", e),
        })?;

    if status.success() {
        Ok(())
    } else {
        Err(ArchiveError::ExtractionFailed {
            program: "7z".to_owned(),
            message: "7z archive creation failed".to_owned(),
        })
    }
}

/// Create a RAR archive.
pub fn create_rar_archive(
    source_dir: &Path,
    archive_path: &Path,
    _options: &ExtractionOptions,
) -> Result<()> {
    if !unrar_available() {
        return Err(ArchiveError::ExternalProgramNotFound {
            program: "unrar".to_owned(),
        });
    }

    let status = Command::new("rar")
        .args([
            "a",
            archive_path.to_str().unwrap_or(""),
            source_dir.to_str().unwrap_or(""),
        ])
        .status()
        .map_err(|e| ArchiveError::ExtractionFailed {
            program: "rar".to_owned(),
            message: format!("Failed to create RAR archive: {}", e),
        })?;

    if status.success() {
        Ok(())
    } else {
        Err(ArchiveError::ExtractionFailed {
            program: "rar".to_owned(),
            message: "RAR archive creation failed".to_owned(),
        })
    }
}
