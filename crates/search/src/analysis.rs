//! Directory analysis helpers: empty directories, largest files and related
//! metadata queries (features 083, 084).

use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use rcommander_core::FileKind;

use crate::error::{Result, SearchError};
use crate::query::{SearchReport, SearchResult, make_result, validate_root};
use crate::walk::{WalkControl, walk_tree};

/// Result of an empty-directory search.
#[derive(Debug, Default)]
pub struct EmptyDirectoriesReport {
    /// All truly empty directories below the root, sorted by exact path bytes.
    pub directories: Vec<PathBuf>,
    /// Directories that could not be read.
    pub errors: Vec<SearchError>,
}

impl EmptyDirectoriesReport {
    /// True when no empty directory was found.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.directories.is_empty()
    }
}

/// Finds directories that contain no entries at all.
///
/// Hidden entries count as real contents, so a directory holding only a
/// dotfile is not empty. Symbolic links are never followed as directories
/// and the starting root itself is never reported, even when empty.
pub fn find_empty_directories(root: &Path) -> Result<EmptyDirectoriesReport> {
    validate_root(root)?;

    let mut report = EmptyDirectoriesReport::default();
    let mut stack = vec![root.to_path_buf()];

    while let Some(directory) = stack.pop() {
        let read_dir = match fs::read_dir(&directory) {
            Ok(read_dir) => read_dir,
            Err(error) => {
                report.errors.push(SearchError::io(&directory, error));
                continue;
            }
        };

        let mut entries = Vec::new();
        for entry in read_dir {
            match entry {
                Ok(entry) => entries.push(entry),
                Err(error) => report.errors.push(SearchError::io(&directory, error)),
            }
        }

        if entries.is_empty() {
            if directory != root {
                report.directories.push(directory);
            }
            continue;
        }

        for entry in entries {
            let path = entry.path();
            match entry.file_type() {
                Ok(file_type) if file_type.is_dir() => stack.push(path),
                Ok(_) => {}
                Err(error) => report.errors.push(SearchError::io(&path, error)),
            }
        }
    }

    report.directories.sort_by(|left, right| {
        left.as_os_str()
            .as_bytes()
            .cmp(right.as_os_str().as_bytes())
    });
    Ok(report)
}

/// Result of a largest-files query.
#[derive(Debug, Default)]
pub struct LargestFilesReport {
    /// Largest regular files in descending size order.
    pub files: Vec<SearchResult>,
    /// True when more files existed than the requested limit.
    pub truncated: bool,
    /// Errors encountered during traversal.
    pub errors: Vec<SearchError>,
}

/// Finds the largest regular files below `root`.
///
/// Results are ordered by descending size with exact path bytes as a stable
/// tie breaker. A `limit` of zero is rejected so callers cannot accidentally
/// request an empty result set.
pub fn find_largest_files(
    root: &Path,
    recursive: bool,
    include_hidden: bool,
    limit: usize,
) -> Result<LargestFilesReport> {
    if limit == 0 {
        return Err(SearchError::InvalidQuery {
            message: "largest-files limit must be greater than zero".to_owned(),
        });
    }
    validate_root(root)?;

    let mut report = LargestFilesReport::default();
    let mut errors = Vec::new();
    let mut files = Vec::new();

    walk_tree(
        root,
        recursive,
        include_hidden,
        &mut errors,
        |path, name, metadata| {
            if metadata.kind == FileKind::Regular {
                files.push(make_result(root, path, name, metadata, None));
            }
            WalkControl::Continue
        },
    );

    files.sort_by(|left, right| {
        right.metadata.size.cmp(&left.metadata.size).then_with(|| {
            left.path
                .as_os_str()
                .as_bytes()
                .cmp(right.path.as_os_str().as_bytes())
        })
    });
    report.truncated = files.len() > limit;
    files.truncate(limit);
    report.files = files;
    report.errors = errors;
    Ok(report)
}

/// Convenience wrapper returning only the files of a largest-files query.
pub fn largest_files(
    root: &Path,
    recursive: bool,
    include_hidden: bool,
    limit: usize,
) -> Result<SearchReport> {
    let result = find_largest_files(root, recursive, include_hidden, limit)?;
    Ok(SearchReport {
        results: result.files,
        errors: result.errors,
        skipped_binary: 0,
        truncated: result.truncated,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use tempfile::TempDir;

    use super::*;

    fn write(root: &Path, relative: &str, contents: &[u8]) -> PathBuf {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("parent");
        }
        fs::write(&path, contents).expect("write");
        path
    }

    #[test]
    fn empty_directories_ignore_root_and_account_for_hidden_entries() {
        let temp = TempDir::new().expect("tempdir");
        let root = temp.path();
        fs::create_dir_all(root.join("empty/nested-empty")).expect("dirs");
        fs::create_dir_all(root.join("only-hidden")).expect("dirs");
        write(root, "only-hidden/.dot", b"x");
        fs::create_dir_all(root.join("has-empty-child/empty-child")).expect("dirs");
        write(root, "has-empty-child/file.txt", b"x");

        let report = find_empty_directories(root).expect("empty dirs");
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(
            report.directories,
            vec![
                root.join("empty/nested-empty"),
                root.join("has-empty-child/empty-child"),
            ]
        );
        assert!(!report.is_empty());

        let empty_root = TempDir::new().expect("root");
        let report = find_empty_directories(empty_root.path()).expect("empty root");
        assert!(report.is_empty());
    }

    #[test]
    fn empty_directories_do_not_follow_symlinks_and_report_errors() {
        let temp = TempDir::new().expect("tempdir");
        let root = temp.path();
        let outside = TempDir::new().expect("outside");
        fs::create_dir(root.join("target")).expect("target");
        symlink(outside.path(), root.join("link-to-dir")).expect("symlink dir");
        let file = write(root, "file.txt", b"x");

        let report = find_empty_directories(root).expect("dirs");
        assert_eq!(report.directories, vec![root.join("target")]);

        let missing = root.join("missing");
        assert!(matches!(
            find_empty_directories(&missing),
            Err(SearchError::Io { ref path, .. }) if path == &missing
        ));
        assert!(matches!(
            find_empty_directories(&file),
            Err(SearchError::NotDirectory { ref path }) if path == &file
        ));
    }

    #[test]
    fn largest_files_sort_descending_with_deterministic_ties_and_limit() {
        let temp = TempDir::new().expect("tempdir");
        let root = temp.path();
        let tiny = write(root, "tiny.txt", b"1");
        let alpha = write(root, "alpha.bin", b"12345678");
        let beta = write(root, "beta.bin", b"abcdefgh");
        let biggest = write(root, "sub/biggest.bin", &[0_u8; 20]);
        write(root, "sub/small.txt", b"12");
        fs::create_dir(root.join("empty-dir")).expect("dir");
        symlink(&biggest, root.join("link.bin")).expect("symlink");

        let report = find_largest_files(root, true, false, 2).expect("largest");
        assert!(report.truncated);
        assert!(report.errors.is_empty());
        assert_eq!(report.files.len(), 2);
        assert_eq!(report.files[0].path, biggest);
        assert_eq!(report.files[0].metadata.size, 20);
        assert_eq!(
            report.files[0].relative_path,
            PathBuf::from("sub/biggest.bin")
        );
        assert_eq!(report.files[1].path, alpha);

        let all = find_largest_files(root, false, false, 10).expect("largest");
        assert!(!all.truncated);
        let sizes: Vec<u64> = all.files.iter().map(|file| file.metadata.size).collect();
        assert_eq!(sizes, vec![8, 8, 1]);
        let names: Vec<&Path> = all.files.iter().map(|file| file.path.as_path()).collect();
        assert_eq!(names, vec![alpha.as_path(), beta.as_path(), tiny.as_path()]);
        assert!(
            all.files
                .iter()
                .all(|file| !file.path.ends_with("link.bin"))
        );
        assert!(
            all.files
                .iter()
                .all(|file| file.path != root.join("empty-dir"))
        );
    }

    #[test]
    fn largest_files_validates_limit_root_and_hidden_option() {
        let temp = TempDir::new().expect("tempdir");
        let root = temp.path();
        write(root, ".hidden.bin", &[0_u8; 100]);
        write(root, "visible.bin", &[0_u8; 10]);
        write(root, "sub/other.bin", &[0_u8; 50]);

        let visible = find_largest_files(root, true, false, 5).expect("largest");
        assert_eq!(visible.files.len(), 2);
        assert_eq!(visible.files[0].metadata.size, 50);

        let hidden = find_largest_files(root, true, true, 5).expect("largest");
        assert_eq!(hidden.files.len(), 3);
        assert_eq!(hidden.files[0].metadata.size, 100);

        let uncovered = find_largest_files(root, true, true, 1).expect("largest");
        assert!(uncovered.truncated);

        assert!(matches!(
            find_largest_files(root, true, true, 0),
            Err(SearchError::InvalidQuery { .. })
        ));

        let missing = root.join("missing");
        assert!(matches!(
            find_largest_files(&missing, true, true, 2),
            Err(SearchError::Io { ref path, .. }) if path == &missing
        ));
        // A zero-sized regular file is still a regular file and can be listed.
        let zero = write(root, "zero.bin", b"");
        let all = find_largest_files(root, true, false, 10).expect("largest");
        assert!(all.files.iter().any(|file| file.path == zero));
    }

    #[test]
    fn largest_files_wrapper_reports_errors_and_truncation() {
        let temp = TempDir::new().expect("tempdir");
        let root = temp.path();
        write(root, "a", b"1");
        write(root, "b", b"123");
        let report = largest_files(root, false, false, 1).expect("largest");
        assert!(report.truncated);
        assert_eq!(report.results.len(), 1);
        assert_eq!(report.results[0].metadata.size, 3);
        assert!(report.errors.is_empty());
    }
}
