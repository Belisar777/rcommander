//! SMB/Samba backend (feature 113).
//!
//! The transport and file protocol are provided by the pure-Rust `smb2` crate
//! (SMB 2/3 with NTLM authentication, message signing and optional share
//! encryption). The backend owns configuration validation, credential
//! redaction, path validation, safe temporary-file writes, recursive
//! copy/move/remove and typed error mapping.
//!
//! Credentials are never stored in this type, so they cannot leak into TOML,
//! logs or error messages. The backend declares honest capabilities: SMB does
//! not guarantee atomic rename across servers, and chmod, chown, symlinks,
//! hardlinks and resume are not advertised. Streaming copies use the crate's
//! chunked reader/writer APIs.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use rcommander_core::backend::{Capabilities, FileBackend, FileEntry, FileKind, FileMetadata};
use rcommander_core::{CoreError, Result};
use smb2::{ClientConfig, ErrorKind as SmbErrorKind, RenameOptions, SmbClient, Tree};
use tokio::runtime::Runtime;

use crate::common::{
    contains_control, join_remote, remote_path, validate_credential_value, validate_host,
    validate_remote_name,
};

/// Prefix for temporary siblings used by safe writes and cross-directory moves.
const TEMP_PREFIX: &str = ".rcommander_tmp";

/// Prefix for temporary directories used by recursive copies.
const COPY_PREFIX: &str = ".rcommander_copy";

/// Chunk size for streaming copies and writes.
const COPY_CHUNK: usize = 64 * 1024;

/// Upper bound for server supplied error text before it is shown to the user.
const MAX_ERROR_TEXT: usize = 200;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// User name, password and optional domain for an SMB session.
///
/// `Debug` output always replaces every field with `<redacted>` so credentials
/// cannot leak through formatting or logs. The type deliberately does not
/// implement `Serialize`, so credentials cannot be persisted through it.
#[derive(Clone, PartialEq, Eq)]
pub struct SmbCredentials {
    username: String,
    password: String,
    domain: String,
}

impl SmbCredentials {
    /// Creates credentials for a named SMB account.
    #[must_use]
    pub fn new(username: impl Into<String>, password: impl Into<String>) -> Self {
        Self {
            username: username.into(),
            password: password.into(),
            domain: String::new(),
        }
    }

    /// Sets the authentication domain or workgroup (empty by default).
    #[must_use]
    pub fn with_domain(mut self, domain: impl Into<String>) -> Self {
        self.domain = domain.into();
        self
    }
}

impl fmt::Debug for SmbCredentials {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SmbCredentials")
            .field("username", &"<redacted>")
            .field("password", &"<redacted>")
            .field("domain", &"<redacted>")
            .finish()
    }
}

/// Connection settings for [`SmbBackend`].
///
/// `Debug` output redacts the credentials. The type deliberately does not
/// implement `Serialize`, so a configuration cannot be persisted through it.
#[derive(Clone, PartialEq, Eq)]
pub struct SmbConfig {
    host: String,
    port: u16,
    share: String,
    credentials: SmbCredentials,
    timeout: Duration,
}

impl SmbConfig {
    /// Creates a configuration for `host` and `share` with the default port
    /// 445 and a 30-second timeout.
    #[must_use]
    pub fn new(
        host: impl Into<String>,
        share: impl Into<String>,
        credentials: SmbCredentials,
    ) -> Self {
        Self {
            host: host.into(),
            port: 445,
            share: share.into(),
            credentials,
            timeout: Duration::from_secs(30),
        }
    }

    /// Sets the SMB TCP port.
    #[must_use]
    pub fn with_port(mut self, port: u16) -> Self {
        self.port = port;
        self
    }

    /// Sets the connect and response timeout.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Validates every configuration value before any network activity.
    fn validate(&self) -> Result<()> {
        validate_host("SMB", &self.host)?;
        validate_share_name(&self.share)?;
        validate_credential_value("SMB", "username", &self.credentials.username)?;
        validate_credential_value("SMB", "password", &self.credentials.password)?;
        validate_credential_value("SMB", "domain", &self.credentials.domain)?;
        if self.credentials.username.is_empty() {
            return Err(CoreError::Config {
                message: "SMB username must not be empty".to_owned(),
            });
        }
        if self.port == 0 {
            return Err(CoreError::Config {
                message: "SMB port must be between 1 and 65535".to_owned(),
            });
        }
        if self.timeout.is_zero() {
            return Err(CoreError::Config {
                message: "SMB timeout must be greater than zero".to_owned(),
            });
        }
        Ok(())
    }
}

impl fmt::Debug for SmbConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SmbConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("share", &self.share)
            .field("credentials", &self.credentials)
            .field("timeout", &self.timeout)
            .finish()
    }
}

/// Validates an SMB share name used in a UNC path.
fn validate_share_name(share: &str) -> Result<()> {
    if share.is_empty() {
        return Err(CoreError::Config {
            message: "SMB share must not be empty".to_owned(),
        });
    }
    if share == "." || share == ".." {
        return Err(CoreError::Config {
            message: "SMB share must not be '.' or '..'".to_owned(),
        });
    }
    if share.contains('/') || share.contains('\\') || contains_control(share) {
        return Err(CoreError::Config {
            message: "SMB share contains a path separator or control character".to_owned(),
        });
    }
    Ok(())
}

/// Formats `host:port` for the SMB client, bracketing bare IPv6 literals.
fn server_address(host: &str, port: u16) -> String {
    if host.starts_with('[') || !host.contains(':') {
        format!("{host}:{port}")
    } else {
        format!("[{host}]:{port}")
    }
}

/// Metadata returned by the internal SMB operation layer.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SmbStat {
    is_directory: bool,
    is_link: bool,
    size: u64,
    modified: Option<SystemTime>,
}

/// One entry returned by the internal SMB operation layer.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SmbEntry {
    name: String,
    stat: SmbStat,
}

/// Internal operation seam over the live SMB client.
///
/// All paths are normalized absolute POSIX paths (starting with `/`). The
/// synchronous trait keeps the [`FileBackend`] implementation testable with an
/// in-memory fake without a network server. Implementations clean up partial
/// destinations they created when a write or copy fails.
trait SmbOps: Send {
    fn list(&mut self, directory: &str) -> Result<Vec<SmbEntry>>;
    fn stat(&mut self, path: &str) -> Result<SmbStat>;
    fn read_file(&mut self, path: &str) -> Result<Vec<u8>>;
    fn write_file(&mut self, path: &str, data: &[u8], exclusive: bool) -> Result<()>;
    fn create_dir(&mut self, path: &str) -> Result<()>;
    fn delete_file(&mut self, path: &str) -> Result<()>;
    fn delete_dir(&mut self, path: &str) -> Result<()>;
    fn delete_link(&mut self, path: &str) -> Result<()>;
    fn rename(&mut self, from: &str, to: &str, replace: bool) -> Result<()>;
    fn copy_file(&mut self, from: &str, to: &str) -> Result<()>;
}

/// Converts one SMB directory entry, dropping `.` and `..` and validating the
/// name before it reaches the file list.
fn convert_entry(
    name: &str,
    is_directory: bool,
    is_link: bool,
    size: u64,
    modified: Option<SystemTime>,
) -> Result<Option<SmbEntry>> {
    if name == "." || name == ".." {
        return Ok(None);
    }
    let name = validate_remote_name(OsStr::new(name))?;
    Ok(Some(SmbEntry {
        name,
        stat: SmbStat {
            is_directory,
            is_link,
            size,
            modified,
        },
    }))
}

/// Converts a normalized absolute remote path to an SMB share-relative path.
fn smb_relative(path: &str) -> &str {
    path.strip_prefix('/').unwrap_or(path)
}

/// Live SMB connection and its Tokio runtime.
struct RealOps {
    server: String,
    client: SmbClient,
    tree: Tree,
    runtime: Runtime,
}

impl SmbOps for RealOps {
    fn list(&mut self, directory: &str) -> Result<Vec<SmbEntry>> {
        let Self {
            server,
            client,
            tree,
            runtime,
        } = self;
        let path = Path::new(directory);
        runtime.block_on(async {
            let relative = smb_relative(directory);
            let entries = client
                .list_directory(tree, relative)
                .await
                .map_err(|error| map_smb_error(server, path, "list", error))?;
            let mut result = Vec::with_capacity(entries.len());
            for entry in entries {
                if let Some(converted) = convert_entry(
                    &entry.name,
                    entry.is_directory,
                    entry.is_link(),
                    entry.size,
                    entry.modified.to_system_time(),
                )? {
                    result.push(converted);
                }
            }
            Ok(result)
        })
    }

    fn stat(&mut self, path: &str) -> Result<SmbStat> {
        let Self {
            server,
            client,
            tree,
            runtime,
        } = self;
        let core_path = Path::new(path);
        runtime.block_on(async {
            let relative = smb_relative(path);
            let info = client
                .stat(tree, relative)
                .await
                .map_err(|error| map_smb_error(server, core_path, "stat", error))?;
            Ok(SmbStat {
                is_directory: info.is_directory,
                is_link: info.is_link(),
                size: info.size,
                modified: info.modified.to_system_time(),
            })
        })
    }

    fn read_file(&mut self, path: &str) -> Result<Vec<u8>> {
        let Self {
            server,
            client,
            tree,
            runtime,
        } = self;
        let core_path = Path::new(path);
        runtime.block_on(async {
            let relative = smb_relative(path);
            client
                .read_file_pipelined(tree, relative)
                .await
                .map_err(|error| map_smb_error(server, core_path, "read", error))
        })
    }

    fn write_file(&mut self, path: &str, data: &[u8], exclusive: bool) -> Result<()> {
        let Self {
            server,
            client,
            tree,
            runtime,
        } = self;
        let core_path = Path::new(path);
        runtime.block_on(async {
            let relative = smb_relative(path);
            let opened = if exclusive {
                client.create_file_writer_exclusive(tree, relative).await
            } else {
                client.create_file_writer(tree, relative).await
            };
            let mut writer =
                opened.map_err(|error| map_smb_error(server, core_path, "write", error))?;

            for chunk in data.chunks(COPY_CHUNK) {
                if let Err(error) = writer.write_chunk(chunk).await {
                    let _ = writer.abort().await;
                    cleanup_file(client, tree, relative, server).await;
                    return Err(map_smb_error(server, core_path, "write", error));
                }
            }
            if let Err(error) = writer.finish().await {
                cleanup_file(client, tree, relative, server).await;
                return Err(map_smb_error(server, core_path, "write", error));
            }
            Ok(())
        })
    }

    fn create_dir(&mut self, path: &str) -> Result<()> {
        let Self {
            server,
            client,
            tree,
            runtime,
        } = self;
        let core_path = Path::new(path);
        runtime.block_on(async {
            let relative = smb_relative(path);
            client
                .create_directory(tree, relative)
                .await
                .map_err(|error| map_smb_error(server, core_path, "create directory", error))
        })
    }

    fn delete_file(&mut self, path: &str) -> Result<()> {
        let Self {
            server,
            client,
            tree,
            runtime,
        } = self;
        let core_path = Path::new(path);
        runtime.block_on(async {
            let relative = smb_relative(path);
            client
                .delete_file(tree, relative)
                .await
                .map_err(|error| map_smb_error(server, core_path, "remove", error))
        })
    }

    fn delete_dir(&mut self, path: &str) -> Result<()> {
        let Self {
            server,
            client,
            tree,
            runtime,
        } = self;
        let core_path = Path::new(path);
        runtime.block_on(async {
            let relative = smb_relative(path);
            client
                .delete_directory(tree, relative)
                .await
                .map_err(|error| map_smb_error(server, core_path, "remove directory", error))
        })
    }

    fn delete_link(&mut self, path: &str) -> Result<()> {
        let Self {
            server,
            client,
            tree,
            runtime,
        } = self;
        let core_path = Path::new(path);
        runtime.block_on(async {
            let relative = smb_relative(path);
            client
                .delete_link(tree, relative)
                .await
                .map_err(|error| map_smb_error(server, core_path, "remove link", error))
        })
    }

    fn rename(&mut self, from: &str, to: &str, replace: bool) -> Result<()> {
        let Self {
            server,
            client,
            tree,
            runtime,
        } = self;
        let target = Path::new(to);
        runtime.block_on(async {
            let from_relative = smb_relative(from);
            let to_relative = smb_relative(to);
            let options = RenameOptions::new().replace_if_exists(replace);
            client
                .rename_with(tree, from_relative, to_relative, options)
                .await
                .map_err(|error| map_smb_error(server, target, "rename", error))
        })
    }

    fn copy_file(&mut self, from: &str, to: &str) -> Result<()> {
        let Self {
            server,
            client,
            tree,
            runtime,
        } = self;
        let source_path = Path::new(from);
        let target_path = Path::new(to);
        runtime.block_on(async {
            let from_relative = smb_relative(from);
            let to_relative = smb_relative(to);
            let reader = client
                .open_file_reader(tree, from_relative)
                .await
                .map_err(|error| map_smb_error(server, source_path, "read", error))?;
            let size = reader.size();
            let mut writer = client
                .create_file_writer_exclusive(tree, to_relative)
                .await
                .map_err(|error| map_smb_error(server, target_path, "write", error))?;

            let mut offset = 0u64;
            while offset < size {
                let len = (size - offset).min(COPY_CHUNK as u64);
                let chunk = match reader.read_at(offset, len).await {
                    Ok(chunk) => chunk,
                    Err(error) => {
                        let _ = writer.abort().await;
                        cleanup_file(client, tree, to_relative, server).await;
                        return Err(map_smb_error(server, source_path, "read", error));
                    }
                };
                if chunk.is_empty() {
                    let _ = writer.abort().await;
                    cleanup_file(client, tree, to_relative, server).await;
                    return Err(CoreError::Remote {
                        operation: "copy".to_owned(),
                        path: source_path.to_path_buf(),
                        reason: "the source file ended before its reported size".to_owned(),
                    });
                }
                if let Err(error) = writer.write_chunk(&chunk).await {
                    let _ = writer.abort().await;
                    cleanup_file(client, tree, to_relative, server).await;
                    return Err(map_smb_error(server, target_path, "write", error));
                }
                offset += chunk.len() as u64;
            }

            if let Err(error) = writer.finish().await {
                cleanup_file(client, tree, to_relative, server).await;
                return Err(map_smb_error(server, target_path, "write", error));
            }
            Ok(())
        })
    }
}

/// Best-effort removal of a partial file this process created.
async fn cleanup_file(client: &mut SmbClient, tree: &Tree, relative: &str, server: &str) {
    if let Err(error) = client.delete_file(tree, relative).await {
        tracing::warn!(
            server = %server,
            path = %relative,
            error = %error,
            "failed to remove an incomplete SMB temporary file"
        );
    }
}

/// SMB backend implementing [`FileBackend`].
///
/// All operations are serialized through one mutex because SMB operations
/// share one session and tree. Network work runs on a dedicated current-thread
/// Tokio runtime owned by the backend.
pub struct SmbBackend {
    server: String,
    ops: Mutex<Box<dyn SmbOps>>,
}

impl fmt::Debug for SmbBackend {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SmbBackend")
            .field("server", &self.server)
            .field("connection", &"<connected>")
            .finish()
    }
}

impl SmbBackend {
    /// Connects, authenticates and opens the configured share.
    ///
    /// Errors never contain the password, user name or domain. Unknown or
    /// changed server responses that fail SMB signing verification are
    /// reported as [`CoreError::Verification`].
    pub fn connect(config: SmbConfig) -> Result<Self> {
        config.validate()?;
        let server = server_address(&config.host, config.port);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| CoreError::Config {
                message: format!("cannot start the SMB runtime: {error}"),
            })?;

        let client_config = ClientConfig {
            addr: server.clone(),
            timeout: config.timeout,
            username: config.credentials.username.clone(),
            password: config.credentials.password.clone(),
            domain: config.credentials.domain.clone(),
            auto_reconnect: false,
            compression: true,
            dfs_enabled: false,
            response_timeout: Some(config.timeout),
            ..ClientConfig::default()
        };

        let (client, tree) = runtime.block_on(async {
            let mut client = SmbClient::connect(client_config)
                .await
                .map_err(|error| map_connect_error(&server, error))?;
            let tree = client
                .connect_share(&config.share)
                .await
                .map_err(|error| map_share_error(&server, &config.share, error))?;
            Ok::<_, CoreError>((client, tree))
        })?;

        tracing::info!(server = %server, share = %config.share, "SMB connection established");
        Ok(Self {
            server: server.clone(),
            ops: Mutex::new(Box::new(RealOps {
                server,
                client,
                tree,
                runtime,
            })),
        })
    }

    #[cfg(test)]
    fn with_ops(server: impl Into<String>, ops: Box<dyn SmbOps>) -> Self {
        Self {
            server: server.into(),
            ops: Mutex::new(ops),
        }
    }

    fn lock(&self) -> Result<MutexGuard<'_, Box<dyn SmbOps>>> {
        self.ops.lock().map_err(|_| CoreError::Connection {
            server: self.server.clone(),
            reason: "the SMB connection state is no longer usable".to_owned(),
        })
    }
}

/// Capabilities advertised by the SMB backend.
///
/// This is a free function so the honest capability set can be verified
/// without a live server.
fn backend_capabilities() -> Capabilities {
    Capabilities {
        atomic_rename: false,
        chmod: false,
        chown: false,
        symlink: false,
        hardlink: false,
        resume: false,
        streaming: true,
    }
}

/// Builds core metadata from SMB metadata.
///
/// SMB does not expose POSIX permission bits or numeric owner IDs, so those
/// fields stay zero instead of being invented. The read-only attribute is not
/// silently translated into a mode.
fn metadata_from_smb(stat: &SmbStat) -> FileMetadata {
    let kind = if stat.is_link {
        FileKind::Symlink
    } else if stat.is_directory {
        FileKind::Directory
    } else {
        FileKind::Regular
    };
    FileMetadata {
        kind,
        size: stat.size,
        modified: stat.modified,
        permissions: 0,
        uid: 0,
        gid: 0,
        link_target: None,
        target_is_directory: stat.is_directory,
    }
}

/// Looks up metadata, treating only a missing path as `None`.
fn stat_optional(ops: &mut dyn SmbOps, path: &str) -> Result<Option<SmbStat>> {
    match ops.stat(path) {
        Ok(stat) => Ok(Some(stat)),
        Err(CoreError::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// A unique temporary sibling name inside one remote directory.
fn unique_temp_name(prefix: &str) -> String {
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}_{}_{}", std::process::id(), counter)
}

/// Refuses an existing target whose type conflicts with the replacement.
fn check_target_type(source: &SmbStat, target: &SmbStat, target_path: &Path) -> Result<()> {
    if source.is_directory != target.is_directory {
        return Err(CoreError::Refused {
            reason: format!(
                "cannot overwrite {} with an entry of a different type",
                target_path.display()
            ),
        });
    }
    Ok(())
}

/// Recursively copies a directory tree into an already created destination.
fn copy_tree(ops: &mut dyn SmbOps, source: &str, destination: &str) -> Result<()> {
    let mut pending = vec![(source.to_owned(), destination.to_owned())];

    while let Some((from, to)) = pending.pop() {
        let entries = ops.list(&from)?;
        for entry in entries {
            let name = validate_remote_name(OsStr::new(&entry.name))?;
            let from_child = join_remote(&from, &name);
            let to_child = join_remote(&to, &name);
            if entry.stat.is_link {
                return Err(CoreError::Unsupported {
                    operation: "copy of symbolic links on SMB".to_owned(),
                });
            }
            if entry.stat.is_directory {
                ops.create_dir(&to_child)?;
                pending.push((from_child, to_child));
            } else {
                ops.copy_file(&from_child, &to_child)?;
                verify_file_copy(ops, &from_child, &to_child)?;
            }
        }
    }
    Ok(())
}

/// Verifies that a copied file exists with the same size and type as its source.
fn verify_file_copy(ops: &mut dyn SmbOps, source: &str, copied: &str) -> Result<()> {
    let source_stat = ops.stat(source)?;
    let copied_stat = ops.stat(copied)?;
    if source_stat.is_directory
        || copied_stat.is_directory
        || source_stat.is_link
        || copied_stat.is_link
        || source_stat.size != copied_stat.size
    {
        return Err(CoreError::Remote {
            operation: "verify copy".to_owned(),
            path: PathBuf::from(copied),
            reason: format!("the copy of {source} does not match the source"),
        });
    }
    Ok(())
}

/// Verifies a copied directory tree against its source by names, types and sizes.
fn verify_tree_copy(ops: &mut dyn SmbOps, source: &str, destination: &str) -> Result<()> {
    let mut pending = vec![(source.to_owned(), destination.to_owned())];

    while let Some((from, to)) = pending.pop() {
        let source_entries = ops.list(&from)?;
        let copied_entries = ops.list(&to)?;
        if source_entries.len() != copied_entries.len() {
            return Err(CoreError::Remote {
                operation: "verify copy".to_owned(),
                path: PathBuf::from(destination),
                reason: "the copied directory has a different number of entries".to_owned(),
            });
        }
        let mut actual: HashMap<String, SmbStat> = copied_entries
            .into_iter()
            .map(|entry| (entry.name, entry.stat))
            .collect();
        for entry in source_entries {
            let name = validate_remote_name(OsStr::new(&entry.name))?;
            let Some(copied) = actual.remove(&entry.name) else {
                return Err(CoreError::Remote {
                    operation: "verify copy".to_owned(),
                    path: PathBuf::from(destination),
                    reason: format!("the copied directory is missing {name}"),
                });
            };
            if copied.is_directory != entry.stat.is_directory
                || copied.is_link != entry.stat.is_link
                || (!entry.stat.is_directory && copied.size != entry.stat.size)
            {
                return Err(CoreError::Remote {
                    operation: "verify copy".to_owned(),
                    path: PathBuf::from(destination),
                    reason: format!("the copied entry {name} does not match the source"),
                });
            }
            if entry.stat.is_directory {
                pending.push((join_remote(&from, &name), join_remote(&to, &name)));
            }
        }
    }
    Ok(())
}

/// Removes a directory tree recursively without following links.
fn remove_tree(ops: &mut dyn SmbOps, root: &str) -> Result<()> {
    let mut pending = vec![root.to_owned()];
    let mut directories = Vec::new();

    while let Some(current) = pending.pop() {
        let entries = ops.list(&current)?;
        for entry in entries {
            let name = validate_remote_name(OsStr::new(&entry.name))?;
            let child = join_remote(&current, &name);
            if entry.stat.is_link {
                ops.delete_link(&child)?;
            } else if entry.stat.is_directory {
                pending.push(child);
            } else {
                ops.delete_file(&child)?;
            }
        }
        directories.push(current);
    }

    for directory in directories.iter().rev() {
        ops.delete_dir(directory)?;
    }
    Ok(())
}

/// Best-effort cleanup of a temporary tree this process created.
fn cleanup_tree(ops: &mut dyn SmbOps, server: &str, path: &str) {
    if let Err(error) = remove_tree(ops, path) {
        tracing::warn!(
            server = %server,
            path = %path,
            %error,
            "failed to remove an incomplete SMB temporary directory"
        );
    }
}

/// Copies `source` into `target` using a temporary sibling and installs it.
fn copy_into_target(
    ops: &mut dyn SmbOps,
    server: &str,
    source: &str,
    source_stat: &SmbStat,
    parent: &str,
    target: &str,
    replace: bool,
) -> Result<()> {
    if source_stat.is_directory {
        let temp = join_remote(parent, &unique_temp_name(COPY_PREFIX));
        ops.create_dir(&temp)?;
        if let Err(error) = copy_tree(ops, source, &temp) {
            cleanup_tree(ops, server, &temp);
            return Err(error);
        }
        if let Err(error) = verify_tree_copy(ops, source, &temp) {
            cleanup_tree(ops, server, &temp);
            return Err(error);
        }
        if let Err(error) = ops.rename(&temp, target, replace) {
            cleanup_tree(ops, server, &temp);
            return Err(error);
        }
        Ok(())
    } else {
        let temp = join_remote(parent, &unique_temp_name(TEMP_PREFIX));
        if let Err(error) = ops.copy_file(source, &temp) {
            let _ = ops.delete_file(&temp);
            return Err(error);
        }
        if let Err(error) = verify_file_copy(ops, source, &temp) {
            let _ = ops.delete_file(&temp);
            return Err(error);
        }
        if let Err(error) = ops.rename(&temp, target, replace) {
            let _ = ops.delete_file(&temp);
            return Err(error);
        }
        Ok(())
    }
}

impl FileBackend for SmbBackend {
    fn capabilities(&self) -> Capabilities {
        backend_capabilities()
    }

    fn list(&self, directory: &Path) -> Result<Vec<FileEntry>> {
        let directory_str = remote_path(directory)?;
        let mut ops = self.lock()?;
        let entries = ops.list(&directory_str)?;
        let mut result = Vec::with_capacity(entries.len());
        for entry in entries {
            let name = validate_remote_name(OsStr::new(&entry.name))?;
            let os_name = OsString::from(&name);
            let path = PathBuf::from(join_remote(&directory_str, &name));
            result.push(FileEntry::new(
                os_name,
                path,
                Some(metadata_from_smb(&entry.stat)),
            ));
        }
        Ok(result)
    }

    fn stat(&self, path: &Path) -> Result<FileEntry> {
        let path_str = remote_path(path)?;
        let path_buf = PathBuf::from(&path_str);
        let metadata = if path_str == "/" {
            metadata_from_smb(&SmbStat {
                is_directory: true,
                is_link: false,
                size: 0,
                modified: None,
            })
        } else {
            let mut ops = self.lock()?;
            let stat = ops.stat(&path_str)?;
            metadata_from_smb(&stat)
        };
        let name = path_buf
            .file_name()
            .map_or_else(|| OsString::from("/"), OsStr::to_os_string);
        Ok(FileEntry::new(name, path_buf, Some(metadata)))
    }

    fn create_dir(&self, parent: &Path, name: &OsStr) -> Result<PathBuf> {
        let name = validate_remote_name(name)?;
        let parent_str = remote_path(parent)?;
        let target = join_remote(&parent_str, &name);
        let target_path = PathBuf::from(&target);
        let mut ops = self.lock()?;
        if stat_optional(&mut **ops, &target)?.is_some() {
            return Err(CoreError::io(
                &target_path,
                io::Error::from(io::ErrorKind::AlreadyExists),
            ));
        }
        ops.create_dir(&target)?;
        Ok(target_path)
    }

    fn create_file(&self, parent: &Path, name: &OsStr) -> Result<PathBuf> {
        let name = validate_remote_name(name)?;
        let parent_str = remote_path(parent)?;
        let target = join_remote(&parent_str, &name);
        let target_path = PathBuf::from(&target);
        let mut ops = self.lock()?;
        if stat_optional(&mut **ops, &target)?.is_some() {
            return Err(CoreError::io(
                &target_path,
                io::Error::from(io::ErrorKind::AlreadyExists),
            ));
        }
        ops.write_file(&target, &[], true)?;
        Ok(target_path)
    }

    fn read_file(&self, path: &Path) -> Result<Vec<u8>> {
        let path_str = remote_path(path)?;
        let mut ops = self.lock()?;
        ops.read_file(&path_str)
    }

    fn write_file(
        &self,
        parent: &Path,
        name: &OsStr,
        content: &[u8],
        replace: bool,
    ) -> Result<PathBuf> {
        let name = validate_remote_name(name)?;
        let parent_str = remote_path(parent)?;
        let target = join_remote(&parent_str, &name);
        let target_path = PathBuf::from(&target);
        let mut ops = self.lock()?;

        let existing = stat_optional(&mut **ops, &target)?;
        if let Some(existing) = &existing {
            if !replace {
                return Err(CoreError::io(
                    &target_path,
                    io::Error::from(io::ErrorKind::AlreadyExists),
                ));
            }
            if existing.is_directory {
                return Err(CoreError::Refused {
                    reason: format!(
                        "cannot overwrite remote directory {} with a file",
                        target_path.display()
                    ),
                });
            }
        }

        let temp = join_remote(&parent_str, &unique_temp_name(TEMP_PREFIX));
        if let Err(error) = ops.write_file(&temp, content, true) {
            let _ = ops.delete_file(&temp);
            return Err(error);
        }

        if let Err(error) = ops.rename(&temp, &target, replace) {
            let _ = ops.delete_file(&temp);
            return Err(error);
        }
        Ok(target_path)
    }

    fn rename(&self, source: &Path, new_name: &OsStr, replace: bool) -> Result<PathBuf> {
        let name = validate_remote_name(new_name)?;
        let source_str = remote_path(source)?;
        if source_str == "/" {
            return Err(CoreError::Refused {
                reason: "refusing to rename the remote root directory".to_owned(),
            });
        }
        let parent = source.parent().ok_or_else(|| CoreError::Refused {
            reason: "the source has no parent directory".to_owned(),
        })?;
        let parent_str = remote_path(parent)?;
        let target = join_remote(&parent_str, &name);
        if target == source_str {
            return Ok(source.to_path_buf());
        }
        let target_path = PathBuf::from(&target);
        let source_path = PathBuf::from(&source_str);
        let mut ops = self.lock()?;

        let source_stat = stat_optional(&mut **ops, &source_str)?
            .ok_or_else(|| CoreError::io(&source_path, io::Error::from(io::ErrorKind::NotFound)))?;
        if let Some(target_stat) = stat_optional(&mut **ops, &target)? {
            if !replace {
                return Err(CoreError::io(
                    &target_path,
                    io::Error::from(io::ErrorKind::AlreadyExists),
                ));
            }
            check_target_type(&source_stat, &target_stat, &target_path)?;
        }

        ops.rename(&source_str, &target, replace)?;
        Ok(target_path)
    }

    fn copy(&self, source: &Path, parent: &Path, name: &OsStr, replace: bool) -> Result<PathBuf> {
        let name = validate_remote_name(name)?;
        let source_str = remote_path(source)?;
        let parent_str = remote_path(parent)?;
        let target = join_remote(&parent_str, &name);
        if target == source_str {
            return Err(CoreError::Refused {
                reason: "cannot copy an entry onto itself".to_owned(),
            });
        }
        if Path::new(&target).starts_with(Path::new(&source_str)) {
            return Err(CoreError::Refused {
                reason: "cannot copy a directory into itself or its descendant".to_owned(),
            });
        }
        let target_path = PathBuf::from(&target);
        let source_path = PathBuf::from(&source_str);
        let mut ops = self.lock()?;

        let source_stat = stat_optional(&mut **ops, &source_str)?
            .ok_or_else(|| CoreError::io(&source_path, io::Error::from(io::ErrorKind::NotFound)))?;
        if source_stat.is_link {
            return Err(CoreError::Unsupported {
                operation: "copy of symbolic links on SMB".to_owned(),
            });
        }
        if let Some(target_stat) = stat_optional(&mut **ops, &target)? {
            if !replace {
                return Err(CoreError::io(
                    &target_path,
                    io::Error::from(io::ErrorKind::AlreadyExists),
                ));
            }
            check_target_type(&source_stat, &target_stat, &target_path)?;
        }

        copy_into_target(
            &mut **ops,
            &self.server,
            &source_str,
            &source_stat,
            &parent_str,
            &target,
            replace,
        )?;
        Ok(target_path)
    }

    fn move_entry(
        &self,
        source: &Path,
        parent: &Path,
        name: &OsStr,
        replace: bool,
    ) -> Result<PathBuf> {
        let name = validate_remote_name(name)?;
        let source_str = remote_path(source)?;
        let parent_str = remote_path(parent)?;
        let target = join_remote(&parent_str, &name);

        if target == source_str {
            return Ok(source.to_path_buf());
        }
        if source_str == "/" {
            return Err(CoreError::Refused {
                reason: "refusing to move the remote root directory".to_owned(),
            });
        }
        if Path::new(&target).starts_with(Path::new(&source_str)) {
            return Err(CoreError::Refused {
                reason: "cannot move a directory into itself or its descendant".to_owned(),
            });
        }

        let same_directory = source
            .parent()
            .map(|source_parent| remote_path(source_parent).map(|value| value == parent_str))
            .transpose()?
            .unwrap_or(false);
        if same_directory {
            return self.rename(source, OsStr::new(&name), replace);
        }

        let target_path = PathBuf::from(&target);
        let source_path = PathBuf::from(&source_str);
        let mut ops = self.lock()?;

        let source_stat = stat_optional(&mut **ops, &source_str)?
            .ok_or_else(|| CoreError::io(&source_path, io::Error::from(io::ErrorKind::NotFound)))?;
        if source_stat.is_link {
            return Err(CoreError::Unsupported {
                operation: "moving symbolic links between directories on SMB".to_owned(),
            });
        }
        if let Some(target_stat) = stat_optional(&mut **ops, &target)? {
            if !replace {
                return Err(CoreError::io(
                    &target_path,
                    io::Error::from(io::ErrorKind::AlreadyExists),
                ));
            }
            check_target_type(&source_stat, &target_stat, &target_path)?;
        }

        copy_into_target(
            &mut **ops,
            &self.server,
            &source_str,
            &source_stat,
            &parent_str,
            &target,
            replace,
        )?;

        // The source is removed only after the copy was installed and verified.
        if source_stat.is_directory {
            remove_tree(&mut **ops, &source_str)?;
        } else {
            ops.delete_file(&source_str)?;
        }
        Ok(target_path)
    }

    fn remove_entry(&self, path: &Path, recursive: bool) -> Result<()> {
        let path_str = remote_path(path)?;
        if path_str == "/" {
            return Err(CoreError::Refused {
                reason: "refusing to remove the remote root directory".to_owned(),
            });
        }
        let path_buf = PathBuf::from(&path_str);
        let mut ops = self.lock()?;
        let metadata = stat_optional(&mut **ops, &path_str)?
            .ok_or_else(|| CoreError::io(&path_buf, io::Error::from(io::ErrorKind::NotFound)))?;

        if metadata.is_link {
            ops.delete_link(&path_str)
        } else if metadata.is_directory {
            if !recursive {
                return Err(CoreError::Refused {
                    reason: format!(
                        "refusing to remove the directory {} without recursion",
                        path_buf.display()
                    ),
                });
            }
            remove_tree(&mut **ops, &path_str)
        } else {
            ops.delete_file(&path_str)
        }
    }

    fn create_symlink(
        &self,
        _target: &Path,
        _parent: &Path,
        _name: &OsStr,
        _allow_dangling: bool,
    ) -> Result<PathBuf> {
        Err(CoreError::Unsupported {
            operation: "create_symlink: SMB does not support creating symbolic links".to_owned(),
        })
    }

    fn create_hardlink(&self, _source: &Path, _parent: &Path, _name: &OsStr) -> Result<PathBuf> {
        Err(CoreError::Unsupported {
            operation: "create_hardlink: SMB does not support hard links".to_owned(),
        })
    }

    fn chmod(&self, _path: &Path, _mode: u32) -> Result<()> {
        Err(CoreError::Unsupported {
            operation: "chmod: SMB does not expose POSIX permission changes".to_owned(),
        })
    }

    fn chown(&self, _path: &Path, _uid: u32, _gid: u32) -> Result<()> {
        Err(CoreError::Unsupported {
            operation: "chown: SMB does not expose POSIX ownership changes".to_owned(),
        })
    }
}

/// Maps an SMB connection error to a typed core error.
fn map_connect_error(server: &str, error: smb2::Error) -> CoreError {
    match error.kind() {
        SmbErrorKind::AuthRequired | SmbErrorKind::SigningRequired => CoreError::Authentication {
            server: server.to_owned(),
            reason: "the server rejected the credentials".to_owned(),
        },
        SmbErrorKind::GuestSessionRefused => CoreError::Authentication {
            server: server.to_owned(),
            reason: "the server offered a guest session instead of the requested account"
                .to_owned(),
        },
        SmbErrorKind::SignatureInvalid | SmbErrorKind::NegotiateValidationFailed => {
            CoreError::Verification {
                server: server.to_owned(),
                reason: "the server response could not be verified".to_owned(),
            }
        }
        _ => CoreError::Connection {
            server: server.to_owned(),
            reason: describe_error(&error),
        },
    }
}

/// Maps an error while connecting to the configured share.
fn map_share_error(server: &str, share: &str, error: smb2::Error) -> CoreError {
    match error.kind() {
        SmbErrorKind::NotFound => CoreError::Config {
            message: format!("SMB share {share:?} does not exist on {server}"),
        },
        _ => map_smb_error(server, Path::new("/"), "connect share", error),
    }
}

/// Maps an SMB protocol error to a typed core error.
fn map_smb_error(server: &str, path: &Path, operation: &str, error: smb2::Error) -> CoreError {
    let kind = error.kind();
    match kind {
        SmbErrorKind::AuthRequired | SmbErrorKind::SigningRequired => CoreError::Authentication {
            server: server.to_owned(),
            reason: "the server rejected the credentials".to_owned(),
        },
        SmbErrorKind::GuestSessionRefused => CoreError::Authentication {
            server: server.to_owned(),
            reason: "the server offered a guest session instead of the requested account"
                .to_owned(),
        },
        SmbErrorKind::SignatureInvalid | SmbErrorKind::NegotiateValidationFailed => {
            CoreError::Verification {
                server: server.to_owned(),
                reason: "the server response could not be verified".to_owned(),
            }
        }
        SmbErrorKind::AccessDenied => {
            CoreError::io(path, io::Error::from(io::ErrorKind::PermissionDenied))
        }
        SmbErrorKind::NotFound => CoreError::io(path, io::Error::from(io::ErrorKind::NotFound)),
        SmbErrorKind::AlreadyExists => {
            CoreError::io(path, io::Error::from(io::ErrorKind::AlreadyExists))
        }
        SmbErrorKind::IsADirectory => CoreError::Remote {
            operation: operation.to_owned(),
            path: path.to_path_buf(),
            reason: "the target is a directory".to_owned(),
        },
        SmbErrorKind::NotADirectory => CoreError::Remote {
            operation: operation.to_owned(),
            path: path.to_path_buf(),
            reason: "the target is not a directory".to_owned(),
        },
        SmbErrorKind::SharingViolation => CoreError::Remote {
            operation: operation.to_owned(),
            path: path.to_path_buf(),
            reason: "the file is in use by another client".to_owned(),
        },
        SmbErrorKind::DiskFull => CoreError::Remote {
            operation: operation.to_owned(),
            path: path.to_path_buf(),
            reason: "the remote volume is full".to_owned(),
        },
        SmbErrorKind::ConnectionLost | SmbErrorKind::TimedOut | SmbErrorKind::SessionExpired => {
            CoreError::Connection {
                server: server.to_owned(),
                reason: describe_error(&error),
            }
        }
        SmbErrorKind::Unsupported => CoreError::Unsupported {
            operation: format!("{operation} on SMB"),
        },
        SmbErrorKind::InvalidName => CoreError::Refused {
            reason: format!("the SMB server rejected the name at {}", path.display()),
        },
        _ => CoreError::Remote {
            operation: operation.to_owned(),
            path: path.to_path_buf(),
            reason: describe_error(&error),
        },
    }
}

/// Renders a server error without control characters and with a length cap.
fn describe_error(error: &smb2::Error) -> String {
    let rendered = error.to_string();
    let cleaned: String = rendered
        .chars()
        .filter(|character| !character.is_control())
        .take(MAX_ERROR_TEXT)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "unknown SMB error".to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests;
