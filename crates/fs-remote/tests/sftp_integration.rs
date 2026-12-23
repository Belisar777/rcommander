//! Live SFTP round trips against an isolated SSH server (scenario 6).
//!
//! The tests are ignored by default because they need a real SSH server. They
//! never touch a production host: every value comes from the environment and
//! the tests skip with a message when no host is configured. Both SSH key file
//! authentication (feature 112) and ssh-agent authentication (features 121,
//! 122) are covered in separate tests.
//!
//! Example invocation against a throwaway container:
//!
//! ```text
//! RCOMMANDER_SFTP_HOST=127.0.0.1 \
//! RCOMMANDER_SFTP_PORT=2222 \
//! RCOMMANDER_SFTP_USER=rcommander \
//! RCOMMANDER_SFTP_KEY=/tmp/rcommander_test_key \
//! RCOMMANDER_SFTP_KNOWN_HOSTS=/tmp/rcommander_known_hosts \
//! cargo test -p rcommander-fs-remote --test sftp_integration -- --ignored
//! ```
//!
//! For the agent test, unlock the test key in an ssh-agent and set
//! `SSH_AUTH_SOCK` (and omit `RCOMMANDER_SFTP_KEY`):
//!
//! ```text
//! eval "$(ssh-agent -s)"
//! ssh-add /tmp/rcommander_test_key
//! RCOMMANDER_SFTP_HOST=127.0.0.1 \
//! RCOMMANDER_SFTP_PORT=2222 \
//! RCOMMANDER_SFTP_USER=rcommander \
//! RCOMMANDER_SFTP_KNOWN_HOSTS=/tmp/rcommander_known_hosts \
//! cargo test -p rcommander-fs-remote --test sftp_integration -- --ignored
//! ```

use std::ffi::OsStr;
use std::path::Path;

use rcommander_core::backend::FileBackend;
use rcommander_fs_remote::{SftpAuth, SftpBackend, SftpConfig};

fn optional(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

fn required(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} must be set for the live SFTP test"))
}

fn server_config(auth: SftpAuth) -> Option<SftpConfig> {
    let host = optional("RCOMMANDER_SFTP_HOST")?;
    let port: u16 = required("RCOMMANDER_SFTP_PORT")
        .parse()
        .expect("RCOMMANDER_SFTP_PORT must be a port number");
    let user = required("RCOMMANDER_SFTP_USER");
    let known_hosts = required("RCOMMANDER_SFTP_KNOWN_HOSTS");

    Some(
        SftpConfig::new(host, user, auth)
            .with_port(port)
            .with_known_hosts_file(known_hosts),
    )
}

fn round_trip(backend: &SftpBackend) {
    assert!(
        backend.capabilities().streaming,
        "SFTP must advertise streaming"
    );

    let root = Path::new("/");
    backend.list(root).expect("listing the root must work");

    let directory = format!("rcommander-integration-{}", std::process::id());
    let directory_path = backend
        .create_dir(root, OsStr::new(&directory))
        .expect("creating the test directory must work");

    // Upload direction: local bytes -> remote file.
    let written = backend
        .write_file(&directory_path, OsStr::new("note.txt"), b"hello", false)
        .expect("writing the test file must work");
    // Download direction: remote file -> local bytes.
    assert_eq!(backend.read_file(&written).expect("reading back"), b"hello");

    let renamed = backend
        .rename(&written, OsStr::new("renamed.txt"), false)
        .expect("renaming must work");
    assert!(renamed.ends_with("renamed.txt"));

    // Existing targets are never overwritten without explicit replace.
    let error = backend
        .write_file(
            &directory_path,
            OsStr::new("renamed.txt"),
            b"changed",
            false,
        )
        .expect_err("collision without replace must fail");
    assert!(!error.to_string().is_empty());
    assert_eq!(
        backend
            .read_file(&renamed)
            .expect("original target must survive"),
        b"hello"
    );

    backend
        .remove_entry(&directory_path, true)
        .expect("cleaning up the test directory must work");
}

#[test]
#[ignore = "requires an isolated SFTP server (see the module documentation)"]
fn sftp_key_round_trip_against_a_local_server() {
    let Some(config) = server_config(SftpAuth::KeyFile(required("RCOMMANDER_SFTP_KEY").into()))
    else {
        eprintln!("skipping: RCOMMANDER_SFTP_HOST is not set");
        return;
    };
    let backend = SftpBackend::connect(config).expect("the key connection must succeed");
    round_trip(&backend);
}

#[test]
#[ignore = "requires an isolated SFTP server and ssh-agent (see the module documentation)"]
fn sftp_agent_round_trip_against_a_local_server() {
    if optional("SSH_AUTH_SOCK").is_none() {
        eprintln!("skipping: SSH_AUTH_SOCK is not set for the ssh-agent SFTP test");
        return;
    }
    let Some(config) = server_config(SftpAuth::Agent) else {
        eprintln!("skipping: RCOMMANDER_SFTP_HOST is not set");
        return;
    };
    let backend = SftpBackend::connect(config).expect("the agent connection must succeed");
    round_trip(&backend);
}
