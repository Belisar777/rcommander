//! Directory and empty-file creation (features 026 and 027).
//!
//! The dialog only validates the typed name; the event loop performs the
//! actual backend call, so the application state stays independent of the
//! filesystem and can be tested without touching real files. Existence is
//! enforced again by the backend (create-new semantics), never by the dialog
//! alone.

use std::ffi::OsStr;

use rcommander_core::{CoreError, validate_entry_name};

/// What a [`CreateDialog`] will create.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateKind {
    /// A new, empty directory (feature 026).
    Directory,
    /// A new, empty file (feature 027).
    File,
}

impl CreateKind {
    /// Dialog title including the confirmation and cancel hints.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Directory => " New directory (Enter create, Esc cancel) ",
            Self::File => " New file (Enter create, Esc cancel) ",
        }
    }

    /// Short prompt shown above the input.
    #[must_use]
    pub const fn prompt(self) -> &'static str {
        match self {
            Self::Directory => "Directory name:",
            Self::File => "File name:",
        }
    }

    /// Noun used in notices and error messages.
    #[must_use]
    pub const fn noun(self) -> &'static str {
        match self {
            Self::Directory => "directory",
            Self::File => "file",
        }
    }
}

/// Text dialog for a single new directory or file name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateDialog {
    kind: CreateKind,
    input: String,
    error: Option<String>,
}

impl CreateDialog {
    /// Creates an empty dialog for the given kind.
    #[must_use]
    pub fn new(kind: CreateKind) -> Self {
        Self {
            kind,
            input: String::new(),
            error: None,
        }
    }

    /// What this dialog creates.
    #[must_use]
    pub const fn kind(&self) -> CreateKind {
        self.kind
    }

    /// Current input text.
    #[must_use]
    pub fn input(&self) -> &str {
        &self.input
    }

    /// Error from the last attempt, if any.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Appends a printable character and clears the previous error.
    pub fn push(&mut self, character: char) {
        if character.is_control() {
            return;
        }
        self.input.push(character);
        self.error = None;
    }

    /// Removes the last character and clears the previous error.
    pub fn backspace(&mut self) {
        self.input.pop();
        self.error = None;
    }

    /// Stores an error (for example that the target already exists).
    pub fn set_error(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
    }

    /// Checks the typed name before any backend call.
    ///
    /// This catches the empty name, `.`/`..`, `/` and NUL without touching
    /// the disk. Whether the target already exists is enforced by the backend
    /// with create-new semantics, so a race cannot overwrite anything.
    pub fn validate_name(&self) -> Result<(), String> {
        validate_entry_name(OsStr::new(&self.input)).map_err(|error| match error {
            CoreError::Refused { reason } => format!("Invalid name: {reason}."),
            other => other.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dialog_with(kind: CreateKind, text: &str) -> CreateDialog {
        let mut dialog = CreateDialog::new(kind);
        for character in text.chars() {
            dialog.push(character);
        }
        dialog
    }

    #[test]
    fn plain_names_are_valid_for_both_kinds() {
        for kind in [CreateKind::Directory, CreateKind::File] {
            let dialog = dialog_with(kind, "notes.txt");
            dialog.validate_name().expect("name must be valid");
        }
    }

    #[test]
    fn empty_reserved_and_separator_names_are_rejected() {
        for name in ["", ".", "..", "sub/dir"] {
            let dialog = dialog_with(CreateKind::File, name);
            let error = dialog.validate_name().expect_err("name must be invalid");
            assert!(
                error.starts_with("Invalid name:"),
                "name {name:?}: error {error}"
            );
        }
    }

    #[test]
    fn dialog_edits_input_and_clears_errors() {
        let mut dialog = dialog_with(CreateKind::Directory, "ab");
        dialog.push('\n');
        dialog.set_error("taken");

        assert_eq!(dialog.input(), "ab");
        assert_eq!(dialog.error(), Some("taken"));

        dialog.backspace();
        assert_eq!(dialog.input(), "a");
        assert_eq!(dialog.error(), None);

        dialog.backspace();
        dialog.backspace();
        assert_eq!(dialog.input(), "");
    }

    #[test]
    fn titles_and_prompts_name_the_kind() {
        assert!(CreateKind::Directory.title().contains("New directory"));
        assert!(CreateKind::File.title().contains("New file"));
        assert!(CreateKind::Directory.prompt().contains("Directory"));
        assert!(CreateKind::File.prompt().contains("File"));
        assert_eq!(CreateKind::Directory.noun(), "directory");
        assert_eq!(CreateKind::File.noun(), "file");
    }
}
