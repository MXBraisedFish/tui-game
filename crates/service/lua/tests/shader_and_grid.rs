//! End-to-end verification for `draw.grid`, L1 `effect.run_pipeline`, and L2 compiled cell shaders.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tg_core_style::{ComposedCell, TextColor};
use tg_service_canvas::CanvasService;
use tg_service_layout::{LayoutService, Rect, Size};
use tg_service_lua::{
  LuaApiConfig, LuaPolicy, LuaService, LuaSession, LuaSessionKind, LuaSessionSpec,
};
use tg_service_render::RenderService;
use tg_service_render_pipeline::FrameCompositor;

struct TempDir(PathBuf);

impl Drop for TempDir {
  fn drop(&mut self) {
    let _ = fs::remove_dir_all(&self.0);
  }
}

fn new_temp_dir(tag: &str) -> TempDir {
  let nonce = SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .unwrap()
    .as_nanos();
  let dir = std::env::temp_dir().join(format!(
    "tg-shader-grid-{tag}-{}-{nonce}",
    std::process::id()
  ));
  fs::create_dir_all(&dir).unwrap();
  TempDir(dir)
}

fn try_start_session(
  root: &TempDir,
  name: &str,
  code: &str,
  size: Size,
) -> Result<LuaSession, tg_service_lua::LuaSessionError> {
  let dir = root.0.join(name);
  fs::create_dir_all(&dir).unwrap();
  let entry = dir.join("main.lua");
  let script = format!(
    "function HandleEvent(_) end\nfunction Update(_) end\nfunction UpdateFrame(_, _) end\n{code}"
  );
  fs::write(&entry, script).unwrap();
  LuaService::with_policy(LuaPolicy::balanced()).create_session_with_api(
    LuaSessionSpec {
      package_id: format!("test:{name}"),
      session_kind: LuaSessionKind::Game,
      entry_path: entry,
      fixed_delta: Duration::from_secs_f64(1.0 / 60.0),
      base_size: size,
      continue_data: None,
      best_data: None,
      save_game_enabled: false,
      save_best_enabled: false,
    },
    LuaApiConfig::default(),
  )
}

fn start_session(root: &TempDir, name: &str, code: &str, size: Size) -> LuaSession {
  try_start_session(root, name, code, size).expect("load test session")
}

fn render_once(session: &mut LuaSession, width: u16, height: u16) -> tg_core_style::ComposedFrame {
  let mut layout = LayoutService::new();
  layout.resize_physical(width, height);
  layout.set_developer_viewport(Rect {
    x: 0,
    y: 0,
    width,
    height,
  });
  let mut canvas = CanvasService::new();
  let mut render = RenderService::new();
  session.render().expect("Render succeeds");
  canvas.begin_frame(&layout);
  session
    .with_objects_mut(|objects| {
      objects.ui_mut().begin_render();
      objects.ui().prepare_canvas(&mut canvas, &layout);
    })
    .unwrap();
  session
    .replay_draw_commands(&mut render, &mut canvas)
    .expect("replay succeeds");
  FrameCompositor::new().compose(&canvas)
}

#[test]
fn draw_grid_matches_per_cell_draw_text_and_supports_all_entry_forms() {
  let root = new_temp_dir("grid");
  let size = Size {
    width: 16,
    height: 6,
  };
  let mut grid_session = start_session(
    &root,
    "grid",
    r##"
    function Init() end
    function Render()
      draw.grid(1, 1, {
        "ABCD",
        { 0, 1, "1", "#5ea2ff", "#10141c", true },
        { x = 2, y = 1, text = "X", fg = "#ff6060", bg = "#201018", italic = true },
      }, { fg = "#d0d0d0", bg = "#080c12" })
    end
    "##,
    size,
  );
  let mut text_session = start_session(
    &root,
    "text",
    r##"
    function Init() end
    function Render()
      draw.text(1, 1, "ABCD", { fg = "#d0d0d0", bg = "#080c12" })
      draw.text(1, 2, "1", { fg = "#5ea2ff", bg = "#10141c", bold = true })
      draw.text(3, 2, "X", { fg = "#ff6060", bg = "#201018", italic = true })
    end
    "##,
    size,
  );

  let grid_frame = render_once(&mut grid_session, 16, 6);
  let text_frame = render_once(&mut text_session, 16, 6);
  assert_eq!(grid_frame, text_frame);
}

#[test]
fn l1_native_and_l2_compiled_shaders_match_and_run_large_128x128_under_balanced_policy() {
  let root = new_temp_dir("shaders");
  let size = Size {
    width: 128,
    height: 128,
  };
  let row = "#".repeat(128);

  let l1_code = format!(
    r##"
    local ROW = "{row}"
    function Init() end
    function Render()
      for y = 0, 127 do
        draw.text(0, y, ROW, {{ fg = "rgb(60,90,120)", bg = "rgb(10,12,16)" }})
      end
      effect.run_pipeline(0, 0, 128, 128, {{
        scope = effect.CANVAS,
        pattern = "radial",
        cx = 64,
        cy = 64,
        radius = 64,
        tint_fg = "rgb(255,220,120)",
        tint_bg = "rgb(40,28,12)",
        intensity = 1.0,
        inner_bold = 0.55,
        outer_dim = 0.15,
      }})
    end
    "##
  );

  let l2_code = format!(
    r##"
    local ROW = "{row}"
    local SHADER = nil
    function Init()
      SHADER = effect.compile_shader([[
        dx = rx - u.cx;
        dy = ry - u.cy;
        t = clamp01(1.0 - sqrt(dx * dx + dy * dy) / u.radius);
        fg_r = lerp(fg_r, 255.0, t);
        fg_g = lerp(fg_g, 220.0, t);
        fg_b = lerp(fg_b, 120.0, t);
        bg_r = lerp(bg_r, 40.0, t);
        bg_g = lerp(bg_g, 28.0, t);
        bg_b = lerp(bg_b, 12.0, t);
        bold = t >= 0.55;
        dim = (1.0 - bold) * (t <= 0.15);
      ]])
    end
    function Render()
      for y = 0, 127 do
        draw.text(0, y, ROW, {{ fg = "rgb(60,90,120)", bg = "rgb(10,12,16)" }})
      end
      effect.run_shader(SHADER, 0, 0, 128, 128, {{
        scope = effect.CANVAS,
        uniforms = {{ cx = 64, cy = 64, radius = 64 }},
      }})
    end
    "##
  );

  let mut s1 = start_session(&root, "l1_128", &l1_code, size);
  let mut s2 = start_session(&root, "l2_128", &l2_code, size);

  let f1 = render_once(&mut s1, 128, 128);
  let f2 = render_once(&mut s2, 128, 128);

  assert_eq!(f1, f2);
  let center = f1.get(64, 64).unwrap();
  let ComposedCell::Text(cell) = center else {
    panic!("expected styled center cell");
  };
  assert_eq!(
    cell.style.foreground,
    Some(TextColor::Rgb {
      r: 255,
      g: 220,
      b: 120,
    })
  );
  assert!(cell.style.bold);
  assert!(!cell.style.dim);

  let corner = f1.get(0, 0).unwrap();
  let ComposedCell::Text(edge) = corner else {
    panic!("expected styled corner cell");
  };
  assert!(!edge.style.bold);
  assert!(edge.style.dim);
}

#[test]
fn compiled_shader_lifecycle_and_error_guards() {
  let root = new_temp_dir("shader_errors");
  let size = Size {
    width: 16,
    height: 8,
  };
  let mut ok_session = start_session(
    &root,
    "lifecycle_ok",
    r##"
    function Init()
      local id = effect.compile_shader("fg_r = 255; fg_g = 0; fg_b = 0;")
      debug.assert(type(id) == "string")
      debug.assert(effect.delete_shader(id) == true)
    end
    function Render() end
    "##,
    size,
  );
  let _ = render_once(&mut ok_session, 16, 8);

  let err_readonly = try_start_session(
    &root,
    "err_readonly",
    r##"
    function Init()
      effect.compile_shader("rx = 1;")
    end
    function Render() end
    "##,
    size,
  )
  .err()
  .expect("writing read-only input must fail");
  assert!(err_readonly.message.contains("read-only"));

  let err_deleted = try_start_session(
    &root,
    "err_deleted",
    r##"
    function Init()
      local id = effect.compile_shader("fg_r = 255;")
      effect.delete_shader(id)
      effect.delete_shader(id)
    end
    function Render() end
    "##,
    size,
  )
  .err()
  .expect("deleting missing shader must fail");
  assert!(err_deleted.message.contains("does not exist"));

  let err_run_missing = try_start_session(
    &root,
    "err_run_missing",
    r##"
    function Init()
      effect.run_shader("shader_999", 0, 0, 4, 4)
    end
    function Render() end
    "##,
    size,
  )
  .err()
  .expect("running missing shader must fail");
  assert!(err_run_missing.message.contains("does not exist"));
}
