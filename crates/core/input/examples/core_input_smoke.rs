//! Run with `cargo run -p tg-core-input --example core_input_smoke --locked`.
//! Independent input smoke entry exercising the public API and checking its results.

use tg_core_input::{
  ActionMapEntry, EventSeq, FunnelInputEvent, InputBackendKind, InputTrigger, Key, KeyPattern,
  KeyTransition, KeyTransitionKind, ModifiersState, MouseButton, PointerCapabilities, PointerTier,
  Sequenced, TriggerPattern, TriggerTransition, key_token, parse_key_token,
  translate_action_bindings, translate_action_map,
};

fn main() {
  assert_eq!(parse_key_token(&key_token(Key::A)), Some(Key::A));
  let entries = [ActionMapEntry {
    action: "jump".to_string(),
    description: "Jump".to_string(),
    keys: vec![vec!["space".to_string()]],
    priority: 0,
  }];
  let bindings = translate_action_map(&entries).expect("valid action map");
  assert_eq!(bindings[0].pattern, KeyPattern::Single(Key::Space));
  let mixed = TriggerPattern::pair(
    InputTrigger::Key(Key::LeftCtrl),
    InputTrigger::Mouse(MouseButton::Back),
  )
  .expect("distinct triggers");
  assert_eq!(mixed.device_kind(), tg_core_input::InputEventType::Mixed);
  let translated = translate_action_bindings(&[ActionMapEntry {
    action: "previous".into(),
    description: "Previous".into(),
    keys: vec![vec!["left_ctrl".into(), "mouse4".into()]],
    priority: 1,
  }])
  .expect("valid mixed action binding");
  assert_eq!(translated[0].pattern, mixed);
  let event = Sequenced {
    seq: EventSeq(1),
    event: FunnelInputEvent::Key(KeyTransition {
      key: Key::LeftCtrl,
      kind: KeyTransitionKind::Press,
      modifiers: ModifiersState::default(),
      source: InputBackendKind::TerminalNative,
      synthetic: false,
    }),
  };
  let transition = TriggerTransition {
    trigger: InputTrigger::Mouse(MouseButton::Back),
    pressed: true,
  };
  assert!(transition.pressed);
  assert_eq!(event.seq, EventSeq(1));
  assert_eq!(PointerTier::Unavailable, PointerTier::default());
  assert!(!PointerCapabilities::default().available);
  println!("input ok: {bindings:?}");
}
