use tg_core_geometry::{Rect, Size};
use tg_core_input::{
  EventEnvelope, EventSeq, ModifiersState, MouseButton, MouseEventKind, PointerEvent,
  ScrollDirection,
};
use tg_service_layer::{
  LayerBand, LayerGroupId, LayerId, LayerPointerPolicy, LayerService, LayerSpec,
};

use crate::{HitAreaEvent, HitAreaId, HitAreaOptions, HitAreaRegistry};

fn make_layers(width: u16, height: u16) -> (LayerService, LayerId) {
  let mut layers = LayerService::new();
  layers.resize_physical(width, height);
  let base = layers.create_layer(LayerSpec::new(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    Rect {
      x: 0,
      y: 0,
      width,
      height,
    },
  ));
  (layers, base)
}

fn pointer_env(
  seq: u64,
  frame: u64,
  kind: MouseEventKind,
  button: Option<MouseButton>,
  scroll: Option<ScrollDirection>,
  position: Option<(u16, u16)>,
  modifiers: ModifiersState,
) -> EventEnvelope<PointerEvent> {
  EventEnvelope::new(
    EventSeq(seq),
    frame,
    PointerEvent {
      kind,
      button,
      scroll,
      position,
      modifiers,
    },
  )
}

#[test]
fn lifecycle_queries_and_options_updates_behave_consistently() {
  let mut registry = HitAreaRegistry::new();
  assert!(registry.is_empty());
  assert_eq!(registry.len(), 0);
  assert!(!registry.exists(HitAreaId(99)));
  assert_eq!(registry.options(HitAreaId(99)), None);
  assert!(!registry.set_options(HitAreaId(99), HitAreaOptions::default()));
  assert!(!registry.remove(HitAreaId(99)));

  let a = registry.create(HitAreaOptions::new().with_hover_move(true));
  let b = registry.create(HitAreaOptions::new().with_drag(true).with_passthrough(true));
  assert_eq!(registry.len(), 2);
  assert!(registry.exists(a));
  assert_eq!(
    registry.options(b),
    Some(HitAreaOptions {
      hover_move: false,
      drag: true,
      passthrough: true,
    })
  );
  assert!(registry.set_options(a, HitAreaOptions::new().with_drag(true)));
  assert_eq!(registry.options(a).map(|opt| opt.drag), Some(true));
  assert!(registry.remove(a));
  assert!(!registry.exists(a));
  assert_eq!(registry.len(), 1);
  registry.clear();
  assert!(registry.is_empty());
}

#[test]
fn hover_enter_optional_move_and_leave_preserve_envelope_metadata() {
  let (layers, base) = make_layers(40, 12);
  let mut registry = HitAreaRegistry::new();
  let silent = registry.create(HitAreaOptions::new());
  let tracked = registry.create(HitAreaOptions::new().with_hover_move(true));

  registry.begin_frame();
  assert!(registry.register_rect(
    silent,
    base,
    Rect {
      x: 2,
      y: 2,
      width: 6,
      height: 2,
    },
    &layers,
  ));
  assert!(registry.register_rect(
    tracked,
    base,
    Rect {
      x: 12,
      y: 2,
      width: 6,
      height: 2,
    },
    &layers,
  ));
  assert_eq!(
    registry.registered_rect(silent),
    Some(Rect {
      x: 2,
      y: 2,
      width: 6,
      height: 2,
    })
  );

  let shift = ModifiersState {
    shift: true,
    ..Default::default()
  };

  // Enter silent area.
  let events = registry.handle_pointer(&pointer_env(
    11,
    4,
    MouseEventKind::Move,
    None,
    None,
    Some((3, 2)),
    shift,
  ));
  assert_eq!(
    events,
    vec![EventEnvelope::new(
      EventSeq(11),
      4,
      HitAreaEvent::HoverEnter {
        id: silent,
        local: (1, 0),
        modifiers: shift,
      },
    )]
  );
  assert!(registry.is_hovered(silent));
  assert_eq!(registry.hovered_ids(), vec![silent]);
  assert_eq!(registry.pointer_position(), Some((3, 2)));
  assert_eq!(registry.local_pointer_position(silent), Some((1, 0)));
  assert_eq!(registry.local_pointer_position(tracked), None);

  // Moving inside silent area does not emit HoverMove because hover_move is false.
  let events = registry.handle_pointer(&pointer_env(
    12,
    4,
    MouseEventKind::Move,
    None,
    None,
    Some((5, 3)),
    shift,
  ));
  assert!(events.is_empty());

  // Moving to tracked area emits HoverLeave(silent) then HoverEnter(tracked).
  let events = registry.handle_pointer(&pointer_env(
    13,
    5,
    MouseEventKind::Move,
    None,
    None,
    Some((13, 3)),
    ModifiersState::default(),
  ));
  assert_eq!(
    events,
    vec![
      EventEnvelope::new(
        EventSeq(13),
        5,
        HitAreaEvent::HoverLeave {
          id: silent,
          local: (5, 1),
          modifiers: ModifiersState::default(),
        },
      ),
      EventEnvelope::new(
        EventSeq(13),
        5,
        HitAreaEvent::HoverEnter {
          id: tracked,
          local: (1, 1),
          modifiers: ModifiersState::default(),
        },
      ),
    ]
  );

  // Moving inside tracked emits HoverMove with exact sequence and frame.
  let events = registry.handle_pointer(&pointer_env(
    14,
    5,
    MouseEventKind::Move,
    None,
    None,
    Some((15, 2)),
    shift,
  ));
  assert_eq!(
    events,
    vec![EventEnvelope::new(
      EventSeq(14),
      5,
      HitAreaEvent::HoverMove {
        id: tracked,
        local: (3, 0),
        modifiers: shift,
      },
    )]
  );
  assert_eq!(events[0].payload.id(), tracked);
}

#[test]
fn left_and_right_press_hold_release_and_click_work_independently() {
  let (layers, base) = make_layers(30, 10);
  let mut registry = HitAreaRegistry::new();
  let btn = registry.create(HitAreaOptions::new());
  registry.begin_frame();
  registry.register_rect(
    btn,
    base,
    Rect {
      x: 5,
      y: 3,
      width: 6,
      height: 2,
    },
    &layers,
  );

  let ctrl = ModifiersState {
    ctrl: true,
    ..Default::default()
  };
  let events = registry.handle_pointer(&pointer_env(
    20,
    7,
    MouseEventKind::Press,
    Some(MouseButton::Left),
    None,
    Some((7, 4)),
    ctrl,
  ));
  assert_eq!(
    events,
    vec![
      EventEnvelope::new(
        EventSeq(20),
        7,
        HitAreaEvent::HoverEnter {
          id: btn,
          local: (2, 1),
          modifiers: ctrl,
        },
      ),
      EventEnvelope::new(
        EventSeq(20),
        7,
        HitAreaEvent::Press {
          id: btn,
          button: MouseButton::Left,
          local: (2, 1),
          modifiers: ctrl,
        },
      ),
    ]
  );
  assert!(registry.is_pressed(btn, MouseButton::Left));
  assert!(!registry.is_pressed(btn, MouseButton::Right));

  // Right-press while left is held tracks both buttons independently.
  let events = registry.handle_pointer(&pointer_env(
    21,
    7,
    MouseEventKind::Press,
    Some(MouseButton::Right),
    None,
    Some((8, 4)),
    ModifiersState::default(),
  ));
  assert_eq!(
    events,
    vec![EventEnvelope::new(
      EventSeq(21),
      7,
      HitAreaEvent::Press {
        id: btn,
        button: MouseButton::Right,
        local: (3, 1),
        modifiers: ModifiersState::default(),
      },
    )]
  );
  assert!(registry.is_pressed(btn, MouseButton::Left));
  assert!(registry.is_pressed(btn, MouseButton::Right));

  // Hold left emits Hold only for left button.
  let events = registry.handle_pointer(&pointer_env(
    22,
    8,
    MouseEventKind::Hold,
    Some(MouseButton::Left),
    None,
    Some((7, 4)),
    ModifiersState::default(),
  ));
  assert_eq!(
    events,
    vec![EventEnvelope::new(
      EventSeq(22),
      8,
      HitAreaEvent::Hold {
        id: btn,
        button: MouseButton::Left,
        local: (2, 1),
        modifiers: ModifiersState::default(),
      },
    )]
  );

  // Release right inside emits Release(inside=true) + Click for right, keeping left pressed.
  let events = registry.handle_pointer(&pointer_env(
    23,
    8,
    MouseEventKind::Release,
    Some(MouseButton::Right),
    None,
    Some((6, 3)),
    ModifiersState::default(),
  ));
  assert_eq!(
    events,
    vec![
      EventEnvelope::new(
        EventSeq(23),
        8,
        HitAreaEvent::Release {
          id: btn,
          button: MouseButton::Right,
          local: (1, 0),
          inside: true,
          modifiers: ModifiersState::default(),
        },
      ),
      EventEnvelope::new(
        EventSeq(23),
        8,
        HitAreaEvent::Click {
          id: btn,
          button: MouseButton::Right,
          local: (1, 0),
          modifiers: ModifiersState::default(),
        },
      ),
    ]
  );
  assert!(registry.is_pressed(btn, MouseButton::Left));
  assert!(!registry.is_pressed(btn, MouseButton::Right));
}

#[test]
fn drag_outside_clamps_coordinates_and_only_inside_release_clicks() {
  let (layers, base) = make_layers(40, 20);
  let mut registry = HitAreaRegistry::new();
  let slider = registry.create(HitAreaOptions::new().with_drag(true));
  registry.begin_frame();
  registry.register_rect(
    slider,
    base,
    Rect {
      x: 10,
      y: 5,
      width: 6,
      height: 2,
    },
    &layers,
  );

  // Press inside, drag far outside, and release outside -> Release { inside: false } and no Click.
  registry.handle_pointer(&pointer_env(
    1,
    1,
    MouseEventKind::Press,
    Some(MouseButton::Left),
    None,
    Some((12, 5)),
    ModifiersState::default(),
  ));
  let drag_out = registry.handle_pointer(&pointer_env(
    2,
    1,
    MouseEventKind::Drag,
    Some(MouseButton::Left),
    None,
    Some((35, 19)),
    ModifiersState::default(),
  ));
  assert_eq!(
    drag_out,
    vec![
      EventEnvelope::new(
        EventSeq(2),
        1,
        HitAreaEvent::Drag {
          id: slider,
          button: MouseButton::Left,
          local: (5, 1),
          modifiers: ModifiersState::default(),
        },
      ),
      EventEnvelope::new(
        EventSeq(2),
        1,
        HitAreaEvent::HoverLeave {
          id: slider,
          local: (5, 1),
          modifiers: ModifiersState::default(),
        },
      ),
    ]
  );
  let release_out = registry.handle_pointer(&pointer_env(
    3,
    1,
    MouseEventKind::Release,
    Some(MouseButton::Left),
    None,
    Some((35, 19)),
    ModifiersState::default(),
  ));
  assert_eq!(
    release_out,
    vec![EventEnvelope::new(
      EventSeq(3),
      1,
      HitAreaEvent::Release {
        id: slider,
        button: MouseButton::Left,
        local: (5, 1),
        inside: false,
        modifiers: ModifiersState::default(),
      },
    )]
  );
  assert!(!registry.is_pressed(slider, MouseButton::Left));

  // Press inside, drag out, drag back in, then release inside -> Release { inside: true } + Click.
  registry.handle_pointer(&pointer_env(
    4,
    2,
    MouseEventKind::Press,
    Some(MouseButton::Left),
    None,
    Some((10, 5)),
    ModifiersState::default(),
  ));
  registry.handle_pointer(&pointer_env(
    5,
    2,
    MouseEventKind::Drag,
    Some(MouseButton::Left),
    None,
    Some((0, 0)),
    ModifiersState::default(),
  ));
  let drag_back = registry.handle_pointer(&pointer_env(
    6,
    2,
    MouseEventKind::Drag,
    Some(MouseButton::Left),
    None,
    Some((14, 6)),
    ModifiersState::default(),
  ));
  assert!(drag_back.iter().any(|ev| matches!(
    ev.payload,
    HitAreaEvent::Drag {
      id,
      local: (4, 1),
      ..
    } if id == slider
  )));
  let release_in = registry.handle_pointer(&pointer_env(
    7,
    2,
    MouseEventKind::Release,
    Some(MouseButton::Left),
    None,
    Some((14, 6)),
    ModifiersState::default(),
  ));
  assert_eq!(
    release_in,
    vec![
      EventEnvelope::new(
        EventSeq(7),
        2,
        HitAreaEvent::Release {
          id: slider,
          button: MouseButton::Left,
          local: (4, 1),
          inside: true,
          modifiers: ModifiersState::default(),
        },
      ),
      EventEnvelope::new(
        EventSeq(7),
        2,
        HitAreaEvent::Click {
          id: slider,
          button: MouseButton::Left,
          local: (4, 1),
          modifiers: ModifiersState::default(),
        },
      ),
    ]
  );
}

#[test]
fn z_order_passthrough_and_opaque_layer_blockers_resolve_accurately() {
  let mut layers = LayerService::new();
  layers.resize_physical(40, 20);

  let bottom = layers.create_layer(LayerSpec::new(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    Rect {
      x: 0,
      y: 0,
      width: 40,
      height: 20,
    },
  ));
  let mut middle_spec = LayerSpec::new(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    Rect {
      x: 0,
      y: 0,
      width: 40,
      height: 20,
    },
  );
  middle_spec.layer_order = 5;
  middle_spec.opaque = false;
  let middle = layers.create_layer(middle_spec);

  let mut top_spec = LayerSpec::new(
    LayerGroupId::OVERLAY,
    LayerBand::Overlay,
    Rect {
      x: 10,
      y: 4,
      width: 10,
      height: 6,
    },
  );
  top_spec.opaque = true;
  let opaque_overlay = layers.create_layer(top_spec);

  let mut registry = HitAreaRegistry::new();
  let bottom_area = registry.create(HitAreaOptions::new());
  let middle_pass = registry.create(HitAreaOptions::new().with_passthrough(true));

  registry.begin_frame();
  registry.register_rect(
    bottom_area,
    bottom,
    Rect {
      x: 0,
      y: 0,
      width: 30,
      height: 15,
    },
    &layers,
  );
  registry.register_rect(
    middle_pass,
    middle,
    Rect {
      x: 0,
      y: 0,
      width: 30,
      height: 15,
    },
    &layers,
  );

  // Outside opaque_overlay: transparent passthrough middle hits both middle and bottom in Z order.
  let events = registry.handle_pointer(&pointer_env(
    1,
    1,
    MouseEventKind::Scroll,
    None,
    Some(ScrollDirection::Down),
    Some((3, 3)),
    ModifiersState::default(),
  ));
  assert_eq!(
    events.iter().map(|ev| ev.payload.id()).collect::<Vec<_>>(),
    vec![middle_pass, bottom_area]
  );

  // Inside opaque_overlay (even with zero hit areas registered on it): both lower areas are blocked.
  let blocked = registry.handle_pointer(&pointer_env(
    2,
    1,
    MouseEventKind::Press,
    Some(MouseButton::Left),
    None,
    Some((12, 6)),
    ModifiersState::default(),
  ));
  assert!(blocked.is_empty());

  // Hiding the opaque overlay and syncing blockers restores hits underneath.
  layers.set_layer_visible(opaque_overlay, false);
  registry.sync_layer_blockers(&layers, LayerGroupId::OVERLAY);
  let unblocked = registry.handle_pointer(&pointer_env(
    3,
    1,
    MouseEventKind::Press,
    Some(MouseButton::Left),
    None,
    Some((12, 6)),
    ModifiersState::default(),
  ));
  assert_eq!(
    unblocked
      .iter()
      .filter_map(|ev| match ev.payload {
        HitAreaEvent::Press { id, .. } => Some(id),
        _ => None,
      })
      .collect::<Vec<_>>(),
    vec![middle_pass, bottom_area]
  );

  // Re-showing the opaque overlay before Release prevents a false Click on obscured targets.
  layers.set_layer_visible(opaque_overlay, true);
  registry.sync_layer_blockers(&layers, LayerGroupId::OVERLAY);
  let release = registry.handle_pointer(&pointer_env(
    4,
    1,
    MouseEventKind::Release,
    Some(MouseButton::Left),
    None,
    Some((12, 6)),
    ModifiersState::default(),
  ));
  assert!(
    release
      .iter()
      .all(|ev| !matches!(ev.payload, HitAreaEvent::Click { .. }))
  );
  assert!(release.iter().any(|ev| matches!(
    ev.payload,
    HitAreaEvent::Release {
      id,
      inside: false,
      ..
    } if id == bottom_area
  )));
}

#[test]
fn explicit_blocker_interleaves_with_same_layer_registration_order() {
  let (layers, base) = make_layers(30, 10);
  let mut registry = HitAreaRegistry::new();
  let back = registry.create(HitAreaOptions::new());
  let front = registry.create(HitAreaOptions::new());

  registry.begin_frame();
  registry.register_rect(
    back,
    base,
    Rect {
      x: 0,
      y: 0,
      width: 20,
      height: 10,
    },
    &layers,
  );
  assert!(registry.register_blocker(
    base,
    Rect {
      x: 5,
      y: 2,
      width: 10,
      height: 5,
    },
    &layers,
  ));
  registry.register_rect(
    front,
    base,
    Rect {
      x: 7,
      y: 3,
      width: 4,
      height: 2,
    },
    &layers,
  );

  // Hitting front succeeds above the blocker.
  let hit_front = registry.handle_pointer(&pointer_env(
    1,
    1,
    MouseEventKind::Move,
    None,
    None,
    Some((8, 3)),
    ModifiersState::default(),
  ));
  assert_eq!(hit_front.len(), 1);
  assert_eq!(hit_front[0].payload.id(), front);

  // Hitting the blocker area (outside front) blocks back.
  let hit_blocker = registry.handle_pointer(&pointer_env(
    2,
    1,
    MouseEventKind::Move,
    None,
    None,
    Some((5, 2)),
    ModifiersState::default(),
  ));
  assert_eq!(
    hit_blocker,
    vec![EventEnvelope::new(
      EventSeq(2),
      1,
      HitAreaEvent::HoverLeave {
        id: front,
        local: (0, 0),
        modifiers: ModifiersState::default(),
      },
    )]
  );

  // Hitting outside the blocker reaches back.
  let hit_back = registry.handle_pointer(&pointer_env(
    3,
    1,
    MouseEventKind::Move,
    None,
    None,
    Some((1, 1)),
    ModifiersState::default(),
  ));
  assert_eq!(hit_back.len(), 1);
  assert_eq!(hit_back[0].payload.id(), back);
}

#[test]
fn clipping_and_negative_signed_origins_preserve_exact_local_coordinates() {
  let mut layers = LayerService::new();
  layers.resize_physical(40, 20);
  let group = layers.create_group(
    Rect {
      x: 10,
      y: 5,
      width: 20,
      height: 10,
    },
    1,
  );
  let mut spec = LayerSpec::new(
    group,
    LayerBand::Session,
    Rect {
      x: 2,
      y: 3,
      width: 12,
      height: 6,
    },
  );
  spec.scroll_y = 2;
  let layer = layers.create_layer(spec);

  let mut registry = HitAreaRegistry::new();
  let scrolled_item = registry.create(HitAreaOptions::new());
  let offscreen_item = registry.create(HitAreaOptions::new());

  registry.begin_frame();
  // Physical clip is x: 12..24, y: 8..14; content_origin is (12, 6).
  // Registering at signed origin (-3, 0) with size (8, 5) gives unclipped physical origin (9, 6),
  // clipped to x: 12..17, y: 8..11 (5x3 visible cells).
  assert!(registry.register_at(
    scrolled_item,
    layer,
    (-3, 0),
    Size {
      width: 8,
      height: 5,
    },
    &layers,
  ));
  assert_eq!(
    registry.registered_rect(scrolled_item),
    Some(Rect {
      x: 12,
      y: 8,
      width: 5,
      height: 3,
    })
  );
  // Completely outside clip returns false.
  assert!(!registry.register_at(
    offscreen_item,
    layer,
    (-20, -20),
    Size {
      width: 5,
      height: 5,
    },
    &layers,
  ));

  // Top-left visible cell (12, 8) maps to local (12 - 9, 8 - 6) = (3, 2).
  let events = registry.handle_pointer(&pointer_env(
    1,
    1,
    MouseEventKind::Move,
    None,
    None,
    Some((12, 8)),
    ModifiersState::default(),
  ));
  assert_eq!(
    events,
    vec![EventEnvelope::new(
      EventSeq(1),
      1,
      HitAreaEvent::HoverEnter {
        id: scrolled_item,
        local: (3, 2),
        modifiers: ModifiersState::default(),
      },
    )]
  );
}

#[test]
fn end_frame_and_cancel_interactions_clean_up_without_false_clicks() {
  let (layers, base) = make_layers(30, 10);
  let mut registry = HitAreaRegistry::new();
  let a = registry.create(HitAreaOptions::new());
  let b = registry.create(HitAreaOptions::new());

  registry.begin_frame();
  registry.register_rect(
    a,
    base,
    Rect {
      x: 1,
      y: 1,
      width: 5,
      height: 2,
    },
    &layers,
  );
  registry.register_rect(
    b,
    base,
    Rect {
      x: 10,
      y: 1,
      width: 5,
      height: 2,
    },
    &layers,
  );
  registry.handle_pointer(&pointer_env(
    1,
    1,
    MouseEventKind::Press,
    Some(MouseButton::Left),
    None,
    Some((2, 1)),
    ModifiersState::default(),
  ));
  assert!(registry.is_hovered(a));
  assert!(registry.is_pressed(a, MouseButton::Left));

  // Next frame: `a` disappears (not registered), `b` remains.
  registry.begin_frame();
  registry.register_rect(
    b,
    base,
    Rect {
      x: 10,
      y: 1,
      width: 5,
      height: 2,
    },
    &layers,
  );
  let end_events = registry.end_frame(EventSeq(2), 2);
  assert_eq!(
    end_events,
    vec![EventEnvelope::new(
      EventSeq(2),
      2,
      HitAreaEvent::HoverLeave {
        id: a,
        local: (1, 0),
        modifiers: ModifiersState::default(),
      },
    )]
  );
  assert!(!registry.is_hovered(a));
  assert!(!registry.is_pressed(a, MouseButton::Left));

  // Hover and press `b`, then cancel all interactions (focus lost / occlusion).
  registry.handle_pointer(&pointer_env(
    3,
    2,
    MouseEventKind::Press,
    Some(MouseButton::Left),
    None,
    Some((12, 2)),
    ModifiersState::default(),
  ));
  let cancelled = registry.cancel_interactions(EventSeq(4), 2);
  assert_eq!(
    cancelled,
    vec![
      EventEnvelope::new(
        EventSeq(4),
        2,
        HitAreaEvent::HoverLeave {
          id: b,
          local: (2, 1),
          modifiers: ModifiersState::default(),
        },
      ),
      EventEnvelope::new(
        EventSeq(4),
        2,
        HitAreaEvent::Release {
          id: b,
          button: MouseButton::Left,
          local: (2, 1),
          inside: false,
          modifiers: ModifiersState::default(),
        },
      ),
    ]
  );
  assert!(!registry.is_hovered(b));
  assert!(!registry.is_pressed(b, MouseButton::Left));
  assert_eq!(registry.pointer_position(), None);
}

#[test]
fn layer_pointer_policy_decouples_blocking_from_visual_opacity() {
  let mut layers = LayerService::new();
  layers.resize_physical(40, 20);

  let base = layers.create_layer(LayerSpec::new(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    Rect {
      x: 0,
      y: 0,
      width: 40,
      height: 20,
    },
  ));

  // Visually opaque slice with Passthrough policy does not block hits beneath its blank area.
  let mut opaque_pass_spec = LayerSpec::new(
    LayerGroupId::OVERLAY,
    LayerBand::Overlay,
    Rect {
      x: 2,
      y: 2,
      width: 12,
      height: 6,
    },
  );
  opaque_pass_spec.opaque = true;
  opaque_pass_spec.pointer_policy = LayerPointerPolicy::Passthrough;
  let opaque_pass_layer = layers.create_layer(opaque_pass_spec);

  // Visually transparent slice with Block policy blocks hits beneath it.
  let mut transparent_block_spec = LayerSpec::new(
    LayerGroupId::OVERLAY,
    LayerBand::Overlay,
    Rect {
      x: 20,
      y: 2,
      width: 12,
      height: 6,
    },
  );
  transparent_block_spec.opaque = false;
  transparent_block_spec.pointer_policy = LayerPointerPolicy::Block;
  let _transparent_block_layer = layers.create_layer(transparent_block_spec);

  let mut registry = HitAreaRegistry::new();
  let under_left = registry.create(HitAreaOptions::new());
  let under_right = registry.create(HitAreaOptions::new());
  let popup_close = registry.create(HitAreaOptions::new());

  registry.begin_frame();
  assert!(registry.register_rect(
    under_left,
    base,
    Rect {
      x: 2,
      y: 2,
      width: 12,
      height: 6,
    },
    &layers,
  ));
  assert!(registry.register_rect(
    under_right,
    base,
    Rect {
      x: 20,
      y: 2,
      width: 12,
      height: 6,
    },
    &layers,
  ));
  assert!(registry.register_rect(
    popup_close,
    opaque_pass_layer,
    Rect {
      x: 1,
      y: 1,
      width: 3,
      height: 1,
    },
    &layers,
  ));

  // Explicit hit area on opaque+Passthrough slice intercepts and consumes.
  let hit_close = registry.dispatch_pointer(&pointer_env(
    1,
    1,
    MouseEventKind::Press,
    Some(MouseButton::Left),
    None,
    Some((4, 3)),
    ModifiersState::default(),
  ));
  assert!(hit_close.consumed);
  assert!(hit_close.events.iter().any(|ev| matches!(
    ev.payload,
    HitAreaEvent::Press { id, .. } if id == popup_close
  )));

  // Uncovered part of opaque+Passthrough slice passes through to `under_left`.
  let pass_through = registry.dispatch_pointer(&pointer_env(
    2,
    1,
    MouseEventKind::Press,
    Some(MouseButton::Right),
    None,
    Some((10, 5)),
    ModifiersState::default(),
  ));
  assert!(pass_through.consumed);
  assert!(pass_through.events.iter().any(|ev| matches!(
    ev.payload,
    HitAreaEvent::Press { id, .. } if id == under_left
  )));

  // Transparent+Block slice blocks `under_right`, absorbs the press, and leaves `under_left`.
  assert!(registry.point_is_absorbed((24, 4)));
  let blocked = registry.dispatch_pointer(&pointer_env(
    3,
    1,
    MouseEventKind::Press,
    Some(MouseButton::Left),
    None,
    Some((24, 4)),
    ModifiersState::default(),
  ));
  assert!(blocked.consumed);
  assert_eq!(blocked.events.len(), 1);
  assert!(matches!(
    blocked.events[0].payload,
    HitAreaEvent::HoverLeave { id, .. } if id == under_left
  ));
  assert!(!registry.is_pressed(under_right, MouseButton::Left));
}

#[test]
fn popup_group_ignores_the_session_blocker_and_keeps_its_own_z_order() {
  let (mut layers, base) = make_layers(40, 20);
  layers.layer_mut(base).unwrap().spec.opaque = true;
  let group = LayerGroupId::SYSTEM_POPUP;
  let mut observer_spec = LayerSpec::new(
    group,
    LayerBand::SystemPopup,
    Rect {
      x: 2,
      y: 2,
      width: 12,
      height: 6,
    },
  );
  observer_spec.pointer_policy = LayerPointerPolicy::Passthrough;
  let observer_layer = layers.create_layer(observer_spec);

  let mut blocker_spec = LayerSpec::new(
    group,
    LayerBand::SystemPopup,
    Rect {
      x: 8,
      y: 2,
      width: 10,
      height: 6,
    },
  );
  blocker_spec.layer_order = 1;
  blocker_spec.pointer_policy = LayerPointerPolicy::Block;
  layers.create_layer(blocker_spec);

  let mut registry = HitAreaRegistry::new();
  registry.set_blocker_group(Some(group));
  registry.begin_frame();
  let observer = registry.create(HitAreaOptions::new().with_passthrough(true));
  assert!(registry.register_at(
    observer,
    observer_layer,
    (0, 0),
    Size {
      width: 12,
      height: 6
    },
    &layers
  ));

  for (seq, point, expected) in [
    (1, (25, 2), false), // Outside the popup group.
    (2, (16, 3), true),  // Inside the blocking popup only.
    (3, (9, 3), true),   // Inside the blocker above the observer.
  ] {
    assert_eq!(registry.point_is_absorbed(point), expected);
    let outcome = registry.dispatch_pointer(&pointer_env(
      seq,
      1,
      MouseEventKind::Move,
      None,
      None,
      Some(point),
      ModifiersState::default(),
    ));
    assert_eq!(outcome.consumed, expected);
    assert!(outcome.events.is_empty());
  }

  let point = (5, 3);
  assert!(!registry.point_is_absorbed(point));
  let outcome = registry.dispatch_pointer(&pointer_env(
    4,
    1,
    MouseEventKind::Press,
    Some(MouseButton::Left),
    None,
    Some(point),
    ModifiersState::default(),
  ));
  assert!(!outcome.consumed);
  assert!(outcome.events.iter().any(|event| matches!(
    event.payload, HitAreaEvent::Press { id, local: (3, 1), .. } if id == observer
  )));
}

#[test]
fn blocker_scope_prunes_cached_groups_and_survives_frame_and_registry_clears() {
  let (mut layers, base) = make_layers(40, 20);
  layers.layer_mut(base).unwrap().spec.opaque = true;
  let group = LayerGroupId::SYSTEM_POPUP;
  let popup = layers.create_layer(LayerSpec::new(
    group,
    LayerBand::SystemPopup,
    Rect {
      x: 2,
      y: 2,
      width: 12,
      height: 6,
    },
  ));
  let blocker = Rect {
    x: 1,
    y: 1,
    width: 2,
    height: 2,
  };
  let outside = (25, 2);
  let inside = (3, 3);

  let mut registry = HitAreaRegistry::default();
  assert_eq!(registry.blocker_group(), None);
  assert!(registry.register_blocker(popup, blocker, &layers));
  assert!(registry.point_is_absorbed(outside));
  registry.set_blocker_group(Some(group));
  assert!(!registry.point_is_absorbed(outside));
  assert!(registry.point_is_absorbed(inside));

  registry.begin_frame();
  assert_eq!(registry.blocker_group(), Some(group));
  assert!(!registry.point_is_absorbed(inside));
  assert!(registry.register_blocker(popup, blocker, &layers));
  assert!(!registry.point_is_absorbed(outside));
  assert!(registry.point_is_absorbed(inside));

  registry.clear();
  assert_eq!(registry.blocker_group(), Some(group));
  assert!(!registry.point_is_absorbed(inside));
  assert!(registry.register_blocker(popup, blocker, &layers));
  assert!(!registry.point_is_absorbed(outside));

  registry.set_blocker_group(None);
  assert!(registry.register_blocker(popup, blocker, &layers));
  assert!(registry.point_is_absorbed(outside));
}

#[test]
fn dispatch_pointer_reports_exact_consumed_contract_across_all_transitions() {
  let mut layers = LayerService::new();
  layers.resize_physical(40, 20);
  let base = layers.create_layer(LayerSpec::new(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    Rect {
      x: 0,
      y: 0,
      width: 40,
      height: 20,
    },
  ));
  let mut block_spec = LayerSpec::new(
    LayerGroupId::OVERLAY,
    LayerBand::Overlay,
    Rect {
      x: 25,
      y: 10,
      width: 8,
      height: 4,
    },
  );
  block_spec.pointer_policy = LayerPointerPolicy::Block;
  let _block = layers.create_layer(block_spec);

  let mut registry = HitAreaRegistry::new();
  let button = registry.create(HitAreaOptions::new());
  let observer = registry.create(HitAreaOptions::new().with_passthrough(true));

  registry.begin_frame();
  registry.register_rect(
    button,
    base,
    Rect {
      x: 2,
      y: 2,
      width: 6,
      height: 2,
    },
    &layers,
  );
  registry.register_rect(
    observer,
    base,
    Rect {
      x: 12,
      y: 2,
      width: 6,
      height: 2,
    },
    &layers,
  );

  // Blank space is not absorbed or consumed.
  assert!(!registry.point_is_absorbed((0, 0)));
  let blank_move = registry.dispatch_pointer(&pointer_env(
    1,
    1,
    MouseEventKind::Move,
    None,
    None,
    Some((0, 0)),
    ModifiersState::default(),
  ));
  assert!(!blank_move.consumed);
  assert!(blank_move.events.is_empty());

  // Passthrough observer area emits events without consuming.
  assert!(!registry.point_is_absorbed((13, 2)));
  let obs_press = registry.dispatch_pointer(&pointer_env(
    2,
    1,
    MouseEventKind::Press,
    Some(MouseButton::Left),
    None,
    Some((13, 2)),
    ModifiersState::default(),
  ));
  assert!(!obs_press.consumed);
  assert!(!obs_press.events.is_empty());
  let obs_drag = registry.dispatch_pointer(&pointer_env(
    3,
    1,
    MouseEventKind::Drag,
    Some(MouseButton::Left),
    None,
    Some((0, 0)),
    ModifiersState::default(),
  ));
  assert!(!obs_drag.consumed);
  let obs_release = registry.dispatch_pointer(&pointer_env(
    4,
    1,
    MouseEventKind::Release,
    Some(MouseButton::Left),
    None,
    Some((0, 0)),
    ModifiersState::default(),
  ));
  assert!(!obs_release.consumed);

  // Blocking layer absorbs Scroll even without hit areas.
  assert!(registry.point_is_absorbed((26, 11)));
  let blocked_scroll = registry.dispatch_pointer(&pointer_env(
    5,
    1,
    MouseEventKind::Scroll,
    None,
    Some(ScrollDirection::Down),
    Some((26, 11)),
    ModifiersState::default(),
  ));
  assert!(blocked_scroll.consumed);
  assert!(blocked_scroll.events.is_empty());

  // Non-passthrough capture consumes Drag, Hold, and Release even when moved over blank space.
  assert!(registry.point_is_absorbed((3, 2)));
  let btn_press = registry.dispatch_pointer(&pointer_env(
    6,
    2,
    MouseEventKind::Press,
    Some(MouseButton::Left),
    None,
    Some((3, 2)),
    ModifiersState::default(),
  ));
  assert!(btn_press.consumed);

  let btn_drag_outside = registry.dispatch_pointer(&pointer_env(
    7,
    2,
    MouseEventKind::Drag,
    Some(MouseButton::Left),
    None,
    Some((0, 0)),
    ModifiersState::default(),
  ));
  assert!(btn_drag_outside.consumed);

  let btn_hold_outside = registry.dispatch_pointer(&pointer_env(
    8,
    2,
    MouseEventKind::Hold,
    Some(MouseButton::Left),
    None,
    Some((0, 0)),
    ModifiersState::default(),
  ));
  assert!(btn_hold_outside.consumed);

  let btn_release_outside = registry.dispatch_pointer(&pointer_env(
    9,
    2,
    MouseEventKind::Release,
    Some(MouseButton::Left),
    None,
    Some((0, 0)),
    ModifiersState::default(),
  ));
  assert!(btn_release_outside.consumed);
  assert!(
    btn_release_outside
      .events
      .iter()
      .all(|ev| !matches!(ev.payload, HitAreaEvent::Click { .. }))
  );

  // After capture ends, a follow-up Release over blank space is not consumed.
  let idle_release = registry.dispatch_pointer(&pointer_env(
    10,
    2,
    MouseEventKind::Release,
    Some(MouseButton::Left),
    None,
    Some((0, 0)),
    ModifiersState::default(),
  ));
  assert!(!idle_release.consumed);
}
