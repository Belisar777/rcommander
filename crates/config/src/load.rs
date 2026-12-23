//! Loading configuration from `config.toml` and reloading it at runtime.
//!
//! Path resolution follows the XDG base directory specification:
//! `${XDG_CONFIG_HOME:-$HOME/.config}/rcommander/config.toml`. A missing file
//! is not an error — the built-in defaults apply. Unreadable or invalid files
//! produce a [`ConfigLoadError`] that names the path.
//!
//! [`ConfigStore`] keeps the last successfully loaded configuration. A failed
//! reload never changes the effective configuration, so a typo in the file
//! cannot silently loosen settings while the application runs.

use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use thiserror::Error;

use crate::error::ConfigError;
use crate::model::Config;

static SAVE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Directory below the config home used by this project.
const APP_DIRECTORY: &str = "rcommander";

/// Configuration file name used by this project.
const CONFIG_FILE_NAME: &str = "config.toml";

/// Resolves the configuration path from explicit XDG inputs.
///
/// A relative `xdg_config_home` is ignored, as required by the XDG base
/// directory specification. Both inputs are [`OsStr`] so non-UTF-8 paths are
/// preserved instead of being rejected.
pub fn config_file_path(xdg_config_home: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf> {
    if let Some(xdg_config_home) = xdg_config_home {
        let xdg = Path::new(xdg_config_home);
        if xdg.is_absolute() {
            return Some(xdg.join(APP_DIRECTORY).join(CONFIG_FILE_NAME));
        }
    }

    let home = home?;
    Some(
        Path::new(home)
            .join(".config")
            .join(APP_DIRECTORY)
            .join(CONFIG_FILE_NAME),
    )
}

/// Resolves the configuration path from the current process environment.
///
/// Returns `None` when neither `XDG_CONFIG_HOME` nor `HOME` is usable.
pub fn default_config_path() -> Option<PathBuf> {
    config_file_path(
        std::env::var_os("XDG_CONFIG_HOME").as_deref(),
        std::env::var_os("HOME").as_deref(),
    )
}

/// Where the effective configuration came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigSource {
    /// The file does not exist yet, built-in defaults apply.
    Defaults,
    /// Values were loaded from the configuration file.
    File,
}

/// Result of an explicit [`ConfigStore::reload`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReloadOutcome {
    /// The file content changed and the new configuration is active.
    Changed,
    /// The file content is identical to the active configuration.
    Unchanged,
    /// The file disappeared; the last successfully loaded configuration stays
    /// active so a temporary file replacement cannot loosen settings.
    FileMissing,
}

/// Failure while locating or loading configuration.
#[derive(Debug, Error)]
pub enum ConfigLoadError {
    /// Neither `XDG_CONFIG_HOME` nor `HOME` is available.
    #[error("cannot determine the configuration path: neither XDG_CONFIG_HOME nor HOME is set")]
    PathUnavailable,

    /// The file exists but could not be read.
    #[error("cannot read configuration {}: {source}", path.display())]
    Read {
        /// Path that could not be read.
        path: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: io::Error,
    },

    /// The file was read but is not valid configuration.
    #[error("invalid configuration in {}: {source}", path.display())]
    Invalid {
        /// Path containing the invalid configuration.
        path: PathBuf,
        /// Parse or validation error describing the offending setting.
        #[source]
        source: ConfigError,
    },
}

/// Failure while saving configuration.
#[derive(Debug, Error)]
pub enum ConfigSaveError {
    /// The configuration is invalid or could not be serialized.
    #[error(transparent)]
    Config(#[from] ConfigError),

    /// The configuration directory could not be created.
    #[error("cannot create configuration directory {}: {source}", path.display())]
    CreateDirectory {
        /// Directory that could not be created.
        path: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: io::Error,
    },

    /// The temporary configuration file could not be written.
    #[error("cannot write configuration {}: {source}", path.display())]
    Write {
        /// Target path named in the error.
        path: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: io::Error,
    },

    /// The temporary file could not be moved into place.
    #[error("cannot install configuration {}: {source}", path.display())]
    Install {
        /// Target path that could not be replaced.
        path: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: io::Error,
    },
}

impl ConfigLoadError {
    /// Returns the path involved in this error, if known.
    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::PathUnavailable => None,
            Self::Read { path, .. } | Self::Invalid { path, .. } => Some(path),
        }
    }
}

/// Loads configuration and keeps the last good value for reloads.
#[derive(Debug)]
pub struct ConfigStore {
    path: PathBuf,
    config: Config,
    source: ConfigSource,
}

impl ConfigStore {
    /// Loads configuration from `path`.
    ///
    /// A missing file yields the defaults instead of an error.
    pub fn load(path: impl Into<PathBuf>) -> Result<Self, ConfigLoadError> {
        let path = path.into();
        let (config, source) = read_config(&path)?;
        Ok(Self {
            path,
            config,
            source,
        })
    }

    /// Loads configuration from the path resolved from the environment.
    pub fn load_default() -> Result<Self, ConfigLoadError> {
        let path = default_config_path().ok_or(ConfigLoadError::PathUnavailable)?;
        Self::load(path)
    }

    /// Path this store reads from.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Currently active configuration.
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Where the active configuration came from.
    pub fn source(&self) -> ConfigSource {
        self.source
    }

    /// Re-reads the file and applies changes.
    ///
    /// On any error the previously loaded configuration stays active; the
    /// caller may report the error and keep running.
    pub fn reload(&mut self) -> Result<ReloadOutcome, ConfigLoadError> {
        let (config, source) = read_config(&self.path)?;

        if source == ConfigSource::Defaults {
            return Ok(ReloadOutcome::FileMissing);
        }

        self.source = source;

        if config == self.config {
            Ok(ReloadOutcome::Unchanged)
        } else {
            self.config = config;
            Ok(ReloadOutcome::Changed)
        }
    }

    /// Validates and atomically saves the active configuration.
    ///
    /// The document is written to a temporary sibling with mode `0600` and
    /// moved into place only after a complete write. The schema contains no
    /// password or token fields, and sensitive keys in connection profiles
    /// are rejected before writing, so secrets never reach the TOML file.
    pub fn save(&self) -> Result<(), ConfigSaveError> {
        write_config_file(&self.path, &self.config)
    }

    /// Validates, atomically saves and activates `config`.
    ///
    /// On any validation or I/O error the previously active configuration and
    /// the file on disk stay unchanged.
    pub fn save_config(&mut self, config: Config) -> Result<(), ConfigSaveError> {
        write_config_file(&self.path, &config)?;
        self.config = config;
        self.source = ConfigSource::File;
        Ok(())
    }
}

/// Atomically writes a validated configuration file.
fn write_config_file(path: &Path, config: &Config) -> Result<(), ConfigSaveError> {
    config.validate()?;
    let text = config.to_toml_string()?;

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            create_config_directory(parent)?;
        }
    }

    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    let file_name = path
        .file_name()
        .ok_or_else(|| ConfigSaveError::Write {
            path: path.to_path_buf(),
            source: io::Error::new(io::ErrorKind::InvalidInput, "the path has no file name"),
        })?
        .to_string_lossy();
    let pid = std::process::id();
    let (temp_path, mut file) = loop {
        let counter = SAVE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = match parent {
            Some(parent) => parent.join(format!(".{file_name}.tmp.{pid}.{counter}")),
            None => PathBuf::from(format!(".{file_name}.tmp.{pid}.{counter}")),
        };
        match open_private_file(&candidate) {
            Ok(file) => break (candidate, file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(source) => {
                return Err(ConfigSaveError::Write {
                    path: path.to_path_buf(),
                    source,
                });
            }
        }
    };

    let write_result = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    if let Err(source) = write_result {
        let _ = fs::remove_file(&temp_path);
        return Err(ConfigSaveError::Write {
            path: path.to_path_buf(),
            source,
        });
    }

    if let Err(source) = fs::rename(&temp_path, path) {
        let _ = fs::remove_file(&temp_path);
        return Err(ConfigSaveError::Install {
            path: path.to_path_buf(),
            source,
        });
    }
    Ok(())
}

fn create_config_directory(path: &Path) -> Result<(), ConfigSaveError> {
    #[cfg(unix)]
    let result = {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)
    };
    #[cfg(not(unix))]
    let result = fs::create_dir_all(path);
    result.map_err(|source| ConfigSaveError::CreateDirectory {
        path: path.to_path_buf(),
        source,
    })
}

fn open_private_file(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

/// Reads and validates one configuration file.
fn read_config(path: &Path) -> Result<(Config, ConfigSource), ConfigLoadError> {
    match fs::read_to_string(path) {
        Ok(text) => {
            let config =
                Config::from_toml_str(&text).map_err(|source| ConfigLoadError::Invalid {
                    path: path.to_path_buf(),
                    source,
                })?;
            Ok((config, ConfigSource::File))
        }
        Err(source) if source.kind() == io::ErrorKind::NotFound => {
            Ok((Config::default(), ConfigSource::Defaults))
        }
        Err(source) => Err(ConfigLoadError::Read {
            path: path.to_path_buf(),
            source,
        }),
    }
}

impl fmt::Display for ReloadOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Changed => "configuration reloaded",
            Self::Unchanged => "configuration unchanged",
            Self::FileMissing => "configuration file is missing; keeping active configuration",
        };
        formatter.write_str(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path_for(xdg: Option<&str>, home: Option<&str>) -> Option<PathBuf> {
        config_file_path(xdg.map(OsStr::new), home.map(OsStr::new))
    }

    #[test]
    fn absolute_xdg_config_home_wins() {
        assert_eq!(
            path_for(Some("/tmp/xdg"), Some("/home/user")),
            Some(PathBuf::from("/tmp/xdg/rcommander/config.toml"))
        );
    }

    #[test]
    fn relative_xdg_config_home_is_ignored() {
        assert_eq!(
            path_for(Some("relative/dir"), Some("/home/user")),
            Some(PathBuf::from("/home/user/.config/rcommander/config.toml"))
        );
    }

    #[test]
    fn empty_xdg_config_home_is_ignored() {
        assert_eq!(
            path_for(Some(""), Some("/home/user")),
            Some(PathBuf::from("/home/user/.config/rcommander/config.toml"))
        );
    }

    #[test]
    fn home_is_used_without_xdg_config_home() {
        assert_eq!(
            path_for(None, Some("/home/user")),
            Some(PathBuf::from("/home/user/.config/rcommander/config.toml"))
        );
    }

    #[test]
    fn missing_environment_yields_no_path() {
        assert_eq!(path_for(None, None), None);
    }

    #[test]
    fn non_utf8_xdg_path_is_preserved() {
        use std::os::unix::ffi::OsStrExt;

        let raw = OsStr::from_bytes(b"/tmp/\xff");
        let resolved = config_file_path(Some(raw), None)
            .expect("absolute XDG path must be accepted even when not UTF-8");

        assert_eq!(
            resolved,
            PathBuf::from(OsStr::from_bytes(b"/tmp/\xff/rcommander/config.toml"))
        );
    }

    #[test]
    fn relative_xdg_without_home_yields_no_path() {
        assert_eq!(path_for(Some("relative"), None), None);
    }
}
