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
/// final outcomes through a non-blocking channel. Bounded concurrency is
/// configured through `transfers.concurrency` (feature 187).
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
    use std::thread;

    use rcommander_core::Result;
    use rcommander_core::backend::{Capabilities, FileEntry};
    use rcommander_core::queue::OperationState;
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
    enum ReadBehavior {
        BlockAll,
        BlockPath(PathBuf),
        FailPath(PathBuf),
    }

    #[derive(Debug)]
    struct ControlledReadBackend {
        inner: LocalBackend,
        behavior: ReadBehavior,
        entered: Arc<(Mutex<bool>, Condvar)>,
        release: Arc<(Mutex<bool>, Condvar)>,
        reads: Arc<Mutex<Vec<PathBuf>>>,
    }

    impl ControlledReadBackend {
        fn new() -> Self {
            Self::with_behavior(ReadBehavior::BlockAll)
        }

        fn blocking(path: &Path) -> Self {
            Self::with_behavior(ReadBehavior::BlockPath(path.to_path_buf()))
        }

        fn failing(path: &Path) -> Self {
            Self::with_behavior(ReadBehavior::FailPath(path.to_path_buf()))
        }

        fn with_behavior(behavior: ReadBehavior) -> Self {
            Self {
                inner: LocalBackend::new(),
                behavior,
                entered: Arc::new((Mutex::new(false), Condvar::new())),
                release: Arc::new((Mutex::new(false), Condvar::new())),
                reads: Arc::new(Mutex::new(Vec::new())),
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

        fn reads(&self) -> Vec<PathBuf> {
            self.reads.lock().expect("reads lock").clone()
        }

        fn block(&self) {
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
        }
    }

    impl FileBackend for ControlledReadBackend {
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
            self.reads
                .lock()
                .expect("reads lock")
                .push(path.to_path_buf());
            match &self.behavior {
                ReadBehavior::BlockAll => self.block(),
                ReadBehavior::BlockPath(blocked) if path == blocked => self.block(),
                ReadBehavior::BlockPath(_) => {}
                ReadBehavior::FailPath(failed) if path == failed => {
                    return Err(CoreError::io(
                        path,
                        io::Error::new(io::ErrorKind::PermissionDenied, "simulated read failure"),
                    ));
                }
                ReadBehavior::FailPath(_) => {}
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

        let backend = Arc::new(ControlledReadBackend::new());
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

    fn wait_for_queue_state(queue: &TransferQueue, id: OperationId, expected: &OperationState) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match queue.recv_timeout(Duration::from_millis(50)) {
                Ok(rcommander_core::queue::QueueEvent::StateChanged {
                    id: event_id,
                    state,
                    ..
                }) if event_id == id && &state == expected => return,
                Ok(_) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => panic!("transfer queue disconnected"),
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for transfer state {expected}"
            );
        }
    }

    fn wait_for_queue_outcome(queue: &TransferQueue, id: OperationId) -> TransferOutcome {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match queue.recv_timeout(Duration::from_millis(50)) {
                Ok(rcommander_core::queue::QueueEvent::Finished {
                    id: finished,
                    outcome,
                }) if finished == id => return outcome.into(),
                Ok(_) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => panic!("transfer queue disconnected"),
            }
            assert!(Instant::now() < deadline, "timed out waiting for outcome");
        }
    }

    fn staging_entry_with_child<F>(directory: &Path, child: &str, predicate: F) -> Option<PathBuf>
    where
        F: Fn(&Path) -> bool,
    {
        for entry in fs::read_dir(directory).ok()?.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with(".rcommander-transfer-tmp-") {
                continue;
            }
            let path = entry.path();
            if predicate(&path.join(child)) {
                return Some(path);
            }
        }
        None
    }

    #[test]
    fn pause_stops_further_files_and_resume_completes_without_damaging_target() {
        let temp = tempfile::tempdir().expect("tempdir");
        let source_tree = temp.path().join("src").join("tree");
        fs::create_dir_all(&source_tree).expect("source tree");
        let first = source_tree.join("a.txt");
        let second = source_tree.join("b.txt");
        fs::write(&first, b"alpha").expect("first source");
        fs::write(&second, b"beta!").expect("second source");
        let out = temp.path().join("out");
        fs::create_dir(&out).expect("out");
        let target = out.join("target");
        fs::create_dir(&target).expect("old target directory");
        fs::write(target.join("old.txt"), b"old target").expect("old target file");

        let backend = Arc::new(ControlledReadBackend::blocking(&first));
        let queue = TransferQueue::new().expect("transfer queue");
        let id = queue
            .submit(TransferTask {
                label: "pausable tree".to_owned(),
                source_backend: Arc::clone(&backend) as Arc<dyn FileBackend>,
                source: source_tree.clone(),
                destination_backend: Arc::new(LocalBackend::new()),
                destination_parent: out.clone(),
                name: OsString::from("target"),
                options: TransferOptions::copy().with_replace(true),
            })
            .expect("submit transfer");
        backend.wait_until_reading();

        assert!(queue.pause(id), "pause request");
        wait_for_queue_state(&queue, id, &OperationState::Paused);
        backend.release();

        let deadline = Instant::now() + Duration::from_secs(5);
        let staging = loop {
            if let Some(staging) = staging_entry_with_child(&out, "a.txt", |path| {
                fs::read(path).is_ok_and(|content| content == b"alpha")
            }) {
                break staging;
            }
            assert!(
                Instant::now() < deadline,
                "first file never appeared in transfer staging"
            );
            thread::sleep(Duration::from_millis(5));
        };
        thread::sleep(Duration::from_millis(60));

        assert_eq!(
            backend.reads(),
            vec![first.clone()],
            "pause must stop before reading the second source file"
        );
        assert!(!staging.join("b.txt").exists());
        assert_eq!(
            fs::read(target.join("old.txt")).expect("old target preserved"),
            b"old target"
        );
        assert!(!target.join("a.txt").exists());
        assert!(!out.join("target").join("b.txt").exists());
        assert_eq!(fs::read(&first).expect("first source kept"), b"alpha");
        assert_eq!(fs::read(&second).expect("second source kept"), b"beta!");

        assert!(queue.resume(id), "resume request");
        let outcome = wait_for_queue_outcome(&queue, id);
        let TransferOutcome::Completed(report) = outcome else {
            panic!("paused transfer did not complete after resume: {outcome:?}");
        };
        assert_eq!(report.files, 2);
        assert_eq!(report.directories, 1);
        assert_eq!(report.bytes, 10);
        assert!(!report.source_removed);
        assert_eq!(fs::read(target.join("a.txt")).expect("a copied"), b"alpha");
        assert_eq!(fs::read(target.join("b.txt")).expect("b copied"), b"beta!");
        assert!(!target.join("old.txt").exists());
        assert_eq!(fs::read(&first).expect("first source kept"), b"alpha");
        assert_eq!(fs::read(&second).expect("second source kept"), b"beta!");
        let names: Vec<String> = fs::read_dir(&out)
            .expect("out listing")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(names, vec!["target".to_owned()]);
    }

    #[test]
    fn failure_in_the_middle_of_queued_transfer_preserves_target_and_source() {
        let temp = tempfile::tempdir().expect("tempdir");
        let source_tree = temp.path().join("src").join("tree");
        fs::create_dir_all(&source_tree).expect("source tree");
        let first = source_tree.join("a.txt");
        let second = source_tree.join("b.txt");
        fs::write(&first, b"alpha").expect("first source");
        fs::write(&second, b"beta!").expect("second source");
        let out = temp.path().join("out");
        fs::create_dir(&out).expect("out");
        let target = out.join("target");
        fs::create_dir(&target).expect("old target directory");
        fs::write(target.join("old.txt"), b"old target").expect("old target file");

        let backend = Arc::new(ControlledReadBackend::failing(&second));
        let queue = TransferQueue::new().expect("transfer queue");
        let id = queue
            .submit(TransferTask {
                label: "failing tree".to_owned(),
                source_backend: Arc::clone(&backend) as Arc<dyn FileBackend>,
                source: source_tree.clone(),
                destination_backend: Arc::new(LocalBackend::new()),
                destination_parent: out.clone(),
                name: OsString::from("target"),
                options: TransferOptions::copy().with_replace(true),
            })
            .expect("submit transfer");
        let outcome = wait_for_queue_outcome(&queue, id);
        let TransferOutcome::Failed(message) = outcome else {
            panic!("mid-transfer failure must fail: {outcome:?}");
        };
        assert!(message.contains("simulated read failure"), "{message}");
        assert!(message.contains("b.txt"), "{message}");
        assert_eq!(
            fs::read(target.join("old.txt")).expect("old target preserved"),
            b"old target"
        );
        assert!(!target.join("a.txt").exists());
        assert!(!target.join("b.txt").exists());
        assert_eq!(fs::read(&first).expect("first source kept"), b"alpha");
        assert_eq!(fs::read(&second).expect("second source kept"), b"beta!");
        let names: Vec<String> = fs::read_dir(&out)
            .expect("out listing")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(names, vec!["target".to_owned()]);
        assert_eq!(
            backend.reads(),
            vec![first, second],
            "failure must abort before verification rereads"
        );
    }

    fn wait_until(label: &str, mut condition: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !condition() {
            assert!(Instant::now() < deadline, "timed out waiting for {label}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn collect_outcomes(
        queue: &TransferQueue,
        outcomes: &mut std::collections::HashMap<OperationId, TransferOutcome>,
        expected: usize,
    ) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while outcomes.len() < expected {
            match queue.recv_timeout(Duration::from_millis(50)) {
                Ok(rcommander_core::queue::QueueEvent::Finished { id, outcome }) => {
                    outcomes.insert(id, outcome.into());
                }
                Ok(_) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => panic!("transfer queue disconnected"),
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {expected} transfer outcomes"
            );
        }
    }

    #[test]
    fn configured_concurrency_runs_at_most_two_transfers_at_once() {
        let temp = tempfile::tempdir().expect("tempdir");
        let destination_dir = temp.path().join("out");
        fs::create_dir(&destination_dir).expect("out");
        let mut sources = Vec::new();
        let mut controls = Vec::new();
        let mut ids = Vec::new();
        let queue = TransferQueue::with_concurrency(2).expect("transfer queue");

        for index in 0..3 {
            let source = temp.path().join(format!("source-{index}.txt"));
            fs::write(&source, format!("payload-{index}")).expect("source");
            let control = Arc::new(ControlledReadBackend::new());
            let id = queue
                .submit(TransferTask {
                    label: format!("parallel {index}"),
                    source_backend: Arc::clone(&control) as Arc<dyn FileBackend>,
                    source: source.clone(),
                    destination_backend: Arc::new(LocalBackend::new()),
                    destination_parent: destination_dir.clone(),
                    name: OsString::from(format!("target-{index}.txt")),
                    options: TransferOptions::copy(),
                })
                .expect("submit");
            sources.push(source);
            controls.push(control);
            ids.push(id);
        }

        wait_until("two concurrent reads", || {
            controls
                .iter()
                .filter(|control| !control.reads().is_empty())
                .count()
                == 2
        });
        thread::sleep(Duration::from_millis(100));
        assert!(
            controls[2].reads().is_empty(),
            "the third transfer must wait for a free slot"
        );

        controls[0].release();
        wait_until("the third transfer to start", || {
            !controls[2].reads().is_empty()
        });
        controls[1].release();
        controls[2].release();

        let mut outcomes = std::collections::HashMap::new();
        collect_outcomes(&queue, &mut outcomes, 3);
        for (index, id) in ids.into_iter().enumerate() {
            assert!(
                matches!(outcomes.get(&id), Some(TransferOutcome::Completed(report)) if report.files == 1 && report.bytes == format!("payload-{index}").len() as u64),
                "transfer {index} outcome: {:?}",
                outcomes.get(&id)
            );
            assert_eq!(
                fs::read(destination_dir.join(format!("target-{index}.txt"))).expect("target"),
                format!("payload-{index}").as_bytes()
            );
            assert_eq!(
                fs::read(&sources[index]).expect("source"),
                format!("payload-{index}").as_bytes()
            );
        }
        let leftovers: Vec<String> = fs::read_dir(&destination_dir)
            .expect("out")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(".rcommander-transfer-"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "temporary data left behind: {leftovers:?}"
        );
    }

    #[test]
    fn a_failed_parallel_transfer_does_not_damage_others_or_sources() {
        let temp = tempfile::tempdir().expect("tempdir");
        let destination_dir = temp.path().join("out");
        fs::create_dir(&destination_dir).expect("out");
        let slow_source = temp.path().join("slow.txt");
        let bad_source = temp.path().join("bad.txt");
        let good_source = temp.path().join("good.txt");
        fs::write(&slow_source, b"slow-data").expect("slow source");
        fs::write(&bad_source, b"bad-data").expect("bad source");
        fs::write(&good_source, b"good-data").expect("good source");
        fs::write(destination_dir.join("slow.txt"), b"old-slow").expect("old slow target");
        fs::write(destination_dir.join("bad.txt"), b"old-bad").expect("old bad target");

        let slow_backend = Arc::new(ControlledReadBackend::new());
        let bad_backend = Arc::new(ControlledReadBackend::failing(&bad_source));
        let good_backend = Arc::new(ControlledReadBackend::with_behavior(
            ReadBehavior::FailPath(temp.path().join("never")),
        ));
        let queue = TransferQueue::with_concurrency(2).expect("transfer queue");

        let slow_id = queue
            .submit(TransferTask {
                label: "slow".to_owned(),
                source_backend: Arc::clone(&slow_backend) as Arc<dyn FileBackend>,
                source: slow_source.clone(),
                destination_backend: Arc::new(LocalBackend::new()),
                destination_parent: destination_dir.clone(),
                name: OsString::from("slow.txt"),
                options: TransferOptions::move_entry().with_replace(true),
            })
            .expect("submit slow");
        wait_until("slow transfer read", || !slow_backend.reads().is_empty());
        let bad_id = queue
            .submit(TransferTask {
                label: "bad".to_owned(),
                source_backend: Arc::clone(&bad_backend) as Arc<dyn FileBackend>,
                source: bad_source.clone(),
                destination_backend: Arc::new(LocalBackend::new()),
                destination_parent: destination_dir.clone(),
                name: OsString::from("bad.txt"),
                options: TransferOptions::move_entry().with_replace(true),
            })
            .expect("submit bad");
        let good_id = queue
            .submit(TransferTask {
                label: "good".to_owned(),
                source_backend: Arc::clone(&good_backend) as Arc<dyn FileBackend>,
                source: good_source.clone(),
                destination_backend: Arc::new(LocalBackend::new()),
                destination_parent: destination_dir.clone(),
                name: OsString::from("good.txt"),
                options: TransferOptions::copy(),
            })
            .expect("submit good");

        let mut outcomes = std::collections::HashMap::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !outcomes.contains_key(&bad_id) || !outcomes.contains_key(&good_id) {
            match queue.recv_timeout(Duration::from_millis(50)) {
                Ok(rcommander_core::queue::QueueEvent::Finished { id, outcome }) => {
                    outcomes.insert(id, outcome.into());
                }
                Ok(_) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => panic!("transfer queue disconnected"),
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for isolated outcomes"
            );
        }
        assert!(
            matches!(outcomes.get(&bad_id), Some(TransferOutcome::Failed(message)) if message.contains("simulated read failure")),
            "bad outcome: {:?}",
            outcomes.get(&bad_id)
        );
        assert_eq!(
            fs::read(destination_dir.join("bad.txt")).expect("old bad target kept"),
            b"old-bad"
        );
        assert_eq!(fs::read(&bad_source).expect("bad source kept"), b"bad-data");
        assert!(
            matches!(outcomes.get(&good_id), Some(TransferOutcome::Completed(report)) if report.files == 1 && report.bytes == 9),
            "good outcome: {:?}",
            outcomes.get(&good_id)
        );
        assert_eq!(
            fs::read(destination_dir.join("good.txt")).expect("good target"),
            b"good-data"
        );
        assert_eq!(
            fs::read(&good_source).expect("good source kept"),
            b"good-data"
        );
        assert_eq!(
            fs::read(destination_dir.join("slow.txt")).expect("old slow target kept"),
            b"old-slow"
        );

        slow_backend.release();
        collect_outcomes(&queue, &mut outcomes, 3);
        assert!(
            matches!(outcomes.get(&slow_id), Some(TransferOutcome::Completed(report)) if report.source_removed),
            "slow outcome: {:?}",
            outcomes.get(&slow_id)
        );
        assert_eq!(
            fs::read(destination_dir.join("slow.txt")).expect("slow target"),
            b"slow-data"
        );
        assert!(!slow_source.exists(), "slow source removed only after move");
        let leftovers: Vec<String> = fs::read_dir(&destination_dir)
            .expect("out")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(".rcommander-transfer-"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "temporary data left behind: {leftovers:?}"
        );
    }
}
