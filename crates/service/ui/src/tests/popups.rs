//! Exercise popup slices and pointer routing in an offset viewport.

use tg_service_popup::PopupAnchor;

use super::*;

const TOP_EDGE: (u16, u16) = (VIEWPORT.x + VIEWPORT.width / 2, VIEWPORT.y + 1);
const OUTSIDE: (u16, u16) = (VIEWPORT.x, VIEWPORT.y);

#[derive(Default)]
struct Popups {
  host: UiHost,
  overlay: PopupOverlay,
  queue: PopupService,
}

impl Popups {
  fn render(&mut self, ctx: &mut UiRenderContext<'_>) -> usize {
    self.host.begin_render();
    let count = self.overlay.render(&mut self.host, ctx, &self.queue);
    self.host.end_render(EventSeq(1), ctx.frame_number);
    count
  }

  fn send(&mut self, event: EventEnvelope<PointerEvent>) -> PopupInteraction {
    self
      .overlay
      .handle_pointer(&mut self.host, &event, &mut self.queue)
  }
}

#[test]
fn rounded_borders_and_centered_lines_use_slice_local_cell_coordinates() {
  with_context(|ctx| {
    let mut ui = Popups::default();
    let background = Some(TextColor::Terminal(TerminalColor::Blue));
    for (tone, color) in [
      (PopupTone::Default, TerminalColor::White),
      (PopupTone::Info, TerminalColor::Green),
      (PopupTone::Warning, TerminalColor::Yellow),
      (PopupTone::Error, TerminalColor::Red),
    ] {
      ui.queue.clear();
      ui.queue.enqueue(
        PopupSpec::new("ABCDEF\n界")
          .with_colors(background, None)
          .with_tone(tone),
      );
      assert_eq!(ui.render(ctx), 1);
      assert_eq!(ui.host.hit_areas().len(), 1);
      let layers = ctx.layers.ordered_group_layers(ctx.layer_group);
      assert_eq!(layers.len(), 1);
      let layer = layers[0];
      assert_eq!(layer.spec.rect, rect(5, 1, 10, 4));
      assert_eq!(layer.spec.background, background);
      assert!(layer.spec.opaque);
      assert_eq!(layer.spec.pointer_policy, LayerPointerPolicy::Block);
      let cell = |x, y| ctx.layers.layer_cell(layer.id, x, y).unwrap();
      for (x, y, glyph) in [(0, 0, "╭"), (9, 0, "╮"), (0, 3, "╰"), (9, 3, "╯")] {
        assert_eq!(cell(x, y).text, glyph);
        assert_eq!(
          cell(x, y).style.foreground,
          Some(TextColor::Terminal(color))
        );
        assert_eq!(cell(x, y).style.background, background);
      }
      assert_eq!(cell(1, 1).style.background, background);
      assert_eq!(cell(2, 1).text, "A");
      assert_eq!(cell(7, 1).text, "F");
      assert_eq!(cell(4, 2).text, "界");
      assert!(cell(5, 2).is_continuation());
      assert!(ui.host.point_is_absorbed((13, 4)));
      assert!(ui.host.point_is_absorbed((22, 7)));
      assert!(!ui.host.point_is_absorbed((23, 7)));
      assert!(!ui.host.point_is_absorbed((13, 3)));
    }
  });
}

#[test]
fn rtl_overlay_resolves_rich_popup_edges_and_draws_visual_runs_once() {
  with_direction_context(TextDirection::Rtl, |ctx| {
    let mut ui = Popups::default();
    for (align, short_x) in [(TextAlign::Start, 7), (TextAlign::End, 2)] {
      ui.queue.clear();
      let mut spec = PopupSpec::new("f%<fg:green><b>مرحبا</b></fg> !\nOK").with_line_align(align);
      spec.text_mode = TextMode::Auto;
      ui.queue.enqueue(spec);
      assert_eq!(ui.render(ctx), 1);
      let slice = ctx.layers.ordered_group_layers(ctx.layer_group)[0];
      assert_eq!(slice.spec.rect.width, 11);
      let cell = |x, y| ctx.layers.layer_cell(slice.id, x, y).unwrap();
      let first: String = (2..9).map(|x| cell(x, 1).text.as_str()).collect();
      assert_eq!(first, "! ابحرم");
      assert!(!cell(2, 1).style.bold);
      assert!(cell(4, 1).style.bold);
      assert_eq!(
        cell(4, 1).style.foreground,
        Some(TextColor::Terminal(TerminalColor::Green))
      );
      assert_eq!(cell(short_x, 2).text, "O");
      assert_eq!(cell(short_x + 1, 2).text, "K");
      assert_eq!(cell(9 - short_x, 2).text, " ");
    }
  });
}

#[test]
fn default_popup_consumes_press_and_release_without_dismissing() {
  with_context(|ctx| {
    let mut ui = Popups::default();
    ui.queue.enqueue(PopupSpec::new("Stay"));
    assert_eq!(ui.render(ctx), 1);
    for kind in [MouseEventKind::Press, MouseEventKind::Release] {
      let result = ui.send(pointer(kind, Some(MouseButton::Left), TOP_EDGE));
      assert!(result.consumed);
      assert!(!result.changed);
    }
    assert_eq!(ui.queue.active_count(), 1);
  });
}

#[test]
fn click_survives_redraw_and_promotes_only_the_clicked_anchor() {
  for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
    with_context(|ctx| {
      let mut ui = Popups::default();
      let clickable = |text| PopupSpec::new(text).with_dismiss_event(PopupDismissEvent::ClickSelf);
      ui.queue.enqueue(clickable("First"));
      let next = ui.queue.enqueue(clickable("Next")).id().unwrap();
      let other = ui
        .queue
        .enqueue(clickable("Other").with_anchor(PopupAnchor::BottomLeft))
        .id()
        .unwrap();
      assert_eq!(ui.render(ctx), 2);
      let layers = ctx.layers.ordered_group_layers(ctx.layer_group);
      assert_eq!(layers[0].spec.layer_order, 0);
      assert_eq!(layers[1].spec.layer_order, 1);
      let original = layers[0].id;
      let press = ui.send(pointer(MouseEventKind::Press, Some(button), TOP_EDGE));
      assert!(press.consumed);
      assert!(!press.changed);
      let captured = ui.host.hit_areas().hovered_ids()[0];
      assert_eq!(ui.render(ctx), 2);
      assert!(ctx.layers.layer(original).is_none());
      assert!(ui.host.hit_areas().is_pressed(captured, button));
      let release = ui.send(pointer(MouseEventKind::Release, Some(button), TOP_EDGE));
      assert!(release.consumed && release.changed);
      assert_eq!(ui.queue.queued_count(), 0);
      let frame = ui.queue.layout(ctx.viewport_size());
      assert!(frame.is_visible(next) && frame.is_visible(other));
      assert_eq!(ui.render(ctx), 2);
      assert_eq!(ui.host.hit_areas().len(), 2);
      assert!(!ui.host.hit_areas().exists(captured));
    });
  }
}

#[test]
fn captured_release_outside_is_consumed_without_clicking() {
  with_context(|ctx| {
    let mut ui = Popups::default();
    ui.queue
      .enqueue(PopupSpec::new("Stay").with_dismiss_on(vec![
        PopupDismissEvent::ClickSelf,
        PopupDismissEvent::ClickOutside,
      ]));
    ui.render(ctx);
    let button = Some(MouseButton::Left);
    for (kind, at) in [
      (MouseEventKind::Press, TOP_EDGE),
      (MouseEventKind::Release, OUTSIDE),
    ] {
      let result = ui.send(pointer(kind, button, at));
      assert!(result.consumed);
      assert!(!result.changed);
    }
    assert_eq!(ui.queue.active_count(), 1);
  });
}

#[test]
fn passthrough_changes_in_place_and_inside_presses_never_count_as_outside() {
  with_context(|ctx| {
    let page = ctx.layers.create_group(ctx.viewport, 0);
    let base = ctx
      .layers
      .ensure_primary_layer(page, LayerBand::Session, 0, true, None);
    ctx.band = LayerBand::SystemPopup;
    let mut ui = Popups::default();
    let notice = PopupSpec::new("Notice")
      .with_dedup_key("status")
      .with_dismiss_event(PopupDismissEvent::ClickOutside);
    let id = ui.queue.enqueue(notice.clone()).id().unwrap();
    ui.render(ctx);
    assert!(
      ui.send(pointer(MouseEventKind::Move, None, TOP_EDGE))
        .consumed
    );
    let area = ui.host.hit_areas().hovered_ids()[0];
    assert_eq!(
      ui.queue.enqueue(notice.with_click_passthrough(true)).id(),
      Some(id)
    );
    assert_eq!(ui.render(ctx), 1);
    let slice = ctx.layers.ordered_group_layers(ctx.layer_group)[0];
    assert_eq!(slice.spec.pointer_policy, LayerPointerPolicy::Passthrough);
    assert!(slice.spec.opaque);
    assert!(ui.host.hit_areas().options(area).unwrap().passthrough);
    assert!(!ui.host.point_is_absorbed(TOP_EDGE));
    let button = Some(MouseButton::Left);
    for kind in [MouseEventKind::Press, MouseEventKind::Release] {
      assert_eq!(
        ui.send(pointer(kind, button, TOP_EDGE)),
        PopupInteraction::default()
      );
    }
    assert_eq!(ui.queue.active_count(), 1);
    let outside = ui.send(pointer(MouseEventKind::Press, button, OUTSIDE));
    assert!(!outside.consumed && outside.changed);
    assert_eq!(ui.queue.active_count(), 0);
    assert_eq!(ui.render(ctx), 0);
    assert!(ui.host.hit_areas().is_empty());
    assert!(ctx.layers.ordered_group_layers(ctx.layer_group).is_empty());
    assert!(ctx.layers.layer(base).unwrap().spec.blocks_pointer());
  });
}

#[test]
fn moves_and_keys_respect_subscriptions_and_dismissal_delays() {
  with_context(|ctx| {
    let mut ui = Popups::default();
    ui.queue
      .enqueue(PopupSpec::new("Move").with_dismiss_event(PopupDismissEvent::MouseMove));
    let delay = Duration::from_millis(50);
    ui.queue
      .enqueue(PopupSpec::new("Key").with_dismiss(vec![PopupDismissEvent::KeyPress], delay));
    ui.render(ctx);
    assert!(!ui.overlay.handle_key_press(&mut ui.queue));
    let moved = ui.send(pointer(MouseEventKind::Move, None, OUTSIDE));
    assert!(!moved.consumed && moved.changed);
    assert_eq!(ui.render(ctx), 1);
    assert!(!ui.overlay.handle_key_press(&mut ui.queue));
    ui.queue.update(delay);
    assert!(ui.overlay.handle_key_press(&mut ui.queue));
    assert_eq!(ui.queue.active_count(), 0);
    assert_eq!(
      ui.send(pointer(
        MouseEventKind::Press,
        Some(MouseButton::Left),
        TOP_EDGE
      )),
      PopupInteraction::default()
    );
    assert!(ui.host.hit_areas().hovered_ids().is_empty());
  });
}

#[test]
fn empty_viewport_reclaims_areas_and_dispose_preserves_other_components() {
  with_context(|ctx| {
    let mut ui = Popups::default();
    let unrelated = ui.host.hit_areas_mut().create(HitAreaOptions::default());
    ui.queue.enqueue(PopupSpec::new("X"));
    assert_eq!(ui.render(ctx), 1);
    ctx.viewport.width = 0;
    assert_eq!(ui.render(ctx), 0);
    assert_eq!(ui.host.hit_areas().len(), 1);
    assert_eq!(ui.queue.active_count(), 1);
    ctx.viewport = rect(VIEWPORT.x, VIEWPORT.y, 1, 1);
    ctx
      .layers
      .set_group_viewport(ctx.layer_group, ctx.viewport, 0);
    assert_eq!(ui.render(ctx), 1);
    let layer = ctx.layers.ordered_group_layers(ctx.layer_group)[0];
    assert_eq!(ctx.layers.layer_cell(layer.id, 0, 0).unwrap().text, "X");
    let button = MouseButton::Left;
    assert!(
      ui.send(pointer(MouseEventKind::Press, Some(button), OUTSIDE))
        .consumed
    );
    let area = ui.host.hit_areas().hovered_ids()[0];
    assert!(ui.host.hit_areas().is_pressed(area, button));
    ui.overlay.dispose(&mut ui.host);
    ui.overlay.dispose(&mut ui.host);
    assert_eq!(ui.host.hit_areas().len(), 1);
    assert!(ui.host.hit_areas().exists(unrelated));
    assert!(!ui.host.hit_areas().is_pressed(area, button));
    assert!(ui.host.hit_areas().hovered_ids().is_empty());
    assert_eq!(ui.render(ctx), 1);
    assert_eq!(ui.host.hit_areas().len(), 2);
  });
}

#[test]
fn auto_rich_popup_renders_without_prefix_leak_and_applies_inline_style() {
  with_context(|ctx| {
    let mut ui = Popups::default();
    let mut spec = PopupSpec::new("f%<fg:green><b>Saved</b></fg>");
    spec.text_mode = TextMode::Auto;
    ui.queue.enqueue(spec);
    assert_eq!(ui.render(ctx), 1);
    let layer = ctx.layers.ordered_group_layers(ctx.layer_group)[0];
    let row: String = (0..layer.spec.rect.width)
      .map(|x| ctx.layers.layer_cell(layer.id, x, 1).unwrap().text.as_str())
      .collect();
    assert!(row.contains("Saved"));
    assert!(!row.contains("f%"));
    let start = row.find('S').unwrap() as u16;
    let cell = ctx.layers.layer_cell(layer.id, start, 1).unwrap();
    assert!(cell.style.bold);
    assert_eq!(
      cell.style.foreground,
      Some(TextColor::Terminal(TerminalColor::Green))
    );
  });
}
