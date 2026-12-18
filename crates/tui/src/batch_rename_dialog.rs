//! Batch rename dialog: ordered rules with a live old → new preview
//! (features 051–057, 059–065, 070, 072).
//!
//! The dialog is pure state: it validates and previews through
//! `rcommander-rename` and never touches the filesystem. The event loop
//! executes the confirmed plan through the backend.

use std::ffi::OsString;
use std::path::Path;

use rcommander_rename::{Candidate, PlanError, RenamePlan, Rule, build_plan};

use crate::input::BatchRenameInput;

/// Parameterless or parameterized rule offered by the add-rule menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleKind {
    /// Add text before the stem.
    Prefix,
    /// Add text after the stem.
    Suffix,
    /// Replace the stem with a zero-padded number.
    Number,
    /// Replace a substring.
    Replace,
    /// Remove a substring.
    Remove,
    /// Uppercase the name.
    Uppercase,
    /// Lowercase the name.
    Lowercase,
    /// Strip diacritics.
    StripDiacritics,
    /// Replace spaces with hyphens.
    SpacesToHyphens,
    /// Remove control and unsafe characters.
    RemoveUndesirable,
    /// Change the extension.
    ChangeExtension,
    /// Prepend the modification date.
    Date,
}

impl RuleKind {
    /// All kinds in menu order.
    pub const ALL: [Self; 12] = [
        Self::Prefix,
        Self::Suffix,
        Self::Number,
        Self::Replace,
        Self::Remove,
        Self::Uppercase,
        Self::Lowercase,
        Self::StripDiacritics,
        Self::SpacesToHyphens,
        Self::RemoveUndesirable,
        Self::ChangeExtension,
        Self::Date,
    ];

    /// Human-readable menu label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Prefix => "prefix",
            Self::Suffix => "suffix",
            Self::Number => "number",
            Self::Replace => "replace substring",
            Self::Remove => "remove substring",
            Self::Uppercase => "uppercase",
            Self::Lowercase => "lowercase",
            Self::StripDiacritics => "strip diacritics",
            Self::SpacesToHyphens => "spaces to hyphens",
            Self::RemoveUndesirable => "remove undesirable characters",
            Self::ChangeExtension => "change extension",
            Self::Date => "date from modification time",
        }
    }

    /// True when choosing the kind requires typing parameters.
    #[must_use]
    pub const fn requires_input(self) -> bool {
        !matches!(
            self,
            Self::Uppercase
                | Self::Lowercase
                | Self::StripDiacritics
                | Self::SpacesToHyphens
                | Self::RemoveUndesirable
        )
    }

    /// Prompt shown while parameters are entered.
    #[must_use]
    pub const fn prompt(self) -> &'static str {
        match self {
            Self::Prefix => "New prefix:",
            Self::Suffix => "New suffix:",
            Self::Number => "Number start,width (e.g. 1,3):",
            Self::Replace => "Replace substring as old=>new:",
            Self::Remove => "Substring to remove:",
            Self::ChangeExtension => "New extension (empty removes):",
            Self::Date => "Date format (UTC; %Y %m %d %H %M %S %%):",
            Self::Uppercase => "Uppercase",
            Self::Lowercase => "Lowercase",
            Self::StripDiacritics => "Strip diacritics",
            Self::SpacesToHyphens => "Spaces to hyphens",
            Self::RemoveUndesirable => "Remove undesirable characters",
        }
    }

    /// Parses the parameter text into a validated rule.
    pub fn parse(self, text: &str) -> Result<Rule, String> {
        let rule = match self {
            Self::Prefix => Rule::Prefix(text.to_owned()),
            Self::Suffix => Rule::Suffix(text.to_owned()),
            Self::Number => {
                let Some((start, width)) = text.split_once(',') else {
                    return Err("Expected start,width, for example 1,3.".to_owned());
                };
                let start: u64 = start
                    .trim()
                    .parse()
                    .map_err(|_| "Start must be a non-negative integer.".to_owned())?;
                let width: usize = width
                    .trim()
                    .parse()
                    .map_err(|_| "Width must be a non-negative integer.".to_owned())?;
                Rule::Number { start, width }
            }
            Self::Replace => {
                let Some((from, to)) = text.split_once("=>") else {
                    return Err("Expected old=>new, for example a _.".to_owned());
                };
                Rule::Replace {
                    from: from.to_owned(),
                    to: to.to_owned(),
                }
            }
            Self::Remove => Rule::Remove(text.to_owned()),
            Self::Uppercase => Rule::Uppercase,
            Self::Lowercase => Rule::Lowercase,
            Self::StripDiacritics => Rule::StripDiacritics,
            Self::SpacesToHyphens => Rule::SpacesToHyphens,
            Self::RemoveUndesirable => Rule::RemoveUndesirable,
            Self::ChangeExtension => Rule::ChangeExtension(text.to_owned()),
            Self::Date => Rule::Date {
                format: text.to_owned(),
            },
        };
        rule.validate().map_err(|error| error.to_string())?;
        Ok(rule)
    }

    /// Kind and editable parameter text for an existing rule.
    fn describe(rule: &Rule) -> Option<(Self, String)> {
        match rule {
            Rule::Prefix(text) => Some((Self::Prefix, text.clone())),
            Rule::Suffix(text) => Some((Self::Suffix, text.clone())),
            Rule::Number { start, width } => Some((Self::Number, format!("{start},{width}"))),
            Rule::Replace { from, to } => Some((Self::Replace, format!("{from}=>{to}"))),
            Rule::Remove(text) => Some((Self::Remove, text.clone())),
            Rule::Uppercase => None,
            Rule::Lowercase => None,
            Rule::StripDiacritics => None,
            Rule::SpacesToHyphens => None,
            Rule::RemoveUndesirable => None,
            Rule::ChangeExtension(extension) => Some((Self::ChangeExtension, extension.clone())),
            Rule::Date { format } => Some((Self::Date, format.clone())),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ParamPurpose {
    Add,
    Edit(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Mode {
    List,
    RuleMenu {
        cursor: usize,
    },
    Param {
        purpose: ParamPurpose,
        kind: RuleKind,
        input: String,
    },
}

/// Interactive state of the batch rename dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchRenameDialog {
    directory: std::path::PathBuf,
    candidates: Vec<Candidate>,
    existing: Vec<OsString>,
    rules: Vec<Rule>,
    selected: usize,
    mode: Mode,
    error: Option<String>,
}

impl BatchRenameDialog {
    /// Creates a dialog for `candidates` inside `directory`.
    ///
    /// `existing` lists every name currently in the directory so collision
    /// checks match the filesystem state the panel showed.
    #[must_use]
    pub fn new(
        directory: std::path::PathBuf,
        candidates: Vec<Candidate>,
        existing: Vec<OsString>,
    ) -> Self {
        Self {
            directory,
            candidates,
            existing,
            rules: Vec::new(),
            selected: 0,
            mode: Mode::List,
            error: None,
        }
    }

    /// Directory whose entries will be renamed.
    #[must_use]
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// Configured rules in execution order.
    #[must_use]
    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }

    /// Selected rule index in the list.
    #[must_use]
    pub const fn selected(&self) -> usize {
        self.selected
    }

    /// Number of candidates offered to the batch.
    #[must_use]
    pub fn candidate_count(&self) -> usize {
        self.candidates.len()
    }

    /// Last validation or parameter error.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// True while the add-rule menu or a parameter prompt owns the keyboard.
    #[must_use]
    pub fn is_list_mode(&self) -> bool {
        matches!(self.mode, Mode::List)
    }

    /// True while the add-rule menu is open.
    #[must_use]
    pub fn menu_open(&self) -> bool {
        matches!(self.mode, Mode::RuleMenu { .. })
    }

    /// Cursor inside the add-rule menu when open.
    #[must_use]
    pub fn menu_cursor(&self) -> usize {
        match self.mode {
            Mode::RuleMenu { cursor } => cursor,
            _ => 0,
        }
    }

    /// Prompt text while parameters are being edited.
    #[must_use]
    pub fn prompt(&self) -> Option<&'static str> {
        match self.mode {
            Mode::Param { kind, .. } => Some(kind.prompt()),
            _ => None,
        }
    }

    /// Current parameter input while editing.
    #[must_use]
    pub fn input(&self) -> Option<&str> {
        match &self.mode {
            Mode::Param { input, .. } => Some(input),
            _ => None,
        }
    }

    /// Computes the live preview and validates collisions.
    pub fn preview(&self) -> Result<RenamePlan, PlanError> {
        build_plan(&self.candidates, &self.existing, &self.rules)
    }

    /// Validates and confirms the dialog, returning the executable plan.
    ///
    /// An invalid plan, missing rules or an unchanged batch keeps the dialog
    /// open and stores the reason in [`Self::error`].
    pub fn confirm_plan(&mut self) -> Result<RenamePlan, String> {
        if self.rules.is_empty() {
            let message = "No rules are defined.".to_owned();
            self.error = Some(message.clone());
            return Err(message);
        }
        let plan = match self.preview() {
            Ok(plan) => plan,
            Err(error) => {
                let message = error.to_string();
                self.error = Some(message.clone());
                return Err(message);
            }
        };
        if !plan.has_changes() {
            let message = "No names would change.".to_owned();
            self.error = Some(message.clone());
            return Err(message);
        }
        self.error = None;
        Ok(plan)
    }

    /// Applies one dialog keystroke.
    pub fn handle_input(&mut self, input: BatchRenameInput) {
        match self.mode.clone() {
            Mode::RuleMenu { cursor } => self.handle_menu_input(input, cursor),
            Mode::Param {
                purpose,
                kind,
                input: text,
            } => self.handle_param_input(input, purpose, kind, text),
            Mode::List => self.handle_list_input(input),
        }
    }

    fn handle_menu_input(&mut self, input: BatchRenameInput, cursor: usize) {
        let last = RuleKind::ALL.len().saturating_sub(1);
        match input {
            BatchRenameInput::Up => {
                self.mode = Mode::RuleMenu {
                    cursor: cursor.saturating_sub(1),
                };
            }
            BatchRenameInput::Down => {
                self.mode = Mode::RuleMenu {
                    cursor: cursor.saturating_add(1).min(last),
                };
            }
            BatchRenameInput::Confirm => {
                let kind = RuleKind::ALL[cursor.min(last)];
                if kind.requires_input() {
                    self.mode = Mode::Param {
                        purpose: ParamPurpose::Add,
                        kind,
                        input: String::new(),
                    };
                } else {
                    self.rules.push(match kind {
                        RuleKind::Uppercase => Rule::Uppercase,
                        RuleKind::Lowercase => Rule::Lowercase,
                        RuleKind::StripDiacritics => Rule::StripDiacritics,
                        RuleKind::SpacesToHyphens => Rule::SpacesToHyphens,
                        RuleKind::RemoveUndesirable => Rule::RemoveUndesirable,
                        _ => unreachable!("only parameterless kinds reach this branch"),
                    });
                    self.selected = self.rules.len().saturating_sub(1);
                    self.mode = Mode::List;
                    self.error = None;
                }
            }
            BatchRenameInput::Cancel => {
                self.mode = Mode::List;
                self.error = None;
            }
            BatchRenameInput::Char(_) | BatchRenameInput::Backspace | BatchRenameInput::Delete => {}
        }
    }

    fn handle_param_input(
        &mut self,
        input: BatchRenameInput,
        purpose: ParamPurpose,
        kind: RuleKind,
        mut text: String,
    ) {
        match input {
            BatchRenameInput::Char(character) => {
                if !character.is_control() {
                    text.push(character);
                    self.mode = Mode::Param {
                        purpose,
                        kind,
                        input: text,
                    };
                    self.error = None;
                }
            }
            BatchRenameInput::Backspace => {
                text.pop();
                self.mode = Mode::Param {
                    purpose,
                    kind,
                    input: text,
                };
                self.error = None;
            }
            BatchRenameInput::Confirm => match kind.parse(&text) {
                Ok(rule) => {
                    match purpose {
                        ParamPurpose::Add => {
                            self.rules.push(rule);
                            self.selected = self.rules.len().saturating_sub(1);
                        }
                        ParamPurpose::Edit(index) => {
                            if let Some(slot) = self.rules.get_mut(index) {
                                *slot = rule;
                                self.selected = index.min(self.rules.len().saturating_sub(1));
                            }
                        }
                    }
                    self.mode = Mode::List;
                    self.error = None;
                }
                Err(message) => {
                    self.error = Some(message);
                    self.mode = Mode::Param {
                        purpose,
                        kind,
                        input: text,
                    };
                }
            },
            BatchRenameInput::Cancel => {
                self.mode = Mode::List;
                self.error = None;
            }
            BatchRenameInput::Up | BatchRenameInput::Down | BatchRenameInput::Delete => {}
        }
    }

    fn handle_list_input(&mut self, input: BatchRenameInput) {
        match input {
            BatchRenameInput::Up => {
                self.selected = self.selected.saturating_sub(1);
                self.error = None;
            }
            BatchRenameInput::Down => {
                let last = self.rules.len().saturating_sub(1);
                self.selected = self.selected.saturating_add(1).min(last);
                self.error = None;
            }
            BatchRenameInput::Delete => self.remove_selected(),
            BatchRenameInput::Char(character) => match character.to_ascii_lowercase() {
                'a' => {
                    self.mode = Mode::RuleMenu { cursor: 0 };
                    self.error = None;
                }
                'e' => self.edit_selected(),
                'd' => self.remove_selected(),
                'u' => self.move_selected(-1),
                'j' => self.move_selected(1),
                _ => {
                    self.error = Some("Unknown key. Use a, e, d, u/j, Enter or Esc.".to_owned());
                }
            },
            BatchRenameInput::Confirm | BatchRenameInput::Cancel | BatchRenameInput::Backspace => {}
        }
    }

    fn remove_selected(&mut self) {
        if self.selected < self.rules.len() {
            self.rules.remove(self.selected);
            self.selected = self.selected.min(self.rules.len().saturating_sub(1));
            self.error = None;
        }
    }

    fn edit_selected(&mut self) {
        let Some(rule) = self.rules.get(self.selected) else {
            self.error = Some("There is no rule to edit.".to_owned());
            return;
        };
        let Some((kind, text)) = RuleKind::describe(rule) else {
            self.error = Some("This rule has no parameters to edit.".to_owned());
            return;
        };
        self.mode = Mode::Param {
            purpose: ParamPurpose::Edit(self.selected),
            kind,
            input: text,
        };
        self.error = None;
    }

    fn move_selected(&mut self, direction: isize) {
        if self.rules.is_empty() {
            return;
        }
        let target = if direction < 0 {
            self.selected.checked_sub(1)
        } else {
            let next = self.selected.saturating_add(1);
            (next < self.rules.len()).then_some(next)
        };
        let Some(target) = target else {
            return;
        };
        self.rules.swap(self.selected, target);
        self.selected = target;
        self.error = None;
    }

    /// Adds a rule directly, used by tests and programmatic callers.
    pub fn push_rule(&mut self, rule: Rule) {
        self.rules.push(rule);
        self.selected = self.rules.len().saturating_sub(1);
        self.error = None;
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::*;

    fn make_dialog(names: &[&str]) -> BatchRenameDialog {
        let candidates = names
            .iter()
            .map(|name| Candidate::new(*name, None))
            .collect();
        let existing = names.iter().map(OsString::from).collect();
        BatchRenameDialog::new(std::path::PathBuf::from("/dir"), candidates, existing)
    }

    fn type_text(dialog: &mut BatchRenameDialog, text: &str) {
        for character in text.chars() {
            dialog.handle_input(BatchRenameInput::Char(character));
        }
    }

    fn add_rule(dialog: &mut BatchRenameDialog, menu_down: usize, text: Option<&str>) {
        dialog.handle_input(BatchRenameInput::Char('a'));
        for _ in 0..menu_down {
            dialog.handle_input(BatchRenameInput::Down);
        }
        dialog.handle_input(BatchRenameInput::Confirm);
        if let Some(text) = text {
            type_text(dialog, text);
            dialog.handle_input(BatchRenameInput::Confirm);
        }
    }

    #[test]
    fn adds_parameterless_and_parameterized_rules_through_the_menu() {
        let mut dialog = make_dialog(&["photo.jpg"]);
        // Strip diacritics is menu index 7.
        add_rule(&mut dialog, 7, None);
        assert_eq!(dialog.rules(), &[Rule::StripDiacritics]);

        // Prefix is menu index 0.
        add_rule(&mut dialog, 0, Some("x_"));
        assert_eq!(
            dialog.rules(),
            &[Rule::StripDiacritics, Rule::Prefix("x_".to_owned())]
        );
        assert_eq!(dialog.rules().len(), 2);
        assert_eq!(dialog.selected(), 1);
        assert!(!dialog.menu_open());
        assert!(dialog.prompt().is_none());
    }

    #[test]
    fn invalid_parameters_keep_the_prompt_open_with_error() {
        let mut dialog = make_dialog(&["photo.jpg"]);
        dialog.handle_input(BatchRenameInput::Char('a'));
        // Number is menu index 2.
        dialog.handle_input(BatchRenameInput::Down);
        dialog.handle_input(BatchRenameInput::Down);
        dialog.handle_input(BatchRenameInput::Confirm);
        type_text(&mut dialog, "abc");
        dialog.handle_input(BatchRenameInput::Confirm);

        assert!(!dialog.menu_open());
        assert!(dialog.prompt().is_some());
        assert!(
            dialog
                .error()
                .is_some_and(|error| error.contains("start,width"))
        );
        assert!(dialog.rules().is_empty());

        dialog.handle_input(BatchRenameInput::Backspace);
        dialog.handle_input(BatchRenameInput::Backspace);
        dialog.handle_input(BatchRenameInput::Backspace);
        type_text(&mut dialog, "5,3");
        dialog.handle_input(BatchRenameInput::Confirm);
        assert_eq!(dialog.rules(), &[Rule::Number { start: 5, width: 3 }]);
        assert!(dialog.prompt().is_none());
    }

    #[test]
    fn edits_reorders_and_deletes_rules() {
        let mut dialog = make_dialog(&["a.txt"]);
        add_rule(&mut dialog, 0, Some("x_"));
        add_rule(&mut dialog, 7, None);
        assert_eq!(
            dialog.rules(),
            &[Rule::Prefix("x_".to_owned()), Rule::StripDiacritics]
        );

        // Move the strip rule up to change execution order.
        dialog.handle_input(BatchRenameInput::Char('u'));
        assert_eq!(
            dialog.rules(),
            &[Rule::StripDiacritics, Rule::Prefix("x_".to_owned())]
        );
        assert_eq!(dialog.selected(), 0);

        // Edit the prefix now at index 1.
        dialog.handle_input(BatchRenameInput::Down);
        dialog.handle_input(BatchRenameInput::Char('e'));
        assert!(dialog.prompt().is_some());
        assert_eq!(dialog.input(), Some("x_"));
        dialog.handle_input(BatchRenameInput::Backspace);
        dialog.handle_input(BatchRenameInput::Backspace);
        type_text(&mut dialog, "pre_");
        dialog.handle_input(BatchRenameInput::Confirm);
        assert_eq!(
            dialog.rules(),
            &[Rule::StripDiacritics, Rule::Prefix("pre_".to_owned())]
        );

        dialog.handle_input(BatchRenameInput::Char('d'));
        assert_eq!(dialog.rules(), &[Rule::StripDiacritics]);
        dialog.handle_input(BatchRenameInput::Delete);
        assert!(dialog.rules().is_empty());
    }

    #[test]
    fn cancel_and_unknown_keys_do_not_change_rules() {
        let mut dialog = make_dialog(&["a.txt"]);
        dialog.handle_input(BatchRenameInput::Char('a'));
        dialog.handle_input(BatchRenameInput::Confirm);
        type_text(&mut dialog, "tmp");
        dialog.handle_input(BatchRenameInput::Cancel);
        assert!(dialog.rules().is_empty());
        assert!(dialog.prompt().is_none());

        dialog.handle_input(BatchRenameInput::Char('z'));
        assert!(dialog.error().is_some());
    }

    #[test]
    fn live_preview_reflects_rules_and_blocks_invalid_or_unchanged_batches() {
        let mut dialog = make_dialog(&["Žlutá fotka 1.jpg", "Žlutá fotka 2.jpg"]);
        dialog.push_rule(Rule::StripDiacritics);
        dialog.push_rule(Rule::SpacesToHyphens);
        dialog.push_rule(Rule::Prefix("web_".to_owned()));
        let plan = dialog.preview().expect("preview");
        assert_eq!(
            plan.entries
                .iter()
                .map(|entry| entry.target.as_str())
                .collect::<Vec<_>>(),
            vec!["web_Zluta-fotka-1.jpg", "web_Zluta-fotka-2.jpg"]
        );
        let confirmed = dialog.confirm_plan().expect("confirm");
        assert_eq!(confirmed.changed_count(), 2);

        let mut empty = make_dialog(&["a.txt"]);
        assert_eq!(
            empty.confirm_plan().expect_err("no rules"),
            "No rules are defined."
        );
        empty.push_rule(Rule::Prefix(String::new()));
        assert_eq!(
            empty.confirm_plan().expect_err("unchanged"),
            "No names would change."
        );

        let mut colliding = make_dialog(&["a.txt", "b.txt"]);
        colliding.push_rule(Rule::Replace {
            from: "a".to_owned(),
            to: "b".to_owned(),
        });
        // a.txt -> b.txt collides with existing b.txt.
        assert!(colliding.preview().is_err());
        let error = colliding.confirm_plan().expect_err("collision");
        assert!(error.contains("already exists"), "error: {error}");
    }

    #[test]
    fn number_replace_date_and_extension_parameters_parse() {
        let mut dialog = make_dialog(&["a.txt"]);
        add_rule(&mut dialog, 2, Some("1,3"));
        add_rule(&mut dialog, 3, Some("old=>new"));
        add_rule(&mut dialog, 10, Some("png"));
        add_rule(&mut dialog, 11, Some("%Y-%m-%d-"));
        assert_eq!(
            dialog.rules(),
            &[
                Rule::Number { start: 1, width: 3 },
                Rule::Replace {
                    from: "old".to_owned(),
                    to: "new".to_owned()
                },
                Rule::ChangeExtension("png".to_owned()),
                Rule::Date {
                    format: "%Y-%m-%d-".to_owned()
                }
            ]
        );
    }

    #[test]
    fn date_preview_uses_candidate_modification_time() {
        let modified = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_709_210_045);
        let candidates = vec![Candidate::new("report.txt", Some(modified))];
        let mut dialog = BatchRenameDialog::new(
            std::path::PathBuf::from("/dir"),
            candidates,
            vec![OsString::from("report.txt")],
        );
        dialog.push_rule(Rule::Date {
            format: "%Y%m%d-".to_owned(),
        });
        let plan = dialog.preview().expect("preview");
        assert_eq!(plan.entries[0].target, "20240229-report.txt");
    }
}
