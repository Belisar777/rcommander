//! Search query model and the internal search engine (features 073–081).
//!
//! Filters are evaluated in a fixed order: cheap metadata checks first, then
//! file content when needed. Names, masks and content searches are
//! case-insensitive, matching the behaviour of panel quick filtering and
//! selection. Hidden entries are skipped unless explicitly requested, and
//! symbolic links are never traversed as directories.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rcommander_core::{FileKind, FileMetadata};
use regex::{Regex, RegexBuilder};

use crate::error::{Result, SearchError};
use crate::walk::{BINARY_SNIFF_BYTES, WalkControl, metadata_for_path, walk_tree};

/// Default upper bound on returned results for interactive searches.
pub const DEFAULT_MAX_RESULTS: usize = 10_000;

/// Maximum bytes kept from a single line while scanning file content.
const MAX_LINE_BYTES: usize = 1024 * 1024;
/// Maximum characters in a content match snippet.
const MAX_SNIPPET_CHARS: usize = 120;
/// Characters of context kept before a match inside a snippet.
const SNIPPET_CONTEXT_BEFORE: usize = 40;

/// Which field a regular expression filter applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RegexTarget {
    /// Match the regular expression against the entry name.
    #[default]
    Name,
    /// Match the regular expression against each line of file content.
    Content,
}

/// Inclusive size range in bytes for regular files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SizeFilter {
    /// Smallest allowed size, inclusive.
    pub min: Option<u64>,
    /// Largest allowed size, inclusive.
    pub max: Option<u64>,
}

impl SizeFilter {
    /// Creates a lower bound filter.
    #[must_use]
    pub const fn at_least(bytes: u64) -> Self {
        Self {
            min: Some(bytes),
            max: None,
        }
    }

    /// Creates an upper bound filter.
    #[must_use]
    pub const fn at_most(bytes: u64) -> Self {
        Self {
            min: None,
            max: Some(bytes),
        }
    }

    /// Creates a range filter with inclusive bounds.
    #[must_use]
    pub const fn between(min: u64, max: u64) -> Self {
        Self {
            min: Some(min),
            max: Some(max),
        }
    }
}

/// Inclusive modification time range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TimeFilter {
    /// Earliest modification time accepted, inclusive.
    pub after: Option<SystemTime>,
    /// Latest modification time accepted, inclusive.
    pub before: Option<SystemTime>,
}

impl TimeFilter {
    /// Creates a lower bound filter.
    #[must_use]
    pub const fn after(time: SystemTime) -> Self {
        Self {
            after: Some(time),
            before: None,
        }
    }

    /// Creates an upper bound filter.
    #[must_use]
    pub const fn before(time: SystemTime) -> Self {
        Self {
            after: None,
            before: Some(time),
        }
    }

    /// Creates a range filter with inclusive bounds.
    #[must_use]
    pub const fn between(after: SystemTime, before: SystemTime) -> Self {
        Self {
            after: Some(after),
            before: Some(before),
        }
    }
}

/// Filters applied to entries found during a search.
///
/// All set filters must match. Filters that need file type, content, size,
/// extension or modification time only consider regular files; directories
/// can still match name, mask and name-regex filters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchQuery {
    /// Case-insensitive substring of the entry name (feature 075).
    pub name: Option<String>,
    /// Case-insensitive wildcard mask with `*` and `?` (feature 076).
    pub mask: Option<String>,
    /// Case-insensitive literal text searched in file content (feature 077).
    pub content: Option<String>,
    /// Regular expression applied to the selected [`RegexTarget`]
    /// (feature 078).
    pub regex: Option<String>,
    /// Field the regular expression applies to.
    pub regex_target: RegexTarget,
    /// Case-insensitive file extension without a leading dot (feature 081).
    pub extension: Option<String>,
    /// Inclusive size bounds (feature 079).
    pub size: Option<SizeFilter>,
    /// Inclusive modification time bounds (feature 080).
    pub modified: Option<TimeFilter>,
}

impl SearchQuery {
    /// Creates an empty query that matches every traversed entry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the name substring filter.
    #[must_use]
    pub fn with_name(mut self, value: impl Into<String>) -> Self {
        self.name = Some(value.into());
        self
    }

    /// Sets the wildcard mask filter.
    #[must_use]
    pub fn with_mask(mut self, value: impl Into<String>) -> Self {
        self.mask = Some(value.into());
        self
    }

    /// Sets the content substring filter.
    #[must_use]
    pub fn with_content(mut self, value: impl Into<String>) -> Self {
        self.content = Some(value.into());
        self
    }

    /// Sets the regular expression filter and target.
    #[must_use]
    pub fn with_regex(mut self, value: impl Into<String>, target: RegexTarget) -> Self {
        self.regex = Some(value.into());
        self.regex_target = target;
        self
    }

    /// Sets the extension filter.
    #[must_use]
    pub fn with_extension(mut self, value: impl Into<String>) -> Self {
        self.extension = Some(value.into());
        self
    }

    /// Sets the size filter.
    #[must_use]
    pub fn with_size(mut self, value: SizeFilter) -> Self {
        self.size = Some(value);
        self
    }

    /// Sets the modification time filter.
    #[must_use]
    pub fn with_modified(mut self, value: TimeFilter) -> Self {
        self.modified = Some(value);
        self
    }

    /// True when no filter is set.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.mask.is_none()
            && self.content.is_none()
            && self.regex.is_none()
            && self.extension.is_none()
            && self.size.is_none()
            && self.modified.is_none()
    }
}

/// Parameters for one search run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchOptions {
    /// Directory where the search starts.
    pub root: PathBuf,
    /// Whether subdirectories are searched (feature 074).
    pub recursive: bool,
    /// Whether entries starting with a dot are included.
    pub include_hidden: bool,
    /// Maximum number of results, or `None` for no limit.
    pub max_results: Option<usize>,
    /// Filters applied to every entry (feature 073).
    pub query: SearchQuery,
}

impl SearchOptions {
    /// Creates non-recursive, hidden-skipping options with the default limit.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            recursive: false,
            include_hidden: false,
            max_results: Some(DEFAULT_MAX_RESULTS),
            query: SearchQuery::new(),
        }
    }

    /// Enables or disables recursive traversal.
    #[must_use]
    pub const fn recursive(mut self, recursive: bool) -> Self {
        self.recursive = recursive;
        self
    }

    /// Enables or disables hidden entries.
    #[must_use]
    pub const fn include_hidden(mut self, include_hidden: bool) -> Self {
        self.include_hidden = include_hidden;
        self
    }

    /// Sets the result limit; `None` removes the limit.
    #[must_use]
    pub const fn max_results(mut self, max_results: Option<usize>) -> Self {
        self.max_results = max_results;
        self
    }

    /// Sets the query filters.
    #[must_use]
    pub fn query(mut self, query: SearchQuery) -> Self {
        self.query = query;
        self
    }
}

/// Information about where a content filter matched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentMatch {
    /// One-based line number of the match.
    pub line: u64,
    /// Bounded excerpt of the matching line.
    pub snippet: String,
}

/// One entry returned by a search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResult {
    /// Exact path of the entry.
    pub path: PathBuf,
    /// Path relative to the search root when available.
    pub relative_path: PathBuf,
    /// Exact file name as stored by the filesystem.
    pub name: std::ffi::OsString,
    /// Metadata of the entry without following its final symbolic link.
    pub metadata: FileMetadata,
    /// Match position when content was searched.
    pub content_match: Option<ContentMatch>,
}

/// Outcome of a complete search run.
#[derive(Debug, Default)]
pub struct SearchReport {
    /// Matching entries in deterministic traversal order.
    pub results: Vec<SearchResult>,
    /// Errors encountered while reading individual entries or directories.
    pub errors: Vec<SearchError>,
    /// Number of files skipped because they looked binary.
    pub skipped_binary: usize,
    /// True when more matches existed than the configured limit allowed.
    pub truncated: bool,
}

impl SearchReport {
    /// True when no entry matched.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.results.is_empty()
    }
}

/// Compiled form of [`SearchQuery`].
pub(crate) struct CompiledQuery {
    name_lower: Option<String>,
    mask_lower: Option<String>,
    content_lower: Option<String>,
    regex: Option<Regex>,
    regex_target: RegexTarget,
    extension_lower: Option<String>,
    size: Option<SizeFilter>,
    modified: Option<TimeFilter>,
    file_only: bool,
}

/// Result of evaluating one candidate entry.
pub(crate) enum Evaluation {
    /// The entry matched, optionally with a content match location.
    Match(Option<ContentMatch>),
    /// The entry did not match.
    NoMatch,
    /// The entry was a binary file skipped by a content filter.
    SkippedBinary,
}

fn require_non_blank<'a>(field: &str, value: Option<&'a str>) -> Result<Option<&'a str>> {
    match value {
        Some(text) if text.trim().is_empty() => Err(SearchError::InvalidQuery {
            message: format!("{field} filter must not be empty"),
        }),
        other => Ok(other),
    }
}

impl CompiledQuery {
    /// Validates and compiles a query.
    pub(crate) fn compile(query: &SearchQuery) -> Result<Self> {
        let name_lower = require_non_blank("name", query.name.as_deref())?.map(str::to_lowercase);
        let mask_lower = require_non_blank("mask", query.mask.as_deref())?
            .map(|text| text.trim().to_lowercase());
        let content_lower =
            require_non_blank("content", query.content.as_deref())?.map(str::to_lowercase);

        let regex = match require_non_blank("regex", query.regex.as_deref())? {
            Some(pattern) => Some(
                RegexBuilder::new(pattern)
                    .case_insensitive(true)
                    .build()
                    .map_err(|error| SearchError::InvalidPattern {
                        pattern: pattern.to_owned(),
                        message: error.to_string(),
                    })?,
            ),
            None => None,
        };

        let extension_lower = match require_non_blank("extension", query.extension.as_deref())? {
            Some(raw) => {
                let normalized = raw.trim().trim_start_matches('.').to_lowercase();
                if normalized.is_empty()
                    || normalized.contains('/')
                    || normalized.contains('\\')
                    || normalized.contains('\0')
                {
                    return Err(SearchError::InvalidQuery {
                        message: format!("invalid extension filter '{raw}'"),
                    });
                }
                Some(normalized)
            }
            None => None,
        };

        let size = match query.size {
            Some(size) => {
                if size.min.is_none() && size.max.is_none() {
                    return Err(SearchError::InvalidQuery {
                        message: "size filter needs a minimum or maximum".to_owned(),
                    });
                }
                if let (Some(min), Some(max)) = (size.min, size.max)
                    && min > max
                {
                    return Err(SearchError::InvalidQuery {
                        message: format!("size minimum {min} is greater than maximum {max}"),
                    });
                }
                Some(size)
            }
            None => None,
        };

        let modified = match query.modified {
            Some(time) => {
                if time.after.is_none() && time.before.is_none() {
                    return Err(SearchError::InvalidQuery {
                        message: "modified filter needs a start or end time".to_owned(),
                    });
                }
                if let (Some(after), Some(before)) = (time.after, time.before)
                    && after > before
                {
                    return Err(SearchError::InvalidQuery {
                        message: "modified start is later than end".to_owned(),
                    });
                }
                Some(time)
            }
            None => None,
        };

        let content_regex = query.regex_target == RegexTarget::Content && query.regex.is_some();
        let file_only = content_lower.is_some()
            || content_regex
            || extension_lower.is_some()
            || size.is_some()
            || modified.is_some();

        Ok(Self {
            name_lower,
            mask_lower,
            content_lower,
            regex,
            regex_target: query.regex_target,
            extension_lower,
            size,
            modified,
            file_only,
        })
    }

    /// True when content must be read to evaluate the query.
    pub(crate) fn requires_content(&self) -> bool {
        self.content_lower.is_some()
            || (self.regex_target == RegexTarget::Content && self.regex.is_some())
    }

    /// True when the regex applies to file content rather than the name.
    pub(crate) fn has_content_regex(&self) -> bool {
        self.regex_target == RegexTarget::Content && self.regex.is_some()
    }

    /// Pattern for content tools when a content regex is set.
    pub(crate) fn content_regex_pattern(&self) -> Option<String> {
        self.has_content_regex()
            .then_some(self.regex.as_ref())
            .flatten()
            .map(Regex::as_str)
            .map(str::to_owned)
    }

    /// Literal content pattern, when configured.
    pub(crate) fn content_pattern(&self) -> Option<&str> {
        self.content_lower.as_deref()
    }

    /// Evaluates one entry against all configured filters.
    pub(crate) fn evaluate_entry(
        &self,
        path: &Path,
        name: &OsStr,
        metadata: &FileMetadata,
    ) -> Result<Evaluation> {
        if self.file_only && metadata.kind != FileKind::Regular {
            return Ok(Evaluation::NoMatch);
        }

        // A lossy conversion can turn a real non-UTF8 byte into U+FFFD and
        // produce a false name/regex match. Keep the OsStr for all path
        // decisions; Unicode text filters only apply to valid UTF-8 names.
        let name_text = name.to_str();
        let has_name_filter = self.name_lower.is_some()
            || self.mask_lower.is_some()
            || self.extension_lower.is_some()
            || (self.regex_target == RegexTarget::Name && self.regex.is_some());
        if has_name_filter && name_text.is_none() {
            return Ok(Evaluation::NoMatch);
        }
        let lower = name_text.map(str::to_lowercase);

        if let Some(name_filter) = &self.name_lower
            && !lower
                .as_deref()
                .is_some_and(|name| name.contains(name_filter))
        {
            return Ok(Evaluation::NoMatch);
        }

        if let Some(mask) = &self.mask_lower
            && !lower
                .as_deref()
                .is_some_and(|name| mask_matches(mask, name))
        {
            return Ok(Evaluation::NoMatch);
        }

        if let Some(extension) = &self.extension_lower {
            let suffix = format!(".{extension}");
            if !lower
                .as_deref()
                .is_some_and(|name| name.len() > suffix.len() && name.ends_with(&suffix))
            {
                return Ok(Evaluation::NoMatch);
            }
        }

        if let Some(size) = self.size
            && (size.min.is_some_and(|min| metadata.size < min)
                || size.max.is_some_and(|max| metadata.size > max))
        {
            return Ok(Evaluation::NoMatch);
        }

        if let Some(time) = self.modified {
            let Some(modified) = metadata.modified else {
                return Ok(Evaluation::NoMatch);
            };
            if time.after.is_some_and(|after| modified < after)
                || time.before.is_some_and(|before| modified > before)
            {
                return Ok(Evaluation::NoMatch);
            }
        }

        if self.regex_target == RegexTarget::Name
            && let Some(regex) = &self.regex
            && !name_text.is_some_and(|name| regex.is_match(name))
        {
            return Ok(Evaluation::NoMatch);
        }

        if !self.requires_content() {
            return Ok(Evaluation::Match(None));
        }

        if metadata.kind != FileKind::Regular {
            return Ok(Evaluation::NoMatch);
        }

        let content_regex = if self.regex_target == RegexTarget::Content {
            self.regex.as_ref()
        } else {
            None
        };
        let scan = scan_content(path, self.content_lower.as_deref(), content_regex)?;
        if scan.binary {
            return Ok(Evaluation::SkippedBinary);
        }
        if self.content_lower.is_some() && !scan.literal_found {
            return Ok(Evaluation::NoMatch);
        }
        if content_regex.is_some() && !scan.regex_found {
            return Ok(Evaluation::NoMatch);
        }

        Ok(Evaluation::Match(scan.content_info.or(scan.regex_info)))
    }
}

/// Validates options that are independent of the query filters.
pub(crate) fn validate_options(options: &SearchOptions) -> Result<()> {
    if options.max_results == Some(0) {
        return Err(SearchError::InvalidQuery {
            message: "result limit must be greater than zero".to_owned(),
        });
    }
    Ok(())
}

/// Checks that the search root exists and is a directory.
pub(crate) fn validate_root(root: &Path) -> Result<()> {
    match fs::metadata(root) {
        Ok(metadata) if metadata.is_dir() => Ok(()),
        Ok(_) => Err(SearchError::NotDirectory {
            path: root.to_path_buf(),
        }),
        Err(error) => Err(SearchError::io(root, error)),
    }
}

/// Builds a result with a root-relative path when possible.
pub(crate) fn make_result(
    root: &Path,
    path: &Path,
    name: &OsStr,
    metadata: &FileMetadata,
    content_match: Option<ContentMatch>,
) -> SearchResult {
    let relative_path = path
        .strip_prefix(root)
        .map_or_else(|_| path.to_path_buf(), Path::to_path_buf);
    SearchResult {
        path: path.to_path_buf(),
        relative_path,
        name: name.to_os_string(),
        metadata: metadata.clone(),
        content_match,
    }
}

/// Adds a result unless the configured limit is already full.
///
/// Returns `false` when the caller should stop searching because the limit
/// was reached and another match was found.
pub(crate) fn record_result(
    report: &mut SearchReport,
    max_results: Option<usize>,
    result: SearchResult,
) -> bool {
    if max_results.is_some_and(|max| report.results.len() >= max) {
        report.truncated = true;
        return false;
    }
    report.results.push(result);
    true
}

/// Searches `options.root` using the internal traversal engine.
pub fn search(options: &SearchOptions) -> Result<SearchReport> {
    let compiled = CompiledQuery::compile(&options.query)?;
    validate_options(options)?;
    validate_root(&options.root)?;

    let mut report = SearchReport::default();
    let mut errors = Vec::new();

    walk_tree(
        &options.root,
        options.recursive,
        options.include_hidden,
        &mut errors,
        |path, name, metadata| {
            match compiled.evaluate_entry(path, name, metadata) {
                Ok(Evaluation::Match(content_match)) => {
                    let result = make_result(&options.root, path, name, metadata, content_match);
                    if !record_result(&mut report, options.max_results, result) {
                        return WalkControl::Stop;
                    }
                }
                Ok(Evaluation::NoMatch) => {}
                Ok(Evaluation::SkippedBinary) => report.skipped_binary += 1,
                Err(error) => report.errors.push(error),
            }
            WalkControl::Continue
        },
    );
    report.errors.extend(errors);

    Ok(report)
}

/// Case-insensitive wildcard matching supporting `*` and `?`.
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

struct ScanResult {
    binary: bool,
    literal_found: bool,
    regex_found: bool,
    content_info: Option<ContentMatch>,
    regex_info: Option<ContentMatch>,
}

impl ScanResult {
    fn binary() -> Self {
        Self {
            binary: true,
            literal_found: false,
            regex_found: false,
            content_info: None,
            regex_info: None,
        }
    }

    fn text() -> Self {
        Self {
            binary: false,
            literal_found: false,
            regex_found: false,
            content_info: None,
            regex_info: None,
        }
    }
}

fn scan_content(
    path: &Path,
    literal_lower: Option<&str>,
    regex: Option<&Regex>,
) -> Result<ScanResult> {
    let mut file = File::open(path).map_err(|error| SearchError::io(path, error))?;
    let sniffed = {
        let mut limited = (&mut file).take(BINARY_SNIFF_BYTES as u64);
        let mut buffer = Vec::new();
        limited
            .read_to_end(&mut buffer)
            .map_err(|error| SearchError::io(path, error))?;
        buffer
    };
    if sniffed.contains(&0) {
        return Ok(ScanResult::binary());
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|error| SearchError::io(path, error))?;

    let want_literal = literal_lower.is_some();
    let want_regex = regex.is_some();
    let mut result = ScanResult::text();

    let mut inspect = |line: &str, line_number: u64| -> bool {
        if let Some(literal) = literal_lower
            && !result.literal_found
            && let Some(start) = find_literal_start(line, literal)
        {
            result.literal_found = true;
            result.content_info = Some(ContentMatch {
                line: line_number,
                snippet: snippet_for(line, start),
            });
        }
        if let Some(regex) = regex
            && !result.regex_found
            && let Some(found) = regex.find(line)
        {
            result.regex_found = true;
            let start = line[..found.start()].chars().count();
            result.regex_info = Some(ContentMatch {
                line: line_number,
                snippet: snippet_for(line, start),
            });
        }
        (!want_literal || result.literal_found) && (!want_regex || result.regex_found)
    };

    let mut reader = BufReader::with_capacity(BINARY_SNIFF_BYTES, file);
    let mut line_number = 1_u64;
    let mut line_buffer = Vec::new();
    let mut overflow = false;

    loop {
        let (consumed, newline) = {
            let available = reader
                .fill_buf()
                .map_err(|error| SearchError::io(path, error))?;
            if available.is_empty() {
                break;
            }
            let split = available.iter().position(|&byte| byte == b'\n');
            let chunk = split.map_or(available, |index| &available[..index]);
            let consumed = split.map_or(available.len(), |index| index + 1);
            if !overflow {
                let room = MAX_LINE_BYTES.saturating_sub(line_buffer.len());
                if chunk.len() <= room {
                    line_buffer.extend_from_slice(chunk);
                } else {
                    line_buffer.extend_from_slice(&chunk[..room]);
                    overflow = true;
                }
            }
            (consumed, split.is_some())
        };
        reader.consume(consumed);

        if newline {
            let line = String::from_utf8_lossy(&line_buffer);
            let done = inspect(&line, line_number);
            line_number += 1;
            line_buffer.clear();
            overflow = false;
            if done {
                break;
            }
        }
    }

    if !line_buffer.is_empty() || overflow {
        let line = String::from_utf8_lossy(&line_buffer);
        inspect(&line, line_number);
    }

    Ok(result)
}

fn find_literal_start(line: &str, literal_lower: &str) -> Option<usize> {
    let lower = line.to_lowercase();
    let byte_index = lower.find(literal_lower)?;
    Some(lower[..byte_index].chars().count())
}

fn snippet_for(line: &str, match_start: usize) -> String {
    let clean = line.trim_end_matches('\r');
    let chars: Vec<char> = clean.chars().collect();
    if chars.len() <= MAX_SNIPPET_CHARS {
        return clean.trim().to_owned();
    }

    let match_start = match_start.min(chars.len().saturating_sub(1));
    let mut start = match_start.saturating_sub(SNIPPET_CONTEXT_BEFORE);
    if start + MAX_SNIPPET_CHARS > chars.len() {
        start = chars.len() - MAX_SNIPPET_CHARS;
    }
    let end = (start + MAX_SNIPPET_CHARS).min(chars.len());

    let mut snippet = String::new();
    if start > 0 {
        snippet.push('…');
    }
    snippet.extend(&chars[start..end]);
    if end < chars.len() {
        snippet.push('…');
    }
    snippet
}

/// Reads metadata for a single path without following the final symlink.
pub fn stat_entry(path: &Path) -> Result<(std::ffi::OsString, FileMetadata)> {
    let metadata = metadata_for_path(path)?;
    let name = path
        .file_name()
        .ok_or_else(|| SearchError::InvalidQuery {
            message: format!("path has no file name: {}", path.display()),
        })?
        .to_os_string();
    Ok((name, metadata))
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::time::Duration;

    use tempfile::TempDir;

    use super::*;

    fn write_file(root: &Path, relative: &str, contents: &[u8]) -> PathBuf {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(&path, contents).expect("write fixture");
        path
    }

    fn names(report: &SearchReport) -> Vec<String> {
        report
            .results
            .iter()
            .map(|result| result.name.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn quick_non_recursive_name_search_skips_hidden_and_nested() {
        let temp = TempDir::new().expect("tempdir");
        write_file(temp.path(), "photo.jpg", b"x");
        write_file(temp.path(), "Photos.txt", b"x");
        write_file(temp.path(), ".photo-hidden", b"x");
        write_file(temp.path(), "nested/photo-nested.jpg", b"x");

        let options = SearchOptions::new(temp.path()).query(SearchQuery::new().with_name("PHOTO"));
        let report = search(&options).expect("search");

        assert_eq!(names(&report), vec!["Photos.txt", "photo.jpg"]);
        assert_eq!(report.results[0].relative_path, PathBuf::from("Photos.txt"));
        assert!(report.results[0].metadata.kind == FileKind::Regular);
        assert!(!report.truncated);
        assert!(report.errors.is_empty());
    }

    #[test]
    fn recursive_search_includes_hidden_on_request_and_nested_entries() {
        let temp = TempDir::new().expect("tempdir");
        write_file(temp.path(), "top.txt", b"x");
        write_file(temp.path(), "sub/nested.txt", b"x");
        write_file(temp.path(), ".hidden/secret.txt", b"x");

        let recursive = SearchOptions::new(temp.path())
            .recursive(true)
            .query(SearchQuery::new().with_name("txt"));
        let report = search(&recursive).expect("search");
        assert_eq!(names(&report), vec!["top.txt", "nested.txt"]);

        let with_hidden = recursive.clone().include_hidden(true);
        let report = search(&with_hidden).expect("search");
        assert_eq!(names(&report), vec!["top.txt", "secret.txt", "nested.txt"]);
    }

    #[test]
    fn mask_supports_wildcards_case_insensitively() {
        let temp = TempDir::new().expect("tempdir");
        write_file(temp.path(), "photo-01.JPG", b"x");
        write_file(temp.path(), "photo-1.jpg", b"x");
        write_file(temp.path(), "notes.txt", b"x");

        let options =
            SearchOptions::new(temp.path()).query(SearchQuery::new().with_mask("PHOTO-??.jpg"));
        let report = search(&options).expect("search");
        assert_eq!(names(&report), vec!["photo-01.JPG"]);
    }

    #[test]
    fn content_search_reports_line_and_case_insensitive_snippet() {
        let temp = TempDir::new().expect("tempdir");
        write_file(
            temp.path(),
            "notes.txt",
            b"first line\nSecond line with NEEDLE inside\nthird\n",
        );
        write_file(temp.path(), "other.txt", b"nothing here\n");

        let options =
            SearchOptions::new(temp.path()).query(SearchQuery::new().with_content("needle"));
        let report = search(&options).expect("search");

        assert_eq!(names(&report), vec!["notes.txt"]);
        let content = report.results[0]
            .content_match
            .as_ref()
            .expect("content match");
        assert_eq!(content.line, 2);
        assert!(content.snippet.contains("NEEDLE"), "{}", content.snippet);
        assert_eq!(report.skipped_binary, 0);
        assert!(report.errors.is_empty());
    }

    #[test]
    fn content_search_skips_binary_files() {
        let temp = TempDir::new().expect("tempdir");
        write_file(temp.path(), "binary.dat", b"needle\0more");
        write_file(temp.path(), "plain.txt", b"needle");
        write_file(temp.path(), "small.bin", b"nul\0");

        let options =
            SearchOptions::new(temp.path()).query(SearchQuery::new().with_content("needle"));
        let report = search(&options).expect("search");

        assert_eq!(names(&report), vec!["plain.txt"]);
        assert_eq!(report.skipped_binary, 2);
    }

    #[test]
    fn regex_filters_name_or_content_with_invalid_pattern_error() {
        let temp = TempDir::new().expect("tempdir");
        write_file(temp.path(), "Report-2026.txt", b"alpha\nvalue=42\n");
        write_file(temp.path(), "photo.txt", b"beta\n");

        let name_options = SearchOptions::new(temp.path())
            .query(SearchQuery::new().with_regex("^report-\\d+", RegexTarget::Name));
        let report = search(&name_options).expect("search");
        assert_eq!(names(&report), vec!["Report-2026.txt"]);

        let content_options = SearchOptions::new(temp.path())
            .query(SearchQuery::new().with_regex("value=\\d+", RegexTarget::Content));
        let report = search(&content_options).expect("search");
        assert_eq!(names(&report), vec!["Report-2026.txt"]);
        assert_eq!(
            report.results[0]
                .content_match
                .as_ref()
                .map(|found| found.line),
            Some(2)
        );

        let invalid = SearchOptions::new(temp.path())
            .query(SearchQuery::new().with_regex("[", RegexTarget::Name));
        let error = search(&invalid).expect_err("invalid regex must fail");
        assert!(
            matches!(error, SearchError::InvalidPattern { ref pattern, .. } if pattern == "["),
            "error: {error}"
        );
    }

    #[test]
    fn filters_for_extension_size_and_modified_combine() {
        let temp = TempDir::new().expect("tempdir");
        write_file(temp.path(), "small.jpg", b"1234");
        write_file(temp.path(), "large.JPG", b"0123456789abcdef");
        write_file(temp.path(), "medium.png", b"0123456789");
        let dir = temp.path().join("folder.jpg");
        fs::create_dir(&dir).expect("create dir");

        let options = SearchOptions::new(temp.path()).query(
            SearchQuery::new()
                .with_extension("jpg")
                .with_size(SizeFilter::between(4, 10))
                .with_modified(TimeFilter::after(
                    SystemTime::now() - Duration::from_secs(60),
                ))
                .with_content("34"),
        );
        let report = search(&options).expect("search");
        assert_eq!(names(&report), vec!["small.jpg"]);

        let extension_only =
            SearchOptions::new(temp.path()).query(SearchQuery::new().with_extension(".jpg"));
        assert_eq!(
            names(&search(&extension_only).expect("search")),
            vec!["large.JPG", "small.jpg"]
        );
    }

    #[test]
    fn size_and_time_filters_respect_bounds_and_validation() {
        let temp = TempDir::new().expect("tempdir");
        write_file(temp.path(), "a.bin", b"1234");
        write_file(temp.path(), "b.bin", b"12345678");

        let at_least = SearchOptions::new(temp.path())
            .query(SearchQuery::new().with_size(SizeFilter::at_least(5)));
        assert_eq!(names(&search(&at_least).expect("search")), vec!["b.bin"]);

        let at_most = SearchOptions::new(temp.path())
            .query(SearchQuery::new().with_size(SizeFilter::at_most(5)));
        assert_eq!(names(&search(&at_most).expect("search")), vec!["a.bin"]);

        let future = SearchOptions::new(temp.path()).query(SearchQuery::new().with_modified(
            TimeFilter::after(SystemTime::now() + Duration::from_secs(3600)),
        ));
        assert!(search(&future).expect("search").is_empty());

        let past = SearchOptions::new(temp.path()).query(SearchQuery::new().with_modified(
            TimeFilter::before(SystemTime::now() - Duration::from_secs(60)),
        ));
        assert!(search(&past).expect("search").is_empty());

        let invalid_range = SearchOptions::new(temp.path())
            .query(SearchQuery::new().with_size(SizeFilter::between(10, 5)));
        assert!(matches!(
            search(&invalid_range),
            Err(SearchError::InvalidQuery { .. })
        ));

        let now = SystemTime::now();
        let invalid_time = SearchOptions::new(temp.path()).query(
            SearchQuery::new()
                .with_modified(TimeFilter::between(now, now - Duration::from_secs(5))),
        );
        assert!(matches!(
            search(&invalid_time),
            Err(SearchError::InvalidQuery { .. })
        ));
    }

    #[test]
    fn blank_and_contradictory_filters_are_rejected() {
        let temp = TempDir::new().expect("tempdir");
        write_file(temp.path(), "a.txt", b"x");

        for query in [
            SearchQuery::new().with_name("  "),
            SearchQuery::new().with_mask(""),
            SearchQuery::new().with_content("  "),
            SearchQuery::new().with_extension("..."),
            SearchQuery::new().with_extension("a/b"),
        ] {
            let options = SearchOptions::new(temp.path()).query(query);
            assert!(matches!(
                search(&options),
                Err(SearchError::InvalidQuery { .. })
            ));
        }

        let zero_limit = SearchOptions::new(temp.path()).max_results(Some(0));
        assert!(matches!(
            search(&zero_limit),
            Err(SearchError::InvalidQuery { .. })
        ));

        let empty_size = SearchOptions::new(temp.path())
            .query(SearchQuery::new().with_size(SizeFilter::default()));
        assert!(matches!(
            search(&empty_size),
            Err(SearchError::InvalidQuery { .. })
        ));
    }

    #[test]
    fn limit_marks_truncation_only_when_another_match_exists() {
        let temp = TempDir::new().expect("tempdir");
        for index in 0..5 {
            write_file(temp.path(), &format!("file-{index}.txt"), b"x");
        }

        let limited = SearchOptions::new(temp.path())
            .max_results(Some(2))
            .query(SearchQuery::new().with_name("file-"));
        let report = search(&limited).expect("search");
        assert_eq!(report.results.len(), 2);
        assert!(report.truncated);

        let exact = SearchOptions::new(temp.path())
            .max_results(Some(5))
            .query(SearchQuery::new().with_name("file-"));
        let report = search(&exact).expect("search");
        assert_eq!(report.results.len(), 5);
        assert!(!report.truncated);

        let unlimited = SearchOptions::new(temp.path())
            .max_results(None)
            .query(SearchQuery::new().with_name("file-"));
        assert_eq!(search(&unlimited).expect("search").results.len(), 5);
    }

    #[test]
    fn recursive_search_does_not_follow_symlink_cycles() {
        let temp = TempDir::new().expect("tempdir");
        write_file(temp.path(), "top.txt", b"x");
        fs::create_dir(temp.path().join("sub")).expect("create subdir");
        write_file(temp.path(), "sub/nested.txt", b"x");
        symlink(temp.path(), temp.path().join("sub/loop")).expect("symlink cycle");

        let options = SearchOptions::new(temp.path())
            .recursive(true)
            .query(SearchQuery::new().with_name(".txt"));
        let report = search(&options).expect("search");

        assert_eq!(names(&report), vec!["top.txt", "nested.txt"]);
        assert_eq!(
            report
                .results
                .iter()
                .filter(|result| result.path.ends_with("loop"))
                .count(),
            0
        );

        let links = SearchOptions::new(temp.path())
            .recursive(true)
            .query(SearchQuery::new().with_name("loop"));
        let report = search(&links).expect("search");
        assert_eq!(names(&report), vec!["loop"]);
        assert_eq!(report.results[0].metadata.kind, FileKind::Symlink);
        assert!(report.results[0].metadata.target_is_directory);
    }

    #[test]
    fn root_errors_and_unreadable_directories_carry_paths() {
        let temp = TempDir::new().expect("tempdir");
        let missing = temp.path().join("missing");
        let error = search(&SearchOptions::new(&missing)).expect_err("missing root");
        assert!(
            matches!(error, SearchError::Io { ref path, .. } if path == &missing),
            "error: {error}"
        );

        let file = write_file(temp.path(), "file.txt", b"x");
        let error = search(&SearchOptions::new(&file)).expect_err("file root");
        assert!(
            matches!(error, SearchError::NotDirectory { ref path } if path == &file),
            "error: {error}"
        );

        let locked = temp.path().join("locked");
        fs::create_dir(&locked).expect("create locked dir");
        write_file(temp.path(), "locked/inside.txt", b"x");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("chmod");
        let report = search(&SearchOptions::new(temp.path()).recursive(true)).expect("search");
        // Running as root bypasses permission bits; only assert the path when
        // the directory was actually unreadable.
        if fs::read_dir(&locked).is_err() {
            assert!(
                report
                    .errors
                    .iter()
                    .any(|error| matches!(error, SearchError::Io { path, .. } if path == &locked)),
                "errors: {:?}",
                report.errors
            );
        }
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).expect("restore chmod");
    }

    #[test]
    fn non_utf8_names_are_preserved_without_lossy_name_filter_matches() {
        let temp = TempDir::new().expect("tempdir");
        let raw_name = OsString::from_vec(vec![b'b', b'a', b'd', 0xff, b'.', b't', b'x', b't']);
        let path = temp.path().join(&raw_name);
        fs::write(&path, b"needle").expect("write non-utf8");

        let report = search(&SearchOptions::new(temp.path())).expect("unfiltered search");
        assert_eq!(report.results.len(), 1);
        assert_eq!(report.results[0].name, raw_name);
        assert_eq!(report.results[0].path, path);

        for query in [
            SearchQuery::new().with_name("�"),
            SearchQuery::new().with_mask("*.TXT"),
            SearchQuery::new().with_extension("txt"),
            SearchQuery::new().with_regex("�", RegexTarget::Name),
        ] {
            let report = search(&SearchOptions::new(temp.path()).query(query))
                .expect("invalid UTF-8 name must not break search");
            assert!(report.results.is_empty());
        }

        let content_report = search(
            &SearchOptions::new(temp.path()).query(SearchQuery::new().with_content("needle")),
        )
        .expect("content search through non-UTF8 path");
        assert_eq!(content_report.results.len(), 1);
        assert_eq!(content_report.results[0].path, path);
    }

    #[test]
    fn recursive_search_preserves_a_deep_path() {
        let temp = TempDir::new().expect("tempdir");
        let mut directory = temp.path().to_path_buf();
        for index in 0..22 {
            directory.push(format!("d{index}-{}", "x".repeat(125)));
            fs::create_dir(&directory).expect("create deep component");
        }
        let path = directory.join("needle.txt");
        fs::write(&path, b"payload").expect("deep file");
        assert!(path.as_os_str().len() > 2_700);

        let report = search(&SearchOptions::new(temp.path()).recursive(true))
            .expect("recursive search through deep path");
        let result = report
            .results
            .iter()
            .find(|result| result.path == path)
            .expect("deep file result");
        assert_eq!(result.name, OsString::from("needle.txt"));
    }

    #[test]
    fn long_lines_are_truncated_in_snippets_and_scan_is_bounded() {
        let temp = TempDir::new().expect("tempdir");
        let mut line = "x".repeat(300);
        line.push_str("needle");
        line.push_str(&"y".repeat(300));
        write_file(temp.path(), "long.txt", format!("{line}\n").as_bytes());

        let options =
            SearchOptions::new(temp.path()).query(SearchQuery::new().with_content("needle"));
        let report = search(&options).expect("search");
        let content = report.results[0]
            .content_match
            .as_ref()
            .expect("content match");
        assert!(content.snippet.contains("needle"));
        assert!(content.snippet.starts_with('…'));
        assert!(content.snippet.ends_with('…'));
        assert!(content.snippet.chars().count() <= MAX_SNIPPET_CHARS + 2);
    }

    #[test]
    fn stat_entry_reports_missing_path_with_exact_location() {
        let temp = TempDir::new().expect("tempdir");
        let missing = temp.path().join("missing");
        let error = stat_entry(&missing).expect_err("missing");
        assert!(
            matches!(error, SearchError::Io { ref path, .. } if path == &missing),
            "error: {error}"
        );
    }
}
