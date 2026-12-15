//! Application state for the two-panel shell (features 001, 002, 004, 006,
//! 007, 008, 009, 012, 013, 016).
//!
//! State is kept independent of the terminal so navigation, marking, sorting,
//! quick filtering, history, favorites, file information, panel switching and
//! mouse handling can be tested without a real terminal and without blocking
//! I/O.

use std::path::PathBuf;

use ratatui::layout::Rect;
use rcommander_config::{Action, Column, SortKey};

use crate::geometry;
use crate::info::FileInfo;
use crate::input::{FilterInput, PointerEvent, PointerKind};
use crate::panel::{Motion, Panel, PanelId};

/// One configured favorite directory shown in the favorites overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FavoriteDirectory {
    /// Label displayed in the list.
    pub name: String,
    /// Absolute directory path.
    pub path: PathBuf,
}

/// Startup options derived from the configuration file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellOptions {
    /// Show entries whose name starts with a dot.
    pub show_hidden: bool,
    /// Initial sort key for both panels (feature 007).
    pub sort_by: SortKey,
    /// Columns shown in both panels (feature 008).
    pub columns: Vec<Column>,
    /// Favorite directories offered by the favorites overlay (feature 013).
    pub favorites: Vec<FavoriteDirectory>,
}

impl Default for ShellOptions {
    fn default() -> Self {
        Self {
            show_hidden: false,
            sort_by: SortKey::Name,
            columns: vec![Column::Name],
            favorites: Vec::new(),
        }
    }
}

/// Interactive state independent of the terminal backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    panels: [Panel; 2],
    active_panel: PanelId,
    show_hidden: bool,
    columns: Vec<Column>,
    favorites: Vec<FavoriteDirectory>,
    favorites_open: bool,
    favorites_cursor: usize,
    info_open: bool,
    filter_editing: bool,
    quitting: bool,
    notice: Option<String>,
}

impl App {
    /// Creates the shell with the left panel active, no entries and hidden
    /// files filtered out.
    #[must_use]
    pub fn new() -> Self {
        Self::with_options(ShellOptions::default())
    }

    /// Creates the shell with an explicit hidden-file setting.
    #[must_use]
    pub fn with_hidden_files(show_hidden: bool) -> Self {
        Self::with_options(ShellOptions {
            show_hidden,
            ..ShellOptions::default()
        })
    }

    /// Creates the shell from validated startup options.
    #[must_use]
    pub fn with_options(options: ShellOptions) -> Self {
        let mut columns = options.columns;
        if !columns.contains(&Column::Name) {
            columns.insert(0, Column::Name);
        }

        let mut panels = [Panel::new(), Panel::new()];
        for panel in &mut panels {
            panel.set_sort_key(options.sort_by, options.show_hidden);
        }

        Self {
            panels,
            active_panel: PanelId::Left,
            show_hidden: options.show_hidden,
            columns,
            favorites: options.favorites,
            favorites_open: false,
            favorites_cursor: 0,
            info_open: false,
            filter_editing: false,
            quitting: false,
            notice: None,
        }
    }

    /// Currently active panel.
    #[must_use]
    pub fn active_panel(&self) -> PanelId {
        self.active_panel
    }

    /// True when dotfiles are shown.
    #[must_use]
    pub fn show_hidden(&self) -> bool {
        self.show_hidden
    }

    /// Recent feedback shown in the status line.
    #[must_use]
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// Columns shown in both panels (feature 008).
    #[must_use]
    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    /// True while the user is typing into the quick filter (feature 009).
    #[must_use]
    pub fn filter_editing(&self) -> bool {
        self.filter_editing
    }

    /// Configured favorite directories (feature 013).
    #[must_use]
    pub fn favorites(&self) -> &[FavoriteDirectory] {
        &self.favorites
    }

    /// True while the favorites overlay is open.
    #[must_use]
    pub fn favorites_open(&self) -> bool {
        self.favorites_open
    }

    /// Selected index in the favorites overlay.
    #[must_use]
    pub fn favorites_cursor(&self) -> usize {
        self.favorites_cursor
    }

    /// True while the file information overlay is open (feature 016).
    #[must_use]
    pub fn info_open(&self) -> bool {
        self.info_open
    }

    /// Information about the entry under the active panel's cursor.
    #[must_use]
    pub fn file_info(&self) -> Option<FileInfo> {
        let panel = self.panel(self.active_panel);
        let entry = panel.current_entry(self.show_hidden)?;
        Some(FileInfo::for_entry(entry, panel.current_directory()))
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
        self.notice = None;
    }

    /// Activates a specific panel.
    pub fn set_active_panel(&mut self, id: PanelId) {
        self.active_panel = id;
    }

    /// Updates panel heights after a resize or at startup.
    ///
    /// The renderer and the mouse hit test both use the same geometry, so
    /// clicks always land on the row the user sees.
    pub fn set_viewport(&mut self, area: Rect) {
        let (panels, _) = geometry::split(area);
        let areas = geometry::panel_areas(panels);

        for (index, id) in PanelId::ALL.iter().enumerate() {
            let rows = geometry::inner(areas[index]).height;
            self.panels[id.index()].set_visible_rows(rows);
            self.panels[id.index()].reconcile(self.show_hidden);
        }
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
    /// Actions whose feature is not implemented yet leave an honest notice in
    /// the status line instead of pretending to work. `Cancel` ends the
    /// application because no dialog can own it yet; once dialogs exist they
    /// consume `Cancel` before it reaches this method.
    pub fn handle_action(&mut self, action: Action) {
        if self.favorites_open {
            self.handle_favorites_action(action);
            return;
        }

        if self.info_open {
            match action {
                Action::Cancel | Action::FileInfo => {
                    self.info_open = false;
                    self.notice = None;
                }
                _ => {}
            }
            return;
        }

        match action {
            Action::SwitchPanel => self.switch_panel(),
            Action::MoveUp => self.move_active(Motion::Up),
            Action::MoveDown => self.move_active(Motion::Down),
            Action::MovePageUp => self.move_active(Motion::PageUp),
            Action::MovePageDown => self.move_active(Motion::PageDown),
            Action::MoveHome => self.move_active(Motion::Home),
            Action::MoveEnd => self.move_active(Motion::End),
            Action::ToggleSelection => {
                let show_hidden = self.show_hidden;
                self.active_panel_mut().toggle_mark(show_hidden);
                self.notice = None;
            }
            Action::ToggleHidden => self.toggle_hidden(),
            Action::CycleSort => self.cycle_sort(),
            Action::QuickFilter => self.start_filter(),
            Action::HistoryBack => self.history_back(),
            Action::HistoryForward => self.history_forward(),
            Action::ShowFavorites => self.open_favorites(),
            Action::FileInfo => self.show_file_info(),
            Action::Open => self.set_notice("Opening entries arrives in stage 2."),
            Action::ParentDirectory => {
                self.set_notice("Parent directory navigation arrives in stage 2.")
            }
            Action::CommandPalette => {
                self.set_notice("The command palette arrives in a later stage.")
            }
            Action::CreateFile => self.set_notice("Creating files arrives in a later stage."),
            Action::Cancel => self.quit(),
        }
    }

    /// Starts typing into the quick filter of the active panel.
    pub fn start_filter(&mut self) {
        if self.favorites_open || self.info_open {
            return;
        }
        self.filter_editing = true;
        self.notice = None;
    }

    /// Applies one quick-filter keystroke.
    ///
    /// Returns false when the filter is not being edited, so the caller can
    /// fall back to the configured keymap.
    pub fn handle_filter_input(&mut self, input: FilterInput) -> bool {
        if !self.filter_editing {
            return false;
        }

        let show_hidden = self.show_hidden;

        match input {
            FilterInput::Char(character) => {
                let mut filter = self.panel(self.active_panel).filter().to_owned();
                filter.push(character);
                self.active_panel_mut().set_filter(filter, show_hidden);
            }
            FilterInput::Backspace => {
                let mut filter = self.panel(self.active_panel).filter().to_owned();
                filter.pop();
                self.active_panel_mut().set_filter(filter, show_hidden);
            }
            FilterInput::Confirm => self.filter_editing = false,
            FilterInput::Cancel => {
                self.filter_editing = false;
                self.active_panel_mut().clear_filter(show_hidden);
            }
        }

        true
    }

    /// Applies a pointer event from the terminal.
    ///
    /// A left click activates the panel and selects the clicked entry. The
    /// wheel scrolls the panel under the pointer without changing which panel
    /// is active.
    pub fn handle_pointer(&mut self, pointer: PointerEvent, viewport: Rect) {
        let (panels, _) = geometry::split(viewport);
        let Some((id, area)) = geometry::panel_at(panels, pointer.column, pointer.row) else {
            return;
        };
        let show_hidden = self.show_hidden;

        match pointer.kind {
            PointerKind::Click => {
                self.set_active_panel(id);
                let scroll = self.panel(id).scroll();
                let inner = geometry::inner(area);

                if let Some(index) = geometry::entry_index(inner, scroll, pointer.row) {
                    if index < self.panel(id).visible_len(show_hidden) {
                        self.panel_mut(id).set_cursor(index, show_hidden);
                    }
                }

                self.notice = None;
            }
            PointerKind::ScrollUp => {
                self.panel_mut(id).move_cursor(Motion::Up, show_hidden);
            }
            PointerKind::ScrollDown => {
                self.panel_mut(id).move_cursor(Motion::Down, show_hidden);
            }
        }
    }

    fn active_panel_mut(&mut self) -> &mut Panel {
        &mut self.panels[self.active_panel.index()]
    }

    fn move_active(&mut self, motion: Motion) {
        let show_hidden = self.show_hidden;
        self.active_panel_mut().move_cursor(motion, show_hidden);
        self.notice = None;
    }

    fn toggle_hidden(&mut self) {
        self.show_hidden = !self.show_hidden;
        for panel in &mut self.panels {
            panel.reconcile(self.show_hidden);
        }
        self.notice = None;
    }

    fn cycle_sort(&mut self) {
        let show_hidden = self.show_hidden;
        let next = self.active_panel_mut().sort_key().next();
        self.active_panel_mut().set_sort_key(next, show_hidden);
        self.notice = None;
    }

    fn history_back(&mut self) {
        if self.active_panel_mut().history_back().is_some() {
            self.notice = None;
        } else {
            self.set_notice("No older directory in history.");
        }
    }

    fn history_forward(&mut self) {
        if self.active_panel_mut().history_forward().is_some() {
            self.notice = None;
        } else {
            self.set_notice("No newer directory in history.");
        }
    }

    fn open_favorites(&mut self) {
        if self.favorites.is_empty() {
            self.set_notice("No favorite directories configured.");
            return;
        }
        self.favorites_cursor = 0;
        self.favorites_open = true;
        self.notice = None;
    }

    fn handle_favorites_action(&mut self, action: Action) {
        match action {
            Action::MoveUp => {
                self.favorites_cursor = self.favorites_cursor.saturating_sub(1);
            }
            Action::MoveDown => {
                if self.favorites_cursor.saturating_add(1) < self.favorites.len() {
                    self.favorites_cursor += 1;
                }
            }
            Action::MoveHome => self.favorites_cursor = 0,
            Action::MoveEnd => {
                self.favorites_cursor = self.favorites.len().saturating_sub(1);
            }
            Action::Open => self.open_selected_favorite(),
            Action::Cancel => {
                self.favorites_open = false;
                self.notice = None;
            }
            _ => {}
        }
    }

    fn open_selected_favorite(&mut self) {
        let Some(favorite) = self.favorites.get(self.favorites_cursor).cloned() else {
            self.favorites_open = false;
            return;
        };

        self.favorites_open = false;
        self.active_panel_mut().visit_directory(favorite.path);
        self.notice = None;
    }

    fn show_file_info(&mut self) {
        if self.file_info().is_none() {
            self.set_notice("No entry selected to show information for.");
            return;
        }
        self.info_open = true;
        self.notice = None;
    }

    fn set_notice(&mut self, message: &str) {
        self.notice = Some(message.to_owned());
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
    use crate::panel::PanelEntry;
    use crate::theme::EntryKind;

    fn viewport() -> Rect {
        Rect::new(0, 0, 80, 24)
    }

    fn app_with(count: usize) -> App {
        let mut app = App::new();
        app.panel_mut(PanelId::Left).set_entries(
            (0..count)
                .map(|index| PanelEntry::new(format!("file{index}"), EntryKind::Regular))
                .collect(),
        );
        app.set_viewport(viewport());
        app
    }

    #[test]
    fn left_panel_starts_active() {
        let app = App::new();

        assert_eq!(app.active_panel(), PanelId::Left);
        assert!(!app.is_quitting());
        assert!(!app.show_hidden());
        assert!(app.notice().is_none());
        assert!(app.panel(PanelId::Left).is_empty(false));
        assert!(app.panel(PanelId::Right).is_empty(false));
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
    fn navigation_moves_only_the_active_panel() {
        let mut app = app_with(5);

        app.handle_action(Action::MoveDown);
        app.handle_action(Action::MoveDown);

        assert_eq!(app.panel(PanelId::Left).cursor(), 2);
        assert_eq!(app.panel(PanelId::Right).cursor(), 0);
    }

    #[test]
    fn navigation_actions_cover_home_end_and_pages() {
        let mut app = app_with(50);

        app.handle_action(Action::MoveEnd);
        assert_eq!(app.panel(PanelId::Left).cursor(), 49);

        app.handle_action(Action::MoveHome);
        assert_eq!(app.panel(PanelId::Left).cursor(), 0);

        app.handle_action(Action::MovePageDown);
        assert_eq!(
            app.panel(PanelId::Left).cursor(),
            21,
            "the viewport has 21 inner rows"
        );

        app.handle_action(Action::MovePageUp);
        assert_eq!(app.panel(PanelId::Left).cursor(), 0);
    }

    #[test]
    fn each_panel_keeps_its_own_cursor() {
        let mut app = app_with(5);
        app.panel_mut(PanelId::Right).set_entries(vec![
            PanelEntry::new("a", EntryKind::Regular),
            PanelEntry::new("b", EntryKind::Regular),
        ]);

        app.handle_action(Action::MoveDown);
        app.handle_action(Action::SwitchPanel);
        app.handle_action(Action::MoveDown);

        assert_eq!(app.panel(PanelId::Left).cursor(), 1);
        assert_eq!(app.panel(PanelId::Right).cursor(), 1);
    }

    #[test]
    fn space_marks_the_active_entry() {
        let mut app = app_with(3);
        app.handle_action(Action::MoveDown);

        app.handle_action(Action::ToggleSelection);

        assert!(app.panel(PanelId::Left).is_marked("file1"));
        assert_eq!(app.panel(PanelId::Left).marked_count(), 1);
        assert!(!app.panel(PanelId::Right).is_marked("file1"));
    }

    #[test]
    fn toggle_hidden_updates_both_panels_and_state() {
        let mut app = App::new();
        for id in PanelId::ALL {
            app.panel_mut(id).set_entries(vec![
                PanelEntry::new("visible", EntryKind::Regular),
                PanelEntry::new(".hidden", EntryKind::Regular),
            ]);
        }
        app.set_viewport(viewport());

        assert_eq!(app.panel(PanelId::Left).visible_len(app.show_hidden()), 1);

        app.handle_action(Action::ToggleHidden);

        assert!(app.show_hidden());
        assert_eq!(app.panel(PanelId::Left).visible_len(app.show_hidden()), 2);
        assert_eq!(app.panel(PanelId::Right).visible_len(app.show_hidden()), 2);
    }

    #[test]
    fn unimplemented_actions_report_an_honest_notice() {
        let mut app = app_with(1);

        app.handle_action(Action::Open);
        assert!(
            app.notice().is_some_and(|text| text.contains("stage 2")),
            "notice: {:?}",
            app.notice()
        );

        app.handle_action(Action::MoveDown);
        assert!(app.notice().is_none(), "navigation clears the notice");

        app.handle_action(Action::CommandPalette);
        assert!(
            app.notice()
                .is_some_and(|text| text.contains("later stage")),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn pointer_click_activates_the_panel_and_selects_the_row() {
        let mut app = App::new();
        for id in PanelId::ALL {
            app.panel_mut(id).set_entries(
                (0..5)
                    .map(|index| PanelEntry::new(format!("file{index}"), EntryKind::Regular))
                    .collect(),
            );
        }
        app.set_viewport(viewport());

        app.handle_pointer(
            PointerEvent {
                column: 45,
                row: 3,
                kind: PointerKind::Click,
            },
            viewport(),
        );

        assert_eq!(app.active_panel(), PanelId::Right);
        assert_eq!(app.panel(PanelId::Right).cursor(), 2);
        assert_eq!(app.panel(PanelId::Left).cursor(), 0);
    }

    #[test]
    fn clicking_a_border_activates_without_moving_the_cursor() {
        let mut app = app_with(3);

        app.handle_pointer(
            PointerEvent {
                column: 0,
                row: 0,
                kind: PointerKind::Click,
            },
            viewport(),
        );

        assert_eq!(app.active_panel(), PanelId::Left);
        assert_eq!(app.panel(PanelId::Left).cursor(), 0);
    }

    #[test]
    fn clicking_below_the_last_entry_does_not_move_the_cursor() {
        let mut app = app_with(3);

        app.handle_pointer(
            PointerEvent {
                column: 2,
                row: 10,
                kind: PointerKind::Click,
            },
            viewport(),
        );

        assert_eq!(app.panel(PanelId::Left).cursor(), 0);
    }

    #[test]
    fn wheel_scrolls_the_panel_under_the_pointer_without_activating_it() {
        let mut app = app_with(5);
        app.set_active_panel(PanelId::Right);

        app.handle_pointer(
            PointerEvent {
                column: 2,
                row: 3,
                kind: PointerKind::ScrollDown,
            },
            viewport(),
        );

        assert_eq!(app.panel(PanelId::Left).cursor(), 1);
        assert_eq!(app.active_panel(), PanelId::Right);

        app.handle_pointer(
            PointerEvent {
                column: 2,
                row: 3,
                kind: PointerKind::ScrollUp,
            },
            viewport(),
        );

        assert_eq!(app.panel(PanelId::Left).cursor(), 0);
    }

    #[test]
    fn clicks_on_the_status_line_are_ignored() {
        let mut app = app_with(3);

        app.handle_pointer(
            PointerEvent {
                column: 10,
                row: 23,
                kind: PointerKind::Click,
            },
            viewport(),
        );

        assert_eq!(app.active_panel(), PanelId::Left);
        assert_eq!(app.panel(PanelId::Left).cursor(), 0);
    }

    #[test]
    fn panels_are_stored_separately() {
        let mut app = App::new();
        app.panel_mut(PanelId::Right)
            .set_entries(vec![PanelEntry::new("only-right.txt", EntryKind::Regular)]);

        assert!(app.panel(PanelId::Left).is_empty(false));
        assert_eq!(app.panel(PanelId::Right).visible_len(false), 1);
    }

    #[test]
    fn options_configure_sorting_columns_and_hidden_files() {
        let app = App::with_options(ShellOptions {
            show_hidden: true,
            sort_by: SortKey::Size,
            columns: vec![Column::Size, Column::Name],
            favorites: Vec::new(),
        });

        assert!(app.show_hidden());
        assert_eq!(app.columns(), &[Column::Size, Column::Name]);
        assert_eq!(app.panel(PanelId::Left).sort_key(), SortKey::Size);
        assert_eq!(app.panel(PanelId::Right).sort_key(), SortKey::Size);
    }

    #[test]
    fn name_column_is_always_available_even_from_partial_options() {
        let app = App::with_options(ShellOptions {
            columns: vec![Column::Size],
            ..ShellOptions::default()
        });

        assert_eq!(app.columns(), &[Column::Name, Column::Size]);
    }

    #[test]
    fn cycle_sort_changes_only_the_active_panel() {
        let mut app = app_with(3);

        app.handle_action(Action::CycleSort);

        assert_eq!(app.panel(PanelId::Left).sort_key(), SortKey::Size);
        assert_eq!(app.panel(PanelId::Right).sort_key(), SortKey::Name);

        app.handle_action(Action::SwitchPanel);
        app.handle_action(Action::CycleSort);

        assert_eq!(app.panel(PanelId::Left).sort_key(), SortKey::Size);
        assert_eq!(app.panel(PanelId::Right).sort_key(), SortKey::Size);
    }

    #[test]
    fn quick_filter_edits_then_keeps_the_filter() {
        let mut app = app_with(3);
        app.panel_mut(PanelId::Left).set_entries(vec![
            PanelEntry::new("alpha", EntryKind::Regular),
            PanelEntry::new("beta", EntryKind::Regular),
            PanelEntry::new("gamma", EntryKind::Regular),
        ]);

        app.handle_action(Action::QuickFilter);
        assert!(app.filter_editing());

        assert!(app.handle_filter_input(FilterInput::Char('a')));
        assert!(app.handle_filter_input(FilterInput::Char('m')));
        assert_eq!(app.panel(PanelId::Left).filter(), "am");

        assert!(app.handle_filter_input(FilterInput::Backspace));
        assert_eq!(app.panel(PanelId::Left).filter(), "a");
        assert_eq!(app.panel(PanelId::Left).visible_len(app.show_hidden()), 3);

        assert!(app.handle_filter_input(FilterInput::Confirm));
        assert!(!app.filter_editing());
        assert_eq!(app.panel(PanelId::Left).filter(), "a");
    }

    #[test]
    fn cancelling_the_filter_clears_it_without_quitting() {
        let mut app = app_with(3);
        app.handle_action(Action::QuickFilter);
        app.handle_filter_input(FilterInput::Char('x'));

        assert!(app.handle_filter_input(FilterInput::Cancel));

        assert!(!app.filter_editing());
        assert_eq!(app.panel(PanelId::Left).filter(), "");
        assert!(!app.is_quitting());
    }

    #[test]
    fn quick_filter_only_affects_the_active_panel() {
        let mut app = App::new();
        for id in PanelId::ALL {
            app.panel_mut(id).set_entries(vec![
                PanelEntry::new("alpha", EntryKind::Regular),
                PanelEntry::new("beta", EntryKind::Regular),
            ]);
        }

        app.handle_action(Action::QuickFilter);
        app.handle_filter_input(FilterInput::Char('b'));

        assert_eq!(app.panel(PanelId::Left).visible_len(false), 1);
        assert_eq!(app.panel(PanelId::Right).visible_len(false), 2);
    }

    #[test]
    fn filter_input_is_ignored_when_not_editing() {
        let mut app = app_with(1);

        assert!(!app.handle_filter_input(FilterInput::Char('x')));
        assert_eq!(app.panel(PanelId::Left).filter(), "");
    }

    #[test]
    fn history_actions_move_the_active_panel_and_report_empty_history() {
        let mut app = app_with(1);
        app.panel_mut(PanelId::Left).visit_directory("/one");
        app.panel_mut(PanelId::Left).visit_directory("/two");

        app.handle_action(Action::HistoryBack);
        assert_eq!(
            app.panel(PanelId::Left).current_directory(),
            Some(std::path::Path::new("/one"))
        );
        assert_eq!(app.panel(PanelId::Right).current_directory(), None);
        assert!(app.notice().is_none());

        app.handle_action(Action::HistoryBack);
        assert!(
            app.notice().is_some_and(|text| text.contains("No older")),
            "notice: {:?}",
            app.notice()
        );

        app.handle_action(Action::HistoryForward);
        assert_eq!(
            app.panel(PanelId::Left).current_directory(),
            Some(std::path::Path::new("/two"))
        );

        app.handle_action(Action::HistoryForward);
        assert!(
            app.notice().is_some_and(|text| text.contains("No newer")),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn favorites_select_a_directory_for_the_active_panel_only() {
        let mut app = App::with_options(ShellOptions {
            favorites: vec![
                FavoriteDirectory {
                    name: "One".to_owned(),
                    path: PathBuf::from("/one"),
                },
                FavoriteDirectory {
                    name: "Two".to_owned(),
                    path: PathBuf::from("/two"),
                },
            ],
            ..ShellOptions::default()
        });
        app.set_viewport(viewport());

        app.handle_action(Action::ShowFavorites);
        assert!(app.favorites_open());
        assert_eq!(app.favorites_cursor(), 0);
        app.handle_action(Action::SwitchPanel);
        app.handle_action(Action::MoveDown);
        assert_eq!(app.active_panel(), PanelId::Left, "modal owns keys");
        assert_eq!(app.favorites_cursor(), 1);

        app.handle_action(Action::Open);

        assert!(!app.favorites_open());
        assert_eq!(
            app.panel(PanelId::Left).current_directory(),
            Some(std::path::Path::new("/two"))
        );
        assert_eq!(app.panel(PanelId::Right).current_directory(), None);
    }

    #[test]
    fn favorites_cancel_closes_the_overlay_without_quitting() {
        let mut app = App::with_options(ShellOptions {
            favorites: vec![FavoriteDirectory {
                name: "One".to_owned(),
                path: PathBuf::from("/one"),
            }],
            ..ShellOptions::default()
        });
        app.handle_action(Action::ShowFavorites);

        app.handle_action(Action::Cancel);

        assert!(!app.favorites_open());
        assert!(!app.is_quitting());
    }

    #[test]
    fn favorites_without_entries_explain_why_nothing_opened() {
        let mut app = App::new();

        app.handle_action(Action::ShowFavorites);

        assert!(!app.favorites_open());
        assert!(
            app.notice()
                .is_some_and(|text| text.contains("No favorite")),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn file_info_opens_for_the_selected_entry_and_closes_on_cancel() {
        let mut app = app_with(2);
        let entry = PanelEntry::new("report", EntryKind::Regular).with_size(42);
        app.panel_mut(PanelId::Left).visit_directory("/tmp");
        app.panel_mut(PanelId::Left).set_entries(vec![entry]);

        app.handle_action(Action::FileInfo);
        assert!(app.info_open());
        let info = app.file_info().expect("selected entry has info");
        assert_eq!(info.name, "report");
        assert_eq!(info.size, Some(42));
        assert_eq!(info.directory, Some(PathBuf::from("/tmp")));

        app.handle_action(Action::MoveDown);
        assert_eq!(app.panel(PanelId::Left).cursor(), 0, "modal owns keys");

        app.handle_action(Action::Cancel);
        assert!(!app.info_open());
        assert!(!app.is_quitting());
    }

    #[test]
    fn file_info_without_a_selected_entry_reports_a_notice() {
        let mut app = App::new();

        app.handle_action(Action::FileInfo);

        assert!(!app.info_open());
        assert!(
            app.notice()
                .is_some_and(|text| text.contains("No entry selected")),
            "notice: {:?}",
            app.notice()
        );
    }
}
