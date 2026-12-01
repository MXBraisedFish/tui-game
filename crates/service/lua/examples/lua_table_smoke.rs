//! Exercise table grid configuration, animation and drawing through an isolated Lua session.
//!
//! Run `cargo run -p tg-service-lua --example lua_table_smoke --locked` with a writable temporary
//! directory. No terminal, deployed assets, or wall-clock waits are required.

use std::{
  fs,
  path::PathBuf,
  time::{Duration, SystemTime, UNIX_EPOCH},
};

use tg_service_canvas::CanvasService;
use tg_service_layout::{LayoutService, Rect, Size};
use tg_service_lua::{LuaService, LuaSessionKind, LuaSessionSpec};
use tg_service_render::RenderService;
use tg_service_render_pipeline::FrameCompositor;

struct Deployment(PathBuf);

impl Drop for Deployment {
  fn drop(&mut self) {
    let _ = fs::remove_dir_all(&self.0);
  }
}

pub(crate) fn main() {
  let nonce = SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .unwrap()
    .as_nanos();
  let root = Deployment(
    std::env::temp_dir().join(format!("tg-widget-table-{}-{nonce}", std::process::id())),
  );
  fs::create_dir_all(root.0.join("scripts")).unwrap();
  let entry = root.0.join("scripts/main.lua");
  fs::write(&entry, r#"
    local lib = widget.table
    local function unavailable(id)
      debug.assert(not lib.exists(id))
      for _, operate in ipairs({lib.get_info, lib.delete, lib.set, function(id) lib.draw(id,0,0) end}) do
        local ok, message = debug.pcall(operate,id)
        debug.assert(not ok and string.find(message,id,{plain=true}) ~= nil)
      end
    end
    function Init(ctx)
      unavailable("table_999")
      local sparse = {{[1]="A",[3]=24},{true}}
      local widths = {[1]=7,[3]=math.POSITIVE_INFINITE}
      local first = lib.create(sparse,{max_width=widths,align={rows={[2]=align.BOTTOM}}})
      debug.assert(first=="table_001" and lib.exists(first) and lib.count()==1)
      sparse[1][3] = "changed"
      widths[1] = 2
      local info = lib.list()[1]
      debug.assert(info.content[1][2]=="" and info.content[1][3]=="24")
      debug.assert(info.content[2][1]=="true" and info.content[2][3]=="")
      debug.assert(info.max_width[1]==7 and info.max_width[2]==nil and info.max_width[3]==math.POSITIVE_INFINITE)
      debug.assert(info.align.rows[2]==align.BOTTOM and info.align.default[1]==align.LEFT)
      info.content[1][1] = "changed"
      info.align.rows[2] = align.TOP
      debug.assert(lib.get_info(first).content[1][1]=="A" and lib.get_info(first).align.rows[2]==align.BOTTOM)
      debug.assert(not debug.pcall(lib.set,first,{content={{"changed"}},max_width=0}))
      debug.assert(lib.get_info(first).content[1][1]=="A")
      debug.assert(not debug.pcall(lib.create,{[2]={"invalid row hole"}}))
      debug.assert(not debug.pcall(lib.create,{{[16385]="invalid index"}}))
      debug.assert(not debug.pcall(lib.set,first,{align={default={align.TOP,align.RIGHT}}}))
      debug.assert(lib.delete(first))
      unavailable(first)
      empty = lib.create({})
      local defaults = lib.get_info(empty)
      debug.assert(defaults.auto_wrap and defaults.overflow_scroll and defaults.fixed_width and defaults.fixed_height)
      debug.assert(defaults.max_width==math.POSITIVE_INFINITE and defaults.max_height==math.POSITIVE_INFINITE)
      clipped = lib.create({{"This is a sample text."}},{auto_wrap=false,overflow_scroll=false,max_width=15,
        align={default={align.CENTER,align.CENTER}}})
      moving = lib.create({{"ABCDE\nXY"}},{auto_wrap=false,max_width=3})
      wrapped = lib.create({{"red blue"}},{max_width=4,max_height=5,fixed_height=false})
      bottom = lib.create({{"a\nb\nc"}},{max_height=1,align={cells={{align.BOTTOM}}}})
      parent = slice.create(3,2)
      box = widget.scrollbox.create(5,3)
      nested = lib.create({{"123456"},{"2"},{"3"}})
      phase=0
    end
    function Update(dt)
      if phase == 0 then
        debug.assert(widget.scrollbox.get_info(box).scrollbox_width == 5)
        debug.assert(widget.scrollbox.scroll(box,1,1))
      elseif phase == 1 then
        local info = widget.scrollbox.get_info(box)
        debug.assert(info.scroll_offset_vertical == 2 and info.scroll_offset_horizontal == 3)
        debug.assert(lib.set(moving,{content={{"Q"}},fixed_width=false}))
      else
        debug.assert(lib.clear() and lib.count()==0 and lib.list().n==0)
        unavailable(moving)
      end
      phase=phase+1
    end
    function UpdateFrame(dt,alpha) end
    function HandleEvent(event) end
    function Render()
      if phase==3 then return end
      lib.draw(empty,28,0)
      lib.draw(clipped,0,0)
      lib.draw(moving,0,3)
      lib.draw(wrapped,6,4)
      lib.draw(bottom,14,4)
      slice.draw(parent,20,4)
      lib.draw(moving,-1,0,{slice_id=parent})
      lib.draw(nested,0,0,{slice_id=box})
      widget.scrollbox.draw(box,18,0)
    end
  "#).unwrap();
  let size = Size {
    width: 32,
    height: 9,
  };
  let mut layout = LayoutService::new();
  layout.resize_physical(size.width, size.height);
  layout.set_developer_viewport(Rect {
    x: 0,
    y: 0,
    width: size.width,
    height: size.height,
  });
  let mut session = LuaService::new()
    .create_session(LuaSessionSpec {
      package_id: "widget_table_smoke".into(),
      session_kind: LuaSessionKind::Game,
      entry_path: entry,
      fixed_delta: Duration::from_secs_f64(1.0 / 60.0),
      base_size: size,
      continue_data: None,
      best_data: None,
      save_game_enabled: false,
      save_best_enabled: false,
    })
    .unwrap();
  let mut canvas = CanvasService::new();
  let mut renderer = RenderService::new();
  let compositor = FrameCompositor::new();
  let mut render = |session: &mut tg_service_lua::LuaSession| {
    session
      .with_objects_mut(|objects| objects.begin_frame())
      .unwrap();
    session.render().unwrap();
    canvas.begin_frame(&layout);
    session
      .with_objects_mut(|objects| {
        objects.ui_mut().begin_render();
        objects.ui().prepare_canvas(&mut canvas, &layout);
      })
      .unwrap();
    session
      .replay_draw_commands(&mut renderer, &mut canvas)
      .unwrap();
    compositor.compose(&canvas)
  };
  let row = |frame: &tg_core_style::ComposedFrame, x: u16, y, width| -> String {
    (x..x + width)
      .map(|x| match frame.get(x, y).unwrap() {
        tg_core_style::ComposedCell::Text(cell) => cell.text.as_str(),
        tg_core_style::ComposedCell::Empty => " ",
      })
      .collect()
  };
  let frame = render(&mut session);
  assert_eq!(row(&frame, 0, 1, 17), "│...s a sampl...│");
  assert_eq!(row(&frame, 0, 4, 5), "│ABC│");
  assert_eq!(row(&frame, 0, 5, 5), "│XY │");
  assert_eq!(row(&frame, 6, 5, 6), "│red │");
  assert_eq!(row(&frame, 6, 6, 6), "│blue│");
  assert_eq!(row(&frame, 14, 5, 3), "│c│");
  assert_eq!(row(&frame, 19, 5, 5), " ABC ");
  assert_eq!(row(&frame, 28, 0, 4), "    ");
  for (delta, expected) in [
    (2000, "ABC"),
    (700, "BCD"),
    (700, "CDE"),
    (2000, "CDE"),
    (700, "BCD"),
    (700, "ABC"),
  ] {
    session
      .update_frame(Duration::from_millis(delta), 0.0)
      .unwrap();
    let frame = render(&mut session);
    assert_eq!(row(&frame, 1, 4, 3), expected);
    let short_line = match expected {
      "ABC" => "XY ",
      "BCD" => "Y  ",
      _ => "   ",
    };
    assert_eq!(row(&frame, 1, 5, 3), short_line);
  }
  session.update().unwrap();
  session.update().unwrap();
  let frame = render(&mut session);
  assert_eq!(row(&frame, 0, 4, 5), "│Q│  ");
  session.update().unwrap();
  let frame = render(&mut session);
  assert_eq!(row(&frame, 0, 4, 5), "     ");
  session.stop();
  println!("widget.table ok: lifecycle, alignment, clipping, wrapping and bidirectional scrolling");
}
