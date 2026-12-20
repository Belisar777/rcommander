//! Optional external search tools: ripgrep (`rg`) and `fd` (features 088, 089).
//!
//! External programs are only started when explicitly configured. They are
//! always invoked as program plus arguments without a shell, and their output
//! is still filtered by the same internal query engine, so every filter and
//! safety rule applies equally. A missing or failing configured program is an
//! explicit error instead of a silent fallback.

use std::ffi::{OsStr, OsString};
use std::io::ErrorKind;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::error::{Result, SearchError};
use crate::query::{
    CompiledQuery, Evaluation, SearchOptions, SearchReport, make_result, record_result, search,
    validate_options, validate_root,
};
use crate::walk::metadata_for_path;

/// Default program name for ripgrep.
pub const RIPGREP_DEFAULT_PROGRAM: &str = "rg";
/// Default program name for fd.
pub const FD_DEFAULT_PROGRAM: &str = "fd";

/// Configuration of optional external search tools.
///
/// `None` disables the integration for that tool; `Some(program)` enables it
/// and runs exactly that program name or path.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExternalTools {
    /// Program used for content searches when set (feature 088).
    pub ripgrep: Option<OsString>,
    /// Program used for metadata/name searches when set (feature 089).
    pub fd: Option<OsString>,
}

impl ExternalTools {
    /// Creates settings with both external tools disabled.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates settings with ripgrep enabled.
    #[must_use]
    pub fn with_ripgrep(program: impl Into<OsString>) -> Self {
        Self {
            ripgrep: Some(program.into()),
            fd: None,
        }
    }

    /// Creates settings with fd enabled.
    #[must_use]
    pub fn with_fd(program: impl Into<OsString>) -> Self {
        Self {
            ripgrep: None,
            fd: Some(program.into()),
        }
    }

    /// True when at least one external tool is enabled.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.ripgrep.is_some() || self.fd.is_some()
    }
}

/// Searches with optional external tools, falling back to the internal engine.
///
/// Ripgrep is used only when the query needs file content; fd is used only
/// when the query has no content filter. If the applicable tool is disabled,
/// the internal traversal engine is used unchanged. Enabled tools still have
/// every candidate post-filtered by the internal engine.
pub fn search_with_tools(options: &SearchOptions, tools: &ExternalTools) -> Result<SearchReport> {
    let compiled = CompiledQuery::compile(&options.query)?;
    validate_options(options)?;
    validate_root(&options.root)?;

    if compiled.requires_content() {
        if let Some(program) = &tools.ripgrep {
            let root = absolute_root(&options.root)?;
            return search_with_ripgrep(options, &root, &compiled, program);
        }
    } else if let Some(program) = &tools.fd {
        let root = absolute_root(&options.root)?;
        return search_with_fd(options, &root, program);
    }

    search(options)
}

fn absolute_root(root: &Path) -> Result<PathBuf> {
    if root.is_absolute() {
        Ok(root.to_path_buf())
    } else {
        let current = std::env::current_dir().map_err(|error| SearchError::io(root, error))?;
        Ok(current.join(root))
    }
}

fn search_with_fd(options: &SearchOptions, root: &Path, program: &OsStr) -> Result<SearchReport> {
    let mut args = vec![
        OsString::from("--color=never"),
        OsString::from("--print0"),
        OsString::from("--no-ignore"),
        OsString::from("--absolute-path"),
        OsString::from("--search-path"),
        root.as_os_str().to_os_string(),
    ];
    if options.include_hidden {
        args.push(OsString::from("--hidden"));
    }
    if !options.recursive {
        args.push(OsString::from("--max-depth"));
        args.push(OsString::from("1"));
    }
    // "." matches every non-empty path; all real filtering is done internally.
    args.push(OsString::from("."));

    let output = run_tool(program, &args, false)?;
    let candidates = sorted_candidates(&output, root);
    let compiled = CompiledQuery::compile(&options.query)?;
    process_candidates(options, root, &compiled, candidates)
}

fn search_with_ripgrep(
    options: &SearchOptions,
    root: &Path,
    compiled: &CompiledQuery,
    program: &OsStr,
) -> Result<SearchReport> {
    let mut args = vec![
        OsString::from("--no-config"),
        OsString::from("--color=never"),
        OsString::from("--ignore-case"),
        OsString::from("--files-with-matches"),
        OsString::from("--null"),
        OsString::from("--no-messages"),
        OsString::from("--no-ignore"),
    ];
    if options.include_hidden {
        args.push(OsString::from("--hidden"));
    }
    if !options.recursive {
        args.push(OsString::from("--max-depth"));
        args.push(OsString::from("1"));
    }

    let pattern = if let Some(regex) = compiled.content_regex_pattern() {
        regex
    } else {
        args.push(OsString::from("--fixed-strings"));
        compiled.content_pattern().unwrap_or_default().to_owned()
    };
    args.push(OsString::from("--"));
    args.push(OsString::from(pattern));
    args.push(root.as_os_str().to_os_string());

    let output = run_tool(program, &args, true)?;
    let candidates = sorted_candidates(&output, root);
    process_candidates(options, root, compiled, candidates)
}

fn run_tool(program: &OsStr, args: &[OsString], accept_exit_one: bool) -> Result<Vec<u8>> {
    let program_name = program.to_string_lossy().into_owned();
    let output = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|error| {
            if error.kind() == ErrorKind::NotFound {
                SearchError::ToolUnavailable {
                    program: program_name.clone(),
                    message: error.to_string(),
                }
            } else {
                SearchError::ToolFailed {
                    program: program_name.clone(),
                    message: error.to_string(),
                }
            }
        })?;

    if output.status.success() {
        return Ok(output.stdout);
    }
    if accept_exit_one && output.status.code() == Some(1) {
        return Ok(Vec::new());
    }

    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    let status = output.status;
    let message = if stderr.is_empty() {
        format!("exited with {status}")
    } else {
        format!("exited with {status}: {stderr}")
    };
    Err(SearchError::ToolFailed {
        program: program_name,
        message,
    })
}

fn sorted_candidates(output: &[u8], root: &Path) -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = output
        .split(|&byte| byte == 0)
        .filter(|chunk| !chunk.is_empty())
        .map(|chunk| {
            let trimmed = trim_trailing_newline(chunk);
            let candidate = PathBuf::from(OsString::from_vec(trimmed.to_vec()));
            if candidate.is_absolute() || candidate.starts_with(root) {
                candidate
            } else {
                root.join(candidate)
            }
        })
        .collect();
    candidates.sort_by(|left, right| {
        left.as_os_str()
            .as_bytes()
            .cmp(right.as_os_str().as_bytes())
    });
    candidates.dedup();
    candidates
}

fn trim_trailing_newline(mut bytes: &[u8]) -> &[u8] {
    while let Some(last) = bytes.last()
        && (*last == b'\n' || *last == b'\r')
    {
        bytes = &bytes[..bytes.len() - 1];
    }
    bytes
}

fn process_candidates(
    options: &SearchOptions,
    root: &Path,
    compiled: &CompiledQuery,
    candidates: Vec<PathBuf>,
) -> Result<SearchReport> {
    let mut report = SearchReport::default();

    for path in candidates {
        let relative = match path.strip_prefix(root) {
            Ok(relative) if !relative.as_os_str().is_empty() => relative.to_path_buf(),
            _ => continue,
        };
        if !options.recursive && relative.components().count() != 1 {
            continue;
        }
        let Some(name) = path.file_name() else {
            continue;
        };
        let metadata = match metadata_for_path(&path) {
            Ok(metadata) => metadata,
            Err(error) => {
                report.errors.push(error);
                continue;
            }
        };

        match compiled.evaluate_entry(&path, name, &metadata) {
            Ok(Evaluation::Match(content_match)) => {
                let result = make_result(root, &path, name, &metadata, content_match);
                if !record_result(&mut report, options.max_results, result) {
                    break;
                }
            }
            Ok(Evaluation::NoMatch) => {}
            Ok(Evaluation::SkippedBinary) => report.skipped_binary += 1,
            Err(error) => report.errors.push(error),
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::{Mutex, MutexGuard};

    use tempfile::TempDir;

    use super::*;
    use crate::query::{RegexTarget, SearchQuery};

    // Script tests run in parallel and fork child processes. A child forked
    // by another test can briefly inherit a writable descriptor of a script
    // being created here, which makes exec fail with ETXTBSY. Serializing
    // script creation and process spawning avoids that test-only race.
    static SPAWN_LOCK: Mutex<()> = Mutex::new(());

    fn spawn_lock() -> MutexGuard<'static, ()> {
        SPAWN_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn write_file(root: &Path, relative: &str, contents: &[u8]) -> PathBuf {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(&path, contents).expect("write fixture");
        path
    }

    fn shell_quote(text: &str) -> String {
        format!("'{}'", text.replace('\'', "'\\''"))
    }

    fn write_script(directory: &Path, name: &str, body: &str) -> PathBuf {
        let path = directory.join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write script");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod script");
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
    fn disabled_tools_use_the_internal_engine() {
        let _guard = spawn_lock();
        let temp = TempDir::new().expect("tempdir");
        write_file(temp.path(), "a.txt", b"needle");
        write_file(temp.path(), "b.txt", b"other");

        let options =
            SearchOptions::new(temp.path()).query(SearchQuery::new().with_content("needle"));
        let report = search_with_tools(&options, &ExternalTools::new()).expect("search");
        assert_eq!(names(&report), vec!["a.txt"]);
        assert_eq!(
            report.results[0].content_match.as_ref().map(|m| m.line),
            Some(1)
        );
    }

    #[test]
    fn fake_fd_receives_direct_arguments_and_candidates_are_postfiltered() {
        let _guard = spawn_lock();
        let temp = TempDir::new().expect("tempdir");
        let matching = write_file(temp.path(), "report-01.txt", b"x");
        let nested = write_file(temp.path(), "sub/report-02.txt", b"x");
        let _filtered = write_file(temp.path(), "photo.jpg", b"x");
        let log = temp.path().join("fd-args.log");

        let script = write_script(
            temp.path(),
            "fake-fd",
            &format!(
                "printf '%s\\n' \"$@\" > {log}\nprintf '%s\\0' {matching} {nested} {filtered}",
                log = shell_quote(log.to_str().expect("utf8 path")),
                matching = shell_quote(matching.to_str().expect("utf8 path")),
                nested = shell_quote(nested.to_str().expect("utf8 path")),
                filtered = shell_quote(_filtered.to_str().expect("utf8 path")),
            ),
        );

        let tools = ExternalTools::with_fd(&script);
        let options = SearchOptions::new(temp.path())
            .recursive(false)
            .include_hidden(true)
            .query(SearchQuery::new().with_mask("REPORT-*.TXT"));
        let report = search_with_tools(&options, &tools).expect("search");

        // Nested candidate is dropped by the non-recursive depth check and
        // photo.jpg is dropped by the mask filter.
        assert_eq!(names(&report), vec!["report-01.txt"]);
        assert_eq!(
            report.results[0].relative_path,
            PathBuf::from("report-01.txt")
        );

        let logged = fs::read_to_string(&log).expect("read args");
        let lines: Vec<&str> = logged.lines().collect();
        assert!(lines.contains(&"--print0"));
        assert!(lines.contains(&"--no-ignore"));
        assert!(lines.contains(&"--absolute-path"));
        assert!(lines.contains(&"--hidden"));
        assert!(lines.contains(&"--max-depth"));
        assert!(lines.contains(&"1"));
        assert!(lines.contains(&"--search-path"));
        assert!(lines.contains(&temp.path().to_str().expect("utf8 path")));
    }

    #[test]
    fn fake_ripgrep_localizes_lines_and_validates_pattern_flags() {
        let _guard = spawn_lock();
        let temp = TempDir::new().expect("tempdir");
        let matched = write_file(
            temp.path(),
            "notes.txt",
            b"line one\nline with NEEDLE\nline three\n",
        );
        let _other = write_file(temp.path(), "other.txt", b"nothing\n");
        let log = temp.path().join("rg-args.log");

        let script = write_script(
            temp.path(),
            "fake-rg",
            &format!(
                "printf '%s\\n' \"$@\" > {log}\nprintf '%s\\0' {matched} {other}",
                log = shell_quote(log.to_str().expect("utf8 path")),
                matched = shell_quote(matched.to_str().expect("utf8 path")),
                other = shell_quote(_other.to_str().expect("utf8 path")),
            ),
        );

        let tools = ExternalTools::with_ripgrep(&script);
        let options = SearchOptions::new(temp.path())
            .recursive(true)
            .query(SearchQuery::new().with_content("needle"));
        let report = search_with_tools(&options, &tools).expect("search");

        assert_eq!(names(&report), vec!["notes.txt"]);
        let content = report.results[0]
            .content_match
            .as_ref()
            .expect("content match");
        assert_eq!(content.line, 2);
        assert!(content.snippet.contains("NEEDLE"));

        let logged = fs::read_to_string(&log).expect("read args");
        let lines: Vec<&str> = logged.lines().collect();
        assert!(lines.contains(&"--no-config"));
        assert!(lines.contains(&"--ignore-case"));
        assert!(lines.contains(&"--files-with-matches"));
        assert!(lines.contains(&"--null"));
        assert!(lines.contains(&"--fixed-strings"));
        assert!(lines.contains(&"--"));
        assert!(lines.contains(&"needle"));
        assert!(!lines.contains(&"--max-depth"));
    }

    #[test]
    fn ripgrep_content_regex_does_not_force_fixed_strings() {
        let _guard = spawn_lock();
        let temp = TempDir::new().expect("tempdir");
        let matched = write_file(temp.path(), "data.txt", b"id=42\n");
        let log = temp.path().join("rg-regex.log");
        let script = write_script(
            temp.path(),
            "fake-rg-regex",
            &format!(
                "printf '%s\\n' \"$@\" > {log}\nprintf '%s\\0' {matched}",
                log = shell_quote(log.to_str().expect("utf8 path")),
                matched = shell_quote(matched.to_str().expect("utf8 path")),
            ),
        );

        let options = SearchOptions::new(temp.path())
            .query(SearchQuery::new().with_regex("id=\\d+", RegexTarget::Content));
        let report =
            search_with_tools(&options, &ExternalTools::with_ripgrep(&script)).expect("search");
        assert_eq!(names(&report), vec!["data.txt"]);

        let logged = fs::read_to_string(&log).expect("read args");
        assert!(!logged.lines().any(|line| line == "--fixed-strings"));
        assert!(logged.lines().any(|line| line == "id=\\d+"));
    }

    #[test]
    fn missing_or_failing_tools_return_explicit_errors() {
        let _guard = spawn_lock();
        let temp = TempDir::new().expect("tempdir");
        write_file(temp.path(), "a.txt", b"needle");

        let missing = temp.path().join("does-not-exist");
        let options =
            SearchOptions::new(temp.path()).query(SearchQuery::new().with_content("needle"));
        let error = search_with_tools(&options, &ExternalTools::with_ripgrep(&missing))
            .expect_err("missing tool");
        assert!(
            matches!(error, SearchError::ToolUnavailable { ref program, .. } if program.as_str() == missing.to_string_lossy()),
            "error: {error}"
        );

        let failing = write_script(temp.path(), "failing-tool", "echo broken >&2; exit 2");
        let name_options = SearchOptions::new(temp.path()).query(SearchQuery::new().with_name("a"));
        let error = search_with_tools(&name_options, &ExternalTools::with_fd(&failing))
            .expect_err("failing tool");
        assert!(
            matches!(error, SearchError::ToolFailed { ref program, ref message } if program.as_str() == failing.to_string_lossy() && message.contains("broken")),
            "error: {error}"
        );
    }

    #[test]
    fn ripgrep_exit_one_means_no_matches() {
        let _guard = spawn_lock();
        let temp = TempDir::new().expect("tempdir");
        write_file(temp.path(), "a.txt", b"x");
        let script = write_script(temp.path(), "rg-no-match", "exit 1");
        let options =
            SearchOptions::new(temp.path()).query(SearchQuery::new().with_content("needle"));
        let report =
            search_with_tools(&options, &ExternalTools::with_ripgrep(&script)).expect("search");
        assert!(report.is_empty());
        assert!(report.errors.is_empty());
    }

    #[test]
    fn content_queries_do_not_invoke_fd_and_use_internal_engine() {
        let _guard = spawn_lock();
        let temp = TempDir::new().expect("tempdir");
        write_file(temp.path(), "a.txt", b"needle");
        let log = temp.path().join("fd-should-not-run.log");
        let script = write_script(
            temp.path(),
            "tracking-fd",
            &format!(
                "touch {log}; exit 2",
                log = shell_quote(log.to_str().expect("utf8 path"))
            ),
        );
        let options =
            SearchOptions::new(temp.path()).query(SearchQuery::new().with_content("needle"));
        let report = search_with_tools(&options, &ExternalTools::with_fd(&script)).expect("search");
        assert_eq!(names(&report), vec!["a.txt"]);
        assert!(!log.exists(), "fd must not run for content searches");
    }

    #[test]
    fn paths_with_spaces_survive_nul_separated_output() {
        let _guard = spawn_lock();
        let temp = TempDir::new().expect("tempdir");
        let path = write_file(temp.path(), "name with spaces.txt", b"x");
        let script = write_script(
            temp.path(),
            "fake-fd-spaces",
            &format!(
                "printf '%s\\0' {path}",
                path = shell_quote(path.to_str().expect("utf8 path"))
            ),
        );
        let options = SearchOptions::new(temp.path()).query(SearchQuery::new().with_name("spaces"));
        let report = search_with_tools(&options, &ExternalTools::with_fd(&script)).expect("search");
        assert_eq!(names(&report), vec!["name with spaces.txt"]);
    }
}
