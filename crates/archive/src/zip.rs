//! ZIP archive helpers.
//!
//! Extraction delegates to the safe extraction pipeline in
//! [`crate::extract`], so every ZIP extraction enforces path validation,
//! symlink checks, limits, atomic target completion and read-only mode.

use std::fs::File;
use std::path::Path;

use crate::error::{ArchiveError, Result};
use crate::extract::{
    ExtractOutcome, ExtractionOptions, ExtractionReport, extract_selected_entries,
    extract_with_format,
};
use crate::walk::{ArchiveFormat, normalize_entry_path};

/// Extract all entries from a ZIP archive to a target directory.
pub fn extract_zip_archive(
    archive_path: &Path,
    target_dir: &Path,
    options: &ExtractionOptions,
) -> Result<ExtractionReport> {
    extract_with_format(
        archive_path,
        Some(ArchiveFormat::Zip),
        target_dir,
        None,
        options,
    )
}

/// Extract a single entry from a ZIP archive.
pub fn extract_zip_entry(
    archive_path: &Path,
    entry_index: usize,
    target_dir: &Path,
    options: &ExtractionOptions,
) -> Result<ExtractOutcome> {
    let file = File::open(archive_path).map_err(|error| ArchiveError::io(archive_path, error))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| {
        ArchiveError::read(archive_path, format!("cannot open ZIP archive: {error}"))
    })?;
    let raw_name = {
        let entry = archive.by_index(entry_index).map_err(|error| {
            ArchiveError::read(
                archive_path,
                format!("cannot read ZIP entry {entry_index}: {error}"),
            )
        })?;
        entry.name_raw().to_vec()
    };
    let relative_path =
        normalize_entry_path(&raw_name)?.ok_or_else(|| ArchiveError::InvalidEntryName {
            path: Path::new("<archive root>").to_path_buf(),
            reason: "entry path has no components".to_owned(),
        })?;
    let output_path = target_dir.join(&relative_path);

    let report = extract_selected_entries(
        archive_path,
        target_dir,
        std::slice::from_ref(&relative_path),
        options,
    )?;
    if let Some(error) = report.errors.into_iter().next() {
        return Err(error);
    }
    if report.extracted > 0 {
        return Ok(ExtractOutcome::Extracted { output_path });
    }
    if report.symlinks_created > 0 {
        return Ok(ExtractOutcome::SymlinkCreated { output_path });
    }
    if report.directories_created > 0 || output_path.is_dir() {
        return Ok(ExtractOutcome::DirectoryCreated { output_path });
    }
    Ok(ExtractOutcome::Skipped {
        reason: "entry skipped by extraction options".to_owned(),
    })
}

/// Get information about a ZIP archive entry.
pub fn zip_entry_info(archive_path: &Path, entry_index: usize) -> Result<String> {
    zip_entry_name(archive_path, entry_index)
}

/// Count entries in a ZIP archive.
pub fn zip_entry_count(archive_path: &Path) -> Result<usize> {
    let file = File::open(archive_path).map_err(|error| ArchiveError::io(archive_path, error))?;
    let archive = zip::ZipArchive::new(file).map_err(|error| {
        ArchiveError::read(archive_path, format!("cannot open ZIP archive: {error}"))
    })?;
    Ok(archive.len())
}

/// Get the name of a ZIP archive entry.
pub fn zip_entry_name(archive_path: &Path, entry_index: usize) -> Result<String> {
    let file = File::open(archive_path).map_err(|error| ArchiveError::io(archive_path, error))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| {
        ArchiveError::read(archive_path, format!("cannot open ZIP archive: {error}"))
    })?;
    let entry = archive.by_index(entry_index).map_err(|error| {
        ArchiveError::read(
            archive_path,
            format!("cannot read ZIP entry {entry_index}: {error}"),
        )
    })?;
    let name = entry.name().map_err(|error| {
        ArchiveError::read(
            archive_path,
            format!("cannot decode ZIP entry name: {error}"),
        )
    })?;
    Ok(name.into_owned())
}

/// Get the size of a ZIP archive entry.
pub fn zip_entry_size(archive_path: &Path, entry_index: usize) -> Result<u64> {
    let file = File::open(archive_path).map_err(|error| ArchiveError::io(archive_path, error))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| {
        ArchiveError::read(archive_path, format!("cannot open ZIP archive: {error}"))
    })?;
    let entry = archive.by_index(entry_index).map_err(|error| {
        ArchiveError::read(
            archive_path,
            format!("cannot read ZIP entry {entry_index}: {error}"),
        )
    })?;
    Ok(entry.size())
}
