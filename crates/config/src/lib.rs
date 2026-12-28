//! Configuration layer: TOML schema, defaults, validation and file loading.
//!
//! Stage 1 implements features 013, 147, 148, 150–154, 156, 157 and 162: the
//! schema with defaults and validation (E1-T01), loading from
//! `${XDG_CONFIG_HOME:-$HOME/.config}/rcommander/config.toml` with safe reload
//! semantics (E1-T02) and key chords, profiles and conflict detection (E1-T03).
//!
//! The schema is strict on purpose: unknown keys are rejected so a typo is
//! reported instead of silently falling back to a default.

pub mod error;
pub mod keymap;
pub mod load;
pub mod model;
pub mod session;

pub use error::ConfigError;
pub use keymap::{Action, Binding, Key, KeyChord, Keymap, KeymapError, Modifiers};
pub use load::{
    ConfigLoadError, ConfigSaveError, ConfigSource, ConfigStore, ReloadOutcome, config_file_path,
    default_config_path,
};
pub use model::{
    Associations, Column, Config, ConnectionKind, ConnectionProfile, Connections, ContextMenuItem,
    ContextMenus, CustomAction, CustomActions, External, Favorite, Favorites, FileAssociation,
    General, KeyProfile, Keybindings, Layout, MAX_CONCURRENCY, MenuContext, PATH_PLACEHOLDER,
    Panels, ProfileSftpAuth, SavedFilter, SavedFilterMode, SearchConfig, SortKey, Transfers,
};
pub use session::{SessionPaths, SessionStore, default_session_path, session_file_path};
