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
    /// User-defined external actions (feature 159).
    pub custom_actions: CustomActions,
    /// Additional context-menu bindings (feature 160).
    pub context_menus: ContextMenus,
    /// Explicit file associations overriding the system default (feature 161).
    pub associations: Associations,
    /// User-defined favorite directories (feature 013).
    pub favorites: Favorites,
    /// Transfer queue settings (concurrency for feature 187; queue itself is
    /// implemented in stage 7).
    pub transfers: Transfers,
    /// Search tool integration and saved filters (features 086, 088, 089).
    pub search: SearchConfig,
    /// Saved remote connection profiles (features 120, 123).
    pub connections: Connections,
}

impl Config {
    /// Parses and validates a configuration document.
    ///
    /// Every section is optional; the returned value always satisfies
    /// [`Config::validate`].
    pub fn from_toml_str(text: &str) -> Result<Self, ConfigError> {
        let value: toml::Value = toml::from_str(text).map_err(|error| ConfigError::Parse {
            message: error.to_string(),
        })?;
        reject_sensitive_connection_keys(&value)?;
        let config: Self =
            value
                .try_into()
                .map_err(|error: toml::de::Error| ConfigError::Parse {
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
        self.custom_actions.validate()?;
        self.context_menus.validate(&self.custom_actions)?;
        self.associations.validate(&self.custom_actions)?;
        self.favorites.validate()?;
        self.transfers.validate()?;
        self.search.validate()?;
        self.connections.validate()?;
        self.keymap()?;
        Ok(())
    }

    /// Looks up a configured custom action by its stable id (feature 159).
    #[must_use]
    pub fn custom_action(&self, id: &str) -> Option<&CustomAction> {
        self.custom_actions.find(id)
    }

    /// Resolves an explicit file association for `path` (feature 161).
    ///
    /// Returns `None` when no configured association matches, so callers keep
    /// the system MIME default through GIO.
    #[must_use]
    pub fn association_action_for_path(&self, path: &std::path::Path) -> Option<&CustomAction> {
        let extension = path.extension()?.to_str()?;
        let id = self.associations.action_for_extension(extension)?;
        self.custom_action(id)
    }

    /// Builds the keymap for the configured profile.
    ///
    /// Configured chords are applied on top of the mandatory minimum bindings;
    /// collisions and undeliverable chords are reported with the field name.
    pub fn keymap(&self) -> Result<Keymap, ConfigError> {
        let mut keymap = Keymap::for_profile(self.keybindings.profile);
        let defaults = Keybindings::default();
        let bindings = &self.keybindings;
        let entries: [(&str, &str, &str, Action); 49] = [
            (
                "keybindings.command_palette",
                &bindings.command_palette,
                &defaults.command_palette,
                Action::CommandPalette,
            ),
            (
                "keybindings.keyboard_help",
                &bindings.keyboard_help,
                &defaults.keyboard_help,
                Action::KeyboardHelp,
            ),
            (
                "keybindings.command_line",
                &bindings.command_line,
                &defaults.command_line,
                Action::CommandLine,
            ),
            (
                "keybindings.run_command_with_selection",
                &bindings.run_command_with_selection,
                &defaults.run_command_with_selection,
                Action::RunCommandWithSelection,
            ),
            (
                "keybindings.shell",
                &bindings.shell,
                &defaults.shell,
                Action::Shell,
            ),
            (
                "keybindings.bash",
                &bindings.bash,
                &defaults.bash,
                Action::Bash,
            ),
            ("keybindings.zsh", &bindings.zsh, &defaults.zsh, Action::Zsh),
            (
                "keybindings.terminal",
                &bindings.terminal,
                &defaults.terminal,
                Action::OpenTerminal,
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
                "keybindings.reload_config",
                &bindings.reload_config,
                &defaults.reload_config,
                Action::ReloadConfiguration,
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
            (
                "keybindings.show_connections",
                &bindings.show_connections,
                &defaults.show_connections,
                Action::ShowConnections,
            ),
            (
                "keybindings.copy_to_other_panel",
                &bindings.copy_to_other_panel,
                &defaults.copy_to_other_panel,
                Action::CopyToOtherPanel,
            ),
            (
                "keybindings.cancel_transfer",
                &bindings.cancel_transfer,
                &defaults.cancel_transfer,
                Action::CancelTransfer,
            ),
            (
                "keybindings.pause_transfer",
                &bindings.pause_transfer,
                &defaults.pause_transfer,
                Action::PauseTransfer,
            ),
            (
                "keybindings.resume_transfer",
                &bindings.resume_transfer,
                &defaults.resume_transfer,
                Action::ResumeTransfer,
            ),
            (
                "keybindings.synchronize_directories",
                &bindings.synchronize_directories,
                &defaults.synchronize_directories,
                Action::SynchronizeDirectories,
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
    /// Key chord opening keyboard shortcut help (feature 003).
    pub keyboard_help: String,
    /// Key chord opening the integrated command line (feature 165).
    pub command_line: String,
    /// Key chord running a command with marked or current paths (features 174–176).
    pub run_command_with_selection: String,
    /// Key chord switching to the configured shell (feature 169).
    pub shell: String,
    /// Key chord opening Bash (feature 170).
    pub bash: String,
    /// Key chord opening Zsh (feature 171).
    pub zsh: String,
    /// Key chord opening a terminal in the active directory (feature 173).
    pub terminal: String,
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
    /// Key chord reloading the TOML configuration while the application runs
    /// (feature 162).
    pub reload_config: String,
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
    /// Key chord opening saved remote connection profiles (features 120, 123).
    pub show_connections: String,
    /// Key chord copying the selected entry to the other panel
    /// (features 124, 128, 129).
    pub copy_to_other_panel: String,
    /// Key chord cancelling the running background transfer
    /// (features 128, 129).
    pub cancel_transfer: String,
    /// Key chord pausing the running background transfer (feature 185).
    pub pause_transfer: String,
    /// Key chord resuming the paused background transfer (feature 186).
    pub resume_transfer: String,
    /// Key chord opening the one-way directory synchronization plan
    /// (features 047, 189, 190).
    pub synchronize_directories: String,
}

impl Default for Keybindings {
    /// Defaults never rely on F1–F10 keys.
    fn default() -> Self {
        Self {
            profile: KeyProfile::Default,
            command_palette: "Ctrl+P".to_owned(),
            keyboard_help: "Ctrl+/".to_owned(),
            command_line: "Alt+Shift+L".to_owned(),
            run_command_with_selection: "Alt+Shift+F".to_owned(),
            shell: "Alt+Shift+H".to_owned(),
            bash: "Alt+Shift+B".to_owned(),
            zsh: "Alt+Shift+Z".to_owned(),
            terminal: "Alt+T".to_owned(),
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
            reload_config: "Alt+Shift+U".to_owned(),
            search: "Ctrl+S".to_owned(),
            quick_preview: "Alt+Q".to_owned(),
            extract_archive: "Ctrl+Shift+E".to_owned(),
            create_archive: "Ctrl+Shift+A".to_owned(),
            add_to_archive: "Alt+Shift+A".to_owned(),
            test_archive: "Alt+Shift+T".to_owned(),
            show_connections: "Alt+K".to_owned(),
            copy_to_other_panel: "Alt+Shift+D".to_owned(),
            cancel_transfer: "Alt+Shift+X".to_owned(),
            pause_transfer: "Alt+Shift+S".to_owned(),
            resume_transfer: "Alt+Shift+R".to_owned(),
            synchronize_directories: "Alt+Y".to_owned(),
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

/// External programs used only by explicit user actions (features 157,
/// 169–173).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct External {
    /// Editor invoked as program plus arguments; `{path}` is replaced by the
    /// selected file and is never interpreted by a shell.
    pub editor: Vec<String>,
    /// Optional interactive shell command (program plus arguments). When
    /// omitted, the user's `$SHELL` is used, falling back to `/bin/sh`.
    pub shell: Option<Vec<String>>,
    /// Command used by the explicit Bash action.
    pub bash: Vec<String>,
    /// Command used by the explicit Zsh action.
    pub zsh: Vec<String>,
    /// Terminal emulator started in the active panel directory.
    pub terminal: Vec<String>,
}

impl Default for External {
    fn default() -> Self {
        Self {
            editor: vec!["nano".to_owned(), PATH_PLACEHOLDER.to_owned()],
            shell: None,
            bash: vec!["bash".to_owned()],
            zsh: vec!["zsh".to_owned()],
            terminal: vec!["x-terminal-emulator".to_owned()],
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

        if let Some(shell) = &self.shell {
            validate_external_command("external.shell", shell)?;
        }
        validate_external_command("external.bash", &self.bash)?;
        validate_external_command("external.zsh", &self.zsh)?;
        validate_external_command("external.terminal", &self.terminal)?;
        let placeholders: usize = self
            .terminal
            .iter()
            .skip(1)
            .map(|argument| argument.matches(PATH_PLACEHOLDER).count())
            .sum();
        if placeholders > 1 {
            return Err(ConfigError::invalid(
                "external.terminal",
                format!("must contain {PATH_PLACEHOLDER} at most once"),
            ));
        }

        Ok(())
    }
}

/// Validates a configured program plus literal argument vector.
fn validate_external_command(field: &str, command: &[String]) -> Result<(), ConfigError> {
    let Some(program) = command.first() else {
        return Err(ConfigError::invalid(
            field,
            "must not be empty; expected a program and optional arguments",
        ));
    };
    if program.trim().is_empty() {
        return Err(ConfigError::invalid(
            format!("{field}[0]"),
            "must name a program",
        ));
    }
    if program
        .chars()
        .any(|character| character == '\0' || character.is_control())
    {
        return Err(ConfigError::invalid(
            format!("{field}[0]"),
            "must not contain control characters",
        ));
    }
    if program.contains(PATH_PLACEHOLDER) {
        return Err(ConfigError::invalid(
            format!("{field}[0]"),
            format!("must not contain the {PATH_PLACEHOLDER} placeholder"),
        ));
    }
    if command.iter().any(|argument| argument.contains('\0')) {
        return Err(ConfigError::invalid(
            field,
            "arguments must not contain NUL characters",
        ));
    }
    Ok(())
}

/// User-defined external actions (feature 159).
///
/// Each action is a program plus an argument list, never an implicit shell
/// string. The optional `{path}` placeholder is replaced by the exact selected
/// path bytes in at most one argument.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CustomActions {
    /// Configured actions in declaration order.
    pub entries: Vec<CustomAction>,
}

impl CustomActions {
    /// Finds an action by its unique id.
    #[must_use]
    pub fn find(&self, id: &str) -> Option<&CustomAction> {
        self.entries.iter().find(|action| action.id == id)
    }

    fn validate(&self) -> Result<(), ConfigError> {
        let mut ids = std::collections::BTreeSet::new();
        for (index, action) in self.entries.iter().enumerate() {
            let base = format!("custom_actions.entries[{index}]");
            if action.id.is_empty() {
                return Err(ConfigError::invalid(
                    format!("{base}.id"),
                    "must not be empty",
                ));
            }
            if !action.id.chars().all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
            }) {
                return Err(ConfigError::invalid(
                    format!("{base}.id"),
                    "must contain only ASCII letters, digits, '-', '_' or '.'",
                ));
            }
            if !ids.insert(action.id.as_str()) {
                return Err(ConfigError::invalid(
                    format!("{base}.id"),
                    format!("duplicate custom action \"{}\"", action.id),
                ));
            }
            if action.label.trim().is_empty() {
                return Err(ConfigError::invalid(
                    format!("{base}.label"),
                    "must not be empty",
                ));
            }
            if action.label.chars().any(char::is_control) {
                return Err(ConfigError::invalid(
                    format!("{base}.label"),
                    "must not contain control characters",
                ));
            }
            if action.program.trim().is_empty() {
                return Err(ConfigError::invalid(
                    format!("{base}.program"),
                    "must name a program",
                ));
            }
            if action.program.contains('\0') || action.program.chars().any(char::is_control) {
                return Err(ConfigError::invalid(
                    format!("{base}.program"),
                    "must not contain control characters",
                ));
            }
            if action.program.contains(PATH_PLACEHOLDER) {
                return Err(ConfigError::invalid(
                    format!("{base}.program"),
                    format!("must not contain the {PATH_PLACEHOLDER} placeholder; use it in args"),
                ));
            }
            for (argument_index, argument) in action.args.iter().enumerate() {
                if argument.contains('\0') || argument.chars().any(char::is_control) {
                    return Err(ConfigError::invalid(
                        format!("{base}.args[{argument_index}]"),
                        "must not contain control characters",
                    ));
                }
            }
            let placeholder_count: usize = action
                .args
                .iter()
                .map(|argument| argument.matches(PATH_PLACEHOLDER).count())
                .sum();
            if placeholder_count > 1 {
                return Err(ConfigError::invalid(
                    format!("{base}.args"),
                    format!(
                        "must contain {PATH_PLACEHOLDER} at most once (found {placeholder_count})"
                    ),
                ));
            }
        }
        Ok(())
    }
}

/// One custom action: program plus raw argument list (feature 159).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomAction {
    /// Stable identifier used by menus, associations and requests.
    pub id: String,
    /// Human-readable label shown in the palette and menus.
    pub label: String,
    /// Program to execute; never passed through a shell.
    pub program: String,
    /// Arguments; `{path}` is substituted with the exact path bytes at most once.
    #[serde(default)]
    pub args: Vec<String>,
}

/// Contexts a custom context-menu item can bind to (feature 160).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MenuContext {
    /// Any entry under the pointer (file or directory).
    Entry,
    /// A non-directory entry under the pointer.
    File,
    /// A directory entry under the pointer.
    Directory,
    /// Empty panel area without an entry under the pointer.
    Panel,
}

impl MenuContext {
    /// True when this context applies to the entry kind under the pointer.
    #[must_use]
    pub const fn applies_to_entry(self, is_directory: bool) -> bool {
        match self {
            Self::Entry => true,
            Self::File => !is_directory,
            Self::Directory => is_directory,
            Self::Panel => false,
        }
    }
}

/// Additional context-menu bindings (feature 160).
///
/// Configured items are appended to the built-in entry or panel menu, so
/// default controls and actions stay available unchanged.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ContextMenus {
    /// Additional menu items in declaration order.
    pub entries: Vec<ContextMenuItem>,
}

impl ContextMenus {
    fn validate(&self, actions: &CustomActions) -> Result<(), ConfigError> {
        let mut seen: Vec<(&str, MenuContext)> = Vec::new();
        for (index, entry) in self.entries.iter().enumerate() {
            let base = format!("context_menus.entries[{index}]");
            if actions.find(&entry.action).is_none() {
                return Err(ConfigError::invalid(
                    format!("{base}.action"),
                    format!("unknown custom action \"{}\"", entry.action),
                ));
            }
            if seen
                .iter()
                .any(|(action, context)| *action == entry.action && *context == entry.context)
            {
                return Err(ConfigError::invalid(
                    format!("{base}.action"),
                    format!(
                        "duplicate menu binding for action \"{}\" in context {:?}",
                        entry.action, entry.context
                    ),
                ));
            }
            seen.push((entry.action.as_str(), entry.context));
        }
        Ok(())
    }
}

/// One custom item appended to a context menu (feature 160).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextMenuItem {
    /// Id of the custom action to offer.
    pub action: String,
    /// Context in which the item is offered.
    pub context: MenuContext,
}

/// Explicit file associations (feature 161).
///
/// The system MIME association stays the default. An entry here explicitly
/// overrides it for the named file extension.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Associations {
    /// Extension-to-action overrides in declaration order.
    pub entries: Vec<FileAssociation>,
}

impl Associations {
    /// Returns the configured action id for an extension, ASCII-case-insensitively.
    #[must_use]
    pub fn action_for_extension(&self, extension: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|entry| entry.extension.eq_ignore_ascii_case(extension))
            .map(|entry| entry.action.as_str())
    }

    fn validate(&self, actions: &CustomActions) -> Result<(), ConfigError> {
        let mut seen = std::collections::BTreeSet::new();
        for (index, entry) in self.entries.iter().enumerate() {
            let base = format!("associations.entries[{index}]");
            if entry.extension.is_empty() {
                return Err(ConfigError::invalid(
                    format!("{base}.extension"),
                    "must not be empty",
                ));
            }
            if entry.extension.starts_with('.') {
                return Err(ConfigError::invalid(
                    format!("{base}.extension"),
                    "must not start with a dot; write the extension without '.'",
                ));
            }
            if entry.extension.contains('/')
                || entry.extension.contains('\\')
                || entry.extension.contains('.')
                || entry
                    .extension
                    .chars()
                    .any(|character| character.is_whitespace() || character.is_control())
            {
                return Err(ConfigError::invalid(
                    format!("{base}.extension"),
                    "must be a single extension without dots, path separators, whitespace or control characters",
                ));
            }
            if actions.find(&entry.action).is_none() {
                return Err(ConfigError::invalid(
                    format!("{base}.action"),
                    format!("unknown custom action \"{}\"", entry.action),
                ));
            }
            if !seen.insert(entry.extension.to_ascii_lowercase()) {
                return Err(ConfigError::invalid(
                    format!("{base}.extension"),
                    format!(
                        "duplicate association for extension \"{}\"",
                        entry.extension
                    ),
                ));
            }
        }
        Ok(())
    }
}

/// One explicit file-association override (feature 161).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileAssociation {
    /// File extension without a leading dot, for example `"md"`.
    pub extension: String,
    /// Id of the configured custom action to run instead of the system default.
    pub action: String,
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

/// Saved remote connection profiles (features 120, 123).
///
/// Passwords and tokens are never part of this schema. They are stored in the
/// system keyring through `rcommander-fs-remote`; a TOML document that puts a
/// password or token into a profile is rejected with the offending field path.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Connections {
    /// Connection profiles in configuration order.
    pub profiles: Vec<ConnectionProfile>,
}

impl Connections {
    /// Validates every profile and rejects duplicate names.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let mut names = std::collections::BTreeSet::new();
        for (index, profile) in self.profiles.iter().enumerate() {
            let base = format!("connections.profiles[{index}]");
            profile.validate_at(&base)?;
            if !names.insert(profile.name.as_str()) {
                return Err(ConfigError::invalid(
                    format!("{base}.name"),
                    format!("duplicate connection profile \"{}\"", profile.name),
                ));
            }
        }
        Ok(())
    }
}

/// Remote protocol of a saved connection profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionKind {
    /// Plain FTP (feature 108).
    Ftp,
    /// Explicit FTPS with verified TLS (feature 109).
    Ftps,
    /// SFTP with SSH host key verification (features 110, 112).
    Sftp,
    /// SMB/Samba (feature 113).
    Smb,
}

impl ConnectionKind {
    /// Default TCP port when the profile does not specify one.
    #[must_use]
    pub const fn default_port(self) -> u16 {
        match self {
            Self::Ftp | Self::Ftps => 21,
            Self::Sftp => 22,
            Self::Smb => 445,
        }
    }
}

/// SFTP authentication method stored in a profile (features 112, 121, 122).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProfileSftpAuth {
    /// Private key file on disk; encrypted keys must be unlocked in an agent.
    Key,
    /// Keys offered by the running ssh-agent through `SSH_AUTH_SOCK`.
    Agent,
}

/// One saved remote connection profile (feature 120).
///
/// The profile contains only non-secret connection parameters. Passwords for
/// FTP/FTPS/SMB are looked up in the system keyring by profile name, and SFTP
/// authenticates with a key file or the ssh-agent. Field-specific options are
/// validated against `kind`, so a typo or a TLS option on plain FTP is reported
/// with its exact field path instead of being silently ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionProfile {
    /// Unique non-empty profile name used as the keyring account.
    pub name: String,
    /// Remote protocol.
    pub kind: ConnectionKind,
    /// Server host name or address.
    pub host: String,
    /// TCP port; defaults to the protocol's standard port when omitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// Login user name.
    pub username: String,
    /// SMB share name (required for `kind = "smb"` only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<String>,
    /// SMB domain or workgroup (optional, `smb` only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    /// TLS server name override (`ftps` only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_server_name: Option<String>,
    /// Extra CA certificate PEM file for FTPS verification (`ftps` only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ca_cert_file: Option<String>,
    /// SFTP authentication method (required for `kind = "sftp"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<ProfileSftpAuth>,
    /// SFTP private key file (`auth = "key"` only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_file: Option<String>,
    /// Explicit SFTP `known_hosts` file (`sftp` only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_hosts_file: Option<String>,
    /// Explicit trust-on-first-use switch (`sftp` only; defaults to false).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trust_new_host_keys: Option<bool>,
}

impl ConnectionProfile {
    /// Effective TCP port, applying the protocol default when `port` is unset.
    #[must_use]
    pub fn effective_port(&self) -> u16 {
        self.port.unwrap_or_else(|| self.kind.default_port())
    }

    fn validate_at(&self, base: &str) -> Result<(), ConfigError> {
        if self.name.trim().is_empty() {
            return Err(ConfigError::invalid(
                format!("{base}.name"),
                "must not be empty",
            ));
        }
        if self.name.chars().any(char::is_control) {
            return Err(ConfigError::invalid(
                format!("{base}.name"),
                "must not contain control characters",
            ));
        }
        if self.host.trim().is_empty() {
            return Err(ConfigError::invalid(
                format!("{base}.host"),
                "must not be empty",
            ));
        }
        if self
            .host
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
        {
            return Err(ConfigError::invalid(
                format!("{base}.host"),
                "must not contain whitespace or control characters",
            ));
        }
        if self.username.trim().is_empty() {
            return Err(ConfigError::invalid(
                format!("{base}.username"),
                "must not be empty",
            ));
        }
        if self.username.chars().any(char::is_control) {
            return Err(ConfigError::invalid(
                format!("{base}.username"),
                "must not contain control characters",
            ));
        }
        if self.port == Some(0) {
            return Err(ConfigError::invalid(
                format!("{base}.port"),
                "must be between 1 and 65535",
            ));
        }

        match self.kind {
            ConnectionKind::Smb => self.validate_smb(base),
            ConnectionKind::Sftp => self.validate_sftp(base),
            ConnectionKind::Ftp => self.validate_ftp(base, false),
            ConnectionKind::Ftps => self.validate_ftp(base, true),
        }
    }

    fn validate_smb(&self, base: &str) -> Result<(), ConfigError> {
        let Some(share) = &self.share else {
            return Err(ConfigError::invalid(
                format!("{base}.share"),
                "must be set for an SMB profile",
            ));
        };
        if share.is_empty() {
            return Err(ConfigError::invalid(
                format!("{base}.share"),
                "must not be empty",
            ));
        }
        if share == "." || share == ".." {
            return Err(ConfigError::invalid(
                format!("{base}.share"),
                "must not be '.' or '..'",
            ));
        }
        if share.contains('/') || share.contains('\\') || share.chars().any(char::is_control) {
            return Err(ConfigError::invalid(
                format!("{base}.share"),
                "must not contain path separators or control characters",
            ));
        }
        if let Some(domain) = &self.domain {
            if domain.chars().any(char::is_control) {
                return Err(ConfigError::invalid(
                    format!("{base}.domain"),
                    "must not contain control characters",
                ));
            }
        }
        self.reject_set(
            base,
            &[
                ("tls_server_name", self.tls_server_name.is_some()),
                ("ca_cert_file", self.ca_cert_file.is_some()),
                ("auth", self.auth.is_some()),
                ("key_file", self.key_file.is_some()),
                ("known_hosts_file", self.known_hosts_file.is_some()),
                ("trust_new_host_keys", self.trust_new_host_keys.is_some()),
            ],
            "smb",
        )
    }

    fn validate_sftp(&self, base: &str) -> Result<(), ConfigError> {
        let Some(auth) = self.auth else {
            return Err(ConfigError::invalid(
                format!("{base}.auth"),
                "must be \"key\" or \"agent\" for an SFTP profile",
            ));
        };
        match auth {
            ProfileSftpAuth::Key => {
                let Some(key_file) = &self.key_file else {
                    return Err(ConfigError::invalid(
                        format!("{base}.key_file"),
                        "must be set when auth = \"key\"",
                    ));
                };
                validate_absolute_path(&format!("{base}.key_file"), key_file)?;
            }
            ProfileSftpAuth::Agent => {
                if self.key_file.is_some() {
                    return Err(ConfigError::invalid(
                        format!("{base}.key_file"),
                        "must not be set when auth = \"agent\"",
                    ));
                }
            }
        }
        if let Some(path) = &self.known_hosts_file {
            validate_absolute_path(&format!("{base}.known_hosts_file"), path)?;
        }
        self.reject_set(
            base,
            &[
                ("share", self.share.is_some()),
                ("domain", self.domain.is_some()),
                ("tls_server_name", self.tls_server_name.is_some()),
                ("ca_cert_file", self.ca_cert_file.is_some()),
            ],
            "sftp",
        )
    }

    fn validate_ftp(&self, base: &str, secure: bool) -> Result<(), ConfigError> {
        let kind = if secure { "ftps" } else { "ftp" };
        if secure {
            if let Some(server_name) = &self.tls_server_name {
                if server_name.trim().is_empty()
                    || server_name
                        .chars()
                        .any(|character| character.is_whitespace() || character.is_control())
                {
                    return Err(ConfigError::invalid(
                        format!("{base}.tls_server_name"),
                        "must not be empty or contain whitespace or control characters",
                    ));
                }
            }
            if let Some(path) = &self.ca_cert_file {
                validate_absolute_path(&format!("{base}.ca_cert_file"), path)?;
            }
        }
        self.reject_set(
            base,
            &[
                ("share", self.share.is_some()),
                ("domain", self.domain.is_some()),
                ("tls_server_name", !secure && self.tls_server_name.is_some()),
                ("ca_cert_file", !secure && self.ca_cert_file.is_some()),
                ("auth", self.auth.is_some()),
                ("key_file", self.key_file.is_some()),
                ("known_hosts_file", self.known_hosts_file.is_some()),
                ("trust_new_host_keys", self.trust_new_host_keys.is_some()),
            ],
            kind,
        )
    }

    fn reject_set(
        &self,
        base: &str,
        fields: &[(&str, bool)],
        kind: &str,
    ) -> Result<(), ConfigError> {
        if let Some((field, _)) = fields.iter().find(|(_, present)| *present) {
            return Err(ConfigError::invalid(
                format!("{base}.{field}"),
                format!("is only valid for matching protocol profiles, not {kind}"),
            ));
        }
        Ok(())
    }
}

fn validate_absolute_path(field: &str, value: &str) -> Result<(), ConfigError> {
    if value.is_empty() {
        return Err(ConfigError::invalid(field, "must not be empty"));
    }
    if value.chars().any(char::is_control) {
        return Err(ConfigError::invalid(
            field,
            "must not contain control characters",
        ));
    }
    if !std::path::Path::new(value).is_absolute() {
        return Err(ConfigError::invalid(field, "must be an absolute path"));
    }
    Ok(())
}

/// Rejects password/token keys inside connection profiles before serde
/// silently ignores them or a future field accidentally accepts them.
fn reject_sensitive_connection_keys(value: &toml::Value) -> Result<(), ConfigError> {
    if let Some(connections) = value.get("connections") {
        scan_sensitive_keys(connections, "connections")?;
    }
    Ok(())
}

fn scan_sensitive_keys(value: &toml::Value, path: &str) -> Result<(), ConfigError> {
    match value {
        toml::Value::Table(table) => {
            for (key, nested) in table {
                let field = format!("{path}.{key}");
                if is_sensitive_key(key) {
                    return Err(ConfigError::invalid(
                        field,
                        "passwords and tokens must not be stored in TOML; use the system keyring",
                    ));
                }
                scan_sensitive_keys(nested, &field)?;
            }
        }
        toml::Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                scan_sensitive_keys(item, &format!("{path}[{index}]"))?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn is_sensitive_key(key: &str) -> bool {
    let normalized: String = key
        .chars()
        .filter(|character| *character != '_' && *character != '-')
        .flat_map(char::to_lowercase)
        .collect();
    normalized.contains("password")
        || normalized.contains("passphrase")
        || normalized.contains("secret")
        || normalized.contains("token")
        || matches!(
            normalized.as_str(),
            "passwd" | "apikey" | "accesskey" | "privatekey" | "credentials"
        )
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
        assert_eq!(config.keybindings.run_command_with_selection, "Alt+Shift+F");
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
        let keymap = config.keymap().expect("default keymap is valid");
        assert!(keymap.bindings().iter().any(|binding| {
            binding.chord.to_string() == "Alt+Shift+F"
                && binding.action == Action::RunCommandWithSelection
        }));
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
        assert_eq!(config.external.shell, None);
        assert_eq!(config.external.bash, vec!["bash".to_owned()]);
        assert_eq!(config.external.zsh, vec!["zsh".to_owned()]);
        assert_eq!(
            config.external.terminal,
            vec!["x-terminal-emulator".to_owned()]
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
            shell = ["/bin/zsh", "-l"]
            bash = ["/usr/bin/bash", "--noprofile"]
            zsh = ["zsh", "-i"]
            terminal = ["x-terminal-emulator", "--working-directory"]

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
            config.external.shell,
            Some(vec!["/bin/zsh".to_owned(), "-l".to_owned()])
        );
        assert_eq!(
            config.external.bash,
            vec!["/usr/bin/bash".to_owned(), "--noprofile".to_owned()]
        );
        assert_eq!(config.external.zsh, vec!["zsh".to_owned(), "-i".to_owned()]);
        assert_eq!(
            config.external.terminal,
            vec![
                "x-terminal-emulator".to_owned(),
                "--working-directory".to_owned()
            ]
        );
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
    fn external_shell_commands_are_validated() {
        for (field, snippet) in [
            ("external.shell", "[external]\nshell = []\n"),
            ("external.shell[0]", "[external]\nshell = [\" \"]\n"),
            (
                "external.shell[0]",
                "[external]\nshell = [\"ba\\u0000sh\"]\n",
            ),
            ("external.bash", "[external]\nbash = []\n"),
            ("external.zsh", "[external]\nzsh = []\n"),
            ("external.terminal", "[external]\nterminal = []\n"),
            (
                "external.terminal",
                "[external]\nterminal = [\"term\", \"bad\\u0000arg\"]\n",
            ),
            (
                "external.terminal[0]",
                "[external]\nterminal = [\"{path}\"]\n",
            ),
            (
                "external.terminal",
                "[external]\nterminal = [\"term\", \"{path}\", \"{path}\"]\n",
            ),
        ] {
            let message = parse_error(snippet);
            assert!(
                message.contains(field),
                "field {field} missing in message: {message}"
            );
        }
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

    #[test]
    fn connection_profiles_parse_for_every_protocol_and_roundtrip() {
        let config = parse(
            r#"
            [[connections.profiles]]
            name = "plain-ftp"
            kind = "ftp"
            host = "ftp.example.test"
            username = "alice"

            [[connections.profiles]]
            name = "secure-ftp"
            kind = "ftps"
            host = "ftp.example.test"
            port = 2121
            username = "alice"
            tls_server_name = "ftp.example.test"
            ca_cert_file = "/etc/ssl/certs/custom.pem"

            [[connections.profiles]]
            name = "key-sftp"
            kind = "sftp"
            host = "sftp.example.test"
            username = "alice"
            auth = "key"
            key_file = "/home/test/.ssh/id_ed25519"
            known_hosts_file = "/home/test/.ssh/known_hosts"
            trust_new_host_keys = true

            [[connections.profiles]]
            name = "agent-sftp"
            kind = "sftp"
            host = "sftp.example.test"
            username = "alice"
            auth = "agent"

            [[connections.profiles]]
            name = "nas-smb"
            kind = "smb"
            host = "smb.example.test"
            port = 1445
            username = "alice"
            share = "Documents"
            domain = "WORKGROUP"
            "#,
        );

        assert_eq!(config.connections.profiles.len(), 5);
        assert_eq!(config.connections.profiles[0].effective_port(), 21);
        assert_eq!(config.connections.profiles[1].effective_port(), 2121);
        assert_eq!(config.connections.profiles[2].effective_port(), 22);
        assert_eq!(
            config.connections.profiles[2].auth,
            Some(ProfileSftpAuth::Key)
        );
        assert_eq!(
            config.connections.profiles[2].trust_new_host_keys,
            Some(true)
        );
        assert_eq!(
            config.connections.profiles[3].auth,
            Some(ProfileSftpAuth::Agent)
        );
        assert_eq!(config.connections.profiles[4].effective_port(), 1445);
        assert_eq!(
            config.connections.profiles[4].share.as_deref(),
            Some("Documents")
        );

        let text = config.to_toml_string().expect("serialize");
        for forbidden in ["password", "passphrase", "token", "secret"] {
            assert!(!text.contains(forbidden), "unexpected {forbidden}: {text}");
        }
        assert_eq!(parse(&text), config);
    }

    #[test]
    fn sensitive_keys_in_profiles_are_rejected_with_their_field_name() {
        let cases = [
            (
                "password",
                "[[connections.profiles]]\nname = \"nas\"\nkind = \"ftp\"\nhost = \"h\"\nusername = \"u\"\npassword = \"s3cret-value\"\n",
                "connections.profiles[0].password",
            ),
            (
                "passphrase",
                "[[connections.profiles]]\nname = \"nas\"\nkind = \"sftp\"\nhost = \"h\"\nusername = \"u\"\npassphrase = \"s3cret-value\"\n",
                "connections.profiles[0].passphrase",
            ),
            (
                "token",
                "[[connections.profiles]]\nname = \"nas\"\nkind = \"smb\"\nhost = \"h\"\nusername = \"u\"\nshare = \"s\"\ntoken = \"s3cret-value\"\n",
                "connections.profiles[0].token",
            ),
            (
                "nested secret",
                "[[connections.profiles]]\nname = \"nas\"\nkind = \"ftp\"\nhost = \"h\"\nusername = \"u\"\nextra = { client_secret = \"s3cret-value\" }\n",
                "connections.profiles[0].extra.client_secret",
            ),
        ];
        for (label, document, field) in cases {
            let message = parse_error(document);
            assert!(message.contains(field), "{label}: {message}");
            assert!(message.contains("keyring"), "{label}: {message}");
            assert!(!message.contains("s3cret-value"), "{label}: {message}");
        }

        let section_secret = parse_error("[connections]\npassword = \"s3cret-value\"\n");
        assert!(
            section_secret.contains("connections.password"),
            "{section_secret}"
        );
        assert!(!section_secret.contains("s3cret-value"), "{section_secret}");
    }

    #[test]
    fn invalid_profile_names_hosts_and_credentials_report_their_fields() {
        let base = "[[connections.profiles]]\nname = \"nas\"\nkind = \"ftp\"\nhost = \"ftp.example.test\"\nusername = \"alice\"\n";
        let empty_name = parse_error(&base.replace("name = \"nas\"", "name = \" \""));
        assert!(
            empty_name.contains("connections.profiles[0].name"),
            "{empty_name}"
        );
        let control_name = parse_error(&base.replace("name = \"nas\"", "name = \"a\\u0001b\""));
        assert!(
            control_name.contains("connections.profiles[0].name"),
            "{control_name}"
        );
        let empty_host = parse_error(&base.replace("host = \"ftp.example.test\"", "host = \"\""));
        assert!(
            empty_host.contains("connections.profiles[0].host"),
            "{empty_host}"
        );
        let spaced_host =
            parse_error(&base.replace("host = \"ftp.example.test\"", "host = \"bad host\""));
        assert!(
            spaced_host.contains("connections.profiles[0].host"),
            "{spaced_host}"
        );
        let empty_user = parse_error(&base.replace("username = \"alice\"", "username = \"\""));
        assert!(
            empty_user.contains("connections.profiles[0].username"),
            "{empty_user}"
        );
        let control_user =
            parse_error(&base.replace("username = \"alice\"", "username = \"a\\nb\""));
        assert!(
            control_user.contains("connections.profiles[0].username"),
            "{control_user}"
        );
        let zero_port = parse_error(&format!("{base}port = 0\n"));
        assert!(
            zero_port.contains("connections.profiles[0].port"),
            "{zero_port}"
        );

        let duplicate = parse_error(&format!(
            "{base}\n[[connections.profiles]]\nname = \"nas\"\nkind = \"ftp\"\nhost = \"h\"\nusername = \"u\"\n"
        ));
        assert!(
            duplicate.contains("connections.profiles[1].name"),
            "{duplicate}"
        );
        assert!(
            duplicate.contains("duplicate connection profile"),
            "{duplicate}"
        );
    }

    #[test]
    fn smb_profile_validation_names_share_domain_and_protocol_fields() {
        let smb = "[[connections.profiles]]\nname = \"nas\"\nkind = \"smb\"\nhost = \"h\"\nusername = \"u\"\n";
        let missing_share = parse_error(smb);
        assert!(
            missing_share.contains("connections.profiles[0].share"),
            "{missing_share}"
        );

        for share in ["", ".", "..", "a/b", "a\\\\b", "bad\\nshare"] {
            let document = format!("{smb}share = \"{share}\"\n");
            let message = parse_error(&document);
            assert!(
                message.contains("connections.profiles[0].share"),
                "share {share:?}: {message}"
            );
        }
        let bad_domain = parse_error(&format!(
            "{smb}share = \"Docs\"\ndomain = \"bad\\ndomain\"\n"
        ));
        assert!(
            bad_domain.contains("connections.profiles[0].domain"),
            "{bad_domain}"
        );

        let tls = parse_error(&format!(
            "{smb}share = \"Docs\"\ntls_server_name = \"smb.example.test\"\n"
        ));
        assert!(
            tls.contains("connections.profiles[0].tls_server_name"),
            "{tls}"
        );
        let auth = parse_error(&format!("{smb}share = \"Docs\"\nauth = \"agent\"\n"));
        assert!(auth.contains("connections.profiles[0].auth"), "{auth}");
    }

    #[test]
    fn sftp_profile_validation_requires_auth_and_absolute_paths() {
        let sftp = "[[connections.profiles]]\nname = \"nas\"\nkind = \"sftp\"\nhost = \"h\"\nusername = \"u\"\n";
        let missing_auth = parse_error(sftp);
        assert!(
            missing_auth.contains("connections.profiles[0].auth"),
            "{missing_auth}"
        );

        let missing_key = parse_error(&format!("{sftp}auth = \"key\"\n"));
        assert!(
            missing_key.contains("connections.profiles[0].key_file"),
            "{missing_key}"
        );

        let relative_key = parse_error(&format!(
            "{sftp}auth = \"key\"\nkey_file = \"id_ed25519\"\n"
        ));
        assert!(
            relative_key.contains("connections.profiles[0].key_file"),
            "{relative_key}"
        );
        assert!(relative_key.contains("absolute path"), "{relative_key}");

        let agent_key = parse_error(&format!(
            "{sftp}auth = \"agent\"\nkey_file = \"/tmp/key\"\n"
        ));
        assert!(
            agent_key.contains("connections.profiles[0].key_file"),
            "{agent_key}"
        );

        let relative_known_hosts = parse_error(&format!(
            "{sftp}auth = \"agent\"\nknown_hosts_file = \"known_hosts\"\n"
        ));
        assert!(
            relative_known_hosts.contains("connections.profiles[0].known_hosts_file"),
            "{relative_known_hosts}"
        );

        let share = parse_error(&format!("{sftp}auth = \"agent\"\nshare = \"Docs\"\n"));
        assert!(share.contains("connections.profiles[0].share"), "{share}");
    }

    #[test]
    fn ftp_profile_validation_rejects_tls_fields_and_bad_paths() {
        let ftp = "[[connections.profiles]]\nname = \"nas\"\nkind = \"ftp\"\nhost = \"h\"\nusername = \"u\"\n";
        let plain_tls = parse_error(&format!("{ftp}tls_server_name = \"ftp.example.test\"\n"));
        assert!(
            plain_tls.contains("connections.profiles[0].tls_server_name"),
            "{plain_tls}"
        );
        let plain_ca = parse_error(&format!("{ftp}ca_cert_file = \"/tmp/ca.pem\"\n"));
        assert!(
            plain_ca.contains("connections.profiles[0].ca_cert_file"),
            "{plain_ca}"
        );
        let plain_auth = parse_error(&format!("{ftp}auth = \"agent\"\n"));
        assert!(
            plain_auth.contains("connections.profiles[0].auth"),
            "{plain_auth}"
        );

        let ftps = ftp.replace("kind = \"ftp\"", "kind = \"ftps\"");
        let relative_ca = parse_error(&format!("{ftps}ca_cert_file = \"ca.pem\"\n"));
        assert!(
            relative_ca.contains("connections.profiles[0].ca_cert_file"),
            "{relative_ca}"
        );
        let bad_name = parse_error(&format!("{ftps}tls_server_name = \"bad name\"\n"));
        assert!(
            bad_name.contains("connections.profiles[0].tls_server_name"),
            "{bad_name}"
        );
    }

    #[test]
    fn custom_actions_menus_and_associations_parse_and_validate() {
        let config = parse(
            r#"
[[custom_actions.entries]]
id = "open-reader"
label = "Open in reader"
program = "/usr/bin/reader"
args = ["--new-window", "{path}"]

[[custom_actions.entries]]
id = "directory-runner"
label = "Run for directory"
program = "runner"
args = ["--dir"]

[[context_menus.entries]]
action = "open-reader"
context = "file"

[[context_menus.entries]]
action = "directory-runner"
context = "directory"

[[context_menus.entries]]
action = "directory-runner"
context = "panel"

[[associations.entries]]
extension = "TXT"
action = "open-reader"
"#,
        );

        assert_eq!(config.custom_actions.entries.len(), 2);
        assert_eq!(
            config.custom_action("open-reader").unwrap().program,
            "/usr/bin/reader"
        );
        assert_eq!(
            config.custom_actions.entries[0].args,
            vec!["--new-window", "{path}"]
        );
        assert_eq!(config.context_menus.entries.len(), 3);
        assert_eq!(
            config.associations.entries,
            vec![FileAssociation {
                extension: "TXT".to_owned(),
                action: "open-reader".to_owned(),
            }]
        );

        let action = config
            .association_action_for_path(std::path::Path::new("/tmp/notes.txt"))
            .expect("explicit association is case-insensitive");
        assert_eq!(action.id, "open-reader");
        assert!(
            config
                .association_action_for_path(std::path::Path::new("/tmp/notes.pdf"))
                .is_none(),
            "unconfigured extension keeps the system MIME default"
        );
        assert!(
            config
                .association_action_for_path(std::path::Path::new("/tmp/noext"))
                .is_none()
        );
    }

    #[test]
    fn custom_action_validation_rejects_invalid_definitions() {
        let base = "[[custom_actions.entries]]\nid = \"ok\"\nlabel = \"Ok\"\nprogram = \"tool\"\n";
        for (document, expected) in [
            (
                "[[custom_actions.entries]]\nid = \"\"\nlabel = \"Ok\"\nprogram = \"tool\"\n",
                "must not be empty",
            ),
            (
                "[[custom_actions.entries]]\nid = \"bad id\"\nlabel = \"Ok\"\nprogram = \"tool\"\n",
                "ASCII letters",
            ),
            (
                "[[custom_actions.entries]]\nid = \"ok\"\nlabel = \"  \"\nprogram = \"tool\"\n",
                "must not be empty",
            ),
            (
                "[[custom_actions.entries]]\nid = \"ok\"\nlabel = \"bad\\u0001label\"\nprogram = \"tool\"\n",
                "control characters",
            ),
            (
                "[[custom_actions.entries]]\nid = \"ok\"\nlabel = \"Ok\"\nprogram = \"  \"\n",
                "must name a program",
            ),
            (
                "[[custom_actions.entries]]\nid = \"ok\"\nlabel = \"Ok\"\nprogram = \"to\\u0000ol\"\n",
                "control characters",
            ),
            (
                "[[custom_actions.entries]]\nid = \"ok\"\nlabel = \"Ok\"\nprogram = \"tool\"\nargs = [\"{path}\", \"bad\\u0000arg\"]\n",
                "control characters",
            ),
            (
                "[[custom_actions.entries]]\nid = \"ok\"\nlabel = \"Ok\"\nprogram = \"tool\"\nargs = [\"{path}\", \"--x={path}\"]\n",
                "at most once",
            ),
            (
                "[[custom_actions.entries]]\nid = \"ok\"\nlabel = \"Ok\"\nprogram = \"{path}\"\n",
                "must not contain the {path} placeholder",
            ),
        ] {
            let message = parse_error(document);
            assert!(message.contains(expected), "{document}: {message}");
        }

        let duplicated = format!(
            "{base}\n[[custom_actions.entries]]\nid = \"ok\"\nlabel = \"Again\"\nprogram = \"tool\"\n"
        );
        let message = parse_error(&duplicated);
        assert!(message.contains("duplicate custom action"), "{message}");

        let extra = format!("{base}unknown = 1\n");
        assert!(parse_error(&extra).contains("unknown field"), "{extra}");
    }

    #[test]
    fn context_menu_validation_requires_known_actions_and_unique_bindings() {
        let action =
            "[[custom_actions.entries]]\nid = \"run\"\nlabel = \"Run\"\nprogram = \"tool\"\n";

        let unknown =
            parse_error("[[context_menus.entries]]\naction = \"missing\"\ncontext = \"entry\"\n");
        assert!(unknown.contains("unknown custom action"), "{unknown}");

        let duplicate = parse_error(&format!(
            "{action}\n[[context_menus.entries]]\naction = \"run\"\ncontext = \"file\"\n\n[[context_menus.entries]]\naction = \"run\"\ncontext = \"file\"\n"
        ));
        assert!(duplicate.contains("duplicate menu binding"), "{duplicate}");

        let same_action_other_context = parse(&format!(
            "{action}\n[[context_menus.entries]]\naction = \"run\"\ncontext = \"file\"\n\n[[context_menus.entries]]\naction = \"run\"\ncontext = \"directory\"\n"
        ));
        assert_eq!(same_action_other_context.context_menus.entries.len(), 2);

        let bad_context = parse_error(&format!(
            "{action}\n[[context_menus.entries]]\naction = \"run\"\ncontext = \"elsewhere\"\n"
        ));
        assert!(bad_context.contains("unknown variant"), "{bad_context}");
    }

    #[test]
    fn association_validation_rejects_bad_extensions_actions_and_duplicates() {
        let action =
            "[[custom_actions.entries]]\nid = \"run\"\nlabel = \"Run\"\nprogram = \"tool\"\n";

        let unknown =
            parse_error("[[associations.entries]]\nextension = \"txt\"\naction = \"missing\"\n");
        assert!(unknown.contains("unknown custom action"), "{unknown}");

        for extension in [
            "",
            ".txt",
            "tar.gz",
            "a/b",
            "a\\\\b",
            "bad ext",
            "bad\\u0000ext",
        ] {
            let document = format!(
                "{action}[[associations.entries]]\nextension = \"{extension}\"\naction = \"run\"\n"
            );
            let message = parse_error(&document);
            assert!(
                message.contains("associations.entries[0].extension"),
                "extension {extension:?}: {message}"
            );
        }

        let duplicate = parse_error(&format!(
            "{action}[[associations.entries]]\nextension = \"txt\"\naction = \"run\"\n\n[[associations.entries]]\nextension = \"TXT\"\naction = \"run\"\n"
        ));
        assert!(duplicate.contains("duplicate association"), "{duplicate}");
    }
}
