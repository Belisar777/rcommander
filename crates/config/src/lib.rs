//! Configuration layer: TOML schema, defaults and validation.
//!
//! Stage 1 (task E1-T01) implements the schema, defaults and semantic
//! validation of features 147, 148, 156 and 157. Reading the file from
//! `${XDG_CONFIG_HOME:-~/.config}/rcommander/config.toml`, hot reload and key
//! conflict detection follow in E1-T02 and E1-T03.
//!
//! The schema is strict on purpose: unknown keys are rejected so a typo is
//! reported instead of silently falling back to a default.

pub mod error;
pub mod model;

pub use error::ConfigError;
pub use model::{
    Config, External, General, KeyProfile, Keybindings, Layout, MAX_CONCURRENCY, PATH_PLACEHOLDER,
    Panels, SortKey, Transfers,
};
