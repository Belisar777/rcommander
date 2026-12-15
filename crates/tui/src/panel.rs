//! Panel view model: entries, cursor, scrolling, marks and hidden files
//! (features 001, 006).
//!
//! The TUI renders two panels side by side. This module only describes what a
//! panel shows; loading directory contents is the local backend's job and
//! arrives in stage 2. Hidden entries are filtered here so the view has a
//! single, testable definition of "hidden" (a leading dot, except `.` and
//! `..`). See ADR-017.

use std::collections::BTreeSet;

use crate::theme::EntryKind;

/// Identifies one of the two panels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PanelId {
    /// Left panel.
    #[default]
    Left,
    /// Right panel.
    Right,
}

impl PanelId {
    /// Both panels in layout order.
    pub const ALL: [Self; 2] = [Self::Left, Self::Right];

    /// The other panel.
    #[must_use]
    pub const fn other(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }

    /// Index into a two-element array.
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Left => 0,
            Self::Right => 1,
        }
    }

    /// Panel title shown in the border.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Right => "Right",
        }
    }
}

/// Cursor movement requested by a key or the mouse wheel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Motion {
    /// One entry up.
    Up,
    /// One entry down.
    Down,
    /// One page up.
    PageUp,
    /// One page down.
    PageDown,
    /// First entry.
    Home,
    /// Last entry.
    End,
}

/// One visible entry in a panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelEntry {
    /// File name as displayed to the user.
    pub name: String,
    /// File type that drives the highlight color.
    pub kind: EntryKind,
}

impl PanelEntry {
    /// Creates an entry.
    #[must_use]
    pub fn new(name: impl Into<String>, kind: EntryKind) -> Self {
        Self {
            name: name.into(),
            kind,
        }
    }

    /// True when the entry is hidden by convention.
    ///
    /// `.` and `..` are navigation entries, not hidden files.
    #[must_use]
    pub fn is_hidden(&self) -> bool {
        self.name.starts_with('.') && self.name != "." && self.name != ".."
    }
}

/// Contents and navigation state of one panel.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Panel {
    entries: Vec<PanelEntry>,
    cursor: usize,
    scroll: usize,
    marked: BTreeSet<String>,
    visible_rows: u16,
}

impl Panel {
    /// Creates an empty panel.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// All entries, including hidden ones.
    #[must_use]
    pub fn entries(&self) -> &[PanelEntry] {
        &self.entries
    }

    /// Replaces all entries and resets cursor, scroll and marks.
    pub fn set_entries(&mut self, entries: Vec<PanelEntry>) {
        self.entries = entries;
        self.cursor = 0;
        self.scroll = 0;
        self.marked.clear();
    }

    /// Entries visible under the current hidden-file setting.
    #[must_use]
    pub fn visible_entries(&self, show_hidden: bool) -> Vec<&PanelEntry> {
        self.entries
            .iter()
            .filter(|entry| show_hidden || !entry.is_hidden())
            .collect()
    }

    /// Number of entries visible under the current hidden-file setting.
    #[must_use]
    pub fn visible_len(&self, show_hidden: bool) -> usize {
        self.entries
            .iter()
            .filter(|entry| show_hidden || !entry.is_hidden())
            .count()
    }

    /// True when there is nothing visible.
    #[must_use]
    pub fn is_empty(&self, show_hidden: bool) -> bool {
        self.visible_len(show_hidden) == 0
    }

    /// Cursor position within the visible entries.
    #[must_use]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Index of the first visible row.
    #[must_use]
    pub fn scroll(&self) -> usize {
        self.scroll
    }

    /// Number of rows available for entries, updated from the viewport.
    pub fn set_visible_rows(&mut self, rows: u16) {
        self.visible_rows = rows;
    }

    /// Current visible entry, if any.
    #[must_use]
    pub fn current_entry(&self, show_hidden: bool) -> Option<&PanelEntry> {
        self.visible_entries(show_hidden).get(self.cursor).copied()
    }

    /// Places the cursor on a visible index, clamped to the available range.
    pub fn set_cursor(&mut self, index: usize, show_hidden: bool) {
        self.cursor = index;
        self.reconcile(show_hidden);
    }

    /// Moves the cursor and keeps it visible.
    pub fn move_cursor(&mut self, motion: Motion, show_hidden: bool) {
        let len = self.visible_len(show_hidden);
        if len == 0 {
            self.cursor = 0;
            self.scroll = 0;
            return;
        }

        let page = usize::from(self.visible_rows.max(1));
        let last = len - 1;

        self.cursor = match motion {
            Motion::Up => self.cursor.saturating_sub(1),
            Motion::Down => self.cursor.saturating_add(1).min(last),
            Motion::PageUp => self.cursor.saturating_sub(page),
            Motion::PageDown => self.cursor.saturating_add(page).min(last),
            Motion::Home => 0,
            Motion::End => last,
        };

        self.adjust_scroll(len);
    }

    /// Marks or unmarks the entry under the cursor.
    ///
    /// Marks are stored by name so hiding or showing entries does not lose
    /// the selection.
    pub fn toggle_mark(&mut self, show_hidden: bool) {
        let Some(name) = self
            .current_entry(show_hidden)
            .map(|entry| entry.name.clone())
        else {
            return;
        };

        if !self.marked.remove(&name) {
            self.marked.insert(name);
        }
    }

    /// True when an entry with this name is marked.
    #[must_use]
    pub fn is_marked(&self, name: &str) -> bool {
        self.marked.contains(name)
    }

    /// Number of marked entries, including currently hidden ones.
    #[must_use]
    pub fn marked_count(&self) -> usize {
        self.marked.len()
    }

    /// Clamps cursor and scroll after entries, visibility or viewport changed.
    pub fn reconcile(&mut self, show_hidden: bool) {
        let len = self.visible_len(show_hidden);
        if len == 0 {
            self.cursor = 0;
            self.scroll = 0;
            return;
        }

        self.cursor = self.cursor.min(len - 1);
        self.adjust_scroll(len);
    }

    fn adjust_scroll(&mut self, len: usize) {
        let rows = usize::from(self.visible_rows.max(1));
        let last = len - 1;
        self.cursor = self.cursor.min(last);

        if self.cursor < self.scroll {
            self.scroll = self.cursor;
        } else if self.cursor >= self.scroll.saturating_add(rows) {
            self.scroll = self.cursor.saturating_add(1).saturating_sub(rows);
        }

        self.scroll = self.scroll.min(len.saturating_sub(rows));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str) -> PanelEntry {
        PanelEntry::new(name, EntryKind::Regular)
    }

    fn panel_with(count: usize) -> Panel {
        let mut panel = Panel::new();
        panel.set_entries(
            (0..count)
                .map(|index| entry(&format!("file{index}")))
                .collect(),
        );
        panel
    }

    #[test]
    fn the_two_panels_are_distinct() {
        assert_ne!(PanelId::Left, PanelId::Right);
        assert_eq!(PanelId::Left.other(), PanelId::Right);
        assert_eq!(PanelId::Right.other(), PanelId::Left);
        assert_eq!(PanelId::Left.index(), 0);
        assert_eq!(PanelId::Right.index(), 1);
    }

    #[test]
    fn panel_titles_are_stable() {
        assert_eq!(PanelId::Left.title(), "Left");
        assert_eq!(PanelId::Right.title(), "Right");
    }

    #[test]
    fn new_panel_is_empty() {
        let panel = Panel::new();

        assert!(panel.is_empty(false));
        assert!(panel.is_empty(true));
        assert_eq!(panel.visible_len(false), 0);
        assert!(panel.current_entry(false).is_none());
    }

    #[test]
    fn entries_can_be_replaced_and_reset_state() {
        let mut panel = panel_with(3);
        panel.set_visible_rows(1);
        panel.move_cursor(Motion::End, false);
        panel.toggle_mark(false);

        panel.set_entries(vec![
            PanelEntry::new("docs", EntryKind::Directory),
            PanelEntry::new("notes.txt", EntryKind::Regular),
        ]);

        assert_eq!(panel.visible_len(false), 2);
        assert_eq!(panel.cursor(), 0);
        assert_eq!(panel.scroll(), 0);
        assert_eq!(panel.marked_count(), 0);
        assert_eq!(panel.entries()[0].name, "docs");
    }

    #[test]
    fn cursor_moves_within_bounds() {
        let mut panel = panel_with(3);

        panel.move_cursor(Motion::Up, false);
        assert_eq!(panel.cursor(), 0, "cannot move above the first entry");

        panel.move_cursor(Motion::Down, false);
        panel.move_cursor(Motion::Down, false);
        panel.move_cursor(Motion::Down, false);
        assert_eq!(panel.cursor(), 2, "cannot move below the last entry");

        panel.move_cursor(Motion::Home, false);
        assert_eq!(panel.cursor(), 0);

        panel.move_cursor(Motion::End, false);
        assert_eq!(panel.cursor(), 2);
    }

    #[test]
    fn page_movement_uses_the_visible_height() {
        let mut panel = panel_with(10);
        panel.set_visible_rows(3);

        panel.move_cursor(Motion::PageDown, false);
        assert_eq!(panel.cursor(), 3);

        panel.move_cursor(Motion::PageUp, false);
        assert_eq!(panel.cursor(), 0);

        panel.move_cursor(Motion::End, false);
        panel.move_cursor(Motion::PageUp, false);
        assert_eq!(panel.cursor(), 6);
    }

    #[test]
    fn scrolling_follows_the_cursor() {
        let mut panel = panel_with(10);
        panel.set_visible_rows(3);

        panel.move_cursor(Motion::End, false);

        assert_eq!(panel.cursor(), 9);
        assert_eq!(panel.scroll(), 7);

        panel.move_cursor(Motion::Home, false);

        assert_eq!(panel.cursor(), 0);
        assert_eq!(panel.scroll(), 0);
    }

    #[test]
    fn scroll_is_clamped_when_entries_shrink() {
        let mut panel = panel_with(10);
        panel.set_visible_rows(3);
        panel.move_cursor(Motion::End, false);

        panel.set_entries(vec![entry("only")]);
        panel.reconcile(false);

        assert_eq!(panel.cursor(), 0);
        assert_eq!(panel.scroll(), 0);
    }

    #[test]
    fn empty_panel_ignores_movement_and_marking() {
        let mut panel = Panel::new();
        panel.set_visible_rows(5);

        panel.move_cursor(Motion::Down, false);
        panel.move_cursor(Motion::End, false);
        panel.toggle_mark(false);

        assert_eq!(panel.cursor(), 0);
        assert_eq!(panel.scroll(), 0);
        assert_eq!(panel.marked_count(), 0);
    }

    #[test]
    fn marking_toggles_the_current_entry_without_moving_the_cursor() {
        let mut panel = panel_with(3);
        panel.move_cursor(Motion::Down, false);

        panel.toggle_mark(false);

        assert_eq!(panel.cursor(), 1);
        assert!(panel.is_marked("file1"));
        assert_eq!(panel.marked_count(), 1);

        panel.toggle_mark(false);

        assert!(!panel.is_marked("file1"));
        assert_eq!(panel.marked_count(), 0);
    }

    #[test]
    fn hidden_entries_are_filtered_by_default() {
        let mut panel = Panel::new();
        panel.set_entries(vec![
            entry("visible.txt"),
            entry(".hidden.txt"),
            entry("."),
            entry(".."),
        ]);

        assert_eq!(panel.visible_len(false), 3);
        assert_eq!(panel.visible_len(true), 4);
        assert_eq!(panel.entries().len(), 4);
    }

    #[test]
    fn hidden_entries_do_not_extend_navigation() {
        let mut panel = Panel::new();
        panel.set_entries(vec![entry("a.txt"), entry("b.txt"), entry(".hidden")]);
        panel.move_cursor(Motion::End, false);

        assert_eq!(panel.cursor(), 1, "the last visible entry is b.txt");
    }

    #[test]
    fn toggling_visibility_clamps_the_cursor() {
        let mut panel = Panel::new();
        panel.set_entries(vec![entry("visible.txt"), entry(".hidden.txt")]);
        panel.move_cursor(Motion::End, true);
        assert_eq!(panel.cursor(), 1);

        panel.reconcile(false);

        assert_eq!(panel.cursor(), 0);
    }

    #[test]
    fn marks_of_hidden_entries_survive_visibility_changes() {
        let mut panel = Panel::new();
        panel.set_entries(vec![entry(".hidden")]);
        panel.toggle_mark(true);

        panel.reconcile(false);

        assert_eq!(panel.marked_count(), 1);
        assert!(panel.is_marked(".hidden"));
        assert_eq!(panel.visible_len(false), 0);
    }

    #[test]
    fn hidden_navigation_entries_are_not_treated_as_hidden_files() {
        assert!(!entry(".").is_hidden());
        assert!(!entry("..").is_hidden());
        assert!(entry(".profile").is_hidden());
    }

    #[test]
    fn panel_entry_names_are_not_trimmed_or_altered() {
        let item = PanelEntry::new("  spaced name.txt  ", EntryKind::Regular);

        assert_eq!(item.name, "  spaced name.txt  ");
    }
}
