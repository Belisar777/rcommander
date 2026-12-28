//! Minimal command-line parsing for rcommander.
//!
//! Only `--help` and `--version` exist; the interactive interface starts with
//! no arguments. Arguments are handled as [`OsString`] because paths and
//! arguments on Linux are not guaranteed to be valid UTF-8.

use std::ffi::OsString;
use std::fmt;

/// Action requested by the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Print usage information and exit.
    Help,
    /// Print the program name and version and exit.
    Version,
    /// Start the application skeleton.
    Run,
}

/// Arguments that the binary does not understand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliError {
    argument: OsString,
}

impl fmt::Display for CliError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "unrecognized argument: {}",
            self.argument.to_string_lossy()
        )
    }
}

impl std::error::Error for CliError {}

/// Parses arguments, expecting the program name as the first item.
///
/// The stage 0 binary accepts at most one option and rejects anything else
/// instead of silently ignoring it.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, CliError> {
    let mut args = args.into_iter();
    let _program = args.next();

    let Some(argument) = args.next() else {
        return Ok(Command::Run);
    };

    let command = match argument.to_str() {
        Some("-h" | "--help") => Command::Help,
        Some("-V" | "--version") => Command::Version,
        _ => return Err(CliError { argument }),
    };

    if let Some(extra) = args.next() {
        return Err(CliError { argument: extra });
    }

    Ok(command)
}

/// Usage text printed for `--help`.
pub const USAGE: &str = "\
Usage: rcommander [OPTIONS]

A two-panel file manager for Linux (work in progress).

Options:
  -h, --help     Print this help and exit
  -V, --version  Print version information and exit

Current build: the interactive two-panel TUI lists local directories,
navigates, selects entries and supports creating, renaming, copying, moving
and deleting files and directories, links, permissions and opening files via
GIO or the configured external editor. Archives, previews and remote
backends are not implemented yet.
";

/// Version line printed for `--version`.
pub fn version_text() -> String {
    format!("rcommander {}", rcommander_core::VERSION)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> Vec<OsString> {
        items.iter().map(OsString::from).collect()
    }

    #[test]
    fn no_arguments_runs_the_application() {
        assert_eq!(parse(args(&["rcommander"])), Ok(Command::Run));
    }

    #[test]
    fn help_flags_are_recognized() {
        for flag in ["-h", "--help"] {
            assert_eq!(
                parse(args(&["rcommander", flag])),
                Ok(Command::Help),
                "flag: {flag}"
            );
        }
    }

    #[test]
    fn version_flags_are_recognized() {
        for flag in ["-V", "--version"] {
            assert_eq!(
                parse(args(&["rcommander", flag])),
                Ok(Command::Version),
                "flag: {flag}"
            );
        }
    }

    #[test]
    fn first_item_is_the_program_name() {
        assert_eq!(parse(args(&["--help"])), Ok(Command::Run));
    }

    #[test]
    fn unknown_argument_is_rejected() {
        let error = parse(args(&["rcommander", "--frobnicate"]))
            .expect_err("unknown flag must not be accepted");

        assert!(error.to_string().contains("--frobnicate"));
    }

    #[test]
    fn extra_arguments_are_rejected_instead_of_ignored() {
        let error = parse(args(&["rcommander", "--help", "--version"]))
            .expect_err("a second option must not be silently ignored");

        assert!(error.to_string().contains("--version"));
    }

    #[test]
    fn non_utf8_argument_is_rejected_without_panicking() {
        use std::os::unix::ffi::OsStringExt;

        let invalid = OsString::from_vec(vec![b'-', b'-', 0xFF]);
        let error = parse(vec![OsString::from("rcommander"), invalid])
            .expect_err("non UTF-8 flag must not be accepted");

        assert!(!error.to_string().is_empty());
    }

    #[test]
    fn long_non_utf8_argument_is_preserved_in_the_cli_error() {
        use std::os::unix::ffi::OsStringExt;

        let mut bytes = vec![b'x'; 3_500];
        bytes.push(0xff);
        let argument = OsString::from_vec(bytes);
        let error = parse(vec![OsString::from("rcommander"), argument.clone()])
            .expect_err("unknown long path-like argument must be rejected");
        assert_eq!(error.argument, argument);
    }

    #[test]
    fn version_text_contains_the_crate_version() {
        assert_eq!(
            version_text(),
            format!("rcommander {}", rcommander_core::VERSION)
        );
    }
}
