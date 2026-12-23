//! Exclusive access to raw terminal events without exposing the platform backend.

use crossterm::event as native;
use std::{
  io,
  sync::atomic::{AtomicBool, Ordering},
  time::Duration,
};

static READER_TAKEN: AtomicBool = AtomicBool::new(false);

/// The process-wide terminal reader. Move it to the input thread before polling.
/// Dropping the reader returns the slot, including during unwinding.
pub struct TerminalEventReader {
  _private: (),
}

impl TerminalEventReader {
  pub(super) fn acquire() -> Option<Self> {
    READER_TAKEN
      .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
      .ok()
      .map(|_| Self { _private: () })
  }

  /// Wait up to the given duration and read one event on the polling thread.
  /// Return `None` when no event is available before the timeout.
  ///
  /// # Errors
  ///
  /// Propagate terminal polling and input errors.
  pub fn poll_event(&mut self, timeout: Duration) -> io::Result<Option<TerminalEvent>> {
    if !native::poll(timeout)? {
      return Ok(None);
    }
    native::read().map(|event| Some(TerminalEvent::from_native(event)))
  }
}

impl Drop for TerminalEventReader {
  fn drop(&mut self) {
    READER_TAKEN.store(false, Ordering::Release);
  }
}

/// A raw terminal report before text, key binding or focus policy is applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalEvent {
  /// The terminal gained focus.
  FocusGained,
  /// The terminal lost focus.
  FocusLost,
  /// A key transition, including native repeat and release reports.
  Key(TerminalRawKeyEvent),
  /// A pointer event in terminal cells.
  Mouse(TerminalMouseEvent),
  /// The contents of a bracketed paste.
  Paste(String),
  /// The new dimensions in columns and rows.
  Resize(u16, u16),
}

impl TerminalEvent {
  fn from_native(event: native::Event) -> Self {
    match event {
      native::Event::FocusGained => Self::FocusGained,
      native::Event::FocusLost => Self::FocusLost,
      native::Event::Paste(text) => Self::Paste(text),
      native::Event::Resize(columns, rows) => Self::Resize(columns, rows),
      native::Event::Key(key) => Self::Key(TerminalRawKeyEvent {
        code: TerminalKeyCode::from_native(key.code),
        kind: TerminalKeyEventKind::from_native(key.kind),
        modifiers: TerminalKeyModifiers::from_native(key.modifiers),
        keypad: key.state.contains(native::KeyEventState::KEYPAD),
        caps_lock: key.state.contains(native::KeyEventState::CAPS_LOCK),
        num_lock: key.state.contains(native::KeyEventState::NUM_LOCK),
      }),
      native::Event::Mouse(mouse) => Self::Mouse(TerminalMouseEvent {
        kind: TerminalMouseEventKind::from_native(mouse.kind),
        column: mouse.column,
        row: mouse.row,
        modifiers: TerminalKeyModifiers::from_native(mouse.modifiers),
      }),
    }
  }
}

/// A single raw keyboard report. Unreported state flags are false.
///
/// # Fields
///
/// * `code` - The reported key.
/// * `kind` - The key transition.
/// * `modifiers` - Active modifiers at the time of the event.
/// * `keypad` - Whether this came from the numeric keypad.
/// * `caps_lock` - Caps Lock state.
/// * `num_lock` - Num Lock state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalRawKeyEvent {
  /// The key as received, without case normalization.
  pub code: TerminalKeyCode,
  /// The reported transition.
  pub kind: TerminalKeyEventKind,
  /// Modifiers associated with this key.
  pub modifiers: TerminalKeyModifiers,
  /// Whether the key was on the keypad.
  pub keypad: bool,
  /// Whether Caps Lock was on.
  pub caps_lock: bool,
  /// Whether Num Lock was on.
  pub num_lock: bool,
}

/// A pointer report in zero-based terminal coordinates.
///
/// # Fields
///
/// * `kind` - Button transition, motion or wheel direction.
/// * `column` - Horizontal cell index.
/// * `row` - Vertical cell index.
/// * `modifiers` - Active modifiers during the event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalMouseEvent {
  /// The pointer action.
  pub kind: TerminalMouseEventKind,
  /// The zero-based column.
  pub column: u16,
  /// The zero-based row.
  pub row: u16,
  /// Modifiers associated with this action.
  pub modifiers: TerminalKeyModifiers,
}

/// Modifier state shared by keyboard and pointer reports.
///
/// # Fields
///
/// * `shift` - Shift state.
/// * `control` - Control state.
/// * `alt` - Alt state.
/// * `super_key` - Super state.
/// * `hyper` - Hyper state.
/// * `meta` - Meta state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TerminalKeyModifiers {
  /// Whether Shift was held.
  pub shift: bool,
  /// Whether Control was held.
  pub control: bool,
  /// Whether Alt was held.
  pub alt: bool,
  /// Whether Super was held.
  pub super_key: bool,
  /// Whether Hyper was held.
  pub hyper: bool,
  /// Whether Meta was held.
  pub meta: bool,
}

impl TerminalKeyModifiers {
  fn from_native(value: native::KeyModifiers) -> Self {
    Self {
      shift: value.contains(native::KeyModifiers::SHIFT),
      control: value.contains(native::KeyModifiers::CONTROL),
      alt: value.contains(native::KeyModifiers::ALT),
      super_key: value.contains(native::KeyModifiers::SUPER),
      hyper: value.contains(native::KeyModifiers::HYPER),
      meta: value.contains(native::KeyModifiers::META),
    }
  }
}

/// A media key reported by the terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TerminalMediaKeyCode {
  /// Start playback.
  Play,
  /// Pause playback.
  Pause,
  /// Toggle playback.
  PlayPause,
  /// Reverse playback.
  Reverse,
  /// Stop playback.
  Stop,
  /// Fast forward.
  FastForward,
  /// Rewind.
  Rewind,
  /// Next track.
  TrackNext,
  /// Previous track.
  TrackPrevious,
  /// Start recording.
  Record,
  /// Decrease volume.
  LowerVolume,
  /// Increase volume.
  RaiseVolume,
  /// Toggle mute.
  MuteVolume,
}

impl TerminalMediaKeyCode {
  fn from_native(value: native::MediaKeyCode) -> Self {
    match value {
      native::MediaKeyCode::Play => Self::Play,
      native::MediaKeyCode::Pause => Self::Pause,
      native::MediaKeyCode::PlayPause => Self::PlayPause,
      native::MediaKeyCode::Reverse => Self::Reverse,
      native::MediaKeyCode::Stop => Self::Stop,
      native::MediaKeyCode::FastForward => Self::FastForward,
      native::MediaKeyCode::Rewind => Self::Rewind,
      native::MediaKeyCode::TrackNext => Self::TrackNext,
      native::MediaKeyCode::TrackPrevious => Self::TrackPrevious,
      native::MediaKeyCode::Record => Self::Record,
      native::MediaKeyCode::LowerVolume => Self::LowerVolume,
      native::MediaKeyCode::RaiseVolume => Self::RaiseVolume,
      native::MediaKeyCode::MuteVolume => Self::MuteVolume,
    }
  }
}

/// A physical modifier key identified separately from the active modifier mask.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TerminalModifierKeyCode {
  /// Left Shift.
  LeftShift,
  /// Left Control.
  LeftControl,
  /// Left Alt.
  LeftAlt,
  /// Left Super.
  LeftSuper,
  /// Left Hyper.
  LeftHyper,
  /// Left Meta.
  LeftMeta,
  /// Right Shift.
  RightShift,
  /// Right Control.
  RightControl,
  /// Right Alt.
  RightAlt,
  /// Right Super.
  RightSuper,
  /// Right Hyper.
  RightHyper,
  /// Right Meta.
  RightMeta,
  /// ISO level three shift.
  IsoLevel3Shift,
  /// ISO level five shift.
  IsoLevel5Shift,
}

impl TerminalModifierKeyCode {
  fn from_native(value: native::ModifierKeyCode) -> Self {
    match value {
      native::ModifierKeyCode::LeftShift => Self::LeftShift,
      native::ModifierKeyCode::LeftControl => Self::LeftControl,
      native::ModifierKeyCode::LeftAlt => Self::LeftAlt,
      native::ModifierKeyCode::LeftSuper => Self::LeftSuper,
      native::ModifierKeyCode::LeftHyper => Self::LeftHyper,
      native::ModifierKeyCode::LeftMeta => Self::LeftMeta,
      native::ModifierKeyCode::RightShift => Self::RightShift,
      native::ModifierKeyCode::RightControl => Self::RightControl,
      native::ModifierKeyCode::RightAlt => Self::RightAlt,
      native::ModifierKeyCode::RightSuper => Self::RightSuper,
      native::ModifierKeyCode::RightHyper => Self::RightHyper,
      native::ModifierKeyCode::RightMeta => Self::RightMeta,
      native::ModifierKeyCode::IsoLevel3Shift => Self::IsoLevel3Shift,
      native::ModifierKeyCode::IsoLevel5Shift => Self::IsoLevel5Shift,
    }
  }
}

/// A terminal key before application binding or text handling.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TerminalKeyCode {
  /// Backspace.
  Backspace,
  /// Enter or Return.
  Enter,
  /// Left arrow.
  Left,
  /// Right arrow.
  Right,
  /// Up arrow.
  Up,
  /// Down arrow.
  Down,
  /// Home.
  Home,
  /// End.
  End,
  /// Page up.
  PageUp,
  /// Page down.
  PageDown,
  /// Tab.
  Tab,
  /// Reverse tab.
  BackTab,
  /// Delete.
  Delete,
  /// Insert.
  Insert,
  /// Function key with its reported number.
  F(u8),
  /// Unicode scalar reported by the terminal.
  Char(char),
  /// Null key.
  Null,
  /// Escape.
  Esc,
  /// Caps Lock.
  CapsLock,
  /// Scroll Lock.
  ScrollLock,
  /// Num Lock.
  NumLock,
  /// Print Screen.
  PrintScreen,
  /// Pause or Break.
  Pause,
  /// Menu.
  Menu,
  /// Keypad Begin.
  KeypadBegin,
  /// Media control with its operation.
  Media(TerminalMediaKeyCode),
  /// Standalone modifier with its reported side or level.
  Modifier(TerminalModifierKeyCode),
}

impl TerminalKeyCode {
  fn from_native(value: native::KeyCode) -> Self {
    match value {
      native::KeyCode::Backspace => Self::Backspace,
      native::KeyCode::Enter => Self::Enter,
      native::KeyCode::Left => Self::Left,
      native::KeyCode::Right => Self::Right,
      native::KeyCode::Up => Self::Up,
      native::KeyCode::Down => Self::Down,
      native::KeyCode::Home => Self::Home,
      native::KeyCode::End => Self::End,
      native::KeyCode::PageUp => Self::PageUp,
      native::KeyCode::PageDown => Self::PageDown,
      native::KeyCode::Tab => Self::Tab,
      native::KeyCode::BackTab => Self::BackTab,
      native::KeyCode::Delete => Self::Delete,
      native::KeyCode::Insert => Self::Insert,
      native::KeyCode::F(arg) => Self::F(arg),
      native::KeyCode::Char(arg) => Self::Char(arg),
      native::KeyCode::Null => Self::Null,
      native::KeyCode::Esc => Self::Esc,
      native::KeyCode::CapsLock => Self::CapsLock,
      native::KeyCode::ScrollLock => Self::ScrollLock,
      native::KeyCode::NumLock => Self::NumLock,
      native::KeyCode::PrintScreen => Self::PrintScreen,
      native::KeyCode::Pause => Self::Pause,
      native::KeyCode::Menu => Self::Menu,
      native::KeyCode::KeypadBegin => Self::KeypadBegin,
      native::KeyCode::Media(arg) => Self::Media(TerminalMediaKeyCode::from_native(arg)),
      native::KeyCode::Modifier(arg) => Self::Modifier(TerminalModifierKeyCode::from_native(arg)),
    }
  }
}

/// The transition recorded for a terminal key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TerminalKeyEventKind {
  /// Initial key press.
  Press,
  /// Auto-repeat reported by the terminal.
  Repeat,
  /// Key release reported by the terminal.
  Release,
}

impl TerminalKeyEventKind {
  fn from_native(value: native::KeyEventKind) -> Self {
    match value {
      native::KeyEventKind::Press => Self::Press,
      native::KeyEventKind::Repeat => Self::Repeat,
      native::KeyEventKind::Release => Self::Release,
    }
  }
}

/// A physical pointer button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TerminalMouseButton {
  /// Left mouse button.
  Left,
  /// Right mouse button.
  Right,
  /// Middle mouse button.
  Middle,
}

impl TerminalMouseButton {
  fn from_native(value: native::MouseButton) -> Self {
    match value {
      native::MouseButton::Left => Self::Left,
      native::MouseButton::Right => Self::Right,
      native::MouseButton::Middle => Self::Middle,
    }
  }
}

/// A terminal pointer transition or wheel direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TerminalMouseEventKind {
  /// Button pressed.
  Down(TerminalMouseButton),
  /// Button released.
  Up(TerminalMouseButton),
  /// Movement while holding the specified button.
  Drag(TerminalMouseButton),
  /// Movement without a button.
  Moved,
  /// Scroll down.
  ScrollDown,
  /// Scroll up.
  ScrollUp,
  /// Scroll left.
  ScrollLeft,
  /// Scroll right.
  ScrollRight,
}

impl TerminalMouseEventKind {
  fn from_native(value: native::MouseEventKind) -> Self {
    match value {
      native::MouseEventKind::Down(arg) => Self::Down(TerminalMouseButton::from_native(arg)),
      native::MouseEventKind::Up(arg) => Self::Up(TerminalMouseButton::from_native(arg)),
      native::MouseEventKind::Drag(arg) => Self::Drag(TerminalMouseButton::from_native(arg)),
      native::MouseEventKind::Moved => Self::Moved,
      native::MouseEventKind::ScrollDown => Self::ScrollDown,
      native::MouseEventKind::ScrollUp => Self::ScrollUp,
      native::MouseEventKind::ScrollLeft => Self::ScrollLeft,
      native::MouseEventKind::ScrollRight => Self::ScrollRight,
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn preserve_raw_key_edges_modifiers_and_state() {
    for (kind, expected) in [
      (native::KeyEventKind::Press, TerminalKeyEventKind::Press),
      (native::KeyEventKind::Repeat, TerminalKeyEventKind::Repeat),
      (native::KeyEventKind::Release, TerminalKeyEventKind::Release),
    ] {
      let event = native::Event::Key(native::KeyEvent::new_with_kind_and_state(
        native::KeyCode::Char('A'),
        native::KeyModifiers::CONTROL | native::KeyModifiers::ALT,
        kind,
        native::KeyEventState::CAPS_LOCK | native::KeyEventState::KEYPAD,
      ));
      assert_eq!(
        TerminalEvent::from_native(event),
        TerminalEvent::Key(TerminalRawKeyEvent {
          code: TerminalKeyCode::Char('A'),
          kind: expected,
          modifiers: TerminalKeyModifiers {
            control: true,
            alt: true,
            ..Default::default()
          },
          caps_lock: true,
          keypad: true,
          num_lock: false,
        })
      );
    }
  }

  #[test]
  fn preserve_pointer_coordinates_and_non_key_reports() {
    let mouse = native::MouseEvent {
      kind: native::MouseEventKind::Drag(native::MouseButton::Right),
      row: 4,
      column: 20,
      modifiers: native::KeyModifiers::SHIFT,
    };
    assert_eq!(
      TerminalEvent::from_native(native::Event::Mouse(mouse)),
      TerminalEvent::Mouse(TerminalMouseEvent {
        kind: TerminalMouseEventKind::Drag(TerminalMouseButton::Right),
        row: 4,
        column: 20,
        modifiers: TerminalKeyModifiers {
          shift: true,
          ..Default::default()
        },
      })
    );
    assert_eq!(
      TerminalEvent::from_native(native::Event::Paste("a\nb".into())),
      TerminalEvent::Paste("a\nb".into())
    );
    assert_eq!(
      TerminalEvent::from_native(native::Event::Resize(90, 25)),
      TerminalEvent::Resize(90, 25)
    );
    assert_eq!(
      TerminalEvent::from_native(native::Event::FocusLost),
      TerminalEvent::FocusLost
    );
    assert_eq!(
      TerminalEvent::from_native(native::Event::FocusGained),
      TerminalEvent::FocusGained
    );
  }
}
