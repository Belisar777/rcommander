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
use rcommander_tui::{FileLauncher, PermissionRequest, ShellKind, sudo_permission_arguments};

/// Program used for the system MIME association.
const GIO_PROGRAM: &str = "gio";
/// Bound the number of arguments handed to one external command.
const MAX_COMMAND_ARGUMENTS: usize = 1024;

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
    /// A command was asked to receive too many arguments.
    TooManyCommandArguments {
        /// Maximum accepted number of arguments.
        max: usize,
    },
    /// A configured interactive shell or terminal command failed validation.
    InvalidShellCommand {
        /// Configured command name (`shell`, `bash`, `zsh` or `terminal`).
        command: &'static str,
        /// Reason the command was rejected.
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
            Self::TooManyCommandArguments { max } => write!(
                formatter,
                "command has too many arguments; the limit is {max}"
            ),
            Self::InvalidShellCommand { command, reason } => {
                write!(formatter, "external {command} command is invalid: {reason}")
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

/// Launcher configured from the external program settings.
#[derive(Debug, Clone)]
pub struct Launcher {
    gio: OsString,
    sudo: OsString,
    shell: OsString,
    interactive_shell: Option<Vec<String>>,
    bash: Vec<String>,
    zsh: Vec<String>,
    terminal: Vec<String>,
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
        let mut launcher = Self::new(config.external.editor.clone())
            .with_custom_actions(config.custom_actions.entries.clone());
        launcher.interactive_shell = config.external.shell.clone();
        launcher.bash = config.external.bash.clone();
        launcher.zsh = config.external.zsh.clone();
        launcher.terminal = config.external.terminal.clone();
        launcher
    }

    /// Applies validated runtime configuration to the launch commands.
    pub fn apply_config(&mut self, config: &Config) {
        self.editor = config.external.editor.clone();
        self.custom_actions = config.custom_actions.entries.clone();
        self.interactive_shell = config.external.shell.clone();
        self.bash = config.external.bash.clone();
        self.zsh = config.external.zsh.clone();
        self.terminal = config.external.terminal.clone();
    }

    /// Creates a launcher with an explicit `gio` program for tests.
    #[must_use]
    pub fn with_gio_program(program: impl Into<OsString>, editor: Vec<String>) -> Self {
        Self {
            gio: program.into(),
            sudo: "sudo".into(),
            shell: "sh".into(),
            interactive_shell: None,
            bash: vec!["bash".to_owned()],
            zsh: vec!["zsh".to_owned()],
            terminal: vec!["x-terminal-emulator".to_owned()],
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

    /// Replaces sudo for isolated privileged-operation tests.
    #[cfg(test)]
    #[must_use]
    pub fn with_sudo_program(mut self, program: impl Into<OsString>) -> Self {
        self.sudo = program.into();
        self
    }

    /// Runs exactly one confirmed permission request through sudo.
    pub fn run_privileged_permission(
        &self,
        request: &PermissionRequest,
    ) -> Result<(), LaunchError> {
        self.run_command(&self.sudo, &sudo_permission_arguments(request), None)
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
        if arguments.len() > MAX_COMMAND_ARGUMENTS {
            return Err(LaunchError::TooManyCommandArguments {
                max: MAX_COMMAND_ARGUMENTS,
            });
        }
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

    /// Starts an interactive shell or terminal emulator in
    /// `working_directory` (features 169–173).
    ///
    /// The command is configured as a program plus literal arguments and is
    /// started directly through `std::process::Command`; no shell parses it.
    /// The active panel directory is passed as the child's working directory,
    /// never spliced into a command line. The terminal command may additionally
    /// contain `{path}` in one argument, which is replaced by the exact path
    /// bytes.
    pub fn launch_shell(
        &self,
        kind: ShellKind,
        working_directory: &Path,
    ) -> Result<(), LaunchError> {
        validate_path(working_directory)?;
        match kind {
            ShellKind::Default => {
                let environment = std::env::var_os("SHELL");
                let (program, arguments) = resolve_default_shell(
                    self.interactive_shell.as_deref(),
                    environment.as_deref(),
                )?;
                spawn_interactive(&program, &arguments, working_directory)
            }
            ShellKind::Bash => {
                let (program, arguments) = prepare_external_command("bash", &self.bash, None)?;
                spawn_interactive(&program, &arguments, working_directory)
            }
            ShellKind::Zsh => {
                let (program, arguments) = prepare_external_command("zsh", &self.zsh, None)?;
                spawn_interactive(&program, &arguments, working_directory)
            }
            ShellKind::Terminal => {
                let (program, arguments) =
                    prepare_external_command("terminal", &self.terminal, Some(working_directory))?;
                spawn_interactive(&program, &arguments, working_directory)
            }
        }
    }
}

/// Resolves the default interactive shell command.
///
/// An explicit `[external].shell` wins; otherwise `$SHELL` is used as one
/// program path (never split like a shell command line), falling back to
/// `/bin/sh` when it is absent or blank.
fn resolve_default_shell(
    configured: Option<&[String]>,
    shell_environment: Option<&OsStr>,
) -> Result<(OsString, Vec<OsString>), LaunchError> {
    if let Some(command) = configured {
        return prepare_external_command("shell", command, None);
    }
    let program = shell_environment
        .filter(|value| {
            let bytes = value.as_bytes();
            !bytes.is_empty() && !bytes.iter().all(|byte| byte.is_ascii_whitespace())
        })
        .map_or_else(|| OsString::from("/bin/sh"), OsStr::to_os_string);
    validate_external_program("shell", &program)?;
    Ok((program, Vec::new()))
}

/// Validates a configured external command and optionally expands `{path}`.
fn prepare_external_command(
    command_name: &'static str,
    command: &[String],
    path: Option<&Path>,
) -> Result<(OsString, Vec<OsString>), LaunchError> {
    let Some((program, arguments)) = command.split_first() else {
        return Err(LaunchError::InvalidShellCommand {
            command: command_name,
            reason: "must not be empty",
        });
    };
    validate_external_program(command_name, OsStr::new(program))?;

    let mut expanded = Vec::with_capacity(arguments.len());
    let mut substitutions = 0usize;
    for argument in arguments {
        if argument.contains('\0') {
            return Err(LaunchError::InvalidShellCommand {
                command: command_name,
                reason: "arguments must not contain NUL bytes",
            });
        }
        if let Some(path) = path {
            let (value, count) = substitute_placeholder(argument, path);
            substitutions += count;
            expanded.push(value);
        } else {
            expanded.push(OsString::from(argument));
        }
    }
    if substitutions > 1 {
        return Err(LaunchError::InvalidShellCommand {
            command: command_name,
            reason: "must contain {path} at most once",
        });
    }

    Ok((OsString::from(program), expanded))
}

/// Validates a program name without requiring UTF-8.
fn validate_external_program(
    command_name: &'static str,
    program: &OsStr,
) -> Result<(), LaunchError> {
    let bytes = program.as_bytes();
    if bytes.is_empty() || bytes.iter().all(|byte| byte.is_ascii_whitespace()) {
        return Err(LaunchError::InvalidShellCommand {
            command: command_name,
            reason: "must name a program",
        });
    }
    if bytes
        .iter()
        .any(|byte| *byte == 0 || byte.is_ascii_control())
    {
        return Err(LaunchError::InvalidShellCommand {
            command: command_name,
            reason: "must not contain control characters",
        });
    }
    if bytes
        .windows(PATH_PLACEHOLDER.len())
        .any(|window| window == PATH_PLACEHOLDER.as_bytes())
    {
        return Err(LaunchError::InvalidShellCommand {
            command: command_name,
            reason: "program must not contain the {path} placeholder",
        });
    }
    Ok(())
}

/// Starts an interactive shell or terminal directly in `working_directory`.
fn spawn_interactive(
    program: &OsStr,
    arguments: &[OsString],
    working_directory: &Path,
) -> Result<(), LaunchError> {
    let mut command = Command::new(program);
    command.args(arguments);
    command.current_dir(working_directory);
    let status = spawn_status(&mut command, program)?;
    check_status(program, status)
}

impl FileLauncher for Launcher {
    fn apply_config(&mut self, config: &Config) {
        Self::apply_config(self, config);
    }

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

    fn run_privileged_permission(&mut self, request: &PermissionRequest) -> Result<(), String> {
        Self::run_privileged_permission(self, request).map_err(|error| error.to_string())
    }

    fn run_shell_command(
        &mut self,
        script: &OsStr,
        working_directory: Option<&Path>,
    ) -> Result<(), String> {
        Self::run_shell_command(self, script, working_directory).map_err(|error| error.to_string())
    }

    fn launch_shell(&mut self, kind: ShellKind, working_directory: &Path) -> Result<(), String> {
        Self::launch_shell(self, kind, working_directory).map_err(|error| error.to_string())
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
    fn command_line_program_rejects_too_many_arguments_before_spawning() {
        let launcher = Launcher::new(Vec::new());
        let arguments = vec![OsString::from("file"); MAX_COMMAND_ARGUMENTS + 1];

        let error = launcher
            .run_command(OsStr::new("missing-program"), &arguments, None)
            .expect_err("oversized selection is refused before spawning");

        assert!(matches!(
            error,
            LaunchError::TooManyCommandArguments {
                max: MAX_COMMAND_ARGUMENTS
            }
        ));
        assert!(error.to_string().contains("too many arguments"));
    }

    #[test]
    fn privileged_permission_runs_fake_sudo_with_separate_exact_arguments() {
        let temp = TempDir::new().expect("temp dir");
        let record = temp.path().join("sudo-args");
        let sudo = recording_script(temp.path(), "fake-sudo", &record);
        let launcher = Launcher::new(Vec::new()).with_sudo_program(&sudo);
        let target = PathBuf::from(OsString::from_vec(b"/work/a;$(touch pwned)-\xff".to_vec()));
        let request = PermissionRequest {
            panel: rcommander_tui::PanelId::Left,
            target: target.clone(),
            change: rcommander_tui::PermissionChange::Mode(0o640),
        };

        launcher
            .run_privileged_permission(&request)
            .expect("fake sudo succeeds");

        let mut expected = b"--\nchmod\n--\n0640\n".to_vec();
        expected.extend_from_slice(target.as_os_str().as_bytes());
        expected.push(b'\n');
        assert_eq!(fs::read(record).expect("sudo args"), expected);
        assert!(!temp.path().join("pwned").exists());
    }

    #[test]
    fn privileged_permission_reports_sudo_denial_and_missing_program() {
        let temp = TempDir::new().expect("temp dir");
        let denied = write_script(temp.path(), "fake-sudo-denied", "exit 1");
        let request = PermissionRequest {
            panel: rcommander_tui::PanelId::Left,
            target: temp.path().join("target"),
            change: rcommander_tui::PermissionChange::Owner { uid: 12, gid: 34 },
        };

        let error = Launcher::new(Vec::new())
            .with_sudo_program(&denied)
            .run_privileged_permission(&request)
            .expect_err("sudo denial is not success");
        assert!(matches!(error, LaunchError::NonZeroExit { .. }));

        let missing = temp.path().join("missing-sudo");
        let error = Launcher::new(Vec::new())
            .with_sudo_program(&missing)
            .run_privileged_permission(&request)
            .expect_err("missing sudo is reported");
        assert!(matches!(error, LaunchError::Spawn { .. }));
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

    fn recording_script_with_cwd(
        directory: &Path,
        name: &str,
        args_record: &Path,
        pwd_record: &Path,
    ) -> PathBuf {
        write_script(
            directory,
            name,
            &format!(
                "printf '%s\\0' \"$@\" > '{}'\npwd > '{}'",
                args_record.to_string_lossy(),
                pwd_record.to_string_lossy()
            ),
        )
    }

    fn canonical(path: &[u8]) -> Vec<u8> {
        let text = String::from_utf8_lossy(path);
        let trimmed = text.trim_end_matches('\n');
        fs::canonicalize(trimmed)
            .expect("recorded directory exists")
            .as_os_str()
            .as_bytes()
            .to_vec()
    }

    #[test]
    fn default_shell_uses_configured_command_arguments_and_exact_working_directory() {
        let temp = TempDir::new().expect("temp dir");
        let work = temp.path().join("work dir;$(touch pwned) & 'quote'");
        fs::create_dir(&work).expect("working directory");
        let args_record = temp.path().join("shell-args");
        let pwd_record = temp.path().join("shell-pwd");
        let script = recording_script_with_cwd(temp.path(), "fakeshell", &args_record, &pwd_record);
        let mut launcher = Launcher::new(Vec::new());
        launcher.interactive_shell = Some(vec![
            script.to_string_lossy().into_owned(),
            "--login".to_owned(),
            "a b;$(touch pwned)".to_owned(),
        ]);

        launcher
            .launch_shell(ShellKind::Default, &work)
            .expect("configured shell succeeds");

        assert_eq!(
            fs::read(&args_record).expect("arguments recorded"),
            b"--login\0a b;$(touch pwned)\0"
        );
        assert_eq!(
            canonical(&fs::read(&pwd_record).expect("pwd recorded")),
            fs::canonicalize(&work)
                .expect("working directory exists")
                .as_os_str()
                .as_bytes()
        );
        assert!(
            !temp.path().join("pwned").exists() && !work.join("pwned").exists(),
            "shell metacharacters must stay literal"
        );
    }

    #[test]
    fn default_shell_falls_back_to_shell_environment_then_bin_sh() {
        let (program, arguments) =
            resolve_default_shell(None, Some(OsStr::from_bytes(b"/opt/fake\xffshell")))
                .expect("environment shell");
        assert_eq!(program.as_bytes(), b"/opt/fake\xffshell");
        assert!(arguments.is_empty());

        let (program, arguments) = resolve_default_shell(None, None).expect("fallback shell");
        assert_eq!(program, OsString::from("/bin/sh"));
        assert!(arguments.is_empty());

        let (program, _) = resolve_default_shell(None, Some(OsStr::new(" \t")))
            .expect("blank environment falls back");
        assert_eq!(program, OsString::from("/bin/sh"));

        let configured = vec!["/bin/zsh".to_owned(), "-l".to_owned()];
        let (program, arguments) =
            resolve_default_shell(Some(&configured), Some(OsStr::new("/bin/bash")))
                .expect("configured shell wins");
        assert_eq!(program, OsString::from("/bin/zsh"));
        assert_eq!(arguments, vec![OsString::from("-l")]);

        let error = resolve_default_shell(None, Some(OsStr::new("bad\nshell")))
            .expect_err("control characters in SHELL are refused");
        assert!(matches!(
            error,
            LaunchError::InvalidShellCommand {
                command: "shell",
                ..
            }
        ));
    }

    #[test]
    fn explicit_bash_and_zsh_use_configured_commands_and_working_directory() {
        let temp = TempDir::new().expect("temp dir");
        let work = temp.path().join("work");
        fs::create_dir(&work).expect("working directory");
        let bash_args = temp.path().join("bash-args");
        let bash_pwd = temp.path().join("bash-pwd");
        let bash = recording_script_with_cwd(temp.path(), "fakebash", &bash_args, &bash_pwd);
        let zsh_args = temp.path().join("zsh-args");
        let zsh_pwd = temp.path().join("zsh-pwd");
        let zsh = recording_script_with_cwd(temp.path(), "fakezsh", &zsh_args, &zsh_pwd);
        let mut launcher = Launcher::new(Vec::new());
        launcher.bash = vec![
            bash.to_string_lossy().into_owned(),
            "--noprofile".to_owned(),
            "two words".to_owned(),
        ];
        launcher.zsh = vec![zsh.to_string_lossy().into_owned(), "-i".to_owned()];

        launcher
            .launch_shell(ShellKind::Bash, &work)
            .expect("bash command succeeds");
        launcher
            .launch_shell(ShellKind::Zsh, &work)
            .expect("zsh command succeeds");

        assert_eq!(
            fs::read(&bash_args).expect("bash arguments"),
            b"--noprofile\0two words\0"
        );
        assert_eq!(
            canonical(&fs::read(&bash_pwd).expect("bash pwd")),
            fs::canonicalize(&work)
                .expect("working directory exists")
                .as_os_str()
                .as_bytes()
        );
        assert_eq!(fs::read(&zsh_args).expect("zsh arguments"), b"-i\0");
        assert_eq!(
            canonical(&fs::read(&zsh_pwd).expect("zsh pwd")),
            fs::canonicalize(&work)
                .expect("working directory exists")
                .as_os_str()
                .as_bytes()
        );
    }

    #[test]
    fn terminal_runs_in_directory_and_substitutes_path_as_one_literal_argument() {
        let temp = TempDir::new().expect("temp dir");
        let work = temp.path().join("dir;$(touch pwned) and 'quote'");
        fs::create_dir(&work).expect("working directory");
        let args_record = temp.path().join("terminal-args");
        let pwd_record = temp.path().join("terminal-pwd");
        let script = recording_script_with_cwd(temp.path(), "faketerm", &args_record, &pwd_record);
        let mut launcher = Launcher::new(Vec::new());
        launcher.terminal = vec![
            script.to_string_lossy().into_owned(),
            "--working-directory".to_owned(),
            "{path}".to_owned(),
        ];

        launcher
            .launch_shell(ShellKind::Terminal, &work)
            .expect("terminal command succeeds");

        let mut expected = b"--working-directory\0".to_vec();
        expected.extend_from_slice(work.as_os_str().as_bytes());
        expected.push(0);
        assert_eq!(
            fs::read(&args_record).expect("terminal arguments recorded"),
            expected
        );
        assert_eq!(
            canonical(&fs::read(&pwd_record).expect("terminal pwd recorded")),
            fs::canonicalize(&work)
                .expect("working directory exists")
                .as_os_str()
                .as_bytes()
        );
        assert!(
            !temp.path().join("pwned").exists() && !work.join("pwned").exists(),
            "path must never be interpreted by a shell"
        );

        let raw_dir = temp
            .path()
            .join(OsString::from_vec(b"raw-\xff-dir".to_vec()));
        fs::create_dir(&raw_dir).expect("non-utf8 directory");
        launcher.terminal = vec![
            script.to_string_lossy().into_owned(),
            "--dir={path}".to_owned(),
        ];
        launcher
            .launch_shell(ShellKind::Terminal, &raw_dir)
            .expect("non-utf8 terminal command succeeds");
        let mut raw_expected = b"--dir=".to_vec();
        raw_expected.extend_from_slice(raw_dir.as_os_str().as_bytes());
        raw_expected.push(0);
        assert_eq!(
            fs::read(&args_record).expect("raw terminal arguments"),
            raw_expected
        );
    }

    #[test]
    fn shell_launch_reports_missing_program_nonzero_exit_and_invalid_inputs() {
        let temp = TempDir::new().expect("temp dir");
        let args_record = temp.path().join("args");
        let pwd_record = temp.path().join("pwd");
        let script = recording_script_with_cwd(temp.path(), "fakeshell", &args_record, &pwd_record);
        let mut launcher = Launcher::new(Vec::new());

        launcher.interactive_shell = Some(vec![
            "rcommander-definitely-missing-interactive-shell".to_owned(),
        ]);
        let missing = launcher
            .launch_shell(ShellKind::Default, temp.path())
            .expect_err("missing shell fails");
        assert!(matches!(missing, LaunchError::Spawn { .. }));
        assert!(missing.to_string().contains("cannot start"));

        let failing = write_script(temp.path(), "failingshell", "exit 7");
        launcher.bash = vec![failing.to_string_lossy().into_owned()];
        let exit = launcher
            .launch_shell(ShellKind::Bash, temp.path())
            .expect_err("non-zero exit fails");
        assert!(matches!(exit, LaunchError::NonZeroExit { .. }));
        assert!(exit.to_string().contains("exited with"));

        launcher.bash = vec![script.to_string_lossy().into_owned()];
        let relative = launcher
            .launch_shell(ShellKind::Bash, Path::new("relative/directory"))
            .expect_err("relative directory is refused");
        assert!(matches!(relative, LaunchError::DangerousPath { .. }));
        assert!(!args_record.exists(), "no program may be spawned");

        launcher.bash.clear();
        let empty = launcher
            .launch_shell(ShellKind::Bash, temp.path())
            .expect_err("empty command is refused");
        assert!(matches!(
            empty,
            LaunchError::InvalidShellCommand {
                command: "bash",
                ..
            }
        ));

        launcher.zsh = vec![
            script.to_string_lossy().into_owned(),
            "bad\0argument".to_owned(),
        ];
        let nul = launcher
            .launch_shell(ShellKind::Zsh, temp.path())
            .expect_err("NUL argument is refused");
        assert!(matches!(nul, LaunchError::InvalidShellCommand { .. }));

        launcher.terminal = vec![
            script.to_string_lossy().into_owned(),
            "{path}".to_owned(),
            "{path}".to_owned(),
        ];
        let duplicate = launcher
            .launch_shell(ShellKind::Terminal, temp.path())
            .expect_err("two placeholders are refused");
        assert!(matches!(duplicate, LaunchError::InvalidShellCommand { .. }));

        launcher.terminal = vec!["{path}".to_owned()];
        let program_placeholder = launcher
            .launch_shell(ShellKind::Terminal, temp.path())
            .expect_err("placeholder in program is refused");
        assert!(matches!(
            program_placeholder,
            LaunchError::InvalidShellCommand { .. }
        ));
        assert!(!args_record.exists());
    }

    #[test]
    fn launcher_loads_shell_and_terminal_commands_from_validated_config() {
        let temp = TempDir::new().expect("temp dir");
        let args_record = temp.path().join("args");
        let pwd_record = temp.path().join("pwd");
        let script = recording_script_with_cwd(temp.path(), "faketerm", &args_record, &pwd_record);
        let program = script.to_string_lossy();
        let config = Config::from_toml_str(&format!(
            r#"
[external]
shell = ["{program}", "-l"]
bash = ["{program}", "--noprofile"]
zsh = ["{program}", "-i"]
terminal = ["{program}", "--working-directory", "{{path}}"]
"#
        ))
        .expect("configuration is valid");

        let launcher = Launcher::from_config(&config);
        assert_eq!(
            launcher.interactive_shell,
            Some(vec![program.clone().into_owned(), "-l".to_owned()])
        );
        assert_eq!(
            launcher.bash,
            vec![program.clone().into_owned(), "--noprofile".to_owned()]
        );
        assert_eq!(
            launcher.zsh,
            vec![program.clone().into_owned(), "-i".to_owned()]
        );
        assert_eq!(
            launcher.terminal,
            vec![
                program.into_owned(),
                "--working-directory".to_owned(),
                "{path}".to_owned()
            ]
        );

        launcher
            .launch_shell(ShellKind::Terminal, temp.path())
            .expect("configured terminal runs");
        let mut expected = b"--working-directory\0".to_vec();
        expected.extend_from_slice(temp.path().as_os_str().as_bytes());
        expected.push(0);
        assert_eq!(
            fs::read(&args_record).expect("arguments recorded"),
            expected
        );
    }
}
