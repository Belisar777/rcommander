//! Optional integration tests against an isolated local Samba server.
//!
//! These tests are ignored by default so the normal `cargo test --workspace`
//! run stays offline and fast. They only ever talk to the host configured in
//! the environment; never point them at a production server or real data.
//!
//! Required environment:
//! - `RCOMMANDER_SMB_TEST_HOST` (for example `127.0.0.1`)
//! - `RCOMMANDER_SMB_TEST_SHARE` (a dedicated throwaway share)
//! - `RCOMMANDER_SMB_TEST_USER`
//! - `RCOMMANDER_SMB_TEST_PASSWORD`
//!
//! Optional environment:
//! - `RCOMMANDER_SMB_TEST_PORT` (default 445)
//! - `RCOMMANDER_SMB_TEST_DOMAIN` (workgroup or domain)
//! - `RCOMMANDER_SMB_TEST_DIR` (absolute base directory inside the share,
//!   default `/`)
//!
//! Run explicitly with:
//! `cargo test -p rcommander-fs-remote --test smb_integration -- --ignored`

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rcommander_core::backend::{FileBackend, FileKind};
use rcommander_fs_remote::{SmbBackend, SmbConfig, SmbCredentials};

fn test_config() -> Option<SmbConfig> {
    let host = std::env::var("RCOMMANDER_SMB_TEST_HOST").ok()?;
    let share = std::env::var("RCOMMANDER_SMB_TEST_SHARE")
        .expect("RCOMMANDER_SMB_TEST_SHARE must be set for the live SMB test");
    let user = std::env::var("RCOMMANDER_SMB_TEST_USER")
        .expect("RCOMMANDER_SMB_TEST_USER must be set for the live SMB test");
    let password = std::env::var("RCOMMANDER_SMB_TEST_PASSWORD")
        .expect("RCOMMANDER_SMB_TEST_PASSWORD must be set for the live SMB test");
    let port = std::env::var("RCOMMANDER_SMB_TEST_PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(445);
    let mut credentials = SmbCredentials::new(user, password);
    if let Ok(domain) = std::env::var("RCOMMANDER_SMB_TEST_DOMAIN") {
        credentials = credentials.with_domain(domain);
    }
    Some(
        SmbConfig::new(host, share, credentials)
            .with_port(port)
            .with_timeout(Duration::from_secs(10)),
    )
}

fn round_trip(backend: &SmbBackend, base: &Path) -> Result<(), String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    let name = format!("rcommander_smb_test_{}_{}", std::process::id(), nanos);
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
#[ignore = "requires an isolated local Samba server (see docs/security.md)"]
fn smb_round_trip_against_local_server() {
    let Some(config) = test_config() else {
        eprintln!("skipping: RCOMMANDER_SMB_TEST_HOST is not set");
        return;
    };
    let base = std::env::var("RCOMMANDER_SMB_TEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/"));
    let backend = SmbBackend::connect(config).expect("connect to local SMB server");
    assert!(
        backend.capabilities().streaming,
        "SMB must advertise streaming"
    );
    round_trip(&backend, &base).expect("SMB round trip");
}
