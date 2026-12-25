//! Modal review and confirmation of a one-way synchronization plan
//! (features 047, 189, 190).
//!
//! The dialog owns only the computed plan and the confirmation phase. It never
//! touches the filesystem. A plan containing permanent deletions requires a
//! second, explicit confirmation after the review step; cancelling either step
//! closes the dialog without changing anything.

use std::path::PathBuf;

use rcommander_search::{SyncAction, SyncDirection, SyncPlan};

use crate::input::FilterInput;

/// Current confirmation step of the sync dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncDialogPhase {
    /// The complete plan is shown for review.
    Review,
    /// Permanent deletions are listed and require an explicit confirmation.
    ConfirmDelete,
}

/// Action requested by one synchronization-dialog keystroke.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncDialogAction {
    /// Continue reviewing or show the deletion confirmation.
    Continue,
    /// Submit the reviewed (and, for deletions, explicitly confirmed) plan.
    Apply,
    /// Close without changing anything.
    Cancel,
}

/// Reviewable synchronization plan with explicit deletion confirmation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncDialog {
    plan: SyncPlan,
    phase: SyncDialogPhase,
    error: Option<String>,
}

impl SyncDialog {
    /// Starts a dialog in the plan review phase.
    #[must_use]
    pub fn new(plan: SyncPlan) -> Self {
        Self {
            plan,
            phase: SyncDialogPhase::Review,
            error: None,
        }
    }

    /// Plan shown by the dialog.
    #[must_use]
    pub fn plan(&self) -> &SyncPlan {
        &self.plan
    }

    /// Current confirmation step.
    #[must_use]
    pub fn phase(&self) -> SyncDialogPhase {
        self.phase
    }

    /// True while the separate permanent-deletion confirmation is shown.
    #[must_use]
    pub fn is_confirming_delete(&self) -> bool {
        self.phase == SyncDialogPhase::ConfirmDelete
    }

    /// Last validation message shown inside the dialog.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Replaces the validation message.
    pub fn set_error(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
    }

    /// Clears any validation message.
    pub fn clear_error(&mut self) {
        self.error = None;
    }

    /// One-way direction shown in the title and plan.
    #[must_use]
    pub fn direction(&self) -> SyncDirection {
        self.plan.direction
    }

    /// Exact source root of the plan.
    #[must_use]
    pub fn source_root(&self) -> &std::path::Path {
        &self.plan.source_root
    }

    /// Exact target root of the plan.
    #[must_use]
    pub fn target_root(&self) -> &std::path::Path {
        &self.plan.target_root
    }

    /// Exact permanent deletion actions that require confirmation.
    #[must_use]
    pub fn deletions(&self) -> Vec<&SyncAction> {
        self.plan
            .actions
            .iter()
            .filter(|action| action.is_delete())
            .collect()
    }

    /// Exact target paths of all planned permanent deletions.
    #[must_use]
    pub fn deletion_targets(&self) -> Vec<PathBuf> {
        self.plan
            .actions
            .iter()
            .filter(|action| action.is_delete())
            .map(|action| action.target.clone())
            .collect()
    }

    /// Applies one dialog keystroke.
    ///
    /// Enter checks that the plan has no conflicts or errors. A plan containing
    /// deletions first moves to [`SyncDialogPhase::ConfirmDelete`] and needs a
    /// second Enter before [`SyncDialogAction::Apply`] is returned. Esc always
    /// cancels without changing anything.
    pub fn handle_input(&mut self, input: FilterInput) -> SyncDialogAction {
        match input {
            FilterInput::Cancel => SyncDialogAction::Cancel,
            FilterInput::Confirm => {
                if !self.plan.is_applicable() {
                    self.error = Some(format!(
                        "Cannot synchronize: plan has {} conflict(s) and {} error(s).",
                        self.plan.conflicts.len(),
                        self.plan.errors.len()
                    ));
                    return SyncDialogAction::Continue;
                }
                if self.plan.has_deletions() && self.phase == SyncDialogPhase::Review {
                    self.phase = SyncDialogPhase::ConfirmDelete;
                    self.error = None;
                    return SyncDialogAction::Continue;
                }
                self.error = None;
                SyncDialogAction::Apply
            }
            FilterInput::Char(_) | FilterInput::Backspace => SyncDialogAction::Continue,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use rcommander_search::{SyncChangeKind, SyncConflict};

    use super::*;

    fn action(kind: SyncChangeKind) -> SyncAction {
        SyncAction {
            kind,
            relative_path: PathBuf::from("item.txt"),
            source: (kind != SyncChangeKind::Delete).then(|| PathBuf::from("/left/item.txt")),
            target: PathBuf::from("/right/item.txt"),
            recursive: false,
            detail: "file".to_owned(),
        }
    }

    fn plan(actions: Vec<SyncAction>, conflicts: Vec<SyncConflict>) -> SyncPlan {
        SyncPlan {
            direction: SyncDirection::LeftToRight,
            source_root: PathBuf::from("/left"),
            target_root: PathBuf::from("/right"),
            actions,
            conflicts,
            errors: Vec::new(),
        }
    }

    #[test]
    fn deletion_plan_requires_a_second_explicit_confirmation() {
        let mut dialog = SyncDialog::new(plan(vec![action(SyncChangeKind::Delete)], Vec::new()));

        assert_eq!(dialog.phase(), SyncDialogPhase::Review);
        assert_eq!(
            dialog.handle_input(FilterInput::Confirm),
            SyncDialogAction::Continue
        );
        assert_eq!(dialog.phase(), SyncDialogPhase::ConfirmDelete);
        assert!(dialog.is_confirming_delete());
        assert_eq!(
            dialog.deletion_targets(),
            vec![PathBuf::from("/right/item.txt")]
        );

        assert_eq!(
            dialog.handle_input(FilterInput::Confirm),
            SyncDialogAction::Apply
        );
        assert_eq!(
            dialog.handle_input(FilterInput::Cancel),
            SyncDialogAction::Cancel
        );
    }

    #[test]
    fn copy_only_plan_applies_on_the_first_confirmation() {
        let mut dialog = SyncDialog::new(plan(vec![action(SyncChangeKind::Copy)], Vec::new()));

        assert_eq!(
            dialog.handle_input(FilterInput::Confirm),
            SyncDialogAction::Apply
        );
        assert!(!dialog.is_confirming_delete());
    }

    #[test]
    fn conflicts_make_the_plan_inapplicable_and_show_an_error() {
        let conflict = SyncConflict {
            relative_path: PathBuf::from("item.txt"),
            left: PathBuf::from("/left/item.txt"),
            right: PathBuf::from("/right/item.txt"),
            detail: "type mismatch".to_owned(),
        };
        let mut dialog = SyncDialog::new(plan(Vec::new(), vec![conflict]));

        assert_eq!(
            dialog.handle_input(FilterInput::Confirm),
            SyncDialogAction::Continue
        );
        assert_eq!(dialog.phase(), SyncDialogPhase::Review);
        assert!(
            dialog
                .error()
                .is_some_and(|error| error.contains("1 conflict") && error.contains("0 error")),
            "error: {:?}",
            dialog.error()
        );
    }

    #[test]
    fn metadata_and_exact_paths_are_exposed() {
        let dialog = SyncDialog::new(plan(vec![action(SyncChangeKind::Update)], Vec::new()));
        assert_eq!(dialog.direction(), SyncDirection::LeftToRight);
        assert_eq!(dialog.source_root(), Path::new("/left"));
        assert_eq!(dialog.target_root(), Path::new("/right"));
        assert_eq!(
            dialog.plan().actions[0].source.as_deref(),
            Some(Path::new("/left/item.txt"))
        );
        assert_eq!(
            dialog.plan().actions[0].target,
            PathBuf::from("/right/item.txt")
        );
    }
}
