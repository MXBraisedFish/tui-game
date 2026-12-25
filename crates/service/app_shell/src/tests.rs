//! Exercise shell routing and timing boundaries through its public API.

use crate::*;
use std::time::{Duration, Instant};
use tg_core_input::{
  EventSeq, FunnelInputEvent, InputBackendKind, InputTrigger, Key, KeyState, KeyTransitionKind,
  MouseButton, MouseEventKind, TriggerPattern, TriggerTransition,
};

type InputLog = Vec<(&'static str, EventEnvelope<UnitEvent<u8>>)>;

#[derive(Default)]
struct InputProbe(Vec<InputTrigger>);

impl AppUnit<InputLog, u8, ()> for InputProbe {
  fn init(&mut self, ctx: &mut UnitContext<'_, InputLog, ()>) {
    ctx.set_actions(
      self
        .0
        .iter()
        .map(|&trigger| ActionBinding {
          pattern: TriggerPattern::single(trigger),
          action: tg_core_input::trigger_token(trigger),
          priority: 0,
        })
        .collect(),
    );
  }

  fn handle_event(
    &mut self,
    ctx: &mut UnitContext<'_, InputLog, ()>,
    event: &EventEnvelope<UnitEvent<u8>>,
  ) {
    let tag = ctx.tag();
    ctx.env_mut().push((tag, event.clone()));
    match event.payload {
      UnitEvent::Custom(1) => {
        ctx.set_raw_key_capture(false);
        ctx.set_actions_enabled(false);
      }
      UnitEvent::Custom(2) => {
        let input = ctx
          .input_subscription()
          .with_raw_keys(true)
          .with_text_input(true);
        ctx.set_input_subscription(input);
        ctx.set_mouse_enabled(true);
      }
      UnitEvent::Custom(3) => ctx.set_ime_lock(false),
      UnitEvent::Action(ref action) if tag == "activate" && action.state == KeyState::Pressed => {
        ctx.set_text_input_focus(true);
      }
      UnitEvent::Key(key) if tag == "suppress" && key.state == KeyState::Pressed => {
        ctx.suppress_text_this_frame();
      }
      UnitEvent::Pointer(pointer)
        if tag == "popup"
          && pointer.inside_viewport
          && pointer.event.kind == MouseEventKind::Press =>
      {
        ctx.consume_pointer()
      }
      UnitEvent::Key(_) => ctx.consume_pointer(),
      _ => {}
    }
  }
}

fn funnel(event: FunnelInputEvent) -> Sequenced<FunnelInputEvent> {
  Sequenced {
    seq: EventSeq(tg_service_async::next_event_seq()),
    event,
  }
}

fn pointer_frame(
  kind: MouseEventKind,
  button: Option<MouseButton>,
  column: u16,
) -> Sequenced<FunnelInputEvent> {
  funnel(FunnelInputEvent::Pointer(PointerEvent {
    kind,
    button,
    scroll: None,
    position: Some((column, 2)),
    modifiers: ModifiersState::default(),
  }))
}

fn key_frame(key: Key, kind: KeyTransitionKind) -> Sequenced<FunnelInputEvent> {
  funnel(FunnelInputEvent::Key(KeyTransition {
    key,
    kind,
    modifiers: ModifiersState::default(),
    source: InputBackendKind::Mock,
    synthetic: false,
  }))
}

fn committed_text(text: &str) -> Sequenced<FunnelInputEvent> {
  funnel(FunnelInputEvent::Text(TextInputEvent::Commit {
    text: text.into(),
    is_paste: false,
  }))
}

fn split(layout: &mut LayoutService) -> (ViewportId, ViewportId) {
  let left = pane(layout);
  let right = layout.allocate_viewport();
  layout
    .split_region(
      left,
      SplitAxis::Horizontal,
      right,
      RegionSize::Fixed(40),
      false,
    )
    .unwrap();
  (left, right)
}

fn frame_with_input(
  shell: &mut AppShell<InputLog, u8, ()>,
  services: &mut ShellServices<'_>,
  log: &mut InputLog,
  input: &mut InputService,
  events: impl IntoIterator<Item = Sequenced<FunnelInputEvent>>,
  now: Instant,
) -> StepOutcome<()> {
  input.begin_frame();
  input.ingest_funnel_events(events);
  input.poll();
  shell.sync_input_actions(services, input);
  shell.step_tick(now, services, log, input.frame_events(), vec![], &[])
}

fn action_log(log: &InputLog) -> Vec<(&'static str, EventSeq, &LayeredActionEvent)> {
  log
    .iter()
    .filter_map(|(tag, event)| match &event.payload {
      UnitEvent::Action(action) => Some((*tag, event.sequence, action)),
      _ => None,
    })
    .collect()
}

#[test]
fn between_tick_release_precedes_fresh_press_with_its_original_sequence() {
  let now = Instant::now();
  let mut layout = LayoutService::new();
  let region = pane(&mut layout);
  let mut services = ShellServices {
    layout: &mut layout,
    layers: &mut LayerService::new(),
    actions: &mut ActionService::new(),
    frames: &mut FrameService::new(now),
  };
  let (mut shell, mut log, mut input) = (AppShell::new(), InputLog::new(), InputService::new());
  let page = shell.spawn_unit(
    UnitSpec::new("page", region, LayerBand::Session, 0),
    InputProbe(vec![InputTrigger::Key(Key::A)]),
    &mut services,
    &mut log,
  );
  frame_with_input(
    &mut shell,
    &mut services,
    &mut log,
    &mut input,
    [key_frame(Key::A, KeyTransitionKind::Press)],
    now,
  );
  let layer = shell.unit_action_layer(page).unwrap();
  services.actions.set_layer_enabled(layer, false);
  services.actions.set_layer_enabled(layer, true);
  let release = key_frame(Key::A, KeyTransitionKind::Release);
  let press = key_frame(Key::A, KeyTransitionKind::Press);
  let press_seq = press.seq;
  log.clear();
  frame_with_input(
    &mut shell,
    &mut services,
    &mut log,
    &mut input,
    [release, press],
    now,
  );
  let events = action_log(&log);
  assert_eq!(events.len(), 2);
  assert_eq!(
    (events[0].2.state, events[0].2.reason),
    (KeyState::Released, ActionTransitionReason::Disabled)
  );
  assert_eq!(
    (events[1].1, events[1].2.state),
    (press_seq, KeyState::Pressed)
  );
}

#[test]
fn action_edges_route_by_press_position_and_change_same_tier_focus() {
  use MouseEventKind::{Move, Press, Release};
  let now = Instant::now();
  let mut layout = LayoutService::new();
  let (left, right) = split(&mut layout);
  let mut services = ShellServices {
    layout: &mut layout,
    layers: &mut LayerService::new(),
    actions: &mut ActionService::new(),
    frames: &mut FrameService::new(now),
  };
  let (mut shell, mut log, mut input) = (AppShell::new(), InputLog::new(), InputService::new());
  let global = InputTrigger::Key(Key::Fn(4));
  let system = shell.spawn_unit(
    UnitSpec::new("system", left, LayerBand::SystemPopup, 100).with_mouse_enabled(false),
    InputProbe(vec![global]),
    &mut services,
    &mut log,
  );
  let left_click = InputTrigger::Mouse(MouseButton::Left);
  let right_click = InputTrigger::Mouse(MouseButton::Right);
  let back = InputTrigger::Mouse(MouseButton::Back);
  let key = InputTrigger::Key(Key::A);
  let local = |tag, region| {
    UnitSpec::new(tag, region, LayerBand::Session, 0)
      .with_occlusion_scope(OcclusionScope::Region(region))
  };
  let left_id = shell.spawn_unit(
    local("left", left),
    InputProbe(vec![left_click, right_click, back, key, global]),
    &mut services,
    &mut log,
  );
  let right_id = shell.spawn_unit(
    local("right", right),
    InputProbe(vec![left_click, right_click, back, key, global]),
    &mut services,
    &mut log,
  );
  assert!(shell.focus_region(left, &mut services, &mut log));
  assert_eq!(shell.focused_unit(), Some(left_id));
  services.frames.record_present(now);
  log.clear();

  let click = pointer_frame(Press, Some(MouseButton::Left), 70);
  let click_seq = click.seq;
  frame_with_input(
    &mut shell,
    &mut services,
    &mut log,
    &mut input,
    [click, pointer_frame(Move, None, 5)],
    now,
  );
  let edges = action_log(&log);
  assert_eq!(edges.len(), 1);
  assert_eq!(
    (edges[0].0, edges[0].1, edges[0].2.state),
    ("right", click_seq, KeyState::Pressed)
  );
  assert_eq!(shell.focused_unit(), Some(right_id));
  let focus_events: Vec<_> = log
    .iter()
    .filter_map(|(tag, event)| match event.payload {
      UnitEvent::FocusChanged { focused } => Some((*tag, focused, event.sequence, event.frame)),
      _ => None,
    })
    .collect();
  assert_eq!(
    focus_events
      .iter()
      .map(|(tag, focused, _, frame)| (*tag, *focused, *frame))
      .collect::<Vec<_>>(),
    [("left", false, 1), ("right", true, 1)]
  );
  assert!(focus_events[0].2 < focus_events[1].2);
  assert!(log.iter().any(|(tag, event)| *tag == "right"
    && event.frame == 1
    && event.sequence == click_seq
    && matches!(event.payload, UnitEvent::Pointer(_))));
  assert!(
    !log
      .iter()
      .any(|(tag, event)| *tag == "system" && matches!(event.payload, UnitEvent::Pointer(_)))
  );

  log.clear();
  let release = pointer_frame(Release, Some(MouseButton::Left), 5);
  let release_seq = release.seq;
  let first = pointer_frame(Press, Some(MouseButton::Left), 70);
  let first_seq = first.seq;
  let second = pointer_frame(Press, Some(MouseButton::Right), 5);
  let second_seq = second.seq;
  let key_press = key_frame(Key::A, KeyTransitionKind::Press);
  let key_seq = key_press.seq;
  let side = pointer_frame(Press, Some(MouseButton::Back), 70);
  let side_seq = side.seq;
  let system_press = key_frame(Key::Fn(4), KeyTransitionKind::Press);
  let system_seq = system_press.seq;
  frame_with_input(
    &mut shell,
    &mut services,
    &mut log,
    &mut input,
    [release, first, second, key_press, side, system_press],
    now,
  );
  assert_eq!(
    action_log(&log)
      .iter()
      .map(|(tag, seq, action)| (*tag, *seq, action.state))
      .collect::<Vec<_>>(),
    [
      ("right", release_seq, KeyState::Released),
      ("right", first_seq, KeyState::Pressed),
      ("left", second_seq, KeyState::Pressed),
      ("left", key_seq, KeyState::Pressed),
      ("left", side_seq, KeyState::Pressed),
      ("system", system_seq, KeyState::Pressed),
    ]
  );
  assert_eq!(shell.focused_region(), Some(left));
  assert_eq!(shell.ordered_units()[0], system);
  assert_eq!(
    shell.cycle_focus_region(&mut services, &mut log),
    Some(right)
  );
  assert_eq!(
    shell.cycle_focus_region(&mut services, &mut log),
    Some(left)
  );
}

#[test]
fn focus_edge_delivers_occluded_release_and_synthetic_raw_release_to_previous_owner() {
  let now = Instant::now();
  let mut layout = LayoutService::new();
  let (left, right) = split(&mut layout);
  let mut services = ShellServices {
    layout: &mut layout,
    layers: &mut LayerService::new(),
    actions: &mut ActionService::new(),
    frames: &mut FrameService::new(now),
  };
  let (mut shell, mut log, mut input) = (AppShell::new(), InputLog::new(), InputService::new());
  let cover = shell.spawn_unit(
    UnitSpec::new("cover", right, LayerBand::Overlay, 0)
      .with_occlusion(OcclusionPolicy::Opaque)
      .with_occlusion_scope(OcclusionScope::Region(left)),
    InputProbe::default(),
    &mut services,
    &mut log,
  );
  let page = shell.spawn_unit(
    UnitSpec::new("page", left, LayerBand::Session, 0)
      .with_occlusion_scope(OcclusionScope::Region(left))
      .with_raw_key_capture(true),
    InputProbe(vec![InputTrigger::Key(Key::A)]),
    &mut services,
    &mut log,
  );
  frame_with_input(
    &mut shell,
    &mut services,
    &mut log,
    &mut input,
    [key_frame(Key::A, KeyTransitionKind::Press)],
    now,
  );
  assert_eq!(shell.focused_unit(), Some(page));
  log.clear();

  let click = pointer_frame(MouseEventKind::Press, Some(MouseButton::Left), 70);
  let seq = click.seq;
  frame_with_input(
    &mut shell,
    &mut services,
    &mut log,
    &mut input,
    [click],
    now,
  );
  assert_eq!(shell.focused_unit(), Some(cover));
  assert!(shell.unit_occlusion(page).unwrap().input_blocked);
  assert!(!shell.focus_unit(page, &mut services, &mut log));
  let actions = action_log(&log);
  assert_eq!(actions.len(), 1);
  assert_eq!(
    (
      actions[0].0,
      actions[0].1,
      actions[0].2.state,
      actions[0].2.reason
    ),
    (
      "page",
      seq,
      KeyState::Released,
      ActionTransitionReason::Occluded
    )
  );
  assert!(log.iter().any(|(tag, event)| *tag == "page"
    && event.sequence != seq
    && matches!(
      event.payload,
      UnitEvent::Key(UnitKeyEvent {
        key: Key::A,
        state: KeyState::Released,
        synthetic: true,
        ..
      })
    )));
}

#[test]
fn subscriptions_gate_delivery_and_keep_lifecycle_releases_across_frames() {
  let now = Instant::now();
  let mut layout = LayoutService::new();
  let region = pane(&mut layout);
  let mut services = ShellServices {
    layout: &mut layout,
    layers: &mut LayerService::new(),
    actions: &mut ActionService::new(),
    frames: &mut FrameService::new(now),
  };
  let (mut shell, mut log, mut input) = (AppShell::new(), InputLog::new(), InputService::new());
  let unit = shell.push_route(
    region,
    UnitSpec::new("page", region, LayerBand::Session, 0)
      .with_occlusion_scope(OcclusionScope::Region(region))
      .with_mouse_enabled(false)
      .with_raw_key_capture(true)
      .with_ime_lock(true),
    InputProbe(vec![InputTrigger::Key(Key::A)]),
    &mut services,
    &mut log,
  );
  let text = || {
    funnel(FunnelInputEvent::Text(TextInputEvent::Commit {
      text: "abc".into(),
      is_paste: false,
    }))
  };
  let click = || pointer_frame(MouseEventKind::Press, Some(MouseButton::Left), 5);
  let outcome = frame_with_input(
    &mut shell,
    &mut services,
    &mut log,
    &mut input,
    [key_frame(Key::A, KeyTransitionKind::Press), click(), text()],
    now,
  );
  assert!(outcome.ime_locked && outcome.raw_key_capture_active && !outcome.text_input_active);
  assert!(
    log
      .iter()
      .all(|(_, event)| !matches!(event.payload, UnitEvent::Pointer(_) | UnitEvent::Text(_)))
  );
  assert_eq!(action_log(&log)[0].2.state, KeyState::Pressed);

  log.clear();
  let outcome = shell.step_tick(
    now,
    &mut services,
    &mut log,
    &[],
    vec![(UnitTarget::Unit(unit), 1)],
    &[],
  );
  assert!(!outcome.raw_key_capture_active);
  assert!(matches!(
    log.last().unwrap().1.payload,
    UnitEvent::Key(UnitKeyEvent {
      key: Key::A,
      state: KeyState::Released,
      synthetic: true,
      ..
    })
  ));
  log.clear();
  frame_with_input(
    &mut shell,
    &mut services,
    &mut log,
    &mut input,
    [key_frame(Key::A, KeyTransitionKind::Release)],
    now,
  );
  let actions = action_log(&log);
  assert_eq!(actions.len(), 1);
  assert_eq!(
    (actions[0].2.state, actions[0].2.reason),
    (KeyState::Released, ActionTransitionReason::Disabled)
  );
  assert!(
    !log
      .iter()
      .any(|(_, event)| matches!(event.payload, UnitEvent::Key(_)))
  );

  let outcome = shell.step_tick(
    now,
    &mut services,
    &mut log,
    &[],
    vec![(UnitTarget::Unit(unit), 2)],
    &[],
  );
  assert!(outcome.text_input_active && outcome.raw_key_capture_active && !outcome.ime_locked);
  log.clear();
  frame_with_input(
    &mut shell,
    &mut services,
    &mut log,
    &mut input,
    [key_frame(Key::B, KeyTransitionKind::Press), click(), text()],
    now,
  );
  assert!(
    log
      .iter()
      .any(|(_, event)| matches!(event.payload, UnitEvent::Pointer(_)))
  );
  assert!(
    log
      .iter()
      .any(|(_, event)| matches!(event.payload, UnitEvent::Text(_)))
  );
  let lost = seq(
    tg_service_async::next_event_seq(),
    InputFrameEvent::Window(WindowEvent::FocusChanged { focused: false }),
  );
  log.clear();
  shell.step_tick(now, &mut services, &mut log, &[lost], vec![], &[]);
  assert!(log.iter().any(|(_, event)| matches!(
    event.payload,
    UnitEvent::Key(UnitKeyEvent {
      key: Key::B,
      state: KeyState::Released,
      synthetic: true,
      ..
    })
  )));

  frame_with_input(
    &mut shell,
    &mut services,
    &mut log,
    &mut input,
    [key_frame(Key::C, KeyTransitionKind::Press)],
    now,
  );
  log.clear();
  shell.push_route(
    region,
    UnitSpec::new("replacement", region, LayerBand::Session, 0),
    InputProbe::default(),
    &mut services,
    &mut log,
  );
  assert!(log.iter().any(|(tag, event)| *tag == "page"
    && matches!(
      event.payload,
      UnitEvent::Key(UnitKeyEvent {
        key: Key::C,
        state: KeyState::Released,
        synthetic: true,
        ..
      })
    )));
}
use tg_service_layout::{
  DockNode, FloatingBase, FloatingPlacement, FloatingRegionSpec, RegionSize, SplitAxis,
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Seen {
  Start,
  Event(UnitEvent<u8>),
  Fixed,
  Frame,
  Render,
  Exit,
}

type Trace = Vec<(&'static str, Seen)>;

#[derive(Default)]
struct Probe {
  key: Option<Key>,
  task: Option<TaskId>,
}

fn log(ctx: &mut UnitContext<'_, Trace, u8>, event: Seen) {
  let tag = ctx.tag();
  ctx.env_mut().push((tag, event));
}

impl AppUnit<Trace, u8, u8> for Probe {
  fn init(&mut self, ctx: &mut UnitContext<'_, Trace, u8>) {
    log(ctx, Seen::Start);
    if let Some(key) = self.key {
      ctx.set_actions(vec![ActionBinding {
        action: ctx.tag().into(),
        priority: 0,
        pattern: TriggerPattern::single(InputTrigger::Key(key)),
      }]);
    }
    if let Some(task) = self.task {
      ctx.track_task(task);
    }
  }

  fn handle_event(
    &mut self,
    ctx: &mut UnitContext<'_, Trace, u8>,
    event: &EventEnvelope<UnitEvent<u8>>,
  ) {
    log(ctx, Seen::Event(event.payload.clone()));
    match &event.payload {
      UnitEvent::Custom(1) => {
        ctx.set_priority(100);
        ctx.set_text_input_focus(true);
        ctx.set_raw_key_capture(true);
        ctx.set_fixed_rate(Some(
          FixedRate::from_interval(Duration::from_millis(10)).unwrap(),
        ));
        ctx.set_target_fps(TargetFps::OnDemand);
        ctx.reset_fixed_accumulator();
        ctx.request_render();
        ctx.emit_command(7);
      }
      UnitEvent::Custom(2) => {
        ctx.set_actions_enabled(false);
        ctx.clear_actions();
      }
      UnitEvent::Custom(3) => {
        ctx.set_occlusion(OcclusionPolicy::Opaque);
        ctx.set_occlusion_scope(OcclusionScope::Region(ctx.region()));
        ctx.set_action_mask(Some(ActionMaskPolicy::Opaque));
      }
      _ => {}
    }
  }

  fn update(&mut self, ctx: &mut UnitContext<'_, Trace, u8>, _: Duration) {
    log(ctx, Seen::Fixed);
  }
  fn update_frame(&mut self, ctx: &mut UnitContext<'_, Trace, u8>, _: Duration, _: f64) {
    log(ctx, Seen::Frame);
  }
  fn render(
    &mut self,
    ctx: &mut UnitContext<'_, Trace, u8>,
    _: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    log(ctx, Seen::Render);
    Some(CursorAnchor::Physical { x: u16::MAX, y: 0 })
  }
  fn exit(&mut self, ctx: &mut UnitContext<'_, Trace, u8>) {
    log(ctx, Seen::Exit);
  }
}

fn pane(layout: &mut LayoutService) -> ViewportId {
  let id = layout.allocate_viewport();
  layout.set_dock_tree(Some(DockNode::Slot {
    id,
    size: RegionSize::Fill(1),
    visible: true,
  }));
  id
}

fn seq(seq: u64, event: InputFrameEvent) -> Sequenced<InputFrameEvent> {
  Sequenced {
    seq: EventSeq(seq),
    event,
  }
}

fn pointer(seq_num: u64, position: Option<(u16, u16)>) -> Sequenced<InputFrameEvent> {
  seq(
    seq_num,
    InputFrameEvent::Pointer(PointerEvent {
      kind: MouseEventKind::Press,
      button: Some(MouseButton::Left),
      scroll: None,
      position,
      modifiers: Default::default(),
    }),
  )
}

#[test]
fn empty_local_opaque_blocks_left_actions_and_hits_but_preserves_right_shortcuts() {
  let now = Instant::now();
  let (mut layout, mut layers, mut actions, mut frames) = (
    LayoutService::new(),
    LayerService::new(),
    ActionService::new(),
    FrameService::new(now),
  );
  let left = pane(&mut layout);
  let right = layout.allocate_viewport();
  layout
    .split_region(
      left,
      SplitAxis::Horizontal,
      right,
      RegionSize::Fixed(40),
      false,
    )
    .unwrap();
  let floating = layout.allocate_viewport();
  layout.upsert_floating_region(
    floating,
    FloatingRegionSpec {
      base: FloatingBase::Region(left),
      placement: FloatingPlacement::Full,
      visible: true,
    },
  );
  let (mut shell, mut trace) = (AppShell::new(), Trace::new());
  let mut services = ShellServices {
    layout: &mut layout,
    layers: &mut layers,
    actions: &mut actions,
    frames: &mut frames,
  };
  let left_id = shell.spawn_unit(
    UnitSpec::new("left", left, LayerBand::Session, 10),
    Probe {
      key: Some(Key::A),
      task: None,
    },
    &mut services,
    &mut trace,
  );
  let right_id = shell.spawn_unit(
    UnitSpec::new("right", right, LayerBand::Session, 9),
    Probe {
      key: Some(Key::B),
      task: None,
    },
    &mut services,
    &mut trace,
  );
  let cover = shell.spawn_unit(
    UnitSpec::new("cover", floating, LayerBand::Overlay, 20)
      .with_occlusion(OcclusionPolicy::Opaque)
      .with_occlusion_scope(OcclusionScope::Region(left)),
    Probe::default(),
    &mut services,
    &mut trace,
  );
  let left_layer = shell.unit_action_layer(left_id).unwrap();
  let right_layer = shell.unit_action_layer(right_id).unwrap();
  let overlay_layer = shell.unit_action_layer(cover).unwrap();
  assert!(!services.actions.is_layer_enabled(left_layer));
  assert!(services.actions.is_layer_enabled(right_layer));
  assert_eq!(
    services.actions.layer_mask_policy(overlay_layer),
    Some(ActionMaskPolicy::Transparent)
  );
  assert!(
    services
      .actions
      .layer_bindings(overlay_layer)
      .unwrap()
      .is_empty()
  );

  for key in [Key::A, Key::B] {
    services.actions.apply_trigger(InputTrigger::Key(key), true);
  }
  shell.step_tick(
    now,
    &mut services,
    &mut trace,
    &[pointer(2, Some((60, 1))), pointer(1, Some((3, 2)))],
    vec![(UnitTarget::Unit(left_id), 0)],
    &[],
  );
  let actions_seen: Vec<_> = trace
    .iter()
    .filter_map(|(tag, event)| match event {
      Seen::Event(UnitEvent::Action(action)) => Some((*tag, action.layer)),
      _ => None,
    })
    .collect();
  assert_eq!(actions_seen, [("right", right_layer)]);
  let hits: Vec<_> = trace
    .iter()
    .filter_map(|(tag, event)| match event {
      Seen::Event(UnitEvent::Pointer(pointer)) => Some((*tag, pointer.local)),
      _ => None,
    })
    .collect();
  assert_eq!(hits, [("cover", Some((3, 2))), ("right", Some((5, 1)))]);
  assert!(trace.contains(&("left", Seen::Event(UnitEvent::Custom(0)))));
  assert!(trace.contains(&("left", Seen::Frame)));
  assert!(!trace.contains(&("left", Seen::Render)));

  shell.set_unit_priority(cover, 0, &mut services, &mut trace);
  assert!(services.actions.is_layer_enabled(left_layer));
  assert!(!services.actions.is_layer_action_active(left_layer, "left"));
  services
    .actions
    .apply_trigger(InputTrigger::Key(Key::A), false);
  services
    .actions
    .apply_trigger(InputTrigger::Key(Key::A), true);
  assert!(services.actions.is_layer_action_active(left_layer, "left"));
}

#[test]
fn callback_edits_refresh_focus_capture_clock_and_action_policy() {
  let now = Instant::now();
  let (mut layout, mut layers, mut actions, mut frames) = (
    LayoutService::new(),
    LayerService::new(),
    ActionService::new(),
    FrameService::new(now),
  );
  let region = pane(&mut layout);
  let mut services = ShellServices {
    layout: &mut layout,
    layers: &mut layers,
    actions: &mut actions,
    frames: &mut frames,
  };
  let (mut shell, mut trace) = (AppShell::new(), Trace::new());
  let a = shell.spawn_unit(
    UnitSpec::new("a", region, LayerBand::Session, 0),
    Probe {
      key: Some(Key::A),
      task: None,
    },
    &mut services,
    &mut trace,
  );
  let b = shell.spawn_unit(
    UnitSpec::new("b", region, LayerBand::Session, 1)
      .with_text_input_focus(true)
      .with_raw_key_capture(true),
    Probe::default(),
    &mut services,
    &mut trace,
  );
  assert_eq!(shell.focused_unit(), Some(b));
  let outcome = shell.step_tick(
    now,
    &mut services,
    &mut trace,
    &[],
    vec![(UnitTarget::Unit(a), 1)],
    &[],
  );
  assert_eq!(outcome.commands, [(a, 7)]);
  assert!(outcome.text_input_active && outcome.raw_key_capture_active);
  assert_eq!(outcome.cursor, Some((94, 0)));
  assert_eq!(shell.focused_unit(), Some(a));
  assert_eq!(
    services
      .frames
      .policy(shell.unit_clock(a).unwrap())
      .unwrap()
      .target_fps,
    TargetFps::OnDemand
  );
  let press = seq(
    0,
    InputFrameEvent::Key {
      key: Key::A,
      state: KeyState::Pressed,
      modifiers: Default::default(),
      source: InputBackendKind::TerminalNative,
      synthetic: false,
    },
  );
  let key = seq(
    1,
    InputFrameEvent::Key {
      key: Key::A,
      state: KeyState::Held,
      modifiers: Default::default(),
      source: InputBackendKind::TerminalNative,
      synthetic: true,
    },
  );
  let text = seq(
    2,
    InputFrameEvent::Text(TextInputEvent::Commit {
      text: "a".into(),
      is_paste: false,
    }),
  );
  let deadline = now + Duration::from_millis(12);
  shell.step_tick(
    now + Duration::from_millis(10),
    &mut services,
    &mut trace,
    &[pointer(3, None), text, key, press],
    vec![(UnitTarget::Unit(a), 2), (UnitTarget::Unit(a), 3)],
    &[deadline],
  );
  assert!(trace.iter().any(|(tag,event)|*tag=="a" && matches!(event,Seen::Event(UnitEvent::Key(key)) if key.state==KeyState::Held && key.synthetic)));
  assert!(trace.iter().all(|(tag, event)| *tag != "b"
    || !matches!(event, Seen::Event(UnitEvent::Key(_) | UnitEvent::Text(_)))));
  assert!(trace.iter().any(|(tag,event)|*tag=="a" && matches!(event,Seen::Event(UnitEvent::Pointer(pointer)) if pointer.local.is_none() && !pointer.inside_viewport)));
  let layer = shell.unit_action_layer(a).unwrap();
  assert_eq!(
    services.actions.layer_mask_policy(layer),
    Some(ActionMaskPolicy::Opaque)
  );
  assert!(!services.actions.is_layer_enabled(layer));
  assert!(services.actions.layer_bindings(layer).unwrap().is_empty());
  let other = services.layout.allocate_viewport();
  assert!(shell.set_unit_region(a, other, &mut services, &mut trace));
  assert_eq!(
    services
      .layers
      .group_viewport_binding(shell.unit_layer_group(a).unwrap()),
    Some(other)
  );
  assert!(
    !services
      .frames
      .is_render_eligible(shell.unit_clock(a).unwrap())
      .unwrap()
  );
}

#[test]
fn parked_clock_does_not_wake_and_stale_generation_does_not_receive_custom() {
  let now = Instant::now();
  let (mut layout, mut layers, mut actions, mut frames) = (
    LayoutService::new(),
    LayerService::new(),
    ActionService::new(),
    FrameService::new(now),
  );
  let region = pane(&mut layout);
  let mut services = ShellServices {
    layout: &mut layout,
    layers: &mut layers,
    actions: &mut actions,
    frames: &mut frames,
  };
  let (mut shell, mut trace) = (AppShell::new(), Trace::new());
  let root = shell.push_route(
    region,
    UnitSpec::new("root", region, LayerBand::Session, 0)
      .with_timing(SessionTimingPolicy::new().with_fixed_rate(Some(FixedRate::hz(100).unwrap()))),
    Probe::default(),
    &mut services,
    &mut trace,
  );
  let root_clock = shell.unit_clock(root).unwrap();
  let details = UnitSpec::new("details", region, LayerBand::Session, 0)
    .with_timing(SessionTimingPolicy::new().with_target_fps(TargetFps::OnDemand));
  let first = shell.push_route(
    region,
    details,
    Probe {
      key: None,
      task: Some(TaskId(7)),
    },
    &mut services,
    &mut trace,
  );
  let (second, removed) =
    shell.replace_route(region, details, Probe::default(), &mut services, &mut trace);
  assert_ne!(first, second);
  assert_eq!(removed, Some((first, vec![TaskId(7)])));
  assert!(!trace.contains(&(
    "root",
    Seen::Event(UnitEvent::RouteActiveChanged { active: true })
  )));
  trace.clear();
  let result = shell.step_tick(
    now + Duration::from_millis(100),
    &mut services,
    &mut trace,
    &[],
    vec![(UnitTarget::Unit(first), 0), (UnitTarget::Unit(root), 0)],
    &[],
  );
  assert_eq!(result.next_wakeup_deadline, None);
  assert!(
    trace
      .iter()
      .all(|(tag, event)| *tag != "root" && *event != Seen::Event(UnitEvent::Custom(0)))
  );
  assert_eq!(
    shell.pop_route(region, &mut services, &mut trace),
    Some((second, vec![]))
  );
  assert_eq!(shell.unit_clock(root), Some(root_clock));
  assert_eq!(
    services.frames.policy(root_clock).unwrap().fixed_rate,
    Some(FixedRate::hz(100).unwrap())
  );
  assert!(
    shell
      .pop_route_keeping_root(region, &mut services, &mut trace)
      .is_none()
  );
}

#[test]
fn recorder_limits_combinations_and_cancels_without_extending_for_repeats() {
  let now = Instant::now();
  let mut recorder = TriggerRecorder::new();
  let a = InputTrigger::Key(Key::A);
  let b = InputTrigger::Mouse(MouseButton::Back);
  let c = InputTrigger::Key(Key::C);
  let d = InputTrigger::Mouse(MouseButton::Forward);
  for (ms, trigger) in [(0, a), (10, b), (20, c), (30, d), (90, c)] {
    assert!(
      recorder
        .record(
          now + Duration::from_millis(ms),
          TriggerTransition {
            trigger,
            pressed: true
          }
        )
        .is_none()
    );
  }
  assert_eq!(recorder.deadline(), Some(now + Duration::from_millis(100)));
  assert_eq!(
    recorder.poll(now + Duration::from_millis(100)),
    Some(TriggerPattern::triple(a, b, c).unwrap())
  );
  recorder.record(
    now + Duration::from_millis(101),
    TriggerTransition {
      trigger: d,
      pressed: true,
    },
  );
  assert!(recorder.cancel());
  assert!(!recorder.cancel());
  assert_eq!(recorder.deadline(), None);
}

#[test]
fn global_masks_keep_system_hotkeys_and_deliver_covered_viewport_changes() {
  let now = Instant::now();
  let (mut layout, mut layers, mut actions, mut frames) = (
    LayoutService::new(),
    LayerService::new(),
    ActionService::new(),
    FrameService::new(now),
  );
  let region = pane(&mut layout);
  let timing = SessionTimingPolicy::new().with_target_fps(TargetFps::limited(50).unwrap());
  let mut services = ShellServices {
    layout: &mut layout,
    layers: &mut layers,
    actions: &mut actions,
    frames: &mut frames,
  };
  let (mut shell, mut trace) = (AppShell::new(), Trace::new());
  let system = shell.spawn_unit(
    UnitSpec::new("system", region, LayerBand::HostChrome, i32::MAX),
    Probe {
      key: Some(Key::C),
      task: None,
    },
    &mut services,
    &mut trace,
  );
  let page = shell.spawn_unit(
    UnitSpec::new("page", region, LayerBand::Session, i32::MIN).with_timing(timing),
    Probe {
      key: Some(Key::A),
      task: None,
    },
    &mut services,
    &mut trace,
  );
  let overlay = shell.spawn_unit(
    UnitSpec::new("overlay", region, LayerBand::Overlay, 0)
      .with_occlusion(OcclusionPolicy::InputOnly),
    Probe::default(),
    &mut services,
    &mut trace,
  );
  assert_eq!(
    shell.unit_occlusion(page),
    Some(EntryOcclusion {
      input_blocked: true,
      render_occluded: false
    })
  );
  let overlay_action = shell.unit_action_layer(overlay).unwrap();
  assert_eq!(
    services.actions.layer_mask_policy(overlay_action),
    Some(ActionMaskPolicy::Opaque)
  );
  for (id, order) in [(system, u32::MAX), (overlay, 1 << 31), (page, 0)] {
    assert_eq!(
      services
        .layers
        .group_order_of(shell.unit_layer_group(id).unwrap()),
      Some(order)
    );
  }
  services
    .actions
    .apply_trigger(InputTrigger::Key(Key::C), true);
  services
    .actions
    .apply_trigger(InputTrigger::Key(Key::A), true);
  shell.step_tick(now, &mut services, &mut trace, &[], vec![], &[]);
  assert!(trace.contains(&("page", Seen::Render)));
  assert!(
    trace
      .iter()
      .any(|(tag, seen)| *tag == "system" && matches!(seen, Seen::Event(UnitEvent::Action(_))))
  );
  assert!(
    !trace
      .iter()
      .any(|(tag, seen)| *tag == "page" && matches!(seen, Seen::Event(UnitEvent::Action(_))))
  );
  assert!(shell.set_unit_occlusion(overlay, OcclusionPolicy::Opaque, &mut services, &mut trace));
  trace.clear();
  services.layout.resize_physical(60, 20);
  services.layout.resize_physical(40, 10);
  let window = seq(
    1,
    InputFrameEvent::Window(WindowEvent::Resized {
      width: 40,
      height: 10,
    }),
  );
  shell.step_tick(
    now + Duration::from_millis(20),
    &mut services,
    &mut trace,
    &[window],
    vec![],
    &[],
  );
  let changes: Vec<_> = trace
    .iter()
    .filter_map(|(tag, seen)| match seen {
      Seen::Event(UnitEvent::ViewportChanged { current, .. }) if *tag == "page" => {
        Some(current.width)
      }
      _ => None,
    })
    .collect();
  assert_eq!(changes, [60, 40]);
  assert!(trace.contains(&("page", Seen::Frame)));
  assert!(trace.contains(&(
    "page",
    Seen::Event(UnitEvent::Window(WindowEvent::Resized {
      width: 40,
      height: 10
    }))
  )));
  assert!(!trace.contains(&("page", Seen::Render)));
}

#[test]
fn focused_region_alone_controls_text_raw_keys_and_ime_but_releases_return_to_the_owner() {
  let now = Instant::now();
  let mut layout = LayoutService::new();
  let (left, right) = split(&mut layout);
  let mut services = ShellServices {
    layout: &mut layout,
    layers: &mut LayerService::new(),
    actions: &mut ActionService::new(),
    frames: &mut FrameService::new(now),
  };
  let (mut shell, mut log, mut input) = (AppShell::new(), InputLog::new(), InputService::new());
  let editor = shell.spawn_unit(
    UnitSpec::new("editor", left, LayerBand::Session, 10)
      .with_text_input_focus(true)
      .with_raw_key_capture(true)
      .with_ime_lock(true),
    InputProbe::default(),
    &mut services,
    &mut log,
  );
  let menu = shell.spawn_unit(
    UnitSpec::new("menu", right, LayerBand::Session, 0).with_ime_lock(true),
    InputProbe::default(),
    &mut services,
    &mut log,
  );
  assert_eq!(shell.focused_unit(), Some(editor));
  let outcome = frame_with_input(
    &mut shell,
    &mut services,
    &mut log,
    &mut input,
    [
      key_frame(Key::A, KeyTransitionKind::Press),
      committed_text("a"),
    ],
    now,
  );
  assert!(outcome.text_input_active && outcome.raw_key_capture_active && !outcome.ime_locked);
  assert!(
    log
      .iter()
      .any(|(tag, event)| *tag == "editor" && matches!(event.payload, UnitEvent::Text(_)))
  );

  assert!(shell.focus_unit(menu, &mut services, &mut log));
  log.clear();
  let outcome = frame_with_input(
    &mut shell,
    &mut services,
    &mut log,
    &mut input,
    [
      key_frame(Key::A, KeyTransitionKind::Release),
      key_frame(Key::B, KeyTransitionKind::Press),
      committed_text("b"),
    ],
    now,
  );
  assert!(!outcome.text_input_active && !outcome.raw_key_capture_active && outcome.ime_locked);
  assert!(!outcome.suppress_text_in_frame);
  let keys = log
    .iter()
    .filter_map(|(tag, event)| match event.payload {
      UnitEvent::Key(key) => Some((*tag, key.key, key.state)),
      _ => None,
    })
    .collect::<Vec<_>>();
  assert_eq!(keys, [("editor", Key::A, KeyState::Released)]);
  assert!(
    !log
      .iter()
      .any(|(_, event)| matches!(event.payload, UnitEvent::Text(_)))
  );
}

#[test]
fn pointerless_text_fallback_yields_to_a_modal_editor_without_mouse_delivery() {
  let now = Instant::now();
  let mut layout = LayoutService::new();
  let region = pane(&mut layout);
  let mut services = ShellServices {
    layout: &mut layout,
    layers: &mut LayerService::new(),
    actions: &mut ActionService::new(),
    frames: &mut FrameService::new(now),
  };
  let (mut shell, mut log, mut input) = (AppShell::new(), InputLog::new(), InputService::new());
  let spec = |tag, priority| {
    UnitSpec::new(tag, region, LayerBand::Overlay, priority)
      .with_mouse_enabled(false)
      .with_text_input_focus(true)
  };
  shell.spawn_unit(
    spec("fallback", 0),
    InputProbe::default(),
    &mut services,
    &mut log,
  );
  assert_eq!(shell.focused_unit(), None);
  let outcome = frame_with_input(
    &mut shell,
    &mut services,
    &mut log,
    &mut input,
    [committed_text("a")],
    now,
  );
  assert!(outcome.text_input_active);
  let modal = shell.spawn_unit(
    spec("modal", 10).with_occlusion(OcclusionPolicy::InputOnly),
    InputProbe::default(),
    &mut services,
    &mut log,
  );
  assert_eq!(shell.focused_unit(), Some(modal));
  let outcome = frame_with_input(
    &mut shell,
    &mut services,
    &mut log,
    &mut input,
    [committed_text("b")],
    now,
  );
  assert!(outcome.text_input_active);
  let recipients = log
    .iter()
    .filter_map(|(tag, event)| matches!(event.payload, UnitEvent::Text(_)).then_some(*tag))
    .collect::<Vec<_>>();
  assert_eq!(recipients, ["fallback", "modal"]);
}

#[test]
fn action_activating_text_input_suppresses_the_trigger_character_for_one_tick() {
  let now = Instant::now();
  let mut layout = LayoutService::new();
  let region = pane(&mut layout);
  let mut services = ShellServices {
    layout: &mut layout,
    layers: &mut LayerService::new(),
    actions: &mut ActionService::new(),
    frames: &mut FrameService::new(now),
  };
  let (mut shell, mut log, mut input) = (AppShell::new(), InputLog::new(), InputService::new());
  shell.spawn_unit(
    UnitSpec::new("activate", region, LayerBand::Session, 0).with_ime_lock(true),
    InputProbe(vec![InputTrigger::Key(Key::C)]),
    &mut services,
    &mut log,
  );
  let outcome = frame_with_input(
    &mut shell,
    &mut services,
    &mut log,
    &mut input,
    [
      key_frame(Key::C, KeyTransitionKind::Press),
      committed_text("c"),
    ],
    now,
  );
  assert!(outcome.text_input_active && outcome.suppress_text_in_frame && !outcome.ime_locked);
  assert!(
    !log
      .iter()
      .any(|(_, event)| matches!(event.payload, UnitEvent::Text(_)))
  );
  let outcome = frame_with_input(
    &mut shell,
    &mut services,
    &mut log,
    &mut input,
    [
      key_frame(Key::C, KeyTransitionKind::Release),
      committed_text("a"),
    ],
    now,
  );
  assert!(outcome.text_input_active && !outcome.suppress_text_in_frame);
  assert!(log.iter().any(|(_, event)| matches!(
    &event.payload, UnitEvent::Text(TextInputEvent::Commit { text, .. }) if text == "a"
  )));
}

#[test]
fn explicit_suppression_drops_only_subsequent_text_and_edits() {
  let now = Instant::now();
  let mut layout = LayoutService::new();
  let region = pane(&mut layout);
  let mut services = ShellServices {
    layout: &mut layout,
    layers: &mut LayerService::new(),
    actions: &mut ActionService::new(),
    frames: &mut FrameService::new(now),
  };
  let (mut shell, mut log, mut input) = (AppShell::new(), InputLog::new(), InputService::new());
  shell.spawn_unit(
    UnitSpec::new("suppress", region, LayerBand::Session, 0)
      .with_text_input_focus(true)
      .with_raw_key_capture(true),
    InputProbe::default(),
    &mut services,
    &mut log,
  );
  let first = committed_text("before");
  let first_seq = first.seq;
  let outcome = frame_with_input(
    &mut shell,
    &mut services,
    &mut log,
    &mut input,
    [
      first,
      key_frame(Key::C, KeyTransitionKind::Press),
      committed_text("after"),
      funnel(FunnelInputEvent::Text(TextInputEvent::Edit(
        tg_core_input::EditCommand::Enter,
      ))),
      key_frame(Key::C, KeyTransitionKind::Release),
    ],
    now,
  );
  assert!(outcome.suppress_text_in_frame && outcome.text_input_active);
  let delivered = log
    .iter()
    .filter_map(|(_, event)| matches!(event.payload, UnitEvent::Text(_)).then_some(event.sequence))
    .collect::<Vec<_>>();
  assert_eq!(delivered, [first_seq]);
  assert!(log.iter().any(
    |(_, event)| matches!(event.payload, UnitEvent::Key(key) if key.state == KeyState::Released)
  ));
}

#[test]
fn ime_lock_follows_focused_unit_under_transparent_system_hotkeys() {
  let now = Instant::now();
  let mut layout = LayoutService::new();
  let (left, right) = split(&mut layout);
  let mut services = ShellServices {
    layout: &mut layout,
    layers: &mut LayerService::new(),
    actions: &mut ActionService::new(),
    frames: &mut FrameService::new(now),
  };
  let (mut shell, mut log) = (AppShell::new(), InputLog::new());
  let _system = shell.spawn_unit(
    UnitSpec::new("system", left, LayerBand::SystemPopup, 1000)
      .with_mouse_enabled(false)
      .with_ime_lock(false),
    InputProbe::default(),
    &mut services,
    &mut log,
  );
  let left_unit = shell.spawn_unit(
    UnitSpec::new("left", left, LayerBand::Session, 100)
      .with_occlusion_scope(OcclusionScope::Region(left))
      .with_ime_lock(true),
    InputProbe::default(),
    &mut services,
    &mut log,
  );
  let right_unit = shell.spawn_unit(
    UnitSpec::new("right", right, LayerBand::Session, 100)
      .with_occlusion_scope(OcclusionScope::Region(right))
      .with_ime_lock(false),
    InputProbe::default(),
    &mut services,
    &mut log,
  );

  assert!(shell.focus_unit(left_unit, &mut services, &mut log));
  let outcome = shell.step_tick(now, &mut services, &mut log, &[], vec![], &[]);
  assert!(outcome.ime_locked);

  assert!(shell.focus_unit(right_unit, &mut services, &mut log));
  let outcome = shell.step_tick(now, &mut services, &mut log, &[], vec![], &[]);
  assert!(!outcome.ime_locked);
}

#[test]
fn passthrough_observes_outside_and_consumes_only_the_hit_pointer_event() {
  let now = Instant::now();
  let mut layout = LayoutService::new();
  let (left, right) = split(&mut layout);
  let mut services = ShellServices {
    layout: &mut layout,
    layers: &mut LayerService::new(),
    actions: &mut ActionService::new(),
    frames: &mut FrameService::new(now),
  };
  let (mut shell, mut log, mut input) = (AppShell::new(), InputLog::new(), InputService::new());
  let button = InputTrigger::Mouse(MouseButton::Left);
  let mut spawn = |name, region, priority, pass, bindings| {
    shell.spawn_unit(
      UnitSpec::new(name, region, LayerBand::Session, priority)
        .with_occlusion_scope(OcclusionScope::Region(region))
        .with_pointer_passthrough(pass),
      InputProbe(bindings),
      &mut services,
      &mut log,
    )
  };
  spawn("bottom", left, -1, false, vec![]);
  let page = spawn("left", left, 0, false, vec![button]);
  let right_page = spawn("right", right, 1, false, vec![button]);
  spawn("popup", left, 10, true, vec![]);
  assert_eq!(shell.focused_unit(), Some(right_page));
  log.clear();
  let press = pointer_frame(MouseEventKind::Press, Some(MouseButton::Left), 5);
  let movement = pointer_frame(MouseEventKind::Move, None, 6);
  let outside = pointer_frame(MouseEventKind::Press, Some(MouseButton::Right), 80);
  frame_with_input(
    &mut shell,
    &mut services,
    &mut log,
    &mut input,
    [press.clone(), movement.clone(), outside.clone()],
    now,
  );
  assert_eq!(shell.focused_unit(), Some(right_page));
  assert!(
    action_log(&log)
      .iter()
      .any(|(tag, seq, action)| *tag == "left"
        && *seq == press.seq
        && action.state == KeyState::Pressed)
  );
  assert!(
    services
      .actions
      .is_layer_pointer_eligible(shell.unit_action_layer(right_page).unwrap())
  );
  let delivered = |sequence| {
    log
      .iter()
      .filter_map(|(tag, event)| match event.payload {
        UnitEvent::Pointer(pointer) if event.sequence == sequence => {
          Some((*tag, pointer.inside_viewport, pointer.local))
        }
        _ => None,
      })
      .collect::<Vec<_>>()
  };
  assert_eq!(delivered(press.seq), [("popup", true, Some((5, 2)))]);
  assert_eq!(
    delivered(movement.seq),
    [("popup", true, Some((6, 2))), ("left", true, Some((6, 2)))]
  );
  assert!(matches!(
    delivered(outside.seq).as_slice(),
    [("popup", false, None), ("right", true, Some(_))]
  ));
  assert!(shell.focus_unit(page, &mut services, &mut log));
  log.clear();
  shell.step_tick(
    now,
    &mut services,
    &mut log,
    &[pointer(1000, None)],
    vec![],
    &[],
  );
  assert_eq!(delivered_pointer_tags(&log), ["popup", "left"]);
}

fn delivered_pointer_tags(log: &InputLog) -> Vec<&'static str> {
  log
    .iter()
    .filter_map(|(tag, event)| matches!(event.payload, UnitEvent::Pointer(_)).then_some(*tag))
    .collect()
}

#[test]
fn key_observers_keep_focus_text_and_release_ownership_with_modal_isolation() {
  let now = Instant::now();
  let mut layout = LayoutService::new();
  let region = pane(&mut layout);
  let mut services = ShellServices {
    layout: &mut layout,
    layers: &mut LayerService::new(),
    actions: &mut ActionService::new(),
    frames: &mut FrameService::new(now),
  };
  let (mut shell, mut log, mut input) = (AppShell::new(), InputLog::new(), InputService::new());
  shell.spawn_unit(
    UnitSpec::new("observer", region, LayerBand::Overlay, 20).with_input(
      InputSubscription::default()
        .with_pointer_passthrough(true)
        .with_observe_keys(true),
    ),
    InputProbe::default(),
    &mut services,
    &mut log,
  );
  let pressed = key_frame(Key::A, KeyTransitionKind::Press);
  let outcome = frame_with_input(
    &mut shell,
    &mut services,
    &mut log,
    &mut input,
    [pressed.clone()],
    now,
  );
  assert!(!outcome.raw_key_capture_active && !outcome.ime_locked);
  assert!(
    log
      .iter()
      .any(|(tag, event)| *tag == "observer" && event.sequence == pressed.seq)
  );

  let page = shell.spawn_unit(
    UnitSpec::new("editor", region, LayerBand::Session, 0)
      .with_raw_key_capture(true)
      .with_text_input_focus(true)
      .with_observe_keys(true)
      .with_ime_lock(true),
    InputProbe::default(),
    &mut services,
    &mut log,
  );
  log.clear();
  let pressed = key_frame(Key::B, KeyTransitionKind::Press);
  let text = funnel(FunnelInputEvent::Text(TextInputEvent::Commit {
    text: "b".into(),
    is_paste: false,
  }));
  let outcome = frame_with_input(
    &mut shell,
    &mut services,
    &mut log,
    &mut input,
    [pressed.clone(), text.clone()],
    now,
  );
  assert_eq!(shell.focused_unit(), Some(page));
  assert!(outcome.raw_key_capture_active && outcome.text_input_active && !outcome.ime_locked);
  let keys: Vec<_> = log
    .iter()
    .filter(|(_, event)| {
      event.sequence == pressed.seq && matches!(event.payload, UnitEvent::Key(_))
    })
    .map(|(tag, _)| *tag)
    .collect();
  assert_eq!(keys, ["observer", "editor"]);
  assert!(log.iter().any(|(tag, event)| *tag == "editor"
    && event.sequence == text.seq
    && matches!(event.payload, UnitEvent::Text(_))));
  assert!(
    !log
      .iter()
      .any(|(tag, event)| *tag == "observer" && matches!(event.payload, UnitEvent::Text(_)))
  );

  log.clear();
  shell.spawn_unit(
    UnitSpec::new("modal", region, LayerBand::Overlay, 30).with_occlusion(OcclusionPolicy::Opaque),
    InputProbe::default(),
    &mut services,
    &mut log,
  );
  assert!(log.iter().any(|(tag, event)| *tag == "editor"
    && matches!(event.payload, UnitEvent::Key(key) if key.key == Key::B && key.synthetic && key.state == KeyState::Released)));
  assert!(!log.iter().any(|(tag, event)| *tag == "observer"
    && matches!(event.payload, UnitEvent::Key(key) if key.synthetic)));
  log.clear();
  frame_with_input(
    &mut shell,
    &mut services,
    &mut log,
    &mut input,
    [
      key_frame(Key::C, KeyTransitionKind::Press),
      pointer_frame(MouseEventKind::Move, None, 5),
    ],
    now,
  );
  assert_eq!(delivered_pointer_tags(&log), ["modal"]);
  assert!(
    !log
      .iter()
      .any(|(_, e)| matches!(e.payload, UnitEvent::Key(_)))
  );
}
