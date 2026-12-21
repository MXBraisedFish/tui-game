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

#[test]
fn parent_slice_shader_reads_embedded_child_without_flattening_and_preserves_source_queries() {
  let root = new_temp_dir("parent_slice_shader_option_a");
  let size = Size {
    width: 12,
    height: 6,
  };
  let mut session = start_session(
    &root,
    "option_a",
    r##"
    local parent_id, child_sb = nil, nil
    local frame_no = 0
    function Init()
      parent_id = slice.create(8, 4)
      child_sb = widget.scrollbox.create(4, 2)
    end
    function Render()
      frame_no = frame_no + 1
      if frame_no == 2 then
        -- Verify previous completed frame kept per-source stratification:
        -- child scrollbox owns the recolored 'A'; parent owns nothing at (1, 1).
        local child_cells = effect.cells(0, 0, 4, 2, { scope = effect.SLICE, slice_id = child_sb })
        local found_child = false
        for i = 1, child_cells.n do
          local c = child_cells[i]
          if c.x == 0 and c.y == 0 then
            debug.assert(c.char == "A", { message = "child cell char should remain A, got " .. tostring(c.char) })
            debug.assert(c.fg == "rgb(255,0,0)", { message = "child cell fg should be recolored red, got " .. tostring(c.fg) })
            found_child = true
          end
        end
        debug.assert(found_child, { message = "child cell (0,0) must be present in effect.cells(SLICE, child_sb)" })

        local parent_cells = effect.cells(1, 1, 1, 1, { scope = effect.SLICE, slice_id = parent_id })
        debug.assert(parent_cells.n == 1)
        debug.assert(parent_cells[1].char == " ", { message = "parent owned source must retain scrollbox backdrop space rather than child 'A', got " .. tostring(parent_cells[1].char) })
        local parent_blank = effect.cells(0, 0, 1, 1, { scope = effect.SLICE, slice_id = parent_id })
        debug.assert(parent_blank.n == 1 and parent_blank[1].char == "")
      end

      slice.draw(parent_id, 1, 1)
      draw.text(0, 0, "A", { slice_id = child_sb, fg = "rgb(0,255,0)" })
      widget.scrollbox.draw(child_sb, 1, 1, { slice_id = parent_id })
      effect.effect(1, 1, 1, 1, {
        scope = effect.SLICE,
        slice_id = parent_id,
        process = function(cell)
          debug.assert(cell.char == "A", { message = "parent SLICE shader must read embedded child char A, got " .. tostring(cell.char) })
          return { fg = "rgb(255,0,0)" }
        end,
      })
    end
    "##,
    size,
  );

  // Frame 1: run parent SLICE shader over embedded scrollbox child.
  let frame = render_once(&mut session, size.width, size.height);
  let ComposedCell::Text(composed) = frame.get(2, 2).unwrap() else {
    panic!("expected text cell at (2, 2)");
  };
  assert_eq!(composed.text, "A");
  assert_eq!(
    composed.style.foreground,
    Some(TextColor::Rgb { r: 255, g: 0, b: 0 })
  );

  // Frame 2: runs Lua assertions verifying `effect.cells(SLICE, child_sb)` vs `effect.cells(SLICE, parent_id)`.
  let _ = render_once(&mut session, size.width, size.height);
}

#[test]
fn occluded_slice_native_and_compiled_shaders_update_source_mirror_for_effect_cells() {
  let root = new_temp_dir("occluded_slice_native_compiled_r2");
  let size = Size {
    width: 12,
    height: 6,
  };
  let mut session = start_session(
    &root,
    "occluded_r2",
    r##"
    local back_slice, front_slice, shader_id = nil, nil, nil
    local frame_no = 0
    function Init()
      back_slice = slice.create(4, 2)
      front_slice = slice.create(4, 2)
      shader_id = effect.compile_shader("fg_r = 0; fg_g = 0; fg_b = 255;")
    end
    function Render()
      frame_no = frame_no + 1
      if frame_no == 2 then
        -- Even though front_slice fully occluded back_slice on frame 1,
        -- back_slice's source mirror must reflect both L1 and L2 shader writes.
        local cells = effect.cells(0, 0, 2, 1, { scope = effect.SLICE, slice_id = back_slice })
        debug.assert(cells.n == 2, { message = "expected 2 cells from back_slice, got " .. tostring(cells.n) })
        debug.assert(cells[1].char == "L" and cells[1].fg == "rgb(255,0,0)", {
          message = "expected L1 recolored cell (0,0) = rgb(255,0,0), got " .. tostring(cells[1].char) .. "/" .. tostring(cells[1].fg),
        })
        debug.assert(cells[2].char == "C" and cells[2].fg == "rgb(0,0,255)", {
          message = "expected L2 recolored cell (1,0) = rgb(0,0,255), got " .. tostring(cells[2].char) .. "/" .. tostring(cells[2].fg),
        })
      end

      slice.draw(back_slice, 1, 1)
      draw.text(0, 0, "LC", { slice_id = back_slice, fg = "rgb(10,20,30)" })
      effect.run_pipeline(0, 0, 1, 1, {
        scope = effect.SLICE,
        slice_id = back_slice,
        tint_fg = "rgb(255,0,0)",
        intensity = 1.0,
      })
      effect.run_shader(shader_id, 1, 0, 1, 1, {
        scope = effect.SLICE,
        slice_id = back_slice,
      })

      -- Fully occlude back_slice with front_slice at the same position.
      slice.draw(front_slice, 1, 1)
      draw.text(0, 0, "XX", { slice_id = front_slice, fg = "rgb(0,255,0)" })
    end
    "##,
    size,
  );

  // Frame 1: visible composed canvas must show the occluding front_slice ("XX").
  let frame = render_once(&mut session, size.width, size.height);
  for (x, ch) in [(1, "X"), (2, "X")] {
    let ComposedCell::Text(cell) = frame.get(x, 1).unwrap() else {
      panic!("expected occluding text cell at ({x}, 1)");
    };
    assert_eq!(cell.text, ch);
    assert_eq!(
      cell.style.foreground,
      Some(TextColor::Rgb { r: 0, g: 255, b: 0 })
    );
  }

  // Frame 2: runs Lua assertions proving occluded back_slice kept L1 + L2 shader updates.
  let _ = render_once(&mut session, size.width, size.height);
}
