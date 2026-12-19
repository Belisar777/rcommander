//! Typed errors for archive operations.

use std::io;
use std::path::PathBuf;

use thiserror::Error;

/// Error type returned by the archive crate.
#[derive(Debug, Error)]
pub enum ArchiveError {
    /// A filesystem operation failed for a specific path.
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// The archive format is not supported.
    #[error("unsupported archive format: {format}")]
    UnsupportedFormat { format: String },

    /// Path traversal attempt detected.
    #[error("path traversal detected: {path}")]
    PathTraversal { path: PathBuf },

    /// The archive could not be read or is corrupted.
    #[error("cannot read archive: {message}")]
    ReadError { message: String },

    /// The archive creation failed.
    #[error("cannot create archive: {message}")]
    CreationError { message: String },

    /// An extracted or created item would exceed configured limits.
    #[error("limit exceeded: {message}")]
    LimitError { message: String },

    /// External program not found
    #[error("external program not found: {program}")]
    ExternalProgramNotFound { program: String },

    /// External program extraction failed
    #[error("external program extraction failed: {program}: {message}")]
    ExtractionFailed { program: String, message: String },

    /// External program creation failed
    #[error("external program creation failed: {program}: {message}")]
    CreationFailed { program: String, message: String },
}

impl ArchiveError {
    /// Wraps an [`io::Error`] together with the path it happened on.
    #[must_use]
    pub fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}

impl From<io::Error> for ArchiveError {
    fn from(error: io::Error) -> Self {
        ArchiveError::io("<unknown>", error)
    }
}

/// Convenience result alias for the archive crate.
pub type Result<T> = std::result::Result<T, ArchiveError>;
