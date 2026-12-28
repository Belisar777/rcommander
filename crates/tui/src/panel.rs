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
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rcommander_config::SortKey;
use rcommander_core::{FileEntry, FileKind};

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
    /// File name as displayed to the user (lossy for non-UTF-8 names).
    pub name: String,
    /// File type that drives the highlight color.
    pub kind: EntryKind,
    /// Exact path used by file operations.
    pub path: PathBuf,
    /// True when entering the entry navigates into a directory.
    pub is_dir: bool,
    /// Size in bytes when the backend knows it (feature 007).
    pub size: Option<u64>,
    /// Modification time when the backend knows it (feature 007).
    pub modified: Option<SystemTime>,
    /// Permission bits without the file type when known (feature 043).
    pub permissions: Option<u32>,
    /// Owning user id when known (feature 044).
    pub uid: Option<u32>,
    /// Owning group id when known (feature 044).
    pub gid: Option<u32>,
}

impl PanelEntry {
    /// Creates an entry without metadata.
    #[must_use]
    pub fn new(name: impl Into<String>, kind: EntryKind) -> Self {
        let name = name.into();
        Self {
            path: PathBuf::from(&name),
            name,
            kind,
            is_dir: kind == EntryKind::Directory,
            size: None,
            modified: None,
            permissions: None,
            uid: None,
            gid: None,
        }
    }

    /// Builds a view entry from backend data.
    ///
    /// The display name may lose invalid UTF-8, but `path` stays exact so
    /// later operations never depend on the rendered text.
    #[must_use]
    pub fn from_file_entry(entry: &FileEntry) -> Self {
        let name = entry.display_name();
        let metadata = entry.metadata.as_ref();
        let kind = match metadata.map(|metadata| metadata.kind) {
            Some(FileKind::Directory) => EntryKind::Directory,
            Some(FileKind::Symlink) => EntryKind::Symlink,
            Some(FileKind::Regular)
                if metadata.is_some_and(|metadata| metadata.is_executable()) =>
            {
                EntryKind::Executable
            }
            Some(FileKind::Regular) if is_archive_name(&name) => EntryKind::Archive,
            _ => EntryKind::Regular,
        };

        Self {
            name,
            kind,
            path: entry.path.clone(),
            is_dir: entry.is_directory(),
            size: metadata.map(|metadata| metadata.size),
            modified: metadata.and_then(|metadata| metadata.modified),
            permissions: metadata.map(|metadata| metadata.permissions & 0o7777),
            uid: metadata.map(|metadata| metadata.uid),
            gid: metadata.map(|metadata| metadata.gid),
        }
    }

    /// True when the entry navigates into a directory.
    #[must_use]
    pub const fn is_directory(&self) -> bool {
        self.is_dir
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

    /// Adds known permission bits.
    #[must_use]
    pub fn with_permissions(mut self, permissions: u32) -> Self {
        self.permissions = Some(permissions & 0o7777);
        self
    }

    /// Adds a known owning user and group.
    #[must_use]
    pub fn with_owner(mut self, uid: u32, gid: u32) -> Self {
        self.uid = Some(uid);
        self.gid = Some(gid);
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
        self.path
            .extension()
            .and_then(|extension| extension.to_str())
            .filter(|extension| !extension.is_empty())
    }
}

/// Contents and navigation state of one panel.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Panel {
    entries: Vec<PanelEntry>,
    cursor: usize,
    scroll: usize,
    marked: BTreeSet<PathBuf>,
    visible_rows: u16,
    sort_key: SortKey,
    filter: String,
    history: DirectoryHistory,
    pending_listing: Option<PathBuf>,
    pending_focus: Option<PathBuf>,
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
        self.pending_listing = None;
    }

    /// Requests the current directory to be listed again without clearing
    /// the old entries first.
    pub fn request_reload(&mut self) {
        if let Some(path) = self.current_directory().map(Path::to_path_buf) {
            self.pending_listing = Some(path);
        }
    }

    /// Takes the pending listing request, if any.
    #[must_use]
    pub fn take_listing_request(&mut self) -> Option<PathBuf> {
        self.pending_listing.take()
    }

    /// Requests the cursor to move to `path` once the next listing arrives.
    ///
    /// Used after a successful creation so the new entry stays selected. If
    /// the filter or the hidden-file setting hides it, the cursor keeps its
    /// reconciled position instead.
    pub fn request_focus(&mut self, path: PathBuf) {
        self.pending_focus = Some(path);
    }

    /// Takes the pending focus request, if any.
    #[must_use]
    pub fn take_focus_request(&mut self) -> Option<PathBuf> {
        self.pending_focus.take()
    }

    /// Moves the cursor to the visible entry with this exact path.
    ///
    /// Returns false when the entry is not visible, in which case the cursor
    /// is left unchanged.
    pub fn focus_path(&mut self, path: &Path, show_hidden: bool) -> bool {
        let index = self
            .visible_entries(show_hidden)
            .iter()
            .position(|entry| entry.path == path);

        match index {
            Some(index) => {
                self.set_cursor(index, show_hidden);
                true
            }
            None => false,
        }
    }

    /// True when `directory` is still the directory this panel shows.
    #[must_use]
    pub fn is_current_directory(&self, directory: &Path) -> bool {
        self.current_directory() == Some(directory)
    }

    /// Applies a listing when it still belongs to the current directory.
    ///
    /// A result that arrives after the user has navigated elsewhere is
    /// discarded, so a slow listing can never overwrite a newer directory.
    /// Returns whether the entries were applied.
    pub fn apply_listing(&mut self, directory: &Path, entries: Vec<PanelEntry>) -> bool {
        if !self.is_current_directory(directory) {
            return false;
        }

        self.set_entries(entries);
        true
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
        self.history.visit(path.clone());
        self.clear_listing();
        self.pending_listing = Some(path);
    }

    /// Resets the panel to `path` after switching to a different backend.
    ///
    /// Unlike [`Panel::visit_directory`], this always clears the stale listing,
    /// marks, filter and directory history even when the path is the same
    /// (for example connecting a panel that already showed local `/`).
    pub fn reset_directory(&mut self, path: impl Into<PathBuf>) {
        let path = path.into();
        self.history = DirectoryHistory::new();
        self.history.visit(path.clone());
        self.clear_listing();
        self.pending_focus = None;
        self.pending_listing = Some(path);
    }

    /// Moves back in history and clears the stale listing.
    ///
    /// Returns the new directory, or `None` when there is no older entry.
    pub fn history_back(&mut self) -> Option<PathBuf> {
        let path = self.history.back()?.to_path_buf();
        self.clear_listing();
        self.pending_listing = Some(path.clone());
        Some(path)
    }

    /// Moves forward in history and clears the stale listing.
    ///
    /// Returns the new directory, or `None` when there is no newer entry.
    pub fn history_forward(&mut self) -> Option<PathBuf> {
        let path = self.history.forward()?.to_path_buf();
        self.clear_listing();
        self.pending_listing = Some(path.clone());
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
            .filter(|entry| filter.is_empty() || path_name_matches(&entry.path, &filter))
            .collect();

        visible.sort_by(|left, right| self.compare(left, right));
        visible
    }

    /// Updates the computed size of listed directory entries with this path.
    ///
    /// Returns true when at least one directory entry matched. Cursor,
    /// scroll and marks are untouched.
    pub fn set_directory_size(&mut self, path: &Path, size: u64) -> bool {
        let mut updated = false;
        for entry in &mut self.entries {
            if entry.is_dir && entry.path == path {
                entry.size = Some(size);
                updated = true;
            }
        }
        updated
    }

    /// Number of entries visible under the current hidden-file setting and
    /// filter.
    #[must_use]
    pub fn visible_len(&self, show_hidden: bool) -> usize {
        let filter = self.filter.to_lowercase();

        self.entries
            .iter()
            .filter(|entry| show_hidden || !entry.is_hidden())
            .filter(|entry| filter.is_empty() || path_name_matches(&entry.path, &filter))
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
            .map(|entry| entry.path.clone());
        self.sort_key = sort_key;
        self.restore_cursor(current, show_hidden);
    }

    /// Replaces the quick-filter text while keeping the current entry
    /// selected when it still matches.
    pub fn set_filter(&mut self, filter: impl Into<String>, show_hidden: bool) {
        let current = self
            .current_entry(show_hidden)
            .map(|entry| entry.path.clone());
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
    /// Marks are stored by exact path, so hiding, showing or filtering
    /// entries never loses or confuses the selection, and later file
    /// operations never depend on a lossy display name.
    pub fn toggle_mark(&mut self, show_hidden: bool) {
        let Some(path) = self
            .current_entry(show_hidden)
            .map(|entry| entry.path.clone())
        else {
            return;
        };

        if !self.marked.remove(&path) {
            self.marked.insert(path);
        }
    }

    /// True when the entry at this path is marked.
    #[must_use]
    pub fn is_marked(&self, path: &Path) -> bool {
        self.marked.contains(path)
    }

    /// Marked paths, including entries hidden by the filter or dotfiles.
    pub fn marked_paths(&self) -> impl Iterator<Item = &Path> {
        self.marked.iter().map(PathBuf::as_path)
    }

    /// Number of marked entries, including currently hidden ones.
    #[must_use]
    pub fn marked_count(&self) -> usize {
        self.marked.len()
    }

    /// Marks every visible entry whose display name matches `predicate`.
    ///
    /// Hidden and filtered-out entries are not touched. Returns the number of
    /// matching visible entries, including ones that were already marked.
    pub fn mark_matching(&mut self, show_hidden: bool, predicate: impl Fn(&str) -> bool) -> usize {
        self.mark_matching_os(show_hidden, |name| name.to_str().is_some_and(&predicate))
    }

    /// Marks visible entries whose exact OS name matches `predicate`.
    ///
    /// Text predicates should explicitly use [`OsStr::to_str`], which refuses
    /// non-UTF8 names instead of matching a lossy display replacement.
    pub fn mark_matching_os(
        &mut self,
        show_hidden: bool,
        predicate: impl Fn(&OsStr) -> bool,
    ) -> usize {
        let paths: Vec<PathBuf> = self
            .visible_entries(show_hidden)
            .into_iter()
            .filter(|entry| entry.path.file_name().is_some_and(&predicate))
            .map(|entry| entry.path.clone())
            .collect();
        let count = paths.len();
        self.marked.extend(paths);
        count
    }

    /// Toggles marks on every visible entry.
    ///
    /// Hidden and filtered-out entries keep their previous state. Returns the
    /// number of visible entries that were toggled.
    pub fn invert_visible_marks(&mut self, show_hidden: bool) -> usize {
        let paths: Vec<PathBuf> = self
            .visible_entries(show_hidden)
            .into_iter()
            .map(|entry| entry.path.clone())
            .collect();
        let count = paths.len();

        for path in paths {
            if !self.marked.remove(&path) {
                self.marked.insert(path);
            }
        }

        count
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

    fn restore_cursor(&mut self, previous: Option<PathBuf>, show_hidden: bool) {
        self.reconcile(show_hidden);

        let Some(name) = previous else {
            return;
        };

        if let Some(index) = self
            .visible_entries(show_hidden)
            .iter()
            .position(|entry| entry.path == name)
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

fn path_name_matches(path: &Path, filter: &str) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.to_lowercase().contains(filter))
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
    let (Some(left_name), Some(right_name)) = (left.path.file_name(), right.path.file_name())
    else {
        return left.path.cmp(&right.path);
    };
    match (left_name.to_str(), right_name.to_str()) {
        (Some(left_text), Some(right_text)) => left_text
            .to_lowercase()
            .cmp(&right_text.to_lowercase())
            .then_with(|| left_name.cmp(right_name)),
        _ => left_name.cmp(right_name),
    }
}

/// Names that the later archive stage opens instead of passing to GIO.
///
/// Classification is by name only; contents are never inspected here.
fn is_archive_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    [
        ".zip", ".tar", ".tar.gz", ".tgz", ".tar.xz", ".txz", ".7z", ".rar",
    ]
    .iter()
    .any(|suffix| lower.ends_with(suffix))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rcommander_core::FileMetadata;

    fn entry(name: &str) -> PanelEntry {
        PanelEntry::new(name, EntryKind::Regular)
    }

    fn entry_at(name: &str, path: &str) -> PanelEntry {
        let mut entry = PanelEntry::new(name, EntryKind::Regular);
        entry.path = PathBuf::from(path);
        entry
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
        assert!(panel.is_marked(Path::new("file1")));
        assert_eq!(panel.marked_count(), 1);

        panel.toggle_mark(false);

        assert!(!panel.is_marked(Path::new("file1")));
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
        assert!(panel.is_marked(Path::new(".hidden")));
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
    fn quick_filter_does_not_match_lossy_replacement_for_non_utf8_name() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let name = OsString::from_vec(b"bad-\xff.txt".to_vec());
        let path = PathBuf::from("/tmp").join(&name);
        let file_entry = FileEntry::new(name, path, None);
        let mut panel = Panel::new();
        let panel_entry = PanelEntry::from_file_entry(&file_entry);
        assert_eq!(panel_entry.extension(), Some("txt"));
        panel.set_entries(vec![panel_entry]);
        assert_eq!(panel.visible_len(false), 1);

        panel.set_filter("�", false);
        assert_eq!(panel.visible_len(false), 0);
        assert!(panel.visible_entries(false).is_empty());

        panel.clear_filter(false);
        assert_eq!(panel.mark_matching(false, |_| true), 0);
        assert_eq!(panel.marked_count(), 0);
    }

    #[test]
    fn name_sort_orders_non_utf8_names_by_exact_os_bytes() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let first = OsString::from_vec(b"same-\xfe".to_vec());
        let second = OsString::from_vec(b"same-\xff".to_vec());
        let expected_first = PathBuf::from("/tmp").join(&first);
        let expected_second = PathBuf::from("/tmp").join(&second);
        let entries = [first.clone(), second.clone()].map(|name| {
            let path = PathBuf::from("/tmp").join(&name);
            PanelEntry::from_file_entry(&FileEntry::new(name, path, None))
        });
        let mut panel = Panel::new();
        panel.set_entries(entries.into());

        let paths: Vec<&Path> = panel
            .visible_entries(false)
            .iter()
            .map(|entry| entry.path.as_path())
            .collect();
        assert_eq!(
            paths,
            vec![expected_first.as_path(), expected_second.as_path()]
        );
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

        assert!(panel.is_marked(Path::new("b")));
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
    #[test]
    fn visiting_a_directory_requests_a_listing_and_stale_results_are_rejected() {
        let mut panel = Panel::new();
        panel.visit_directory("/one");

        assert_eq!(panel.take_listing_request(), Some(PathBuf::from("/one")));
        assert!(panel.apply_listing(Path::new("/one"), vec![entry("kept")]));
        assert_eq!(panel.visible_len(true), 1);

        panel.visit_directory("/two");
        let _request = panel.take_listing_request();
        assert!(!panel.apply_listing(Path::new("/one"), vec![entry("stale")]));
        assert!(panel.is_empty(true));
        assert_eq!(panel.current_directory(), Some(Path::new("/two")));
    }

    #[test]
    fn reload_keeps_old_entries_until_a_new_listing_arrives() {
        let mut panel = Panel::new();
        panel.visit_directory("/one");
        let _request = panel.take_listing_request();
        panel.set_entries(vec![entry("visible")]);

        panel.request_reload();

        assert_eq!(panel.visible_len(true), 1);
        assert_eq!(panel.take_listing_request(), Some(PathBuf::from("/one")));
    }

    #[test]
    fn backend_entries_map_to_view_kinds_and_exact_paths() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let metadata = FileMetadata {
            kind: FileKind::Regular,
            size: 42,
            modified: None,
            permissions: 0o644,
            uid: 1000,
            gid: 1000,
            link_target: None,
            target_is_directory: false,
        };
        let archive = PanelEntry::from_file_entry(&FileEntry::new(
            OsString::from("photo.TAR.GZ"),
            PathBuf::from("/data/photo.TAR.GZ"),
            Some(metadata.clone()),
        ));
        assert_eq!(archive.kind, EntryKind::Archive);
        assert_eq!(archive.size, Some(42));
        assert_eq!(archive.path, PathBuf::from("/data/photo.TAR.GZ"));

        let executable = PanelEntry::from_file_entry(&FileEntry::new(
            OsString::from("run.sh"),
            PathBuf::from("/data/run.sh"),
            Some(FileMetadata {
                permissions: 0o755,
                ..metadata
            }),
        ));
        assert_eq!(executable.kind, EntryKind::Executable);

        let raw_name = OsString::from_vec(b"raw-\xff.bin".to_vec());
        let raw_path = PathBuf::from(OsString::from_vec(b"/data/raw-\xff.bin".to_vec()));
        let raw = PanelEntry::from_file_entry(&FileEntry::new(raw_name, raw_path.clone(), None));
        assert_eq!(raw.kind, EntryKind::Regular);
        assert_eq!(raw.path, raw_path);
        assert!(!raw.is_directory());
    }

    #[test]
    fn symlink_entries_keep_their_kind_and_navigation_flag() {
        let metadata = FileMetadata {
            kind: FileKind::Symlink,
            size: 6,
            modified: None,
            permissions: 0o777,
            uid: 1000,
            gid: 1000,
            link_target: Some(PathBuf::from("target")),
            target_is_directory: true,
        };
        let link = PanelEntry::from_file_entry(&FileEntry::new(
            std::ffi::OsString::from("link"),
            PathBuf::from("/data/link"),
            Some(metadata),
        ));

        assert_eq!(link.kind, EntryKind::Symlink);
        assert!(link.is_directory());
    }
    #[test]
    fn mask_selection_marks_only_visible_entries() {
        let mut panel = Panel::new();
        panel.set_entries(vec![entry("a.txt"), entry("b.log"), entry(".hidden.txt")]);

        let count = panel.mark_matching(false, |name| name.ends_with(".txt"));

        assert_eq!(count, 1);
        assert_eq!(panel.marked_count(), 1);
        assert!(panel.is_marked(Path::new("a.txt")));
        assert!(!panel.is_marked(Path::new(".hidden.txt")));

        let count = panel.mark_matching(true, |name| name.ends_with(".txt"));
        assert_eq!(count, 2);
        assert!(panel.is_marked(Path::new(".hidden.txt")));
    }

    #[test]
    fn mask_selection_respects_the_quick_filter() {
        let mut panel = Panel::new();
        panel.set_entries(vec![entry("alpha.txt"), entry("beta.txt")]);
        panel.set_filter("alpha", false);

        let count = panel.mark_matching(false, |_| true);

        assert_eq!(count, 1);
        assert!(panel.is_marked(Path::new("alpha.txt")));
        assert!(!panel.is_marked(Path::new("beta.txt")));
    }

    #[test]
    fn inversion_toggles_only_visible_entries() {
        let mut panel = Panel::new();
        panel.set_entries(vec![entry("a"), entry("b"), entry(".hidden")]);
        panel.mark_matching(true, |name| name.starts_with('.'));
        panel.toggle_mark(false);

        let count = panel.invert_visible_marks(false);

        assert_eq!(count, 2);
        assert!(!panel.is_marked(Path::new("a")));
        assert!(panel.is_marked(Path::new("b")));
        assert!(panel.is_marked(Path::new(".hidden")));
        assert_eq!(panel.marked_count(), 2);

        panel.invert_visible_marks(false);
        assert!(panel.is_marked(Path::new("a")));
        assert!(!panel.is_marked(Path::new("b")));
        assert!(panel.is_marked(Path::new(".hidden")));
        assert_eq!(panel.marked_count(), 2);
    }

    #[test]
    fn pending_focus_selects_the_new_entry_after_a_reload() {
        let mut panel = Panel::new();
        panel.visit_directory("/dir");
        assert_eq!(panel.take_listing_request(), Some(PathBuf::from("/dir")));
        panel.request_focus(PathBuf::from("/dir/b"));

        assert!(panel.apply_listing(
            Path::new("/dir"),
            vec![
                entry_at("a", "/dir/a"),
                entry_at("b", "/dir/b"),
                entry_at("c", "/dir/c"),
            ]
        ));

        let path = panel.take_focus_request().expect("focus request");
        assert!(panel.focus_path(&path, false));
        assert_eq!(
            panel.current_entry(false).map(|entry| entry.name.as_str()),
            Some("b")
        );
        assert!(panel.take_focus_request().is_none());
    }

    #[test]
    fn focus_path_keeps_the_cursor_when_the_entry_is_not_visible() {
        let mut panel = Panel::new();
        panel.set_entries(vec![entry("a"), entry("b")]);
        panel.set_filter("a", false);

        assert!(!panel.focus_path(Path::new("b"), false));
        assert_eq!(
            panel.current_entry(false).map(|entry| entry.name.as_str()),
            Some("a")
        );
    }
}
