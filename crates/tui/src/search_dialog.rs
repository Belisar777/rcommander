//! Modal search and metadata dialog (features 073–084, 086–089, 140, 180–181,
//! 192–194).
//!
//! The dialog is a pure state machine: it parses size and date filters,
//! validates inputs and builds a [`SearchRequest`] that the event loop runs in
//! a worker thread. It never touches the filesystem itself, so all behaviour
//! is testable without a terminal.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rcommander_config::{Config, SavedFilter, SavedFilterMode};
use rcommander_search::{
    ExternalTools, RegexTarget, SearchOptions, SearchQuery, SizeFilter, TimeFilter,
};
use regex::RegexBuilder;

use crate::input::SearchInput;
use crate::search_worker::SearchRequest;

/// Every mode offered by the search dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchMode {
    /// Search by name substring.
    Name,
    /// Search by wildcard mask.
    Mask,
    /// Search file contents.
    Content,
    /// Search names with a regular expression.
    Regex,
    /// Filter by file size.
    Size,
    /// Filter by modification date.
    Date,
    /// Filter by extension.
    Extension,
    /// Find duplicate files.
    Duplicates,
    /// Find empty directories.
    EmptyDirectories,
    /// Find the largest files.
    LargestFiles,
    /// Measure disk usage of a directory.
    DiskUsage,
    /// Show free filesystem space.
    FreeSpace,
    /// Analyse space usage by extension.
    SpaceAnalysis,
    /// Compare two directories.
    CompareDirectories,
    /// Compare two files.
    CompareFiles,
}

impl SearchMode {
    /// All modes in display order.
    pub const ALL: [Self; 15] = [
        Self::Name,
        Self::Mask,
        Self::Content,
        Self::Regex,
        Self::Size,
        Self::Date,
        Self::Extension,
        Self::Duplicates,
        Self::EmptyDirectories,
        Self::LargestFiles,
        Self::DiskUsage,
        Self::FreeSpace,
        Self::SpaceAnalysis,
        Self::CompareDirectories,
        Self::CompareFiles,
    ];

    /// Human-readable mode label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Mask => "Mask",
            Self::Content => "Content",
            Self::Regex => "Regex",
            Self::Size => "Size",
            Self::Date => "Date",
            Self::Extension => "Extension",
            Self::Duplicates => "Duplicates",
            Self::EmptyDirectories => "Empty directories",
            Self::LargestFiles => "Largest files",
            Self::DiskUsage => "Disk usage",
            Self::FreeSpace => "Free space",
            Self::SpaceAnalysis => "Space analysis",
            Self::CompareDirectories => "Compare directories",
            Self::CompareFiles => "Compare files",
        }
    }

    /// Prompt for the primary field.
    #[must_use]
    pub const fn prompt(self) -> &'static str {
        match self {
            Self::Name => "Name contains:",
            Self::Mask => "Mask (* and ?):",
            Self::Content => "Content contains:",
            Self::Regex => "Regular expression (name):",
            Self::Size => "Size (>=1MiB, <=10KiB, 1KiB..2MiB):",
            Self::Date => "Date (>=2024-01-01, 2024-01-01..2024-12-31):",
            Self::Extension => "Extension (without dot):",
            Self::Duplicates => "Directory (empty = active panel):",
            Self::EmptyDirectories => "Directory (empty = active panel):",
            Self::LargestFiles => "Limit (empty = 20):",
            Self::DiskUsage => "Path (empty = active panel):",
            Self::FreeSpace => "Path (empty = active panel):",
            Self::SpaceAnalysis => "Path (empty = active panel):",
            Self::CompareDirectories => "Left directory (empty = active panel):",
            Self::CompareFiles => "Left file (empty = selected entry):",
        }
    }

    /// Prompt for the second path field, for modes that compare two paths.
    #[must_use]
    pub const fn second_prompt(self) -> Option<&'static str> {
        match self {
            Self::CompareDirectories => Some("Right directory:"),
            Self::CompareFiles => Some("Right file:"),
            _ => None,
        }
    }

    /// True when the mode uses the second path field.
    #[must_use]
    pub const fn uses_second(self) -> bool {
        matches!(self, Self::CompareDirectories | Self::CompareFiles)
    }

    /// True when the mode can be stored as a saved filter (feature 086).
    #[must_use]
    pub const fn saved_mode(self) -> Option<SavedFilterMode> {
        match self {
            Self::Name => Some(SavedFilterMode::Name),
            Self::Mask => Some(SavedFilterMode::Mask),
            Self::Content => Some(SavedFilterMode::Content),
            Self::Regex => Some(SavedFilterMode::Regex),
            Self::Size => Some(SavedFilterMode::Size),
            Self::Date => Some(SavedFilterMode::Date),
            Self::Extension => Some(SavedFilterMode::Extension),
            _ => None,
        }
    }

    fn previous(self) -> Self {
        let index = Self::ALL.iter().position(|mode| *mode == self).unwrap_or(0);
        Self::ALL[(index + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    fn next(self) -> Self {
        let index = Self::ALL.iter().position(|mode| *mode == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }
}

/// Focused field inside the search dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchField {
    /// Primary query or path field.
    Query,
    /// Secondary path field for comparison modes.
    Second,
    /// Recursive checkbox.
    Recursive,
    /// Include-hidden checkbox.
    Hidden,
    /// Name for saving the current filter.
    SaveName,
}

/// Action requested by a search-dialog keystroke.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchDialogAction {
    /// Continue editing.
    Continue,
    /// Validate and run the current mode.
    Run,
    /// Validate and save the current filter.
    Save,
    /// Close the dialog without running.
    Cancel,
}

/// Parsed dialog state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchDialog {
    mode: SearchMode,
    input: String,
    second_input: String,
    save_name: String,
    field: SearchField,
    recursive: bool,
    include_hidden: bool,
    error: Option<String>,
}

impl Default for SearchDialog {
    fn default() -> Self {
        Self::new()
    }
}

impl SearchDialog {
    /// Creates a dialog on the Name mode with recursion enabled.
    #[must_use]
    pub fn new() -> Self {
        Self {
            mode: SearchMode::Name,
            input: String::new(),
            second_input: String::new(),
            save_name: String::new(),
            field: SearchField::Query,
            recursive: true,
            include_hidden: false,
            error: None,
        }
    }

    /// Current mode.
    #[must_use]
    pub const fn mode(&self) -> SearchMode {
        self.mode
    }

    /// Primary input text.
    #[must_use]
    pub fn input(&self) -> &str {
        &self.input
    }

    /// Secondary path input for comparison modes.
    #[must_use]
    pub fn second_input(&self) -> &str {
        &self.second_input
    }

    /// Name for saving the current filter.
    #[must_use]
    pub fn save_name(&self) -> &str {
        &self.save_name
    }

    /// Focused field.
    #[must_use]
    pub const fn field(&self) -> SearchField {
        self.field
    }

    /// Whether subdirectories are searched.
    #[must_use]
    pub const fn recursive(&self) -> bool {
        self.recursive
    }

    /// Whether hidden entries are included.
    #[must_use]
    pub const fn include_hidden(&self) -> bool {
        self.include_hidden
    }

    /// Last validation error.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Stores a validation error in the dialog.
    pub fn set_error(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
    }

    /// Clears any validation error in the dialog.
    pub fn clear_error(&mut self) {
        self.error = None;
    }

    /// Switches mode, clearing mode-specific text fields.
    pub fn set_mode(&mut self, mode: SearchMode) {
        self.mode = mode;
        self.input.clear();
        self.second_input.clear();
        self.save_name.clear();
        self.field = SearchField::Query;
        self.error = None;
    }

    /// Moves to the next mode.
    pub fn next_mode(&mut self) {
        self.set_mode(self.mode.next());
    }

    /// Moves to the previous mode.
    pub fn previous_mode(&mut self) {
        self.set_mode(self.mode.previous());
    }

    /// Focused fields in tab order for the current mode.
    #[must_use]
    pub fn fields(&self) -> Vec<SearchField> {
        let mut fields = vec![SearchField::Query];
        if self.mode.uses_second() {
            fields.push(SearchField::Second);
        }
        fields.push(SearchField::Recursive);
        fields.push(SearchField::Hidden);
        fields.push(SearchField::SaveName);
        fields
    }

    fn cycle_field(&mut self) {
        let fields = self.fields();
        let index = fields
            .iter()
            .position(|field| *field == self.field)
            .unwrap_or(0);
        self.field = fields[(index + 1) % fields.len()];
        self.error = None;
    }

    /// Applies one dialog keystroke and reports the requested action.
    pub fn handle_input(&mut self, input: SearchInput) -> SearchDialogAction {
        match input {
            SearchInput::Char(character) => {
                self.push_char(character);
                SearchDialogAction::Continue
            }
            SearchInput::Space => {
                match self.field {
                    SearchField::Recursive => self.recursive = !self.recursive,
                    SearchField::Hidden => self.include_hidden = !self.include_hidden,
                    SearchField::Query => self.input.push(' '),
                    SearchField::Second => self.second_input.push(' '),
                    SearchField::SaveName => self.save_name.push(' '),
                }
                self.error = None;
                SearchDialogAction::Continue
            }
            SearchInput::Backspace => {
                match self.field {
                    SearchField::Query => {
                        self.input.pop();
                    }
                    SearchField::Second => {
                        self.second_input.pop();
                    }
                    SearchField::Recursive | SearchField::Hidden => {}
                    SearchField::SaveName => {
                        self.save_name.pop();
                    }
                }
                self.error = None;
                SearchDialogAction::Continue
            }
            SearchInput::NextField => {
                self.cycle_field();
                SearchDialogAction::Continue
            }
            SearchInput::PreviousMode => {
                self.previous_mode();
                SearchDialogAction::Continue
            }
            SearchInput::NextMode => {
                self.next_mode();
                SearchDialogAction::Continue
            }
            SearchInput::Run => SearchDialogAction::Run,
            SearchInput::Save => SearchDialogAction::Save,
            SearchInput::Cancel => SearchDialogAction::Cancel,
        }
    }

    fn push_char(&mut self, character: char) {
        if character.is_control() {
            return;
        }
        match self.field {
            SearchField::Query => self.input.push(character),
            SearchField::Second => self.second_input.push(character),
            SearchField::SaveName => self.save_name.push(character),
            SearchField::Recursive | SearchField::Hidden => {}
        }
        self.error = None;
    }

    fn resolve_path(text: &str, root: &Path) -> PathBuf {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return root.to_path_buf();
        }
        let path = PathBuf::from(trimmed);
        if path.is_absolute() {
            path
        } else {
            root.join(path)
        }
    }

    fn build_query(&self) -> Result<SearchQuery, String> {
        let text = self.input.trim();
        match self.mode {
            SearchMode::Name => {
                ensure_non_empty(text, "Enter a name to search for.")?;
                Ok(SearchQuery::new().with_name(text))
            }
            SearchMode::Mask => {
                ensure_non_empty(text, "Enter a non-empty mask.")?;
                Ok(SearchQuery::new().with_mask(text))
            }
            SearchMode::Content => {
                ensure_non_empty(text, "Enter content to search for.")?;
                Ok(SearchQuery::new().with_content(text))
            }
            SearchMode::Regex => {
                ensure_non_empty(text, "Enter a regular expression.")?;
                validate_regex(text)?;
                Ok(SearchQuery::new().with_regex(text, RegexTarget::Name))
            }
            SearchMode::Size => {
                ensure_non_empty(text, "Enter a size filter.")?;
                Ok(SearchQuery::new().with_size(parse_size_filter(text)?))
            }
            SearchMode::Date => {
                ensure_non_empty(text, "Enter a date filter.")?;
                Ok(SearchQuery::new().with_modified(parse_time_filter(text)?))
            }
            SearchMode::Extension => {
                ensure_non_empty(text, "Enter a file extension.")?;
                let normalized = text.trim_start_matches('.');
                if normalized.is_empty()
                    || normalized.contains('/')
                    || normalized.contains('\\')
                    || normalized.chars().any(char::is_control)
                {
                    return Err(format!("Invalid extension '{text}'."));
                }
                Ok(SearchQuery::new().with_extension(normalized))
            }
            _ => Err(format!("Mode '{}' has no text query.", self.mode.label())),
        }
    }

    /// Validates the dialog and builds a background request.
    ///
    /// `root` is the active panel's directory and `current_file` the selected
    /// regular file, used as defaults for comparison modes.
    pub fn build_request(
        &self,
        root: &Path,
        current_file: Option<&Path>,
        tools: &ExternalTools,
    ) -> Result<SearchRequest, String> {
        match self.mode {
            SearchMode::Name
            | SearchMode::Mask
            | SearchMode::Content
            | SearchMode::Regex
            | SearchMode::Size
            | SearchMode::Date
            | SearchMode::Extension => {
                let query = self.build_query()?;
                let options = SearchOptions::new(root)
                    .recursive(self.recursive)
                    .include_hidden(self.include_hidden)
                    .query(query);
                Ok(SearchRequest::Search {
                    title: self.mode.label().to_owned(),
                    options: Box::new(options),
                    tools: tools.clone(),
                })
            }
            SearchMode::Duplicates => Ok(SearchRequest::Duplicates {
                root: Self::resolve_path(&self.input, root),
                recursive: self.recursive,
                include_hidden: self.include_hidden,
            }),
            SearchMode::EmptyDirectories => Ok(SearchRequest::EmptyDirectories {
                root: Self::resolve_path(&self.input, root),
            }),
            SearchMode::LargestFiles => {
                let limit = if self.input.trim().is_empty() {
                    20
                } else {
                    parse_positive_limit(self.input.trim())?
                };
                Ok(SearchRequest::LargestFiles {
                    root: root.to_path_buf(),
                    recursive: self.recursive,
                    include_hidden: self.include_hidden,
                    limit,
                })
            }
            SearchMode::DiskUsage => Ok(SearchRequest::DiskUsage {
                path: Self::resolve_path(&self.input, root),
            }),
            SearchMode::FreeSpace => Ok(SearchRequest::FreeSpace {
                path: Self::resolve_path(&self.input, root),
            }),
            SearchMode::SpaceAnalysis => Ok(SearchRequest::SpaceAnalysis {
                root: Self::resolve_path(&self.input, root),
                recursive: self.recursive,
                include_hidden: self.include_hidden,
                limit: 20,
            }),
            SearchMode::CompareDirectories => {
                let left = Self::resolve_path(&self.input, root);
                let right_text = self.second_input.trim();
                ensure_non_empty(right_text, "Enter the right directory path.")?;
                let right = Self::resolve_path(right_text, root);
                Ok(SearchRequest::CompareDirectories {
                    left,
                    right,
                    recursive: self.recursive,
                    include_hidden: self.include_hidden,
                })
            }
            SearchMode::CompareFiles => {
                let left = if self.input.trim().is_empty() {
                    current_file
                        .ok_or_else(|| {
                            "Select a file in the active panel or enter the left file path."
                                .to_owned()
                        })?
                        .to_path_buf()
                } else {
                    Self::resolve_path(&self.input, root)
                };
                let right_text = self.second_input.trim();
                ensure_non_empty(right_text, "Enter the right file path.")?;
                let right = Self::resolve_path(right_text, root);
                Ok(SearchRequest::CompareFiles { left, right })
            }
        }
    }

    /// Builds a validated saved filter from the current mode and inputs.
    pub fn to_saved_filter(&self) -> Result<SavedFilter, String> {
        let mode = self
            .mode
            .saved_mode()
            .ok_or_else(|| format!("Mode '{}' cannot be saved as a filter.", self.mode.label()))?;
        let name = self.save_name.trim();
        ensure_non_empty(name, "Enter a name for the saved filter.")?;
        if name.chars().any(char::is_control) {
            return Err("Saved filter name must not contain control characters.".to_owned());
        }
        let query = self.input.trim();
        ensure_non_empty(query, "Enter a filter value before saving.")?;
        if query.chars().any(char::is_control) {
            return Err("Saved filter query must not contain control characters.".to_owned());
        }
        // Validate the exact same syntax that would be executed.
        let _ = self.build_query()?;
        Ok(SavedFilter {
            name: name.to_owned(),
            mode,
            query: query.to_owned(),
            recursive: self.recursive,
            include_hidden: self.include_hidden,
        })
    }
}

/// Returns tools configured for the search worker.
#[must_use]
pub fn external_tools(config: &Config) -> ExternalTools {
    ExternalTools {
        ripgrep: config
            .search
            .ripgrep
            .as_ref()
            .filter(|value| !value.trim().is_empty())
            .map(Into::into),
        fd: config
            .search
            .fd
            .as_ref()
            .filter(|value| !value.trim().is_empty())
            .map(Into::into),
    }
}

fn ensure_non_empty(text: &str, message: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        Err(message.to_owned())
    } else {
        Ok(())
    }
}

fn validate_regex(pattern: &str) -> Result<(), String> {
    RegexBuilder::new(pattern)
        .case_insensitive(true)
        .build()
        .map(|_| ())
        .map_err(|error| format!("Invalid regex: {error}"))
}

fn parse_positive_limit(text: &str) -> Result<usize, String> {
    match text.parse::<usize>() {
        Ok(value) if (1..=10_000).contains(&value) => Ok(value),
        _ => Err("Limit must be a whole number between 1 and 10000.".to_owned()),
    }
}

/// Parses a human-readable byte size such as `1MiB`, `2M`, `1024` or `1.5GiB`.
pub fn parse_size_value(text: &str) -> Result<u64, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Size value is empty.".to_owned());
    }
    let number_end = text
        .char_indices()
        .find(|(_, character)| !character.is_ascii_digit() && *character != '.')
        .map_or(text.len(), |(index, _)| index);
    let number = &text[..number_end];
    let suffix = text[number_end..].trim().to_ascii_lowercase();
    if number.is_empty() {
        return Err(format!("Size value '{text}' has no number."));
    }
    let value: f64 = number
        .parse()
        .map_err(|_| format!("Invalid size number '{number}'."))?;
    if !value.is_finite() || value < 0.0 {
        return Err(format!("Invalid size number '{number}'."));
    }
    let factor: f64 = match suffix.as_str() {
        "" | "b" => 1.0,
        "k" | "kib" => 1024.0,
        "kb" => 1_000.0,
        "m" | "mib" => 1024.0 * 1024.0,
        "mb" => 1_000_000.0,
        "g" | "gib" => 1024.0 * 1024.0 * 1024.0,
        "gb" => 1_000_000_000.0,
        "t" | "tib" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        "tb" => 1_000_000_000_000.0,
        other => return Err(format!("Unknown size unit '{other}'.")),
    };
    let bytes = value * factor;
    if bytes > u64::MAX as f64 {
        return Err(format!("Size '{text}' is too large."));
    }
    Ok(bytes.round() as u64)
}

/// Parses a size comparison or range into an inclusive [`SizeFilter`].
pub fn parse_size_filter(text: &str) -> Result<SizeFilter, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Size filter is empty.".to_owned());
    }

    let (operator, remainder) = if let Some(rest) = text.strip_prefix(">=") {
        (">=", rest)
    } else if let Some(rest) = text.strip_prefix("<=") {
        ("<=", rest)
    } else if let Some(rest) = text.strip_prefix('>') {
        (">", rest)
    } else if let Some(rest) = text.strip_prefix('<') {
        ("<", rest)
    } else {
        ("=", text)
    };

    if operator == "=" {
        if let Some((low, high)) = remainder.split_once("..") {
            let min = parse_size_value(low)?;
            let max = parse_size_value(high)?;
            if min > max {
                return Err("Size range minimum is greater than maximum.".to_owned());
            }
            return Ok(SizeFilter {
                min: Some(min),
                max: Some(max),
            });
        }
    }

    let value = parse_size_value(remainder)?;
    match operator {
        ">=" => Ok(SizeFilter {
            min: Some(value),
            max: None,
        }),
        "<=" => Ok(SizeFilter {
            min: None,
            max: Some(value),
        }),
        ">" => {
            let min = value
                .checked_add(1)
                .ok_or_else(|| "Size comparison overflows.".to_owned())?;
            Ok(SizeFilter {
                min: Some(min),
                max: None,
            })
        }
        "<" => {
            if value == 0 {
                return Err("Size cannot be smaller than zero.".to_owned());
            }
            Ok(SizeFilter {
                min: None,
                max: Some(value - 1),
            })
        }
        _ => Ok(SizeFilter {
            min: Some(value),
            max: Some(value),
        }),
    }
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_prime = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn parse_date(text: &str) -> Result<i64, String> {
    let text = text.trim();
    let parts: Vec<&str> = text.split('-').collect();
    if parts.len() != 3 || parts[0].len() != 4 || parts[1].len() != 2 || parts[2].len() != 2 {
        return Err(format!("Invalid date '{text}'; expected YYYY-MM-DD."));
    }
    let year: i64 = parts[0]
        .parse()
        .map_err(|_| format!("Invalid year in '{text}'."))?;
    let month: i64 = parts[1]
        .parse()
        .map_err(|_| format!("Invalid month in '{text}'."))?;
    let day: i64 = parts[2]
        .parse()
        .map_err(|_| format!("Invalid day in '{text}'."))?;
    if !(1970..=9999).contains(&year) {
        return Err(format!("Year in '{text}' is outside 1970..9999."));
    }
    if !(1..=12).contains(&month) {
        return Err(format!("Invalid month in '{text}'."));
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => unreachable!(),
    };
    if day < 1 || day > days_in_month {
        return Err(format!("Invalid day in '{text}'."));
    }
    Ok(days_from_civil(year, month, day))
}

fn time_from_days(days: i64, seconds_in_day: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(days as u64 * 86_400 + seconds_in_day)
}

/// Parses a date comparison or range into an inclusive [`TimeFilter`].
///
/// Dates are interpreted as UTC days. A bare date matches that whole day,
/// `>=`/`<=` are inclusive, `>`/`<` exclude that day and `A..B` matches both
/// days inclusively.
pub fn parse_time_filter(text: &str) -> Result<TimeFilter, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Date filter is empty.".to_owned());
    }

    if let Some((low, high)) = text.split_once("..") {
        let low_days = parse_date(low)?;
        let high_days = parse_date(high)?;
        if low_days > high_days {
            return Err("Date range start is later than end.".to_owned());
        }
        return Ok(TimeFilter {
            after: Some(time_from_days(low_days, 0)),
            before: Some(time_from_days(high_days, 86_399)),
        });
    }

    if let Some(rest) = text.strip_prefix(">=") {
        let days = parse_date(rest)?;
        return Ok(TimeFilter {
            after: Some(time_from_days(days, 0)),
            before: None,
        });
    }
    if let Some(rest) = text.strip_prefix("<=") {
        let days = parse_date(rest)?;
        return Ok(TimeFilter {
            after: None,
            before: Some(time_from_days(days, 86_399)),
        });
    }
    if let Some(rest) = text.strip_prefix('>') {
        let days = parse_date(rest)?;
        return Ok(TimeFilter {
            after: Some(time_from_days(days, 86_400)),
            before: None,
        });
    }
    if let Some(rest) = text.strip_prefix('<') {
        let days = parse_date(rest)?;
        if days == 0 {
            return Err("Date is too early for a strict comparison.".to_owned());
        }
        return Ok(TimeFilter {
            after: None,
            before: Some(time_from_days(days - 1, 86_399)),
        });
    }

    let days = parse_date(text)?;
    Ok(TimeFilter {
        after: Some(time_from_days(days, 0)),
        before: Some(time_from_days(days, 86_399)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_text(dialog: &mut SearchDialog, text: &str) {
        for character in text.chars() {
            dialog.handle_input(SearchInput::Char(character));
        }
    }

    #[test]
    fn modes_cycle_both_ways_without_function_keys() {
        let mut dialog = SearchDialog::new();
        assert_eq!(dialog.mode(), SearchMode::Name);
        for expected in &SearchMode::ALL[1..] {
            dialog.handle_input(SearchInput::NextMode);
            assert_eq!(dialog.mode(), *expected);
        }
        dialog.handle_input(SearchInput::NextMode);
        assert_eq!(dialog.mode(), SearchMode::Name);
        dialog.handle_input(SearchInput::PreviousMode);
        assert_eq!(dialog.mode(), SearchMode::CompareFiles);
        for mode in SearchMode::ALL {
            assert!(!mode.label().is_empty());
            assert!(!mode.prompt().is_empty());
        }
        assert!(SearchMode::CompareDirectories.uses_second());
        assert!(SearchMode::CompareFiles.uses_second());
        assert!(!SearchMode::Name.uses_second());
    }

    #[test]
    fn field_cycling_and_checkbox_toggling_work() {
        let mut dialog = SearchDialog::new();
        assert_eq!(
            dialog.fields(),
            vec![
                SearchField::Query,
                SearchField::Recursive,
                SearchField::Hidden,
                SearchField::SaveName
            ]
        );
        dialog.handle_input(SearchInput::Char('a'));
        dialog.handle_input(SearchInput::Space);
        assert_eq!(dialog.input(), "a ");
        dialog.handle_input(SearchInput::NextField);
        assert_eq!(dialog.field(), SearchField::Recursive);
        dialog.handle_input(SearchInput::Space);
        assert!(!dialog.recursive());
        dialog.handle_input(SearchInput::NextField);
        dialog.handle_input(SearchInput::Space);
        assert!(dialog.include_hidden());
        dialog.handle_input(SearchInput::NextField);
        assert_eq!(dialog.field(), SearchField::SaveName);
        type_text(&mut dialog, "mine");
        assert_eq!(dialog.save_name(), "mine");
        dialog.handle_input(SearchInput::Backspace);
        assert_eq!(dialog.save_name(), "min");
        dialog.handle_input(SearchInput::NextField);
        assert_eq!(dialog.field(), SearchField::Query);

        dialog.set_mode(SearchMode::CompareFiles);
        assert_eq!(
            dialog.fields()[0..2],
            [SearchField::Query, SearchField::Second]
        );
        dialog.handle_input(SearchInput::NextField);
        dialog.handle_input(SearchInput::Char('b'));
        assert_eq!(dialog.second_input(), "b");
    }

    #[test]
    fn size_parser_accepts_units_ranges_and_comparisons() {
        assert_eq!(parse_size_value("1024").expect("bytes"), 1024);
        assert_eq!(parse_size_value("1KiB").expect("kib"), 1024);
        assert_eq!(parse_size_value("1.5 MiB").expect("mib"), 1_572_864);
        assert_eq!(parse_size_value("2kb").expect("kb"), 2000);
        assert_eq!(parse_size_value("1G").expect("g"), 1_073_741_824);

        assert_eq!(
            parse_size_filter(">=1MiB").expect("min"),
            SizeFilter {
                min: Some(1_048_576),
                max: None
            }
        );
        assert_eq!(
            parse_size_filter("<=10KiB").expect("max"),
            SizeFilter {
                min: None,
                max: Some(10_240)
            }
        );
        assert_eq!(
            parse_size_filter("1KiB..2KiB").expect("range"),
            SizeFilter {
                min: Some(1024),
                max: Some(2048)
            }
        );
        assert_eq!(
            parse_size_filter(">5").expect("gt"),
            SizeFilter {
                min: Some(6),
                max: None
            }
        );
        assert_eq!(
            parse_size_filter("<5").expect("lt"),
            SizeFilter {
                min: None,
                max: Some(4)
            }
        );
        assert_eq!(
            parse_size_filter("7").expect("exact"),
            SizeFilter {
                min: Some(7),
                max: Some(7)
            }
        );

        for invalid in ["", "abc", "1XB", ">=2MiB..3MiB", "3KiB..1KiB"] {
            assert!(parse_size_filter(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn date_parser_handles_leap_days_and_ranges() {
        assert_eq!(parse_date("1970-01-01").expect("epoch"), 0);
        assert_eq!(parse_date("2024-02-29").expect("leap"), 19_782);
        assert!(parse_date("2023-02-29").is_err());
        assert!(parse_date("2024-13-01").is_err());
        assert!(parse_date("2024-1-1").is_err());

        let range = parse_time_filter("2024-01-01..2024-01-02").expect("range");
        assert_eq!(
            range.after,
            Some(UNIX_EPOCH + Duration::from_secs(19_723 * 86_400))
        );
        assert_eq!(
            range.before,
            Some(UNIX_EPOCH + Duration::from_secs(19_724 * 86_400 + 86_399))
        );
        let from = parse_time_filter(">=2024-02-29").expect("from");
        assert_eq!(
            from.after,
            Some(UNIX_EPOCH + Duration::from_secs(19_782 * 86_400))
        );
        assert!(from.before.is_none());
        let day = parse_time_filter("2024-02-29").expect("single");
        assert!(day.after.is_some() && day.before.is_some());
        let strict = parse_time_filter(">2024-02-29").expect("strict");
        assert_eq!(
            strict.after,
            Some(UNIX_EPOCH + Duration::from_secs(19_783 * 86_400))
        );

        for invalid in ["", "yesterday", "2024-01-02..2024-01-01", ">=2023-02-29"] {
            assert!(parse_time_filter(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn build_request_uses_active_directory_and_tools() {
        let root = Path::new("/tmp/root");
        let tools = ExternalTools::with_ripgrep("rg");
        let mut dialog = SearchDialog::new();
        type_text(&mut dialog, "report");
        let request = dialog
            .build_request(root, None, &tools)
            .expect("name request");
        match request {
            SearchRequest::Search {
                title,
                options,
                tools,
            } => {
                assert_eq!(title, "Name");
                assert_eq!(options.root, root);
                assert_eq!(options.query.name.as_deref(), Some("report"));
                assert!(options.recursive);
                assert_eq!(tools.ripgrep.as_deref(), Some(std::ffi::OsStr::new("rg")));
            }
            other => panic!("unexpected request {other:?}"),
        }

        dialog.set_mode(SearchMode::Regex);
        type_text(&mut dialog, "[");
        assert!(
            dialog
                .build_request(root, None, &tools)
                .expect_err("bad regex")
                .contains("Invalid regex")
        );

        dialog.set_mode(SearchMode::CompareDirectories);
        type_text(&mut dialog, "left");
        assert!(dialog.build_request(root, None, &tools).is_err());
        dialog.handle_input(SearchInput::NextField);
        type_text(&mut dialog, "/abs/right");
        match dialog.build_request(root, None, &tools).expect("compare") {
            SearchRequest::CompareDirectories { left, right, .. } => {
                assert_eq!(left, root.join("left"));
                assert_eq!(right, PathBuf::from("/abs/right"));
            }
            other => panic!("unexpected request {other:?}"),
        }

        dialog.set_mode(SearchMode::CompareFiles);
        let current = Path::new("/tmp/root/file.txt");
        dialog.handle_input(SearchInput::NextField);
        type_text(&mut dialog, "other.txt");
        match dialog
            .build_request(root, Some(current), &tools)
            .expect("compare files")
        {
            SearchRequest::CompareFiles { left, right } => {
                assert_eq!(left, current);
                assert_eq!(right, root.join("other.txt"));
            }
            other => panic!("unexpected request {other:?}"),
        }
    }

    #[test]
    fn saved_filter_requires_valid_search_mode_and_name() {
        let mut dialog = SearchDialog::new();
        type_text(&mut dialog, "notes");
        assert!(dialog.to_saved_filter().expect_err("name").contains("name"));

        dialog.handle_input(SearchInput::NextField);
        dialog.handle_input(SearchInput::NextField);
        dialog.handle_input(SearchInput::NextField);
        type_text(&mut dialog, "Text notes");
        let filter = dialog.to_saved_filter().expect("saved filter");
        assert_eq!(filter.name, "Text notes");
        assert_eq!(filter.mode, SavedFilterMode::Name);
        assert_eq!(filter.query, "notes");
        assert!(filter.recursive);
        assert!(!filter.include_hidden);

        dialog.set_mode(SearchMode::Size);
        type_text(&mut dialog, "nonsense");
        dialog.handle_input(SearchInput::NextField);
        dialog.handle_input(SearchInput::NextField);
        dialog.handle_input(SearchInput::NextField);
        type_text(&mut dialog, "Size bad");
        assert!(dialog.to_saved_filter().is_err());

        dialog.set_mode(SearchMode::Duplicates);
        dialog.handle_input(SearchInput::NextField);
        dialog.handle_input(SearchInput::NextField);
        dialog.handle_input(SearchInput::NextField);
        type_text(&mut dialog, "Dupes");
        assert!(dialog.to_saved_filter().is_err());
    }

    #[test]
    fn external_tools_follow_configuration() {
        let mut config = Config::default();
        assert!(!external_tools(&config).is_enabled());
        config.search.ripgrep = Some("rg".to_owned());
        config.search.fd = Some("fd".to_owned());
        let tools = external_tools(&config);
        assert_eq!(tools.ripgrep.as_deref(), Some(std::ffi::OsStr::new("rg")));
        assert_eq!(tools.fd.as_deref(), Some(std::ffi::OsStr::new("fd")));
        config.search.ripgrep = Some("  ".to_owned());
        assert!(external_tools(&config).ripgrep.is_none());
    }
}
