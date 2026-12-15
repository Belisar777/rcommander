//! Per-panel directory history (feature 012).
//!
//! Paths are stored as [`PathBuf`], so non-UTF-8 directory names survive a
//! round trip through history. The history has a cursor: visiting a new
//! directory after going back truncates the forward entries, matching normal
//! browser-style history.

use std::path::{Path, PathBuf};

/// Back/forward history of one panel.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DirectoryHistory {
    entries: Vec<PathBuf>,
    index: Option<usize>,
}

impl DirectoryHistory {
    /// Creates an empty history.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Current directory, if any directory has been visited.
    #[must_use]
    pub fn current(&self) -> Option<&Path> {
        self.index
            .and_then(|index| self.entries.get(index))
            .map(PathBuf::as_path)
    }

    /// All remembered directories in chronological order.
    #[must_use]
    pub fn entries(&self) -> &[PathBuf] {
        &self.entries
    }

    /// Number of remembered directories.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when no directory has been visited.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// True when going back would move to another directory.
    #[must_use]
    pub fn can_go_back(&self) -> bool {
        self.index.is_some_and(|index| index > 0)
    }

    /// True when going forward would move to another directory.
    #[must_use]
    pub fn can_go_forward(&self) -> bool {
        self.index
            .is_some_and(|index| index + 1 < self.entries.len())
    }

    /// Records a visit to `path`.
    ///
    /// Repeating the current directory does not add a duplicate entry; going
    /// to a different directory discards forward entries.
    pub fn visit(&mut self, path: PathBuf) {
        if self.current() == Some(path.as_path()) {
            return;
        }

        if let Some(index) = self.index {
            self.entries.truncate(index.saturating_add(1));
        }

        self.entries.push(path);
        self.index = Some(self.entries.len().saturating_sub(1));
    }

    /// Moves one entry back and returns the new current directory.
    pub fn back(&mut self) -> Option<&Path> {
        let index = self.index?;
        let previous = index.checked_sub(1)?;
        self.index = Some(previous);
        self.current()
    }

    /// Moves one entry forward and returns the new current directory.
    pub fn forward(&mut self) -> Option<&Path> {
        let index = self.index?;
        let next = index.saturating_add(1);
        if next >= self.entries.len() {
            return None;
        }
        self.index = Some(next);
        self.current()
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    use super::*;

    #[test]
    fn new_history_has_no_current_directory() {
        let history = DirectoryHistory::new();

        assert!(history.is_empty());
        assert!(history.current().is_none());
        assert!(!history.can_go_back());
        assert!(!history.can_go_forward());
    }

    #[test]
    fn visiting_records_directories_in_order() {
        let mut history = DirectoryHistory::new();
        history.visit(PathBuf::from("/one"));
        history.visit(PathBuf::from("/two"));

        assert_eq!(history.current(), Some(Path::new("/two")));
        assert_eq!(history.len(), 2);
        assert!(history.can_go_back());
        assert!(!history.can_go_forward());
    }

    #[test]
    fn revisiting_the_current_directory_is_ignored() {
        let mut history = DirectoryHistory::new();
        history.visit(PathBuf::from("/one"));
        history.visit(PathBuf::from("/one"));

        assert_eq!(history.entries(), &[PathBuf::from("/one")]);
    }

    #[test]
    fn back_and_forward_move_through_history() {
        let mut history = DirectoryHistory::new();
        history.visit(PathBuf::from("/one"));
        history.visit(PathBuf::from("/two"));
        history.visit(PathBuf::from("/three"));

        assert_eq!(history.back(), Some(Path::new("/two")));
        assert_eq!(history.back(), Some(Path::new("/one")));
        assert_eq!(history.back(), None);
        assert_eq!(history.current(), Some(Path::new("/one")));

        assert_eq!(history.forward(), Some(Path::new("/two")));
        assert_eq!(history.forward(), Some(Path::new("/three")));
        assert_eq!(history.forward(), None);
        assert_eq!(history.current(), Some(Path::new("/three")));
    }

    #[test]
    fn visiting_after_going_back_truncates_forward_entries() {
        let mut history = DirectoryHistory::new();
        history.visit(PathBuf::from("/one"));
        history.visit(PathBuf::from("/two"));
        history.back();
        history.visit(PathBuf::from("/other"));

        assert_eq!(
            history.entries(),
            &[PathBuf::from("/one"), PathBuf::from("/other")]
        );
        assert!(!history.can_go_forward());
        assert_eq!(history.current(), Some(Path::new("/other")));
    }

    #[test]
    fn non_utf8_paths_are_preserved() {
        let raw = PathBuf::from(OsString::from_vec(vec![b'/', 0xff, b'a']));
        let mut history = DirectoryHistory::new();
        history.visit(raw.clone());

        assert_eq!(history.current(), Some(raw.as_path()));
        assert_eq!(history.back(), None);
        assert_eq!(history.current(), Some(raw.as_path()));
    }
}
