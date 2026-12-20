//! Integration tests for read-only archive traversal and format detection.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use rcommander_archive::{
    ArchiveError, ArchiveFormat, ArchiveLimits, WalkControl, archive_entries, archive_walk,
    detect_format, seven_z_available, unrar_available,
};
use tempfile::TempDir;

const FORMATS: [(ArchiveFormat, &str); 6] = [
    (ArchiveFormat::Zip, "zip"),
    (ArchiveFormat::Tar, "tar"),
    (ArchiveFormat::TarGz, "tar.gz"),
    (ArchiveFormat::TarXz, "tar.xz"),
    (ArchiveFormat::SevenZ, "7z"),
    (ArchiveFormat::Rar, "rar"),
];

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/archives")
}

fn fixture(name: &str, extension: &str) -> PathBuf {
    fixture_dir().join(format!("{name}.{extension}"))
}

fn tool_available(format: ArchiveFormat) -> bool {
    match format {
        ArchiveFormat::SevenZ => seven_z_available(),
        ArchiveFormat::Rar => unrar_available(),
        _ => true,
    }
}

fn skip_if_tool_missing(format: ArchiveFormat) -> bool {
    if tool_available(format) {
        false
    } else {
        eprintln!("skipping {format} fixture test: external tool is not installed");
        true
    }
}

#[test]
fn detects_formats_by_magic_bytes_regardless_of_extension() {
    let temp = TempDir::new().expect("tempdir");
    for (format, extension) in FORMATS {
        let source = fixture("sample", extension);
        let renamed = temp.path().join(format!("{extension}.bin"));
        fs::copy(&source, &renamed).expect("copy fixture");
        assert_eq!(
            detect_format(&renamed).expect("detect format"),
            format,
            "extension {extension}"
        );
    }

    let unknown = temp.path().join("unknown.zip");
    fs::write(&unknown, b"this is not an archive").expect("write unknown");
    let error = detect_format(&unknown).expect_err("unknown content");
    assert!(
        matches!(error, ArchiveError::UnsupportedFormat { .. }),
        "unexpected error: {error}"
    );

    let missing = temp.path().join("missing.bin");
    let error = detect_format(&missing).expect_err("missing file");
    assert!(
        matches!(error, ArchiveError::Io { .. }),
        "unexpected error: {error}"
    );
}

#[test]
fn detects_empty_archives_by_magic_bytes() {
    for (format, extension) in FORMATS {
        let path = fixture("empty", extension);
        assert_eq!(
            detect_format(&path).expect("detect empty format"),
            format,
            "empty {extension}"
        );
    }
}

#[test]
fn walks_sample_archives_deterministically() {
    let limits = ArchiveLimits::default();
    for (format, extension) in FORMATS {
        if skip_if_tool_missing(format) {
            continue;
        }
        let path = fixture("sample", extension);
        let entries = archive_entries(&path, format, &limits)
            .unwrap_or_else(|error| panic!("{format}: {error}"));
        let paths: Vec<String> = entries
            .iter()
            .map(|entry| entry.relative_path.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            paths,
            ["empty", "link.txt", "sub/b.txt", "top.txt"],
            "{format}"
        );
        assert_eq!(
            entries,
            archive_entries(&path, format, &limits).expect("second walk"),
            "{format} must be deterministic"
        );

        let empty = entries
            .iter()
            .find(|entry| entry.relative_path == Path::new("empty"))
            .expect("empty dir entry");
        assert!(empty.is_directory, "{format}");
        assert!(!empty.is_symlink, "{format}");
        assert_eq!(empty.size, 0, "{format}");

        let link = entries
            .iter()
            .find(|entry| entry.relative_path == Path::new("link.txt"))
            .expect("symlink entry");
        assert!(link.is_symlink, "{format}");
        assert!(!link.is_directory, "{format}");
        assert_eq!(
            link.symlink_target.as_deref(),
            Some(Path::new("top.txt")),
            "{format}"
        );

        let top = entries
            .iter()
            .find(|entry| entry.relative_path == Path::new("top.txt"))
            .expect("top entry");
        assert!(!top.is_directory, "{format}");
        assert!(!top.is_symlink, "{format}");
        assert_eq!(top.name, OsString::from("top.txt"), "{format}");
        assert_eq!(top.size, 6, "{format}");
        assert_eq!(top.mode, Some(0o644), "{format}");

        let nested = entries
            .iter()
            .find(|entry| entry.relative_path == Path::new("sub/b.txt"))
            .expect("nested entry");
        assert_eq!(nested.name, OsString::from("b.txt"), "{format}");
        assert_eq!(nested.size, 7, "{format}");

        let mut visited = Vec::new();
        archive_walk(&path, format, &limits, |entry| {
            visited.push(entry.relative_path.clone());
            WalkControl::Continue
        })
        .unwrap_or_else(|error| panic!("{format}: {error}"));
        let visited_paths: Vec<String> = visited
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        assert_eq!(visited_paths, paths, "{format}");

        let mut visited_count = 0;
        archive_walk(&path, format, &limits, |_| {
            visited_count += 1;
            WalkControl::Stop
        })
        .expect("walk with stop");
        assert_eq!(visited_count, 1, "{format} Stop must stop traversal");
    }
}

#[test]
fn walks_empty_archives_without_false_root() {
    let limits = ArchiveLimits::default();
    for (format, extension) in FORMATS {
        if skip_if_tool_missing(format) {
            continue;
        }
        let path = fixture("empty", extension);
        let entries = archive_entries(&path, format, &limits)
            .unwrap_or_else(|error| panic!("{format}: {error}"));
        assert!(entries.is_empty(), "{format}");

        let mut visited = 0;
        archive_walk(&path, format, &limits, |_| {
            visited += 1;
            WalkControl::Continue
        })
        .unwrap_or_else(|error| panic!("{format}: {error}"));
        assert_eq!(visited, 0, "{format}");
    }
}

#[test]
fn rejects_traversal_entries_in_all_formats() {
    let limits = ArchiveLimits::default();
    for (format, extension) in FORMATS {
        if skip_if_tool_missing(format) {
            continue;
        }
        let path = fixture("traversal", extension);
        let error =
            archive_entries(&path, format, &limits).expect_err("traversal must be rejected");
        assert!(
            matches!(
                error,
                ArchiveError::PathTraversal { ref path }
                    if path == Path::new("../../escape")
            ),
            "{format}: unexpected error: {error}"
        );
    }
}

#[test]
fn rejects_absolute_paths() {
    let limits = ArchiveLimits::default();
    for (format, extension) in [
        (ArchiveFormat::Zip, "zip"),
        (ArchiveFormat::Tar, "tar"),
        (ArchiveFormat::TarGz, "tar.gz"),
        (ArchiveFormat::TarXz, "tar.xz"),
        (ArchiveFormat::Rar, "rar"),
    ] {
        if skip_if_tool_missing(format) {
            continue;
        }
        let path = fixture("absolute", extension);
        let error =
            archive_entries(&path, format, &limits).expect_err("absolute path must be rejected");
        assert!(
            matches!(
                error,
                ArchiveError::AbsolutePath { ref path }
                    if path == Path::new("/etc/passwd")
            ),
            "{format}: unexpected error: {error}"
        );
    }
}

#[test]
fn rejects_escaping_symlinks_in_all_formats() {
    let limits = ArchiveLimits::default();
    for (format, extension) in FORMATS {
        if skip_if_tool_missing(format) {
            continue;
        }
        let path = fixture("symlink-escape", extension);
        let error =
            archive_entries(&path, format, &limits).expect_err("escaping symlink must be rejected");
        assert!(
            matches!(
                error,
                ArchiveError::UnsafeSymlink { ref path, ref target }
                    if path == Path::new("link") && target == Path::new("../../escape")
            ),
            "{format}: unexpected error: {error}"
        );
    }
}

#[test]
fn enforces_limits_before_visiting_entries() {
    for (format, extension) in FORMATS {
        if skip_if_tool_missing(format) {
            continue;
        }
        let path = fixture("sample", extension);
        let archive_size = fs::metadata(&path).expect("metadata").len();

        let too_small_archive = ArchiveLimits {
            max_archive_size: archive_size - 1,
            ..ArchiveLimits::default()
        };
        let error =
            archive_entries(&path, format, &too_small_archive).expect_err("archive size limit");
        assert!(
            matches!(error, ArchiveError::LimitError { .. }),
            "{format}: unexpected error: {error}"
        );

        let too_few_items = ArchiveLimits {
            max_items: 3,
            ..ArchiveLimits::default()
        };
        let error = archive_entries(&path, format, &too_few_items).expect_err("item limit");
        assert!(
            matches!(error, ArchiveError::LimitError { .. }),
            "{format}: unexpected error: {error}"
        );

        let too_few_bytes = ArchiveLimits {
            max_total_bytes: 12,
            ..ArchiveLimits::default()
        };
        let error = archive_entries(&path, format, &too_few_bytes).expect_err("total bytes limit");
        assert!(
            matches!(error, ArchiveError::LimitError { .. }),
            "{format}: unexpected error: {error}"
        );

        let mut visited = 0;
        let error = archive_walk(&path, format, &too_few_items, |_| {
            visited += 1;
            WalkControl::Continue
        })
        .expect_err("walk limit");
        assert!(
            matches!(error, ArchiveError::LimitError { .. }),
            "{format}: unexpected error: {error}"
        );
        assert_eq!(
            visited, 0,
            "{format}: no entry may be visited after limit failure"
        );

        let allowed = ArchiveLimits {
            max_items: 4,
            max_total_bytes: 1000,
            max_archive_size: archive_size,
        };
        let entries = archive_entries(&path, format, &allowed)
            .unwrap_or_else(|error| panic!("{format}: {error}"));
        assert_eq!(entries.len(), 4, "{format}");
    }
}
