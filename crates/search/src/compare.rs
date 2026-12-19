//! Directory and file comparison (features 046 and 140).
//!
//! Comparisons are deterministic, never follow symbolic links while walking
//! directories, and compare regular file contents byte for byte. Text file
//! comparison produces a bounded, human-readable line report without invoking
//! any external diff tool.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use rcommander_core::FileKind;

use crate::error::{Result, SearchError};
use crate::query::validate_root;
use crate::walk::{BINARY_SNIFF_BYTES, metadata_for_path};

/// Maximum bytes per side read for the text line comparison.
const MAX_TEXT_COMPARE_BYTES: u64 = 2 * 1024 * 1024;
/// Maximum differing line records printed in the text report.
const MAX_REPORTED_LINES: usize = 200;

/// How one entry differs between two directory trees.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ComparisonKind {
    /// The entry exists only in the left directory.
    OnlyLeft,
    /// The entry exists only in the right directory.
    OnlyRight,
    /// The entry exists on both sides but differs.
    Different,
}

/// One difference discovered between two directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryDifference {
    /// Path relative to the compared roots.
    pub relative_path: PathBuf,
    /// Kind of difference.
    pub kind: ComparisonKind,
    /// Exact left path when present.
    pub left: Option<PathBuf>,
    /// Exact right path when present.
    pub right: Option<PathBuf>,
    /// Short explanation such as `content`, `size`, `type` or `symlink`.
    pub detail: String,
}

/// Result of comparing two directory trees.
#[derive(Debug, Default)]
pub struct DirectoryComparison {
    /// Differences sorted deterministically by relative path bytes.
    pub differences: Vec<DirectoryDifference>,
    /// Errors encountered while reading entries or files.
    pub errors: Vec<SearchError>,
}

impl DirectoryComparison {
    /// True when both trees are equal.
    #[must_use]
    pub fn is_equal(&self) -> bool {
        self.differences.is_empty()
    }
}

fn read_children(
    directory: &Path,
    include_hidden: bool,
    errors: &mut Vec<SearchError>,
) -> BTreeMap<OsString, PathBuf> {
    let mut children = BTreeMap::new();
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) => {
            errors.push(SearchError::io(directory, error));
            return children;
        }
    };
    for entry in entries {
        match entry {
            Ok(entry) => {
                let name = entry.file_name();
                if include_hidden || name.as_bytes().first() != Some(&b'.') {
                    children.insert(name, entry.path());
                }
            }
            Err(error) => errors.push(SearchError::io(directory, error)),
        }
    }
    children
}

fn content_equal(left: &Path, right: &Path) -> Result<bool> {
    let left_file = File::open(left).map_err(|error| SearchError::io(left, error))?;
    let right_file = File::open(right).map_err(|error| SearchError::io(right, error))?;
    let mut left_reader = BufReader::with_capacity(64 * 1024, left_file);
    let mut right_reader = BufReader::with_capacity(64 * 1024, right_file);
    let mut left_bytes = [0_u8; 64 * 1024];
    let mut right_bytes = [0_u8; 64 * 1024];

    loop {
        let left_read = left_reader
            .read(&mut left_bytes)
            .map_err(|error| SearchError::io(left, error))?;
        let right_read = right_reader
            .read(&mut right_bytes)
            .map_err(|error| SearchError::io(right, error))?;
        if left_read != right_read {
            return Ok(false);
        }
        if left_read == 0 {
            return Ok(true);
        }
        if left_bytes[..left_read] != right_bytes[..right_read] {
            return Ok(false);
        }
    }
}

fn compare_pair(
    relative: &Path,
    left: &Path,
    right: &Path,
    recursive: bool,
    differences: &mut Vec<DirectoryDifference>,
    errors: &mut Vec<SearchError>,
    directories: &mut Vec<(PathBuf, PathBuf, PathBuf)>,
) {
    let left_metadata = match metadata_for_path(left) {
        Ok(metadata) => metadata,
        Err(error) => {
            errors.push(error);
            differences.push(DirectoryDifference {
                relative_path: relative.to_path_buf(),
                kind: ComparisonKind::Different,
                left: Some(left.to_path_buf()),
                right: Some(right.to_path_buf()),
                detail: "left unreadable".to_owned(),
            });
            return;
        }
    };
    let right_metadata = match metadata_for_path(right) {
        Ok(metadata) => metadata,
        Err(error) => {
            errors.push(error);
            differences.push(DirectoryDifference {
                relative_path: relative.to_path_buf(),
                kind: ComparisonKind::Different,
                left: Some(left.to_path_buf()),
                right: Some(right.to_path_buf()),
                detail: "right unreadable".to_owned(),
            });
            return;
        }
    };

    if left_metadata.kind != right_metadata.kind {
        differences.push(DirectoryDifference {
            relative_path: relative.to_path_buf(),
            kind: ComparisonKind::Different,
            left: Some(left.to_path_buf()),
            right: Some(right.to_path_buf()),
            detail: "type".to_owned(),
        });
        return;
    }

    match left_metadata.kind {
        FileKind::Directory => {
            if recursive {
                directories.push((
                    relative.to_path_buf(),
                    left.to_path_buf(),
                    right.to_path_buf(),
                ));
            }
        }
        FileKind::Regular => {
            if left_metadata.size != right_metadata.size {
                differences.push(DirectoryDifference {
                    relative_path: relative.to_path_buf(),
                    kind: ComparisonKind::Different,
                    left: Some(left.to_path_buf()),
                    right: Some(right.to_path_buf()),
                    detail: "size".to_owned(),
                });
                return;
            }
            match content_equal(left, right) {
                Ok(true) => {}
                Ok(false) => differences.push(DirectoryDifference {
                    relative_path: relative.to_path_buf(),
                    kind: ComparisonKind::Different,
                    left: Some(left.to_path_buf()),
                    right: Some(right.to_path_buf()),
                    detail: "content".to_owned(),
                }),
                Err(error) => {
                    errors.push(error);
                    differences.push(DirectoryDifference {
                        relative_path: relative.to_path_buf(),
                        kind: ComparisonKind::Different,
                        left: Some(left.to_path_buf()),
                        right: Some(right.to_path_buf()),
                        detail: "unreadable".to_owned(),
                    });
                }
            }
        }
        FileKind::Symlink => {
            if left_metadata.link_target != right_metadata.link_target {
                differences.push(DirectoryDifference {
                    relative_path: relative.to_path_buf(),
                    kind: ComparisonKind::Different,
                    left: Some(left.to_path_buf()),
                    right: Some(right.to_path_buf()),
                    detail: "symlink".to_owned(),
                });
            }
        }
        FileKind::Other => {
            if left_metadata.permissions != right_metadata.permissions {
                differences.push(DirectoryDifference {
                    relative_path: relative.to_path_buf(),
                    kind: ComparisonKind::Different,
                    left: Some(left.to_path_buf()),
                    right: Some(right.to_path_buf()),
                    detail: "type".to_owned(),
                });
            }
        }
    }
}

/// Compares two directory trees by entry type, size, content and symlink
/// targets.
///
/// With `recursive` false only the direct children are compared. Symbolic
/// links are compared as links and never traversed as directories. Differences
/// are sorted by exact relative path bytes; unreadable entries are collected
/// in [`DirectoryComparison::errors`].
pub fn compare_directories(
    left: &Path,
    right: &Path,
    recursive: bool,
    include_hidden: bool,
) -> Result<DirectoryComparison> {
    validate_root(left)?;
    validate_root(right)?;

    let mut comparison = DirectoryComparison::default();
    let mut pending: Vec<(PathBuf, PathBuf, PathBuf)> =
        vec![(PathBuf::new(), left.to_path_buf(), right.to_path_buf())];

    while let Some((relative, left_dir, right_dir)) = pending.pop() {
        let left_children = read_children(&left_dir, include_hidden, &mut comparison.errors);
        let right_children = read_children(&right_dir, include_hidden, &mut comparison.errors);

        let mut names: Vec<OsString> = left_children
            .keys()
            .chain(right_children.keys())
            .cloned()
            .collect();
        names.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
        names.dedup();

        // Process in reverse order so the stack yields ascending order.
        for name in names.into_iter().rev() {
            let relative_path = if relative.as_os_str().is_empty() {
                PathBuf::from(name.clone())
            } else {
                relative.join(&name)
            };
            match (left_children.get(&name), right_children.get(&name)) {
                (Some(left_path), Some(right_path)) => {
                    compare_pair(
                        &relative_path,
                        left_path,
                        right_path,
                        recursive,
                        &mut comparison.differences,
                        &mut comparison.errors,
                        &mut pending,
                    );
                }
                (Some(left_path), None) => comparison.differences.push(DirectoryDifference {
                    relative_path,
                    kind: ComparisonKind::OnlyLeft,
                    left: Some(left_path.clone()),
                    right: None,
                    detail: "only left".to_owned(),
                }),
                (None, Some(right_path)) => comparison.differences.push(DirectoryDifference {
                    relative_path,
                    kind: ComparisonKind::OnlyRight,
                    left: None,
                    right: Some(right_path.clone()),
                    detail: "only right".to_owned(),
                }),
                (None, None) => {}
            }
        }
    }

    comparison.differences.sort_by(|left, right| {
        left.relative_path
            .as_os_str()
            .as_bytes()
            .cmp(right.relative_path.as_os_str().as_bytes())
    });
    Ok(comparison)
}

/// Result of comparing two regular files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileComparison {
    /// Exact left file path.
    pub left: PathBuf,
    /// Exact right file path.
    pub right: PathBuf,
    /// True when both files have identical bytes.
    pub equal: bool,
    /// True when either file looks binary.
    pub binary: bool,
    /// Human-readable bounded line report (empty when equal).
    pub output: String,
}

fn sniff_binary(path: &Path) -> Result<(bool, u64)> {
    let file = File::open(path).map_err(|error| SearchError::io(path, error))?;
    let size = file
        .metadata()
        .map_err(|error| SearchError::io(path, error))?
        .len();
    let mut limited = file.take(BINARY_SNIFF_BYTES as u64);
    let mut buffer = Vec::new();
    limited
        .read_to_end(&mut buffer)
        .map_err(|error| SearchError::io(path, error))?;
    Ok((buffer.contains(&0), size))
}

fn read_limited(path: &Path, limit: u64) -> Result<(Vec<u8>, bool)> {
    let file = File::open(path).map_err(|error| SearchError::io(path, error))?;
    let mut limited = file.take(limit.saturating_add(1));
    let mut buffer = Vec::new();
    limited
        .read_to_end(&mut buffer)
        .map_err(|error| SearchError::io(path, error))?;
    let truncated = buffer.len() as u64 > limit;
    if truncated {
        buffer.truncate(limit as usize);
    }
    Ok((buffer, truncated))
}

fn line_diff(left: &str, right: &str) -> String {
    let left_lines: Vec<&str> = left.lines().collect();
    let right_lines: Vec<&str> = right.lines().collect();
    let max_lines = left_lines.len().max(right_lines.len());
    let mut output = String::new();
    let mut emitted = 0_usize;

    for index in 0..max_lines {
        let left_line = left_lines.get(index).copied();
        let right_line = right_lines.get(index).copied();
        if left_line == right_line {
            continue;
        }
        if emitted >= MAX_REPORTED_LINES {
            output.push_str("... diff truncated ...\n");
            break;
        }
        output.push_str(&format!("line {}:\n", index + 1));
        if let Some(line) = left_line {
            output.push_str(&format!("- {line}\n"));
        }
        if let Some(line) = right_line {
            output.push_str(&format!("+ {line}\n"));
        }
        emitted += 1;
    }

    if output.is_empty() {
        output.push_str("files differ in trailing bytes or line endings\n");
    }
    output
}

/// Compares two files and returns a line-based report without a shell or
/// external diff program.
///
/// Binary files are detected from their first bytes and reported with sizes
/// instead of a line diff. Every I/O failure names the exact path.
pub fn compare_files(left: &Path, right: &Path) -> Result<FileComparison> {
    let (left_binary, left_size) = sniff_binary(left)?;
    let (right_binary, right_size) = sniff_binary(right)?;
    let binary = left_binary || right_binary;

    if binary {
        let equal = left_size == right_size && { content_compare_stream(left, right)? };
        let output = if equal {
            String::new()
        } else {
            format!(
                "Binary files {} and {} differ ({left_size} bytes vs {right_size} bytes)\n",
                left.display(),
                right.display()
            )
        };
        return Ok(FileComparison {
            left: left.to_path_buf(),
            right: right.to_path_buf(),
            equal,
            binary: true,
            output,
        });
    }

    if left_size > MAX_TEXT_COMPARE_BYTES || right_size > MAX_TEXT_COMPARE_BYTES {
        let equal = content_compare_stream(left, right)?;
        let output = if equal {
            String::new()
        } else {
            format!(
                "files differ ({} bytes vs {} bytes; too large for line detail)\n",
                left_size, right_size
            )
        };
        return Ok(FileComparison {
            left: left.to_path_buf(),
            right: right.to_path_buf(),
            equal,
            binary: false,
            output,
        });
    }

    let (left_bytes, _) = read_limited(left, MAX_TEXT_COMPARE_BYTES)?;
    let (right_bytes, _) = read_limited(right, MAX_TEXT_COMPARE_BYTES)?;
    let equal = left_bytes == right_bytes;
    let output = if equal {
        String::new()
    } else {
        let mut report = format!("--- {}\n+++ {}\n", left.display(), right.display());
        report.push_str(&line_diff(
            &String::from_utf8_lossy(&left_bytes),
            &String::from_utf8_lossy(&right_bytes),
        ));
        report
    };

    Ok(FileComparison {
        left: left.to_path_buf(),
        right: right.to_path_buf(),
        equal,
        binary: false,
        output,
    })
}

fn content_compare_stream(left: &Path, right: &Path) -> Result<bool> {
    // Reuse the byte-for-byte streaming helper used by directory comparison.
    // A wrapper keeps the shorter name readable in this module.
    content_equal(left, right)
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
    fn identical_trees_have_no_differences() {
        let left = TempDir::new().expect("left");
        let right = TempDir::new().expect("right");
        for root in [left.path(), right.path()] {
            write(root, "same.txt", b"same");
            write(root, "nested/file.bin", &[0_u8, 1, 2, 3]);
            fs::create_dir_all(root.join("empty")).expect("empty");
        }
        symlink("same.txt", left.path().join("link")).expect("link");
        symlink("same.txt", right.path().join("link")).expect("link");

        let comparison =
            compare_directories(left.path(), right.path(), true, false).expect("compare");
        assert!(comparison.is_equal(), "{:?}", comparison.differences);
        assert!(comparison.errors.is_empty(), "{:?}", comparison.errors);
    }

    #[test]
    fn reports_left_only_right_only_and_different_content_and_size() {
        let left = TempDir::new().expect("left");
        let right = TempDir::new().expect("right");
        write(left.path(), "only-left.txt", b"left");
        write(right.path(), "only-right.txt", b"right");
        write(left.path(), "same-size.txt", b"abc");
        write(right.path(), "same-size.txt", b"abd");
        write(left.path(), "size.txt", b"abc");
        write(right.path(), "size.txt", b"abcdef");
        write(left.path(), "same.txt", b"unchanged");
        write(right.path(), "same.txt", b"unchanged");
        write(left.path(), "nested/a.txt", b"alpha");
        write(right.path(), "nested/a.txt", b"bravo");

        let shallow =
            compare_directories(left.path(), right.path(), false, false).expect("compare");
        let summary: Vec<(String, ComparisonKind, String)> = shallow
            .differences
            .iter()
            .map(|entry| {
                (
                    entry.relative_path.display().to_string(),
                    entry.kind,
                    entry.detail.clone(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                (
                    "only-left.txt".to_owned(),
                    ComparisonKind::OnlyLeft,
                    "only left".to_owned()
                ),
                (
                    "only-right.txt".to_owned(),
                    ComparisonKind::OnlyRight,
                    "only right".to_owned()
                ),
                (
                    "same-size.txt".to_owned(),
                    ComparisonKind::Different,
                    "content".to_owned()
                ),
                (
                    "size.txt".to_owned(),
                    ComparisonKind::Different,
                    "size".to_owned()
                ),
            ]
        );

        let deep = compare_directories(left.path(), right.path(), true, false).expect("compare");
        assert!(
            deep.differences.iter().any(|entry| {
                entry.relative_path == Path::new("nested/a.txt")
                    && entry.kind == ComparisonKind::Different
                    && entry.detail == "content"
            }),
            "differences: {:?}, errors: {:?}",
            deep.differences,
            deep.errors
        );
    }

    #[test]
    fn compares_types_and_symlink_targets_without_traversing_links() {
        let left = TempDir::new().expect("left");
        let right = TempDir::new().expect("right");
        write(left.path(), "type", b"file");
        fs::create_dir(right.path().join("type")).expect("dir on right");
        symlink("target-a", left.path().join("link")).expect("link left");
        symlink("target-b", right.path().join("link")).expect("link right");
        // A symlink to a directory is not descended into even when recursive.
        let outside = TempDir::new().expect("outside");
        write(outside.path(), "secret.txt", b"not traversed");
        symlink(outside.path(), left.path().join("dir-link")).expect("dir link left");
        symlink(outside.path(), right.path().join("dir-link")).expect("dir link right");

        let comparison =
            compare_directories(left.path(), right.path(), true, false).expect("compare");
        let details: Vec<(&Path, &str)> = comparison
            .differences
            .iter()
            .map(|entry| (entry.relative_path.as_path(), entry.detail.as_str()))
            .collect();
        assert_eq!(
            details,
            vec![(Path::new("link"), "symlink"), (Path::new("type"), "type")]
        );
    }

    #[test]
    fn hidden_entries_are_skipped_unless_requested_and_errors_carry_paths() {
        let left = TempDir::new().expect("left");
        let right = TempDir::new().expect("right");
        write(left.path(), ".hidden", b"a");
        write(right.path(), ".hidden", b"b");
        write(left.path(), "same", b"x");
        write(right.path(), "same", b"x");

        let hidden_skipped =
            compare_directories(left.path(), right.path(), true, false).expect("compare");
        assert!(hidden_skipped.is_equal());
        let hidden_included =
            compare_directories(left.path(), right.path(), true, true).expect("compare");
        assert_eq!(hidden_included.differences.len(), 1);
        assert_eq!(
            hidden_included.differences[0].relative_path,
            Path::new(".hidden")
        );

        let missing = left.path().join("missing");
        assert!(matches!(
            compare_directories(&missing, right.path(), true, false),
            Err(SearchError::Io { ref path, .. }) if path == &missing
        ));
        let file = write(left.path(), "file-root", b"x");
        assert!(matches!(
            compare_directories(right.path(), &file, true, false),
            Err(SearchError::NotDirectory { ref path }) if path == &file
        ));
    }

    #[test]
    fn compares_text_files_with_readable_line_output() {
        let temp = TempDir::new().expect("tempdir");
        let left = write(temp.path(), "left.txt", b"same\nold value\nlast\n");
        let right = write(temp.path(), "right.txt", b"same\nnew value\nlast\n");
        let same = compare_files(&left, &left).expect("same");
        assert!(same.equal);
        assert!(!same.binary);
        assert!(same.output.is_empty());

        let different = compare_files(&left, &right).expect("different");
        assert!(!different.equal);
        assert!(!different.binary);
        assert!(different.output.contains("---"), "{}", different.output);
        assert!(different.output.contains("line 2:"), "{}", different.output);
        assert!(
            different.output.contains("- old value"),
            "{}",
            different.output
        );
        assert!(
            different.output.contains("+ new value"),
            "{}",
            different.output
        );

        let trailing = write(temp.path(), "trailing.txt", b"same\nold value\nlast");
        let trailing_diff = compare_files(&left, &trailing).expect("trailing");
        assert!(!trailing_diff.equal);
        assert!(!trailing_diff.output.is_empty());

        let missing = temp.path().join("missing");
        assert!(matches!(
            compare_files(&left, &missing),
            Err(SearchError::Io { ref path, .. }) if path == &missing
        ));
    }

    #[test]
    fn compares_binary_files_by_content_and_reports_sizes() {
        let temp = TempDir::new().expect("tempdir");
        let first = write(temp.path(), "first.bin", &[0_u8, 1, 2, 3]);
        let same = write(temp.path(), "same.bin", &[0_u8, 1, 2, 3]);
        let other = write(temp.path(), "other.bin", &[0_u8, 1, 2, 4, 5]);

        let equal = compare_files(&first, &same).expect("equal binary");
        assert!(equal.equal);
        assert!(equal.binary);
        assert!(equal.output.is_empty());

        let different = compare_files(&first, &other).expect("different binary");
        assert!(!different.equal);
        assert!(different.binary);
        assert!(different.output.starts_with("Binary files"));
        assert!(different.output.contains("4 bytes vs 5 bytes"));
    }
}
