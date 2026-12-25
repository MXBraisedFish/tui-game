//! Exercise menus and popup overlays with real layout, layers, drawing, effects, and animation.

use std::time::Duration;

use tg_service_animation::{AnimationOwner, AnimationValue};
use tg_service_effect::NativeEffectPass;
use tg_service_ui::{
  AnimationClock, AnimationService, EffectPass, EffectPipeline, EffectService, EventEnvelope,
  EventSeq, HitAreaEvent, LayerBand, LayerService, LayoutService, MenuList, MenuListAlign,
  MenuListEvent, MenuListItem, MenuListStyle, ModifiersState, MouseButton, MouseEventKind,
  PointerEvent, PopupDismissEvent, PopupOverlay, PopupService, PopupSpec, PopupTone, Rect,
  RenderService, TerminalColor, TextColor, TextDirection, UiHost, UiRenderContext,
};

fn pointer(
  seq: u64,
  kind: MouseEventKind,
  button: Option<MouseButton>,
  at: (u16, u16),
) -> EventEnvelope<PointerEvent> {
  EventEnvelope::new(
    EventSeq(seq),
    1,
    PointerEvent {
      kind,
      button,
      position: Some(at),
      scroll: None,
      modifiers: ModifiersState::default(),
    },
  )
}

fn main() {
  let mut layout = LayoutService::new();
  layout.resize_physical(44, 16);
  let mut layers = LayerService::new();
  layers.begin_frame(&layout);
  let viewport = Rect {
    x: 7,
    y: 3,
    width: 30,
    height: 10,
  };
  let group = layers.create_group(viewport, 0);
  let mut renderer = RenderService::new();
  let mut effects = EffectService::new();
  let animations = AnimationService::new();
  let mut host = UiHost::new();
  let mut menu = MenuList::new(
    &mut host,
    vec![
      MenuListItem::new("Play"),
      MenuListItem::new("Locked").with_enabled(false),
      MenuListItem::new("Settings 界"),
    ],
    MenuListStyle::default(),
  );
  assert_eq!(menu.selected(), Some(0));
  assert_eq!(menu.focus_next(), Some(2));
  assert_eq!(menu.focus_prev(), Some(0));

  let value = animations.create_value(host.animations_mut(), AnimationValue::Float(0.0));
  animations
    .play_scalar_tween(
      host.animations_mut(),
      AnimationOwner::Host,
      value,
      [0.0, 1.0],
      Duration::from_secs(1),
      Default::default(),
    )
    .unwrap();
  assert!(host.has_active_animations(&animations, AnimationClock::Ui));
  host.update_animations(&animations, AnimationClock::Ui, Duration::from_millis(500));
  assert_eq!(animations.value_f64(host.animations(), value), Some(0.5));

  let mut ctx = UiRenderContext {
    layout: &layout,
    layers: &mut layers,
    render: &mut renderer,
    effect: &mut effects,
    layer_group: group,
    band: LayerBand::Session,
    viewport,
    frame_number: 1,
    text_direction: TextDirection::Ltr,
  };
  let layer = ctx.ensure_primary_layer(-1, false, None);
  let y = ctx.middle_y(menu.height());
  host.begin_render();
  let rows = menu.render(&mut host, &mut ctx, layer, 0, y);
  assert!(host.end_render(EventSeq(1), 1).is_empty());
  assert_eq!(rows.len(), 3);
  assert_eq!(
    ctx.layers.layer_cell(layer, rows[0].x, y).unwrap().text,
    "❯"
  );
  assert_eq!(
    host
      .hit_areas()
      .registered_rect(menu.hit_area_id(1).unwrap()),
    None
  );
  let pipeline = EffectPipeline::new(vec![EffectPass::Native(NativeEffectPass {
    tint_fg: Some((25, 110, 170)),
    ..Default::default()
  })]);
  ctx
    .apply_effect_pipeline(layer, Some(rows[0]), &pipeline)
    .unwrap();
  assert_eq!(
    ctx
      .layers
      .layer_cell(layer, rows[0].x, y)
      .unwrap()
      .style
      .foreground,
    Some(TextColor::Rgb {
      r: 25,
      g: 110,
      b: 170
    })
  );

  let position = |row: Rect| (viewport.x + row.x, viewport.y + row.y);
  let locked = host.handle_pointer(&pointer(2, MouseEventKind::Move, None, position(rows[1])));
  assert!(locked.is_empty());
  let last = position(rows[2]);
  let hover = host.handle_pointer(&pointer(3, MouseEventKind::Move, None, last));
  assert_eq!(
    menu.handle_hit_events(&hover),
    vec![MenuListEvent::Hovered(2)]
  );
  host.handle_pointer(&pointer(
    4,
    MouseEventKind::Press,
    Some(MouseButton::Left),
    last,
  ));
  let click = host.handle_pointer(&pointer(
    5,
    MouseEventKind::Release,
    Some(MouseButton::Left),
    last,
  ));
  assert_eq!(
    menu.handle_hit_events(&click),
    vec![MenuListEvent::Activated(2)]
  );

  host.handle_pointer(&pointer(
    6,
    MouseEventKind::Press,
    Some(MouseButton::Left),
    last,
  ));
  let cancelled = host.cancel_interactions(EventSeq(7), 2);
  assert_eq!(cancelled.len(), 2);
  assert!(matches!(
    cancelled[0].payload,
    HitAreaEvent::HoverLeave { .. }
  ));
  assert!(matches!(
    cancelled[1].payload,
    HitAreaEvent::Release { inside: false, .. }
  ));
  assert!(menu.handle_hit_events(&cancelled).is_empty());
  let release = host.handle_pointer(&pointer(
    8,
    MouseEventKind::Release,
    Some(MouseButton::Left),
    last,
  ));
  assert!(menu.handle_hit_events(&release).is_empty());
  menu.dispose(&mut host);
  assert!(host.hit_areas().is_empty());
  smoke_rich_and_rtl_menu(&mut ctx);
  smoke_popup(&mut ctx);
  println!(
    "ui smoke passed: menu navigation, rich text, rtl mirroring, effect, animation, focus cancellation, popup rendering, click capture and outside passthrough"
  );
}

fn smoke_rich_and_rtl_menu(ctx: &mut UiRenderContext<'_>) {
  let mut host = UiHost::new();
  let layer = ctx.ensure_primary_layer(-1, true, None);
  ctx.clear_primary_layer();
  let mut menu = MenuList::new(
    &mut host,
    vec![
      MenuListItem::new("f%<fg:green><b>Play</b></fg>"),
      MenuListItem::new("<plain>"),
    ],
    MenuListStyle::default(),
  );
  host.begin_render();
  let rows = menu.render(&mut host, ctx, layer, 0, 1);
  assert!(host.end_render(EventSeq(20), ctx.frame_number).is_empty());
  let play_start = rows[0].x + 2;
  let play_cell = ctx.layers.layer_cell(layer, play_start, 1).unwrap();
  assert_eq!(play_cell.text, "P");
  assert!(play_cell.style.bold);
  assert_eq!(
    play_cell.style.foreground,
    Some(TextColor::Terminal(TerminalColor::Green))
  );
  let plain_row: String = (rows[1].x..rows[1].x + rows[1].width)
    .map(|x| ctx.layers.layer_cell(layer, x, 2).unwrap().text.as_str())
    .collect();
  assert_eq!(plain_row, "<plain>");

  ctx.text_direction = TextDirection::Rtl;
  ctx.clear_primary_layer();
  let mut rtl_menu = MenuList::new(
    &mut host,
    vec![MenuListItem::new("f%مرحبا")],
    MenuListStyle {
      selected_prefix: "> ".into(),
      selected_suffix: String::new(),
      align: MenuListAlign::Start,
      ..MenuListStyle::default()
    },
  );
  host.begin_render();
  let rtl_rows = rtl_menu.render(&mut host, ctx, layer, 1, 4);
  assert!(host.end_render(EventSeq(21), ctx.frame_number).is_empty());
  assert_eq!(rtl_rows[0].x, ctx.viewport.width - 7 - 1);
  let rtl_text: String = (rtl_rows[0].x..rtl_rows[0].x + rtl_rows[0].width)
    .map(|x| ctx.layers.layer_cell(layer, x, 4).unwrap().text.as_str())
    .collect();
  assert_eq!(rtl_text, "ابحرم <");
  ctx.text_direction = TextDirection::Ltr;
  menu.dispose(&mut host);
  rtl_menu.dispose(&mut host);
}

fn smoke_popup(ctx: &mut UiRenderContext<'_>) {
  let page = ctx.ensure_primary_layer(-1, true, None);
  ctx.layer_group = ctx.layers.create_group(ctx.viewport, 1);
  ctx.band = LayerBand::SystemPopup;
  let mut host = UiHost::new();
  let mut overlay = PopupOverlay::new();
  let mut popups = PopupService::new();
  popups
    .enqueue(PopupSpec::warning("Done\nOK").with_dismiss_event(PopupDismissEvent::ClickOutside));
  host.begin_render();
  assert_eq!(overlay.render(&mut host, ctx, &popups), 1);
  assert!(host.end_render(EventSeq(9), ctx.frame_number).is_empty());
  let slice = ctx.layers.ordered_group_layers(ctx.layer_group)[0];
  let corner = ctx.layers.layer_cell(slice.id, 0, 0).unwrap();
  assert_eq!(corner.text, "╭");
  assert_eq!(
    corner.style.foreground,
    Some(PopupTone::Warning.border_color())
  );
  assert_eq!(ctx.layers.layer_cell(slice.id, 3, 2).unwrap().text, "O");
  let inside = (ctx.viewport.x + slice.spec.rect.x, ctx.viewport.y + 1);
  let outside = (ctx.viewport.x, ctx.viewport.y);
  assert!(host.point_is_absorbed(inside));
  assert!(!host.point_is_absorbed(outside));
  let button = Some(MouseButton::Left);
  for (seq, kind) in [(10, MouseEventKind::Press), (11, MouseEventKind::Release)] {
    let result =
      overlay.handle_pointer(&mut host, &pointer(seq, kind, button, inside), &mut popups);
    assert!(result.consumed && !result.changed);
  }
  let press = pointer(12, MouseEventKind::Press, button, outside);
  let result = overlay.handle_pointer(&mut host, &press, &mut popups);
  assert!(!result.consumed && result.changed);
  assert_eq!(popups.active_count(), 0);
  host.begin_render();
  assert_eq!(overlay.render(&mut host, ctx, &popups), 0);
  assert!(host.end_render(EventSeq(13), ctx.frame_number).is_empty());
  assert!(host.hit_areas().is_empty());
  assert!(ctx.layers.ordered_group_layers(ctx.layer_group).is_empty());
  assert!(ctx.layers.layer(page).unwrap().spec.blocks_pointer());
  overlay.dispose(&mut host);
}
