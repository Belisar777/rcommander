//! Application state for the two-panel shell (features 001, 002).

use rcommander_config::Action;

use crate::panel::{Panel, PanelId};

/// Interactive state independent of the terminal backend.
///
/// Keeping this separate makes panel switching testable without a real
/// terminal and without blocking I/O.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    panels: [Panel; 2],
    active_panel: PanelId,
    quitting: bool,
}

impl App {
    /// Creates the shell with the left panel active and no entries.
    #[must_use]
    pub fn new() -> Self {
        Self {
            panels: [Panel::new(), Panel::new()],
            active_panel: PanelId::Left,
            quitting: false,
        }
    }

    /// Currently active panel.
    #[must_use]
    pub fn active_panel(&self) -> PanelId {
        self.active_panel
    }

    /// Reads a panel.
    #[must_use]
    pub fn panel(&self, id: PanelId) -> &Panel {
        &self.panels[id.index()]
    }

    /// Mutable access to a panel, used by later stages to fill in listings.
    pub fn panel_mut(&mut self, id: PanelId) -> &mut Panel {
        &mut self.panels[id.index()]
    }

    /// Makes the other panel active (feature 002).
    pub fn switch_panel(&mut self) {
        self.active_panel = self.active_panel.other();
    }

    /// Activates a specific panel.
    pub fn set_active_panel(&mut self, id: PanelId) {
        self.active_panel = id;
    }

    /// Requests shutdown.
    pub fn quit(&mut self) {
        self.quitting = true;
    }

    /// True when the event loop should stop.
    #[must_use]
    pub fn is_quitting(&self) -> bool {
        self.quitting
    }

    /// Applies a configured action.
    ///
    /// Only actions that exist in this stage are handled. `Cancel` ends the
    /// application because no dialog can own it yet; once dialogs exist they
    /// consume `Cancel` before it reaches this method.
    pub fn handle_action(&mut self, action: Action) {
        match action {
            Action::SwitchPanel => self.switch_panel(),
            Action::Cancel => self.quit(),
            _ => {}
        }
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn left_panel_starts_active() {
        let app = App::new();

        assert_eq!(app.active_panel(), PanelId::Left);
        assert!(!app.is_quitting());
        assert!(app.panel(PanelId::Left).is_empty());
        assert!(app.panel(PanelId::Right).is_empty());
    }

    #[test]
    fn switching_panel_toggles_between_the_two() {
        let mut app = App::new();

        app.handle_action(Action::SwitchPanel);
        assert_eq!(app.active_panel(), PanelId::Right);

        app.handle_action(Action::SwitchPanel);
        assert_eq!(app.active_panel(), PanelId::Left);
    }

    #[test]
    fn set_active_panel_is_idempotent() {
        let mut app = App::new();

        app.set_active_panel(PanelId::Right);
        app.set_active_panel(PanelId::Right);

        assert_eq!(app.active_panel(), PanelId::Right);
    }

    #[test]
    fn cancel_quits_while_no_dialog_exists() {
        let mut app = App::new();

        app.handle_action(Action::Cancel);

        assert!(app.is_quitting());
    }

    #[test]
    fn unimplemented_actions_do_not_change_state() {
        let mut app = App::new();

        app.handle_action(Action::MoveDown);
        app.handle_action(Action::CommandPalette);
        app.handle_action(Action::CreateFile);

        assert_eq!(app.active_panel(), PanelId::Left);
        assert!(!app.is_quitting());
    }

    #[test]
    fn panels_are_stored_separately() {
        let mut app = App::new();
        app.panel_mut(PanelId::Right)
            .set_entries(vec![crate::panel::PanelEntry::new(
                "only-right.txt",
                crate::theme::EntryKind::Regular,
            )]);

        assert!(app.panel(PanelId::Left).is_empty());
        assert_eq!(app.panel(PanelId::Right).len(), 1);
    }
}
