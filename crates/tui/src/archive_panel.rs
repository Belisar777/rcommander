//! Read-only virtual panel for browsing archive contents (features 090–093,
//! 095–096, 107).
//!
//! The archive crate validates every entry before this model sees it, so the
//! panel only navigates relative paths that are already free of traversal and
//! absolute components. Navigation, marks and cursor state stay independent of
//! the terminal and of filesystem writes; the original file panel is never
//! modified while an archive is open, so closing the panel preserves its
//! cursor, marks and quick filter.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use rcommander_archive::{ArchiveEntry, ArchiveFormat};

use crate::columns::size_label;
use crate::panel::{Motion, PanelId};

/// One visible child row inside the current archive directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveRow {
    /// Path relative to the archive root.
    pub relative_path: PathBuf,
    /// Display name of this child.
    pub name: String,
    /// Secondary detail such as `<DIR>`, size or symlink target.
    pub detail: String,
    /// True when Enter navigates into this child.
    pub is_directory: bool,
}

/// Modal archive browser over one validated archive listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivePanel {
    archive_path: PathBuf,
    format: ArchiveFormat,
    entries: Vec<ArchiveEntry>,
    source_panel: PanelId,
    prefix: PathBuf,
    rows: Vec<ArchiveRow>,
    cursor: usize,
    scroll: usize,
    visible_rows: u16,
    marked: BTreeSet<PathBuf>,
    error: Option<String>,
}

impl ArchivePanel {
    /// Builds the panel at the archive root.
    #[must_use]
    pub fn new(
        archive_path: PathBuf,
        format: ArchiveFormat,
        entries: Vec<ArchiveEntry>,
        source_panel: PanelId,
    ) -> Self {
        let rows = build_rows(&entries, Path::new(""));
        Self {
            archive_path,
            format,
            entries,
            source_panel,
            prefix: PathBuf::new(),
            rows,
            cursor: 0,
            scroll: 0,
            visible_rows: 1,
            marked: BTreeSet::new(),
            error: None,
        }
    }

    /// Exact archive path.
    #[must_use]
    pub fn archive_path(&self) -> &Path {
        &self.archive_path
    }

    /// Detected archive format.
    #[must_use]
    pub fn format(&self) -> ArchiveFormat {
        self.format
    }

    /// Panel from which the archive was opened.
    #[must_use]
    pub fn source_panel(&self) -> PanelId {
        self.source_panel
    }

    /// Current directory relative to the archive root (empty at root).
    #[must_use]
    pub fn prefix(&self) -> &Path {
        &self.prefix
    }

    /// Visible rows in the current archive directory.
    #[must_use]
    pub fn rows(&self) -> &[ArchiveRow] {
        &self.rows
    }

    /// Total number of validated archive entries.
    #[must_use]
    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    /// Cursor index into [`Self::rows`].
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
    pub fn current(&self) -> Option<&ArchiveRow> {
        self.rows.get(self.cursor)
    }

    /// Number of marked relative paths.
    #[must_use]
    pub fn marked_count(&self) -> usize {
        self.marked.len()
    }

    /// True when this relative path is marked.
    #[must_use]
    pub fn is_marked(&self, path: &Path) -> bool {
        self.marked.contains(path)
    }

    /// Error from the latest background archive operation, if any.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Records an operation error for the panel footer.
    pub fn set_error(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
    }

    /// Clears the operation error.
    pub fn clear_error(&mut self) {
        self.error = None;
    }

    /// Panel title including the exact archive path.
    #[must_use]
    pub fn title(&self) -> String {
        self.archive_path.display().to_string()
    }

    /// Header summary for the current archive directory.
    #[must_use]
    pub fn summary(&self) -> String {
        let position = if self.rows.is_empty() {
            "0/0".to_owned()
        } else {
            format!("{}/{}", self.cursor.saturating_add(1), self.rows.len())
        };
        let location = if self.prefix.as_os_str().is_empty() {
            "/".to_owned()
        } else {
            format!("/{}", self.prefix.display())
        };
        let mut summary = format!(
            "{} · {location} · {position} · {} entries",
            self.format,
            self.entries.len()
        );
        if !self.marked.is_empty() {
            summary.push_str(&format!(" · {} marked", self.marked.len()));
        }
        summary
    }

    /// Rows available for rendering, used for paging and scrolling.
    pub fn set_visible_rows(&mut self, rows: u16) {
        self.visible_rows = rows.max(1);
        self.reconcile();
    }

    /// Moves the cursor using arrows, page keys, Home or End.
    pub fn move_cursor(&mut self, motion: Motion) {
        if self.rows.is_empty() {
            self.cursor = 0;
            self.scroll = 0;
            return;
        }
        let last = self.rows.len() - 1;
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
        self.error = None;
    }

    /// Toggles the mark on the current row.
    ///
    /// Marks are stored by relative archive path so navigating to another
    /// directory does not lose them.
    pub fn toggle_mark(&mut self) -> bool {
        let Some(row) = self.current().cloned() else {
            return false;
        };
        if !self.marked.remove(&row.relative_path) {
            self.marked.insert(row.relative_path);
        }
        self.error = None;
        true
    }

    /// Enters the selected directory.
    ///
    /// Returns false when no row is selected or the selected row is a file;
    /// the caller shows an honest notice instead of opening an internal viewer.
    pub fn enter_selected(&mut self) -> bool {
        let Some(row) = self.current().cloned() else {
            return false;
        };
        if !row.is_directory {
            return false;
        }
        // The row path is assembled from validated archive components, and
        // every component is a normal name, so the new prefix stays inside the
        // archive root.
        if !is_safe_relative(&row.relative_path) {
            self.error = Some(format!(
                "Refusing unsafe archive path: {}",
                row.relative_path.display()
            ));
            return false;
        }
        self.prefix = row.relative_path;
        self.rebuild_rows();
        true
    }

    /// Moves one directory up inside the archive.
    ///
    /// Returns false at the archive root.
    pub fn go_parent(&mut self) -> bool {
        if self.prefix.as_os_str().is_empty() {
            return false;
        }
        self.prefix = self
            .prefix
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        self.rebuild_rows();
        true
    }

    /// Relative paths selected for extraction.
    ///
    /// Marked paths win; without marks the current row is selected. Returns
    /// `None` when the archive directory has no selectable row.
    #[must_use]
    pub fn extraction_selection(&self) -> Option<Vec<PathBuf>> {
        if !self.marked.is_empty() {
            return Some(self.marked.iter().cloned().collect());
        }
        self.current().map(|row| vec![row.relative_path.clone()])
    }

    /// Sorted marked relative paths.
    #[must_use]
    pub fn marked_paths(&self) -> Vec<PathBuf> {
        self.marked.iter().cloned().collect()
    }

    fn rebuild_rows(&mut self) {
        self.rows = build_rows(&self.entries, &self.prefix);
        self.cursor = 0;
        self.scroll = 0;
        self.error = None;
    }

    fn reconcile(&mut self) {
        let len = self.rows.len();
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

fn is_safe_relative(path: &Path) -> bool {
    !path.is_absolute()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

fn build_rows(entries: &[ArchiveEntry], prefix: &Path) -> Vec<ArchiveRow> {
    let mut rows: BTreeMap<PathBuf, ArchiveRow> = BTreeMap::new();

    for entry in entries {
        let Ok(rest) = entry.relative_path.strip_prefix(prefix) else {
            continue;
        };
        if rest.as_os_str().is_empty() {
            continue;
        }
        let mut components = rest.components();
        let Some(Component::Normal(first)) = components.next() else {
            continue;
        };
        let direct = components.next().is_none();
        let child_path = if prefix.as_os_str().is_empty() {
            PathBuf::from(first)
        } else {
            prefix.join(first)
        };
        let name = first.to_string_lossy().into_owned();

        if direct {
            let detail = if entry.is_directory {
                "<DIR>".to_owned()
            } else if entry.is_symlink {
                format!(
                    "-> {}",
                    entry
                        .symlink_target
                        .as_deref()
                        .map_or_else(|| "?".to_owned(), |target| target.display().to_string())
                )
            } else {
                size_label(entry.size)
            };
            let row = ArchiveRow {
                relative_path: child_path.clone(),
                name,
                detail,
                is_directory: entry.is_directory,
            };
            if rows
                .get(&child_path)
                .is_some_and(|existing| existing.is_directory && !row.is_directory)
            {
                continue;
            }
            rows.insert(child_path, row);
        } else {
            rows.entry(child_path.clone())
                .or_insert_with(|| ArchiveRow {
                    relative_path: child_path,
                    name,
                    detail: "<DIR>".to_owned(),
                    is_directory: true,
                });
        }
    }

    rows.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, is_directory: bool, size: u64) -> ArchiveEntry {
        ArchiveEntry {
            relative_path: PathBuf::from(path),
            source_path: PathBuf::from(path),
            name: PathBuf::from(path)
                .file_name()
                .map(std::ffi::OsString::from)
                .unwrap_or_default(),
            is_directory,
            is_symlink: false,
            symlink_target: None,
            size,
            mode: None,
        }
    }

    fn panel() -> ArchivePanel {
        ArchivePanel::new(
            PathBuf::from("/tmp/example.zip"),
            ArchiveFormat::Zip,
            vec![
                entry("docs", true, 0),
                entry("docs/readme.txt", false, 12),
                entry("docs/sub", true, 0),
                entry("docs/sub/deep.txt", false, 3),
                entry("top.txt", false, 5),
                entry("implicit/child.txt", false, 1),
            ],
            PanelId::Left,
        )
    }

    #[test]
    fn root_rows_include_explicit_and_implicit_directories() {
        let panel = panel();
        let names: Vec<_> = panel.rows().iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, vec!["docs", "implicit", "top.txt"]);
        assert!(panel.rows()[0].is_directory);
        assert!(panel.rows()[1].is_directory);
        assert!(!panel.rows()[2].is_directory);
        assert_eq!(panel.rows()[2].detail, "5 B");
        assert_eq!(panel.title(), "/tmp/example.zip");
    }

    #[test]
    fn entering_directories_and_going_parent_stays_inside_archive() {
        let mut panel = panel();
        panel.move_cursor(Motion::Down);
        assert!(panel.enter_selected());
        assert_eq!(panel.prefix(), Path::new("implicit"));
        let names: Vec<_> = panel.rows().iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, vec!["child.txt"]);
        assert!(
            !panel.enter_selected(),
            "files do not enter an internal viewer"
        );
        assert!(panel.go_parent());
        assert_eq!(panel.prefix(), Path::new(""));

        panel.move_cursor(Motion::Home);
        assert!(panel.enter_selected());
        assert_eq!(panel.prefix(), Path::new("docs"));
        panel.move_cursor(Motion::Down);
        assert!(panel.enter_selected());
        assert_eq!(panel.prefix(), Path::new("docs/sub"));
        assert!(panel.go_parent());
        assert_eq!(panel.prefix(), Path::new("docs"));
        assert!(panel.go_parent());
        assert!(!panel.go_parent());
    }

    #[test]
    fn marks_persist_across_navigation_and_drive_selection() {
        let mut panel = panel();
        panel.move_cursor(Motion::End);
        assert!(panel.toggle_mark());
        assert!(panel.is_marked(Path::new("top.txt")));
        panel.move_cursor(Motion::Home);
        assert!(panel.enter_selected());
        panel.move_cursor(Motion::Home);
        assert!(panel.toggle_mark());
        assert_eq!(panel.marked_count(), 2);
        assert_eq!(
            panel.extraction_selection(),
            Some(vec![
                PathBuf::from("docs/readme.txt"),
                PathBuf::from("top.txt")
            ])
        );
    }

    #[test]
    fn cursor_scroll_and_empty_directory_are_safe() {
        let mut panel = panel();
        panel.set_visible_rows(2);
        panel.move_cursor(Motion::Down);
        panel.move_cursor(Motion::Down);
        assert_eq!(panel.cursor(), 2);
        assert_eq!(panel.scroll(), 1);
        panel.move_cursor(Motion::End);
        assert_eq!(panel.cursor(), 2);
        panel.move_cursor(Motion::Home);
        assert_eq!(panel.cursor(), 0);

        let empty = ArchivePanel::new(
            PathBuf::from("/tmp/empty.tar"),
            ArchiveFormat::Tar,
            Vec::new(),
            PanelId::Right,
        );
        assert!(empty.rows().is_empty());
        assert!(empty.extraction_selection().is_none());
    }
}
