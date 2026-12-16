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
//! `FileBackend`, `Enter` navigation, mask/regex selection and safe creation
//! of directories and empty files. File mutations beyond creation and the
//! remaining dialogs arrive later.
//!
//! The interface is only started when standard output is a terminal; when the
//! binary is piped or captured, no escape sequences are written and the
//! caller can print an honest notice instead. See ADR-016, ADR-017 and
//! ADR-024.

use std::io::IsTerminal;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers,
};
use ratatui::crossterm::execute;
use ratatui::layout::Rect;
use rcommander_config::Keymap;
use rcommander_core::FileBackend;
use thiserror::Error;

pub mod app;
pub mod columns;
pub mod config_dialog;
pub mod create_dialog;
pub mod confirm_dialog;
pub mod rename_dialog;
pub mod geometry;
pub mod history;
pub mod info;
pub mod input;
pub mod palette;
pub mod panel;
pub mod selection;
pub mod theme;
pub mod ui;

pub use app::{App, CreateRequest, FavoriteDirectory, ShellOptions};
pub use config_dialog::{ChangeDirection, ConfigDialog, ConfigField, ConfigRow};
pub use create_dialog::{CreateDialog, CreateKind};
pub use confirm_dialog::ConfirmDialog;
pub use rename_dialog::RenameDialog;
pub use history::DirectoryHistory;
pub use info::FileInfo;
pub use input::{ConfigDialogInput, FilterInput, PaletteInput, PointerEvent, PointerKind};
pub use palette::{CommandItem, CommandPalette, ContextMenu};
pub use panel::{Motion, Panel, PanelEntry, PanelId};
pub use selection::{Matcher, SelectionDialog, SelectionMode};
pub use theme::{EntryKind, Theme};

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

/// Runs the interactive interface until the user quits.
///
/// The terminal is restored on normal return, on I/O errors and through the
/// panic hook installed by `ratatui::try_init`. Mouse capture is disabled on
/// every exit path as well.
pub fn run(
    keymap: Keymap,
    theme: Theme,
    options: ShellOptions,
    backend: &dyn FileBackend,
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

    let result = event_loop(&mut terminal, &keymap, theme, options, backend);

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
    backend: &dyn FileBackend,
) -> Result<(), TuiError> {
    let mut app = App::with_options(options);

    match std::env::current_dir() {
        Ok(directory) => app.start_both(&directory),
        Err(error) => app.set_notice(format!("Current directory is unavailable: {error}")),
    }

    loop {
        run_pending_create(&mut app, backend);
        load_pending_listings(&mut app, backend);
        app.set_viewport(viewport(terminal)?);
        terminal.draw(|frame| ui::render(frame, &app, theme))?;

        if app.is_quitting() {
            return Ok(());
        }

        match event::read()? {
            Event::Key(key) => {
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

                if app.palette_open() {
                    if let Some(input) = input::palette_input(key) {
                        app.handle_palette_input(input);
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

                if let Some(chord) = input::chord_for(key) {
                    if let Some(action) = keymap.action_for(&chord) {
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

/// Performs a validated creation request and reports the result back.
///
/// The dialog stays open until the backend answers, so an existing target or
/// a permission error is shown inside the dialog and nothing is created.
fn run_pending_create(app: &mut App, backend: &dyn FileBackend) {
    let Some(request) = app.take_create_request() else {
        return;
    };

    let result = match request.kind {
        CreateKind::Directory => backend.create_dir(&request.directory, &request.name),
        CreateKind::File => backend.create_file(&request.directory, &request.name),
    };
    app.finish_create(&request, result);
}

/// Loads directories requested by the application state.
///
/// Directory reads are local and short in stage 2. Long transfers belong to
/// the operation queue in stage 7; until then the event loop must not hold a
/// pending request across an event.
fn load_pending_listings(app: &mut App, backend: &dyn FileBackend) {
    for (id, directory) in app.take_listing_requests() {
        match backend.list(&directory) {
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
mod tests {
    use super::*;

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
}
