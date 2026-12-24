//! Exercise scoped action matching, combo preemption, overlay masking, and focus recovery.
//!
//! Run `cargo run -p tg-service-action --example action_smoke --locked`.

use tg_core_input::{
  ActionBinding, ActionScope, InputEventType, InputTrigger, Key, KeyState, MouseButton,
  TriggerPattern, TriggerTransition,
};
use tg_service_action::{
  ActionMaskPolicy::{Opaque, Transparent},
  ActionService, ActionTransitionReason, EventEnvelope, ModifiersState,
};

fn main() {
  let ctrl = InputTrigger::Key(Key::LeftCtrl);
  let q = InputTrigger::Key(Key::Q);
  let esc = InputTrigger::Key(Key::Esc);
  let side = InputTrigger::Mouse(MouseButton::Back);

  let mut actions = ActionService::new();
  actions.set_bindings(
    ActionScope::System,
    vec![ActionBinding {
      pattern: TriggerPattern::pair(ctrl, side).unwrap(),
      action: "sys.open_back".into(),
      priority: 10,
    }],
  );
  actions.set_bindings(
    ActionScope::Page,
    vec![
      ActionBinding {
        pattern: TriggerPattern::single(q),
        action: "page.q".into(),
        priority: 0,
      },
      ActionBinding {
        pattern: TriggerPattern::pair(ctrl, q).unwrap(),
        action: "page.ctrl_q".into(),
        priority: 0,
      },
      ActionBinding {
        pattern: TriggerPattern::single(esc),
        action: "page.back".into(),
        priority: 0,
      },
    ],
  );

  // Frame 1: mixed keyboard + side-button system action and strict combo preemption.
  actions.begin_frame();
  actions.apply_transitions(&[
    TriggerTransition {
      trigger: ctrl,
      pressed: true,
    },
    TriggerTransition {
      trigger: side,
      pressed: true,
    },
    TriggerTransition {
      trigger: q,
      pressed: true,
    },
  ]);
  actions.advance_held();
  assert_eq!(
    actions
      .events()
      .iter()
      .map(|e| (e.scope, e.action.as_str(), e.state, e.event_type))
      .collect::<Vec<_>>(),
    vec![
      (
        ActionScope::System,
        "sys.open_back",
        KeyState::Pressed,
        InputEventType::Mixed
      ),
      (
        ActionScope::Page,
        "page.ctrl_q",
        KeyState::Pressed,
        InputEventType::Keyboard
      ),
    ]
  );

  // Frame 2: cross-frame Held once.
  actions.begin_frame();
  actions.advance_held();
  assert!(actions.events().iter().all(|e| e.state == KeyState::Held));
  assert_eq!(actions.events().len(), 2);

  // Frame 3: release Ctrl while Q remains held -> no phantom page.q trigger.
  actions.begin_frame();
  actions.apply_trigger(ctrl, false);
  actions.advance_held();
  assert!(!actions.is_action_active(ActionScope::Page, "page.q"));
  assert_eq!(actions.events().len(), 2);
  assert!(
    actions
      .events()
      .iter()
      .all(|e| e.state == KeyState::Released)
  );
  actions.apply_trigger(side, false);
  actions.apply_trigger(q, false);

  // Frame 4: overlay Esc dismissal must not bleed into Page.
  actions.begin_frame();
  actions.set_bindings(
    ActionScope::Overlay,
    vec![ActionBinding {
      pattern: TriggerPattern::single(esc),
      action: "modal.close".into(),
      priority: 0,
    }],
  );
  actions.apply_trigger(esc, true);
  assert!(actions.is_action_active(ActionScope::Overlay, "modal.close"));
  actions.clear_scope(ActionScope::Overlay);
  assert!(!actions.is_action_active(ActionScope::Page, "page.back"));
  actions.on_focus_lost();
  actions.on_trigger_released_while_unfocused(esc);

  actions.begin_frame();
  let page = actions.create_layer(0, Transparent);
  let toolbar = actions.create_layer(1, Transparent);
  for layer in [page, toolbar] {
    assert!(actions.set_layer_bindings(
      layer,
      vec![ActionBinding {
        pattern: TriggerPattern::single(q),
        action: "quit".into(),
        priority: 0
      }]
    ));
  }
  actions.apply_trigger(q, true);
  assert_eq!(actions.layer_events().len(), 1);
  assert_eq!(actions.layer_events()[0].layer, toolbar);
  let modal = actions.create_layer(2, Opaque);
  assert!(actions.layer_bindings(modal).unwrap().is_empty());
  assert!(actions.is_layer_masked(page) && actions.is_layer_masked(toolbar));
  assert_eq!(actions.layer_events()[1].state, KeyState::Released);
  assert!(actions.set_layer_priority(page, 3));
  assert!(!actions.is_layer_masked(page));
  assert!(!actions.is_layer_action_active(page, "quit"));
  actions.apply_trigger(q, false);
  actions.apply_trigger(q, true);
  assert!(actions.is_layer_action_active(page, "quit"));
  actions.set_layer_priority(modal, 4);
  assert!(actions.is_layer_masked(page));
  actions.remove_layer(modal);
  actions.apply_trigger(q, true);
  assert!(!actions.is_layer_action_active(page, "quit"));
  actions.apply_trigger(q, false);
  actions.apply_trigger(q, true);
  assert!(actions.is_layer_action_active(page, "quit"));

  check_action_contract();
  println!(
    "action smoke ok: combos, held transitions, overlay guards, dynamic priority, action details and pointer eligibility"
  );
}

fn check_action_contract() {
  use ActionTransitionReason::{Disabled, FocusLost, Input, LayerRemoved, Occluded, Rebound};

  let mut actions = ActionService::new();
  let high = actions.create_layer(10, Transparent);
  let left = actions.create_layer(0, Transparent);
  let right = actions.create_layer(0, Transparent);
  let key = InputTrigger::Key(Key::A);
  let global = InputTrigger::Key(Key::Fn(4));
  let click = InputTrigger::Mouse(MouseButton::Left);
  let side = InputTrigger::Mouse(MouseButton::Back);
  let binding = |trigger, name: &str| ActionBinding {
    pattern: TriggerPattern::single(trigger),
    action: name.into(),
    priority: 0,
  };
  actions.set_layer_bindings(high, vec![binding(global, "system")]);
  actions.set_layer_bindings(
    left,
    vec![
      binding(key, "left"),
      binding(click, "left_click"),
      binding(side, "back"),
      binding(global, "shadow"),
    ],
  );
  actions.set_layer_bindings(right, vec![binding(key, "right"), binding(click, "drag")]);

  actions.apply_trigger(key, true);
  assert!(actions.is_layer_action_active(right, "right"));
  actions.apply_trigger(key, false);
  assert!(actions.bump_layer_order(left));
  let modifiers = ModifiersState {
    ctrl: true,
    ..Default::default()
  };
  actions.set_modifiers(modifiers);
  actions.clear_pending_layer_events();
  actions.apply_trigger(key, true);
  let envelope = EventEnvelope::new(tg_core_input::EventSeq(1), 1, &actions.layer_events()[0]);
  assert_eq!(envelope.payload.layer, left);
  assert_eq!(envelope.payload.pattern, TriggerPattern::single(key));
  assert_eq!(envelope.payload.modifiers, modifiers);
  assert_eq!(envelope.map(|event| event.reason).payload, Input);
  actions.apply_trigger(global, true);
  assert!(actions.is_layer_action_active(high, "system"));
  assert!(!actions.is_layer_action_active(left, "shadow"));
  actions.apply_trigger(global, false);
  actions.apply_trigger(key, false);

  actions.set_layer_pointer_eligible(left, false);
  actions.apply_trigger(click, true);
  actions.apply_trigger(side, true);
  assert!(!actions.is_layer_action_active(left, "left_click"));
  assert!(actions.is_layer_action_active(left, "back"));
  assert!(actions.is_layer_action_active(right, "drag"));
  actions.set_layer_pointer_eligible(right, false);
  actions.set_layer_pointer_eligible(left, true);
  actions.apply_trigger(side, false);
  assert!(actions.is_layer_action_active(right, "drag"));
  actions.apply_trigger(click, false);
  let release = actions.layer_events().last().unwrap();
  assert_eq!(
    (release.layer, release.state, release.reason),
    (right, KeyState::Released, Input)
  );
  assert!(!actions.is_layer_action_active(left, "left_click"));

  let boundary_key = InputTrigger::Key(Key::B);
  for reason in [FocusLost, Occluded, Rebound, Disabled, LayerRemoved] {
    let layer = actions.create_layer(20, Transparent);
    actions.set_layer_bindings(layer, vec![binding(boundary_key, "temporary")]);
    actions.apply_trigger(boundary_key, true);
    actions.clear_pending_layer_events();
    match reason {
      FocusLost => actions.on_focus_lost(),
      Occluded => {
        let overlay = actions.create_layer(21, Opaque);
        actions.remove_layer(overlay);
      }
      Rebound => assert!(actions.clear_layer(layer)),
      Disabled => assert!(actions.set_layer_enabled(layer, false)),
      LayerRemoved => assert!(actions.remove_layer(layer)),
      Input => unreachable!(),
    }
    let [release] = actions.layer_events() else {
      panic!("expected one release for {reason:?}")
    };
    assert_eq!(
      (release.layer, release.state, release.reason),
      (layer, KeyState::Released, reason)
    );
    actions.remove_layer(layer);
    actions.apply_trigger(boundary_key, false);
  }
}
