//! Background task execution, cancellation, completion events, and shutdown write tracking.
//!
//! # Examples
//!
//! ```rust
//! use std::time::{Duration, Instant};
//!
//! use tg_service_async::{
//!   AsyncJob, AsyncRuntime, TaskCancellation, TaskEmitter, TaskId, TaskState, TaskStatusEvent,
//! };
//!
//! #[derive(Debug, PartialEq)]
//! enum Event {
//!   Answer(u32),
//!   Status(TaskStatusEvent),
//! }
//!
//! impl From<TaskStatusEvent> for Event {
//!   fn from(event: TaskStatusEvent) -> Self {
//!     Self::Status(event)
//!   }
//! }
//!
//! struct Answer;
//!
//! impl AsyncJob<Event> for Answer {
//!   fn run(
//!     self: Box<Self>,
//!     _id: TaskId,
//!     events: &TaskEmitter<Event>,
//!     _cancellation: &TaskCancellation,
//!   ) -> Result<(), String> {
//!     events.emit(Event::Answer(42));
//!     Ok(())
//!   }
//! }
//!
//! fn main() {
//!   let runtime = AsyncRuntime::<Event>::with_worker_count(1);
//!   let id = runtime.submit(Answer);
//!   let deadline = Instant::now() + Duration::from_secs(5);
//!   let mut events = Vec::new();
//!   while events.len() < 2 && Instant::now() < deadline {
//!     runtime.wait_until(deadline);
//!     events.extend(runtime.poll_events());
//!   }
//!   assert_eq!(
//!     events,
//!     [
//!       Event::Answer(42),
//!       Event::Status(TaskStatusEvent::Finished { id })
//!     ]
//!   );
//!   assert_eq!(runtime.task_state(id), Some(TaskState::Finished));
//!   println!("async ok: {events:?}");
//! }
//! ```

use std::{
  collections::{HashMap, VecDeque},
  path::PathBuf,
  sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
  },
  time::{Duration, Instant},
};

use crossbeam_channel::{Receiver, bounded};

mod managed_thread;
mod task_handle;
mod wakeup;
mod write_barrier;

use managed_thread::{JoinableThread, ManagedThread};
pub use managed_thread::{ManagedThreadPolicy, StopSignal};
pub use task_handle::TaskHandle;
pub use wakeup::{TaskEmitter, WakeChannel, WakeHandle};

pub use write_barrier::{WriteBarrier, WriteBarrierSnapshot};

/// A scheduling class for shared worker capacity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskLane {
  /// I/O and general background work.
  #[default]
  Io,
  /// CPU-intensive work limited to four simultaneous jobs.
  Compute,
}

/// The identity of task within its owning pool or session.
///
/// # Fields
///
/// * `0` - The wrapped u64 value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TaskId(
  /// The wrapped u64 value.
  pub u64,
);

/// The identity of managed thread within its owning pool or session.
///
/// # Fields
///
/// * `0` - The wrapped u64 value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ManagedThreadId(
  /// The wrapped u64 value.
  pub u64,
);

/// A clonable cancellation signal checked by background work.
#[derive(Clone, Default)]
pub struct TaskCancellation(Arc<AtomicBool>);

impl TaskCancellation {
  /// Create an independent cancellation token for a test job.
  #[cfg(any(test, feature = "test-support"))]
  pub fn new(_task_id: TaskId) -> Self {
    Self::default()
  }

  /// Report whether cancellation has been requested for this operation.
  pub fn is_cancelled(&self) -> bool {
    self.0.load(Ordering::Acquire)
  }

  /// Request cancellation for this token and all of its clones.
  #[cfg(any(test, feature = "test-support"))]
  pub fn cancel(&self) {
    self.0.store(true, Ordering::Release);
  }
}

/// The queued, running, completed, failed, or cancelled state of an asynchronous task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
  /// Capacity held by the caller.
  Reserved,
  /// The waiting deadline elapsed.
  Expired,
  /// The operation is pending.
  Pending,
  /// The operation is running.
  Running,
  /// The operation is finished.
  Finished,
  /// The operation is failed.
  Failed,
  /// The operation is cancelled.
  Cancelled,
}

/// A task status event payload queued for its owning consumer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskStatusEvent {
  /// Waiting expired before execution.
  Expired { id: TaskId },
  /// Cancellation completed.
  Cancelled { id: TaskId },
  /// The worker unwound.
  Panicked { id: TaskId },
  /// The operation is finished.
  Finished {
    /// The identifier of the owned object.
    id: TaskId,
  },
  /// A failed notification delivered to the owning consumer.
  Failed {
    /// The identifier of the owned object.
    id: TaskId,
    /// The error.
    error: String,
  },
}

/// A background operation receiving task identity, cancellation, and completion delivery.
pub trait AsyncJob<E>: Send + 'static {
  /// Return payload bytes retained until completion.
  fn retained_bytes(&self) -> usize {
    std::mem::size_of_val(self)
  }
  /// Select the scheduling lane for this job.
  fn lane(&self) -> TaskLane {
    TaskLane::Io
  }
  /// Defer a timer without occupying a worker.
  fn delay(&self) -> Option<Duration> {
    None
  }

  /// Execute this job with its task identity, cancellation signal, and event emitter.
  ///
  /// # Arguments
  ///
  /// * `id` - The identifier of the owned object.
  /// * `events` - The events in delivery order.
  /// * `cancellation` - The cancellation token for the operation.
  ///
  /// # Errors
  ///
  /// Return a job-specific diagnostic when execution fails. The implementation must check
  /// cancellation and report its service-specific completion events.
  fn run(
    self: Box<Self>,
    id: TaskId,
    events: &TaskEmitter<E>,
    cancellation: &TaskCancellation,
  ) -> Result<(), String>;

  /// Declare the final and temporary paths tracked by shutdown, or `None` for a job without a
  /// write.
  fn write_target(&self, _id: TaskId) -> Option<(PathBuf, PathBuf)> {
    None
  }

  /// Report service-specific cancellation for a queued job that never began execution.
  fn cancelled_before_start(&self, _id: TaskId, _events: &TaskEmitter<E>) {}

  /// Report whether this job emits its own service-specific cancellation event.
  fn reports_own_cancellation(&self) -> bool {
    false
  }
}

const COMPUTE_LIMIT: usize = 4;

// The process-wide event sequence is shared by all input and asynchronous producers.
static NEXT_EVENT_SEQ: AtomicU64 = AtomicU64::new(1);

/// Return the next process-wide event sequence number.
///
/// Numbers start at one and increase strictly for every successful call, including calls
/// made concurrently by different producer threads. The counter deliberately uses relaxed
/// ordering because the value orders events while the queue that carries each event provides
/// the required publication synchronization.
pub fn next_event_seq() -> u64 {
  NEXT_EVENT_SEQ.fetch_add(1, Ordering::Relaxed)
}

/// Shared limits for live jobs and their retained payloads.
pub const DEFAULT_WORKERS: usize = 8;
/// Additional waiting positions.
pub const WAITING_LIMIT: usize = 64;
/// Maximum aggregate retained input, including running jobs.
pub const BYTE_LIMIT: usize = 32 * 1024 * 1024;
/// Time until an unstarted job expires.
pub const WAIT_BUDGET: Duration = Duration::from_secs(3);

/// Synchronous admission rejection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejection {
  /// All positions are occupied.
  Full,
  /// Retained payloads would exceed the limit.
  Bytes,
  /// Shutdown has begun.
  Closed,
}
/// A restricted capability for holding one queue position.
#[derive(Clone)]
pub struct Admission(Arc<dyn Fn(usize) -> Result<Reservation, Rejection> + Send + Sync>);
impl std::fmt::Debug for Admission {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str("Admission")
  }
}
impl Admission {
  /// Reserve a position before assigning a caller-visible request identifier.
  ///
  /// # Errors
  /// Return the exceeded capacity or a closed scheduler.
  pub fn reserve(&self, bytes: usize) -> Result<Reservation, Rejection> {
    (self.0)(bytes)
  }
}
/// A lease released automatically if the owner fails before dispatch.
#[derive(Clone, Debug)]
pub struct Reservation(Arc<Lease>);
struct Lease {
  id: TaskId,
  pool: usize,
  release: Box<dyn Fn() + Send + Sync>,
}
impl std::fmt::Debug for Lease {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    self.id.fmt(f)
  }
}
impl Drop for Lease {
  fn drop(&mut self) {
    (self.release)()
  }
}
impl Reservation {
  /// Return the identity to register with the owner before submission.
  pub fn id(&self) -> TaskId {
    self.0.id
  }
}
/// Timing and outcome of an admitted job. Session ownership remains with the host broker.
#[derive(Debug, Clone, Copy)]
pub struct TaskInfo {
  /// Scheduler identity.
  pub id: TaskId,
  /// Rust operation type, or None until the job is attached.
  pub operation: Option<&'static str>,
  /// Time at which admission succeeded.
  pub submitted_at: Instant,
  /// An ordinary job still waiting at this instant expires.
  pub deadline: Instant,
  /// Worker start time, absent for work cancelled or expired while waiting.
  pub started_at: Option<Instant>,
  /// Time at which the task was retired.
  pub finished_at: Option<Instant>,
  /// Current or final outcome.
  pub state: TaskState,
}
struct Entry<E> {
  operation: Option<&'static str>,
  acquired: bool,
  submitted_at: Instant,
  id: TaskId,
  bytes: usize,
  deadline: Instant,
  ready: Option<Instant>,
  started: Option<Instant>,
  job: Option<Box<dyn AsyncJob<E>>>,
  lane: TaskLane,
  cancellation: TaskCancellation,
  target: Option<PathBuf>,
}
struct Queue<E> {
  closed: bool,
  active: VecDeque<Entry<E>>,
  recent: VecDeque<TaskInfo>,
}
struct Pool<E> {
  queue: Mutex<Queue<E>>,
  wake: Condvar,
  monitor: Condvar,
  next: AtomicU64,
  capacity: usize,
  budget: Duration,
  barrier: WriteBarrier,
  emitter: TaskEmitter<E>,
}
impl<E> Pool<E> {
  fn lock(&self) -> std::sync::MutexGuard<'_, Queue<E>> {
    self.queue.lock().unwrap_or_else(|e| e.into_inner())
  }
  fn complete(&self, id: TaskId, state: TaskState, event: E) {
    let mut q = self.lock();
    let Some(index) = q.active.iter().position(|e| e.id == id) else {
      return;
    };
    let entry = q.active.remove(index).unwrap();
    if q.recent.len() >= 128 {
      q.recent.pop_front();
    }
    q.recent.push_back(TaskInfo {
      id,
      state,
      operation: entry.operation,
      submitted_at: entry.submitted_at,
      deadline: entry.deadline,
      started_at: entry.started,
      finished_at: Some(Instant::now()),
    });
    self.emitter.emit(event);
    self.wake.notify_one();
    if q.closed {
      self.monitor.notify_one();
    }
  }

  fn cancel(&self, id: TaskId) {
    let q = self.lock();
    if let Some(entry) = q.active.iter().find(|entry| entry.id == id) {
      entry.cancellation.0.store(true, Ordering::Release);
      if !entry.acquired {
        self.monitor.notify_one();
      }
    }
  }
}
/// Bounded worker pool with a dedicated deadline monitor.
pub struct AsyncRuntime<E> {
  pool: Arc<Pool<E>>,
  event_rx: Receiver<(u64, E)>,
  wake_handle: WakeHandle,
  wake_rx: Receiver<()>,
  workers: Vec<JoinableThread>,
  shutdown_started: bool,
  managed_threads: HashMap<ManagedThreadId, ManagedThread>,
  next_thread_id: u64,
}
impl<E: From<TaskStatusEvent> + Send + 'static> AsyncRuntime<E> {
  /// Start the default eight workers.
  ///
  /// # Panics
  /// Panic if the OS cannot create a worker or monitor thread.
  pub fn new() -> Self {
    Self::with_worker_count(DEFAULT_WORKERS)
  }
  /// Start a pool with at least one worker.
  ///
  /// # Panics
  /// Panic if the OS cannot create a worker or monitor thread.
  pub fn with_worker_count(count: usize) -> Self {
    Self::with_budget(count, WAIT_BUDGET)
  }
  /// Override the waiting budget for controlled tests.
  ///
  /// # Panics
  /// Panic if the thread count exceeds addressable capacity or the OS cannot create a thread.
  pub fn with_budget(count: usize, budget: Duration) -> Self {
    let count = count.max(1);
    let (events, event_rx) = bounded(2048);
    let (notify, wake_rx) = bounded(1);
    let wake_handle = WakeHandle(Some(notify));
    let emitter = TaskEmitter::new(events, wake_handle.clone());
    let pool = Arc::new(Pool {
      queue: Mutex::new(Queue {
        closed: false,
        active: VecDeque::new(),
        recent: VecDeque::new(),
      }),
      wake: Condvar::new(),
      monitor: Condvar::new(),
      next: AtomicU64::new(1),
      capacity: count + WAITING_LIMIT,
      budget,
      barrier: WriteBarrier::new(),
      emitter,
    });
    let mut runtime = Self {
      pool,
      event_rx,
      wake_handle,
      wake_rx,
      workers: vec![],
      shutdown_started: false,
      managed_threads: HashMap::new(),
      next_thread_id: 1,
    };
    for i in 0..=count {
      let pool = runtime.pool.clone();
      let monitor = i == count;
      let name = if monitor {
        "tg-async-monitor".to_owned()
      } else {
        format!("tg-async-worker-{i}")
      };
      runtime.workers.push(JoinableThread::spawn(name, move || {
        worker_loop(pool, monitor)
      }));
    }
    runtime
  }
  /// Return a restricted admission handle without exposing services.
  pub fn admission(&self) -> Admission {
    let weak = Arc::downgrade(&self.pool);
    Admission(Arc::new(move |bytes| {
      let pool = weak.upgrade().ok_or(Rejection::Closed)?;
      let mut q = pool.lock();
      if q.closed {
        return Err(Rejection::Closed);
      }
      if q.active.len() + pool.emitter.overflow().len() >= pool.capacity {
        return Err(Rejection::Full);
      }
      if bytes > BYTE_LIMIT - q.active.iter().map(|e| e.bytes).sum::<usize>() {
        return Err(Rejection::Bytes);
      }
      let id = TaskId(pool.next.fetch_add(1, Ordering::Relaxed));
      let submitted_at = Instant::now();
      q.active.push_back(Entry {
        operation: None,
        acquired: false,
        submitted_at,
        id,
        bytes,
        deadline: submitted_at + pool.budget,
        ready: None,
        started: None,
        job: None,
        lane: TaskLane::Io,
        cancellation: TaskCancellation::default(),
        target: None,
      });
      pool.monitor.notify_one();
      let weak = weak.clone();
      Ok(Reservation(Arc::new(Lease {
        id,
        pool: Arc::as_ptr(&pool) as usize,
        release: Box::new(move || {
          if let Some(pool) = weak.upgrade() {
            let mut q = pool.lock();
            q.active
              .retain(|e| e.id != id || e.job.is_some() || e.acquired);
          }
        }),
      })))
    }))
  }
  /// Submit a job or return a synchronous rejection.
  ///
  /// # Errors
  /// Return the admission failure before creating work.
  pub fn try_submit(&self, job: impl AsyncJob<E>) -> Result<TaskId, Rejection> {
    let lease = self.admission().reserve(job.retained_bytes())?;
    let id = lease.id();
    self.submit_reserved(lease, job);
    Ok(id)
  }
  /// Submit a host job, reporting rejection as an ordered failure event.
  pub fn submit(&self, job: impl AsyncJob<E>) -> TaskId {
    self.try_submit(job).unwrap_or_else(|reason| {
      let id = TaskId(self.pool.next.fetch_add(1, Ordering::Relaxed));
      self.pool.emitter.emit(
        TaskStatusEvent::Failed {
          id,
          error: format!("admission failed: {reason:?}"),
        }
        .into(),
      );
      id
    })
  }
  /// Activate a previously reserved and routed operation.
  pub fn submit_reserved(&self, lease: Reservation, job: impl AsyncJob<E>) {
    let id = lease.id();
    let target = job.write_target(id);
    let lane = job.lane();
    let delay = job.delay();
    let mut q = self.pool.lock();
    if lease.0.pool != Arc::as_ptr(&self.pool) as usize {
      return;
    }
    let closed = q.closed;
    let Some(e) = q.active.iter_mut().find(|e| e.id == id) else {
      // A live lease cannot have been rolled back. Its task already completed,
      // even if the bounded diagnostics history no longer contains the result.
      return;
    };
    if e.acquired || e.job.is_some() {
      return;
    }
    if closed
      || target.as_ref().is_some_and(|(path, tmp)| {
        !self
          .pool
          .barrier
          .register(id, path.clone(), Some(tmp.clone()))
      })
    {
      e.acquired = true;
      drop(q);
      self.pool.complete(
        id,
        TaskState::Cancelled,
        TaskStatusEvent::Cancelled { id }.into(),
      );
      return;
    }
    e.operation = Some(std::any::type_name_of_val(&job));
    e.target = target.map(|t| t.0);
    e.lane = lane;
    e.ready = delay.and_then(|d| Instant::now().checked_add(d));
    e.job = Some(Box::new(job));
    self.pool.wake.notify_one();
  }
  /// Return the write tracker.
  pub fn write_barrier(&self) -> WriteBarrier {
    self.pool.barrier.clone()
  }
  /// Look up a live operation or one of the most recent 128 results.
  pub fn task_state(&self, id: TaskId) -> Option<TaskState> {
    self.task_info(id).map(|info| info.state)
  }
  /// Return monotonic timing for live jobs and the last 128 terminal results.
  pub fn task_info(&self, id: TaskId) -> Option<TaskInfo> {
    let q = self.pool.lock();
    if let Some(entry) = q.active.iter().find(|entry| entry.id == id) {
      return Some(TaskInfo {
        id,
        operation: entry.operation,
        submitted_at: entry.submitted_at,
        deadline: entry.deadline,
        started_at: entry.started,
        finished_at: None,
        state: if entry.started.is_some() {
          TaskState::Running
        } else if entry.job.is_none() {
          TaskState::Reserved
        } else {
          TaskState::Pending
        },
      });
    }
    q.recent.iter().find(|info| info.id == id).copied()
  }
  /// Signal a live task without retaining stale cancellation records.
  pub fn cancel_task(&self, id: TaskId) {
    self.pool.cancel(id);
  }
  /// Request cancellation for each supplied asynchronous task identifier.
  pub fn cancel_tasks(&self, ids: impl IntoIterator<Item = TaskId>) {
    for id in ids {
      self.cancel_task(id);
    }
  }
}

impl<E> AsyncRuntime<E> {
  /// Drain the main channel followed by its later overflow under one delivery lock, preserving
  /// each event's process-wide enqueue sequence number.
  pub fn poll_sequenced_events(&self) -> Vec<(u64, E)> {
    let mut overflow = self.pool.emitter.overflow();
    let mut events = Vec::with_capacity(self.event_rx.len() + overflow.len());
    events.extend(self.event_rx.try_iter());
    events.extend(overflow.drain(..));
    events
  }

  /// Drain the main channel followed by its later overflow under one delivery lock.
  pub fn poll_events(&self) -> Vec<E> {
    self
      .poll_sequenced_events()
      .into_iter()
      .map(|(_, event)| event)
      .collect()
  }

  /// Return an ordered event producer for a service running outside the pool.
  pub fn task_emitter(&self) -> TaskEmitter<E> {
    self.pool.emitter.clone()
  }

  /// Return the shared notification handle for this runtime's host thread.
  pub fn wake_handle(&self) -> WakeHandle {
    self.wake_handle.clone()
  }

  /// Wait for queued events, a pending wake or the supplied monotonic deadline.
  pub fn wait_until(&self, deadline: Instant) {
    self.wait_timeout(deadline.saturating_duration_since(Instant::now()));
  }

  /// Wait at most the specified time for a notification or an available event.
  pub fn wait_timeout(&self, timeout: Duration) {
    if self.event_rx.is_empty() && self.pool.emitter.overflow().is_empty() {
      let _ = self.wake_rx.recv_timeout(timeout);
    } else {
      let _ = self.wake_rx.try_recv();
    }
  }

  /// Stop accepting requests and ask workers to cancel non-write tasks.
  pub fn stop_admission(&self) {
    let mut q = self.pool.lock();
    if q.closed {
      return;
    }
    q.closed = true;
    for e in &q.active {
      if e.target.is_none() {
        e.cancellation.0.store(true, Ordering::Release);
      }
    }
    self.pool.monitor.notify_one();
    self.pool.wake.notify_all();
  }
  /// Stop threads with one bounded join deadline.
  pub fn shutdown(&mut self) -> bool {
    self.shutdown_until(Instant::now() + Duration::from_secs(2))
  }

  /// Stop workers without extending the host shutdown deadline.
  pub fn shutdown_until(&mut self, end: Instant) -> bool {
    self.shutdown_started = true;
    self.stop_admission();
    let mut ok = self.stop_all_managed_threads_until(end);
    for worker in std::mem::take(&mut self.workers) {
      match worker.join_until(end) {
        Ok(joined) => ok &= joined,
        Err(worker) => {
          self.workers.push(worker);
          ok = false;
        }
      }
    }
    ok
  }
}
impl<E: From<TaskStatusEvent> + Send + 'static> Default for AsyncRuntime<E> {
  fn default() -> Self {
    Self::new()
  }
}

impl<E> Drop for AsyncRuntime<E> {
  fn drop(&mut self) {
    if !self.shutdown_started {
      self.shutdown();
    }
  }
}

fn worker_loop<E: From<TaskStatusEvent> + Send + 'static>(pool: Arc<Pool<E>>, monitor: bool) {
  let wake = if monitor { &pool.monitor } else { &pool.wake };
  loop {
    let (id, job, cancellation, mut state) = {
      let mut q = pool.lock();
      loop {
        let now = Instant::now();
        let running_compute = q
          .active
          .iter()
          .filter(|e| e.started.is_some() && e.lane == TaskLane::Compute)
          .count();
        let mut next = None;
        let mut until = None::<Instant>;
        for (index, e) in q.active.iter().enumerate() {
          if e.acquired {
            continue;
          }
          if (q.closed && e.target.is_none()) || e.cancellation.is_cancelled() {
            next = Some((index, TaskState::Cancelled));
            break;
          }
          if e.ready.is_none() && now >= e.deadline {
            next = Some((index, TaskState::Expired));
            break;
          }
          let due = if monitor {
            e.ready.is_none().then_some(e.deadline)
          } else {
            e.ready
          };
          if let Some(due) = due
            && due > now
          {
            until = Some(until.map_or(due, |d| d.min(due)));
          }
          if monitor
            || e.job.is_none()
            || e.ready.is_some_and(|at| at > now)
            || e.lane == TaskLane::Compute && running_compute >= COMPUTE_LIMIT
          {
            continue;
          }
          if e.target.is_some()
            && q
              .active
              .iter()
              .take(index)
              .any(|other| other.target == e.target)
          {
            continue;
          }
          next = Some((index, TaskState::Running));
          break;
        }
        if let Some((i, state)) = next {
          // Hand off the timer wait when the worker tracking it takes other work.
          if !monitor
            && q
              .active
              .iter()
              .enumerate()
              .any(|(j, entry)| j != i && !entry.acquired && entry.ready.is_some())
          {
            pool.wake.notify_one();
          }
          let e = &mut q.active[i];
          e.acquired = true;
          e.started = (state == TaskState::Running).then_some(now);
          break (e.id, e.job.take(), e.cancellation.clone(), state);
        }
        if q.closed && (!monitor || q.active.iter().all(|e| e.acquired)) {
          return;
        }
        q = if let Some(t) = until {
          wake
            .wait_timeout(q, t.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|e| e.into_inner())
            .0
        } else {
          wake.wait(q).unwrap_or_else(|e| e.into_inner())
        };
      }
    };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
      let Some(job) = job else { return Ok(()) };
      if state == TaskState::Cancelled {
        job.cancelled_before_start(id, &pool.emitter);
        return Ok(());
      }
      if state == TaskState::Expired {
        return Ok(());
      }
      pool.barrier.start(id);
      let own = job.reports_own_cancellation();
      let result = job.run(id, &pool.emitter, &cancellation);
      if cancellation.is_cancelled() && (!own || result.is_err()) {
        state = TaskState::Cancelled;
      }
      result
    }));
    let event = match result {
      Err(_) => {
        state = TaskState::Failed;
        TaskStatusEvent::Panicked { id }
      }
      _ if state == TaskState::Expired => TaskStatusEvent::Expired { id },
      _ if state == TaskState::Cancelled => TaskStatusEvent::Cancelled { id },
      Ok(Ok(())) => {
        state = TaskState::Finished;
        TaskStatusEvent::Finished { id }
      }
      Ok(Err(error)) => {
        state = TaskState::Failed;
        TaskStatusEvent::Failed { id, error }
      }
    };
    match &event {
      TaskStatusEvent::Failed { error, .. } => pool.barrier.fail(id, error.clone()),
      TaskStatusEvent::Panicked { .. } => pool.barrier.fail(id, "worker panic".into()),
      TaskStatusEvent::Expired { .. } => pool.barrier.fail(id, "worker pool is busy".into()),
      _ => pool.barrier.finish(id),
    }
    pool.complete(id, state, event.into());
  }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod scheduling {
  use super::*;
  use crossbeam_channel::Sender;
  use std::thread;
  struct Block(Sender<()>, Receiver<()>);
  impl AsyncJob<TaskStatusEvent> for Block {
    fn run(
      self: Box<Self>,
      _: TaskId,
      _: &TaskEmitter<TaskStatusEvent>,
      _: &TaskCancellation,
    ) -> Result<(), String> {
      self.0.send(()).unwrap();
      self.1.recv().unwrap();
      Ok(())
    }
  }
  struct Check(bool);
  impl AsyncJob<TaskStatusEvent> for Check {
    fn write_target(&self, id: TaskId) -> Option<(PathBuf, PathBuf)> {
      Some((format!("target-{}", id.0).into(), "tmp".into()))
    }
    fn run(
      self: Box<Self>,
      _: TaskId,
      _: &TaskEmitter<TaskStatusEvent>,
      _: &TaskCancellation,
    ) -> Result<(), String> {
      assert!(!self.0, "injected panic");
      Ok(())
    }
  }
  #[test]
  fn saturated_pool_expires_without_a_free_worker() {
    let mut runtime = AsyncRuntime::new();
    let (ready, rx) = bounded(8);
    let (tx, stop) = bounded(8);
    for _ in 0..8 {
      runtime
        .try_submit(Block(ready.clone(), stop.clone()))
        .unwrap();
    }
    for _ in 0..8 {
      rx.recv_timeout(Duration::from_secs(2)).unwrap();
    }
    let ids: Vec<_> = (0..64)
      .map(|_| runtime.try_submit(Check(true)).unwrap())
      .collect();
    assert_eq!(runtime.try_submit(Check(false)), Err(Rejection::Full));
    runtime.cancel_task(ids[0]);
    assert_eq!(
      runtime
        .event_rx
        .recv_timeout(Duration::from_secs(2))
        .unwrap()
        .1,
      TaskStatusEvent::Cancelled { id: ids[0] }
    );
    let replacement = runtime.try_submit(Check(true)).unwrap();
    for id in ids[1..].iter().copied().chain([replacement]) {
      assert_eq!(
        runtime
          .event_rx
          .recv_timeout(Duration::from_secs(5))
          .unwrap()
          .1,
        TaskStatusEvent::Expired { id }
      );
    }
    let info = runtime.task_info(replacement).unwrap();
    assert!(info.started_at.is_none() && info.finished_at.unwrap() >= info.deadline);
    assert!(!runtime.write_barrier().has_pending_writes());
    for _ in 0..8 {
      tx.send(()).unwrap();
    }
    for _ in 0..8 {
      assert!(matches!(
        runtime.event_rx.recv_timeout(Duration::from_secs(2)),
        Ok((_, TaskStatusEvent::Finished { .. }))
      ));
    }
    assert!(runtime.shutdown());
    assert_eq!(runtime.try_submit(Check(false)), Err(Rejection::Closed));
  }
  #[test]
  fn full_event_buffer_does_not_block_waiting_deadlines() {
    let runtime = AsyncRuntime::<TaskStatusEvent>::with_budget(1, Duration::from_millis(100));
    let sender = runtime.task_emitter();
    while sender.try_emit_progress(TaskStatusEvent::Finished { id: TaskId(0) }) {}
    let (ready, started) = bounded(1);
    let (release, stop) = bounded(1);
    runtime.try_submit(Block(ready, stop)).unwrap();
    started.recv_timeout(Duration::from_secs(2)).unwrap();
    let ids: Vec<_> = (0..5)
      .map(|_| runtime.try_submit(Check(true)).unwrap())
      .collect();
    let end = Instant::now() + Duration::from_secs(3);
    while runtime.task_state(ids[4]) != Some(TaskState::Expired) {
      assert!(Instant::now() < end);
      thread::sleep(Duration::from_millis(2));
    }
    let expired: Vec<_> = runtime
      .poll_events()
      .into_iter()
      .filter_map(|e| {
        if let TaskStatusEvent::Expired { id } = e {
          Some(id)
        } else {
          None
        }
      })
      .collect();
    assert_eq!(expired, ids);
    release.send(()).unwrap();
  }

  #[test]
  fn late_reservation_after_history_eviction_has_one_terminal_event() {
    let mut runtime = AsyncRuntime::<TaskStatusEvent>::with_worker_count(1);
    let lease = runtime.admission().reserve(0).unwrap();
    let id = lease.id();
    runtime.cancel_task(id);
    assert_eq!(
      runtime
        .event_rx
        .recv_timeout(Duration::from_secs(2))
        .unwrap()
        .1,
      TaskStatusEvent::Cancelled { id }
    );
    for _ in 0..128 {
      let next = runtime.try_submit(Check(false)).unwrap();
      assert_eq!(
        runtime
          .event_rx
          .recv_timeout(Duration::from_secs(2))
          .unwrap()
          .1,
        TaskStatusEvent::Finished { id: next }
      );
    }
    assert!(runtime.task_info(id).is_none());
    runtime.submit_reserved(lease, Check(true));
    assert!(runtime.poll_events().is_empty());
    assert!(runtime.shutdown());
    assert!(runtime.shutdown());
    assert!(runtime.try_submit(Check(false)).is_err());
  }

  #[test]
  fn lease_rollback_panic_and_bounded_history() {
    let runtime = AsyncRuntime::with_worker_count(1);
    let lease = runtime.admission().reserve(BYTE_LIMIT).unwrap();
    let token = Arc::downgrade(&runtime.pool.lock().active[0].cancellation.0);
    assert_eq!(
      runtime.admission().reserve(1).unwrap_err(),
      Rejection::Bytes
    );
    drop(lease);
    let id = runtime.try_submit(Check(true)).unwrap();
    assert_eq!(
      runtime
        .event_rx
        .recv_timeout(Duration::from_secs(2))
        .unwrap()
        .1,
      TaskStatusEvent::Panicked { id }
    );
    for _ in 0..500 {
      let id = runtime.try_submit(Check(false)).unwrap();
      assert_eq!(
        runtime
          .event_rx
          .recv_timeout(Duration::from_secs(2))
          .unwrap()
          .1,
        TaskStatusEvent::Finished { id }
      );
      runtime.cancel_task(id);
    }
    assert!(runtime.pool.lock().active.is_empty());
    assert_eq!(runtime.pool.lock().recent.len(), 128);
    assert!(token.upgrade().is_none());
    assert!(!runtime.write_barrier().has_pending_writes());
  }
}
