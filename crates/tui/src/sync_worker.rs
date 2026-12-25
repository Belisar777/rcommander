//! Background directory synchronization planning and execution
//! (features 047, 189, 190).
//!
//! Planning is a pure read-only comparison performed in a worker thread.
//! Execution is also offered on a worker thread and always uses the backend's
//! verified copy path and explicit recursive removal flag, so a failed copy
//! or update leaves the previous target untouched. Permanent deletions in a
//! plan are refused by the executor unless the caller passes the explicit
//! confirmation flag produced only after the UI's second confirmation step.
//! Bidirectional synchronization (feature 191) is deliberately unavailable.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use rcommander_core::CoreError;
use rcommander_core::backend::FileBackend;
use rcommander_search::{
    SyncAction, SyncChangeKind, SyncDirection, SyncPlan, plan_sync_directories,
};

use crate::panel::PanelId;

/// Plain-data request for one one-way synchronization plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncRequest {
    /// Exact left root selected by the user.
    pub left: PathBuf,
    /// Exact right root selected by the user.
    pub right: PathBuf,
    /// One-way direction; bidirectional synchronization is not available.
    pub direction: SyncDirection,
}

/// A reviewed plan submitted to the event loop for background execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncApplyRequest {
    /// Panel whose backend executes the plan.
    pub backend_panel: PanelId,
    /// Exact reviewed plan.
    pub plan: SyncPlan,
    /// True only after the explicit permanent-deletion confirmation step.
    pub confirm_deletions: bool,
}

/// Final result of executing a confirmed synchronization plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncExecutionOutcome {
    /// Every planned action completed.
    Completed {
        /// Number of copy, update and delete actions applied.
        applied: usize,
        /// Number of permanent deletions applied.
        deleted: usize,
    },
    /// The plan was not applicable, conflicted or lacked deletion confirmation;
    /// nothing changed.
    Refused {
        /// Explanation shown to the user.
        message: String,
    },
    /// An action failed after earlier actions completed.
    Failed {
        /// Number of earlier actions that completed.
        applied: usize,
        /// Exact action that failed.
        action: SyncAction,
        /// Backend error carrying the exact path.
        message: String,
    },
}

impl SyncExecutionOutcome {
    /// True when the complete plan was applied.
    #[must_use]
    pub fn is_completed(&self) -> bool {
        matches!(self, Self::Completed { .. })
    }
}

/// Computes a synchronization plan without modifying either directory.
///
/// The result is wrapped in `String` on failure because the plan is shipped
/// through a worker channel to the UI.
pub fn build_sync_plan(request: &SyncRequest) -> std::result::Result<SyncPlan, String> {
    plan_sync_directories(&request.left, &request.right, request.direction)
        .map_err(|error| error.to_string())
}

/// Runs plan computation on a dedicated worker thread.
pub fn spawn_sync_plan(
    request: SyncRequest,
) -> io::Result<Receiver<std::result::Result<SyncPlan, String>>> {
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .name("rcommander-sync-plan".to_owned())
        .spawn(move || {
            let _ = sender.send(build_sync_plan(&request));
        })?;
    Ok(receiver)
}

fn copy_action(
    backend: &dyn FileBackend,
    action: &SyncAction,
    replace: bool,
) -> rcommander_core::Result<()> {
    let source = action.source.as_deref().ok_or_else(|| CoreError::Refused {
        reason: format!(
            "synchronization {} action for {} has no source path",
            action.kind,
            action.relative_path.display()
        ),
    })?;
    let parent = action.target.parent().ok_or_else(|| CoreError::Refused {
        reason: format!(
            "synchronization target {} has no parent directory",
            action.target.display()
        ),
    })?;
    let name = action
        .target
        .file_name()
        .ok_or_else(|| CoreError::Refused {
            reason: format!(
                "synchronization target {} has no file name",
                action.target.display()
            ),
        })?;
    backend.copy(source, parent, name, replace).map(|_| ())
}

/// Executes a confirmed plan action by action through `backend`.
///
/// Plans with conflicts or read errors are refused before any filesystem
/// call. Plans containing permanent deletions are also refused unless
/// `confirm_deletions` is true; the UI sets that flag only after the explicit
/// deletion confirmation step. Copy and update use the backend's staged and
/// verified copy; update replaces an existing target only with the backend's
/// safe replacement. A delete action is passed to `remove_entry` with the
/// recursive flag recorded in the plan. The first error stops execution
/// immediately and reports the exact action and backend error, so later
/// actions are never attempted.
#[must_use]
pub fn execute_sync_plan(
    backend: &dyn FileBackend,
    plan: &SyncPlan,
    confirm_deletions: bool,
) -> SyncExecutionOutcome {
    if !plan.is_applicable() {
        return SyncExecutionOutcome::Refused {
            message: format!(
                "sync plan has {} conflict(s) and {} error(s); nothing was changed",
                plan.conflicts.len(),
                plan.errors.len()
            ),
        };
    }
    if plan.has_deletions() && !confirm_deletions {
        return SyncExecutionOutcome::Refused {
            message: format!(
                "sync plan contains {} permanent deletion(s) without explicit confirmation; nothing was changed",
                plan.delete_count()
            ),
        };
    }

    let mut applied = 0_usize;
    let mut deleted = 0_usize;
    for action in &plan.actions {
        let result = match action.kind {
            SyncChangeKind::Copy => copy_action(backend, action, false),
            SyncChangeKind::Update => copy_action(backend, action, true),
            SyncChangeKind::Delete => backend.remove_entry(&action.target, action.recursive),
        };
        match result {
            Ok(()) => {
                applied += 1;
                if action.kind == SyncChangeKind::Delete {
                    deleted += 1;
                }
            }
            Err(error) => {
                return SyncExecutionOutcome::Failed {
                    applied,
                    action: action.clone(),
                    message: error.to_string(),
                };
            }
        }
    }

    SyncExecutionOutcome::Completed { applied, deleted }
}

/// Runs a confirmed synchronization plan on a dedicated worker thread.
pub fn spawn_sync_apply(
    backend: Arc<dyn FileBackend>,
    plan: SyncPlan,
    confirm_deletions: bool,
) -> io::Result<Receiver<SyncExecutionOutcome>> {
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .name("rcommander-sync-apply".to_owned())
        .spawn(move || {
            let outcome = execute_sync_plan(backend.as_ref(), &plan, confirm_deletions);
            let _ = sender.send(outcome);
        })?;
    Ok(receiver)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use rcommander_fs_local::LocalBackend;
    use tempfile::TempDir;

    use super::*;

    fn write(root: &std::path::Path, relative: &str, contents: &[u8]) -> PathBuf {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("parent");
        }
        fs::write(&path, contents).expect("write");
        path
    }

    fn request(left: &std::path::Path, right: &std::path::Path) -> SyncRequest {
        SyncRequest {
            left: left.to_path_buf(),
            right: right.to_path_buf(),
            direction: SyncDirection::LeftToRight,
        }
    }

    #[test]
    fn one_way_sync_applies_copy_update_and_delete() {
        let left = TempDir::new().expect("left");
        let right = TempDir::new().expect("right");
        write(left.path(), "changed.txt", b"new content");
        write(right.path(), "changed.txt", b"old content");
        write(left.path(), "same.txt", b"same");
        write(right.path(), "same.txt", b"same");
        write(left.path(), "new-tree/sub/file.txt", b"nested");
        write(left.path(), "only-source.txt", b"source");
        write(right.path(), "only-target.txt", b"target");
        write(right.path(), "old-tree/sub/gone.txt", b"gone");

        let plan = build_sync_plan(&request(left.path(), right.path())).expect("plan");
        assert_eq!(plan.action_count(), 5);
        assert_eq!(plan.delete_count(), 2);
        let backend = LocalBackend::new();
        let outcome = execute_sync_plan(&backend, &plan, true);

        assert_eq!(
            outcome,
            SyncExecutionOutcome::Completed {
                applied: 5,
                deleted: 2
            }
        );
        assert_eq!(
            fs::read(right.path().join("changed.txt")).expect("updated"),
            b"new content"
        );
        assert_eq!(
            fs::read(right.path().join("same.txt")).expect("same"),
            b"same"
        );
        assert_eq!(
            fs::read(right.path().join("new-tree/sub/file.txt")).expect("copied tree"),
            b"nested"
        );
        assert_eq!(
            fs::read(right.path().join("only-source.txt")).expect("copied file"),
            b"source"
        );
        assert!(!right.path().join("only-target.txt").exists());
        assert!(!right.path().join("old-tree").exists());
        assert_eq!(
            fs::read(left.path().join("changed.txt")).expect("source unchanged"),
            b"new content"
        );
    }

    #[test]
    fn sync_with_conflict_is_refused_without_touching_either_tree() {
        let left = TempDir::new().expect("left");
        let right = TempDir::new().expect("right");
        write(left.path(), "node", b"file");
        write(right.path(), "node/keep.txt", b"keep");
        write(left.path(), "would-copy.txt", b"copy");

        let plan = build_sync_plan(&request(left.path(), right.path())).expect("plan");
        assert!(!plan.is_applicable());
        assert_eq!(plan.conflicts.len(), 1);

        let outcome = execute_sync_plan(&LocalBackend::new(), &plan, true);
        assert!(matches!(outcome, SyncExecutionOutcome::Refused { .. }));
        assert!(right.path().join("node").is_dir());
        assert_eq!(
            fs::read(right.path().join("node/keep.txt")).expect("kept"),
            b"keep"
        );
        assert!(!right.path().join("would-copy.txt").exists());
    }

    #[test]
    fn deletions_require_explicit_confirmation_without_touching_targets() {
        let left = TempDir::new().expect("left");
        let right = TempDir::new().expect("right");
        write(right.path(), "only-target.txt", b"keep until confirmed");
        write(left.path(), "fresh.txt", b"new");

        let plan = build_sync_plan(&request(left.path(), right.path())).expect("plan");
        assert!(plan.has_deletions());

        let backend = LocalBackend::new();
        let refused = execute_sync_plan(&backend, &plan, false);
        match refused {
            SyncExecutionOutcome::Refused { message } => {
                assert!(message.contains("permanent deletion"), "{message}");
                assert!(message.contains("explicit confirmation"), "{message}");
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
        assert_eq!(
            fs::read(right.path().join("only-target.txt")).expect("target kept"),
            b"keep until confirmed"
        );
        assert!(
            !right.path().join("fresh.txt").exists(),
            "a refused plan must not copy either"
        );

        let confirmed = execute_sync_plan(&backend, &plan, true);
        assert_eq!(
            confirmed,
            SyncExecutionOutcome::Completed {
                applied: 2,
                deleted: 1
            }
        );
        assert!(!right.path().join("only-target.txt").exists());
        assert_eq!(
            fs::read(right.path().join("fresh.txt")).expect("copied"),
            b"new"
        );
    }

    #[test]
    fn mid_sync_error_stops_and_preserves_the_failed_target() {
        let left = TempDir::new().expect("left");
        let right = TempDir::new().expect("right");
        write(left.path(), "a.txt", b"first");
        write(left.path(), "b.txt", b"new target content");
        write(right.path(), "b.txt", b"old target content");
        write(left.path(), "c.txt", b"third");

        let plan = build_sync_plan(&request(left.path(), right.path())).expect("plan");
        assert_eq!(plan.action_count(), 3);
        // Make the second action fail after the plan was accepted.
        fs::remove_file(left.path().join("b.txt")).expect("remove planned source");

        let outcome = execute_sync_plan(&LocalBackend::new(), &plan, false);
        match outcome {
            SyncExecutionOutcome::Failed {
                applied,
                action,
                message,
            } => {
                assert_eq!(applied, 1);
                assert_eq!(action.relative_path, PathBuf::from("b.txt"));
                assert_eq!(action.kind, SyncChangeKind::Update);
                assert!(
                    message.contains(&left.path().join("b.txt").display().to_string()),
                    "message: {message}"
                );
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
        assert_eq!(
            fs::read(right.path().join("a.txt")).expect("first action applied"),
            b"first"
        );
        assert_eq!(
            fs::read(right.path().join("b.txt")).expect("old target preserved"),
            b"old target content"
        );
        assert!(
            !right.path().join("c.txt").exists(),
            "later actions must not run after failure"
        );
    }

    #[test]
    fn sync_handles_symlinks_as_links_and_never_follows_them() {
        let left = TempDir::new().expect("left");
        let right = TempDir::new().expect("right");
        let outside = TempDir::new().expect("outside");
        write(outside.path(), "keep.txt", b"outside");
        symlink("new-target", left.path().join("changed-link")).expect("source link");
        symlink("old-target", right.path().join("changed-link")).expect("target link");
        symlink("fresh-target", left.path().join("only-link")).expect("only link");
        symlink("remove-me", right.path().join("old-link")).expect("old link");
        symlink(outside.path(), left.path().join("dir-link")).expect("source dir link");
        symlink(outside.path(), right.path().join("dir-link")).expect("target dir link");

        let plan = build_sync_plan(&request(left.path(), right.path())).expect("plan");
        assert_eq!(plan.action_count(), 3);
        let outcome = execute_sync_plan(&LocalBackend::new(), &plan, true);
        assert!(outcome.is_completed(), "{outcome:?}");

        assert_eq!(
            fs::read_link(right.path().join("changed-link")).expect("updated link"),
            PathBuf::from("new-target")
        );
        assert_eq!(
            fs::read_link(right.path().join("only-link")).expect("copied link"),
            PathBuf::from("fresh-target")
        );
        assert!(!right.path().join("old-link").exists());
        assert_eq!(
            fs::read(outside.path().join("keep.txt")).expect("outside target untouched"),
            b"outside"
        );
    }

    #[test]
    fn worker_threads_deliver_plan_and_execution_results() {
        let left = TempDir::new().expect("left");
        let right = TempDir::new().expect("right");
        write(left.path(), "note.txt", b"hello");

        let receiver =
            spawn_sync_plan(request(left.path(), right.path())).expect("spawn plan worker");
        let plan = receiver
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("plan result")
            .expect("plan");
        let backend: Arc<dyn FileBackend> = Arc::new(LocalBackend::new());
        let receiver = spawn_sync_apply(backend, plan, false).expect("spawn apply worker");
        let outcome = receiver
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("apply result");
        assert_eq!(
            outcome,
            SyncExecutionOutcome::Completed {
                applied: 1,
                deleted: 0
            }
        );
        assert_eq!(
            fs::read(right.path().join("note.txt")).expect("copied"),
            b"hello"
        );
    }
}
