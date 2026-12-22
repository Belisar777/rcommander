//! Offline unit tests for the SMB backend.
//!
//! These tests never open a network connection. They cover configuration
//! validation, credential redaction, path and name checks, protocol error
//! mapping, metadata mapping and every `FileBackend` operation against an
//! in-memory fake of the internal SMB operation layer. The live round trip
//! lives in `tests/smb_integration.rs` and is ignored by default.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rcommander_core::CoreError;
use rcommander_core::backend::{FileBackend, FileKind};
use smb2::types::status::NtStatus;
use smb2::types::{Command, MessageId};
use smb2::{Error as SmbError, SignatureFailure};

use super::*;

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

fn valid_config() -> SmbConfig {
    SmbConfig::new(
        "nas.example.test",
        "Documents",
        SmbCredentials::new("alice", "secret-password").with_domain("WORKGROUP"),
    )
}

#[test]
fn a_complete_configuration_is_valid() {
    let config = valid_config();
    config.validate().expect("the configuration is valid");
    assert_eq!(config.port, 445);
    assert_eq!(config.timeout, Duration::from_secs(30));
}

#[test]
fn empty_or_malformed_hosts_are_refused() {
    for host in ["", "bad host", "bad\thost", "bad\nhost", "bad\rhost"] {
        let config = SmbConfig::new(
            host,
            "Documents",
            SmbCredentials::new("alice", "secret-password"),
        );
        assert!(
            matches!(config.validate(), Err(CoreError::Config { .. })),
            "host {host:?} must be refused"
        );
    }
}

#[test]
fn invalid_share_names_are_refused() {
    for share in ["", ".", "..", "a/b", "a\\b", "bad\nshare", "bad\tshare"] {
        let config = SmbConfig::new(
            "nas.example.test",
            share,
            SmbCredentials::new("alice", "secret-password"),
        );
        assert!(
            matches!(config.validate(), Err(CoreError::Config { .. })),
            "share {share:?} must be refused"
        );
    }
}

#[test]
fn invalid_credentials_are_refused_without_leaking_values() {
    let cases = [
        SmbCredentials::new("", "secret-password"),
        SmbCredentials::new("alice", "bad\npassword"),
        SmbCredentials::new("alice", "bad\0password"),
        SmbCredentials::new("alice", "secret-password").with_domain("bad\rdomain"),
    ];
    for credentials in cases {
        let config = SmbConfig::new("nas.example.test", "Documents", credentials);
        let error = config.validate().expect_err("credentials must be refused");
        assert!(matches!(error, CoreError::Config { .. }));
        let rendered = error.to_string();
        assert!(!rendered.contains("secret-password"), "{rendered}");
        assert!(!rendered.contains("bad\npassword"), "{rendered}");
    }
}

#[test]
fn invalid_ports_and_timeouts_are_refused() {
    let zero_port = valid_config().with_port(0);
    assert!(matches!(
        zero_port.validate(),
        Err(CoreError::Config { .. })
    ));

    let zero_timeout = valid_config().with_timeout(Duration::ZERO);
    assert!(matches!(
        zero_timeout.validate(),
        Err(CoreError::Config { .. })
    ));
}

#[test]
fn debug_output_redacts_credentials_and_configuration() {
    let credentials =
        SmbCredentials::new("secret-user", "secret-password").with_domain("secret-domain");
    let credentials_debug = format!("{credentials:?}");
    for secret in ["secret-user", "secret-password", "secret-domain"] {
        assert!(!credentials_debug.contains(secret), "{credentials_debug}");
    }
    assert!(credentials_debug.contains("<redacted>"));

    let config = valid_config();
    let config_debug = format!("{config:?}");
    for secret in ["alice", "secret-password", "WORKGROUP"] {
        assert!(!config_debug.contains(secret), "{config_debug}");
    }
    assert!(config_debug.contains("nas.example.test"));
    assert!(config_debug.contains("Documents"));
    assert!(config_debug.contains("<redacted>"));
}

#[test]
fn server_address_formats_ipv4_hostnames_and_ipv6() {
    assert_eq!(
        server_address("nas.example.test", 445),
        "nas.example.test:445"
    );
    assert_eq!(server_address("192.168.1.10", 1445), "192.168.1.10:1445");
    assert_eq!(server_address("::1", 445), "[::1]:445");
    assert_eq!(server_address("[::1]", 445), "[::1]:445");
}

// ========== Entry conversion and metadata ==========

#[test]
fn dot_entries_are_dropped_and_bad_names_refused() {
    let modified = sample_time();
    assert!(
        convert_entry(".", true, false, 0, modified)
            .expect("dot is skipped")
            .is_none()
    );
    assert!(
        convert_entry("..", true, false, 0, modified)
            .expect("dot-dot is skipped")
            .is_none()
    );

    let entry = convert_entry("note.txt", false, false, 12, modified)
        .expect("valid entry")
        .expect("not skipped");
    assert_eq!(entry.name, "note.txt");
    assert_eq!(entry.stat.size, 12);
    assert_eq!(entry.stat.modified, modified);

    for name in ["", "bad/name", "bad\0name", "bad\nname"] {
        assert!(
            matches!(
                convert_entry(name, false, false, 0, modified),
                Err(CoreError::Refused { .. })
            ),
            "name {name:?} must be refused"
        );
    }
}

#[test]
fn metadata_mapping_is_honest_about_smb_limits() {
    let modified = sample_time();
    let directory = metadata_from_smb(&SmbStat {
        is_directory: true,
        is_link: false,
        size: 0,
        modified,
    });
    assert_eq!(directory.kind, FileKind::Directory);
    assert_eq!(directory.size, 0);
    assert_eq!(directory.modified, modified);
    assert_eq!(directory.permissions, 0);
    assert_eq!(directory.uid, 0);
    assert_eq!(directory.gid, 0);
    assert_eq!(directory.link_target, None);
    assert!(directory.target_is_directory);

    let file = metadata_from_smb(&SmbStat {
        is_directory: false,
        is_link: false,
        size: 42,
        modified,
    });
    assert_eq!(file.kind, FileKind::Regular);
    assert_eq!(file.size, 42);
    assert!(!file.target_is_directory);

    let link = metadata_from_smb(&SmbStat {
        is_directory: true,
        is_link: true,
        size: 7,
        modified: None,
    });
    assert_eq!(link.kind, FileKind::Symlink);
    assert_eq!(link.size, 7);
    assert!(link.target_is_directory);
    assert_eq!(link.link_target, None);
}

// ========== Error mapping ==========

fn protocol(status: NtStatus) -> SmbError {
    SmbError::Protocol {
        status,
        command: Command::Create,
    }
}

#[test]
fn connect_errors_are_typed_and_never_echo_credentials() {
    let error = map_connect_error(
        "nas:445",
        SmbError::Auth {
            message: "secret-password was rejected".to_owned(),
        },
    );
    assert!(matches!(error, CoreError::Authentication { .. }));
    assert!(!error.to_string().contains("secret-password"));
    assert!(error.to_string().contains("nas:445"));

    let guest = map_connect_error(
        "nas:445",
        SmbError::GuestSessionRefused {
            username: "secret-user".to_owned(),
            anonymous: false,
        },
    );
    assert!(matches!(guest, CoreError::Authentication { .. }));
    assert!(!guest.to_string().contains("secret-user"));

    let signature = map_connect_error(
        "nas:445",
        SmbError::SignatureInvalid {
            command: Command::Create,
            message_id: MessageId(1),
            reason: SignatureFailure::Mismatch,
        },
    );
    assert!(matches!(signature, CoreError::Verification { .. }));

    let negotiate = map_connect_error(
        "nas:445",
        SmbError::NegotiateValidationFailed {
            reason: "server changed dialect".to_owned(),
        },
    );
    assert!(matches!(negotiate, CoreError::Verification { .. }));

    let connection = map_connect_error("nas:445", SmbError::Disconnected);
    assert!(matches!(connection, CoreError::Connection { .. }));
}

#[test]
fn share_errors_are_typed() {
    let missing = map_share_error(
        "nas:445",
        "MissingShare",
        protocol(NtStatus::BAD_NETWORK_NAME),
    );
    assert!(matches!(missing, CoreError::Config { .. }));
    assert!(missing.to_string().contains("MissingShare"));

    let denied = map_share_error("nas:445", "Private", protocol(NtStatus::ACCESS_DENIED));
    assert!(matches!(
        denied,
        CoreError::Io {
            source,
            ..
        } if source.kind() == io::ErrorKind::PermissionDenied
    ));
}

#[test]
fn protocol_errors_map_to_typed_core_errors() {
    let path = Path::new("/dir/file");

    let auth = map_smb_error("nas:445", path, "read", protocol(NtStatus::LOGON_FAILURE));
    assert!(matches!(auth, CoreError::Authentication { .. }));

    let denied = map_smb_error("nas:445", path, "read", protocol(NtStatus::ACCESS_DENIED));
    assert!(matches!(
        denied,
        CoreError::Io {
            source,
            ..
        } if source.kind() == io::ErrorKind::PermissionDenied
    ));

    let missing = map_smb_error(
        "nas:445",
        path,
        "stat",
        protocol(NtStatus::OBJECT_NAME_NOT_FOUND),
    );
    assert!(matches!(
        missing,
        CoreError::Io {
            source,
            ..
        } if source.kind() == io::ErrorKind::NotFound
    ));

    let exists = map_smb_error(
        "nas:445",
        path,
        "create",
        protocol(NtStatus::OBJECT_NAME_COLLISION),
    );
    assert!(matches!(
        exists,
        CoreError::Io {
            source,
            ..
        } if source.kind() == io::ErrorKind::AlreadyExists
    ));

    for status in [
        NtStatus::SHARING_VIOLATION,
        NtStatus::FILE_IS_A_DIRECTORY,
        NtStatus::NOT_A_DIRECTORY,
        NtStatus::DISK_FULL,
    ] {
        let error = map_smb_error("nas:445", path, "copy", protocol(status));
        assert!(
            matches!(error, CoreError::Remote { .. }),
            "{status}: unexpected error {error:?}"
        );
    }

    let unsupported = map_smb_error("nas:445", path, "copy", protocol(NtStatus::NOT_SUPPORTED));
    assert!(matches!(unsupported, CoreError::Unsupported { .. }));

    let invalid_name = map_smb_error(
        "nas:445",
        path,
        "create",
        protocol(NtStatus::OBJECT_NAME_INVALID),
    );
    assert!(matches!(invalid_name, CoreError::Refused { .. }));

    for error in [
        SmbError::Disconnected,
        SmbError::Timeout,
        SmbError::SessionExpired,
    ] {
        let mapped = map_smb_error("nas:445", path, "read", error);
        assert!(matches!(mapped, CoreError::Connection { .. }));
    }

    let signature = map_smb_error(
        "nas:445",
        path,
        "read",
        SmbError::SignatureInvalid {
            command: Command::Read,
            message_id: MessageId(2),
            reason: SignatureFailure::Missing,
        },
    );
    assert!(matches!(signature, CoreError::Verification { .. }));

    let negotiate = map_smb_error(
        "nas:445",
        path,
        "read",
        SmbError::NegotiateValidationFailed {
            reason: "unsigned negotiate".to_owned(),
        },
    );
    assert!(matches!(negotiate, CoreError::Verification { .. }));
}

#[test]
fn server_error_text_is_sanitized_and_capped() {
    let error = SmbError::InvalidData {
        message: format!("bad\n\u{0007}{}", "x".repeat(500)),
    };
    let rendered = describe_error(&error);
    assert!(!rendered.chars().any(char::is_control), "{rendered:?}");
    assert!(rendered.chars().count() <= MAX_ERROR_TEXT);
    assert!(rendered.starts_with("Invalid data: bad"), "{rendered}");
}

// ========== In-memory fake operation layer ==========

#[derive(Debug, Clone)]
enum FakeNode {
    File {
        data: Vec<u8>,
        modified: Option<SystemTime>,
    },
    Dir,
    Link,
}

fn sample_time() -> Option<SystemTime> {
    Some(UNIX_EPOCH + Duration::from_secs(42))
}

fn parent_of(path: &str) -> Option<&str> {
    if path == "/" {
        return None;
    }
    match path.rsplit_once('/') {
        Some(("", _)) => Some("/"),
        Some((parent, _)) => Some(parent),
        None => None,
    }
}

fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn io_error(path: &str, kind: io::ErrorKind) -> CoreError {
    CoreError::io(path, io::Error::from(kind))
}

fn remote_error(operation: &str, path: &str, reason: &str) -> CoreError {
    CoreError::Remote {
        operation: operation.to_owned(),
        path: PathBuf::from(path),
        reason: reason.to_owned(),
    }
}

struct FakeFs {
    nodes: BTreeMap<String, FakeNode>,
    log: Vec<String>,
    fail_rename: bool,
    fail_copy: bool,
    fail_write: bool,
    fail_delete_path: Option<String>,
}

impl FakeFs {
    fn new() -> Self {
        let mut nodes = BTreeMap::new();
        nodes.insert("/".to_owned(), FakeNode::Dir);
        Self {
            nodes,
            log: Vec::new(),
            fail_rename: false,
            fail_copy: false,
            fail_write: false,
            fail_delete_path: None,
        }
    }

    fn insert_dir(&mut self, path: &str) {
        self.nodes.insert(path.to_owned(), FakeNode::Dir);
    }

    fn insert_file(&mut self, path: &str, data: &[u8]) {
        self.nodes.insert(
            path.to_owned(),
            FakeNode::File {
                data: data.to_vec(),
                modified: sample_time(),
            },
        );
    }

    fn insert_link(&mut self, path: &str) {
        self.nodes.insert(path.to_owned(), FakeNode::Link);
    }

    fn is_dir(&self, path: &str) -> bool {
        matches!(self.nodes.get(path), Some(FakeNode::Dir))
    }

    fn has_children(&self, path: &str) -> bool {
        self.nodes.keys().any(|key| parent_of(key) == Some(path))
    }

    fn remove_subtree(&mut self, path: &str) {
        let prefix = format!("{path}/");
        self.nodes
            .retain(|key, _| key != path && !key.starts_with(&prefix));
    }
}

struct FakeOps {
    fs: Arc<Mutex<FakeFs>>,
}

impl FakeOps {
    fn lock(&self) -> std::sync::MutexGuard<'_, FakeFs> {
        self.fs.lock().expect("fake state must not be poisoned")
    }
}

impl SmbOps for FakeOps {
    fn list(&mut self, directory: &str) -> Result<Vec<SmbEntry>> {
        let mut fs = self.lock();
        fs.log.push(format!("list {directory}"));
        match fs.nodes.get(directory) {
            Some(FakeNode::Dir) => {}
            Some(_) => return Err(remote_error("list", directory, "not a directory")),
            None => return Err(io_error(directory, io::ErrorKind::NotFound)),
        }
        let children: Vec<(String, FakeNode)> = fs
            .nodes
            .iter()
            .filter(|(key, _)| parent_of(key) == Some(directory))
            .map(|(key, node)| (base_name(key).to_owned(), node.clone()))
            .collect();
        let mut entries = Vec::with_capacity(children.len());
        for (name, node) in children {
            let stat = match node {
                FakeNode::File { data, modified } => SmbStat {
                    is_directory: false,
                    is_link: false,
                    size: data.len() as u64,
                    modified,
                },
                FakeNode::Dir => SmbStat {
                    is_directory: true,
                    is_link: false,
                    size: 0,
                    modified: sample_time(),
                },
                FakeNode::Link => SmbStat {
                    is_directory: false,
                    is_link: true,
                    size: 0,
                    modified: None,
                },
            };
            entries.push(SmbEntry { name, stat });
        }
        entries.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(entries)
    }

    fn stat(&mut self, path: &str) -> Result<SmbStat> {
        let mut fs = self.lock();
        fs.log.push(format!("stat {path}"));
        match fs.nodes.get(path) {
            Some(FakeNode::File { data, modified }) => Ok(SmbStat {
                is_directory: false,
                is_link: false,
                size: data.len() as u64,
                modified: *modified,
            }),
            Some(FakeNode::Dir) => Ok(SmbStat {
                is_directory: true,
                is_link: false,
                size: 0,
                modified: sample_time(),
            }),
            Some(FakeNode::Link) => Ok(SmbStat {
                is_directory: false,
                is_link: true,
                size: 0,
                modified: None,
            }),
            None => Err(io_error(path, io::ErrorKind::NotFound)),
        }
    }

    fn read_file(&mut self, path: &str) -> Result<Vec<u8>> {
        let mut fs = self.lock();
        fs.log.push(format!("read {path}"));
        match fs.nodes.get(path) {
            Some(FakeNode::File { data, .. }) => Ok(data.clone()),
            Some(FakeNode::Dir) => Err(remote_error("read", path, "the target is a directory")),
            Some(FakeNode::Link) => Err(remote_error("read", path, "the target is a link")),
            None => Err(io_error(path, io::ErrorKind::NotFound)),
        }
    }

    fn write_file(&mut self, path: &str, data: &[u8], exclusive: bool) -> Result<()> {
        let mut fs = self.lock();
        fs.log.push(format!("write {path}"));
        let parent = parent_of(path).ok_or_else(|| CoreError::Refused {
            reason: "cannot write the share root".to_owned(),
        })?;
        if !fs.is_dir(parent) {
            return Err(io_error(parent, io::ErrorKind::NotFound));
        }
        if fs.fail_write {
            return Err(remote_error("write", path, "injected write failure"));
        }
        match fs.nodes.get(path) {
            Some(_) if exclusive => return Err(io_error(path, io::ErrorKind::AlreadyExists)),
            Some(FakeNode::Dir) => {
                return Err(remote_error("write", path, "the target is a directory"));
            }
            _ => {}
        }
        fs.nodes.insert(
            path.to_owned(),
            FakeNode::File {
                data: data.to_vec(),
                modified: sample_time(),
            },
        );
        Ok(())
    }

    fn create_dir(&mut self, path: &str) -> Result<()> {
        let mut fs = self.lock();
        fs.log.push(format!("mkdir {path}"));
        let parent = parent_of(path).ok_or_else(|| CoreError::Refused {
            reason: "cannot create the share root".to_owned(),
        })?;
        if !fs.is_dir(parent) {
            return Err(io_error(parent, io::ErrorKind::NotFound));
        }
        if fs.nodes.contains_key(path) {
            return Err(io_error(path, io::ErrorKind::AlreadyExists));
        }
        fs.nodes.insert(path.to_owned(), FakeNode::Dir);
        Ok(())
    }

    fn delete_file(&mut self, path: &str) -> Result<()> {
        let mut fs = self.lock();
        fs.log.push(format!("delete_file {path}"));
        if fs.fail_delete_path.as_deref() == Some(path) {
            return Err(remote_error("remove", path, "injected delete failure"));
        }
        match fs.nodes.get(path) {
            Some(FakeNode::File { .. }) => {
                fs.nodes.remove(path);
                Ok(())
            }
            Some(FakeNode::Dir) => Err(remote_error("remove", path, "the target is a directory")),
            Some(FakeNode::Link) => Err(remote_error("remove", path, "the target is a link")),
            None => Err(io_error(path, io::ErrorKind::NotFound)),
        }
    }

    fn delete_dir(&mut self, path: &str) -> Result<()> {
        let mut fs = self.lock();
        fs.log.push(format!("delete_dir {path}"));
        if fs.fail_delete_path.as_deref() == Some(path) {
            return Err(remote_error("remove", path, "injected delete failure"));
        }
        if !fs.is_dir(path) {
            return Err(remote_error("remove", path, "not a directory"));
        }
        if fs.has_children(path) {
            return Err(remote_error("remove", path, "the directory is not empty"));
        }
        if path == "/" {
            return Err(CoreError::Refused {
                reason: "cannot remove the share root".to_owned(),
            });
        }
        fs.nodes.remove(path);
        Ok(())
    }

    fn delete_link(&mut self, path: &str) -> Result<()> {
        let mut fs = self.lock();
        fs.log.push(format!("delete_link {path}"));
        if fs.fail_delete_path.as_deref() == Some(path) {
            return Err(remote_error("remove", path, "injected delete failure"));
        }
        match fs.nodes.get(path) {
            Some(FakeNode::Link) => {
                fs.nodes.remove(path);
                Ok(())
            }
            Some(_) => Err(remote_error("remove", path, "the target is not a link")),
            None => Err(io_error(path, io::ErrorKind::NotFound)),
        }
    }

    fn rename(&mut self, from: &str, to: &str, replace: bool) -> Result<()> {
        let mut fs = self.lock();
        fs.log
            .push(format!("rename {from} -> {to} replace={replace}"));
        if fs.fail_rename {
            return Err(remote_error("rename", to, "injected rename failure"));
        }
        if from == "/" || to == "/" {
            return Err(CoreError::Refused {
                reason: "cannot rename the share root".to_owned(),
            });
        }
        if !fs.nodes.contains_key(from) {
            return Err(io_error(from, io::ErrorKind::NotFound));
        }
        let Some(target_parent) = parent_of(to) else {
            return Err(CoreError::Refused {
                reason: "the target has no parent".to_owned(),
            });
        };
        if !fs.is_dir(target_parent) {
            return Err(io_error(target_parent, io::ErrorKind::NotFound));
        }
        if to.starts_with(&format!("{from}/")) {
            return Err(CoreError::Refused {
                reason: "cannot move a directory into itself".to_owned(),
            });
        }
        if fs.nodes.contains_key(to) {
            if !replace {
                return Err(io_error(to, io::ErrorKind::AlreadyExists));
            }
            let target_is_dir = fs.is_dir(to);
            let source_is_dir = fs.is_dir(from);
            if target_is_dir {
                if !source_is_dir {
                    return Err(remote_error("rename", to, "type mismatch"));
                }
                if fs.has_children(to) {
                    return Err(remote_error(
                        "rename",
                        to,
                        "cannot replace a non-empty directory",
                    ));
                }
            } else if source_is_dir {
                return Err(remote_error("rename", to, "type mismatch"));
            }
            fs.remove_subtree(to);
        }

        let prefix = format!("{from}/");
        let keys: Vec<String> = fs
            .nodes
            .keys()
            .filter(|key| *key == from || key.starts_with(&prefix))
            .cloned()
            .collect();
        for key in keys {
            let node = fs.nodes.remove(&key).expect("collected key must exist");
            let suffix = &key[from.len()..];
            fs.nodes.insert(format!("{to}{suffix}"), node);
        }
        Ok(())
    }

    fn copy_file(&mut self, from: &str, to: &str) -> Result<()> {
        let mut fs = self.lock();
        fs.log.push(format!("copy {from} -> {to}"));
        let Some(target_parent) = parent_of(to) else {
            return Err(CoreError::Refused {
                reason: "the target has no parent".to_owned(),
            });
        };
        if !fs.is_dir(target_parent) {
            return Err(io_error(target_parent, io::ErrorKind::NotFound));
        }
        if fs.nodes.contains_key(to) {
            return Err(io_error(to, io::ErrorKind::AlreadyExists));
        }
        let data = match fs.nodes.get(from) {
            Some(FakeNode::File { data, .. }) => data.clone(),
            Some(_) => return Err(remote_error("copy", from, "the source is not a file")),
            None => return Err(io_error(from, io::ErrorKind::NotFound)),
        };
        if fs.fail_copy {
            fs.nodes.insert(
                to.to_owned(),
                FakeNode::File {
                    data: b"partial".to_vec(),
                    modified: sample_time(),
                },
            );
            return Err(remote_error("copy", to, "injected copy failure"));
        }
        fs.nodes.insert(
            to.to_owned(),
            FakeNode::File {
                data,
                modified: sample_time(),
            },
        );
        Ok(())
    }
}

fn backend_with_fs(fs: FakeFs) -> (SmbBackend, Arc<Mutex<FakeFs>>) {
    let fs = Arc::new(Mutex::new(fs));
    let backend = SmbBackend::with_ops(
        "nas:445",
        Box::new(FakeOps {
            fs: Arc::clone(&fs),
        }),
    );
    (backend, fs)
}

fn backend_with(fs: FakeFs) -> SmbBackend {
    backend_with_fs(fs).0
}

fn content(fs: &Arc<Mutex<FakeFs>>, path: &str) -> Option<Vec<u8>> {
    let fs = fs.lock().expect("fake state");
    match fs.nodes.get(path) {
        Some(FakeNode::File { data, .. }) => Some(data.clone()),
        _ => None,
    }
}

fn has_node(fs: &Arc<Mutex<FakeFs>>, path: &str) -> bool {
    fs.lock().expect("fake state").nodes.contains_key(path)
}

fn temp_entries(fs: &Arc<Mutex<FakeFs>>) -> Vec<String> {
    let fs = fs.lock().expect("fake state");
    fs.nodes
        .keys()
        .filter(|key| key.contains(TEMP_PREFIX) || key.contains(COPY_PREFIX))
        .cloned()
        .collect()
}

fn log(fs: &Arc<Mutex<FakeFs>>) -> Vec<String> {
    fs.lock().expect("fake state").log.clone()
}

// ========== Backend operations ==========

#[test]
fn backend_debug_does_not_reveal_credentials() {
    let backend = backend_with(FakeFs::new());
    let rendered = format!("{backend:?}");
    assert!(rendered.contains("nas:445"));
    assert!(rendered.contains("<connected>"));
}

#[test]
fn list_returns_entries_and_hides_nothing() {
    let mut fs = FakeFs::new();
    fs.insert_dir("/dir");
    fs.insert_file("/dir/a.txt", b"alpha");
    fs.insert_dir("/dir/sub");
    fs.insert_link("/dir/link");
    let backend = backend_with(fs);

    let entries = backend.list(Path::new("/dir")).expect("list");
    let names: Vec<String> = entries.iter().map(|entry| entry.display_name()).collect();
    assert_eq!(names, ["a.txt", "link", "sub"]);
    assert_eq!(entries[0].path, Path::new("/dir/a.txt"));
    assert_eq!(entries[0].kind(), Some(FileKind::Regular));
    assert_eq!(entries[0].metadata.as_ref().map(|meta| meta.size), Some(5));
    assert_eq!(
        entries[0].metadata.as_ref().and_then(|meta| meta.modified),
        sample_time()
    );
    assert_eq!(entries[1].kind(), Some(FileKind::Symlink));
    assert_eq!(entries[2].kind(), Some(FileKind::Directory));
    assert!(entries[2].is_directory());

    assert!(matches!(
        backend.list(Path::new("/missing")),
        Err(CoreError::Io {
            source,
            ..
        }) if source.kind() == io::ErrorKind::NotFound
    ));
    assert!(matches!(
        backend.list(Path::new("/dir/a.txt")),
        Err(CoreError::Remote { .. })
    ));
}

#[test]
fn list_refuses_relative_and_control_paths() {
    let backend = backend_with(FakeFs::new());
    for path in ["relative", "/a/../b", "/bad\nname"] {
        assert!(matches!(
            backend.list(Path::new(path)),
            Err(CoreError::Refused { .. })
        ));
    }
}

#[test]
fn stat_reports_files_directories_links_and_root() {
    let mut fs = FakeFs::new();
    fs.insert_dir("/dir");
    fs.insert_file("/dir/a.txt", b"alpha");
    fs.insert_link("/dir/link");
    let backend = backend_with(fs);

    let root = backend.stat(Path::new("/")).expect("root stat");
    assert_eq!(root.kind(), Some(FileKind::Directory));
    assert!(root.is_directory());

    let file = backend.stat(Path::new("/dir/a.txt")).expect("file stat");
    assert_eq!(file.display_name(), "a.txt");
    assert_eq!(file.kind(), Some(FileKind::Regular));
    assert_eq!(file.metadata.as_ref().map(|meta| meta.size), Some(5));

    let link = backend.stat(Path::new("/dir/link")).expect("link stat");
    assert_eq!(link.kind(), Some(FileKind::Symlink));

    assert!(matches!(
        backend.stat(Path::new("/dir/missing")),
        Err(CoreError::Io {
            source,
            ..
        }) if source.kind() == io::ErrorKind::NotFound
    ));
}

#[test]
fn read_file_returns_exact_bytes_and_typed_errors() {
    let mut fs = FakeFs::new();
    fs.insert_dir("/dir");
    fs.insert_file("/dir/a.txt", b"alpha");
    let backend = backend_with(fs);

    assert_eq!(
        backend.read_file(Path::new("/dir/a.txt")).expect("read"),
        b"alpha"
    );
    assert!(matches!(
        backend.read_file(Path::new("/dir/missing")),
        Err(CoreError::Io {
            source,
            ..
        }) if source.kind() == io::ErrorKind::NotFound
    ));
    assert!(matches!(
        backend.read_file(Path::new("/dir")),
        Err(CoreError::Remote { .. })
    ));
}

#[test]
fn create_dir_and_create_file_never_overwrite() {
    let mut fs = FakeFs::new();
    fs.insert_file("/existing.txt", b"keep");
    let backend = backend_with(fs);

    let created = backend
        .create_dir(Path::new("/"), OsStr::new("new-dir"))
        .expect("create dir");
    assert_eq!(created, Path::new("/new-dir"));
    assert_eq!(
        backend.stat(&created).expect("stat dir").kind(),
        Some(FileKind::Directory)
    );
    assert!(matches!(
        backend.create_dir(Path::new("/"), OsStr::new("new-dir")),
        Err(CoreError::Io {
            source,
            ..
        }) if source.kind() == io::ErrorKind::AlreadyExists
    ));

    let file = backend
        .create_file(Path::new("/new-dir"), OsStr::new("empty.txt"))
        .expect("create file");
    assert_eq!(file, Path::new("/new-dir/empty.txt"));
    assert_eq!(backend.read_file(&file).expect("read empty"), b"");
    assert!(matches!(
        backend.create_file(Path::new("/new-dir"), OsStr::new("empty.txt")),
        Err(CoreError::Io {
            source,
            ..
        }) if source.kind() == io::ErrorKind::AlreadyExists
    ));
    assert!(matches!(
        backend.create_file(Path::new("/"), OsStr::new("existing.txt")),
        Err(CoreError::Io {
            source,
            ..
        }) if source.kind() == io::ErrorKind::AlreadyExists
    ));

    for name in ["", ".", "..", "a/b", "bad\nname"] {
        assert!(matches!(
            backend.create_dir(Path::new("/"), OsStr::new(name)),
            Err(CoreError::Refused { .. })
        ));
        assert!(matches!(
            backend.create_file(Path::new("/"), OsStr::new(name)),
            Err(CoreError::Refused { .. })
        ));
    }
    assert!(matches!(
        backend.create_dir(Path::new("/missing"), OsStr::new("child")),
        Err(CoreError::Io {
            source,
            ..
        }) if source.kind() == io::ErrorKind::NotFound
    ));
}

#[test]
fn write_file_creates_and_replaces_safely() {
    let mut fs = FakeFs::new();
    fs.insert_dir("/dir");
    fs.insert_file("/dir/note.txt", b"old");
    fs.insert_dir("/dir/folder");
    let (backend, fs) = backend_with_fs(fs);

    let created = backend
        .write_file(Path::new("/dir"), OsStr::new("new.txt"), b"hello", false)
        .expect("write new");
    assert_eq!(created, Path::new("/dir/new.txt"));
    assert_eq!(content(&fs, "/dir/new.txt"), Some(b"hello".to_vec()));

    assert!(matches!(
        backend.write_file(Path::new("/dir"), OsStr::new("note.txt"), b"new", false),
        Err(CoreError::Io {
            source,
            ..
        }) if source.kind() == io::ErrorKind::AlreadyExists
    ));
    assert_eq!(content(&fs, "/dir/note.txt"), Some(b"old".to_vec()));

    let replaced = backend
        .write_file(Path::new("/dir"), OsStr::new("note.txt"), b"new", true)
        .expect("replace");
    assert_eq!(replaced, Path::new("/dir/note.txt"));
    assert_eq!(content(&fs, "/dir/note.txt"), Some(b"new".to_vec()));

    assert!(matches!(
        backend.write_file(Path::new("/dir"), OsStr::new("folder"), b"new", true),
        Err(CoreError::Refused { .. })
    ));
    assert!(has_node(&fs, "/dir/folder"));
    assert!(temp_entries(&fs).is_empty(), "{:?}", temp_entries(&fs));
}

#[test]
fn write_file_failure_preserves_the_target_and_cleans_the_temporary_file() {
    let mut fs = FakeFs::new();
    fs.insert_dir("/dir");
    fs.insert_file("/dir/note.txt", b"old");
    fs.fail_rename = true;
    let (backend, fs) = backend_with_fs(fs);

    let error = backend
        .write_file(Path::new("/dir"), OsStr::new("note.txt"), b"new", true)
        .expect_err("rename must fail");
    assert!(matches!(error, CoreError::Remote { .. }));
    assert_eq!(content(&fs, "/dir/note.txt"), Some(b"old".to_vec()));
    assert!(temp_entries(&fs).is_empty(), "{:?}", temp_entries(&fs));

    let error = backend
        .write_file(Path::new("/dir"), OsStr::new("fresh.txt"), b"new", false)
        .expect_err("rename must fail");
    assert!(matches!(error, CoreError::Remote { .. }));
    assert!(!has_node(&fs, "/dir/fresh.txt"));
    assert!(temp_entries(&fs).is_empty(), "{:?}", temp_entries(&fs));
}

#[test]
fn write_file_cleans_up_after_a_write_error() {
    let mut fs = FakeFs::new();
    fs.insert_dir("/dir");
    fs.fail_write = true;
    let (backend, fs) = backend_with_fs(fs);

    let error = backend
        .write_file(Path::new("/dir"), OsStr::new("fresh.txt"), b"new", false)
        .expect_err("write must fail");
    assert!(matches!(error, CoreError::Remote { .. }));
    assert!(!has_node(&fs, "/dir/fresh.txt"));
    assert!(temp_entries(&fs).is_empty(), "{:?}", temp_entries(&fs));
}

#[test]
fn rename_checks_targets_types_and_root() {
    let mut fs = FakeFs::new();
    fs.insert_dir("/dir");
    fs.insert_file("/dir/a.txt", b"alpha");
    fs.insert_file("/dir/b.txt", b"beta");
    fs.insert_dir("/dir/folder");
    let (backend, fs) = backend_with_fs(fs);

    let renamed = backend
        .rename(Path::new("/dir/a.txt"), OsStr::new("c.txt"), false)
        .expect("rename");
    assert_eq!(renamed, Path::new("/dir/c.txt"));
    assert_eq!(content(&fs, "/dir/c.txt"), Some(b"alpha".to_vec()));
    assert!(!has_node(&fs, "/dir/a.txt"));

    let same = backend
        .rename(Path::new("/dir/c.txt"), OsStr::new("c.txt"), false)
        .expect("same name");
    assert_eq!(same, Path::new("/dir/c.txt"));

    assert!(matches!(
        backend.rename(Path::new("/dir/c.txt"), OsStr::new("b.txt"), false),
        Err(CoreError::Io {
            source,
            ..
        }) if source.kind() == io::ErrorKind::AlreadyExists
    ));
    assert_eq!(content(&fs, "/dir/b.txt"), Some(b"beta".to_vec()));

    let replaced = backend
        .rename(Path::new("/dir/c.txt"), OsStr::new("b.txt"), true)
        .expect("replace");
    assert_eq!(replaced, Path::new("/dir/b.txt"));
    assert_eq!(content(&fs, "/dir/b.txt"), Some(b"alpha".to_vec()));

    assert!(matches!(
        backend.rename(Path::new("/dir/b.txt"), OsStr::new("folder"), true),
        Err(CoreError::Refused { .. })
    ));
    assert!(matches!(
        backend.rename(Path::new("/"), OsStr::new("root"), false),
        Err(CoreError::Refused { .. })
    ));
    assert!(matches!(
        backend.rename(Path::new("/dir/missing"), OsStr::new("x"), false),
        Err(CoreError::Io {
            source,
            ..
        }) if source.kind() == io::ErrorKind::NotFound
    ));
    assert!(matches!(
        backend.rename(Path::new("/dir/b.txt"), OsStr::new("bad/name"), false),
        Err(CoreError::Refused { .. })
    ));
}

#[test]
fn copy_file_and_directory_work_with_replacement() {
    let mut fs = FakeFs::new();
    fs.insert_dir("/src");
    fs.insert_file("/src/a.txt", b"alpha");
    fs.insert_dir("/src/sub");
    fs.insert_file("/src/sub/b.txt", b"beta");
    fs.insert_dir("/src/empty");
    fs.insert_dir("/dst");
    fs.insert_file("/dst/old.txt", b"old");
    let (backend, fs) = backend_with_fs(fs);

    let copied_file = backend
        .copy(
            Path::new("/src/a.txt"),
            Path::new("/dst"),
            OsStr::new("a.txt"),
            false,
        )
        .expect("copy file");
    assert_eq!(copied_file, Path::new("/dst/a.txt"));
    assert_eq!(content(&fs, "/dst/a.txt"), Some(b"alpha".to_vec()));

    assert!(matches!(
        backend.copy(
            Path::new("/src/a.txt"),
            Path::new("/dst"),
            OsStr::new("a.txt"),
            false
        ),
        Err(CoreError::Io {
            source,
            ..
        }) if source.kind() == io::ErrorKind::AlreadyExists
    ));
    assert_eq!(
        backend
            .copy(
                Path::new("/src/a.txt"),
                Path::new("/dst"),
                OsStr::new("a.txt"),
                true
            )
            .expect("replace file copy"),
        Path::new("/dst/a.txt")
    );

    let copied_dir = backend
        .copy(
            Path::new("/src"),
            Path::new("/dst"),
            OsStr::new("tree"),
            false,
        )
        .expect("copy directory");
    assert_eq!(copied_dir, Path::new("/dst/tree"));
    assert_eq!(content(&fs, "/dst/tree/a.txt"), Some(b"alpha".to_vec()));
    assert_eq!(content(&fs, "/dst/tree/sub/b.txt"), Some(b"beta".to_vec()));
    assert!(has_node(&fs, "/dst/tree/empty"));
    assert_eq!(content(&fs, "/src/a.txt"), Some(b"alpha".to_vec()));
    assert!(temp_entries(&fs).is_empty(), "{:?}", temp_entries(&fs));

    assert!(matches!(
        backend.copy(
            Path::new("/src"),
            Path::new("/dst"),
            OsStr::new("tree"),
            false
        ),
        Err(CoreError::Io {
            source,
            ..
        }) if source.kind() == io::ErrorKind::AlreadyExists
    ));

    assert!(
        backend
            .copy(
                Path::new("/src/a.txt"),
                Path::new("/dst"),
                OsStr::new("a.txt"),
                true
            )
            .is_ok()
    );
    assert_eq!(content(&fs, "/dst/a.txt"), Some(b"alpha".to_vec()));
}

#[test]
fn copy_refuses_self_descendants_and_links() {
    let mut fs = FakeFs::new();
    fs.insert_dir("/src");
    fs.insert_file("/src/a.txt", b"alpha");
    fs.insert_link("/src/link");
    fs.insert_dir("/outside");
    fs.insert_file("/outside/keep.txt", b"keep");
    let backend = backend_with(fs);

    assert!(matches!(
        backend.copy(
            Path::new("/src/a.txt"),
            Path::new("/src"),
            OsStr::new("a.txt"),
            false
        ),
        Err(CoreError::Refused { .. })
    ));
    assert!(matches!(
        backend.copy(
            Path::new("/src"),
            Path::new("/src"),
            OsStr::new("nested"),
            false
        ),
        Err(CoreError::Refused { .. })
    ));
    assert!(matches!(
        backend.copy(
            Path::new("/src/link"),
            Path::new("/outside"),
            OsStr::new("link"),
            false
        ),
        Err(CoreError::Unsupported { .. })
    ));
    assert!(matches!(
        backend.copy(
            Path::new("/src"),
            Path::new("/outside"),
            OsStr::new("copy"),
            false
        ),
        Err(CoreError::Unsupported { .. })
    ));
}

#[test]
fn failed_copy_preserves_the_target_and_cleans_temporary_data() {
    let mut fs = FakeFs::new();
    fs.insert_dir("/src");
    fs.insert_file("/src/a.txt", b"alpha");
    fs.insert_dir("/dst");
    fs.insert_file("/dst/a.txt", b"old");
    fs.fail_copy = true;
    let (backend, fs) = backend_with_fs(fs);

    let error = backend
        .copy(
            Path::new("/src/a.txt"),
            Path::new("/dst"),
            OsStr::new("a.txt"),
            true,
        )
        .expect_err("copy must fail");
    assert!(matches!(error, CoreError::Remote { .. }));
    assert_eq!(content(&fs, "/dst/a.txt"), Some(b"old".to_vec()));
    assert!(temp_entries(&fs).is_empty(), "{:?}", temp_entries(&fs));
}

#[test]
fn failed_directory_copy_cleans_the_temporary_tree() {
    let mut fs = FakeFs::new();
    fs.insert_dir("/src");
    fs.insert_file("/src/a.txt", b"alpha");
    fs.insert_link("/src/link");
    fs.insert_dir("/dst");
    let (backend, fs) = backend_with_fs(fs);

    let error = backend
        .copy(
            Path::new("/src"),
            Path::new("/dst"),
            OsStr::new("copy"),
            false,
        )
        .expect_err("copying a link inside a directory must fail");
    assert!(matches!(error, CoreError::Unsupported { .. }));
    assert!(!has_node(&fs, "/dst/copy"));
    assert!(temp_entries(&fs).is_empty(), "{:?}", temp_entries(&fs));
}

#[test]
fn move_within_a_directory_uses_rename() {
    let mut fs = FakeFs::new();
    fs.insert_dir("/dir");
    fs.insert_file("/dir/a.txt", b"alpha");
    let (backend, fs) = backend_with_fs(fs);

    let moved = backend
        .move_entry(
            Path::new("/dir/a.txt"),
            Path::new("/dir"),
            OsStr::new("b.txt"),
            false,
        )
        .expect("move");
    assert_eq!(moved, Path::new("/dir/b.txt"));
    assert_eq!(content(&fs, "/dir/b.txt"), Some(b"alpha".to_vec()));
    let recorded = log(&fs);
    assert!(recorded.iter().any(|entry| entry.starts_with("rename ")));
    assert!(!recorded.iter().any(|entry| entry.starts_with("copy ")));
}

#[test]
fn move_across_directories_copies_verifies_and_deletes_the_source() {
    let mut fs = FakeFs::new();
    fs.insert_dir("/a");
    fs.insert_dir("/a/tree");
    fs.insert_file("/a/tree/file.txt", b"alpha");
    fs.insert_dir("/a/tree/sub");
    fs.insert_file("/a/tree/sub/inner.txt", b"beta");
    fs.insert_dir("/b");
    let (backend, fs) = backend_with_fs(fs);

    let moved = backend
        .move_entry(
            Path::new("/a/tree"),
            Path::new("/b"),
            OsStr::new("tree"),
            false,
        )
        .expect("move directory");
    assert_eq!(moved, Path::new("/b/tree"));
    assert_eq!(content(&fs, "/b/tree/file.txt"), Some(b"alpha".to_vec()));
    assert_eq!(
        content(&fs, "/b/tree/sub/inner.txt"),
        Some(b"beta".to_vec())
    );
    assert!(!has_node(&fs, "/a/tree"));
    assert!(temp_entries(&fs).is_empty(), "{:?}", temp_entries(&fs));
    let recorded = log(&fs);
    assert!(recorded.iter().any(|entry| entry.starts_with("copy ")));
    assert!(
        recorded
            .iter()
            .any(|entry| entry.starts_with("delete_file "))
    );
}

#[test]
fn failed_move_keeps_the_source_and_preserves_the_target() {
    let mut fs = FakeFs::new();
    fs.insert_dir("/a");
    fs.insert_file("/a/file.txt", b"source");
    fs.insert_dir("/b");
    fs.insert_file("/b/file.txt", b"old-target");
    fs.fail_copy = true;
    let (backend, fs) = backend_with_fs(fs);

    let error = backend
        .move_entry(
            Path::new("/a/file.txt"),
            Path::new("/b"),
            OsStr::new("file.txt"),
            true,
        )
        .expect_err("copy must fail");
    assert!(matches!(error, CoreError::Remote { .. }));
    assert_eq!(content(&fs, "/a/file.txt"), Some(b"source".to_vec()));
    assert_eq!(content(&fs, "/b/file.txt"), Some(b"old-target".to_vec()));
    assert!(temp_entries(&fs).is_empty(), "{:?}", temp_entries(&fs));
}

#[test]
fn move_reports_failure_to_delete_the_source_after_installing_the_copy() {
    let mut fs = FakeFs::new();
    fs.insert_dir("/a");
    fs.insert_file("/a/file.txt", b"source");
    fs.insert_dir("/b");
    fs.fail_delete_path = Some("/a/file.txt".to_owned());
    let (backend, fs) = backend_with_fs(fs);

    let error = backend
        .move_entry(
            Path::new("/a/file.txt"),
            Path::new("/b"),
            OsStr::new("file.txt"),
            false,
        )
        .expect_err("deleting the source must fail");
    assert!(matches!(error, CoreError::Remote { .. }));
    assert_eq!(content(&fs, "/a/file.txt"), Some(b"source".to_vec()));
    assert_eq!(content(&fs, "/b/file.txt"), Some(b"source".to_vec()));
}

#[test]
fn move_checks_targets_and_refuses_cycles() {
    let mut fs = FakeFs::new();
    fs.insert_dir("/a");
    fs.insert_file("/a/file.txt", b"source");
    fs.insert_dir("/b");
    fs.insert_file("/b/file.txt", b"target");
    fs.insert_dir("/a/dir");
    let backend = backend_with(fs);

    assert!(matches!(
        backend.move_entry(
            Path::new("/a/file.txt"),
            Path::new("/b"),
            OsStr::new("file.txt"),
            false
        ),
        Err(CoreError::Io {
            source,
            ..
        }) if source.kind() == io::ErrorKind::AlreadyExists
    ));
    assert!(matches!(
        backend.move_entry(Path::new("/"), Path::new("/b"), OsStr::new("root"), false),
        Err(CoreError::Refused { .. })
    ));
    assert!(matches!(
        backend.move_entry(
            Path::new("/a/dir"),
            Path::new("/a/dir"),
            OsStr::new("nested"),
            false
        ),
        Err(CoreError::Refused { .. })
    ));
    let same = backend
        .move_entry(
            Path::new("/a/file.txt"),
            Path::new("/a"),
            OsStr::new("file.txt"),
            false,
        )
        .expect("moving onto itself is a no-op");
    assert_eq!(same, Path::new("/a/file.txt"));
}

#[test]
fn remove_entry_handles_files_directories_and_links_without_following() {
    let mut fs = FakeFs::new();
    fs.insert_file("/file.txt", b"data");
    fs.insert_dir("/tree");
    fs.insert_file("/tree/file.txt", b"data");
    fs.insert_dir("/tree/sub");
    fs.insert_file("/tree/sub/inner.txt", b"data");
    fs.insert_link("/tree/link");
    fs.insert_dir("/outside");
    fs.insert_file("/outside/keep.txt", b"keep");
    let (backend, fs) = backend_with_fs(fs);

    assert!(matches!(
        backend.remove_entry(Path::new("/tree"), false),
        Err(CoreError::Refused { .. })
    ));
    assert!(has_node(&fs, "/tree"));

    backend
        .remove_entry(Path::new("/file.txt"), false)
        .expect("remove file");
    assert!(!has_node(&fs, "/file.txt"));

    backend
        .remove_entry(Path::new("/tree"), true)
        .expect("remove tree");
    assert!(!has_node(&fs, "/tree"));
    assert!(!has_node(&fs, "/tree/link"));
    assert_eq!(content(&fs, "/outside/keep.txt"), Some(b"keep".to_vec()));

    assert!(matches!(
        backend.remove_entry(Path::new("/"), true),
        Err(CoreError::Refused { .. })
    ));
    assert!(matches!(
        backend.remove_entry(Path::new("/missing"), false),
        Err(CoreError::Io {
            source,
            ..
        }) if source.kind() == io::ErrorKind::NotFound
    ));
}

#[test]
fn remove_entry_on_a_link_removes_only_the_link() {
    let mut fs = FakeFs::new();
    fs.insert_dir("/dir");
    fs.insert_link("/dir/link");
    fs.insert_dir("/outside");
    fs.insert_file("/outside/keep.txt", b"keep");
    let (backend, fs) = backend_with_fs(fs);

    backend
        .remove_entry(Path::new("/dir/link"), false)
        .expect("remove link");
    assert!(!has_node(&fs, "/dir/link"));
    assert_eq!(content(&fs, "/outside/keep.txt"), Some(b"keep".to_vec()));
}

#[test]
fn unsupported_operations_return_unsupported() {
    let backend = backend_with(FakeFs::new());

    assert!(matches!(
        backend.create_symlink(
            Path::new("/target"),
            Path::new("/"),
            OsStr::new("link"),
            false
        ),
        Err(CoreError::Unsupported { .. })
    ));
    assert!(matches!(
        backend.create_hardlink(Path::new("/source"), Path::new("/"), OsStr::new("link")),
        Err(CoreError::Unsupported { .. })
    ));
    assert!(matches!(
        backend.chmod(Path::new("/file"), 0o644),
        Err(CoreError::Unsupported { .. })
    ));
    assert!(matches!(
        backend.chown(Path::new("/file"), 1000, 1000),
        Err(CoreError::Unsupported { .. })
    ));
}

#[test]
fn backend_capabilities_are_exposed_through_the_trait() {
    let backend = backend_with(FakeFs::new());
    let capabilities = backend.capabilities();
    assert_eq!(capabilities, backend_capabilities());
    assert!(!capabilities.atomic_rename);
    assert!(capabilities.streaming);
}
