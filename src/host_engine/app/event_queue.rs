//! Application-layer cross-source event funnel merging real-time input, actions, and background
//! completions into a single sequenced frame view.

use std::collections::{HashSet, VecDeque};

use super::async_runtime::EngineEvent;
use crate::host_engine::services::{
  ActionEvent, EventSeq, FunnelTextInputEvent, InputBackendKind, InputFrameEvent, Key, KeyState,
  ModifiersState, PointerEvent, Sequenced, TaskId, WindowEvent, next_event_seq,
};

/// Domain-scoped key identifying coalescable progress updates for one asynchronous task.
///
/// # Fields
///
/// * `domain` - Static domain identifier separating task namespaces.
/// * `task_id` - Task identifier within the domain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ProgressCoalesceKey {
  /// Static domain identifier separating task namespaces.
  pub domain: &'static str,
  /// Task identifier within the domain.
  pub task_id: TaskId,
}

/// Strongly typed orthogonal frame event produced by merging input, actions, and background work.
#[derive(Clone, Debug)]
pub enum FrameEvent {
  /// Window lifecycle, focus, resize, or input backend change event.
  Window(WindowEvent),
  /// Physical keyboard state transition normalized by the input state machine.
  #[allow(dead_code)]
  Key {
    /// Physical key identity.
    key: Key,
    /// Pressed, held, or released state.
    state: KeyState,
    /// Modifier snapshot observed at the transition.
    modifiers: ModifiersState,
    /// Backend that reported the transition.
    source: InputBackendKind,
    /// Whether the transition was synthesized by a focus or generation boundary.
    synthetic: bool,
  },
  /// Normalized pointer movement, click, drag, hold, release, or scroll event.
  Pointer(PointerEvent),
  /// Committed text, paste, or text editing command event.
  Text(FunnelTextInputEvent),
  /// Scoped semantic action event resolved from input triggers.
  Action(ActionEvent),
  /// Background asynchronous service or task lifecycle event.
  Background(EngineEvent),
}

impl FrameEvent {
  /// Return the tie-break phase rank used when events share the same [`EventSeq`].
  ///
  /// Ordering within one sequence number is `Window < Key/Pointer/Text < Action < Background`.
  fn phase_rank(&self) -> u8 {
    match self {
      Self::Window(_) => 0,
      Self::Key { .. } | Self::Pointer(_) | Self::Text(_) => 1,
      Self::Action(_) => 2,
      Self::Background(_) => 3,
    }
  }
}

impl From<InputFrameEvent> for FrameEvent {
  fn from(event: InputFrameEvent) -> Self {
    match event {
      InputFrameEvent::Window(window) => Self::Window(window),
      InputFrameEvent::Key {
        key,
        state,
        modifiers,
        source,
        synthetic,
      } => Self::Key {
        key,
        state,
        modifiers,
        source,
        synthetic,
      },
      InputFrameEvent::Pointer(pointer) => Self::Pointer(pointer),
      InputFrameEvent::Text(text) => Self::Text(text),
    }
  }
}

/// Chronologically merged frame batch combining input, scoped actions, and coalesced background
/// events.
#[derive(Clone, Debug, Default)]
pub struct FrameBatch {
  events: Vec<Sequenced<FrameEvent>>,
}

impl FrameBatch {
  /// Return all merged frame events sorted stably by `(seq, phase_rank)`.
  pub fn chronological(&self) -> &[Sequenced<FrameEvent>] {
    &self.events
  }

  /// Iterate over all window events in chronological order.
  #[allow(dead_code)]
  pub fn window_events(&self) -> impl Iterator<Item = &WindowEvent> {
    self.events.iter().filter_map(|item| match &item.event {
      FrameEvent::Window(window) => Some(window),
      _ => None,
    })
  }

  /// Iterate over all scoped action events in chronological order.
  pub fn actions(&self) -> impl Iterator<Item = &ActionEvent> {
    self.events.iter().filter_map(|item| match &item.event {
      FrameEvent::Action(action) => Some(action),
      _ => None,
    })
  }

  /// Iterate over all background engine events in chronological order.
  #[allow(dead_code)]
  pub fn background_events(&self) -> impl Iterator<Item = &EngineEvent> {
    self.events.iter().filter_map(|item| match &item.event {
      FrameEvent::Background(event) => Some(event),
      _ => None,
    })
  }
}

/// Application-layer cross-source event queue buffering sequenced background events and merging
/// them with frame input and scoped actions.
pub struct FrameEventQueue {
  background: VecDeque<Sequenced<EngineEvent>>,
}

impl FrameEventQueue {
  /// Create an empty frame event queue.
  pub fn new() -> Self {
    Self {
      background: VecDeque::new(),
    }
  }

  /// Ingest sequenced background events drained from [`AsyncRuntime::poll_sequenced_events`].
  pub fn ingest_background(&mut self, events: impl IntoIterator<Item = (u64, EngineEvent)>) {
    self
      .background
      .extend(events.into_iter().map(|(seq, event)| Sequenced {
        seq: EventSeq(seq),
        event,
      }));
  }

  /// Append one background event stamped with an explicit sequence number.
  pub fn push_background(&mut self, seq: EventSeq, event: EngineEvent) {
    self.background.push_back(Sequenced { seq, event });
  }

  /// Append one background event stamped immediately with the next process-wide sequence number.
  pub fn push_background_now(&mut self, event: EngineEvent) {
    self.push_background(EventSeq(next_event_seq()), event);
  }

  /// Drain all buffered background events while keeping only the latest progress update per
  /// [`ProgressCoalesceKey`] at its exact sequence position relative to reliable events.
  pub fn drain_background(&mut self) -> Vec<Sequenced<EngineEvent>> {
    let mut seen = HashSet::new();
    let mut drained: Vec<_> = self
      .background
      .drain(..)
      .rev()
      .filter(|item| {
        item
          .event
          .progress_coalesce_key()
          .is_none_or(|key| seen.insert(key))
      })
      .collect();
    drained.reverse();
    drained
  }

  /// Merge frame input events, scoped action events, and coalesced buffered background events into
  /// a single chronologically ordered [`FrameBatch`].
  ///
  /// Events are sorted stably by `(seq, phase_rank)` where same-sequence events follow
  /// `Window < Key/Pointer/Text < Action < Background`.
  ///
  /// # Arguments
  ///
  /// * `input_events` - Ordered input frame events emitted by the input state machine.
  /// * `actions` - Scoped action events resolved for the current frame.
  /// * `action_seq` - Sequence stamp attached to `actions` during chronological merge.
  pub fn build_frame(
    &mut self,
    input_events: &[Sequenced<InputFrameEvent>],
    actions: &[ActionEvent],
    action_seq: EventSeq,
  ) -> FrameBatch {
    let background = self.drain_background();
    let mut merged = Vec::with_capacity(input_events.len() + actions.len() + background.len());

    merged.extend(input_events.iter().cloned().map(|item| Sequenced {
      seq: item.seq,
      event: FrameEvent::from(item.event),
    }));
    merged.extend(actions.iter().cloned().map(|action| Sequenced {
      seq: action_seq,
      event: FrameEvent::Action(action),
    }));
    merged.extend(background.into_iter().map(|item| Sequenced {
      seq: item.seq,
      event: FrameEvent::Background(item.event),
    }));

    merged.sort_by_key(|item| (item.seq, item.event.phase_rank()));
    FrameBatch { events: merged }
  }
}

impl Default for FrameEventQueue {
  fn default() -> Self {
    Self::new()
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::host_engine::services::{
    ActionScope, ExportAsyncEvent, InputEventType, MouseButton, MouseEventKind,
  };

  #[test]
  fn progress_is_coalesced_without_dropping_completions() {
    let mut queue = FrameEventQueue::new();
    for packed in 0..=100 {
      queue.push_background(
        EventSeq(10 + packed as u64),
        EngineEvent::Export(ExportAsyncEvent::Progress {
          task_id: TaskId(1),
          packed,
          total: 100,
        }),
      );
    }
    queue.push_background(
      EventSeq(200),
      EngineEvent::Task(tg_service_async::TaskStatusEvent::Finished { id: TaskId(1) }),
    );
    let events = queue.drain_background();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].seq, EventSeq(110));
    assert_eq!(events[1].seq, EventSeq(200));
    assert!(matches!(
      &events[0].event,
      EngineEvent::Export(ExportAsyncEvent::Progress {
        task_id: TaskId(1),
        packed: 100,
        ..
      })
    ));
    assert!(matches!(&events[1].event, EngineEvent::Task(_)));
  }

  #[test]
  fn engine_event_queue_drains_in_order() {
    let mut queue = FrameEventQueue::new();
    queue.push_background_now(EngineEvent::Task(
      tg_service_async::TaskStatusEvent::Finished { id: TaskId(1) },
    ));
    queue.push_background_now(EngineEvent::Task(
      tg_service_async::TaskStatusEvent::Finished { id: TaskId(2) },
    ));

    let events = queue.drain_background();
    assert_eq!(events.len(), 2);
    assert!(events[0].seq < events[1].seq);
    assert!(matches!(
      events[0].event,
      EngineEvent::Task(tg_service_async::TaskStatusEvent::Finished { id: TaskId(1) })
    ));
    assert!(matches!(
      events[1].event,
      EngineEvent::Task(tg_service_async::TaskStatusEvent::Finished { id: TaskId(2) })
    ));
    assert!(queue.drain_background().is_empty());
  }

  #[test]
  fn cross_source_events_merge_strictly_by_event_seq() {
    let mut queue = FrameEventQueue::new();
    queue.ingest_background([
      (
        10,
        EngineEvent::Task(tg_service_async::TaskStatusEvent::Finished { id: TaskId(10) }),
      ),
      (
        11,
        EngineEvent::Task(tg_service_async::TaskStatusEvent::Finished { id: TaskId(11) }),
      ),
    ]);

    let input_events = [
      Sequenced {
        seq: EventSeq(9),
        event: InputFrameEvent::Key {
          key: Key::A,
          state: KeyState::Pressed,
          modifiers: ModifiersState::default(),
          source: InputBackendKind::Mock,
          synthetic: false,
        },
      },
      Sequenced {
        seq: EventSeq(12),
        event: InputFrameEvent::Pointer(PointerEvent {
          kind: MouseEventKind::Press,
          button: Some(MouseButton::Left),
          scroll: None,
          position: Some((4, 5)),
          modifiers: ModifiersState::default(),
        }),
      },
    ];

    let batch = queue.build_frame(&input_events, &[], EventSeq(12));
    let seqs: Vec<u64> = batch
      .chronological()
      .iter()
      .map(|item| item.seq.0)
      .collect();
    assert_eq!(seqs, [9, 10, 11, 12]);
    assert!(matches!(
      batch.chronological()[0].event,
      FrameEvent::Key { key: Key::A, .. }
    ));
    assert!(matches!(
      batch.chronological()[1].event,
      FrameEvent::Background(EngineEvent::Task(
        tg_service_async::TaskStatusEvent::Finished { id: TaskId(10) }
      ))
    ));
    assert!(matches!(
      batch.chronological()[2].event,
      FrameEvent::Background(EngineEvent::Task(
        tg_service_async::TaskStatusEvent::Finished { id: TaskId(11) }
      ))
    ));
    assert!(matches!(
      batch.chronological()[3].event,
      FrameEvent::Pointer(_)
    ));
  }

  #[test]
  fn same_seq_orders_window_input_action_background() {
    let mut queue = FrameEventQueue::new();
    let seq = EventSeq(42);
    queue.push_background(
      seq,
      EngineEvent::Task(tg_service_async::TaskStatusEvent::Finished { id: TaskId(42) }),
    );

    let input_events = [
      Sequenced {
        seq,
        event: InputFrameEvent::Text(FunnelTextInputEvent::Commit {
          text: "x".into(),
          is_paste: false,
        }),
      },
      Sequenced {
        seq,
        event: InputFrameEvent::Pointer(PointerEvent {
          kind: MouseEventKind::Move,
          button: None,
          scroll: None,
          position: Some((1, 2)),
          modifiers: ModifiersState::default(),
        }),
      },
      Sequenced {
        seq,
        event: InputFrameEvent::Key {
          key: Key::X,
          state: KeyState::Pressed,
          modifiers: ModifiersState::default(),
          source: InputBackendKind::Mock,
          synthetic: false,
        },
      },
      Sequenced {
        seq,
        event: InputFrameEvent::Window(WindowEvent::Resized {
          width: 80,
          height: 24,
        }),
      },
    ];
    let actions = [ActionEvent {
      scope: ActionScope::Page,
      event_type: InputEventType::Keyboard,
      action: "confirm".into(),
      state: KeyState::Pressed,
    }];

    let batch = queue.build_frame(&input_events, &actions, seq);
    let kinds: Vec<&'static str> = batch
      .chronological()
      .iter()
      .map(|item| match item.event {
        FrameEvent::Window(_) => "window",
        FrameEvent::Text(_) => "text",
        FrameEvent::Pointer(_) => "pointer",
        FrameEvent::Key { .. } => "key",
        FrameEvent::Action(_) => "action",
        FrameEvent::Background(_) => "background",
      })
      .collect();
    assert_eq!(
      kinds,
      ["window", "text", "pointer", "key", "action", "background"]
    );
    assert_eq!(batch.window_events().count(), 1);
    assert_eq!(batch.actions().count(), 1);
    assert_eq!(batch.background_events().count(), 1);
  }

  #[test]
  fn background_progress_storm_never_drops_or_blocks_realtime_input() {
    let mut queue = FrameEventQueue::new();
    for packed in 1..=1000usize {
      queue.push_background(
        EventSeq(packed as u64 * 2),
        EngineEvent::Export(ExportAsyncEvent::Progress {
          task_id: TaskId(7),
          packed,
          total: 1000,
        }),
      );
    }

    let input_events = [
      Sequenced {
        seq: EventSeq(5),
        event: InputFrameEvent::Key {
          key: Key::W,
          state: KeyState::Pressed,
          modifiers: ModifiersState::default(),
          source: InputBackendKind::Mock,
          synthetic: false,
        },
      },
      Sequenced {
        seq: EventSeq(1001),
        event: InputFrameEvent::Pointer(PointerEvent {
          kind: MouseEventKind::Press,
          button: Some(MouseButton::Back),
          scroll: None,
          position: None,
          modifiers: ModifiersState::default(),
        }),
      },
      Sequenced {
        seq: EventSeq(2500),
        event: InputFrameEvent::Key {
          key: Key::W,
          state: KeyState::Released,
          modifiers: ModifiersState::default(),
          source: InputBackendKind::Mock,
          synthetic: false,
        },
      },
    ];

    let batch = queue.build_frame(&input_events, &[], EventSeq(2500));
    assert_eq!(batch.chronological().len(), 4);
    let seqs: Vec<u64> = batch
      .chronological()
      .iter()
      .map(|item| item.seq.0)
      .collect();
    assert_eq!(seqs, [5, 1001, 2000, 2500]);
    assert!(matches!(
      batch.chronological()[2].event,
      FrameEvent::Background(EngineEvent::Export(ExportAsyncEvent::Progress {
        task_id: TaskId(7),
        packed: 1000,
        ..
      }))
    ));
  }
}
