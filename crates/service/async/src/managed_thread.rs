//! Named threads with cooperative stop and deadline-bounded collection.

use crate::{AsyncRuntime, ManagedThreadId, WakeHandle};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, TryRecvError, bounded};
use std::{
  thread::{self, JoinHandle},
  time::{Duration, Instant},
};

/// How the runtime should reclaim a managed thread after requesting stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManagedThreadPolicy {
  /// Wait for the thread to exit within the shutdown deadline.
  Joinable,
  /// Signal stop without waiting for a blocking external listener to exit.
  Detached,
}

/// A permanent stop notification shared by a thread and its callbacks.
#[derive(Clone)]
pub struct StopSignal(Receiver<()>);

impl StopSignal {
  /// Report whether the runtime has requested stop.
  pub fn is_stopped(&self) -> bool {
    matches!(self.0.try_recv(), Err(TryRecvError::Disconnected))
  }

  /// Wait for stop, returning false only when the timeout expires first.
  pub fn wait_timeout(&self, timeout: Duration) -> bool {
    !matches!(self.0.recv_timeout(timeout), Err(RecvTimeoutError::Timeout))
  }

  /// Borrow the receiver for a crossbeam selection alongside other blocking inputs.
  /// It disconnects permanently on stop and never carries messages.
  pub fn receiver(&self) -> &Receiver<()> {
    &self.0
  }
}

pub(crate) struct JoinableThread {
  handle: JoinHandle<()>,
  exited: Receiver<()>,
}

impl JoinableThread {
  pub(crate) fn spawn(name: String, run: impl FnOnce() + Send + 'static) -> Self {
    let (done, exited) = bounded(0);
    let handle = thread::Builder::new()
      .name(name)
      .spawn(move || {
        run();
        // Dropping the last sender also notifies the owner during unwinding.
        drop(done);
      })
      .expect("could not start asynchronous thread");
    Self { handle, exited }
  }

  pub(crate) fn join_until(self, deadline: Instant) -> Result<bool, Self> {
    if !self.handle.is_finished()
      && matches!(
        self.exited.recv_deadline(deadline),
        Err(RecvTimeoutError::Timeout)
      )
    {
      return Err(self);
    }
    Ok(self.handle.join().is_ok())
  }
}

pub(crate) struct ManagedThread {
  stop: Option<Sender<()>>,
  thread: Option<JoinableThread>,
}

impl<E> AsyncRuntime<E> {
  /// Start a named thread with a stop signal and a handle for waking the host.
  ///
  /// # Arguments
  ///
  /// * `name` - Thread name shown in diagnostics.
  /// * `policy` - Whether shutdown waits for completion.
  /// * `start` - Thread body responsible for observing the stop signal.
  ///
  /// # Panics
  ///
  /// Panic if the name contains a null byte or the OS cannot start the thread.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use std::time::{Duration, Instant};
  /// use tg_service_async::{AsyncRuntime, ManagedThreadPolicy, TaskStatusEvent};
  /// let mut runtime = AsyncRuntime::<TaskStatusEvent>::with_worker_count(1);
  /// let id = runtime.spawn_managed_thread("example", ManagedThreadPolicy::Joinable, |stop, _| {
  ///   assert!(stop.wait_timeout(Duration::from_secs(10)));
  /// });
  /// assert!(runtime.stop_managed_thread(id, Instant::now() + Duration::from_secs(2)));
  /// ```
  pub fn spawn_managed_thread(
    &mut self,
    name: impl Into<String>,
    policy: ManagedThreadPolicy,
    start: impl FnOnce(StopSignal, WakeHandle) + Send + 'static,
  ) -> ManagedThreadId {
    let id = ManagedThreadId(self.next_thread_id);
    self.next_thread_id += 1;
    let (stop, signal) = bounded(1);
    let wake = self.wake_handle();
    let thread = JoinableThread::spawn(name.into(), move || start(StopSignal(signal), wake));
    self.managed_threads.insert(
      id,
      ManagedThread {
        stop: Some(stop),
        thread: (policy == ManagedThreadPolicy::Joinable).then_some(thread),
      },
    );
    id
  }

  /// Stop one thread, retaining an unfinished join handle for a later attempt.
  /// Return false for an unknown ID, a timeout or a panic in a joinable thread.
  pub fn stop_managed_thread(&mut self, id: ManagedThreadId, deadline: Instant) -> bool {
    let Some(mut managed) = self.managed_threads.remove(&id) else {
      return false;
    };
    managed.stop.take();
    let Some(thread) = managed.thread.take() else {
      return true;
    };
    match thread.join_until(deadline) {
      Ok(ok) => ok,
      Err(thread) => {
        managed.thread = Some(thread);
        self.managed_threads.insert(id, managed);
        false
      }
    }
  }

  /// Signal all threads before waiting for any of them, sharing a single deadline.
  /// Return false if any joinable thread panicked or did not exit in time.
  pub fn stop_all_managed_threads_until(&mut self, deadline: Instant) -> bool {
    for managed in self.managed_threads.values_mut() {
      managed.stop.take();
    }
    let ids: Vec<_> = self.managed_threads.keys().copied().collect();
    let mut ok = true;
    for id in ids {
      ok &= self.stop_managed_thread(id, deadline);
    }
    ok
  }
}
