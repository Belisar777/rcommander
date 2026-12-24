//! Remote filesystem backends.
//!
//! Stage 6 implements FTP/FTPS (features 108, 109), SFTP/SSH (110, 112, 121,
//! 122), SMB (113), saved profiles and keyring credentials (120, 123),
//! server-to-server transfers (124) and background transfer progress (128,
//! 129). Credentials are never stored in plaintext in TOML or logs.

mod common;
pub mod ftp;
pub mod keyring;
pub mod profile;
pub mod sftp;
pub mod smb;
pub mod transfer;

pub use ftp::{FtpBackend, FtpConfig, FtpCredentials, FtpSecurity};
pub use keyring::{KEYRING_SERVICE, KeyringError, SecretStore, SystemKeyring};
pub use profile::{ProfileBackendConfig, connect_profile, resolve_profile};
pub use sftp::{SftpAuth, SftpBackend, SftpConfig};
pub use smb::{SmbBackend, SmbConfig, SmbCredentials};
pub use transfer::{
    TransferMode, TransferOptions, TransferPhase, TransferProgress, TransferReport,
    ensure_resume_supported, transfer_entry, transfer_entry_with_progress,
};
