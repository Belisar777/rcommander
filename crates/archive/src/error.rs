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
        /// Path that caused the error.
        path: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: io::Error,
    },

    /// The archive format is not supported.
    #[error("unsupported archive format: {format}")]
    UnsupportedFormat {
        /// Human-readable description of the unsupported content.
        format: String,
    },

    /// Path traversal attempt detected.
    #[error("path traversal detected: {path}")]
    PathTraversal {
        /// Unsafe path stored in the archive.
        path: PathBuf,
    },

    /// An absolute path was found in an archive.
    #[error("absolute path is not allowed in archive: {path}")]
    AbsolutePath {
        /// Unsafe absolute path stored in the archive.
        path: PathBuf,
    },

    /// An archive entry name is invalid.
    #[error("invalid archive entry name {path}: {reason}")]
    InvalidEntryName {
        /// Entry name or a best-effort display form.
        path: PathBuf,
        /// Why the name was rejected.
        reason: String,
    },

    /// An archive entry has an unsupported type.
    #[error("unsupported archive entry {path}: {kind}")]
    UnsupportedEntry {
        /// Entry path.
        path: PathBuf,
        /// Description of the entry type.
        kind: String,
    },

    /// The selected archive entry was not found.
    #[error("archive entry not found: {path}")]
    EntryNotFound {
        /// Requested relative entry path.
        path: PathBuf,
    },

    /// An extraction target already exists and overwriting is disabled.
    #[error("target already exists: {path}")]
    AlreadyExists {
        /// Existing target path.
        path: PathBuf,
    },

    /// A new archive entry collides with an existing entry.
    #[error("archive entry already exists in {archive}: {entry}")]
    EntryCollision {
        /// Archive being modified.
        archive: PathBuf,
        /// Colliding relative entry path.
        entry: PathBuf,
    },

    /// An extraction target path contains an unsafe existing component.
    #[error("unsafe extraction target {path}: {reason}")]
    UnsafeTargetPath {
        /// Unsafe target path.
        path: PathBuf,
        /// Why the target path was rejected.
        reason: String,
    },

    /// The operation was refused by read-only mode.
    #[error("operation refused: read-only mode")]
    ReadOnly,

    /// A symbolic link in the archive points outside the archive root or is malformed.
    #[error("unsafe symbolic link in archive {path} -> {target}")]
    UnsafeSymlink {
        /// Path of the symbolic link entry.
        path: PathBuf,
        /// Unsafe or malformed link target.
        target: PathBuf,
    },

    /// The archive could not be read or is corrupted.
    #[error("cannot read archive {path}: {message}")]
    ReadError {
        /// Archive path being processed.
        path: PathBuf,
        /// Description of the read failure.
        message: String,
    },

    /// The archive creation failed.
    #[error("cannot create archive: {message}")]
    CreationError {
        /// Description of the creation failure.
        message: String,
    },

    /// An extracted or created item would exceed configured limits.
    #[error("limit exceeded: {message}")]
    LimitError {
        /// Description of the exceeded limit.
        message: String,
    },

    /// External program not found.
    #[error("external program not found: {program}")]
    ExternalProgramNotFound {
        /// Program name or path that could not be executed.
        program: String,
    },

    /// External program listing or inspection failed.
    #[error("external program failed: {program}: {message}")]
    ExternalProgramFailed {
        /// Program that failed.
        program: String,
        /// Captured error output and exit status.
        message: String,
    },

    /// External program extraction failed.
    #[error("external program extraction failed: {program}: {message}")]
    ExtractionFailed {
        /// Program that failed.
        program: String,
        /// Description of the failure.
        message: String,
    },

    /// External program creation failed.
    #[error("external program creation failed: {program}: {message}")]
    CreationFailed {
        /// Program that failed.
        program: String,
        /// Description of the failure.
        message: String,
    },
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

    /// Creates a read error with an exact archive path.
    #[must_use]
    pub fn read(path: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self::ReadError {
            path: path.into(),
            message: message.into(),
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
