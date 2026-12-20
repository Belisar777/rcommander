//! Integration tests for safe archive repacking (adding entries).

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use rcommander_archive::{
    AddOptions, ArchiveError, ArchiveFormat, ArchiveLimits, CreateFormat, CreationOptions,
    ExtractionOptions, add_to_archive, archive_entries, create_archive, detect_format,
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
        eprintln!("skipping 7z add test: 7z is not installed");
        true
    } else {
        false
    }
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

fn create_base_archive(
    temp: &TempDir,
    create_format: CreateFormat,
    extension: &str,
) -> (PathBuf, PathBuf) {
    let base = temp.path().join("base");
    fs::create_dir_all(base.join("sub")).expect("base dirs");
    fs::create_dir_all(base.join("empty")).expect("base empty dir");
    fs::write(base.join("keep.txt"), b"keep\n").expect("keep file");
    fs::write(base.join("sub/original.txt"), b"orig\n").expect("original file");
    fs::write(base.join(".hidden"), b"hidden\n").expect("hidden file");
    symlink("keep.txt", base.join("link.txt")).expect("base symlink");
    let archive = temp.path().join(format!("archive.{extension}"));
    let options = CreationOptions {
        preserve_symlinks: true,
        ..CreationOptions::default()
    };
    create_archive(create_format, &base, &archive, &options).expect("create base archive");
    (base, archive)
}

fn entry_names(archive: &Path, format: ArchiveFormat) -> Vec<String> {
    archive_entries(archive, format, &ArchiveLimits::default())
        .expect("archive entries")
        .into_iter()
        .map(|entry| entry.relative_path.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn adds_file_and_directory_preserving_existing_entries() {
    for (create_format, archive_format, extension) in FORMATS {
        if skip_if_tool_missing(create_format) {
            continue;
        }
        let temp = TempDir::new().expect("tempdir");
        let (_base, archive) = create_base_archive(&temp, create_format, extension);
        let original_bytes = fs::read(&archive).expect("original archive bytes");

        let additions = temp.path().join("additions");
        fs::create_dir_all(additions.join("nested/deepempty")).expect("addition dirs");
        fs::write(additions.join("new.txt"), b"new\n").expect("new file");
        fs::write(additions.join("nested/inner.txt"), b"inner\n").expect("inner file");

        let options = AddOptions {
            preserve_symlinks: true,
            ..AddOptions::default()
        };
        let report = add_to_archive(
            &archive,
            &[additions.join("new.txt"), additions.join("nested")],
            &options,
        )
        .unwrap_or_else(|error| panic!("{create_format}: {error}"));
        assert_eq!(report.added, 4, "{create_format}");
        assert_eq!(report.skipped, 0, "{create_format}");
        assert_eq!(report.replaced, 0, "{create_format}");
        assert_ne!(
            fs::read(&archive).expect("archive bytes"),
            original_bytes,
            "{create_format}"
        );
        assert_eq!(
            detect_format(&archive).expect("detect format"),
            archive_format,
            "{create_format}"
        );
        assert_no_temp_files(temp.path());

        let names = entry_names(&archive, archive_format);
        for expected in [
            "keep.txt",
            "sub",
            "sub/original.txt",
            "empty",
            ".hidden",
            "link.txt",
            "new.txt",
            "nested",
            "nested/inner.txt",
            "nested/deepempty",
        ] {
            assert!(
                names.iter().any(|name| name == expected),
                "{create_format}: missing {expected} in {names:?}"
            );
        }

        let output = temp.path().join("out");
        let extract_options = ExtractionOptions {
            preserve_symlinks: true,
            include_hidden: true,
            ..ExtractionOptions::default()
        };
        let extract_report = extract_archive(&archive, &output, &extract_options)
            .unwrap_or_else(|error| panic!("{create_format}: {error}"));
        assert!(extract_report.errors.is_empty(), "{create_format}");
        assert_eq!(
            fs::read_to_string(output.join("keep.txt")).expect("keep"),
            "keep\n"
        );
        assert_eq!(
            fs::read_to_string(output.join("new.txt")).expect("new"),
            "new\n"
        );
        assert_eq!(
            fs::read_to_string(output.join("nested/inner.txt")).expect("inner"),
            "inner\n"
        );
        assert!(output.join("nested/deepempty").is_dir());
        assert!(output.join("empty").is_dir());
        assert_eq!(
            fs::read_to_string(output.join(".hidden")).expect("hidden"),
            "hidden\n"
        );
        let link = fs::symlink_metadata(output.join("link.txt")).expect("link metadata");
        assert!(link.file_type().is_symlink());
        assert_eq!(
            fs::read_link(output.join("link.txt")).expect("read link"),
            Path::new("keep.txt")
        );
        assert_no_temp_files(temp.path());
    }
}

#[test]
fn add_symlink_options_and_existing_symlinks_are_preserved() {
    let temp = TempDir::new().expect("tempdir");
    let (base, archive) = create_base_archive(&temp, CreateFormat::Tar, "tar");
    let original_bytes = fs::read(&archive).expect("original archive bytes");
    let additions = temp.path().join("additions");
    fs::create_dir_all(&additions).expect("additions dir");
    fs::write(additions.join("new.txt"), b"new\n").expect("new file");
    symlink("keep.txt", additions.join("safe_link")).expect("safe link");
    symlink("../../outside", additions.join("escape")).expect("escape link");

    // Without preserve_symlinks the new link is skipped, but the existing
    // archive link stays intact.
    let report = add_to_archive(
        &archive,
        &[additions.join("new.txt"), additions.join("safe_link")],
        &AddOptions::default(),
    )
    .expect("add without symlinks");
    assert_eq!(report.added, 1);
    assert_eq!(report.skipped, 1);
    let names = entry_names(&archive, ArchiveFormat::Tar);
    assert!(names.iter().any(|name| name == "link.txt"));
    assert!(names.iter().any(|name| name == "new.txt"));
    assert!(!names.iter().any(|name| name == "safe_link"));

    // With preserve_symlinks the safe link is stored as a link.
    let report = add_to_archive(
        &archive,
        &[additions.join("safe_link")],
        &AddOptions {
            preserve_symlinks: true,
            ..AddOptions::default()
        },
    )
    .expect("add safe symlink");
    assert_eq!(report.added, 1);
    let entries =
        archive_entries(&archive, ArchiveFormat::Tar, &ArchiveLimits::default()).expect("entries");
    let link = entries
        .iter()
        .find(|entry| entry.relative_path == Path::new("safe_link"))
        .expect("safe link entry");
    assert!(link.is_symlink);
    assert_eq!(link.symlink_target.as_deref(), Some(Path::new("keep.txt")));

    // An escaping symlink is refused and the archive remains unchanged.
    let before = fs::read(&archive).expect("archive before escape");
    let error = add_to_archive(
        &archive,
        &[additions.join("escape")],
        &AddOptions {
            preserve_symlinks: true,
            ..AddOptions::default()
        },
    )
    .expect_err("escaping symlink");
    assert!(
        matches!(error, ArchiveError::UnsafeSymlink { .. }),
        "unexpected error: {error}"
    );
    assert_eq!(fs::read(&archive).expect("archive after escape"), before);
    assert_ne!(before, original_bytes);
    assert!(base.is_dir());
    assert_no_temp_files(temp.path());
}

#[test]
fn name_collision_requires_replace_option_and_directory_merges() {
    let temp = TempDir::new().expect("tempdir");
    let base = temp.path().join("base");
    fs::create_dir_all(base.join("folder")).expect("base folder");
    fs::write(base.join("a.txt"), b"original\n").expect("a.txt");
    fs::write(base.join("folder/old.txt"), b"old\n").expect("old.txt");
    let archive = temp.path().join("archive.tar");
    create_archive(
        CreateFormat::Tar,
        &base,
        &archive,
        &CreationOptions::default(),
    )
    .expect("create archive");
    let original_bytes = fs::read(&archive).expect("original bytes");

    let additions = temp.path().join("additions");
    fs::create_dir_all(additions.join("folder")).expect("addition folder");
    fs::write(additions.join("a.txt"), b"replacement\n").expect("replacement");
    fs::write(additions.join("folder/new.txt"), b"new\n").expect("new.txt");

    let error = add_to_archive(&archive, &[additions.join("a.txt")], &AddOptions::default())
        .expect_err("collision without replace");
    assert!(
        matches!(
            error,
            ArchiveError::EntryCollision { ref entry, .. } if entry == Path::new("a.txt")
        ),
        "unexpected error: {error}"
    );
    assert_eq!(
        fs::read(&archive).expect("unchanged archive"),
        original_bytes
    );
    assert_no_temp_files(temp.path());

    let report = add_to_archive(
        &archive,
        &[additions.join("a.txt")],
        &AddOptions {
            replace_existing: true,
            ..AddOptions::default()
        },
    )
    .expect("replace existing entry");
    assert_eq!(report.added, 1);
    assert_eq!(report.replaced, 1);

    // Adding a directory that already exists merges its contents.
    let report = add_to_archive(
        &archive,
        &[additions.join("folder")],
        &AddOptions::default(),
    )
    .expect("merge directory");
    assert_eq!(report.added, 2);
    assert_eq!(report.replaced, 0);

    let output = temp.path().join("out");
    extract_archive(&archive, &output, &ExtractionOptions::default()).expect("extract");
    assert_eq!(
        fs::read_to_string(output.join("a.txt")).expect("a.txt"),
        "replacement\n"
    );
    assert_eq!(
        fs::read_to_string(output.join("folder/old.txt")).expect("old"),
        "old\n"
    );
    assert_eq!(
        fs::read_to_string(output.join("folder/new.txt")).expect("new"),
        "new\n"
    );
    assert_no_temp_files(temp.path());
}

#[test]
fn failure_during_repack_preserves_original_archive_and_cleans_temp() {
    let temp = TempDir::new().expect("tempdir");
    let base = temp.path().join("base");
    fs::create_dir_all(&base).expect("base dir");
    fs::write(base.join("keep.txt"), b"keep\n").expect("keep");
    let archive = temp.path().join("archive.zip");
    create_archive(
        CreateFormat::Zip,
        &base,
        &archive,
        &CreationOptions::default(),
    )
    .expect("create archive");
    let original_bytes = fs::read(&archive).expect("original bytes");

    // Read-only mode refuses before touching anything.
    let error = add_to_archive(
        &archive,
        &[base.join("keep.txt")],
        &AddOptions {
            read_only: true,
            ..AddOptions::default()
        },
    )
    .expect_err("read-only");
    assert!(matches!(error, ArchiveError::ReadOnly));
    assert_eq!(
        fs::read(&archive).expect("archive after read-only"),
        original_bytes
    );

    // Invalid compression option is refused before touching anything.
    let error = add_to_archive(
        &archive,
        &[base.join("keep.txt")],
        &AddOptions {
            compression_level: 10,
            ..AddOptions::default()
        },
    )
    .expect_err("invalid compression");
    assert!(matches!(error, ArchiveError::CreationError { .. }));
    assert_eq!(
        fs::read(&archive).expect("archive after bad option"),
        original_bytes
    );

    // An unreadable added file fails during the repack; the original archive
    // must stay byte-for-byte intact and no temp data may remain.
    let additions = temp.path().join("additions");
    fs::create_dir_all(&additions).expect("additions dir");
    let unreadable = additions.join("unreadable.txt");
    fs::write(&unreadable, b"secret\n").expect("unreadable file");
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).expect("chmod unreadable");
    if fs::File::open(&unreadable).is_ok() {
        eprintln!("skipping repack write failure test: privileges ignore mode 000");
        return;
    }
    let error = add_to_archive(&archive, &[unreadable], &AddOptions::default())
        .expect_err("unreadable source must fail");
    assert!(
        matches!(error, ArchiveError::Io { .. }),
        "unexpected error: {error}"
    );
    assert_eq!(
        fs::read(&archive).expect("archive after failure"),
        original_bytes
    );
    let names = entry_names(&archive, ArchiveFormat::Zip);
    assert_eq!(names, vec!["keep.txt"]);
    assert_no_temp_files(temp.path());
}

#[test]
fn unsupported_formats_and_invalid_archives_are_rejected() {
    let fixture_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/archives");
    let source = TempDir::new().expect("tempdir");
    let add_source = source.path().join("new.txt");
    fs::write(&add_source, b"new\n").expect("new file");

    for name in ["sample.tar.xz", "sample.rar"] {
        let fixture = fixture_dir.join(name);
        let temp = TempDir::new().expect("tempdir");
        let archive = temp.path().join(name);
        fs::copy(&fixture, &archive).expect("copy fixture");
        let before = fs::read(&archive).expect("fixture bytes");
        let error = add_to_archive(
            &archive,
            std::slice::from_ref(&add_source),
            &AddOptions::default(),
        )
        .expect_err("read-only format must be rejected");
        assert!(
            matches!(error, ArchiveError::UnsupportedFormat { .. }),
            "{name}: unexpected error: {error}"
        );
        assert_eq!(fs::read(&archive).expect("archive unchanged"), before);
        assert_no_temp_files(temp.path());
    }

    let temp = TempDir::new().expect("tempdir");
    let unknown = temp.path().join("unknown.bin");
    fs::write(&unknown, b"this is not an archive").expect("unknown content");
    let before = fs::read(&unknown).expect("unknown bytes");
    let error = add_to_archive(
        &unknown,
        std::slice::from_ref(&add_source),
        &AddOptions::default(),
    )
    .expect_err("unknown content");
    assert!(
        matches!(error, ArchiveError::UnsupportedFormat { .. }),
        "unexpected error: {error}"
    );
    assert_eq!(fs::read(&unknown).expect("unknown unchanged"), before);

    let missing = temp.path().join("missing.zip");
    let error = add_to_archive(
        &missing,
        std::slice::from_ref(&add_source),
        &AddOptions::default(),
    )
    .expect_err("missing archive");
    assert!(
        matches!(error, ArchiveError::Io { .. }),
        "unexpected error: {error}"
    );
    assert!(!missing.exists());

    let directory_archive = temp.path().join("directory.zip");
    fs::create_dir_all(&directory_archive).expect("directory archive");
    let error = add_to_archive(&directory_archive, &[add_source], &AddOptions::default())
        .expect_err("directory archive");
    assert!(
        matches!(error, ArchiveError::CreationError { .. }),
        "unexpected error: {error}"
    );
    assert_no_temp_files(temp.path());
}
