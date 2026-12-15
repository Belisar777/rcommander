//! Configuration dialog model (feature 164).
//!
//! The dialog edits a working copy of [`Config`] for the current session. It
//! performs no file I/O: committed changes affect the running application only
//! and the configuration file is left untouched. Every change is validated
//! against the same rules as the configuration loader before it is offered as
//! a preview, so an invalid combination (for example switching to the default
//! key profile while a function key is bound) is rejected with the field name
//! and the previous value stays in effect.
//!
//! Editable settings cover the options represented in the runnable shell:
//! hidden files, deletion confirmation, sort key, optional size/date columns
//! and the key profile. Individual key chords, the external editor, favorite
//! entries and transfer concurrency remain managed in the TOML file in this
//! stage. See ADR-021.

use rcommander_config::{Column, Config, KeyProfile, SortKey};

/// Setting selected in the configuration dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigField {
    /// `general.show_hidden`.
    ShowHidden,
    /// `general.confirm_delete`.
    ConfirmDelete,
    /// `panels.sort_by`.
    SortBy,
    /// `panels.columns` contains `size`.
    SizeColumn,
    /// `panels.columns` contains `date`.
    DateColumn,
    /// `keybindings.profile`.
    KeyProfile,
}

/// All settings in display order.
pub const FIELDS: [ConfigField; 6] = [
    ConfigField::ShowHidden,
    ConfigField::ConfirmDelete,
    ConfigField::SortBy,
    ConfigField::SizeColumn,
    ConfigField::DateColumn,
    ConfigField::KeyProfile,
];

impl ConfigField {
    /// Human-readable row label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ShowHidden => "Show hidden files",
            Self::ConfirmDelete => "Confirm delete",
            Self::SortBy => "Sort by",
            Self::SizeColumn => "Size column",
            Self::DateColumn => "Date column",
            Self::KeyProfile => "Key profile",
        }
    }

    /// Current value of the setting in `config`.
    #[must_use]
    pub fn current_value(self, config: &Config) -> String {
        match self {
            Self::ShowHidden => yes_no(config.general.show_hidden),
            Self::ConfirmDelete => yes_no(config.general.confirm_delete),
            Self::SortBy => config.panels.sort_by.label().to_owned(),
            Self::SizeColumn => yes_no(config.panels.columns.contains(&Column::Size)),
            Self::DateColumn => yes_no(config.panels.columns.contains(&Column::Date)),
            Self::KeyProfile => config.keybindings.profile.name().to_owned(),
        }
    }
}

fn yes_no(value: bool) -> String {
    if value { "yes" } else { "no" }.to_owned()
}

/// One rendered row of the configuration dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigRow {
    /// Editable setting behind the row.
    pub field: ConfigField,
    /// Row label.
    pub label: &'static str,
    /// Current value of the working configuration.
    pub value: String,
}

/// Editing direction for a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeDirection {
    /// Decrease or cycle backwards.
    Backward,
    /// Increase or cycle forwards.
    Forward,
}

/// State of the modal configuration dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigDialog {
    working: Config,
    cursor: usize,
    error: Option<String>,
}

impl ConfigDialog {
    /// Creates a dialog over a working copy of `config`.
    #[must_use]
    pub fn new(config: Config) -> Self {
        Self {
            working: config,
            cursor: 0,
            error: None,
        }
    }

    /// Current working configuration (including uncommitted preview changes).
    #[must_use]
    pub fn working(&self) -> &Config {
        &self.working
    }

    /// Consumes the dialog and returns the working configuration.
    #[must_use]
    pub fn into_working(self) -> Config {
        self.working
    }

    /// Selected row index.
    #[must_use]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Last validation error shown inside the dialog.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Sets an error message, used when the caller cannot apply a preview.
    pub fn set_error(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
    }

    /// Rows in display order with their current working values.
    #[must_use]
    pub fn rows(&self) -> Vec<ConfigRow> {
        FIELDS
            .iter()
            .map(|field| ConfigRow {
                field: *field,
                label: field.label(),
                value: field.current_value(&self.working),
            })
            .collect()
    }

    /// Moves the selection up one row.
    pub fn move_up(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
        self.error = None;
    }

    /// Moves the selection down one row.
    pub fn move_down(&mut self) {
        let last = FIELDS.len().saturating_sub(1);
        self.cursor = self.cursor.saturating_add(1).min(last);
        self.error = None;
    }

    /// Moves the selection to the first row.
    pub fn move_home(&mut self) {
        self.cursor = 0;
        self.error = None;
    }

    /// Moves the selection to the last row.
    pub fn move_end(&mut self) {
        self.cursor = FIELDS.len().saturating_sub(1);
        self.error = None;
    }

    /// Changes the selected setting and validates the whole configuration.
    ///
    /// Returns `true` when the working copy changed. On a validation error the
    /// previous value stays in the working copy, the error is stored in
    /// [`ConfigDialog::error`] and `false` is returned.
    pub fn change(&mut self, direction: ChangeDirection) -> bool {
        let Some(field) = FIELDS.get(self.cursor).copied() else {
            return false;
        };

        let mut candidate = self.working.clone();
        match field {
            ConfigField::ShowHidden => {
                candidate.general.show_hidden = !candidate.general.show_hidden;
            }
            ConfigField::ConfirmDelete => {
                candidate.general.confirm_delete = !candidate.general.confirm_delete;
            }
            ConfigField::SortBy => {
                candidate.panels.sort_by = match direction {
                    ChangeDirection::Backward => previous_sort(candidate.panels.sort_by),
                    ChangeDirection::Forward => candidate.panels.sort_by.next(),
                };
            }
            ConfigField::SizeColumn => {
                let enabled = !candidate.panels.columns.contains(&Column::Size);
                set_column(&mut candidate, Column::Size, enabled);
            }
            ConfigField::DateColumn => {
                let enabled = !candidate.panels.columns.contains(&Column::Date);
                set_column(&mut candidate, Column::Date, enabled);
            }
            ConfigField::KeyProfile => {
                candidate.keybindings.profile = match candidate.keybindings.profile {
                    KeyProfile::Default => KeyProfile::Mc,
                    KeyProfile::Mc => KeyProfile::Default,
                };
            }
        }

        if let Err(error) = candidate.validate() {
            self.error = Some(error.to_string());
            return false;
        }

        self.working = candidate;
        self.error = None;
        true
    }
}

fn previous_sort(key: SortKey) -> SortKey {
    match key {
        SortKey::Name => SortKey::Extension,
        SortKey::Size => SortKey::Name,
        SortKey::Date => SortKey::Size,
        SortKey::Extension => SortKey::Date,
    }
}

fn set_column(config: &mut Config, column: Column, enabled: bool) {
    let has_name = config.panels.columns.contains(&Column::Name);
    let has_size = config.panels.columns.contains(&Column::Size);
    let has_date = config.panels.columns.contains(&Column::Date);

    let (size, date) = match column {
        Column::Name => return,
        Column::Size => (enabled, has_date),
        Column::Date => (has_size, enabled),
    };

    let mut columns = Vec::new();
    if has_name {
        columns.push(Column::Name);
    }
    if size {
        columns.push(Column::Size);
    }
    if date {
        columns.push(Column::Date);
    }
    config.panels.columns = columns;
}

#[cfg(test)]
mod tests {
    use rcommander_config::Config;

    use super::*;

    fn config_from(text: &str) -> Config {
        Config::from_toml_str(text).expect("test configuration must be valid")
    }

    #[test]
    fn default_rows_show_the_working_values() {
        let dialog = ConfigDialog::new(Config::default());
        let rows = dialog.rows();

        assert_eq!(rows.len(), FIELDS.len());
        assert_eq!(rows[0].label, "Show hidden files");
        assert_eq!(rows[0].value, "no");
        assert_eq!(rows[1].value, "yes");
        assert_eq!(rows[2].value, "name");
        assert_eq!(rows[3].value, "no");
        assert_eq!(rows[4].value, "no");
        assert_eq!(rows[5].value, "default");
        assert_eq!(dialog.cursor(), 0);
        assert!(dialog.error().is_none());
    }

    #[test]
    fn navigation_clamps_and_clears_errors() {
        let mut dialog = ConfigDialog::new(Config::default());
        dialog.set_error("previous error");
        dialog.move_up();
        assert_eq!(dialog.cursor(), 0);
        assert!(dialog.error().is_none());

        dialog.move_end();
        assert_eq!(dialog.cursor(), FIELDS.len() - 1);
        dialog.move_down();
        assert_eq!(dialog.cursor(), FIELDS.len() - 1);
        dialog.move_home();
        assert_eq!(dialog.cursor(), 0);
    }

    #[test]
    fn booleans_toggle_and_sort_cycles_both_ways() {
        let mut dialog = ConfigDialog::new(Config::default());

        assert!(dialog.change(ChangeDirection::Forward));
        assert!(dialog.working().general.show_hidden);
        assert!(dialog.change(ChangeDirection::Backward));
        assert!(!dialog.working().general.show_hidden);

        dialog.move_down();
        assert!(dialog.change(ChangeDirection::Forward));
        assert!(!dialog.working().general.confirm_delete);

        dialog.move_down();
        assert!(dialog.change(ChangeDirection::Forward));
        assert_eq!(dialog.working().panels.sort_by, SortKey::Size);
        assert!(dialog.change(ChangeDirection::Backward));
        assert_eq!(dialog.working().panels.sort_by, SortKey::Name);
        assert!(dialog.change(ChangeDirection::Backward));
        assert_eq!(dialog.working().panels.sort_by, SortKey::Extension);
    }

    #[test]
    fn optional_columns_toggle_in_canonical_order() {
        let mut dialog = ConfigDialog::new(Config::default());
        dialog.move_down();
        dialog.move_down();
        dialog.move_down();
        assert_eq!(dialog.cursor(), 3, "size column");

        assert!(dialog.change(ChangeDirection::Forward));
        assert_eq!(
            dialog.working().panels.columns,
            vec![Column::Name, Column::Size]
        );
        dialog.move_down();
        assert!(dialog.change(ChangeDirection::Forward));
        assert_eq!(
            dialog.working().panels.columns,
            vec![Column::Name, Column::Size, Column::Date]
        );
        dialog.move_up();
        assert!(dialog.change(ChangeDirection::Forward));
        assert_eq!(
            dialog.working().panels.columns,
            vec![Column::Name, Column::Date]
        );
        dialog.move_down();
        assert!(dialog.change(ChangeDirection::Forward));
        assert_eq!(dialog.working().panels.columns, vec![Column::Name]);
    }

    #[test]
    fn key_profile_cycles_between_default_and_mc() {
        let mut dialog = ConfigDialog::new(Config::default());
        dialog.move_end();

        assert!(dialog.change(ChangeDirection::Forward));
        assert_eq!(dialog.working().keybindings.profile, KeyProfile::Mc);
        assert!(dialog.change(ChangeDirection::Backward));
        assert_eq!(dialog.working().keybindings.profile, KeyProfile::Default);
    }

    #[test]
    fn invalid_profile_switch_is_rejected_and_keeps_previous_value() {
        let config = config_from("[keybindings]\nprofile = \"mc\"\ntoggle_hidden = \"F1\"\n");
        let mut dialog = ConfigDialog::new(config);
        dialog.move_end();

        assert!(!dialog.change(ChangeDirection::Forward));
        let error = dialog.error().expect("error is shown");
        assert!(
            error.contains("keybindings.toggle_hidden"),
            "error: {error}"
        );
        assert_eq!(dialog.working().keybindings.profile, KeyProfile::Mc);
        assert_eq!(dialog.rows()[FIELDS.len() - 1].value, "mc");
    }
}
