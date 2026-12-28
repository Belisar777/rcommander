//! Integrated command line, command history, parser and path completion
//! (features 165–168).
//!
//! The command line stores raw bytes instead of `String`, so a completed
//! non-UTF-8 path survives unchanged from the filesystem listing into the
//! argument vector. Normal commands are parsed into a program plus arguments
//! without any shell expansion. A leading `!` is an explicit request to run
//! the rest through `sh -c`; it is never implicit.
//!
//! The module is pure apart from reading directory entries for path
//! completion, and is covered by terminal-free unit tests.

use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use thiserror::Error;

/// Bounded command history, deliberately separate from directory history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandHistory {
    entries: Vec<Vec<u8>>,
    capacity: usize,
}

impl Default for CommandHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandHistory {
    /// Default number of remembered commands.
    pub const DEFAULT_CAPACITY: usize = 200;

    /// Creates an empty history with the default capacity.
    #[must_use]
    pub fn new() -> Self {
        Self::with_capacity(Self::DEFAULT_CAPACITY)
    }

    /// Creates an empty history retaining at most `capacity` commands.
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            entries: Vec::new(),
            capacity: capacity.max(1),
        }
    }

    /// Remembers a command, ignoring empty input and consecutive duplicates.
    pub fn record(&mut self, input: &[u8]) {
        let trimmed = trim_ascii_whitespace(input);
        if trimmed.is_empty() {
            return;
        }
        if self.entries.last().map(Vec::as_slice) == Some(trimmed) {
            return;
        }
        if self.entries.len() == self.capacity {
            self.entries.remove(0);
        }
        self.entries.push(trimmed.to_vec());
    }

    /// Remembered commands in chronological order.
    #[must_use]
    pub fn entries(&self) -> &[Vec<u8>] {
        &self.entries
    }

    /// Number of remembered commands.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when no command has been remembered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Result of trying to complete the current command-line token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionOutcome {
    /// The buffer was extended or replaced with a completion.
    Completed,
    /// No filesystem entry matched the current token.
    NoMatch,
    /// Several entries matched and share no new prefix.
    Ambiguous,
}

/// Editable single-line command buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandLine {
    buffer: Vec<u8>,
    cursor: usize,
    history_index: Option<usize>,
    history_draft: Option<Vec<u8>>,
}

impl Default for CommandLine {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandLine {
    /// Creates an empty command line.
    #[must_use]
    pub fn new() -> Self {
        Self {
            buffer: Vec::new(),
            cursor: 0,
            history_index: None,
            history_draft: None,
        }
    }

    /// Raw command-line bytes.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.buffer
    }

    /// Cursor as a byte offset into [`Self::bytes`].
    #[must_use]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// True when the buffer has no bytes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }

    /// Replaces the buffer with raw bytes and puts the cursor at the end.
    pub fn set_bytes(&mut self, bytes: &[u8]) {
        self.buffer.clear();
        self.buffer.extend_from_slice(bytes);
        self.cursor = self.buffer.len();
        self.reset_history_navigation();
    }

    /// Appends and returns nothing; used by input translation.
    pub fn insert_char(&mut self, character: char) {
        let mut encoded = [0u8; 4];
        let bytes = character.encode_utf8(&mut encoded);
        self.buffer.splice(self.cursor..self.cursor, bytes.bytes());
        self.cursor += bytes.len();
        self.reset_history_navigation();
    }

    /// Removes the character or raw byte before the cursor.
    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let start = previous_unit_start(&self.buffer, self.cursor);
        self.buffer.drain(start..self.cursor);
        self.cursor = start;
        self.reset_history_navigation();
    }

    /// Removes the character or raw byte at the cursor.
    pub fn delete(&mut self) {
        if self.cursor >= self.buffer.len() {
            return;
        }
        let end = next_unit_end(&self.buffer, self.cursor);
        self.buffer.drain(self.cursor..end);
        self.reset_history_navigation();
    }

    /// Moves the cursor one character or raw byte left.
    pub fn move_left(&mut self) {
        self.cursor = previous_unit_start(&self.buffer, self.cursor);
    }

    /// Moves the cursor one character or raw byte right.
    pub fn move_right(&mut self) {
        self.cursor = next_unit_end(&self.buffer, self.cursor);
    }

    /// Moves the cursor to the beginning of the line.
    pub fn move_home(&mut self) {
        self.cursor = 0;
    }

    /// Moves the cursor to the end of the line.
    pub fn move_end(&mut self) {
        self.cursor = self.buffer.len();
    }

    /// Recalls the previous command, preserving an unsubmitted draft.
    pub fn history_previous(&mut self, history: &CommandHistory) {
        if history.entries.is_empty() {
            return;
        }
        let index = match self.history_index {
            None => {
                self.history_draft = Some(self.buffer.clone());
                history.entries.len() - 1
            }
            Some(0) => return,
            Some(index) => index - 1,
        };
        self.history_index = Some(index);
        if let Some(entry) = history.entries.get(index) {
            self.buffer = entry.clone();
            self.cursor = self.buffer.len();
        }
    }

    /// Moves forward in history, restoring the draft past the newest entry.
    pub fn history_next(&mut self, history: &CommandHistory) {
        let Some(index) = self.history_index else {
            return;
        };
        if index + 1 < history.len() {
            let next = index + 1;
            self.history_index = Some(next);
            if let Some(entry) = history.entries.get(next) {
                self.buffer = entry.clone();
                self.cursor = self.buffer.len();
            }
            return;
        }
        self.history_index = None;
        self.buffer = self.history_draft.take().unwrap_or_default();
        self.cursor = self.buffer.len();
    }

    /// Text before the cursor, rendered lossily for the status line.
    #[must_use]
    pub fn display_before_cursor(&self) -> String {
        display_bytes(&self.buffer[..self.cursor.min(self.buffer.len())])
    }

    /// Text after the cursor, rendered lossily for the status line.
    #[must_use]
    pub fn display_after_cursor(&self) -> String {
        display_bytes(&self.buffer[self.cursor.min(self.buffer.len())..])
    }

    /// Whole line rendered lossily for tests and logs.
    #[must_use]
    pub fn display_text(&self) -> String {
        display_bytes(&self.buffer)
    }

    /// Completes the current path token against `cwd`.
    ///
    /// Completion works on raw bytes, so non-UTF-8 file names are inserted into
    /// the buffer without conversion. Shell metacharacters and whitespace are
    /// escaped with backslashes understood by [`parse_command`].
    pub fn complete_path(&mut self, cwd: &Path) -> CompletionOutcome {
        let start = current_token_start(&self.buffer, self.cursor);
        let raw_token = &self.buffer[start..self.cursor];
        let Some(unescaped) = unescape_token(raw_token) else {
            return CompletionOutcome::NoMatch;
        };
        let Some((directory, path_prefix, base)) = split_completion_path(&unescaped, cwd) else {
            return CompletionOutcome::NoMatch;
        };
        let Ok(entries) = fs::read_dir(&directory) else {
            return CompletionOutcome::NoMatch;
        };

        let show_hidden = base.first() == Some(&b'.');
        let mut candidates: Vec<Vec<u8>> = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name_bytes = name.as_bytes();
            if name_bytes.is_empty()
                || name_bytes.starts_with(b".") && !show_hidden
                || !name_bytes.starts_with(&base)
            {
                continue;
            }
            let mut candidate = name_bytes.to_vec();
            if fs::metadata(entry.path())
                .map(|metadata| metadata.is_dir())
                .unwrap_or(false)
            {
                candidate.push(b'/');
            }
            candidates.push(candidate);
        }

        if candidates.is_empty() {
            return CompletionOutcome::NoMatch;
        }
        candidates.sort();

        let (common, outcome_hint) = if candidates.len() == 1 {
            (candidates[0].clone(), CompletionOutcome::Completed)
        } else {
            let mut common = candidates[0].clone();
            for candidate in &candidates[1..] {
                let shared = common
                    .iter()
                    .zip(candidate.iter())
                    .take_while(|(left, right)| left == right)
                    .count();
                common.truncate(shared);
            }
            if common.len() <= base.len() {
                return CompletionOutcome::Ambiguous;
            }
            (common, CompletionOutcome::Completed)
        };

        let mut completed = path_prefix;
        completed.extend_from_slice(&common);
        let replacement = escape_path_bytes(&completed);
        if replacement == raw_token {
            return CompletionOutcome::NoMatch;
        }

        let tail = self.buffer[self.cursor..].to_vec();
        self.buffer.truncate(start);
        self.buffer.extend_from_slice(&replacement);
        self.cursor = self.buffer.len();
        self.buffer.extend_from_slice(&tail);
        self.reset_history_navigation();
        outcome_hint
    }

    fn reset_history_navigation(&mut self) {
        self.history_index = None;
        self.history_draft = None;
    }
}

/// Command parsed from raw input bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedCommand {
    /// Program plus literal arguments, never passed through a shell.
    Program {
        /// Program name or path.
        program: OsString,
        /// Literal arguments.
        arguments: Vec<OsString>,
    },
    /// Explicit shell script requested by a leading `!`.
    Shell {
        /// Script passed as the single `sh -c` argument.
        script: OsString,
    },
}

/// Invalid command-line syntax.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CommandParseError {
    /// Input contained only whitespace or an empty shell marker.
    #[error("command is empty")]
    Empty,
    /// The program token was an empty quoted string.
    #[error("program must not be empty")]
    EmptyProgram,
    /// NUL cannot be passed in an argv element.
    #[error("command contains a NUL byte")]
    NulByte,
    /// A quote was not closed before the end of input.
    #[error("unterminated {0} quote")]
    UnterminatedQuote(char),
    /// A backslash had no following byte to escape.
    #[error("trailing backslash escape")]
    TrailingEscape,
}

/// Parses raw command-line bytes.
///
/// Whitespace separates arguments. Single quotes preserve every byte until the
/// next single quote, double quotes additionally allow backslash escapes, and
/// backslash outside quotes preserves the next byte literally. No variables,
/// globs, redirection or command substitution are interpreted.
pub fn parse_command(input: &[u8]) -> Result<ParsedCommand, CommandParseError> {
    if input.contains(&0) {
        return Err(CommandParseError::NulByte);
    }
    let trimmed = trim_ascii_whitespace(input);
    if trimmed.is_empty() {
        return Err(CommandParseError::Empty);
    }
    if trimmed.first() == Some(&b'!') {
        let script = trim_ascii_whitespace(&trimmed[1..]);
        if script.is_empty() {
            return Err(CommandParseError::Empty);
        }
        return Ok(ParsedCommand::Shell {
            script: OsString::from_vec(script.to_vec()),
        });
    }

    let mut tokens: Vec<Vec<u8>> = Vec::new();
    let mut current = Vec::new();
    let mut in_token = false;
    let mut quote: Option<u8> = None;
    let mut index = 0;
    while index < input.len() {
        let byte = input[index];
        if let Some(delimiter) = quote {
            if byte == delimiter {
                quote = None;
                index += 1;
            } else if delimiter == b'"' && byte == b'\\' {
                let Some(&escaped) = input.get(index + 1) else {
                    return Err(CommandParseError::TrailingEscape);
                };
                current.push(escaped);
                index += 2;
            } else {
                current.push(byte);
                index += 1;
            }
            continue;
        }

        if byte.is_ascii_whitespace() {
            if in_token {
                tokens.push(std::mem::take(&mut current));
                in_token = false;
            }
            index += 1;
        } else if byte == b'\'' || byte == b'"' {
            quote = Some(byte);
            in_token = true;
            index += 1;
        } else if byte == b'\\' {
            let Some(&escaped) = input.get(index + 1) else {
                return Err(CommandParseError::TrailingEscape);
            };
            in_token = true;
            current.push(escaped);
            index += 2;
        } else {
            in_token = true;
            current.push(byte);
            index += 1;
        }
    }

    if let Some(delimiter) = quote {
        return Err(CommandParseError::UnterminatedQuote(delimiter as char));
    }
    if in_token {
        tokens.push(current);
    }

    let mut tokens = tokens.into_iter();
    let Some(program) = tokens.next() else {
        return Err(CommandParseError::Empty);
    };
    if program.is_empty() {
        return Err(CommandParseError::EmptyProgram);
    }
    Ok(ParsedCommand::Program {
        program: OsString::from_vec(program),
        arguments: tokens.map(OsString::from_vec).collect(),
    })
}

impl fmt::Display for ParsedCommand {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Program { program, .. } => {
                write!(formatter, "{}", program.to_string_lossy())
            }
            Self::Shell { .. } => formatter.write_str("!shell"),
        }
    }
}

/// Renders arbitrary command-line bytes without panicking on invalid UTF-8 or
/// injecting control characters into the single-line status bar.
#[must_use]
pub fn display_bytes(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .chars()
        .flat_map(|character| {
            if character.is_control() {
                character.escape_default().collect::<Vec<_>>()
            } else {
                vec![character]
            }
        })
        .collect()
}

fn trim_ascii_whitespace(bytes: &[u8]) -> &[u8] {
    let mut start = 0;
    let mut end = bytes.len();
    while start < end && bytes[start].is_ascii_whitespace() {
        start += 1;
    }
    while end > start && bytes[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    &bytes[start..end]
}

fn current_token_start(bytes: &[u8], cursor: usize) -> usize {
    let cursor = cursor.min(bytes.len());
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut token_start = 0;
    let mut index = 0;
    while index < cursor {
        let byte = bytes[index];
        if escaped {
            escaped = false;
            index += 1;
            continue;
        }
        match quote {
            Some(b'\'') => {
                if byte == b'\'' {
                    quote = None;
                }
                index += 1;
            }
            Some(b'"') => {
                if byte == b'"' {
                    quote = None;
                } else if byte == b'\\' {
                    escaped = true;
                }
                index += 1;
            }
            _ => {
                match byte {
                    b'\\' => escaped = true,
                    b'\'' | b'"' => quote = Some(byte),
                    byte if byte.is_ascii_whitespace() => token_start = index + 1,
                    _ => {}
                }
                index += 1;
            }
        }
    }
    token_start
}

fn unescape_token(raw: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::with_capacity(raw.len());
    let mut quote: Option<u8> = None;
    let mut index = 0;
    while index < raw.len() {
        let byte = raw[index];
        if let Some(delimiter) = quote {
            if byte == delimiter {
                quote = None;
                index += 1;
            } else if delimiter == b'"' && byte == b'\\' {
                let &escaped = raw.get(index + 1)?;
                output.push(escaped);
                index += 2;
            } else {
                output.push(byte);
                index += 1;
            }
            continue;
        }
        match byte {
            b'\'' | b'"' => {
                quote = Some(byte);
                index += 1;
            }
            b'\\' => {
                let &escaped = raw.get(index + 1)?;
                output.push(escaped);
                index += 2;
            }
            _ => {
                output.push(byte);
                index += 1;
            }
        }
    }
    Some(output)
}

fn split_completion_path(unescaped: &[u8], cwd: &Path) -> Option<(PathBuf, Vec<u8>, Vec<u8>)> {
    if let Some(index) = unescaped.iter().rposition(|byte| *byte == b'/') {
        let prefix = unescaped[..=index].to_vec();
        let base = unescaped[index + 1..].to_vec();
        let raw_directory = OsString::from_vec(prefix.clone());
        let directory = if prefix.first() == Some(&b'/') {
            PathBuf::from(raw_directory)
        } else {
            cwd.join(raw_directory)
        };
        Some((directory, prefix, base))
    } else {
        Some((cwd.to_path_buf(), Vec::new(), unescaped.to_vec()))
    }
}

fn escape_path_bytes(bytes: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(bytes.len());
    for &byte in bytes {
        if byte.is_ascii_whitespace()
            || matches!(
                byte,
                b'\\'
                    | b'\''
                    | b'"'
                    | b';'
                    | b'&'
                    | b'|'
                    | b'<'
                    | b'>'
                    | b'('
                    | b')'
                    | b'$'
                    | b'`'
                    | b'*'
                    | b'?'
                    | b'['
                    | b']'
                    | b'#'
                    | b'!'
                    | b'{'
                    | b'}'
            )
        {
            output.push(b'\\');
        }
        output.push(byte);
    }
    output
}

fn previous_unit_start(bytes: &[u8], cursor: usize) -> usize {
    let cursor = cursor.min(bytes.len());
    if cursor == 0 {
        return 0;
    }
    let previous = cursor - 1;
    if bytes[previous] < 0x80 {
        return previous;
    }
    let mut candidate = previous;
    let lower = previous.saturating_sub(3);
    while candidate > lower && (bytes[candidate] & 0b1100_0000) == 0b1000_0000 {
        candidate -= 1;
    }
    for start in candidate..cursor {
        if std::str::from_utf8(&bytes[start..cursor]).is_ok() {
            return start;
        }
    }
    previous
}

fn next_unit_end(bytes: &[u8], cursor: usize) -> usize {
    let cursor = cursor.min(bytes.len());
    if cursor >= bytes.len() {
        return bytes.len();
    }
    let byte = bytes[cursor];
    if byte < 0x80 {
        return cursor + 1;
    }
    let max = (cursor + 4).min(bytes.len());
    for end in (cursor + 2)..=max {
        if std::str::from_utf8(&bytes[cursor..end]).is_ok() {
            return end;
        }
    }
    cursor + 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn parser_passes_program_and_literal_arguments_without_shell_expansion() {
        let parsed = parse_command(b"printf '%s\\n' \"a b\" c\\ d ';$(touch pwned)' * $HOME > out")
            .expect("command parses");

        let ParsedCommand::Program { program, arguments } = parsed else {
            panic!("expected a plain program");
        };
        assert_eq!(program, OsString::from("printf"));
        let arguments: Vec<String> = arguments
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            arguments,
            vec![
                "%s\\n",
                "a b",
                "c d",
                ";$(touch pwned)",
                "*",
                "$HOME",
                ">",
                "out"
            ]
        );
    }

    #[test]
    fn parser_keeps_non_utf8_argument_bytes() {
        let parsed = parse_command(b"tool /tmp/\xfffile").expect("command parses");
        let ParsedCommand::Program {
            program,
            mut arguments,
        } = parsed
        else {
            panic!("expected a plain program");
        };
        assert_eq!(program, OsString::from("tool"));
        assert_eq!(
            arguments.pop().expect("argument").as_bytes(),
            b"/tmp/\xfffile"
        );
    }

    #[test]
    fn parser_requires_explicit_bang_for_shell() {
        let parsed = parse_command(b"  ! echo hello").expect("shell parses");

        assert_eq!(
            parsed,
            ParsedCommand::Shell {
                script: OsString::from("echo hello"),
            }
        );
        assert!(matches!(
            parse_command(b"echo !"),
            Ok(ParsedCommand::Program { .. })
        ));
    }

    #[test]
    fn parser_reports_syntax_errors() {
        assert_eq!(parse_command(b"   "), Err(CommandParseError::Empty));
        assert_eq!(parse_command(b"!"), Err(CommandParseError::Empty));
        assert_eq!(parse_command(b"''"), Err(CommandParseError::EmptyProgram));
        assert_eq!(
            parse_command(b"echo 'unterminated"),
            Err(CommandParseError::UnterminatedQuote('\''))
        );
        assert_eq!(
            parse_command(b"echo trailing\\"),
            Err(CommandParseError::TrailingEscape)
        );
        assert_eq!(
            parse_command(b"echo \0bad"),
            Err(CommandParseError::NulByte)
        );
    }

    #[test]
    fn editor_supports_unicode_cursor_editing_and_backspace() {
        let mut line = CommandLine::new();
        for character in "žluť".chars() {
            line.insert_char(character);
        }
        line.move_left();
        line.insert_char('x');
        assert_eq!(line.display_text(), "žluxť");
        line.backspace();
        assert_eq!(line.display_text(), "žluť");
        line.move_home();
        line.delete();
        assert_eq!(line.display_text(), "luť");
        line.move_end();
        line.backspace();
        assert_eq!(line.display_text(), "lu");
    }

    #[test]
    fn history_navigation_recalls_entries_and_restores_draft() {
        let mut history = CommandHistory::new();
        history.record(b"first");
        history.record(b"second");
        let mut line = CommandLine::new();
        line.set_bytes(b"draft");

        line.history_previous(&history);
        assert_eq!(line.bytes(), b"second");
        line.history_previous(&history);
        assert_eq!(line.bytes(), b"first");
        line.history_previous(&history);
        assert_eq!(line.bytes(), b"first");
        line.history_next(&history);
        assert_eq!(line.bytes(), b"second");
        line.history_next(&history);
        assert_eq!(line.bytes(), b"draft");
        line.history_next(&history);
        assert_eq!(line.bytes(), b"draft");
    }

    #[test]
    fn command_history_deduplicates_and_bounds_entries() {
        let mut history = CommandHistory::with_capacity(2);
        history.record(b"  echo one  ");
        history.record(b"echo one");
        history.record(b"echo two");
        history.record(b"echo three");

        assert_eq!(
            history.entries(),
            &[b"echo two".to_vec(), b"echo three".to_vec()]
        );
        history.record(b"   ");
        assert_eq!(history.len(), 2);
    }

    #[test]
    fn completion_expands_unique_file_and_directory_names() {
        let temp = tempfile::tempdir().expect("temp dir");
        fs::write(temp.path().join("alpha.txt"), b"x").expect("file");
        fs::create_dir(temp.path().join("alpine")).expect("dir");
        let mut line = CommandLine::new();
        line.set_bytes(b"cat alph");
        assert_eq!(
            line.complete_path(temp.path()),
            CompletionOutcome::Completed
        );
        assert_eq!(line.bytes(), b"cat alpha.txt");

        line.set_bytes(b"cd alpi");
        assert_eq!(
            line.complete_path(temp.path()),
            CompletionOutcome::Completed
        );
        assert_eq!(line.bytes(), b"cd alpine/");
    }

    #[test]
    fn completion_escapes_spaces_and_preserves_non_utf8_bytes() {
        let temp = tempfile::tempdir().expect("temp dir");
        fs::write(temp.path().join("spaced name.txt"), b"x").expect("file");
        let raw_name = OsString::from_vec(b"raw-\xff.txt".to_vec());
        fs::write(temp.path().join(&raw_name), b"x").expect("raw file");

        let mut line = CommandLine::new();
        line.set_bytes(b"cat spa");
        assert_eq!(
            line.complete_path(temp.path()),
            CompletionOutcome::Completed
        );
        assert_eq!(line.bytes(), b"cat spaced\\ name.txt");

        let mut line = CommandLine::new();
        line.set_bytes(b"cat raw-");
        assert_eq!(
            line.complete_path(temp.path()),
            CompletionOutcome::Completed
        );
        assert_eq!(line.bytes(), b"cat raw-\xff.txt");
        let parsed = parse_command(line.bytes()).expect("completed raw command parses");
        let ParsedCommand::Program { mut arguments, .. } = parsed else {
            panic!("expected program");
        };
        assert_eq!(
            arguments.pop().expect("argument").as_bytes(),
            raw_name.as_bytes()
        );
    }

    #[test]
    fn completion_extends_common_prefix_and_reports_ambiguity() {
        let temp = tempfile::tempdir().expect("temp dir");
        fs::write(temp.path().join("report-a.txt"), b"x").expect("a");
        fs::write(temp.path().join("report-b.txt"), b"x").expect("b");
        fs::write(temp.path().join("other.txt"), b"x").expect("o");

        let mut line = CommandLine::new();
        line.set_bytes(b"open rep");
        assert_eq!(
            line.complete_path(temp.path()),
            CompletionOutcome::Completed
        );
        assert_eq!(line.bytes(), b"open report-");

        // The shared prefix no longer gains bytes, so completion reports an
        // ambiguity instead of guessing between the two reports.
        line.set_bytes(b"open report-");
        assert_eq!(
            line.complete_path(temp.path()),
            CompletionOutcome::Ambiguous
        );
    }

    #[test]
    fn completion_of_missing_directory_and_invalid_bytes_never_panics() {
        let temp = tempfile::tempdir().expect("temp dir");
        let mut line = CommandLine::new();
        line.set_bytes(b"cat missing/");
        assert_eq!(line.complete_path(temp.path()), CompletionOutcome::NoMatch);
        line.set_bytes(b"cat \xff\xfe");
        assert_eq!(line.complete_path(temp.path()), CompletionOutcome::NoMatch);
        assert!(!line.display_text().is_empty());
    }

    #[test]
    fn completion_of_quoted_token_replaces_with_plain_escaped_path() {
        let temp = tempfile::tempdir().expect("temp dir");
        let file = temp.path().join("quoted name.txt");
        fs::write(&file, b"x").expect("file");
        let mut line = CommandLine::new();
        line.set_bytes(b"cat \"quoted");

        assert_eq!(
            line.complete_path(temp.path()),
            CompletionOutcome::Completed
        );
        assert_eq!(line.bytes(), b"cat quoted\\ name.txt");
    }

    #[test]
    fn completion_ignores_hidden_files_unless_prefix_has_dot() {
        let temp = tempfile::tempdir().expect("temp dir");
        let hidden = temp.path().join(".secret");
        fs::write(&hidden, b"x").expect("hidden");
        let mut line = CommandLine::new();
        line.set_bytes(b"cat ");
        assert_eq!(line.complete_path(temp.path()), CompletionOutcome::NoMatch);
        line.set_bytes(b"cat .se");
        assert_eq!(
            line.complete_path(temp.path()),
            CompletionOutcome::Completed
        );
        assert_eq!(line.bytes(), b"cat .secret");
    }

    #[test]
    fn display_escapes_control_characters_and_invalid_utf8() {
        assert_eq!(display_bytes(b"a\nb\xff"), "a\\nb\u{fffd}");
    }

    #[test]
    fn completed_executable_arguments_work_without_a_shell() {
        let temp = tempfile::tempdir().expect("temp dir");
        let recorded = temp.path().join("args.bin");
        let script = temp.path().join("record");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\nprintf '%s\\0' \"$@\" > '{}'\n",
                recorded.display()
            ),
        )
        .expect("script");
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod");
        let parsed =
            parse_command(format!("{} 'a b' metachar;literal", script.display()).as_bytes())
                .expect("command parses");
        let ParsedCommand::Program { program, arguments } = parsed else {
            panic!("expected program");
        };
        let status = std::process::Command::new(program)
            .args(arguments)
            .status()
            .expect("runs");
        assert!(status.success());
        let recorded = fs::read(&recorded).expect("recorded args");
        assert_eq!(recorded, b"a b\0metachar;literal\0");
    }
}
