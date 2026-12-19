//! Background worker for directory-size calculations (feature 193).
//!
//! The terminal event loop never computes directory sizes itself. It hands a
//! list of directories to [`spawn_directory_sizes`] and polls the returned
//! channel, so slow or huge trees cannot freeze input or rendering.

use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use crate::error::{Result, SearchError};
use crate::space::{DirectoryUsage, directory_usage};

/// One directory-size result delivered by the background worker.
#[derive(Debug)]
pub struct DirectorySizeUpdate {
    /// Exact directory path that was requested.
    pub path: PathBuf,
    /// Usage data, or an error when the root could not be inspected.
    pub result: Result<DirectoryUsage>,
}

/// Starts a background thread that measures each directory in order.
///
/// Returns immediately with a channel receiver. Dropping the receiver makes
/// the worker stop quietly at its next send, so closing the UI cannot leak by
/// blocking on a full channel. The order of updates matches `paths`.
pub fn spawn_directory_sizes(paths: Vec<PathBuf>) -> io::Result<Receiver<DirectorySizeUpdate>> {
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .name("rcommander-dir-sizes".to_owned())
        .spawn(move || {
            for path in paths {
                let result = directory_usage(&path);
                let update = DirectorySizeUpdate {
                    path: path.clone(),
                    result,
                };
                if sender.send(update).is_err() {
                    break;
                }
            }
        })?;
    Ok(receiver)
}

/// Measures directories on the current thread for callers that want direct
/// results without a UI loop.
#[must_use]
pub fn measure_directories(paths: &[PathBuf]) -> Vec<DirectorySizeUpdate> {
    paths
        .iter()
        .map(|path| DirectorySizeUpdate {
            path: path.clone(),
            result: directory_usage(path),
        })
        .collect()
}

/// Converts an update into a short status line, keeping exact paths in errors.
#[must_use]
pub fn describe_update(update: &DirectorySizeUpdate) -> String {
    match &update.result {
        Ok(usage) => format!(
            "{}: {} ({} files)",
            update.path.display(),
            crate::space::format_bytes(usage.total_bytes),
            usage.file_count
        ),
        Err(SearchError::Io { path, source }) => {
            format!("Cannot measure {}: {source}", path.display())
        }
        Err(error) => format!("Cannot measure {}: {error}", update.path.display()),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::Duration;

    use tempfile::TempDir;

    use super::*;

    #[test]
    fn worker_reports_every_requested_directory_through_channel() {
        let temp = TempDir::new().expect("tempdir");
        let first = temp.path().join("first");
        let second = temp.path().join("second");
        fs::create_dir(&first).expect("first dir");
        fs::create_dir(&second).expect("second dir");
        fs::write(first.join("a.bin"), vec![0_u8; 10]).expect("write a");
        fs::write(second.join("b.bin"), vec![0_u8; 25]).expect("write b");

        let receiver =
            spawn_directory_sizes(vec![first.clone(), second.clone()]).expect("spawn worker");
        let update_one = receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("first update");
        let update_two = receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("second update");

        assert_eq!(update_one.path, first);
        assert_eq!(
            update_one.result.expect("first usage").total_bytes,
            10
        );
        assert_eq!(update_two.path, second);
        assert_eq!(
            update_two.result.expect("second usage").total_bytes,
            25
        );
        assert!(matches!(
            receiver.recv_timeout(Duration::from_millis(100)),
            Err(RecvTimeoutError::Disconnected | RecvTimeoutError::Timeout)
        ));
    }

    #[test]
    fn worker_keeps_path_errors_in_its_update_and_ends_after_close() {
        let temp = TempDir::new().expect("tempdir");
        let missing = temp.path().join("missing");
        let receiver =
            spawn_directory_sizes(vec![missing.clone()]).expect("spawn worker");
        let update = receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("update");
        assert_eq!(update.path, missing);
        let error = update.result.expect_err("missing root");
        assert!(matches!(error, SearchError::Io { ref path, .. } if path == &missing));

        let many = (0..100)
            .map(|index| temp.path().join(format!("dir-{index}")))
            .collect();
        let receiver = spawn_directory_sizes(many).expect("spawn worker");
        drop(receiver);
    }

    #[test]
    fn direct_measure_and_description_keep_exact_references() {
        let temp = TempDir::new().expect("tempdir");
        fs::write(temp.path().join("file.bin"), [1_u8, 2, 3]).expect("write");
        let updates = measure_directories(std::slice::from_ref(&temp.path().to_path_buf()));
        assert_eq!(updates.len(), 1);
        let description = describe_update(&updates[0]);
        assert!(description.contains("3 B"));
        assert!(description.contains("1 files"));

        let missing = temp.path().join("missing");
        let updates = measure_directories(std::slice::from_ref(&missing));
        let description = describe_update(&updates[0]);
        assert!(description.contains(&missing.display().to_string()));
    }
}
