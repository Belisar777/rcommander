//! Copy dialog for a single entry (feature 023).
//!
//! The dialog only collects and validates the target name. The event loop calls
//! the backend, which uses atomic rename semantics; an existing target is
//! reported back and requires explicit confirmation.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use rcommander_core::{CoreError, validate_entry_name};

/// Text dialog for copying the selected entry to a new location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyDialog {
    source: PathBuf,
    original_name: String,
    input: String,
    error: Option<String>,
}

impl CopyDialog {
    /// Creates an empty dialog for `source` with its current display name.
    #[must_use]
    pub fn new(source: PathBuf, original_name: String) -> Self {
        Self {
            source,
            original_name,
            input: String::new(),
            error: None,
        }
    }

    /// Exact path being copied.
    #[must_use]
    pub fn source(&self) -> &Path {
        &self.source
    }

    /// Current name shown to the user (lossy for non-UTF-8 names).
    #[must_use]
    pub fn original_name(&self) -> &str {
        &self.original_name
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

    fn dialog_with(text: &str) -> CopyDialog {
        let mut dialog = CopyDialog::new(PathBuf::from("/dir/old"), "old".to_owned());
        for character in text.chars() {
            dialog.push(character);
        }
        dialog
    }

    #[test]
    fn valid_names_pass_and_invalid_names_are_rejected() {
        dialog_with("new.txt").validate_name().expect("valid name");

        for name in ["", ".", "..", "sub/file"] {
            let error = dialog_with(name).validate_name().expect_err("invalid name");
            assert!(error.starts_with("Invalid name:"), "name {name:?}");
        }
    }

    #[test]
    fn dialog_keeps_source_and_editable_input() {
        let mut dialog = dialog_with("ab");
        dialog.set_error("taken");

        assert_eq!(dialog.source(), Path::new("/dir/old"));
        assert_eq!(dialog.original_name(), "old");
        assert_eq!(dialog.input(), "ab");
        assert_eq!(dialog.error(), Some("taken"));

        dialog.backspace();
        assert_eq!(dialog.input(), "a");
        assert_eq!(dialog.error(), None);

        dialog.push('\u{7}');
        assert_eq!(dialog.input(), "a", "control characters are ignored");
    }
}
