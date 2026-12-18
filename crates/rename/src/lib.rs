//! Batch rename engine (features 051–057, 059–065, 070–072).
//!
//! The crate is pure: rules transform names without touching the disk, the
//! preview module validates collisions and builds a cycle-safe plan through
//! unique temporary names, and the executor calls a supplied rename function
//! with `replace == false` while maintaining an undo list.

pub mod execute;
pub mod plan;
pub mod rules;

pub use execute::{ExecutionFailure, ExecutionOutcome, ItemState, RecoveryIssue, execute_plan};
pub use plan::{
    Candidate, PlanError, PlanStep, PreviewEntry, RenameChange, RenamePlan, StepPhase, build_plan,
    build_undo_plan,
};
pub use rules::{
    MAX_NUMBER_WIDTH, Rule, RuleError, apply_rules, format_timestamp, strip_diacritics,
    validate_date_format,
};
