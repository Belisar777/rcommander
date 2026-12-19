//! Virtual results panel for search, analysis and comparison output
//! (feature 087).
//!
//! The model owns the result rows, cursor and scroll offset and is independent
//! of the terminal. Moving the cursor uses the same [`Motion`] vocabulary as
//! the file panels, so keyboard navigation is consistent everywhere.

use std::path::PathBuf;

use crate::panel::Motion;

/// One row shown in the virtual results panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultEntry {
    /// Exact path the row refers to. Opening the row reveals this location in
    /// the active file panel.
    pub path: PathBuf,
    /// Primary display text (usually a relative path or a result line).
    pub label: String,
    /// Secondary detail such as size, encoding, duplicate group or diff line.
    pub detail: String,
    /// True when `path` itself is a directory to reveal directly.
    pub is_directory: bool,
}

impl ResultEntry {
    /// Builds one result row.
    #[must_use]
    pub fn new(path: PathBuf, label: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            path,
            label: label.into(),
            detail: detail.into(),
            is_directory: false,
        }
    }

    /// Marks whether the exact path is a directory.
    #[must_use]
    pub const fn with_directory(mut self, is_directory: bool) -> Self {
        self.is_directory = is_directory;
        self
    }
}

/// Modal virtual panel displaying search or analysis results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VirtualPanel {
    title: String,
    entries: Vec<ResultEntry>,
    summary: String,
    errors: Vec<String>,
    cursor: usize,
    scroll: usize,
    visible_rows: u16,
}

impl VirtualPanel {
    /// Creates a closed-state-independent results panel.
    #[must_use]
    pub fn new(
        title: impl Into<String>,
        entries: Vec<ResultEntry>,
        summary: impl Into<String>,
        errors: Vec<String>,
    ) -> Self {
        Self {
            title: title.into(),
            entries,
            summary: summary.into(),
            errors,
            cursor: 0,
            scroll: 0,
            visible_rows: 1,
        }
    }

    /// Result title such as the search mode name.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    /// All result rows.
    #[must_use]
    pub fn entries(&self) -> &[ResultEntry] {
        &self.entries
    }

    /// Summary line for the result header.
    #[must_use]
    pub fn summary(&self) -> &str {
        &self.summary
    }

    /// Errors collected while running the task.
    #[must_use]
    pub fn errors(&self) -> &[String] {
        &self.errors
    }

    /// True when no row was produced.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Cursor index into [`Self::entries`].
    #[must_use]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// First visible row.
    #[must_use]
    pub fn scroll(&self) -> usize {
        self.scroll
    }

    /// Currently selected row.
    #[must_use]
    pub fn current(&self) -> Option<&ResultEntry> {
        self.entries.get(self.cursor)
    }

    /// Rows available for rendering, used for paging and scrolling.
    pub fn set_visible_rows(&mut self, rows: u16) {
        self.visible_rows = rows.max(1);
        self.reconcile();
    }

    /// Moves the cursor using arrows, page keys, Home or End.
    pub fn move_cursor(&mut self, motion: Motion) {
        if self.entries.is_empty() {
            self.cursor = 0;
            self.scroll = 0;
            return;
        }
        let last = self.entries.len() - 1;
        let page = usize::from(self.visible_rows.max(1));
        self.cursor = match motion {
            Motion::Up => self.cursor.saturating_sub(1),
            Motion::Down => self.cursor.saturating_add(1).min(last),
            Motion::PageUp => self.cursor.saturating_sub(page),
            Motion::PageDown => self.cursor.saturating_add(page).min(last),
            Motion::Home => 0,
            Motion::End => last,
        };
        self.reconcile();
    }

    fn reconcile(&mut self) {
        let len = self.entries.len();
        if len == 0 {
            self.cursor = 0;
            self.scroll = 0;
            return;
        }
        self.cursor = self.cursor.min(len - 1);
        let rows = usize::from(self.visible_rows.max(1));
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

    fn panel(count: usize) -> VirtualPanel {
        VirtualPanel::new(
            "Name",
            (0..count)
                .map(|index| {
                    ResultEntry::new(
                        PathBuf::from(format!("/tmp/file{index}")),
                        format!("file{index}"),
                        "",
                    )
                })
                .collect(),
            format!("{count} results"),
            Vec::new(),
        )
    }

    #[test]
    fn navigation_covers_arrows_pages_home_and_end() {
        let mut panel = panel(30);
        panel.set_visible_rows(5);

        panel.move_cursor(Motion::Down);
        assert_eq!(panel.cursor(), 1);
        panel.move_cursor(Motion::PageDown);
        assert_eq!(panel.cursor(), 6);
        assert_eq!(panel.scroll(), 2);
        panel.move_cursor(Motion::PageUp);
        assert_eq!(panel.cursor(), 1);
        assert_eq!(panel.scroll(), 1);
        panel.move_cursor(Motion::End);
        assert_eq!(panel.cursor(), 29);
        assert_eq!(panel.scroll(), 25);
        panel.move_cursor(Motion::Home);
        assert_eq!(panel.cursor(), 0);
        assert_eq!(panel.scroll(), 0);
        panel.move_cursor(Motion::Up);
        assert_eq!(panel.cursor(), 0);
    }

    #[test]
    fn empty_panel_has_no_current_entry_and_stays_at_zero() {
        let mut panel = panel(0);
        panel.move_cursor(Motion::End);
        panel.move_cursor(Motion::Down);
        assert!(panel.is_empty());
        assert_eq!(panel.cursor(), 0);
        assert_eq!(panel.scroll(), 0);
        assert!(panel.current().is_none());
    }

    #[test]
    fn current_entry_keeps_exact_path() {
        let mut panel = panel(2);
        panel.move_cursor(Motion::Down);
        assert_eq!(
            panel.current().expect("current").path,
            PathBuf::from("/tmp/file1")
        );
        assert_eq!(panel.summary(), "2 results");
        assert_eq!(panel.title(), "Name");
    }
}
