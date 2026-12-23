//! Regression checks for widget behavior and relevant failure paths.

use crate::{
  Overflow, ScrollBoxOptions, ScrollBoxService, ScrollbarPolicy, ScrollbarVisibility, SliceLength,
  SliceOptions, SliceRect, SliceService, SurfaceId, UiObjectPool,
};
use tg_core_style::{ComposedCell, ComposedFrame, TerminalColor, TextColor, TextStyle};
use tg_service_compositor::FrameCompositor;
use tg_service_layer::LayerService;
use tg_service_layout::LayoutService;
use tg_service_render::RenderService;

fn text(frame: &ComposedFrame, x: u16, y: u16) -> &str {
  match frame.get(x, y).unwrap() {
    ComposedCell::Text(cell) => &cell.text,
    ComposedCell::Empty => "",
  }
}

#[test]
fn empty_slice_blocks_every_interactive_kind_unless_passthrough_is_enabled() {
  use crate::{
    HitAreaOptions, HitAreaService, HyperlinkOptions, HyperlinkService, MarkdownRenderParams,
    MarkdownService, MarkdownViewOptions, TextInputOptions, TextInputRenderParams,
    TextInputService, UiEvent,
  };
  use tg_core_input::{MouseButton, MouseEvent, MouseEventKind};
  for kind in ["hitbox", "link", "input", "markdown"] {
    let mut pool = UiObjectPool::new();
    let slices = SliceService::new();
    let overlay = slices
      .create(
        &mut pool,
        SliceOptions {
          rect: SliceRect {
            x: 0,
            y: 0,
            width: SliceLength::Fixed(4),
            height: SliceLength::Fixed(2),
          },
          opaque: false,
          ..Default::default()
        },
      )
      .unwrap();
    let area = HitAreaService::new();
    let area_id = area.create(&mut pool, HitAreaOptions::default());
    let link = HyperlinkService::new();
    let link_id = link
      .create(
        &mut pool,
        HyperlinkOptions::new("https://example.com", "Open"),
      )
      .unwrap();
    let mut input = TextInputService::new();
    let input_id = input.create(
      &mut pool,
      TextInputOptions {
        mouse: true,
        ..Default::default()
      },
    );
    let markdown = MarkdownService::new();
    let markdown_id = markdown
      .create(
        &mut pool,
        MarkdownViewOptions::new("[Open](https://example.com)"),
      )
      .unwrap();
    let code = tg_service_code_highlight::CodeHighlightService::new();
    let mut canvas = LayerService::new();
    let mut layout = LayoutService::new();
    layout.resize_physical(8, 4);
    for passthrough in [false, true] {
      slices.set_event_passthrough(&mut pool, overlay, passthrough);
      pool.begin_render();
      canvas.begin_frame(&layout);
      let primary = pool.prepare_canvas(&mut canvas, &layout);
      let rect = tg_service_layout::Rect {
        x: 0,
        y: 0,
        width: 4,
        height: 1,
      };
      match kind {
        "hitbox" => {
          area.render(&mut pool, area_id, primary, rect, &canvas);
        }
        "link" => {
          link.render(&mut pool, link_id, primary, 0, 0, &mut canvas);
        }
        "input" => {
          input.render(
            &mut pool,
            input_id,
            primary,
            &TextInputRenderParams {
              rect,
              ..Default::default()
            },
            &mut canvas,
          );
        }
        _ => {
          markdown.render(
            &mut pool,
            markdown_id,
            primary,
            MarkdownRenderParams {
              x: 0,
              y: 0,
              width: 4,
              max_height: None,
            },
            &mut canvas,
            &code,
          );
        }
      }
      for mouse_kind in [MouseEventKind::Press, MouseEventKind::Release] {
        let event = MouseEvent {
          kind: mouse_kind,
          button: Some(MouseButton::Left),
          scroll: None,
          x: 0,
          y: 0,
        };
        match kind {
          "link" => {
            link.route_mouse_event(&mut pool, &input, event);
          }
          "markdown" => {
            markdown.route_mouse_event(&mut pool, &input, event);
          }
          _ => {
            area.route_mouse_event(&mut pool, &mut input, &canvas, event);
          }
        }
      }
      let events = std::iter::from_fn(|| pool.pop_event()).collect::<Vec<_>>();
      let responded = events.iter().any(|event| match kind {
        "hitbox" => matches!(event, UiEvent::HitArea(crate::HitAreaEvent::Click { .. })),
        "link" => matches!(event, UiEvent::Hyperlink(_)),
        "input" => matches!(
          event,
          UiEvent::TextInput(crate::TextInputEvent::Pressed { .. })
        ),
        _ => matches!(event, UiEvent::Markdown(_)),
      });
      assert_eq!(
        responded, passthrough,
        "kind={kind}, passthrough={passthrough}"
      );
    }
  }
}

#[test]
fn scroll_wheel_respects_empty_slices_passthrough_and_upper_controls() {
  use crate::{HitAreaOptions, HitAreaService};
  use tg_core_input::{MouseEvent, MouseEventKind, ScrollDirection};
  let mut pool = UiObjectPool::new();
  let scroll = ScrollBoxService::new();
  let scroll_id = scroll
    .create(
      &mut pool,
      ScrollBoxOptions {
        rect: tg_service_layout::Rect {
          x: 0,
          y: 0,
          width: 8,
          height: 4,
        },
        content_width: 8,
        content_height: 20,
        ..Default::default()
      },
    )
    .unwrap();
  let slices = SliceService::new();
  let overlay = slices
    .create(
      &mut pool,
      SliceOptions {
        rect: SliceRect {
          x: 0,
          y: 0,
          width: SliceLength::Fixed(4),
          height: SliceLength::Fixed(2),
        },
        ..Default::default()
      },
    )
    .unwrap();
  let area = HitAreaService::new();
  let control = area.create(&mut pool, HitAreaOptions::default());
  let mut canvas = LayerService::new();
  let mut layout = LayoutService::new();
  layout.resize_physical(10, 6);
  let event = MouseEvent {
    kind: MouseEventKind::Scroll,
    button: None,
    scroll: Some(ScrollDirection::Down),
    x: 1,
    y: 1,
  };
  for (passthrough, has_control, expected) in [
    (false, false, false),
    (true, false, true),
    (true, true, false),
  ] {
    slices.set_event_passthrough(&mut pool, overlay, passthrough);
    pool.begin_render();
    pool.prepare_canvas(&mut canvas, &layout);
    let overlay_layer = pool.slice_layer(overlay).unwrap();
    if has_control {
      area.render(
        &mut pool,
        control,
        overlay_layer,
        tg_service_layout::Rect {
          x: 0,
          y: 0,
          width: 4,
          height: 2,
        },
        &canvas,
      );
    }
    assert_eq!(
      scroll.route_mouse_event(&mut pool, &canvas, &layout, event),
      expected
    );
    assert!(scroll.exists(&pool, scroll_id));
  }
}

#[test]
fn owning_slice_rank_precedes_control_draw_order_and_clips_hits() {
  use crate::{HitAreaEvent, HitAreaOptions, HitAreaService, TextInputService, UiEvent};
  use tg_core_input::{MouseButton, MouseEvent, MouseEventKind};
  let mut pool = UiObjectPool::new();
  let slices = SliceService::new();
  let options = SliceOptions {
    rect: SliceRect {
      x: 2,
      y: 1,
      width: SliceLength::Fixed(3),
      height: SliceLength::Fixed(2),
    },
    event_passthrough: true,
    ..Default::default()
  };
  let lower = slices.create(&mut pool, options.clone()).unwrap();
  let upper = slices.create(&mut pool, options).unwrap();
  let area = HitAreaService::new();
  let bottom = area.create(&mut pool, HitAreaOptions::default());
  let top = area.create(&mut pool, HitAreaOptions::default());
  let later = area.create(&mut pool, HitAreaOptions::default());
  let mut input = TextInputService::new();
  let mut canvas = LayerService::new();
  let mut layout = LayoutService::new();
  layout.resize_physical(10, 5);
  for reverse in [false, true] {
    if reverse {
      slices.set_layer(&mut pool, lower, 2);
    }
    pool.begin_render();
    pool.prepare_canvas(&mut canvas, &layout);
    let upper_layer = pool.slice_layer(upper).unwrap();
    let lower_layer = pool.slice_layer(lower).unwrap();
    let size = tg_service_layout::Size {
      width: 8,
      height: 4,
    };
    area.render_at(&mut pool, top, upper_layer, (-1, -1), size, &canvas);
    area.render_at(&mut pool, later, upper_layer, (-1, -1), size, &canvas);
    area.render_at(&mut pool, bottom, lower_layer, (-1, -1), size, &canvas);
    let expected = if reverse { bottom } else { later };
    for (x, y, inside) in [(2, 1, true), (4, 2, true), (5, 2, false), (1, 1, false)] {
      area.route_mouse_event(
        &mut pool,
        &mut input,
        &canvas,
        MouseEvent {
          kind: MouseEventKind::Press,
          button: Some(MouseButton::Left),
          scroll: None,
          x,
          y,
        },
      );
      let pressed = std::iter::from_fn(|| pool.pop_event()).find_map(|event| match event {
        UiEvent::HitArea(HitAreaEvent::Press { id, .. }) => Some(id),
        _ => None,
      });
      assert_eq!(pressed, inside.then_some(expected));
    }
  }
}

#[test]
fn viewport_slices_and_host_compose_in_order() {
  let mut layout = LayoutService::new();
  layout.resize_physical(12, 6);
  layout.set_developer_viewport(tg_service_layout::Rect {
    x: 2,
    y: 1,
    width: 8,
    height: 4,
  });
  let slices = SliceService::new();
  let mut pool = UiObjectPool::new();
  let opaque = slices
    .create(
      &mut pool,
      SliceOptions {
        rect: SliceRect {
          x: 2,
          y: 1,
          width: SliceLength::Fixed(3),
          height: SliceLength::Fixed(2),
        },
        ..Default::default()
      },
    )
    .unwrap();
  let transparent = slices
    .create(
      &mut pool,
      SliceOptions {
        rect: SliceRect {
          x: 2,
          y: 1,
          width: SliceLength::Fixed(3),
          height: SliceLength::Fixed(2),
        },
        opaque: false,
        ..Default::default()
      },
    )
    .unwrap();
  let mut canvas = LayerService::new();
  canvas.begin_frame(&layout);
  let primary = pool.prepare_canvas(&mut canvas, &layout);
  let transparent_layer = pool.slice_layer(transparent).unwrap();
  let host_layer = canvas.ensure_primary_layer(
    tg_service_layer::LayerGroupId::HOST_CHROME,
    tg_service_layer::LayerBand::HostChrome,
    0,
    false,
    None,
  );
  RenderService::new().draw_styled_text(&mut canvas, primary, 2, 1, "B", TextStyle::default());
  RenderService::new().draw_styled_text(
    &mut canvas,
    transparent_layer,
    1,
    0,
    "T",
    TextStyle::default(),
  );
  RenderService::new().draw_styled_text(&mut canvas, host_layer, 5, 2, "H", TextStyle::default());

  let frame = FrameCompositor::new().compose(&canvas);
  assert_eq!(text(&frame, 4, 2), " ");
  assert_eq!(text(&frame, 5, 2), "H");
  assert_eq!(text(&frame, 6, 2), " ");
  assert!(pool.prepared_slice_rect(opaque, &canvas).is_some());
}

#[test]
fn later_slice_wins_and_wide_grapheme_is_not_split() {
  let mut layout = LayoutService::new();
  layout.resize_physical(5, 2);
  let service = SliceService::new();
  let mut pool = UiObjectPool::new();
  let options = SliceOptions {
    rect: SliceRect {
      x: 0,
      y: 0,
      width: SliceLength::Fixed(1),
      height: SliceLength::Fixed(1),
    },
    opaque: false,
    ..Default::default()
  };
  let a = service.create(&mut pool, options.clone()).unwrap();
  let b = service.create(&mut pool, options).unwrap();
  let mut canvas = LayerService::new();
  canvas.begin_frame(&layout);
  pool.prepare_canvas(&mut canvas, &layout);
  let a_layer = pool.slice_layer(a).unwrap();
  let b_layer = pool.slice_layer(b).unwrap();
  RenderService::new().draw_styled_text(&mut canvas, a_layer, 0, 0, "A", TextStyle::default());
  RenderService::new().draw_styled_text(&mut canvas, b_layer, 0, 0, "B", TextStyle::default());
  RenderService::new().draw_styled_text(&mut canvas, b_layer, 0, 0, "我", TextStyle::default());
  let frame = FrameCompositor::new().compose(&canvas);
  assert_eq!(text(&frame, 0, 0), "B");
}

#[test]
fn transparent_slice_explicit_space_inherits_lower_background() {
  let mut layout = LayoutService::new();
  layout.resize_physical(3, 1);
  let slices = SliceService::new();
  let mut pool = UiObjectPool::new();
  let slice = slices
    .create(
      &mut pool,
      SliceOptions {
        opaque: false,
        ..Default::default()
      },
    )
    .unwrap();
  let mut canvas = LayerService::new();
  canvas.begin_frame(&layout);
  let primary = pool.prepare_canvas(&mut canvas, &layout);
  let slice_layer = pool.slice_layer(slice).unwrap();
  let background = TextColor::Terminal(TerminalColor::Blue);
  RenderService::new().draw_styled_text(
    &mut canvas,
    primary,
    0,
    0,
    "B",
    TextStyle {
      background: Some(background),
      ..Default::default()
    },
  );
  RenderService::new().draw_styled_text(
    &mut canvas,
    slice_layer,
    0,
    0,
    " ",
    TextStyle {
      background: Some(TextColor::Transparent),
      ..Default::default()
    },
  );

  let frame = FrameCompositor::new().compose(&canvas);
  let ComposedCell::Text(cell) = frame.get(0, 0).unwrap() else {
    panic!("expected text cell")
  };
  assert_eq!(cell.text, " ");
  assert_eq!(cell.style.background, Some(background));
}

#[test]
fn slice_background_fills_blank_cells_and_is_overridden_by_cell_style() {
  let mut layout = LayoutService::new();
  layout.resize_physical(3, 1);
  let slices = SliceService::new();
  let mut pool = UiObjectPool::new();
  let slice = slices
    .create(
      &mut pool,
      SliceOptions {
        rect: SliceRect {
          x: 0,
          y: 0,
          width: SliceLength::Fixed(2),
          height: SliceLength::Fixed(1),
        },
        background: Some(TextColor::Terminal(TerminalColor::Blue)),
        ..Default::default()
      },
    )
    .unwrap();
  let mut canvas = LayerService::new();
  canvas.begin_frame(&layout);
  pool.prepare_canvas(&mut canvas, &layout);
  let slice_layer = pool.slice_layer(slice).unwrap();
  RenderService::new().draw_styled_text(
    &mut canvas,
    slice_layer,
    1,
    0,
    "X",
    TextStyle {
      background: Some(TextColor::Terminal(TerminalColor::Red)),
      ..Default::default()
    },
  );

  let frame = FrameCompositor::new().compose(&canvas);
  let ComposedCell::Text(blank) = frame.get(0, 0).unwrap() else {
    panic!("expected text cell")
  };
  let ComposedCell::Text(written) = frame.get(1, 0).unwrap() else {
    panic!("expected text cell")
  };
  assert_eq!(
    blank.style.background,
    Some(TextColor::Terminal(TerminalColor::Blue))
  );
  assert_eq!(
    written.style.background,
    Some(TextColor::Terminal(TerminalColor::Red))
  );
}

#[test]
fn slice_state_changes_apply_on_next_prepare() {
  let mut layout = LayoutService::new();
  layout.resize_physical(3, 1);
  let slices = SliceService::new();
  let mut pool = UiObjectPool::new();
  let slice = slices.create(&mut pool, SliceOptions::default()).unwrap();
  let mut canvas = LayerService::new();
  canvas.begin_frame(&layout);
  pool.prepare_canvas(&mut canvas, &layout);
  let slice_layer = pool.slice_layer(slice).unwrap();
  slices.set_visible(&mut pool, slice, false);
  assert!(RenderService::new().draw_styled_text(
    &mut canvas,
    slice_layer,
    0,
    0,
    "A",
    TextStyle::default()
  ));
  assert_eq!(text(&FrameCompositor::new().compose(&canvas), 0, 0), "A");

  canvas.begin_frame(&layout);
  pool.prepare_canvas(&mut canvas, &layout);
  let slice_layer = pool.slice_layer(slice).unwrap();
  assert!(!RenderService::new().draw_styled_text(
    &mut canvas,
    slice_layer,
    0,
    0,
    "B",
    TextStyle::default()
  ));
  assert_eq!(text(&FrameCompositor::new().compose(&canvas), 0, 0), " ");
}

#[test]
fn scroll_box_clips_content_by_scroll_y_and_draws_scrollbar() {
  let mut layout = LayoutService::new();
  layout.resize_physical(8, 4);
  let service = ScrollBoxService::new();
  let mut pool = UiObjectPool::new();
  let id = service
    .create(
      &mut pool,
      ScrollBoxOptions {
        rect: tg_service_layout::Rect {
          x: 0,
          y: 0,
          width: 6,
          height: 2,
        },
        content_width: 6,
        content_height: 4,
        ..Default::default()
      },
    )
    .unwrap();
  service.scroll_to(&mut pool, id, 0, 1, &layout);
  let mut canvas = LayerService::new();
  canvas.begin_frame(&layout);
  pool.prepare_canvas(&mut canvas, &layout);
  let sb_layer = pool.scroll_box_layer(id).unwrap();
  RenderService::new().draw_styled_text(&mut canvas, sb_layer, 0, 0, "row0", TextStyle::default());
  RenderService::new().draw_styled_text(&mut canvas, sb_layer, 0, 1, "row1", TextStyle::default());
  RenderService::new().draw_styled_text(&mut canvas, sb_layer, 0, 2, "row2", TextStyle::default());

  let frame = FrameCompositor::new().compose(&canvas);

  assert_eq!(text(&frame, 0, 0), "r");
  assert_eq!(text(&frame, 3, 0), "1");
  assert_eq!(text(&frame, 3, 1), "2");
  assert_eq!(text(&frame, 5, 0), "█");
}

#[test]
fn scrollbars_share_the_uncovered_viewport_without_hiding_overflow() {
  let mut layout = LayoutService::new();
  layout.resize_physical(4, 3);
  let service = ScrollBoxService::new();
  let mut pool = UiObjectPool::new();
  let id = service
    .create(
      &mut pool,
      ScrollBoxOptions {
        rect: tg_service_layout::Rect {
          x: 0,
          y: 0,
          width: 4,
          height: 3,
        },
        content_width: 4,
        content_height: 4,
        overflow_x: Overflow::Auto,
        scrollbar: ScrollbarPolicy {
          vertical: ScrollbarVisibility::Auto,
          horizontal: ScrollbarVisibility::Auto,
        },
        ..Default::default()
      },
    )
    .unwrap();
  let mut canvas = LayerService::new();
  canvas.begin_frame(&layout);
  pool.prepare_canvas(&mut canvas, &layout);
  let sb_layer = pool.scroll_box_layer(id).unwrap();
  RenderService::new().draw_styled_text(&mut canvas, sb_layer, 0, 0, "ABCD", TextStyle::default());

  let frame = FrameCompositor::new().compose(&canvas);

  assert_eq!(text(&frame, 0, 0), "A");
  assert_eq!(text(&frame, 1, 0), "B");
  assert_eq!(text(&frame, 2, 0), "C");
  assert_eq!(text(&frame, 3, 0), "█");
  assert_eq!(text(&frame, 3, 1), "│");
  assert_eq!(text(&frame, 0, 2), "█");
  assert_eq!(text(&frame, 1, 2), "█");
  assert_eq!(text(&frame, 2, 2), "─");
  assert_eq!(text(&frame, 3, 2), " ");
}

#[test]
fn scroll_box_preserves_wide_character_continuations() {
  let mut layout = LayoutService::new();
  layout.resize_physical(4, 1);
  let service = ScrollBoxService::new();
  let mut pool = UiObjectPool::new();
  let id = service
    .create(
      &mut pool,
      ScrollBoxOptions {
        rect: tg_service_layout::Rect {
          x: 0,
          y: 0,
          width: 4,
          height: 1,
        },
        content_width: 4,
        content_height: 1,
        ..Default::default()
      },
    )
    .unwrap();
  let mut canvas = LayerService::new();
  canvas.begin_frame(&layout);
  pool.prepare_canvas(&mut canvas, &layout);
  let sb_layer = pool.scroll_box_layer(id).unwrap();
  RenderService::new().draw_styled_text(&mut canvas, sb_layer, 0, 0, "中文", TextStyle::default());

  let frame = FrameCompositor::new().compose(&canvas);
  assert_eq!(text(&frame, 0, 0), "中");
  assert!(matches!(
    frame.get(1, 0),
    Some(ComposedCell::Text(cell)) if cell.is_continuation()
  ));
  assert_eq!(text(&frame, 2, 0), "文");
  assert!(matches!(
    frame.get(3, 0),
    Some(ComposedCell::Text(cell)) if cell.is_continuation()
  ));
}

#[test]
fn scroll_box_and_slice_share_surface_order() {
  let mut layout = LayoutService::new();
  layout.resize_physical(4, 2);
  let slices = SliceService::new();
  let scroll = ScrollBoxService::new();
  let mut pool = UiObjectPool::new();
  let slice = slices.create(&mut pool, SliceOptions::default()).unwrap();
  let box_id = scroll
    .create(
      &mut pool,
      ScrollBoxOptions {
        rect: tg_service_layout::Rect {
          x: 0,
          y: 0,
          width: 1,
          height: 1,
        },
        content_width: 1,
        content_height: 1,
        ..Default::default()
      },
    )
    .unwrap();
  scroll.move_below(&mut pool, box_id, SurfaceId::Slice(slice));
  let mut canvas = LayerService::new();
  canvas.begin_frame(&layout);
  pool.prepare_canvas(&mut canvas, &layout);
  let slice_layer = pool.slice_layer(slice).unwrap();
  let sb_layer = pool.scroll_box_layer(box_id).unwrap();
  RenderService::new().draw_styled_text(&mut canvas, slice_layer, 0, 0, "S", TextStyle::default());
  RenderService::new().draw_styled_text(&mut canvas, sb_layer, 0, 0, "B", TextStyle::default());

  assert_eq!(text(&FrameCompositor::new().compose(&canvas), 0, 0), "S");

  scroll.move_above(&mut pool, box_id, SurfaceId::Slice(slice));
  canvas.begin_frame(&layout);
  pool.prepare_canvas(&mut canvas, &layout);
  let slice_layer = pool.slice_layer(slice).unwrap();
  let sb_layer = pool.scroll_box_layer(box_id).unwrap();
  RenderService::new().draw_styled_text(&mut canvas, slice_layer, 0, 0, "S", TextStyle::default());
  RenderService::new().draw_styled_text(&mut canvas, sb_layer, 0, 0, "B", TextStyle::default());

  assert_eq!(text(&FrameCompositor::new().compose(&canvas), 0, 0), "B");
}
