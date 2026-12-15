//! Checks that shared test fixtures exist and work in an isolated directory.

use std::fs;
use std::path::PathBuf;

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("fixtures")
}

#[test]
fn fixture_directory_exists() {
    assert!(
        fixtures_dir().is_dir(),
        "missing fixture directory: {}",
        fixtures_dir().display()
    );
}

#[test]
fn sample_fixture_has_expected_content() {
    let content = fs::read_to_string(fixtures_dir().join("sample.txt"))
        .expect("sample fixture must be readable UTF-8");

    assert_eq!(content, "rcommander test fixture\nsecond line\n");
}

#[test]
fn fixture_can_be_copied_into_a_temporary_directory() {
    let temp = tempfile::tempdir().expect("temporary directory");
    let source = fixtures_dir().join("sample.txt");
    let target = temp.path().join("sample.txt");

    fs::copy(&source, &target).expect("copy fixture into temporary directory");

    assert_eq!(
        fs::read_to_string(&target).expect("read copied fixture"),
        fs::read_to_string(&source).expect("read source fixture")
    );
}

#[test]
fn missing_fixture_reports_not_found() {
    let error = fs::read(fixtures_dir().join("does-not-exist.txt"))
        .expect_err("missing fixture must not be readable");

    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
}
