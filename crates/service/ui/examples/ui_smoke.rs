//! Exercise the menu lifecycle with real layout, layers, drawing, effects, and animation.

use std::time::Duration;

use tg_service_animation::{AnimationOwner, AnimationValue};
use tg_service_effect::NativeEffectPass;
use tg_service_ui::{
  AnimationClock, AnimationService, EffectPass, EffectPipeline, EffectService, EventEnvelope,
  EventSeq, HitAreaEvent, LayerBand, LayerService, LayoutService, MenuList, MenuListEvent,
  MenuListItem, MenuListStyle, ModifiersState, MouseButton, MouseEventKind, PointerEvent, Rect,
  RenderService, TextColor, UiHost, UiRenderContext,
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
  println!(
    "ui smoke passed: three rows, two hit areas, effect, animation, navigation, click and focus cancellation"
  );
}
