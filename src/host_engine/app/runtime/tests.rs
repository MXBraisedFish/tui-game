//! Runtime event loop, exception display, hotkey, and Lua session unit tests.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{
  DisplayOrderMode, EditCommand, EngineEvent, EngineServices, FunnelTextInputEvent, OverlayKind,
  RandomSeed, RuntimeWorld, ScreensaverOverlayUi, WindowEvent, cursor_when_terminal_focused,
  defer_script_actions, format_lua_fault_message, has_pressed_action, input_method_policy,
  queue_lua_overlay_transitions, replace_lua_resize_size, run_exception, select_screensaver,
  sequential_screensaver_index, toggle_screensaver,
};
use crate::host_engine::services::{
  EventSeq, FunnelInputEvent, InputActionEvent, InputBackendKind, InputEventType, KeyState,
  KeyTransition, KeyTransitionKind, LuaErrorStage, LuaEventBroker, LuaEventData, LuaExecutionStats,
  LuaSessionDiagnostics, LuaSessionError, LuaSessionKind, LuaSessionToken, ModifiersState,
  MouseEvent, MouseEventKind, Rect, Sequenced,
};

#[test]
fn captured_escape_reaches_exception_page_and_shutdown_returns_the_reader() {
  use crate::host_engine::{core::ExitState, shutdown};
  use tg_service_input_capture::CaptureReport;
  use tg_service_terminal::{
    KeyboardEnhancementStatus, TerminalEvent, TerminalKeyCode as Code, TerminalKeyEventKind,
    TerminalRawKeyEvent,
  };
  let root = std::env::temp_dir().join(format!(
    "tg-capture-{}-{}",
    std::process::id(),
    SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos()
  ));
  std::fs::create_dir(&root).unwrap();
  let mut services = EngineServices::for_test(root.clone());
  let reader = services.terminal.take_event_reader().unwrap();
  let mut escape = Some(CaptureReport::Terminal(TerminalEvent::Key(
    TerminalRawKeyEvent {
      code: Code::Esc,
      kind: TerminalKeyEventKind::Press,
      modifiers: Default::default(),
      keypad: false,
      caps_lock: false,
      num_lock: false,
    },
  )));
  assert!(services.input_capture.start_with_source(
    &mut services.async_runtime,
    KeyboardEnhancementStatus::Unsupported,
    false,
    move |timeout| {
      let _reader = &reader;
      if escape.is_none() {
        std::thread::sleep(timeout);
      }
      Ok(escape.take())
    }
  ));
  assert!(services.terminal.take_event_reader().is_none());
  let mut world = RuntimeWorld::new();
  let start = std::time::Instant::now();
  run_exception(&mut services, &mut world);
  assert!(start.elapsed() < Duration::from_secs(3));
  assert!(world.state.is_shutdown());
  assert!(services.input.was_pressed(tg_service_input::Key::Esc));
  assert_eq!(
    services.input.backend_status(),
    &services.input_capture.backend_status()
  );
  assert!(shutdown::close(&mut services, world, ExitState::new()).unwrap());
  assert!(services.terminal.take_event_reader().is_some());
  drop(services);
  std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn exception_page_accepts_terminal_escape_and_times_out_without_input() {
  use std::time::Instant;

  let root = std::env::temp_dir().join(format!(
    "tg-exception-page-{}-{}",
    std::process::id(),
    SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos(),
  ));
  std::fs::create_dir(&root).unwrap();
  let mut services = EngineServices::for_test(root.clone());
  services
    .async_runtime
    .task_emitter()
    .emit(EngineEvent::Task(
      tg_service_async::TaskStatusEvent::Finished {
        id: tg_service_async::TaskId(7),
      },
    ));
  services.input.push_funnel_event(Sequenced {
    seq: EventSeq(1),
    event: FunnelInputEvent::Text(FunnelTextInputEvent::Edit(EditCommand::Escape)),
  });

  let mut world = RuntimeWorld::new();
  let start = Instant::now();
  run_exception(&mut services, &mut world);
  assert!(world.state.is_shutdown());
  assert!(start.elapsed() < Duration::from_secs(3));
  let buffered = services.frame_events.drain_background();
  assert!(matches!(
    buffered.as_slice(),
    [Sequenced {
      seq,
      event: EngineEvent::Task(_)
    }] if seq.0 > 0
  ));

  let mut world = RuntimeWorld::new();
  let start = Instant::now();
  run_exception(&mut services, &mut world);
  assert!(world.state.is_shutdown());
  assert!(start.elapsed() >= Duration::from_secs(3));

  drop(services);
  std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn overlay_stack_preserves_game_edges_without_live_saver() {
  let root = std::env::temp_dir().join(format!(
    "tg-overlay-test-{}-{}",
    std::process::id(),
    SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos()
  ));
  std::fs::create_dir(&root).unwrap();
  let mut services = EngineServices::for_test(root.clone());
  let mut world = RuntimeWorld::new();
  world.state.enter_runtime();
  let mut broker = LuaEventBroker::new();
  broker.synchronize_sessions(
    Some(LuaSessionToken {
      kind: LuaSessionKind::Game,
      generation: 1,
    }),
    Some(LuaSessionToken {
      kind: LuaSessionKind::Screensaver,
      generation: 1,
    }),
  );

  world.state.push_screensaver_overlay(0, 0);
  world.state.push_window_size_overlay(100, 30);
  world.state.push_window_size_overlay(110, 30);
  world
    .state
    .remove_overlay_kind(OverlayKind::WindowSizeWarning);
  world.state.remove_overlay_kind(OverlayKind::Screensaver);
  world.state.push_screensaver_overlay(0, 0);
  world.state.pop_overlay();
  queue_lua_overlay_transitions(&mut services, &mut world, &mut broker, 42);
  queue_lua_overlay_transitions(&mut services, &mut world, &mut broker, 43);

  let game = broker.drain_frame(LuaSessionKind::Game);
  assert_eq!(game.len(), 4);
  assert!(
    game
      .windows(2)
      .all(|pair| pair[0].event.sequence < pair[1].event.sequence)
  );
  for (delivery, started) in game.iter().zip([true, false, true, false]) {
    assert_eq!(delivery.event.frame, 42);
    assert_eq!(delivery.event.data, LuaEventData::Overlay { started });
  }
  assert!(broker.drain_frame(LuaSessionKind::Screensaver).is_empty());
  assert!(broker.drain_frame(LuaSessionKind::Game).is_empty());
  drop(services);
  std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn skipping_actions_defers_both_tap_edges_but_keeps_keys_and_closing_releases() {
  use crate::host_engine::services::{LuaActionState, LuaEventRoute};
  let game = LuaSessionToken {
    kind: LuaSessionKind::Game,
    generation: 1,
  };
  let mut broker = LuaEventBroker::new();
  broker.synchronize_sessions(Some(game), None);
  for state in [LuaActionState::Pressed, LuaActionState::Released] {
    broker
      .push_owned(
        game,
        1,
        LuaEventData::Action {
          action: "tap".into(),
          state,
        },
        LuaEventRoute::Input { generation: 0 },
      )
      .unwrap();
  }
  broker
    .push_owned(
      game,
      1,
      LuaEventData::Key {
        key: "esc".into(),
        state: LuaActionState::Pressed,
      },
      LuaEventRoute::Input { generation: 0 },
    )
    .unwrap();
  broker
    .push_owned(
      game,
      1,
      LuaEventData::Action {
        action: "old".into(),
        state: LuaActionState::Released,
      },
      LuaEventRoute::InputRelease,
    )
    .unwrap();
  broker
    .push_owned(
      game,
      1,
      LuaEventData::Input {
        text: "submitted".into(),
      },
      LuaEventRoute::Input { generation: 0 },
    )
    .unwrap();
  let batch = broker.drain_frame(LuaSessionKind::Game).into();
  let remaining = defer_script_actions(&mut broker, LuaSessionKind::Game, batch);
  assert_eq!(remaining.len(), 3);
  assert!(matches!(remaining[0].event.data, LuaEventData::Key { .. }));
  assert_eq!(remaining[1].route, LuaEventRoute::InputRelease);
  assert!(matches!(
    remaining[2].event.data,
    LuaEventData::Input { .. }
  ));
  let next = broker.drain_frame(LuaSessionKind::Game);
  assert_eq!(next.len(), 2);
  assert!(matches!(
    next[0].event.data,
    LuaEventData::Action {
      state: LuaActionState::Pressed,
      ..
    }
  ));
  assert!(matches!(
    next[1].event.data,
    LuaEventData::Action {
      state: LuaActionState::Released,
      ..
    }
  ));
}

#[test]
fn input_method_stays_free_through_unconfirmed_boot_and_focus_loss() {
  use crate::host_engine::services::{ImPolicy, InputService, Key};
  let mut input = InputService::new();
  assert_eq!(input_method_policy(&input, false, false), ImPolicy::Free);
  input.begin_frame();
  input.push_funnel_event(Sequenced {
    seq: EventSeq(1),
    event: FunnelInputEvent::Key(KeyTransition {
      key: Key::A,
      kind: KeyTransitionKind::Press,
      modifiers: ModifiersState::default(),
      source: InputBackendKind::Mock,
      synthetic: false,
    }),
  });
  input.poll();
  assert_eq!(input_method_policy(&input, false, false), ImPolicy::Free);
  input.push_funnel_event(Sequenced {
    seq: EventSeq(2),
    event: FunnelInputEvent::Window(WindowEvent::FocusChanged { focused: false }),
  });
  input.poll();
  input.clear();
  input.begin_frame();
  assert_eq!(input_method_policy(&input, false, false), ImPolicy::Free);
  input.push_funnel_event(Sequenced {
    seq: EventSeq(3),
    event: FunnelInputEvent::Window(WindowEvent::FocusChanged { focused: true }),
  });
  input.poll();
  assert_eq!(
    input_method_policy(&input, false, false),
    ImPolicy::ForceAscii
  );
  assert_eq!(input_method_policy(&input, true, false), ImPolicy::Free);
  assert_eq!(input_method_policy(&input, false, true), ImPolicy::Free);
  input.push_funnel_event(Sequenced {
    seq: EventSeq(4),
    event: FunnelInputEvent::Window(WindowEvent::FocusChanged { focused: false }),
  });
  input.poll();
  assert_eq!(input_method_policy(&input, false, false), ImPolicy::Free);
}

#[test]
fn terminal_focus_gates_final_input_cursor() {
  assert_eq!(
    cursor_when_terminal_focused(Some((4, 7)), true),
    Some((4, 7))
  );
  assert_eq!(cursor_when_terminal_focused(Some((4, 7)), false), None);
  assert_eq!(cursor_when_terminal_focused(None, true), None);
}

#[test]
fn lua_fault_log_does_not_append_stale_successful_callback_stats() {
  let error = LuaSessionError {
    package_id: "test_package".to_string(),
    session_kind: LuaSessionKind::Game,
    stage: LuaErrorStage::ExecutionLimit,
    callback: Some("Render"),
    message: "instructions execution limit exceeded: elapsed_ms=15.000; time_limit_ms=75.000; instructions=201000; instruction_limit=200000".to_string(),
    diagnostic_commands: Vec::new(),
  };
  let diagnostics = LuaSessionDiagnostics {
    entry_path: PathBuf::from("scripts/main.lua"),
    stats: LuaExecutionStats {
      instructions: 0,
      elapsed: Duration::ZERO,
      memory_bytes: 1,
    },
    memory_bytes: 97_617,
  };

  let message = format_lua_fault_message(&error, Some(&diagnostics));
  assert!(message.contains("instructions=201000; instruction_limit=200000"));
  assert!(message.contains("memory_bytes=97617"));
  assert!(!message.contains("instructions=0"));
  assert!(!message.contains("elapsed_ms=0"));
}

#[test]
fn screensaver_sequence_handles_empty_and_changed_enabled_lists() {
  assert_eq!(sequential_screensaver_index(8, 0), None);
  assert_eq!(sequential_screensaver_index(8, 5), Some(3));
  assert_eq!(sequential_screensaver_index(5, 5), Some(0));
}

#[test]
fn host_hotkeys_are_matched_by_semantic_action() {
  let events = vec![InputActionEvent {
    event_type: InputEventType::Keyboard,
    action: "host_key.copy_mode".to_string(),
    state: KeyState::Pressed,
  }];
  assert!(has_pressed_action(&events, "host_key.copy_mode"));
  assert!(!has_pressed_action(&events, "host_key.unknown"));
}

#[test]
fn lua_mouse_coordinates_are_clipped_and_mapped_to_the_base_viewport() {
  let mut broker = LuaEventBroker::new();
  broker.synchronize_sessions(
    Some(LuaSessionToken {
      kind: LuaSessionKind::Game,
      generation: 1,
    }),
    None,
  );
  let mut layout = tg_service_layout::LayoutService::new();
  layout.resize_physical(40, 20);
  layout.set_developer_viewport(Rect {
    x: 10,
    y: 3,
    width: 20,
    height: 10,
  });
  let mut canvas = tg_service_layer::LayerService::new();
  canvas.begin_frame(&layout);
  let mut objects = tg_service_lua::LuaObjectPool::new();
  objects.ui().prepare_canvas(&mut canvas, &layout);
  for x in [12, 9] {
    let events = objects.route_canvas_mouse(
      &canvas,
      MouseEvent {
        kind: MouseEventKind::Move,
        button: None,
        scroll: None,
        x,
        y: 7,
      },
    );
    for event in events {
      broker.push_system(1, event).unwrap();
    }
  }

  let events = broker.drain_frame(LuaSessionKind::Game);
  assert_eq!(events.len(), 1);
  assert!(matches!(
    events[0].event.data,
    LuaEventData::Mouse { x: 2, y: 4, .. }
  ));
}

#[test]
fn lua_resize_event_exposes_the_session_base_size() {
  let mut data = LuaEventData::Resize {
    width: 160,
    height: 50,
  };

  replace_lua_resize_size(
    &mut data,
    crate::host_engine::services::Size {
      width: 120,
      height: 40,
    },
  );

  assert_eq!(
    data,
    LuaEventData::Resize {
      width: 120,
      height: 40,
    }
  );
}

#[test]
fn rotation_cursor_commits_only_after_successful_init() {
  use std::fs;
  let root = std::env::temp_dir().join(format!(
    "tg-rotation-{}",
    SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos()
  ));
  let dir = root.join("data/mod/screensaver/probe");
  fs::create_dir_all(dir.join("scripts")).unwrap();
  fs::create_dir_all(root.join("data/profiles")).unwrap();
  fs::write(
    dir.join("package.json"),
    r#"{"mod_id":"probe","manifest_version":[1],"type":"screensaver","version":"1.0","version_code":1,"api_version":"1.0"}"#,
  )
  .unwrap();
  fs::write(
    dir.join("display.json"),
    r#"{"title":"Probe","description":"Test","author":"Tester"}"#,
  )
  .unwrap();
  fs::write(
    dir.join("screensaver.json"),
    r#"{"name":"Probe","entry":"main","command":"screen"}"#,
  )
  .unwrap();
  let entry = dir.join("scripts/main.lua");
  fs::write(
    &entry,
    "function Init() debug.assert(false) end function HandleEvent() end function Update() end function UpdateFrame() end function Render() end",
  )
  .unwrap();
  let mut services = EngineServices::for_test(root.clone());
  services
    .package
    .scan_all(&root, &mut services.log, "en_us", "missing");
  let mut display = services.storage.display_settings_profile().clone();
  display.screensaver_order = DisplayOrderMode::Order;
  services
    .storage
    .write_display_settings_profile(&display, &mut services.log)
    .unwrap();
  let random = services.random.create(
    &mut services.runtime_objects.random_generators,
    RandomSeed::U64(1),
  );
  let mut world = RuntimeWorld::new();
  world.state.enter_runtime();
  let mut ui = ScreensaverOverlayUi::init();
  let mut broker = LuaEventBroker::new();
  let id = select_screensaver(&mut services, random).unwrap().id;
  services
    .storage
    .update_screensaver_package_state(&id, &mut services.log, |s| {
      s.playlist_enabled = false;
      s.order = Some(0);
    })
    .unwrap();
  assert!(select_screensaver(&mut services, random).is_none());
  services
    .storage
    .update_screensaver_package_state(&id, &mut services.log, |s| s.playlist_enabled = true)
    .unwrap();
  toggle_screensaver(&mut services, &mut world, &mut ui, random, &mut broker);
  assert!(!world.lua_sessions.is_active(LuaSessionKind::Screensaver));
  assert_eq!(
    services
      .storage
      .display_settings_profile()
      .screensaver_sequence_cursor,
    0
  );
  fs::write(
    entry,
    "function Init() end function HandleEvent() end function Update() end function UpdateFrame() end function Render() end",
  )
  .unwrap();
  toggle_screensaver(&mut services, &mut world, &mut ui, random, &mut broker);
  assert!(world.lua_sessions.is_active(LuaSessionKind::Screensaver));
  assert_eq!(
    services
      .storage
      .reload_display_settings_profile(&mut services.log)
      .screensaver_sequence_cursor,
    1
  );
  drop(services);
  fs::remove_dir_all(root).unwrap();
}
