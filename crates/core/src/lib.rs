//! Core domain layer for rcommander.
//!
//! This crate holds domain types, operation plans, results and typed errors.
//! It must stay usable without a terminal and without network access, so all
//! tests here run offline and never touch real user data.
//!
//! Stage 0 provided the error model; stage 2 adds the read-only backend
//! interface and the local file operations. Renaming arrives in stage 3 and
//! the operation queue in stage 7 (see `TASKS.md`).

pub mod backend;
pub mod error;
pub mod journal;
pub mod operation;
pub mod queue;

pub use backend::{
    Capabilities, FileBackend, FileEntry, FileKind, FileMetadata, validate_entry_name,
};
pub use error::{CoreError, Result};
pub use operation::{MoveOutcome, RenameAttempt, move_with_copy_fallback};
pub use queue::{
    JobContext, OperationCancelled, OperationId, OperationOutcome, OperationQueue, OperationRecord,
    OperationState, QueueError, QueueEvent, TransitionError,
};

/// Version of the rcommander workspace, taken from the crate metadata.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
