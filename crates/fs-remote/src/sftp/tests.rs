//! Offline unit tests for the SFTP backend.
//!
//! These tests never open a network connection. They cover configuration
//! validation, host key verification against a temporary `known_hosts` file,
//! attribute mapping and error mapping. The live round trip lives in
//! `tests/sftp_integration.rs` and is ignored by default.

use super::*;
use std::fs;

use rcommander_core::CoreError;

/// A fixed, public ed25519 key used only as a test fixture.
const KEY_ONE: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIL29I/RBWZhXEtsD3c7BK0xMkB38kBcMUzzBGm3NQGW3";
/// A second, different public key so a mismatch can be tested.
const KEY_TWO: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIHJk3qetj5av7y4G/5LtWEF6c2EdjUNJJT21lre5PsUY";

fn public_key(encoded: &str) -> PublicKey {
    russh::keys::parse_public_key_base64(encoded).expect("the fixture key must parse")
}

fn known_hosts_line(host_entry: &str, key: &PublicKey) -> String {
    format!(
        "{host_entry} {}\n",
        key.to_openssh().expect("the fixture key must encode")
    )
}

fn status(code: StatusCode, message: &str) -> Status {
    Status {
        id: 1,
        status_code: code,
        error_message: message.to_owned(),
        language_tag: "en".to_owned(),
    }
}

// ========== Capabilities ==========

#[test]
fn capabilities_are_honest() {
    let capabilities = backend_capabilities();

    assert!(!capabilities.atomic_rename);
    assert!(!capabilities.chmod);
    assert!(!capabilities.chown);
    assert!(!capabilities.symlink);
    assert!(!capabilities.hardlink);
    assert!(!capabilities.resume);
    assert!(capabilities.streaming);
}

// ========== Configuration ==========

fn valid_config(known_hosts: &Path) -> SftpConfig {
    SftpConfig::new("example.com", "alice", SftpAuth::Agent).with_known_hosts_file(known_hosts)
}

#[test]
fn a_complete_configuration_resolves_the_known_hosts_file() {
    let directory = tempfile::tempdir().expect("temp directory");
    let known_hosts = directory.path().join("known_hosts");
    let config = valid_config(&known_hosts);

    assert_eq!(
        config.validate().expect("the configuration is valid"),
        known_hosts
    );
}

#[test]
fn empty_hosts_and_usernames_are_refused() {
    let directory = tempfile::tempdir().expect("temp directory");
    let known_hosts = directory.path().join("known_hosts");

    let empty_host =
        SftpConfig::new("", "alice", SftpAuth::Agent).with_known_hosts_file(&known_hosts);
    assert!(matches!(
        empty_host.validate(),
        Err(CoreError::Config { .. })
    ));

    let whitespace_host =
        SftpConfig::new("bad host", "alice", SftpAuth::Agent).with_known_hosts_file(&known_hosts);
    assert!(matches!(
        whitespace_host.validate(),
        Err(CoreError::Config { .. })
    ));

    let empty_username =
        SftpConfig::new("example.com", "", SftpAuth::Agent).with_known_hosts_file(&known_hosts);
    assert!(matches!(
        empty_username.validate(),
        Err(CoreError::Config { .. })
    ));

    let control_username = SftpConfig::new("example.com", "ali\nce", SftpAuth::Agent)
        .with_known_hosts_file(&known_hosts);
    assert!(matches!(
        control_username.validate(),
        Err(CoreError::Config { .. })
    ));
}

#[test]
fn invalid_ports_timeouts_and_paths_are_refused() {
    let directory = tempfile::tempdir().expect("temp directory");
    let known_hosts = directory.path().join("known_hosts");

    let zero_port = valid_config(&known_hosts).with_port(0);
    assert!(matches!(
        zero_port.validate(),
        Err(CoreError::Config { .. })
    ));

    let zero_timeout = valid_config(&known_hosts).with_timeout(Duration::ZERO);
    assert!(matches!(
        zero_timeout.validate(),
        Err(CoreError::Config { .. })
    ));

    let empty_key = SftpConfig::new("example.com", "alice", SftpAuth::KeyFile(PathBuf::new()))
        .with_known_hosts_file(&known_hosts);
    assert!(matches!(
        empty_key.validate(),
        Err(CoreError::Config { .. })
    ));

    let empty_known_hosts =
        SftpConfig::new("example.com", "alice", SftpAuth::Agent).with_known_hosts_file("");
    assert!(matches!(
        empty_known_hosts.validate(),
        Err(CoreError::Config { .. })
    ));
}

#[test]
fn debug_output_does_not_reveal_the_user_name() {
    let config = SftpConfig::new("example.com", "secret-user", SftpAuth::Agent);
    let rendered = format!("{config:?}");

    assert!(!rendered.contains("secret-user"));
    assert!(rendered.contains("<redacted>"));
}

#[test]
fn rsa_keys_request_a_sha2_hash() {
    assert_eq!(rsa_hash_alg(true), Some(HashAlg::Sha256));
    assert_eq!(rsa_hash_alg(false), None);
}

// ========== Host key verification ==========

#[test]
fn a_recorded_host_key_is_accepted() {
    let directory = tempfile::tempdir().expect("temp directory");
    let known_hosts = directory.path().join("known_hosts");
    let key = public_key(KEY_ONE);
    fs::write(&known_hosts, known_hosts_line("example.com", &key)).expect("fixture");

    assert_eq!(
        verify_host_key("example.com", 22, &key, &known_hosts, false),
        Ok(HostKeyOutcome::Known)
    );
}

#[test]
fn a_host_with_two_competing_keys_is_refused() {
    let directory = tempfile::tempdir().expect("temp directory");
    let known_hosts = directory.path().join("known_hosts");
    let first = public_key(KEY_ONE);
    let second = public_key(KEY_TWO);
    let mut contents = known_hosts_line("example.com", &first);
    contents.push_str(&known_hosts_line("example.com", &second));
    fs::write(&known_hosts, contents).expect("fixture");

    // The `known_hosts` reader refuses a file that records two different keys
    // of the same algorithm for one host, so neither key is accepted.
    assert!(
        verify_host_key("example.com", 22, &first, &known_hosts, false).is_err(),
        "a competing key must be refused"
    );
    assert!(
        verify_host_key("example.com", 22, &second, &known_hosts, false).is_err(),
        "a competing key must be refused"
    );
}

#[test]
fn an_unknown_host_key_is_refused_and_names_the_fingerprint() {
    let directory = tempfile::tempdir().expect("temp directory");
    let known_hosts = directory.path().join("known_hosts");
    let key = public_key(KEY_ONE);
    fs::write(&known_hosts, "").expect("fixture");

    let error = verify_host_key("example.com", 22, &key, &known_hosts, false)
        .expect_err("an unknown key must be refused");

    assert!(error.contains("is not in"), "{error}");
    assert!(error.contains(&fingerprint(&key)), "{error}");
}

#[test]
fn a_changed_host_key_is_refused_even_with_trust_on_first_use() {
    let directory = tempfile::tempdir().expect("temp directory");
    let known_hosts = directory.path().join("known_hosts");
    let recorded = public_key(KEY_ONE);
    let presented = public_key(KEY_TWO);
    fs::write(&known_hosts, known_hosts_line("example.com", &recorded)).expect("fixture");

    let error = verify_host_key("example.com", 22, &presented, &known_hosts, true)
        .expect_err("a changed key must be refused");

    assert!(error.contains("changed"), "{error}");
}

#[test]
fn trust_on_first_use_records_the_key_and_then_accepts_it() {
    let directory = tempfile::tempdir().expect("temp directory");
    let known_hosts = directory.path().join("known_hosts");
    let key = public_key(KEY_ONE);
    fs::write(&known_hosts, "").expect("fixture");

    let learned = verify_host_key("example.com", 22, &key, &known_hosts, true)
        .expect("the key must be learned");
    assert_eq!(learned, HostKeyOutcome::Learned(fingerprint(&key)));

    let contents = fs::read_to_string(&known_hosts).expect("the file was written");
    assert!(contents.contains("example.com"), "{contents}");
    assert!(
        contents.contains(&key.to_openssh().expect("encode")),
        "{contents}"
    );

    assert_eq!(
        verify_host_key("example.com", 22, &key, &known_hosts, false),
        Ok(HostKeyOutcome::Known)
    );
}

#[test]
fn a_non_default_port_is_recorded_with_brackets() {
    let directory = tempfile::tempdir().expect("temp directory");
    let known_hosts = directory.path().join("known_hosts");
    let key = public_key(KEY_ONE);
    fs::write(&known_hosts, known_hosts_line("[example.com]:2222", &key)).expect("fixture");

    assert_eq!(
        verify_host_key("example.com", 2222, &key, &known_hosts, false),
        Ok(HostKeyOutcome::Known)
    );
    assert!(
        verify_host_key("example.com", 22, &key, &known_hosts, false).is_err(),
        "the key must not match on another port"
    );
}

#[test]
fn a_missing_known_hosts_file_treats_every_key_as_unknown() {
    let directory = tempfile::tempdir().expect("temp directory");
    let known_hosts = directory.path().join("does-not-exist");
    let key = public_key(KEY_ONE);

    assert!(verify_host_key("example.com", 22, &key, &known_hosts, false).is_err());
}

// ========== Attribute mapping ==========

#[test]
fn regular_file_attributes_are_mapped() {
    let attributes = FileAttributes {
        size: Some(1234),
        uid: Some(1000),
        gid: Some(1001),
        permissions: Some(0o100644),
        mtime: Some(1_600_000_000),
        ..FileAttributes::default()
    };

    let metadata = metadata_from_attributes(&attributes, false, None);

    assert_eq!(metadata.kind, FileKind::Regular);
    assert_eq!(metadata.size, 1234);
    assert_eq!(metadata.permissions, 0o644);
    assert_eq!(metadata.uid, 1000);
    assert_eq!(metadata.gid, 1001);
    assert_eq!(
        metadata.modified,
        Some(UNIX_EPOCH + Duration::from_secs(1_600_000_000))
    );
    assert!(!metadata.target_is_directory);
}

#[test]
fn directory_attributes_keep_only_permission_bits() {
    let attributes = FileAttributes {
        permissions: Some(0o040755),
        ..FileAttributes::default()
    };

    let metadata = metadata_from_attributes(&attributes, true, None);

    assert_eq!(metadata.kind, FileKind::Directory);
    assert_eq!(metadata.permissions, 0o755);
    assert!(metadata.target_is_directory);
    assert_eq!(metadata.modified, None);
}

#[test]
fn a_zero_mtime_is_reported_as_unknown() {
    let attributes = FileAttributes {
        mtime: Some(0),
        ..FileAttributes::default()
    };

    assert_eq!(
        metadata_from_attributes(&attributes, false, None).modified,
        None
    );
}

#[test]
fn every_sftp_file_type_maps_to_a_core_kind() {
    assert_eq!(kind_from_type(FileType::Dir), FileKind::Directory);
    assert_eq!(kind_from_type(FileType::File), FileKind::Regular);
    assert_eq!(kind_from_type(FileType::Symlink), FileKind::Symlink);
    assert_eq!(kind_from_type(FileType::Other), FileKind::Other);
}

// ========== Error mapping ==========

#[test]
fn a_missing_remote_path_becomes_not_found() {
    let error = map_error(
        "example.com:22",
        Path::new("/missing"),
        "read",
        russh_sftp::client::error::Error::Status(status(StatusCode::NoSuchFile, "gone")),
    );

    match error {
        CoreError::Io { path, source } => {
            assert_eq!(path, PathBuf::from("/missing"));
            assert_eq!(source.kind(), io::ErrorKind::NotFound);
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

#[test]
fn a_permission_error_becomes_permission_denied() {
    let error = map_error(
        "example.com:22",
        Path::new("/private"),
        "write",
        russh_sftp::client::error::Error::Status(status(StatusCode::PermissionDenied, "denied")),
    );

    match error {
        CoreError::Io { source, .. } => {
            assert_eq!(source.kind(), io::ErrorKind::PermissionDenied);
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

#[test]
fn a_generic_status_becomes_a_remote_error() {
    let error = map_error(
        "example.com:22",
        Path::new("/data"),
        "write",
        russh_sftp::client::error::Error::Status(status(StatusCode::Failure, "disk full")),
    );

    match error {
        CoreError::Remote {
            operation,
            path,
            reason,
        } => {
            assert_eq!(operation, "write");
            assert_eq!(path, PathBuf::from("/data"));
            assert!(reason.contains("disk full"), "{reason}");
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

#[test]
fn a_timeout_becomes_a_connection_error() {
    let error = map_error(
        "example.com:22",
        Path::new("/data"),
        "list",
        russh_sftp::client::error::Error::Timeout,
    );

    assert!(matches!(error, CoreError::Connection { .. }));
}

#[test]
fn server_text_is_stripped_of_control_characters() {
    let rendered = describe_status(
        &status(StatusCode::Failure, "bad\u{1b}[31m\nmessage"),
        StatusCode::Failure,
    );

    assert!(!rendered.contains('\u{1b}'));
    assert!(!rendered.contains('\n'));
}

#[test]
fn server_text_is_length_capped() {
    let long = "x".repeat(MAX_ERROR_TEXT * 3);
    let rendered = describe_status(&status(StatusCode::Failure, &long), StatusCode::Failure);

    assert!(rendered.len() <= MAX_ERROR_TEXT + 32, "{}", rendered.len());
}

#[test]
fn an_empty_server_message_falls_back_to_the_status_code() {
    let rendered = describe_status(&status(StatusCode::Failure, ""), StatusCode::Failure);

    assert_eq!(rendered, StatusCode::Failure.to_string());
}

// ========== Helpers ==========

#[test]
fn temporary_names_are_unique_and_prefixed() {
    let first = unique_temp_name(TEMP_PREFIX);
    let second = unique_temp_name(TEMP_PREFIX);

    assert!(first.starts_with(TEMP_PREFIX));
    assert!(second.starts_with(TEMP_PREFIX));
    assert_ne!(first, second);
}

#[test]
fn host_key_failures_are_recorded_once() {
    let cell = Mutex::new(None);
    record_failure(&cell, "refused".to_owned());

    assert_eq!(take_failure(&cell), Some("refused".to_owned()));
    assert_eq!(take_failure(&cell), None);
}
