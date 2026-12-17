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
//! directories and empty files, renaming, copying and moving. Remaining file
//! mutations and dialogs arrive later.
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
use rcommander_core::{CoreError, FileBackend};
use thiserror::Error;

pub mod app;
pub mod columns;
pub mod config_dialog;
pub mod confirm_dialog;
pub mod copy_dialog;
pub mod create_dialog;
pub mod geometry;
pub mod history;
pub mod info;
pub mod input;
pub mod palette;
pub mod panel;
pub mod rename_dialog;
pub mod selection;
pub mod theme;
pub mod ui;

pub use app::{
    App, CopyRequest, CreateRequest, FavoriteDirectory, MoveRequest, RenameRequest, ShellOptions,
};
pub use config_dialog::{ChangeDirection, ConfigDialog, ConfigField, ConfigRow};
pub use confirm_dialog::ConfirmDialog;
pub use copy_dialog::CopyDialog;
pub use create_dialog::{CreateDialog, CreateKind};
pub use history::DirectoryHistory;
pub use info::FileInfo;
pub use input::{ConfigDialogInput, FilterInput, PaletteInput, PointerEvent, PointerKind};
pub use palette::{CommandItem, CommandPalette, ContextMenu};
pub use panel::{Motion, Panel, PanelEntry, PanelId};
pub use rename_dialog::RenameDialog;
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
        run_pending_rename(&mut app, backend);
        run_pending_copy(&mut app, backend);
        run_pending_move(&mut app, backend);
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

/// Performs a validated rename request and reports the result back.
fn run_pending_rename(app: &mut App, backend: &dyn FileBackend) {
    let Some(request) = app.take_rename_request() else {
        return;
    };

    let result = backend.rename(&request.source, &request.new_name, request.replace);
    app.finish_rename(&request, result);
}

/// Performs a validated copy request and reports the result back.
fn run_pending_copy(app: &mut App, backend: &dyn FileBackend) {
    let Some(request) = app.take_copy_request() else {
        return;
    };

    let result = match request.source.parent() {
        Some(parent) => backend.copy(&request.source, parent, &request.new_name, request.replace),
        None => Err(CoreError::Refused {
            reason: "the source has no parent directory".to_owned(),
        }),
    };
    app.finish_copy(&request, result);
}

/// Performs a validated move request and reports the result back.
fn run_pending_move(app: &mut App, backend: &dyn FileBackend) {
    let Some(request) = app.take_move_request() else {
        return;
    };

    let result = backend.move_entry(
        &request.source,
        &request.destination,
        &request.name,
        request.replace,
    );
    app.finish_move(&request, result);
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
}
