//! Safe move orchestration shared by filesystem backends (feature 024).
//!
//! Moving an entry across filesystems cannot be done with a single rename.
//! The fallback must copy the entry and verify the copy before touching the
//! source. This module encodes that order without performing I/O itself, so
//! every backend follows the same rule and tests can prove that a failed copy
//! never removes the source.

use crate::Result;

/// Result of first attempting to move an entry with a rename.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenameAttempt {
    /// The entry was renamed atomically.
    Renamed,
    /// Source and target are on different filesystems; copy then remove.
    CrossDevice,
}

/// Result of a completed move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveOutcome {
    /// A single rename moved the entry.
    Renamed,
    /// The entry was copied, verified and only then removed.
    CopiedAndRemoved,
}

/// Runs a move, falling back to copy–verify–remove across filesystems.
///
/// `rename` decides whether a cross-device fallback is needed. Errors from
/// `rename`, `copy`, `verify` and `remove` propagate unchanged. `remove` is
/// only called after both `copy` and `verify` succeeded, so a failed copy can
/// never delete the source.
pub fn move_with_copy_fallback<R, C, V, D>(
    rename: R,
    copy: C,
    verify: V,
    remove: D,
) -> Result<MoveOutcome>
where
    R: FnOnce() -> Result<RenameAttempt>,
    C: FnOnce() -> Result<()>,
    V: FnOnce() -> Result<()>,
    D: FnOnce() -> Result<()>,
{
    match rename()? {
        RenameAttempt::Renamed => Ok(MoveOutcome::Renamed),
        RenameAttempt::CrossDevice => {
            copy()?;
            verify()?;
            remove()?;
            Ok(MoveOutcome::CopiedAndRemoved)
        }
    }
}

/// Removes every target in order and stops at the first failure.
///
/// Returns the number of targets removed. On error the failing operation's
/// error (which carries the exact path) propagates unchanged and no later
/// target is attempted, so a partial failure never silently keeps deleting
/// entries the user has not been warned about.
pub fn remove_in_order<T, F>(targets: &[T], mut remove: F) -> Result<usize>
where
    F: FnMut(&T) -> Result<()>,
{
    let mut removed = 0;
    for target in targets {
        remove(target)?;
        removed += 1;
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::io;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;

    use super::*;
    use crate::CoreError;

    #[test]
    fn removal_runs_in_order_and_reports_the_count() {
        let targets = vec![
            PathBuf::from("/tmp/a"),
            PathBuf::from("/tmp/b"),
            PathBuf::from("/tmp/c"),
        ];
        let seen = Rc::new(RefCell::new(Vec::new()));
        let record = Rc::clone(&seen);

        let removed = remove_in_order(&targets, |target| {
            record.borrow_mut().push(target.clone());
            Ok(())
        })
        .expect("all removals");

        assert_eq!(removed, 3);
        assert_eq!(
            *seen.borrow(),
            vec![
                PathBuf::from("/tmp/a"),
                PathBuf::from("/tmp/b"),
                PathBuf::from("/tmp/c")
            ]
        );
    }

    #[test]
    fn first_error_stops_without_removing_later_targets() {
        let targets = vec![
            PathBuf::from("/tmp/a"),
            PathBuf::from("/tmp/denied"),
            PathBuf::from("/tmp/c"),
        ];
        let seen = Rc::new(RefCell::new(Vec::new()));
        let record = Rc::clone(&seen);

        let result = remove_in_order(&targets, |target| {
            record.borrow_mut().push(target.clone());
            if target == Path::new("/tmp/denied") {
                return Err(CoreError::io(
                    target,
                    io::Error::from(io::ErrorKind::PermissionDenied),
                ));
            }
            Ok(())
        });

        match result {
            Err(CoreError::Io { path, source }) => {
                assert_eq!(path, PathBuf::from("/tmp/denied"));
                assert_eq!(source.kind(), io::ErrorKind::PermissionDenied);
            }
            other => panic!("unexpected result: {other:?}"),
        }
        assert_eq!(
            *seen.borrow(),
            vec![PathBuf::from("/tmp/a"), PathBuf::from("/tmp/denied")],
            "the target after the failure must not be touched"
        );
    }

    #[test]
    fn empty_target_list_succeeds_with_zero_removed() {
        let targets: Vec<PathBuf> = Vec::new();

        let removed =
            remove_in_order(&targets, |_| panic!("nothing may be removed")).expect("empty batch");

        assert_eq!(removed, 0);
    }

    #[test]
    fn rename_success_never_copies_or_removes() {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let record = |name: &'static str| {
            let calls = Rc::clone(&calls);
            move || {
                calls.borrow_mut().push(name);
                Ok(())
            }
        };
        let rename_calls = Rc::clone(&calls);

        let outcome = move_with_copy_fallback(
            move || {
                rename_calls.borrow_mut().push("rename");
                Ok(RenameAttempt::Renamed)
            },
            record("copy"),
            record("verify"),
            record("remove"),
        )
        .expect("rename move");

        assert_eq!(outcome, MoveOutcome::Renamed);
        assert_eq!(*calls.borrow(), vec!["rename"]);
    }

    #[test]
    fn cross_device_move_copies_verifies_then_removes() {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let record = |name: &'static str| {
            let calls = Rc::clone(&calls);
            move || {
                calls.borrow_mut().push(name);
                Ok(())
            }
        };
        let rename_calls = Rc::clone(&calls);

        let outcome = move_with_copy_fallback(
            move || {
                rename_calls.borrow_mut().push("rename");
                Ok(RenameAttempt::CrossDevice)
            },
            record("copy"),
            record("verify"),
            record("remove"),
        )
        .expect("cross-device move");

        assert_eq!(outcome, MoveOutcome::CopiedAndRemoved);
        assert_eq!(*calls.borrow(), vec!["rename", "copy", "verify", "remove"]);
    }

    #[test]
    fn rename_error_stops_before_copy() {
        let copied = Rc::new(RefCell::new(false));
        let copied_flag = Rc::clone(&copied);

        let result: Result<MoveOutcome> = move_with_copy_fallback(
            || {
                Err(CoreError::io(
                    "/source",
                    io::Error::from(io::ErrorKind::PermissionDenied),
                ))
            },
            || {
                *copied_flag.borrow_mut() = true;
                Ok(())
            },
            || Ok(()),
            || Ok(()),
        );

        assert!(matches!(result, Err(CoreError::Io { .. })));
        assert!(!*copied.borrow(), "copy must not run after a rename error");
    }

    #[test]
    fn copy_failure_never_removes_the_source() {
        let removed = Rc::new(RefCell::new(false));
        let removed_flag = Rc::clone(&removed);

        let result = move_with_copy_fallback(
            || Ok(RenameAttempt::CrossDevice),
            || {
                Err(CoreError::io(
                    "/target",
                    io::Error::from(io::ErrorKind::PermissionDenied),
                ))
            },
            || Ok(()),
            || {
                *removed_flag.borrow_mut() = true;
                Ok(())
            },
        );

        assert!(matches!(result, Err(CoreError::Io { .. })));
        assert!(!*removed.borrow(), "source must stay after a failed copy");
    }

    #[test]
    fn verification_failure_never_removes_the_source() {
        let removed = Rc::new(RefCell::new(false));
        let removed_flag = Rc::clone(&removed);

        let result = move_with_copy_fallback(
            || Ok(RenameAttempt::CrossDevice),
            || Ok(()),
            || {
                Err(CoreError::Refused {
                    reason: "copy verification failed".to_owned(),
                })
            },
            || {
                *removed_flag.borrow_mut() = true;
                Ok(())
            },
        );

        assert!(matches!(result, Err(CoreError::Refused { .. })));
        assert!(
            !*removed.borrow(),
            "source must stay when verification fails"
        );
    }

    #[test]
    fn removal_error_is_reported_after_a_verified_copy() {
        let verified = Rc::new(RefCell::new(false));
        let verified_flag = Rc::clone(&verified);

        let result = move_with_copy_fallback(
            || Ok(RenameAttempt::CrossDevice),
            || Ok(()),
            || {
                *verified_flag.borrow_mut() = true;
                Ok(())
            },
            || {
                Err(CoreError::io(
                    "/source",
                    io::Error::from(io::ErrorKind::PermissionDenied),
                ))
            },
        );

        assert!(matches!(result, Err(CoreError::Io { .. })));
        assert!(*verified.borrow());
    }
}
