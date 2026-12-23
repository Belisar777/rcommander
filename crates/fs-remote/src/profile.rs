//! Connection profiles and their connection to remote backends
//! (features 120, 123).
//!
//! A profile loaded from TOML contains only non-secret parameters. Passwords
//! for FTP/FTPS/SMB are fetched from the system keyring by profile name; SFTP
//! uses a key file or the ssh-agent. The resolved backend configuration
//! redacts credentials in `Debug`, and connection errors never contain a
//! password.

use std::path::PathBuf;

use rcommander_config::{ConnectionKind, ConnectionProfile, Connections, ProfileSftpAuth};
use rcommander_core::backend::FileBackend;
use rcommander_core::{CoreError, Result};

use crate::ftp::{FtpBackend, FtpConfig, FtpCredentials, FtpSecurity};
use crate::keyring::SecretStore;
use crate::sftp::{SftpAuth, SftpBackend, SftpConfig};
use crate::smb::{SmbBackend, SmbConfig, SmbCredentials};

/// Validated backend configuration resolved from a connection profile.
///
/// `Debug` output delegates to the backend configuration types, which redact
/// usernames and passwords. The value still contains the password in memory
/// and must not be logged or serialized.
#[derive(Debug)]
pub enum ProfileBackendConfig {
    /// FTP or explicit FTPS configuration.
    Ftp(FtpConfig),
    /// SFTP configuration.
    Sftp(SftpConfig),
    /// SMB configuration.
    Smb(SmbConfig),
}

impl ProfileBackendConfig {
    /// Opens the network connection and returns the backend as a trait object.
    pub fn connect(self) -> Result<Box<dyn FileBackend>> {
        match self {
            Self::Ftp(config) => FtpBackend::connect(config).map(|backend| Box::new(backend) as _),
            Self::Sftp(config) => {
                SftpBackend::connect(config).map(|backend| Box::new(backend) as _)
            }
            Self::Smb(config) => SmbBackend::connect(config).map(|backend| Box::new(backend) as _),
        }
    }
}

/// Resolves a saved profile into a validated backend configuration.
///
/// The profile is validated first, then the password is loaded from the
/// system keyring for FTP/FTPS/SMB. SFTP never reads the keyring because it
/// authenticates with a key file or the ssh-agent. No network connection is
/// opened by this function.
pub fn resolve_profile(
    profile: &ConnectionProfile,
    secrets: &dyn SecretStore,
) -> Result<ProfileBackendConfig> {
    let single = Connections {
        profiles: vec![profile.clone()],
    };
    single.validate().map_err(|error| CoreError::Config {
        message: error.to_string(),
    })?;

    match profile.kind {
        ConnectionKind::Ftp | ConnectionKind::Ftps => {
            let password = load_password(profile, secrets)?;
            let mut config = FtpConfig::new(
                profile.host.clone(),
                FtpCredentials::new(profile.username.clone(), password),
            )
            .with_port(profile.effective_port())
            .with_security(if profile.kind == ConnectionKind::Ftps {
                FtpSecurity::ExplicitTls
            } else {
                FtpSecurity::Plain
            });
            if let Some(server_name) = &profile.tls_server_name {
                config = config.with_tls_server_name(server_name.clone());
            }
            if let Some(path) = &profile.ca_cert_file {
                config = config.with_ca_cert_file(path);
            }
            Ok(ProfileBackendConfig::Ftp(config))
        }
        ConnectionKind::Sftp => {
            let auth = match profile.auth {
                Some(ProfileSftpAuth::Key) => {
                    let key_file = profile.key_file.as_deref().ok_or_else(|| {
                        CoreError::Config {
                            message: format!(
                                "connection profile '{}' is missing key_file for auth = \"key\"",
                                profile.name
                            ),
                        }
                    })?;
                    SftpAuth::KeyFile(PathBuf::from(key_file))
                }
                Some(ProfileSftpAuth::Agent) => SftpAuth::Agent,
                None => {
                    return Err(CoreError::Config {
                        message: format!(
                            "connection profile '{}' is missing auth (expected \"key\" or \"agent\")",
                            profile.name
                        ),
                    });
                }
            };
            let mut config = SftpConfig::new(profile.host.clone(), profile.username.clone(), auth)
                .with_port(profile.effective_port());
            if let Some(path) = &profile.known_hosts_file {
                config = config.with_known_hosts_file(path);
            }
            if let Some(trust) = profile.trust_new_host_keys {
                config = config.with_trust_new_host_keys(trust);
            }
            Ok(ProfileBackendConfig::Sftp(config))
        }
        ConnectionKind::Smb => {
            let password = load_password(profile, secrets)?;
            let share = profile.share.as_deref().ok_or_else(|| CoreError::Config {
                message: format!(
                    "connection profile '{}' is missing share for an SMB profile",
                    profile.name
                ),
            })?;
            let mut credentials = SmbCredentials::new(profile.username.clone(), password);
            if let Some(domain) = &profile.domain {
                credentials = credentials.with_domain(domain.clone());
            }
            let config = SmbConfig::new(profile.host.clone(), share, credentials)
                .with_port(profile.effective_port());
            Ok(ProfileBackendConfig::Smb(config))
        }
    }
}

/// Resolves and connects a saved profile using the system keyring.
pub fn connect_profile(
    profile: &ConnectionProfile,
    secrets: &dyn SecretStore,
) -> Result<Box<dyn FileBackend>> {
    resolve_profile(profile, secrets)?.connect()
}

fn load_password(profile: &ConnectionProfile, secrets: &dyn SecretStore) -> Result<String> {
    secrets
        .load_password(&profile.name)
        .map_err(|error| CoreError::Config {
            message: format!(
                "cannot load password for connection profile '{}': {error}",
                profile.name
            ),
        })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::io;
    use std::sync::{Arc, Mutex};

    use rcommander_config::Config;
    use rcommander_core::CoreError;
    use tracing_subscriber::fmt::MakeWriter;

    use super::*;
    use crate::keyring::KeyringError;

    #[derive(Clone)]
    struct SharedLog(Arc<Mutex<Vec<u8>>>);

    impl io::Write for SharedLog {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().expect("log buffer").extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl<'a> MakeWriter<'a> for SharedLog {
        type Writer = SharedLog;

        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    #[derive(Debug, Default)]
    struct FakeKeyring {
        passwords: Mutex<BTreeMap<String, String>>,
        unavailable: bool,
        calls: Mutex<Vec<String>>,
    }

    impl SecretStore for FakeKeyring {
        fn store_password(
            &self,
            profile: &str,
            password: &str,
        ) -> std::result::Result<(), KeyringError> {
            self.calls
                .lock()
                .expect("fake calls")
                .push(format!("store {profile}"));
            if self.unavailable {
                return Err(KeyringError::Unavailable {
                    profile: profile.to_owned(),
                    reason: "fake keyring is unavailable".to_owned(),
                });
            }
            self.passwords
                .lock()
                .expect("fake passwords")
                .insert(profile.to_owned(), password.to_owned());
            Ok(())
        }

        fn load_password(&self, profile: &str) -> std::result::Result<String, KeyringError> {
            self.calls
                .lock()
                .expect("fake calls")
                .push(format!("load {profile}"));
            if self.unavailable {
                return Err(KeyringError::Unavailable {
                    profile: profile.to_owned(),
                    reason: "fake keyring is unavailable".to_owned(),
                });
            }
            self.passwords
                .lock()
                .expect("fake passwords")
                .get(profile)
                .cloned()
                .ok_or_else(|| KeyringError::NotFound {
                    profile: profile.to_owned(),
                })
        }

        fn delete_password(&self, profile: &str) -> std::result::Result<(), KeyringError> {
            self.calls
                .lock()
                .expect("fake calls")
                .push(format!("delete {profile}"));
            if self.unavailable {
                return Err(KeyringError::Unavailable {
                    profile: profile.to_owned(),
                    reason: "fake keyring is unavailable".to_owned(),
                });
            }
            self.passwords
                .lock()
                .expect("fake passwords")
                .remove(profile)
                .map(|_| ())
                .ok_or_else(|| KeyringError::NotFound {
                    profile: profile.to_owned(),
                })
        }
    }

    fn profile(toml: &str) -> ConnectionProfile {
        let config = Config::from_toml_str(toml).expect("profile configuration");
        config
            .connections
            .profiles
            .into_iter()
            .next()
            .expect("one profile")
    }

    fn ftp_profile() -> ConnectionProfile {
        profile(
            r#"
            [[connections.profiles]]
            name = "nas-ftp"
            kind = "ftp"
            host = "ftp.example.test"
            username = "alice"
            "#,
        )
    }

    fn ftps_profile() -> ConnectionProfile {
        profile(
            r#"
            [[connections.profiles]]
            name = "nas-ftps"
            kind = "ftps"
            host = "ftp.example.test"
            port = 2121
            username = "alice"
            tls_server_name = "ftp.example.test"
            ca_cert_file = "/etc/ssl/certs/custom-ca.pem"
            "#,
        )
    }

    fn sftp_profile() -> ConnectionProfile {
        profile(
            r#"
            [[connections.profiles]]
            name = "nas-sftp"
            kind = "sftp"
            host = "sftp.example.test"
            username = "alice"
            auth = "key"
            key_file = "/home/test/.ssh/id_ed25519"
            known_hosts_file = "/home/test/.ssh/known_hosts"
            trust_new_host_keys = false
            "#,
        )
    }

    fn smb_profile() -> ConnectionProfile {
        profile(
            r#"
            [[connections.profiles]]
            name = "nas-smb"
            kind = "smb"
            host = "smb.example.test"
            port = 1445
            username = "alice"
            share = "Documents"
            domain = "WORKGROUP"
            "#,
        )
    }

    #[test]
    fn profiles_resolve_to_redacted_backend_configurations() {
        let keyring = FakeKeyring::default();
        keyring
            .store_password("nas-ftp", "ftp-secret")
            .expect("fake store");
        keyring
            .store_password("nas-ftps", "ftps-secret")
            .expect("fake store");
        keyring
            .store_password("nas-smb", "smb-secret")
            .expect("fake store");

        let ftp = resolve_profile(&ftp_profile(), &keyring).expect("FTP config");
        let rendered = format!("{ftp:?}");
        assert!(rendered.contains("ftp.example.test"), "{rendered}");
        assert!(rendered.contains("21"), "{rendered}");
        assert!(!rendered.contains("ftp-secret"), "{rendered}");
        assert!(!rendered.contains("alice"), "{rendered}");
        assert!(matches!(ftp, ProfileBackendConfig::Ftp(_)));

        let ftps = resolve_profile(&ftps_profile(), &keyring).expect("FTPS config");
        let rendered = format!("{ftps:?}");
        assert!(rendered.contains("2121"), "{rendered}");
        assert!(rendered.contains("ExplicitTls"), "{rendered}");
        assert!(
            rendered.contains("/etc/ssl/certs/custom-ca.pem"),
            "{rendered}"
        );
        assert!(!rendered.contains("ftps-secret"), "{rendered}");
        assert!(matches!(ftps, ProfileBackendConfig::Ftp(_)));

        let sftp = resolve_profile(&sftp_profile(), &keyring).expect("SFTP config");
        let rendered = format!("{sftp:?}");
        assert!(rendered.contains("sftp.example.test"), "{rendered}");
        assert!(rendered.contains("22"), "{rendered}");
        assert!(rendered.contains("id_ed25519"), "{rendered}");
        assert!(!rendered.contains("alice"), "{rendered}");
        assert!(matches!(sftp, ProfileBackendConfig::Sftp(_)));

        let smb = resolve_profile(&smb_profile(), &keyring).expect("SMB config");
        let rendered = format!("{smb:?}");
        assert!(rendered.contains("smb.example.test"), "{rendered}");
        assert!(rendered.contains("1445"), "{rendered}");
        assert!(rendered.contains("Documents"), "{rendered}");
        assert!(!rendered.contains("smb-secret"), "{rendered}");
        assert!(!rendered.contains("alice"), "{rendered}");
        assert!(!rendered.contains("WORKGROUP"), "{rendered}");
        assert!(matches!(smb, ProfileBackendConfig::Smb(_)));

        let calls = keyring.calls.lock().expect("fake calls");
        assert!(calls.iter().any(|call| call == "load nas-ftp"));
        assert!(calls.iter().any(|call| call == "load nas-ftps"));
        assert!(calls.iter().any(|call| call == "load nas-smb"));
        assert!(!calls.iter().any(|call| call == "load nas-sftp"));
    }

    #[test]
    fn missing_keyring_service_is_a_clear_config_error_without_network() {
        let keyring = FakeKeyring {
            unavailable: true,
            ..FakeKeyring::default()
        };
        let error = resolve_profile(&ftp_profile(), &keyring)
            .expect_err("unavailable keyring must fail before connecting");
        assert!(matches!(error, CoreError::Config { .. }));
        let rendered = error.to_string();
        assert!(rendered.contains("Secret Service"), "{rendered}");
        assert!(rendered.contains("nas-ftp"), "{rendered}");
        assert!(!rendered.contains("alice"), "{rendered}");
    }

    #[test]
    fn missing_password_is_a_clear_config_error() {
        let keyring = FakeKeyring::default();
        let error = resolve_profile(&smb_profile(), &keyring)
            .expect_err("missing password must fail before connecting");
        assert!(matches!(error, CoreError::Config { .. }));
        let rendered = error.to_string();
        assert!(rendered.contains("no password is stored"), "{rendered}");
        assert!(rendered.contains("nas-smb"), "{rendered}");
    }

    #[test]
    fn invalid_profiles_are_rejected_before_reading_the_keyring() {
        let keyring = FakeKeyring::default();
        let mut profile = smb_profile();
        profile.share = None;
        let error = resolve_profile(&profile, &keyring).expect_err("invalid SMB profile");
        assert!(matches!(error, CoreError::Config { .. }));
        assert!(error.to_string().contains("share"), "{error}");
        assert!(keyring.calls.lock().expect("fake calls").is_empty());
    }

    #[test]
    fn sftp_agent_profile_does_not_touch_the_keyring() {
        let profile = profile(
            r#"
            [[connections.profiles]]
            name = "agent-sftp"
            kind = "sftp"
            host = "sftp.example.test"
            username = "alice"
            auth = "agent"
            "#,
        );
        let keyring = FakeKeyring {
            unavailable: true,
            ..FakeKeyring::default()
        };
        let config = resolve_profile(&profile, &keyring).expect("agent SFTP config");
        let rendered = format!("{config:?}");
        assert!(rendered.contains("Agent"), "{rendered}");
        assert!(keyring.calls.lock().expect("fake calls").is_empty());
    }

    #[test]
    fn resolving_profiles_never_logs_secrets_or_usernames() {
        let log = SharedLog(Arc::new(Mutex::new(Vec::new())));
        let subscriber = tracing_subscriber::fmt()
            .with_writer(log.clone())
            .with_ansi(false)
            .finish();
        let keyring = FakeKeyring::default();
        keyring
            .store_password("nas-ftp", "ftp-secret")
            .expect("fake store");

        tracing::subscriber::with_default(subscriber, || {
            let config = resolve_profile(&ftp_profile(), &keyring).expect("FTP config");
            let rendered = format!("{config:?}");
            assert!(!rendered.contains("ftp-secret"), "{rendered}");
            assert!(!rendered.contains("alice"), "{rendered}");
        });

        let rendered =
            String::from_utf8(log.0.lock().expect("log buffer").clone()).expect("logs are UTF-8");
        assert!(!rendered.contains("ftp-secret"), "{rendered}");
        assert!(!rendered.contains("alice"), "{rendered}");
    }
}
