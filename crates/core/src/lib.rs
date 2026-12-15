//! Core domain layer for rcommander.
//!
//! This crate holds domain types, operation plans, results and typed errors.
//! It must stay usable without a terminal and without network access, so all
//! tests here run offline and never touch real user data.
//!
//! Stage 0 only provides the error model. File operations arrive in stage 2,
//! renaming in stage 3 and the operation queue in stage 7 (see `TASKS.md`).

pub mod error;

pub use error::{CoreError, Result};

/// Version of the rcommander workspace, taken from the crate metadata.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
