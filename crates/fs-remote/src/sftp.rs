//! SFTP backend (feature 110) with SSH host key verification (feature 112)
//! and ssh-agent authentication (features 121 and 122).
//!
//! The transport is `russh` and the file protocol is `russh-sftp`. Host keys
//! are always verified against a `known_hosts` file: an unknown key is refused
//! unless the caller explicitly enabled trust on first use, and a changed key
//! is always refused because it can indicate a man-in-the-middle attack.
//! Credentials are never stored in this type, so they cannot leak into TOML,
//! logs or error messages.
//!
//! The backend declares honest capabilities. SFTP does not guarantee atomic
//! rename across servers, so `atomic_rename` stays false. chmod, chown,
//! symlinks, hardlinks and resume are not advertised either; the trait methods
//! return [`CoreError::Unsupported`] instead of pretending success. Streaming
//! reads and writes are supported.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rcommander_core::backend::{Capabilities, FileBackend, FileEntry, FileKind, FileMetadata};
use rcommander_core::{CoreError, Result};
use russh::client;
use russh::keys::agent::AgentIdentity;
use russh::keys::agent::client::AgentClient;
use russh::keys::known_hosts;
use russh::keys::{HashAlg, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate};
use russh_sftp::client::SftpSession;
use russh_sftp::protocol::{FileAttributes, FileType, OpenFlags, Status, StatusCode};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::runtime::Runtime;

use crate::common::{
    join_remote, remote_path, validate_credential_value, validate_host, validate_remote_name,
};

/// Prefix for temporary siblings used by safe writes and cross-directory moves.
const TEMP_PREFIX: &str = ".rcommander_tmp";

/// Chunk size for streaming copies between two remote paths.
const COPY_CHUNK: usize = 32 * 1024;

/// Upper bound for a server supplied error text before it is shown to the user.
const MAX_ERROR_TEXT: usize = 200;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// How the client proves its identity to the SFTP server.
///
/// Neither variant stores a password or a passphrase, so the configuration can
/// be written to TOML without leaking a secret. An encrypted private key must
/// be unlocked in an ssh-agent first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SftpAuth {
    /// A private key file on disk (feature 112). The file is read on connect.
    KeyFile(PathBuf),
    /// Keys offered by the running ssh-agent through `SSH_AUTH_SOCK` (121, 122).
    Agent,
}

/// Connection settings for [`SftpBackend`].
///
/// `Debug` output redacts the user name. The type deliberately does not
/// implement `Serialize`, so a configuration cannot be persisted through it.
#[derive(Clone, PartialEq, Eq)]
pub struct SftpConfig {
    host: String,
    port: u16,
    username: String,
    auth: SftpAuth,
    known_hosts_file: Option<PathBuf>,
    trust_new_host_keys: bool,
    timeout: Duration,
}

impl SftpConfig {
    /// Creates a configuration for `host` with the default port 22.
    #[must_use]
    pub fn new(host: impl Into<String>, username: impl Into<String>, auth: SftpAuth) -> Self {
        Self {
            host: host.into(),
            port: 22,
            username: username.into(),
            auth,
            known_hosts_file: None,
            trust_new_host_keys: false,
            timeout: Duration::from_secs(30),
        }
    }

    /// Sets the SSH port.
    #[must_use]
    pub fn with_port(mut self, port: u16) -> Self {
        self.port = port;
        self
    }

    /// Sets an explicit `known_hosts` file.
    ///
    /// When unset, `$HOME/.ssh/known_hosts` is used. The file is never
    /// bypassed: an unknown host key is refused unless trust on first use was
    /// enabled explicitly.
    #[must_use]
    pub fn with_known_hosts_file(mut self, path: impl Into<PathBuf>) -> Self {
        self.known_hosts_file = Some(path.into());
        self
    }

    /// Records an unknown host key in the `known_hosts` file and continues.
    ///
    /// This is never silent: the learned fingerprint is logged as a warning.
    /// A key that differs from the recorded one is still refused.
    #[must_use]
    pub fn with_trust_new_host_keys(mut self, trust: bool) -> Self {
        self.trust_new_host_keys = trust;
        self
    }

    /// Sets the connect, request and inactivity timeout.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Validates the configuration and resolves the `known_hosts` file.
    fn validate(&self) -> Result<PathBuf> {
        validate_host("SFTP", &self.host)?;
        validate_credential_value("SFTP", "username", &self.username)?;
        if self.username.is_empty() {
            return Err(CoreError::Config {
                message: "SFTP username must not be empty".to_owned(),
            });
        }
        if self.port == 0 {
            return Err(CoreError::Config {
                message: "SFTP port must be between 1 and 65535".to_owned(),
            });
        }
        if self.timeout.is_zero() {
            return Err(CoreError::Config {
                message: "SFTP timeout must be greater than zero".to_owned(),
            });
        }
        if let SftpAuth::KeyFile(path) = &self.auth {
            if path.as_os_str().is_empty() {
                return Err(CoreError::Config {
                    message: "the SFTP key file path must not be empty".to_owned(),
                });
            }
        }
        resolve_known_hosts(self.known_hosts_file.as_deref())
    }
}

impl fmt::Debug for SftpConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SftpConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &"<redacted>")
            .field("auth", &self.auth)
            .field("known_hosts_file", &self.known_hosts_file)
            .field("trust_new_host_keys", &self.trust_new_host_keys)
            .field("timeout", &self.timeout)
            .finish()
    }
}

/// Live SSH connection and its SFTP subsystem.
struct Connection {
    session: SftpSession,
    /// Kept alive for as long as the SFTP session is used.
    _handle: client::Handle<SftpHandler>,
}

/// SFTP backend implementing [`FileBackend`].
///
/// All operations are serialized through one mutex because SFTP multiplexes
/// requests over a single SSH channel. Network work runs on a dedicated
/// current-thread Tokio runtime owned by the backend.
pub struct SftpBackend {
    server: String,
    runtime: Runtime,
    connection: Mutex<Connection>,
}

impl fmt::Debug for SftpBackend {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SftpBackend")
            .field("server", &self.server)
            .field("connection", &"<connected>")
            .finish()
    }
}

impl SftpBackend {
    /// Connects, verifies the host key, authenticates and opens the subsystem.
    ///
    /// Errors never contain a key, a passphrase or an agent response.
    pub fn connect(config: SftpConfig) -> Result<Self> {
        let known_hosts = config.validate()?;
        let server = format!("{}:{}", config.host, config.port);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| CoreError::Config {
                message: format!("cannot start the SFTP runtime: {error}"),
            })?;

        let (handle, session) = runtime.block_on(establish(&config, &server, known_hosts))?;

        tracing::info!(%server, "SFTP connection established");
        Ok(Self {
            server,
            runtime,
            connection: Mutex::new(Connection {
                session,
                _handle: handle,
            }),
        })
    }

    fn lock(&self) -> Result<MutexGuard<'_, Connection>> {
        self.connection.lock().map_err(|_| CoreError::Connection {
            server: self.server.clone(),
            reason: "the SFTP connection state is no longer usable".to_owned(),
        })
    }
}

/// Establishes the SSH connection, authenticates and starts the SFTP subsystem.
async fn establish(
    config: &SftpConfig,
    server: &str,
    known_hosts: PathBuf,
) -> Result<(client::Handle<SftpHandler>, SftpSession)> {
    let failure = Arc::new(Mutex::new(None::<String>));
    let handler = SftpHandler {
        host: config.host.clone(),
        port: config.port,
        known_hosts,
        trust_new_host_keys: config.trust_new_host_keys,
        failure: Arc::clone(&failure),
    };
    let ssh_config = client::Config {
        inactivity_timeout: Some(config.timeout),
        nodelay: true,
        ..client::Config::default()
    };

    let mut handle = client::connect(
        Arc::new(ssh_config),
        (config.host.as_str(), config.port),
        handler,
    )
    .await
    .map_err(|error| map_connect_error(server, error, &failure))?;

    let authenticated = match &config.auth {
        SftpAuth::KeyFile(path) => {
            authenticate_key_file(&mut handle, server, &config.username, path).await?
        }
        SftpAuth::Agent => authenticate_agent(&mut handle, server, &config.username).await?,
    };
    if !authenticated {
        return Err(CoreError::Authentication {
            server: server.to_owned(),
            reason: "the server rejected every offered key".to_owned(),
        });
    }

    let channel = handle
        .channel_open_session()
        .await
        .map_err(|error| CoreError::Connection {
            server: server.to_owned(),
            reason: format!("cannot open an SSH channel: {error}"),
        })?;
    channel
        .request_subsystem(true, "sftp")
        .await
        .map_err(|error| CoreError::Connection {
            server: server.to_owned(),
            reason: format!("the server refused the sftp subsystem: {error}"),
        })?;

    let session = SftpSession::new(channel.into_stream())
        .await
        .map_err(|error| map_error(server, Path::new("/"), "start SFTP", error))?;
    Ok((handle, session))
}

/// Authenticates with one private key file (feature 112).
async fn authenticate_key_file(
    handle: &mut client::Handle<SftpHandler>,
    server: &str,
    username: &str,
    path: &Path,
) -> Result<bool> {
    let key = russh::keys::load_secret_key(path, None).map_err(|error| CoreError::Config {
        message: format!(
            "cannot read the SSH key {}: {error}; encrypted keys must be unlocked in an ssh-agent",
            path.display()
        ),
    })?;
    let hash_alg = rsa_hash_alg(key.algorithm().is_rsa());
    let result = handle
        .authenticate_publickey(
            username,
            PrivateKeyWithHashAlg::new(Arc::new(key), hash_alg),
        )
        .await
        .map_err(|error| CoreError::Authentication {
            server: server.to_owned(),
            reason: format!("public key authentication failed: {error}"),
        })?;
    Ok(result.success())
}

/// Authenticates with the keys offered by the ssh-agent (features 121, 122).
async fn authenticate_agent(
    handle: &mut client::Handle<SftpHandler>,
    server: &str,
    username: &str,
) -> Result<bool> {
    let mut agent =
        AgentClient::connect_env()
            .await
            .map_err(|error| CoreError::Authentication {
                server: server.to_owned(),
                reason: format!("ssh-agent is not available: {error}"),
            })?;
    let identities =
        agent
            .request_identities()
            .await
            .map_err(|error| CoreError::Authentication {
                server: server.to_owned(),
                reason: format!("cannot list ssh-agent keys: {error}"),
            })?;
    if identities.is_empty() {
        return Err(CoreError::Authentication {
            server: server.to_owned(),
            reason: "ssh-agent offers no keys".to_owned(),
        });
    }

    for identity in identities {
        let AgentIdentity::PublicKey { key, .. } = identity else {
            // Certificate identities are not sent as plain keys; refusing to
            // try them keeps the failure honest instead of sending a key the
            // server cannot verify.
            continue;
        };
        let hash_alg = rsa_hash_alg(key.algorithm().is_rsa());
        let result = handle
            .authenticate_publickey_with(username, key, hash_alg, &mut agent)
            .await
            .map_err(|error| CoreError::Authentication {
                server: server.to_owned(),
                reason: format!("ssh-agent authentication failed: {error}"),
            })?;
        if result.success() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// RSA keys need an explicit SHA-2 hash; other algorithms ignore it.
fn rsa_hash_alg(is_rsa: bool) -> Option<HashAlg> {
    if is_rsa { Some(HashAlg::Sha256) } else { None }
}

/// Result of a host key verification attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
enum HostKeyOutcome {
    /// The key matches a recorded entry.
    Known,
    /// The key was unknown and has just been recorded; the value is the
    /// fingerprint shown to the user.
    Learned(String),
}

/// Client handler that verifies the server host key before authentication.
struct SftpHandler {
    host: String,
    port: u16,
    known_hosts: PathBuf,
    trust_new_host_keys: bool,
    failure: Arc<Mutex<Option<String>>>,
}

impl client::Handler for SftpHandler {
    type Error = russh::Error;

    fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> impl std::future::Future<Output = std::result::Result<bool, Self::Error>> + Send {
        let host = self.host.clone();
        let port = self.port;
        let known_hosts = self.known_hosts.clone();
        let trust_new = self.trust_new_host_keys;
        let failure = Arc::clone(&self.failure);

        async move {
            let key = match server_public_key {
                PublicKeyOrCertificate::PublicKey { key, .. } => key,
                PublicKeyOrCertificate::Certificate(_) => {
                    record_failure(
                        &failure,
                        "the server presented a host certificate; \
                         add its host key to the known_hosts file instead"
                            .to_owned(),
                    );
                    return Ok(false);
                }
            };

            match verify_host_key(&host, port, key, &known_hosts, trust_new) {
                Ok(HostKeyOutcome::Known) => Ok(true),
                Ok(HostKeyOutcome::Learned(fingerprint)) => {
                    tracing::warn!(
                        host = %host,
                        port,
                        %fingerprint,
                        "learned a new SSH host key for this server"
                    );
                    Ok(true)
                }
                Err(reason) => {
                    record_failure(&failure, reason);
                    Ok(false)
                }
            }
        }
    }
}

/// Verifies one host key against the `known_hosts` file.
///
/// A changed key is an error even when trust on first use is enabled, because
/// it may indicate a man-in-the-middle attack.
fn verify_host_key(
    host: &str,
    port: u16,
    key: &PublicKey,
    known_hosts_file: &Path,
    trust_new: bool,
) -> std::result::Result<HostKeyOutcome, String> {
    match known_hosts::check_known_hosts_path(host, port, key, known_hosts_file) {
        Ok(true) => Ok(HostKeyOutcome::Known),
        Ok(false) if trust_new => {
            known_hosts::learn_known_hosts_path(host, port, key, known_hosts_file).map_err(
                |error| {
                    format!(
                        "cannot record the host key in {}: {error}",
                        known_hosts_file.display()
                    )
                },
            )?;
            Ok(HostKeyOutcome::Learned(fingerprint(key)))
        }
        Ok(false) => Err(format!(
            "the host key for {host}:{port} is not in {} (fingerprint {}); \
             add it to the file or enable trust on first use",
            known_hosts_file.display(),
            fingerprint(key)
        )),
        Err(error) => Err(format!(
            "cannot verify the host key for {host}:{port}: {error}"
        )),
    }
}

/// Short SHA-256 fingerprint of a public key, safe to show and log.
fn fingerprint(key: &PublicKey) -> String {
    key.fingerprint(HashAlg::Sha256).to_string()
}

fn record_failure(cell: &Mutex<Option<String>>, reason: String) {
    if let Ok(mut slot) = cell.lock() {
        *slot = Some(reason);
    }
}

fn take_failure(cell: &Mutex<Option<String>>) -> Option<String> {
    cell.lock().ok().and_then(|mut slot| slot.take())
}

/// Resolves the `known_hosts` file, defaulting to `$HOME/.ssh/known_hosts`.
fn resolve_known_hosts(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(path) = explicit {
        if path.as_os_str().is_empty() {
            return Err(CoreError::Config {
                message: "the SFTP known_hosts file path must not be empty".to_owned(),
            });
        }
        return Ok(path.to_path_buf());
    }
    let home = std::env::var_os("HOME").ok_or_else(|| CoreError::Config {
        message: "no HOME directory; set an explicit SFTP known_hosts file".to_owned(),
    })?;
    Ok(PathBuf::from(home).join(".ssh").join("known_hosts"))
}

fn map_connect_error(
    server: &str,
    error: russh::Error,
    failure: &Mutex<Option<String>>,
) -> CoreError {
    if let Some(reason) = take_failure(failure) {
        return CoreError::Verification {
            server: server.to_owned(),
            reason,
        };
    }
    match error {
        russh::Error::KeyChanged { line } => CoreError::Verification {
            server: server.to_owned(),
            reason: format!(
                "the server host key changed at known_hosts line {line}; \
                 this could be a man-in-the-middle attack"
            ),
        },
        russh::Error::UnknownKey => CoreError::Verification {
            server: server.to_owned(),
            reason: "the server host key is not trusted".to_owned(),
        },
        other => CoreError::Connection {
            server: server.to_owned(),
            reason: other.to_string(),
        },
    }
}

/// Maps an SFTP protocol error to a typed core error.
fn map_error(
    server: &str,
    path: &Path,
    operation: &str,
    error: russh_sftp::client::error::Error,
) -> CoreError {
    use russh_sftp::client::error::Error as SftpError;

    match error {
        SftpError::Status(status) => match status.status_code {
            StatusCode::NoSuchFile => CoreError::io(path, io::Error::from(io::ErrorKind::NotFound)),
            StatusCode::PermissionDenied => {
                CoreError::io(path, io::Error::from(io::ErrorKind::PermissionDenied))
            }
            StatusCode::NoConnection => CoreError::Connection {
                server: server.to_owned(),
                reason: "the server closed the SFTP connection".to_owned(),
            },
            code => CoreError::Remote {
                operation: operation.to_owned(),
                path: path.to_path_buf(),
                reason: describe_status(&status, code),
            },
        },
        SftpError::Timeout => CoreError::Connection {
            server: server.to_owned(),
            reason: "the SFTP request timed out".to_owned(),
        },
        SftpError::IO(reason) => CoreError::Connection {
            server: server.to_owned(),
            reason,
        },
        other => CoreError::Remote {
            operation: operation.to_owned(),
            path: path.to_path_buf(),
            reason: other.to_string(),
        },
    }
}

/// Renders a server status without control characters and with a length cap.
fn describe_status(status: &Status, code: StatusCode) -> String {
    let message: String = status
        .error_message
        .chars()
        .filter(|character| !character.is_control())
        .take(MAX_ERROR_TEXT)
        .collect();
    if message.trim().is_empty() {
        code.to_string()
    } else {
        format!("{code}: {message}")
    }
}

/// Maps SFTP file type information to the core entry kind.
fn kind_from_type(file_type: FileType) -> FileKind {
    match file_type {
        FileType::Dir => FileKind::Directory,
        FileType::File => FileKind::Regular,
        FileType::Symlink => FileKind::Symlink,
        FileType::Other => FileKind::Other,
    }
}

/// Builds core metadata from SFTP attributes.
fn metadata_from_attributes(
    attributes: &FileAttributes,
    target_is_directory: bool,
    link_target: Option<PathBuf>,
) -> FileMetadata {
    FileMetadata {
        kind: kind_from_type(attributes.file_type()),
        size: attributes.size.unwrap_or(0),
        modified: attributes
            .mtime
            .map(|seconds| UNIX_EPOCH + Duration::from_secs(u64::from(seconds)))
            .filter(|time| *time > SystemTime::UNIX_EPOCH),
        permissions: attributes.permissions.map_or(0, |bits| bits & 0o7777),
        uid: attributes.uid.unwrap_or(0),
        gid: attributes.gid.unwrap_or(0),
        link_target,
        target_is_directory,
    }
}

/// A unique temporary sibling name inside one remote directory.
fn unique_temp_name(prefix: &str) -> String {
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}_{}_{}", std::process::id(), counter)
}

/// Capabilities advertised by the SFTP backend.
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

/// Copies one remote entry (file, directory tree or symbolic link).
///
/// The walk is iterative so a deep tree cannot exhaust the stack. A symbolic
/// link is recreated as a link and never followed, so the copy cannot escape
/// the source tree.
async fn copy_tree(
    session: &SftpSession,
    server: &str,
    source: &str,
    destination: &str,
) -> Result<()> {
    let mut pending = vec![(source.to_owned(), destination.to_owned())];

    while let Some((from, to)) = pending.pop() {
        let from_path = PathBuf::from(&from);
        let to_path = PathBuf::from(&to);
        let attributes = session
            .symlink_metadata(&from)
            .await
            .map_err(|error| map_error(server, &from_path, "stat", error))?;

        match attributes.file_type() {
            FileType::Dir => {
                session
                    .create_dir(&to)
                    .await
                    .map_err(|error| map_error(server, &to_path, "create directory", error))?;
                let read_dir = session
                    .read_dir(&from)
                    .await
                    .map_err(|error| map_error(server, &from_path, "list", error))?;
                for entry in read_dir {
                    let name = entry.file_name();
                    pending.push((entry.path(), join_remote(&to, &name)));
                }
            }
            FileType::Symlink => {
                let target = session
                    .read_link(&from)
                    .await
                    .map_err(|error| map_error(server, &from_path, "read link", error))?;
                session
                    .symlink(&to, target)
                    .await
                    .map_err(|error| map_error(server, &to_path, "create symlink", error))?;
            }
            _ => {
                let mut reader = session
                    .open(&from)
                    .await
                    .map_err(|error| map_error(server, &from_path, "read", error))?;
                let mut writer = session
                    .create(&to)
                    .await
                    .map_err(|error| map_error(server, &to_path, "write", error))?;
                let mut buffer = vec![0u8; COPY_CHUNK];
                loop {
                    let read = reader
                        .read(&mut buffer)
                        .await
                        .map_err(|error| CoreError::io(&from_path, error))?;
                    if read == 0 {
                        break;
                    }
                    writer
                        .write_all(&buffer[..read])
                        .await
                        .map_err(|error| CoreError::io(&to_path, error))?;
                }
                writer
                    .close()
                    .await
                    .map_err(|error| CoreError::io(&to_path, error))?;
                reader
                    .close()
                    .await
                    .map_err(|error| CoreError::io(&from_path, error))?;
            }
        }
    }

    Ok(())
}

/// Removes one remote entry recursively, never following symbolic links.
async fn remove_tree(session: &SftpSession, server: &str, path: &str) -> Result<()> {
    let mut pending = vec![path.to_owned()];
    let mut directories = Vec::new();

    while let Some(current) = pending.pop() {
        let current_path = PathBuf::from(&current);
        let attributes = session
            .symlink_metadata(&current)
            .await
            .map_err(|error| map_error(server, &current_path, "stat", error))?;

        if attributes.is_dir() {
            let read_dir = session
                .read_dir(&current)
                .await
                .map_err(|error| map_error(server, &current_path, "list", error))?;
            for entry in read_dir {
                pending.push(entry.path());
            }
            directories.push(current);
        } else {
            session
                .remove_file(&current)
                .await
                .map_err(|error| map_error(server, &current_path, "remove", error))?;
        }
    }

    for directory in directories.iter().rev() {
        let directory_path = PathBuf::from(directory);
        session
            .remove_dir(directory)
            .await
            .map_err(|error| map_error(server, &directory_path, "remove directory", error))?;
    }

    Ok(())
}

impl FileBackend for SftpBackend {
    fn capabilities(&self) -> Capabilities {
        backend_capabilities()
    }

    fn list(&self, directory: &Path) -> Result<Vec<FileEntry>> {
        let directory_str = remote_path(directory)?;
        let directory_path = PathBuf::from(&directory_str);
        let server = self.server.clone();
        let connection = self.lock()?;

        self.runtime.block_on(async move {
            let session = &connection.session;
            let read_dir = session
                .read_dir(&directory_str)
                .await
                .map_err(|error| map_error(&server, &directory_path, "list", error))?;
            let mut entries = Vec::new();

            for entry in read_dir {
                let name = entry.file_name();
                let attributes = entry.metadata();
                let entry_path = PathBuf::from(entry.path());
                let mut metadata = metadata_from_attributes(&attributes, attributes.is_dir(), None);
                if metadata.kind == FileKind::Symlink {
                    metadata.target_is_directory = session
                        .metadata(entry.path())
                        .await
                        .map(|target| target.is_dir())
                        .unwrap_or(false);
                }
                entries.push(FileEntry::new(
                    OsString::from(name),
                    entry_path,
                    Some(metadata),
                ));
            }

            Ok(entries)
        })
    }

    fn stat(&self, path: &Path) -> Result<FileEntry> {
        let path_str = remote_path(path)?;
        let path_buf = PathBuf::from(&path_str);
        let server = self.server.clone();
        let connection = self.lock()?;

        self.runtime.block_on(async move {
            let session = &connection.session;
            let attributes = session
                .symlink_metadata(&path_str)
                .await
                .map_err(|error| map_error(&server, &path_buf, "stat", error))?;
            let kind = kind_from_type(attributes.file_type());

            let (link_target, target_is_directory) = if kind == FileKind::Symlink {
                let target = session.read_link(&path_str).await.ok().map(PathBuf::from);
                let is_directory = session
                    .metadata(&path_str)
                    .await
                    .map(|target| target.is_dir())
                    .unwrap_or(false);
                (target, is_directory)
            } else {
                (None, attributes.is_dir())
            };

            let metadata = metadata_from_attributes(&attributes, target_is_directory, link_target);
            let name = path_buf
                .file_name()
                .map_or_else(|| OsString::from("/"), |name| name.to_os_string());
            Ok(FileEntry::new(name, path_buf, Some(metadata)))
        })
    }

    fn create_dir(&self, parent: &Path, name: &OsStr) -> Result<PathBuf> {
        let name = validate_remote_name(name)?;
        let parent_str = remote_path(parent)?;
        let target = join_remote(&parent_str, &name);
        let target_path = PathBuf::from(&target);
        let server = self.server.clone();
        let connection = self.lock()?;

        self.runtime.block_on(async move {
            let session = &connection.session;
            let exists = session
                .try_exists(&target)
                .await
                .map_err(|error| map_error(&server, &target_path, "stat", error))?;
            if exists {
                return Err(CoreError::io(
                    &target_path,
                    io::Error::from(io::ErrorKind::AlreadyExists),
                ));
            }
            session
                .create_dir(&target)
                .await
                .map_err(|error| map_error(&server, &target_path, "create directory", error))?;
            Ok(target_path)
        })
    }

    fn create_file(&self, parent: &Path, name: &OsStr) -> Result<PathBuf> {
        let name = validate_remote_name(name)?;
        let parent_str = remote_path(parent)?;
        let target = join_remote(&parent_str, &name);
        let target_path = PathBuf::from(&target);
        let server = self.server.clone();
        let connection = self.lock()?;

        self.runtime.block_on(async move {
            let session = &connection.session;
            let file = session
                .open_with_flags(
                    &target,
                    OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE,
                )
                .await
                .map_err(|error| map_error(&server, &target_path, "create file", error))?;
            file.close()
                .await
                .map_err(|error| CoreError::io(&target_path, error))?;
            Ok(target_path)
        })
    }

    fn read_file(&self, path: &Path) -> Result<Vec<u8>> {
        let path_str = remote_path(path)?;
        let path_buf = PathBuf::from(&path_str);
        let server = self.server.clone();
        let connection = self.lock()?;

        self.runtime.block_on(async move {
            connection
                .session
                .read(&path_str)
                .await
                .map_err(|error| map_error(&server, &path_buf, "read", error))
        })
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
        let temp = join_remote(&parent_str, &unique_temp_name(TEMP_PREFIX));
        let temp_path = PathBuf::from(&temp);
        let server = self.server.clone();
        let connection = self.lock()?;

        self.runtime.block_on(async move {
            let session = &connection.session;

            if !replace {
                let exists = session
                    .try_exists(&target)
                    .await
                    .map_err(|error| map_error(&server, &target_path, "stat", error))?;
                if exists {
                    return Err(CoreError::io(
                        &target_path,
                        io::Error::from(io::ErrorKind::AlreadyExists),
                    ));
                }
            }

            let written = async {
                let mut file = session
                    .create(&temp)
                    .await
                    .map_err(|error| map_error(&server, &temp_path, "write", error))?;
                file.write_all(content)
                    .await
                    .map_err(|error| CoreError::io(&temp_path, error))?;
                file.close()
                    .await
                    .map_err(|error| CoreError::io(&temp_path, error))
            }
            .await;

            if let Err(error) = written {
                let _ = session.remove_file(&temp).await;
                return Err(error);
            }

            if let Err(error) = session.rename(&temp, &target).await {
                let _ = session.remove_file(&temp).await;
                return Err(map_error(&server, &target_path, "rename", error));
            }

            Ok(target_path)
        })
    }

    fn rename(&self, source: &Path, new_name: &OsStr, replace: bool) -> Result<PathBuf> {
        let name = validate_remote_name(new_name)?;
        let source_str = remote_path(source)?;
        let parent = source.parent().ok_or_else(|| CoreError::Refused {
            reason: "the source has no parent directory".to_owned(),
        })?;
        let parent_str = remote_path(parent)?;
        let target = join_remote(&parent_str, &name);
        if target == source_str {
            return Ok(source.to_path_buf());
        }
        let target_path = PathBuf::from(&target);
        let server = self.server.clone();
        let connection = self.lock()?;

        self.runtime.block_on(async move {
            let session = &connection.session;
            if !replace {
                let exists = session
                    .try_exists(&target)
                    .await
                    .map_err(|error| map_error(&server, &target_path, "stat", error))?;
                if exists {
                    return Err(CoreError::io(
                        &target_path,
                        io::Error::from(io::ErrorKind::AlreadyExists),
                    ));
                }
            }
            session
                .rename(&source_str, &target)
                .await
                .map_err(|error| map_error(&server, &target_path, "rename", error))?;
            Ok(target_path)
        })
    }

    fn copy(&self, source: &Path, parent: &Path, name: &OsStr, replace: bool) -> Result<PathBuf> {
        let name = validate_remote_name(name)?;
        let source_str = remote_path(source)?;
        let parent_str = remote_path(parent)?;
        let target = join_remote(&parent_str, &name);
        if target == source_str {
            return Err(CoreError::Refused {
                reason: "the source and the target are the same path".to_owned(),
            });
        }
        let target_path = PathBuf::from(&target);
        let temp = join_remote(&parent_str, &unique_temp_name(TEMP_PREFIX));
        let server = self.server.clone();
        let connection = self.lock()?;

        self.runtime.block_on(async move {
            let session = &connection.session;
            if !replace {
                let exists = session
                    .try_exists(&target)
                    .await
                    .map_err(|error| map_error(&server, &target_path, "stat", error))?;
                if exists {
                    return Err(CoreError::io(
                        &target_path,
                        io::Error::from(io::ErrorKind::AlreadyExists),
                    ));
                }
            }

            if let Err(error) = copy_tree(session, &server, &source_str, &temp).await {
                let _ = remove_tree(session, &server, &temp).await;
                return Err(error);
            }

            if let Err(error) = session.rename(&temp, &target).await {
                let _ = remove_tree(session, &server, &temp).await;
                return Err(map_error(&server, &target_path, "rename", error));
            }

            Ok(target_path)
        })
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
        if Path::new(&target).starts_with(Path::new(&source_str)) {
            return Err(CoreError::Refused {
                reason: format!(
                    "cannot move {} into its own descendant {}",
                    source.display(),
                    Path::new(&target).display()
                ),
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
        let temp = join_remote(&parent_str, &unique_temp_name(TEMP_PREFIX));
        let server = self.server.clone();
        let connection = self.lock()?;

        self.runtime.block_on(async move {
            let session = &connection.session;
            if !replace {
                let exists = session
                    .try_exists(&target)
                    .await
                    .map_err(|error| map_error(&server, &target_path, "stat", error))?;
                if exists {
                    return Err(CoreError::io(
                        &target_path,
                        io::Error::from(io::ErrorKind::AlreadyExists),
                    ));
                }
            }

            if let Err(error) = copy_tree(session, &server, &source_str, &temp).await {
                let _ = remove_tree(session, &server, &temp).await;
                return Err(error);
            }

            if let Err(error) = session.rename(&temp, &target).await {
                let _ = remove_tree(session, &server, &temp).await;
                return Err(map_error(&server, &target_path, "rename", error));
            }

            // The source is removed only after the copy was installed.
            let attributes = session
                .symlink_metadata(&source_str)
                .await
                .map_err(|error| map_error(&server, Path::new(&source_str), "stat", error))?;
            if attributes.is_dir() {
                remove_tree(session, &server, &source_str).await?;
            } else {
                session
                    .remove_file(&source_str)
                    .await
                    .map_err(|error| map_error(&server, Path::new(&source_str), "remove", error))?;
            }

            Ok(target_path)
        })
    }

    fn remove_entry(&self, path: &Path, recursive: bool) -> Result<()> {
        let path_str = remote_path(path)?;
        if path_str == "/" {
            return Err(CoreError::Refused {
                reason: "refusing to remove the remote root directory".to_owned(),
            });
        }
        let path_buf = PathBuf::from(&path_str);
        let server = self.server.clone();
        let connection = self.lock()?;

        self.runtime.block_on(async move {
            let session = &connection.session;
            let attributes = session
                .symlink_metadata(&path_str)
                .await
                .map_err(|error| map_error(&server, &path_buf, "stat", error))?;

            if attributes.is_dir() {
                if !recursive {
                    return Err(CoreError::Refused {
                        reason: format!(
                            "refusing to remove the directory {} without recursion",
                            path_buf.display()
                        ),
                    });
                }
                remove_tree(session, &server, &path_str).await
            } else {
                session
                    .remove_file(&path_str)
                    .await
                    .map_err(|error| map_error(&server, &path_buf, "remove", error))
            }
        })
    }

    fn create_symlink(
        &self,
        _target: &Path,
        _parent: &Path,
        _name: &OsStr,
        _allow_dangling: bool,
    ) -> Result<PathBuf> {
        Err(CoreError::Unsupported {
            operation: "create symlink".to_owned(),
        })
    }

    fn create_hardlink(&self, _source: &Path, _parent: &Path, _name: &OsStr) -> Result<PathBuf> {
        Err(CoreError::Unsupported {
            operation: "create hard link".to_owned(),
        })
    }

    fn chmod(&self, _path: &Path, _mode: u32) -> Result<()> {
        Err(CoreError::Unsupported {
            operation: "chmod".to_owned(),
        })
    }

    fn chown(&self, _path: &Path, _uid: u32, _gid: u32) -> Result<()> {
        Err(CoreError::Unsupported {
            operation: "chown".to_owned(),
        })
    }
}

#[cfg(test)]
mod tests;
