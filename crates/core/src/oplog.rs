//! Structured operation log that never records secrets or file contents
//! (feature 197).
//!
//! Every operation log entry is typed: it names the operation, its outcome and
//! the exact paths involved. Free-form detail is passed through
//! [`sanitize_operation_detail`] before it is stored or emitted, so passwords,
//! tokens, authorization headers, URL credentials and private keys are
//! replaced with `<redacted>`. There is intentionally no field for file
//! contents or credentials: callers cannot log them by accident.

use std::collections::VecDeque;
use std::path::PathBuf;

const REDACTED: &str = "<redacted>";
const DEFAULT_CAPACITY: usize = 256;

/// The operation that was attempted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OperationKind {
    /// Creating a directory.
    CreateDirectory,
    /// Creating an empty file.
    CreateFile,
    /// Writing file content.
    WriteFile,
    /// Renaming one entry.
    Rename,
    /// Batch renaming entries.
    BatchRename,
    /// Undoing a batch rename.
    BatchUndo,
    /// Copying one or more entries.
    Copy,
    /// Moving one or more entries.
    Move,
    /// Permanently deleting entries.
    Delete,
    /// Creating a symbolic link.
    Symlink,
    /// Creating a hard link.
    Hardlink,
    /// Changing permission bits.
    Chmod,
    /// Changing file ownership.
    Chown,
    /// Extracting an archive.
    ArchiveExtract,
    /// Creating an archive.
    ArchiveCreate,
    /// Adding entries to an archive.
    ArchiveAdd,
    /// Testing archive integrity.
    ArchiveTest,
    /// Planning a one-way synchronization.
    SyncPlan,
    /// Executing a confirmed synchronization plan.
    SyncApply,
    /// Running a background transfer.
    Transfer,
    /// Opening a file with the system application.
    OpenSystem,
    /// Opening a file in the external editor.
    Edit,
    /// Running an executable.
    Run,
    /// Running a configured custom action (features 159–161).
    CustomAction,
    /// Running a program from the integrated command line (features 165, 166).
    CommandLine,
    /// Running an explicit shell command from the command line (feature 165).
    Shell,
    /// Connecting to a remote profile.
    Connect,
}

impl OperationKind {
    /// Stable lowercase label used in log lines.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::CreateDirectory => "create_directory",
            Self::CreateFile => "create_file",
            Self::WriteFile => "write_file",
            Self::Rename => "rename",
            Self::BatchRename => "batch_rename",
            Self::BatchUndo => "batch_undo",
            Self::Copy => "copy",
            Self::Move => "move",
            Self::Delete => "delete",
            Self::Symlink => "symlink",
            Self::Hardlink => "hardlink",
            Self::Chmod => "chmod",
            Self::Chown => "chown",
            Self::ArchiveExtract => "archive_extract",
            Self::ArchiveCreate => "archive_create",
            Self::ArchiveAdd => "archive_add",
            Self::ArchiveTest => "archive_test",
            Self::SyncPlan => "sync_plan",
            Self::SyncApply => "sync_apply",
            Self::Transfer => "transfer",
            Self::OpenSystem => "open_system",
            Self::Edit => "edit",
            Self::Run => "run",
            Self::CustomAction => "custom_action",
            Self::CommandLine => "command_line",
            Self::Shell => "shell",
            Self::Connect => "connect",
        }
    }
}

/// Final state of a logged operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OperationStatus {
    /// The operation completed.
    Succeeded,
    /// The operation failed with an error.
    Failed,
    /// The operation was cancelled before completion.
    Cancelled,
    /// The operation was refused before changing data.
    Refused,
}

impl OperationStatus {
    /// Stable lowercase label used in log lines.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Refused => "refused",
        }
    }
}

/// One safe, typed operation log entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationLogEntry {
    /// Operation kind.
    pub operation: OperationKind,
    /// Final status.
    pub status: OperationStatus,
    /// Exact paths involved in the operation.
    pub paths: Vec<PathBuf>,
    /// Optional short detail; already sanitized.
    pub detail: Option<String>,
}

impl OperationLogEntry {
    /// Builds an entry and sanitizes free-form detail.
    #[must_use]
    pub fn new(
        operation: OperationKind,
        status: OperationStatus,
        paths: Vec<PathBuf>,
        detail: Option<&str>,
    ) -> Self {
        Self {
            operation,
            status,
            paths,
            detail: detail
                .map(str::trim)
                .filter(|detail| !detail.is_empty())
                .map(sanitize_operation_detail),
        }
    }

    /// Emits this entry through the process log as a structured tracing event.
    pub fn emit(&self) {
        tracing::info!(
            operation = self.operation.label(),
            status = self.status.label(),
            paths = ?self.paths,
            detail = self.detail.as_deref().unwrap_or(""),
            "operation"
        );
    }
}

/// Bounded in-memory operation log that sanitizes and emits every entry.
#[derive(Debug, Clone)]
pub struct OperationLog {
    capacity: usize,
    entries: VecDeque<OperationLogEntry>,
}

impl Default for OperationLog {
    fn default() -> Self {
        Self::new()
    }
}

impl OperationLog {
    /// Creates a log retaining the most recent 256 entries.
    #[must_use]
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_CAPACITY)
    }

    /// Creates a log retaining at most `capacity` entries (minimum one).
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: VecDeque::new(),
        }
    }

    /// Records an entry, emits its safe form and evicts the oldest entry when
    /// the capacity is exceeded.
    pub fn record(&mut self, entry: OperationLogEntry) {
        entry.emit();
        if self.entries.len() == self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
    }

    /// Entries retained in insertion order.
    pub fn entries(&self) -> impl Iterator<Item = &OperationLogEntry> {
        self.entries.iter()
    }

    /// Number of retained entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when no entry has been recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Removes credentials and secret values from free-form operation detail.
///
/// The function preserves every non-sensitive byte; it only rewrites ASCII
/// markers and therefore never splits a multi-byte character.
#[must_use]
pub fn sanitize_operation_detail(detail: &str) -> String {
    if detail.contains("-----BEGIN") && detail.contains("PRIVATE KEY-----") {
        return REDACTED.to_owned();
    }
    let text = redact_url_userinfo(detail);
    let text = redact_key_values(&text);
    let text = redact_auth_schemes(&text);
    redact_pass_lines(&text)
}

fn is_sensitive_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    [
        "pass",
        "pwd",
        "secret",
        "token",
        "apikey",
        "api_key",
        "credential",
        "authorization",
        "cookie",
        "private_key",
        "privatekey",
        "session",
        "content",
        "payload",
        "body",
        "data",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

fn find_ascii_case_insensitive(haystack: &str, needle: &str) -> Option<usize> {
    let haystack = haystack.as_bytes();
    let needle = needle.as_bytes();
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle))
}

fn redact_url_userinfo(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0;
    while let Some(relative) = input[cursor..].find("://") {
        let scheme_end = cursor + relative + 3;
        output.push_str(&input[cursor..scheme_end]);
        let authority = &input[scheme_end..];
        let end = authority
            .char_indices()
            .find(|(_, character)| {
                matches!(character, '@' | '/' | '?' | '#' | ' ') || character.is_whitespace()
            })
            .map(|(index, _)| index);
        if let Some(index) = end {
            if authority.as_bytes()[index] == b'@' {
                output.push_str(REDACTED);
                output.push('@');
                cursor = scheme_end + index + 1;
                continue;
            }
        }
        cursor = scheme_end;
    }
    output.push_str(&input[cursor..]);
    output
}

fn redact_auth_schemes(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0;
    while cursor < input.len() {
        let rest = &input[cursor..];
        let bearer = find_ascii_case_insensitive(rest, "bearer ");
        let basic = find_ascii_case_insensitive(rest, "basic ");
        let found = match (bearer, basic) {
            (Some(left), Some(right)) => Some(left.min(right)),
            (Some(index), None) | (None, Some(index)) => Some(index),
            (None, None) => None,
        };
        let Some(index) = found else {
            output.push_str(rest);
            break;
        };
        let keyword_len = if bearer == Some(index) { 6 } else { 5 };
        let keyword_end = cursor + index + keyword_len;
        output.push_str(&input[cursor..keyword_end]);
        let mut value_start = keyword_end;
        while value_start < input.len() {
            let character = input[value_start..]
                .chars()
                .next()
                .expect("valid character boundary");
            if character.is_whitespace() {
                value_start += character.len_utf8();
            } else {
                break;
            }
        }
        output.push_str(&input[keyword_end..value_start]);
        output.push_str(REDACTED);
        let mut value_end = value_start;
        while value_end < input.len() {
            let character = input[value_end..]
                .chars()
                .next()
                .expect("valid character boundary");
            if character.is_whitespace() || matches!(character, ';' | ',' | ')' | ']' | '}') {
                break;
            }
            value_end += character.len_utf8();
        }
        cursor = value_end;
    }
    output
}

fn redact_key_values(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0;
    while cursor < input.len() {
        let character = input[cursor..]
            .chars()
            .next()
            .expect("valid character boundary");
        if character.is_ascii_alphabetic() || character == '_' {
            let key_start = cursor;
            let mut key_end = cursor;
            while key_end < input.len() {
                let next = input[key_end..]
                    .chars()
                    .next()
                    .expect("valid character boundary");
                if next.is_ascii_alphanumeric() || next == '_' || next == '-' {
                    key_end += next.len_utf8();
                } else {
                    break;
                }
            }
            let key = &input[key_start..key_end];
            let mut delimiter = key_end;
            while delimiter < input.len() {
                let next = input[delimiter..]
                    .chars()
                    .next()
                    .expect("valid character boundary");
                if matches!(next, ' ' | '\t') {
                    delimiter += next.len_utf8();
                } else {
                    break;
                }
            }
            if delimiter < input.len() && matches!(input.as_bytes()[delimiter], b'=' | b':') {
                output.push_str(&input[cursor..=delimiter]);
                if is_sensitive_key(key) {
                    let mut value_start = delimiter + 1;
                    while value_start < input.len() {
                        let next = input[value_start..]
                            .chars()
                            .next()
                            .expect("valid character boundary");
                        if next.is_whitespace() {
                            value_start += next.len_utf8();
                        } else {
                            break;
                        }
                    }
                    output.push_str(&input[delimiter + 1..value_start]);
                    let quote = input
                        .as_bytes()
                        .get(value_start)
                        .copied()
                        .filter(|byte| matches!(byte, b'"' | b'\''));
                    let mut value_end = value_start;
                    if quote.is_some() {
                        value_end += 1;
                        while value_end < input.len() {
                            let byte = input.as_bytes()[value_end];
                            if byte == b'\\' {
                                value_end = (value_end + 2).min(input.len());
                                continue;
                            }
                            if byte == quote.unwrap_or_default() {
                                value_end += 1;
                                break;
                            }
                            let next = input[value_end..]
                                .chars()
                                .next()
                                .expect("valid character boundary");
                            value_end += next.len_utf8();
                        }
                    } else {
                        while value_end < input.len() {
                            let next = input[value_end..]
                                .chars()
                                .next()
                                .expect("valid character boundary");
                            if next.is_whitespace()
                                || matches!(next, ';' | ',' | '&' | ')' | ']' | '}' | '"' | '\'')
                            {
                                break;
                            }
                            value_end += next.len_utf8();
                        }
                    }
                    if quote.is_none() {
                        let token = &input[value_start..value_end];
                        if token.eq_ignore_ascii_case("bearer")
                            || token.eq_ignore_ascii_case("basic")
                        {
                            let mut next_start = value_end;
                            while next_start < input.len() {
                                let next = input[next_start..]
                                    .chars()
                                    .next()
                                    .expect("valid character boundary");
                                if next.is_whitespace() {
                                    next_start += next.len_utf8();
                                } else {
                                    break;
                                }
                            }
                            let mut next_end = next_start;
                            while next_end < input.len() {
                                let next = input[next_end..]
                                    .chars()
                                    .next()
                                    .expect("valid character boundary");
                                if next.is_whitespace()
                                    || matches!(
                                        next,
                                        ';' | ',' | '&' | ')' | ']' | '}' | '"' | '\''
                                    )
                                {
                                    break;
                                }
                                next_end += next.len_utf8();
                            }
                            if next_end > next_start {
                                value_end = next_end;
                            }
                        }
                    }
                    output.push_str(REDACTED);
                    cursor = value_end;
                    continue;
                }
                cursor = delimiter + 1;
                continue;
            }
        }
        output.push(character);
        cursor += character.len_utf8();
    }
    output
}

fn redact_pass_lines(input: &str) -> String {
    input
        .split_inclusive('\n')
        .map(|line| {
            let (body, ending) = if let Some(body) = line.strip_suffix("\r\n") {
                (body, "\r\n")
            } else if let Some(body) = line.strip_suffix('\n') {
                (body, "\n")
            } else {
                (line, "")
            };
            let trimmed_start = body.len() - body.trim_start().len();
            let trimmed = &body[trimmed_start..];
            let is_pass = trimmed.len() >= 5
                && trimmed.as_bytes()[..4].eq_ignore_ascii_case(b"pass")
                && trimmed.as_bytes()[4].is_ascii_whitespace();
            if is_pass {
                format!(
                    "{}{} {}{}",
                    &body[..trimmed_start],
                    &trimmed[..4],
                    REDACTED,
                    ending
                )
            } else {
                line.to_owned()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::{Arc, Mutex};

    use tracing_subscriber::fmt::MakeWriter;

    use super::*;

    #[derive(Clone)]
    struct SharedLog(Arc<Mutex<Vec<u8>>>);

    impl io::Write for SharedLog {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().expect("log lock").extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl<'a> MakeWriter<'a> for SharedLog {
        type Writer = SharedLog;

        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    #[test]
    fn sanitizer_redacts_passwords_tokens_and_url_credentials() {
        let cases = [
            ("password=hunter2 failed", "password=<redacted> failed"),
            ("pass: s3cret", "pass: <redacted>"),
            ("token = \"abc def\" retry", "token = <redacted> retry"),
            ("api_key: my-key-123", "api_key: <redacted>"),
            (
                "ftp://alice:hunter2@example.test/pub",
                "ftp://<redacted>@example.test/pub",
            ),
            (
                "Authorization: Bearer abc.def.ghi rejected",
                "Authorization: <redacted> rejected",
            ),
            ("basic dXNlcjpwYXNz", "basic <redacted>"),
            ("PASS hunter2\r\n230 ok", "PASS <redacted>\r\n230 ok"),
        ];

        for (input, expected) in cases {
            let sanitized = sanitize_operation_detail(input);
            assert_eq!(sanitized, expected, "input: {input}");
            for secret in [
                "hunter2",
                "s3cret",
                "abc def",
                "my-key-123",
                "abc.def.ghi",
                "dXNlcjpwYXNz",
            ] {
                assert!(!sanitized.contains(secret), "secret leaked: {sanitized}");
            }
        }
    }

    #[test]
    fn sanitizer_preserves_safe_detail_and_redacts_private_keys() {
        assert_eq!(
            sanitize_operation_detail("cannot read /tmp/archive.zip: permission denied"),
            "cannot read /tmp/archive.zip: permission denied"
        );
        assert_eq!(
            sanitize_operation_detail("-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n"),
            "<redacted>"
        );
        assert_eq!(
            sanitize_operation_detail("žlutý kůň nese 100 % dat"),
            "žlutý kůň nese 100 % dat"
        );
    }

    #[test]
    fn entries_sanitize_detail_and_log_retains_a_bounded_window() {
        let mut log = OperationLog::with_capacity(2);
        let first = OperationLogEntry::new(
            OperationKind::Copy,
            OperationStatus::Succeeded,
            vec![PathBuf::from("/source")],
            Some("token=top-secret copied"),
        );
        assert_eq!(first.detail.as_deref(), Some("token=<redacted> copied"));
        log.record(first);
        log.record(OperationLogEntry::new(
            OperationKind::Delete,
            OperationStatus::Refused,
            vec![PathBuf::from("/keep")],
            None,
        ));
        log.record(OperationLogEntry::new(
            OperationKind::ArchiveExtract,
            OperationStatus::Failed,
            vec![PathBuf::from("/a.zip"), PathBuf::from("/out")],
            Some("Cannot extract: wrong password"),
        ));

        assert_eq!(log.len(), 2);
        let entries: Vec<_> = log.entries().collect();
        assert_eq!(entries[0].operation, OperationKind::Delete);
        assert_eq!(entries[1].operation, OperationKind::ArchiveExtract);
        assert_eq!(
            entries[1].detail.as_deref(),
            Some("Cannot extract: wrong password")
        );
    }

    #[test]
    fn emitted_log_contains_typed_fields_and_never_a_secret_or_content() {
        let buffer = SharedLog(Arc::new(Mutex::new(Vec::new())));
        let subscriber = tracing_subscriber::fmt()
            .with_writer(buffer.clone())
            .with_ansi(false)
            .without_time()
            .finish();
        let mut log = OperationLog::new();
        tracing::subscriber::with_default(subscriber, || {
            log.record(OperationLogEntry::new(
                OperationKind::Edit,
                OperationStatus::Failed,
                vec![PathBuf::from("/tmp/notes.txt")],
                Some("password=hunter2 content=TOP_SECRET_CONTENT"),
            ));
        });
        let output = String::from_utf8(buffer.0.lock().expect("log lock").clone()).expect("utf8");
        assert!(output.contains("operation=\"edit\""), "log: {output}");
        assert!(output.contains("status=\"failed\""), "log: {output}");
        assert!(output.contains("/tmp/notes.txt"), "log: {output}");
        assert!(!output.contains("hunter2"), "log leaked password: {output}");
        assert!(
            !output.contains("TOP_SECRET_CONTENT"),
            "log leaked content: {output}"
        );
        assert!(output.contains("<redacted>"), "log: {output}");
    }
}
