//! Selection by mask, regular expression and inversion (features 033–036).
//!
//! Selection patterns only ever add or toggle marks; they never touch file
//! contents. Matching is applied to the visible entries of the active panel,
//! so a quick filter or hidden files limit what a pattern can select. Masks
//! are case-insensitive; regular expressions are compiled case-insensitively
//! for the same user-facing behaviour.

use regex::RegexBuilder;

/// How a selection pattern is interpreted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionMode {
    /// Shell-like mask with `*` and `?`.
    Mask,
    /// Regular expression validated before use.
    Regex,
}

impl SelectionMode {
    /// Dialog title including the confirmation hint.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Mask => " Select by mask (Enter apply, Esc cancel) ",
            Self::Regex => " Select by regex (Enter apply, Esc cancel) ",
        }
    }

    /// Short prompt shown above the input.
    #[must_use]
    pub const fn prompt(self) -> &'static str {
        match self {
            Self::Mask => "Mask (* any text, ? one character):",
            Self::Regex => "Regular expression:",
        }
    }
}

/// Compiled selection pattern.
#[derive(Debug)]
pub enum Matcher {
    /// Lowercased mask; names are lowercased before matching.
    Mask(String),
    /// Compiled case-insensitive regular expression.
    Regex(regex::Regex),
}

impl Matcher {
    /// True when `name` matches the pattern.
    #[must_use]
    pub fn is_match(&self, name: &str) -> bool {
        match self {
            Self::Mask(pattern) => mask_matches(pattern, &name.to_lowercase()),
            Self::Regex(regex) => regex.is_match(name),
        }
    }
}

/// Text dialog for entering a selection pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionDialog {
    mode: SelectionMode,
    input: String,
    error: Option<String>,
}

impl SelectionDialog {
    /// Creates an empty dialog for the given mode.
    #[must_use]
    pub fn new(mode: SelectionMode) -> Self {
        Self {
            mode,
            input: String::new(),
            error: None,
        }
    }

    /// Pattern mode.
    #[must_use]
    pub const fn mode(&self) -> SelectionMode {
        self.mode
    }

    /// Current input text.
    #[must_use]
    pub fn input(&self) -> &str {
        &self.input
    }

    /// Validation error from the last attempt, if any.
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

    /// Stores a validation error without changing the input.
    pub fn set_error(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
    }

    /// Compiles the pattern, rejecting an empty input and invalid regex.
    pub fn matcher(&self) -> Result<Matcher, String> {
        let pattern = self.input.trim();
        if pattern.is_empty() {
            return Err("Enter a non-empty pattern.".to_owned());
        }

        match self.mode {
            SelectionMode::Mask => Ok(Matcher::Mask(pattern.to_lowercase())),
            SelectionMode::Regex => RegexBuilder::new(pattern)
                .case_insensitive(true)
                .build()
                .map(Matcher::Regex)
                .map_err(|error| format!("Invalid regex: {error}")),
        }
    }
}

/// Matches a lowercased mask against a lowercased name.
///
/// Supports `*` (any sequence, including empty) and `?` (exactly one
/// character). The whole name must match.
fn mask_matches(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    let (mut pattern_index, mut name_index) = (0, 0);
    let mut star: Option<usize> = None;
    let mut retry_from = 0;

    while name_index < name.len() {
        if pattern_index < pattern.len()
            && (pattern[pattern_index] == '?' || pattern[pattern_index] == name[name_index])
        {
            pattern_index += 1;
            name_index += 1;
        } else if pattern_index < pattern.len() && pattern[pattern_index] == '*' {
            star = Some(pattern_index);
            retry_from = name_index;
            pattern_index += 1;
        } else if let Some(star_index) = star {
            retry_from += 1;
            name_index = retry_from;
            pattern_index = star_index + 1;
        } else {
            return false;
        }
    }

    pattern[pattern_index..]
        .iter()
        .all(|character| *character == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask(pattern: &str, name: &str) -> bool {
        mask_matches(&pattern.to_lowercase(), &name.to_lowercase())
    }

    #[test]
    fn masks_support_star_and_question_mark() {
        assert!(mask("*.txt", "notes.TXT"));
        assert!(mask("photo-??.jpg", "photo-01.jpg"));
        assert!(!mask("photo-??.jpg", "photo-1.jpg"));
        assert!(mask("a*b*c", "aXXbYYc"));
        assert!(!mask("a*b*c", "aXXbYY"));
        assert!(mask("*", "anything"));
        assert!(mask("report", "report"));
        assert!(!mask("report", "report.txt"));
    }

    #[test]
    fn empty_pattern_is_rejected() {
        let dialog = SelectionDialog::new(SelectionMode::Mask);

        assert_eq!(
            dialog.matcher().expect_err("empty mask must fail"),
            "Enter a non-empty pattern."
        );
    }

    #[test]
    fn invalid_regex_is_rejected_with_a_message() {
        let mut dialog = SelectionDialog::new(SelectionMode::Regex);
        for character in "[".chars() {
            dialog.push(character);
        }

        let error = dialog.matcher().expect_err("invalid regex must fail");
        assert!(error.starts_with("Invalid regex:"), "error: {error}");
    }

    #[test]
    fn regex_matching_is_case_insensitive() {
        let mut dialog = SelectionDialog::new(SelectionMode::Regex);
        for character in "^žlutá.*\\.jpg$".chars() {
            dialog.push(character);
        }
        let matcher = dialog.matcher().expect("valid regex");

        assert!(matcher.is_match("Žlutá fotka 1.jpg"));
        assert!(!matcher.is_match("Žlutá fotka 1.png"));
    }

    #[test]
    fn dialog_edits_input_and_clears_errors() {
        let mut dialog = SelectionDialog::new(SelectionMode::Mask);
        dialog.push('a');
        dialog.push('\n');
        dialog.push('b');
        dialog.set_error("problem");

        assert_eq!(dialog.input(), "ab");
        assert_eq!(dialog.error(), Some("problem"));

        dialog.backspace();
        assert_eq!(dialog.input(), "a");
        assert_eq!(dialog.error(), None);

        dialog.backspace();
        dialog.backspace();
        assert_eq!(dialog.input(), "");
    }
}
