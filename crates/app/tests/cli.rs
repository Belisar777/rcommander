//! End-to-end checks of the binary command-line interface.

use std::process::{Command, Output};

fn run(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rcommander"))
        .args(arguments)
        .env("RUST_LOG", "off")
        .output()
        .expect("failed to spawn the rcommander binary")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn version_flag_prints_name_and_version() {
    let output = run(&["--version"]);

    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert_eq!(
        stdout(&output).trim(),
        concat!("rcommander ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn help_flag_prints_usage() {
    let output = run(&["--help"]);

    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("Usage: rcommander"), "stdout: {text}");
    assert!(text.contains("--help"), "stdout: {text}");
}

#[test]
fn bare_invocation_reports_the_skeleton_honestly() {
    let output = run(&[]);

    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("work in progress"), "stdout: {text}");
    assert!(
        text.contains("still in progress"),
        "unimplemented features must be named honestly: {text}"
    );
    assert!(
        !text.contains('\u{1b}'),
        "piped output must not contain terminal escape sequences: {text:?}"
    );
}

#[test]
fn unknown_flag_fails_with_usage_exit_code() {
    let output = run(&["--definitely-not-a-flag"]);

    assert_eq!(output.status.code(), Some(2));
    assert!(stdout(&output).is_empty());
    assert!(
        stderr(&output).contains("unrecognized argument"),
        "stderr: {}",
        stderr(&output)
    );
}
