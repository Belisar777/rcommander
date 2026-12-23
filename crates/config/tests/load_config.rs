//! File loading, reload semantics and error reporting for configuration.
//!
//! Every test works inside its own temporary directory; no real user
//! configuration is read or written.

use std::fs;
use std::io;
use std::path::Path;

use rcommander_config::{ConfigLoadError, ConfigSource, ConfigStore, ReloadOutcome, SortKey};
use tempfile::TempDir;

/// Creates an isolated config home with an optional `config.toml` content.
fn config_home(content: Option<&str>) -> (TempDir, std::path::PathBuf) {
    let temp = tempfile::tempdir().expect("temporary directory");
    let directory = temp.path().join("rcommander");
    fs::create_dir_all(&directory).expect("create config directory");
    let path = directory.join("config.toml");

    if let Some(content) = content {
        fs::write(&path, content).expect("write config file");
    }

    (temp, path)
}

fn store_with(content: &str) -> (TempDir, ConfigStore) {
    let (temp, path) = config_home(Some(content));
    let store = ConfigStore::load(&path).expect("configuration must load");
    (temp, store)
}

#[test]
fn missing_file_yields_defaults_without_error() {
    let (_temp, path) = config_home(None);

    let store = ConfigStore::load(&path).expect("missing file is not an error");

    assert_eq!(store.source(), ConfigSource::Defaults);
    assert_eq!(store.config(), &rcommander_config::Config::default());
    assert_eq!(store.path(), path);
}

#[test]
fn valid_file_is_loaded() {
    let (_temp, store) = store_with("[panels]\nsort_by = \"size\"\n");

    assert_eq!(store.source(), ConfigSource::File);
    assert_eq!(store.config().panels.sort_by, SortKey::Size);
    assert_eq!(store.config().transfers.concurrency, 2);
}

#[test]
fn invalid_toml_names_the_path() {
    let (_temp, path) = config_home(Some("[panels]\nsort_by = ]\n"));

    let error = ConfigStore::load(&path).expect_err("broken TOML must be rejected");

    assert_eq!(error.path(), Some(path.as_path()));
    assert!(matches!(error, ConfigLoadError::Invalid { .. }));
    let message = error.to_string();
    assert!(message.contains("sort_by"), "message: {message}");
    assert!(
        message.contains(&path.display().to_string()),
        "message: {message}"
    );
}

#[test]
fn semantically_invalid_value_names_the_field() {
    let (_temp, path) = config_home(Some("[transfers]\nconcurrency = 0\n"));

    let error = ConfigStore::load(&path).expect_err("invalid value must be rejected");
    let message = error.to_string();

    assert!(
        message.contains("transfers.concurrency"),
        "message: {message}"
    );
    assert!(message.contains("at least 1"), "message: {message}");
}

#[test]
fn unreadable_path_is_reported_as_read_error() {
    let temp = tempfile::tempdir().expect("temporary directory");
    let directory = temp.path().join("rcommander").join("config.toml");
    // A directory where a file is expected makes reading fail on Linux.
    fs::create_dir_all(&directory).expect("create directory at config path");

    let error = ConfigStore::load(&directory).expect_err("directory must not load");

    assert!(matches!(error, ConfigLoadError::Read { .. }));
    assert!(error.to_string().contains("cannot read configuration"));
}

#[test]
fn non_utf8_content_is_reported_as_read_error() {
    let temp = tempfile::tempdir().expect("temporary directory");
    let path = temp.path().join("config.toml");
    fs::write(&path, [0xFF, 0xFE, 0x00]).expect("write invalid UTF-8");

    let error = ConfigStore::load(&path).expect_err("invalid UTF-8 must not load");

    assert_eq!(
        match error {
            ConfigLoadError::Read { source, .. } => source.kind(),
            other => panic!("unexpected error: {other}"),
        },
        io::ErrorKind::InvalidData
    );
}

#[test]
fn reload_applies_changed_values() {
    let (_temp, path) = config_home(Some("[panels]\nsort_by = \"name\"\n"));
    let mut store = ConfigStore::load(&path).expect("configuration must load");

    fs::write(&path, "[panels]\nsort_by = \"date\"\n").expect("rewrite config");

    assert_eq!(
        store.reload().expect("reload must succeed"),
        ReloadOutcome::Changed
    );
    assert_eq!(store.config().panels.sort_by, SortKey::Date);
}

#[test]
fn reload_without_changes_reports_unchanged() {
    let (_temp, mut store) = store_with("[general]\nshow_hidden = true\n");

    assert_eq!(
        store.reload().expect("reload must succeed"),
        ReloadOutcome::Unchanged
    );
}

#[test]
fn failed_reload_keeps_the_active_configuration() {
    let (_temp, path) = config_home(Some("[general]\nshow_hidden = true\n"));
    let mut store = ConfigStore::load(&path).expect("configuration must load");

    fs::write(&path, "[general]\nshow_hiden = true\n").expect("write broken config");
    let error = store.reload().expect_err("broken config must be rejected");

    assert!(error.to_string().contains("show_hiden"));
    assert!(
        store.config().general.show_hidden,
        "failed reload must not change the active configuration"
    );
    assert_eq!(store.source(), ConfigSource::File);
}

#[test]
fn deleted_file_keeps_the_active_configuration() {
    let (_temp, path) = config_home(Some("[general]\nshow_hidden = true\n"));
    let mut store = ConfigStore::load(&path).expect("configuration must load");

    fs::remove_file(&path).expect("remove config file");

    assert_eq!(
        store.reload().expect("reload must succeed"),
        ReloadOutcome::FileMissing
    );
    assert!(
        store.config().general.show_hidden,
        "a missing file must not silently replace the active configuration"
    );
    assert_eq!(store.source(), ConfigSource::File);
}

#[test]
fn file_created_after_startup_is_picked_up() {
    let (_temp, path) = config_home(None);
    let mut store = ConfigStore::load(&path).expect("missing file is not an error");

    fs::write(&path, "[transfers]\nconcurrency = 5\n").expect("create config file");

    assert_eq!(
        store.reload().expect("reload must succeed"),
        ReloadOutcome::Changed
    );
    assert_eq!(store.config().transfers.concurrency, 5);
    assert_eq!(store.source(), ConfigSource::File);
}

#[test]
fn read_error_during_reload_keeps_the_active_configuration() {
    let temp = tempfile::tempdir().expect("temporary directory");
    let path = temp.path().join("config.toml");
    fs::write(&path, "[transfers]\nconcurrency = 3\n").expect("write config");
    let mut store = ConfigStore::load(&path).expect("configuration must load");

    fs::remove_file(&path).expect("remove file");
    fs::create_dir(&path).expect("create directory in place of the file");

    let error = store
        .reload()
        .expect_err("directory cannot be read as a file");

    assert!(matches!(error, ConfigLoadError::Read { .. }));
    assert_eq!(store.config().transfers.concurrency, 3);
}

#[test]
fn display_of_reload_outcomes_is_human_readable() {
    for outcome in [
        ReloadOutcome::Changed,
        ReloadOutcome::Unchanged,
        ReloadOutcome::FileMissing,
    ] {
        assert!(!outcome.to_string().is_empty());
    }
}

#[test]
fn config_store_path_is_reported() {
    let (_temp, path) = config_home(None);
    let store = ConfigStore::load(&path).expect("missing file is not an error");

    assert_eq!(store.path(), Path::new(&path));
}

#[test]
fn saving_connection_profiles_writes_no_secrets_and_roundtrips() {
    let temp = tempfile::tempdir().expect("temporary directory");
    let path = temp.path().join("config").join("config.toml");
    let mut store = ConfigStore::load(&path).expect("missing config uses defaults");

    let mut config = rcommander_config::Config::default();
    config
        .connections
        .profiles
        .push(rcommander_config::ConnectionProfile {
            name: "nas".to_owned(),
            kind: rcommander_config::ConnectionKind::Smb,
            host: "smb.example.test".to_owned(),
            port: Some(1445),
            username: "alice".to_owned(),
            share: Some("Documents".to_owned()),
            domain: Some("WORKGROUP".to_owned()),
            tls_server_name: None,
            ca_cert_file: None,
            auth: None,
            key_file: None,
            known_hosts_file: None,
            trust_new_host_keys: None,
        });
    store.save_config(config.clone()).expect("save profiles");

    let text = fs::read_to_string(&path).expect("saved config readable");
    assert!(text.contains("connections.profiles"), "{text}");
    assert!(text.contains("smb.example.test"), "{text}");
    for forbidden in ["password", "passphrase", "token", "secret"] {
        assert!(!text.contains(forbidden), "{text}");
    }

    let reloaded = ConfigStore::load(&path).expect("saved config reloads");
    assert_eq!(reloaded.config(), &config);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&path)
            .expect("saved config metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }
}

#[test]
fn saving_an_invalid_profile_keeps_the_previous_file_unchanged() {
    let (_temp, path) = config_home(Some("[general]\nshow_hidden = true\n"));
    let mut store = ConfigStore::load(&path).expect("configuration must load");
    let original = fs::read_to_string(&path).expect("read original config");

    let mut invalid = rcommander_config::Config::default();
    invalid
        .connections
        .profiles
        .push(rcommander_config::ConnectionProfile {
            name: "broken".to_owned(),
            kind: rcommander_config::ConnectionKind::Sftp,
            host: "sftp.example.test".to_owned(),
            port: None,
            username: "alice".to_owned(),
            share: None,
            domain: None,
            tls_server_name: None,
            ca_cert_file: None,
            auth: Some(rcommander_config::ProfileSftpAuth::Key),
            key_file: None,
            known_hosts_file: None,
            trust_new_host_keys: None,
        });

    let error = store
        .save_config(invalid)
        .expect_err("missing key_file must reject the profile");
    let message = error.to_string();
    assert!(
        message.contains("connections.profiles[0].key_file"),
        "{message}"
    );
    assert_eq!(
        fs::read_to_string(&path).expect("original config still readable"),
        original
    );
    assert!(store.config().general.show_hidden);
}

#[test]
fn loading_a_profile_with_a_password_fails_and_names_the_field() {
    let (_temp, path) = config_home(Some(
        "[[connections.profiles]]\nname = \"nas\"\nkind = \"ftp\"\nhost = \"h\"\nusername = \"u\"\npassword = \"top-secret\"\n",
    ));

    let error = ConfigStore::load(&path).expect_err("sensitive key must be rejected");
    let message = error.to_string();
    assert!(
        message.contains("connections.profiles[0].password"),
        "{message}"
    );
    assert!(!message.contains("top-secret"), "{message}");
}
