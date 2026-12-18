//! Preview, validation and cycle-safe rename plans (features 052, 072).
//!
//! [`build_plan`] applies an ordered rule pipeline to every candidate and
//! checks the result before anything touches the disk. Every changed entry is
//! moved to a unique temporary name first and only then to its final name, so
//! swaps (`A ↔ B`) and chains (`A → B → C`) never overwrite each other.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::time::SystemTime;

use rcommander_core::validate_entry_name;

use crate::rules::{Rule, RuleError, apply_rules};

/// One entry offered to the batch rename engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// Exact original name inside the directory.
    pub name: OsString,
    /// Modification time used by the date rule (feature 065).
    pub modified: Option<SystemTime>,
}

impl Candidate {
    /// Creates a candidate from a displayable name and optional mtime.
    #[must_use]
    pub fn new(name: impl Into<OsString>, modified: Option<SystemTime>) -> Self {
        Self {
            name: name.into(),
            modified,
        }
    }
}

/// One old → new row shown in the preview (feature 052).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewEntry {
    /// Original name.
    pub original: String,
    /// Name after all rules.
    pub target: String,
    /// True when the rules actually changed the name.
    pub changed: bool,
}

/// One original → target change, also used for the undo journal (feature 071).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameChange {
    /// Name before the batch.
    pub original: String,
    /// Name after the batch.
    pub target: String,
}

/// Which half of the two-phase sequence a step belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepPhase {
    /// Move the original name to its unique temporary name.
    SourceToTemp,
    /// Move the temporary name to the final target.
    TempToTarget,
}

impl fmt::Display for StepPhase {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SourceToTemp => formatter.write_str("source -> temporary"),
            Self::TempToTarget => formatter.write_str("temporary -> target"),
        }
    }
}

/// One exact filesystem rename step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanStep {
    /// Phase of the two-step sequence.
    pub phase: StepPhase,
    /// Index into [`RenamePlan::entries`].
    pub entry_index: usize,
    /// Name before the step.
    pub from: String,
    /// Name after the step.
    pub to: String,
}

/// Complete, validated preview and execution plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenamePlan {
    /// Old → new preview for every candidate in input order.
    pub entries: Vec<PreviewEntry>,
    /// Temporary-name steps followed by final-name steps.
    pub steps: Vec<PlanStep>,
}

impl RenamePlan {
    /// Number of entries whose name actually changes.
    #[must_use]
    pub fn changed_count(&self) -> usize {
        self.entries.iter().filter(|entry| entry.changed).count()
    }

    /// True when at least one entry changes.
    #[must_use]
    pub fn has_changes(&self) -> bool {
        self.changed_count() > 0
    }

    /// Original → target pairs for changed entries, in candidate order.
    #[must_use]
    pub fn changes(&self) -> Vec<RenameChange> {
        self.entries
            .iter()
            .filter(|entry| entry.changed)
            .map(|entry| RenameChange {
                original: entry.original.clone(),
                target: entry.target.clone(),
            })
            .collect()
    }
}

/// Reason why a plan is refused; nothing was changed on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanError {
    /// A candidate name is not valid UTF-8 and cannot be transformed.
    NonUtf8 {
        /// Zero-based candidate index.
        index: usize,
        /// Exact raw name.
        name: OsString,
    },
    /// Applying a rule failed for one candidate.
    Rule {
        /// Zero-based candidate index.
        index: usize,
        /// Original name.
        original: String,
        /// Rule failure.
        source: RuleError,
    },
    /// The same original name appears twice in the batch.
    DuplicateSource {
        /// Zero-based index of the repeated candidate.
        index: usize,
        /// Repeated name.
        name: String,
        /// Index of the first occurrence.
        first_index: usize,
    },
    /// The resulting name is not a valid single directory entry name.
    InvalidName {
        /// Zero-based candidate index.
        index: usize,
        /// Original name.
        original: String,
        /// Rejected target.
        target: String,
        /// Why the target is invalid.
        reason: String,
    },
    /// Two different entries would end up with the same name.
    DuplicateTarget {
        /// Shared target name.
        target: String,
        /// Original name of the first entry.
        first: String,
        /// Original name of the second entry.
        second: String,
    },
    /// The target already belongs to another existing or unchanged entry.
    Collision {
        /// Original name of the entry that wants the target.
        original: String,
        /// Existing name that would be overwritten.
        target: String,
    },
}

impl fmt::Display for PlanError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonUtf8 { index, name } => write!(
                formatter,
                "entry {} ({}) is not valid UTF-8 and cannot be renamed by rules",
                index.saturating_add(1),
                name.to_string_lossy()
            ),
            Self::Rule {
                index,
                original,
                source,
            } => write!(
                formatter,
                "entry {} (\"{original}\"): {source}",
                index.saturating_add(1)
            ),
            Self::DuplicateSource {
                index,
                name,
                first_index,
            } => write!(
                formatter,
                "entry {} repeats \"{name}\" from entry {}",
                index.saturating_add(1),
                first_index.saturating_add(1)
            ),
            Self::InvalidName {
                original,
                target,
                reason,
                ..
            } => write!(
                formatter,
                "\"{original}\" would become \"{target}\": {reason}"
            ),
            Self::DuplicateTarget {
                target,
                first,
                second,
            } => write!(
                formatter,
                "\"{first}\" and \"{second}\" would both become \"{target}\""
            ),
            Self::Collision { original, target } => write!(
                formatter,
                "\"{original}\" cannot become \"{target}\": the target already exists"
            ),
        }
    }
}

impl std::error::Error for PlanError {}

/// Applies `rules` in order and validates the resulting names against the
/// currently existing names (features 052, 070, 072).
///
/// `existing` should contain every name in the directory; candidate originals
/// are added automatically so an unchanged candidate can never be overwritten.
pub fn build_plan(
    candidates: &[Candidate],
    existing: &[OsString],
    rules: &[Rule],
) -> Result<RenamePlan, PlanError> {
    let mut seen_sources = std::collections::BTreeMap::new();
    let mut entries = Vec::with_capacity(candidates.len());

    for (index, candidate) in candidates.iter().enumerate() {
        let Some(original) = candidate.name.to_str() else {
            return Err(PlanError::NonUtf8 {
                index,
                name: candidate.name.clone(),
            });
        };

        if let Some(first_index) = seen_sources.insert(original.to_owned(), index) {
            return Err(PlanError::DuplicateSource {
                index,
                name: original.to_owned(),
                first_index,
            });
        }

        let target = apply_rules(original, candidate.modified, index, rules).map_err(|source| {
            PlanError::Rule {
                index,
                original: original.to_owned(),
                source,
            }
        })?;

        entries.push(PreviewEntry {
            original: original.to_owned(),
            changed: target != original,
            target,
        });
    }

    finalize_plan(entries, existing)
}

/// Builds the plan that restores every changed entry to its original name
/// (feature 071).
///
/// `existing` must list the names currently present in the directory. Any
/// unrelated entry that took an original name after the batch makes the undo
/// plan invalid with [`PlanError::Collision`] instead of overwriting it.
pub fn build_undo_plan(
    existing: &[OsString],
    changes: &[RenameChange],
) -> Result<RenamePlan, PlanError> {
    let entries: Vec<PreviewEntry> = changes
        .iter()
        .map(|change| PreviewEntry {
            original: change.target.clone(),
            target: change.original.clone(),
            changed: change.target != change.original,
        })
        .collect();
    finalize_plan(entries, existing)
}

fn finalize_plan(
    entries: Vec<PreviewEntry>,
    existing: &[OsString],
) -> Result<RenamePlan, PlanError> {
    // Every original name is treated as present, even if the caller omitted it.
    let mut existing_names: std::collections::BTreeSet<OsString> =
        existing.iter().cloned().collect();
    for entry in &entries {
        existing_names.insert(OsString::from(&entry.original));
    }

    let mut moving_sources: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    let mut seen_targets: std::collections::BTreeMap<&str, &str> =
        std::collections::BTreeMap::new();

    for (index, entry) in entries.iter().enumerate() {
        if !entry.changed {
            continue;
        }
        if let Err(error) = validate_entry_name(OsStr::new(&entry.target)) {
            let reason = match error {
                rcommander_core::CoreError::Refused { reason } => reason,
                other => other.to_string(),
            };
            return Err(PlanError::InvalidName {
                index,
                original: entry.original.clone(),
                target: entry.target.clone(),
                reason,
            });
        }
        if entry.target.chars().any(|character| character.is_control()) {
            return Err(PlanError::InvalidName {
                index,
                original: entry.original.clone(),
                target: entry.target.clone(),
                reason: "the name contains a control character".to_owned(),
            });
        }
        if let Some(first) = seen_targets.insert(&entry.target, &entry.original) {
            // Recover the first original name by finding the entry (there may be
            // only one changed entry per target at this point).
            return Err(PlanError::DuplicateTarget {
                target: entry.target.clone(),
                first: first.to_owned(),
                second: entry.original.clone(),
            });
        }
        moving_sources.insert(&entry.original);
    }

    for entry in &entries {
        if !entry.changed {
            continue;
        }
        if existing_names.contains(OsStr::new(&entry.target))
            && !moving_sources.contains(entry.target.as_str())
        {
            return Err(PlanError::Collision {
                original: entry.original.clone(),
                target: entry.target.clone(),
            });
        }
    }

    // Collect every occupied name (existing, targets, originals) so generated
    // temporary names can never collide with any of them.
    let mut occupied: std::collections::BTreeSet<OsString> = existing_names;
    for entry in &entries {
        occupied.insert(OsString::from(&entry.target));
    }

    let mut steps = Vec::new();
    let mut temporary_names: Vec<Option<String>> = vec![None; entries.len()];
    let mut counter = 0_u64;
    for (index, entry) in entries.iter().enumerate() {
        if !entry.changed {
            continue;
        }
        let temporary = loop {
            let candidate = format!(".rcommander-rename-tmp-{counter}");
            counter = counter.saturating_add(1);
            if !occupied.contains(OsStr::new(&candidate)) {
                break candidate;
            }
        };
        occupied.insert(OsString::from(&temporary));
        temporary_names[index] = Some(temporary.clone());
        steps.push(PlanStep {
            phase: StepPhase::SourceToTemp,
            entry_index: index,
            from: entry.original.clone(),
            to: temporary,
        });
    }

    for (index, entry) in entries.iter().enumerate() {
        if !entry.changed {
            continue;
        }
        let temporary = temporary_names[index]
            .as_ref()
            .expect("changed entry has a temporary name");
        steps.push(PlanStep {
            phase: StepPhase::TempToTarget,
            entry_index: index,
            from: temporary.clone(),
            to: entry.target.clone(),
        });
    }

    Ok(RenamePlan { entries, steps })
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;

    fn names(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    fn preview(plan: &RenamePlan) -> Vec<(&str, &str, bool)> {
        plan.entries
            .iter()
            .map(|entry| {
                (
                    entry.original.as_str(),
                    entry.target.as_str(),
                    entry.changed,
                )
            })
            .collect()
    }

    #[test]
    fn preview_shows_old_and_new_names_and_flags_changes() {
        let candidates = vec![
            Candidate::new("a.txt", None),
            Candidate::new("keep.txt", None),
        ];
        let plan = build_plan(
            &candidates,
            &names(&["a.txt", "keep.txt"]),
            &[
                Rule::SpacesToHyphens,
                Rule::Prefix("x_".to_owned()),
                Rule::Lowercase,
            ],
        )
        .expect("plan");
        // Prefix applies to both; lowercase changes none of these.
        assert_eq!(
            preview(&plan),
            vec![("a.txt", "x_a.txt", true), ("keep.txt", "x_keep.txt", true)]
        );
        assert_eq!(plan.changed_count(), 2);

        let same = build_plan(
            &[Candidate::new("keep.txt", None)],
            &names(&["keep.txt"]),
            &[Rule::Prefix(String::new())],
        )
        .expect("same");
        assert_eq!(preview(&same), vec![("keep.txt", "keep.txt", false)]);
        assert!(!same.has_changes());
        assert!(same.steps.is_empty());
    }

    #[test]
    fn swap_builds_two_phase_plan_through_unique_temps() {
        let changes = vec![
            RenameChange {
                original: "A.txt".to_owned(),
                target: "B.txt".to_owned(),
            },
            RenameChange {
                original: "B.txt".to_owned(),
                target: "A.txt".to_owned(),
            },
        ];
        let plan = build_undo_plan(&names(&["A.txt", "B.txt"]), &changes).expect("undo plan");
        assert!(plan.has_changes());
        assert_eq!(plan.steps.len(), 4);
        assert_eq!(plan.steps[0].phase, StepPhase::SourceToTemp);
        assert_eq!(plan.steps[2].phase, StepPhase::TempToTarget);
        let temps: std::collections::BTreeSet<&str> = plan
            .steps
            .iter()
            .take(2)
            .map(|step| step.to.as_str())
            .collect();
        assert_eq!(temps.len(), 2);
        assert!(
            temps
                .iter()
                .all(|name| name.starts_with(".rcommander-rename-tmp-"))
        );
    }

    #[test]
    fn chain_and_swap_are_allowed_when_all_sources_move() {
        let changes = vec![
            RenameChange {
                original: "A".to_owned(),
                target: "B".to_owned(),
            },
            RenameChange {
                original: "B".to_owned(),
                target: "C".to_owned(),
            },
        ];
        // After A→B and B→C the directory contains B and C; undo moves B→A
        // and C→B without touching an unrelated name.
        let plan = build_undo_plan(&names(&["B", "C"]), &changes).expect("undo chain");
        assert_eq!(
            plan.changes(),
            vec![
                RenameChange {
                    original: "B".to_owned(),
                    target: "A".to_owned(),
                },
                RenameChange {
                    original: "C".to_owned(),
                    target: "B".to_owned(),
                },
            ]
        );

        let swap = vec![
            RenameChange {
                original: "A".to_owned(),
                target: "B".to_owned(),
            },
            RenameChange {
                original: "B".to_owned(),
                target: "A".to_owned(),
            },
        ];
        let plan = build_undo_plan(&names(&["A", "B"]), &swap).expect("swap");
        assert_eq!(plan.steps.len(), 4);
    }

    #[test]
    fn existing_or_unchanged_target_is_a_collision() {
        let error = build_plan(
            &[Candidate::new("a", None)],
            &names(&["a", "a.txt"]),
            &[Rule::ChangeExtension("txt".to_owned())],
        )
        .expect_err("collides with existing a.txt");
        assert_eq!(
            error,
            PlanError::Collision {
                original: "a".to_owned(),
                target: "a.txt".to_owned(),
            }
        );

        let error = build_plan(
            &[
                Candidate::new("new.txt", None),
                Candidate::new("taken.txt", None),
            ],
            &names(&["new.txt", "taken.txt"]),
            &[Rule::Replace {
                from: "new".to_owned(),
                to: "taken".to_owned(),
            }],
        )
        .expect_err("collides with unchanged candidate");
        assert_eq!(
            error,
            PlanError::Collision {
                original: "new.txt".to_owned(),
                target: "taken.txt".to_owned(),
            }
        );

        let plan = build_plan(
            &[Candidate::new("keep.txt", None)],
            &names(&["keep.txt"]),
            &[Rule::ChangeExtension("txt".to_owned())],
        )
        .expect("self change is not a collision");
        assert!(!plan.has_changes());
    }

    #[test]
    fn duplicate_targets_are_reported_with_both_items() {
        let error = build_plan(
            &[
                Candidate::new("a1.txt", None),
                Candidate::new("a2.txt", None),
            ],
            &names(&["a1.txt", "a2.txt"]),
            &[Rule::Remove("1".to_owned()), Rule::Remove("2".to_owned())],
        )
        .expect_err("duplicate");
        assert_eq!(
            error,
            PlanError::DuplicateTarget {
                target: "a.txt".to_owned(),
                first: "a1.txt".to_owned(),
                second: "a2.txt".to_owned(),
            }
        );
    }

    #[test]
    fn invalid_names_are_refused_with_item() {
        for (rule, target) in [
            (Rule::Remove("a.txt".to_owned()), ""),
            (Rule::Prefix("../".to_owned()), "../a.txt"),
            (
                Rule::Replace {
                    from: "a.txt".to_owned(),
                    to: "..".to_owned(),
                },
                "..",
            ),
            (
                Rule::Replace {
                    from: "a.txt".to_owned(),
                    to: ".".to_owned(),
                },
                ".",
            ),
            (
                Rule::Replace {
                    from: "a.txt".to_owned(),
                    to: "\0".to_owned(),
                },
                "\0",
            ),
            (
                Rule::Replace {
                    from: "a.txt".to_owned(),
                    to: "x\ny".to_owned(),
                },
                "x\ny",
            ),
        ] {
            let error = build_plan(
                &[Candidate::new("a.txt", None)],
                &names(&["a.txt"]),
                &[rule],
            )
            .expect_err("invalid target");
            match error {
                PlanError::InvalidName {
                    original,
                    target: reported,
                    ..
                } => {
                    assert_eq!(original, "a.txt");
                    assert_eq!(reported, target);
                }
                other => panic!("unexpected error: {other:?}"),
            }
        }
    }

    #[test]
    fn rule_errors_and_non_utf8_are_reported_per_item() {
        let candidates = vec![
            Candidate::new("ok.txt", None),
            Candidate::new("bad.txt", None),
        ];
        let error = build_plan(
            &candidates,
            &names(&["ok.txt", "bad.txt"]),
            &[Rule::Remove(String::new())],
        )
        .expect_err("empty substring");
        assert_eq!(
            error,
            PlanError::Rule {
                index: 0,
                original: "ok.txt".to_owned(),
                source: RuleError::EmptySubstring { rule: "remove" },
            }
        );

        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            let broken = Candidate::new(OsString::from_vec(vec![b'b', 0xff]), None);
            let error = build_plan(&[broken], &[], &[Rule::Lowercase]).expect_err("utf8");
            assert!(matches!(error, PlanError::NonUtf8 { index: 0, .. }));
        }
    }

    #[test]
    fn duplicate_source_and_date_rule_errors_are_reported() {
        let candidates = vec![
            Candidate::new("same.txt", None),
            Candidate::new("same.txt", None),
        ];
        let error = build_plan(&candidates, &[], &[]).expect_err("duplicate source");
        assert_eq!(
            error,
            PlanError::DuplicateSource {
                index: 1,
                name: "same.txt".to_owned(),
                first_index: 0,
            }
        );

        let modified = UNIX_EPOCH + Duration::from_secs(0);
        let plan = build_plan(
            &[Candidate::new("a.txt", Some(modified))],
            &names(&["a.txt"]),
            &[Rule::Date {
                format: "%Y%m%d".to_owned(),
            }],
        )
        .expect("date plan");
        assert_eq!(plan.entries[0].target, "19700101a.txt");
    }

    #[test]
    fn scenario_four_preview_matches_rules() {
        let rules = [
            Rule::StripDiacritics,
            Rule::SpacesToHyphens,
            Rule::Prefix("web_".to_owned()),
        ];
        let candidates = vec![
            Candidate::new("Žlutá fotka 1.jpg", None),
            Candidate::new("Žlutá fotka 2.jpg", None),
        ];
        let plan = build_plan(
            &candidates,
            &names(&["Žlutá fotka 1.jpg", "Žlutá fotka 2.jpg"]),
            &rules,
        )
        .expect("scenario");
        assert_eq!(
            preview(&plan),
            vec![
                ("Žlutá fotka 1.jpg", "web_Zluta-fotka-1.jpg", true),
                ("Žlutá fotka 2.jpg", "web_Zluta-fotka-2.jpg", true),
            ]
        );
    }
}
