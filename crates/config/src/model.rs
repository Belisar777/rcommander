//! Configuration schema, defaults and semantic validation.
//!
//! The schema mirrors `config.example.toml`. Every section is optional in the
//! file; missing keys fall back to the defaults implemented here. Unknown keys
//! are rejected by `deny_unknown_fields` so typos are reported instead of
//! silently ignored.

use serde::{Deserialize, Serialize};

use crate::error::ConfigError;
use crate::keymap::{Action, KeyChord, Keymap};

/// Upper bound for `transfers.concurrency` accepted by validation.
pub const MAX_CONCURRENCY: usize = 16;

/// Placeholder replaced by the selected file path in external commands.
pub const PATH_PLACEHOLDER: &str = "{path}";

/// Root of the configuration file (features 147, 148).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// General behaviour switches.
    pub general: General,
    /// Panel layout and sorting (feature 156).
    pub panels: Panels,
    /// Key bindings and profile selection (features 150–154).
    pub keybindings: Keybindings,
    /// External programs used only by explicit actions (feature 157).
    pub external: External,
    /// User-defined favorite directories (feature 013).
    pub favorites: Favorites,
    /// Transfer queue settings (concurrency for feature 187; queue itself is
    /// implemented in stage 7).
    pub transfers: Transfers,
    /// Search tool integration and saved filters (features 086, 088, 089).
    pub search: SearchConfig,
}

impl Config {
    /// Parses and validates a configuration document.
    ///
    /// Every section is optional; the returned value always satisfies
    /// [`Config::validate`].
    pub fn from_toml_str(text: &str) -> Result<Self, ConfigError> {
        let config: Self = toml::from_str(text).map_err(|error| ConfigError::Parse {
            message: error.to_string(),
        })?;
        config.validate()?;
        Ok(config)
    }

    /// Serializes the configuration back to TOML.
    pub fn to_toml_string(&self) -> Result<String, ConfigError> {
        toml::to_string(self).map_err(|error| ConfigError::Serialize {
            message: error.to_string(),
        })
    }

    /// Checks semantic rules that TOML deserialization alone cannot enforce.
    pub fn validate(&self) -> Result<(), ConfigError> {
        self.panels.validate()?;
        self.external.validate()?;
        self.favorites.validate()?;
        self.transfers.validate()?;
        self.search.validate()?;
        self.keymap()?;
        Ok(())
    }

    /// Builds the keymap for the configured profile.
    ///
    /// Configured chords are applied on top of the mandatory minimum bindings;
    /// collisions and undeliverable chords are reported with the field name.
    pub fn keymap(&self) -> Result<Keymap, ConfigError> {
        let mut keymap = Keymap::for_profile(self.keybindings.profile);
        let defaults = Keybindings::default();
        let bindings = &self.keybindings;
        let entries: [(&str, &str, &str, Action); 35] = [
            (
                "keybindings.command_palette",
                &bindings.command_palette,
                &defaults.command_palette,
                Action::CommandPalette,
            ),
            (
                "keybindings.create_file",
                &bindings.create_file,
                &defaults.create_file,
                Action::CreateFile,
            ),
            (
                "keybindings.create_directory",
                &bindings.create_directory,
                &defaults.create_directory,
                Action::CreateDirectory,
            ),
            (
                "keybindings.rename",
                &bindings.rename,
                &defaults.rename,
                Action::Rename,
            ),
            (
                "keybindings.batch_rename",
                &bindings.batch_rename,
                &defaults.batch_rename,
                Action::BatchRename,
            ),
            (
                "keybindings.undo",
                &bindings.undo,
                &defaults.undo,
                Action::Undo,
            ),
            (
                "keybindings.copy",
                &bindings.copy,
                &defaults.copy,
                Action::Copy,
            ),
            (
                "keybindings.copy_name",
                &bindings.copy_name,
                &defaults.copy_name,
                Action::CopyName,
            ),
            (
                "keybindings.copy_path",
                &bindings.copy_path,
                &defaults.copy_path,
                Action::CopyPath,
            ),
            (
                "keybindings.copy_marked",
                &bindings.copy_marked,
                &defaults.copy_marked,
                Action::CopyMarked,
            ),
            (
                "keybindings.move",
                &bindings.move_entry,
                &defaults.move_entry,
                Action::Move,
            ),
            (
                "keybindings.delete",
                &bindings.delete,
                &defaults.delete,
                Action::Delete,
            ),
            (
                "keybindings.symlink",
                &bindings.symlink,
                &defaults.symlink,
                Action::Symlink,
            ),
            (
                "keybindings.hardlink",
                &bindings.hardlink,
                &defaults.hardlink,
                Action::Hardlink,
            ),
            (
                "keybindings.chmod",
                &bindings.chmod,
                &defaults.chmod,
                Action::Chmod,
            ),
            (
                "keybindings.chown",
                &bindings.chown,
                &defaults.chown,
                Action::Chown,
            ),
            (
                "keybindings.edit",
                &bindings.edit,
                &defaults.edit,
                Action::Edit,
            ),
            ("keybindings.run", &bindings.run, &defaults.run, Action::Run),
            (
                "keybindings.toggle_hidden",
                &bindings.toggle_hidden,
                &defaults.toggle_hidden,
                Action::ToggleHidden,
            ),
            (
                "keybindings.cycle_sort",
                &bindings.cycle_sort,
                &defaults.cycle_sort,
                Action::CycleSort,
            ),
            (
                "keybindings.quick_filter",
                &bindings.quick_filter,
                &defaults.quick_filter,
                Action::QuickFilter,
            ),
            (
                "keybindings.history_back",
                &bindings.history_back,
                &defaults.history_back,
                Action::HistoryBack,
            ),
            (
                "keybindings.history_forward",
                &bindings.history_forward,
                &defaults.history_forward,
                Action::HistoryForward,
            ),
            (
                "keybindings.show_favorites",
                &bindings.show_favorites,
                &defaults.show_favorites,
                Action::ShowFavorites,
            ),
            (
                "keybindings.file_info",
                &bindings.file_info,
                &defaults.file_info,
                Action::FileInfo,
            ),
            (
                "keybindings.select_by_mask",
                &bindings.select_by_mask,
                &defaults.select_by_mask,
                Action::SelectByMask,
            ),
            (
                "keybindings.select_by_regex",
                &bindings.select_by_regex,
                &defaults.select_by_regex,
                Action::SelectByRegex,
            ),
            (
                "keybindings.invert_selection",
                &bindings.invert_selection,
                &defaults.invert_selection,
                Action::InvertSelection,
            ),
            (
                "keybindings.config_dialog",
                &bindings.config_dialog,
                &defaults.config_dialog,
                Action::ConfigDialog,
            ),
            (
                "keybindings.search",
                &bindings.search,
                &defaults.search,
                Action::Search,
            ),
            (
                "keybindings.quick_preview",
                &bindings.quick_preview,
                &defaults.quick_preview,
                Action::QuickPreview,
            ),
            (
                "keybindings.extract_archive",
                &bindings.extract_archive,
                &defaults.extract_archive,
                Action::ExtractArchive,
            ),
            (
                "keybindings.create_archive",
                &bindings.create_archive,
                &defaults.create_archive,
                Action::CreateArchive,
            ),
            (
                "keybindings.add_to_archive",
                &bindings.add_to_archive,
                &defaults.add_to_archive,
                Action::AddToArchive,
            ),
            (
                "keybindings.test_archive",
                &bindings.test_archive,
                &defaults.test_archive,
                Action::TestArchive,
            ),
        ];

        let mut configured: Vec<(KeyChord, Action)> = Vec::new();
        for (field, text, default, action) in entries {
            if text == default {
                continue;
            }
            bind_configured(&mut keymap, field, text, action, &mut configured)?;
        }

        for (field, text, default, action) in entries {
            if text != default {
                continue;
            }
            let chord = KeyChord::parse(text).map_err(|source| ConfigError::Keymap {
                field: field.to_owned(),
                source,
            })?;
            if configured
                .iter()
                .any(|(configured_chord, configured_action)| {
                    *configured_chord == chord && *configured_action != action
                })
            {
                // An explicit choice elsewhere already owns this chord, so the
                // default stays out of the way instead of blocking the override.
                continue;
            }
            bind_configured(&mut keymap, field, text, action, &mut configured)?;
        }

        Ok(keymap)
    }
}

/// Binds one configured chord and maps keymap errors to its TOML field path.
fn bind_configured(
    keymap: &mut Keymap,
    field: &str,
    text: &str,
    action: Action,
    configured: &mut Vec<(KeyChord, Action)>,
) -> Result<(), ConfigError> {
    let chord = KeyChord::parse(text).map_err(|source| ConfigError::Keymap {
        field: field.to_owned(),
        source,
    })?;
    keymap
        .bind_configured(chord, action, configured)
        .map_err(|source| ConfigError::Keymap {
            field: field.to_owned(),
            source,
        })
}

/// General behaviour switches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct General {
    /// Show entries whose name starts with a dot (feature 006).
    pub show_hidden: bool,
    /// Ask for confirmation before permanent deletion.
    pub confirm_delete: bool,
    /// Refuse archive and file writes (feature 198; archive writes in stage 5).
    pub read_only: bool,
}

impl Default for General {
    /// Hidden entries stay hidden until asked for, deletion always confirms.
    fn default() -> Self {
        Self {
            show_hidden: false,
            confirm_delete: true,
            read_only: false,
        }
    }
}

/// Panel layout and sorting (features 007, 156).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Panels {
    /// Panel layout; only the dual layout is in scope.
    pub layout: Layout,
    /// Default sort order of both panels.
    pub sort_by: SortKey,
    /// Columns shown in each panel, in display order (feature 008).
    pub columns: Vec<Column>,
}

impl Panels {
    fn validate(&self) -> Result<(), ConfigError> {
        if self.columns.is_empty() {
            return Err(ConfigError::invalid(
                "panels.columns",
                "must contain at least \"name\"",
            ));
        }

        if !self.columns.contains(&Column::Name) {
            return Err(ConfigError::invalid(
                "panels.columns",
                "must contain \"name\" so entries can be identified",
            ));
        }

        let mut seen = std::collections::BTreeSet::new();
        if let Some(duplicate) = self.columns.iter().find(|column| !seen.insert(**column)) {
            return Err(ConfigError::invalid(
                "panels.columns",
                format!("duplicate column \"{duplicate}\""),
            ));
        }

        Ok(())
    }
}

impl Default for Panels {
    fn default() -> Self {
        Self {
            layout: Layout::Dual,
            sort_by: SortKey::Name,
            columns: vec![Column::Name],
        }
    }
}

/// Supported panel layouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    /// Two panels side by side (feature 001).
    Dual,
}

/// Supported panel sort keys (feature 007).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortKey {
    /// Sort by file name.
    #[default]
    Name,
    /// Sort by size.
    Size,
    /// Sort by modification date.
    Date,
    /// Sort by file extension.
    Extension,
}

impl SortKey {
    /// Next sort key in the cycle offered by the interface.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Name => Self::Size,
            Self::Size => Self::Date,
            Self::Date => Self::Extension,
            Self::Extension => Self::Name,
        }
    }

    /// Lowercase label used in configuration and the status line.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Size => "size",
            Self::Date => "date",
            Self::Extension => "extension",
        }
    }
}

/// One column shown in a panel (feature 008).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Column {
    /// Entry name; every panel must show it.
    Name,
    /// Size in bytes, rendered human readable when metadata is available.
    Size,
    /// Modification time.
    Date,
}

impl std::fmt::Display for Column {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Self::Name => "name",
            Self::Size => "size",
            Self::Date => "date",
        };
        formatter.write_str(name)
    }
}

/// Key bindings and profile selection (features 150–154).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Keybindings {
    /// Selected key profile.
    pub profile: KeyProfile,
    /// Key chord opening the command palette (feature 003).
    pub command_palette: String,
    /// Key chord creating an empty file (feature 027).
    pub create_file: String,
    /// Key chord creating a new directory (feature 026).
    pub create_directory: String,
    /// Key chord renaming the selected entry (feature 025).
    pub rename: String,
    /// Key chord opening the batch rename dialog (features 051–072).
    pub batch_rename: String,
    /// Key chord undoing the last undoable operation (features 050, 071).
    pub undo: String,
    /// Key chord copying the selected entry (feature 023).
    pub copy: String,
    /// Key chord moving the selected entry to the other panel (feature 024).
    #[serde(rename = "move")]
    pub move_entry: String,
    /// Key chord permanently deleting the current or marked entries
    /// (features 030 and 032).
    pub delete: String,
    /// Key chord creating a symbolic link (feature 041).
    pub symlink: String,
    /// Key chord creating a hard link to the selected entry (feature 042).
    pub hardlink: String,
    /// Key chord copying the selected entry's name to the clipboard (feature 037).
    pub copy_name: String,
    /// Key chord copying the selected entry's path to the clipboard (feature 038).
    pub copy_path: String,
    /// Key chord copying the marked entries' names to the clipboard (feature 039).
    pub copy_marked: String,
    /// Key chord changing permission bits of the selected entry (feature 043).
    pub chmod: String,
    /// Key chord changing numeric owner and group of the selected entry (feature 044).
    pub chown: String,
    /// Key chord opening the selected file in the external editor (feature 132).
    pub edit: String,
    /// Key chord running the selected executable after confirmation.
    pub run: String,
    /// Key chord toggling hidden files in panels (feature 006).
    pub toggle_hidden: String,
    /// Key chord cycling the sort key of the active panel (feature 007).
    pub cycle_sort: String,
    /// Key chord starting the quick filter (feature 009).
    pub quick_filter: String,
    /// Key chord going back in the active panel's directory history (feature 012).
    pub history_back: String,
    /// Key chord going forward in the active panel's directory history (feature 012).
    pub history_forward: String,
    /// Key chord opening the favorite directories (feature 013).
    pub show_favorites: String,
    /// Key chord showing information about the selected entry (feature 016).
    pub file_info: String,
    /// Key chord selecting visible entries by mask (feature 034).
    pub select_by_mask: String,
    /// Key chord selecting visible entries by regex (feature 036).
    pub select_by_regex: String,
    /// Key chord inverting marks on visible entries (feature 035).
    pub invert_selection: String,
    /// Key chord opening the TUI configuration dialog (feature 164).
    pub config_dialog: String,
    /// Key chord opening the search and metadata dialog (features 073–084).
    pub search: String,
    /// Key chord toggling the quick preview in the other panel (feature 015).
    pub quick_preview: String,
    /// Key chord extracting selected archive entries (features 090–092, 099–101).
    pub extract_archive: String,
    /// Key chord creating a new archive (features 090, 092).
    pub create_archive: String,
    /// Key chord adding marked entries to an archive (feature 103).
    pub add_to_archive: String,
    /// Key chord testing archive integrity (features 105–106).
    pub test_archive: String,
}

impl Default for Keybindings {
    /// Defaults never rely on F1–F10 keys.
    fn default() -> Self {
        Self {
            profile: KeyProfile::Default,
            command_palette: "Ctrl+P".to_owned(),
            create_file: "Ctrl+N".to_owned(),
            create_directory: "Alt+N".to_owned(),
            rename: "Ctrl+R".to_owned(),
            batch_rename: "Ctrl+Shift+R".to_owned(),
            undo: "Ctrl+Z".to_owned(),
            copy: "Alt+D".to_owned(),
            copy_name: "Alt+Shift+C".to_owned(),
            copy_path: "Alt+Shift+P".to_owned(),
            copy_marked: "Alt+Shift+M".to_owned(),
            move_entry: "Alt+P".to_owned(),
            delete: "Delete".to_owned(),
            symlink: "Ctrl+L".to_owned(),
            hardlink: "Alt+L".to_owned(),
            chmod: "Alt+X".to_owned(),
            chown: "Alt+O".to_owned(),
            edit: "Ctrl+E".to_owned(),
            run: "Alt+Enter".to_owned(),
            toggle_hidden: "Alt+H".to_owned(),
            cycle_sort: "Alt+S".to_owned(),
            quick_filter: "Ctrl+F".to_owned(),
            history_back: "Alt+Left".to_owned(),
            history_forward: "Alt+Right".to_owned(),
            show_favorites: "Alt+B".to_owned(),
            file_info: "Alt+I".to_owned(),
            select_by_mask: "Alt+M".to_owned(),
            select_by_regex: "Alt+R".to_owned(),
            invert_selection: "Alt+V".to_owned(),
            config_dialog: "Alt+C".to_owned(),
            search: "Ctrl+S".to_owned(),
            quick_preview: "Alt+Q".to_owned(),
            extract_archive: "Ctrl+Shift+E".to_owned(),
            create_archive: "Ctrl+Shift+A".to_owned(),
            add_to_archive: "Alt+Shift+A".to_owned(),
            test_archive: "Alt+Shift+T".to_owned(),
        }
    }
}

/// Key binding profiles (features 151, 152).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyProfile {
    /// Default profile; no function keys required.
    Default,
    /// Optional Midnight Commander compatible profile.
    Mc,
}

/// External programs used only by explicit user actions (feature 157).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct External {
    /// Editor invoked as program plus arguments; `{path}` is replaced by the
    /// selected file and is never interpreted by a shell.
    pub editor: Vec<String>,
}

impl Default for External {
    fn default() -> Self {
        Self {
            editor: vec!["nano".to_owned(), PATH_PLACEHOLDER.to_owned()],
        }
    }
}

impl External {
    fn validate(&self) -> Result<(), ConfigError> {
        if self.editor.is_empty() {
            return Err(ConfigError::invalid(
                "external.editor",
                format!("must not be empty; expected e.g. [\"nano\", \"{PATH_PLACEHOLDER}\"]"),
            ));
        }

        if self.editor.iter().any(|argument| argument.contains('\0')) {
            return Err(ConfigError::invalid(
                "external.editor",
                "arguments must not contain NUL characters",
            ));
        }

        let program = &self.editor[0];
        if program.trim().is_empty() {
            return Err(ConfigError::invalid(
                "external.editor[0]",
                "must name an editor program",
            ));
        }

        if program == PATH_PLACEHOLDER {
            return Err(ConfigError::invalid(
                "external.editor[0]",
                "must name an editor program, not only the path placeholder",
            ));
        }

        if !self
            .editor
            .iter()
            .any(|argument| argument.contains(PATH_PLACEHOLDER))
        {
            return Err(ConfigError::invalid(
                "external.editor",
                format!("must contain the {PATH_PLACEHOLDER} placeholder"),
            ));
        }

        Ok(())
    }
}

/// User-defined favorite directories (feature 013).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Favorites {
    /// Favorite entries in display order.
    pub entries: Vec<Favorite>,
}

impl Favorites {
    fn validate(&self) -> Result<(), ConfigError> {
        let mut seen = std::collections::BTreeSet::new();

        for (index, favorite) in self.entries.iter().enumerate() {
            if favorite.name.trim().is_empty() {
                return Err(ConfigError::invalid(
                    format!("favorites.entries[{index}].name"),
                    "must not be empty",
                ));
            }
            if favorite
                .name
                .chars()
                .any(|character| character.is_control())
            {
                return Err(ConfigError::invalid(
                    format!("favorites.entries[{index}].name"),
                    "must not contain control characters",
                ));
            }
            if !seen.insert(favorite.name.as_str()) {
                return Err(ConfigError::invalid(
                    format!("favorites.entries[{index}].name"),
                    format!("duplicate favorite \"{}\"", favorite.name),
                ));
            }

            if favorite.path.is_empty() {
                return Err(ConfigError::invalid(
                    format!("favorites.entries[{index}].path"),
                    "must not be empty",
                ));
            }
            if favorite.path.contains('\0') {
                return Err(ConfigError::invalid(
                    format!("favorites.entries[{index}].path"),
                    "must not contain NUL characters",
                ));
            }
            if !std::path::Path::new(&favorite.path).is_absolute() {
                return Err(ConfigError::invalid(
                    format!("favorites.entries[{index}].path"),
                    "must be an absolute path",
                ));
            }
        }

        Ok(())
    }
}

/// One favorite directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Favorite {
    /// Label shown in the favorites list.
    pub name: String,
    /// Absolute directory path as configured in TOML (UTF-8).
    pub path: String,
}

/// Transfer queue settings (concurrency for feature 187; queue in stage 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Transfers {
    /// Number of files copied or transferred in parallel (feature 187).
    pub concurrency: usize,
}

impl Default for Transfers {
    fn default() -> Self {
        Self { concurrency: 2 }
    }
}

impl Transfers {
    fn validate(&self) -> Result<(), ConfigError> {
        if self.concurrency == 0 {
            return Err(ConfigError::invalid(
                "transfers.concurrency",
                format!("must be at least 1 (got {})", self.concurrency),
            ));
        }

        if self.concurrency > MAX_CONCURRENCY {
            return Err(ConfigError::invalid(
                "transfers.concurrency",
                format!(
                    "must not exceed {MAX_CONCURRENCY} (got {})",
                    self.concurrency
                ),
            ));
        }

        Ok(())
    }
}

/// Search related configuration: optional external tools and saved filters.
///
/// `ripgrep` and `fd` are disabled when absent. When enabled they are invoked
/// as a program plus arguments without a shell and every result is checked by
/// the internal engine again.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SearchConfig {
    /// Optional ripgrep program for content searches (feature 088).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ripgrep: Option<String>,
    /// Optional fd program for name and metadata searches (feature 089).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fd: Option<String>,
    /// Named, validated saved search filters (feature 086).
    pub saved_filters: Vec<SavedFilter>,
}

impl SearchConfig {
    fn validate(&self) -> Result<(), ConfigError> {
        for (field, value) in [("search.ripgrep", &self.ripgrep), ("search.fd", &self.fd)] {
            if let Some(program) = value {
                if program.trim().is_empty() {
                    return Err(ConfigError::invalid(field, "must not be empty when set"));
                }
                if program.chars().any(char::is_control) {
                    return Err(ConfigError::invalid(
                        field,
                        "must not contain control characters",
                    ));
                }
            }
        }

        let mut names = std::collections::BTreeSet::new();
        for (index, filter) in self.saved_filters.iter().enumerate() {
            let base = format!("search.saved_filters[{index}]");
            if filter.name.trim().is_empty() {
                return Err(ConfigError::invalid(
                    format!("{base}.name"),
                    "must not be empty",
                ));
            }
            if filter.name.chars().any(char::is_control) {
                return Err(ConfigError::invalid(
                    format!("{base}.name"),
                    "must not contain control characters",
                ));
            }
            if !names.insert(filter.name.as_str()) {
                return Err(ConfigError::invalid(
                    format!("{base}.name"),
                    format!("duplicate saved filter \"{}\"", filter.name),
                ));
            }
            if filter.query.trim().is_empty() {
                return Err(ConfigError::invalid(
                    format!("{base}.query"),
                    "must not be empty",
                ));
            }
            if filter.query.chars().any(char::is_control) {
                return Err(ConfigError::invalid(
                    format!("{base}.query"),
                    "must not contain control characters",
                ));
            }
        }
        Ok(())
    }
}

/// Search modes accepted in saved filters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SavedFilterMode {
    /// Name substring.
    Name,
    /// Wildcard mask.
    Mask,
    /// File content substring.
    Content,
    /// Regular expression.
    Regex,
    /// Size comparison.
    Size,
    /// Modification date comparison.
    Date,
    /// File extension.
    Extension,
}

/// One named saved search filter (feature 086).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedFilter {
    /// Unique non-empty display name.
    pub name: String,
    /// Search mode the query belongs to.
    pub mode: SavedFilterMode,
    /// Query text validated by the search dialog.
    pub query: String,
    /// Whether subdirectories are included.
    #[serde(default)]
    pub recursive: bool,
    /// Whether hidden entries are included.
    #[serde(default)]
    pub include_hidden: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Config {
        Config::from_toml_str(text).expect("configuration must be accepted")
    }

    fn parse_error(text: &str) -> String {
        Config::from_toml_str(text)
            .expect_err("configuration must be rejected")
            .to_string()
    }

    #[test]
    fn defaults_are_safe() {
        let config = Config::default();

        assert!(!config.general.show_hidden);
        assert!(config.general.confirm_delete);
        assert_eq!(config.panels.layout, Layout::Dual);
        assert_eq!(config.panels.sort_by, SortKey::Name);
        assert_eq!(config.panels.columns, vec![Column::Name]);
        assert_eq!(config.keybindings.profile, KeyProfile::Default);
        assert_eq!(config.keybindings.cycle_sort, "Alt+S");
        assert_eq!(config.keybindings.quick_filter, "Ctrl+F");
        assert_eq!(config.keybindings.history_back, "Alt+Left");
        assert_eq!(config.keybindings.history_forward, "Alt+Right");
        assert_eq!(config.keybindings.show_favorites, "Alt+B");
        assert_eq!(config.keybindings.file_info, "Alt+I");
        assert_eq!(config.keybindings.create_directory, "Alt+N");
        assert_eq!(config.keybindings.rename, "Ctrl+R");
        assert_eq!(config.keybindings.copy, "Alt+D");
        assert_eq!(config.keybindings.move_entry, "Alt+P");
        assert_eq!(config.keybindings.delete, "Delete");
        assert_eq!(config.keybindings.symlink, "Ctrl+L");
        assert_eq!(config.keybindings.hardlink, "Alt+L");
        assert_eq!(config.keybindings.select_by_mask, "Alt+M");
        assert_eq!(config.keybindings.select_by_regex, "Alt+R");
        assert_eq!(config.keybindings.invert_selection, "Alt+V");
        assert_eq!(config.keybindings.config_dialog, "Alt+C");
        assert_eq!(config.keybindings.search, "Ctrl+S");
        assert_eq!(config.keybindings.quick_preview, "Alt+Q");
        assert!(config.search.ripgrep.is_none());
        assert!(config.search.fd.is_none());
        assert!(config.search.saved_filters.is_empty());
        assert!(config.favorites.entries.is_empty());
        assert_eq!(config.transfers.concurrency, 2);
        assert_eq!(
            config.external.editor,
            vec!["nano".to_owned(), "{path}".to_owned()]
        );
        config.validate().expect("defaults must be valid");
    }

    #[test]
    fn empty_document_yields_defaults() {
        assert_eq!(parse(""), Config::default());
    }

    #[test]
    fn missing_keys_fall_back_to_defaults() {
        let config = parse("[general]\nshow_hidden = true\n");

        assert!(config.general.show_hidden);
        assert!(config.general.confirm_delete);
        assert_eq!(config.panels, Panels::default());
    }

    #[test]
    fn full_document_is_parsed() {
        let config = parse(
            r#"
            [general]
            show_hidden = true
            confirm_delete = false

            [panels]
            layout = "dual"
            sort_by = "extension"
            columns = ["name", "size", "date"]

            [keybindings]
            profile = "mc"
            command_palette = "Ctrl+P"
            create_file = "Ctrl+N"
            toggle_hidden = "Alt+H"
            cycle_sort = "Alt+S"
            quick_filter = "Ctrl+F"
            history_back = "Alt+Left"
            history_forward = "Alt+Right"
            show_favorites = "Alt+B"
            file_info = "Alt+I"
            config_dialog = "Alt+C"

            [external]
            editor = ["micro", "{path}"]

            [favorites]
            entries = [
                { name = "Projects", path = "/home/example/projects" },
                { name = "Logs", path = "/var/log" },
            ]

            [transfers]
            concurrency = 4
            "#,
        );

        assert!(config.general.show_hidden);
        assert!(!config.general.confirm_delete);
        assert_eq!(config.panels.sort_by, SortKey::Extension);
        assert_eq!(
            config.panels.columns,
            vec![Column::Name, Column::Size, Column::Date]
        );
        assert_eq!(config.keybindings.profile, KeyProfile::Mc);
        assert_eq!(config.external.editor, vec!["micro", "{path}"]);
        assert_eq!(
            config.favorites.entries,
            vec![
                Favorite {
                    name: "Projects".to_owned(),
                    path: "/home/example/projects".to_owned(),
                },
                Favorite {
                    name: "Logs".to_owned(),
                    path: "/var/log".to_owned(),
                },
            ]
        );
        assert_eq!(config.transfers.concurrency, 4);
    }

    #[test]
    fn unknown_key_is_rejected() {
        let message = parse_error("[general]\nshow_hiden = true\n");

        assert!(message.contains("show_hiden"), "message: {message}");
        assert!(message.contains("unknown field"), "message: {message}");
    }

    #[test]
    fn empty_columns_are_rejected() {
        let message = parse_error("[panels]\ncolumns = []\n");

        assert!(message.contains("panels.columns"), "message: {message}");
        assert!(message.contains("name"), "message: {message}");
    }

    #[test]
    fn columns_without_name_are_rejected() {
        let message = parse_error("[panels]\ncolumns = [\"size\", \"date\"]\n");

        assert!(message.contains("panels.columns"), "message: {message}");
        assert!(message.contains("name"), "message: {message}");
    }

    #[test]
    fn duplicate_columns_are_rejected() {
        let message = parse_error("[panels]\ncolumns = [\"name\", \"size\", \"size\"]\n");

        assert!(message.contains("panels.columns"), "message: {message}");
        assert!(message.contains("duplicate column"), "message: {message}");
    }

    #[test]
    fn unknown_column_is_rejected() {
        let message = parse_error("[panels]\ncolumns = [\"name\", \"permissions\"]\n");

        assert!(message.contains("permissions"), "message: {message}");
        assert!(message.contains("unknown variant"), "message: {message}");
    }

    #[test]
    fn sort_keys_cycle_through_all_four() {
        let mut key = SortKey::Name;

        for expected in [
            SortKey::Size,
            SortKey::Date,
            SortKey::Extension,
            SortKey::Name,
        ] {
            key = key.next();
            assert_eq!(key, expected);
            assert_eq!(key.label(), expected.label());
        }
    }

    #[test]
    fn unknown_section_is_rejected() {
        let message = parse_error("[colours]\naccent = \"red\"\n");

        assert!(message.contains("colours"), "message: {message}");
    }

    #[test]
    fn invalid_sort_key_lists_accepted_values() {
        let message = parse_error("[panels]\nsort_by = \"sizee\"\n");

        assert!(message.contains("sort_by"), "message: {message}");
        assert!(message.contains("unknown variant"), "message: {message}");
        assert!(message.contains("extension"), "message: {message}");
    }

    #[test]
    fn invalid_layout_is_rejected() {
        let message = parse_error("[panels]\nlayout = \"triple\"\n");

        assert!(message.contains("unknown variant"), "message: {message}");
        assert!(message.contains("dual"), "message: {message}");
    }

    #[test]
    fn invalid_profile_is_rejected() {
        let message = parse_error("[keybindings]\nprofile = \"emacs\"\n");

        assert!(message.contains("unknown variant"), "message: {message}");
        assert!(message.contains("mc"), "message: {message}");
    }

    #[test]
    fn zero_concurrency_is_rejected() {
        let message = parse_error("[transfers]\nconcurrency = 0\n");

        assert!(
            message.contains("transfers.concurrency"),
            "message: {message}"
        );
        assert!(message.contains("at least 1"), "message: {message}");
    }

    #[test]
    fn concurrency_above_limit_is_rejected() {
        let message = parse_error("[transfers]\nconcurrency = 17\n");

        assert!(message.contains("17"), "message: {message}");
        assert!(
            message.contains(&MAX_CONCURRENCY.to_string()),
            "message: {message}"
        );
    }

    #[test]
    fn concurrency_bounds_are_accepted() {
        for value in [1, MAX_CONCURRENCY] {
            let config = parse(&format!("[transfers]\nconcurrency = {value}\n"));
            assert_eq!(config.transfers.concurrency, value);
        }
    }

    #[test]
    fn negative_concurrency_is_rejected() {
        let message = parse_error("[transfers]\nconcurrency = -1\n");

        assert!(message.contains("concurrency"), "message: {message}");
    }

    #[test]
    fn empty_editor_is_rejected() {
        let message = parse_error("[external]\neditor = []\n");

        assert!(message.contains("external.editor"), "message: {message}");
        assert!(message.contains("must not be empty"), "message: {message}");
    }

    #[test]
    fn editor_without_path_placeholder_is_rejected() {
        let message = parse_error("[external]\neditor = [\"micro\"]\n");

        assert!(message.contains("{path}"), "message: {message}");
    }

    #[test]
    fn editor_must_not_be_only_the_placeholder() {
        let message = parse_error("[external]\neditor = [\"{path}\"]\n");

        assert!(
            message.contains("must name an editor program"),
            "message: {message}"
        );
    }

    #[test]
    fn editor_with_nul_character_is_rejected() {
        let message = parse_error("[external]\neditor = [\"mi\\u0000cro\", \"{path}\"]\n");

        assert!(message.contains("NUL"), "message: {message}");
    }

    #[test]
    fn empty_key_chord_is_rejected() {
        let message = parse_error("[keybindings]\ncommand_palette = \"  \"\n");

        assert!(
            message.contains("keybindings.command_palette"),
            "message: {message}"
        );
        assert!(message.contains("chord is empty"), "message: {message}");
    }

    #[test]
    fn control_character_in_key_chord_is_rejected() {
        let message = parse_error("[keybindings]\ncreate_file = \"Ctrl+\\u0001\"\n");

        assert!(
            message.contains("keybindings.create_file"),
            "message: {message}"
        );
        assert!(message.contains("control characters"), "message: {message}");
    }

    #[test]
    fn unknown_key_name_in_chord_is_rejected() {
        let message = parse_error("[keybindings]\ncommand_palette = \"Ctrl+Frobnicate\"\n");

        assert!(
            message.contains("keybindings.command_palette"),
            "message: {message}"
        );
        assert!(message.contains("unknown key name"), "message: {message}");
    }

    #[test]
    fn conflicting_key_chord_is_rejected() {
        let message = parse_error("[keybindings]\ncreate_file = \"Tab\"\n");

        assert!(
            message.contains("keybindings.create_file"),
            "message: {message}"
        );
        assert!(message.contains("already bound"), "message: {message}");
        assert!(message.contains("switch panel"), "message: {message}");
    }

    #[test]
    fn configured_chords_must_not_collide_with_each_other() {
        let message =
            parse_error("[keybindings]\ncommand_palette = \"Ctrl+K\"\ncreate_file = \"Ctrl+K\"\n");

        assert!(
            message.contains("keybindings.create_file"),
            "message: {message}"
        );
        assert!(message.contains("command palette"), "message: {message}");
    }

    #[test]
    fn default_profile_rejects_function_key_binding() {
        let message = parse_error("[keybindings]\ncreate_file = \"F5\"\n");

        assert!(
            message.contains("keybindings.create_file"),
            "message: {message}"
        );
        assert!(message.contains("'default'"), "message: {message}");
        assert!(message.contains("mc"), "message: {message}");
    }

    #[test]
    fn mc_profile_accepts_function_key_binding() {
        let config = parse("[keybindings]\nprofile = \"mc\"\ncreate_file = \"F5\"\n");

        let keymap = config.keymap().expect("mc profile may use F5");
        let chord: crate::KeyChord = "F5".parse().expect("F5 parses");

        assert_eq!(keymap.action_for(&chord), Some(crate::Action::CreateFile));
    }

    #[test]
    fn configured_chords_override_the_defaults() {
        let config = parse(
            "[keybindings]\ncommand_palette = \"Ctrl+K\"\ncreate_file = \"Ctrl+O\"\ntoggle_hidden = \"Alt+.\"\ncycle_sort = \"Alt+O\"\nquick_filter = \"Ctrl+G\"\nhistory_back = \"Alt+[\"\nhistory_forward = \"Alt+]\"\nshow_favorites = \"Alt+J\"\nfile_info = \"Alt+U\"\nconfig_dialog = \"Alt+Y\"\n",
        );

        let keymap = config.keymap().expect("valid keymap");
        let palette: crate::KeyChord = "Ctrl+K".parse().expect("parses");
        let create: crate::KeyChord = "Ctrl+O".parse().expect("parses");
        let hidden: crate::KeyChord = "Alt+.".parse().expect("parses");
        let sort: crate::KeyChord = "Alt+O".parse().expect("parses");
        let filter: crate::KeyChord = "Ctrl+G".parse().expect("parses");
        let back: crate::KeyChord = "Alt+[".parse().expect("parses");
        let forward: crate::KeyChord = "Alt+]".parse().expect("parses");
        let favorites: crate::KeyChord = "Alt+J".parse().expect("parses");
        let info: crate::KeyChord = "Alt+U".parse().expect("parses");
        let config_dialog: crate::KeyChord = "Alt+Y".parse().expect("parses");
        let old_palette: crate::KeyChord = "Ctrl+P".parse().expect("parses");

        assert_eq!(
            keymap.action_for(&palette),
            Some(crate::Action::CommandPalette)
        );
        assert_eq!(keymap.action_for(&create), Some(crate::Action::CreateFile));
        assert_eq!(
            keymap.action_for(&hidden),
            Some(crate::Action::ToggleHidden)
        );
        assert_eq!(keymap.action_for(&sort), Some(crate::Action::CycleSort));
        assert_eq!(keymap.action_for(&filter), Some(crate::Action::QuickFilter));
        assert_eq!(keymap.action_for(&back), Some(crate::Action::HistoryBack));
        assert_eq!(
            keymap.action_for(&forward),
            Some(crate::Action::HistoryForward)
        );
        assert_eq!(
            keymap.action_for(&favorites),
            Some(crate::Action::ShowFavorites)
        );
        assert_eq!(keymap.action_for(&info), Some(crate::Action::FileInfo));
        assert_eq!(
            keymap.action_for(&config_dialog),
            Some(crate::Action::ConfigDialog)
        );
        assert_eq!(keymap.action_for(&old_palette), None);
    }

    #[test]
    fn favorites_reject_empty_names_and_relative_paths() {
        let empty_name =
            parse_error("[favorites]\nentries = [{ name = \" \", path = \"/tmp\" }]\n");
        assert!(
            empty_name.contains("favorites.entries[0].name"),
            "message: {empty_name}"
        );

        let relative = parse_error("[favorites]\nentries = [{ name = \"Tmp\", path = \"tmp\" }]\n");
        assert!(
            relative.contains("favorites.entries[0].path"),
            "message: {relative}"
        );
        assert!(relative.contains("absolute path"), "message: {relative}");
    }

    #[test]
    fn favorites_reject_duplicate_names_and_empty_paths() {
        let duplicate = parse_error(
            "[favorites]\nentries = [{ name = \"A\", path = \"/tmp\" }, { name = \"A\", path = \"/var\" }]\n",
        );
        assert!(
            duplicate.contains("duplicate favorite"),
            "message: {duplicate}"
        );

        let empty_path = parse_error("[favorites]\nentries = [{ name = \"A\", path = \"\" }]\n");
        assert!(
            empty_path.contains("favorites.entries[0].path"),
            "message: {empty_path}"
        );
        assert!(
            empty_path.contains("must not be empty"),
            "message: {empty_path}"
        );
    }

    #[test]
    fn favorites_reject_control_characters_and_nul_paths() {
        let control_name =
            parse_error("[favorites]\nentries = [{ name = \"A\\u0001B\", path = \"/tmp\" }]\n");
        assert!(
            control_name.contains("control characters"),
            "message: {control_name}"
        );

        let nul_path =
            parse_error("[favorites]\nentries = [{ name = \"A\", path = \"/tmp/\\u0000x\" }]\n");
        assert!(nul_path.contains("NUL"), "message: {nul_path}");
    }

    #[test]
    fn quick_filter_conflict_is_reported_with_its_field() {
        let message = parse_error("[keybindings]\nquick_filter = \"Tab\"\n");

        assert!(
            message.contains("keybindings.quick_filter"),
            "message: {message}"
        );
        assert!(message.contains("already bound"), "message: {message}");
        assert!(message.contains("switch panel"), "message: {message}");
    }

    #[test]
    fn toggle_hidden_conflict_is_reported_with_its_field() {
        let message = parse_error("[keybindings]\ntoggle_hidden = \"Space\"\n");

        assert!(
            message.contains("keybindings.toggle_hidden"),
            "message: {message}"
        );
        assert!(message.contains("already bound"), "message: {message}");
        assert!(message.contains("toggle selection"), "message: {message}");
    }

    #[test]
    fn move_conflict_is_reported_with_its_field() {
        let message = parse_error("[keybindings]\nmove = \"Space\"\n");

        assert!(message.contains("keybindings.move"), "message: {message}");
        assert!(message.contains("already bound"), "message: {message}");
        assert!(message.contains("toggle selection"), "message: {message}");
    }

    #[test]
    fn delete_conflict_is_reported_with_its_field() {
        let message = parse_error("[keybindings]\ndelete = \"Space\"\n");

        assert!(message.contains("keybindings.delete"), "message: {message}");
        assert!(message.contains("already bound"), "message: {message}");
        assert!(message.contains("toggle selection"), "message: {message}");
    }

    #[test]
    fn link_conflicts_are_reported_with_their_fields() {
        let symlink = parse_error("[keybindings]\nsymlink = \"Space\"\n");
        assert!(
            symlink.contains("keybindings.symlink"),
            "message: {symlink}"
        );
        assert!(symlink.contains("already bound"), "message: {symlink}");
        assert!(symlink.contains("toggle selection"), "message: {symlink}");

        let hardlink = parse_error("[keybindings]\nhardlink = \"Space\"\n");
        assert!(
            hardlink.contains("keybindings.hardlink"),
            "message: {hardlink}"
        );
        assert!(hardlink.contains("already bound"), "message: {hardlink}");
    }

    #[test]
    fn default_chords_can_be_restated_in_configuration() {
        let config =
            parse("[keybindings]\ncommand_palette = \"Ctrl+P\"\ncreate_file = \"Ctrl+N\"\n");

        config
            .keymap()
            .expect("restating the default chords must not conflict");
    }

    #[test]
    fn serialization_roundtrip_preserves_values() {
        let config = parse("[general]\nshow_hidden = true\n\n[transfers]\nconcurrency = 5\n");
        let text = config
            .to_toml_string()
            .expect("configuration must serialize");

        assert_eq!(parse(&text), config);
    }
    #[test]
    fn search_section_parses_saved_filters_and_tools() {
        let config = parse(
            r#"
            [search]
            ripgrep = "rg"
            fd = "/usr/bin/fd"

            [[search.saved_filters]]
            name = "Big images"
            mode = "size"
            query = ">=1MiB"
            recursive = true

            [[search.saved_filters]]
            name = "Logs"
            mode = "extension"
            query = "log"
            include_hidden = true
            "#,
        );

        assert_eq!(config.search.ripgrep.as_deref(), Some("rg"));
        assert_eq!(config.search.fd.as_deref(), Some("/usr/bin/fd"));
        assert_eq!(config.search.saved_filters.len(), 2);
        assert_eq!(config.search.saved_filters[0].mode, SavedFilterMode::Size);
        assert!(config.search.saved_filters[0].recursive);
        assert_eq!(
            config.search.saved_filters[1].mode,
            SavedFilterMode::Extension
        );
        assert!(config.search.saved_filters[1].include_hidden);

        let text = config.to_toml_string().expect("serialize");
        assert_eq!(parse(&text), config);
    }

    #[test]
    fn saved_filters_reject_empty_duplicate_and_control_values() {
        let empty_name = parse_error(
            "[search]\nsaved_filters = [{ name = \"  \", mode = \"name\", query = \"a\" }]\n",
        );
        assert!(
            empty_name.contains("search.saved_filters[0].name"),
            "{empty_name}"
        );

        let duplicate = parse_error(
            "[search]\nsaved_filters = [{ name = \"A\", mode = \"name\", query = \"a\" }, { name = \"A\", mode = \"mask\", query = \"b\" }]\n",
        );
        assert!(duplicate.contains("duplicate saved filter"), "{duplicate}");

        let empty_query = parse_error(
            "[search]\nsaved_filters = [{ name = \"A\", mode = \"name\", query = \" \" }]\n",
        );
        assert!(
            empty_query.contains("search.saved_filters[0].query"),
            "{empty_query}"
        );

        let bad_tool = parse_error("[search]\nripgrep = \" \"\n");
        assert!(bad_tool.contains("search.ripgrep"), "{bad_tool}");
        let control = parse_error("[search]\nfd = \"f\\u0001d\"\n");
        assert!(control.contains("search.fd"), "{control}");
    }
}
