//! Background server-to-server and local transfer worker (features 128, 129,
//! 184).
//!
//! Transfers are queued through [`rcommander_core::queue::OperationQueue`],
//! which runs a manager and worker threads outside the terminal event loop
//! and reports typed states, progress and outcomes through a channel. The
//! queue keeps the UI responsive; cancellation and pausing are cooperative at
//! progress boundaries, and the transfer layer cleans up staging data while
//! preserving both the source and any previous target.

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

use rcommander_core::CoreError;
use rcommander_core::backend::FileBackend;
use rcommander_core::queue::{JobContext, OperationId, OperationOutcome, OperationQueue};
use rcommander_fs_remote::{
    TransferOptions, TransferProgress, TransferReport, transfer_entry_with_progress,
};

/// Plain-data description of one background transfer.
#[derive(Clone)]
pub struct TransferTask {
    /// Label shown in progress and result messages.
    pub label: String,
    /// Backend holding the source entry.
    pub source_backend: Arc<dyn FileBackend>,
    /// Path of the source file, directory tree or symbolic link.
    pub source: PathBuf,
    /// Backend that receives the copy.
    pub destination_backend: Arc<dyn FileBackend>,
    /// Directory in the destination backend where the entry is created.
    pub destination_parent: PathBuf,
    /// Single-component name of the destination entry.
    pub name: OsString,
    /// Copy/move and collision handling options.
    pub options: TransferOptions,
}

impl std::fmt::Debug for TransferTask {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TransferTask")
            .field("label", &self.label)
            .field("source", &self.source)
            .field("destination_parent", &self.destination_parent)
            .field("name", &self.name)
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

impl PartialEq for TransferTask {
    fn eq(&self, other: &Self) -> bool {
        self.label == other.label
            && self.source == other.source
            && self.destination_parent == other.destination_parent
            && self.name == other.name
            && self.options == other.options
    }
}

impl Eq for TransferTask {}

/// Final result of a background transfer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferOutcome {
    /// Copy verified and, for moves, the source was removed.
    Completed(TransferReport),
    /// The user cancelled before the source was removed; staging was cleaned.
    Cancelled,
    /// The transfer failed with the exact error message.
    Failed(String),
}

/// Message delivered from the transfer worker to the event loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferUpdate {
    /// Progress snapshot at a file or phase boundary.
    Progress(TransferProgress),
    /// Final outcome delivered exactly once before the worker exits.
    Finished(TransferOutcome),
}

impl From<OperationOutcome<TransferReport>> for TransferOutcome {
    fn from(outcome: OperationOutcome<TransferReport>) -> Self {
        match outcome {
            OperationOutcome::Completed(report) => Self::Completed(report),
            OperationOutcome::Failed(message) => Self::Failed(message),
            OperationOutcome::Cancelled => Self::Cancelled,
        }
    }
}

fn cancelled_error() -> CoreError {
    CoreError::Refused {
        reason: "transfer cancelled by user".to_owned(),
    }
}

fn execute_transfer(
    task: TransferTask,
    context: &JobContext<TransferProgress, TransferReport>,
) -> Result<TransferReport, String> {
    transfer_entry_with_progress(
        task.source_backend.as_ref(),
        &task.source,
        task.destination_backend.as_ref(),
        &task.destination_parent,
        &task.name,
        task.options,
        &mut |progress| {
            if context.checkpoint().is_err() {
                return Err(cancelled_error());
            }
            context.progress(progress.clone());
            Ok(())
        },
    )
    .map_err(|error| error.to_string())
}

/// Background queue for transfers (features 125, 129, 184).
///
/// Jobs keep submission order and report typed state changes, progress and
/// final outcomes through a non-blocking channel. A single worker slot is the
/// default until configurable bounded concurrency is wired in E7-T03.
pub struct TransferQueue {
    queue: OperationQueue<TransferProgress, TransferReport>,
}

impl std::fmt::Debug for TransferQueue {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TransferQueue")
            .finish_non_exhaustive()
    }
}

impl TransferQueue {
    /// Starts a transfer queue with one worker slot.
    pub fn new() -> io::Result<Self> {
        Self::with_concurrency(1)
    }

    /// Starts a transfer queue with a bounded number of worker slots.
    pub fn with_concurrency(max_concurrency: usize) -> io::Result<Self> {
        Ok(Self {
            queue: OperationQueue::new(max_concurrency)?,
        })
    }

    /// Enqueues one transfer without blocking the caller.
    pub fn submit(&self, task: TransferTask) -> io::Result<OperationId> {
        let label = task.label.clone();
        self.queue
            .submit(label, move |context| execute_transfer(task, context))
            .map_err(|error| io::Error::new(io::ErrorKind::BrokenPipe, error))
    }

    /// Requests pause of a running transfer at its next progress boundary.
    #[must_use]
    pub fn pause(&self, id: OperationId) -> bool {
        self.queue.pause(id).is_ok()
    }

    /// Resumes a paused transfer.
    #[must_use]
    pub fn resume(&self, id: OperationId) -> bool {
        self.queue.resume(id).is_ok()
    }

    /// Requests cooperative cancellation of a queued or running transfer.
    #[must_use]
    pub fn cancel(&self, id: OperationId) -> bool {
        self.queue.cancel(id).is_ok()
    }

    /// Receives one pending queue event without blocking.
    pub fn try_recv(
        &self,
    ) -> Result<rcommander_core::queue::QueueEvent<TransferProgress, TransferReport>, TryRecvError>
    {
        self.queue.try_recv()
    }

    /// Waits up to `timeout` for one queue event.
    pub fn recv_timeout(
        &self,
        timeout: Duration,
    ) -> Result<
        rcommander_core::queue::QueueEvent<TransferProgress, TransferReport>,
        RecvTimeoutError,
    > {
        self.queue.recv_timeout(timeout)
    }
}

/// Handle to one running background transfer (compatibility wrapper used by
/// the single-transfer API and its existing tests).
#[derive(Debug)]
pub struct TransferHandle {
    queue: OperationQueue<TransferProgress, TransferReport>,
    id: OperationId,
    cancelled: Arc<AtomicBool>,
}

impl TransferHandle {
    /// Receives one pending update without blocking.
    pub fn try_recv(&self) -> Result<TransferUpdate, TryRecvError> {
        loop {
            match self.queue.try_recv()? {
                rcommander_core::queue::QueueEvent::Progress { id, progress } if id == self.id => {
                    return Ok(TransferUpdate::Progress(progress));
                }
                rcommander_core::queue::QueueEvent::Finished { id, outcome } if id == self.id => {
                    return Ok(TransferUpdate::Finished(outcome.into()));
                }
                rcommander_core::queue::QueueEvent::StateChanged { .. }
                | rcommander_core::queue::QueueEvent::Progress { .. }
                | rcommander_core::queue::QueueEvent::Finished { .. } => {}
            }
        }
    }

    /// Waits up to `timeout` for one update (used by tests and callers).
    pub fn recv_timeout(&self, timeout: Duration) -> Result<TransferUpdate, RecvTimeoutError> {
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(RecvTimeoutError::Timeout);
            }
            match self.queue.recv_timeout(remaining)? {
                rcommander_core::queue::QueueEvent::Progress { id, progress } if id == self.id => {
                    return Ok(TransferUpdate::Progress(progress));
                }
                rcommander_core::queue::QueueEvent::Finished { id, outcome } if id == self.id => {
                    return Ok(TransferUpdate::Finished(outcome.into()));
                }
                rcommander_core::queue::QueueEvent::StateChanged { .. }
                | rcommander_core::queue::QueueEvent::Progress { .. }
                | rcommander_core::queue::QueueEvent::Finished { .. } => {}
            }
        }
    }

    /// Requests cooperative cancellation of the transfer.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        let _ = self.queue.cancel(self.id);
    }

    /// True once cancellation was requested or the handle was dropped.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

impl Drop for TransferHandle {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Starts a transfer on a background queue and returns its update handle.
///
/// Dropping the handle requests cancellation. The worker then stops at the
/// next progress boundary and never removes the source before the destination
/// was verified.
pub fn spawn_transfer(task: TransferTask) -> io::Result<TransferHandle> {
    let queue = TransferQueue::new()?;
    let id = queue.submit(task)?;
    Ok(TransferHandle {
        queue: queue.queue,
        id,
        cancelled: Arc::new(AtomicBool::new(false)),
    })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::{Condvar, Mutex};

    use rcommander_core::Result;
    use rcommander_core::backend::{Capabilities, FileEntry};
    use rcommander_fs_local::LocalBackend;

    use super::*;

    fn local_task(
        source: &Path,
        target_dir: &Path,
        name: &str,
        options: TransferOptions,
    ) -> TransferTask {
        TransferTask {
            label: "test".to_owned(),
            source_backend: Arc::new(LocalBackend::new()),
            source: source.to_path_buf(),
            destination_backend: Arc::new(LocalBackend::new()),
            destination_parent: target_dir.to_path_buf(),
            name: OsString::from(name),
            options,
        }
    }

    #[test]
    fn background_copy_reports_progress_and_completes() {
        let temp = tempfile::tempdir().expect("tempdir");
        let source_path = temp.path().join("source.txt");
        let destination_dir = temp.path().join("out");
        fs::write(&source_path, b"background payload").expect("source");
        fs::create_dir_all(&destination_dir).expect("target dir");

        let handle = spawn_transfer(local_task(
            &source_path,
            &destination_dir,
            "copy.txt",
            TransferOptions::copy(),
        ))
        .expect("worker");

        let mut progress = Vec::new();
        let outcome = loop {
            match handle
                .recv_timeout(Duration::from_secs(5))
                .expect("worker update")
            {
                TransferUpdate::Progress(snapshot) => progress.push(snapshot),
                TransferUpdate::Finished(outcome) => break outcome,
            }
        };

        assert_eq!(
            outcome,
            TransferOutcome::Completed(TransferReport {
                files: 1,
                directories: 0,
                symlinks: 0,
                bytes: 18,
                source_removed: false,
            })
        );
        assert!(
            progress.iter().any(|snapshot| snapshot.total_files == 1
                && snapshot.total_bytes == 18
                && snapshot.completed_files == 1
                && snapshot.transferred_bytes == 18),
            "progress: {progress:?}"
        );
        assert_eq!(
            fs::read(destination_dir.join("copy.txt")).expect("copied file"),
            b"background payload"
        );
        assert_eq!(
            fs::read(&source_path).expect("source kept"),
            b"background payload"
        );
    }

    #[derive(Debug)]
    struct BlockingReadBackend {
        inner: LocalBackend,
        entered: Arc<(Mutex<bool>, Condvar)>,
        release: Arc<(Mutex<bool>, Condvar)>,
    }

    impl BlockingReadBackend {
        fn new() -> Self {
            Self {
                inner: LocalBackend::new(),
                entered: Arc::new((Mutex::new(false), Condvar::new())),
                release: Arc::new((Mutex::new(false), Condvar::new())),
            }
        }

        fn wait_until_reading(&self) {
            let (lock, condvar) = &*self.entered;
            let mut entered = lock.lock().expect("entered lock");
            while !*entered {
                entered = condvar.wait(entered).expect("entered wait");
            }
        }

        fn release(&self) {
            let (lock, condvar) = &*self.release;
            *lock.lock().expect("release lock") = true;
            condvar.notify_all();
        }
    }

    impl FileBackend for BlockingReadBackend {
        fn capabilities(&self) -> Capabilities {
            self.inner.capabilities()
        }

        fn list(&self, directory: &Path) -> Result<Vec<FileEntry>> {
            self.inner.list(directory)
        }

        fn stat(&self, path: &Path) -> Result<FileEntry> {
            self.inner.stat(path)
        }

        fn create_dir(&self, parent: &Path, name: &OsStr) -> Result<PathBuf> {
            self.inner.create_dir(parent, name)
        }

        fn create_file(&self, parent: &Path, name: &OsStr) -> Result<PathBuf> {
            self.inner.create_file(parent, name)
        }

        fn read_file(&self, path: &Path) -> Result<Vec<u8>> {
            {
                let (lock, condvar) = &*self.entered;
                *lock.lock().expect("entered lock") = true;
                condvar.notify_all();
            }
            {
                let (lock, condvar) = &*self.release;
                let mut released = lock.lock().expect("release lock");
                while !*released {
                    released = condvar.wait(released).expect("release wait");
                }
            }
            self.inner.read_file(path)
        }

        fn write_file(
            &self,
            parent: &Path,
            name: &OsStr,
            content: &[u8],
            replace: bool,
        ) -> Result<PathBuf> {
            self.inner.write_file(parent, name, content, replace)
        }

        fn rename(&self, source: &Path, new_name: &OsStr, replace: bool) -> Result<PathBuf> {
            self.inner.rename(source, new_name, replace)
        }

        fn copy(
            &self,
            source: &Path,
            parent: &Path,
            name: &OsStr,
            replace: bool,
        ) -> Result<PathBuf> {
            self.inner.copy(source, parent, name, replace)
        }

        fn move_entry(
            &self,
            source: &Path,
            parent: &Path,
            name: &OsStr,
            replace: bool,
        ) -> Result<PathBuf> {
            self.inner.move_entry(source, parent, name, replace)
        }

        fn remove_entry(&self, path: &Path, recursive: bool) -> Result<()> {
            self.inner.remove_entry(path, recursive)
        }

        fn create_symlink(
            &self,
            target: &Path,
            parent: &Path,
            name: &OsStr,
            allow_dangling: bool,
        ) -> Result<PathBuf> {
            self.inner
                .create_symlink(target, parent, name, allow_dangling)
        }

        fn create_hardlink(&self, source: &Path, parent: &Path, name: &OsStr) -> Result<PathBuf> {
            self.inner.create_hardlink(source, parent, name)
        }

        fn chmod(&self, path: &Path, mode: u32) -> Result<()> {
            self.inner.chmod(path, mode)
        }

        fn chown(&self, path: &Path, uid: u32, gid: u32) -> Result<()> {
            self.inner.chown(path, uid, gid)
        }
    }

    #[test]
    fn cancellation_preserves_target_and_source_and_ui_handles_input_while_running() {
        let temp = tempfile::tempdir().expect("tempdir");
        let source_path = temp.path().join("source.bin");
        let destination_dir = temp.path().join("out");
        fs::write(&source_path, b"new transfer payload").expect("source");
        fs::create_dir_all(&destination_dir).expect("target dir");
        let target = destination_dir.join("target.bin");
        fs::write(&target, b"old target").expect("old target");

        let backend = Arc::new(BlockingReadBackend::new());
        let task = TransferTask {
            label: "blocked transfer".to_owned(),
            source_backend: Arc::clone(&backend) as Arc<dyn FileBackend>,
            source: source_path.clone(),
            destination_backend: Arc::new(LocalBackend::new()),
            destination_parent: destination_dir.clone(),
            name: OsString::from("target.bin"),
            options: TransferOptions::move_entry().with_replace(true),
        };

        let mut app = crate::App::new();
        let handle = spawn_transfer(task).expect("worker");
        backend.wait_until_reading();
        let mut seen = Vec::new();
        while let Ok(update) = handle.try_recv() {
            match update {
                TransferUpdate::Progress(snapshot) => seen.push(snapshot),
                TransferUpdate::Finished(outcome) => panic!("unexpected finish: {outcome:?}"),
            }
        }
        assert!(
            seen.iter()
                .any(|snapshot| snapshot.phase == rcommander_fs_remote::TransferPhase::Scanning),
            "seen: {seen:?}"
        );
        assert!(
            seen.iter().any(|snapshot| {
                snapshot.phase == rcommander_fs_remote::TransferPhase::Copying
                    && snapshot.total_files == 1
                    && snapshot.total_bytes == 20
            }),
            "seen: {seen:?}"
        );

        // While the worker is blocked in the source read, the UI still
        // processes user actions and the progress channel is non-blocking.
        app.handle_action(rcommander_config::Action::CommandPalette);
        assert!(app.palette_open());
        app.handle_action(rcommander_config::Action::Cancel);
        assert!(!app.palette_open());
        assert!(matches!(handle.try_recv(), Err(TryRecvError::Empty)));

        handle.cancel();
        backend.release();
        let outcome = loop {
            match handle
                .recv_timeout(Duration::from_secs(5))
                .expect("worker update")
            {
                TransferUpdate::Progress(_) => {}
                TransferUpdate::Finished(outcome) => break outcome,
            }
        };
        assert_eq!(outcome, TransferOutcome::Cancelled);
        assert_eq!(fs::read(&target).expect("old target"), b"old target");
        assert_eq!(
            fs::read(&source_path).expect("source kept"),
            b"new transfer payload"
        );
        let names: Vec<String> = fs::read_dir(&destination_dir)
            .expect("target listing")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(names, vec!["target.bin".to_owned()]);
    }
}
