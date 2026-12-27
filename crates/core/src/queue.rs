//! Background operation queue and typed operation states (feature 184).
//!
//! The queue model separates state transitions from the execution thread.
//! [`OperationRecord`] validates every transition and returns a typed
//! [`TransitionError`] for invalid ones. [`OperationQueue`] runs submitted
//! closures on background worker threads, delivers state changes, progress
//! and final outcomes through a channel, and never blocks the caller/UI.
//!
//! Jobs can call [`JobContext::checkpoint`] at safe boundaries. While an
//! operation is paused the checkpoint blocks cooperatively until resume or
//! cancellation; jobs that never checkpoint still become cancelled once they
//! return, but callers are expected to check at data boundaries.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use thiserror::Error;

/// Stable identifier assigned to one queued operation.
pub type OperationId = u64;

/// Lifecycle states of an operation in the queue (feature 184).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OperationState {
    /// Waiting for a worker slot.
    Queued,
    /// Currently executing on a worker thread.
    Running,
    /// Execution is paused at a cooperative checkpoint.
    Paused,
    /// Finished successfully.
    Completed,
    /// Finished with an error message that is safe to show to the user.
    Failed {
        /// Description of the failure; must never contain secrets.
        message: String,
    },
    /// Cancelled by the user before completion.
    Cancelled,
}

impl OperationState {
    /// True when the state is terminal and cannot transition further.
    #[must_use]
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Failed { .. } | Self::Cancelled
        )
    }

    /// Checks whether a typed transition from `self` to `next` is legal.
    #[must_use]
    pub fn can_transition_to(&self, next: &Self) -> bool {
        match self {
            Self::Queued => matches!(next, Self::Running | Self::Cancelled),
            Self::Running => matches!(
                next,
                Self::Paused | Self::Completed | Self::Failed { .. } | Self::Cancelled
            ),
            Self::Paused => matches!(
                next,
                Self::Running | Self::Completed | Self::Failed { .. } | Self::Cancelled
            ),
            Self::Completed | Self::Failed { .. } | Self::Cancelled => false,
        }
    }
}

impl fmt::Display for OperationState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Queued => formatter.write_str("queued"),
            Self::Running => formatter.write_str("running"),
            Self::Paused => formatter.write_str("paused"),
            Self::Completed => formatter.write_str("completed"),
            Self::Failed { message } => write!(formatter, "failed ({message})"),
            Self::Cancelled => formatter.write_str("cancelled"),
        }
    }
}

/// Error returned when an operation state transition is not allowed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("invalid operation state transition from {from} to {to}")]
pub struct TransitionError {
    /// State before the rejected transition.
    pub from: OperationState,
    /// Requested target state.
    pub to: OperationState,
}

/// One operation record with a typed, validated lifecycle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationRecord {
    /// Stable operation identifier.
    id: OperationId,
    /// Human-readable label shown in the queue view.
    label: String,
    /// Current validated state.
    state: OperationState,
}

impl OperationRecord {
    /// Creates a new record in [`OperationState::Queued`].
    #[must_use]
    pub fn new(id: OperationId, label: impl Into<String>) -> Self {
        Self {
            id,
            label: label.into(),
            state: OperationState::Queued,
        }
    }

    /// Stable operation identifier.
    #[must_use]
    pub fn id(&self) -> OperationId {
        self.id
    }

    /// Human-readable operation label.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Current operation state.
    #[must_use]
    pub fn state(&self) -> &OperationState {
        &self.state
    }

    /// Performs a checked transition, leaving the record unchanged on error.
    pub fn transition_to(&mut self, next: OperationState) -> Result<(), TransitionError> {
        if self.state.can_transition_to(&next) {
            self.state = next;
            Ok(())
        } else {
            Err(TransitionError {
                from: self.state.clone(),
                to: next,
            })
        }
    }
}

/// Final outcome of a completed queue job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OperationOutcome<O> {
    /// Job returned a value.
    Completed(O),
    /// Job failed with a safe error message.
    Failed(String),
    /// Job was cancelled before completion.
    Cancelled,
}

/// Message delivered from the queue to its consumer without blocking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueEvent<P, O> {
    /// The operation entered a new validated state.
    StateChanged {
        /// Operation identifier.
        id: OperationId,
        /// Human-readable label of the operation.
        label: String,
        /// New state.
        state: OperationState,
    },
    /// The job reported progress at a safe boundary.
    Progress {
        /// Operation identifier.
        id: OperationId,
        /// Progress payload produced by the job.
        progress: P,
    },
    /// The operation reached a terminal outcome.
    Finished {
        /// Operation identifier.
        id: OperationId,
        /// Final outcome delivered exactly once.
        outcome: OperationOutcome<O>,
    },
}

/// Why a queue control call could not be delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum QueueError {
    /// The queue manager thread is no longer available.
    #[error("operation queue is not available")]
    Closed,
}

/// Returned by [`JobContext::checkpoint`] after cancellation was requested.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("operation cancelled")]
pub struct OperationCancelled;

/// Cooperative control shared between the manager and one running job.
#[derive(Debug)]
struct OperationControl {
    paused: Mutex<bool>,
    resume: Condvar,
    cancelled: AtomicBool,
}

impl OperationControl {
    fn new() -> Self {
        Self {
            paused: Mutex::new(false),
            resume: Condvar::new(),
            cancelled: AtomicBool::new(false),
        }
    }

    fn set_paused(&self, paused: bool) {
        let mut guard = self.paused.lock().unwrap_or_else(PoisonError::into_inner);
        *guard = paused;
        if !paused {
            self.resume.notify_all();
        }
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.set_paused(false);
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    fn checkpoint(&self) -> Result<(), OperationCancelled> {
        if self.is_cancelled() {
            return Err(OperationCancelled);
        }
        let mut paused = self.paused.lock().unwrap_or_else(PoisonError::into_inner);
        while *paused && !self.is_cancelled() {
            paused = self
                .resume
                .wait(paused)
                .unwrap_or_else(PoisonError::into_inner);
        }
        if self.is_cancelled() {
            Err(OperationCancelled)
        } else {
            Ok(())
        }
    }
}

/// Context passed to a running job for progress, checkpoints and cancellation.
pub struct JobContext<P, O> {
    id: OperationId,
    events: Sender<QueueEvent<P, O>>,
    control: Arc<OperationControl>,
}

impl<P, O> fmt::Debug for JobContext<P, O> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("JobContext")
            .field("id", &self.id)
            .field("cancelled", &self.control.is_cancelled())
            .finish_non_exhaustive()
    }
}

impl<P, O> JobContext<P, O> {
    /// Identifier of this operation.
    #[must_use]
    pub fn id(&self) -> OperationId {
        self.id
    }

    /// Sends a progress payload without blocking the worker.
    pub fn progress(&self, progress: P) {
        if self
            .events
            .send(QueueEvent::Progress {
                id: self.id,
                progress,
            })
            .is_err()
        {
            self.control.cancel();
        }
    }

    /// Blocks while the operation is paused and fails after cancellation.
    ///
    /// Jobs should call this at safe data boundaries before doing further
    /// work; a cancelled or failed checkpoint prevents further writes.
    pub fn checkpoint(&self) -> Result<(), OperationCancelled> {
        self.control.checkpoint()
    }

    /// True once cancellation was requested for this operation.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.control.is_cancelled()
    }
}

type OperationFn<P, O> = Box<dyn FnOnce(&JobContext<P, O>) -> Result<O, String> + Send + 'static>;

struct QueuedJob<P, O> {
    id: OperationId,
    run: OperationFn<P, O>,
}

enum QueueCommand<P, O> {
    Submit {
        id: OperationId,
        label: String,
        run: OperationFn<P, O>,
    },
    Pause(OperationId),
    Resume(OperationId),
    Cancel {
        id: OperationId,
        acknowledged: Sender<()>,
    },
    JobFinished {
        id: OperationId,
        result: Result<O, String>,
    },
    Shutdown,
}

struct QueueManager<P, O> {
    limit: usize,
    records: HashMap<OperationId, OperationRecord>,
    queued: VecDeque<QueuedJob<P, O>>,
    active: HashMap<OperationId, Arc<OperationControl>>,
    events: Sender<QueueEvent<P, O>>,
    commands: Sender<QueueCommand<P, O>>,
}

impl<P, O> QueueManager<P, O>
where
    P: Send + 'static,
    O: Send + 'static,
{
    fn emit_state(events: &Sender<QueueEvent<P, O>>, record: &OperationRecord) {
        let _ = events.send(QueueEvent::StateChanged {
            id: record.id,
            label: record.label.clone(),
            state: record.state.clone(),
        });
    }

    fn schedule_next(&mut self) {
        while self.active.len() < self.limit {
            let Some(job) = self.queued.pop_front() else {
                break;
            };
            let Some(record) = self.records.get_mut(&job.id) else {
                continue;
            };
            if let Err(_error) = record.transition_to(OperationState::Running) {
                continue;
            }
            Self::emit_state(&self.events, record);
            let control = Arc::new(OperationControl::new());
            self.active.insert(job.id, Arc::clone(&control));
            let id = job.id;
            let events = self.events.clone();
            let commands = self.commands.clone();
            let run = job.run;
            let worker_control = control;
            let spawn_result = thread::Builder::new()
                .name(format!("rcommander-op-{id}"))
                .spawn(move || {
                    let context = JobContext {
                        id,
                        events,
                        control: Arc::clone(&worker_control),
                    };
                    let result = match catch_unwind(AssertUnwindSafe(|| run(&context))) {
                        Ok(result) => result,
                        Err(_) => Err("operation worker panicked".to_owned()),
                    };
                    let _ = commands.send(QueueCommand::JobFinished { id, result });
                });
            if let Err(error) = spawn_result {
                self.active.remove(&id);
                self.finish_with_spawn_error(id, error);
            }
        }
    }

    fn finish_with_spawn_error(&mut self, id: OperationId, error: io::Error) {
        let message = format!("cannot start operation worker: {error}");
        let Some(mut record) = self.records.remove(&id) else {
            return;
        };
        if record
            .transition_to(OperationState::Failed {
                message: message.clone(),
            })
            .is_ok()
        {
            Self::emit_state(&self.events, &record);
        }
        let _ = self.events.send(QueueEvent::Finished {
            id,
            outcome: OperationOutcome::Failed(message),
        });
    }

    fn finish_job(&mut self, id: OperationId, result: Result<O, String>) {
        let Some(control) = self.active.remove(&id) else {
            return;
        };
        let Some(mut record) = self.records.remove(&id) else {
            return;
        };
        let (terminal, outcome) = if control.is_cancelled() {
            (OperationState::Cancelled, OperationOutcome::Cancelled)
        } else {
            match result {
                Ok(value) => (
                    OperationState::Completed,
                    OperationOutcome::Completed(value),
                ),
                Err(message) => (
                    OperationState::Failed {
                        message: message.clone(),
                    },
                    OperationOutcome::Failed(message),
                ),
            }
        };
        let label = record.label.clone();
        match record.transition_to(terminal.clone()) {
            Ok(()) => {
                Self::emit_state(&self.events, &record);
                let _ = self.events.send(QueueEvent::Finished { id, outcome });
            }
            Err(error) => {
                let message = error.to_string();
                let _ = self.events.send(QueueEvent::StateChanged {
                    id,
                    label,
                    state: OperationState::Failed {
                        message: message.clone(),
                    },
                });
                let _ = self.events.send(QueueEvent::Finished {
                    id,
                    outcome: OperationOutcome::Failed(message),
                });
            }
        }
    }

    fn pause(&mut self, id: OperationId) {
        let Some(record) = self.records.get_mut(&id) else {
            return;
        };
        if record.transition_to(OperationState::Paused).is_err() {
            return;
        }
        if let Some(control) = self.active.get(&id) {
            control.set_paused(true);
        }
        Self::emit_state(&self.events, record);
    }

    fn resume(&mut self, id: OperationId) {
        let Some(record) = self.records.get_mut(&id) else {
            return;
        };
        if record.transition_to(OperationState::Running).is_err() {
            return;
        }
        if let Some(control) = self.active.get(&id) {
            control.set_paused(false);
        }
        Self::emit_state(&self.events, record);
    }

    fn cancel(&mut self, id: OperationId) {
        let Some(state) = self.records.get(&id).map(|record| record.state.clone()) else {
            return;
        };
        match state {
            OperationState::Queued => {
                self.queued.retain(|job| job.id != id);
                let Some(mut record) = self.records.remove(&id) else {
                    return;
                };
                if record.transition_to(OperationState::Cancelled).is_ok() {
                    Self::emit_state(&self.events, &record);
                }
                let _ = self.events.send(QueueEvent::Finished {
                    id,
                    outcome: OperationOutcome::Cancelled,
                });
            }
            OperationState::Running | OperationState::Paused => {
                if let Some(control) = self.active.get(&id) {
                    control.cancel();
                }
            }
            OperationState::Completed
            | OperationState::Failed { .. }
            | OperationState::Cancelled => {}
        }
    }

    fn handle(&mut self, command: QueueCommand<P, O>) -> bool {
        match command {
            QueueCommand::Submit { id, label, run } => {
                if self.records.contains_key(&id) {
                    return true;
                }
                let record = OperationRecord::new(id, label);
                Self::emit_state(&self.events, &record);
                self.records.insert(id, record);
                self.queued.push_back(QueuedJob { id, run });
                self.schedule_next();
            }
            QueueCommand::Pause(id) => self.pause(id),
            QueueCommand::Resume(id) => self.resume(id),
            QueueCommand::Cancel { id, acknowledged } => {
                self.cancel(id);
                let _ = acknowledged.send(());
            }
            QueueCommand::JobFinished { id, result } => {
                self.finish_job(id, result);
                self.schedule_next();
            }
            QueueCommand::Shutdown => {
                for control in self.active.values() {
                    control.cancel();
                }
                return false;
            }
        }
        true
    }
}

/// Handle to a background operation queue.
///
/// The queue runs on a dedicated manager thread plus one worker thread per
/// active job (up to the configured limit). All notifications arrive through
/// [`OperationQueue::try_recv`] / [`OperationQueue::recv_timeout`].
pub struct OperationQueue<P, O> {
    commands: Sender<QueueCommand<P, O>>,
    events: Receiver<QueueEvent<P, O>>,
    next_id: AtomicU64,
    manager: Option<JoinHandle<()>>,
}

impl<P, O> OperationQueue<P, O>
where
    P: Send + 'static,
    O: Send + 'static,
{
    /// Starts a queue with `max_concurrency` worker slots (minimum 1).
    pub fn new(max_concurrency: usize) -> io::Result<Self> {
        let limit = max_concurrency.max(1);
        let (commands, command_rx) = mpsc::channel();
        let (events, event_rx) = mpsc::channel();
        let manager_commands = commands.clone();
        let manager_events = events;
        let manager = thread::Builder::new()
            .name("rcommander-opqueue".to_owned())
            .spawn(move || {
                let mut queue = QueueManager {
                    limit,
                    records: HashMap::new(),
                    queued: VecDeque::new(),
                    active: HashMap::new(),
                    events: manager_events,
                    commands: manager_commands,
                };
                while let Ok(command) = command_rx.recv() {
                    if !queue.handle(command) {
                        break;
                    }
                }
            })?;
        Ok(Self {
            commands,
            events: event_rx,
            next_id: AtomicU64::new(1),
            manager: Some(manager),
        })
    }

    /// Submits a job and returns immediately with its operation identifier.
    pub fn submit<F>(&self, label: impl Into<String>, run: F) -> Result<OperationId, QueueError>
    where
        F: FnOnce(&JobContext<P, O>) -> Result<O, String> + Send + 'static,
    {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.commands
            .send(QueueCommand::Submit {
                id,
                label: label.into(),
                run: Box::new(run),
            })
            .map_err(|_| QueueError::Closed)?;
        Ok(id)
    }

    /// Requests a running operation to pause at its next checkpoint.
    pub fn pause(&self, id: OperationId) -> Result<(), QueueError> {
        self.commands
            .send(QueueCommand::Pause(id))
            .map_err(|_| QueueError::Closed)
    }

    /// Resumes a paused operation.
    pub fn resume(&self, id: OperationId) -> Result<(), QueueError> {
        self.commands
            .send(QueueCommand::Resume(id))
            .map_err(|_| QueueError::Closed)
    }

    /// Cancels a queued or running operation cooperatively.
    ///
    /// The call returns only after the manager has applied the cancellation
    /// request to the operation record or its active control flag. A running
    /// job that was blocked in I/O therefore observes cancellation at its next
    /// checkpoint even if the caller immediately unblocks that I/O.
    pub fn cancel(&self, id: OperationId) -> Result<(), QueueError> {
        let (acknowledged, ack) = mpsc::channel();
        self.commands
            .send(QueueCommand::Cancel { id, acknowledged })
            .map_err(|_| QueueError::Closed)?;
        ack.recv().map_err(|_| QueueError::Closed)
    }

    /// Receives one pending event without blocking.
    pub fn try_recv(&self) -> Result<QueueEvent<P, O>, TryRecvError> {
        self.events.try_recv()
    }

    /// Waits up to `timeout` for one event.
    pub fn recv_timeout(&self, timeout: Duration) -> Result<QueueEvent<P, O>, RecvTimeoutError> {
        self.events.recv_timeout(timeout)
    }
}

impl<P, O> Drop for OperationQueue<P, O> {
    fn drop(&mut self) {
        let _ = self.commands.send(QueueCommand::Shutdown);
        if let Some(manager) = self.manager.take() {
            let _ = manager.join();
        }
    }
}

impl<P, O> fmt::Debug for OperationQueue<P, O> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OperationQueue")
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    use super::*;

    fn wait_for_finished<P, O>(
        queue: &OperationQueue<P, O>,
        expected: &mut HashMap<OperationId, OperationOutcome<O>>,
        count: usize,
    ) where
        P: Send + 'static,
        O: Send + 'static,
    {
        let deadline = Instant::now() + Duration::from_secs(5);
        while expected.len() < count {
            match queue.recv_timeout(Duration::from_millis(100)) {
                Ok(QueueEvent::Finished { id, outcome }) => {
                    expected.insert(id, outcome);
                }
                Ok(QueueEvent::StateChanged { .. } | QueueEvent::Progress { .. }) => {}
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => panic!("queue disconnected"),
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for queue events"
            );
        }
    }

    fn wait_for_state<P, O>(
        queue: &OperationQueue<P, O>,
        id: OperationId,
        expected: &OperationState,
    ) where
        P: Send + 'static,
        O: Send + 'static,
    {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match queue.recv_timeout(Duration::from_millis(100)) {
                Ok(QueueEvent::StateChanged {
                    id: event_id,
                    state,
                    ..
                }) if event_id == id && &state == expected => return,
                Ok(_) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => panic!("queue disconnected"),
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for state {expected}"
            );
        }
    }

    #[test]
    fn typed_transitions_accept_the_documented_paths_and_reject_invalid_ones() {
        let mut record = OperationRecord::new(1, "copy");
        assert_eq!(record.state(), &OperationState::Queued);

        record
            .transition_to(OperationState::Running)
            .expect("queued -> running");
        record
            .transition_to(OperationState::Paused)
            .expect("running -> paused");
        record
            .transition_to(OperationState::Running)
            .expect("paused -> running");
        record
            .transition_to(OperationState::Completed)
            .expect("running -> completed");
        assert!(record.state().is_terminal());

        let error = record
            .transition_to(OperationState::Running)
            .expect_err("completed cannot restart");
        assert_eq!(
            error,
            TransitionError {
                from: OperationState::Completed,
                to: OperationState::Running,
            }
        );
        assert_eq!(record.state(), &OperationState::Completed);

        let mut queued = OperationRecord::new(2, "invalid");
        let error = queued
            .transition_to(OperationState::Completed)
            .expect_err("queued cannot complete directly");
        assert_eq!(error.from, OperationState::Queued);
        assert_eq!(error.to, OperationState::Completed);
        assert_eq!(queued.state(), &OperationState::Queued);

        let mut running = OperationRecord::new(3, "fail");
        running
            .transition_to(OperationState::Running)
            .expect("queued -> running");
        let failed = OperationState::Failed {
            message: "permission denied".to_owned(),
        };
        running
            .transition_to(failed.clone())
            .expect("running -> failed");
        assert_eq!(running.state(), &failed);
        assert!(running.transition_to(OperationState::Cancelled).is_err());

        let mut paused = OperationRecord::new(4, "pause");
        paused
            .transition_to(OperationState::Running)
            .expect("queued -> running");
        paused
            .transition_to(OperationState::Paused)
            .expect("running -> paused");
        assert!(paused.transition_to(OperationState::Queued).is_err());
        paused
            .transition_to(OperationState::Cancelled)
            .expect("paused -> cancelled");
    }

    #[test]
    fn jobs_run_in_submission_order_and_deliver_results_by_channel() {
        let queue = OperationQueue::<u32, u32>::new(1).expect("queue");
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut ids = Vec::new();
        for value in 0..3_u32 {
            let order = Arc::clone(&order);
            let id = queue
                .submit(format!("job {value}"), move |_context| {
                    order.lock().expect("order lock").push(value);
                    Ok(value * 10)
                })
                .expect("submit");
            ids.push(id);
        }

        let mut outcomes = HashMap::new();
        let mut running_order = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while outcomes.len() < 3 {
            match queue.recv_timeout(Duration::from_millis(100)) {
                Ok(QueueEvent::StateChanged { id, state, .. }) => {
                    if state == OperationState::Running {
                        running_order.push(id);
                    }
                }
                Ok(QueueEvent::Finished { id, outcome }) => {
                    outcomes.insert(id, outcome);
                }
                Ok(QueueEvent::Progress { .. }) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => panic!("queue disconnected"),
            }
            assert!(Instant::now() < deadline, "timed out waiting for jobs");
        }

        assert_eq!(*order.lock().expect("order lock"), vec![0, 1, 2]);
        assert_eq!(running_order, ids);
        assert_eq!(outcomes.get(&ids[0]), Some(&OperationOutcome::Completed(0)));
        assert_eq!(
            outcomes.get(&ids[1]),
            Some(&OperationOutcome::Completed(10))
        );
        assert_eq!(
            outcomes.get(&ids[2]),
            Some(&OperationOutcome::Completed(20))
        );
    }

    #[test]
    fn error_state_is_typed_and_does_not_stop_later_jobs() {
        let queue = OperationQueue::<(), u32>::new(1).expect("queue");
        let first = queue
            .submit("failing", |_context| Err("permission denied".to_owned()))
            .expect("submit");
        let second = queue
            .submit("succeeding", |_context| Ok(7))
            .expect("submit");

        let mut failed_state = None;
        let mut outcomes = HashMap::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while outcomes.len() < 2 {
            match queue.recv_timeout(Duration::from_millis(100)) {
                Ok(QueueEvent::StateChanged { id, state, .. })
                    if id == first && matches!(state, OperationState::Failed { .. }) =>
                {
                    failed_state = Some(state);
                }
                Ok(QueueEvent::Finished { id, outcome }) => {
                    outcomes.insert(id, outcome);
                }
                Ok(_) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => panic!("queue disconnected"),
            }
            assert!(Instant::now() < deadline, "timed out waiting for outcomes");
        }

        assert_eq!(
            failed_state,
            Some(OperationState::Failed {
                message: "permission denied".to_owned()
            })
        );
        assert_eq!(
            outcomes.get(&first),
            Some(&OperationOutcome::Failed("permission denied".to_owned()))
        );
        assert_eq!(outcomes.get(&second), Some(&OperationOutcome::Completed(7)));
    }

    #[test]
    fn queued_and_running_operations_can_be_cancelled() {
        let queue = OperationQueue::<(), ()>::new(1).expect("queue");
        let (started_tx, started_rx) = mpsc::channel();
        let first = queue
            .submit("running", move |context| {
                let _ = started_tx.send(());
                loop {
                    context.checkpoint().map_err(|error| error.to_string())?;
                    thread::sleep(Duration::from_millis(2));
                }
            })
            .expect("submit first");
        started_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("first job started");

        let ran = Arc::new(AtomicBool::new(false));
        let second_ran = Arc::clone(&ran);
        let second = queue
            .submit("queued", move |_context| {
                second_ran.store(true, Ordering::Release);
                Ok(())
            })
            .expect("submit second");
        let third = queue
            .submit("after cancel", |_context| Ok(()))
            .expect("submit third");

        queue.cancel(second).expect("cancel queued");
        queue.cancel(first).expect("cancel running");

        let mut outcomes = HashMap::new();
        wait_for_finished(&queue, &mut outcomes, 3);
        assert_eq!(outcomes.get(&first), Some(&OperationOutcome::Cancelled));
        assert_eq!(outcomes.get(&second), Some(&OperationOutcome::Cancelled));
        assert_eq!(outcomes.get(&third), Some(&OperationOutcome::Completed(())));
        assert!(
            !ran.load(Ordering::Acquire),
            "a cancelled queued job must never start"
        );
    }

    #[test]
    fn a_blocked_job_observes_cancellation_immediately_after_cancel_returns() {
        let queue = OperationQueue::<(), ()>::new(1).expect("queue");
        let (started_tx, started_rx) = mpsc::channel();
        let (go_tx, go_rx) = mpsc::channel();
        let committed = Arc::new(AtomicBool::new(false));
        let worker_committed = Arc::clone(&committed);
        let id = queue
            .submit("blocked io", move |context| {
                let _ = started_tx.send(());
                go_rx.recv().map_err(|_| "test gate closed".to_owned())?;
                context.checkpoint().map_err(|error| error.to_string())?;
                worker_committed.store(true, Ordering::Release);
                Ok(())
            })
            .expect("submit");
        started_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("job started");

        // The gate is released only after cancel() returned, so a synchronously
        // processed request must be visible at the worker's next checkpoint.
        queue.cancel(id).expect("cancel blocked job");
        go_tx.send(()).expect("release gate");

        let mut outcomes = HashMap::new();
        wait_for_finished(&queue, &mut outcomes, 1);
        assert_eq!(outcomes.get(&id), Some(&OperationOutcome::Cancelled));
        assert!(
            !committed.load(Ordering::Acquire),
            "a cancelled job must not commit after its I/O gate unblocks"
        );
    }

    #[test]
    fn pause_blocks_at_checkpoint_and_resume_completes_the_job() {
        let queue = OperationQueue::<u32, u32>::new(1).expect("queue");
        let (started_tx, started_rx) = mpsc::channel();
        let (go_tx, go_rx) = mpsc::channel();
        let id = queue
            .submit("pausable", move |context| {
                let _ = started_tx.send(());
                go_rx.recv().map_err(|_| "test gate closed".to_owned())?;
                context.checkpoint().map_err(|error| error.to_string())?;
                context.progress(9);
                Ok(42)
            })
            .expect("submit");
        started_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("job started");

        wait_for_state(&queue, id, &OperationState::Running);
        queue.pause(id).expect("pause");
        wait_for_state(&queue, id, &OperationState::Paused);
        go_tx.send(()).expect("release gate");

        let deadline = Instant::now() + Duration::from_millis(60);
        while Instant::now() < deadline {
            match queue.try_recv() {
                Ok(QueueEvent::Finished { outcome, .. }) => {
                    panic!("paused job finished prematurely: {outcome:?}")
                }
                Ok(_) => {}
                Err(TryRecvError::Empty) => thread::sleep(Duration::from_millis(5)),
                Err(TryRecvError::Disconnected) => panic!("queue disconnected"),
            }
        }

        queue.resume(id).expect("resume");
        wait_for_state(&queue, id, &OperationState::Running);
        let mut outcomes = HashMap::new();
        wait_for_finished(&queue, &mut outcomes, 1);
        assert_eq!(outcomes.get(&id), Some(&OperationOutcome::Completed(42)));
    }

    #[derive(Default)]
    struct TestGate {
        permits: Mutex<usize>,
        wake: Condvar,
    }

    impl TestGate {
        fn release(&self, count: usize) {
            let mut permits = self.permits.lock().unwrap_or_else(PoisonError::into_inner);
            *permits += count;
            self.wake.notify_all();
        }

        fn wait(&self) {
            let mut permits = self.permits.lock().unwrap_or_else(PoisonError::into_inner);
            while *permits == 0 {
                permits = self
                    .wake
                    .wait(permits)
                    .unwrap_or_else(PoisonError::into_inner);
            }
            *permits -= 1;
        }
    }

    #[test]
    fn bounded_concurrency_starts_only_the_configured_number_of_jobs() {
        let queue = OperationQueue::<u32, u32>::new(2).expect("queue");
        let gate = Arc::new(TestGate::default());
        let (started_tx, started_rx) = mpsc::channel();
        let mut ids = Vec::new();
        for value in 0..3_u32 {
            let gate = Arc::clone(&gate);
            let started = started_tx.clone();
            let id = queue
                .submit(format!("concurrent {value}"), move |_context| {
                    let _ = started.send(value);
                    gate.wait();
                    Ok(value)
                })
                .expect("submit");
            ids.push(id);
        }

        let first = started_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("first job");
        let second = started_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("second job");
        assert_ne!(first, second);
        assert!(
            started_rx.recv_timeout(Duration::from_millis(80)).is_err(),
            "third job must wait for a free concurrency slot"
        );

        gate.release(1);
        let third = started_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("third job starts after one slot frees");
        assert!(![first, second].contains(&third));

        gate.release(2);
        let mut outcomes = HashMap::new();
        wait_for_finished(&queue, &mut outcomes, 3);
        for id in ids {
            assert!(matches!(
                outcomes.get(&id),
                Some(OperationOutcome::Completed(_))
            ));
        }
    }
}
