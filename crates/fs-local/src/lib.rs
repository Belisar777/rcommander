//! Local filesystem backend for rcommander.
//!
//! Stage 2 starts with safe read-only access: directory listing and metadata.
//! Mutation operations are added by the tasks that implement them, so this
//! crate never advertises a write it cannot perform. All paths stay exact
//! `PathBuf`/`OsString` values, including names that are not valid UTF-8.

pub mod backend;
mod copy;
mod move_entry;

pub use backend::LocalBackend;
