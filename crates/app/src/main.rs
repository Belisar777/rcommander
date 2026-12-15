//! Entry point and orchestration for the rcommander binary.
//!
//! Stage 0 provides a runnable skeleton: logging initialization, argument
//! parsing and an honest notice that no file manager features exist yet.

use std::io::Write;
use std::process::ExitCode;

use rcommander_config::{ConfigSource, ConfigStore};
use tracing_subscriber::util::SubscriberInitExt;

mod cli;

/// Exit code used when the command line cannot be understood.
const EXIT_USAGE: u8 = 2;

fn main() -> ExitCode {
    init_logging();

    match cli::parse(std::env::args_os()) {
        Ok(command) => run(command),
        Err(error) => {
            tracing::error!(%error, "invalid command line");
            eprintln!("rcommander: {error}");
            eprintln!("Try 'rcommander --help' for more information.");
            ExitCode::from(EXIT_USAGE)
        }
    }
}

/// Runs the requested command and maps failures to process exit codes.
fn run(command: cli::Command) -> ExitCode {
    match command {
        cli::Command::Help => print_stdout(cli::USAGE),
        cli::Command::Version => {
            let mut text = cli::version_text();
            text.push('\n');
            print_stdout(&text)
        }
        cli::Command::Run => {
            report_configuration();
            tracing::info!("starting rcommander");
            print_stdout(&skeleton_notice())
        }
    }
}

/// Loads the configuration once and reports its source without failing.
///
/// The TUI does not exist yet, so a broken configuration only produces a
/// warning here; it must never prevent the binary from starting.
fn report_configuration() {
    match ConfigStore::load_default() {
        Ok(store) => {
            let path = store.path().display();
            match store.source() {
                ConfigSource::File => tracing::info!(%path, "configuration loaded"),
                ConfigSource::Defaults => {
                    tracing::info!(%path, "no configuration file; using defaults");
                }
            }
        }
        Err(error) => {
            tracing::warn!(%error, "configuration could not be loaded; using defaults");
        }
    }
}

/// Notice printed when the binary is started without arguments.
fn skeleton_notice() -> String {
    format!(
        "{} - stage 1 work in progress\n\n\
         The configuration schema and file loading exist; panels, keybindings\n\
         and file operations are not implemented yet.\n\n\
         Run 'rcommander --help' for available options.\n\
         See TASKS.md and PROGRESS.md for the current stage.\n",
        cli::version_text()
    )
}

/// Initializes logging to stderr, honoring `RUST_LOG` when set.
fn init_logging() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));

    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .finish();

    if let Err(error) = subscriber.try_init() {
        eprintln!("rcommander: failed to initialize logging: {error}");
    }
}

/// Writes `text` to stdout, treating a closed pipe as a normal failure.
fn print_stdout(text: &str) -> ExitCode {
    let mut stdout = std::io::stdout().lock();

    match stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
    {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "failed to write to stdout");
            ExitCode::FAILURE
        }
    }
}
