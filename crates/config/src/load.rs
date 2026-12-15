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
use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::error::ConfigError;
use crate::model::Config;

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
