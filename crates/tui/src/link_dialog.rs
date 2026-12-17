//! Dialog for creating symbolic and hard links (features 041 and 042).
//!
//! The dialog only validates typed input and carries the exact source path for
//! a hard link. The event loop calls the backend; existing targets are never
//! overwritten and a broken symbolic link requires explicit confirmation.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use rcommander_core::{CoreError, validate_entry_name};

/// Kind of link the dialog will request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    /// Symbolic link to a stored target, relative or absolute (feature 041).
    Symbolic,
    /// Hard link to an existing non-directory entry (feature 042).
    Hard,
}

impl LinkKind {
    /// Noun used in notices and errors.
    #[must_use]
    pub const fn noun(self) -> &'static str {
        match self {
            Self::Symbolic => "symbolic link",
            Self::Hard => "hard link",
        }
    }

    /// Dialog title without the key hints added by the renderer.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Symbolic => "Create symbolic link",
            Self::Hard => "Create hard link",
        }
    }
}

/// Field currently receiving typed characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkField {
    /// Target path of a symbolic link.
    Target,
    /// Name of the new link entry.
    Name,
}

/// Input model for creating one symbolic or hard link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkDialog {
    kind: LinkKind,
    source: Option<PathBuf>,
    source_name: String,
    target_input: String,
    name_input: String,
    field: LinkField,
    error: Option<String>,
}

impl LinkDialog {
    /// Creates a symbolic-link dialog with both fields empty.
    #[must_use]
    pub fn symbolic() -> Self {
        Self {
            kind: LinkKind::Symbolic,
            source: None,
            source_name: String::new(),
            target_input: String::new(),
            name_input: String::new(),
            field: LinkField::Target,
            error: None,
        }
    }

    /// Creates a hard-link dialog for the exact selected source path.
    #[must_use]
    pub fn hardlink(source: PathBuf, source_name: String) -> Self {
        Self {
            kind: LinkKind::Hard,
            source: Some(source),
            source_name,
            target_input: String::new(),
            name_input: String::new(),
            field: LinkField::Name,
            error: None,
        }
    }

    /// Link kind requested by this dialog.
    #[must_use]
    pub const fn kind(&self) -> LinkKind {
        self.kind
    }

    /// Exact source path for a hard link; `None` for symbolic links.
    #[must_use]
    pub fn source(&self) -> Option<&Path> {
        self.source.as_deref()
    }

    /// Display name of the selected hard-link source.
    #[must_use]
    pub fn source_name(&self) -> &str {
        &self.source_name
    }

    /// Typed symbolic-link target path.
    #[must_use]
    pub fn target_input(&self) -> &str {
        &self.target_input
    }

    /// Typed link name.
    #[must_use]
    pub fn name_input(&self) -> &str {
        &self.name_input
    }

    /// Currently active field.
    #[must_use]
    pub const fn field(&self) -> LinkField {
        self.field
    }

    /// Error from the last attempt, if any.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Target path exactly as typed (symbolic links only).
    #[must_use]
    pub fn target_path(&self) -> PathBuf {
        PathBuf::from(&self.target_input)
    }

    /// Appends a printable character to the active field and clears the error.
    pub fn push(&mut self, character: char) {
        if character.is_control() {
            return;
        }
        match self.field {
            LinkField::Target => self.target_input.push(character),
            LinkField::Name => self.name_input.push(character),
        }
        self.error = None;
    }

    /// Removes the last character from the active field and clears the error.
    pub fn backspace(&mut self) {
        match self.field {
            LinkField::Target => {
                self.target_input.pop();
            }
            LinkField::Name => {
                self.name_input.pop();
            }
        }
        self.error = None;
    }

    /// Switches between target and name for symbolic links.
    pub fn next_field(&mut self) {
        if self.kind == LinkKind::Symbolic {
            self.field = match self.field {
                LinkField::Target => LinkField::Name,
                LinkField::Name => LinkField::Target,
            };
            self.error = None;
        }
    }

    /// Stores an error inside the dialog.
    pub fn set_error(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
    }

    /// Validates typed input before any backend call.
    pub fn validate(&self) -> Result<(), String> {
        if self.kind == LinkKind::Symbolic && self.target_input.is_empty() {
            return Err("Invalid target: the target path is empty.".to_owned());
        }
        validate_entry_name(OsStr::new(&self.name_input)).map_err(|error| match error {
            CoreError::Refused { reason } => format!("Invalid name: {reason}."),
            other => other.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_text(dialog: &mut LinkDialog, text: &str) {
        for character in text.chars() {
            dialog.push(character);
        }
    }

    #[test]
    fn symbolic_dialog_switches_fields_and_routes_input() {
        let mut dialog = LinkDialog::symbolic();
        assert_eq!(dialog.kind(), LinkKind::Symbolic);
        assert_eq!(dialog.field(), LinkField::Target);

        type_text(&mut dialog, "missing");
        dialog.next_field();
        assert_eq!(dialog.field(), LinkField::Name);
        type_text(&mut dialog, "broken-link");

        assert_eq!(dialog.target_input(), "missing");
        assert_eq!(dialog.name_input(), "broken-link");
        assert_eq!(dialog.target_path(), PathBuf::from("missing"));
        dialog.validate().expect("valid input");

        dialog.next_field();
        dialog.backspace();
        assert_eq!(dialog.target_input(), "missin");
        dialog.push('\u{7}');
        assert_eq!(dialog.target_input(), "missin", "control chars are ignored");
    }

    #[test]
    fn symbolic_dialog_rejects_empty_target_and_invalid_name() {
        let mut dialog = LinkDialog::symbolic();
        dialog.next_field();
        type_text(&mut dialog, "link");
        assert!(
            dialog
                .validate()
                .expect_err("empty target")
                .contains("Invalid target")
        );

        let mut invalid = LinkDialog::symbolic();
        type_text(&mut invalid, "/tmp/target");
        invalid.next_field();
        type_text(&mut invalid, "sub/link");
        assert!(
            invalid
                .validate()
                .expect_err("invalid name")
                .starts_with("Invalid name:")
        );
    }

    #[test]
    fn hardlink_dialog_keeps_exact_source_and_only_edits_name() {
        let mut dialog =
            LinkDialog::hardlink(PathBuf::from("/dir/orig.txt"), "orig.txt".to_owned());
        assert_eq!(dialog.kind(), LinkKind::Hard);
        assert_eq!(dialog.field(), LinkField::Name);
        assert_eq!(dialog.source(), Some(Path::new("/dir/orig.txt")));
        assert_eq!(dialog.source_name(), "orig.txt");

        dialog.next_field();
        assert_eq!(dialog.field(), LinkField::Name, "hard link has one field");

        type_text(&mut dialog, "hard.txt");
        dialog.validate().expect("valid hard-link name");
        assert_eq!(dialog.target_input(), "");
        assert_eq!(dialog.name_input(), "hard.txt");
    }

    #[test]
    fn titles_and_nouns_describe_the_link_kind() {
        assert_eq!(LinkKind::Symbolic.title(), "Create symbolic link");
        assert_eq!(LinkKind::Hard.title(), "Create hard link");
        assert_eq!(LinkKind::Symbolic.noun(), "symbolic link");
        assert_eq!(LinkKind::Hard.noun(), "hard link");
    }
}
