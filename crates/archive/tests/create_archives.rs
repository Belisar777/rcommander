//! Integration tests for archive creation.

use std::ffi::OsString;
use std::fs;
use std::io::Read as _;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::Command;

use rcommander_archive::{
    ArchiveError, ArchiveFormat, ArchiveLimits, CreateFormat, CreationOptions, archive_entries,
    create_archive, create_tar_archive, create_tar_gz_archive, create_zip_archive, detect_format,
    extract_archive, seven_z_available,
};
use tempfile::TempDir;

const FORMATS: [(CreateFormat, ArchiveFormat, &str); 4] = [
    (CreateFormat::Tar, ArchiveFormat::Tar, "tar"),
    (CreateFormat::TarGz, ArchiveFormat::TarGz, "tar.gz"),
    (CreateFormat::Zip, ArchiveFormat::Zip, "zip"),
    (CreateFormat::SevenZ, ArchiveFormat::SevenZ, "7z"),
];

fn skip_if_tool_missing(format: CreateFormat) -> bool {
    if format == CreateFormat::SevenZ && !seven_z_available() {
        eprintln!("skipping 7z creation test: 7z is not installed");
        true
    } else {
        false
    }
}

fn sample_source() -> TempDir {
    let temp = TempDir::new().expect("tempdir");
    let root = temp.path().join("src");
    fs::create_dir_all(root.join("sub")).expect("sub dir");
    fs::create_dir_all(root.join("empty")).expect("empty dir");
    fs::write(root.join("top.txt"), b"hello\n").expect("top file");
    fs::write(root.join("sub/b.txt"), b"world!\n").expect("nested file");
    symlink("top.txt", root.join("link.txt")).expect("symlink");
    temp
}

#[test]
fn tar_creation_preserves_non_utf8_names_under_a_deep_source_path() {
    let temp = TempDir::new().expect("tempdir");
    let mut source = temp.path().join("source");
    fs::create_dir(&source).expect("source directory");
    for index in 0..22 {
        source.push(format!("d{index}-{}", "x".repeat(125)));
        fs::create_dir(&source).expect("create deep component");
    }
    assert!(source.as_os_str().len() > 2_700);

    let raw_name = OsString::from_vec(b"raw-\xff.txt".to_vec());
    fs::write(source.join(&raw_name), b"payload").expect("non-UTF8 file");
    let archive = temp.path().join("deep-source.tar");
    create_archive(
        CreateFormat::Tar,
        &source,
        &archive,
        &CreationOptions::default(),
    )
    .expect("create TAR from deep source");

    let entries =
        archive_entries(&archive, ArchiveFormat::Tar, &ArchiveLimits::default()).expect("walk TAR");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].relative_path, Path::new(&raw_name));
}

fn assert_no_temp_files(root: &Path) {
    let mut stack = vec![root.to_path_buf()];
    while let Some(directory) = stack.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries {
            let entry = entry.expect("dir entry");
            let path = entry.path();
            let name = entry.file_name();
            assert!(
                !name.to_string_lossy().starts_with(".rcommander-tmp-"),
                "leftover temp entry: {}",
                path.display()
            );
            if entry.file_type().expect("file type").is_dir() {
                stack.push(path);
            }
        }
    }
}

fn entry_names(root: &Path, format: ArchiveFormat) -> Vec<String> {
    archive_entries(root, format, &ArchiveLimits::default())
        .expect("archive entries")
        .into_iter()
        .map(|entry| entry.relative_path.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn creates_and_reads_all_formats_round_trip() {
    for (create_format, archive_format, extension) in FORMATS {
        if skip_if_tool_missing(create_format) {
            continue;
        }
        let temp = sample_source();
        let source = temp.path().join("src");
        let target = temp.path().join(format!("out.{extension}"));
        let options = CreationOptions {
            preserve_symlinks: true,
            ..CreationOptions::default()
        };

        let report = create_archive(create_format, &source, &target, &options)
            .unwrap_or_else(|error| panic!("{create_format}: {error}"));
        assert_eq!(report.added, 5, "{create_format}");
        assert_eq!(report.skipped, 0, "{create_format}");
        assert!(report.errors.is_empty(), "{create_format}");
        assert!(!report.truncated, "{create_format}");
        assert_no_temp_files(temp.path());

        assert_eq!(
            detect_format(&target).expect("detect format"),
            archive_format,
            "{create_format}"
        );

        let entries = archive_entries(&target, archive_format, &ArchiveLimits::default())
            .unwrap_or_else(|error| panic!("{create_format}: {error}"));
        let mut names: Vec<_> = entries
            .iter()
            .map(|entry| entry.relative_path.to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            vec!["empty", "link.txt", "sub", "sub/b.txt", "top.txt"],
            "{create_format}"
        );
        let link = entries
            .iter()
            .find(|entry| entry.relative_path == Path::new("link.txt"))
            .expect("link entry");
        assert!(link.is_symlink, "{create_format}");
        assert_eq!(link.symlink_target.as_deref(), Some(Path::new("top.txt")));
        let empty = entries
            .iter()
            .find(|entry| entry.relative_path == Path::new("empty"))
            .expect("empty dir entry");
        assert!(empty.is_directory, "{create_format}");

        let output = temp.path().join("out");
        let extract_options = rcommander_archive::ExtractionOptions {
            preserve_symlinks: true,
            include_hidden: true,
            ..rcommander_archive::ExtractionOptions::default()
        };
        let extract_report = extract_archive(&target, &output, &extract_options)
            .unwrap_or_else(|error| panic!("{create_format}: {error}"));
        assert!(extract_report.errors.is_empty(), "{create_format}");
        assert_eq!(
            fs::read_to_string(output.join("top.txt")).expect("top.txt"),
            "hello\n",
            "{create_format}"
        );
        assert_eq!(
            fs::read_to_string(output.join("sub/b.txt")).expect("sub/b.txt"),
            "world!\n",
            "{create_format}"
        );
        assert!(output.join("empty").is_dir(), "{create_format}");
        let link_metadata = fs::symlink_metadata(output.join("link.txt")).expect("link metadata");
        assert!(link_metadata.file_type().is_symlink(), "{create_format}");
        assert_eq!(
            fs::read_link(output.join("link.txt")).expect("read link"),
            Path::new("top.txt"),
            "{create_format}"
        );
        assert_no_temp_files(&output);
    }
}

#[test]
fn skips_symlinks_when_not_preserved_and_does_not_follow_them() {
    for (create_format, archive_format, extension) in FORMATS {
        if skip_if_tool_missing(create_format) {
            continue;
        }
        let temp = TempDir::new().expect("tempdir");
        let source = temp.path().join("src");
        fs::create_dir_all(source.join("sub")).expect("source dirs");
        fs::write(source.join("top.txt"), b"hello\n").expect("top file");
        fs::write(source.join("sub/b.txt"), b"world!\n").expect("nested file");
        fs::create_dir_all(source.join("empty")).expect("empty dir");
        // Both a relative and an absolute symlink must be skipped, never followed.
        symlink("top.txt", source.join("link.txt")).expect("relative symlink");
        symlink("/etc/passwd", source.join("sub/escape")).expect("absolute symlink");

        let target = temp.path().join(format!("out.{extension}"));
        let options = CreationOptions {
            preserve_symlinks: false,
            ..CreationOptions::default()
        };
        let report = create_archive(create_format, &source, &target, &options)
            .unwrap_or_else(|error| panic!("{create_format}: {error}"));
        assert_eq!(report.added, 4, "{create_format}");
        assert_eq!(report.skipped, 2, "{create_format}");

        let entries = archive_entries(&target, archive_format, &ArchiveLimits::default())
            .unwrap_or_else(|error| panic!("{create_format}: {error}"));
        let names: Vec<_> = entries
            .iter()
            .map(|entry| entry.relative_path.to_string_lossy().into_owned())
            .collect();
        assert!(
            !names.iter().any(|name| name == "link.txt"),
            "{create_format}"
        );
        assert!(
            !names.iter().any(|name| name == "sub/escape"),
            "{create_format}"
        );
        assert!(names.iter().any(|name| name == "empty"), "{create_format}");
        let passwd_entry = entries
            .iter()
            .find(|entry| entry.relative_path == Path::new("sub/escape"));
        assert!(
            passwd_entry.is_none(),
            "{create_format}: symlink was followed"
        );
    }
}

#[test]
fn rejects_unsafe_symlink_when_preserving() {
    let temp = TempDir::new().expect("tempdir");
    let source = temp.path().join("src");
    fs::create_dir_all(&source).expect("source dir");
    fs::write(source.join("top.txt"), b"hello\n").expect("top file");
    symlink("../../outside", source.join("escape")).expect("symlink");
    let target = temp.path().join("out.tar");
    let options = CreationOptions {
        preserve_symlinks: true,
        ..CreationOptions::default()
    };
    let error = create_tar_archive(&source, &target, &options).expect_err("unsafe symlink");
    assert!(
        matches!(error, ArchiveError::UnsafeSymlink { .. }),
        "unexpected error: {error}"
    );
    assert!(!target.exists());
    assert_no_temp_files(temp.path());
}

#[test]
fn existing_target_is_not_overwritten_without_permission() {
    let temp = sample_source();
    let source = temp.path().join("src");
    let target = temp.path().join("out.zip");
    fs::write(&target, b"original archive data").expect("existing target");

    let error = create_zip_archive(&source, &target, &CreationOptions::default())
        .expect_err("existing target");
    assert!(
        matches!(error, ArchiveError::AlreadyExists { ref path } if path == &target),
        "unexpected error: {error}"
    );
    assert_eq!(
        fs::read(&target).expect("target content"),
        b"original archive data"
    );
    assert_no_temp_files(temp.path());

    let overwrite = CreationOptions {
        overwrite: true,
        ..CreationOptions::default()
    };
    let report = create_zip_archive(&source, &target, &overwrite).expect("overwrite archive");
    assert_eq!(report.added, 4);
    assert_eq!(
        detect_format(&target).expect("detect replaced archive"),
        ArchiveFormat::Zip
    );
    assert_no_temp_files(temp.path());
}

#[test]
fn write_failure_preserves_existing_archive_and_cleans_temp() {
    let temp = TempDir::new().expect("tempdir");
    let source = temp.path().join("src");
    fs::create_dir_all(&source).expect("source dir");
    fs::write(source.join("ok.txt"), b"ok\n").expect("ok file");
    let unreadable = source.join("unreadable.txt");
    fs::write(&unreadable, b"secret\n").expect("unreadable file");
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).expect("chmod unreadable");
    if fs::File::open(&unreadable).is_ok() {
        eprintln!("skipping write failure test: running with privileges that ignore mode 000");
        return;
    }

    for (create_format, _archive_format, extension) in FORMATS {
        if skip_if_tool_missing(create_format) {
            continue;
        }
        let target = temp.path().join(format!("out.{extension}"));
        fs::write(&target, b"original archive data").expect("existing target");
        let options = CreationOptions {
            overwrite: true,
            ..CreationOptions::default()
        };
        let error = create_archive(create_format, &source, &target, &options)
            .expect_err("unreadable source must fail");
        assert!(
            matches!(
                error,
                ArchiveError::Io { .. } | ArchiveError::CreationFailed { .. }
            ),
            "{create_format}: unexpected error: {error}"
        );
        assert_eq!(
            fs::read(&target).expect("target content"),
            b"original archive data",
            "{create_format}"
        );
        assert_no_temp_files(temp.path());
    }
}

#[test]
fn empty_source_and_empty_directories_are_preserved() {
    for (create_format, archive_format, extension) in FORMATS {
        if skip_if_tool_missing(create_format) {
            continue;
        }
        let temp = TempDir::new().expect("tempdir");
        let source = temp.path().join("src");
        fs::create_dir_all(source.join("empty/deep")).expect("empty dirs");
        let target = temp.path().join(format!("out.{extension}"));
        let report = create_archive(create_format, &source, &target, &CreationOptions::default())
            .unwrap_or_else(|error| panic!("{create_format}: {error}"));
        assert_eq!(report.added, 2, "{create_format}");
        assert_eq!(
            entry_names(&target, archive_format),
            vec!["empty", "empty/deep"],
            "{create_format}"
        );
        let output = temp.path().join("out");
        extract_archive(
            &target,
            &output,
            &rcommander_archive::ExtractionOptions::default(),
        )
        .unwrap_or_else(|error| panic!("{create_format}: {error}"));
        assert!(output.join("empty/deep").is_dir(), "{create_format}");
        assert_no_temp_files(temp.path());
    }

    // Completely empty source directory.
    for (create_format, archive_format, extension) in FORMATS {
        if skip_if_tool_missing(create_format) {
            continue;
        }
        let temp = TempDir::new().expect("tempdir");
        let source = temp.path().join("src");
        fs::create_dir_all(&source).expect("empty source");
        let target = temp.path().join(format!("empty.{extension}"));
        let report = create_archive(create_format, &source, &target, &CreationOptions::default())
            .unwrap_or_else(|error| panic!("{create_format}: {error}"));
        assert_eq!(report.added, 0, "{create_format}");
        assert!(report.is_empty(), "{create_format}");
        assert_eq!(
            detect_format(&target).expect("detect empty archive"),
            archive_format,
            "{create_format}"
        );
        assert!(
            archive_entries(&target, archive_format, &ArchiveLimits::default())
                .expect("empty entries")
                .is_empty(),
            "{create_format}"
        );
        assert_no_temp_files(temp.path());
    }
}

#[test]
fn rejects_invalid_creation_options_and_formats() {
    let temp = sample_source();
    let source = temp.path().join("src");
    let target = temp.path().join("out.bin");

    let too_high = CreationOptions {
        compression_level: 10,
        ..CreationOptions::default()
    };
    let error = create_archive(CreateFormat::TarGz, &source, &target, &too_high)
        .expect_err("invalid compression level");
    assert!(matches!(error, ArchiveError::CreationError { .. }));

    let password_tar = CreationOptions {
        password: Some("secret".to_owned()),
        ..CreationOptions::default()
    };
    let error = create_tar_archive(&source, &target, &password_tar).expect_err("password for TAR");
    assert!(
        matches!(error, ArchiveError::CreationError { ref message } if message.contains("password")),
        "unexpected error: {error}"
    );
    let error =
        create_tar_gz_archive(&source, &target, &password_tar).expect_err("password for TAR.GZ");
    assert!(matches!(error, ArchiveError::CreationError { .. }));

    let empty_password = CreationOptions {
        password: Some(String::new()),
        ..CreationOptions::default()
    };
    let error = create_zip_archive(&source, &target, &empty_password).expect_err("empty password");
    assert!(matches!(error, ArchiveError::CreationError { .. }));

    let source_file = temp.path().join("not-a-dir");
    fs::write(&source_file, b"data").expect("source file");
    let error = create_zip_archive(&source_file, &target, &CreationOptions::default())
        .expect_err("source is a file");
    assert!(matches!(error, ArchiveError::CreationError { .. }));

    let target_dir = temp.path().join("target-dir");
    fs::create_dir_all(&target_dir).expect("target dir");
    let overwrite = CreationOptions {
        overwrite: true,
        ..CreationOptions::default()
    };
    let error =
        create_zip_archive(&source, &target_dir, &overwrite).expect_err("target is a directory");
    assert!(matches!(error, ArchiveError::CreationError { .. }));
    assert!(!target.exists());

    // RAR creation is intentionally not available (096 is read/extract only).
    let names: Vec<_> = [
        CreateFormat::Tar,
        CreateFormat::TarGz,
        CreateFormat::Zip,
        CreateFormat::SevenZ,
    ]
    .into_iter()
    .map(|format| format.to_string())
    .collect();
    assert_eq!(names, vec!["TAR", "TAR.GZ", "ZIP", "7z"]);
    assert!(!names.iter().any(|name| name.eq_ignore_ascii_case("rar")));
}

#[test]
fn creates_password_protected_zip_and_seven_z() {
    let temp = sample_source();
    let source = temp.path().join("src");
    let options = CreationOptions {
        password: Some("s3cret-pass".to_owned()),
        ..CreationOptions::default()
    };

    let zip_target = temp.path().join("secret.zip");
    create_zip_archive(&source, &zip_target, &options).expect("encrypted zip");
    let file = fs::File::open(&zip_target).expect("open zip");
    let mut archive = zip::ZipArchive::new(file).expect("read zip headers");
    let names: Vec<(usize, String)> = archive
        .file_names()
        .enumerate()
        .map(|(index, name)| (index, name.expect("entry name").into_owned()))
        .collect();
    let mut found_plaintext = false;
    let mut decrypted_top = false;
    for (index, name) in names {
        if name == "top.txt" {
            let mut reader = archive
                .by_index_decrypt(index, b"s3cret-pass")
                .expect("decrypt zip entry");
            let mut content = String::new();
            reader.read_to_string(&mut content).expect("read decrypted");
            assert_eq!(content, "hello\n");
            decrypted_top = true;
        } else if name == "sub/b.txt" {
            // Reading without a password must not return plaintext.
            if let Ok(mut reader) = archive.by_index(index) {
                let mut content = Vec::new();
                if reader.read_to_end(&mut content).is_ok() {
                    found_plaintext = String::from_utf8_lossy(&content).contains("world!");
                }
            }
        }
    }
    assert!(decrypted_top, "top.txt was not decrypted");
    assert!(!found_plaintext, "encrypted ZIP leaked plaintext");

    if !seven_z_available() {
        eprintln!("skipping encrypted 7z test: 7z is not installed");
        return;
    }
    let seven_target = temp.path().join("secret.7z");
    create_archive(CreateFormat::SevenZ, &source, &seven_target, &options).expect("encrypted 7z");
    let without_password = Command::new("7z")
        .args(["l", "-slt", "-ba", "-p-", "--"])
        .arg(&seven_target)
        .output()
        .expect("run 7z without password");
    assert!(
        !without_password.status.success(),
        "encrypted 7z headers should require a password"
    );
    let with_password = Command::new("7z")
        .args(["l", "-slt", "-ba", "-ps3cret-pass", "--"])
        .arg(&seven_target)
        .output()
        .expect("run 7z with password");
    assert!(
        with_password.status.success(),
        "7z with correct password failed: {}",
        String::from_utf8_lossy(&with_password.stderr)
    );
    let listing = String::from_utf8_lossy(&with_password.stdout);
    assert!(listing.contains("top.txt"));
}
