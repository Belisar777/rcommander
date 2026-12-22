//! Live SFTP round trip against an isolated server.
//!
//! The test is ignored by default because it needs a real SSH server. It never
//! touches a production host: every value comes from the environment and the
//! test refuses to run without them.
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

use std::ffi::OsStr;
use std::path::Path;

use rcommander_core::backend::FileBackend;
use rcommander_fs_remote::{SftpAuth, SftpBackend, SftpConfig};

fn required(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} must be set for the live SFTP test"))
}

#[test]
#[ignore = "requires an isolated SFTP server (see the module documentation)"]
fn sftp_round_trip_against_a_local_server() {
    let host = required("RCOMMANDER_SFTP_HOST");
    let port: u16 = required("RCOMMANDER_SFTP_PORT")
        .parse()
        .expect("RCOMMANDER_SFTP_PORT must be a port number");
    let user = required("RCOMMANDER_SFTP_USER");
    let key = required("RCOMMANDER_SFTP_KEY");
    let known_hosts = required("RCOMMANDER_SFTP_KNOWN_HOSTS");

    let config = SftpConfig::new(host, user, SftpAuth::KeyFile(key.into()))
        .with_port(port)
        .with_known_hosts_file(known_hosts);
    let backend = SftpBackend::connect(config).expect("the connection must succeed");

    assert!(
        backend.capabilities().streaming,
        "SFTP must advertise streaming"
    );

    let root = Path::new("/");
    backend.list(root).expect("listing the root must work");

    let directory = "rcommander-integration";
    let directory_path = backend
        .create_dir(root, OsStr::new(directory))
        .expect("creating the test directory must work");

    let written = backend
        .write_file(&directory_path, OsStr::new("note.txt"), b"hello", false)
        .expect("writing the test file must work");
    assert_eq!(backend.read_file(&written).expect("reading back"), b"hello");

    let renamed = backend
        .rename(&written, OsStr::new("renamed.txt"), false)
        .expect("renaming must work");
    assert!(renamed.ends_with("renamed.txt"));

    backend
        .remove_entry(&directory_path, true)
        .expect("cleaning up the test directory must work");
}
