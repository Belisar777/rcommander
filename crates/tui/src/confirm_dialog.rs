//! Generic confirmation overlay for destructive replacements.
//!
//! The dialog only carries text; the caller keeps the pending operation, so a
//! confirmation can never trigger a different action than the one shown.

/// Confirmation overlay with a title and an exact message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmDialog {
    title: String,
    message: String,
}

impl ConfirmDialog {
    /// Creates a confirmation with explicit title and message.
    #[must_use]
    pub fn new(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
        }
    }

    /// Dialog title.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Exact message including paths.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Set a new error message.
    pub fn set_error(&mut self, message: &str) {
        self.message = message.to_owned();
    }
}
