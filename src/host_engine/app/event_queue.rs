//! Owned application event buffering between service completion and host dispatch.

use std::collections::VecDeque;

use super::async_runtime::EngineEvent;
use crate::host_engine::services::{
  ExportAsyncEvent, MouseEventKind, ScreenshotAsyncEvent, SystemEvent, TaskId, VideoAsyncEvent,
};

fn progress_task(event: &EngineEvent) -> Option<TaskId> {
  match event {
    EngineEvent::Video(VideoAsyncEvent::Progress { task_id, .. })
    | EngineEvent::Export(ExportAsyncEvent::Progress { task_id, .. })
    | EngineEvent::Screenshot(ScreenshotAsyncEvent::Progress { task_id, .. }) => Some(*task_id),
    _ => None,
  }
}

/// An ordered queue of owned service completion events awaiting application routing.
pub struct EngineEventQueue {
  events: VecDeque<EngineEvent>,
}

impl EngineEventQueue {
  /// Create an engine event queue with its initial state.
  pub fn new() -> Self {
    Self {
      events: VecDeque::new(),
    }
  }

  /// Append an owned completion event to the delivery queue.
  pub fn push(&mut self, event: EngineEvent) {
    if let EngineEvent::System(SystemEvent::Mouse(mouse)) = &event
      && mouse.kind == MouseEventKind::Move
      && matches!(self.events.back(),Some(EngineEvent::System(SystemEvent::Mouse(previous))) if previous.kind==MouseEventKind::Move)
    {
      self.events.pop_back();
    }
    self.events.push_back(event);
  }

  /// Append completion events in the order supplied by the iterator.
  pub fn extend(&mut self, events: impl IntoIterator<Item = EngineEvent>) {
    for event in events {
      self.push(event);
    }
  }

  /// Return the current drain.
  pub fn drain(&mut self) -> Vec<EngineEvent> {
    // Keep final progress at its original position relative to reliable events.
    let mut seen = std::collections::HashSet::new();
    let mut events: Vec<_> = self
      .events
      .drain(..)
      .rev()
      .filter(|e| progress_task(e).is_none_or(|id| seen.insert(id)))
      .collect();
    events.reverse();
    events
  }
}

impl Default for EngineEventQueue {
  fn default() -> Self {
    Self::new()
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  fn progress_is_coalesced_without_dropping_completions() {
    let mut queue = EngineEventQueue::new();
    for packed in 0..=100 {
      queue.push(EngineEvent::Export(ExportAsyncEvent::Progress {
        task_id: TaskId(1),
        packed,
        total: 100,
      }));
    }
    queue.push(EngineEvent::Task(
      tg_service_async::TaskStatusEvent::Finished { id: TaskId(1) },
    ));
    let events = queue.drain();
    assert!(matches!(
      events.as_slice(),
      [
        EngineEvent::Export(ExportAsyncEvent::Progress { packed: 100, .. }),
        EngineEvent::Task(_)
      ]
    ));
  }
  #[test]
  fn engine_event_queue_drains_in_order() {
    let mut queue = EngineEventQueue::new();
    queue.push(EngineEvent::Task(
      tg_service_async::TaskStatusEvent::Finished {
        id: tg_service_async::TaskId(1),
      },
    ));
    queue.push(EngineEvent::Task(
      tg_service_async::TaskStatusEvent::Finished {
        id: tg_service_async::TaskId(1),
      },
    ));

    let events = queue.drain();

    assert!(matches!(events[0], EngineEvent::Task(_)));
    assert!(matches!(events[1], EngineEvent::Task(_)));
    assert!(queue.drain().is_empty());
  }
}
