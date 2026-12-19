//! Independent widget smoke entry exercising the public API and checking its results.
//!
//! Run with `cargo run -p tg-service-widget --example widget_smoke --locked`.
//! No deployment assets, interactive terminal, devices, or external tools are required.

use tg_service_widget::{HitAreaOptions, HitAreaService, SliceOptions, SliceService, UiObjectPool};

fn main() {
  pointer_passthrough();
  table_grid();
  let slices = SliceService::new();
  let mut pool = UiObjectPool::new();

  let slice = slices
    .create(&mut pool, SliceOptions::default())
    .expect("create slice");
  assert!(slices.exists(&pool, slice));
  assert!(slices.set_position(&mut pool, slice, 3, 2));
  let rect = slices.configured_rect(&pool, slice).expect("slice rect");
  assert_eq!((rect.x, rect.y), (3, 2));

  assert!(slices.remove(&mut pool, slice));
  assert!(!slices.exists(&pool, slice));
  let hitboxes = HitAreaService::new();
  let id = hitboxes.create(&mut pool, HitAreaOptions::default());
  assert!(hitboxes.set_options(
    &mut pool,
    id,
    HitAreaOptions {
      hover_move: true,
      drag: true,
      event_passthrough: false,
    }
  ));
  let mut layout = tg_service_layout::LayoutService::new();
  layout.resize_physical(40, 20);
  let mut canvas = tg_service_canvas::CanvasService::new();
  canvas.begin_frame(&layout);
  let primary = pool.prepare_canvas(&mut canvas, &layout);
  assert!(hitboxes.render_at(
    &mut pool,
    id,
    primary,
    (-1, 0),
    tg_service_layout::Size {
      width: 3,
      height: 2
    },
    &canvas
  ));
  let mut input = tg_service_widget::TextInputService::new();
  assert!(hitboxes.route_mouse_event(
    &mut pool,
    &mut input,
    &canvas,
    tg_core_input::MouseEvent {
      kind: tg_core_input::MouseEventKind::Press,
      button: Some(tg_core_input::MouseButton::Left),
      scroll: None,
      x: 0,
      y: 0,
    }
  ));
  assert!(hitboxes.is_pressed(&pool, id, tg_core_input::MouseButton::Left));
  assert!(hitboxes.remove(&mut pool, id));
  assert!(!hitboxes.is_pressed(&pool, id, tg_core_input::MouseButton::Left));
  let overlay = slices.create(&mut pool, SliceOptions::default()).unwrap();
  let lower = hitboxes.create(&mut pool, HitAreaOptions::default());
  for passthrough in [false, true] {
    assert!(slices.set_event_passthrough(&mut pool, overlay, passthrough));
    assert_eq!(slices.event_passthrough(&pool, overlay), Some(passthrough));
    pool.begin_render();
    let primary = pool.prepare_canvas(&mut canvas, &layout);
    hitboxes.render_at(
      &mut pool,
      lower,
      primary,
      (0, 0),
      tg_service_layout::Size {
        width: 3,
        height: 2,
      },
      &canvas,
    );
    hitboxes.route_mouse_event(
      &mut pool,
      &mut input,
      &canvas,
      tg_core_input::MouseEvent {
        kind: tg_core_input::MouseEventKind::Press,
        button: Some(tg_core_input::MouseButton::Left),
        scroll: None,
        x: 0,
        y: 0,
      },
    );
    assert_eq!(
      hitboxes.is_pressed(&pool, lower, tg_core_input::MouseButton::Left),
      passthrough
    );
  }
  assert!(slices.remove(&mut pool, overlay));
  assert!(hitboxes.remove(&mut pool, lower));

  let edit = input.create(
    &mut pool,
    tg_service_widget::TextInputOptions {
      initial_text: "ab".into(),
      mode: tg_service_widget::TextInputMode::MultiLine,
      ..Default::default()
    },
  );
  assert!(input.focus(&mut pool, edit));
  assert!(input.configure(
    &mut pool,
    edit,
    tg_service_widget::TextInputOptions {
      initial_text: "ab".into(),
      mode: tg_service_widget::TextInputMode::MultiLine,
      max_chars: Some(4),
      ..Default::default()
    },
    false
  ));
  input.insert_text(&mut pool, "\nc");
  assert_eq!(input.get_text(&pool, edit), Some("ab\nc"));
  let primary = pool.prepare_canvas(&mut canvas, &layout);
  let params = tg_service_widget::TextInputRenderParams {
    rect: tg_service_layout::Rect {
      x: 0,
      y: 0,
      width: 4,
      height: 2,
    },
    cursor_character: Some("|".into()),
    cursor_blink: false,
    ..Default::default()
  };
  input.render_at(&mut pool, edit, primary, (-1, 0), &params, &mut canvas);
  assert_eq!(canvas.layer_cell(primary, 0, 0).unwrap().text, "b");
  assert!(input.blur(&mut pool));
  assert!(input.remove(&mut pool, edit));
  let scrolls = tg_service_widget::ScrollBoxService::new();
  let scroll = scrolls
    .create(
      &mut pool,
      tg_service_widget::ScrollBoxOptions {
        rect: tg_service_layout::Rect {
          x: 2,
          y: 1,
          width: 8,
          height: 4,
        },
        content_width: 8,
        content_height: 20,
        ..Default::default()
      },
    )
    .unwrap();
  let background = hitboxes.create(&mut pool, HitAreaOptions::default());
  pool.begin_render();
  canvas.begin_frame(&layout);
  pool.prepare_canvas(&mut canvas, &layout);
  let scroll_layer = pool.scroll_box_layer(scroll).unwrap();
  assert!(hitboxes.render(
    &mut pool,
    background,
    scroll_layer,
    tg_service_layout::Rect {
      x: 0,
      y: 0,
      width: 8,
      height: 20
    },
    &canvas
  ));
  assert!(scrolls.route_mouse_event(
    &mut pool,
    &canvas,
    &layout,
    tg_core_input::MouseEvent {
      kind: tg_core_input::MouseEventKind::Scroll,
      button: None,
      scroll: Some(tg_core_input::ScrollDirection::Down),
      x: 3,
      y: 2,
    }
  ));
  assert_eq!(scrolls.scroll_y(&pool, scroll), Some(3));
  for kind in [
    tg_core_input::MouseEventKind::Press,
    tg_core_input::MouseEventKind::Release,
  ] {
    assert!(hitboxes.route_mouse_event(
      &mut pool,
      &mut input,
      &canvas,
      tg_core_input::MouseEvent {
        kind,
        button: Some(tg_core_input::MouseButton::Right),
        scroll: None,
        x: 3,
        y: 2,
      }
    ));
  }
  assert!(
    std::iter::from_fn(|| pool.pop_event()).any(|event| matches!(event,
    tg_service_widget::UiEvent::HitArea(tg_service_widget::HitAreaEvent::Click {
      id, button: tg_core_input::MouseButton::Right, ..
    }) if id == background))
  );
  assert!(hitboxes.remove(&mut pool, background));
  assert!(scrolls.remove(&mut pool, scroll));
  println!("widget ok: slice lifecycle, signed hits, scrolling, content clicks and cleanup");
}

fn table_grid() {
  use std::{num::NonZeroU16, time::Duration};
  use tg_core_style::parse_text_color;
  use tg_service_canvas::CanvasService;
  use tg_service_layout::{LayoutService, Size};
  use tg_service_widget::{GridAlign, GridAlignment, GridLimit, TableGrid, TableGridOptions};

  let grid = TableGrid::new(
    vec![
      vec!["界".into(), "f%<fg:red>A</fg>".into()],
      vec!["B".into(), "C".into()],
    ],
    TableGridOptions {
      max_width: GridLimit::Uniform(NonZeroU16::new(4)),
      max_height: GridLimit::Uniform(NonZeroU16::new(2)),
      align: GridAlignment {
        cols: [(0, GridAlign::Left)].into(),
        rows: [(0, GridAlign::Right)].into(),
        cells: [(0, [(0, GridAlign::Bottom), (1, GridAlign::Left)].into())].into(),
        ..Default::default()
      },
      ..Default::default()
    },
  );
  assert_eq!(
    grid.extent_at((0, 0)),
    Size {
      width: 11,
      height: 7
    }
  );
  let mut layout = LayoutService::new();
  layout.resize_physical(12, 8);
  let mut canvas = CanvasService::new();
  canvas.begin_frame(&layout);
  let primary = canvas.ensure_primary_layer(
    tg_service_canvas::LayerGroupId::DEFAULT_SESSION,
    tg_service_canvas::LayerBand::Session,
    0,
    true,
    None,
  );
  grid.draw(&mut canvas, primary, (-1, 0), Duration::ZERO);
  let buffer = &canvas.layer(primary).unwrap().buffer;
  assert_eq!(buffer.row_text(0).trim_end(), "────┬────┐");
  assert_eq!(buffer.row_text(3).trim_end(), "────┼────┤");
  assert_eq!(canvas.layer_cell(primary, 2, 2).unwrap().text, "界");
  let rich = canvas.layer_cell(primary, 5, 1).unwrap();
  assert_eq!(rich.text, "A");
  assert_eq!(rich.style.foreground, parse_text_color("red"));
}

fn pointer_passthrough() {
  use tg_core_input::{MouseButton, MouseEvent, MouseEventKind};
  use tg_service_widget::{HitAreaEvent, TextInputService, UiEvent};

  let mut pool = UiObjectPool::new();
  let mut layout = tg_service_layout::LayoutService::new();
  layout.resize_physical(20, 10);
  let mut canvas = tg_service_canvas::CanvasService::new();
  canvas.begin_frame(&layout);
  let primary = pool.prepare_canvas(&mut canvas, &layout);
  let service = HitAreaService::new();
  let mut input = TextInputService::new();
  let lower = service.create(&mut pool, HitAreaOptions::default());
  let upper = service.create(&mut pool, HitAreaOptions::default());
  for passing in [true, false] {
    service.set_options(
      &mut pool,
      upper,
      HitAreaOptions {
        event_passthrough: passing,
        ..Default::default()
      },
    );
    pool.begin_render();
    for id in [lower, upper] {
      assert!(service.render_at(
        &mut pool,
        id,
        primary,
        (0, 0),
        tg_service_layout::Size {
          width: 3,
          height: 2
        },
        &canvas
      ));
    }
    for kind in [MouseEventKind::Press, MouseEventKind::Release] {
      assert!(pool.route_mouse_event(
        &mut input,
        &canvas,
        &mut [],
        MouseEvent {
          kind,
          button: Some(MouseButton::Left),
          scroll: None,
          x: 1,
          y: 0,
        }
      ));
    }
    let clicked = std::iter::from_fn(|| pool.pop_event())
      .filter_map(|event| match event {
        UiEvent::HitArea(HitAreaEvent::Release { id, .. }) => Some(id),
        _ => None,
      })
      .collect::<Vec<_>>();
    assert_eq!(
      clicked,
      if passing {
        vec![upper, lower]
      } else {
        vec![upper]
      }
    );
  }
  assert!(service.remove(&mut pool, lower));
  assert!(service.remove(&mut pool, upper));
}
