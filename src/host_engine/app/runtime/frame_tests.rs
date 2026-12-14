//! Exercise the host selection of screen owners and scheduled Lua callbacks.

use super::*;
use crate::host_engine::services::{
  DisplayFpsLimit, GameStartOptions, LuaApiConfig, LuaSessionSpec, PackageType,
};
use crate::host_engine::services::{PackageId, PackageSource};

#[test]
fn presentation_owner_and_fixed_update_clock_survive_screensaver_and_faults() {
  let nonce = SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .unwrap()
    .as_nanos();
  let root = std::env::temp_dir().join(format!("tg-frame-host-{nonce}"));
  std::fs::create_dir_all(root.join("data/profiles")).unwrap();
  let mut services = EngineServices::for_test(root.clone());
  let mut profile = services.storage.display_settings_profile().clone();
  profile.game_list_fps = DisplayFpsLimit::Fps120;
  services
    .storage
    .write_display_settings_profile(&profile, &mut services.log)
    .unwrap();
  let mut world = RuntimeWorld::new();
  world.state.enter_runtime();
  let return_host = world
    .state
    .runtime()
    .unwrap()
    .main_host()
    .host()
    .unwrap()
    .clone();
  let make_session = |kind, init: &str, render: &str| {
    let path = root.join(if kind == LuaSessionKind::Game {
      "game.lua"
    } else {
      "saver.lua"
    });
    std::fs::write(
      &path,
      format!(
        r#"
      local updates,frames,renders,timers,edges=0,0,0,0,0
      function Init() {init} end
      function Update(dt) updates=updates+1 end
      function UpdateFrame(dt,alpha)
        frames=frames+1
        if exit_hidden then frame.set_target_fps(1) game.exit_game() end
      end
      function Render() renders=renders+1 {render} end
      function HandleEvent(event)
        if event.type == "timer" then timers=timers+1 end
        if event.type == "overlay" then
          edges=edges+1
          debug.assert(event.data.started==(edges==1))
          if verify_saver and not event.data.started then
            debug.assert(updates==600 and frames==101 and renders==0 and timers==1)
            frame.set_target_fps(11)
          end
        end
        if event.type == "resize" then frame.set_target_fps(event.data.width) end
      end
      function SaveGame() return {{updates=updates,frames=frames,renders=renders,edges=edges,timers=timers}} end
    "#
      ),
    )
    .unwrap();
    services
      .lua
      .create_session_with_api(
        LuaSessionSpec {
          package_id: "frame-test".into(),
          session_kind: kind,
          entry_path: path,
          fixed_delta: Duration::from_secs_f64(1.0 / 60.0),
          base_size: Size {
            width: 20,
            height: 8,
          },
          continue_data: None,
          best_data: None,
          save_game_enabled: kind == LuaSessionKind::Game,
          save_best_enabled: false,
        },
        LuaApiConfig {
          player_fps_limit: Some(120),
          package_target_fps: Some(60),
          ..Default::default()
        },
      )
      .unwrap()
  };
  assert_eq!(presentation_limit(&services, &world), Some(120));
  let game = make_session(LuaSessionKind::Game, "frame.set_target_fps(120)", "");
  let saver = make_session(
    LuaSessionKind::Screensaver,
    "frame.set_target_fps(10)",
    "debug.assert(false)",
  );
  let hidden_game = make_session(
    LuaSessionKind::Game,
    "frame.set_target_fps(30) timer.start(timer.create(1))",
    "",
  );
  let hidden_saver = make_session(
    LuaSessionKind::Screensaver,
    "verify_saver=true frame.set_target_fps(10) timer.start(timer.create(1))",
    "debug.assert(false)",
  );
  let replacement = make_session(
    LuaSessionKind::Game,
    "exit_hidden=true",
    "debug.assert(false)",
  );
  let game_id = PackageId::new(PackageSource::Mod, PackageType::Game, "frame_game").unwrap();
  let saver_id =
    PackageId::new(PackageSource::Mod, PackageType::Screensaver, "frame_saver").unwrap();
  let options = GameStartOptions {
    target_fps: Some(60),
    min_size: Size::default(),
    save_game_enabled: true,
    save_best_enabled: false,
  };
  services.game.start(game, game_id.clone(), options, None);
  world
    .state
    .runtime_mut()
    .unwrap()
    .set_main_host(MainHostState::Game(
      crate::host_engine::app::GameState::new(game_id.clone(), 0, 0, Some(60), return_host.clone()),
    ));
  assert_eq!(presentation_limit(&services, &world), Some(120));
  let mut broker = LuaEventBroker::new();
  let mut scheduler = FrameScheduler::default();
  let mut clocks = SessionClocks::default();
  let start = Instant::now();
  let owner = visible_script(&services, &world);
  synchronize_lua_event_sessions(&mut services, &mut broker);
  broker
    .push_owned(
      owner.unwrap(),
      0,
      LuaEventData::Resize {
        width: 1,
        height: 6,
      },
      LuaEventRoute::HandleEvent,
    )
    .unwrap();
  // Event routing uses the developer viewport for resize events.
  services.layout.resize_physical(1, 6);
  dispatch_lua_events(&mut services, &mut world, &mut broker);
  assert_eq!(presentation_limit(&services, &world), Some(1));
  // Poll more often than the fixed logic step, as the host does between presentations.
  // Include the rounding tolerance for the nanosecond representation of the 60 Hz step.
  for tick in 0..=10_001 {
    let now = start + Duration::from_millis(tick);
    if tick > 0 {
      update_lua_sessions(
        &mut services,
        &mut world,
        &mut broker,
        Duration::from_millis(1),
      );
    }
    let limit = presentation_limit(&services, &world);
    if scheduler
      .deadline(limit)
      .is_none_or(|deadline| now >= deadline)
    {
      clocks.advance(&mut services, &mut world, &mut broker, now);
      scheduler.begin(now, limit);
      render_lua_session(&mut services, &mut world, &mut broker, owner);
    }
  }
  let counts = services.game.save_game().unwrap().unwrap();
  assert_eq!(counts["updates"], 600);
  assert_eq!(counts["frames"], 11);

  broker
    .push_owned(
      owner.unwrap(),
      scheduler.frame_number(),
      LuaEventData::Resize {
        width: 120,
        height: 32,
      },
      LuaEventRoute::HandleEvent,
    )
    .unwrap();
  dispatch_lua_events(&mut services, &mut world, &mut broker);
  assert_eq!(presentation_limit(&services, &world), Some(120));
  services.screensaver.start(saver, saver_id.clone(), None);
  world.state.push_screensaver_overlay(0, 0);
  assert_eq!(presentation_limit(&services, &world), Some(10));
  let owner = visible_script(&services, &world);
  render_lua_session(&mut services, &mut world, &mut broker, owner);
  assert!(!services.screensaver.is_active());
  assert_eq!(presentation_limit(&services, &world), Some(120));
  services.game.stop();
  world.state.take_overlay_transitions();
  services
    .game
    .start(hidden_game, game_id.clone(), options, None);
  services.screensaver.start(hidden_saver, saver_id, None);
  synchronize_lua_event_sessions(&mut services, &mut broker);
  world.state.push_screensaver_overlay(40, 20);
  world.state.push_screenshot_capture_overlay();
  world.state.push_screenshot_capture_overlay();
  queue_lua_overlay_transitions(&mut services, &mut world, &mut broker, 100);
  dispatch_lua_events(&mut services, &mut world, &mut broker);
  let base = start + Duration::from_secs(11);
  for tick in 0..=10_001 {
    let now = base + Duration::from_millis(tick);
    if tick > 0 {
      let elapsed = Duration::from_millis(1);
      let time = &services.time;
      let animation = &services.animation;
      services
        .game
        .with_objects_mut(|pool| update_lua_object_pool(pool, time, animation, elapsed));
      services
        .screensaver
        .with_objects_mut(|pool| update_lua_object_pool(pool, time, animation, elapsed));
      queue_lua_object_events(&mut services, &mut broker, 100 + tick);
      dispatch_lua_events(&mut services, &mut world, &mut broker);
      update_lua_sessions(&mut services, &mut world, &mut broker, elapsed);
    }
    clocks.advance(&mut services, &mut world, &mut broker, now);
    let visible = visible_script(&services, &world);
    assert!(visible.is_none());
    render_lua_session(&mut services, &mut world, &mut broker, visible);
  }
  let counts = services.game.save_game().unwrap().unwrap();
  assert_eq!(counts["updates"], 600);
  assert_eq!(counts["frames"], 301);
  assert_eq!(counts["renders"], 0);
  assert_eq!(counts["timers"], 1);
  assert_eq!(counts["edges"], 1);
  services.layout.resize_physical(20, 10);
  manage_window_size_overlay(&services, &mut world);
  world.state.pop_overlay();
  assert_eq!(
    world.state.current_overlay_kind(),
    Some(OverlayKind::WindowSizeWarning)
  );
  assert!(world.state.take_overlay_transitions().is_empty());
  services.layout.resize_physical(80, 40);
  manage_window_size_overlay(&services, &mut world);
  queue_lua_overlay_transitions(&mut services, &mut world, &mut broker, 10102);
  dispatch_lua_events(&mut services, &mut world, &mut broker);
  assert_eq!(services.screensaver.effective_fps_limit(), Some(11));
  services.screensaver.stop();
  world.state.pop_overlay();
  queue_lua_overlay_transitions(&mut services, &mut world, &mut broker, 10103);
  dispatch_lua_events(&mut services, &mut world, &mut broker);
  let owner = visible_script(&services, &world);
  render_lua_session(&mut services, &mut world, &mut broker, owner);
  let counts = services.game.save_game().unwrap().unwrap();
  assert_eq!(counts["edges"], 2);
  assert_eq!(counts["renders"], 1);
  services.game.stop();
  world
    .state
    .runtime_mut()
    .unwrap()
    .set_main_host(MainHostState::Host(return_host));
  assert_eq!(presentation_limit(&services, &world), Some(120));
  services.game.start(replacement, game_id, options, None);
  handle_lua_queue_overflow(&mut services, &mut world, owner.unwrap());
  assert!(services.game.is_active());
  assert_eq!(services.game.effective_fps_limit(), Some(60));
  world.state.push_screenshot_capture_overlay();
  synchronize_lua_event_sessions(&mut services, &mut broker);
  clocks.advance(
    &mut services,
    &mut world,
    &mut broker,
    base + Duration::from_secs(12),
  );
  assert!(!services.game.is_active());
  assert_eq!(
    world.state.current_overlay_kind(),
    Some(OverlayKind::ScreenshotCapture)
  );
  assert!(
    world
      .state
      .runtime()
      .unwrap()
      .overlays()
      .get(OverlayKind::GameWarning)
      .is_none()
  );
  drop(services);
  std::fs::remove_dir_all(root).unwrap();
}
