//! Coalesced host wakeups and nonblocking event delivery.

use crossbeam_channel::{Receiver, Sender, TrySendError, bounded};
use std::{
  collections::VecDeque,
  sync::{Arc, Mutex, MutexGuard},
};

/// A signal for the host thread waiting on an [`AsyncRuntime`](crate::AsyncRuntime).
/// Multiple notifications before a wait occupy one pending slot.
#[derive(Clone, Default)]
pub struct WakeHandle(pub(crate) Option<Sender<()>>);

impl WakeHandle {
  /// Wake the host or leave a notification pending for its next wait.
  pub fn wake(&self) {
    if let Some(sender) = &self.0 {
      let _ = sender.try_send(());
    }
  }
}

/// A bounded queue that wakes the host after each successful send.
/// Clones share the queue and do not require the payload to implement Clone.
///
/// # Examples
///
/// ```rust
/// use tg_service_async::{AsyncRuntime, TaskStatusEvent, WakeChannel};
/// let runtime = AsyncRuntime::<TaskStatusEvent>::with_worker_count(1);
/// let queue = WakeChannel::bounded(1, runtime.wake_handle());
/// queue.clone().try_send(7).unwrap();
/// assert_eq!(queue.try_send(8), Err(8));
/// assert_eq!(queue.try_recv(), Some(7));
/// assert!(queue.is_empty());
/// ```
pub struct WakeChannel<T> {
  sender: Sender<T>,
  receiver: Receiver<T>,
  wake: WakeHandle,
}

impl<T> Clone for WakeChannel<T> {
  fn clone(&self) -> Self {
    Self {
      sender: self.sender.clone(),
      receiver: self.receiver.clone(),
      wake: self.wake.clone(),
    }
  }
}

impl<T> WakeChannel<T> {
  /// Create a queue with room for up to `capacity` items.
  pub fn bounded(capacity: usize, wake: WakeHandle) -> Self {
    let (sender, receiver) = bounded(capacity);
    Self {
      sender,
      receiver,
      wake,
    }
  }

  /// Set the notification target for this producer without disturbing queued items or other clones.
  pub fn set_wake_handle(&mut self, wake: WakeHandle) {
    self.wake = wake;
  }

  /// Try to enqueue an item without waiting for space.
  ///
  /// # Errors
  /// Return the original item when the queue is full.
  pub fn try_send(&self, item: T) -> Result<(), T> {
    self
      .sender
      .try_send(item)
      .map_err(TrySendError::into_inner)?;
    self.wake.wake();
    Ok(())
  }

  /// Take the next item, or return `None` if the queue is empty.
  pub fn try_recv(&self) -> Option<T> {
    self.receiver.try_recv().ok()
  }

  /// Drain available items without waiting for the next send.
  pub fn try_iter(&self) -> impl Iterator<Item = T> + '_ {
    self.receiver.try_iter()
  }

  /// Report whether the queue currently contains no items.
  pub fn is_empty(&self) -> bool {
    self.receiver.is_empty()
  }
}

struct Delivery<E> {
  sender: Sender<(u64, E)>,
  overflow: Mutex<VecDeque<(u64, E)>>,
  wake: WakeHandle,
}

/// An ordered event producer shared by workers and managed threads.
/// Reliable delivery never waits for the host to make space in the channel.
pub struct TaskEmitter<E>(Arc<Delivery<E>>);

impl<E> Clone for TaskEmitter<E> {
  fn clone(&self) -> Self {
    Self(self.0.clone())
  }
}

impl<E> TaskEmitter<E> {
  pub(crate) fn new(sender: Sender<(u64, E)>, wake: WakeHandle) -> Self {
    Self(Arc::new(Delivery {
      sender,
      overflow: Mutex::default(),
      wake,
    }))
  }

  pub(crate) fn overflow(&self) -> MutexGuard<'_, VecDeque<(u64, E)>> {
    self.0.overflow.lock().unwrap_or_else(|e| e.into_inner())
  }

  /// Queue a reliable event behind all earlier deliveries, including overflow.
  pub fn emit(&self, event: E) {
    // Serialize the choice of queue and sequence stamp with the host drain, including the
    // empty-to-full transition, so sequence numbers match FIFO delivery order.
    let mut overflow = self.overflow();
    let stamped = (crate::next_event_seq(), event);
    if !overflow.is_empty() {
      overflow.push_back(stamped);
    } else if let Err(TrySendError::Full(stamped)) = self.0.sender.try_send(stamped) {
      overflow.push_back(stamped);
    }
    drop(overflow);
    self.0.wake.wake();
  }

  /// Queue expendable progress only when immediate ordered delivery is possible.
  /// Return false on contention or saturation without allocating overflow storage.
  pub fn try_emit_progress(&self, event: E) -> bool {
    let Ok(overflow) = self.0.overflow.try_lock() else {
      return false;
    };
    if !overflow.is_empty() || self.0.sender.is_full() {
      return false;
    }
    let stamped = (crate::next_event_seq(), event);
    if self.0.sender.try_send(stamped).is_err() {
      return false;
    }
    drop(overflow);
    self.0.wake.wake();
    true
  }
}
