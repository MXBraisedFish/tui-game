//! Verify official Tetris event handling through an independent Lua session.
//!
//! Run `cargo run -p tg-service-lua --example lua_official_tetris_smoke --locked`.
//! Require the repository's official Tetris package and a writable temporary directory.
//! No interactive terminal, keyboard device, or external tool is required.

use std::{
  fs,
  path::{Path, PathBuf},
  time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tg_service_async::{AsyncRuntime, TaskStatusEvent};
use tg_service_canvas::CanvasService;
use tg_service_file::FileEvent;
use tg_service_layout::{LayoutService, Size};
use tg_service_log::LogService;
use tg_service_lua::{
  LuaApiConfig, LuaEventBroker, LuaEventRoute, LuaHostCommand, LuaRoutableEvent, LuaService,
  LuaSessionKind, LuaSessionSpec, LuaSessionToken, LuaTaskOperation,
};
use tg_service_package::{PackageService, PackageSource};
use tg_service_render::RenderService;

enum Event {
  File(FileEvent),
  Status,
}

impl From<FileEvent> for Event {
  fn from(event: FileEvent) -> Self {
    Self::File(event)
  }
}

impl From<TaskStatusEvent> for Event {
  fn from(_: TaskStatusEvent) -> Self {
    Self::Status
  }
}

struct Deployment(PathBuf);
impl Drop for Deployment {
  fn drop(&mut self) {
    fs::remove_dir_all(&self.0).expect("remove smoke deployment");
  }
}

fn copy_directory(source: &Path, destination: &Path) {
  fs::create_dir_all(destination).unwrap();
  for entry in fs::read_dir(source).unwrap() {
    let entry = entry.unwrap();
    let destination = destination.join(entry.file_name());
    if entry.file_type().unwrap().is_dir() {
      copy_directory(&entry.path(), &destination);
    } else {
      fs::copy(entry.path(), destination).unwrap();
    }
  }
}

pub fn main() {
  let nonce = SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .unwrap()
    .as_nanos();
  let root = Deployment(
    std::env::temp_dir().join(format!("tg-official-tetris-{}-{nonce}", std::process::id())),
  );
  let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../scripts/game/official_tetris");
  copy_directory(&package, &root.0.join("scripts/game/official_tetris"));
  for locale in ["en_us", "zh_cn"] {
    check_package(&root.0, locale);
  }
  println!(
    "official Tetris ok: package scan, English and Chinese resources, event routing, canvas replay and best-score payload"
  );
}

fn check_package(root: &Path, locale: &str) {
  let mut packages = PackageService::new();
  packages.scan_all(root, &mut LogService::new(), locale, "{value:missing_key}");
  let games = packages.games();
  let [package] = games.as_slice() else {
    panic!("expected one official game")
  };
  assert_eq!(package.source, PackageSource::Official);
  let game = package.game.as_ref().unwrap();
  let entry = packages
    .validate_for_launch(package)
    .expect("validate deployed official package");
  let mut source = fs::read_to_string(&entry).unwrap();
  source.push_str(
    r#"
    local handle = HandleEvent
    function HandleEvent(event)
      handle(event)
      if event.type ~= "i18n" then return end
      debug.assert(event.data.request_id == "i18n_001" and event.data.kind == "created")
      debug.assert(session.i18n_ready and session.phase == "stop" and session.i18n_request_id == nil)
      local expected = event.data.language_code == "zh_cn" and "最佳分数" or "High Score"
      debug.assert(i18n.get_value("ui", "right.high_score") == expected)
      debug.assert(frame.get_target_fps() == 60)
      local function action(name, state)
        handle({type="action", data={action=name, state=state}})
      end
      action("start-resume", "pressed")
      debug.assert(session.phase == "ready")
      session:update(2)
      debug.assert(session.phase == "running")
      local origin = session.x
      action("move_left", "pressed")
      debug.assert(session.move_held[-1] and session.x == origin - 1)
      action("move_left", "held")
      debug.assert(session.x == origin - 1)
      action("move_left", "released")
      debug.assert(not session.move_held[-1] and session.move_direction == 0)
      action("soft_drop", "pressed")
      debug.assert(session.soft_drop)
      action("soft_drop", "held")
      action("soft_drop", "released")
      debug.assert(not session.soft_drop)
      action("move_right", "pressed")
      handle({type="focus", data={gained=false}})
      debug.assert(session.phase == "pause" and not session.move_held[1])
      action("start-resume", "pressed")
      debug.assert(session.phase == "running")
      action("move_left", "pressed")
      action("soft_drop", "pressed")
      handle({type="overlay", data={started=true}})
      debug.assert(not session.move_held[-1] and not session.soft_drop)
      action("move_left", "pressed")
      action("soft_drop", "pressed")
      handle({type="overlay", data={started=false}})
      debug.assert(session.move_held[-1] and session.soft_drop)
      action("pause", "pressed")
      debug.assert(session.phase == "pause")
    end
    local render_phases = {"stop", "ready", "running", "pause", "end"}
    local render_index = 0
    function UpdateFrame(dt, alpha)
      render_index = render_index + 1
      session.phase = render_phases[render_index]
    end
  "#,
  );
  let original = fs::read_to_string(&entry).unwrap();
  fs::write(&entry, source).unwrap();
  let key_actions: std::collections::HashMap<_, _> = game
    .actions
    .iter()
    .map(|(name, action)| (name.clone(), action.keys.clone()))
    .collect();
  let mut session = LuaService::new()
    .create_session_with_api(
      LuaSessionSpec {
        package_id: package.mod_id.clone(),
        session_kind: LuaSessionKind::Game,
        entry_path: entry.clone(),
        fixed_delta: Duration::from_secs_f64(1.0 / 60.0),
        base_size: Size {
          width: 100,
          height: 40,
        },
        continue_data: None,
        best_data: None,
        save_game_enabled: game.save,
        save_best_enabled: game.score.as_ref().is_some_and(|score| score.enabled),
      },
      LuaApiConfig {
        key_actions: key_actions.clone(),
        key_default_actions: key_actions,
        package_target_fps: game.target_fps.map(|fps| fps as u16),
        player_fps_limit: Some(120),
        language_code: locale.into(),
        ..Default::default()
      },
    )
    .expect("official Tetris initialization");
  fs::write(entry, original).unwrap();

  let runtime = AsyncRuntime::<Event>::with_worker_count(1);
  let owner = LuaSessionToken {
    kind: LuaSessionKind::Game,
    generation: 1,
  };
  let mut broker = LuaEventBroker::new();
  broker.synchronize_sessions(Some(owner), None);
  let commands = session.take_host_commands();
  let [
    LuaHostCommand::I18nRequest {
      request_id,
      task,
      kind,
      language_code,
      callback_language_code,
      ..
    },
  ] = commands.as_slice()
  else {
    panic!("expected one i18n request")
  };
  let id = runtime
    .try_submit(task.clone())
    .expect("submit translation load");
  broker
    .register_task(
      id,
      owner,
      LuaTaskOperation::I18n {
        request_id: *request_id,
        kind: *kind,
        language_code: language_code.clone(),
        callback_language_code: callback_language_code.clone(),
      },
      LuaEventRoute::HandleEvent,
    )
    .unwrap();
  let deadline = Instant::now() + Duration::from_secs(5);
  loop {
    for event in runtime.poll_events() {
      if let Event::File(event) = event {
        broker
          .route_service_event(1, LuaRoutableEvent::File(&event))
          .unwrap();
      }
    }
    let deliveries = broker.drain_frame(owner.kind);
    if let Some(delivery) = deliveries.first() {
      assert!(matches!(
        delivery.event.data,
        tg_service_lua::LuaEventData::I18n(_)
      ));
      session
        .dispatch_event(delivery)
        .expect("official Tetris i18n and input");
      break;
    }
    assert!(
      Instant::now() < deadline,
      "official Tetris translations timed out"
    );
    std::thread::sleep(Duration::from_millis(2));
  }

  let mut layout = LayoutService::new();
  let mut canvas = CanvasService::new();
  let mut render = RenderService::new();
  session.update().unwrap();
  for width in [100, 116, 102, 120, 100] {
    let size = Size { width, height: 40 };
    layout.resize_physical(size.width, size.height);
    layout.set_developer_viewport(tg_service_layout::Rect {
      x: 0,
      y: 0,
      width,
      height: 40,
    });
    session.set_base_size(size);
    session.update_frame(Duration::ZERO, 0.0).unwrap();
    session.render().expect("render official Tetris phase");
    canvas.begin_frame(&layout);
    session
      .with_objects_mut(|objects| {
        objects.ui_mut().begin_render();
        objects.ui().prepare_canvas(&mut canvas, &layout);
      })
      .unwrap();
    session
      .replay_draw_commands(&mut render, &mut canvas)
      .expect("replay official Tetris frame");
    let viewport = canvas.group_viewport(tg_service_canvas::LayerGroupId::DEFAULT_SESSION);
    assert_eq!(
      Size {
        width: viewport.width,
        height: viewport.height
      },
      size
    );
  }
  let saved = session.save_best().unwrap().unwrap();
  assert_eq!(saved["records"]["normal_score"], 0);
  assert_eq!(saved["best_string"]["key"], "best_string.string");
  session.stop();
  assert!(!session.has_objects());
}
