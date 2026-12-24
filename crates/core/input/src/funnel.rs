//! Ordered, device-independent events for the input funnel.

use crate::{InputBackendKind, InputBackendStatus, Key};
use crate::{MouseButton, MouseEventKind, ScrollDirection};

/// A monotonically increasing position in an input event stream.
///
/// # Fields
///
/// * `0` - The unsigned sequence number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EventSeq(
  /// The unsigned sequence number.
  pub u64,
);

/// Pair an event with its position in an input event stream.
///
/// # Fields
///
/// * `seq` - The monotonic sequence assigned to this event.
/// * `event` - The event payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Sequenced<T> {
  /// The monotonic sequence assigned to this event.
  pub seq: EventSeq,
  /// The event payload.
  pub event: T,
}

/// An event payload with its stream sequence and frame number.
///
/// # Fields
///
/// * `sequence` - The event's position in the ordered stream.
/// * `frame` - The frame associated with the event.
/// * `payload` - The event data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EventEnvelope<T> {
  /// The event's position in the ordered stream.
  pub sequence: EventSeq,
  /// The frame associated with the event.
  pub frame: u64,
  /// The event data.
  pub payload: T,
}

impl<T> EventEnvelope<T> {
  /// Wrap an event with its sequence and frame.
  ///
  /// # Arguments
  ///
  /// * `sequence` - The event's position in the stream.
  /// * `frame` - The frame associated with the event.
  /// * `payload` - The event data to wrap.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_input::{EventEnvelope, EventSeq};
  /// let envelope = EventEnvelope::new(EventSeq(9), 2, "ready");
  /// assert_eq!(envelope.sequence, EventSeq(9));
  /// assert_eq!(envelope.frame, 2);
  /// assert_eq!(envelope.payload, "ready");
  /// ```
  pub const fn new(sequence: EventSeq, frame: u64, payload: T) -> Self {
    Self {
      sequence,
      frame,
      payload,
    }
  }

  /// Transform the payload while preserving the event's sequence and frame.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_input::{EventEnvelope, EventSeq};
  /// let text = EventEnvelope::new(EventSeq(9), 2, String::from("ready"));
  /// let length = text.map(|value| value.len());
  /// assert_eq!(length, EventEnvelope::new(EventSeq(9), 2, 5));
  /// ```
  pub fn map<U>(self, f: impl FnOnce(T) -> U) -> EventEnvelope<U> {
    EventEnvelope::new(self.sequence, self.frame, f(self.payload))
  }
}

/// A change to window focus, dimensions, or active input source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowEvent {
  /// Report whether the application window has input focus.
  FocusChanged { focused: bool },
  /// Report new dimensions measured in terminal cells.
  Resized { width: u16, height: u16 },
  /// Report a changed keyboard or pointer backend profile.
  BackendChanged(InputBackendStatus),
}

/// The current state of common keyboard modifiers.
///
/// # Fields
///
/// * `shift` - Whether either shift key is active.
/// * `ctrl` - Whether either control key is active.
/// * `alt` - Whether either alt key is active.
/// * `meta` - Whether either platform meta key is active.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ModifiersState {
  /// Whether either shift key is active.
  pub shift: bool,
  /// Whether either control key is active.
  pub ctrl: bool,
  /// Whether either alt key is active.
  pub alt: bool,
  /// Whether either platform meta key is active.
  pub meta: bool,
}

impl ModifiersState {
  /// Return whether no modifier is active.
  pub fn is_empty(self) -> bool {
    !(self.shift || self.ctrl || self.alt || self.meta)
  }
}

/// The kind of physical keyboard transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyTransitionKind {
  /// A key became pressed.
  Press,
  /// A held key repeated.
  Repeat,
  /// A key became released.
  Release,
}

/// A physical or synthetic keyboard transition with its source and modifiers.
///
/// # Fields
///
/// * `key` - The device-independent key identity.
/// * `kind` - The physical transition kind.
/// * `modifiers` - The modifier snapshot reported with the transition.
/// * `source` - The backend that produced this transition.
/// * `synthetic` - Whether the transition was synthesized by a fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyTransition {
  /// The device-independent key identity.
  pub key: Key,
  /// The physical transition kind.
  pub kind: KeyTransitionKind,
  /// The modifier snapshot reported with the transition.
  pub modifiers: ModifiersState,
  /// The backend that produced this transition.
  pub source: InputBackendKind,
  /// Whether the transition was synthesized by a fallback.
  pub synthetic: bool,
}

/// A pointer transition in terminal-cell coordinates when available.
///
/// # Fields
///
/// * `kind` - The pointer transition kind.
/// * `button` - The affected button, when one applies.
/// * `scroll` - The scroll direction, when one applies.
/// * `position` - The terminal-cell position when the backend reports it.
/// * `modifiers` - The modifier snapshot reported with the transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PointerEvent {
  /// The pointer transition kind.
  pub kind: MouseEventKind,
  /// The affected button, when one applies.
  pub button: Option<MouseButton>,
  /// The scroll direction, when one applies.
  pub scroll: Option<ScrollDirection>,
  /// The terminal-cell position when the backend reports it.
  pub position: Option<(u16, u16)>,
  /// The modifier snapshot reported with the transition.
  pub modifiers: ModifiersState,
}

/// A text editing operation independent of a particular text widget.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EditCommand {
  /// Delete the character before the caret.
  Backspace,
  /// Delete the character after the caret.
  Delete,
  /// Insert a line break or confirm the current entry.
  Enter,
  /// Insert or navigate by a tab.
  Tab,
  /// Cancel the current operation.
  Escape,
  /// Move the caret one position left.
  MoveLeft { select: bool, word: bool },
  /// Move the caret one position right.
  MoveRight { select: bool, word: bool },
  /// Move the caret one position up.
  MoveUp { select: bool },
  /// Move the caret one position down.
  MoveDown { select: bool },
  /// Move the caret to the start of the current line.
  Home { select: bool },
  /// Move the caret to the end of the current line.
  End { select: bool },
  /// Select all text in the current target.
  SelectAll,
  /// Copy the current selection.
  Copy,
  /// Cut the current selection.
  Cut,
  /// Paste text into the current target.
  Paste,
}

/// Committed text or a device-independent editing operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextInputEvent {
  /// Commit text from typing or paste.
  Commit { text: String, is_paste: bool },
  /// Apply a text editing command.
  Edit(EditCommand),
}

/// A normalized event collected from any input source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FunnelInputEvent {
  /// A window focus, resize, or backend transition.
  Window(WindowEvent),
  /// A physical or synthetic keyboard transition.
  Key(KeyTransition),
  /// A pointer event.
  Pointer(PointerEvent),
  /// Committed text or an editing command.
  Text(TextInputEvent),
  /// An input from the terminal that confirms local user activity.
  TerminalActivity,
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn event_envelope_maps_an_owned_payload_without_changing_its_position() {
    let envelope = EventEnvelope::new(EventSeq(27), 4, vec![5, 12]);
    assert_eq!(
      envelope.map(|mut payload| payload.pop()),
      EventEnvelope::new(EventSeq(27), 4, Some(12))
    );
  }

  #[test]
  fn event_sequence_and_modifier_defaults_are_stable() {
    let first = EventSeq(9);
    assert!(first < EventSeq(10));
    assert!(ModifiersState::default().is_empty());
    assert!(
      !ModifiersState {
        shift: true,
        ..Default::default()
      }
      .is_empty()
    );
    let event = Sequenced {
      seq: first,
      event: FunnelInputEvent::TerminalActivity,
    };
    assert_eq!(event.seq, first);
  }
}
