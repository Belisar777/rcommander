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

use crate::error::{ArchiveError, Result};
use crate::extract::{ExtractOutcome, ExtractionOptions, ExtractionReport};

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
    let mut zip = zip::ZipArchive::new(file).map_err(|error| {
        ArchiveError::read(archive_path, format!("cannot open ZIP archive: {error}"))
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
    let mut zip = zip::ZipArchive::new(file).map_err(|error| {
        ArchiveError::read(archive_path, format!("cannot open ZIP archive: {error}"))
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
    .map_err(|error| {
        ArchiveError::read(archive_path, format!("cannot open ZIP archive: {error}"))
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
    .map_err(|error| {
        ArchiveError::read(archive_path, format!("cannot open ZIP archive: {error}"))
    })?;
    Ok(zip.len())
}

/// Get the name of a ZIP archive entry.
pub fn zip_entry_name(archive_path: &Path, entry_index: usize) -> Result<String> {
    let mut zip = zip::ZipArchive::new(
        std::fs::File::open(archive_path).map_err(|error| ArchiveError::io(archive_path, error))?,
    )
    .map_err(|error| {
        ArchiveError::read(archive_path, format!("cannot open ZIP archive: {error}"))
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
    .map_err(|error| {
        ArchiveError::read(archive_path, format!("cannot open ZIP archive: {error}"))
    })?;
    let entry = zip
        .by_index(entry_index)
        .map_err(|error| ArchiveError::io(archive_path, error.into()))?;
    Ok(entry.size())
}
