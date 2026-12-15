//! Configuration layer: TOML schema, defaults, validation and file loading.
//!
//! Stage 1 implements features 147, 148, 156 and 157: the schema with defaults
//! and validation (E1-T01) and loading from
//! `${XDG_CONFIG_HOME:-$HOME/.config}/rcommander/config.toml` with safe reload
//! semantics (E1-T02, feature 162). Key conflict detection follows in E1-T03.
//!
//! The schema is strict on purpose: unknown keys are rejected so a typo is
//! reported instead of silently falling back to a default.

pub mod error;
pub mod load;
pub mod model;

pub use error::ConfigError;
pub use load::{
    ConfigLoadError, ConfigSource, ConfigStore, ReloadOutcome, config_file_path,
    default_config_path,
};
pub use model::{
    Config, External, General, KeyProfile, Keybindings, Layout, MAX_CONCURRENCY, PATH_PLACEHOLDER,
    Panels, SortKey, Transfers,
};
