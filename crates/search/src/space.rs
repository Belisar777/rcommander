//! Disk usage, free space, directory sizes and space analysis (features 180,
//! 181, 193, 194).
//!
//! Directory sizes never follow symbolic links, so link cycles cannot inflate
//! counts and links do not pretend to contain their target's bytes. Errors on
//! individual entries are collected with exact paths while the remaining
//! entries are still measured.

use std::collections::BTreeMap;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use rcommander_core::FileKind;

use crate::error::{Result, SearchError};
use crate::query::{SearchResult, make_result, validate_root};
use crate::walk::{WalkControl, walk_tree};

/// Recursive size and item counts for one directory.
#[derive(Debug, Default)]
pub struct DirectoryUsage {
    /// Directory that was measured.
    pub root: PathBuf,
    /// Sum of regular file sizes in bytes.
    pub total_bytes: u64,
    /// Number of regular files below the root.
    pub file_count: u64,
    /// Number of directories below the root (excluding the root itself).
    pub directory_count: u64,
    /// Entries or directories that could not be read.
    pub errors: Vec<SearchError>,
}

/// Total, free and unprivileged-available capacity of a filesystem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskSpace {
    /// Total capacity in bytes.
    pub total_bytes: u64,
    /// Free capacity in bytes (including blocks reserved for root).
    pub free_bytes: u64,
    /// Capacity available to the current unprivileged user in bytes.
    pub available_bytes: u64,
}

/// Space usage summary grouped by file extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionUsage {
    /// Lowercase extension without dot, or `None` for files without one.
    pub extension: Option<String>,
    /// Total bytes of regular files with this extension.
    pub total_bytes: u64,
    /// Number of regular files with this extension.
    pub file_count: u64,
}

/// Result of analysing how a directory tree uses space.
#[derive(Debug, Default)]
pub struct SpaceAnalysis {
    /// Directory that was analysed.
    pub root: PathBuf,
    /// Sum of regular file sizes in bytes.
    pub total_bytes: u64,
    /// Number of regular files.
    pub file_count: u64,
    /// Number of directories below the root.
    pub directory_count: u64,
    /// Largest regular files, descending by size.
    pub largest_files: Vec<SearchResult>,
    /// Per-extension totals, descending by bytes and then by extension.
    pub extensions: Vec<ExtensionUsage>,
    /// Errors for entries that could not be inspected.
    pub errors: Vec<SearchError>,
}

/// Measures recursive directory usage without following symbolic links.
///
/// Missing or non-directory roots are returned as errors; unreadable entries
/// below the root are reported in [`DirectoryUsage::errors`] and do not stop
/// the rest of the calculation.
pub fn directory_usage(root: &Path) -> Result<DirectoryUsage> {
    validate_root(root)?;

    let mut usage = DirectoryUsage {
        root: root.to_path_buf(),
        ..DirectoryUsage::default()
    };
    let mut walk_errors = Vec::new();

    walk_tree(
        root,
        true,
        true,
        &mut walk_errors,
        |_path, _name, metadata| {
            match metadata.kind {
                FileKind::Regular => {
                    usage.total_bytes = usage.total_bytes.saturating_add(metadata.size);
                    usage.file_count = usage.file_count.saturating_add(1);
                }
                FileKind::Directory => {
                    usage.directory_count = usage.directory_count.saturating_add(1);
                }
                FileKind::Symlink | FileKind::Other => {}
            }
            WalkControl::Continue
        },
    );
    usage.errors = walk_errors;
    Ok(usage)
}

/// Convenience wrapper returning only the recursive byte size.
pub fn directory_size(root: &Path) -> Result<u64> {
    Ok(directory_usage(root)?.total_bytes)
}

/// Queries filesystem capacity using `statvfs(3)`.
pub fn disk_space(path: &Path) -> Result<DiskSpace> {
    let stats = rustix::fs::statvfs(path).map_err(|error| {
        SearchError::io(
            path,
            io::Error::from_raw_os_error(error.raw_os_error()),
        )
    })?;

    let block_size = if stats.f_frsize > 0 {
        stats.f_frsize
    } else {
        stats.f_bsize
    };
    Ok(DiskSpace {
        total_bytes: stats.f_blocks.saturating_mul(block_size),
        free_bytes: stats.f_bfree.saturating_mul(block_size),
        available_bytes: stats.f_bavail.saturating_mul(block_size),
    })
}

/// Analyses disk usage below `root`, including the largest files and totals
/// per extension.
///
/// `largest_limit` must be greater than zero. Symbolic links are counted as
/// neither files nor directories and are never followed.
pub fn analyze_space(
    root: &Path,
    recursive: bool,
    include_hidden: bool,
    largest_limit: usize,
) -> Result<SpaceAnalysis> {
    if largest_limit == 0 {
        return Err(SearchError::InvalidQuery {
            message: "space-analysis largest-file limit must be greater than zero".to_owned(),
        });
    }
    validate_root(root)?;

    let mut analysis = SpaceAnalysis {
        root: root.to_path_buf(),
        ..SpaceAnalysis::default()
    };
    let mut errors = Vec::new();
    let mut files = Vec::new();
    let mut extensions: BTreeMap<Option<String>, (u64, u64)> = BTreeMap::new();

    walk_tree(
        root,
        recursive,
        include_hidden,
        &mut errors,
        |path, name, metadata| {
            match metadata.kind {
                FileKind::Regular => {
                    analysis.total_bytes = analysis.total_bytes.saturating_add(metadata.size);
                    analysis.file_count = analysis.file_count.saturating_add(1);

                    let extension = Path::new(name)
                        .extension()
                        .and_then(|value| value.to_str())
                        .map(str::to_lowercase)
                        .filter(|value| !value.is_empty());
                    let entry = extensions.entry(extension).or_insert((0, 0));
                    entry.0 = entry.0.saturating_add(metadata.size);
                    entry.1 = entry.1.saturating_add(1);

                    files.push(make_result(root, path, name, metadata, None));
                }
                FileKind::Directory => {
                    analysis.directory_count =
                        analysis.directory_count.saturating_add(1);
                }
                FileKind::Symlink | FileKind::Other => {}
            }
            WalkControl::Continue
        },
    );

    files.sort_by(|left, right| {
        right
            .metadata
            .size
            .cmp(&left.metadata.size)
            .then_with(|| {
                left.path
                    .as_os_str()
                    .as_bytes()
                    .cmp(right.path.as_os_str().as_bytes())
            })
    });
    files.truncate(largest_limit);
    analysis.largest_files = files;
    analysis.errors = errors;

    let mut extension_usage: Vec<ExtensionUsage> = extensions
        .into_iter()
        .map(|(extension, (total_bytes, file_count))| ExtensionUsage {
            extension,
            total_bytes,
            file_count,
        })
        .collect();
    extension_usage.sort_by(|left, right| {
        right
            .total_bytes
            .cmp(&left.total_bytes)
            .then_with(|| left.extension.cmp(&right.extension))
    });
    analysis.extensions = extension_usage;
    Ok(analysis)
}

/// Formats a byte count in a compact human-readable form.
#[must_use]
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use tempfile::TempDir;

    use super::*;

    fn write(root: &Path, relative: &str, size: usize) -> PathBuf {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("parent");
        }
        fs::write(&path, vec![b'x'; size]).expect("write");
        path
    }

    #[test]
    fn directory_usage_sums_regular_files_without_following_symlinks() {
        let temp = TempDir::new().expect("tempdir");
        let root = temp.path();
        let outside = TempDir::new().expect("outside");
        write(outside.path(), "huge.bin", 100_000);
        let a = write(root, "a.txt", 10);
        write(root, "sub/b.txt", 20);
        write(root, ".hidden/c.bin", 30);
        symlink(&a, root.join("link-to-file")).expect("symlink file");
        symlink(outside.path(), root.join("link-to-dir")).expect("symlink dir");

        let usage = directory_usage(root).expect("usage");
        assert_eq!(usage.root, root);
        assert_eq!(usage.total_bytes, 60);
        assert_eq!(usage.file_count, 3);
        assert_eq!(usage.directory_count, 2); // sub and .hidden, excluding the root
        assert!(usage.errors.is_empty(), "{:?}", usage.errors);
        assert_eq!(directory_size(root).expect("size"), 60);
    }

    #[test]
    fn directory_usage_reports_root_errors_with_exact_path() {
        let temp = TempDir::new().expect("tempdir");
        let missing = temp.path().join("missing");
        let error = directory_usage(&missing).expect_err("missing");
        assert!(matches!(error, SearchError::Io { ref path, .. } if path == &missing));

        let file = write(temp.path(), "file.txt", 1);
        let error = directory_size(&file).expect_err("file root");
        assert!(matches!(error, SearchError::NotDirectory { ref path } if path == &file));

        let locked = temp.path().join("locked");
        fs::create_dir(&locked).expect("locked");
        write(&locked, "inside.txt", 5);
        let _ = fs::set_permissions(&locked, std::os::unix::fs::PermissionsExt::from_mode(0o000));
        let outcome = directory_usage(&locked);
        let _ = fs::set_permissions(&locked, std::os::unix::fs::PermissionsExt::from_mode(0o755));
        // Running as root may still read the directory; in that case the usage
        // is complete and there is no error to assert.
        if let Ok(usage) = outcome {
            if !usage.errors.is_empty() {
                assert!(usage.errors.iter().any(|error| matches!(
                    error,
                    SearchError::Io { path, .. } if path == &locked
                )));
            }
        }
    }

    #[test]
    fn disk_space_matches_statvfs_and_reports_missing_path() {
        let temp = TempDir::new().expect("tempdir");
        let space = disk_space(temp.path()).expect("statvfs");
        assert!(space.total_bytes > 0);
        assert!(space.free_bytes <= space.total_bytes);
        assert!(space.available_bytes <= space.free_bytes);

        let missing = temp.path().join("missing");
        let error = disk_space(&missing).expect_err("missing path");
        assert!(matches!(error, SearchError::Io { ref path, .. } if path == &missing));
    }

    #[test]
    fn analyze_space_summarizes_counts_largest_files_and_extensions() {
        let temp = TempDir::new().expect("tempdir");
        let root = temp.path();
        let big = write(root, "sub/photo.JPG", 300);
        let notes = write(root, "notes.txt", 100);
        let other = write(root, "archive.tar.gz", 200);
        write(root, "no-extension", 50);
        fs::create_dir(root.join("empty")).expect("empty dir");
        symlink(&big, root.join("link.jpg")).expect("symlink");

        let analysis = analyze_space(root, true, false, 2).expect("analysis");
        assert_eq!(analysis.root, root);
        assert_eq!(analysis.total_bytes, 650);
        assert_eq!(analysis.file_count, 4);
        assert_eq!(analysis.directory_count, 2);
        assert_eq!(analysis.largest_files.len(), 2);
        assert_eq!(analysis.largest_files[0].path, big);
        assert_eq!(analysis.largest_files[1].path, other);
        assert!(analysis.errors.is_empty(), "{:?}", analysis.errors);

        let extension = |name: Option<&str>| {
            analysis
                .extensions
                .iter()
                .find(|entry| entry.extension.as_deref() == name)
                .cloned()
                .expect("extension entry")
        };
        assert_eq!(extension(Some("jpg")).total_bytes, 300);
        assert_eq!(extension(Some("jpg")).file_count, 1);
        assert_eq!(extension(Some("txt")).total_bytes, 100);
        assert_eq!(extension(Some("gz")).total_bytes, 200);
        assert_eq!(extension(None).total_bytes, 50);
        assert_eq!(extension(None).file_count, 1);
        assert_eq!(extension(Some("gz")).file_count, 1);
        assert_eq!(analysis.extensions[0].extension.as_deref(), Some("jpg"));
        let _ = notes;
    }

    #[test]
    fn analyze_space_respects_hidden_recursive_and_limit_validation() {
        let temp = TempDir::new().expect("tempdir");
        let root = temp.path();
        write(root, ".hidden.bin", 500);
        write(root, "visible.txt", 10);
        write(root, "sub/nested.txt", 20);

        let shallow = analyze_space(root, false, false, 5).expect("analysis");
        assert_eq!(shallow.total_bytes, 10);
        assert_eq!(shallow.file_count, 1);
        assert_eq!(shallow.directory_count, 1);
        assert_eq!(shallow.largest_files.len(), 1);

        let hidden = analyze_space(root, true, true, 5).expect("analysis");
        assert_eq!(hidden.total_bytes, 530);
        assert_eq!(hidden.file_count, 3);
        assert_eq!(hidden.largest_files.len(), 3);

        assert!(matches!(
            analyze_space(root, true, true, 0),
            Err(SearchError::InvalidQuery { .. })
        ));
        let missing = root.join("missing");
        assert!(matches!(
            analyze_space(&missing, true, true, 1),
            Err(SearchError::Io { ref path, .. }) if path == &missing
        ));
    }

    #[test]
    fn byte_formatting_is_stable() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1023), "1023 B");
        assert_eq!(format_bytes(1024), "1.0 KiB");
        assert_eq!(format_bytes(1024 * 1024), "1.0 MiB");
    }
}
