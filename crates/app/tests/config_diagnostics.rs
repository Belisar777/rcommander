//! End-to-end checks that configuration problems are reported, not fatal.
//!
//! Each test points `XDG_CONFIG_HOME` at a temporary directory, so real user
//! configuration is never touched.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn run_with_config(xdg_config_home: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rcommander"))
        .env("XDG_CONFIG_HOME", xdg_config_home)
        .env("RUST_LOG", "info")
        .output()
        .expect("failed to spawn the rcommander binary")
}

fn write_config(xdg_config_home: &Path, content: &str) {
    let directory = xdg_config_home.join("rcommander");
    fs::create_dir_all(&directory).expect("create config directory");
    fs::write(directory.join("config.toml"), content).expect("write config file");
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn valid_configuration_is_loaded() {
    let temp = tempfile::tempdir().expect("temporary directory");
    write_config(temp.path(), "[panels]\nsort_by = \"date\"\n");

    let output = run_with_config(temp.path());

    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(
        stderr(&output).contains("configuration loaded"),
        "stderr: {}",
        stderr(&output)
    );
    assert!(stdout(&output).contains("work in progress"));
}

#[test]
fn connection_profiles_are_loaded_without_secrets() {
    let temp = tempfile::tempdir().expect("temporary directory");
    write_config(
        temp.path(),
        r#"[connections]
profiles = [
  { name = "lab-ftp", kind = "ftp", host = "ftp.example.test", username = "alice" },
  { name = "lab-sftp", kind = "sftp", host = "sftp.example.test", username = "alice", auth = "agent" },
]
"#,
    );

    let output = run_with_config(temp.path());

    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(
        stderr(&output).contains("configuration loaded"),
        "stderr: {}",
        stderr(&output)
    );
    assert!(
        stdout(&output).contains("remote connections"),
        "stdout: {}",
        stdout(&output)
    );
    assert!(
        !stderr(&output).contains("alice"),
        "stderr: {}",
        stderr(&output)
    );
}

#[test]
fn missing_configuration_falls_back_to_defaults() {
    let temp = tempfile::tempdir().expect("temporary directory");

    let output = run_with_config(temp.path());

    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(
        stderr(&output).contains("using defaults"),
        "stderr: {}",
        stderr(&output)
    );
}

#[test]
fn invalid_configuration_is_reported_without_failing() {
    let temp = tempfile::tempdir().expect("temporary directory");
    write_config(temp.path(), "[transfers]\nconcurrency = 0\n");

    let output = run_with_config(temp.path());

    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let diagnostics = stderr(&output);
    assert!(
        diagnostics.contains("transfers.concurrency"),
        "stderr: {diagnostics}"
    );
    assert!(
        diagnostics.contains("using defaults"),
        "stderr: {diagnostics}"
    );
    assert!(
        stdout(&output).contains("still in progress"),
        "stdout: {}",
        stdout(&output)
    );
}
