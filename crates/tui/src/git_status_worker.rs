//! Read-only Git status checks for the active local directory (feature 177).
//!
//! Git is started with literal arguments on a worker thread. Neither the
//! directory path nor Git's porcelain output is interpreted as shell text or
//! decoded as UTF-8.

use std::ffi::OsStr;
use std::io;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread;

/// Short status rendered in the TUI status line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitStatusState {
    /// Git reported no changed or untracked entries.
    Clean,
    /// Git reported one or more changed or untracked entries.
    Changes,
    /// Git is not installed or could not be started.
    Unavailable,
    /// The directory is outside a Git working tree.
    NotRepository,
    /// Git ran but could not report a status.
    Failed,
}

impl GitStatusState {
    /// Compact text suitable for the single-line status area.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Clean => "git clean",
            Self::Changes => "git changes",
            Self::Unavailable => "git unavailable",
            Self::NotRepository => "not a git repo",
            Self::Failed => "git status error",
        }
    }
}

/// Result associated with the exact directory that was checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitStatusOutcome {
    /// Exact local directory passed to Git, including non-UTF-8 bytes.
    pub directory: PathBuf,
    /// Status or honest failure category.
    pub state: GitStatusState,
}

/// Starts a status check without blocking the TUI event loop.
pub fn spawn_git_status(directory: PathBuf) -> io::Result<Receiver<GitStatusOutcome>> {
    spawn_git_status_with_program(directory, OsStr::new("git"))
}

/// Starts a status check using a selected executable (also used by tests).
pub fn spawn_git_status_with_program(
    directory: PathBuf,
    git_program: &OsStr,
) -> io::Result<Receiver<GitStatusOutcome>> {
    let git_program = git_program.to_os_string();
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .name("rcommander-git-status".to_owned())
        .spawn(move || {
            let _ = sender.send(check_git_status(&directory, &git_program));
        })?;
    Ok(receiver)
}

/// Runs a read-only porcelain status check synchronously.
#[must_use]
pub fn check_git_status(directory: &std::path::Path, git_program: &OsStr) -> GitStatusOutcome {
    let state = match Command::new(git_program)
        .arg("-C")
        .arg(directory)
        .arg("status")
        .arg("--porcelain=v1")
        .output()
    {
        Ok(output) if output.status.success() => {
            if output.stdout.is_empty() {
                GitStatusState::Clean
            } else {
                GitStatusState::Changes
            }
        }
        Ok(output) if is_not_repository(&output.stderr) => GitStatusState::NotRepository,
        Ok(_) => GitStatusState::Failed,
        Err(error) if error.kind() == io::ErrorKind::NotFound => GitStatusState::Unavailable,
        Err(_) => GitStatusState::Failed,
    };

    GitStatusOutcome {
        directory: directory.to_path_buf(),
        state,
    }
}

fn is_not_repository(stderr: &[u8]) -> bool {
    const MESSAGE: &[u8] = b"not a git repository";
    stderr
        .windows(MESSAGE.len())
        .any(|window| window.eq_ignore_ascii_case(MESSAGE))
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::fs;
    use std::os::unix::ffi::OsStringExt;
    use std::os::unix::fs::PermissionsExt;

    use tempfile::TempDir;

    use super::*;

    fn fake_git(temp: &TempDir, name: &str, body: &str) -> PathBuf {
        let path = temp.path().join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("fake git script");
        let mut permissions = fs::metadata(&path).expect("script metadata").permissions();
        permissions.set_mode(0o700);
        fs::set_permissions(&path, permissions).expect("make script executable");
        path
    }

    #[test]
    fn reports_clean_and_changed_worktrees() {
        let temp = TempDir::new().expect("temp dir");
        let clean_git = fake_git(&temp, "git-clean", "exit 0");
        let changed_git = fake_git(&temp, "git-changed", "printf ' M file\\n'");

        assert_eq!(
            check_git_status(temp.path(), clean_git.as_os_str()).state,
            GitStatusState::Clean
        );
        assert_eq!(
            check_git_status(temp.path(), changed_git.as_os_str()).state,
            GitStatusState::Changes
        );
    }

    #[test]
    fn distinguishes_missing_program_non_repository_and_git_failure() {
        let temp = TempDir::new().expect("temp dir");
        let missing = temp.path().join("missing-git");
        let not_repo = fake_git(
            &temp,
            "git-not-repo",
            "echo 'fatal: not a git repository' >&2; exit 128",
        );
        let failed = fake_git(&temp, "git-failed", "echo 'permission denied' >&2; exit 1");

        assert_eq!(
            check_git_status(temp.path(), missing.as_os_str()).state,
            GitStatusState::Unavailable
        );
        assert_eq!(
            check_git_status(temp.path(), not_repo.as_os_str()).state,
            GitStatusState::NotRepository
        );
        assert_eq!(
            check_git_status(temp.path(), failed.as_os_str()).state,
            GitStatusState::Failed
        );
    }

    #[test]
    fn preserves_non_utf8_directory_argument_and_runs_on_worker() {
        let temp = TempDir::new().expect("temp dir");
        let argument_capture = temp.path().join("git-argument");
        let script = format!(
            "printf '%s' \"$2\" > '{}'\nprintf ' M file\\n'",
            argument_capture.display()
        );
        let git = fake_git(&temp, "git-capture", &script);
        let directory = temp
            .path()
            .join(OsString::from_vec(b"non-utf8-\xff".to_vec()));

        let receiver = spawn_git_status_with_program(directory.clone(), git.as_os_str())
            .expect("worker thread starts");
        let outcome = receiver.recv().expect("worker result");

        assert_eq!(outcome.directory, directory);
        assert_eq!(outcome.state, GitStatusState::Changes);
        assert_eq!(
            fs::read(argument_capture).expect("captured path bytes"),
            directory.as_os_str().as_encoded_bytes()
        );
    }
}
