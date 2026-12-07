//! Exercise Lua hitboxes, clipping, events, and cleanup without starting the host.
//!
//! Run `cargo run -p tg-service-lua --example lua_hitbox_smoke --locked`.
//! Require a writable temporary directory. No terminal or mouse device is required;
//! pointer input is supplied through the public service API rather than a physical device.

use std::{
  fs,
  path::PathBuf,
  time::{Duration, SystemTime, UNIX_EPOCH},
};
use tg_core_input::{MouseButton, MouseEvent, MouseEventKind, ScrollDirection};
use tg_service_canvas::CanvasService;
use tg_service_layout::{LayoutService, Rect, Size};
use tg_service_lua::{
  LuaDrawCommand, LuaEventBroker, LuaEventData, LuaEventRoute, LuaService, LuaSessionKind,
  LuaSessionSpec, LuaSessionToken,
};

struct Deployment(PathBuf);
impl Drop for Deployment {
  fn drop(&mut self) {
    fs::remove_dir_all(&self.0).expect("remove smoke deployment");
  }
}

fn main() {
  let nonce = SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .unwrap()
    .as_nanos();
  let root = Deployment(
    std::env::temp_dir().join(format!("tg-hitbox-smoke-{}-{nonce}", std::process::id())),
  );
  fs::create_dir_all(root.0.join("scripts")).unwrap();
  let entry = root.0.join("scripts/main.lua");
  fs::write(&entry, r#"
    function Init(ctx)
      first = widget.hitbox.create(5, 4, {hover_move_event = true, drag_event = true})
      top = widget.hitbox.create(1, 1)
      surface = slice.create(3, 2, {event_passthrough = true})
      sliced = widget.hitbox.create(3, 2)
      slice_releases = 0
      slice_scrolls = 0
      mouse_drags = 0
      events = {}
    end
    function Render()
      slice.draw(surface, 4, 1)
      widget.hitbox.draw(sliced, -1, 0, {slice_id = surface})
      widget.hitbox.draw(first, -2, -1)
      widget.hitbox.draw(top, 0, 0)
    end
    function HandleEvent(event)
      local data = event.data
      debug.assert(event.sequence > 0)
      if event.type == "mouse" then
        if data.kind == "dragged" then
          debug.assert(data.slice_id == "base" and data.id == nil)
          debug.assert(data.x == 2 and data.y == 1 and data.relative_x == 2 and data.relative_y == 1)
          debug.assert(data.dx == 1 and data.dy == 0 and data.button == "left")
          mouse_drags = mouse_drags + 1
        end
        return
      end
      debug.assert(event.type == "hitbox" and data.slice_id == nil and data.kind ~= "clicked")
      if data.id == sliced then
        if data.kind == "released" then
          debug.assert(data.x == 0 and data.y == 0 and data.relative_x == 1 and data.relative_y == 0)
          slice_releases = slice_releases + 1
        end
        if data.kind == "scrolled" then
          debug.assert(data.scroll == "left" and data.button == nil and data.dx == nil and data.dy == nil)
          debug.assert(data.x == 0 and data.y == 0 and data.relative_x == 1 and data.relative_y == 0)
          slice_scrolls = slice_scrolls + 1
        end
        return
      end
      debug.assert(data.id == first or data.id == top)
      debug.assert(data.relative_x == data.x + (data.id == first and 2 or 0))
      debug.assert(data.relative_y == data.y + (data.id == first and 1 or 0))
      table.insert(events, data.kind)
      if data.kind == "pressed" then
        debug.assert(data.button == "left")
        debug.assert(data.id == (data.x == 0 and top or first))
        debug.assert(data.y == (data.x == 0 and 0 or 1))
      end
      if data.kind == "dragged" then debug.assert(data.id == first and data.dx == 1 and data.dy == 0) end
      if data.kind == "held" then debug.assert(data.id == first and data.button == "left" and data.dx == nil) end
    end
    function Update(dt)
      local sequence = table.concat(events, {separator = ","})
      debug.assert(sequence == "hover_entered,pressed,released,hover_left,hover_entered,pressed,held,dragged,hover_moved,released", {message = sequence})
      debug.assert(widget.hitbox.delete(first) and widget.hitbox.clear())
      debug.assert(widget.hitbox.count() == 0)
    end
    function UpdateFrame(dt, alpha)
      debug.assert(#events == 10 and slice_releases == 1 and slice_scrolls == 1 and mouse_drags == 1)
    end
  "#).unwrap();
  let mut session = LuaService::new()
    .create_session(LuaSessionSpec {
      package_id: "hitbox_smoke".into(),
      session_kind: LuaSessionKind::Game,
      entry_path: entry,
      fixed_delta: Duration::from_secs_f64(1.0 / 60.0),
      base_size: Size {
        width: 8,
        height: 4,
      },
      continue_data: None,
      best_data: None,
      save_game_enabled: false,
      save_best_enabled: false,
    })
    .unwrap();
  let mut canvas = CanvasService::new();
  let mut layout = LayoutService::new();
  layout.resize_physical(8, 6);
  layout.set_developer_viewport(Rect {
    x: 0,
    y: 2,
    width: 8,
    height: 4,
  });
  canvas.begin_frame(&layout);
  session.render().unwrap();
  let commands = session.take_draw_commands();
  session
    .with_objects_mut(|objects| {
      objects.ui_mut().begin_render();
      objects.ui().prepare_canvas(&mut canvas, &layout);
      for command in commands {
        if let LuaDrawCommand::Hitbox { id, target, x, y } = command {
          objects.draw_hitbox(id, target, (x, y), &canvas);
        }
      }
    })
    .unwrap();
  let token = LuaSessionToken {
    kind: LuaSessionKind::Game,
    generation: 1,
  };
  let mut broker = LuaEventBroker::new();
  broker.synchronize_sessions(Some(token), None);
  for (kind, x, y) in [
    (MouseEventKind::Press, 4, 3),
    (MouseEventKind::Release, 4, 3),
    (MouseEventKind::Scroll, 4, 3),
    (MouseEventKind::Press, 0, 2),
    (MouseEventKind::Release, 0, 2),
    (MouseEventKind::Press, 1, 3),
    (MouseEventKind::Hold, 1, 3),
    (MouseEventKind::Drag, 2, 3),
    (MouseEventKind::Release, 2, 3),
  ] {
    let events = session
      .with_objects_mut(|objects| {
        let event = MouseEvent {
          kind,
          button: (kind != MouseEventKind::Scroll).then_some(MouseButton::Left),
          scroll: (kind == MouseEventKind::Scroll).then_some(ScrollDirection::Left),
          x,
          y,
        };
        let mut events = objects.route_hitbox_mouse(&canvas, event);
        events.extend(objects.route_canvas_mouse(&canvas, event));
        events
      })
      .unwrap();
    for event in events {
      broker
        .push_owned(token, 1, event, LuaEventRoute::HandleEvent)
        .unwrap();
    }
  }
  let deliveries = broker.drain_frame(LuaSessionKind::Game);
  for delivery in &deliveries {
    session.dispatch_event(delivery).unwrap();
  }
  session.update().unwrap();
  for delivery in deliveries
    .iter()
    .filter(|delivery| matches!(delivery.event.data, LuaEventData::HitArea(_)))
  {
    session.dispatch_event(delivery).unwrap();
  }
  session.update_frame(Duration::ZERO, 0.0).unwrap();
  let events = session
    .with_objects_mut(|objects| {
      objects.route_hitbox_mouse(
        &canvas,
        MouseEvent {
          kind: MouseEventKind::Press,
          button: Some(MouseButton::Left),
          scroll: None,
          x: 0,
          y: 2,
        },
      )
    })
    .unwrap();
  assert!(events.is_empty());
  session.stop();
  assert!(!session.has_objects());
  println!(
    "hitbox ok: clipped coordinates, hover, held buttons, scroll, drag, release, and cleanup"
  );
}
