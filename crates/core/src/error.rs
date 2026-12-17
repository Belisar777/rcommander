//! Typed errors shared by the core layer and its callers.
//!
//! Every error carries the context a UI needs to explain a failure to the
//! user: which path or operation failed and why. Errors are never silently
//! discarded; callers either handle them or return them upwards.

use std::io;
use std::path::PathBuf;

use thiserror::Error;

/// Error type returned by core operations.
#[derive(Debug, Error)]
pub enum CoreError {
    /// A filesystem operation failed for a specific path.
    #[error("I/O error at {path}: {source}")]
    Io {
        /// Path the failed operation was working on.
        path: PathBuf,
        /// Underlying operating system error.
        #[source]
        source: io::Error,
    },

    /// A symbolic link would point to a path that does not exist.
    #[error("symbolic link target does not exist: {target}")]
    DanglingSymlink {
        /// The exact target the broken link would store.
        target: PathBuf,
    },

    /// The selected backend does not support the requested operation.
    #[error("operation not supported: {operation}")]
    Unsupported {
        /// Human readable name of the unsupported operation.
        operation: String,
    },

    /// A configuration value is missing, malformed or contradictory.
    #[error("invalid configuration: {message}")]
    Config {
        /// Description of the invalid configuration.
        message: String,
    },

    /// The operation was refused by a safety rule before touching any data.
    #[error("operation refused: {reason}")]
    Refused {
        /// Explanation shown to the user.
        reason: String,
    },
}

impl CoreError {
    /// A symbolic link would point to a path that does not exist.
    pub fn dangling_symlink(target: impl Into<PathBuf>) -> Self {
        Self::DanglingSymlink {
            target: target.into(),
        }
    }

    /// Wraps an [`io::Error`] together with the path it happened on.
    pub fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}

/// Convenience alias for results produced by the core layer.
pub type Result<T> = std::result::Result<T, CoreError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn io_error_reports_path_and_cause() {
        let error = CoreError::io("/tmp/example.txt", io::Error::from(io::ErrorKind::NotFound));
        let message = error.to_string();

        assert!(message.contains("/tmp/example.txt"), "message: {message}");
        assert!(message.contains("I/O error"), "message: {message}");
        assert_eq!(
            std::error::Error::source(&error)
                .and_then(|source| source.downcast_ref::<io::Error>())
                .map(io::Error::kind),
            Some(io::ErrorKind::NotFound)
        );
    }

    #[test]
    fn unsupported_error_names_the_operation() {
        let error = CoreError::Unsupported {
            operation: "rename".to_owned(),
        };

        assert_eq!(error.to_string(), "operation not supported: rename");
    }

    #[test]
    fn refused_error_explains_the_reason() {
        let error = CoreError::Refused {
            reason: "read-only mode".to_owned(),
        };

        assert_eq!(error.to_string(), "operation refused: read-only mode");
    }

    #[test]
    fn dangling_symlink_error_names_the_target() {
        let error = CoreError::dangling_symlink("/tmp/missing");

        assert!(matches!(error, CoreError::DanglingSymlink { .. }));
        assert_eq!(
            error.to_string(),
            "symbolic link target does not exist: /tmp/missing"
        );
    }

    #[test]
    fn config_error_is_typed() {
        let error = CoreError::Config {
            message: "missing [general] section".to_owned(),
        };

        assert!(matches!(error, CoreError::Config { .. }));
        assert_eq!(
            error.to_string(),
            "invalid configuration: missing [general] section"
        );
    }
}
