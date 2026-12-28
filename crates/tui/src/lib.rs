//! Terminal user interface for rcommander.
//!
//! Stage 1 provides the two-panel shell (features 001, 002, 003, 005, 006,
//! 007, 008, 009, 010, 012, 013, 016, 020, 022 and 164): terminal initialization
//! with guaranteed restoration, a pure render function, terminal-derived
//! colors honoring `NO_COLOR`, keyboard navigation, marking, a status line,
//! mouse clicks, wheel scrolling and a context menu, a hidden-file toggle,
//! sorting, configurable columns, a quick filter, per-panel directory history,
//! favorite directories, a file information overlay, a fuzzy command palette
//! and a configuration dialog. Stage 2 adds real directory listings through
//! `FileBackend`, `Enter` navigation, mask/regex selection, safe creation of
//! directories and empty files, renaming, copying, moving and permanent
//! deletion. Remaining file mutations and dialogs arrive later.
//!
//! The interface is only started when standard output is a terminal; when the
//! binary is piped or captured, no escape sequences are written and the
//! caller can print an honest notice instead. See ADR-016, ADR-017 and
//! ADR-024.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::io::IsTerminal;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers,
};
use ratatui::crossterm::execute;
use ratatui::layout::Rect;
use rcommander_config::{Config, ConfigStore, Keymap, ReloadOutcome, SessionPaths, SessionStore};
use rcommander_core::{CoreError, FileBackend, OperationKind, OperationLogEntry, OperationStatus};
use rcommander_fs_remote::TransferOptions;
use rcommander_search::{DirectorySizeUpdate, SyncPlan};
use thiserror::Error;

pub mod app;
pub mod archive_panel;
pub mod archive_worker;
pub mod batch_rename_dialog;
pub mod clipboard;
pub mod columns;
pub mod command_line;
pub mod config_dialog;
pub mod confirm_dialog;
pub mod copy_dialog;
pub mod create_dialog;
pub mod delete_dialog;
pub mod geometry;
pub mod git_status_worker;
pub mod history;
pub mod info;
pub mod input;
pub mod link_dialog;
pub mod palette;
pub mod panel;
pub mod permission_dialog;
pub mod remote;
pub mod rename_dialog;
pub mod search_dialog;
pub mod search_worker;
pub mod selection;
pub mod sync_dialog;
pub mod sync_worker;
pub mod theme;
pub mod transfer_worker;
pub mod ui;
pub mod virtual_panel;

pub use app::{
    App, BatchRenameRequest, BatchUndoRequest, CommandRequest, CommandRequestKind,
    ConnectionRequest, CopyRequest, CreateRequest, DeleteRequest, FavoriteDirectory,
    LinkConfirmation, LinkRequest, MoveRequest, OpenKind, OpenRequest, PanelConnection,
    PermissionChange, PermissionRequest, PrivilegeConfirmation, READ_ONLY_WARNING, RenameRequest,
    ShellKind, ShellOptions, ShellRequest, TransferDisplay, TransferQueueItem, UndoOutcome,
    connection_label, sudo_permission_arguments,
};
pub use archive_panel::{ArchivePanel, ArchiveRow};
pub use archive_worker::{
    ArchiveOutcome, ArchiveRequest, execute_archive_request, spawn_archive_request,
};
pub use batch_rename_dialog::{BatchRenameDialog, RuleKind};
pub use command_line::{
    CommandHistory, CommandLine, CommandParseError, CompletionOutcome, ParsedCommand, parse_command,
};
pub use config_dialog::{ChangeDirection, ConfigDialog, ConfigField, ConfigRow};
pub use confirm_dialog::ConfirmDialog;
pub use copy_dialog::CopyDialog;
pub use create_dialog::{CreateDialog, CreateKind};
pub use delete_dialog::{DeleteDialog, DeleteTarget};
pub use git_status_worker::{GitStatusOutcome, GitStatusState, check_git_status, spawn_git_status};
pub use history::DirectoryHistory;
pub use info::FileInfo;
pub use input::{
    BatchRenameInput, CommandLineInput, ConfigDialogInput, FilterInput, LinkInput, PaletteInput,
    PermissionInput, PointerEvent, PointerKind, SearchInput, VirtualPanelInput,
};
pub use link_dialog::{LinkDialog, LinkField, LinkKind};
pub use palette::{Command, CommandItem, CommandPalette, ContextMenu};
pub use panel::{Motion, Panel, PanelEntry, PanelId};
pub use permission_dialog::{
    OwnerField, PermissionDialog, PermissionKind, mode_label, symbolic_permissions,
};
pub use remote::{BackendRouter, PanelBackends, ProfileConnector, SystemProfileConnector};
pub use rename_dialog::RenameDialog;
pub use search_dialog::{
    SearchDialog, SearchDialogAction, SearchField, SearchMode, external_tools, parse_size_filter,
    parse_size_value, parse_time_filter,
};
pub use search_worker::{SearchOutcome, SearchRequest, execute_search, spawn_search};
pub use selection::{Matcher, SelectionDialog, SelectionMode};
pub use sync_dialog::{SyncDialog, SyncDialogAction, SyncDialogPhase};
pub use sync_worker::{
    SyncApplyRequest, SyncExecutionOutcome, SyncRequest, build_sync_plan, execute_sync_plan,
    spawn_sync_apply, spawn_sync_plan,
};
pub use theme::{EntryKind, Theme};
pub use transfer_worker::{
    TransferHandle, TransferOutcome, TransferQueue, TransferTask, TransferUpdate, spawn_transfer,
};
pub use virtual_panel::{ResultEntry, VirtualPanel};

/// Crossterm types re-exported for callers that build key events.
pub use ratatui::crossterm;

/// Failure while starting or running the interactive interface.
#[derive(Debug, Error)]
pub enum TuiError {
    /// Standard output is not a terminal, so raw mode cannot be used.
    #[error("standard output is not a terminal; the interactive interface was not started")]
    NotATerminal,

    /// The terminal could not be initialized.
    #[error("failed to initialize the terminal: {0}")]
    Initialize(#[source] std::io::Error),

    /// Reading events or drawing failed after initialization.
    #[error("terminal I/O failed: {0}")]
    Io(#[source] std::io::Error),
}

impl From<std::io::Error> for TuiError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// Launches external programs for open and run actions.
///
/// The TUI keeps this behind a trait so its state stays free of process
/// launching and can be tested without a terminal. The binary implements it
/// safely in `crates/app/src/launch.rs` using program plus arguments only.
pub trait FileLauncher {
    /// Applies validated runtime configuration to external program launching.
    fn apply_config(&mut self, _config: &Config) {}

    /// Opens a path in the system default application through GIO.
    fn open_system(&mut self, path: &std::path::Path) -> Result<(), String>;
    /// Opens a path in the configured external editor.
    fn open_editor(&mut self, path: &std::path::Path) -> Result<(), String>;
    /// Runs an executable after the user confirmed the exact path.
    fn run_executable(&mut self, path: &std::path::Path) -> Result<(), String>;
    /// Runs a configured custom action as program plus arguments (feature 159).
    fn run_custom_action(&mut self, action_id: &str, path: &std::path::Path) -> Result<(), String>;
    /// Runs a command-line program plus arguments without a shell
    /// (features 165, 166).
    fn run_command(
        &mut self,
        program: &OsStr,
        arguments: &[OsString],
        working_directory: Option<&std::path::Path>,
    ) -> Result<(), String>;
    /// Runs one confirmed chmod or chown operation through sudo.
    fn run_privileged_permission(&mut self, request: &PermissionRequest) -> Result<(), String> {
        let arguments = app::sudo_permission_arguments(request);
        self.run_command(OsStr::new("sudo"), &arguments, None)
    }
    /// Runs an explicit `!` shell command through the configured shell
    /// (feature 165).
    fn run_shell_command(
        &mut self,
        script: &OsStr,
        working_directory: Option<&std::path::Path>,
    ) -> Result<(), String>;
    /// Starts an interactive shell or terminal emulator in the exact local
    /// working directory (features 169–173).
    fn launch_shell(
        &mut self,
        kind: ShellKind,
        working_directory: &std::path::Path,
    ) -> Result<(), String>;
}

/// Runs the interactive interface until the user quits.
///
/// The terminal is restored on normal return, on I/O errors and through the
/// panic hook installed by `ratatui::try_init`. Mouse capture is disabled on
/// every exit path as well. The terminal is temporarily suspended around
/// interactive editors and executed programs.
pub fn run(
    keymap: Keymap,
    theme: Theme,
    options: ShellOptions,
    backend: Arc<dyn FileBackend>,
    launcher: &mut dyn FileLauncher,
) -> Result<(), TuiError> {
    run_with_connector(
        keymap,
        theme,
        options,
        backend,
        Arc::new(remote::SystemProfileConnector),
        launcher,
    )
}

/// Runs the interactive interface with an explicit profile connector.
///
/// Production uses [`run`], which connects through the system keyring. Tests
/// can supply a fake connector to exercise profile selection and remote
/// backend routing without touching real servers or secrets.
pub fn run_with_connector(
    keymap: Keymap,
    theme: Theme,
    options: ShellOptions,
    backend: Arc<dyn FileBackend>,
    connector: Arc<dyn ProfileConnector>,
    launcher: &mut dyn FileLauncher,
) -> Result<(), TuiError> {
    if !std::io::stdout().is_terminal() {
        return Err(TuiError::NotATerminal);
    }

    let mut terminal = ratatui::try_init().map_err(TuiError::Initialize)?;
    let mouse_enabled = match enable_mouse() {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(%error, "mouse capture could not be enabled; continuing without mouse");
            false
        }
    };
    install_panic_hook(mouse_enabled);

    let result = event_loop(
        &mut terminal,
        &keymap,
        theme,
        options,
        backend,
        connector,
        launcher,
    );

    if mouse_enabled {
        disable_mouse();
    }
    ratatui::restore();
    result
}

fn event_loop(
    terminal: &mut DefaultTerminal,
    keymap: &Keymap,
    theme: Theme,
    options: ShellOptions,
    backend: Arc<dyn FileBackend>,
    connector: Arc<dyn ProfileConnector>,
    launcher: &mut dyn FileLauncher,
) -> Result<(), TuiError> {
    let session_path = options.session_path.clone();
    let config_path = options.config_path.clone();
    let mut app = App::with_options(options);
    let mut active_keymap = keymap.clone();
    let mut config_store = None;
    let mut backends = remote::PanelBackends::new(backend);
    backends.set_read_only(app.is_read_only());
    let mut connection: Option<PendingConnection> = None;
    let mut search_results: Option<Receiver<SearchOutcome>> = None;
    let mut sync_plan_results: Option<Receiver<std::result::Result<SyncPlan, String>>> = None;
    let mut sync_apply_results: Option<Receiver<SyncExecutionOutcome>> = None;
    let mut archive_results: Option<Receiver<ArchiveOutcome>> = None;
    let mut git_status_results = None;
    let mut git_status_requested = None;
    let mut git_status_last_started = std::time::Instant::now();
    let transfer_queue = TransferQueue::with_concurrency(app.transfer_concurrency())?;
    let mut directory_size_results: Option<Receiver<DirectorySizeUpdate>> = None;
    let mut requested_directory_sizes: BTreeSet<PathBuf> = BTreeSet::new();

    let current = std::env::current_dir();
    let fallback = current
        .as_ref()
        .cloned()
        .unwrap_or_else(|_| PathBuf::from("/"));
    let restored = session_path
        .as_deref()
        .and_then(|path| match SessionStore::new(path).load() {
            Ok(Some(paths)) => Some(paths),
            Ok(None) => None,
            Err(error) => {
                app.set_notice(format!("Last session could not be loaded: {error}"));
                None
            }
        });
    match restored {
        Some(paths) => {
            let left = usable_session_directory(&paths.left).unwrap_or_else(|| {
                app.set_notice(format!(
                    "Last session path is unavailable: {}",
                    paths.left.display()
                ));
                fallback.clone()
            });
            let right = usable_session_directory(&paths.right).unwrap_or_else(|| {
                app.set_notice(format!(
                    "Last session path is unavailable: {}",
                    paths.right.display()
                ));
                fallback.clone()
            });
            app.panel_mut(PanelId::Left).visit_directory(&left);
            app.panel_mut(PanelId::Right).visit_directory(&right);
        }
        None => match current {
            Ok(directory) => app.start_both(&directory),
            Err(error) => app.set_notice(format!("Current directory is unavailable: {error}")),
        },
    }

    loop {
        if app.take_config_reload_request()
            && reload_configuration(
                &mut app,
                config_path.as_deref(),
                &mut config_store,
                &mut active_keymap,
            )
        {
            launcher.apply_config(app.config());
            backends.set_read_only(app.is_read_only());
        }
        run_pending_connection(&mut app, &mut backends, &connector, &mut connection);
        poll_connection(&mut app, &mut backends, &mut connection);
        update_git_status(
            &mut app,
            &mut git_status_results,
            &mut git_status_requested,
            &mut git_status_last_started,
        );
        run_pending_archive(&mut app, &mut archive_results);
        poll_archive_results(&mut app, &mut archive_results);
        run_pending_search(&mut app, &mut search_results);
        poll_search_results(&mut app, &mut search_results);
        run_pending_sync_plan(&mut app, &mut sync_plan_results);
        poll_sync_plan_results(&mut app, &mut sync_plan_results);
        run_pending_sync_apply(&mut app, &backends, &mut sync_apply_results);
        poll_sync_apply_results(&mut app, &mut sync_apply_results);
        run_pending_create(&mut app, &backends);
        run_pending_rename(&mut app, &backends);
        run_pending_batch_rename(&mut app, &backends);
        run_pending_undo(&mut app, &backends);
        run_pending_copy(&mut app, &backends);
        run_pending_move(&mut app, &backends);
        run_pending_copy_to_other(&mut app, &backends);
        run_pending_delete(&mut app, &backends);
        run_pending_link(&mut app, &backends);
        run_pending_permission(&mut app, &backends);
        run_pending_privileged_permission(&mut app, terminal, launcher)?;
        run_pending_open(&mut app, terminal, launcher)?;
        run_pending_command(&mut app, terminal, launcher)?;
        run_pending_shell(&mut app, terminal, launcher)?;
        load_pending_listings(&mut app, &backends);
        run_pending_transfers(&mut app, &transfer_queue);
        poll_transfer_queue_cancel(&mut app, &transfer_queue);
        poll_transfer_queue_controls(&mut app, &transfer_queue);
        poll_transfer_queue_updates(&mut app, &transfer_queue);
        poll_directory_sizes(
            &mut app,
            &mut directory_size_results,
            &mut requested_directory_sizes,
        );
        app.set_viewport(viewport(terminal)?);
        terminal.draw(|frame| ui::render(frame, &app, theme))?;

        if app.is_quitting() {
            if let Some(path) = session_path.as_deref() {
                let paths = SessionPaths {
                    left: app
                        .panel(PanelId::Left)
                        .current_directory()
                        .unwrap_or(&fallback)
                        .to_path_buf(),
                    right: app
                        .panel(PanelId::Right)
                        .current_directory()
                        .unwrap_or(&fallback)
                        .to_path_buf(),
                };
                if let Err(error) = SessionStore::new(path).save(&paths) {
                    tracing::warn!(%error, "last working session could not be saved");
                }
            }
            return Ok(());
        }

        if !event::poll(Duration::from_millis(50))? {
            continue;
        }

        match event::read()? {
            Event::Key(key) => {
                if app.command_line_editing() {
                    if let Some(input) = input::command_line_input(key) {
                        app.handle_command_line_input(input);
                    }
                    continue;
                }

                if is_force_quit(&key) {
                    app.quit();
                    continue;
                }

                if app.filter_editing() {
                    if let Some(input) = input::filter_input(key) {
                        app.handle_filter_input(input);
                    }
                    continue;
                }

                if app.help_open() {
                    if let Some(input) = input::help_input(key) {
                        app.handle_help_input(input);
                    }
                    continue;
                }

                if app.palette_open() {
                    if let Some(input) = input::palette_input(key) {
                        app.handle_palette_input(input);
                    }
                    continue;
                }

                if app.sync_dialog_open() {
                    if let Some(input) = input::filter_input(key) {
                        app.handle_sync_input(input);
                    }
                    continue;
                }

                if app.search_dialog_open() {
                    if let Some(input) = input::search_input(key) {
                        app.handle_search_input(input);
                    }
                    continue;
                }

                if app.archive_panel_open() {
                    if let Some(input) = input::virtual_panel_input(key) {
                        app.handle_virtual_panel_input(input);
                        continue;
                    }
                    if let Some(chord) = input::chord_for(key) {
                        if let Some(action) = active_keymap.action_for(&chord) {
                            app.handle_action(action);
                        }
                    }
                    continue;
                }

                if app.virtual_panel_open() {
                    if let Some(input) = input::virtual_panel_input(key) {
                        app.handle_virtual_panel_input(input);
                    }
                    continue;
                }

                if app.config_dialog_open() {
                    if let Some(input) = input::config_dialog_input(key) {
                        app.handle_config_dialog_input(input);
                    }
                    continue;
                }

                if app.selection_dialog_open() {
                    if let Some(input) = input::filter_input(key) {
                        app.handle_selection_input(input);
                    }
                    continue;
                }

                if app.create_dialog_open() {
                    if let Some(input) = input::filter_input(key) {
                        app.handle_create_input(input);
                    }
                    continue;
                }

                if app.delete_dialog_open() {
                    if let Some(input) = input::filter_input(key) {
                        app.handle_delete_input(input);
                    }
                    continue;
                }

                if app.confirm_open() {
                    if let Some(input) = input::filter_input(key) {
                        app.handle_confirm_input(input);
                    }
                    continue;
                }

                if app.rename_dialog_open() {
                    if let Some(input) = input::filter_input(key) {
                        app.handle_rename_input(input);
                    }
                    continue;
                }

                if app.copy_dialog_open() {
                    if let Some(input) = input::filter_input(key) {
                        app.handle_copy_input(input);
                    }
                    continue;
                }

                if app.link_dialog_open() {
                    if let Some(input) = input::link_input(key) {
                        app.handle_link_input(input);
                    }
                    continue;
                }

                if app.permission_dialog_open() {
                    if let Some(input) = input::permission_input(key) {
                        app.handle_permission_input(input);
                    }
                    continue;
                }

                if app.batch_rename_dialog_open() {
                    if let Some(input) = input::batch_rename_input(key) {
                        app.handle_batch_rename_input(input);
                    }
                    continue;
                }

                if let Some(chord) = input::chord_for(key) {
                    if let Some(action) = active_keymap.action_for(&chord) {
                        app.handle_action(action);
                    }
                }
            }
            Event::Mouse(mouse) => {
                if let Some(pointer) = input::pointer_event(mouse) {
                    app.handle_pointer(pointer, viewport(terminal)?);
                }
            }
            _ => {}
        }
    }
}

fn reload_configuration(
    app: &mut App,
    path: Option<&std::path::Path>,
    store: &mut Option<ConfigStore>,
    active_keymap: &mut Keymap,
) -> bool {
    let Some(path) = path else {
        app.set_notice("Configuration reload is unavailable: no configuration path.");
        return false;
    };

    if store.is_none() {
        match ConfigStore::load(path) {
            Ok(loaded) => {
                let config = loaded.config().clone();
                if let Err(error) = app.apply_reloaded_config(config.clone()) {
                    app.set_notice(format!(
                        "Configuration reload failed: {error}. Previous configuration remains active."
                    ));
                    return false;
                }
                *active_keymap = app.keymap().clone();
                *store = Some(loaded);
                return true;
            }
            Err(error) => {
                app.set_notice(format!(
                    "Configuration reload failed: {error}. Previous configuration remains active."
                ));
                return false;
            }
        }
    }

    let Some(store) = store.as_mut() else {
        app.set_notice("Configuration reload failed: configuration store is unavailable.");
        return false;
    };
    match store.reload() {
        Ok(ReloadOutcome::Changed) => {
            let config = store.config().clone();
            match app.apply_reloaded_config(config.clone()) {
                Ok(()) => {
                    *active_keymap = app.keymap().clone();
                    true
                }
                Err(error) => {
                    app.set_notice(format!(
                        "Configuration reload failed: {error}. Previous configuration remains active."
                    ));
                    false
                }
            }
        }
        Ok(ReloadOutcome::Unchanged) => {
            app.set_notice("Configuration is unchanged.");
            false
        }
        Ok(ReloadOutcome::FileMissing) => {
            app.set_notice("Configuration file is missing; active settings were kept.");
            false
        }
        Err(error) => {
            app.set_notice(format!(
                "Configuration reload failed: {error}. Previous configuration remains active."
            ));
            false
        }
    }
}

fn usable_session_directory(path: &std::path::Path) -> Option<PathBuf> {
    std::fs::metadata(path)
        .ok()
        .filter(|metadata| metadata.is_dir())
        .map(|_| path.to_path_buf())
}

#[cfg(test)]
mod session_tests {
    use super::usable_session_directory;

    #[test]
    fn existing_directory_is_accepted_and_missing_path_is_rejected() {
        let temp = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            usable_session_directory(temp.path()),
            Some(temp.path().to_path_buf())
        );
        assert_eq!(usable_session_directory(&temp.path().join("missing")), None);
    }
}

#[cfg(test)]
mod configuration_reload_tests {
    use std::fs;

    use rcommander_config::{Action, Config, Key, KeyChord, Modifiers};
    use tempfile::tempdir;

    use super::reload_configuration;
    use crate::{App, ShellOptions};

    #[test]
    fn palette_reload_applies_a_changed_keymap_without_restarting() {
        let directory = tempdir().expect("temporary config directory");
        let path = directory.path().join("config.toml");
        let mut config = Config::default();
        config.keybindings.toggle_hidden = "Alt+J".to_owned();
        fs::write(&path, config.to_toml_string().expect("serialize config")).expect("write config");

        let mut app = App::with_options(ShellOptions::default());
        let mut store = None;
        let mut active_keymap = app.keymap().clone();
        app.handle_action(Action::ReloadConfiguration);
        assert!(app.take_config_reload_request());
        assert!(reload_configuration(
            &mut app,
            Some(&path),
            &mut store,
            &mut active_keymap,
        ));

        let new_chord = KeyChord::new(Modifiers::ALT, Key::Char('j'));
        let old_chord = KeyChord::new(Modifiers::ALT, Key::Char('h'));
        assert_eq!(
            active_keymap.action_for(&new_chord),
            Some(Action::ToggleHidden)
        );
        assert_ne!(
            active_keymap.action_for(&old_chord),
            Some(Action::ToggleHidden)
        );
        assert_eq!(app.keymap(), &active_keymap);
        assert_eq!(app.notice(), Some("Configuration reloaded."));
    }

    #[test]
    fn invalid_reload_keeps_the_last_active_configuration_and_keymap() {
        let directory = tempdir().expect("temporary config directory");
        let path = directory.path().join("config.toml");
        let mut app = App::new();
        let mut store = None;
        let mut active_keymap = app.keymap().clone();
        fs::write(
            &path,
            Config::default().to_toml_string().expect("serialize"),
        )
        .expect("write initial config");
        assert!(reload_configuration(
            &mut app,
            Some(&path),
            &mut store,
            &mut active_keymap,
        ));
        let previous_config = app.config().clone();
        let previous_keymap = active_keymap.clone();

        fs::write(&path, "[keybindings]\nprofile = \"invalid\"\n").expect("write invalid config");
        app.handle_action(Action::ReloadConfiguration);
        assert!(app.take_config_reload_request());
        assert!(!reload_configuration(
            &mut app,
            Some(&path),
            &mut store,
            &mut active_keymap,
        ));

        assert_eq!(app.config(), &previous_config);
        assert_eq!(active_keymap, previous_keymap);
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Previous configuration remains active"))
        );
    }

    #[test]
    fn missing_config_path_reports_an_explicit_notice() {
        let mut app = App::new();
        let mut store = None;
        let mut active_keymap = app.keymap().clone();

        assert!(!reload_configuration(
            &mut app,
            None,
            &mut store,
            &mut active_keymap,
        ));
        assert_eq!(
            app.notice(),
            Some("Configuration reload is unavailable: no configuration path.")
        );
    }
}

/// Refreshes the active local directory's Git status without blocking input.
fn update_git_status(
    app: &mut App,
    receiver: &mut Option<Receiver<GitStatusOutcome>>,
    requested: &mut Option<PathBuf>,
    last_started: &mut std::time::Instant,
) {
    let outcome = match receiver.as_ref() {
        Some(results) => match results.try_recv() {
            Ok(outcome) => Some(Ok(outcome)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(())),
        },
        None => None,
    };

    match outcome {
        Some(Ok(outcome)) => {
            *receiver = None;
            app.apply_git_status(outcome);
            *last_started = std::time::Instant::now();
        }
        Some(Err(())) => {
            *receiver = None;
            if let Some(directory) = requested.clone() {
                app.apply_git_status(GitStatusOutcome {
                    directory,
                    state: GitStatusState::Failed,
                });
            }
            *last_started = std::time::Instant::now();
        }
        None => {}
    }

    let Some(directory) = app.git_status_directory().map(PathBuf::from) else {
        *requested = None;
        return;
    };
    let location_changed = requested.as_ref() != Some(&directory);
    let refresh_due = last_started.elapsed() >= Duration::from_secs(3);
    if receiver.is_some() || (!location_changed && !refresh_due) {
        return;
    }

    *requested = Some(directory.clone());
    *last_started = std::time::Instant::now();
    match crate::git_status_worker::spawn_git_status(directory.clone()) {
        Ok(results) => *receiver = Some(results),
        Err(_) => app.apply_git_status(GitStatusOutcome {
            directory,
            state: GitStatusState::Failed,
        }),
    }
}

/// Starts a background archive worker requested by the TUI.
fn run_pending_archive(app: &mut App, receiver: &mut Option<Receiver<ArchiveOutcome>>) {
    if receiver.is_some() {
        return;
    }
    let Some(request) = app.take_archive_request() else {
        return;
    };
    if app.is_read_only() && request.is_write() {
        let (operation, paths) = match &request {
            ArchiveRequest::Extract {
                archive,
                target_dir,
                ..
            } => (
                OperationKind::ArchiveExtract,
                vec![archive.clone(), target_dir.clone()],
            ),
            ArchiveRequest::Create {
                source_dir,
                archive_path,
                ..
            } => (
                OperationKind::ArchiveCreate,
                vec![source_dir.clone(), archive_path.clone()],
            ),
            ArchiveRequest::Add {
                archive_path,
                sources,
                ..
            } => {
                let mut paths = Vec::with_capacity(sources.len() + 1);
                paths.push(archive_path.clone());
                paths.extend(sources.iter().cloned());
                (OperationKind::ArchiveAdd, paths)
            }
            ArchiveRequest::Test { .. } => (OperationKind::ArchiveTest, Vec::new()),
        };
        OperationLogEntry::new(
            operation,
            OperationStatus::Refused,
            paths,
            Some("read-only mode: archive writes are disabled"),
        )
        .emit();
        app.set_notice("Read-only mode: archive writes are disabled.");
        return;
    }

    match spawn_archive_request(request) {
        Ok(results) => *receiver = Some(results),
        Err(error) => app.finish_archive_failure(format!("Cannot start archive worker: {error}")),
    }
}

/// Applies a finished background archive result without blocking the loop.
fn poll_archive_results(app: &mut App, receiver: &mut Option<Receiver<ArchiveOutcome>>) {
    let outcome = match receiver.as_ref() {
        Some(results) => match results.try_recv() {
            Ok(outcome) => Some(Ok(outcome)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(())),
        },
        None => None,
    };

    match outcome {
        Some(Ok(outcome)) => {
            *receiver = None;
            app.apply_archive_outcome(outcome);
        }
        Some(Err(())) => {
            *receiver = None;
            app.finish_archive_failure("Archive worker stopped without returning a result.");
        }
        None => {}
    }
}

/// Starts a background search or metadata worker requested by the dialog.
fn run_pending_search(app: &mut App, receiver: &mut Option<Receiver<SearchOutcome>>) {
    let Some(request) = app.take_search_request() else {
        return;
    };

    match spawn_search(request) {
        Ok(results) => {
            *receiver = Some(results);
            app.set_notice("Search running in the background...");
        }
        Err(error) => app.finish_search_failure(format!("Cannot start search worker: {error}")),
    }
}

/// Applies a finished background result without blocking the event loop.
fn poll_search_results(app: &mut App, receiver: &mut Option<Receiver<SearchOutcome>>) {
    let outcome = match receiver.as_ref() {
        Some(results) => match results.try_recv() {
            Ok(outcome) => Some(Ok(outcome)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(())),
        },
        None => None,
    };

    match outcome {
        Some(Ok(outcome)) => {
            *receiver = None;
            app.apply_search_outcome(outcome);
        }
        Some(Err(())) => {
            *receiver = None;
            app.finish_search_failure("Search worker stopped without returning a result.");
        }
        None => {}
    }
}

/// Starts a background synchronization planning worker requested by the UI.
fn run_pending_sync_plan(
    app: &mut App,
    receiver: &mut Option<Receiver<std::result::Result<SyncPlan, String>>>,
) {
    if receiver.is_some() {
        return;
    }
    let Some(request) = app.take_sync_plan_request() else {
        return;
    };
    if app.is_read_only() {
        app.refuse_sync_plan_read_only(vec![request.left.clone(), request.right.clone()]);
        return;
    }

    match crate::sync_worker::spawn_sync_plan(request) {
        Ok(results) => {
            *receiver = Some(results);
            app.set_notice("Comparing directories...");
        }
        Err(error) => app
            .finish_sync_plan_failure(format!("Cannot start synchronization plan worker: {error}")),
    }
}

/// Applies a finished synchronization plan without blocking the event loop.
fn poll_sync_plan_results(
    app: &mut App,
    receiver: &mut Option<Receiver<std::result::Result<SyncPlan, String>>>,
) {
    let result = match receiver.as_ref() {
        Some(results) => match results.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(
                "synchronization plan worker stopped without returning a result".to_owned(),
            )),
        },
        None => None,
    };

    if let Some(result) = result {
        *receiver = None;
        app.apply_sync_plan_result(result);
    }
}

/// Starts a confirmed synchronization plan on a background worker.
fn run_pending_sync_apply<R: BackendRouter + ?Sized>(
    app: &mut App,
    router: &R,
    receiver: &mut Option<Receiver<SyncExecutionOutcome>>,
) {
    if receiver.is_some() {
        return;
    }
    let Some(request) = app.take_sync_apply_request() else {
        return;
    };
    if app.is_read_only() {
        let mut paths = vec![
            request.plan.source_root.clone(),
            request.plan.target_root.clone(),
        ];
        for action in &request.plan.actions {
            if let Some(source) = &action.source {
                paths.push(source.clone());
            }
            paths.push(action.target.clone());
        }
        app.refuse_sync_apply_read_only(paths);
        return;
    }
    let Some(backend) = router.backend_arc(request.backend_panel) else {
        app.finish_sync_failure("Cannot synchronize: the selected panel backend is unavailable.");
        return;
    };

    match crate::sync_worker::spawn_sync_apply(backend, request.plan, request.confirm_deletions) {
        Ok(results) => {
            *receiver = Some(results);
            app.set_notice("Synchronizing directories...");
        }
        Err(error) => {
            app.finish_sync_failure(format!("Cannot start synchronization worker: {error}"))
        }
    }
}

/// Applies a finished synchronization execution without blocking the loop.
fn poll_sync_apply_results(app: &mut App, receiver: &mut Option<Receiver<SyncExecutionOutcome>>) {
    let outcome = match receiver.as_ref() {
        Some(results) => match results.try_recv() {
            Ok(outcome) => Some(Ok(outcome)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(
                "Synchronization worker stopped without returning a result.".to_owned(),
            )),
        },
        None => None,
    };

    match outcome {
        Some(Ok(outcome)) => {
            *receiver = None;
            app.apply_sync_outcome(outcome);
        }
        Some(Err(message)) => {
            *receiver = None;
            app.finish_sync_failure(message);
        }
        None => {}
    }
}

/// A connection attempt running on a worker thread.
struct PendingConnection {
    request: ConnectionRequest,
    receiver: Receiver<std::result::Result<Arc<dyn FileBackend>, String>>,
}

/// Connects the profile selected in the connections overlay on a worker thread.
///
/// Keyring access and opening the remote connection never block the terminal
/// event loop. A missing keyring or unreachable server is reported as a status
/// notice and leaves the panel on its previous backend; the application never
/// crashes.
fn run_pending_connection(
    app: &mut App,
    backends: &mut remote::PanelBackends,
    connector: &Arc<dyn ProfileConnector>,
    pending: &mut Option<PendingConnection>,
) {
    let Some(request) = app.take_connection_request() else {
        return;
    };
    if pending.is_some() {
        app.finish_connection(
            &request,
            Err("another connection is already in progress".to_owned()),
        );
        return;
    }
    if let Some(existing) = backends.connected(&request.profile.name) {
        backends.connect(request.panel, &request.profile.name, existing);
        app.finish_connection(&request, Ok(()));
        return;
    }

    let profile = request.profile.clone();
    let connector = Arc::clone(connector);
    let (sender, receiver) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("rcommander-connect".to_owned())
        .spawn(move || {
            let result = connector.connect(&profile);
            let _ = sender.send(result);
        });
    match spawned {
        Ok(_) => {
            app.set_notice(format!(
                "Connecting to profile '{}'...",
                request.profile.name
            ));
            *pending = Some(PendingConnection { request, receiver });
        }
        Err(error) => app.finish_connection(
            &request,
            Err(format!("cannot start connection worker: {error}")),
        ),
    }
}

/// Applies a finished background connection without blocking the loop.
fn poll_connection(
    app: &mut App,
    backends: &mut remote::PanelBackends,
    pending: &mut Option<PendingConnection>,
) {
    let outcome = match pending.as_ref() {
        Some(active) => match active.receiver.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(
                "connection worker stopped without returning a result".to_owned(),
            )),
        },
        None => None,
    };
    let Some(result) = outcome else {
        return;
    };
    let Some(active) = pending.take() else {
        return;
    };
    match result {
        Ok(connected) => {
            backends.connect(
                active.request.panel,
                &active.request.profile.name,
                connected,
            );
            app.finish_connection(&active.request, Ok(()));
        }
        Err(message) => app.finish_connection(&active.request, Err(message)),
    }
}

/// Turns a copy-to-other-panel action into a background transfer request.
fn run_pending_copy_to_other<R: BackendRouter + ?Sized>(app: &mut App, router: &R) {
    let Some(request) = app.take_copy_to_other_request() else {
        return;
    };
    if app.is_read_only() {
        OperationLogEntry::new(
            OperationKind::Copy,
            OperationStatus::Refused,
            vec![request.source.clone(), request.target()],
            Some("read-only mode: copying is disabled"),
        )
        .emit();
        app.set_notice("Read-only mode: copying is disabled.");
        return;
    }
    let (Some(source_backend), Some(destination_backend)) = (
        router.backend_arc(request.source_panel),
        router.backend_arc(request.destination_panel),
    ) else {
        app.set_notice("Background transfer backend is unavailable.");
        return;
    };
    let destination_label = app
        .panel_connection(request.destination_panel)
        .map(|connection| connection.profile_name.clone())
        .unwrap_or_else(|| "local".to_owned());
    let label = format!(
        "copy {} -> {destination_label}",
        request.name.to_string_lossy()
    );
    app.request_transfer(TransferTask {
        label,
        source_backend,
        source: request.source,
        destination_backend,
        destination_parent: request.destination,
        name: request.name,
        options: TransferOptions::copy().with_replace(request.replace),
    });
}

/// Submits all requested transfers to the background queue without blocking.
fn run_pending_transfers(app: &mut App, queue: &TransferQueue) {
    while let Some(task) = app.take_transfer_task() {
        if app.is_read_only() {
            OperationLogEntry::new(
                OperationKind::Transfer,
                OperationStatus::Refused,
                vec![
                    task.source.clone(),
                    task.destination_parent.join(&task.name),
                ],
                Some("read-only mode: file transfers are disabled"),
            )
            .emit();
            app.set_notice("Read-only mode: file transfers are disabled.");
            continue;
        }
        if let Err(error) = queue.submit(task) {
            app.finish_transfer_failure(format!("Cannot start transfer worker: {error}"));
        }
    }
}

/// Forwards a UI cancellation request to the active queued operation.
fn poll_transfer_queue_cancel(app: &mut App, queue: &TransferQueue) {
    if !app.take_transfer_cancel_request() {
        return;
    }
    let Some(id) = app.active_transfer_id() else {
        return;
    };
    if !queue.cancel(id) {
        app.set_notice("Cannot cancel transfer: the transfer queue is unavailable.");
    }
}

/// Forwards UI pause/resume requests to the active queued operation.
fn poll_transfer_queue_controls(app: &mut App, queue: &TransferQueue) {
    if app.take_transfer_pause_request() {
        match app.active_transfer_id() {
            Some(id) if queue.pause(id) => {}
            Some(_) => app.set_notice("Cannot pause transfer: the transfer queue is unavailable."),
            None => app.set_notice("Cannot pause transfer: no active transfer was found."),
        }
    }
    if app.take_transfer_resume_request() {
        match app.active_transfer_id() {
            Some(id) if queue.resume(id) => {}
            Some(_) => app.set_notice("Cannot resume transfer: the transfer queue is unavailable."),
            None => app.set_notice("Cannot resume transfer: no paused transfer was found."),
        }
    }
}

/// Applies pending queue events without blocking the event loop.
fn poll_transfer_queue_updates(app: &mut App, queue: &TransferQueue) {
    let mut disconnected = false;
    loop {
        match queue.try_recv() {
            Ok(event) => app.apply_transfer_queue_event(event),
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Disconnected) => {
                disconnected = true;
                break;
            }
        }
    }
    if disconnected && app.transfer().is_some_and(TransferDisplay::is_running) {
        app.finish_transfer_failure("Transfer queue stopped without returning a result.");
    }
}

/// Forwards a UI cancellation request to the running transfer worker.
#[cfg(test)]
fn poll_transfer_cancel(app: &mut App, handle: &mut Option<TransferHandle>) {
    if !app.take_transfer_cancel_request() {
        return;
    }
    if let Some(active) = handle.as_ref() {
        active.cancel();
    }
}

/// Starts a requested background transfer when no worker is active.
#[cfg(test)]
fn run_pending_transfer(app: &mut App, handle: &mut Option<TransferHandle>) {
    if handle.is_some() {
        return;
    }
    let Some(task) = app.take_transfer_task() else {
        return;
    };
    if app.is_read_only() {
        OperationLogEntry::new(
            OperationKind::Transfer,
            OperationStatus::Refused,
            vec![
                task.source.clone(),
                task.destination_parent.join(&task.name),
            ],
            Some("read-only mode: file transfers are disabled"),
        )
        .emit();
        app.set_notice("Read-only mode: file transfers are disabled.");
        return;
    }
    app.begin_transfer(task.label.clone());
    match crate::transfer_worker::spawn_transfer(task) {
        Ok(spawned) => *handle = Some(spawned),
        Err(error) => {
            app.finish_transfer_failure(format!("Cannot start transfer worker: {error}"));
        }
    }
}

/// Applies pending transfer updates without blocking the event loop.
#[cfg(test)]
fn poll_transfer_updates(app: &mut App, handle: &mut Option<TransferHandle>) {
    let mut finished = false;
    if let Some(active) = handle.as_ref() {
        loop {
            match active.try_recv() {
                Ok(update) => {
                    let is_finished = matches!(update, TransferUpdate::Finished(_));
                    app.apply_transfer_update(update);
                    if is_finished {
                        finished = true;
                        break;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    finished = true;
                    app.finish_transfer_failure(
                        "Transfer worker stopped without returning a result.",
                    );
                    break;
                }
            }
        }
    }
    if finished {
        *handle = None;
    }
}

/// Starts and drains directory-size workers without blocking the event loop.
///
/// Only directories that do not have a measured size yet are queued, at most
/// one background batch at a time. Updates fill matching entries in both
/// panels; failures keep the exact path in the notice.
fn poll_directory_sizes(
    app: &mut App,
    receiver: &mut Option<Receiver<DirectorySizeUpdate>>,
    requested: &mut BTreeSet<PathBuf>,
) {
    let mut disconnected = false;
    if let Some(channel) = receiver.as_ref() {
        loop {
            match channel.try_recv() {
                Ok(update) => apply_directory_size_update(app, update),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
    }
    if disconnected {
        *receiver = None;
    }

    if receiver.is_some() {
        return;
    }
    let paths = collect_directory_size_requests(app, requested);
    if paths.is_empty() {
        return;
    }
    match rcommander_search::spawn_directory_sizes(paths) {
        Ok(channel) => *receiver = Some(channel),
        Err(error) => {
            app.set_notice(format!("Cannot start directory size worker: {error}"));
        }
    }
}

/// Directories listed in either panel that still lack a measured size.
fn collect_directory_size_requests(app: &App, requested: &mut BTreeSet<PathBuf>) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for id in PanelId::ALL {
        if app.panel_connection(id).is_some() {
            continue;
        }
        for entry in app.panel(id).entries() {
            if entry.is_directory()
                && entry.name != "."
                && entry.name != ".."
                && !app.has_directory_size(&entry.path)
                && requested.insert(entry.path.clone())
            {
                paths.push(entry.path.clone());
            }
        }
    }
    paths
}

/// Applies one background directory-size result to the panels.
fn apply_directory_size_update(app: &mut App, update: DirectorySizeUpdate) {
    match &update.result {
        Ok(usage) => {
            let total_bytes = usage.total_bytes;
            app.apply_directory_size(&update.path, total_bytes);
        }
        Err(_) => {
            let message = rcommander_search::describe_update(&update);
            app.set_notice(message);
        }
    }
}

/// Performs a validated creation request and reports the result back.
///
/// The dialog stays open until the backend answers, so an existing target or
/// a permission error is shown inside the dialog and nothing is created.
fn run_pending_create<R: BackendRouter + ?Sized>(app: &mut App, router: &R) {
    let Some(request) = app.take_create_request() else {
        return;
    };
    if app.is_read_only() {
        let operation = match request.kind {
            CreateKind::Directory => "directory creation",
            CreateKind::File => "file creation",
        };
        app.finish_create(&request, Err(CoreError::read_only(operation)));
        return;
    }

    let backend = router.backend_for(request.panel);
    let result = match request.kind {
        CreateKind::Directory => backend.create_dir(&request.directory, &request.name),
        CreateKind::File => backend.create_file(&request.directory, &request.name),
    };
    app.finish_create(&request, result);
}

/// Performs a validated rename request and reports the result back.
fn run_pending_rename<R: BackendRouter + ?Sized>(app: &mut App, router: &R) {
    let Some(request) = app.take_rename_request() else {
        return;
    };
    if app.is_read_only() {
        app.finish_rename(&request, Err(CoreError::read_only("renaming")));
        return;
    }

    let backend = router.backend_for(request.panel);
    let result = backend.rename(&request.source, &request.new_name, request.replace);
    app.finish_rename(&request, result);
}

/// Executes a validated batch rename plan through the backend.
fn run_pending_batch_rename<R: BackendRouter + ?Sized>(app: &mut App, router: &R) {
    let Some(request) = app.take_batch_rename_request() else {
        return;
    };
    if app.is_read_only() {
        OperationLogEntry::new(
            OperationKind::BatchRename,
            OperationStatus::Refused,
            vec![request.directory.clone()],
            Some("read-only mode: batch renaming is disabled"),
        )
        .emit();
        app.set_notice("Read-only mode: batch renaming is disabled.");
        return;
    }

    let backend = router.backend_for(request.panel);
    let outcome = rcommander_rename::execute_plan(
        &request.directory,
        &request.plan,
        |source, name, replace| backend.rename(source, name, replace).map(|_| ()),
    );
    app.finish_batch_rename(&request, outcome);
}

/// Plans and executes the undo of the last recorded batch rename.
///
/// The current directory listing is read first so an unrelated entry that
/// took an original name blocks the undo with its exact path instead of being
/// overwritten.
fn run_pending_undo<R: BackendRouter + ?Sized>(app: &mut App, router: &R) {
    let Some(request) = app.take_undo_request() else {
        return;
    };
    if app.is_read_only() {
        app.finish_undo(&request, Err("read-only mode: undo is disabled".to_owned()));
        return;
    }

    let backend = router.backend_for(request.panel);
    let entries = match backend.list(&request.directory) {
        Ok(entries) => entries,
        Err(error) => {
            app.finish_undo(
                &request,
                Err(format!(
                    "cannot read {}: {error}",
                    request.directory.display()
                )),
            );
            return;
        }
    };
    let existing: Vec<std::ffi::OsString> = entries.into_iter().map(|entry| entry.name).collect();
    let changes: Vec<rcommander_rename::RenameChange> = request
        .changes
        .iter()
        .map(|change| rcommander_rename::RenameChange {
            original: change.original.clone(),
            target: change.target.clone(),
        })
        .collect();
    let plan = match rcommander_rename::build_undo_plan(&existing, &changes) {
        Ok(plan) => plan,
        Err(error) => {
            let message = match &error {
                rcommander_rename::PlanError::Collision { target, .. } => {
                    format!("{error} ({})", request.directory.join(target).display())
                }
                _ => error.to_string(),
            };
            app.finish_undo(&request, Err(message));
            return;
        }
    };
    let outcome =
        rcommander_rename::execute_plan(&request.directory, &plan, |source, name, replace| {
            backend.rename(source, name, replace).map(|_| ())
        });
    app.finish_undo(&request, Ok(outcome));
}

/// Performs a validated copy request and reports the result back.
fn run_pending_copy<R: BackendRouter + ?Sized>(app: &mut App, router: &R) {
    let Some(request) = app.take_copy_request() else {
        return;
    };
    if app.is_read_only() {
        app.finish_copy(&request, Err(CoreError::read_only("copying")));
        return;
    }

    let backend = router.backend_for(request.panel);
    let result = match request.source.parent() {
        Some(parent) => backend.copy(&request.source, parent, &request.new_name, request.replace),
        None => Err(CoreError::Refused {
            reason: "the source has no parent directory".to_owned(),
        }),
    };
    app.finish_copy(&request, result);
}

/// Performs a validated move request and reports the result back.
///
/// A move between different backends becomes a background transfer: the copy
/// is verified in the destination before the source is removed, and the UI
/// stays responsive.
fn run_pending_move<R: BackendRouter + ?Sized>(app: &mut App, router: &R) {
    let Some(request) = app.take_move_request() else {
        return;
    };
    if app.is_read_only() {
        app.finish_move(&request, Err(CoreError::read_only("moving")));
        return;
    }

    if !router.same_backend(request.source_panel, request.destination_panel) {
        let (Some(source_backend), Some(destination_backend)) = (
            router.backend_arc(request.source_panel),
            router.backend_arc(request.destination_panel),
        ) else {
            app.set_notice("Background transfer backend is unavailable.");
            return;
        };
        let destination_label = app
            .panel_connection(request.destination_panel)
            .map(|connection| connection.profile_name.clone())
            .unwrap_or_else(|| "local".to_owned());
        let label = format!(
            "move {} -> {destination_label}",
            request.name.to_string_lossy()
        );
        app.request_transfer(TransferTask {
            label,
            source_backend,
            source: request.source,
            destination_backend,
            destination_parent: request.destination,
            name: request.name,
            options: TransferOptions::move_entry().with_replace(request.replace),
        });
        return;
    }

    let backend = router.backend_for(request.source_panel);
    let result = backend.move_entry(
        &request.source,
        &request.destination,
        &request.name,
        request.replace,
    );
    app.finish_move(&request, result);
}

/// Performs a validated permanent-deletion request and reports the result.
///
/// Targets are removed in order and the first failure stops the batch, so no
/// later entry disappears without the user's knowledge. Every backend error
/// carries the exact path that failed.
fn run_pending_delete<R: BackendRouter + ?Sized>(app: &mut App, router: &R) {
    let Some(request) = app.take_delete_request() else {
        return;
    };
    if app.is_read_only() {
        app.finish_delete(&request, Err(CoreError::read_only("deleting")));
        return;
    }

    let backend = router.backend_for(request.panel);
    let result = rcommander_core::operation::remove_in_order(&request.targets, |target| {
        backend.remove_entry(&target.path, target.recursive)
    });
    app.finish_delete(&request, result);
}

/// Performs a validated link-creation request and reports the result back.
///
/// Symbolic links are checked by the backend before creation; a missing
/// target is reported as a dangling-symlink error and only retried after the
/// user explicitly confirms the broken link.
fn run_pending_link<R: BackendRouter + ?Sized>(app: &mut App, router: &R) {
    let Some(request) = app.take_link_request() else {
        return;
    };
    if app.is_read_only() {
        let operation = match request.kind {
            LinkKind::Symbolic => "symbolic link creation",
            LinkKind::Hard => "hard link creation",
        };
        app.finish_link(&request, Err(CoreError::read_only(operation)));
        return;
    }

    let backend = router.backend_for(request.panel);
    let capabilities = backend.capabilities();
    let result = match request.kind {
        LinkKind::Symbolic if !capabilities.symlink => Err(CoreError::Unsupported {
            operation: "creating symbolic links on this backend".to_owned(),
        }),
        LinkKind::Symbolic => backend.create_symlink(
            &request.target,
            &request.directory,
            &request.name,
            request.allow_dangling,
        ),
        LinkKind::Hard if !capabilities.hardlink => Err(CoreError::Unsupported {
            operation: "creating hard links on this backend".to_owned(),
        }),
        LinkKind::Hard => {
            backend.create_hardlink(&request.target, &request.directory, &request.name)
        }
    };
    app.finish_link(&request, result);
}

/// Performs a validated permission or ownership request and reports back.
///
/// The backend capabilities are checked before any write so a remote backend
/// that does not support POSIX modes or owners returns a clear refusal.
fn run_pending_permission<R: BackendRouter + ?Sized>(app: &mut App, router: &R) {
    let Some(request) = app.take_permission_request() else {
        return;
    };
    if app.is_read_only() {
        let operation = match request.change {
            PermissionChange::Mode(_) => "changing permissions",
            PermissionChange::Owner { .. } => "changing ownership",
        };
        app.finish_permission(&request, Err(CoreError::read_only(operation)));
        return;
    }

    let backend = router.backend_for(request.panel);
    let capabilities = backend.capabilities();
    let result = match request.change {
        PermissionChange::Mode(_) if !capabilities.chmod => Err(CoreError::Unsupported {
            operation: "changing permissions on this backend".to_owned(),
        }),
        PermissionChange::Mode(mode) => backend.chmod(&request.target, mode),
        PermissionChange::Owner { .. } if !capabilities.chown => Err(CoreError::Unsupported {
            operation: "changing ownership on this backend".to_owned(),
        }),
        PermissionChange::Owner { uid, gid } => backend.chown(&request.target, uid, gid),
    };
    if let Err(error) = &result
        && matches!(error, CoreError::Io { source, .. }
            if source.kind() == std::io::ErrorKind::PermissionDenied)
        && !app.running_as_root()
        && app.offer_privileged_permission(request.clone(), &error.to_string())
    {
        return;
    }
    app.finish_permission(&request, result);
}

/// Dispatches a confirmed, single chmod/chown request through sudo.
fn dispatch_privileged_permission_request(
    request: &PermissionRequest,
    launcher: &mut dyn FileLauncher,
) -> Result<(), String> {
    launcher.run_privileged_permission(request)
}

/// Executes one sudo permission request after its exact-target confirmation.
fn run_pending_privileged_permission(
    app: &mut App,
    terminal: &mut DefaultTerminal,
    launcher: &mut dyn FileLauncher,
) -> Result<(), TuiError> {
    let Some(request) = app.take_privileged_permission_request() else {
        return Ok(());
    };

    if app.is_read_only() {
        app.finish_permission(
            &request,
            Err(CoreError::read_only("privileged permission change")),
        );
        return Ok(());
    }
    if app.running_as_root() {
        app.finish_permission(
            &request,
            Err(CoreError::Refused {
                reason: "sudo fallback is disabled because the application already runs as root"
                    .to_owned(),
            }),
        );
        return Ok(());
    }
    if app.panel_connection(request.panel).is_some() {
        app.finish_permission(
            &request,
            Err(CoreError::Unsupported {
                operation: "sudo escalation on remote backends".to_owned(),
            }),
        );
        return Ok(());
    }

    let outcome = run_with_released_terminal(terminal, || {
        dispatch_privileged_permission_request(&request, launcher)
    })?;
    let result = outcome.map_err(|reason| CoreError::Refused {
        reason: format!("sudo permission operation failed: {reason}"),
    });
    app.finish_permission(&request, result);
    Ok(())
}

/// Refuses a forged or stale editor/run request in read-only mode.
///
/// Loading a file through the system association (`OpenKind::System`) remains
/// allowed because it is a read-only handoff through GIO; the read-only
/// warning in the status line states that external programs cannot be
/// restricted by the application.
fn refuse_read_only_open(app: &mut App, request: &OpenRequest) -> bool {
    if !app.is_read_only() || matches!(request.kind, OpenKind::System) {
        return false;
    }
    let (kind, operation) = match request.kind {
        OpenKind::Editor => (OperationKind::Edit, "external editor"),
        OpenKind::Run => (OperationKind::Run, "running executables"),
        OpenKind::Custom => (OperationKind::CustomAction, "running custom actions"),
        OpenKind::System => (OperationKind::OpenSystem, "open"),
    };
    OperationLogEntry::new(
        kind,
        OperationStatus::Refused,
        vec![request.path.clone()],
        Some("read-only mode"),
    )
    .emit();
    app.set_notice(format!("Read-only mode: {operation} is disabled."));
    true
}

/// Maps an open request outcome to its typed operation log fields.
fn open_outcome_record<'a>(
    request: &OpenRequest,
    outcome: &'a Result<(), String>,
) -> (OperationKind, OperationStatus, Option<&'a str>) {
    let kind = match request.kind {
        OpenKind::System => OperationKind::OpenSystem,
        OpenKind::Editor => OperationKind::Edit,
        OpenKind::Run => OperationKind::Run,
        OpenKind::Custom => OperationKind::CustomAction,
    };
    match outcome {
        Ok(()) => (kind, OperationStatus::Succeeded, None),
        Err(error) => (kind, OperationStatus::Failed, Some(error.as_str())),
    }
}

/// Logs a completed open request and updates the status notice.
fn finish_open_request(app: &mut App, request: &OpenRequest, outcome: Result<(), String>) {
    let (kind, status, detail) = open_outcome_record(request, &outcome);
    OperationLogEntry::new(kind, status, vec![request.path.clone()], detail).emit();
    match outcome {
        Ok(()) => app.clear_notice(),
        Err(error) => app.set_notice(error),
    }
}

/// Hands a path to the system MIME association without suspending the TUI.
fn run_system_open(app: &mut App, request: &OpenRequest, launcher: &mut dyn FileLauncher) {
    let outcome = launcher.open_system(&request.path);
    finish_open_request(app, request, outcome);
}

/// Executes a custom action request as program plus arguments (feature 159).
fn run_custom_action_request(
    app: &mut App,
    request: &OpenRequest,
    launcher: &mut dyn FileLauncher,
) {
    let Some(action_id) = request.custom_action.as_deref() else {
        finish_open_request(
            app,
            request,
            Err("custom action request is missing its action id".to_owned()),
        );
        return;
    };
    let outcome = launcher.run_custom_action(action_id, &request.path);
    finish_open_request(app, request, outcome);
}

/// Executes an external open, edit or run request from the application.
///
/// `gio open` runs without touching the terminal mode; interactive editors
/// and executed programs temporarily release the terminal and get it back
/// after they exit. Errors become a visible status notice instead of a crash.
fn run_pending_open(
    app: &mut App,
    terminal: &mut DefaultTerminal,
    launcher: &mut dyn FileLauncher,
) -> Result<(), TuiError> {
    let Some(request) = app.take_open_request() else {
        return Ok(());
    };
    if refuse_read_only_open(app, &request) {
        return Ok(());
    }

    match request.kind {
        OpenKind::System => {
            run_system_open(app, &request, launcher);
            return Ok(());
        }
        OpenKind::Editor => {
            let outcome =
                run_with_released_terminal(terminal, || launcher.open_editor(&request.path))?;
            finish_open_request(app, &request, outcome);
        }
        OpenKind::Run => {
            let outcome =
                run_with_released_terminal(terminal, || launcher.run_executable(&request.path))?;
            finish_open_request(app, &request, outcome);
        }
        OpenKind::Custom => {
            run_with_released_terminal(terminal, || {
                run_custom_action_request(app, &request, launcher);
            })?;
        }
    }

    Ok(())
}

/// Operation kind logged for a command-line request.
fn command_request_operation(request: &CommandRequest) -> OperationKind {
    match request.kind {
        CommandRequestKind::Program { .. } => OperationKind::CommandLine,
        CommandRequestKind::Shell { .. } => OperationKind::Shell,
    }
}

/// Refuses a forged or stale command request while read-only mode is active.
fn refuse_read_only_command(app: &mut App, request: &CommandRequest) -> bool {
    if !app.is_read_only() {
        return false;
    }
    OperationLogEntry::new(
        command_request_operation(request),
        OperationStatus::Refused,
        Vec::new(),
        Some("read-only mode"),
    )
    .emit();
    app.set_notice(format!(
        "Read-only mode: commands are disabled. {READ_ONLY_WARNING}"
    ));
    true
}

/// Logs a finished command-line request and shows any error in the status line.
fn finish_command_request(app: &mut App, request: &CommandRequest, outcome: Result<(), String>) {
    let operation = command_request_operation(request);
    match outcome {
        Ok(()) => {
            OperationLogEntry::new(operation, OperationStatus::Succeeded, Vec::new(), None).emit();
            app.clear_notice();
        }
        Err(error) => {
            OperationLogEntry::new(
                operation,
                OperationStatus::Failed,
                Vec::new(),
                Some(error.as_str()),
            )
            .emit();
            app.set_notice(error);
        }
    }
}

/// Runs a validated command request through the launcher.
fn dispatch_command_request(
    request: &CommandRequest,
    launcher: &mut dyn FileLauncher,
) -> Result<(), String> {
    match &request.kind {
        CommandRequestKind::Program { program, arguments } => {
            launcher.run_command(program, arguments, request.working_directory.as_deref())
        }
        CommandRequestKind::Shell { script } => {
            launcher.run_shell_command(script, request.working_directory.as_deref())
        }
    }
}

/// Executes a command request received from application state and reports it.
///
/// Read-only refusal, dispatch and typed operation logging live in this helper
/// so they can be tested without a real terminal.
#[cfg(test)]
fn execute_command_request(
    app: &mut App,
    request: &CommandRequest,
    launcher: &mut dyn FileLauncher,
) {
    if refuse_read_only_command(app, request) {
        return;
    }
    let outcome = dispatch_command_request(request, launcher);
    finish_command_request(app, request, outcome);
}

/// Executes a pending integrated command-line request.
///
/// The terminal is released around the program so interactive commands work,
/// and restored afterwards. The command itself is run as program plus
/// arguments, or as an explicit `sh -c` script for the leading `!` form.
fn run_pending_command(
    app: &mut App,
    terminal: &mut DefaultTerminal,
    launcher: &mut dyn FileLauncher,
) -> Result<(), TuiError> {
    let Some(request) = app.take_command_request() else {
        return Ok(());
    };
    if refuse_read_only_command(app, &request) {
        return Ok(());
    }

    let outcome =
        run_with_released_terminal(terminal, || dispatch_command_request(&request, launcher))?;
    finish_command_request(app, &request, outcome);
    Ok(())
}

/// Releases the full-screen TUI, runs `action`, and restores the TUI terminal
/// even when the action reports an error.
///
/// The action itself returns a value rather than `Result`, so a missing
/// program or non-zero exit never skips terminal re-initialization. If
/// re-initialization fails, the terminal is restored once more before the
/// error is returned.
fn run_with_released_terminal<T>(
    terminal: &mut DefaultTerminal,
    action: impl FnOnce() -> T,
) -> Result<T, TuiError> {
    ratatui::restore();
    let outcome = action();
    match ratatui::try_init() {
        Ok(restored) => {
            *terminal = restored;
            Ok(outcome)
        }
        Err(error) => {
            ratatui::restore();
            Err(TuiError::Initialize(error))
        }
    }
}

/// Refuses a forged or stale shell request while read-only mode is active.
fn refuse_read_only_shell(app: &mut App, request: &ShellRequest) -> bool {
    if !app.is_read_only() {
        return false;
    }
    OperationLogEntry::new(
        OperationKind::Shell,
        OperationStatus::Refused,
        vec![request.working_directory.clone()],
        Some("read-only mode"),
    )
    .emit();
    app.set_notice(format!(
        "Read-only mode: {} is disabled. {READ_ONLY_WARNING}",
        shell_operation_label(request.kind)
    ));
    true
}

const fn shell_operation_label(kind: ShellKind) -> &'static str {
    match kind {
        ShellKind::Default => "opening a shell",
        ShellKind::Bash => "opening Bash",
        ShellKind::Zsh => "opening Zsh",
        ShellKind::Terminal => "opening a terminal",
    }
}

/// Logs a finished shell or terminal request and updates the status notice.
fn finish_shell_request(app: &mut App, request: &ShellRequest, outcome: Result<(), String>) {
    let paths = vec![request.working_directory.clone()];
    match outcome {
        Ok(()) => {
            OperationLogEntry::new(
                OperationKind::Shell,
                OperationStatus::Succeeded,
                paths,
                Some(request.kind.label()),
            )
            .emit();
            app.clear_notice();
        }
        Err(error) => {
            OperationLogEntry::new(
                OperationKind::Shell,
                OperationStatus::Failed,
                paths,
                Some(error.as_str()),
            )
            .emit();
            app.set_notice(error);
        }
    }
}

/// Runs a shell request received from application state and reports it.
#[cfg(test)]
fn execute_shell_request(app: &mut App, request: &ShellRequest, launcher: &mut dyn FileLauncher) {
    if refuse_read_only_shell(app, request) {
        return;
    }
    let outcome = launcher.launch_shell(request.kind, &request.working_directory);
    finish_shell_request(app, request, outcome);
}

/// Executes a pending shell or terminal request.
///
/// The terminal is released before the configured program starts so an
/// interactive shell or terminal emulator owns the keyboard and display. It
/// is restored after return even when the program is missing or exits with a
/// non-zero status; that error is shown as a notice in the restored TUI.
fn run_pending_shell(
    app: &mut App,
    terminal: &mut DefaultTerminal,
    launcher: &mut dyn FileLauncher,
) -> Result<(), TuiError> {
    let Some(request) = app.take_shell_request() else {
        return Ok(());
    };
    if refuse_read_only_shell(app, &request) {
        return Ok(());
    }

    let outcome = run_with_released_terminal(terminal, || {
        launcher.launch_shell(request.kind, &request.working_directory)
    })?;
    finish_shell_request(app, &request, outcome);
    Ok(())
}

/// Loads directories requested by the application state.
///
/// Directory reads are local and short in stage 2. Long transfers belong to
/// the operation queue in stage 7; until then the event loop must not hold a
/// pending request across an event.
fn load_pending_listings<R: BackendRouter + ?Sized>(app: &mut App, router: &R) {
    for (id, directory) in app.take_listing_requests() {
        match router.backend_for(id).list(&directory) {
            Ok(entries) => {
                let entries = entries
                    .iter()
                    .map(panel::PanelEntry::from_file_entry)
                    .collect();
                app.apply_listing(id, &directory, entries);
            }
            Err(error) => app.set_listing_error(id, &directory, &error),
        }
    }
}

fn viewport(terminal: &DefaultTerminal) -> Result<Rect, TuiError> {
    let size = terminal.size()?;
    Ok(Rect::new(0, 0, size.width, size.height))
}

/// `Ctrl+C` always quits, even if the user remapped every other key.
///
/// Raw mode turns the usual SIGINT into a key event, so it must be handled
/// here explicitly.
fn is_force_quit(key: &KeyEvent) -> bool {
    key.kind == KeyEventKind::Press
        && key.code == KeyCode::Char('c')
        && key.modifiers.contains(KeyModifiers::CONTROL)
}

fn enable_mouse() -> std::io::Result<()> {
    execute!(std::io::stdout(), EnableMouseCapture)
}

/// Best-effort mouse release; failure while cleaning up must not mask the
/// original error, so it is deliberately ignored here.
fn disable_mouse() {
    let _ = execute!(std::io::stdout(), DisableMouseCapture);
}

/// Wraps the panic hook installed by `ratatui::try_init`, so a panic releases
/// mouse capture before the terminal itself is restored.
fn install_panic_hook(mouse_enabled: bool) {
    let previous = std::panic::take_hook();

    std::panic::set_hook(Box::new(move |info| {
        if mouse_enabled {
            disable_mouse();
        }
        previous(info);
    }));
}

#[cfg(test)]
static LOG_CAPTURE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Serializes tests that install a scoped `tracing` subscriber and ensures the
/// operation-log callsite is registered before a subscriber becomes active.
///
/// `tracing` keeps a process-wide callsite interest cache and starts with its
/// global max level set to `OFF`. While one thread's scoped subscriber is the
/// only live dispatcher, `tracing`'s `JustOne` fast path asks the *current*
/// thread for its default dispatcher whenever another parallel test registers
/// a new callsite. That other thread has no scoped subscriber, so the callsite
/// can be cached as "never" and drop our event. Temporarily registering a
/// no-op dispatcher enables the `info!` call so the first emit registers the
/// callsite, still under the lock and before the capture subscriber is
/// installed. The real `Dispatch::new` then rebuilds the already-registered
/// callsite's interest for the capture subscriber.
#[cfg(test)]
pub(crate) fn lock_log_capture() -> std::sync::MutexGuard<'static, ()> {
    let guard = LOG_CAPTURE_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    {
        let _registration = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::new());
        OperationLogEntry::new(
            OperationKind::Copy,
            OperationStatus::Succeeded,
            Vec::new(),
            None,
        )
        .emit();
    }
    guard
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStringExt;

    #[test]
    fn control_c_is_a_force_quit() {
        let key = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);

        assert!(is_force_quit(&key));
    }

    #[test]
    fn plain_c_and_other_control_keys_are_not_force_quits() {
        assert!(!is_force_quit(&KeyEvent::new(
            KeyCode::Char('c'),
            KeyModifiers::NONE
        )));
        assert!(!is_force_quit(&KeyEvent::new(
            KeyCode::Char('p'),
            KeyModifiers::CONTROL
        )));
    }
    #[test]
    fn pending_listings_are_loaded_from_the_backend() {
        let temp = tempfile::tempdir().expect("temp dir");
        std::fs::write(temp.path().join("file.txt"), b"x").expect("file");
        std::fs::create_dir(temp.path().join("sub")).expect("subdir");

        let mut app = App::new();
        app.panel_mut(panel::PanelId::Left)
            .visit_directory(temp.path());
        load_pending_listings(&mut app, &rcommander_fs_local::LocalBackend::new());

        let left = app.panel(panel::PanelId::Left);
        assert_eq!(left.visible_len(true), 2);
        assert!(left.entries().iter().any(|entry| entry.name == "file.txt"));
        assert!(
            left.entries()
                .iter()
                .any(|entry| entry.name == "sub" && entry.is_directory())
        );
    }

    #[test]
    fn listing_errors_reach_the_status_line() {
        let temp = tempfile::tempdir().expect("temp dir");
        let missing = temp.path().join("missing");
        let mut app = App::new();
        app.panel_mut(panel::PanelId::Left)
            .visit_directory(&missing);

        load_pending_listings(&mut app, &rcommander_fs_local::LocalBackend::new());

        assert!(
            app.notice()
                .is_some_and(|text| text.contains("Cannot read") && text.contains("missing")),
            "notice: {:?}",
            app.notice()
        );
        assert!(app.panel(panel::PanelId::Left).is_empty(true));
    }

    fn app_listing(directory: &std::path::Path) -> App {
        let mut app = App::new();
        app.panel_mut(panel::PanelId::Left)
            .visit_directory(directory);
        load_pending_listings(&mut app, &rcommander_fs_local::LocalBackend::new());
        app
    }

    fn select_entry(app: &mut App, name: &str) {
        let index = app
            .panel(panel::PanelId::Left)
            .visible_entries(true)
            .iter()
            .position(|entry| entry.name == name)
            .unwrap_or_else(|| panic!("entry {name} not listed"));
        app.panel_mut(panel::PanelId::Left).set_cursor(index, true);
    }

    #[test]
    fn pending_copy_runs_through_the_backend_and_confirms_collisions() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("orig.txt");
        let target = temp.path().join("copy.txt");
        std::fs::write(&source, b"new content").expect("source");
        std::fs::write(&target, b"old content").expect("target");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_listing(temp.path());
        select_entry(&mut app, "orig.txt");

        app.handle_action(rcommander_config::Action::Copy);
        for character in "copy.txt".chars() {
            app.handle_copy_input(FilterInput::Char(character));
        }
        app.handle_copy_input(FilterInput::Confirm);
        run_pending_copy(&mut app, &backend);

        assert!(app.copy_confirm_open(), "collision must ask first");
        assert_eq!(std::fs::read(&target).expect("target"), b"old content");
        assert_eq!(std::fs::read(&source).expect("source"), b"new content");

        app.handle_confirm_input(FilterInput::Confirm);
        run_pending_copy(&mut app, &backend);

        assert!(!app.copy_confirm_open());
        assert!(!app.copy_dialog_open());
        assert_eq!(std::fs::read(&target).expect("target"), b"new content");
        assert_eq!(std::fs::read(&source).expect("source"), b"new content");
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Copied to")),
            "notice: {:?}",
            app.notice()
        );
        load_pending_listings(&mut app, &backend);
        assert_eq!(
            app.panel(panel::PanelId::Left)
                .current_entry(true)
                .map(|entry| entry.name.as_str()),
            Some("copy.txt")
        );
    }

    #[test]
    fn pending_copy_rejection_leaves_the_existing_target_untouched() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("orig.txt");
        let target = temp.path().join("copy.txt");
        std::fs::write(&source, b"new").expect("source");
        std::fs::write(&target, b"keep").expect("target");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_listing(temp.path());
        select_entry(&mut app, "orig.txt");

        app.handle_action(rcommander_config::Action::Copy);
        for character in "copy.txt".chars() {
            app.handle_copy_input(FilterInput::Char(character));
        }
        app.handle_copy_input(FilterInput::Confirm);
        run_pending_copy(&mut app, &backend);
        app.handle_confirm_input(FilterInput::Cancel);

        assert!(!app.copy_confirm_open());
        assert!(app.copy_dialog_open());
        assert!(app.take_copy_request().is_none());
        assert_eq!(std::fs::read(&target).expect("target"), b"keep");
    }

    #[test]
    fn pending_rename_runs_through_the_backend_and_focuses_the_result() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("old.txt");
        let renamed = temp.path().join("new.txt");
        std::fs::write(&source, b"content").expect("source");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_listing(temp.path());
        select_entry(&mut app, "old.txt");

        app.handle_action(rcommander_config::Action::Rename);
        for character in "new.txt".chars() {
            app.handle_rename_input(FilterInput::Char(character));
        }
        app.handle_rename_input(FilterInput::Confirm);
        run_pending_rename(&mut app, &backend);

        assert!(!app.rename_dialog_open());
        assert!(!source.exists());
        assert_eq!(std::fs::read(&renamed).expect("renamed"), b"content");
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Renamed to")),
            "notice: {:?}",
            app.notice()
        );
        load_pending_listings(&mut app, &backend);
        assert_eq!(
            app.panel(panel::PanelId::Left)
                .current_entry(true)
                .map(|entry| entry.name.as_str()),
            Some("new.txt")
        );
    }

    fn app_with_two_panels(
        left: &std::path::Path,
        right: &std::path::Path,
        backend: &rcommander_fs_local::LocalBackend,
    ) -> App {
        let mut app = App::new();
        app.panel_mut(panel::PanelId::Left).visit_directory(left);
        app.panel_mut(panel::PanelId::Right).visit_directory(right);
        load_pending_listings(&mut app, backend);
        app
    }

    fn select_right_entry(app: &mut App, name: &str) {
        let index = app
            .panel(panel::PanelId::Right)
            .visible_entries(true)
            .iter()
            .position(|entry| entry.name == name)
            .unwrap_or_else(|| panic!("entry {name} not listed"));
        app.panel_mut(panel::PanelId::Right).set_cursor(index, true);
    }

    #[test]
    fn pending_move_moves_between_panels_and_refreshes_both() {
        let temp = tempfile::tempdir().expect("temp dir");
        let from = temp.path().join("from");
        let to = temp.path().join("to");
        std::fs::create_dir(&from).expect("from");
        std::fs::create_dir(&to).expect("to");
        let source = from.join("item.txt");
        let target = to.join("item.txt");
        std::fs::write(&source, b"payload").expect("source");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_with_two_panels(&from, &to, &backend);
        select_entry(&mut app, "item.txt");

        app.handle_action(rcommander_config::Action::Move);
        run_pending_move(&mut app, &backend);

        assert!(!source.exists(), "source must be gone");
        assert_eq!(std::fs::read(&target).expect("target"), b"payload");
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Moved to")),
            "notice: {:?}",
            app.notice()
        );
        load_pending_listings(&mut app, &backend);
        assert!(
            app.panel(panel::PanelId::Left)
                .entries()
                .iter()
                .all(|entry| entry.name != "item.txt"),
            "source panel must be refreshed"
        );
        assert_eq!(
            app.panel(panel::PanelId::Right)
                .current_entry(true)
                .map(|entry| entry.name.as_str()),
            Some("item.txt")
        );
    }

    #[test]
    fn pending_move_collision_confirms_and_replaces_the_target() {
        let temp = tempfile::tempdir().expect("temp dir");
        let from = temp.path().join("from");
        let to = temp.path().join("to");
        std::fs::create_dir(&from).expect("from");
        std::fs::create_dir(&to).expect("to");
        let source = from.join("item.txt");
        let target = to.join("item.txt");
        std::fs::write(&source, b"new").expect("source");
        std::fs::write(&target, b"old").expect("target");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_with_two_panels(&from, &to, &backend);
        select_entry(&mut app, "item.txt");

        app.handle_action(rcommander_config::Action::Move);
        run_pending_move(&mut app, &backend);

        assert!(app.move_confirm_open(), "collision must ask first");
        assert_eq!(std::fs::read(&source).expect("source"), b"new");
        assert_eq!(std::fs::read(&target).expect("target"), b"old");

        app.handle_confirm_input(FilterInput::Confirm);
        run_pending_move(&mut app, &backend);

        assert!(!app.move_confirm_open());
        assert!(!source.exists());
        assert_eq!(std::fs::read(&target).expect("target"), b"new");
        load_pending_listings(&mut app, &backend);
        assert_eq!(
            app.panel(panel::PanelId::Right)
                .current_entry(true)
                .map(|entry| entry.name.as_str()),
            Some("item.txt")
        );
    }

    #[test]
    fn pending_move_rejection_leaves_both_entries_untouched() {
        let temp = tempfile::tempdir().expect("temp dir");
        let from = temp.path().join("from");
        let to = temp.path().join("to");
        std::fs::create_dir(&from).expect("from");
        std::fs::create_dir(&to).expect("to");
        let source = from.join("item.txt");
        let target = to.join("item.txt");
        std::fs::write(&source, b"new").expect("source");
        std::fs::write(&target, b"old").expect("target");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_with_two_panels(&from, &to, &backend);
        select_entry(&mut app, "item.txt");

        app.handle_action(rcommander_config::Action::Move);
        run_pending_move(&mut app, &backend);
        app.handle_confirm_input(FilterInput::Cancel);

        assert!(!app.move_confirm_open());
        assert!(app.take_move_request().is_none());
        assert_eq!(std::fs::read(&source).expect("source"), b"new");
        assert_eq!(std::fs::read(&target).expect("target"), b"old");
        assert!(app.take_listing_requests().is_empty());
    }

    #[test]
    fn pending_move_moves_from_the_right_panel_to_the_left() {
        let temp = tempfile::tempdir().expect("temp dir");
        let from = temp.path().join("from");
        let to = temp.path().join("to");
        std::fs::create_dir(&from).expect("from");
        std::fs::create_dir(&to).expect("to");
        let source = to.join("right.txt");
        let target = from.join("right.txt");
        std::fs::write(&source, b"right").expect("source");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_with_two_panels(&from, &to, &backend);
        app.switch_panel();
        select_right_entry(&mut app, "right.txt");

        app.handle_action(rcommander_config::Action::Move);
        run_pending_move(&mut app, &backend);

        assert!(!source.exists());
        assert_eq!(std::fs::read(&target).expect("target"), b"right");
        load_pending_listings(&mut app, &backend);
        assert_eq!(
            app.panel(panel::PanelId::Left)
                .current_entry(true)
                .map(|entry| entry.name.as_str()),
            Some("right.txt")
        );
    }

    #[test]
    fn pending_move_refuses_moving_a_directory_into_itself_via_an_alias() {
        let temp = tempfile::tempdir().expect("temp dir");
        let tree = temp.path().join("tree");
        let nested = tree.join("sub");
        std::fs::create_dir_all(&nested).expect("tree");
        std::fs::write(nested.join("keep.txt"), b"keep").expect("keep");
        let alias = temp.path().join("alias");
        std::os::unix::fs::symlink(&tree, &alias).expect("alias");
        let destination = alias.join("sub");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_with_two_panels(temp.path(), &destination, &backend);
        select_entry(&mut app, "tree");

        app.handle_action(rcommander_config::Action::Move);
        run_pending_move(&mut app, &backend);

        assert!(
            app.notice().is_some_and(|notice| {
                notice.contains("Move refused")
                    && notice.contains("cannot move a directory into itself")
            }),
            "notice: {:?}",
            app.notice()
        );
        assert!(tree.exists(), "directory must stay in place");
        assert_eq!(
            std::fs::read(nested.join("keep.txt")).expect("keep"),
            b"keep"
        );
        assert!(!nested.join("tree").exists(), "no target may be written");
    }

    #[test]
    fn pending_delete_removes_a_file_and_refreshes_the_panel() {
        let temp = tempfile::tempdir().expect("temp dir");
        let file = temp.path().join("gone.txt");
        std::fs::write(&file, b"payload").expect("file");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_listing(temp.path());
        select_entry(&mut app, "gone.txt");

        app.handle_action(rcommander_config::Action::Delete);
        assert!(app.delete_dialog_open());
        app.handle_delete_input(FilterInput::Confirm);
        run_pending_delete(&mut app, &backend);

        assert!(!file.exists(), "confirmed file must be deleted");
        assert!(!app.delete_dialog_open());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Permanently deleted")),
            "notice: {:?}",
            app.notice()
        );
        load_pending_listings(&mut app, &backend);
        assert!(
            app.panel(panel::PanelId::Left)
                .entries()
                .iter()
                .all(|entry| entry.name != "gone.txt"),
            "panel must refresh after deletion"
        );
    }

    #[test]
    fn pending_delete_removes_a_non_empty_directory_without_following_links() {
        let temp = tempfile::tempdir().expect("temp dir");
        let tree = temp.path().join("tree");
        let nested = tree.join("sub");
        std::fs::create_dir_all(&nested).expect("tree");
        std::fs::write(tree.join("a.txt"), b"alpha").expect("a");
        std::fs::write(nested.join("b.txt"), b"beta").expect("b");
        let outside = temp.path().join("outside");
        std::fs::create_dir(&outside).expect("outside");
        let keep = outside.join("keep.txt");
        std::fs::write(&keep, b"keep").expect("keep");
        std::os::unix::fs::symlink(&outside, tree.join("link")).expect("link");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_listing(temp.path());
        select_entry(&mut app, "tree");

        app.handle_action(rcommander_config::Action::Delete);
        let dialog = app.delete_dialog().expect("delete dialog");
        assert!(
            dialog.recursive(),
            "directory needs explicit recursive warning"
        );
        app.handle_delete_input(FilterInput::Confirm);
        run_pending_delete(&mut app, &backend);

        assert!(!tree.exists(), "confirmed directory tree must be gone");
        assert!(outside.exists(), "symlink target must survive");
        assert_eq!(std::fs::read(&keep).expect("keep"), b"keep");
    }

    #[test]
    fn pending_delete_removes_marked_entries_including_non_utf8() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let temp = tempfile::tempdir().expect("temp dir");
        let a = temp.path().join("a.txt");
        let c = temp.path().join("c.txt");
        let keep = temp.path().join("keep.txt");
        let non_utf8 = temp
            .path()
            .join(OsString::from_vec(b"bad-\xff.bin".to_vec()));
        for path in [&a, &c, &keep, &non_utf8] {
            std::fs::write(path, b"x").expect("file");
        }
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_listing(temp.path());
        for path in [&a, &c, &non_utf8] {
            let index = app
                .panel(panel::PanelId::Left)
                .visible_entries(true)
                .iter()
                .position(|entry| &entry.path == path)
                .unwrap_or_else(|| panic!("entry {} not listed", path.display()));
            app.panel_mut(panel::PanelId::Left).set_cursor(index, true);
            app.panel_mut(panel::PanelId::Left).toggle_mark(true);
        }

        app.handle_action(rcommander_config::Action::Delete);
        assert_eq!(app.delete_dialog().expect("dialog").count(), 3);
        app.handle_delete_input(FilterInput::Confirm);
        run_pending_delete(&mut app, &backend);

        assert!(!a.exists());
        assert!(!c.exists());
        assert!(!non_utf8.exists());
        assert!(keep.exists(), "unmarked entry must remain");
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Permanently deleted 3 items")),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn pending_delete_escape_cancels_without_deleting() {
        let temp = tempfile::tempdir().expect("temp dir");
        let file = temp.path().join("keep.txt");
        std::fs::write(&file, b"keep").expect("file");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_listing(temp.path());
        select_entry(&mut app, "keep.txt");

        app.handle_action(rcommander_config::Action::Delete);
        let escape = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
        let input = input::filter_input(escape).expect("Esc is a filter input");
        assert_eq!(input, FilterInput::Cancel);
        app.handle_delete_input(input);
        run_pending_delete(&mut app, &backend);

        assert!(file.exists(), "Esc must leave the file untouched");
        assert!(!app.delete_dialog_open());
        assert!(app.take_delete_request().is_none());
        assert!(app.take_listing_requests().is_empty());
    }

    #[test]
    fn control_c_during_delete_confirmation_quits_without_deleting() {
        let temp = tempfile::tempdir().expect("temp dir");
        let file = temp.path().join("keep.txt");
        std::fs::write(&file, b"keep").expect("file");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_listing(temp.path());
        select_entry(&mut app, "keep.txt");
        app.handle_action(rcommander_config::Action::Delete);

        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert!(is_force_quit(&ctrl_c));
        app.quit();
        run_pending_delete(&mut app, &backend);

        assert!(file.exists(), "Ctrl+C must leave the file untouched");
        assert!(app.take_delete_request().is_none());
        assert!(app.take_listing_requests().is_empty());
    }

    #[test]
    fn pending_delete_stops_at_permission_error_and_keeps_later_targets() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().expect("temp dir");
        let first = temp.path().join("a.txt");
        let locked = temp.path().join("locked");
        let keep = locked.join("keep.txt");
        let last = temp.path().join("z.txt");
        std::fs::write(&first, b"a").expect("first");
        std::fs::create_dir(&locked).expect("locked");
        std::fs::write(&keep, b"keep").expect("keep");
        std::fs::write(&last, b"z").expect("last");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_listing(temp.path());
        for name in ["a.txt", "locked", "z.txt"] {
            select_entry(&mut app, name);
            app.panel_mut(panel::PanelId::Left).toggle_mark(true);
        }
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000))
            .expect("remove read permission");

        // CAP_DAC_OVERRIDE (for example as root) bypasses the check.
        if std::fs::read_dir(&locked).is_ok() {
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700))
                .expect("restore");
            return;
        }

        app.handle_action(rcommander_config::Action::Delete);
        assert_eq!(app.delete_dialog().expect("dialog").count(), 3);
        app.handle_delete_input(FilterInput::Confirm);
        run_pending_delete(&mut app, &backend);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).expect("restore");

        assert!(!first.exists(), "entries before the failure were removed");
        assert!(locked.exists(), "failed directory must stay");
        assert_eq!(std::fs::read(&keep).expect("keep"), b"keep");
        assert!(
            last.exists(),
            "later target must not be deleted after a failure"
        );
        assert!(
            app.notice().is_some_and(|notice| {
                notice.contains("Deletion stopped")
                    && notice.contains(&locked.display().to_string())
                    && notice.contains("Remaining entries were not deleted")
            }),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn pending_delete_with_an_empty_panel_deletes_nothing() {
        let temp = tempfile::tempdir().expect("temp dir");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_listing(temp.path());

        app.handle_action(rcommander_config::Action::Delete);
        run_pending_delete(&mut app, &backend);

        assert!(!app.delete_dialog_open());
        assert!(app.take_delete_request().is_none());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("no entry to delete")),
            "notice: {:?}",
            app.notice()
        );
    }

    fn type_link_text(app: &mut App, text: &str) {
        for character in text.chars() {
            app.handle_link_input(LinkInput::Char(character));
        }
    }

    #[test]
    fn pending_symlink_creates_relative_and_absolute_links_without_overwriting() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("target.txt");
        std::fs::write(&source, b"payload").expect("source");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_listing(temp.path());

        app.handle_action(rcommander_config::Action::Symlink);
        type_link_text(&mut app, "target.txt");
        app.handle_link_input(LinkInput::NextField);
        type_link_text(&mut app, "relative");
        app.handle_link_input(LinkInput::Confirm);
        run_pending_link(&mut app, &backend);

        assert!(!app.link_dialog_open());
        let relative = temp.path().join("relative");
        assert_eq!(
            std::fs::read_link(&relative).expect("relative link"),
            std::path::PathBuf::from("target.txt")
        );

        let existing = temp.path().join("existing.txt");
        std::fs::write(&existing, b"keep").expect("existing");
        app.handle_action(rcommander_config::Action::Symlink);
        type_link_text(&mut app, source.to_str().expect("utf8"));
        app.handle_link_input(LinkInput::NextField);
        type_link_text(&mut app, "existing.txt");
        app.handle_link_input(LinkInput::Confirm);
        run_pending_link(&mut app, &backend);

        assert!(app.link_dialog_open(), "collision must stay in the dialog");
        assert!(
            app.link_dialog()
                .and_then(LinkDialog::error)
                .is_some_and(|error| error.contains("already exists")),
            "error: {:?}",
            app.link_dialog().and_then(LinkDialog::error)
        );
        assert_eq!(std::fs::read(&existing).expect("existing"), b"keep");
        assert!(!app.link_confirm_open());

        app.handle_link_input(LinkInput::Cancel);
        app.handle_action(rcommander_config::Action::Symlink);
        type_link_text(&mut app, source.to_str().expect("utf8"));
        app.handle_link_input(LinkInput::NextField);
        type_link_text(&mut app, "absolute");
        app.handle_link_input(LinkInput::Confirm);
        run_pending_link(&mut app, &backend);

        assert_eq!(
            std::fs::read_link(temp.path().join("absolute")).expect("absolute link"),
            source
        );
    }

    #[test]
    fn pending_symlink_requires_confirmation_for_a_missing_target() {
        let temp = tempfile::tempdir().expect("temp dir");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_listing(temp.path());

        app.handle_action(rcommander_config::Action::Symlink);
        type_link_text(&mut app, "missing");
        app.handle_link_input(LinkInput::NextField);
        type_link_text(&mut app, "broken");
        app.handle_link_input(LinkInput::Confirm);
        run_pending_link(&mut app, &backend);

        assert!(app.link_confirm_open());
        assert!(
            !temp.path().join("broken").exists(),
            "nothing is created before confirmation"
        );

        app.handle_confirm_input(FilterInput::Cancel);
        run_pending_link(&mut app, &backend);
        assert!(app.link_dialog_open());
        assert!(std::fs::symlink_metadata(temp.path().join("broken")).is_err());

        app.handle_link_input(LinkInput::Confirm);
        run_pending_link(&mut app, &backend);
        assert!(app.link_confirm_open());
        app.handle_confirm_input(FilterInput::Confirm);
        run_pending_link(&mut app, &backend);

        assert!(!app.link_confirm_open());
        assert!(!app.link_dialog_open());
        assert_eq!(
            std::fs::read_link(temp.path().join("broken")).expect("broken link"),
            std::path::PathBuf::from("missing")
        );
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Created symbolic link")),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn pending_hardlink_links_a_file_and_refuses_a_directory() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("orig.txt");
        std::fs::write(&source, b"data").expect("source");
        std::fs::create_dir(temp.path().join("tree")).expect("directory");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_listing(temp.path());
        select_entry(&mut app, "orig.txt");

        app.handle_action(rcommander_config::Action::Hardlink);
        type_link_text(&mut app, "hard.txt");
        app.handle_link_input(LinkInput::Confirm);
        run_pending_link(&mut app, &backend);

        assert!(!app.link_dialog_open());
        use std::os::unix::fs::MetadataExt;
        let source_meta = std::fs::metadata(&source).expect("source meta");
        let link_meta = std::fs::metadata(temp.path().join("hard.txt")).expect("link meta");
        assert_eq!(source_meta.dev(), link_meta.dev());
        assert_eq!(source_meta.ino(), link_meta.ino());
        assert_eq!(
            std::fs::read(temp.path().join("hard.txt")).expect("link"),
            b"data"
        );

        select_entry(&mut app, "tree");
        app.handle_action(rcommander_config::Action::Hardlink);
        type_link_text(&mut app, "tree-link");
        app.handle_link_input(LinkInput::Confirm);
        run_pending_link(&mut app, &backend);

        assert!(app.link_dialog_open());
        assert!(
            app.link_dialog()
                .and_then(LinkDialog::error)
                .is_some_and(|error| error.contains("directory") && error.contains("refused")),
            "error: {:?}",
            app.link_dialog().and_then(LinkDialog::error)
        );
        assert!(!temp.path().join("tree-link").exists());
    }

    #[test]
    fn pending_link_reports_permission_errors_with_the_exact_path() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("orig.txt");
        std::fs::write(&source, b"data").expect("source");
        let locked = temp.path().join("locked");
        std::fs::create_dir(&locked).expect("locked");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).expect("chmod");
        if std::fs::write(locked.join("probe"), b"").is_ok() {
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700))
                .expect("restore");
            return;
        }
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = App::new();
        app.panel_mut(panel::PanelId::Left).visit_directory(&locked);

        app.handle_action(rcommander_config::Action::Symlink);
        type_link_text(&mut app, source.to_str().expect("utf8"));
        app.handle_link_input(LinkInput::NextField);
        type_link_text(&mut app, "link");
        app.handle_link_input(LinkInput::Confirm);
        run_pending_link(&mut app, &backend);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).expect("restore");

        assert!(app.link_dialog_open());
        assert!(
            app.link_dialog()
                .and_then(LinkDialog::error)
                .is_some_and(|error| {
                    error.contains(&locked.join("link").display().to_string())
                        && error.contains("Permission denied")
                }),
            "error: {:?}",
            app.link_dialog().and_then(LinkDialog::error)
        );
        assert!(!locked.join("link").exists());
    }

    #[test]
    fn link_dialog_cancel_creates_nothing() {
        let temp = tempfile::tempdir().expect("temp dir");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_listing(temp.path());

        app.handle_action(rcommander_config::Action::Symlink);
        type_link_text(&mut app, "target.txt");
        app.handle_link_input(LinkInput::NextField);
        type_link_text(&mut app, "alias");
        app.handle_link_input(LinkInput::Cancel);
        run_pending_link(&mut app, &backend);

        assert!(!app.link_dialog_open());
        assert_eq!(std::fs::read_dir(temp.path()).expect("listing").count(), 0);
    }

    fn mark_entry(app: &mut App, name: &str) {
        let index = app
            .panel(panel::PanelId::Left)
            .entries()
            .iter()
            .position(|entry| entry.name == name)
            .unwrap_or_else(|| panic!("entry {name} not listed"));
        app.panel_mut(panel::PanelId::Left).set_cursor(index, true);
        app.panel_mut(panel::PanelId::Left).toggle_mark(true);
    }

    fn batch_add_rule(app: &mut App, menu_down: usize, text: Option<&str>) {
        app.handle_batch_rename_input(BatchRenameInput::Char('a'));
        for _ in 0..menu_down {
            app.handle_batch_rename_input(BatchRenameInput::Down);
        }
        app.handle_batch_rename_input(BatchRenameInput::Confirm);
        if let Some(text) = text {
            for character in text.chars() {
                app.handle_batch_rename_input(BatchRenameInput::Char(character));
            }
            app.handle_batch_rename_input(BatchRenameInput::Confirm);
        }
    }

    #[test]
    fn pending_batch_rename_executes_scenario_four_and_undo_restores_names() {
        let temp = tempfile::tempdir().expect("temp dir");
        let first = temp.path().join("Žlutá fotka 1.jpg");
        let second = temp.path().join("Žlutá fotka 2.jpg");
        std::fs::write(&first, b"one").expect("first");
        std::fs::write(&second, b"two").expect("second");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_listing(temp.path());
        mark_entry(&mut app, "Žlutá fotka 1.jpg");
        mark_entry(&mut app, "Žlutá fotka 2.jpg");

        app.handle_action(rcommander_config::Action::BatchRename);
        assert!(app.batch_rename_dialog_open());
        assert_eq!(
            app.batch_rename_dialog()
                .map(BatchRenameDialog::candidate_count),
            Some(2)
        );
        // Strip diacritics (7), spaces to hyphens (8), prefix (0).
        batch_add_rule(&mut app, 7, None);
        batch_add_rule(&mut app, 8, None);
        batch_add_rule(&mut app, 0, Some("web_"));
        let preview = app
            .batch_rename_dialog()
            .expect("dialog")
            .preview()
            .expect("preview");
        assert_eq!(
            preview
                .entries
                .iter()
                .map(|entry| entry.target.as_str())
                .collect::<Vec<_>>(),
            vec!["web_Zluta-fotka-1.jpg", "web_Zluta-fotka-2.jpg"]
        );

        app.handle_batch_rename_input(BatchRenameInput::Confirm);
        run_pending_batch_rename(&mut app, &backend);

        assert!(!app.batch_rename_dialog_open());
        assert!(!first.exists() && !second.exists());
        assert_eq!(
            std::fs::read(temp.path().join("web_Zluta-fotka-1.jpg")).expect("read"),
            b"one"
        );
        assert_eq!(
            std::fs::read(temp.path().join("web_Zluta-fotka-2.jpg")).expect("read"),
            b"two"
        );
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Renamed 2 entries")),
            "notice: {:?}",
            app.notice()
        );

        load_pending_listings(&mut app, &backend);
        app.handle_action(rcommander_config::Action::Undo);
        run_pending_undo(&mut app, &backend);

        assert_eq!(std::fs::read(&first).expect("first restored"), b"one");
        assert_eq!(std::fs::read(&second).expect("second restored"), b"two");
        assert!(!temp.path().join("web_Zluta-fotka-1.jpg").exists());
        assert!(!temp.path().join("web_Zluta-fotka-2.jpg").exists());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Undid 2 renames")),
            "notice: {:?}",
            app.notice()
        );

        app.handle_action(rcommander_config::Action::Undo);
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Undo is not available")),
            "notice: {:?}",
            app.notice()
        );
        assert!(app.take_undo_request().is_none());
    }

    #[test]
    fn batch_rename_dialog_blocks_colliding_targets() {
        let temp = tempfile::tempdir().expect("temp dir");
        let a = temp.path().join("a.txt");
        let b = temp.path().join("b.txt");
        std::fs::write(&a, b"a").expect("a");
        std::fs::write(&b, b"b").expect("b");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_listing(temp.path());
        select_entry(&mut app, "a.txt");

        app.handle_action(rcommander_config::Action::BatchRename);
        // Replace substring (menu index 3): a=>b turns a.txt into b.txt.
        batch_add_rule(&mut app, 3, Some("a=>b"));
        assert!(
            app.batch_rename_dialog()
                .expect("dialog")
                .preview()
                .is_err()
        );

        app.handle_batch_rename_input(BatchRenameInput::Confirm);
        run_pending_batch_rename(&mut app, &backend);

        assert!(app.batch_rename_dialog_open(), "dialog must stay open");
        assert!(
            app.batch_rename_dialog()
                .and_then(BatchRenameDialog::error)
                .is_some_and(|error| error.contains("already exists")),
            "error: {:?}",
            app.batch_rename_dialog().and_then(BatchRenameDialog::error)
        );
        assert!(app.take_batch_rename_request().is_none());
        assert_eq!(std::fs::read(&a).expect("a"), b"a");
        assert_eq!(std::fs::read(&b).expect("b"), b"b");
    }

    #[test]
    fn undo_collision_is_refused_with_the_exact_path_and_can_be_retried() {
        let temp = tempfile::tempdir().expect("temp dir");
        let original = temp.path().join("a.txt");
        std::fs::write(&original, b"payload").expect("original");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_listing(temp.path());
        select_entry(&mut app, "a.txt");

        app.handle_action(rcommander_config::Action::BatchRename);
        batch_add_rule(&mut app, 0, Some("x_"));
        app.handle_batch_rename_input(BatchRenameInput::Confirm);
        run_pending_batch_rename(&mut app, &backend);
        assert!(temp.path().join("x_a.txt").exists());

        // An unrelated entry takes the original name before Undo.
        std::fs::write(&original, b"blocker").expect("blocker");
        app.handle_action(rcommander_config::Action::Undo);
        run_pending_undo(&mut app, &backend);

        let blocked_path = original.display().to_string();
        assert!(
            app.notice().is_some_and(|notice| {
                notice.contains("Undo refused")
                    && notice.contains("already exists")
                    && notice.contains(&blocked_path)
            }),
            "notice: {:?}",
            app.notice()
        );
        assert_eq!(std::fs::read(&original).expect("blocker"), b"blocker");
        assert_eq!(
            std::fs::read(temp.path().join("x_a.txt")).expect("renamed"),
            b"payload"
        );

        std::fs::remove_file(&original).expect("remove blocker");
        app.handle_action(rcommander_config::Action::Undo);
        run_pending_undo(&mut app, &backend);

        assert_eq!(std::fs::read(&original).expect("restored"), b"payload");
        assert!(!temp.path().join("x_a.txt").exists());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Undid 1 renames")),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn batch_rename_failure_rolls_back_and_reports_exact_state() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("a.txt");
        let target = temp.path().join("x_a.txt");
        std::fs::write(&source, b"original").expect("source");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_listing(temp.path());
        select_entry(&mut app, "a.txt");

        app.handle_action(rcommander_config::Action::BatchRename);
        batch_add_rule(&mut app, 0, Some("x_"));
        app.handle_batch_rename_input(BatchRenameInput::Confirm);
        // A concurrent file appears at the planned target before execution.
        std::fs::write(&target, b"appeared").expect("target");
        run_pending_batch_rename(&mut app, &backend);

        assert!(!app.batch_rename_dialog_open());
        let notice = app.notice().expect("failure notice");
        assert!(notice.contains("Batch rename failed"), "notice: {notice}");
        assert!(notice.contains("File exists"), "notice: {notice}");
        assert!(
            notice.contains("is now \"a.txt\" (restored)"),
            "notice: {notice}"
        );
        assert_eq!(std::fs::read(&source).expect("restored"), b"original");
        assert_eq!(std::fs::read(&target).expect("untouched"), b"appeared");

        app.handle_action(rcommander_config::Action::Undo);
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Undo is not available")),
            "a failed batch must not leave a stale undo record: {:?}",
            app.notice()
        );
    }

    #[test]
    fn permanent_delete_clears_batch_undo() {
        let temp = tempfile::tempdir().expect("temp dir");
        std::fs::write(temp.path().join("a.txt"), b"data").expect("file");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_listing(temp.path());
        select_entry(&mut app, "a.txt");

        app.handle_action(rcommander_config::Action::BatchRename);
        batch_add_rule(&mut app, 0, Some("x_"));
        app.handle_batch_rename_input(BatchRenameInput::Confirm);
        run_pending_batch_rename(&mut app, &backend);
        load_pending_listings(&mut app, &backend);

        select_entry(&mut app, "x_a.txt");
        app.handle_action(rcommander_config::Action::Delete);
        app.handle_delete_input(FilterInput::Confirm);
        run_pending_delete(&mut app, &backend);
        assert!(!temp.path().join("x_a.txt").exists());

        app.handle_action(rcommander_config::Action::Undo);
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Undo is not available")),
            "notice: {:?}",
            app.notice()
        );
        assert!(app.take_undo_request().is_none());
    }

    #[test]
    fn directory_size_updates_fill_listed_directories_and_keep_exact_errors() {
        let temp = tempfile::tempdir().expect("temp dir");
        let sub = temp.path().join("sub");
        std::fs::create_dir(&sub).expect("sub");
        std::fs::write(sub.join("data.bin"), vec![1_u8; 10]).expect("file");
        let mut app = app_listing(temp.path());
        let mut requested = BTreeSet::new();

        let first = collect_directory_size_requests(&app, &mut requested);
        assert_eq!(first, vec![sub.clone()]);
        assert!(collect_directory_size_requests(&app, &mut requested).is_empty());

        let update = rcommander_search::measure_directories(&first)
            .into_iter()
            .next()
            .expect("update");
        apply_directory_size_update(&mut app, update);
        let size = app
            .panel(PanelId::Left)
            .entries()
            .iter()
            .find(|entry| entry.path == sub)
            .and_then(|entry| entry.size);
        assert_eq!(size, Some(10));
        assert!(app.has_directory_size(&sub));
        assert!(collect_directory_size_requests(&app, &mut requested).is_empty());

        // Relisting keeps the measured directory size instead of reverting to
        // raw directory metadata from the backend.
        app.panel_mut(PanelId::Left).visit_directory(temp.path());
        load_pending_listings(&mut app, &rcommander_fs_local::LocalBackend::new());
        let size = app
            .panel(PanelId::Left)
            .entries()
            .iter()
            .find(|entry| entry.path == sub)
            .and_then(|entry| entry.size);
        assert_eq!(size, Some(10));

        let missing = temp.path().join("missing");
        let failed = DirectorySizeUpdate {
            path: missing.clone(),
            result: Err(rcommander_search::SearchError::io(
                &missing,
                std::io::Error::from(std::io::ErrorKind::NotFound),
            )),
        };
        apply_directory_size_update(&mut app, failed);
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains(&missing.display().to_string())),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn requested_transfer_runs_through_event_loop_helpers_and_reports_completion() {
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source.txt");
        let out = temp.path().join("out");
        std::fs::write(&source, b"event loop payload").expect("source");
        std::fs::create_dir(&out).expect("out");

        let mut app = App::new();
        app.request_transfer(TransferTask {
            label: "local copy".to_owned(),
            source_backend: std::sync::Arc::new(rcommander_fs_local::LocalBackend::new()),
            source: source.clone(),
            destination_backend: std::sync::Arc::new(rcommander_fs_local::LocalBackend::new()),
            destination_parent: out.clone(),
            name: std::ffi::OsString::from("copy.txt"),
            options: rcommander_fs_remote::TransferOptions::copy(),
        });
        let mut handle = None;
        run_pending_transfer(&mut app, &mut handle);
        assert!(handle.is_some());
        assert!(app.transfer().is_some_and(TransferDisplay::is_running));

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.transfer().is_some_and(TransferDisplay::is_running) {
            poll_transfer_updates(&mut app, &mut handle);
            assert!(
                std::time::Instant::now() < deadline,
                "transfer did not finish in time"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }

        assert!(handle.is_none());
        assert!(app.transfer().is_some_and(|display| {
            matches!(display.outcome(), Some(TransferOutcome::Completed(_)))
                && display.progress().total_bytes == 18
                && display.progress().transferred_bytes == 18
        }));
        assert_eq!(
            std::fs::read(out.join("copy.txt")).expect("copied file"),
            b"event loop payload"
        );
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("completed")),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn transfer_queue_runs_multiple_requests_in_order_and_keeps_ui_responsive() {
        let temp = tempfile::tempdir().expect("temp dir");
        let remote_root = tempfile::tempdir().expect("remote root");
        let out = temp.path().join("out");
        std::fs::create_dir(&out).expect("out");
        std::fs::write(remote_root.path().join("first.bin"), b"first payload")
            .expect("first source");
        let second_source = temp.path().join("second.txt");
        std::fs::write(&second_source, b"second payload").expect("second source");

        let gate = remote::ReadGate::new();
        let remote_backend: Arc<dyn FileBackend> = Arc::new(
            remote::FakeRemoteBackend::new(remote_root.path()).with_read_gate(gate.clone()),
        );
        let local_backend: Arc<dyn FileBackend> =
            Arc::new(rcommander_fs_local::LocalBackend::new());

        let mut app = App::new();
        app.request_transfer(TransferTask {
            label: "first transfer".to_owned(),
            source_backend: remote_backend,
            source: PathBuf::from("/first.bin"),
            destination_backend: Arc::clone(&local_backend),
            destination_parent: out.clone(),
            name: std::ffi::OsString::from("first.bin"),
            options: TransferOptions::copy(),
        });
        app.request_transfer(TransferTask {
            label: "second transfer".to_owned(),
            source_backend: Arc::clone(&local_backend),
            source: second_source,
            destination_backend: Arc::clone(&local_backend),
            destination_parent: out.clone(),
            name: std::ffi::OsString::from("second.txt"),
            options: TransferOptions::copy(),
        });
        app.request_transfer(TransferTask {
            label: "missing transfer".to_owned(),
            source_backend: local_backend,
            source: temp.path().join("missing.txt"),
            destination_backend: Arc::new(rcommander_fs_local::LocalBackend::new()),
            destination_parent: out.clone(),
            name: std::ffi::OsString::from("missing.txt"),
            options: TransferOptions::copy(),
        });

        let queue = TransferQueue::new().expect("transfer queue");
        run_pending_transfers(&mut app, &queue);
        assert_eq!(app.pending_transfer_count(), 0);
        assert!(
            gate.wait_until_entered(),
            "the first queued transfer never reached the gated read"
        );

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !(app.running_transfer_count() == 1 && app.queued_transfer_count() == 2) {
            poll_transfer_queue_updates(&mut app, &queue);
            assert!(
                std::time::Instant::now() < deadline,
                "queue did not report one running and two queued transfers"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(
            app.transfer().map(TransferDisplay::label),
            Some("first transfer")
        );
        let labels: Vec<String> = app
            .queue_items()
            .map(|item| format!("{}:{:?}", item.label(), item.state()))
            .collect();
        assert!(
            labels
                .iter()
                .any(|item| item.starts_with("second transfer:Queued")),
            "queue: {labels:?}"
        );
        assert!(
            labels
                .iter()
                .any(|item| item.starts_with("missing transfer:Queued")),
            "queue: {labels:?}"
        );

        // The event loop side is not blocked while a transfer waits in I/O.
        app.handle_action(Action::CommandPalette);
        assert!(app.palette_open());
        app.handle_action(Action::Cancel);
        assert!(!app.palette_open());

        gate.release();
        while app.queue_items().next().is_some()
            || app
                .transfer()
                .is_none_or(|display| display.outcome().is_none())
        {
            poll_transfer_queue_updates(&mut app, &queue);
            assert!(
                std::time::Instant::now() < deadline,
                "queued transfers did not drain in time"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }

        assert_eq!(
            std::fs::read(out.join("first.bin")).expect("first target"),
            b"first payload"
        );
        assert_eq!(
            std::fs::read(out.join("second.txt")).expect("second target"),
            b"second payload"
        );
        assert!(matches!(
            app.transfer().and_then(TransferDisplay::outcome),
            Some(TransferOutcome::Failed(message)) if message.contains("missing.txt")
        ));
        assert!(
            app.notice().is_some_and(|notice| notice.contains("failed")),
            "notice: {:?}",
            app.notice()
        );
        assert_eq!(app.running_transfer_count(), 0);
        assert_eq!(app.queued_transfer_count(), 0);
    }

    #[test]
    fn pause_and_resume_actions_control_queued_transfer_without_damaging_target() {
        let local = tempfile::tempdir().expect("local root");
        let remote = tempfile::tempdir().expect("remote root");
        let payload = vec![5_u8; 2048];
        std::fs::write(remote.path().join("payload.bin"), &payload).expect("remote payload");
        let (config, profile) = test_config();

        let mut app = app_with_config(config);
        app.start_both(local.path());
        let mut backends = PanelBackends::new(Arc::new(rcommander_fs_local::LocalBackend::new()));
        load_pending_listings(&mut app, &backends);
        let gate = remote::ReadGate::new();
        let backend: Arc<dyn FileBackend> =
            Arc::new(remote::FakeRemoteBackend::new(remote.path()).with_read_gate(gate.clone()));
        attach_remote(&mut app, &mut backends, PanelId::Left, &profile, backend);
        select_panel_entry(&mut app, PanelId::Left, "payload.bin");

        app.handle_action(Action::CopyToOtherPanel);
        run_pending_copy_to_other(&mut app, &backends);
        let queue = TransferQueue::new().expect("transfer queue");
        run_pending_transfers(&mut app, &queue);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.running_transfer_count() != 1
            || !app.transfer().is_some_and(TransferDisplay::is_running)
        {
            poll_transfer_queue_updates(&mut app, &queue);
            assert!(
                std::time::Instant::now() < deadline,
                "queued transfer did not start"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(
            gate.wait_until_entered(),
            "worker never reached the gated source read"
        );

        app.handle_action(Action::PauseTransfer);
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Pausing transfer")),
            "notice: {:?}",
            app.notice()
        );
        poll_transfer_queue_controls(&mut app, &queue);
        while app.paused_transfer_count() != 1 {
            poll_transfer_queue_updates(&mut app, &queue);
            assert!(
                std::time::Instant::now() < deadline,
                "pause request did not reach the operation queue"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(
            app.notice().is_some_and(|notice| {
                notice.contains("paused at a safe checkpoint") && notice.contains("staging")
            }),
            "notice: {:?}",
            app.notice()
        );

        // The event loop remains responsive while the transfer is paused.
        app.handle_action(Action::CommandPalette);
        assert!(app.palette_open());
        app.handle_action(Action::Cancel);
        assert!(!app.palette_open());

        gate.release();
        let staging_deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let staged = std::fs::read_dir(local.path())
                .expect("local destination listing")
                .flatten()
                .any(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with(".rcommander-transfer-tmp-")
                        && std::fs::read(entry.path()).is_ok_and(|bytes| bytes == payload)
                });
            if staged {
                break;
            }
            assert!(
                std::time::Instant::now() < staging_deadline,
                "first write never reached transfer staging"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
        poll_transfer_queue_updates(&mut app, &queue);
        assert_eq!(app.paused_transfer_count(), 1);
        assert!(!local.path().join("payload.bin").exists());
        assert!(app.transfer().is_some_and(TransferDisplay::is_running));
        assert!(app.transfer().and_then(TransferDisplay::outcome).is_none());

        app.handle_action(Action::ResumeTransfer);
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Resuming transfer")),
            "notice: {:?}",
            app.notice()
        );
        poll_transfer_queue_controls(&mut app, &queue);
        let finish_deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app
            .transfer()
            .is_none_or(|display| display.outcome().is_none())
        {
            poll_transfer_queue_updates(&mut app, &queue);
            assert!(
                std::time::Instant::now() < finish_deadline,
                "resumed transfer did not finish"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }

        assert!(matches!(
            app.transfer().and_then(TransferDisplay::outcome),
            Some(TransferOutcome::Completed(_))
        ));
        assert_eq!(
            std::fs::read(local.path().join("payload.bin")).expect("copied payload"),
            payload
        );
        assert_eq!(
            std::fs::read(remote.path().join("payload.bin")).expect("source kept"),
            payload
        );
        assert_eq!(app.paused_transfer_count(), 0);
        assert_eq!(app.running_transfer_count(), 0);
        let names: Vec<String> = std::fs::read_dir(local.path())
            .expect("destination listing")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(names, vec!["payload.bin".to_owned()]);
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("completed")),
            "notice: {:?}",
            app.notice()
        );
    }

    use rcommander_config::{Action, Config, ConnectionProfile};
    use rcommander_core::backend::Capabilities;

    type ConnectFn = Box<
        dyn Fn(&ConnectionProfile) -> std::result::Result<Arc<dyn FileBackend>, String>
            + Send
            + Sync,
    >;
    type ConnectResult = std::result::Result<Arc<dyn FileBackend>, String>;

    struct FakeConnector {
        connect: ConnectFn,
        calls: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl FakeConnector {
        fn new<F>(connect: F) -> Self
        where
            F: Fn(&ConnectionProfile) -> ConnectResult + Send + Sync + 'static,
        {
            Self {
                connect: Box::new(connect),
                calls: Arc::new(std::sync::Mutex::new(Vec::new())),
            }
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().expect("connect calls").clone()
        }
    }

    impl ProfileConnector for FakeConnector {
        fn connect(&self, profile: &ConnectionProfile) -> ConnectResult {
            self.calls
                .lock()
                .expect("connect calls")
                .push(profile.name.clone());
            (self.connect)(profile)
        }
    }

    fn app_with_config(config: Config) -> App {
        let keymap = config.keymap().expect("valid keymap");
        App::with_options(ShellOptions {
            keymap,
            config,
            ..ShellOptions::default()
        })
    }

    fn test_config() -> (Config, ConnectionProfile) {
        let config = Config::from_toml_str(
            r#"
[connections]
profiles = [
  { name = "lab-ftp", kind = "ftp", host = "ftp.example.test", username = "alice" },
]
"#,
        )
        .expect("valid single-profile configuration");
        let profile = config.connections.profiles[0].clone();
        (config, profile)
    }

    fn wait_for_connection(
        app: &mut App,
        backends: &mut PanelBackends,
        pending: &mut Option<PendingConnection>,
    ) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while pending.is_some() {
            poll_connection(app, backends, pending);
            if pending.is_none() {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "connection did not finish in time"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn drive_transfer(app: &mut App, handle: &mut Option<TransferHandle>) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while handle.is_some() {
            poll_transfer_updates(app, handle);
            if handle.is_none() {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "transfer did not finish in time"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn select_panel_entry(app: &mut App, panel: PanelId, name: &str) {
        let index = app
            .panel(panel)
            .visible_entries(true)
            .iter()
            .position(|entry| entry.name == name)
            .unwrap_or_else(|| panic!("entry {name} not listed in {panel:?}"));
        app.panel_mut(panel).set_cursor(index, true);
    }

    fn attach_remote(
        app: &mut App,
        backends: &mut PanelBackends,
        panel: PanelId,
        profile: &ConnectionProfile,
        backend: Arc<dyn FileBackend>,
    ) {
        app.set_active_panel(panel);
        backends.connect(panel, &profile.name, backend);
        let request = ConnectionRequest {
            panel,
            profile: profile.clone(),
        };
        app.finish_connection(&request, Ok(()));
        load_pending_listings(app, &*backends);
    }

    #[test]
    fn profiles_open_from_action_and_palette_then_async_connection_routes_remote_listings() {
        let local = tempfile::tempdir().expect("local root");
        let remote = tempfile::tempdir().expect("remote root");
        std::fs::write(local.path().join("local.txt"), b"local").expect("local file");
        std::fs::write(remote.path().join("readme.txt"), b"remote readme").expect("remote file");
        std::fs::create_dir(remote.path().join("incoming")).expect("remote dir");
        std::fs::write(remote.path().join("incoming/hello.txt"), b"hello")
            .expect("remote nested file");

        let config = Config::from_toml_str(
            r#"
[connections]
profiles = [
  { name = "lab-ftp", kind = "ftp", host = "ftp.example.test", username = "alice" },
  { name = "lab-sftp", kind = "sftp", host = "sftp.example.test", username = "alice", auth = "agent" },
]
"#,
        )
        .expect("valid two-profile configuration");
        assert_eq!(config.connections.profiles.len(), 2);

        let remote_root = remote.path().to_path_buf();
        let fake = Arc::new(FakeConnector::new(move |_| {
            Ok(Arc::new(remote::FakeRemoteBackend::new(&remote_root)) as Arc<dyn FileBackend>)
        }));
        let connector: Arc<dyn ProfileConnector> = Arc::clone(&fake) as Arc<dyn ProfileConnector>;

        let mut app = app_with_config(config);
        app.start_both(local.path());
        let mut backends = PanelBackends::new(Arc::new(rcommander_fs_local::LocalBackend::new()));

        app.handle_action(Action::ShowConnections);
        assert!(app.connections_open());
        assert_eq!(app.connections_cursor(), 0);
        app.handle_action(Action::MoveDown);
        assert_eq!(app.connections_cursor(), 1);
        app.handle_action(Action::MoveUp);
        assert_eq!(app.connections_cursor(), 0);
        app.handle_action(Action::Cancel);
        assert!(!app.connections_open());

        app.handle_action(Action::CommandPalette);
        assert!(app.palette_open());
        for character in "remote connections".chars() {
            assert!(app.handle_palette_input(PaletteInput::Char(character)));
        }
        assert_eq!(
            app.palette()
                .and_then(CommandPalette::selected)
                .map(|item| item.action()),
            Some(Some(Action::ShowConnections))
        );
        app.handle_palette_input(PaletteInput::Confirm);
        assert!(app.connections_open());

        app.handle_action(Action::MoveDown);
        app.handle_action(Action::Open);
        assert!(!app.connections_open());

        let mut pending = None;
        run_pending_connection(&mut app, &mut backends, &connector, &mut pending);
        assert!(pending.is_some());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Connecting to profile 'lab-sftp'")),
            "notice: {:?}",
            app.notice()
        );
        assert!(
            app.panel_connection(PanelId::Left).is_none(),
            "connection must be applied only after the worker result is polled"
        );

        wait_for_connection(&mut app, &mut backends, &mut pending);
        let connection = app
            .panel_connection(PanelId::Left)
            .expect("connected remote panel");
        assert_eq!(connection.profile_name, "lab-sftp");
        assert!(
            connection
                .label
                .contains("alice@sftp.example.test:22 (sftp)")
        );
        assert!(!connection.label.contains("password"));
        assert_eq!(
            app.panel(PanelId::Left).current_directory(),
            Some(std::path::Path::new("/"))
        );
        assert_eq!(backends.profile(PanelId::Left), Some("lab-sftp"));
        assert_eq!(backends.profile(PanelId::Right), None);
        assert_eq!(fake.calls(), vec!["lab-sftp".to_owned()]);

        load_pending_listings(&mut app, &backends);
        assert!(
            app.panel(PanelId::Left)
                .entries()
                .iter()
                .any(|entry| entry.name == "readme.txt")
        );
        assert!(
            app.panel(PanelId::Left)
                .entries()
                .iter()
                .any(|entry| entry.name == "incoming" && entry.is_directory())
        );
        assert!(
            app.panel(PanelId::Right)
                .entries()
                .iter()
                .any(|entry| entry.name == "local.txt")
        );

        select_panel_entry(&mut app, PanelId::Left, "incoming");
        app.handle_action(Action::Open);
        load_pending_listings(&mut app, &backends);
        assert_eq!(
            app.panel(PanelId::Left).current_directory(),
            Some(std::path::Path::new("/incoming"))
        );
        assert!(
            app.panel(PanelId::Left)
                .entries()
                .iter()
                .any(|entry| entry.name == "hello.txt")
        );
    }

    #[test]
    fn connection_failure_keeps_local_panel_and_missing_profiles_are_reported_safely() {
        let local = tempfile::tempdir().expect("local root");
        std::fs::write(local.path().join("local.txt"), b"local").expect("local file");
        let (config, _) = test_config();

        let fake = Arc::new(FakeConnector::new(|profile| {
            Err(format!(
                "Keyring Secret Service is unavailable for profile '{}'",
                profile.name
            ))
        }));
        let connector: Arc<dyn ProfileConnector> = Arc::clone(&fake) as Arc<dyn ProfileConnector>;

        let mut app = app_with_config(config);
        app.start_both(local.path());
        let mut backends = PanelBackends::new(Arc::new(rcommander_fs_local::LocalBackend::new()));
        load_pending_listings(&mut app, &backends);

        app.handle_action(Action::ShowConnections);
        app.handle_action(Action::Open);
        let mut pending = None;
        run_pending_connection(&mut app, &mut backends, &connector, &mut pending);
        wait_for_connection(&mut app, &mut backends, &mut pending);

        assert!(app.panel_connection(PanelId::Left).is_none());
        assert_eq!(
            app.panel(PanelId::Left).current_directory(),
            Some(local.path())
        );
        assert!(
            app.panel(PanelId::Left)
                .entries()
                .iter()
                .any(|entry| entry.name == "local.txt")
        );
        assert_eq!(backends.profile(PanelId::Left), None);
        let notice = app.notice().expect("failure notice");
        assert!(
            notice.contains("Cannot connect to profile 'lab-ftp'"),
            "notice: {notice}"
        );
        assert!(notice.contains("Secret Service"), "notice: {notice}");
        assert!(
            !notice.contains("alice"),
            "notice must not expose account: {notice}"
        );
        assert_eq!(fake.calls(), vec!["lab-ftp".to_owned()]);
        assert!(!app.is_quitting());

        let mut empty = App::new();
        empty.handle_action(Action::ShowConnections);
        assert!(!empty.connections_open());
        assert!(
            empty
                .notice()
                .is_some_and(|text| text.contains("No connection profiles configured.")),
            "notice: {:?}",
            empty.notice()
        );
    }

    #[test]
    fn remote_panel_restricts_local_actions_and_honors_backend_capabilities() {
        let local = tempfile::tempdir().expect("local root");
        let remote = tempfile::tempdir().expect("remote root");
        std::fs::write(remote.path().join("readme.txt"), b"remote readme").expect("remote file");
        let (config, profile) = test_config();

        let mut app = app_with_config(config);
        app.start_both(local.path());
        let mut backends = PanelBackends::new(Arc::new(rcommander_fs_local::LocalBackend::new()));
        let backend: Arc<dyn FileBackend> = Arc::new(remote::FakeRemoteBackend::new(remote.path()));
        attach_remote(&mut app, &mut backends, PanelId::Left, &profile, backend);
        select_panel_entry(&mut app, PanelId::Left, "readme.txt");

        app.handle_action(Action::Open);
        assert!(app.take_open_request().is_none());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Remote files cannot be opened"))
        );

        app.handle_action(Action::Edit);
        assert!(app.take_open_request().is_none());
        assert!(app.notice().is_some_and(|notice| {
            notice.contains("Remote files cannot be opened in a local editor")
        }));

        app.handle_action(Action::Run);
        assert!(!app.run_confirm_open());
        assert!(app.take_open_request().is_none());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Remote files cannot be run"))
        );

        app.handle_action(Action::QuickPreview);
        assert!(!app.quick_preview_open());
        assert!(app.notice().is_some_and(|notice| {
            notice.contains("Quick preview is only available on local panels")
        }));

        app.handle_action(Action::Search);
        assert!(!app.search_dialog_open());
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Search is only available on local panels"))
        );

        app.handle_action(Action::CreateArchive);
        assert!(app.take_archive_request().is_none());
        assert!(app.notice().is_some_and(|notice| {
            notice.contains("Archive creation is only available on local panels")
        }));

        app.handle_action(Action::Chmod);
        assert!(app.permission_dialog_open());
        for character in "0644".chars() {
            app.handle_permission_input(PermissionInput::Char(character));
        }
        app.handle_permission_input(PermissionInput::Confirm);
        run_pending_permission(&mut app, &backends);
        let error = app
            .permission_dialog()
            .and_then(PermissionDialog::error)
            .expect("permission refusal")
            .to_owned();
        assert!(error.contains("not supported"), "error: {error}");
        assert!(
            error.contains("changing permissions on this backend"),
            "error: {error}"
        );
        assert!(error.contains("/readme.txt"), "error: {error}");
        app.handle_action(Action::Cancel);
        assert!(!app.permission_dialog_open());

        app.handle_action(Action::Symlink);
        assert!(app.link_dialog_open());
        for character in "readme.txt".chars() {
            app.handle_link_input(LinkInput::Char(character));
        }
        app.handle_link_input(LinkInput::NextField);
        for character in "new-link".chars() {
            app.handle_link_input(LinkInput::Char(character));
        }
        app.handle_link_input(LinkInput::Confirm);
        run_pending_link(&mut app, &backends);
        let error = app
            .link_dialog()
            .and_then(LinkDialog::error)
            .expect("symlink refusal")
            .to_owned();
        assert!(error.contains("not supported"), "error: {error}");
        assert!(
            error.contains("creating symbolic links on this backend"),
            "error: {error}"
        );
        assert!(!remote.path().join("new-link").exists());
        app.handle_action(Action::Cancel);
        assert!(!app.link_dialog_open());

        let supported: Arc<dyn FileBackend> = Arc::new(
            remote::FakeRemoteBackend::new(remote.path()).with_capabilities(Capabilities {
                symlink: true,
                ..Capabilities::default()
            }),
        );
        backends.connect(PanelId::Left, &profile.name, supported);
        app.handle_action(Action::Symlink);
        for character in "readme.txt".chars() {
            app.handle_link_input(LinkInput::Char(character));
        }
        app.handle_link_input(LinkInput::NextField);
        for character in "new-link".chars() {
            app.handle_link_input(LinkInput::Char(character));
        }
        app.handle_link_input(LinkInput::Confirm);
        run_pending_link(&mut app, &backends);
        assert!(!app.link_dialog_open());
        assert!(
            app.notice().is_some_and(
                |notice| notice.contains("Created symbolic link /new-link -> readme.txt")
            ),
            "notice: {:?}",
            app.notice()
        );
        assert!(std::fs::symlink_metadata(remote.path().join("new-link")).is_ok());
    }

    #[test]
    fn copy_to_other_panel_from_palette_uses_background_worker_and_reports_progress() {
        let local = tempfile::tempdir().expect("local root");
        let remote = tempfile::tempdir().expect("remote root");
        std::fs::write(local.path().join("source.txt"), b"palette copy bytes")
            .expect("source file");
        let (config, profile) = test_config();

        let mut app = app_with_config(config);
        app.start_both(local.path());
        let mut backends = PanelBackends::new(Arc::new(rcommander_fs_local::LocalBackend::new()));
        load_pending_listings(&mut app, &backends);
        let backend: Arc<dyn FileBackend> = Arc::new(remote::FakeRemoteBackend::new(remote.path()));
        attach_remote(&mut app, &mut backends, PanelId::Right, &profile, backend);
        app.set_active_panel(PanelId::Left);
        select_panel_entry(&mut app, PanelId::Left, "source.txt");

        app.handle_action(Action::CommandPalette);
        for character in "copy to other panel".chars() {
            assert!(app.handle_palette_input(PaletteInput::Char(character)));
        }
        assert_eq!(
            app.palette()
                .and_then(CommandPalette::selected)
                .map(|item| item.action()),
            Some(Some(Action::CopyToOtherPanel))
        );
        app.handle_palette_input(PaletteInput::Confirm);

        run_pending_copy_to_other(&mut app, &backends);
        let mut handle = None;
        run_pending_transfer(&mut app, &mut handle);
        assert!(handle.is_some());
        assert!(app.transfer().is_some_and(TransferDisplay::is_running));
        assert!(
            app.transfer()
                .is_some_and(|display| display.label().contains("copy source.txt -> lab-ftp")),
            "label: {:?}",
            app.transfer().map(TransferDisplay::label)
        );

        drive_transfer(&mut app, &mut handle);
        assert!(handle.is_none());
        assert_eq!(
            std::fs::read(remote.path().join("source.txt")).expect("remote copy"),
            b"palette copy bytes"
        );
        assert_eq!(
            std::fs::read(local.path().join("source.txt")).expect("local source kept"),
            b"palette copy bytes"
        );
        let display = app.transfer().expect("transfer display");
        assert!(matches!(
            display.outcome(),
            Some(TransferOutcome::Completed(_))
        ));
        assert_eq!(display.progress().total_bytes, 18);
        assert_eq!(display.progress().transferred_bytes, 18);
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("completed")),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn cancel_transfer_action_preserves_source_and_leaves_ui_responsive() {
        let local = tempfile::tempdir().expect("local root");
        let remote = tempfile::tempdir().expect("remote root");
        std::fs::write(remote.path().join("payload.bin"), vec![7_u8; 4096])
            .expect("remote payload");
        let (config, profile) = test_config();

        let mut app = app_with_config(config);
        app.start_both(local.path());
        let mut backends = PanelBackends::new(Arc::new(rcommander_fs_local::LocalBackend::new()));
        load_pending_listings(&mut app, &backends);
        let gate = remote::ReadGate::new();
        let backend: Arc<dyn FileBackend> =
            Arc::new(remote::FakeRemoteBackend::new(remote.path()).with_read_gate(gate.clone()));
        attach_remote(&mut app, &mut backends, PanelId::Left, &profile, backend);
        select_panel_entry(&mut app, PanelId::Left, "payload.bin");

        app.handle_action(Action::CopyToOtherPanel);
        run_pending_copy_to_other(&mut app, &backends);
        let mut handle = None;
        run_pending_transfer(&mut app, &mut handle);
        assert!(handle.is_some());
        assert!(
            gate.wait_until_entered(),
            "the worker never reached the gated source read"
        );

        app.handle_action(Action::CommandPalette);
        assert!(app.palette_open());
        app.handle_action(Action::Cancel);
        assert!(!app.palette_open());
        poll_transfer_updates(&mut app, &mut handle);
        assert!(handle.is_some());
        assert!(app.transfer().is_some_and(TransferDisplay::is_running));
        assert!(!local.path().join("payload.bin").exists());

        app.handle_action(Action::CancelTransfer);
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("Cancelling transfer")),
            "notice: {:?}",
            app.notice()
        );
        poll_transfer_cancel(&mut app, &mut handle);
        assert!(handle.as_ref().is_some_and(TransferHandle::is_cancelled));
        gate.release();
        drive_transfer(&mut app, &mut handle);

        assert!(matches!(
            app.transfer().and_then(TransferDisplay::outcome),
            Some(TransferOutcome::Cancelled)
        ));
        assert!(
            app.notice().is_some_and(
                |notice| notice.contains("cancelled; source and previous target are unchanged")
            ),
            "notice: {:?}",
            app.notice()
        );
        assert_eq!(
            std::fs::read(remote.path().join("payload.bin")).expect("source kept"),
            vec![7_u8; 4096]
        );
        assert!(!local.path().join("payload.bin").exists());
        assert_eq!(
            std::fs::read_dir(local.path())
                .expect("destination listing")
                .count(),
            0,
            "staging and temporary files must be cleaned up"
        );
    }

    #[test]
    fn cross_backend_move_succeeds_through_worker_and_failure_preserves_both_sides() {
        let local_ok = tempfile::tempdir().expect("local destination");
        let remote_ok = tempfile::tempdir().expect("remote source");
        std::fs::write(remote_ok.path().join("move-me.txt"), b"moving data").expect("remote file");
        let (config, profile) = test_config();

        let mut app = app_with_config(config.clone());
        app.start_both(local_ok.path());
        let mut backends = PanelBackends::new(Arc::new(rcommander_fs_local::LocalBackend::new()));
        load_pending_listings(&mut app, &backends);
        let backend: Arc<dyn FileBackend> =
            Arc::new(remote::FakeRemoteBackend::new(remote_ok.path()));
        attach_remote(&mut app, &mut backends, PanelId::Left, &profile, backend);
        app.set_active_panel(PanelId::Left);
        select_panel_entry(&mut app, PanelId::Left, "move-me.txt");

        app.handle_action(Action::Move);
        run_pending_move(&mut app, &backends);
        let mut handle = None;
        run_pending_transfer(&mut app, &mut handle);
        assert!(handle.is_some());
        assert!(
            app.transfer()
                .is_some_and(|display| display.label().contains("move move-me.txt -> local")),
            "label: {:?}",
            app.transfer().map(TransferDisplay::label)
        );
        drive_transfer(&mut app, &mut handle);
        assert!(matches!(
            app.transfer().and_then(TransferDisplay::outcome),
            Some(TransferOutcome::Completed(report)) if report.source_removed
        ));
        assert_eq!(
            std::fs::read(local_ok.path().join("move-me.txt")).expect("destination file"),
            b"moving data"
        );
        assert!(!remote_ok.path().join("move-me.txt").exists());

        let local_fail = tempfile::tempdir().expect("local destination with target");
        let remote_fail = tempfile::tempdir().expect("failing remote source");
        std::fs::write(local_fail.path().join("payload.bin"), b"old target")
            .expect("existing target");
        std::fs::write(remote_fail.path().join("payload.bin"), b"new content")
            .expect("remote source");
        let mut failing = app_with_config(config);
        failing.start_both(local_fail.path());
        let mut failing_backends =
            PanelBackends::new(Arc::new(rcommander_fs_local::LocalBackend::new()));
        load_pending_listings(&mut failing, &failing_backends);
        let failing_backend: Arc<dyn FileBackend> =
            Arc::new(remote::FakeRemoteBackend::new(remote_fail.path()).with_read_failure());
        attach_remote(
            &mut failing,
            &mut failing_backends,
            PanelId::Left,
            &profile,
            failing_backend,
        );
        failing.set_active_panel(PanelId::Left);
        select_panel_entry(&mut failing, PanelId::Left, "payload.bin");

        failing.handle_action(Action::Move);
        run_pending_move(&mut failing, &failing_backends);
        let mut failing_handle = None;
        run_pending_transfer(&mut failing, &mut failing_handle);
        assert!(failing_handle.is_some());
        drive_transfer(&mut failing, &mut failing_handle);
        assert!(matches!(
            failing.transfer().and_then(TransferDisplay::outcome),
            Some(TransferOutcome::Failed(message)) if message.contains("already exists")
        ));
        assert_eq!(
            std::fs::read(local_fail.path().join("payload.bin")).expect("old target kept"),
            b"old target"
        );
        assert_eq!(
            std::fs::read(remote_fail.path().join("payload.bin")).expect("source kept"),
            b"new content"
        );

        // A read failure after the target collision is removed preserves the
        // source and leaves no partial target or staging entry behind.
        std::fs::remove_file(local_fail.path().join("payload.bin")).expect("remove target");
        failing.handle_action(Action::Move);
        run_pending_move(&mut failing, &failing_backends);
        let mut retry_handle = None;
        run_pending_transfer(&mut failing, &mut retry_handle);
        assert!(retry_handle.is_some());
        drive_transfer(&mut failing, &mut retry_handle);
        assert!(matches!(
            failing.transfer().and_then(TransferDisplay::outcome),
            Some(TransferOutcome::Failed(message)) if message.contains("simulated denial")
        ));
        assert_eq!(
            std::fs::read(remote_fail.path().join("payload.bin")).expect("source kept"),
            b"new content"
        );
        assert_eq!(
            std::fs::read_dir(local_fail.path())
                .expect("destination listing")
                .count(),
            0,
            "failed transfer must clean staging files"
        );
    }

    #[test]
    fn remote_to_remote_copy_uses_two_profile_backends_and_background_worker() {
        let local = tempfile::tempdir().expect("local root");
        let source_root = tempfile::tempdir().expect("source remote root");
        let target_root = tempfile::tempdir().expect("target remote root");
        std::fs::write(source_root.path().join("shared.txt"), b"across servers")
            .expect("source remote file");
        let config = Config::from_toml_str(
            r#"
[connections]
profiles = [
  { name = "lab-a", kind = "ftp", host = "a.example.test", username = "alice" },
  { name = "lab-b", kind = "ftp", host = "b.example.test", username = "alice" },
]
"#,
        )
        .expect("two profiles");
        let profile_a = config.connections.profiles[0].clone();
        let profile_b = config.connections.profiles[1].clone();

        let mut app = app_with_config(config);
        app.start_both(local.path());
        let mut backends = PanelBackends::new(Arc::new(rcommander_fs_local::LocalBackend::new()));
        load_pending_listings(&mut app, &backends);
        let backend_a: Arc<dyn FileBackend> =
            Arc::new(remote::FakeRemoteBackend::new(source_root.path()));
        let backend_b: Arc<dyn FileBackend> =
            Arc::new(remote::FakeRemoteBackend::new(target_root.path()));
        attach_remote(
            &mut app,
            &mut backends,
            PanelId::Left,
            &profile_a,
            backend_a,
        );
        attach_remote(
            &mut app,
            &mut backends,
            PanelId::Right,
            &profile_b,
            backend_b,
        );
        app.set_active_panel(PanelId::Left);
        select_panel_entry(&mut app, PanelId::Left, "shared.txt");

        app.handle_action(Action::CopyToOtherPanel);
        run_pending_copy_to_other(&mut app, &backends);
        let mut handle = None;
        run_pending_transfer(&mut app, &mut handle);
        assert!(handle.is_some());
        assert!(
            app.transfer()
                .is_some_and(|display| display.label().contains("copy shared.txt -> lab-b")),
            "label: {:?}",
            app.transfer().map(TransferDisplay::label)
        );
        drive_transfer(&mut app, &mut handle);

        assert!(matches!(
            app.transfer().and_then(TransferDisplay::outcome),
            Some(TransferOutcome::Completed(_))
        ));
        assert_eq!(
            std::fs::read(target_root.path().join("shared.txt")).expect("remote copy"),
            b"across servers"
        );
        assert_eq!(
            std::fs::read(source_root.path().join("shared.txt")).expect("source kept"),
            b"across servers"
        );
        assert_eq!(backends.profile(PanelId::Left), Some("lab-a"));
        assert_eq!(backends.profile(PanelId::Right), Some("lab-b"));
        assert!(!backends.same_backend(PanelId::Left, PanelId::Right));
    }

    #[derive(Clone)]
    struct CapturedOperationLog(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl CapturedOperationLog {
        fn new() -> Self {
            Self(std::sync::Arc::new(std::sync::Mutex::new(Vec::new())))
        }

        fn contents(&self) -> String {
            String::from_utf8(self.0.lock().expect("log lock").clone()).expect("log is UTF-8")
        }
    }

    impl std::io::Write for CapturedOperationLog {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().expect("log lock").extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for CapturedOperationLog {
        type Writer = CapturedOperationLog;

        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    #[derive(Default)]
    struct RecordingLauncher {
        calls: Vec<(&'static str, PathBuf)>,
        custom_calls: Vec<(String, PathBuf)>,
        custom_error: Option<String>,
        command_calls: Vec<(OsString, Vec<OsString>, Option<PathBuf>)>,
        shell_calls: Vec<(OsString, Option<PathBuf>)>,
        command_error: Option<String>,
        interactive_shell_calls: Vec<(ShellKind, PathBuf)>,
        interactive_shell_error: Option<String>,
    }

    impl FileLauncher for RecordingLauncher {
        fn open_system(&mut self, path: &std::path::Path) -> Result<(), String> {
            self.calls.push(("open_system", path.to_path_buf()));
            Ok(())
        }

        fn open_editor(&mut self, path: &std::path::Path) -> Result<(), String> {
            self.calls.push(("open_editor", path.to_path_buf()));
            Ok(())
        }

        fn run_executable(&mut self, path: &std::path::Path) -> Result<(), String> {
            self.calls.push(("run_executable", path.to_path_buf()));
            Ok(())
        }

        fn run_custom_action(
            &mut self,
            action_id: &str,
            path: &std::path::Path,
        ) -> Result<(), String> {
            self.custom_calls
                .push((action_id.to_owned(), path.to_path_buf()));
            match &self.custom_error {
                Some(error) => Err(error.clone()),
                None => Ok(()),
            }
        }

        fn run_command(
            &mut self,
            program: &OsStr,
            arguments: &[OsString],
            working_directory: Option<&std::path::Path>,
        ) -> Result<(), String> {
            self.command_calls.push((
                program.to_os_string(),
                arguments.to_vec(),
                working_directory.map(std::path::Path::to_path_buf),
            ));
            match &self.command_error {
                Some(error) => Err(error.clone()),
                None => Ok(()),
            }
        }

        fn run_shell_command(
            &mut self,
            script: &OsStr,
            working_directory: Option<&std::path::Path>,
        ) -> Result<(), String> {
            self.shell_calls.push((
                script.to_os_string(),
                working_directory.map(std::path::Path::to_path_buf),
            ));
            match &self.command_error {
                Some(error) => Err(error.clone()),
                None => Ok(()),
            }
        }

        fn launch_shell(
            &mut self,
            kind: ShellKind,
            working_directory: &std::path::Path,
        ) -> Result<(), String> {
            self.interactive_shell_calls
                .push((kind, working_directory.to_path_buf()));
            match &self.interactive_shell_error {
                Some(error) => Err(error.clone()),
                None => Ok(()),
            }
        }
    }

    #[test]
    fn custom_action_requests_run_the_launcher_and_log_outcomes() {
        let _log_guard = lock_log_capture();
        let temp = tempfile::tempdir().expect("temp dir");
        let note = temp.path().join("note.txt");
        std::fs::write(&note, b"note body").expect("note");

        let mut app = app_listing(temp.path());
        let log = CapturedOperationLog::new();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(log.clone())
            .with_ansi(false)
            .without_time()
            .finish();
        let mut launcher = RecordingLauncher::default();

        tracing::subscriber::with_default(subscriber, || {
            let request = OpenRequest {
                kind: OpenKind::Custom,
                path: note.clone(),
                custom_action: Some("file-tool".to_owned()),
            };
            run_custom_action_request(&mut app, &request, &mut launcher);
            assert_eq!(
                launcher.custom_calls,
                vec![("file-tool".to_owned(), note.clone())]
            );
            assert!(app.notice().is_none());

            launcher.custom_error = Some("custom tool failed".to_owned());
            let failed = OpenRequest {
                kind: OpenKind::Custom,
                path: note.clone(),
                custom_action: Some("file-tool".to_owned()),
            };
            run_custom_action_request(&mut app, &failed, &mut launcher);
            assert_eq!(app.notice(), Some("custom tool failed"));

            let missing = OpenRequest {
                kind: OpenKind::Custom,
                path: note.clone(),
                custom_action: None,
            };
            run_custom_action_request(&mut app, &missing, &mut launcher);
            assert!(
                app.notice()
                    .is_some_and(|notice| notice.contains("missing its action id")),
                "notice: {:?}",
                app.notice()
            );
            assert_eq!(
                launcher.custom_calls.len(),
                2,
                "a request without an action id never reaches the launcher"
            );
        });

        let logged = log.contents();
        assert!(
            logged
                .lines()
                .any(|line| line.contains("operation=\"custom_action\"")
                    && line.contains("status=\"succeeded\"")),
            "missing successful custom action log: {logged}"
        );
        assert!(
            logged
                .lines()
                .any(|line| line.contains("operation=\"custom_action\"")
                    && line.contains("status=\"failed\"")
                    && line.contains("custom tool failed")),
            "missing failed custom action log: {logged}"
        );
        assert!(
            !logged.contains("note body"),
            "log leaked file content: {logged}"
        );
    }

    #[test]
    fn read_only_refuses_forged_custom_action_requests_and_logs_them() {
        let _log_guard = lock_log_capture();
        let temp = tempfile::tempdir().expect("temp dir");
        let note = temp.path().join("note.txt");
        std::fs::write(&note, b"note body").expect("note");

        let mut app = app_listing(temp.path());
        app.set_read_only(true);
        let log = CapturedOperationLog::new();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(log.clone())
            .with_ansi(false)
            .without_time()
            .finish();
        let mut launcher = RecordingLauncher::default();

        tracing::subscriber::with_default(subscriber, || {
            let request = OpenRequest {
                kind: OpenKind::Custom,
                path: note.clone(),
                custom_action: Some("file-tool".to_owned()),
            };
            assert!(refuse_read_only_open(&mut app, &request));
            assert_eq!(
                app.notice(),
                Some("Read-only mode: running custom actions is disabled.")
            );
            if !refuse_read_only_open(&mut app, &request) {
                run_custom_action_request(&mut app, &request, &mut launcher);
            }
            assert!(launcher.custom_calls.is_empty());
        });

        let logged = log.contents();
        assert!(
            logged
                .lines()
                .any(|line| line.contains("operation=\"custom_action\"")
                    && line.contains("status=\"refused\"")),
            "missing refused custom action log: {logged}"
        );
    }

    #[test]
    fn read_only_refuses_forged_editor_and_run_requests_but_allows_system_open() {
        let _log_guard = lock_log_capture();
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().expect("temp dir");
        let note = temp.path().join("note.txt");
        let executable = temp.path().join("tool.sh");
        std::fs::write(&note, b"note body").expect("note");
        std::fs::write(&executable, b"#!/bin/sh\n").expect("executable");
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755))
            .expect("chmod executable");

        let mut app = app_listing(temp.path());
        let log = CapturedOperationLog::new();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(log.clone())
            .with_ansi(false)
            .without_time()
            .finish();
        let mut launcher = RecordingLauncher::default();

        tracing::subscriber::with_default(subscriber, || {
            select_entry(&mut app, "note.txt");
            app.handle_action(Action::Edit);
            let request = app.take_open_request().expect("forged editor request");
            assert_eq!(request.kind, OpenKind::Editor);
            app.set_read_only(true);
            assert!(refuse_read_only_open(&mut app, &request));
            assert_eq!(
                app.notice(),
                Some("Read-only mode: external editor is disabled.")
            );
            assert!(launcher.calls.is_empty());

            app.set_read_only(false);
            select_entry(&mut app, "tool.sh");
            app.handle_action(Action::Run);
            assert!(app.run_confirm_open());
            app.handle_confirm_input(FilterInput::Confirm);
            let request = app.take_open_request().expect("forged run request");
            assert_eq!(request.kind, OpenKind::Run);
            app.set_read_only(true);
            assert!(refuse_read_only_open(&mut app, &request));
            assert_eq!(
                app.notice(),
                Some("Read-only mode: running executables is disabled.")
            );
            assert!(launcher.calls.is_empty());

            // System MIME handoff remains allowed in read-only mode.
            select_entry(&mut app, "note.txt");
            app.handle_action(Action::Open);
            let request = app.take_open_request().expect("system open request");
            assert_eq!(request.kind, OpenKind::System);
            assert!(!refuse_read_only_open(&mut app, &request));
            run_system_open(&mut app, &request, &mut launcher);
            assert_eq!(launcher.calls, vec![("open_system", note.clone())]);
            assert!(app.notice().is_none());

            finish_open_request(&mut app, &request, Err("launcher unavailable".to_owned()));
            assert_eq!(app.notice(), Some("launcher unavailable"));
        });

        let logged = log.contents();
        assert!(
            logged
                .lines()
                .any(|line| line.contains("operation=\"edit\"")
                    && line.contains("status=\"refused\"")),
            "missing refused edit log: {logged}"
        );
        assert!(
            logged
                .lines()
                .any(|line| line.contains("operation=\"run\"")
                    && line.contains("status=\"refused\"")),
            "missing refused run log: {logged}"
        );
        assert!(
            logged
                .lines()
                .any(|line| line.contains("operation=\"open_system\"")
                    && line.contains("status=\"succeeded\"")),
            "missing successful system open log: {logged}"
        );
        assert!(
            logged
                .lines()
                .any(|line| line.contains("operation=\"open_system\"")
                    && line.contains("status=\"failed\"")),
            "missing failed system open log: {logged}"
        );
        assert!(
            !logged.contains("note body"),
            "log leaked file content: {logged}"
        );
    }

    #[test]
    fn forged_file_write_requests_are_refused_in_read_only_mode_and_logged() {
        let _log_guard = lock_log_capture();
        use std::os::unix::fs::MetadataExt;
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().expect("temp dir");
        let left = temp.path().join("left");
        let right = temp.path().join("right");
        std::fs::create_dir_all(&left).expect("left");
        std::fs::create_dir_all(&right).expect("right");
        let original = left.join("orig.txt");
        std::fs::write(&original, b"ORIGINAL_CONTENT").expect("original");
        std::fs::set_permissions(&original, std::fs::Permissions::from_mode(0o640))
            .expect("original mode");
        let metadata_before = std::fs::metadata(&original).expect("metadata");
        let uid_before = metadata_before.uid();
        let gid_before = metadata_before.gid();
        let backend = rcommander_fs_local::LocalBackend::new();

        let log = CapturedOperationLog::new();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(log.clone())
            .with_ansi(false)
            .without_time()
            .finish();

        tracing::subscriber::with_default(subscriber, || {
            // Create file.
            let mut app = app_with_two_panels(&left, &right, &backend);
            app.handle_action(Action::CreateFile);
            for character in "created.txt".chars() {
                app.handle_create_input(FilterInput::Char(character));
            }
            app.handle_create_input(FilterInput::Confirm);
            app.set_read_only(true);
            run_pending_create(&mut app, &backend);
            assert!(!left.join("created.txt").exists());
            let error = app
                .create_dialog()
                .and_then(CreateDialog::error)
                .expect("create file refusal");
            assert!(
                error.contains("read-only mode") && error.contains("file creation"),
                "error: {error}"
            );

            // Create directory.
            let mut app = app_with_two_panels(&left, &right, &backend);
            app.handle_action(Action::CreateDirectory);
            for character in "created-dir".chars() {
                app.handle_create_input(FilterInput::Char(character));
            }
            app.handle_create_input(FilterInput::Confirm);
            app.set_read_only(true);
            run_pending_create(&mut app, &backend);
            assert!(!left.join("created-dir").exists());
            let error = app
                .create_dialog()
                .and_then(CreateDialog::error)
                .expect("create directory refusal");
            assert!(
                error.contains("read-only mode") && error.contains("directory creation"),
                "error: {error}"
            );

            // Rename.
            let mut app = app_with_two_panels(&left, &right, &backend);
            select_entry(&mut app, "orig.txt");
            app.handle_action(Action::Rename);
            for character in "renamed.txt".chars() {
                app.handle_rename_input(FilterInput::Char(character));
            }
            app.handle_rename_input(FilterInput::Confirm);
            app.set_read_only(true);
            run_pending_rename(&mut app, &backend);
            assert!(original.exists());
            assert!(!left.join("renamed.txt").exists());
            let error = app
                .rename_dialog()
                .and_then(RenameDialog::error)
                .expect("rename refusal");
            assert!(
                error.contains("read-only mode") && error.contains("renaming"),
                "error: {error}"
            );

            // Copy.
            let mut app = app_with_two_panels(&left, &right, &backend);
            select_entry(&mut app, "orig.txt");
            app.handle_action(Action::Copy);
            for character in "copied.txt".chars() {
                app.handle_copy_input(FilterInput::Char(character));
            }
            app.handle_copy_input(FilterInput::Confirm);
            app.set_read_only(true);
            run_pending_copy(&mut app, &backend);
            assert!(original.exists());
            assert!(!left.join("copied.txt").exists());
            let error = app
                .copy_dialog()
                .and_then(CopyDialog::error)
                .expect("copy refusal");
            assert!(
                error.contains("read-only mode") && error.contains("copying"),
                "error: {error}"
            );

            // Move.
            let mut app = app_with_two_panels(&left, &right, &backend);
            select_entry(&mut app, "orig.txt");
            app.handle_action(Action::Move);
            app.set_read_only(true);
            run_pending_move(&mut app, &backend);
            assert!(original.exists());
            assert!(!right.join("orig.txt").exists());
            assert!(
                app.notice().is_some_and(|notice| {
                    notice.contains("read-only mode") && notice.contains("moving")
                }),
                "notice: {:?}",
                app.notice()
            );

            // Delete.
            let mut app = app_with_two_panels(&left, &right, &backend);
            select_entry(&mut app, "orig.txt");
            app.handle_action(Action::Delete);
            app.handle_delete_input(FilterInput::Confirm);
            app.set_read_only(true);
            run_pending_delete(&mut app, &backend);
            assert!(original.exists());
            assert!(
                app.notice().is_some_and(|notice| {
                    notice.contains("Deletion stopped")
                        && notice.contains("read-only mode: deleting is disabled")
                }),
                "notice: {:?}",
                app.notice()
            );

            // Symbolic link.
            let mut app = app_with_two_panels(&left, &right, &backend);
            app.handle_action(Action::Symlink);
            type_link_text(&mut app, "orig.txt");
            app.handle_link_input(LinkInput::NextField);
            type_link_text(&mut app, "symbolic.txt");
            app.handle_link_input(LinkInput::Confirm);
            app.set_read_only(true);
            run_pending_link(&mut app, &backend);
            assert!(std::fs::symlink_metadata(left.join("symbolic.txt")).is_err());
            let error = app
                .link_dialog()
                .and_then(LinkDialog::error)
                .expect("symbolic link refusal");
            assert!(
                error.contains("read-only mode") && error.contains("symbolic link creation"),
                "error: {error}"
            );

            // Hard link.
            let mut app = app_with_two_panels(&left, &right, &backend);
            select_entry(&mut app, "orig.txt");
            app.handle_action(Action::Hardlink);
            type_link_text(&mut app, "hard.txt");
            app.handle_link_input(LinkInput::Confirm);
            app.set_read_only(true);
            run_pending_link(&mut app, &backend);
            assert!(!left.join("hard.txt").exists());
            let error = app
                .link_dialog()
                .and_then(LinkDialog::error)
                .expect("hard link refusal");
            assert!(
                error.contains("read-only mode") && error.contains("hard link creation"),
                "error: {error}"
            );

            // Chmod.
            let mut app = app_with_two_panels(&left, &right, &backend);
            select_entry(&mut app, "orig.txt");
            app.handle_action(Action::Chmod);
            for character in "0600".chars() {
                app.handle_permission_input(PermissionInput::Char(character));
            }
            app.handle_permission_input(PermissionInput::Confirm);
            app.set_read_only(true);
            run_pending_permission(&mut app, &backend);
            assert_eq!(
                std::fs::metadata(&original)
                    .expect("metadata")
                    .permissions()
                    .mode()
                    & 0o7777,
                0o640
            );
            let error = app
                .permission_dialog()
                .and_then(PermissionDialog::error)
                .expect("chmod refusal");
            assert!(
                error.contains("read-only mode") && error.contains("changing permissions"),
                "error: {error}"
            );

            // Chown.
            let mut app = app_with_two_panels(&left, &right, &backend);
            select_entry(&mut app, "orig.txt");
            app.handle_action(Action::Chown);
            for character in "0".chars() {
                app.handle_permission_input(PermissionInput::Char(character));
            }
            app.handle_permission_input(PermissionInput::NextField);
            for character in "1234".chars() {
                app.handle_permission_input(PermissionInput::Char(character));
            }
            app.handle_permission_input(PermissionInput::Confirm);
            app.set_read_only(true);
            run_pending_permission(&mut app, &backend);
            let metadata_after = std::fs::metadata(&original).expect("metadata");
            assert_eq!(metadata_after.uid(), uid_before);
            assert_eq!(metadata_after.gid(), gid_before);
            let error = app
                .permission_dialog()
                .and_then(PermissionDialog::error)
                .expect("chown refusal");
            assert!(
                error.contains("read-only mode") && error.contains("changing ownership"),
                "error: {error}"
            );
        });

        let logged = log.contents();
        for operation in [
            "create_file",
            "create_directory",
            "rename",
            "copy",
            "move",
            "delete",
            "symlink",
            "hardlink",
            "chmod",
            "chown",
        ] {
            assert!(
                logged
                    .lines()
                    .any(|line| line.contains(&format!("operation=\"{operation}\""))
                        && line.contains("status=\"refused\"")),
                "missing refused {operation} log: {logged}"
            );
        }
        assert_eq!(
            logged.matches("status=\"refused\"").count(),
            10,
            "every refused file write must be logged exactly once: {logged}"
        );
        assert!(
            !logged.contains("ORIGINAL_CONTENT"),
            "log leaked file content: {logged}"
        );
        assert_eq!(
            std::fs::read(&original).expect("original kept"),
            b"ORIGINAL_CONTENT"
        );
    }

    #[test]
    fn forged_batch_rename_and_undo_are_refused_in_read_only_mode() {
        let _log_guard = lock_log_capture();
        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("a.txt");
        std::fs::write(&source, b"batch body").expect("source");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_listing(temp.path());
        select_entry(&mut app, "a.txt");
        app.handle_action(Action::BatchRename);
        batch_add_rule(&mut app, 0, Some("x_"));
        app.handle_batch_rename_input(BatchRenameInput::Confirm);

        let log = CapturedOperationLog::new();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(log.clone())
            .with_ansi(false)
            .without_time()
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            app.set_read_only(true);
            run_pending_batch_rename(&mut app, &backend);
        });
        assert_eq!(
            app.notice(),
            Some("Read-only mode: batch renaming is disabled.")
        );
        assert!(source.exists());
        assert!(!temp.path().join("x_a.txt").exists());
        let logged = log.contents();
        assert!(
            logged
                .lines()
                .any(|line| line.contains("operation=\"batch_rename\"")
                    && line.contains("status=\"refused\"")),
            "missing refused batch_rename log: {logged}"
        );
        assert_eq!(logged.matches("status=\"refused\"").count(), 1);

        // Undo refuses a forged request without touching the renamed batch.
        let undo_temp = tempfile::tempdir().expect("undo temp dir");
        let undo_source = undo_temp.path().join("a.txt");
        std::fs::write(&undo_source, b"undo body").expect("undo source");
        let mut undo_app = app_listing(undo_temp.path());
        select_entry(&mut undo_app, "a.txt");
        undo_app.handle_action(Action::BatchRename);
        batch_add_rule(&mut undo_app, 0, Some("x_"));
        undo_app.handle_batch_rename_input(BatchRenameInput::Confirm);
        run_pending_batch_rename(&mut undo_app, &backend);
        assert!(undo_temp.path().join("x_a.txt").exists());
        undo_app.handle_action(Action::Undo);

        let undo_log = CapturedOperationLog::new();
        let undo_subscriber = tracing_subscriber::fmt()
            .with_writer(undo_log.clone())
            .with_ansi(false)
            .without_time()
            .finish();
        tracing::subscriber::with_default(undo_subscriber, || {
            undo_app.set_read_only(true);
            run_pending_undo(&mut undo_app, &backend);
        });
        assert!(
            undo_app.notice().is_some_and(|notice| {
                notice.contains("Undo refused")
                    && notice.contains("read-only mode: undo is disabled")
            }),
            "notice: {:?}",
            undo_app.notice()
        );
        assert!(!undo_source.exists());
        assert_eq!(
            std::fs::read(undo_temp.path().join("x_a.txt")).expect("renamed kept"),
            b"undo body"
        );
        let undo_logged = undo_log.contents();
        assert!(
            undo_logged
                .lines()
                .any(|line| line.contains("operation=\"batch_undo\"")
                    && line.contains("status=\"refused\"")),
            "missing refused batch_undo log: {undo_logged}"
        );
        assert_eq!(undo_logged.matches("status=\"refused\"").count(), 1);
    }

    #[test]
    fn forged_archive_writes_are_refused_in_read_only_mode_and_test_remains_allowed() {
        let _log_guard = lock_log_capture();
        use rcommander_archive::{CreationOptions, create_zip_archive};

        let temp = tempfile::tempdir().expect("temp dir");
        let source = temp.path().join("source");
        let left = temp.path().join("left");
        let right = temp.path().join("right");
        std::fs::create_dir_all(&source).expect("source");
        std::fs::create_dir_all(&left).expect("left");
        std::fs::create_dir_all(&right).expect("right");
        std::fs::write(source.join("inside.txt"), b"ARCHIVE_SECRET_BODY").expect("inside");
        let archive = left.join("sample.zip");
        create_zip_archive(&source, &archive, &CreationOptions::default()).expect("archive");
        let extra = left.join("extra.txt");
        std::fs::write(&extra, b"EXTRA_SECRET_BODY").expect("extra");
        let original_archive = std::fs::read(&archive).expect("archive bytes");
        let backend = rcommander_fs_local::LocalBackend::new();

        let log = CapturedOperationLog::new();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(log.clone())
            .with_ansi(false)
            .without_time()
            .finish();
        let mut app = app_with_two_panels(&left, &right, &backend);
        let mut archive_results = None;

        tracing::subscriber::with_default(subscriber, || {
            // Extraction.
            select_entry(&mut app, "sample.zip");
            app.handle_action(Action::ExtractArchive);
            app.set_read_only(true);
            run_pending_archive(&mut app, &mut archive_results);
            assert!(archive_results.is_none());
            assert_eq!(
                app.notice(),
                Some("Read-only mode: archive writes are disabled.")
            );
            assert!(!right.join("inside.txt").exists());

            // Creation.
            app.set_read_only(false);
            app.handle_action(Action::CreateArchive);
            app.set_read_only(true);
            run_pending_archive(&mut app, &mut archive_results);
            assert!(archive_results.is_none());
            assert_eq!(
                app.notice(),
                Some("Read-only mode: archive writes are disabled.")
            );
            assert!(!right.join("left.zip").exists());

            // Adding to an existing archive.
            app.set_read_only(false);
            select_entry(&mut app, "extra.txt");
            app.panel_mut(PanelId::Left).toggle_mark(true);
            select_entry(&mut app, "sample.zip");
            app.handle_action(Action::AddToArchive);
            app.set_read_only(true);
            run_pending_archive(&mut app, &mut archive_results);
            assert!(archive_results.is_none());
            assert_eq!(
                app.notice(),
                Some("Read-only mode: archive writes are disabled.")
            );
            assert_eq!(
                std::fs::read(&archive).expect("archive unchanged"),
                original_archive
            );

            // Integrity test remains allowed in read-only mode.
            select_entry(&mut app, "sample.zip");
            app.handle_action(Action::TestArchive);
            run_pending_archive(&mut app, &mut archive_results);
            assert!(archive_results.is_some());
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while archive_results.is_some() {
                poll_archive_results(&mut app, &mut archive_results);
                if archive_results.is_some() {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "archive integrity test did not finish"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            }
            assert!(
                app.notice()
                    .is_some_and(|notice| notice.contains("Archive OK")),
                "notice: {:?}",
                app.notice()
            );
        });

        let logged = log.contents();
        for operation in ["archive_extract", "archive_create", "archive_add"] {
            assert!(
                logged
                    .lines()
                    .any(|line| line.contains(&format!("operation=\"{operation}\""))
                        && line.contains("status=\"refused\"")),
                "missing refused {operation} log: {logged}"
            );
        }
        assert_eq!(
            logged.matches("status=\"refused\"").count(),
            3,
            "all refused archive writes must be logged: {logged}"
        );
        // Successful integrity-test logging runs on the archive worker
        // thread and is covered synchronously in archive_worker tests.
        for secret in ["ARCHIVE_SECRET_BODY", "EXTRA_SECRET_BODY"] {
            assert!(!logged.contains(secret), "log leaked {secret}: {logged}");
        }
    }

    #[test]
    fn forged_sync_plan_and_apply_requests_are_refused_in_read_only_mode() {
        let _log_guard = lock_log_capture();
        let temp = tempfile::tempdir().expect("temp dir");
        let left = temp.path().join("left");
        let right = temp.path().join("right");
        std::fs::create_dir_all(&left).expect("left");
        std::fs::create_dir_all(&right).expect("right");
        std::fs::write(left.join("from-left.txt"), b"sync payload").expect("source file");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_with_two_panels(&left, &right, &backend);
        app.handle_action(Action::SynchronizeDirectories);

        let log = CapturedOperationLog::new();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(log.clone())
            .with_ansi(false)
            .without_time()
            .finish();
        let mut plan_results: Option<Receiver<std::result::Result<SyncPlan, String>>> = None;
        let mut apply_results: Option<Receiver<SyncExecutionOutcome>> = None;

        tracing::subscriber::with_default(subscriber, || {
            app.set_read_only(true);
            run_pending_sync_plan(&mut app, &mut plan_results);
            assert!(plan_results.is_none());
            assert_eq!(
                app.notice(),
                Some("Read-only mode: directory synchronization is disabled.")
            );
            assert!(!right.join("from-left.txt").exists());
            assert_eq!(
                std::fs::read(left.join("from-left.txt")).expect("source kept"),
                b"sync payload"
            );

            // Prepare an applicable plan and confirmed apply while writable,
            // then toggle read-only before the event loop consumes it.
            app.set_read_only(false);
            app.handle_action(Action::SynchronizeDirectories);
            let request = app.take_sync_plan_request().expect("sync plan request");
            let plan = crate::sync_worker::build_sync_plan(&request).expect("sync plan");
            app.apply_sync_plan_result(Ok(plan));
            app.handle_sync_input(FilterInput::Confirm);
            app.set_read_only(true);
            run_pending_sync_apply(&mut app, &backend, &mut apply_results);
            assert!(apply_results.is_none());
            assert_eq!(
                app.notice(),
                Some("Read-only mode: directory synchronization is disabled.")
            );
            assert!(!right.join("from-left.txt").exists());
            assert_eq!(
                std::fs::read(left.join("from-left.txt")).expect("source kept"),
                b"sync payload"
            );
        });

        let logged = log.contents();
        assert!(
            logged
                .lines()
                .any(|line| line.contains("operation=\"sync_plan\"")
                    && line.contains("status=\"refused\"")),
            "missing refused sync_plan log: {logged}"
        );
        assert!(
            logged
                .lines()
                .any(|line| line.contains("operation=\"sync_apply\"")
                    && line.contains("status=\"refused\"")),
            "missing refused sync_apply log: {logged}"
        );
        assert!(logged.contains(&left.join("from-left.txt").display().to_string()));
    }

    #[test]
    fn forged_transfer_requests_are_refused_in_read_only_mode_without_starting_workers() {
        let _log_guard = lock_log_capture();
        let temp = tempfile::tempdir().expect("temp dir");
        let left = temp.path().join("left");
        let right = temp.path().join("right");
        std::fs::create_dir_all(&left).expect("left");
        std::fs::create_dir_all(&right).expect("right");
        std::fs::write(left.join("payload.txt"), b"TRANSFER_SECRET_BODY").expect("payload");
        let backend = rcommander_fs_local::LocalBackend::new();
        let mut app = app_with_two_panels(&left, &right, &backend);
        let router = PanelBackends::new(Arc::new(rcommander_fs_local::LocalBackend::new()));
        select_entry(&mut app, "payload.txt");
        app.handle_action(Action::CopyToOtherPanel);

        let log = CapturedOperationLog::new();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(log.clone())
            .with_ansi(false)
            .without_time()
            .finish();

        tracing::subscriber::with_default(subscriber, || {
            app.set_read_only(true);
            run_pending_copy_to_other(&mut app, &router);
            assert_eq!(app.notice(), Some("Read-only mode: copying is disabled."));
            assert_eq!(app.pending_transfer_count(), 0);
            assert!(!right.join("payload.txt").exists());

            // A task queued while writable must not be submitted after the
            // toggle to read-only.
            app.set_read_only(false);
            app.handle_action(Action::CopyToOtherPanel);
            run_pending_copy_to_other(&mut app, &router);
            assert_eq!(app.pending_transfer_count(), 1);
            app.set_read_only(true);
            let queue = TransferQueue::new().expect("transfer queue");
            run_pending_transfers(&mut app, &queue);
            assert_eq!(app.pending_transfer_count(), 0);
            assert_eq!(
                app.notice(),
                Some("Read-only mode: file transfers are disabled.")
            );
            assert!(app.transfer().is_none());
            assert!(!right.join("payload.txt").exists());
            assert!(matches!(queue.try_recv(), Err(TryRecvError::Empty)));

            // The single-worker test helper applies the same guard.
            app.set_read_only(false);
            app.handle_action(Action::CopyToOtherPanel);
            run_pending_copy_to_other(&mut app, &router);
            assert_eq!(app.pending_transfer_count(), 1);
            app.set_read_only(true);
            let mut handle: Option<TransferHandle> = None;
            run_pending_transfer(&mut app, &mut handle);
            assert!(handle.is_none());
            assert_eq!(app.pending_transfer_count(), 0);
            assert_eq!(
                app.notice(),
                Some("Read-only mode: file transfers are disabled.")
            );
            assert!(!right.join("payload.txt").exists());
        });

        let logged = log.contents();
        assert_eq!(
            logged.matches("status=\"refused\"").count(),
            3,
            "copy-to-other, queued and single transfer refusals must be logged: {logged}"
        );
        assert_eq!(
            logged.matches("operation=\"copy\"").count(),
            1,
            "missing refused copy_to_other log: {logged}"
        );
        assert_eq!(
            logged.matches("operation=\"transfer\"").count(),
            2,
            "queued and single transfer refusals must be logged: {logged}"
        );
        assert!(
            !logged.contains("TRANSFER_SECRET_BODY"),
            "log leaked file content: {logged}"
        );
    }

    #[test]
    fn command_requests_run_the_launcher_and_log_program_shell_and_error_outcomes() {
        let _log_guard = lock_log_capture();
        let temp = tempfile::tempdir().expect("temp dir");
        let mut app = app_listing(temp.path());
        let log = CapturedOperationLog::new();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(log.clone())
            .with_ansi(false)
            .without_time()
            .finish();
        let mut launcher = RecordingLauncher::default();
        let raw = OsString::from_vec(b"arg-\xff".to_vec());

        tracing::subscriber::with_default(subscriber, || {
            let program = CommandRequest {
                kind: CommandRequestKind::Program {
                    program: OsString::from("printf"),
                    arguments: vec![OsString::from("a b"), raw.clone()],
                },
                working_directory: Some(temp.path().to_path_buf()),
            };
            execute_command_request(&mut app, &program, &mut launcher);
            assert_eq!(
                launcher.command_calls,
                vec![(
                    OsString::from("printf"),
                    vec![OsString::from("a b"), raw],
                    Some(temp.path().to_path_buf())
                )]
            );
            assert!(app.notice().is_none());

            launcher.command_error = Some("program failed".to_owned());
            let shell = CommandRequest {
                kind: CommandRequestKind::Shell {
                    script: OsString::from("echo hi"),
                },
                working_directory: Some(temp.path().to_path_buf()),
            };
            execute_command_request(&mut app, &shell, &mut launcher);
            assert_eq!(
                launcher.shell_calls,
                vec![(OsString::from("echo hi"), Some(temp.path().to_path_buf()))]
            );
            assert_eq!(app.notice(), Some("program failed"));
        });

        let logged = log.contents();
        assert!(
            logged.lines().any(|line| {
                line.contains("operation=\"command_line\"") && line.contains("status=\"succeeded\"")
            }),
            "missing successful command log: {logged}"
        );
        assert!(
            logged.lines().any(|line| {
                line.contains("operation=\"shell\"")
                    && line.contains("status=\"failed\"")
                    && line.contains("program failed")
            }),
            "missing failed shell log: {logged}"
        );
    }

    #[test]
    fn read_only_refuses_forged_command_requests_and_logs_them() {
        let _log_guard = lock_log_capture();
        let temp = tempfile::tempdir().expect("temp dir");
        let mut app = app_listing(temp.path());
        app.set_read_only(true);
        let log = CapturedOperationLog::new();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(log.clone())
            .with_ansi(false)
            .without_time()
            .finish();
        let mut launcher = RecordingLauncher::default();

        tracing::subscriber::with_default(subscriber, || {
            let program = CommandRequest {
                kind: CommandRequestKind::Program {
                    program: OsString::from("echo"),
                    arguments: vec![OsString::from("hi")],
                },
                working_directory: None,
            };
            execute_command_request(&mut app, &program, &mut launcher);
            assert!(
                app.notice()
                    .is_some_and(|notice| notice.contains(READ_ONLY_WARNING))
            );

            let shell = CommandRequest {
                kind: CommandRequestKind::Shell {
                    script: OsString::from("echo hi"),
                },
                working_directory: None,
            };
            execute_command_request(&mut app, &shell, &mut launcher);
            assert!(launcher.command_calls.is_empty());
            assert!(launcher.shell_calls.is_empty());
        });

        let logged = log.contents();
        assert_eq!(
            logged.matches("status=\"refused\"").count(),
            2,
            "both refused requests must be logged: {logged}"
        );
        assert!(
            logged.lines().any(|line| {
                line.contains("operation=\"command_line\"") && line.contains("status=\"refused\"")
            }),
            "missing refused command log: {logged}"
        );
        assert!(
            logged.lines().any(|line| {
                line.contains("operation=\"shell\"") && line.contains("status=\"refused\"")
            }),
            "missing refused shell log: {logged}"
        );
    }
    #[test]
    fn shell_requests_launch_log_and_report_errors_and_read_only_refusal() {
        let _log_guard = lock_log_capture();
        let temp = tempfile::tempdir().expect("temp dir");
        let mut app = app_listing(temp.path());
        let log = CapturedOperationLog::new();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(log.clone())
            .with_ansi(false)
            .without_time()
            .finish();
        let mut launcher = RecordingLauncher::default();

        tracing::subscriber::with_default(subscriber, || {
            let shell = ShellRequest {
                kind: ShellKind::Default,
                working_directory: temp.path().to_path_buf(),
            };
            execute_shell_request(&mut app, &shell, &mut launcher);
            assert_eq!(
                launcher.interactive_shell_calls,
                vec![(ShellKind::Default, temp.path().to_path_buf())]
            );
            assert!(app.notice().is_none());

            launcher.interactive_shell_error =
                Some("cannot start 'bash': No such file or directory".to_owned());
            let bash = ShellRequest {
                kind: ShellKind::Bash,
                working_directory: temp.path().to_path_buf(),
            };
            execute_shell_request(&mut app, &bash, &mut launcher);
            assert_eq!(
                app.notice(),
                Some("cannot start 'bash': No such file or directory")
            );
            assert_eq!(
                launcher.interactive_shell_calls.len(),
                2,
                "the failing request still reached the launcher"
            );

            app.set_read_only(true);
            let terminal = ShellRequest {
                kind: ShellKind::Terminal,
                working_directory: temp.path().to_path_buf(),
            };
            execute_shell_request(&mut app, &terminal, &mut launcher);
            assert_eq!(
                launcher.interactive_shell_calls.len(),
                2,
                "read-only must refuse before launching"
            );
            let notice = app.notice().expect("read-only notice");
            assert!(notice.contains("Read-only mode"), "notice: {notice}");
            assert!(notice.contains(READ_ONLY_WARNING), "notice: {notice}");
        });

        let logged = log.contents();
        assert!(
            logged.lines().any(|line| {
                line.contains("operation=\"shell\"") && line.contains("status=\"succeeded\"")
            }),
            "missing successful shell log: {logged}"
        );
        assert!(
            logged.lines().any(|line| {
                line.contains("operation=\"shell\"")
                    && line.contains("status=\"failed\"")
                    && line.contains("cannot start 'bash'")
            }),
            "missing failed shell log: {logged}"
        );
        assert!(
            logged.lines().any(|line| {
                line.contains("operation=\"shell\"") && line.contains("status=\"refused\"")
            }),
            "missing refused shell log: {logged}"
        );
    }

    #[test]
    fn pty_shell_launch_releases_and_restores_terminal_on_success_and_error() {
        use std::os::unix::ffi::OsStrExt;
        use std::process::{Command, Stdio};

        let master = rustix::pty::openpt(
            rustix::pty::OpenptFlags::RDWR
                | rustix::pty::OpenptFlags::NOCTTY
                | rustix::pty::OpenptFlags::CLOEXEC,
        )
        .expect("open pty master");
        rustix::pty::grantpt(&master).expect("grant pty");
        rustix::pty::unlockpt(&master).expect("unlock pty");
        let slave_name = rustix::pty::ptsname(&master, Vec::new()).expect("pty slave name");
        let slave_path = PathBuf::from(OsStr::from_bytes(slave_name.as_bytes()));
        let slave = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&slave_path)
            .expect("open pty slave");
        rustix::termios::tcsetwinsize(
            &slave,
            rustix::termios::Winsize {
                ws_row: 24,
                ws_col: 80,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
        )
        .expect("set pty size");

        let work = tempfile::tempdir().expect("temp dir");
        let child_stdin = slave.try_clone().expect("clone slave for stdin");
        let child_stdout = slave.try_clone().expect("clone slave for stdout");
        let child = Command::new(std::env::current_exe().expect("test executable"))
            .arg("--nocapture")
            .arg("--exact")
            .arg("pty_shell_launch_restores_terminal_helper")
            .env("RCOMMANDER_PTY_SHELL_HELPER", "1")
            .env("RCOMMANDER_PTY_SHELL_WORKDIR", work.path())
            .stdin(Stdio::from(child_stdin))
            .stdout(Stdio::from(child_stdout))
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn pty helper");
        drop(slave);
        let output = child.wait_with_output().expect("wait for pty helper");
        assert!(
            output.status.success(),
            "pty helper failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn pty_shell_launch_restores_terminal_helper() {
        if std::env::var_os("RCOMMANDER_PTY_SHELL_HELPER").is_none() {
            return;
        }
        use rustix::termios::{LocalModes, tcgetattr};

        let work = PathBuf::from(
            std::env::var_os("RCOMMANDER_PTY_SHELL_WORKDIR").expect("helper work directory"),
        );
        let initial = tcgetattr(std::io::stdin()).expect("initial pty termios");
        assert!(initial.local_modes.contains(LocalModes::ICANON));
        assert!(initial.local_modes.contains(LocalModes::ECHO));

        let mut app = app_listing(&work);
        let mut terminal = ratatui::try_init().expect("initialize pty TUI");
        let raw = tcgetattr(std::io::stdin()).expect("raw pty termios");
        assert!(!raw.local_modes.contains(LocalModes::ICANON));
        assert!(!raw.local_modes.contains(LocalModes::ECHO));

        struct ProbeLauncher {
            calls: Vec<(ShellKind, PathBuf)>,
            fail: bool,
        }

        impl FileLauncher for ProbeLauncher {
            fn open_system(&mut self, _: &std::path::Path) -> Result<(), String> {
                Err("unexpected open".to_owned())
            }

            fn open_editor(&mut self, _: &std::path::Path) -> Result<(), String> {
                Err("unexpected edit".to_owned())
            }

            fn run_executable(&mut self, _: &std::path::Path) -> Result<(), String> {
                Err("unexpected run".to_owned())
            }

            fn run_custom_action(&mut self, _: &str, _: &std::path::Path) -> Result<(), String> {
                Err("unexpected custom action".to_owned())
            }

            fn run_command(
                &mut self,
                _: &OsStr,
                _: &[OsString],
                _: Option<&std::path::Path>,
            ) -> Result<(), String> {
                Err("unexpected command".to_owned())
            }

            fn run_shell_command(
                &mut self,
                _: &OsStr,
                _: Option<&std::path::Path>,
            ) -> Result<(), String> {
                Err("unexpected shell command".to_owned())
            }

            fn launch_shell(
                &mut self,
                kind: ShellKind,
                working_directory: &std::path::Path,
            ) -> Result<(), String> {
                let released = tcgetattr(std::io::stdin()).expect("released pty termios");
                assert!(
                    released.local_modes.contains(LocalModes::ICANON)
                        && released.local_modes.contains(LocalModes::ECHO),
                    "terminal must be restored before the external program runs"
                );
                self.calls.push((kind, working_directory.to_path_buf()));
                if self.fail {
                    Err("cannot start 'missing-terminal': No such file or directory".to_owned())
                } else {
                    Ok(())
                }
            }
        }

        let mut probe = ProbeLauncher {
            calls: Vec::new(),
            fail: false,
        };
        app.handle_action(rcommander_config::Action::Shell);
        run_pending_shell(&mut app, &mut terminal, &mut probe).expect("successful shell request");
        assert_eq!(
            probe.calls,
            vec![(ShellKind::Default, work.clone())],
            "shell receives the exact active directory"
        );
        assert!(app.notice().is_none());
        let after_success = tcgetattr(std::io::stdin()).expect("restored raw termios");
        assert!(!after_success.local_modes.contains(LocalModes::ICANON));
        assert!(!after_success.local_modes.contains(LocalModes::ECHO));

        probe.fail = true;
        app.handle_action(rcommander_config::Action::OpenTerminal);
        run_pending_shell(&mut app, &mut terminal, &mut probe).expect("failing shell request");
        assert_eq!(
            probe.calls,
            vec![
                (ShellKind::Default, work.clone()),
                (ShellKind::Terminal, work.clone())
            ]
        );
        assert_eq!(
            app.notice(),
            Some("cannot start 'missing-terminal': No such file or directory")
        );
        let after_failure = tcgetattr(std::io::stdin()).expect("raw termios after failure");
        assert!(!after_failure.local_modes.contains(LocalModes::ICANON));
        assert!(!after_failure.local_modes.contains(LocalModes::ECHO));

        ratatui::restore();
        let final_mode = tcgetattr(std::io::stdin()).expect("final pty termios");
        assert!(final_mode.local_modes.contains(LocalModes::ICANON));
        assert!(final_mode.local_modes.contains(LocalModes::ECHO));
    }
}
