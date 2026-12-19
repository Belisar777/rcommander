//! Duplicate detection by exact size and byte-for-byte content (features 082,
//! 192).
//!
//! Files are first bucketed by exact size and a fast non-cryptographic digest
//! so the common case needs only one read per file. Candidate files in the
//! same bucket are then compared byte by byte, so a hash collision can never
//! merge different contents. Empty files are intentionally ignored.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use rcommander_core::FileKind;

use crate::error::{Result, SearchError};
use crate::query::validate_root;
use crate::walk::{WalkControl, walk_tree};

/// Size in bytes shared by every file in a duplicate group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateGroup {
    /// Exact file size in bytes.
    pub size: u64,
    /// Exact paths of all identical files, sorted deterministically.
    pub files: Vec<PathBuf>,
}

/// Result of a duplicate search.
#[derive(Debug, Default)]
pub struct DuplicateReport {
    /// Groups with at least two identical files.
    pub groups: Vec<DuplicateGroup>,
    /// Errors for entries that could not be inspected.
    pub errors: Vec<SearchError>,
}

impl DuplicateReport {
    /// True when no duplicate files were found.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    /// Total number of files that belong to a duplicate group.
    #[must_use]
    pub fn duplicate_file_count(&self) -> usize {
        self.groups.iter().map(|group| group.files.len()).sum()
    }
}

fn fnv1a_update(mut hash: u64, bytes: &[u8]) -> u64 {
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

fn file_digest(path: &Path, expected_size: u64) -> Result<u64> {
    let file = File::open(path).map_err(|error| SearchError::io(path, error))?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut buffer = [0_u8; 64 * 1024];
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut total = 0_u64;

    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|error| SearchError::io(path, error))?;
        if read == 0 {
            break;
        }
        total = total.saturating_add(read as u64);
        if total > expected_size {
            // The file changed while the search was running; force a unique
            // bucket so it can never be grouped with a then-different file.
            return Ok(0xffff_ffff_ffff_fffe);
        }
        hash = fnv1a_update(hash, &buffer[..read]);
    }

    if total != expected_size {
        return Ok(0xffff_ffff_ffff_fffd);
    }
    Ok(hash)
}

fn files_equal(left: &Path, right: &Path, expected_size: u64) -> Result<bool> {
    let left_file = File::open(left).map_err(|error| SearchError::io(left, error))?;
    let right_file = File::open(right).map_err(|error| SearchError::io(right, error))?;
    let mut left_reader = BufReader::with_capacity(64 * 1024, left_file);
    let mut right_reader = BufReader::with_capacity(64 * 1024, right_file);
    let mut left_buffer = [0_u8; 64 * 1024];
    let mut right_buffer = [0_u8; 64 * 1024];
    let mut total = 0_u64;

    loop {
        let left_read = left_reader
            .read(&mut left_buffer)
            .map_err(|error| SearchError::io(left, error))?;
        let right_read = right_reader
            .read(&mut right_buffer)
            .map_err(|error| SearchError::io(right, error))?;

        if left_read != right_read {
            return Ok(false);
        }
        if left_read == 0 {
            return Ok(total == expected_size);
        }
        total = total.saturating_add(left_read as u64);
        if total > expected_size || left_buffer[..left_read] != right_buffer[..right_read] {
            return Ok(false);
        }
    }
}

/// Finds groups of byte-identical non-empty regular files below `root`.
///
/// Symbolic links are never followed, hidden entries are included only when
/// `include_hidden` is true and nested directories are visited when
/// `recursive` is true. Errors while reading individual files or directories
/// are returned in the report; an invalid root is an error.
pub fn find_duplicates(
    root: &Path,
    recursive: bool,
    include_hidden: bool,
) -> Result<DuplicateReport> {
    validate_root(root)?;

    let mut report = DuplicateReport::default();
    let mut errors = Vec::new();
    let mut candidates: BTreeMap<u64, Vec<PathBuf>> = BTreeMap::new();

    walk_tree(
        root,
        recursive,
        include_hidden,
        &mut errors,
        |path, _name, metadata| {
            if metadata.kind == FileKind::Regular && metadata.size > 0 {
                candidates
                    .entry(metadata.size)
                    .or_default()
                    .push(path.to_path_buf());
            }
            WalkControl::Continue
        },
    );

    for (size, paths) in candidates {
        if paths.len() < 2 {
            continue;
        }

        // Bucket by digest first, then confirm every candidate byte for byte
        // against its bucket representatives.
        let mut by_digest: BTreeMap<u64, Vec<PathBuf>> = BTreeMap::new();
        for path in paths {
            match file_digest(&path, size) {
                Ok(digest) => by_digest.entry(digest).or_default().push(path),
                Err(error) => report.errors.push(error),
            }
        }

        let mut groups: Vec<DuplicateGroup> = Vec::new();
        for (_, bucket) in by_digest {
            if bucket.len() < 2 {
                continue;
            }

            // Exact comparison partitions the digest bucket in case of a
            // collision. Each partition stores a representative and members.
            let mut partitions: Vec<(PathBuf, Vec<PathBuf>)> = Vec::new();
            for path in bucket {
                let mut placed = false;
                for (representative, members) in &mut partitions {
                    match files_equal(representative, &path, size) {
                        Ok(true) => {
                            members.push(path.clone());
                            placed = true;
                            break;
                        }
                        Ok(false) => {}
                        Err(error) => {
                            report.errors.push(error);
                            placed = true;
                            break;
                        }
                    }
                }
                if !placed {
                    partitions.push((path.clone(), vec![path]));
                }
            }

            for (_representative, mut members) in partitions {
                if members.len() < 2 {
                    continue;
                }
                members.sort_by(|left, right| {
                    left.as_os_str()
                        .as_bytes()
                        .cmp(right.as_os_str().as_bytes())
                });
                groups.push(DuplicateGroup {
                    size,
                    files: members,
                });
            }
        }

        report.groups.extend(groups);
    }

    report.groups.sort_by(|left, right| {
        let left_key = left.files.first().map(PathBuf::as_path);
        let right_key = right.files.first().map(PathBuf::as_path);
        left_key
            .map(|path| path.as_os_str().as_bytes())
            .cmp(&right_key.map(|path| path.as_os_str().as_bytes()))
            .then_with(|| left.size.cmp(&right.size))
    });
    report.groups.dedup();
    report.errors.extend(errors);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};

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
    fn groups_only_byte_identical_non_empty_files_deterministically() {
        let temp = TempDir::new().expect("tempdir");
        let root = temp.path();
        let first = write(root, "a.txt", b"root-group");
        let second = write(root, "b.txt", b"root-group");
        write(root, "different.txt", b"root-group!");
        write(root, "same-size-different.bin", b"root-GROUP");
        let other_first = write(root, "sub/c.txt", b"nested-pair");
        let other_second = write(root, "sub/d.txt", b"nested-pair");
        write(root, "empty-one", b"");
        write(root, "empty-two", b"");

        let report = find_duplicates(root, true, false).expect("duplicates");
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(report.groups.len(), 2);
        assert_eq!(report.groups[0].size, 10);
        assert_eq!(report.groups[0].files, vec![first, second]);
        assert_eq!(report.groups[1].size, 11);
        assert_eq!(report.groups[1].files, vec![other_first, other_second]);
        assert_eq!(report.duplicate_file_count(), 4);
        assert!(!report.is_empty());
    }

    #[test]
    fn non_recursive_search_stays_in_top_level_and_skips_hidden_by_default() {
        let temp = TempDir::new().expect("tempdir");
        let root = temp.path();
        write(root, "top-a", b"dup");
        write(root, "top-b", b"dup");
        write(root, "sub/nested-a", b"dup");
        write(root, "sub/nested-b", b"dup");
        write(root, ".hidden-a", b"dup");
        write(root, ".hidden-b", b"dup");

        let shallow = find_duplicates(root, false, false).expect("duplicates");
        assert_eq!(shallow.groups.len(), 1);
        assert_eq!(shallow.groups[0].files.len(), 2);
        assert!(
            shallow.groups[0]
                .files
                .iter()
                .all(|p| p.parent() == Some(root))
        );

        let hidden = find_duplicates(root, false, true).expect("duplicates");
        assert_eq!(hidden.duplicate_file_count(), 4);

        let deep = find_duplicates(root, true, false).expect("duplicates");
        assert_eq!(deep.duplicate_file_count(), 4);
    }

    #[test]
    fn symlinks_are_not_followed_or_grouped_and_errors_name_paths() {
        let temp = TempDir::new().expect("tempdir");
        let root = temp.path();
        let real = write(root, "real.txt", b"payload");
        let copy = write(root, "copy.txt", b"payload");
        symlink(&real, root.join("link.txt")).expect("symlink");
        let locked = root.join("locked");
        fs::create_dir(&locked).expect("locked dir");
        write(root, "locked/nested.txt", b"other-data");

        let report = find_duplicates(root, true, false).expect("duplicates");
        assert!(
            report
                .groups
                .iter()
                .all(|group| !group.files.iter().any(|p| p.ends_with("link.txt")))
        );
        assert!(
            report
                .groups
                .iter()
                .any(|group| group.files == vec![copy.clone(), real.clone()]),
            "groups: {:?}, errors: {:?}",
            report.groups,
            report.errors
        );

        let missing = root.join("missing");
        let error = find_duplicates(&missing, true, false).expect_err("missing root");
        assert!(matches!(error, SearchError::Io { ref path, .. } if path == &missing));

        let file = write(root, "file-root", b"x");
        let error = find_duplicates(&file, true, false).expect_err("file root");
        assert!(matches!(error, SearchError::NotDirectory { ref path } if path == &file));

        let locked_path = root.join("locked");
        let _ = fs::set_permissions(&locked_path, fs::Permissions::from_mode(0o000));
        let report = find_duplicates(&locked_path, true, false);
        let _ = fs::set_permissions(&locked_path, fs::Permissions::from_mode(0o755));
        assert!(report.is_ok());
    }

    #[test]
    fn hash_collision_candidates_are_confirmed_by_content() {
        // Two files with different contents and the same size must never be
        // grouped even if a digest implementation collides.
        let temp = TempDir::new().expect("tempdir");
        let root = temp.path();
        write(root, "a", b"abcd");
        write(root, "b", b"abce");
        let report = find_duplicates(root, true, false).expect("duplicates");
        assert!(report.is_empty());
    }
}
