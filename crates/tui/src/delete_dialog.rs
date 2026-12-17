//! Permanent-deletion confirmation model (features 030 and 032).
//!
//! The dialog carries only the exact targets selected for deletion and whether
//! any of them needs recursive removal. The event loop performs the backend
//! call after explicit confirmation, so the application state stays
//! independent of the filesystem.

use std::path::PathBuf;

/// One exact path scheduled for permanent deletion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteTarget {
    /// Exact path shown in the confirmation and removed by the backend.
    pub path: PathBuf,
    /// True when this target is a directory that needs recursive removal.
    pub recursive: bool,
}

impl DeleteTarget {
    /// Creates a deletion target with its recursive flag.
    #[must_use]
    pub fn new(path: PathBuf, recursive: bool) -> Self {
        Self { path, recursive }
    }
}

/// Confirmation shown before deleting one or more entries permanently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteDialog {
    targets: Vec<DeleteTarget>,
}

impl DeleteDialog {
    /// Creates a confirmation for the exact targets.
    #[must_use]
    pub fn new(targets: Vec<DeleteTarget>) -> Self {
        Self { targets }
    }

    /// Exact targets included in the confirmation.
    #[must_use]
    pub fn targets(&self) -> &[DeleteTarget] {
        &self.targets
    }

    /// Number of items that will be deleted.
    #[must_use]
    pub fn count(&self) -> usize {
        self.targets.len()
    }

    /// True when no target is selected.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.targets.is_empty()
    }

    /// True when at least one target is a directory removed recursively.
    #[must_use]
    pub fn recursive(&self) -> bool {
        self.targets.iter().any(|target| target.recursive)
    }

    /// Dialog title including the exact item count.
    #[must_use]
    pub fn title(&self) -> String {
        match self.count() {
            1 => "Permanently delete 1 item?".to_owned(),
            count => format!("Permanently delete {count} items?"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_reports_count_targets_and_recursive_flag() {
        let dialog = DeleteDialog::new(vec![
            DeleteTarget::new(PathBuf::from("/tmp/a.txt"), false),
            DeleteTarget::new(PathBuf::from("/tmp/tree"), true),
        ]);

        assert_eq!(dialog.count(), 2);
        assert!(!dialog.is_empty());
        assert!(dialog.recursive());
        assert_eq!(dialog.targets()[0].path, PathBuf::from("/tmp/a.txt"));
        assert_eq!(dialog.title(), "Permanently delete 2 items?");
    }

    #[test]
    fn single_file_confirmation_is_not_recursive() {
        let dialog = DeleteDialog::new(vec![DeleteTarget::new(PathBuf::from("/tmp/a.txt"), false)]);

        assert_eq!(dialog.count(), 1);
        assert!(!dialog.recursive());
        assert_eq!(dialog.title(), "Permanently delete 1 item?");
    }
}
