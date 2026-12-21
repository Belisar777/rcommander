//! Optional integration tests against an isolated local FTP/FTPS server.
//!
//! These tests are ignored by default so the normal `cargo test --workspace`
//! run stays offline and fast. They only ever talk to the host configured in
//! the environment; never point them at a production server.
//!
//! Required environment:
//! - `RCOMMANDER_FTP_TEST_HOST` (for example `127.0.0.1`)
//! - `RCOMMANDER_FTP_TEST_PORT` (optional, default 21)
//! - `RCOMMANDER_FTP_TEST_USER` (optional, default `anonymous`)
//! - `RCOMMANDER_FTP_TEST_PASSWORD` (optional, default empty)
//! - `RCOMMANDER_FTP_TEST_DIR` (optional remote base directory, default `/`)
//!
//! For FTPS also set `RCOMMANDER_FTP_TEST_SERVER_NAME` when it differs from
//! the host and `RCOMMANDER_FTP_TEST_CA_CERT` to a PEM file with the test CA.
//!
//! Run explicitly with:
//! `cargo test -p rcommander-fs-remote --test ftp_integration -- --ignored`

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rcommander_core::backend::{FileBackend, FileKind};
use rcommander_fs_remote::{FtpBackend, FtpConfig, FtpCredentials, FtpSecurity};

fn test_config(security: FtpSecurity) -> Option<FtpConfig> {
    let host = std::env::var("RCOMMANDER_FTP_TEST_HOST").ok()?;
    let port = std::env::var("RCOMMANDER_FTP_TEST_PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(21);
    let user = std::env::var("RCOMMANDER_FTP_TEST_USER").unwrap_or_else(|_| "anonymous".to_owned());
    let password = std::env::var("RCOMMANDER_FTP_TEST_PASSWORD").unwrap_or_default();
    let mut config = FtpConfig::new(host, FtpCredentials::new(user, password))
        .with_port(port)
        .with_security(security)
        .with_timeout(Duration::from_secs(10));
    if security == FtpSecurity::ExplicitTls {
        if let Ok(server_name) = std::env::var("RCOMMANDER_FTP_TEST_SERVER_NAME") {
            config = config.with_tls_server_name(server_name);
        }
        if let Ok(ca_path) = std::env::var("RCOMMANDER_FTP_TEST_CA_CERT") {
            config = config.with_ca_cert_file(PathBuf::from(ca_path));
        }
    }
    Some(config)
}

fn round_trip(backend: &FtpBackend, base: &Path) -> Result<(), String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    let name = format!("rcommander_ftp_test_{}_{}", std::process::id(), nanos);
    let directory = backend
        .create_dir(base, OsStr::new(&name))
        .map_err(|error| format!("create_dir: {error}"))?;

    let result = (|| -> Result<(), String> {
        let uploaded = backend
            .write_file(&directory, OsStr::new("upload.bin"), b"payload", false)
            .map_err(|error| format!("write_file: {error}"))?;
        let content = backend
            .read_file(&uploaded)
            .map_err(|error| format!("read_file: {error}"))?;
        if content != b"payload" {
            return Err("downloaded content does not match uploaded content".to_owned());
        }
        let stat = backend
            .stat(&uploaded)
            .map_err(|error| format!("stat: {error}"))?;
        if stat.kind() != Some(FileKind::Regular) {
            return Err(format!("unexpected file kind: {:?}", stat.kind()));
        }
        let entries = backend
            .list(&directory)
            .map_err(|error| format!("list: {error}"))?;
        if !entries
            .iter()
            .any(|entry| entry.display_name() == "upload.bin")
        {
            return Err("uploaded file missing from listing".to_owned());
        }

        let renamed = backend
            .rename(&uploaded, OsStr::new("renamed.bin"), false)
            .map_err(|error| format!("rename: {error}"))?;
        let sub = backend
            .create_dir(&directory, OsStr::new("sub"))
            .map_err(|error| format!("create_dir sub: {error}"))?;
        let empty = backend
            .create_file(&sub, OsStr::new("empty.txt"))
            .map_err(|error| format!("create_file: {error}"))?;
        if !backend
            .read_file(&empty)
            .map_err(|error| format!("read empty: {error}"))?
            .is_empty()
        {
            return Err("created empty file is not empty".to_owned());
        }
        backend
            .copy(&renamed, &sub, OsStr::new("copy.bin"), false)
            .map_err(|error| format!("copy: {error}"))?;
        backend
            .move_entry(
                &sub.join("copy.bin"),
                &directory,
                OsStr::new("moved.bin"),
                false,
            )
            .map_err(|error| format!("move_entry: {error}"))?;
        if backend
            .read_file(&directory.join("moved.bin"))
            .map_err(|error| format!("read moved: {error}"))?
            != b"payload"
        {
            return Err("moved copy has wrong content".to_owned());
        }
        Ok(())
    })();

    let cleanup = backend
        .remove_entry(&directory, true)
        .map_err(|error| format!("cleanup: {error}"));
    result.and(cleanup)
}

#[test]
#[ignore = "requires an isolated local FTP server (see docs/security.md)"]
fn plain_ftp_round_trip_against_local_server() {
    let Some(config) = test_config(FtpSecurity::Plain) else {
        eprintln!("skipping: RCOMMANDER_FTP_TEST_HOST is not set");
        return;
    };
    let base = std::env::var("RCOMMANDER_FTP_TEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/"));
    let backend = FtpBackend::connect(config).expect("connect to local FTP server");
    round_trip(&backend, &base).expect("FTP round trip");
}

#[test]
#[ignore = "requires an isolated local explicit-FTPS server (see docs/security.md)"]
fn explicit_ftps_round_trip_against_local_server() {
    let Some(config) = test_config(FtpSecurity::ExplicitTls) else {
        eprintln!("skipping: RCOMMANDER_FTP_TEST_HOST is not set");
        return;
    };
    let base = std::env::var("RCOMMANDER_FTP_TEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/"));
    let backend = FtpBackend::connect(config).expect("connect to local FTPS server");
    round_trip(&backend, &base).expect("FTPS round trip");
}
