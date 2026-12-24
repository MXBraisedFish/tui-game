//! Portable terminal key, mouse, resize, and focus event payloads.

use std::cmp::Ordering;

use crate::KeyEvent;

/// A key code reported by the terminal input backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalKeyCode {
  /// The char key.
  Char(char),
  /// The enter key.
  Enter,
  /// The esc key.
  Esc,
  /// The backspace key.
  Backspace,
  /// The delete key.
  Delete,
  /// The left key.
  Left,
  /// The right key.
  Right,
  /// The up key.
  Up,
  /// The down key.
  Down,
  /// The home key.
  Home,
  /// The end key.
  End,
}

/// A terminal key code and its pressed modifier flags.
///
/// # Fields
///
/// * `code` - The stable error or language code.
/// * `ctrl` - Whether the control modifier is active.
/// * `shift` - Whether the shift modifier is active.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalKeyEvent {
  /// The stable error or language code.
  pub code: TerminalKeyCode,
  /// Whether the control modifier is active.
  pub ctrl: bool,
  /// Whether the shift modifier is active.
  pub shift: bool,
}

/// The new physical terminal dimensions after a resize.
///
/// # Fields
///
/// * `width` - The width in terminal columns.
/// * `height` - The height in terminal rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResizeEvent {
  /// The width in terminal columns.
  pub width: u16,
  /// The height in terminal rows.
  pub height: u16,
}

/// A terminal focus-gained or focus-lost notification.
///
/// # Fields
///
/// * `gained` - Whether terminal focus was gained rather than lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusEvent {
  /// Whether terminal focus was gained rather than lost.
  pub gained: bool,
}

/// The pointer button reported by a terminal mouse event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MouseButton {
  /// The left setting for mouse button.
  Left,
  /// The middle setting for mouse button.
  Middle,
  /// The right setting for mouse button.
  Right,
  /// The browser-style back button.
  Back,
  /// The browser-style forward button.
  Forward,
  /// An additional numbered pointer button.
  Extra(u8),
}

/// The type of pointer transition reported by the terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseEventKind {
  /// A press notification delivered to the owning consumer.
  Press,
  /// A release notification delivered to the owning consumer.
  Release,
  /// A move notification delivered to the owning consumer.
  Move,
  /// A drag notification delivered to the owning consumer.
  Drag,

  /// A held input repeated while it remains active.
  Hold,
  /// A scroll notification delivered to the owning consumer.
  Scroll,
}

/// The direction of a terminal wheel event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollDirection {
  /// The up setting for scroll direction.
  Up,
  /// The down setting for scroll direction.
  Down,
  /// The left setting for scroll direction.
  Left,
  /// The right setting for scroll direction.
  Right,
}

/// A pointer transition, button, and physical terminal-cell position.
///
/// # Fields
///
/// * `kind` - The mouse event kind carried by this mouse event.
/// * `button` - The mouse button to query.
/// * `scroll` - The scroll.
/// * `x` - The horizontal coordinate in terminal cells.
/// * `y` - The vertical coordinate in terminal cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseEvent {
  /// The mouse event kind carried by this mouse event.
  pub kind: MouseEventKind,
  /// The mouse button to query.
  pub button: Option<MouseButton>,
  /// The scroll.
  pub scroll: Option<ScrollDirection>,
  /// The horizontal coordinate in terminal cells.
  pub x: u16,
  /// The vertical coordinate in terminal cells.
  pub y: u16,
}

/// A terminal key, pointer, resize, or focus event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemEvent {
  /// A resize notification delivered to the owning consumer.
  Resize(ResizeEvent),
  /// A focus notification delivered to the owning consumer.
  Focus(FocusEvent),
  /// A mouse notification delivered to the owning consumer.
  Mouse(MouseEvent),
  /// A terminal key notification delivered to the owning consumer.
  TerminalKey(TerminalKeyEvent),
}

/// The active source of physical keyboard transitions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum InputBackendKind {
  /// The terminal reports native key presses and releases.
  TerminalNative,
  /// A global operating-system keyboard hook is providing physical keys.
  GlobalHook,
  /// The terminal can report only a limited set of pulse-style keys.
  TerminalBasic,
  /// A deterministic injected source used by tests and standalone examples.
  #[default]
  Mock,
}

/// Input features supplied by the active combination of devices.
///
/// # Fields
///
/// * `real_key_release` - Physical releases instead of synthesized pulses.
/// * `key_repeat` - Repeat reporting by the source.
/// * `modifier_sides` - Independent left and right modifiers.
/// * `confirmed_focus` - Support for explicit terminal focus reports.
/// * `committed_text` - Terminal character input.
/// * `bracketed_paste` - Paste boundaries reported by the terminal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputCapabilities {
  /// Whether physical key releases are reported.
  pub real_key_release: bool,
  /// Whether physical key repeats are reported.
  pub key_repeat: bool,
  /// Whether left and right modifier keys can be distinguished.
  pub modifier_sides: bool,
  /// Whether terminal focus notifications are available.
  pub confirmed_focus: bool,
  /// Whether committed text is available.
  pub committed_text: bool,
  /// Whether bracketed paste is available.
  pub bracketed_paste: bool,
}

/// The highest pointer capability level available from the active input sources.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PointerTier {
  /// Side buttons, cell coordinates, motion, drag, and scrolling are available.
  FullWithSideButtons,
  /// Standard terminal pointer reporting is available.
  TerminalStandard,
  /// Basic pointer clicks are available.
  BasicClicks,
  /// No pointer input is available.
  #[default]
  Unavailable,
}

impl PointerTier {
  /// Return the numeric capability level, where L3 is the most capable tier.
  pub const fn level(self) -> u8 {
    match self {
      Self::FullWithSideButtons => 3,
      Self::TerminalStandard => 2,
      Self::BasicClicks => 1,
      Self::Unavailable => 0,
    }
  }
}

impl PartialOrd for PointerTier {
  fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
    Some(self.cmp(other))
  }
}

impl Ord for PointerTier {
  fn cmp(&self, other: &Self) -> Ordering {
    self.level().cmp(&other.level())
  }
}

/// Features supplied by the active pointer source.
///
/// # Fields
///
/// * `available` - Whether any pointer input is available.
/// * `cell_coordinates` - Whether positions use terminal cell coordinates.
/// * `hover_motion` - Whether pointer movement without a button is reported.
/// * `drag` - Whether pointer movement with a held button is reported.
/// * `scroll` - Whether wheel or horizontal scrolling is reported.
/// * `extra_buttons` - Whether buttons beyond left, middle, and right are reported.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PointerCapabilities {
  /// Whether any pointer input is available.
  pub available: bool,
  /// Whether positions use terminal cell coordinates.
  pub cell_coordinates: bool,
  /// Whether pointer movement without a button is reported.
  pub hover_motion: bool,
  /// Whether pointer movement with a held button is reported.
  pub drag: bool,
  /// Whether wheel or horizontal scrolling is reported.
  pub scroll: bool,
  /// Whether buttons beyond left, middle, and right are reported.
  pub extra_buttons: bool,
}

/// A snapshot of the physical source and the associated terminal capabilities.
///
/// # Fields
///
/// * `active_backend` - The owner of physical transitions.
/// * `capabilities` - The combined feature set.
/// * `generation` - The identity of the current physical input stream.
/// * `global_hook_enabled` - Whether the optional hook is enabled.
/// * `global_hook_observed` - Whether the hook has delivered a mapped key.
/// * `fallback_reason` - Diagnostics for reduced capabilities.
/// * `pointer_tier` - The selected pointer fallback level.
/// * `pointer_capabilities` - The pointer features currently available.
///
/// # Examples
///
/// ```rust
/// use tg_core_input::{InputBackendKind, InputBackendStatus};
/// let status = InputBackendStatus::default();
/// assert_eq!(status.active_backend, InputBackendKind::Mock);
/// assert!(!status.global_hook_observed && !status.capabilities.real_key_release);
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InputBackendStatus {
  /// The backend currently used for physical key transitions.
  pub active_backend: InputBackendKind,
  /// Capabilities available from the currently active input sources.
  pub capabilities: InputCapabilities,
  /// A monotonically increasing backend transition counter.
  pub generation: u64,
  /// Whether the optional global hook is enabled for this session.
  pub global_hook_enabled: bool,
  /// Whether the global hook produced a valid key event.
  pub global_hook_observed: bool,
  /// A diagnostic explanation when a preferred backend was skipped.
  pub fallback_reason: Option<String>,
  /// The selected pointer fallback level.
  pub pointer_tier: PointerTier,
  /// Features currently supplied by pointer input.
  pub pointer_capabilities: PointerCapabilities,
}

/// A value event transported from input capture into the pure input state machine.
///
/// # Examples
///
/// ```rust
/// use tg_core_input::{CapturedInputEvent, Key, KeyEvent, KeyEventKind};
/// let key = KeyEvent { key: Key::Esc, kind: KeyEventKind::Press };
/// assert_eq!(CapturedInputEvent::Key(key).clone(), CapturedInputEvent::Key(key));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CapturedInputEvent {
  /// A physical key transition.
  Key(KeyEvent),
  /// Text committed by the terminal or paste protocol.
  Text(String),
  /// A terminal system event.
  System(SystemEvent),
  /// The initial profile or a status update. A new generation closes the previous stream.
  BackendChanged(InputBackendStatus),
  /// Terminal activity that confirms input focus independently of a global hook.
  TerminalActivity,
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn terminal_key_event_can_be_constructed() {
    let event = SystemEvent::TerminalKey(TerminalKeyEvent {
      code: TerminalKeyCode::Char('我'),
      ctrl: false,
      shift: false,
    });

    assert_eq!(
      event,
      SystemEvent::TerminalKey(TerminalKeyEvent {
        code: TerminalKeyCode::Char('我'),
        ctrl: false,
        shift: false,
      })
    );
  }

  #[test]
  fn pointer_tiers_compare_by_capability_level() {
    assert!(PointerTier::FullWithSideButtons > PointerTier::TerminalStandard);
    assert!(PointerTier::TerminalStandard > PointerTier::BasicClicks);
    assert!(PointerTier::BasicClicks > PointerTier::Unavailable);
    assert_eq!(PointerTier::Unavailable.level(), 0);
  }
}
