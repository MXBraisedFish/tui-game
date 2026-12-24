//! Keyboard and mouse events, action bindings, and portable key tokens.
//!
//! # Examples
//!
//! ```rust
//! use tg_core_input::{canonical_key_token, parse_key_token};
//!
//! assert!(parse_key_token("a").is_some());
//! assert_eq!(canonical_key_token(" A "), Some("a".to_string()));
//! assert!(parse_key_token("unknown-key").is_none());
//! ```

mod action_map;
mod events;
mod funnel;
mod key;
mod key_token;
mod trigger;

pub use action_map::{ActionMapEntry, ActionMapTranslateError, translate_action_map};
pub use events::{
  CapturedInputEvent, FocusEvent, InputBackendKind, InputBackendStatus, InputCapabilities,
  MouseButton, MouseEvent, MouseEventKind, PointerCapabilities, PointerTier, ResizeEvent,
  ScrollDirection, SystemEvent, TerminalKeyCode, TerminalKeyEvent,
};
pub use funnel::{
  EditCommand, EventEnvelope, EventSeq, FunnelInputEvent, KeyTransition, KeyTransitionKind,
  ModifiersState, PointerEvent, Sequenced, TextInputEvent, WindowEvent,
};
pub use key::{
  InputActionEvent, InputEventType, Key, KeyBinding, KeyEvent, KeyEventKind, KeyPattern, KeyState,
  RawKeyEvent,
};
pub use key_token::{
  canonical_key_token, display_key_token, format_key_display, key_token, parse_key_token,
};
pub use trigger::{
  ActionBinding, ActionEvent, ActionLayerId, ActionMaskPolicy, ActionScope, ActionTransitionReason,
  InputTrigger, LayeredActionEvent, TriggerEdge, TriggerPattern, TriggerPatternError,
  TriggerTransition, canonical_trigger_token, display_trigger_token, format_trigger_display,
  parse_trigger_token, translate_action_bindings, trigger_token,
};
