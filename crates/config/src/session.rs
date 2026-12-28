//! Private, atomic persistence for the two panel paths (features 195, 196).

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use thiserror::Error;

static SESSION_SAVE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Directories shown by the two panels in the last working session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionPaths {
    /// Path displayed by the left panel.
    pub left: PathBuf,
    /// Path displayed by the right panel.
    pub right: PathBuf,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredSession {
    left_hex: String,
    right_hex: String,
}

/// Errors reading or writing a persisted session.
#[derive(Debug, Error)]
pub enum SessionError {
    /// The session file could not be read.
    #[error("cannot read session {path}: {source}")]
    Read {
        /// Session file path.
        path: PathBuf,
        /// Underlying filesystem error.
        #[source]
        source: io::Error,
    },
    /// The session file is malformed or contains unsupported paths.
    #[error("invalid session {path}: {message}")]
    Invalid {
        /// Session file path.
        path: PathBuf,
        /// Explanation suitable for diagnostics.
        message: String,
    },
    /// The parent directory could not be created.
    #[error("cannot create session directory {path}: {source}")]
    CreateDirectory {
        /// Parent directory path.
        path: PathBuf,
        /// Underlying filesystem error.
        #[source]
        source: io::Error,
    },
    /// The temporary session file could not be written.
    #[error("cannot write session {path}: {source}")]
    Write {
        /// Target session path.
        path: PathBuf,
        /// Underlying filesystem error.
        #[source]
        source: io::Error,
    },
    /// The complete temporary file could not be installed.
    #[error("cannot install session {path}: {source}")]
    Install {
        /// Target session path.
        path: PathBuf,
        /// Underlying filesystem error.
        #[source]
        source: io::Error,
    },
}

/// Store bound to one explicit path, which keeps tests independent of process environment.
#[derive(Debug, Clone)]
pub struct SessionStore {
    path: PathBuf,
}

impl SessionStore {
    /// Creates a store for an explicit session file path.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Loads the last session, returning `None` when no session was saved.
    pub fn load(&self) -> Result<Option<SessionPaths>, SessionError> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(source) => {
                return Err(SessionError::Read {
                    path: self.path.clone(),
                    source,
                });
            }
        };
        let stored: StoredSession =
            toml::from_str(&text).map_err(|error| SessionError::Invalid {
                path: self.path.clone(),
                message: error.to_string(),
            })?;
        let left = decode_path(&stored.left_hex).ok_or_else(|| SessionError::Invalid {
            path: self.path.clone(),
            message: "left path is not valid hex-encoded absolute path".into(),
        })?;
        let right = decode_path(&stored.right_hex).ok_or_else(|| SessionError::Invalid {
            path: self.path.clone(),
            message: "right path is not valid hex-encoded absolute path".into(),
        })?;
        Ok(Some(SessionPaths { left, right }))
    }

    /// Atomically saves two absolute panel paths with private file permissions.
    pub fn save(&self, paths: &SessionPaths) -> Result<(), SessionError> {
        if !paths.left.is_absolute() || !paths.right.is_absolute() {
            return Err(SessionError::Invalid {
                path: self.path.clone(),
                message: "session paths must be absolute".into(),
            });
        }
        let stored = StoredSession {
            left_hex: encode_path(&paths.left),
            right_hex: encode_path(&paths.right),
        };
        let text = toml::to_string(&stored).map_err(|error| SessionError::Invalid {
            path: self.path.clone(),
            message: error.to_string(),
        })?;
        let parent = self
            .path
            .parent()
            .filter(|path| !path.as_os_str().is_empty());
        if let Some(parent) = parent {
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                fs::DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(parent)
                    .or_else(|error| {
                        if error.kind() == io::ErrorKind::AlreadyExists {
                            Ok(())
                        } else {
                            Err(error)
                        }
                    })
                    .map_err(|source| SessionError::CreateDirectory {
                        path: parent.to_path_buf(),
                        source,
                    })?;
            }
            #[cfg(not(unix))]
            fs::create_dir_all(parent).map_err(|source| SessionError::CreateDirectory {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let mut temp = self.path.clone();
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        let counter = SESSION_SAVE_COUNTER.fetch_add(1, Ordering::Relaxed);
        temp.set_file_name(format!(".{name}.tmp.{}.{}", std::process::id(), counter));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temp).map_err(|source| SessionError::Write {
            path: self.path.clone(),
            source,
        })?;
        let result = file
            .write_all(text.as_bytes())
            .and_then(|()| file.sync_all());
        drop(file);
        if let Err(source) = result {
            let _ = fs::remove_file(&temp);
            return Err(SessionError::Write {
                path: self.path.clone(),
                source,
            });
        }
        fs::rename(&temp, &self.path).map_err(|source| {
            let _ = fs::remove_file(&temp);
            SessionError::Install {
                path: self.path.clone(),
                source,
            }
        })
    }
}

/// Resolves `session.toml` beside the default configuration file.
pub fn default_session_path() -> Option<PathBuf> {
    session_file_path(
        std::env::var_os("XDG_CONFIG_HOME").as_deref(),
        std::env::var_os("HOME").as_deref(),
    )
}

/// Resolves `session.toml` from explicit XDG inputs without reading process state.
pub fn session_file_path(xdg_config_home: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf> {
    super::config_file_path(xdg_config_home, home)
        .and_then(|path| path.parent().map(|parent| parent.join("session.toml")))
}

fn encode_path(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut result = String::with_capacity(path.as_os_str().as_bytes().len() * 2);
    for byte in path.as_os_str().as_bytes() {
        use std::fmt::Write as _;
        let _ = write!(result, "{byte:02x}");
    }
    result
}

fn decode_path(hex: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    if hex.len() % 2 != 0 {
        return None;
    }
    let bytes = hex
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let digit = |byte: u8| match byte {
                b'0'..=b'9' => Some(byte - b'0'),
                b'a'..=b'f' => Some(byte - b'a' + 10),
                b'A'..=b'F' => Some(byte - b'A' + 10),
                _ => None,
            };
            Some(digit(pair[0])? * 16 + digit(pair[1])?)
        })
        .collect::<Option<Vec<_>>>()?;
    let path = PathBuf::from(std::ffi::OsString::from_vec(bytes));
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_loads_exact_paths_including_non_utf8() {
        use std::os::unix::ffi::OsStrExt;
        let temp = tempfile::tempdir().expect("tempdir");
        let store = SessionStore::new(temp.path().join("nested/session.toml"));
        let paths = SessionPaths {
            left: PathBuf::from(std::ffi::OsStr::from_bytes(b"/tmp/left-\xff")),
            right: PathBuf::from("/tmp/right"),
        };
        store.save(&paths).expect("save");
        assert_eq!(store.load().expect("load"), Some(paths));
        let replacement = SessionPaths {
            left: PathBuf::from("/tmp/next-left"),
            right: PathBuf::from("/tmp/next-right"),
        };
        store.save(&replacement).expect("replace session");
        assert_eq!(store.load().expect("reload"), Some(replacement));
        #[cfg(unix)]
        use std::os::unix::fs::PermissionsExt;
        #[cfg(unix)]
        assert_eq!(
            fs::metadata(store.path)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }

    #[test]
    fn missing_and_corrupt_session_are_distinguished() {
        let temp = tempfile::tempdir().expect("tempdir");
        let path = temp.path().join("session.toml");
        let store = SessionStore::new(&path);
        assert_eq!(store.load().expect("missing means none"), None);
        fs::write(&path, "left_hex = 'xyz'\nright_hex = '00'\n").expect("corrupt file");
        assert!(matches!(store.load(), Err(SessionError::Invalid { .. })));
    }

    #[test]
    fn resolves_session_beside_config_without_mutating_process_environment() {
        assert_eq!(
            session_file_path(
                Some(OsStr::new("/tmp/session-xdg")),
                Some(OsStr::new("/ignored"))
            ),
            Some(PathBuf::from("/tmp/session-xdg/rcommander/session.toml"))
        );
        assert_eq!(
            session_file_path(None, Some(OsStr::new("/tmp/session-home"))),
            Some(PathBuf::from(
                "/tmp/session-home/.config/rcommander/session.toml"
            ))
        );
    }

    #[test]
    fn stores_and_restores_long_panel_paths_without_normalizing_them() {
        let temp = tempfile::tempdir().expect("tempdir");
        let mut left = PathBuf::from("/tmp");
        for index in 0..22 {
            left.push(format!("d{index}-{}", "x".repeat(125)));
        }
        let right = left.join("right");
        assert!(right.as_os_str().len() > 2_700);

        let store = SessionStore::new(temp.path().join("session.toml"));
        let expected = SessionPaths { left, right };
        store.save(&expected).expect("save long session paths");
        assert_eq!(
            store.load().expect("load long session paths"),
            Some(expected)
        );
    }
}
