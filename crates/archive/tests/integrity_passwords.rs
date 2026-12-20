//! Integration tests for archive integrity tests and password-protected archives.

use std::fs;
use std::path::{Path, PathBuf};

use rcommander_archive::{
    AddOptions, ArchiveError, ArchiveFormat, ArchiveLimits, CreateFormat, CreationOptions,
    ExtractionOptions, IntegrityOptions, add_to_archive, archive_entries,
    archive_entries_with_password, archive_walk_with_password, create_archive, detect_format,
    extract_archive, seven_z_available, test_archive_integrity, unrar_available,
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

const PASSWORD: &str = "rcommander-test-secret";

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
        eprintln!("skipping {format} integrity test: external tool is not installed");
        true
    }
}

fn create_encrypted_archive(
    temp: &TempDir,
    create_format: CreateFormat,
    extension: &str,
) -> PathBuf {
    let source = temp.path().join(format!("source-{extension}"));
    fs::create_dir_all(source.join("sub")).expect("source dirs");
    fs::write(source.join("secret.txt"), b"top secret\n").expect("secret file");
    fs::write(source.join("sub/nested.txt"), b"nested secret\n").expect("nested file");
    let archive = temp.path().join(format!("encrypted.{extension}"));
    create_archive(
        create_format,
        &source,
        &archive,
        &CreationOptions {
            password: Some(PASSWORD.to_owned()),
            ..CreationOptions::default()
        },
    )
    .unwrap_or_else(|error| panic!("{create_format}: cannot create encrypted archive: {error}"));
    archive
}

#[test]
fn integrity_accepts_valid_archives_and_rejects_corruption() {
    let options = IntegrityOptions::default();
    for (format, extension) in FORMATS {
        if skip_if_tool_missing(format) {
            continue;
        }
        let sample = fixture("sample", extension);
        let report = test_archive_integrity(&sample, &options)
            .unwrap_or_else(|error| panic!("{format}: valid archive failed: {error}"));
        assert_eq!(report.format, format, "{format}");
        assert_eq!(report.entries, 4, "{format}");
        assert!(report.total_bytes > 0, "{format}");

        let empty = fixture("empty", extension);
        let report = test_archive_integrity(&empty, &options)
            .unwrap_or_else(|error| panic!("{format}: empty archive failed: {error}"));
        assert_eq!(report.format, format, "{format}");
        assert_eq!(report.entries, 0, "{format}");
        assert_eq!(report.total_bytes, 0, "{format}");

        let temp = TempDir::new().expect("tempdir");
        let truncated = temp.path().join(format!("truncated.{extension}"));
        let bytes = fs::read(&sample).expect("sample bytes");
        assert!(bytes.len() > 2, "{format}: sample too small");
        let keep = if format == ArchiveFormat::Tar {
            600
        } else {
            bytes.len() / 2
        };
        fs::write(&truncated, &bytes[..keep]).expect("write truncated");

        let error = match test_archive_integrity(&truncated, &options) {
            Ok(report) => panic!("{format}: truncated archive passed: {report:?}"),
            Err(error) => error,
        };
        assert!(
            matches!(error, ArchiveError::IntegrityFailed { ref path, .. } if path == &truncated),
            "{format}: unexpected error: {error}"
        );
        assert!(
            !error.to_string().contains(PASSWORD),
            "{format}: password leaked: {error}"
        );
    }

    // Payload corruption with intact headers: ZIP CRC mismatch and RAR CRC
    // mismatch must both be detected even though listing still succeeds.
    let temp = TempDir::new().expect("tempdir");
    let source = temp.path().join("zip-source");
    fs::create_dir_all(&source).expect("source dir");
    fs::write(source.join("data.txt"), b"payload-payload-payload\n").expect("data");
    let zip_archive = temp.path().join("payload.zip");
    create_archive(
        CreateFormat::Zip,
        &source,
        &zip_archive,
        &CreationOptions {
            compression_level: 0,
            ..CreationOptions::default()
        },
    )
    .expect("create stored zip");
    let mut zip_bytes = fs::read(&zip_archive).expect("zip bytes");
    let data_offset = zip_bytes
        .windows(b"payload-payload-payload\n".len())
        .position(|window| window == b"payload-payload-payload\n")
        .expect("stored zip payload");
    zip_bytes[data_offset] ^= 0x01;
    fs::write(&zip_archive, &zip_bytes).expect("write corrupt zip");
    let error = test_archive_integrity(&zip_archive, &options).expect_err("zip CRC mismatch");
    assert!(
        matches!(error, ArchiveError::IntegrityFailed { .. }),
        "unexpected error: {error}"
    );

    if unrar_available() {
        let rar_archive = temp.path().join("payload.rar");
        fs::copy(fixture("sample", "rar"), &rar_archive).expect("copy rar");
        let mut rar_bytes = fs::read(&rar_archive).expect("rar bytes");
        let rar_offset = rar_bytes
            .windows(b"hello\n".len())
            .position(|window| window == b"hello\n")
            .expect("rar payload");
        rar_bytes[rar_offset] ^= 0x01;
        fs::write(&rar_archive, &rar_bytes).expect("write corrupt rar");
        let error = test_archive_integrity(&rar_archive, &options).expect_err("rar CRC mismatch");
        assert!(
            matches!(error, ArchiveError::IntegrityFailed { .. }),
            "unexpected error: {error}"
        );
    }

    let unknown = temp.path().join("unknown.bin");
    fs::write(&unknown, b"not an archive").expect("unknown content");
    let error = test_archive_integrity(&unknown, &options).expect_err("unknown content");
    assert!(
        matches!(error, ArchiveError::UnsupportedFormat { .. }),
        "unexpected error: {error}"
    );
}

#[test]
fn encrypted_zip_and_7z_require_correct_password() {
    for (create_format, archive_format, extension) in [
        (CreateFormat::Zip, ArchiveFormat::Zip, "zip"),
        (CreateFormat::SevenZ, ArchiveFormat::SevenZ, "7z"),
    ] {
        if create_format == CreateFormat::SevenZ && !seven_z_available() {
            eprintln!("skipping 7z password test: 7z is not installed");
            continue;
        }
        let temp = TempDir::new().expect("tempdir");
        let archive = create_encrypted_archive(&temp, create_format, extension);
        assert_eq!(
            detect_format(&archive).expect("detect encrypted format"),
            archive_format,
            "{create_format}"
        );
        let limits = ArchiveLimits::default();

        let error = archive_entries(&archive, archive_format, &limits)
            .expect_err("listing without password must fail");
        assert!(
            matches!(error, ArchiveError::PasswordRequired { ref path } if path == &archive),
            "{create_format}: unexpected error: {error}"
        );

        let error = archive_entries_with_password(&archive, archive_format, &limits, Some("wrong"))
            .expect_err("listing with wrong password must fail");
        assert!(
            matches!(error, ArchiveError::InvalidPassword { ref path } if path == &archive),
            "{create_format}: unexpected error: {error}"
        );

        let entries =
            archive_entries_with_password(&archive, archive_format, &limits, Some(PASSWORD))
                .unwrap_or_else(|error| {
                    panic!("{create_format}: correct password failed: {error}")
                });
        let names: Vec<String> = entries
            .iter()
            .map(|entry| entry.relative_path.to_string_lossy().into_owned())
            .collect();
        assert!(names.iter().any(|name| name == "secret.txt"), "{names:?}");
        assert!(
            names.iter().any(|name| name == "sub/nested.txt"),
            "{names:?}"
        );

        let mut walked = Vec::new();
        archive_walk_with_password(&archive, archive_format, &limits, Some(PASSWORD), |entry| {
            walked.push(entry.relative_path.clone());
            rcommander_archive::WalkControl::Continue
        })
        .unwrap_or_else(|error| panic!("{create_format}: walk with password: {error}"));
        assert_eq!(walked.len(), entries.len(), "{create_format}");

        let target = temp.path().join("no-password");
        let error = extract_archive(
            &archive,
            &target,
            &ExtractionOptions {
                include_hidden: true,
                ..ExtractionOptions::default()
            },
        )
        .expect_err("extraction without password must fail");
        assert!(
            matches!(error, ArchiveError::PasswordRequired { ref path } if path == &archive),
            "{create_format}: unexpected error: {error}"
        );
        assert!(!target.exists(), "{create_format}");

        let target = temp.path().join("wrong-password");
        let error = extract_archive(
            &archive,
            &target,
            &ExtractionOptions {
                password: Some("wrong".to_owned()),
                ..ExtractionOptions::default()
            },
        )
        .expect_err("extraction with wrong password must fail");
        assert!(
            matches!(error, ArchiveError::InvalidPassword { ref path } if path == &archive),
            "{create_format}: unexpected error: {error}"
        );
        assert!(!target.exists(), "{create_format}");

        let target = temp.path().join("correct-password");
        let report = extract_archive(
            &archive,
            &target,
            &ExtractionOptions {
                password: Some(PASSWORD.to_owned()),
                include_hidden: true,
                ..ExtractionOptions::default()
            },
        )
        .unwrap_or_else(|error| panic!("{create_format}: extraction with password: {error}"));
        assert!(
            report.errors.is_empty(),
            "{create_format}: {:?}",
            report.errors
        );
        assert_eq!(report.extracted, 2, "{create_format}");
        assert_eq!(
            fs::read_to_string(target.join("secret.txt")).expect("secret.txt"),
            "top secret\n",
            "{create_format}"
        );
        assert_eq!(
            fs::read_to_string(target.join("sub/nested.txt")).expect("nested.txt"),
            "nested secret\n",
            "{create_format}"
        );

        let error = test_archive_integrity(&archive, &IntegrityOptions::default())
            .expect_err("integrity without password must fail");
        assert!(
            matches!(error, ArchiveError::PasswordRequired { ref path } if path == &archive),
            "{create_format}: unexpected error: {error}"
        );
        let error = test_archive_integrity(
            &archive,
            &IntegrityOptions {
                password: Some("wrong".to_owned()),
                ..IntegrityOptions::default()
            },
        )
        .expect_err("integrity with wrong password must fail");
        assert!(
            matches!(error, ArchiveError::InvalidPassword { ref path } if path == &archive),
            "{create_format}: unexpected error: {error}"
        );
        assert!(!error.to_string().contains(PASSWORD));
        assert!(!error.to_string().contains("wrong"));

        let report = test_archive_integrity(
            &archive,
            &IntegrityOptions {
                password: Some(PASSWORD.to_owned()),
                ..IntegrityOptions::default()
            },
        )
        .unwrap_or_else(|error| panic!("{create_format}: integrity with password: {error}"));
        assert_eq!(report.format, archive_format, "{create_format}");
        assert_eq!(report.entries, entries.len(), "{create_format}");
        assert!(report.total_bytes > 0, "{create_format}");

        // Options must never expose the password in Debug output.
        let creation = CreationOptions {
            password: Some(PASSWORD.to_owned()),
            ..CreationOptions::default()
        };
        let extraction = ExtractionOptions {
            password: Some(PASSWORD.to_owned()),
            ..ExtractionOptions::default()
        };
        let integrity = IntegrityOptions {
            password: Some(PASSWORD.to_owned()),
            ..IntegrityOptions::default()
        };
        let add = AddOptions {
            password: Some(PASSWORD.to_owned()),
            ..AddOptions::default()
        };
        for debug in [
            format!("{creation:?}"),
            format!("{extraction:?}"),
            format!("{integrity:?}"),
            format!("{add:?}"),
        ] {
            assert!(
                !debug.contains(PASSWORD),
                "password leaked in Debug: {debug}"
            );
            assert!(debug.contains("<redacted>"), "not redacted: {debug}");
        }
    }
}

#[test]
fn encrypted_archive_can_be_repacked_with_password() {
    for (create_format, archive_format, extension) in [
        (CreateFormat::Zip, ArchiveFormat::Zip, "zip"),
        (CreateFormat::SevenZ, ArchiveFormat::SevenZ, "7z"),
    ] {
        if create_format == CreateFormat::SevenZ && !seven_z_available() {
            eprintln!("skipping 7z encrypted repack test: 7z is not installed");
            continue;
        }
        let temp = TempDir::new().expect("tempdir");
        let archive = create_encrypted_archive(&temp, create_format, extension);
        let before = fs::read(&archive).expect("original encrypted bytes");

        let addition = temp.path().join("added.txt");
        fs::write(&addition, b"added secret\n").expect("added file");

        let error = add_to_archive(
            &archive,
            std::slice::from_ref(&addition),
            &AddOptions::default(),
        )
        .expect_err("repack without password must fail");
        assert!(
            matches!(error, ArchiveError::PasswordRequired { ref path } if path == &archive),
            "{create_format}: unexpected error: {error}"
        );
        assert_eq!(fs::read(&archive).expect("unchanged archive"), before);

        let error = add_to_archive(
            &archive,
            std::slice::from_ref(&addition),
            &AddOptions {
                password: Some("wrong".to_owned()),
                ..AddOptions::default()
            },
        )
        .expect_err("repack with wrong password must fail");
        assert!(
            matches!(error, ArchiveError::InvalidPassword { ref path } if path == &archive),
            "{create_format}: unexpected error: {error}"
        );
        assert_eq!(fs::read(&archive).expect("unchanged archive"), before);

        let report = add_to_archive(
            &archive,
            std::slice::from_ref(&addition),
            &AddOptions {
                password: Some(PASSWORD.to_owned()),
                ..AddOptions::default()
            },
        )
        .unwrap_or_else(|error| panic!("{create_format}: encrypted repack failed: {error}"));
        assert_eq!(report.added, 1, "{create_format}");
        assert_eq!(report.replaced, 0, "{create_format}");

        let entries = archive_entries_with_password(
            &archive,
            archive_format,
            &ArchiveLimits::default(),
            Some(PASSWORD),
        )
        .unwrap_or_else(|error| panic!("{create_format}: entries after repack: {error}"));
        let names: Vec<String> = entries
            .iter()
            .map(|entry| entry.relative_path.to_string_lossy().into_owned())
            .collect();
        assert!(names.iter().any(|name| name == "secret.txt"), "{names:?}");
        assert!(names.iter().any(|name| name == "added.txt"), "{names:?}");
        let report = test_archive_integrity(
            &archive,
            &IntegrityOptions {
                password: Some(PASSWORD.to_owned()),
                ..IntegrityOptions::default()
            },
        )
        .unwrap_or_else(|error| panic!("{create_format}: integrity after repack: {error}"));
        assert_eq!(report.entries, entries.len(), "{create_format}");

        let target = temp.path().join("repacked-out");
        extract_archive(
            &archive,
            &target,
            &ExtractionOptions {
                password: Some(PASSWORD.to_owned()),
                include_hidden: true,
                ..ExtractionOptions::default()
            },
        )
        .unwrap_or_else(|error| panic!("{create_format}: extract repacked: {error}"));
        assert_eq!(
            fs::read_to_string(target.join("added.txt")).expect("added.txt"),
            "added secret\n",
            "{create_format}"
        );
        assert_eq!(
            fs::read_to_string(target.join("secret.txt")).expect("secret.txt"),
            "top secret\n",
            "{create_format}"
        );
    }
}

#[test]
fn integrity_enforces_limits_and_reports_missing_file() {
    let temp = TempDir::new().expect("tempdir");
    let missing = temp.path().join("missing.zip");
    let error = test_archive_integrity(&missing, &IntegrityOptions::default())
        .expect_err("missing archive");
    assert!(
        matches!(error, ArchiveError::Io { .. }),
        "unexpected error: {error}"
    );

    let sample = fixture("sample", "tar");
    let error = test_archive_integrity(
        &sample,
        &IntegrityOptions {
            limits: ArchiveLimits {
                max_items: 2,
                ..ArchiveLimits::default()
            },
            ..IntegrityOptions::default()
        },
    )
    .expect_err("item limit");
    assert!(
        matches!(error, ArchiveError::LimitError { .. }),
        "unexpected error: {error}"
    );

    let unsafe_archive = fixture("traversal", "tar");
    let error = test_archive_integrity(&unsafe_archive, &IntegrityOptions::default())
        .expect_err("traversal archive");
    assert!(
        matches!(error, ArchiveError::PathTraversal { .. }),
        "unexpected error: {error}"
    );
}
