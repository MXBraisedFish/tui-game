//! Exercise ordered keyboard input, Lua subscriptions, and balanced focus releases.
//!
//! Run `cargo run -p tg-service-lua --example lua_input_smoke --locked`.
//! A temporary deployment supplies the script; input is injected through the public input
//! service without requiring a terminal device. Pass an optional parent deployment directory
//! after `--` to place the temporary deployment there. This does not replace physical keyboard tests.

use std::{
  fs,
  path::PathBuf,
  time::{Duration, SystemTime, UNIX_EPOCH},
};
use tg_core_input::{
  ActionBinding, ActionScope, EventSeq, FunnelInputEvent, InputBackendKind, InputTrigger, Key,
  KeyState, KeyTransition, KeyTransitionKind, ModifiersState, Sequenced, TextInputEvent,
  TriggerPattern, WindowEvent, key_token,
};
use tg_service_action::ActionService;
use tg_service_input::{InputFrameEvent, InputService};
use tg_service_layout::Size;
use tg_service_lua::{
  LuaEventBroker, LuaEventData, LuaEventRoute, LuaHostCommand, LuaService, LuaSession,
  LuaSessionKind, LuaSessionSpec, LuaSessionToken,
};

struct Deployment(PathBuf);
impl Drop for Deployment {
  fn drop(&mut self) {
    let _ = fs::remove_dir_all(&self.0);
  }
}

fn push(input: &mut InputService, seq: &mut u64, event: FunnelInputEvent) {
  *seq += 1;
  input.push_funnel_event(Sequenced {
    seq: EventSeq(*seq),
    event,
  });
}

fn key_event(key: Key, kind: KeyTransitionKind) -> FunnelInputEvent {
  FunnelInputEvent::Key(KeyTransition {
    key,
    kind,
    modifiers: ModifiersState::default(),
    source: InputBackendKind::Mock,
    synthetic: false,
  })
}

fn sync_actions(input: &InputService, actions: &mut ActionService) {
  actions.begin_frame();
  if input.backend_generation_changed_in_frame() {
    actions.on_backend_generation_changed();
  }
  if input.focus_lost_in_frame() {
    actions.on_focus_lost();
  }
  for &trigger in input.unfocused_trigger_releases() {
    actions.on_trigger_released_while_unfocused(trigger);
  }
  actions.apply_transitions(input.trigger_transitions());
  actions.advance_held();
}

fn main() {
  let nonce = SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .unwrap()
    .as_nanos();
  let parent = std::env::args_os()
    .nth(1)
    .map(PathBuf::from)
    .unwrap_or_else(std::env::temp_dir);
  let root = Deployment(parent.join(format!("tg_input_lua_{}_{nonce}", std::process::id())));
  fs::create_dir_all(root.0.join("scripts")).unwrap();
  let entry = root.0.join("scripts/main.lua");
  fs::write(
    &entry,
    r#"
    local seen = {}
    function Init(ctx)
      for _, fn in ipairs({events.skip_actions, events.clear_actions}) do
        fn()
        fn()
      end
      debug.assert(keyboard.set_action_event(true))
      debug.assert(keyboard.set_key_event(true))
    end
    function HandleEvent(e)
      if e.type == "action" or e.type == "key" then
        seen[#seen+1] = e.type .. ":" .. (e.data.action or e.data.key) .. ":" .. e.data.state
      elseif e.type == "focus" then
        seen[#seen+1] = "focus:" .. tostring(e.data.gained)
      elseif e.type == "overlay" then
        debug.assert(type(e.data.started) == "boolean")
        seen[#seen+1] = "overlay:" .. tostring(e.data.started)
      elseif e.type == "resize" then
        local enabled = e.data.width ~= 1
        debug.assert(events.set_focus_release_events(enabled))
        debug.assert(events.set_focus_release_events(enabled))
        debug.assert(events.get_focus_release_events() == enabled)
      end
    end
    function SaveGame() return {seen = seen} end
    function Update(dt) end
    function UpdateFrame(dt, alpha) end
    function Render() end
  "#,
  )
  .unwrap();
  let mut session = LuaService::new()
    .create_session(LuaSessionSpec {
      package_id: "input_smoke".into(),
      session_kind: LuaSessionKind::Game,
      entry_path: entry,
      fixed_delta: Duration::from_secs_f64(1.0 / 60.0),
      base_size: Size {
        width: 80,
        height: 24,
      },
      continue_data: None,
      best_data: None,
      save_game_enabled: true,
      save_best_enabled: false,
    })
    .unwrap();
  let commands = session.take_host_commands();
  assert_eq!(commands.len(), 2);
  for method in ["events.skip_actions", "events.clear_actions"] {
    assert!(commands.iter().any(|command| matches!(command,
      LuaHostCommand::Ignored {method: found, reason: "debug mode is disabled"} if *found == method
    )));
  }
  let token = LuaSessionToken {
    kind: LuaSessionKind::Game,
    generation: 1,
  };
  let mut broker = LuaEventBroker::new();
  broker.synchronize_sessions(Some(token), None);
  let mut input = InputService::new();
  let mut actions = ActionService::new();
  let mut seq = 0u64;
  let binding = |action: &str, key, priority| ActionBinding {
    action: action.into(),
    pattern: TriggerPattern::single(InputTrigger::Key(key)),
    priority,
  };
  actions.set_bindings(
    ActionScope::Page,
    vec![binding("pause", Key::Esc, 0), binding("exit", Key::Esc, 10)],
  );
  actions.set_bindings(ActionScope::System, vec![binding("host", Key::Esc, 0)]);

  input.begin_frame();
  push(
    &mut input,
    &mut seq,
    key_event(Key::Esc, KeyTransitionKind::Press),
  );
  input.poll();
  sync_actions(&input, &mut actions);
  route(&input, &actions, &mut session, &mut broker, token, 1);
  deliver(&mut session, &mut broker);

  input.begin_frame();
  input.poll();
  sync_actions(&input, &mut actions);
  route(&input, &actions, &mut session, &mut broker, token, 2);
  deliver(&mut session, &mut broker);

  input.begin_frame();
  input.poll();
  sync_actions(&input, &mut actions);
  assert!(input.frame_events().is_empty());
  assert!(actions.events().is_empty());

  push(
    &mut input,
    &mut seq,
    FunnelInputEvent::Window(WindowEvent::FocusChanged { focused: false }),
  );
  input.poll();
  sync_actions(&input, &mut actions);
  route(&input, &actions, &mut session, &mut broker, token, 3);
  deliver(&mut session, &mut broker);
  assert_eq!(
    session.save_game().unwrap().unwrap()["seen"],
    serde_json::json!([
      "key:esc:pressed",
      "action:exit:pressed",
      "action:pause:pressed",
      "key:esc:held",
      "action:exit:held",
      "action:pause:held",
      "key:esc:released",
      "action:exit:released",
      "action:pause:released",
      "focus:false"
    ])
  );

  input.begin_frame();
  push(
    &mut input,
    &mut seq,
    FunnelInputEvent::Window(WindowEvent::FocusChanged { focused: true }),
  );
  push(
    &mut input,
    &mut seq,
    key_event(Key::Esc, KeyTransitionKind::Press),
  );
  input.poll();
  sync_actions(&input, &mut actions);
  assert_eq!(input.frame_events().len(), 1);
  assert_eq!(
    input.frame_events()[0].event,
    InputFrameEvent::Window(WindowEvent::FocusChanged { focused: true })
  );
  assert!(actions.events().is_empty());

  push(
    &mut input,
    &mut seq,
    key_event(Key::Esc, KeyTransitionKind::Release),
  );
  input.poll();
  sync_actions(&input, &mut actions);
  actions.set_bindings(
    ActionScope::Page,
    vec![
      binding("exit", Key::Esc, 10),
      binding("pause", Key::Space, 0),
    ],
  );

  input.begin_frame();
  push(
    &mut input,
    &mut seq,
    key_event(Key::Space, KeyTransitionKind::Press),
  );
  input.poll();
  sync_actions(&input, &mut actions);
  assert_eq!(
    actions
      .events()
      .iter()
      .filter(|e| e.scope == ActionScope::Page)
      .map(|e| e.action.as_str())
      .collect::<Vec<_>>(),
    ["pause"]
  );
  route(&input, &actions, &mut session, &mut broker, token, 4);
  // An undelivered press must not create an orphan release at an overlay boundary.
  assert!(session.focus_lost_input().is_empty());
  broker.clear_pending_interactive(LuaSessionKind::Game);
  deliver(&mut session, &mut broker);
  assert!(session.close_input(true, true).is_empty());
  broker
    .push_system(
      5,
      LuaEventData::Resize {
        width: 1,
        height: 24,
      },
    )
    .unwrap();
  deliver(&mut session, &mut broker);

  input.begin_frame();
  push(
    &mut input,
    &mut seq,
    key_event(Key::Space, KeyTransitionKind::Release),
  );
  push(
    &mut input,
    &mut seq,
    key_event(Key::Esc, KeyTransitionKind::Press),
  );
  input.poll();
  sync_actions(&input, &mut actions);
  route(&input, &actions, &mut session, &mut broker, token, 5);
  deliver(&mut session, &mut broker);
  let before_focus = session.save_game().unwrap().unwrap()["seen"]
    .as_array()
    .unwrap()
    .len();

  input.begin_frame();
  push(
    &mut input,
    &mut seq,
    FunnelInputEvent::Window(WindowEvent::FocusChanged { focused: false }),
  );
  input.poll();
  sync_actions(&input, &mut actions);
  route(&input, &actions, &mut session, &mut broker, token, 6);
  deliver(&mut session, &mut broker);
  let saved = session.save_game().unwrap().unwrap();
  assert_eq!(
    &saved["seen"].as_array().unwrap()[before_focus..],
    &[serde_json::json!("focus:false")]
  );

  input.begin_frame();
  push(
    &mut input,
    &mut seq,
    FunnelInputEvent::Window(WindowEvent::FocusChanged { focused: false }),
  );
  input.poll();
  sync_actions(&input, &mut actions);
  assert!(input.frame_events().is_empty());
  push(
    &mut input,
    &mut seq,
    FunnelInputEvent::Window(WindowEvent::FocusChanged { focused: true }),
  );
  push(
    &mut input,
    &mut seq,
    key_event(Key::Esc, KeyTransitionKind::Press),
  );
  input.poll();
  sync_actions(&input, &mut actions);
  assert_eq!(input.frame_events().len(), 1);
  assert_eq!(
    input.frame_events()[0].event,
    InputFrameEvent::Window(WindowEvent::FocusChanged { focused: true })
  );
  route(&input, &actions, &mut session, &mut broker, token, 7);
  deliver(&mut session, &mut broker);
  broker
    .push_system(
      8,
      LuaEventData::Resize {
        width: 80,
        height: 24,
      },
    )
    .unwrap();
  deliver(&mut session, &mut broker);

  input.begin_frame();
  push(
    &mut input,
    &mut seq,
    key_event(Key::Esc, KeyTransitionKind::Release),
  );
  push(
    &mut input,
    &mut seq,
    key_event(Key::Esc, KeyTransitionKind::Press),
  );
  input.poll();
  sync_actions(&input, &mut actions);
  route(&input, &actions, &mut session, &mut broker, token, 8);
  deliver(&mut session, &mut broker);
  let before_focus = session.save_game().unwrap().unwrap()["seen"]
    .as_array()
    .unwrap()
    .len();

  input.begin_frame();
  push(
    &mut input,
    &mut seq,
    FunnelInputEvent::Window(WindowEvent::FocusChanged { focused: false }),
  );
  input.poll();
  sync_actions(&input, &mut actions);
  route(&input, &actions, &mut session, &mut broker, token, 9);
  deliver(&mut session, &mut broker);
  let saved = session.save_game().unwrap().unwrap();
  assert_eq!(
    &saved["seen"].as_array().unwrap()[before_focus..],
    &[
      serde_json::json!("key:esc:released"),
      serde_json::json!("action:exit:released"),
      serde_json::json!("focus:false"),
    ]
  );

  for (index, enabled) in [true, false].into_iter().enumerate() {
    let frame = 10 + index as u64 * 3;
    broker
      .push_system(
        frame,
        LuaEventData::Resize {
          width: if enabled { 80 } else { 1 },
          height: 24,
        },
      )
      .unwrap();
    deliver(&mut session, &mut broker);
    input.begin_frame();
    push(
      &mut input,
      &mut seq,
      FunnelInputEvent::Window(WindowEvent::FocusChanged { focused: true }),
    );
    push(
      &mut input,
      &mut seq,
      key_event(Key::Esc, KeyTransitionKind::Release),
    );
    push(
      &mut input,
      &mut seq,
      key_event(Key::Esc, KeyTransitionKind::Press),
    );
    input.poll();
    sync_actions(&input, &mut actions);
    route(&input, &actions, &mut session, &mut broker, token, frame);
    deliver(&mut session, &mut broker);
    let before_overlay = session.save_game().unwrap().unwrap()["seen"]
      .as_array()
      .unwrap()
      .len();
    for data in session.focus_lost_input() {
      broker
        .push_owned(token, frame + 1, data, LuaEventRoute::InputRelease)
        .unwrap();
    }
    broker.clear_pending_interactive(LuaSessionKind::Game);
    broker
      .push_system(frame + 1, LuaEventData::Overlay { started: true })
      .unwrap();
    assert!(session.focus_lost_input().is_empty());
    deliver(&mut session, &mut broker);
    let saved = session.save_game().unwrap().unwrap();
    let expected = if enabled {
      vec![
        serde_json::json!("key:esc:released"),
        serde_json::json!("action:exit:released"),
        serde_json::json!("overlay:true"),
      ]
    } else {
      vec![serde_json::json!("overlay:true")]
    };
    assert_eq!(
      &saved["seen"].as_array().unwrap()[before_overlay..],
      expected.as_slice()
    );
    input.begin_frame();
    input.poll();
    sync_actions(&input, &mut actions);
    broker
      .push_system(frame + 2, LuaEventData::Overlay { started: false })
      .unwrap();
    deliver(&mut session, &mut broker);
    let saved = session.save_game().unwrap().unwrap();
    assert_eq!(
      saved["seen"].as_array().unwrap().last().unwrap(),
      "overlay:false"
    );
    assert_eq!(
      saved["seen"].as_array().unwrap().len(),
      before_overlay + expected.len() + 1
    );
    input.begin_frame();
    input.poll();
    sync_actions(&input, &mut actions);
    assert!(input.frame_events().is_empty());
    assert!(actions.events().is_empty());
  }
  println!(
    "Lua input ok: shared bindings, idempotent subscriptions, optional focus and overlay releases, fresh input after recovery"
  );
}

/// Queue keyboard and page action transitions under the current session subscriptions.
///
/// # Arguments
///
/// * `input` - The pure physical input state machine.
/// * `actions` - The scoped action resolver synced from `input`.
/// * `session` - The script receiving game input.
/// * `broker` - The bounded session event queue.
/// * `token` - The owner of this input batch.
/// * `frame` - The host frame capturing the transitions.
fn route(
  input: &InputService,
  actions: &ActionService,
  session: &mut LuaSession,
  broker: &mut LuaEventBroker,
  token: LuaSessionToken,
  frame: u64,
) {
  let mut pending_page_actions: std::collections::VecDeque<_> = actions
    .events()
    .iter()
    .filter(|event| event.scope == ActionScope::Page)
    .cloned()
    .collect();

  let push_input = |data: LuaEventData, session: &LuaSession, broker: &mut LuaEventBroker| {
    if let Some(generation) = session.input_generation(&data) {
      broker
        .push_owned(token, frame, data, LuaEventRoute::Input { generation })
        .unwrap();
    }
  };

  for sequenced in input.frame_events() {
    match &sequenced.event {
      InputFrameEvent::Text(TextInputEvent::Commit { text, .. }) => {
        push_input(LuaEventData::Input { text: text.clone() }, session, broker);
      }
      InputFrameEvent::Key { key, state, .. } => {
        push_input(
          LuaEventData::Key {
            key: key_token(*key),
            state: (*state).into(),
          },
          session,
          broker,
        );
      }
      InputFrameEvent::Window(WindowEvent::FocusChanged { focused }) => {
        if !focused {
          while let Some(action) = pending_page_actions.front() {
            if action.state != KeyState::Released {
              break;
            }
            let action = pending_page_actions.pop_front().unwrap();
            push_input(
              LuaEventData::Action {
                action: action.action,
                state: action.state.into(),
              },
              session,
              broker,
            );
          }
          for data in session.focus_lost_input() {
            broker
              .push_owned(token, frame, data, LuaEventRoute::InputRelease)
              .unwrap();
          }
          broker.clear_pending_interactive(LuaSessionKind::Game);
        }
        broker
          .push_system(frame, LuaEventData::Focus { gained: *focused })
          .unwrap();
      }
      InputFrameEvent::Text(TextInputEvent::Edit(_))
      | InputFrameEvent::Pointer(_)
      | InputFrameEvent::Window(WindowEvent::Resized { .. } | WindowEvent::BackendChanged(_)) => {}
    }
  }

  for action in pending_page_actions {
    push_input(
      LuaEventData::Action {
        action: action.action,
        state: action.state.into(),
      },
      session,
      broker,
    );
  }
}

fn deliver(session: &mut LuaSession, broker: &mut LuaEventBroker) {
  for delivery in broker.drain_frame(LuaSessionKind::Game) {
    session.dispatch_event(&delivery).unwrap();
  }
}
