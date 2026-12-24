//! Pure device-independent input state machine and ordered per-frame event stream.
//!
//! [`InputService`] ingests sequenced [`FunnelInputEvent`] streams, maintains keyboard, pointer,
//! modifier, window, focus, and text-track state, and emits [`InputFrameEvent`] sequences along
//! with [`TriggerEdge`] routing snapshots and [`TriggerTransition`] edges for action resolution
//! without owning devices or action maps.
//!
//! # Examples
//!
//! ```rust
//! use tg_service_input::{
//!   EventSeq, FunnelInputEvent, InputBackendKind, InputService, Key, KeyTransition,
//!   KeyTransitionKind, ModifiersState, Sequenced,
//! };
//!
//! let mut input = InputService::new();
//! input.begin_frame();
//! input.push_funnel_event(Sequenced {
//!   seq: EventSeq(1),
//!   event: FunnelInputEvent::Key(KeyTransition {
//!     key: Key::A,
//!     kind: KeyTransitionKind::Press,
//!     modifiers: ModifiersState::default(),
//!     source: InputBackendKind::Mock,
//!     synthetic: false,
//!   }),
//! });
//! input.poll();
//!
//! assert!(input.is_down(Key::A));
//! assert!(input.was_pressed(Key::A));
//! assert_eq!(input.trigger_transitions().len(), 1);
//! ```

mod service;

pub use service::{InputFrameEvent, InputService};
pub use tg_core_input::{
  EditCommand, EventSeq, FunnelInputEvent, InputBackendKind, InputBackendStatus, InputCapabilities,
  InputTrigger, Key, KeyState, KeyTransition, KeyTransitionKind, ModifiersState, MouseButton,
  MouseEventKind, PointerCapabilities, PointerEvent, PointerTier, ScrollDirection, Sequenced,
  TextInputEvent, TriggerEdge, TriggerTransition, WindowEvent, canonical_key_token,
  display_key_token, format_key_display, key_token, parse_key_token,
};
