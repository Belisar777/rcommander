//! Errors produced while loading and validating configuration.

use thiserror::Error;

/// Failure while reading, parsing or validating configuration.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// The TOML document does not match the schema.
    #[error("invalid TOML configuration: {message}")]
    Parse {
        /// Parser message including the offending key and location.
        message: String,
    },

    /// The value is valid TOML but not acceptable for this setting.
    #[error("invalid value for {field}: {message}")]
    Invalid {
        /// Dotted path of the offending setting.
        field: String,
        /// Explanation of the accepted values.
        message: String,
    },

    /// The configuration could not be written back to TOML.
    #[error("failed to serialize configuration: {message}")]
    Serialize {
        /// Serializer message.
        message: String,
    },
}

impl ConfigError {
    /// Builds an [`ConfigError::Invalid`] error for a dotted field path.
    pub fn invalid(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Invalid {
            field: field.into(),
            message: message.into(),
        }
    }
}
