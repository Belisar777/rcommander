//! Typed errors for search, analysis and metadata queries.
//!
//! Every failure carries the path or pattern that caused it so the UI can
//! explain what happened. Errors that concern one entry during a search are
//! collected in the report while the rest of the search continues.

use std::io;
use std::path::PathBuf;

use thiserror::Error;

/// Error type returned by the search crate.
#[derive(Debug, Error)]
pub enum SearchError {
    /// A filesystem operation failed for a specific path.
    #[error("I/O error at {path}: {source}")]
    Io {
        /// Path the failed operation was working on.
        path: PathBuf,
        /// Underlying operating system error.
        #[source]
        source: io::Error,
    },

    /// A regular expression could not be compiled.
    #[error("invalid pattern '{pattern}': {message}")]
    InvalidPattern {
        /// Original pattern text.
        pattern: String,
        /// Compiler error message.
        message: String,
    },

    /// Search options or filter values are contradictory or empty.
    #[error("invalid search query: {message}")]
    InvalidQuery {
        /// Description of what is wrong.
        message: String,
    },

    /// The search root exists but is not a directory.
    #[error("search root is not a directory: {path}")]
    NotDirectory {
        /// Exact path that was passed as the search root.
        path: PathBuf,
    },

    /// An explicitly enabled external tool could not be started.
    #[error("external tool '{program}' is not available: {message}")]
    ToolUnavailable {
        /// Program name or path that could not be started.
        program: String,
        /// Operating system error message.
        message: String,
    },

    /// An explicitly enabled external tool ran but failed.
    #[error("external tool '{program}' failed: {message}")]
    ToolFailed {
        /// Program name or path that failed.
        program: String,
        /// Exit status and captured error output.
        message: String,
    },
}

impl SearchError {
    /// Wraps an [`io::Error`] together with the path it happened on.
    #[must_use]
    pub fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}

/// Convenience result alias for the search crate.
pub type Result<T> = std::result::Result<T, SearchError>;
