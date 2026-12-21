//! FTP and explicit FTPS backend (features 108 and 109).
//!
//! The adapter uses `suppaftp` for the wire protocol but owns configuration,
//! path validation, credential redaction, error mapping and safe write
//! semantics. FTPS always performs certificate verification through rustls;
//! an unknown or untrusted certificate is rejected instead of being ignored.
//! Credentials are never formatted into errors or logs, and `suppaftp` is
//! compiled with `no-log` so its trace logging cannot print the `PASS`
//! command.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs;
use std::io::{self, BufReader, Cursor, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use rcommander_core::backend::{Capabilities, FileBackend, FileEntry, FileKind, FileMetadata};
use rcommander_core::{CoreError, Result};
use rustls::RootCertStore;
use suppaftp::list::{File as FtpListFile, PosixPexQuery};
use suppaftp::types::FileType as FtpTransferType;
use suppaftp::{FtpError, FtpStream, RustlsConnector, RustlsFtpStream, Status};

use crate::common::{contains_control, join_remote, remote_path, validate_remote_name};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Username and password for an FTP/FTPS connection.
///
/// `Debug` output always replaces both values with `<redacted>` so the
/// credentials cannot leak through formatting or logs.
#[derive(Clone, PartialEq, Eq)]
pub struct FtpCredentials {
    username: String,
    password: String,
}

impl FtpCredentials {
    /// Creates credentials from a username and password.
    #[must_use]
    pub fn new(username: impl Into<String>, password: impl Into<String>) -> Self {
        Self {
            username: username.into(),
            password: password.into(),
        }
    }
}

impl fmt::Debug for FtpCredentials {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FtpCredentials")
            .field("username", &"<redacted>")
            .field("password", &"<redacted>")
            .finish()
    }
}

/// Transport security mode for an FTP connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FtpSecurity {
    /// Plain FTP without encryption.
    Plain,
    /// Explicit FTPS (`AUTH TLS` before login, protected data channel).
    ExplicitTls,
}

/// Connection settings for [`FtpBackend`].
///
/// `Debug` output delegates credentials to [`FtpCredentials`], which redacts
/// them. The type deliberately does not implement `Serialize`, so credentials
/// cannot end up in TOML through this type.
#[derive(Clone, PartialEq, Eq)]
pub struct FtpConfig {
    host: String,
    port: u16,
    credentials: FtpCredentials,
    security: FtpSecurity,
    tls_server_name: Option<String>,
    ca_cert_file: Option<PathBuf>,
    timeout: Duration,
}

impl FtpConfig {
    /// Creates a plain FTP configuration for `host` with default port 21.
    #[must_use]
    pub fn new(host: impl Into<String>, credentials: FtpCredentials) -> Self {
        Self {
            host: host.into(),
            port: 21,
            credentials,
            security: FtpSecurity::Plain,
            tls_server_name: None,
            ca_cert_file: None,
            timeout: Duration::from_secs(30),
        }
    }

    /// Sets the TCP port.
    #[must_use]
    pub fn with_port(mut self, port: u16) -> Self {
        self.port = port;
        self
    }

    /// Selects plain FTP or explicit FTPS.
    #[must_use]
    pub fn with_security(mut self, security: FtpSecurity) -> Self {
        self.security = security;
        self
    }

    /// Overrides the server name used for TLS certificate verification.
    ///
    /// Defaults to `host` when unset. This is useful when connecting through
    /// an address whose certificate names a different host.
    #[must_use]
    pub fn with_tls_server_name(mut self, server_name: impl Into<String>) -> Self {
        self.tls_server_name = Some(server_name.into());
        self
    }

    /// Adds a PEM file with extra trust anchors for FTPS verification.
    ///
    /// The file is added on top of the system and Mozilla roots; it does not
    /// disable certificate verification.
    #[must_use]
    pub fn with_ca_cert_file(mut self, path: impl Into<PathBuf>) -> Self {
        self.ca_cert_file = Some(path.into());
        self
    }

    /// Sets the TCP connect/read/write timeout.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

impl fmt::Debug for FtpConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FtpConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("credentials", &self.credentials)
            .field("security", &self.security)
            .field("tls_server_name", &self.tls_server_name)
            .field("ca_cert_file", &self.ca_cert_file)
            .field("timeout", &self.timeout)
            .finish()
    }
}

/// FTP/FTPS backend implementing [`FileBackend`].
///
/// The backend serializes commands through an internal mutex because FTP has
/// one control session. Its declared capabilities are deliberately honest:
/// rename is not advertised as atomic, and chmod, chown, symlinks, hardlinks
/// and resume are not supported.
pub struct FtpBackend {
    server: String,
    security: FtpSecurity,
    session: Mutex<FtpSession>,
}

impl fmt::Debug for FtpBackend {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FtpBackend")
            .field("server", &self.server)
            .field("security", &self.security)
            .field("session", &"<connected>")
            .finish()
    }
}

impl FtpBackend {
    /// Connects, upgrades to TLS when configured and logs in.
    ///
    /// For FTPS the certificate is verified before any credentials are sent.
    /// Errors never contain the username or password.
    pub fn connect(config: FtpConfig) -> Result<Self> {
        let FtpConfig {
            host,
            port,
            credentials,
            security,
            tls_server_name,
            ca_cert_file,
            timeout,
        } = config;

        validate_host(&host)?;
        validate_credential_value("username", &credentials.username)?;
        validate_credential_value("password", &credentials.password)?;
        if credentials.username.is_empty() {
            return Err(CoreError::Config {
                message: "FTP username must not be empty".to_owned(),
            });
        }
        if port == 0 {
            return Err(CoreError::Config {
                message: "FTP port must be between 1 and 65535".to_owned(),
            });
        }
        if timeout.is_zero() {
            return Err(CoreError::Config {
                message: "FTP timeout must be greater than zero".to_owned(),
            });
        }

        let server = format!("{host}:{port}");
        let tcp = connect_tcp(&host, port, timeout, &server)?;
        let session = match security {
            FtpSecurity::Plain => {
                let stream = FtpStream::connect_with_stream(tcp)
                    .map_err(|error| map_connect_error(&server, error))?;
                let mut stream = stream.passive_stream_builder(passive_builder(timeout));
                stream
                    .login(&credentials.username, &credentials.password)
                    .map_err(|error| map_auth_error(&server, error))?;
                stream
                    .transfer_type(FtpTransferType::Binary)
                    .map_err(|error| {
                        map_op_error(&server, Path::new("/"), "set transfer type", error)
                    })?;
                FtpSession::Plain(stream)
            }
            FtpSecurity::ExplicitTls => {
                let server_name = tls_server_name.unwrap_or_else(|| host.clone());
                let tls_config = build_tls_config(ca_cert_file.as_deref(), &server)?;
                let stream = RustlsFtpStream::connect_with_stream(tcp)
                    .map_err(|error| map_connect_error(&server, error))?;
                let stream = stream.passive_stream_builder(passive_builder(timeout));
                let mut stream = stream
                    .into_secure(RustlsConnector::from(tls_config), &server_name)
                    .map_err(|error| map_secure_error(&server, error))?;
                stream
                    .login(&credentials.username, &credentials.password)
                    .map_err(|error| map_auth_error(&server, error))?;
                stream
                    .transfer_type(FtpTransferType::Binary)
                    .map_err(|error| {
                        map_op_error(&server, Path::new("/"), "set transfer type", error)
                    })?;
                FtpSession::Secure(stream)
            }
        };

        tracing::info!(%server, ?security, "FTP connection established");
        Ok(Self {
            server,
            security,
            session: Mutex::new(session),
        })
    }

    /// Downloads `path` into `writer` without buffering the whole file.
    pub fn download_to(&self, path: &Path, writer: &mut dyn Write) -> Result<u64> {
        let path_str = remote_path(path)?;
        let path_buf = PathBuf::from(&path_str);
        let mut session = self.lock()?;
        session
            .retr_to(&path_str, writer)
            .map_err(|error| map_op_error(&self.server, &path_buf, "read", error))
    }

    /// Uploads from `reader` into `parent`/`name` without buffering the file.
    ///
    /// The data is first uploaded to a temporary sibling and only then
    /// installed, so a failed upload keeps an existing target untouched.
    pub fn upload_from(
        &self,
        parent: &Path,
        name: &OsStr,
        reader: &mut dyn Read,
        replace: bool,
    ) -> Result<PathBuf> {
        let name_str = validate_remote_name(name)?;
        let parent_str = remote_path(parent)?;
        let target_str = join_remote(&parent_str, &name_str);
        let target_path = PathBuf::from(&target_str);
        let mut session = self.lock()?;

        let existing = self.lookup(&mut session, &target_str)?;
        if let Some(metadata) = &existing {
            if !replace {
                return Err(CoreError::io(
                    &target_path,
                    io::Error::from(io::ErrorKind::AlreadyExists),
                ));
            }
            if metadata.kind == FileKind::Directory {
                return Err(CoreError::Refused {
                    reason: format!(
                        "cannot overwrite remote directory {} with a file",
                        target_path.display()
                    ),
                });
            }
        }

        let temp_name = unique_temp_name(".rcommander_tmp");
        let temp_str = join_remote(&parent_str, &temp_name);
        let temp_path = PathBuf::from(&temp_str);

        let uploaded = match session.put_reader(&temp_str, reader) {
            Ok(uploaded) => uploaded,
            Err(error) => {
                let _ = session.rm(&temp_str);
                return Err(map_op_error(&self.server, &temp_path, "write", error));
            }
        };

        match session.size(&temp_str) {
            Ok(size) => {
                if u64::try_from(size).unwrap_or(u64::MAX) != uploaded {
                    let _ = session.rm(&temp_str);
                    return Err(CoreError::Remote {
                        operation: "write".to_owned(),
                        path: target_path,
                        reason: format!(
                            "uploaded size {uploaded} does not match server size {size}"
                        ),
                    });
                }
            }
            Err(error) if is_unsupported_command(&error) => {}
            Err(error) => {
                let _ = session.rm(&temp_str);
                return Err(map_op_error(&self.server, &temp_path, "verify", error));
            }
        }

        if !replace && self.lookup(&mut session, &target_str)?.is_some() {
            let _ = session.rm(&temp_str);
            return Err(CoreError::io(
                &target_path,
                io::Error::from(io::ErrorKind::AlreadyExists),
            ));
        }

        let install_result =
            self.rename_paths(&mut session, &temp_str, &target_str, replace, existing);
        if install_result.is_err() {
            let _ = session.rm(&temp_str);
        }
        install_result.map(|()| target_path)
    }

    fn lock(&self) -> Result<MutexGuard<'_, FtpSession>> {
        self.session.lock().map_err(|_| CoreError::Connection {
            server: self.server.clone(),
            reason: "the connection state is no longer usable".to_owned(),
        })
    }

    fn list_entries(
        &self,
        session: &mut FtpSession,
        directory: &str,
    ) -> Result<Vec<(String, FileMetadata)>> {
        let directory_path = Path::new(directory);
        let mlsd = match session.mlsd(directory) {
            Ok(lines) => Some(lines),
            Err(error) if is_unsupported_command(&error) => None,
            Err(error) => {
                return Err(map_op_error(&self.server, directory_path, "list", error));
            }
        };

        if let Some(lines) = mlsd {
            let entries = parse_mlsd_lines(&lines);
            if entries.is_empty() && !lines.is_empty() {
                // The server advertised MLSD but produced no parseable lines;
                // fall back to the traditional LIST format.
            } else {
                return Ok(entries);
            }
        }

        let lines = session
            .list(directory)
            .map_err(|error| map_op_error(&self.server, directory_path, "list", error))?;
        Ok(parse_list_lines(&lines))
    }

    fn lookup(&self, session: &mut FtpSession, path_str: &str) -> Result<Option<FileMetadata>> {
        if path_str == "/" {
            return Ok(Some(directory_metadata()));
        }

        match session.mlst(path_str) {
            Ok(line) => {
                if let Some((_name, metadata)) = parse_mlsx_line(line.trim()) {
                    return Ok(Some(metadata));
                }
            }
            Err(error) if is_unsupported_command(&error) => {}
            Err(error) => {
                return match map_op_error(&self.server, Path::new(path_str), "stat", error) {
                    CoreError::Io { source, .. } if source.kind() == io::ErrorKind::NotFound => {
                        Ok(None)
                    }
                    other => Err(other),
                };
            }
        }

        let path = Path::new(path_str);
        let parent = path
            .parent()
            .and_then(|parent| parent.to_str())
            .filter(|parent| !parent.is_empty())
            .unwrap_or("/");
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            return Ok(None);
        };

        let entries = match self.list_entries(session, parent) {
            Ok(entries) => entries,
            Err(CoreError::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound => {
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        Ok(entries
            .into_iter()
            .find(|(entry_name, _)| entry_name == name)
            .map(|(_, metadata)| metadata))
    }

    fn rename_paths(
        &self,
        session: &mut FtpSession,
        source_str: &str,
        target_str: &str,
        replace: bool,
        target_metadata: Option<FileMetadata>,
    ) -> Result<()> {
        if source_str == target_str {
            return Ok(());
        }
        let source_path = Path::new(source_str);
        let target_path = Path::new(target_str);

        let Some(target_metadata) = target_metadata else {
            return session
                .rename(source_str, target_str)
                .map_err(|error| map_op_error(&self.server, source_path, "rename", error));
        };

        if !replace {
            return Err(CoreError::io(
                target_path,
                io::Error::from(io::ErrorKind::AlreadyExists),
            ));
        }

        let parent_str = parent_of(target_str);
        let backup_name = unique_temp_name(".rcommander_bak");
        let backup_str = join_remote(&parent_str, &backup_name);
        let backup_path = Path::new(&backup_str);

        session
            .rename(target_str, &backup_str)
            .map_err(|error| map_op_error(&self.server, target_path, "rename", error))?;

        if let Err(error) = session.rename(source_str, target_str) {
            if let Err(restore_error) = session.rename(&backup_str, target_str) {
                tracing::error!(
                    server = %self.server,
                    path = %target_path.display(),
                    %restore_error,
                    "failed to restore remote target after failed rename"
                );
            }
            return Err(map_op_error(&self.server, source_path, "rename", error));
        }

        if target_metadata.kind == FileKind::Directory {
            if let Err(error) = self.remove_tree(session, &backup_str, backup_path) {
                tracing::warn!(
                    server = %self.server,
                    path = %backup_path.display(),
                    %error,
                    "failed to remove remote backup directory"
                );
            }
        } else if let Err(error) = session.rm(&backup_str) {
            tracing::warn!(
                server = %self.server,
                path = %backup_path.display(),
                %error,
                "failed to remove remote backup file"
            );
        }

        Ok(())
    }

    fn remove_tree(&self, session: &mut FtpSession, path_str: &str, path: &Path) -> Result<()> {
        let entries = self.list_entries(session, path_str)?;
        for (name, metadata) in entries {
            validate_remote_name(OsStr::new(&name))?;
            let child_str = join_remote(path_str, &name);
            let child_path = PathBuf::from(&child_str);
            if metadata.kind == FileKind::Directory {
                self.remove_tree(session, &child_str, &child_path)?;
            } else {
                session
                    .rm(&child_str)
                    .map_err(|error| map_op_error(&self.server, &child_path, "remove", error))?;
            }
        }
        session
            .rmdir(path_str)
            .map_err(|error| map_op_error(&self.server, path, "remove", error))
    }

    fn copy_inner(
        &self,
        session: &mut FtpSession,
        source_str: &str,
        parent_str: &str,
        name: &str,
        target_str: &str,
        replace: bool,
    ) -> Result<()> {
        let source_path = Path::new(source_str);
        let target_path = Path::new(target_str);
        let source_metadata = self
            .lookup(session, source_str)?
            .ok_or_else(|| CoreError::io(source_path, io::Error::from(io::ErrorKind::NotFound)))?;

        match source_metadata.kind {
            FileKind::Regular => {
                let mut content = Vec::new();
                session
                    .retr_to(source_str, &mut content)
                    .map_err(|error| map_op_error(&self.server, source_path, "read", error))?;
                self.upload_from_bytes(session, parent_str, name, &content, replace)?;
                Ok(())
            }
            FileKind::Directory => {
                if parent_str == source_str || parent_str.starts_with(&format!("{source_str}/")) {
                    return Err(CoreError::Refused {
                        reason: "cannot copy a directory into itself".to_owned(),
                    });
                }
                let target_metadata = self.lookup(session, target_str)?;
                if target_metadata.is_some() && !replace {
                    return Err(CoreError::io(
                        target_path,
                        io::Error::from(io::ErrorKind::AlreadyExists),
                    ));
                }

                let temp_name = unique_temp_name(".rcommander_copy");
                let temp_str = join_remote(parent_str, &temp_name);
                let temp_path = PathBuf::from(&temp_str);
                session
                    .mkdir(&temp_str)
                    .map_err(|error| map_op_error(&self.server, &temp_path, "copy", error))?;

                let copy_result = (|| -> Result<()> {
                    let entries = self.list_entries(session, source_str)?;
                    for (entry_name, _) in entries {
                        validate_remote_name(OsStr::new(&entry_name))?;
                        let child_source = join_remote(source_str, &entry_name);
                        let child_target = join_remote(&temp_str, &entry_name);
                        self.copy_inner(
                            session,
                            &child_source,
                            &temp_str,
                            &entry_name,
                            &child_target,
                            false,
                        )?;
                    }
                    Ok(())
                })();

                if let Err(error) = copy_result {
                    let _ = self.remove_tree(session, &temp_str, &temp_path);
                    return Err(error);
                }

                let install =
                    self.rename_paths(session, &temp_str, target_str, replace, target_metadata);
                if install.is_err() {
                    let _ = self.remove_tree(session, &temp_str, &temp_path);
                }
                install
            }
            _ => Err(CoreError::Unsupported {
                operation: "copy of symbolic links or special files on FTP".to_owned(),
            }),
        }
    }

    fn upload_from_bytes(
        &self,
        session: &mut FtpSession,
        parent_str: &str,
        name: &str,
        content: &[u8],
        replace: bool,
    ) -> Result<()> {
        let target_str = join_remote(parent_str, name);
        let target_path = PathBuf::from(&target_str);
        let existing = self.lookup(session, &target_str)?;
        if let Some(metadata) = &existing {
            if !replace {
                return Err(CoreError::io(
                    &target_path,
                    io::Error::from(io::ErrorKind::AlreadyExists),
                ));
            }
            if metadata.kind == FileKind::Directory {
                return Err(CoreError::Refused {
                    reason: format!(
                        "cannot overwrite remote directory {} with a file",
                        target_path.display()
                    ),
                });
            }
        }

        let temp_name = unique_temp_name(".rcommander_tmp");
        let temp_str = join_remote(parent_str, &temp_name);
        let temp_path = PathBuf::from(&temp_str);
        let mut cursor = Cursor::new(content);
        if let Err(error) = session.put_reader(&temp_str, &mut cursor) {
            let _ = session.rm(&temp_str);
            return Err(map_op_error(&self.server, &temp_path, "write", error));
        }

        let install = self.rename_paths(session, &temp_str, &target_str, replace, existing);
        if install.is_err() {
            let _ = session.rm(&temp_str);
        }
        install
    }
}

impl FileBackend for FtpBackend {
    fn capabilities(&self) -> Capabilities {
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

    fn list(&self, directory: &Path) -> Result<Vec<FileEntry>> {
        let directory_str = remote_path(directory)?;
        let directory_path = PathBuf::from(&directory_str);
        let mut session = self.lock()?;
        let entries = self.list_entries(&mut session, &directory_str)?;
        Ok(entries
            .into_iter()
            .map(|(name, metadata)| {
                let os_name = OsString::from(&name);
                let path = directory_path.join(&os_name);
                FileEntry::new(os_name, path, Some(metadata))
            })
            .collect())
    }

    fn stat(&self, path: &Path) -> Result<FileEntry> {
        let path_str = remote_path(path)?;
        let path_buf = PathBuf::from(&path_str);
        let mut session = self.lock()?;
        let metadata = self.lookup(&mut session, &path_str)?;
        let Some(metadata) = metadata else {
            return Err(CoreError::io(
                &path_buf,
                io::Error::from(io::ErrorKind::NotFound),
            ));
        };
        let name = path_buf
            .file_name()
            .map_or_else(|| path_buf.as_os_str().to_os_string(), OsStr::to_os_string);
        Ok(FileEntry::new(name, path_buf, Some(metadata)))
    }

    fn create_dir(&self, parent: &Path, name: &OsStr) -> Result<PathBuf> {
        let name_str = validate_remote_name(name)?;
        let parent_str = remote_path(parent)?;
        let target_str = join_remote(&parent_str, &name_str);
        let target_path = PathBuf::from(&target_str);
        let mut session = self.lock()?;
        if self.lookup(&mut session, &target_str)?.is_some() {
            return Err(CoreError::io(
                &target_path,
                io::Error::from(io::ErrorKind::AlreadyExists),
            ));
        }
        match session.mkdir(&target_str) {
            Ok(()) => Ok(target_path),
            Err(error) => {
                let mapped = map_op_error(&self.server, &target_path, "create directory", error);
                if self.lookup(&mut session, &target_str)?.is_some() {
                    return Err(CoreError::io(
                        &target_path,
                        io::Error::from(io::ErrorKind::AlreadyExists),
                    ));
                }
                Err(mapped)
            }
        }
    }

    fn create_file(&self, parent: &Path, name: &OsStr) -> Result<PathBuf> {
        let mut empty = Cursor::new(Vec::new());
        self.upload_from(parent, name, &mut empty, false)
    }

    fn read_file(&self, path: &Path) -> Result<Vec<u8>> {
        let mut content = Vec::new();
        self.download_to(path, &mut content)?;
        Ok(content)
    }

    fn write_file(
        &self,
        parent: &Path,
        name: &OsStr,
        content: &[u8],
        replace: bool,
    ) -> Result<PathBuf> {
        let mut cursor = Cursor::new(content);
        self.upload_from(parent, name, &mut cursor, replace)
    }

    fn rename(&self, source: &Path, new_name: &OsStr, replace: bool) -> Result<PathBuf> {
        let name_str = validate_remote_name(new_name)?;
        let source_str = remote_path(source)?;
        let source_path = PathBuf::from(&source_str);
        let parent = source.parent().ok_or_else(|| CoreError::Refused {
            reason: "the source has no parent directory".to_owned(),
        })?;
        let parent_str = remote_path(parent)?;
        let target_str = join_remote(&parent_str, &name_str);
        let target_path = PathBuf::from(&target_str);
        let mut session = self.lock()?;
        if source_str == target_str {
            return Ok(target_path);
        }
        if self.lookup(&mut session, &source_str)?.is_none() {
            return Err(CoreError::io(
                &source_path,
                io::Error::from(io::ErrorKind::NotFound),
            ));
        }
        let target_metadata = self.lookup(&mut session, &target_str)?;
        self.rename_paths(
            &mut session,
            &source_str,
            &target_str,
            replace,
            target_metadata,
        )?;
        Ok(target_path)
    }

    fn copy(&self, source: &Path, parent: &Path, name: &OsStr, replace: bool) -> Result<PathBuf> {
        let name_str = validate_remote_name(name)?;
        let source_str = remote_path(source)?;
        let parent_str = remote_path(parent)?;
        let target_str = join_remote(&parent_str, &name_str);
        let target_path = PathBuf::from(&target_str);
        if source_str == target_str {
            return Err(CoreError::Refused {
                reason: "cannot copy an entry onto itself".to_owned(),
            });
        }
        let mut session = self.lock()?;
        self.copy_inner(
            &mut session,
            &source_str,
            &parent_str,
            &name_str,
            &target_str,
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
        let name_str = validate_remote_name(name)?;
        let source_str = remote_path(source)?;
        let source_path = PathBuf::from(&source_str);
        let parent_str = remote_path(parent)?;
        let target_str = join_remote(&parent_str, &name_str);
        let target_path = PathBuf::from(&target_str);
        if source_str == target_str {
            return Ok(target_path);
        }
        let mut session = self.lock()?;
        let source_metadata = self
            .lookup(&mut session, &source_str)?
            .ok_or_else(|| CoreError::io(&source_path, io::Error::from(io::ErrorKind::NotFound)))?;
        if source_metadata.kind == FileKind::Directory
            && (parent_str == source_str || parent_str.starts_with(&format!("{source_str}/")))
        {
            return Err(CoreError::Refused {
                reason: "cannot move a directory into itself or its descendant".to_owned(),
            });
        }
        let target_metadata = self.lookup(&mut session, &target_str)?;
        self.rename_paths(
            &mut session,
            &source_str,
            &target_str,
            replace,
            target_metadata,
        )?;
        Ok(target_path)
    }

    fn remove_entry(&self, path: &Path, recursive: bool) -> Result<()> {
        let path_str = remote_path(path)?;
        let path_buf = PathBuf::from(&path_str);
        if path_str == "/" {
            return Err(CoreError::Refused {
                reason: "refusing to remove the remote root directory".to_owned(),
            });
        }
        let mut session = self.lock()?;
        let metadata = self
            .lookup(&mut session, &path_str)?
            .ok_or_else(|| CoreError::io(&path_buf, io::Error::from(io::ErrorKind::NotFound)))?;
        if metadata.kind == FileKind::Directory {
            if !recursive {
                return Err(CoreError::Refused {
                    reason: format!(
                        "{} is a directory; recursive deletion was not confirmed",
                        path_buf.display()
                    ),
                });
            }
            self.remove_tree(&mut session, &path_str, &path_buf)
        } else {
            session
                .rm(&path_str)
                .map_err(|error| map_op_error(&self.server, &path_buf, "remove", error))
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
            operation: "create_symlink: FTP does not support symbolic links".to_owned(),
        })
    }

    fn create_hardlink(&self, _source: &Path, _parent: &Path, _name: &OsStr) -> Result<PathBuf> {
        Err(CoreError::Unsupported {
            operation: "create_hardlink: FTP does not support hard links".to_owned(),
        })
    }

    fn chmod(&self, _path: &Path, _mode: u32) -> Result<()> {
        Err(CoreError::Unsupported {
            operation: "chmod: FTP does not expose permission changes".to_owned(),
        })
    }

    fn chown(&self, _path: &Path, _uid: u32, _gid: u32) -> Result<()> {
        Err(CoreError::Unsupported {
            operation: "chown: FTP does not expose ownership changes".to_owned(),
        })
    }
}

impl Drop for FtpBackend {
    fn drop(&mut self) {
        if let Ok(mut session) = self.session.lock() {
            let _ = session.quit();
        }
    }
}

enum FtpSession {
    Plain(FtpStream),
    Secure(RustlsFtpStream),
}

impl FtpSession {
    fn quit(&mut self) -> suppaftp::FtpResult<()> {
        match self {
            Self::Plain(stream) => stream.quit(),
            Self::Secure(stream) => stream.quit(),
        }
    }

    fn list(&mut self, path: &str) -> suppaftp::FtpResult<Vec<String>> {
        match self {
            Self::Plain(stream) => stream.list(Some(path)),
            Self::Secure(stream) => stream.list(Some(path)),
        }
    }

    fn mlsd(&mut self, path: &str) -> suppaftp::FtpResult<Vec<String>> {
        match self {
            Self::Plain(stream) => stream.mlsd(Some(path)),
            Self::Secure(stream) => stream.mlsd(Some(path)),
        }
    }

    fn mlst(&mut self, path: &str) -> suppaftp::FtpResult<String> {
        match self {
            Self::Plain(stream) => stream.mlst(Some(path)),
            Self::Secure(stream) => stream.mlst(Some(path)),
        }
    }

    fn retr_to(&mut self, path: &str, writer: &mut dyn Write) -> suppaftp::FtpResult<u64> {
        match self {
            Self::Plain(stream) => retr_plain(stream, path, writer),
            Self::Secure(stream) => retr_secure(stream, path, writer),
        }
    }

    fn put_reader(&mut self, path: &str, reader: &mut dyn Read) -> suppaftp::FtpResult<u64> {
        match self {
            Self::Plain(stream) => put_plain(stream, path, reader),
            Self::Secure(stream) => put_secure(stream, path, reader),
        }
    }

    fn mkdir(&mut self, path: &str) -> suppaftp::FtpResult<()> {
        match self {
            Self::Plain(stream) => stream.mkdir(path),
            Self::Secure(stream) => stream.mkdir(path),
        }
    }

    fn rmdir(&mut self, path: &str) -> suppaftp::FtpResult<()> {
        match self {
            Self::Plain(stream) => stream.rmdir(path),
            Self::Secure(stream) => stream.rmdir(path),
        }
    }

    fn rm(&mut self, path: &str) -> suppaftp::FtpResult<()> {
        match self {
            Self::Plain(stream) => stream.rm(path),
            Self::Secure(stream) => stream.rm(path),
        }
    }

    fn rename(&mut self, from: &str, to: &str) -> suppaftp::FtpResult<()> {
        match self {
            Self::Plain(stream) => stream.rename(from, to),
            Self::Secure(stream) => stream.rename(from, to),
        }
    }

    fn size(&mut self, path: &str) -> suppaftp::FtpResult<usize> {
        match self {
            Self::Plain(stream) => stream.size(path),
            Self::Secure(stream) => stream.size(path),
        }
    }
}

fn copy_download<R: Read>(data: &mut R, writer: &mut dyn Write) -> suppaftp::FtpResult<u64> {
    let mut buffer = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        match data.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                writer
                    .write_all(&buffer[..read])
                    .map_err(FtpError::ConnectionError)?;
                total = total.saturating_add(read as u64);
            }
            // Some FTPS servers close the data connection without a TLS
            // close_notify. The control channel still has to confirm the
            // transfer with 226, so an unclean EOF is treated as end of data.
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => break,
            Err(error) => return Err(FtpError::ConnectionError(error)),
        }
    }
    Ok(total)
}

fn retr_plain(
    stream: &mut FtpStream,
    path: &str,
    writer: &mut dyn Write,
) -> suppaftp::FtpResult<u64> {
    let mut data = stream.retr_as_stream(path)?;
    let result = copy_download(&mut data, writer);
    let finalize = stream.finalize_retr_stream(data);
    let written = result?;
    finalize?;
    Ok(written)
}

fn retr_secure(
    stream: &mut RustlsFtpStream,
    path: &str,
    writer: &mut dyn Write,
) -> suppaftp::FtpResult<u64> {
    let mut data = stream.retr_as_stream(path)?;
    let result = copy_download(&mut data, writer);
    let finalize = stream.finalize_retr_stream(data);
    let written = result?;
    finalize?;
    Ok(written)
}

fn put_plain(
    stream: &mut FtpStream,
    path: &str,
    reader: &mut dyn Read,
) -> suppaftp::FtpResult<u64> {
    let mut data = stream.put_with_stream(path)?;
    let result = io::copy(reader, &mut data).map_err(FtpError::ConnectionError);
    let finalize = stream.finalize_put_stream(data);
    let written = result?;
    finalize?;
    Ok(written)
}

fn put_secure(
    stream: &mut RustlsFtpStream,
    path: &str,
    reader: &mut dyn Read,
) -> suppaftp::FtpResult<u64> {
    let mut data = stream.put_with_stream(path)?;
    let result = io::copy(reader, &mut data).map_err(FtpError::ConnectionError);
    let finalize = stream.finalize_put_stream(data);
    let written = result?;
    finalize?;
    Ok(written)
}

fn validate_host(host: &str) -> Result<()> {
    if host.is_empty() {
        return Err(CoreError::Config {
            message: "FTP host must not be empty".to_owned(),
        });
    }
    if host
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(CoreError::Config {
            message: "FTP host contains whitespace or control characters".to_owned(),
        });
    }
    Ok(())
}

fn validate_credential_value(field: &str, value: &str) -> Result<()> {
    if value
        .bytes()
        .any(|byte| byte == b'\r' || byte == b'\n' || byte == 0)
    {
        return Err(CoreError::Config {
            message: format!("FTP {field} contains a control character"),
        });
    }
    Ok(())
}

fn connect_tcp(host: &str, port: u16, timeout: Duration, server: &str) -> Result<TcpStream> {
    let addresses = (host, port)
        .to_socket_addrs()
        .map_err(|error| CoreError::Connection {
            server: server.to_owned(),
            reason: error.to_string(),
        })?
        .collect::<Vec<_>>();
    if addresses.is_empty() {
        return Err(CoreError::Connection {
            server: server.to_owned(),
            reason: "no addresses resolved".to_owned(),
        });
    }

    let mut last_error = None;
    for address in addresses {
        match TcpStream::connect_timeout(&address, timeout) {
            Ok(stream) => {
                stream
                    .set_read_timeout(Some(timeout))
                    .map_err(|error| CoreError::Connection {
                        server: server.to_owned(),
                        reason: error.to_string(),
                    })?;
                stream
                    .set_write_timeout(Some(timeout))
                    .map_err(|error| CoreError::Connection {
                        server: server.to_owned(),
                        reason: error.to_string(),
                    })?;
                return Ok(stream);
            }
            Err(error) => last_error = Some(error),
        }
    }

    Err(CoreError::Connection {
        server: server.to_owned(),
        reason: last_error
            .map_or_else(|| "connection failed".to_owned(), |error| error.to_string()),
    })
}

fn passive_builder(
    timeout: Duration,
) -> impl Fn(SocketAddr) -> suppaftp::FtpResult<TcpStream> + Send + Sync + 'static {
    move |address| {
        let stream =
            TcpStream::connect_timeout(&address, timeout).map_err(FtpError::ConnectionError)?;
        stream
            .set_read_timeout(Some(timeout))
            .map_err(FtpError::ConnectionError)?;
        stream
            .set_write_timeout(Some(timeout))
            .map_err(FtpError::ConnectionError)?;
        Ok(stream)
    }
}

fn build_tls_config(
    ca_cert_file: Option<&Path>,
    server: &str,
) -> Result<Arc<rustls::ClientConfig>> {
    let mut roots = RootCertStore::empty();
    let native = rustls_native_certs::load_native_certs();
    for certificate in native.certs {
        let _ = roots.add(certificate);
    }
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());

    if let Some(path) = ca_cert_file {
        let data = fs::read(path).map_err(|error| CoreError::io(path, error))?;
        let mut reader = BufReader::new(data.as_slice());
        let certificates = rustls_pemfile::certs(&mut reader)
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|error| CoreError::Config {
                message: format!("invalid CA certificate file {}: {error}", path.display()),
            })?;
        if certificates.is_empty() {
            return Err(CoreError::Config {
                message: format!(
                    "CA certificate file {} contains no certificates",
                    path.display()
                ),
            });
        }
        for certificate in certificates {
            roots.add(certificate).map_err(|error| CoreError::Config {
                message: format!("invalid CA certificate in {}: {error}", path.display()),
            })?;
        }
    }

    if roots.is_empty() {
        return Err(CoreError::Verification {
            server: server.to_owned(),
            reason: "no TLS trust anchors are available".to_owned(),
        });
    }

    // rustls 0.23.48 deprecated the *ring* provider only because it lacks
    // post-quantum key exchange. We deliberately stay on *ring* (pure Rust,
    // no CMake/native build) and keep certificate verification mandatory.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| CoreError::Verification {
            server: server.to_owned(),
            reason: error.to_string(),
        })?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

fn is_unsupported_command(error: &FtpError) -> bool {
    matches!(
        error,
        FtpError::UnexpectedResponse(response)
            if matches!(
                response.status,
                Status::BadCommand
                    | Status::BadArguments
                    | Status::NotImplemented
                    | Status::NotImplementedParameter
            )
    )
}

fn describe_ftp_error(error: &FtpError) -> String {
    match error {
        FtpError::ConnectionError(source) => source.to_string(),
        FtpError::SecureError(_) => "TLS failure".to_owned(),
        FtpError::UnexpectedResponse(response) => format!(
            "server returned status {} ({})",
            response.status.code(),
            response.status.desc()
        ),
        FtpError::BadResponse => "invalid server response".to_owned(),
        FtpError::InvalidAddress(error) => error.to_string(),
    }
}

fn map_connect_error(server: &str, error: FtpError) -> CoreError {
    match error {
        FtpError::ConnectionError(source) => CoreError::Connection {
            server: server.to_owned(),
            reason: source.to_string(),
        },
        FtpError::SecureError(_) => CoreError::Verification {
            server: server.to_owned(),
            reason: "TLS handshake failed".to_owned(),
        },
        other => CoreError::Connection {
            server: server.to_owned(),
            reason: describe_ftp_error(&other),
        },
    }
}

fn map_secure_error(server: &str, error: FtpError) -> CoreError {
    match error {
        FtpError::SecureError(message) => CoreError::Verification {
            server: server.to_owned(),
            reason: message,
        },
        FtpError::ConnectionError(source) => {
            // rustls performs the handshake lazily on the first read/write
            // after `into_secure`, so certificate failures surface as an I/O
            // error wrapping `rustls::Error`.
            if let Some(tls_error) = source
                .get_ref()
                .and_then(|inner| inner.downcast_ref::<rustls::Error>())
            {
                return CoreError::Verification {
                    server: server.to_owned(),
                    reason: tls_error.to_string(),
                };
            }
            CoreError::Connection {
                server: server.to_owned(),
                reason: source.to_string(),
            }
        }
        other => CoreError::Verification {
            server: server.to_owned(),
            reason: describe_ftp_error(&other),
        },
    }
}

fn map_auth_error(server: &str, error: FtpError) -> CoreError {
    match error {
        FtpError::ConnectionError(source) => CoreError::Connection {
            server: server.to_owned(),
            reason: source.to_string(),
        },
        FtpError::SecureError(_) => CoreError::Verification {
            server: server.to_owned(),
            reason: "TLS failure during authentication".to_owned(),
        },
        FtpError::UnexpectedResponse(response) => CoreError::Authentication {
            server: server.to_owned(),
            reason: format!(
                "server rejected credentials (status {}: {})",
                response.status.code(),
                response.status.desc()
            ),
        },
        other => CoreError::Authentication {
            server: server.to_owned(),
            reason: describe_ftp_error(&other),
        },
    }
}

fn map_op_error(server: &str, path: &Path, operation: &str, error: FtpError) -> CoreError {
    match error {
        FtpError::UnexpectedResponse(response) => {
            let status = response.status;
            let code = status.code();
            let body = String::from_utf8_lossy(&response.body).to_ascii_lowercase();
            if code == 530 {
                return CoreError::Authentication {
                    server: server.to_owned(),
                    reason: format!("server rejected the session (status {code})"),
                };
            }
            if matches!(code, 450 | 451 | 452 | 550 | 553) {
                if body.contains("not found")
                    || body.contains("no such")
                    || body.contains("does not exist")
                    || body.contains("cannot find")
                {
                    return CoreError::io(path, io::Error::from(io::ErrorKind::NotFound));
                }
                if body.contains("permission") || body.contains("denied") || body.contains("access")
                {
                    return CoreError::io(path, io::Error::from(io::ErrorKind::PermissionDenied));
                }
                if body.contains("exist") || body.contains("already") {
                    return CoreError::io(path, io::Error::from(io::ErrorKind::AlreadyExists));
                }
            }
            CoreError::Remote {
                operation: operation.to_owned(),
                path: path.to_path_buf(),
                reason: format!("server returned status {code} ({})", status.desc()),
            }
        }
        FtpError::ConnectionError(source) => CoreError::Connection {
            server: server.to_owned(),
            reason: source.to_string(),
        },
        FtpError::BadResponse => CoreError::Connection {
            server: server.to_owned(),
            reason: "the server closed the connection or sent an invalid response".to_owned(),
        },
        FtpError::SecureError(_) => CoreError::Verification {
            server: server.to_owned(),
            reason: "TLS failure during a remote operation".to_owned(),
        },
        other => CoreError::Remote {
            operation: operation.to_owned(),
            path: path.to_path_buf(),
            reason: describe_ftp_error(&other),
        },
    }
}

fn parse_mlsd_lines(lines: &[String]) -> Vec<(String, FileMetadata)> {
    let mut entries = Vec::new();
    for line in lines {
        if let Some((name, metadata)) = parse_mlsx_line(line) {
            if !is_safe_remote_name(&name) {
                tracing::debug!("skipping an FTP entry with an unsafe name");
                continue;
            }
            entries.push((name, metadata));
        }
    }
    entries
}

fn parse_mlsx_line(line: &str) -> Option<(String, FileMetadata)> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (facts, name) = trimmed.split_once(' ')?;
    let name = name.trim_start();
    if name.is_empty() || contains_control(name) {
        return None;
    }

    let mut kind = None;
    let mut size = 0u64;
    let mut modified = None;
    let mut permissions = 0u32;
    let mut uid = 0u32;
    let mut gid = 0u32;

    for fact in facts.split(';') {
        let fact = fact.trim();
        if fact.is_empty() {
            continue;
        }
        let Some((key, value)) = fact.split_once('=') else {
            continue;
        };
        match key.to_ascii_lowercase().as_str() {
            "type" => {
                let value = value.to_ascii_lowercase();
                kind = Some(if value == "dir" {
                    FileKind::Directory
                } else if value == "file" {
                    FileKind::Regular
                } else if value == "link" || value.contains("slink") || value.contains("symlink") {
                    FileKind::Symlink
                } else {
                    FileKind::Other
                });
            }
            "size" => {
                if let Ok(parsed) = value.parse::<u64>() {
                    size = parsed;
                }
            }
            "modify" => {
                modified = parse_mlsx_time(value);
            }
            "unix.mode" => {
                permissions = parse_unix_mode(value).unwrap_or(0);
            }
            "unix.uid" => {
                if let Ok(parsed) = value.parse::<u32>() {
                    uid = parsed;
                }
            }
            "unix.gid" => {
                if let Ok(parsed) = value.parse::<u32>() {
                    gid = parsed;
                }
            }
            _ => {}
        }
    }

    let kind = kind?;
    Some((
        name.to_owned(),
        FileMetadata {
            kind,
            size,
            modified,
            permissions,
            uid,
            gid,
            link_target: None,
            target_is_directory: kind == FileKind::Directory,
        },
    ))
}

fn parse_unix_mode(value: &str) -> Option<u32> {
    let value = value.trim();
    let value = value
        .strip_prefix("0o")
        .or_else(|| value.strip_prefix("0O"))
        .unwrap_or(value);
    if value.is_empty() || !value.bytes().all(|byte| matches!(byte, b'0'..=b'7')) {
        return None;
    }
    u32::from_str_radix(value, 8).ok().map(|mode| mode & 0o7777)
}

fn parse_mlsx_time(value: &str) -> Option<SystemTime> {
    let value = value.split('.').next()?;
    if value.len() != 14 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let year = value.get(0..4)?.parse::<i64>().ok()?;
    let month = value.get(4..6)?.parse::<u32>().ok()?;
    let day = value.get(6..8)?.parse::<u32>().ok()?;
    let hour = value.get(8..10)?.parse::<u32>().ok()?;
    let minute = value.get(10..12)?.parse::<u32>().ok()?;
    let second = value.get(12..14)?.parse::<u32>().ok()?;
    if !(1..=12).contains(&month)
        || day == 0
        || day > days_in_month(year, month)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let seconds = days
        .checked_mul(86_400)?
        .checked_add(i64::from(hour) * 3_600)?
        .checked_add(i64::from(minute) * 60)?
        .checked_add(i64::from(second))?;
    if seconds >= 0 {
        SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds.unsigned_abs()))
    } else {
        SystemTime::UNIX_EPOCH.checked_sub(Duration::from_secs(seconds.unsigned_abs()))
    }
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
            if leap { 29 } else { 28 }
        }
        _ => 0,
    }
}

// Days since 1970-01-01 for a proleptic Gregorian date.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_index = i64::from(month + 9) % 12;
    let day_of_year = (153 * month_index + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn is_safe_remote_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !contains_control(name)
}

fn parse_list_lines(lines: &[String]) -> Vec<(String, FileMetadata)> {
    let mut entries = Vec::new();
    for line in lines {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.trim().is_empty() || trimmed.trim_start().starts_with("total ") {
            continue;
        }
        if let Ok(file) = FtpListFile::from_posix_line(trimmed) {
            let name = file.name().to_owned();
            if !is_safe_remote_name(&name) {
                continue;
            }
            let metadata =
                metadata_from_list(&file, permissions_from_list(&file), Some(file.modified()));
            entries.push((name, metadata));
            continue;
        }
        if let Ok(file) = FtpListFile::from_dos_line(trimmed) {
            let name = file.name().to_owned();
            if !is_safe_remote_name(&name) {
                continue;
            }
            let metadata = metadata_from_list(&file, 0, Some(file.modified()));
            entries.push((name, metadata));
            continue;
        }
        tracing::debug!("skipping an unparseable FTP directory listing line");
    }
    entries
}

fn metadata_from_list(
    file: &FtpListFile,
    permissions: u32,
    modified: Option<SystemTime>,
) -> FileMetadata {
    let kind = if file.is_directory() {
        FileKind::Directory
    } else if file.is_symlink() {
        FileKind::Symlink
    } else if file.is_file() {
        FileKind::Regular
    } else {
        FileKind::Other
    };
    FileMetadata {
        kind,
        size: u64::try_from(file.size()).unwrap_or(u64::MAX),
        modified,
        permissions,
        uid: file.uid().unwrap_or(0),
        gid: file.gid().unwrap_or(0),
        link_target: file.symlink().map(Path::to_path_buf),
        target_is_directory: file.is_directory(),
    }
}

fn permissions_from_list(file: &FtpListFile) -> u32 {
    let mut mode = 0u32;
    for (query, shift) in [
        (PosixPexQuery::Owner, 6u32),
        (PosixPexQuery::Group, 3u32),
        (PosixPexQuery::Others, 0u32),
    ] {
        if file.can_read(query) {
            mode |= 0o4 << shift;
        }
        if file.can_write(query) {
            mode |= 0o2 << shift;
        }
        if file.can_execute(query) {
            mode |= 0o1 << shift;
        }
    }
    mode
}

fn directory_metadata() -> FileMetadata {
    FileMetadata {
        kind: FileKind::Directory,
        size: 0,
        modified: None,
        permissions: 0,
        uid: 0,
        gid: 0,
        link_target: None,
        target_is_directory: true,
    }
}

fn parent_of(path: &str) -> String {
    Path::new(path)
        .parent()
        .and_then(|parent| parent.to_str())
        .filter(|parent| !parent.is_empty())
        .unwrap_or("/")
        .to_owned()
}

fn unique_temp_name(prefix: &str) -> String {
    let sequence = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}_{}_{}", std::process::id(), sequence)
}

#[cfg(test)]
mod tests;
