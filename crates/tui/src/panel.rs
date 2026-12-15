//! Panel view model: entries, sorting, filtering, cursor, scrolling, marks,
//! hidden files and directory history (features 001, 006, 007, 008, 009, 012).
//!
//! The TUI renders two panels side by side. This module only describes what a
//! panel shows; loading directory contents and metadata is the local backend's
//! job and arrives in stage 2. Hidden entries and the quick filter are applied
//! here so the view has a single, testable definition of what is visible.
//! See ADR-017, ADR-018 and ADR-019.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rcommander_config::SortKey;

use crate::history::DirectoryHistory;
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
    /// Size in bytes when the backend knows it (feature 007).
    pub size: Option<u64>,
    /// Modification time when the backend knows it (feature 007).
    pub modified: Option<SystemTime>,
}

impl PanelEntry {
    /// Creates an entry without metadata.
    #[must_use]
    pub fn new(name: impl Into<String>, kind: EntryKind) -> Self {
        Self {
            name: name.into(),
            kind,
            size: None,
            modified: None,
        }
    }

    /// Adds a known size.
    #[must_use]
    pub fn with_size(mut self, size: u64) -> Self {
        self.size = Some(size);
        self
    }

    /// Adds a known modification time.
    #[must_use]
    pub fn with_modified(mut self, modified: SystemTime) -> Self {
        self.modified = Some(modified);
        self
    }

    /// True when the entry is hidden by convention.
    ///
    /// `.` and `..` are navigation entries, not hidden files.
    #[must_use]
    pub fn is_hidden(&self) -> bool {
        self.name.starts_with('.') && self.name != "." && self.name != ".."
    }

    /// Extension after the last dot, when it is a real extension.
    ///
    /// Dotfiles such as `.profile` have no extension, matching `ls` behaviour.
    #[must_use]
    pub fn extension(&self) -> Option<&str> {
        if self.name == "." || self.name == ".." {
            return None;
        }

        let (stem, extension) = self.name.rsplit_once('.')?;
        if stem.is_empty() || extension.is_empty() {
            None
        } else {
            Some(extension)
        }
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
    sort_key: SortKey,
    filter: String,
    history: DirectoryHistory,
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

    /// Current directory recorded in the panel history, if any.
    #[must_use]
    pub fn current_directory(&self) -> Option<&Path> {
        self.history.current()
    }

    /// Read-only access to the directory history (feature 012).
    #[must_use]
    pub fn history(&self) -> &DirectoryHistory {
        &self.history
    }

    /// Navigates the panel to `path` and records it in the directory history.
    ///
    /// The old listing is cleared immediately so entries from the previous
    /// directory cannot be shown under the new path; the local backend fills
    /// the new listing in stage 2. Visiting the current directory is a no-op.
    pub fn visit_directory(&mut self, path: impl Into<PathBuf>) {
        let path = path.into();
        if self.history.current() == Some(path.as_path()) {
            return;
        }
        self.history.visit(path);
        self.clear_listing();
    }

    /// Moves back in history and clears the stale listing.
    ///
    /// Returns the new directory, or `None` when there is no older entry.
    pub fn history_back(&mut self) -> Option<PathBuf> {
        let path = self.history.back()?.to_path_buf();
        self.clear_listing();
        Some(path)
    }

    /// Moves forward in history and clears the stale listing.
    ///
    /// Returns the new directory, or `None` when there is no newer entry.
    pub fn history_forward(&mut self) -> Option<PathBuf> {
        let path = self.history.forward()?.to_path_buf();
        self.clear_listing();
        Some(path)
    }

    /// Entries visible under the current hidden-file setting and filter,
    /// sorted by the active sort key.
    #[must_use]
    pub fn visible_entries(&self, show_hidden: bool) -> Vec<&PanelEntry> {
        let filter = self.filter.to_lowercase();
        let mut visible: Vec<&PanelEntry> = self
            .entries
            .iter()
            .filter(|entry| show_hidden || !entry.is_hidden())
            .filter(|entry| filter.is_empty() || entry.name.to_lowercase().contains(&filter))
            .collect();

        visible.sort_by(|left, right| self.compare(left, right));
        visible
    }

    /// Number of entries visible under the current hidden-file setting and
    /// filter.
    #[must_use]
    pub fn visible_len(&self, show_hidden: bool) -> usize {
        let filter = self.filter.to_lowercase();

        self.entries
            .iter()
            .filter(|entry| show_hidden || !entry.is_hidden())
            .filter(|entry| filter.is_empty() || entry.name.to_lowercase().contains(&filter))
            .count()
    }

    /// Active sort key.
    #[must_use]
    pub fn sort_key(&self) -> SortKey {
        self.sort_key
    }

    /// Current quick-filter text.
    #[must_use]
    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// Changes the sort key while keeping the current entry selected when it
    /// is still visible.
    pub fn set_sort_key(&mut self, sort_key: SortKey, show_hidden: bool) {
        let current = self
            .current_entry(show_hidden)
            .map(|entry| entry.name.clone());
        self.sort_key = sort_key;
        self.restore_cursor(current, show_hidden);
    }

    /// Replaces the quick-filter text while keeping the current entry
    /// selected when it still matches.
    pub fn set_filter(&mut self, filter: impl Into<String>, show_hidden: bool) {
        let current = self
            .current_entry(show_hidden)
            .map(|entry| entry.name.clone());
        self.filter = filter.into();
        self.restore_cursor(current, show_hidden);
    }

    /// Clears the quick filter.
    pub fn clear_filter(&mut self, show_hidden: bool) {
        self.set_filter(String::new(), show_hidden);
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

    fn restore_cursor(&mut self, previous: Option<String>, show_hidden: bool) {
        self.reconcile(show_hidden);

        let Some(name) = previous else {
            return;
        };

        if let Some(index) = self
            .visible_entries(show_hidden)
            .iter()
            .position(|entry| entry.name == name)
        {
            self.cursor = index;
        } else {
            self.cursor = self
                .cursor
                .min(self.visible_len(show_hidden).saturating_sub(1));
        }

        let len = self.visible_len(show_hidden);
        if len > 0 {
            self.adjust_scroll(len);
        }
    }

    fn compare(&self, left: &PanelEntry, right: &PanelEntry) -> Ordering {
        let left_dir = matches!(left.kind, EntryKind::Directory);
        let right_dir = matches!(right.kind, EntryKind::Directory);

        if left_dir != right_dir {
            return if left_dir {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }

        let primary = match self.sort_key {
            SortKey::Name => Ordering::Equal,
            SortKey::Size => compare_optional(left.size, right.size),
            SortKey::Date => compare_optional(left.modified, right.modified),
            SortKey::Extension => compare_extensions(left, right),
        };

        primary.then_with(|| compare_names(left, right))
    }

    fn clear_listing(&mut self) {
        self.entries.clear();
        self.cursor = 0;
        self.scroll = 0;
        self.marked.clear();
        self.filter.clear();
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

fn compare_optional<T: Ord>(left: Option<T>, right: Option<T>) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) => left.cmp(&right),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn compare_extensions(left: &PanelEntry, right: &PanelEntry) -> Ordering {
    let left = left.extension().map(str::to_lowercase);
    let right = right.extension().map(str::to_lowercase);

    compare_optional(left, right)
}

fn compare_names(left: &PanelEntry, right: &PanelEntry) -> Ordering {
    left.name
        .to_lowercase()
        .cmp(&right.name.to_lowercase())
        .then_with(|| left.name.cmp(&right.name))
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

    #[test]
    fn extensions_are_derived_from_the_last_dot() {
        assert_eq!(entry("photo.tar.gz").extension(), Some("gz"));
        assert_eq!(entry("notes.txt").extension(), Some("txt"));
        assert_eq!(entry("README").extension(), None);
        assert_eq!(entry(".profile").extension(), None);
        assert_eq!(entry("trailing.").extension(), None);
        assert_eq!(entry(".").extension(), None);
        assert_eq!(entry("..").extension(), None);
    }

    #[test]
    fn name_sort_is_case_insensitive_and_groups_directories_first() {
        let mut panel = Panel::new();
        panel.set_entries(vec![
            entry("beta.txt"),
            PanelEntry::new("zeta", EntryKind::Directory),
            entry("Alpha.txt"),
            entry("alpha.txt"),
        ]);

        let names: Vec<&str> = panel
            .visible_entries(false)
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();

        assert_eq!(names, vec!["zeta", "Alpha.txt", "alpha.txt", "beta.txt"]);
    }

    #[test]
    fn size_sort_puts_known_sizes_first_and_missing_metadata_last() {
        let mut panel = Panel::new();
        panel.set_entries(vec![
            entry("large").with_size(300),
            entry("missing"),
            entry("small").with_size(100),
            entry("medium").with_size(200),
        ]);
        panel.set_sort_key(SortKey::Size, false);

        let names: Vec<&str> = panel
            .visible_entries(false)
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();

        assert_eq!(names, vec!["small", "medium", "large", "missing"]);
    }

    #[test]
    fn date_sort_uses_modification_time_and_missing_metadata_last() {
        let mut panel = Panel::new();
        panel.set_entries(vec![
            entry("new").with_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(3)),
            entry("missing"),
            entry("old").with_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1)),
        ]);
        panel.set_sort_key(SortKey::Date, false);

        let names: Vec<&str> = panel
            .visible_entries(false)
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();

        assert_eq!(names, vec!["old", "new", "missing"]);
    }

    #[test]
    fn extension_sort_is_case_insensitive_and_puts_missing_extensions_last() {
        let mut panel = Panel::new();
        panel.set_entries(vec![
            entry("b.TXT"),
            entry("plain"),
            entry("a.md"),
            entry(".hidden"),
        ]);
        panel.set_sort_key(SortKey::Extension, true);

        let names: Vec<&str> = panel
            .visible_entries(true)
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();

        assert_eq!(names, vec!["a.md", "b.TXT", ".hidden", "plain"]);
    }

    #[test]
    fn sort_keeps_the_current_entry_selected() {
        let mut panel = Panel::new();
        panel.set_entries(vec![
            entry("b").with_size(300),
            entry("a").with_size(100),
            entry("c").with_size(200),
        ]);
        panel.move_cursor(Motion::Down, false);
        assert_eq!(
            panel.current_entry(false).map(|entry| entry.name.as_str()),
            Some("b")
        );

        panel.set_sort_key(SortKey::Size, false);

        assert_eq!(
            panel.current_entry(false).map(|entry| entry.name.as_str()),
            Some("b")
        );
        assert_eq!(panel.cursor(), 2);
    }

    #[test]
    fn quick_filter_matches_names_case_insensitively() {
        let mut panel = Panel::new();
        panel.set_entries(vec![
            entry("Alpha.txt"),
            entry("beta.txt"),
            entry("gamma.md"),
        ]);

        panel.set_filter("AL", false);
        assert_eq!(panel.visible_len(false), 1);
        assert_eq!(
            panel.current_entry(false).map(|entry| entry.name.as_str()),
            Some("Alpha.txt")
        );

        panel.set_filter("zzz", false);
        assert_eq!(panel.visible_len(false), 0);

        panel.clear_filter(false);
        assert_eq!(panel.visible_len(false), 3);
        assert_eq!(panel.filter(), "");
    }

    #[test]
    fn quick_filter_keeps_the_current_entry_when_it_still_matches() {
        let mut panel = Panel::new();
        panel.set_entries(vec![entry("alpha"), entry("beta"), entry("gamma")]);
        panel.move_cursor(Motion::Down, false);

        panel.set_filter("beta", false);

        assert_eq!(
            panel.current_entry(false).map(|entry| entry.name.as_str()),
            Some("beta")
        );
        assert_eq!(panel.cursor(), 0);
    }

    #[test]
    fn quick_filter_is_applied_after_the_hidden_file_rule() {
        let mut panel = Panel::new();
        panel.set_entries(vec![entry(".hidden"), entry("visible")]);

        panel.set_filter("hidden", false);
        assert_eq!(panel.visible_len(false), 0);

        panel.set_filter("hidden", true);
        assert_eq!(panel.visible_len(true), 1);
    }

    #[test]
    fn marks_survive_filtering_and_sorting() {
        let mut panel = Panel::new();
        panel.set_entries(vec![entry("b"), entry("a"), entry("c")]);
        panel.move_cursor(Motion::Down, false);
        panel.toggle_mark(false);

        panel.set_filter("b", false);
        panel.set_sort_key(SortKey::Size, false);

        assert!(panel.is_marked("b"));
        assert_eq!(panel.marked_count(), 1);
    }

    #[test]
    fn visiting_a_directory_records_history_and_clears_stale_state() {
        let mut panel = Panel::new();
        panel.set_sort_key(SortKey::Size, false);
        panel.set_entries(vec![entry("old")]);
        panel.set_filter("o", false);
        panel.toggle_mark(false);

        panel.visit_directory("/tmp");

        assert_eq!(panel.current_directory(), Some(Path::new("/tmp")));
        assert!(panel.entries().is_empty());
        assert_eq!(panel.filter(), "");
        assert_eq!(panel.marked_count(), 0);
        assert_eq!(panel.sort_key(), SortKey::Size, "sort preference survives");
    }

    #[test]
    fn visiting_the_same_directory_keeps_the_listing() {
        let mut panel = Panel::new();
        panel.visit_directory("/tmp");
        panel.set_entries(vec![entry("kept")]);

        panel.visit_directory("/tmp");

        assert_eq!(panel.entries().len(), 1);
        assert_eq!(panel.history().len(), 1);
    }

    #[test]
    fn panel_history_back_and_forward_return_paths() {
        let mut panel = Panel::new();
        panel.visit_directory("/one");
        panel.visit_directory("/two");

        assert_eq!(panel.history_back(), Some(PathBuf::from("/one")));
        assert_eq!(panel.current_directory(), Some(Path::new("/one")));
        assert_eq!(panel.history_back(), None);
        assert_eq!(panel.history_forward(), Some(PathBuf::from("/two")));
        assert_eq!(panel.history_forward(), None);
        assert_eq!(panel.current_directory(), Some(Path::new("/two")));
    }

    #[test]
    fn panel_history_keeps_non_utf8_paths() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let raw = PathBuf::from(OsString::from_vec(vec![b'/', 0xff, b'x']));
        let mut panel = Panel::new();
        panel.visit_directory(raw.clone());

        assert_eq!(panel.current_directory(), Some(raw.as_path()));
    }
}
