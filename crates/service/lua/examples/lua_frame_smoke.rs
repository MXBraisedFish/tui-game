//! Exercise frame controls through both kinds of Lua session.
//!
//! Run `cargo run -p tg-service-lua --example lua_frame_smoke --locked`.
//! Uses a writable temporary directory and simulated presentation times.

use std::{
  fs,
  path::PathBuf,
  time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tg_service_canvas::CanvasService;
use tg_service_layout::{LayoutService, Size};
use tg_service_lua::{
  LuaApiConfig, LuaEventData, LuaRuntimeEvent, LuaService, LuaSession, LuaSessionKind,
  LuaSessionSpec,
};
use tg_service_render::RenderService;

struct Deployment(PathBuf);

impl Drop for Deployment {
  fn drop(&mut self) {
    let _ = fs::remove_dir_all(&self.0);
  }
}

fn create(
  entry: PathBuf,
  kind: LuaSessionKind,
  package: Option<u16>,
  player: Option<u16>,
) -> LuaSession {
  LuaService::new()
    .create_session_with_api(
      LuaSessionSpec {
        package_id: "frame_smoke".into(),
        session_kind: kind,
        entry_path: entry,
        fixed_delta: Duration::from_secs_f64(1.0 / 60.0),
        base_size: Size {
          width: 12,
          height: 6,
        },
        continue_data: None,
        best_data: None,
        save_game_enabled: kind == LuaSessionKind::Game,
        save_best_enabled: kind == LuaSessionKind::Game,
      },
      LuaApiConfig {
        package_target_fps: package,
        player_fps_limit: player,
        ..Default::default()
      },
    )
    .unwrap()
}

fn main() {
  let stamp = SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .unwrap()
    .as_nanos();
  let deployment =
    Deployment(std::env::temp_dir().join(format!("tg-frame-{}-{stamp}", std::process::id())));
  fs::create_dir(&deployment.0).unwrap();
  let entry = deployment.0.join("main.lua");
  fs::write(&entry, r##"
    local function expect_error(code, method, ...)
      local ok, error = debug.pcall(method, ...)
      debug.assert(not ok and string.find(error, "[" .. code .. "]", {plain=true}))
    end
    local function query() return frame.get_fps() end
    for _, method in ipairs({frame.set_target_fps, frame.reset_target_fps,
        frame.get_target_fps, frame.get_effective_fps_limit, query}) do
      expect_error("E_PHASE", method)
    end
    local package_fps, renders, updates, events, effects = nil, 0, 0, 0, 0
    function Init()
      package_fps = frame.get_target_fps()
      debug.assert(query() == 0)
      debug.assert(not debug.pcall(function() frame.get_fps = nil end))
      for _, fps in ipairs({1, 5, 10, 15, 24, 30, 60, 90, 120, 144, 165, 240}) do
        debug.assert(select("#", frame.set_target_fps(fps)) == 0)
        debug.assert(frame.get_target_fps() == fps)
      end
      for _, fps in ipairs({0, -1, 241, math.NEGATIVE_INFINITE}) do
        expect_error("E_ARG_RANGE", frame.set_target_fps, fps)
      end
      expect_error("E_ARG_VALUE", frame.set_target_fps, 0/0)
      for _, fps in ipairs({59.5, 60.0, "60", false}) do
        expect_error("E_ARG_TYPE", frame.set_target_fps, fps)
      end
      expect_error("E_ARG_TYPE", frame.set_target_fps, nil)
      expect_error("E_ARG_COUNT", frame.set_target_fps)
      expect_error("E_ARG_COUNT", frame.set_target_fps, 60, 90)
      expect_error("E_ARG_COUNT", frame.reset_target_fps, 1)
      expect_error("E_ARG_COUNT", frame.get_target_fps, 1)
      expect_error("E_ARG_COUNT", frame.get_effective_fps_limit, 1)
      expect_error("E_ARG_COUNT", frame.get_fps, 1)
      debug.assert(frame.get_target_fps() == 240)
      debug.assert(math.POSITION_INFINITY == math.POSITIVE_INFINITE and math.INFINITE == math.POSITION_INFINITY)
      frame.set_target_fps(math.POSITION_INFINITY)
      debug.assert(frame.get_target_fps() == math.POSITION_INFINITY)
      debug.assert(frame.get_effective_fps_limit() == (package_fps and 120 or math.POSITION_INFINITY))
      debug.assert(select("#", frame.reset_target_fps()) == 0)
      frame.reset_target_fps()
      debug.assert(frame.get_target_fps() == package_fps)
      frame.set_target_fps(package_fps and 240 or 10)
    end
    function HandleEvent(e)
      events = events + 1
      frame.set_target_fps(10)
      frame.set_target_fps(1)
    end
    function Update(dt)
      debug.assert(math.abs(dt - 1/60) < 0.000001)
      if events > 0 then frame.set_target_fps(1) end
      updates = updates + 1
    end
    function UpdateFrame(dt, alpha)
      debug.assert(alpha >= 0 and alpha < 1)
      debug.assert(dt == (renders == 0 and 0 or 1))
    end
    local function check_read_only_phase()
      expect_error("E_PHASE", frame.set_target_fps, 15)
      expect_error("E_PHASE", frame.reset_target_fps)
      debug.assert(frame.get_target_fps() == 15 and frame.get_effective_fps_limit() == 15)
    end
    function Render()
      renders = renders + 1
      frame.set_target_fps(15)
      draw.text(0, 0, "x")
      effect.effect(0, 0, 1, 1, {process=function(cell)
        check_read_only_phase()
        effects = effects + 1
        debug.assert(query() >= 0)
        return cell
      end})
    end
    function SaveGame()
      check_read_only_phase()
      return {updates=updates, events=events, renders=renders, effects=effects, fps=query()}
    end
    function SaveBest()
      check_read_only_phase()
      return {score=1,best_string="1"}
    end
  "##).unwrap();

  let mut game = create(entry.clone(), LuaSessionKind::Game, Some(60), Some(120));
  let mut saver = create(entry.clone(), LuaSessionKind::Screensaver, None, None);
  assert_eq!(game.effective_fps_limit(), Some(120));
  assert_eq!(saver.effective_fps_limit(), Some(10));
  let mut layout = LayoutService::new();
  layout.resize_physical(12, 6);
  let mut canvas = CanvasService::new();
  let mut render = RenderService::new();
  let start = Instant::now();
  for second in 0..=1 {
    if second == 1 {
      for sequence in 1..=60 {
        if sequence % 10 == 0 {
          game
            .handle_event(&LuaRuntimeEvent {
              sequence,
              frame: 1,
              data: LuaEventData::Resize {
                width: 12,
                height: 6,
              },
            })
            .unwrap();
        }
        game.update().unwrap();
      }
      assert_eq!(game.effective_fps_limit(), Some(1));
    }
    game.update_frame(Duration::from_secs(second), 0.0).unwrap();
    game.render().unwrap();
    canvas.begin_frame(&layout);
    game
      .with_objects_mut(|objects| {
        objects.ui_mut().begin_render();
        objects.ui().prepare_canvas(&mut canvas, &layout);
      })
      .unwrap();
    game.replay_draw_commands(&mut render, &mut canvas).unwrap();
    game.record_presented_frame(start + Duration::from_secs(second));
    assert_eq!(game.effective_fps_limit(), Some(15));
  }
  assert_eq!(
    game.save_game().unwrap().unwrap(),
    serde_json::json!({
      "updates":60,"events":6,"renders":2,"effects":2,"fps":1.0
    })
  );
  game.save_best().unwrap();
  game.reset_frame_samples();
  assert_eq!(game.save_game().unwrap().unwrap()["fps"], 0.0);
  assert_eq!(saver.effective_fps_limit(), Some(10));
  saver.stop();
  assert_eq!(game.effective_fps_limit(), Some(15));
  assert_eq!(
    create(entry, LuaSessionKind::Game, Some(60), Some(120)).effective_fps_limit(),
    Some(120)
  );
  println!("frame API ok: validation, phases, measured FPS, and game/screensaver isolation");
}
