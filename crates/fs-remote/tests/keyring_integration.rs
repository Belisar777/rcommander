//! Keyring integration checks (feature 123).
//!
//! The missing-service check runs `SystemKeyring` in a child process with an
//! invalid private D-Bus address, so it never touches the user's real session
//! bus or keyring. The real roundtrip test is `#[ignore]` and additionally
//! requires `RCOMMANDER_KEYRING_TEST=1`; only run it against your own test
//! profile in an isolated session keyring.

use std::process::Command;

use rcommander_fs_remote::{KeyringError, SecretStore, SystemKeyring};

#[test]
fn missing_service_is_reported_without_crashing() {
    let executable = std::env::current_exe().expect("current test executable");
    let output = Command::new(executable)
        .args([
            "--exact",
            "missing_service_child",
            "--ignored",
            "--nocapture",
        ])
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            "unix:path=/tmp/rcommander-missing-dbus-socket",
        )
        .env_remove("DBUS_STARTER_ADDRESS")
        .env_remove("DBUS_STARTER_BUS_TYPE")
        .output()
        .expect("spawn isolated child");

    assert!(
        output.status.success(),
        "child failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(combined.contains("Secret Service"), "{combined}");
    assert!(combined.contains("probe-profile"), "{combined}");
}

#[test]
#[ignore = "child helper run by missing_service_is_reported_without_crashing"]
fn missing_service_child() {
    let error = SystemKeyring::new()
        .load_password("probe-profile")
        .expect_err("missing Secret Service must fail");
    assert!(
        matches!(
            error,
            KeyringError::Unavailable { .. } | KeyringError::Storage { .. }
        ),
        "unexpected error: {error:?}"
    );
    let rendered = error.to_string();
    assert!(rendered.contains("Secret Service"), "{rendered}");
    assert!(rendered.contains("probe-profile"), "{rendered}");
    println!("{rendered}");
}

#[test]
#[ignore = "requires a running Secret Service keyring; set RCOMMANDER_KEYRING_TEST=1"]
fn system_keyring_roundtrip() {
    if std::env::var("RCOMMANDER_KEYRING_TEST").as_deref() != Ok("1") {
        eprintln!("skipping: set RCOMMANDER_KEYRING_TEST=1 to use the real keyring");
        return;
    }

    let profile = format!("rcommander-keyring-test-{}", std::process::id());
    let keyring = SystemKeyring::new();
    keyring
        .store_password(&profile, "test-secret-value")
        .expect("store test password");
    assert_eq!(
        keyring.load_password(&profile).expect("load test password"),
        "test-secret-value"
    );
    keyring
        .delete_password(&profile)
        .expect("delete test password");
    let missing = keyring
        .load_password(&profile)
        .expect_err("deleted password must be absent");
    assert!(matches!(missing, KeyringError::NotFound { .. }));
}
