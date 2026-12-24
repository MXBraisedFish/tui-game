//! Exercise scoped action matching, combo preemption, overlay masking, and focus recovery.
//!
//! Run `cargo run -p tg-service-action --example action_smoke --locked`.

use tg_core_input::{
  ActionBinding, ActionScope, InputEventType, InputTrigger, Key, KeyState, MouseButton,
  TriggerPattern, TriggerTransition,
};
use tg_service_action::ActionService;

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

  println!(
    "action smoke ok: mixed key/side-button combo, held once, anti-phantom release, overlay guard"
  );
}
