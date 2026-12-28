//! Safe launching of external programs for opening, editing and running files
//! (features 132, 157 and 202).
//!
//! Every external action is passed as a program plus an argument vector. No
//! shell is involved, so spaces, quotes, semicolons or `$(...)` in a file name
//! are never interpreted. `{path}` in the configured editor is substituted on
//! the raw `OsStr` bytes exactly once, which keeps non-UTF-8 paths intact.
//!
//! Executable files are never passed to `gio open` automatically; they can
//! only be run through the explicit, confirmed `Run` action.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs;
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

use rcommander_config::{Config, CustomAction, PATH_PLACEHOLDER};
use rcommander_tui::FileLauncher;

/// Program used for the system MIME association.
const GIO_PROGRAM: &str = "gio";

/// Why an external program could not be launched.
#[derive(Debug)]
pub enum LaunchError {
    /// The path would be unsafe to hand to an external program.
    DangerousPath {
        /// Rejected path.
        path: PathBuf,
        /// Reason the path was rejected.
        reason: &'static str,
    },
    /// The configured editor has no program.
    MissingEditor,
    /// The configured editor does not contain the `{path}` placeholder.
    MissingPlaceholder,
    /// The configured editor contains `{path}` more than once.
    PlaceholderCount {
        /// Number of placeholder occurrences found.
        count: usize,
    },
    /// `gio open` was asked to open an executable file.
    ExecutableRefused {
        /// Rejected executable path.
        path: PathBuf,
    },
    /// The explicit Run action selected a file without an execute bit.
    NotExecutable {
        /// Rejected path.
        path: PathBuf,
    },
    /// A custom action id is not present in the loaded configuration.
    UnknownCustomAction {
        /// Id that could not be resolved.
        action: String,
    },
    /// A custom action program failed runtime validation.
    InvalidCustomActionProgram {
        /// Action id whose program is invalid.
        action: String,
        /// Reason the program was rejected.
        reason: &'static str,
    },
    /// A custom action argument failed runtime validation.
    InvalidCustomActionArgument {
        /// Action id whose argument is invalid.
        action: String,
        /// Reason the argument was rejected.
        reason: &'static str,
    },
    /// A command-line program failed runtime validation.
    InvalidCommandProgram {
        /// Program that was rejected.
        program: OsString,
        /// Reason the program was rejected.
        reason: &'static str,
    },
    /// A command-line argument or shell script failed validation.
    InvalidCommandArgument {
        /// Reason the argument was rejected.
        reason: &'static str,
    },
    /// A custom action contains `{path}` more than once.
    CustomActionPlaceholderCount {
        /// Action id with too many placeholders.
        action: String,
        /// Number of placeholder occurrences found.
        count: usize,
    },
    /// File metadata could not be read before launching.
    Metadata {
        /// Path whose metadata failed.
        path: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// The program could not be started.
    Spawn {
        /// Program that failed to start.
        program: OsString,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// The program started but exited with a non-zero status.
    NonZeroExit {
        /// Program that failed.
        program: OsString,
        /// Exit status reported by the program.
        status: ExitStatus,
    },
}

impl fmt::Display for LaunchError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DangerousPath { path, reason } => {
                write!(formatter, "refusing path '{}': {reason}", path.display())
            }
            Self::MissingEditor => formatter.write_str("external editor is not configured"),
            Self::MissingPlaceholder => {
                write!(
                    formatter,
                    "external editor must contain the {PATH_PLACEHOLDER} placeholder"
                )
            }
            Self::PlaceholderCount { count } => write!(
                formatter,
                "external editor must contain {PATH_PLACEHOLDER} exactly once (found {count})"
            ),
            Self::ExecutableRefused { path } => write!(
                formatter,
                "'{}' is executable and is not opened automatically; use Run and confirm",
                path.display()
            ),
            Self::NotExecutable { path } => {
                write!(formatter, "'{}' is not an executable file", path.display())
            }
            Self::UnknownCustomAction { action } => {
                write!(formatter, "custom action '{action}' is not configured")
            }
            Self::InvalidCustomActionProgram { action, reason } => {
                write!(
                    formatter,
                    "custom action '{action}' has an invalid program: {reason}"
                )
            }
            Self::InvalidCustomActionArgument { action, reason } => {
                write!(
                    formatter,
                    "custom action '{action}' has an invalid argument: {reason}"
                )
            }
            Self::InvalidCommandProgram { program, reason } => write!(
                formatter,
                "command program '{}' is invalid: {reason}",
                program.to_string_lossy()
            ),
            Self::InvalidCommandArgument { reason } => {
                write!(formatter, "command argument is invalid: {reason}")
            }
            Self::CustomActionPlaceholderCount { action, count } => write!(
                formatter,
                "custom action '{action}' must contain {PATH_PLACEHOLDER} at most once (found {count})"
            ),
            Self::Metadata { path, source } => {
                write!(formatter, "cannot inspect '{}': {source}", path.display())
            }
            Self::Spawn { program, source } => {
                write!(
                    formatter,
                    "cannot start '{}': {source}",
                    program.to_string_lossy()
                )
            }
            Self::NonZeroExit { program, status } => write!(
                formatter,
                "'{}' exited with {status}",
                program.to_string_lossy()
            ),
        }
    }
}

impl std::error::Error for LaunchError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Metadata { source, .. } | Self::Spawn { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Launcher configured from the external editor setting.
#[derive(Debug, Clone)]
pub struct Launcher {
    gio: OsString,
    shell: OsString,
    editor: Vec<String>,
    custom_actions: Vec<CustomAction>,
}

impl Launcher {
    /// Creates a launcher with an explicit editor command and the `gio`
    /// program from `PATH`.
    #[must_use]
    pub fn new(editor: Vec<String>) -> Self {
        Self::with_gio_program(GIO_PROGRAM, editor)
    }

    /// Builds a launcher from the validated configuration.
    #[must_use]
    pub fn from_config(config: &Config) -> Self {
        Self::new(config.external.editor.clone())
            .with_custom_actions(config.custom_actions.entries.clone())
    }

    /// Creates a launcher with an explicit `gio` program for tests.
    #[must_use]
    pub fn with_gio_program(program: impl Into<OsString>, editor: Vec<String>) -> Self {
        Self {
            gio: program.into(),
            shell: "sh".into(),
            editor,
            custom_actions: Vec::new(),
        }
    }

    /// Replaces the shell program used for explicit `!` commands.
    ///
    /// Production uses `sh`; tests inject a fake shell script to verify the
    /// exact `-c` and script arguments without involving a real shell.
    #[cfg(test)]
    #[must_use]
    pub fn with_shell_program(mut self, program: impl Into<OsString>) -> Self {
        self.shell = program.into();
        self
    }

    /// Replaces the custom actions available to `run_custom_action`.
    #[must_use]
    pub fn with_custom_actions(mut self, actions: Vec<CustomAction>) -> Self {
        self.custom_actions = actions;
        self
    }

    /// Opens a file with the system default application via `gio open`.
    pub fn open_system(&self, path: &Path) -> Result<(), LaunchError> {
        validate_path(path)?;
        if is_executable_file(path)? {
            return Err(LaunchError::ExecutableRefused {
                path: path.to_path_buf(),
            });
        }

        let mut command = Command::new(&self.gio);
        command.arg("open").arg("--").arg(path);
        let status = spawn_status(&mut command, &self.gio)?;
        check_status(&self.gio, status)
    }

    /// Opens a file with the configured external editor.
    pub fn open_editor(&self, path: &Path) -> Result<(), LaunchError> {
        validate_path(path)?;
        let (program, arguments) = expand_editor(&self.editor, path)?;

        let mut command = Command::new(&program);
        command.args(&arguments);
        let status = spawn_status(&mut command, &program)?;
        check_status(&program, status)
    }

    /// Runs an executable file explicitly after the user confirmed the path.
    pub fn run_executable(&self, path: &Path) -> Result<(), LaunchError> {
        validate_path(path)?;
        if !is_executable_file(path)? {
            return Err(LaunchError::NotExecutable {
                path: path.to_path_buf(),
            });
        }

        let mut command = Command::new(path);
        if let Some(parent) = path.parent() {
            command.current_dir(parent);
        }
        let status = spawn_status(&mut command, path.as_os_str())?;
        check_status(path.as_os_str(), status)
    }

    /// Runs a configured custom action as a program plus raw argument list.
    ///
    /// No shell is involved. `{path}` is replaced by the exact `OsStr` bytes at
    /// most once, so spaces, shell metacharacters and non-UTF-8 names stay
    /// literal single arguments.
    pub fn run_custom_action(&self, action_id: &str, path: &Path) -> Result<(), LaunchError> {
        validate_path(path)?;
        let action = self
            .custom_actions
            .iter()
            .find(|action| action.id == action_id)
            .ok_or_else(|| LaunchError::UnknownCustomAction {
                action: action_id.to_owned(),
            })?;
        let (program, arguments) = expand_custom_action(action, path)?;
        let mut command = Command::new(&program);
        command.args(&arguments);
        let status = spawn_status(&mut command, &program)?;
        check_status(&program, status)
    }

    /// Runs an integrated command-line program plus raw arguments.
    ///
    /// The program and every argument are passed directly to
    /// `std::process::Command`; no shell parses or expands them. The optional
    /// working directory is the active local panel directory.
    pub fn run_command(
        &self,
        program: &OsStr,
        arguments: &[OsString],
        working_directory: Option<&Path>,
    ) -> Result<(), LaunchError> {
        validate_command_program(program)?;
        for argument in arguments {
            validate_command_argument(argument.as_os_str())?;
        }
        if let Some(directory) = working_directory {
            validate_path(directory)?;
        }

        let mut command = Command::new(program);
        command.args(arguments);
        if let Some(directory) = working_directory {
            command.current_dir(directory);
        }
        let status = spawn_status(&mut command, program)?;
        check_status(program, status)
    }

    /// Runs an explicit shell command through `sh -c <script>`.
    ///
    /// This is only called after the user deliberately typed the leading `!`
    /// marker on the integrated command line. The script is one argument and
    /// is never spliced into another command string by this application.
    pub fn run_shell_command(
        &self,
        script: &OsStr,
        working_directory: Option<&Path>,
    ) -> Result<(), LaunchError> {
        let bytes = script.as_bytes();
        if bytes.iter().all(|byte| byte.is_ascii_whitespace()) {
            return Err(LaunchError::InvalidCommandArgument {
                reason: "shell command must not be empty",
            });
        }
        if bytes.contains(&0) {
            return Err(LaunchError::InvalidCommandArgument {
                reason: "must not contain a NUL byte",
            });
        }
        if let Some(directory) = working_directory {
            validate_path(directory)?;
        }

        let mut command = Command::new(&self.shell);
        command.arg("-c").arg(script);
        if let Some(directory) = working_directory {
            command.current_dir(directory);
        }
        let status = spawn_status(&mut command, &self.shell)?;
        check_status(&self.shell, status)
    }
}

impl FileLauncher for Launcher {
    fn open_system(&mut self, path: &Path) -> Result<(), String> {
        Self::open_system(self, path).map_err(|error| error.to_string())
    }

    fn open_editor(&mut self, path: &Path) -> Result<(), String> {
        Self::open_editor(self, path).map_err(|error| error.to_string())
    }

    fn run_executable(&mut self, path: &Path) -> Result<(), String> {
        Self::run_executable(self, path).map_err(|error| error.to_string())
    }

    fn run_custom_action(&mut self, action_id: &str, path: &Path) -> Result<(), String> {
        Self::run_custom_action(self, action_id, path).map_err(|error| error.to_string())
    }

    fn run_command(
        &mut self,
        program: &OsStr,
        arguments: &[OsString],
        working_directory: Option<&Path>,
    ) -> Result<(), String> {
        Self::run_command(self, program, arguments, working_directory)
            .map_err(|error| error.to_string())
    }

    fn run_shell_command(
        &mut self,
        script: &OsStr,
        working_directory: Option<&Path>,
    ) -> Result<(), String> {
        Self::run_shell_command(self, script, working_directory).map_err(|error| error.to_string())
    }
}

/// Rejects an empty or control-bearing program name from the command line.
fn validate_command_program(program: &OsStr) -> Result<(), LaunchError> {
    let bytes = program.as_bytes();
    if bytes.is_empty() || bytes.iter().all(|byte| byte.is_ascii_whitespace()) {
        return Err(LaunchError::InvalidCommandProgram {
            program: program.to_os_string(),
            reason: "must name a program",
        });
    }
    if bytes
        .iter()
        .any(|byte| *byte == 0 || byte.is_ascii_control())
    {
        return Err(LaunchError::InvalidCommandProgram {
            program: program.to_os_string(),
            reason: "must not contain control characters",
        });
    }
    Ok(())
}

/// Rejects NUL bytes, which Unix argv cannot carry.
fn validate_command_argument(argument: &OsStr) -> Result<(), LaunchError> {
    if argument.as_bytes().contains(&0) {
        return Err(LaunchError::InvalidCommandArgument {
            reason: "must not contain a NUL byte",
        });
    }
    Ok(())
}

/// Rejects paths that must never reach an external program.
fn validate_path(path: &Path) -> Result<(), LaunchError> {
    let bytes = path.as_os_str().as_bytes();
    if bytes.is_empty() {
        return Err(LaunchError::DangerousPath {
            path: path.to_path_buf(),
            reason: "path is empty",
        });
    }
    if bytes.contains(&0) {
        return Err(LaunchError::DangerousPath {
            path: path.to_path_buf(),
            reason: "path contains a NUL byte",
        });
    }
    if !path.is_absolute() {
        return Err(LaunchError::DangerousPath {
            path: path.to_path_buf(),
            reason: "path must be absolute",
        });
    }
    Ok(())
}

/// True when the path resolves to a regular file with any execute bit set.
fn is_executable_file(path: &Path) -> Result<bool, LaunchError> {
    let metadata = fs::metadata(path).map_err(|source| LaunchError::Metadata {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

/// Validates and expands a custom action into a program plus argument list.
fn expand_custom_action(
    action: &CustomAction,
    path: &Path,
) -> Result<(OsString, Vec<OsString>), LaunchError> {
    if action.program.trim().is_empty() {
        return Err(LaunchError::InvalidCustomActionProgram {
            action: action.id.clone(),
            reason: "must name a program",
        });
    }
    if action.program.contains('\0') || action.program.chars().any(char::is_control) {
        return Err(LaunchError::InvalidCustomActionProgram {
            action: action.id.clone(),
            reason: "must not contain control characters",
        });
    }
    if action.program.contains(PATH_PLACEHOLDER) {
        return Err(LaunchError::InvalidCustomActionProgram {
            action: action.id.clone(),
            reason: "must not contain the {path} placeholder; use it in args",
        });
    }

    let mut expanded = Vec::with_capacity(action.args.len());
    let mut substitutions = 0usize;
    for argument in &action.args {
        if argument.contains('\0') || argument.chars().any(char::is_control) {
            return Err(LaunchError::InvalidCustomActionArgument {
                action: action.id.clone(),
                reason: "must not contain control characters",
            });
        }
        let (value, count) = substitute_placeholder(argument, path);
        substitutions += count;
        expanded.push(value);
    }
    if substitutions > 1 {
        return Err(LaunchError::CustomActionPlaceholderCount {
            action: action.id.clone(),
            count: substitutions,
        });
    }

    Ok((OsString::from(&action.program), expanded))
}

/// Expands the configured editor command into a program and argument vector.
///
/// The program is never taken from a substituted argument, and `{path}` must
/// appear exactly once across the arguments. Substitution works on raw bytes
/// so non-UTF-8 paths survive unchanged.
fn expand_editor(editor: &[String], path: &Path) -> Result<(OsString, Vec<OsString>), LaunchError> {
    let Some((program, arguments)) = editor.split_first() else {
        return Err(LaunchError::MissingEditor);
    };
    if program.trim().is_empty() {
        return Err(LaunchError::MissingEditor);
    }

    let mut expanded = Vec::with_capacity(arguments.len());
    let mut substitutions = 0usize;
    for argument in arguments {
        let (value, count) = substitute_placeholder(argument, path);
        substitutions += count;
        expanded.push(value);
    }

    if substitutions == 0 {
        return Err(LaunchError::MissingPlaceholder);
    }
    if substitutions != 1 {
        return Err(LaunchError::PlaceholderCount {
            count: substitutions,
        });
    }

    Ok((OsString::from(program), expanded))
}

/// Replaces `{path}` in one argument with the exact path bytes.
fn substitute_placeholder(argument: &str, path: &Path) -> (OsString, usize) {
    let pattern = PATH_PLACEHOLDER.as_bytes();
    let bytes = argument.as_bytes();
    let path_bytes = path.as_os_str().as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    let mut count = 0usize;

    while let Some(index) = find_bytes(rest, pattern) {
        output.extend_from_slice(&rest[..index]);
        output.extend_from_slice(path_bytes);
        rest = &rest[index + pattern.len()..];
        count += 1;
    }
    output.extend_from_slice(rest);

    (OsString::from_vec(output), count)
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Starts a program and waits for it, retrying a transient `ETXTBSY`.
///
/// The retry matters when a script was just written by another thread that
/// still briefly holds a write descriptor while forking.
fn spawn_status(command: &mut Command, program: &OsStr) -> Result<ExitStatus, LaunchError> {
    let mut attempts = 0;
    loop {
        match command.status() {
            Ok(status) => return Ok(status),
            Err(source) if source.kind() == io::ErrorKind::ExecutableFileBusy && attempts < 5 => {
                attempts += 1;
                std::thread::yield_now();
            }
            Err(source) => {
                return Err(LaunchError::Spawn {
                    program: program.to_os_string(),
                    source,
                });
            }
        }
    }
}

fn check_status(program: &OsStr, status: ExitStatus) -> Result<(), LaunchError> {
    if status.success() {
        Ok(())
    } else {
        Err(LaunchError::NonZeroExit {
            program: program.to_os_string(),
            status,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::ffi::OsStrExt;

    use tempfile::TempDir;

    use super::*;

    fn write_script(directory: &Path, name: &str, body: &str) -> PathBuf {
        let path = directory.join(name);
        let script = format!("#!/bin/sh\n{body}\n");
        fs::write(&path, script).expect("script is written");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
            .expect("script is executable");
        path
    }

    fn recording_script(directory: &Path, name: &str, record: &Path) -> PathBuf {
        write_script(
            directory,
            name,
            &format!("printf '%s\\n' \"$@\" > '{}'", record.to_string_lossy()),
        )
    }

    fn regular_file(directory: &Path, name: &str) -> PathBuf {
        let path = directory.join(name);
        fs::write(&path, b"content").expect("file is written");
        path
    }

    #[test]
    fn gio_open_passes_program_and_arguments_without_a_shell() {
        let temp = TempDir::new().expect("temp dir");
        let record = temp.path().join("args");
        let gio = recording_script(temp.path(), "gio", &record);
        let file = regular_file(temp.path(), "note;$(touch pwned).txt");
        let launcher =
            Launcher::with_gio_program(&gio, vec!["nano".to_owned(), "{path}".to_owned()]);

        launcher.open_system(&file).expect("gio succeeds");

        let recorded = fs::read_to_string(&record).expect("arguments recorded");
        let lines: Vec<&str> = recorded.lines().collect();
        assert_eq!(
            lines,
            vec!["open", "--", file.to_str().expect("utf8 temp path")]
        );
        assert!(
            !temp.path().join("pwned").exists(),
            "shell metacharacters must stay literal"
        );
    }

    #[test]
    fn gio_nonzero_exit_is_reported_as_an_error() {
        let temp = TempDir::new().expect("temp dir");
        let gio = write_script(temp.path(), "gio", "exit 3");
        let file = regular_file(temp.path(), "file.txt");
        let launcher = Launcher::with_gio_program(&gio, Vec::new());

        let error = launcher
            .open_system(&file)
            .expect_err("non-zero status must fail");

        assert!(matches!(error, LaunchError::NonZeroExit { .. }));
        assert!(error.to_string().contains("exited with"));
    }

    #[test]
    fn gio_refuses_executable_files_without_running_them() {
        let temp = TempDir::new().expect("temp dir");
        let record = temp.path().join("args");
        let gio = recording_script(temp.path(), "gio", &record);
        let executable = write_script(temp.path(), "program", "exit 0");
        let launcher = Launcher::with_gio_program(&gio, Vec::new());

        let error = launcher
            .open_system(&executable)
            .expect_err("executables are not opened automatically");

        assert!(matches!(error, LaunchError::ExecutableRefused { .. }));
        assert!(!record.exists(), "gio must not be started at all");
    }

    #[test]
    fn dangerous_paths_are_refused_before_spawning() {
        let temp = TempDir::new().expect("temp dir");
        let record = temp.path().join("args");
        let gio = recording_script(temp.path(), "gio", &record);
        let launcher = Launcher::with_gio_program(&gio, Vec::new());

        let relative = Path::new("relative/file.txt");
        let nul = Path::new(OsStr::from_bytes(b"/tmp/evil\0file"));
        let empty = Path::new("");

        for path in [relative, nul, empty] {
            let error = launcher
                .open_system(path)
                .expect_err("path must be refused");
            assert!(matches!(error, LaunchError::DangerousPath { .. }));
        }
        assert!(!record.exists(), "no program may be spawned");
    }

    #[test]
    fn editor_substitutes_the_placeholder_once_with_exact_path() {
        let temp = TempDir::new().expect("temp dir");
        let record = temp.path().join("args");
        let editor = recording_script(temp.path(), "editor", &record);
        let file = regular_file(temp.path(), "with spaces;$(id).txt");
        let launcher = Launcher::new(vec![
            editor.to_string_lossy().into_owned(),
            "--file".to_owned(),
            "{path}".to_owned(),
        ]);

        launcher.open_editor(&file).expect("editor succeeds");

        let recorded = fs::read_to_string(&record).expect("arguments recorded");
        let lines: Vec<&str> = recorded.lines().collect();
        assert_eq!(
            lines,
            vec!["--file", file.to_str().expect("utf8 temp path")]
        );
        assert!(!temp.path().join("id").exists());
    }

    #[test]
    fn editor_missing_program_reports_an_error_instead_of_panicking() {
        let temp = TempDir::new().expect("temp dir");
        let file = regular_file(temp.path(), "file.txt");
        let launcher = Launcher::new(vec![
            "rcommander-definitely-missing-editor".to_owned(),
            "{path}".to_owned(),
        ]);

        let error = launcher
            .open_editor(&file)
            .expect_err("missing program fails");

        assert!(matches!(error, LaunchError::Spawn { .. }));
        assert!(error.to_string().contains("cannot start"));
    }

    #[test]
    fn editor_nonzero_exit_is_reported() {
        let temp = TempDir::new().expect("temp dir");
        let editor = write_script(temp.path(), "editor", "exit 4");
        let file = regular_file(temp.path(), "file.txt");
        let launcher = Launcher::new(vec![
            editor.to_string_lossy().into_owned(),
            "{path}".to_owned(),
        ]);

        let error = launcher.open_editor(&file).expect_err("exit 4 fails");

        assert!(matches!(error, LaunchError::NonZeroExit { .. }));
    }

    #[test]
    fn editor_requires_exactly_one_placeholder() {
        let temp = TempDir::new().expect("temp dir");
        let editor = write_script(temp.path(), "editor", "exit 0");
        let file = regular_file(temp.path(), "file.txt");
        let program = editor.to_string_lossy().into_owned();

        let missing = Launcher::new(vec![program.clone()])
            .open_editor(&file)
            .expect_err("placeholder is required");
        assert!(matches!(missing, LaunchError::MissingPlaceholder));

        let twice = Launcher::new(vec![program, "{path}".to_owned(), "{path}".to_owned()])
            .open_editor(&file)
            .expect_err("two placeholders are rejected");
        assert!(matches!(twice, LaunchError::PlaceholderCount { count: 2 }));

        let empty = Launcher::new(Vec::new())
            .open_editor(&file)
            .expect_err("empty editor is rejected");
        assert!(matches!(empty, LaunchError::MissingEditor));
    }

    #[test]
    fn editor_keeps_non_utf8_paths_intact() {
        let temp = TempDir::new().expect("temp dir");
        let record = temp.path().join("args");
        let editor = recording_script(temp.path(), "editor", &record);

        let mut raw = temp.path().as_os_str().to_os_string().into_vec();
        raw.extend_from_slice(b"/bad\xffname");
        let file = PathBuf::from(OsString::from_vec(raw));
        fs::write(&file, b"content").expect("non-utf8 file is written");

        let launcher = Launcher::new(vec![
            editor.to_string_lossy().into_owned(),
            "{path}".to_owned(),
        ]);
        launcher.open_editor(&file).expect("editor succeeds");

        let recorded = fs::read(&record).expect("arguments recorded");
        let mut expected = file.as_os_str().as_bytes().to_vec();
        expected.push(b'\n');
        assert_eq!(recorded, expected);
    }

    #[test]
    fn run_requires_an_executable_and_passes_no_shell() {
        let temp = TempDir::new().expect("temp dir");
        let record = temp.path().join("args");
        let executable = recording_script(temp.path(), "runner", &record);
        let launcher = Launcher::new(Vec::new());

        launcher
            .run_executable(&executable)
            .expect("confirmed executable runs");
        assert!(record.exists(), "the executable was started");

        let plain = regular_file(temp.path(), "plain.txt");
        let error = launcher
            .run_executable(&plain)
            .expect_err("non-executable is refused");
        assert!(matches!(error, LaunchError::NotExecutable { .. }));
    }

    #[test]
    fn run_reports_a_nonzero_exit() {
        let temp = TempDir::new().expect("temp dir");
        let executable = write_script(temp.path(), "failing", "exit 7");
        let launcher = Launcher::new(Vec::new());

        let error = launcher
            .run_executable(&executable)
            .expect_err("non-zero exit fails");

        assert!(matches!(error, LaunchError::NonZeroExit { .. }));
    }

    fn custom_action(id: &str, program: impl Into<String>, args: &[&str]) -> CustomAction {
        CustomAction {
            id: id.to_owned(),
            label: "Custom action".to_owned(),
            program: program.into(),
            args: args.iter().map(|argument| (*argument).to_owned()).collect(),
        }
    }

    #[test]
    fn custom_action_runs_program_and_arguments_without_a_shell() {
        let temp = TempDir::new().expect("temp dir");
        let tool_dir = temp.path().join("tool dir");
        fs::create_dir(&tool_dir).expect("tool directory");
        let record = temp.path().join("args");
        let tool = recording_script(&tool_dir, "record tool", &record);
        let file = regular_file(temp.path(), "note;$(touch pwned) and 'quote'.txt");
        let launcher = Launcher::new(Vec::new()).with_custom_actions(vec![custom_action(
            "record",
            tool.to_string_lossy().into_owned(),
            &["--label", "value;$(touch pwned2)", "{path}"],
        )]);

        launcher
            .run_custom_action("record", &file)
            .expect("fake program succeeds");

        let recorded = fs::read_to_string(&record).expect("arguments recorded");
        let lines: Vec<&str> = recorded.lines().collect();
        assert_eq!(
            lines,
            vec![
                "--label",
                "value;$(touch pwned2)",
                file.to_str().expect("utf8 temp path"),
            ]
        );
        assert!(!temp.path().join("pwned").exists());
        assert!(!temp.path().join("pwned2").exists());
        assert!(
            !temp.path().join("id").exists(),
            "command substitutions must stay literal"
        );
    }

    #[test]
    fn custom_action_without_placeholder_passes_configured_arguments_only() {
        let temp = TempDir::new().expect("temp dir");
        let record = temp.path().join("args");
        let tool = recording_script(temp.path(), "tool", &record);
        let file = regular_file(temp.path(), "file.txt");
        let launcher = Launcher::new(Vec::new()).with_custom_actions(vec![custom_action(
            "configured",
            tool.to_string_lossy().into_owned(),
            &["--fixed", "two words"],
        )]);

        launcher
            .run_custom_action("configured", &file)
            .expect("fake program succeeds");

        let recorded = fs::read_to_string(&record).expect("arguments recorded");
        assert_eq!(recorded, "--fixed\ntwo words\n");
    }

    #[test]
    fn custom_action_keeps_non_utf8_paths_intact() {
        let temp = TempDir::new().expect("temp dir");
        let record = temp.path().join("args");
        let tool = recording_script(temp.path(), "tool", &record);

        let mut raw = temp.path().as_os_str().to_os_string().into_vec();
        raw.extend_from_slice(b"/bad\xffname");
        let file = PathBuf::from(OsString::from_vec(raw));
        fs::write(&file, b"content").expect("non-utf8 file is written");

        let launcher = Launcher::new(Vec::new()).with_custom_actions(vec![custom_action(
            "record",
            tool.to_string_lossy().into_owned(),
            &["{path}"],
        )]);
        launcher
            .run_custom_action("record", &file)
            .expect("fake program succeeds");

        let recorded = fs::read(&record).expect("arguments recorded");
        let mut expected = file.as_os_str().as_bytes().to_vec();
        expected.push(b'\n');
        assert_eq!(recorded, expected);
    }

    #[test]
    fn custom_action_reports_missing_program_unknown_id_and_nonzero_exit() {
        let temp = TempDir::new().expect("temp dir");
        let record = temp.path().join("args");
        let file = regular_file(temp.path(), "file.txt");

        let missing = Launcher::new(Vec::new()).with_custom_actions(vec![custom_action(
            "missing-program",
            "rcommander-definitely-missing-custom-program",
            &["{path}"],
        )]);
        let error = missing
            .run_custom_action("missing-program", &file)
            .expect_err("missing program fails");
        assert!(matches!(error, LaunchError::Spawn { .. }));
        assert!(error.to_string().contains("cannot start"));

        let unknown = Launcher::new(Vec::new())
            .run_custom_action("unknown", &file)
            .expect_err("unknown action fails");
        assert!(matches!(unknown, LaunchError::UnknownCustomAction { .. }));
        assert!(unknown.to_string().contains("not configured"));

        let relative = missing
            .run_custom_action("missing-program", Path::new("relative/file.txt"))
            .expect_err("relative path is refused before spawning");
        assert!(matches!(relative, LaunchError::DangerousPath { .. }));

        let failing = write_script(temp.path(), "failing", "exit 7");
        let launcher = Launcher::new(Vec::new()).with_custom_actions(vec![custom_action(
            "failing",
            failing.to_string_lossy().into_owned(),
            &[],
        )]);
        let error = launcher
            .run_custom_action("failing", &file)
            .expect_err("non-zero exit fails");
        assert!(matches!(error, LaunchError::NonZeroExit { .. }));
        assert!(!record.exists());
    }

    #[test]
    fn custom_action_runtime_validation_rejects_bad_program_arguments_and_placeholders() {
        let temp = TempDir::new().expect("temp dir");
        let file = regular_file(temp.path(), "file.txt");
        let run = |action: CustomAction| {
            Launcher::new(Vec::new())
                .with_custom_actions(vec![action])
                .run_custom_action("bad", &file)
                .expect_err("invalid custom action is refused")
        };

        assert!(matches!(
            run(custom_action("bad", "  ", &["{path}"])),
            LaunchError::InvalidCustomActionProgram { .. }
        ));
        assert!(matches!(
            run(custom_action("bad", "to\0ol", &["{path}"])),
            LaunchError::InvalidCustomActionProgram { .. }
        ));
        assert!(matches!(
            run(custom_action("bad", "{path}", &[])),
            LaunchError::InvalidCustomActionProgram { .. }
        ));
        assert!(matches!(
            run(custom_action("bad", "tool", &["{path}", "bad\narg"])),
            LaunchError::InvalidCustomActionArgument { .. }
        ));
        let too_many = run(custom_action("bad", "tool", &["{path}", "{path}"]));
        assert!(matches!(
            too_many,
            LaunchError::CustomActionPlaceholderCount { count: 2, .. }
        ));
    }

    #[test]
    fn launcher_loads_custom_actions_from_validated_config() {
        let temp = TempDir::new().expect("temp dir");
        let record = temp.path().join("args");
        let tool = recording_script(temp.path(), "tool", &record);
        let file = regular_file(temp.path(), "notes with spaces.txt");
        let config = Config::from_toml_str(&format!(
            r#"
[[custom_actions.entries]]
id = "record"
label = "Record"
program = "{}"
args = ["{{path}}"]
"#,
            tool.to_string_lossy()
        ))
        .expect("configuration is valid");

        let launcher = Launcher::from_config(&config);
        launcher
            .run_custom_action("record", &file)
            .expect("configured custom action runs");

        let recorded = fs::read_to_string(&record).expect("arguments recorded");
        assert_eq!(
            recorded,
            format!("{}\n", file.to_str().expect("utf8 temp path"))
        );
    }

    #[test]
    fn command_line_program_passes_exact_bytes_and_working_directory_without_a_shell() {
        let temp = TempDir::new().expect("temp dir");
        let work = temp.path().join("work");
        fs::create_dir(&work).expect("working directory");
        let record = temp.path().join("args");
        let pwd_record = temp.path().join("pwd");
        let script = write_script(
            temp.path(),
            "record",
            &format!(
                "printf '%s\\0' \"$@\" > '{}'\npwd > '{}'",
                record.to_string_lossy(),
                pwd_record.to_string_lossy()
            ),
        );
        let arguments = vec![
            OsString::from("a b"),
            OsString::from(";$(touch pwned)"),
            OsString::from_vec(b"raw-\xff.txt".to_vec()),
        ];
        let launcher = Launcher::new(Vec::new());

        launcher
            .run_command(script.as_os_str(), &arguments, Some(&work))
            .expect("command runs");

        let mut expected = Vec::new();
        for argument in &arguments {
            expected.extend_from_slice(argument.as_bytes());
            expected.push(0);
        }
        assert_eq!(fs::read(&record).expect("arguments recorded"), expected);
        let pwd = fs::read_to_string(&pwd_record).expect("working directory recorded");
        assert_eq!(
            fs::canonicalize(pwd.trim()).expect("recorded directory exists"),
            fs::canonicalize(&work).expect("work directory exists")
        );
        assert!(
            !temp.path().join("pwned").exists() && !work.join("pwned").exists(),
            "shell metacharacters must stay literal"
        );
    }

    #[test]
    fn command_line_program_reports_missing_program_and_nonzero_exit() {
        let temp = TempDir::new().expect("temp dir");
        let launcher = Launcher::new(Vec::new());
        let missing = temp.path().join("does-not-exist");
        let error = launcher
            .run_command(missing.as_os_str(), &[], None)
            .expect_err("missing program fails");
        assert!(matches!(error, LaunchError::Spawn { .. }));

        let failing = write_script(temp.path(), "failing", "exit 7");
        let error = launcher
            .run_command(failing.as_os_str(), &[], None)
            .expect_err("non-zero exit fails");
        assert!(matches!(error, LaunchError::NonZeroExit { .. }));
        assert!(error.to_string().contains("exited with"));
    }

    #[test]
    fn command_line_program_runtime_validation_rejects_bad_inputs() {
        let launcher = Launcher::new(Vec::new());
        for program in [
            OsStr::from_bytes(b""),
            OsStr::from_bytes(b"   "),
            OsStr::from_bytes(b"to\x01ol"),
        ] {
            let error = launcher
                .run_command(program, &[], None)
                .expect_err("invalid program is refused");
            assert!(matches!(error, LaunchError::InvalidCommandProgram { .. }));
        }

        let nul_argument = OsString::from_vec(b"bad\0argument".to_vec());
        let error = launcher
            .run_command(OsStr::new("echo"), &[nul_argument], None)
            .expect_err("NUL argument is refused");
        assert!(matches!(error, LaunchError::InvalidCommandArgument { .. }));

        let error = launcher
            .run_command(OsStr::new("echo"), &[], Some(Path::new("relative/dir")))
            .expect_err("relative working directory is refused");
        assert!(matches!(error, LaunchError::DangerousPath { .. }));
    }

    #[test]
    fn explicit_shell_command_invokes_sh_dash_c_with_the_script_as_one_raw_argument() {
        let temp = TempDir::new().expect("temp dir");
        let record = temp.path().join("shell-args");
        let fake_shell = write_script(
            temp.path(),
            "fakesh",
            &format!("printf '%s\\0' \"$@\" > '{}'", record.to_string_lossy()),
        );
        let launcher = Launcher::new(Vec::new()).with_shell_program(&fake_shell);
        let script = OsString::from_vec(b"printf '%s' 'raw-\xff' > out".to_vec());

        launcher
            .run_shell_command(&script, Some(temp.path()))
            .expect("explicit shell command runs");

        let mut expected = b"-c\0".to_vec();
        expected.extend_from_slice(script.as_bytes());
        expected.push(0);
        assert_eq!(
            fs::read(&record).expect("shell arguments recorded"),
            expected
        );
        assert!(
            !temp.path().join("out").exists(),
            "fake shell does not execute"
        );
    }

    #[test]
    fn explicit_shell_command_validates_script_and_reports_nonzero_exit() {
        let temp = TempDir::new().expect("temp dir");
        let launcher = Launcher::new(Vec::new());
        for script in [
            OsStr::from_bytes(b""),
            OsStr::from_bytes(b" \t\n"),
            OsStr::from_bytes(b"echo\0bad"),
        ] {
            let error = launcher
                .run_shell_command(script, None)
                .expect_err("invalid shell script is refused");
            assert!(matches!(error, LaunchError::InvalidCommandArgument { .. }));
        }
        let error = launcher
            .run_shell_command(OsStr::new("true"), Some(Path::new("relative")))
            .expect_err("relative working directory is refused");
        assert!(matches!(error, LaunchError::DangerousPath { .. }));

        let failing_shell = write_script(temp.path(), "failing-shell", "exit 9");
        let launcher = Launcher::new(Vec::new()).with_shell_program(&failing_shell);
        let error = launcher
            .run_shell_command(OsStr::new("true"), None)
            .expect_err("non-zero shell exit fails");
        assert!(matches!(error, LaunchError::NonZeroExit { .. }));
    }
}
