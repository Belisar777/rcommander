//! Transactional execution of a rename plan through temporary names
//! (features 051 and 071).
//!
//! The executor never overwrites: every backend call uses `replace == false`.
//! On failure it walks already executed steps backwards, restoring original
//! names where possible, and returns an exact state report for every entry.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fmt;
use std::path::Path;

use rcommander_core::Result;

use crate::plan::{RenameChange, RenamePlan, StepPhase};

/// The step that failed and its backend error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionFailure {
    /// Phase of the failed step.
    pub phase: StepPhase,
    /// Index into the plan's preview entries.
    pub entry_index: usize,
    /// Name before the failed step.
    pub from: String,
    /// Name after the failed step.
    pub to: String,
    /// Backend error message.
    pub error: String,
}

impl fmt::Display for ExecutionFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "rename \"{}\" -> \"{}\" ({}) failed: {}",
            self.from, self.to, self.phase, self.error
        )
    }
}

/// A recovery step that also failed during rollback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryIssue {
    /// Phase of the step whose rollback failed.
    pub phase: StepPhase,
    /// Index into the plan's preview entries.
    pub entry_index: usize,
    /// Name before the rollback attempt.
    pub from: String,
    /// Name the rollback attempted to reach.
    pub to: String,
    /// Backend error message.
    pub error: String,
}

impl fmt::Display for RecoveryIssue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "could not restore \"{}\" -> \"{}\" ({}): {}",
            self.from, self.to, self.phase, self.error
        )
    }
}

/// Exact state of one entry after a failed batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemState {
    /// Index into the plan's preview entries.
    pub entry_index: usize,
    /// Original name before the batch.
    pub original: String,
    /// Intended final name.
    pub target: String,
    /// Name the entry has now.
    pub current: String,
    /// True when the entry is back at its original name.
    pub restored: bool,
}

/// Result of executing a validated plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecutionOutcome {
    /// Every step succeeded; `changes` can be stored in the undo journal.
    Completed {
        /// Original → target pairs for changed entries.
        changes: Vec<RenameChange>,
    },
    /// A step failed. `items` describes every changed entry precisely.
    Failed {
        /// Step that failed first.
        failure: ExecutionFailure,
        /// Rollback problems, empty when everything was restored.
        recovery: Vec<RecoveryIssue>,
        /// Current state of every entry that was supposed to change.
        items: Vec<ItemState>,
    },
}

/// Executes `plan` inside `directory`.
///
/// `rename` receives the exact source path, the new single-component name and
/// `replace == false`. It is called once per plan step. On error the executor
/// attempts to reverse every completed step in reverse order and reports the
/// result instead of returning early.
pub fn execute_plan<F>(directory: &Path, plan: &RenamePlan, mut rename: F) -> ExecutionOutcome
where
    F: FnMut(&Path, &OsStr, bool) -> Result<()>,
{
    let mut current: BTreeMap<usize, String> = BTreeMap::new();
    for (index, entry) in plan.entries.iter().enumerate() {
        if entry.changed {
            current.insert(index, entry.original.clone());
        }
    }

    let mut completed: Vec<usize> = Vec::new();

    for (step_index, step) in plan.steps.iter().enumerate() {
        let source = directory.join(&step.from);
        let result = rename(&source, OsStr::new(&step.to), false);
        if let Err(error) = result {
            let recovery = recover(directory, plan, &completed, &mut current, &mut rename);
            let failure = ExecutionFailure {
                phase: step.phase,
                entry_index: step.entry_index,
                from: step.from.clone(),
                to: step.to.clone(),
                error: error.to_string(),
            };
            let items = item_states(plan, &current);
            return ExecutionOutcome::Failed {
                failure,
                recovery,
                items,
            };
        }
        current.insert(step.entry_index, step.to.clone());
        completed.push(step_index);
    }

    ExecutionOutcome::Completed {
        changes: plan.changes(),
    }
}

fn recover<F>(
    directory: &Path,
    plan: &RenamePlan,
    completed: &[usize],
    current: &mut BTreeMap<usize, String>,
    rename: &mut F,
) -> Vec<RecoveryIssue>
where
    F: FnMut(&Path, &OsStr, bool) -> Result<()>,
{
    let mut issues = Vec::new();
    for &step_index in completed.iter().rev() {
        let step = &plan.steps[step_index];
        let Some(state) = current.get(&step.entry_index) else {
            continue;
        };
        // Only reverse a step whose result is still in place. If an earlier
        // rollback step failed, the entry is at a different name and the
        // failure was already recorded.
        if state != &step.to {
            continue;
        }
        let source = directory.join(state);
        let result = rename(&source, OsStr::new(&step.from), false);
        match result {
            Ok(()) => {
                current.insert(step.entry_index, step.from.clone());
            }
            Err(error) => {
                issues.push(RecoveryIssue {
                    phase: step.phase,
                    entry_index: step.entry_index,
                    from: step.to.clone(),
                    to: step.from.clone(),
                    error: error.to_string(),
                });
            }
        }
    }

    // Issues are returned to the caller and merged into the outcome.
    issues
}

fn item_states(plan: &RenamePlan, current: &BTreeMap<usize, String>) -> Vec<ItemState> {
    plan.entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.changed)
        .map(|(index, entry)| {
            let now = current
                .get(&index)
                .cloned()
                .unwrap_or_else(|| entry.original.clone());
            ItemState {
                entry_index: index,
                original: entry.original.clone(),
                target: entry.target.clone(),
                restored: now == entry.original,
                current: now,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeSet;
    use std::ffi::OsString;
    use std::rc::Rc;

    use rcommander_core::{CoreError, FileBackend};
    use rcommander_fs_local::LocalBackend;

    use crate::plan::{Candidate, build_plan, build_undo_plan};
    use crate::rules::Rule;

    use super::*;

    fn plan_for(names: &[&str], rules: &[Rule]) -> RenamePlan {
        let candidates: Vec<Candidate> = names
            .iter()
            .map(|name| Candidate::new(*name, None))
            .collect();
        let existing: Vec<OsString> = names.iter().map(OsString::from).collect();
        build_plan(&candidates, &existing, rules).expect("plan")
    }

    fn run_with_backend(
        backend: &LocalBackend,
        directory: &Path,
        plan: &RenamePlan,
    ) -> ExecutionOutcome {
        execute_plan(directory, plan, |source, name, replace| {
            backend.rename(source, name, replace).map(|_| ())
        })
    }

    fn file_names(directory: &Path) -> BTreeSet<String> {
        let backend = LocalBackend::new();
        backend
            .list(directory)
            .expect("list")
            .into_iter()
            .map(|entry| entry.name.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn executes_rules_through_temporary_names_and_never_replaces() {
        let temp = tempfile::tempdir().expect("tempdir");
        let directory = temp.path();
        std::fs::write(directory.join("Žlutá fotka 1.jpg"), b"one").expect("write");
        std::fs::write(directory.join("Žlutá fotka 2.jpg"), b"two").expect("write");

        let plan = plan_for(
            &["Žlutá fotka 1.jpg", "Žlutá fotka 2.jpg"],
            &[
                Rule::StripDiacritics,
                Rule::SpacesToHyphens,
                Rule::Prefix("web_".to_owned()),
            ],
        );
        let backend = LocalBackend::new();
        let seen_replace = Rc::new(RefCell::new(Vec::new()));
        let outcome = execute_plan(directory, &plan, |source, name, replace| {
            seen_replace.borrow_mut().push(replace);
            backend.rename(source, name, replace).map(|_| ())
        });

        assert!(matches!(outcome, ExecutionOutcome::Completed { .. }));
        if let ExecutionOutcome::Completed { changes } = outcome {
            assert_eq!(changes.len(), 2);
            assert_eq!(changes[0].target, "web_Zluta-fotka-1.jpg");
            assert_eq!(changes[1].target, "web_Zluta-fotka-2.jpg");
        }
        assert!(seen_replace.borrow().iter().all(|replace| !replace));
        assert_eq!(
            file_names(directory),
            BTreeSet::from([
                "web_Zluta-fotka-1.jpg".to_owned(),
                "web_Zluta-fotka-2.jpg".to_owned(),
            ])
        );
        assert_eq!(
            std::fs::read(directory.join("web_Zluta-fotka-1.jpg")).expect("read"),
            b"one"
        );
        assert_eq!(
            std::fs::read(directory.join("web_Zluta-fotka-2.jpg")).expect("read"),
            b"two"
        );
    }

    #[test]
    fn executes_swap_and_undo_restores_names_and_content() {
        let temp = tempfile::tempdir().expect("tempdir");
        let directory = temp.path();
        std::fs::write(directory.join("A"), b"content-a").expect("write");
        std::fs::write(directory.join("B"), b"content-b").expect("write");
        let backend = LocalBackend::new();

        // Undo plan semantics: restore A↔B by swapping current names.
        let changes = vec![
            RenameChange {
                original: "A".to_owned(),
                target: "B".to_owned(),
            },
            RenameChange {
                original: "B".to_owned(),
                target: "A".to_owned(),
            },
        ];
        let existing: Vec<OsString> = vec![OsString::from("A"), OsString::from("B")];
        let plan = build_undo_plan(&existing, &changes).expect("swap plan");
        let outcome = run_with_backend(&backend, directory, &plan);
        assert!(matches!(outcome, ExecutionOutcome::Completed { .. }));
        assert_eq!(
            std::fs::read(directory.join("A")).expect("read"),
            b"content-b"
        );
        assert_eq!(
            std::fs::read(directory.join("B")).expect("read"),
            b"content-a"
        );
        // Swap back again using the returned changes.
        if let ExecutionOutcome::Completed { changes } = outcome {
            let existing: Vec<OsString> = file_names(directory)
                .into_iter()
                .map(OsString::from)
                .collect();
            let undo = build_undo_plan(&existing, &changes).expect("undo");
            let back = run_with_backend(&backend, directory, &undo);
            assert!(matches!(back, ExecutionOutcome::Completed { .. }));
        }
        assert_eq!(
            std::fs::read(directory.join("A")).expect("read"),
            b"content-a"
        );
        assert_eq!(
            std::fs::read(directory.join("B")).expect("read"),
            b"content-b"
        );
    }

    #[test]
    fn failure_in_first_phase_restores_moved_entries() {
        let temp = tempfile::tempdir().expect("tempdir");
        let directory = temp.path();
        std::fs::write(directory.join("a.txt"), b"a").expect("write");
        std::fs::write(directory.join("b.txt"), b"b").expect("write");

        // Force a failure on the second source -> temp move via a custom backend
        // wrapper: the first temp move succeeds, the second hits a missing path.
        let plan = plan_for(&["a.txt", "b.txt"], &[Rule::Prefix("x_".to_owned())]);
        let backend = LocalBackend::new();
        let calls = Rc::new(RefCell::new(0_u32));
        let outcome = execute_plan(directory, &plan, |source, name, replace| {
            let mut call = calls.borrow_mut();
            *call += 1;
            if *call == 2 {
                return Err(CoreError::io(
                    source,
                    std::io::Error::from(std::io::ErrorKind::PermissionDenied),
                ));
            }
            backend.rename(source, name, replace).map(|_| ())
        });

        let ExecutionOutcome::Failed {
            failure,
            recovery,
            items,
        } = outcome
        else {
            panic!("expected failure");
        };
        assert_eq!(failure.phase, StepPhase::SourceToTemp);
        assert_eq!(failure.entry_index, 1);
        assert!(recovery.is_empty());
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|item| item.restored));
        assert_eq!(
            file_names(directory),
            BTreeSet::from(["a.txt".to_owned(), "b.txt".to_owned()])
        );
    }

    #[test]
    fn failure_in_second_phase_rolls_back_targets_and_temps() {
        let temp = tempfile::tempdir().expect("tempdir");
        let directory = temp.path();
        std::fs::write(directory.join("a.txt"), b"a").expect("write");
        std::fs::write(directory.join("b.txt"), b"b").expect("write");

        let plan = plan_for(&["a.txt", "b.txt"], &[Rule::Prefix("x_".to_owned())]);
        let backend = LocalBackend::new();
        let calls = Rc::new(RefCell::new(0_u32));
        // Steps: 0 a->tmp0, 1 b->tmp1, 2 tmp0->x_a.txt, 3 tmp1->x_b.txt.
        let outcome = execute_plan(directory, &plan, |source, name, replace| {
            let mut call = calls.borrow_mut();
            *call += 1;
            if *call == 4 {
                return Err(CoreError::io(
                    source,
                    std::io::Error::from(std::io::ErrorKind::AlreadyExists),
                ));
            }
            backend.rename(source, name, replace).map(|_| ())
        });

        let ExecutionOutcome::Failed {
            failure,
            recovery,
            items,
        } = outcome
        else {
            panic!("expected failure");
        };
        assert_eq!(failure.phase, StepPhase::TempToTarget);
        assert_eq!(failure.entry_index, 1);
        assert!(recovery.is_empty());
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|item| item.restored), "items: {items:?}");
        assert_eq!(
            file_names(directory),
            BTreeSet::from(["a.txt".to_owned(), "b.txt".to_owned()])
        );
    }

    #[test]
    fn incomplete_recovery_reports_exact_state_and_continues() {
        let temp = tempfile::tempdir().expect("tempdir");
        let directory = temp.path();
        std::fs::write(directory.join("a.txt"), b"a").expect("write");
        std::fs::write(directory.join("b.txt"), b"b").expect("write");

        let plan = plan_for(&["a.txt", "b.txt"], &[Rule::Prefix("x_".to_owned())]);
        let backend = LocalBackend::new();
        let calls = Rc::new(RefCell::new(0_u32));
        let outcome = execute_plan(directory, &plan, |source, name, replace| {
            let mut call = calls.borrow_mut();
            *call += 1;
            // Call 4 = tmp1->x_b.txt fails. Call 5 = rollback of tmp0 target
            // back to temp fails too; the remaining rollback steps must run.
            if *call == 4 || *call == 5 {
                return Err(CoreError::io(
                    source,
                    std::io::Error::from(std::io::ErrorKind::PermissionDenied),
                ));
            }
            backend.rename(source, name, replace).map(|_| ())
        });

        let ExecutionOutcome::Failed {
            failure,
            recovery,
            items,
        } = outcome
        else {
            panic!("expected failure");
        };
        assert_eq!(failure.phase, StepPhase::TempToTarget);
        assert_eq!(recovery.len(), 1, "recovery: {recovery:?}");
        assert_eq!(recovery[0].entry_index, 0);
        assert_eq!(recovery[0].phase, StepPhase::TempToTarget);

        let state_a = items.iter().find(|item| item.entry_index == 0).expect("a");
        let state_b = items.iter().find(|item| item.entry_index == 1).expect("b");
        assert_eq!(state_a.current, "x_a.txt");
        assert!(!state_a.restored);
        assert_eq!(state_b.current, "b.txt");
        assert!(state_b.restored);
        assert_eq!(
            file_names(directory),
            BTreeSet::from(["x_a.txt".to_owned(), "b.txt".to_owned()])
        );
    }

    #[test]
    fn empty_plan_completes_without_calling_backend() {
        let temp = tempfile::tempdir().expect("tempdir");
        let plan = plan_for(&["same.txt"], &[Rule::Prefix(String::new())]);
        let outcome = execute_plan(temp.path(), &plan, |_source, _name, _replace| {
            panic!("backend must not be called")
        });
        assert_eq!(
            outcome,
            ExecutionOutcome::Completed {
                changes: Vec::new()
            }
        );
    }

    #[test]
    fn undo_plan_collision_is_reported_before_execution() {
        // B is still present from the batch, but an unrelated entry now owns A.
        let existing = vec![
            OsString::from("B"),
            OsString::from("A"),
            OsString::from("unrelated"),
        ];
        let changes = vec![RenameChange {
            original: "A".to_owned(),
            target: "B".to_owned(),
        }];
        let error = build_undo_plan(&existing, &changes).expect_err("collision");
        assert_eq!(
            error,
            crate::plan::PlanError::Collision {
                original: "B".to_owned(),
                target: "A".to_owned(),
            }
        );
    }
}
