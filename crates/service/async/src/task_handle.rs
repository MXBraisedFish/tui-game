//! Single-result tasks owned by the consumer of their result.

use crate::{
  AsyncJob, AsyncRuntime, Rejection, TaskCancellation, TaskEmitter, TaskId, TaskStatusEvent,
};
use crossbeam_channel::{Receiver, Sender, TryRecvError, bounded};
use std::sync::{
  Arc,
  atomic::{AtomicBool, Ordering},
};

/// A nonblocking, single-use result receiver that cancels unfinished work on drop.
#[must_use = "dropping the handle requests cancellation"]
pub struct TaskHandle<R> {
  result: Receiver<R>,
  finished: AtomicBool,
  request_cancel: Box<dyn Fn() + Send + Sync>,
}

impl<R> TaskHandle<R> {
  /// Take the result once without blocking.
  ///
  /// # Errors
  ///
  /// Return [`TryRecvError::Empty`] while pending or [`TryRecvError::Disconnected`] if
  /// the task ended without a result or its result was already taken.
  pub fn poll(&self) -> Result<R, TryRecvError> {
    let result = self.result.try_recv();
    if !matches!(result, Err(TryRecvError::Empty)) {
      self.finished.store(true, Ordering::Release);
    }
    result
  }

  /// Request cooperative cancellation once. A result already queued remains available.
  pub fn cancel(&self) {
    if !self.finished.swap(true, Ordering::AcqRel) {
      (self.request_cancel)();
    }
  }
}

impl<R> Drop for TaskHandle<R> {
  fn drop(&mut self) {
    self.cancel();
  }
}

struct ResultJob<F, R> {
  run: F,
  result: Sender<R>,
}

impl<E, F, R> AsyncJob<E> for ResultJob<F, R>
where
  F: FnOnce(&TaskCancellation) -> R + Send + 'static,
  R: Send + 'static,
{
  fn run(
    self: Box<Self>,
    _: TaskId,
    _: &TaskEmitter<E>,
    cancellation: &TaskCancellation,
  ) -> Result<(), String> {
    let value = (self.run)(cancellation);
    if !cancellation.is_cancelled() {
      let _ = self.result.try_send(value);
    }
    Ok(())
  }
}

impl<E: From<TaskStatusEvent> + Send + 'static> AsyncRuntime<E> {
  /// Schedule one operation with a private result and the usual task status event.
  ///
  /// # Errors
  ///
  /// Return the admission [`Rejection`] synchronously if the scheduler is full or closed.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use std::time::Duration;
  /// use tg_service_async::{AsyncRuntime, TaskStatusEvent};
  /// let runtime = AsyncRuntime::<TaskStatusEvent>::with_worker_count(1);
  /// let handle = runtime.submit_handle(|_| 42).unwrap();
  /// runtime.wait_timeout(Duration::from_secs(2));
  /// assert_eq!(handle.poll(), Ok(42));
  /// ```
  pub fn submit_handle<R: Send + 'static>(
    &self,
    run: impl FnOnce(&TaskCancellation) -> R + Send + 'static,
  ) -> Result<TaskHandle<R>, Rejection> {
    let (tx, result) = bounded(1);
    let id = self.try_submit(ResultJob { run, result: tx })?;
    let pool = Arc::downgrade(&self.pool);
    Ok(TaskHandle {
      result,
      finished: AtomicBool::new(false),
      request_cancel: Box::new(move || {
        if let Some(pool) = pool.upgrade() {
          pool.cancel(id);
        }
      }),
    })
  }
}
