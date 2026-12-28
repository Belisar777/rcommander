//! Entry point and orchestration for the rcommander binary.
//!
//! The binary loads the TOML configuration, reports diagnostics on stderr and
//! starts the two-panel terminal shell when standard output is a terminal.
//! Stage 2 supplies the local backend for directory listings and navigation;
//! file mutations arrive in the following tasks.

use std::io::{IsTerminal, Write};
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use rcommander_config::{
    Config, ConfigSource, ConfigStore, Keymap, default_config_path, default_session_path,
};
use rcommander_tui::{FavoriteDirectory, ShellOptions, Theme};
use tracing_subscriber::util::SubscriberInitExt;

mod cli;
mod launch;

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
            let config = load_configuration();

            if !std::io::stdout().is_terminal() {
                tracing::info!("standard output is not a terminal; not starting the TUI");
                return print_stdout(&non_interactive_notice());
            }

            run_interactive(&config)
        }
    }
}

/// Loads the configuration once and reports its source.
///
/// A broken configuration never prevents the binary from starting: the error
/// is reported and the built-in defaults are used.
fn load_configuration() -> Config {
    match ConfigStore::load_default() {
        Ok(store) => {
            let path = store.path().display();
            match store.source() {
                ConfigSource::File => tracing::info!(%path, "configuration loaded"),
                ConfigSource::Defaults => {
                    tracing::info!(%path, "no configuration file; using defaults");
                }
            }
            store.config().clone()
        }
        Err(error) => {
            tracing::warn!(%error, "configuration could not be loaded; using defaults");
            Config::default()
        }
    }
}

/// Starts the interactive interface and maps failures to an exit code.
fn run_interactive(config: &Config) -> ExitCode {
    let keymap = match config.keymap() {
        Ok(keymap) => keymap,
        Err(error) => {
            tracing::warn!(%error, "configured keymap is unusable; using defaults");
            match fallback_keymap() {
                Some(keymap) => keymap,
                None => return ExitCode::FAILURE,
            }
        }
    };

    let theme = Theme::from_env();
    tracing::info!(
        colors = theme.colors_enabled(),
        "starting terminal user interface"
    );

    let options = ShellOptions {
        show_hidden: config.general.show_hidden,
        sort_by: config.panels.sort_by,
        columns: config.panels.columns.clone(),
        favorites: config
            .favorites
            .entries
            .iter()
            .map(|favorite| FavoriteDirectory {
                name: favorite.name.clone(),
                path: PathBuf::from(&favorite.path),
            })
            .collect(),
        keymap: keymap.clone(),
        config: config.clone(),
        read_only: config.general.read_only,
        running_as_root: process_running_as_root(),
        session_path: default_session_path(),
        config_path: default_config_path(),
    };

    let backend: Arc<dyn rcommander_core::FileBackend> =
        Arc::new(rcommander_fs_local::LocalBackend::new());
    let mut launcher = launch::Launcher::from_config(config);
    match rcommander_tui::run(keymap, theme, options, backend, &mut launcher) {
        Ok(()) => ExitCode::SUCCESS,
        Err(rcommander_tui::TuiError::NotATerminal) => print_stdout(&non_interactive_notice()),
        Err(error) => {
            tracing::error!(%error, "terminal user interface failed");
            eprintln!("rcommander: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Reads the effective uid reported for this process by procfs.
fn process_running_as_root() -> bool {
    match std::fs::metadata("/proc/self") {
        Ok(metadata) => metadata.uid() == 0,
        Err(error) => {
            tracing::warn!(%error, "effective uid could not be determined; sudo fallback stays guarded by explicit confirmation");
            false
        }
    }
}

/// Builds the keymap from built-in defaults.
///
/// Returns `None` only if the compiled-in defaults are themselves invalid,
/// which is a programming error worth reporting explicitly.
fn fallback_keymap() -> Option<Keymap> {
    match Config::default().keymap() {
        Ok(keymap) => Some(keymap),
        Err(error) => {
            tracing::error!(%error, "built-in default keymap is invalid");
            eprintln!("rcommander: built-in default keymap is invalid: {error}");
            None
        }
    }
}

/// Notice printed when the interface cannot or should not start.
fn non_interactive_notice() -> String {
    format!(
        "{} - work in progress\n\n\
         The interactive interface needs a terminal. Standard output is not a\n\
         terminal, so the TUI was not started; no escape sequences were written.\n\n\
         Local browsing, selection, directory and file creation, renaming,\n\
         copying, moving, permanent deletion, symbolic or hard links as well\n\
         as opening files via GIO, the configured external editor,\n\
         confirmed execution, saved remote connections (FTP/FTPS, SFTP,\n\
         SMB) and background server transfers are available in the terminal\n\
         UI. Further operations are still in progress.\n\n\
         Run 'rcommander --help' for available options.\n\
         See TASKS.md and PROGRESS.md for the current stage.\n",
        cli::version_text()
    )
}

fn init_logging() {
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .finish();

    let _ = subscriber.try_init();
}

fn print_stdout(text: &str) -> ExitCode {
    let mut stdout = std::io::stdout().lock();
    if let Err(error) = stdout.write_all(text.as_bytes()) {
        tracing::error!(%error, "failed to write to standard output");
        return ExitCode::FAILURE;
    }
    if let Err(error) = stdout.flush() {
        tracing::error!(%error, "failed to flush standard output");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
