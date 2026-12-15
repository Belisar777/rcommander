//! Terminal user interface for rcommander.
//!
//! Stage 1 provides the two-panel shell (features 001, 002, 010 and 022):
//! terminal initialization with guaranteed restoration, a pure render function,
//! terminal-derived colors honoring `NO_COLOR`, and keymap-driven panel
//! switching. Directory listings, navigation and file operations arrive in
//! later stages.
//!
//! The interface is only started when standard output is a terminal; when the
//! binary is piped or captured, no escape sequences are written and the
//! caller can print an honest notice instead. See ADR-016.

use std::io::IsTerminal;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use rcommander_config::Keymap;
use thiserror::Error;

pub mod app;
pub mod input;
pub mod panel;
pub mod theme;
pub mod ui;

pub use app::App;
pub use panel::{Panel, PanelEntry, PanelId};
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
/// panic hook installed by `ratatui::try_init`.
pub fn run(keymap: Keymap, theme: Theme) -> Result<(), TuiError> {
    if !std::io::stdout().is_terminal() {
        return Err(TuiError::NotATerminal);
    }

    let mut terminal = ratatui::try_init().map_err(TuiError::Initialize)?;
    let result = event_loop(&mut terminal, &keymap, theme);
    ratatui::restore();
    result
}

fn event_loop(
    terminal: &mut DefaultTerminal,
    keymap: &Keymap,
    theme: Theme,
) -> Result<(), TuiError> {
    let mut app = App::new();

    loop {
        terminal.draw(|frame| ui::render(frame, &app, theme))?;

        if app.is_quitting() {
            return Ok(());
        }

        let Event::Key(key) = event::read()? else {
            continue;
        };

        if is_force_quit(&key) {
            app.quit();
            continue;
        }

        if let Some(chord) = input::chord_for(key) {
            if let Some(action) = keymap.action_for(&chord) {
                app.handle_action(action);
            }
        }
    }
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
}
