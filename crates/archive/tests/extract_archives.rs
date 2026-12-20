//! Integration tests for safe archive extraction.

use std::fs;
use std::io::Write as _;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use rcommander_archive::{
    ArchiveError, ArchiveFormat, ExtractOutcome, ExtractionOptions, archive_entries,
    extract_archive, extract_selected_entries, extract_zip_archive, extract_zip_entry,
    seven_z_available, unrar_available, zip_entry_count, zip_entry_name, zip_entry_size,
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

fn all_files(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries {
            let entry = entry.expect("dir entry");
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path).expect("symlink_metadata");
            if metadata.file_type().is_dir() {
                stack.push(path.clone());
            }
            files.push(path);
        }
    }
    files.sort();
    files
}

fn assert_no_temp_files(root: &Path) {
    let leftovers: Vec<_> = all_files(root)
        .into_iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(".rcommander-tmp-"))
        })
        .collect();
    assert!(leftovers.is_empty(), "leftover temp files: {leftovers:?}");
}

fn write_tar(path: &Path, entries: &[(&str, &[u8])]) {
    let file = fs::File::create(path).expect("create tar");
    let mut builder = tar::Builder::new(file);
    for (name, data) in entries {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        header.set_mtime(0);
        builder
            .append_data(&mut header, name, *data)
            .expect("append tar entry");
    }
    builder.finish().expect("finish tar");
}

fn write_tar_with_empty_dir(path: &Path) {
    let file = fs::File::create(path).expect("create tar");
    let mut builder = tar::Builder::new(file);
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(tar::EntryType::Directory);
    header.set_size(0);
    header.set_mode(0o755);
    header.set_mtime(0);
    builder
        .append_data(&mut header, "empty/deep/", std::io::empty())
        .expect("append dir");
    builder.finish().expect("finish tar");
}

fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let file = fs::File::create(path).expect("create zip");
    let mut writer = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .unix_permissions(0o644);
    for (name, data) in entries {
        writer.start_file(*name, options).expect("start zip file");
        writer.write_all(data).expect("write zip data");
    }
    writer.finish().expect("finish zip");
}

#[test]
fn extracts_sample_archives_in_all_formats() {
    let options = ExtractionOptions {
        preserve_symlinks: true,
        include_hidden: true,
        ..ExtractionOptions::default()
    };
    for (format, extension) in FORMATS {
        if skip_if_tool_missing(format) {
            continue;
        }
        let temp = TempDir::new().expect("tempdir");
        let target = temp.path().join("out");
        let report = extract_archive(&fixture("sample", extension), &target, &options)
            .unwrap_or_else(|error| panic!("{format}: {error}"));

        assert!(report.errors.is_empty(), "{format}: {:?}", report.errors);
        assert_eq!(report.extracted, 2, "{format}");
        assert_eq!(report.symlinks_created, 1, "{format}");
        assert_eq!(report.directories_created, 1, "{format}");
        assert_eq!(
            fs::read_to_string(target.join("top.txt")).expect("top.txt"),
            "hello\n",
            "{format}"
        );
        assert_eq!(
            fs::read_to_string(target.join("sub/b.txt")).expect("sub/b.txt"),
            "world!\n",
            "{format}"
        );
        assert!(target.join("empty").is_dir(), "{format}");
        let link_metadata = fs::symlink_metadata(target.join("link.txt")).expect("link metadata");
        assert!(link_metadata.file_type().is_symlink(), "{format}");
        assert_eq!(
            fs::read_link(target.join("link.txt")).expect("read link"),
            Path::new("top.txt"),
            "{format}"
        );
        assert_no_temp_files(&target);
    }
}

#[test]
fn extracts_empty_archives_and_creates_target_directory() {
    let options = ExtractionOptions::default();
    for (format, extension) in FORMATS {
        if skip_if_tool_missing(format) {
            continue;
        }
        let temp = TempDir::new().expect("tempdir");
        let target = temp.path().join("out");
        let report = extract_archive(&fixture("empty", extension), &target, &options)
            .unwrap_or_else(|error| panic!("{format}: {error}"));
        assert!(report.is_empty(), "{format}");
        assert!(report.errors.is_empty(), "{format}");
        assert!(target.is_dir(), "{format}");
        assert!(all_files(&target).is_empty(), "{format}");
    }
}

#[test]
fn extracts_selected_entries_only() {
    let options = ExtractionOptions {
        preserve_symlinks: true,
        ..ExtractionOptions::default()
    };
    for (format, extension) in FORMATS {
        if skip_if_tool_missing(format) {
            continue;
        }
        let archive = fixture("sample", extension);
        let temp = TempDir::new().expect("tempdir");

        let target = temp.path().join("sub");
        let report = extract_selected_entries(&archive, &target, &[PathBuf::from("sub")], &options)
            .unwrap_or_else(|error| panic!("{format}: {error}"));
        assert!(report.errors.is_empty(), "{format}: {:?}", report.errors);
        assert_eq!(report.extracted, 1, "{format}");
        assert!(target.join("sub/b.txt").is_file(), "{format}");
        assert!(!target.join("top.txt").exists(), "{format}");
        assert!(!target.join("link.txt").exists(), "{format}");

        let target = temp.path().join("one");
        let report =
            extract_selected_entries(&archive, &target, &[PathBuf::from("top.txt")], &options)
                .unwrap_or_else(|error| panic!("{format}: {error}"));
        assert_eq!(report.extracted, 1, "{format}");
        assert_eq!(
            fs::read_to_string(target.join("top.txt")).expect("top.txt"),
            "hello\n",
            "{format}"
        );
        assert_eq!(all_files(&target).len(), 1, "{format}");

        let empty_target = temp.path().join("empty-selection");
        let report = extract_selected_entries(&archive, &empty_target, &[], &options)
            .unwrap_or_else(|error| panic!("{format}: {error}"));
        assert!(report.is_empty(), "{format}");
        assert!(!empty_target.exists(), "{format}");

        let missing_target = temp.path().join("missing-selection");
        let error = extract_selected_entries(
            &archive,
            &missing_target,
            &[PathBuf::from("does-not-exist")],
            &options,
        )
        .expect_err("missing selection");
        assert!(
            matches!(
                error,
                ArchiveError::EntryNotFound { ref path }
                    if path == Path::new("does-not-exist")
            ),
            "{format}: unexpected error: {error}"
        );
        assert!(!missing_target.exists(), "{format}");
    }
}

#[test]
fn rejects_unsafe_archives_before_writing() {
    let options = ExtractionOptions::default();
    for (format, extension) in FORMATS {
        if skip_if_tool_missing(format) {
            continue;
        }
        let temp = TempDir::new().expect("tempdir");

        let target = temp.path().join("traversal");
        let error = extract_archive(&fixture("traversal", extension), &target, &options)
            .expect_err("traversal");
        assert!(
            matches!(
                error,
                ArchiveError::PathTraversal { ref path }
                    if path == Path::new("../../escape")
            ),
            "{format}: unexpected error: {error}"
        );
        assert!(
            !target.exists(),
            "{format}: target created for rejected archive"
        );

        let target = temp.path().join("symlink");
        let error = extract_archive(&fixture("symlink-escape", extension), &target, &options)
            .expect_err("escaping symlink");
        assert!(
            matches!(
                error,
                ArchiveError::UnsafeSymlink { ref path, ref target }
                    if path == Path::new("link") && target == Path::new("../../escape")
            ),
            "{format}: unexpected error: {error}"
        );
        assert!(
            !target.exists(),
            "{format}: target created for rejected archive"
        );
    }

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
        let temp = TempDir::new().expect("tempdir");
        let target = temp.path().join("absolute");
        let error = extract_archive(&fixture("absolute", extension), &target, &options)
            .expect_err("absolute path");
        assert!(
            matches!(
                error,
                ArchiveError::AbsolutePath { ref path } if path == Path::new("/etc/passwd")
            ),
            "{format}: unexpected error: {error}"
        );
        assert!(
            !target.exists(),
            "{format}: target created for rejected archive"
        );
    }
}

#[test]
fn enforces_extraction_limits_before_writing() {
    let options = ExtractionOptions::default();
    for (format, extension) in FORMATS {
        if skip_if_tool_missing(format) {
            continue;
        }
        let archive = fixture("sample", extension);
        let archive_size = fs::metadata(&archive).expect("metadata").len();
        let temp = TempDir::new().expect("tempdir");

        let target = temp.path().join("archive-size");
        let report = extract_archive(
            &archive,
            &target,
            &ExtractionOptions {
                max_archive_size: archive_size - 1,
                ..options.clone()
            },
        )
        .expect_err("archive size limit");
        assert!(
            matches!(report, ArchiveError::LimitError { .. }),
            "{format}: unexpected error: {report}"
        );
        assert!(!target.exists(), "{format}");

        let target = temp.path().join("items");
        let error = extract_archive(
            &archive,
            &target,
            &ExtractionOptions {
                max_items: 2,
                ..options.clone()
            },
        )
        .expect_err("item limit");
        assert!(
            matches!(error, ArchiveError::LimitError { .. }),
            "{format}: unexpected error: {error}"
        );
        assert!(!target.exists(), "{format}");

        let target = temp.path().join("bytes");
        let error = extract_archive(
            &archive,
            &target,
            &ExtractionOptions {
                max_total_bytes: 12,
                ..options.clone()
            },
        )
        .expect_err("total bytes limit");
        assert!(
            matches!(error, ArchiveError::LimitError { .. }),
            "{format}: unexpected error: {error}"
        );
        assert!(!target.exists(), "{format}");

        let target = temp.path().join("allowed");
        let report = extract_archive(
            &archive,
            &target,
            &ExtractionOptions {
                max_items: 3,
                max_total_bytes: 13,
                max_archive_size: archive_size,
                ..options.clone()
            },
        )
        .unwrap_or_else(|error| panic!("{format}: {error}"));
        assert_eq!(report.extracted, 2, "{format}");
        assert_eq!(report.skipped, 1, "{format}");
    }
}

#[test]
fn existing_target_requires_overwrite_and_is_kept_on_failure() {
    let temp = TempDir::new().expect("tempdir");
    let target = temp.path().join("out");
    fs::create_dir(&target).expect("target");
    fs::write(target.join("top.txt"), "existing\n").expect("existing file");

    let options = ExtractionOptions::default();
    let report = extract_archive(&fixture("sample", "tar"), &target, &options).expect("extract");
    assert_eq!(report.extracted, 1);
    assert_eq!(report.errors.len(), 1);
    assert!(
        matches!(
            &report.errors[0],
            ArchiveError::AlreadyExists { path } if path == &target.join("top.txt")
        ),
        "unexpected errors: {:?}",
        report.errors
    );
    assert_eq!(
        fs::read_to_string(target.join("top.txt")).expect("existing"),
        "existing\n"
    );
    assert_eq!(
        fs::read_to_string(target.join("sub/b.txt")).expect("nested"),
        "world!\n"
    );
    assert_no_temp_files(&target);

    let overwrite = ExtractionOptions {
        overwrite: true,
        ..ExtractionOptions::default()
    };
    let report = extract_archive(&fixture("sample", "tar"), &target, &overwrite).expect("extract");
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(
        fs::read_to_string(target.join("top.txt")).expect("overwritten"),
        "hello\n"
    );
    assert_no_temp_files(&target);
}

#[test]
fn failed_extraction_keeps_existing_target_and_leaves_no_partial_file() {
    let temp = TempDir::new().expect("tempdir");
    let archive = temp.path().join("truncated.tar");
    write_tar(&archive, &[("top.txt", &[b'x'; 100])]);
    let full_len = fs::metadata(&archive).expect("metadata").len();
    assert!(full_len > 562);
    let file = fs::OpenOptions::new()
        .write(true)
        .open(&archive)
        .expect("open archive");
    file.set_len(512 + 50).expect("truncate archive");

    let target = temp.path().join("out");
    fs::create_dir(&target).expect("target");
    fs::write(target.join("top.txt"), "keep\n").expect("existing file");

    let options = ExtractionOptions {
        overwrite: true,
        ..ExtractionOptions::default()
    };
    let error = extract_archive(&archive, &target, &options).expect_err("truncated archive");
    assert!(
        matches!(error, ArchiveError::ReadError { .. }),
        "unexpected error: {error}"
    );
    assert_eq!(
        fs::read_to_string(target.join("top.txt")).expect("existing"),
        "keep\n"
    );
    assert_no_temp_files(&target);
}

#[test]
fn refuses_symlinked_parent_directories_in_target() {
    let temp = TempDir::new().expect("tempdir");
    let target = temp.path().join("out");
    fs::create_dir(&target).expect("target");
    let outside = temp.path().join("outside");
    fs::create_dir(&outside).expect("outside");
    std::os::unix::fs::symlink(&outside, target.join("sub")).expect("symlink parent");

    let report = extract_archive(
        &fixture("sample", "tar"),
        &target,
        &ExtractionOptions::default(),
    )
    .expect("extract");
    assert!(
        report.errors.iter().any(|error| matches!(
            error,
            ArchiveError::UnsafeTargetPath { path, .. } if path == &target.join("sub")
        )),
        "unexpected errors: {:?}",
        report.errors
    );
    assert!(!outside.join("b.txt").exists());
    assert!(target.join("top.txt").is_file());

    let target_link = temp.path().join("target-link");
    fs::create_dir(&target_link).expect("target link dir");
    fs::write(target_link.join("top.txt"), "keep\n").expect("keep");
    let outside_file = outside.join("precious.txt");
    fs::write(&outside_file, "precious\n").expect("outside file");
    fs::remove_file(target_link.join("top.txt")).expect("remove keep");
    std::os::unix::fs::symlink(&outside_file, target_link.join("top.txt")).expect("symlink file");
    let overwrite = ExtractionOptions {
        overwrite: true,
        ..ExtractionOptions::default()
    };
    let report = extract_archive(&fixture("sample", "tar"), &target_link, &overwrite)
        .expect("extract over symlink");
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(
        fs::read_to_string(&outside_file).expect("outside file"),
        "precious\n"
    );
    assert_eq!(
        fs::read_to_string(target_link.join("top.txt")).expect("replaced symlink"),
        "hello\n"
    );
}

#[test]
fn hidden_files_follow_include_hidden() {
    let temp = TempDir::new().expect("tempdir");
    let tar = temp.path().join("hidden.tar");
    write_tar(
        &tar,
        &[(".secret", b"hidden\n"), ("visible.txt", b"shown\n")],
    );
    let zip_path = temp.path().join("hidden.zip");
    write_zip(
        &zip_path,
        &[(".secret", b"hidden\n"), ("visible.txt", b"shown\n")],
    );

    for archive in [&tar, &zip_path] {
        let target = temp.path().join(format!(
            "without-{}",
            archive.extension().unwrap().to_string_lossy()
        ));
        let report =
            extract_archive(archive, &target, &ExtractionOptions::default()).expect("extract");
        assert_eq!(report.extracted, 1);
        assert_eq!(report.skipped, 1);
        assert!(!target.join(".secret").exists());
        assert_eq!(
            fs::read_to_string(target.join("visible.txt")).expect("visible"),
            "shown\n"
        );

        let target = temp.path().join(format!(
            "with-{}",
            archive.extension().unwrap().to_string_lossy()
        ));
        let report = extract_archive(
            archive,
            &target,
            &ExtractionOptions {
                include_hidden: true,
                ..ExtractionOptions::default()
            },
        )
        .expect("extract");
        assert_eq!(report.extracted, 2);
        assert_eq!(
            fs::read_to_string(target.join(".secret")).expect("hidden"),
            "hidden\n"
        );
    }
}

#[test]
fn symlinks_are_skipped_unless_preserved() {
    for (format, extension) in FORMATS {
        if skip_if_tool_missing(format) {
            continue;
        }
        let temp = TempDir::new().expect("tempdir");
        let archive = fixture("sample", extension);

        let target = temp.path().join("skip");
        let report = extract_archive(&archive, &target, &ExtractionOptions::default())
            .unwrap_or_else(|error| panic!("{format}: {error}"));
        assert_eq!(report.symlinks_created, 0, "{format}");
        assert_eq!(report.skipped, 1, "{format}");
        assert!(!target.join("link.txt").exists(), "{format}");

        let target = temp.path().join("preserve");
        let report = extract_archive(
            &archive,
            &target,
            &ExtractionOptions {
                preserve_symlinks: true,
                ..ExtractionOptions::default()
            },
        )
        .unwrap_or_else(|error| panic!("{format}: {error}"));
        assert_eq!(report.symlinks_created, 1, "{format}");
        assert_eq!(
            fs::read_link(target.join("link.txt")).expect("read link"),
            Path::new("top.txt"),
            "{format}"
        );
    }
}

#[test]
fn extracts_deep_paths_and_empty_directories() {
    let temp = TempDir::new().expect("tempdir");
    let tar = temp.path().join("deep.tar");
    write_tar(&tar, &[("a/b/c/d/e/f.txt", b"deep\n")]);
    let zip_path = temp.path().join("deep.zip");
    write_zip(&zip_path, &[("a/b/c/d/e/f.txt", b"deep\n")]);

    for archive in [&tar, &zip_path] {
        let target = temp.path().join(format!(
            "deep-{}",
            archive.extension().unwrap().to_string_lossy()
        ));
        let report =
            extract_archive(archive, &target, &ExtractionOptions::default()).expect("extract");
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(
            fs::read_to_string(target.join("a/b/c/d/e/f.txt")).expect("deep file"),
            "deep\n"
        );
    }

    let empty_dirs = temp.path().join("empty-dirs.tar");
    write_tar_with_empty_dir(&empty_dirs);
    let target = temp.path().join("empty-dirs-out");
    let report =
        extract_archive(&empty_dirs, &target, &ExtractionOptions::default()).expect("extract");
    assert_eq!(report.directories_created, 1);
    assert!(target.join("empty/deep").is_dir());
}

#[test]
fn read_only_mode_refuses_extraction_without_writing() {
    let temp = TempDir::new().expect("tempdir");
    let target = temp.path().join("out");
    let options = ExtractionOptions {
        read_only: true,
        ..ExtractionOptions::default()
    };
    let error = extract_archive(&fixture("sample", "zip"), &target, &options)
        .expect_err("read-only extraction");
    assert!(
        matches!(error, ArchiveError::ReadOnly),
        "unexpected: {error}"
    );
    assert!(!target.exists());

    let error = extract_archive(&fixture("traversal", "zip"), &target, &options)
        .expect_err("read-only check precedes validation");
    assert!(
        matches!(error, ArchiveError::ReadOnly),
        "unexpected: {error}"
    );
    assert!(!target.exists());
}

#[test]
fn read_only_target_directory_reports_exact_path() {
    let temp = TempDir::new().expect("tempdir");
    let target = temp.path().join("out");
    fs::create_dir(&target).expect("target");
    fs::set_permissions(&target, fs::Permissions::from_mode(0o555)).expect("chmod target");
    let probe = target.join("probe");
    if fs::File::create(&probe).is_ok() {
        let _ = fs::remove_file(&probe);
        let _ = fs::set_permissions(&target, fs::Permissions::from_mode(0o755));
        eprintln!("skipping read-only target test: process can write to read-only directories");
        return;
    }

    let report = extract_archive(
        &fixture("sample", "tar"),
        &target,
        &ExtractionOptions::default(),
    )
    .expect("extract");
    assert_eq!(report.extracted, 0);
    assert!(
        report.errors.iter().any(|error| matches!(
            error,
            ArchiveError::Io { path, .. } if path == &target.join("top.txt")
        )),
        "unexpected errors: {:?}",
        report.errors
    );
    let _ = fs::set_permissions(&target, fs::Permissions::from_mode(0o755));
    assert_no_temp_files(&target);
}

#[test]
fn zip_helpers_delegate_to_safe_extraction() {
    let sample = fixture("sample", "zip");
    assert_eq!(zip_entry_count(&sample).expect("count"), 4);
    let mut top_index = None;
    for index in 0..4 {
        let name = zip_entry_name(&sample, index).expect("entry name");
        if name == "top.txt" {
            top_index = Some(index);
            assert_eq!(zip_entry_size(&sample, index).expect("entry size"), 6);
        }
    }
    let top_index = top_index.expect("top.txt index");

    let temp = TempDir::new().expect("tempdir");
    let target = temp.path().join("out");
    let outcome = extract_zip_entry(&sample, top_index, &target, &ExtractionOptions::default())
        .expect("extract entry");
    assert!(
        matches!(outcome, ExtractOutcome::Extracted { ref output_path }
            if output_path == &target.join("top.txt")),
        "unexpected outcome: {outcome:?}"
    );
    assert_eq!(
        fs::read_to_string(target.join("top.txt")).expect("top.txt"),
        "hello\n"
    );

    let error = extract_zip_archive(
        &fixture("traversal", "zip"),
        &temp.path().join("bad"),
        &ExtractionOptions::default(),
    )
    .expect_err("traversal");
    assert!(
        matches!(error, ArchiveError::PathTraversal { .. }),
        "unexpected: {error}"
    );

    let entries = archive_entries(
        &sample,
        ArchiveFormat::Zip,
        &rcommander_archive::ArchiveLimits::default(),
    )
    .expect("entries");
    assert_eq!(entries.len(), 4);
}
