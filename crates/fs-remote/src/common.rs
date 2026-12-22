//! Shared validation helpers for remote backends.
//!
//! Remote protocols exchange paths as strings. These helpers refuse paths
//! that cannot be represented safely instead of silently converting them
//! lossily or allowing command injection through control characters.

use std::ffi::OsStr;
use std::path::{Component, Path};

use rcommander_core::CoreError;
use rcommander_core::Result;
use rcommander_core::backend::validate_entry_name;

/// Validates one remote directory entry name and returns it as UTF-8 text.
pub(crate) fn validate_remote_name(name: &OsStr) -> Result<String> {
    validate_entry_name(name)?;
    let text = name.to_str().ok_or_else(|| CoreError::Refused {
        reason: "remote names must be valid UTF-8".to_owned(),
    })?;
    if contains_control(text) {
        return Err(CoreError::Refused {
            reason: "the remote name contains a control character".to_owned(),
        });
    }
    Ok(text.to_owned())
}

/// Normalizes an absolute remote POSIX path for use in protocol commands.
///
/// Relative paths, `..` components, non-UTF-8 paths and control characters
/// are refused before any request is sent. The returned string always starts
/// with `/` and has no trailing slash except for the root itself.
pub(crate) fn remote_path(path: &Path) -> Result<String> {
    let text = path.to_str().ok_or_else(|| CoreError::Refused {
        reason: "remote paths must be valid UTF-8".to_owned(),
    })?;
    if text.is_empty() {
        return Err(CoreError::Refused {
            reason: "the remote path is empty".to_owned(),
        });
    }
    if contains_control(text) {
        return Err(CoreError::Refused {
            reason: "the remote path contains a control character".to_owned(),
        });
    }
    if !path.is_absolute() {
        return Err(CoreError::Refused {
            reason: "remote paths must be absolute".to_owned(),
        });
    }
    if text
        .split('/')
        .any(|segment| segment == "." || segment == "..")
    {
        return Err(CoreError::Refused {
            reason: "remote paths must not contain '.' or '..' components".to_owned(),
        });
    }

    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::RootDir => {}
            Component::Normal(part) => {
                let part = part.to_str().ok_or_else(|| CoreError::Refused {
                    reason: "remote paths must be valid UTF-8".to_owned(),
                })?;
                if contains_control(part) {
                    return Err(CoreError::Refused {
                        reason: "the remote path contains a control character".to_owned(),
                    });
                }
                parts.push(part);
            }
            Component::CurDir | Component::ParentDir | Component::Prefix(_) => {
                return Err(CoreError::Refused {
                    reason: "remote paths must not contain '.' or '..' components".to_owned(),
                });
            }
        }
    }

    if parts.is_empty() {
        Ok("/".to_owned())
    } else {
        Ok(format!("/{}", parts.join("/")))
    }
}

/// Joins an already normalized remote directory with a validated entry name.
pub(crate) fn join_remote(directory: &str, name: &str) -> String {
    if directory == "/" {
        format!("/{name}")
    } else {
        format!("{directory}/{name}")
    }
}

/// Returns true when `text` contains bytes that could break line protocols.
pub(crate) fn contains_control(text: &str) -> bool {
    text.bytes().any(|byte| byte < 0x20 || byte == 0x7f)
}

/// Validates a remote server host name before any connection is attempted.
///
/// `protocol` names the backend in the error message so the user knows which
/// configuration entry is wrong. The check refuses empty hosts and hosts that
/// contain whitespace or control characters, which could otherwise be injected
/// into a protocol command or a log line.
pub(crate) fn validate_host(protocol: &str, host: &str) -> Result<()> {
    if host.is_empty() {
        return Err(CoreError::Config {
            message: format!("{protocol} host must not be empty"),
        });
    }
    if host
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(CoreError::Config {
            message: format!("{protocol} host contains whitespace or control characters"),
        });
    }
    Ok(())
}

/// Validates one authentication value (user name, key comment, ...).
///
/// The value itself is never included in the returned error, only its field
/// name, so a malformed secret cannot leak into a log or a message.
pub(crate) fn validate_credential_value(protocol: &str, field: &str, value: &str) -> Result<()> {
    if value
        .bytes()
        .any(|byte| byte == b'\r' || byte == b'\n' || byte == 0)
    {
        return Err(CoreError::Config {
            message: format!("{protocol} {field} contains a control character"),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absolute_paths_are_normalized() {
        assert_eq!(remote_path(Path::new("/")).expect("root"), "/");
        assert_eq!(remote_path(Path::new("/pub")).expect("path"), "/pub");
        assert_eq!(
            remote_path(Path::new("/pub//dir/")).expect("path"),
            "/pub/dir"
        );
    }

    #[test]
    fn relative_parent_and_control_paths_are_refused() {
        for path in ["", "relative", "/../etc", "/a/../b", "/a\rb", "/a\nb"] {
            let error = remote_path(Path::new(path)).expect_err("path must be refused");
            assert!(
                matches!(error, CoreError::Refused { .. }),
                "{path:?}: unexpected error {error:?}"
            );
        }
    }

    #[test]
    fn names_reject_control_characters_and_non_utf8() {
        assert_eq!(
            validate_remote_name(OsStr::new("file.txt")).expect("valid name"),
            "file.txt"
        );
        for name in ["", ".", "..", "a/b", "bad\0name", "bad\rname", "bad\nname"] {
            assert!(
                validate_remote_name(OsStr::new(name)).is_err(),
                "name {name:?} must be refused"
            );
        }
        use std::os::unix::ffi::OsStringExt;
        let non_utf8 = std::ffi::OsString::from_vec(b"bad\xff".to_vec());
        assert!(validate_remote_name(&non_utf8).is_err());
    }

    #[test]
    fn join_handles_root_and_subdirectory() {
        assert_eq!(join_remote("/", "a.txt"), "/a.txt");
        assert_eq!(join_remote("/pub", "a.txt"), "/pub/a.txt");
    }
}
