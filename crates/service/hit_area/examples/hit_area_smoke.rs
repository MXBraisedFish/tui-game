//! Run with `cargo run --offline --locked -p tg-service-hit-area --example hit_area_smoke`.
//! Independent smoke entry driving `HitAreaRegistry` against a real `LayerService`.

use tg_core_geometry::{Rect, Size};
use tg_core_input::{
  EventEnvelope, EventSeq, ModifiersState, MouseButton, MouseEventKind, PointerEvent,
  ScrollDirection,
};
use tg_service_hit_area::{HitAreaEvent, HitAreaOptions, HitAreaRegistry};
use tg_service_layer::{LayerBand, LayerGroupId, LayerService, LayerSpec};

fn main() {
  let mut layers = LayerService::new();
  layers.resize_physical(60, 20);

  let base = layers.create_layer(LayerSpec::new(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    Rect {
      x: 0,
      y: 0,
      width: 60,
      height: 20,
    },
  ));
  let mut hud_spec = LayerSpec::new(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    Rect {
      x: 0,
      y: 0,
      width: 60,
      height: 20,
    },
  );
  hud_spec.layer_order = 5;
  hud_spec.opaque = false;
  let hud = layers.create_layer(hud_spec);

  let mut modal_spec = LayerSpec::new(
    LayerGroupId::OVERLAY,
    LayerBand::Overlay,
    Rect {
      x: 20,
      y: 4,
      width: 20,
      height: 8,
    },
  );
  modal_spec.opaque = true;
  let modal = layers.create_layer(modal_spec);

  let mut registry = HitAreaRegistry::new();
  let action_btn = registry.create(HitAreaOptions::new().with_hover_move(true).with_drag(true));
  let passthrough_badge = registry.create(HitAreaOptions::new().with_passthrough(true));

  registry.begin_frame();
  assert!(registry.register_rect(
    action_btn,
    base,
    Rect {
      x: 4,
      y: 2,
      width: 12,
      height: 3,
    },
    &layers,
  ));
  assert!(registry.register_at(
    passthrough_badge,
    hud,
    (4, 2),
    Size {
      width: 12,
      height: 3,
    },
    &layers,
  ));

  // Passthrough badge forwards scroll and press through to the underlying button.
  let scroll = EventEnvelope::new(
    EventSeq(1),
    1,
    PointerEvent {
      kind: MouseEventKind::Scroll,
      button: None,
      scroll: Some(ScrollDirection::Up),
      position: Some((6, 3)),
      modifiers: ModifiersState::default(),
    },
  );
  let scroll_events = registry.handle_pointer(&scroll);
  assert_eq!(scroll_events.len(), 2);
  assert_eq!(scroll_events[0].payload.id(), passthrough_badge);
  assert_eq!(scroll_events[1].payload.id(), action_btn);

  // Press, drag outside, return inside, and release to produce Click.
  let press = EventEnvelope::new(
    EventSeq(2),
    1,
    PointerEvent {
      kind: MouseEventKind::Press,
      button: Some(MouseButton::Left),
      scroll: None,
      position: Some((6, 3)),
      modifiers: ModifiersState::default(),
    },
  );
  let press_events = registry.handle_pointer(&press);
  assert!(press_events.iter().any(|ev| matches!(
    ev.payload,
    HitAreaEvent::Press {
      id,
      button: MouseButton::Left,
      local: (2, 1),
      ..
    } if id == action_btn
  )));

  let drag = EventEnvelope::new(
    EventSeq(3),
    1,
    PointerEvent {
      kind: MouseEventKind::Drag,
      button: Some(MouseButton::Left),
      scroll: None,
      position: Some((50, 15)),
      modifiers: ModifiersState::default(),
    },
  );
  let drag_events = registry.handle_pointer(&drag);
  assert!(drag_events.iter().any(|ev| matches!(
    ev.payload,
    HitAreaEvent::Drag {
      id,
      local: (11, 2),
      ..
    } if id == action_btn
  )));

  let release = EventEnvelope::new(
    EventSeq(4),
    2,
    PointerEvent {
      kind: MouseEventKind::Release,
      button: Some(MouseButton::Left),
      scroll: None,
      position: Some((7, 3)),
      modifiers: ModifiersState::default(),
    },
  );
  let release_events = registry.handle_pointer(&release);
  assert!(release_events.iter().any(|ev| matches!(
    ev.payload,
    HitAreaEvent::Click {
      id,
      button: MouseButton::Left,
      local: (3, 1),
      ..
    } if id == action_btn
  )));
  assert_eq!(release_events[0].sequence, EventSeq(4));
  assert_eq!(release_events[0].frame, 2);

  // Higher opaque overlay blocks hits even without hit areas registered on it.
  let modal_btn = registry.create(HitAreaOptions::new());
  registry.begin_frame();
  assert!(registry.register_rect(
    action_btn,
    base,
    Rect {
      x: 20,
      y: 4,
      width: 10,
      height: 4,
    },
    &layers,
  ));
  let blocked_move = EventEnvelope::new(
    EventSeq(5),
    3,
    PointerEvent {
      kind: MouseEventKind::Move,
      button: None,
      scroll: None,
      position: Some((22, 5)),
      modifiers: ModifiersState::default(),
    },
  );
  let blocked_events = registry.handle_pointer(&blocked_move);
  assert!(blocked_events.iter().all(|ev| !matches!(
    ev.payload,
    HitAreaEvent::HoverEnter { id, .. } if id == action_btn
  )));

  // Registering a button on the opaque modal itself remains interactive.
  assert!(registry.register_rect(
    modal_btn,
    modal,
    Rect {
      x: 1,
      y: 1,
      width: 6,
      height: 2,
    },
    &layers,
  ));
  let modal_press = EventEnvelope::new(
    EventSeq(6),
    3,
    PointerEvent {
      kind: MouseEventKind::Press,
      button: Some(MouseButton::Left),
      scroll: None,
      position: Some((22, 5)),
      modifiers: ModifiersState::default(),
    },
  );
  let modal_events = registry.handle_pointer(&modal_press);
  assert!(modal_events.iter().any(|ev| matches!(
    ev.payload,
    HitAreaEvent::Press {
      id,
      local: (1, 0),
      ..
    } if id == modal_btn
  )));

  // Cancelling interactions closes hover and press cleanly with zero Click events.
  let cancelled = registry.cancel_interactions(EventSeq(7), 3);
  assert_eq!(cancelled.len(), 2);
  assert!(
    cancelled
      .iter()
      .all(|ev| !matches!(ev.payload, HitAreaEvent::Click { .. }))
  );

  println!(
    "hit_area ok: areas={} scroll_hits={} cancelled={}",
    registry.len(),
    scroll_events.len(),
    cancelled.len(),
  );
}
