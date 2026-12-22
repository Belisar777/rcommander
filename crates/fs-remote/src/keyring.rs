//! System keyring storage for remote connection passwords (feature 123).
//!
//! Passwords are stored only in the Secret Service keyring through the
//! `keyring` crate (pure-Rust D-Bus client). There is deliberately no
//! plaintext fallback: when the service is missing, locked or inaccessible
//! every operation returns a typed [`KeyringError`] with a clear explanation.
//! Passwords never appear in error messages, `Debug` output or logs.

use std::fmt;

use thiserror::Error;

/// Service name under which rcommander stores its connection secrets.
pub const KEYRING_SERVICE: &str = "rcommander";

/// Failure while reading, storing or deleting a connection password.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum KeyringError {
    /// The profile name is not a valid keyring account name.
    #[error("invalid connection profile name: {reason}")]
    InvalidProfile {
        /// Explanation that never contains the rejected value.
        reason: String,
    },

    /// The password value cannot be stored because it contains a control
    /// character that would corrupt a protocol or a keyring entry.
    #[error("invalid password for profile '{profile}': {reason}")]
    InvalidPassword {
        /// Profile the password belongs to.
        profile: String,
        /// Explanation that never contains the rejected password.
        reason: String,
    },

    /// No password is stored for this profile.
    #[error("no password is stored in the system keyring for profile '{profile}'")]
    NotFound {
        /// Profile that was looked up.
        profile: String,
    },

    /// The Secret Service keyring is missing, locked or unreachable.
    #[error("system keyring (Secret Service) is not available for profile '{profile}': {reason}")]
    Unavailable {
        /// Profile whose password was requested.
        profile: String,
        /// Safe explanation of the failure.
        reason: String,
    },

    /// The keyring rejected the operation or returned an unusable value.
    #[error("system keyring failed for profile '{profile}': {reason}")]
    Storage {
        /// Profile whose secret operation failed.
        profile: String,
        /// Safe explanation of the failure.
        reason: String,
    },
}

/// Password store abstraction used by connection profiles.
///
/// Production code uses [`SystemKeyring`]; tests inject an in-memory fake so
/// they never touch the user's real keyring.
pub trait SecretStore: Send + Sync {
    /// Stores `password` for `profile`, replacing an existing value.
    fn store_password(&self, profile: &str, password: &str) -> Result<(), KeyringError>;

    /// Loads the password stored for `profile`.
    fn load_password(&self, profile: &str) -> Result<String, KeyringError>;

    /// Deletes the password stored for `profile`.
    fn delete_password(&self, profile: &str) -> Result<(), KeyringError>;
}

/// Secret Service keyring implementation used in production.
///
/// The `keyring` crate uses the freedesktop Secret Service over D-Bus. Its
/// entry name is the connection profile name; the service name is always
/// [`KEYRING_SERVICE`]. No secret is passed to tracing or included in errors.
#[derive(Clone, Copy, Default)]
pub struct SystemKeyring;

impl SystemKeyring {
    /// Creates a handle to the system Secret Service keyring.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl fmt::Debug for SystemKeyring {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SystemKeyring")
    }
}

impl SecretStore for SystemKeyring {
    fn store_password(&self, profile: &str, password: &str) -> Result<(), KeyringError> {
        validate_profile(profile)?;
        validate_password(profile, password)?;
        let entry = keyring::Entry::new(KEYRING_SERVICE, profile)
            .map_err(|error| map_keyring_error(profile, error))?;
        entry
            .set_password(password)
            .map_err(|error| map_keyring_error(profile, error))
    }

    fn load_password(&self, profile: &str) -> Result<String, KeyringError> {
        validate_profile(profile)?;
        let entry = keyring::Entry::new(KEYRING_SERVICE, profile)
            .map_err(|error| map_keyring_error(profile, error))?;
        let password = entry
            .get_password()
            .map_err(|error| map_keyring_error(profile, error))?;
        validate_password(profile, &password)?;
        Ok(password)
    }

    fn delete_password(&self, profile: &str) -> Result<(), KeyringError> {
        validate_profile(profile)?;
        let entry = keyring::Entry::new(KEYRING_SERVICE, profile)
            .map_err(|error| map_keyring_error(profile, error))?;
        entry
            .delete_credential()
            .map_err(|error| map_keyring_error(profile, error))
    }
}

fn validate_profile(profile: &str) -> Result<(), KeyringError> {
    if profile.trim().is_empty() {
        return Err(KeyringError::InvalidProfile {
            reason: "must not be empty".to_owned(),
        });
    }
    if profile.chars().any(char::is_control) {
        return Err(KeyringError::InvalidProfile {
            reason: "must not contain control characters".to_owned(),
        });
    }
    Ok(())
}

fn validate_password(profile: &str, password: &str) -> Result<(), KeyringError> {
    if password
        .bytes()
        .any(|byte| byte == b'\r' || byte == b'\n' || byte == 0)
    {
        return Err(KeyringError::InvalidPassword {
            profile: profile.to_owned(),
            reason: "contains a CR, LF or NUL character".to_owned(),
        });
    }
    Ok(())
}

/// Converts a `keyring` crate error into a safe typed error.
///
/// Underlying platform errors are summarized rather than forwarded verbatim,
/// so a D-Bus or platform message can never echo a secret or a stack detail.
fn map_keyring_error(profile: &str, error: keyring::Error) -> KeyringError {
    match error {
        keyring::Error::NoEntry => KeyringError::NotFound {
            profile: profile.to_owned(),
        },
        keyring::Error::NoStorageAccess(_) => KeyringError::Unavailable {
            profile: profile.to_owned(),
            reason: "the Secret Service collection is locked or cannot be accessed; \
                     unlock or start the keyring and try again"
                .to_owned(),
        },
        keyring::Error::PlatformFailure(_) => KeyringError::Unavailable {
            profile: profile.to_owned(),
            reason: "the Secret Service backend failed; make sure a session keyring is running"
                .to_owned(),
        },
        keyring::Error::BadEncoding(_) => KeyringError::Storage {
            profile: profile.to_owned(),
            reason: "the stored secret is not valid UTF-8".to_owned(),
        },
        keyring::Error::TooLong(_, _) => KeyringError::Storage {
            profile: profile.to_owned(),
            reason: "the keyring entry attributes exceed the platform length limit".to_owned(),
        },
        keyring::Error::Invalid(_, _) => KeyringError::Storage {
            profile: profile.to_owned(),
            reason: "the keyring rejected an entry attribute".to_owned(),
        },
        keyring::Error::Ambiguous(_) => KeyringError::Storage {
            profile: profile.to_owned(),
            reason: "multiple keyring entries match this profile".to_owned(),
        },
        _ => KeyringError::Storage {
            profile: profile.to_owned(),
            reason: "the keyring returned an unexpected error".to_owned(),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    #[test]
    fn invalid_profile_names_are_refused_without_echoing_them() {
        for profile in ["", "   ", "bad\nprofile", "bad\0profile"] {
            let error = validate_profile(profile).expect_err("invalid profile");
            assert!(matches!(error, KeyringError::InvalidProfile { .. }));
            let rendered = error.to_string();
            assert!(!rendered.contains('\n'), "{rendered:?}");
            assert!(!rendered.contains('\0'), "{rendered:?}");
            assert!(!rendered.contains("bad"), "{rendered}");
        }
    }

    #[test]
    fn invalid_passwords_are_refused_without_echoing_them() {
        for password in ["bad\npassword", "bad\rpassword", "bad\0password"] {
            let error = validate_password("nas", password).expect_err("invalid password");
            assert!(matches!(error, KeyringError::InvalidPassword { .. }));
            let rendered = error.to_string();
            assert!(!rendered.contains("bad"), "{rendered}");
            assert!(!rendered.contains('\n'), "{rendered:?}");
            assert!(!rendered.contains('\0'), "{rendered:?}");
            assert!(rendered.contains("nas"), "{rendered}");
        }
        validate_password("nas", "").expect("an empty password is representable");
        validate_password("nas", "s3cret").expect("a regular password is valid");
    }

    #[test]
    fn missing_entries_and_missing_service_map_to_clear_errors() {
        let not_found = map_keyring_error("nas", keyring::Error::NoEntry);
        assert!(matches!(not_found, KeyringError::NotFound { .. }));
        assert_eq!(
            not_found.to_string(),
            "no password is stored in the system keyring for profile 'nas'"
        );

        for error in [
            keyring::Error::NoStorageAccess(Box::new(io::Error::other("secret detail"))),
            keyring::Error::PlatformFailure(Box::new(io::Error::other("secret detail"))),
        ] {
            let mapped = map_keyring_error("nas", error);
            assert!(matches!(mapped, KeyringError::Unavailable { .. }));
            let rendered = mapped.to_string();
            assert!(rendered.contains("Secret Service"), "{rendered}");
            assert!(rendered.contains("nas"), "{rendered}");
            assert!(!rendered.contains("secret detail"), "{rendered}");
        }
    }

    #[test]
    fn storage_errors_never_forward_platform_details() {
        let cases = [
            keyring::Error::BadEncoding(b"s3cret-bytes".to_vec()),
            keyring::Error::TooLong("username".to_owned(), 10),
            keyring::Error::Invalid("username".to_owned(), "s3cret-value".to_owned()),
            keyring::Error::Ambiguous(Vec::new()),
        ];
        for error in cases {
            let mapped = map_keyring_error("nas", error);
            assert!(matches!(mapped, KeyringError::Storage { .. }));
            let rendered = mapped.to_string();
            assert!(!rendered.contains("s3cret"), "{rendered}");
            assert!(rendered.contains("nas"), "{rendered}");
        }
    }

    #[test]
    fn system_keyring_debug_has_no_state_to_leak() {
        assert_eq!(format!("{:?}", SystemKeyring::new()), "SystemKeyring");
    }
}
