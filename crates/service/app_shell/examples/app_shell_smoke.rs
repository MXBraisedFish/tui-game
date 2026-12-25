//! Exercise the public shell API with deterministic input and no terminal.
//!
//! Run with `cargo run --offline --locked -p tg-service-app-shell --example app_shell_smoke`.

use std::time::{Duration, Instant};
use tg_core_input::{
  EventSeq, FunnelInputEvent, InputTrigger, Key, KeyTransitionKind, MouseButton, MouseEventKind,
  TriggerPattern, TriggerTransition, trigger_token,
};
use tg_service_app_shell::*;
use tg_service_layout::{
  DockNode, FloatingBase, FloatingPlacement, FloatingRegionSpec, RegionSize, SplitAxis,
};

type Log = Vec<(&'static str, &'static str)>;

struct ExampleUnit {
  key: Option<Key>,
  task: Option<TaskId>,
}

impl AppUnit<Log, &'static str, &'static str> for ExampleUnit {
  fn init(&mut self, ctx: &mut UnitContext<'_, Log, &'static str>) {
    if let Some(key) = self.key {
      ctx.set_actions(vec![ActionBinding {
        pattern: TriggerPattern::single(InputTrigger::Key(key)),
        action: "shortcut".into(),
        priority: 0,
      }]);
    }
    if let Some(task) = self.task {
      ctx.track_task(task);
    }
    let tag = ctx.tag();
    ctx.env_mut().push((tag, "init"));
  }

  fn handle_event(
    &mut self,
    ctx: &mut UnitContext<'_, Log, &'static str>,
    event: &EventEnvelope<UnitEvent<&'static str>>,
  ) {
    let entry = match &event.payload {
      UnitEvent::Action(event) => {
        assert_eq!(event.action, "shortcut");
        "action"
      }
      UnitEvent::Pointer(pointer) => {
        assert!(pointer.inside_viewport);
        assert!(pointer.local.is_some());
        "pointer"
      }
      UnitEvent::Custom(value) => {
        if *value == "global" {
          ctx.set_occlusion_scope(OcclusionScope::Global);
        }
        ctx.emit_command(value);
        "custom"
      }
      UnitEvent::OcclusionChanged { current, .. } if current.render_occluded => "covered",
      UnitEvent::OcclusionChanged { .. } => "uncovered",
      UnitEvent::ViewportChanged { .. } => "viewport",
      UnitEvent::RouteActiveChanged { active: false } => "parked",
      UnitEvent::RouteActiveChanged { active: true } => "resumed",
      UnitEvent::Window(_) => "window",
      _ => return,
    };
    let tag = ctx.tag();
    ctx.env_mut().push((tag, entry));
  }

  fn update(&mut self, ctx: &mut UnitContext<'_, Log, &'static str>, dt: Duration) {
    assert_eq!(dt, Duration::from_millis(10));
    let tag = ctx.tag();
    ctx.env_mut().push((tag, "fixed"));
  }

  fn update_frame(
    &mut self,
    ctx: &mut UnitContext<'_, Log, &'static str>,
    _: Duration,
    alpha: f64,
  ) {
    assert!((0.0..1.0).contains(&alpha));
    let tag = ctx.tag();
    ctx.env_mut().push((tag, "frame"));
  }

  fn render(
    &mut self,
    ctx: &mut UnitContext<'_, Log, &'static str>,
    surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    assert_eq!(surface.layer_group, ctx.layer_group());
    assert_eq!(
      ctx.layout().group_viewport_rect(surface.region),
      surface.viewport
    );
    let (group, band) = (surface.layer_group, surface.band);
    let layer = surface
      .layers_mut()
      .ensure_primary_layer(group, band, 0, true, None);
    assert!(surface.layers().layer(layer).is_some());
    let tag = ctx.tag();
    ctx.env_mut().push((tag, "render"));
    Some(CursorAnchor::Local {
      x: u16::MAX,
      y: u16::MAX,
    })
  }

  fn exit(&mut self, ctx: &mut UnitContext<'_, Log, &'static str>) {
    let tag = ctx.tag();
    ctx.env_mut().push((tag, "exit"));
  }
}

fn click(seq: u64, x: u16, y: u16) -> Sequenced<InputFrameEvent> {
  Sequenced {
    seq: EventSeq(seq),
    event: InputFrameEvent::Pointer(PointerEvent {
      kind: MouseEventKind::Press,
      button: Some(MouseButton::Left),
      scroll: None,
      position: Some((x, y)),
      modifiers: Default::default(),
    }),
  }
}

fn main() {
  let now = Instant::now();
  let mut layout = LayoutService::new();
  layout.resize_physical(40, 12);
  let left = layout.allocate_viewport();
  let right = layout.allocate_viewport();
  let bar = layout.allocate_viewport();
  let overlay = layout.allocate_viewport();
  layout.set_dock_tree(Some(DockNode::Slot {
    id: left,
    size: RegionSize::Fill(1),
    visible: true,
  }));
  layout
    .split_region(left, SplitAxis::Vertical, bar, RegionSize::Fixed(2), true)
    .unwrap();
  layout
    .split_region(
      left,
      SplitAxis::Horizontal,
      right,
      RegionSize::Fixed(20),
      false,
    )
    .unwrap();
  layout.upsert_floating_region(
    overlay,
    FloatingRegionSpec {
      base: FloatingBase::Region(left),
      placement: FloatingPlacement::Full,
      visible: true,
    },
  );
  let mut services = ShellServices {
    layout: &mut layout,
    layers: &mut LayerService::new(),
    actions: &mut ActionService::new(),
    frames: &mut FrameService::new(now),
  };
  let (mut shell, mut log) = (AppShell::new(), Vec::new());
  let periodic = SessionTimingPolicy::new()
    .with_fixed_rate(Some(
      FixedRate::from_interval(Duration::from_millis(10)).unwrap(),
    ))
    .with_target_fps(TargetFps::limited(50).unwrap());
  let left_spec = UnitSpec::new("left", left, LayerBand::Session, 10).with_timing(periodic);
  let left_id = shell.push_route(
    left,
    left_spec,
    ExampleUnit {
      key: Some(Key::A),
      task: Some(TaskId(71)),
    },
    &mut services,
    &mut log,
  );
  let right_id = shell.push_route(
    right,
    UnitSpec::new("right", right, LayerBand::Session, 9),
    ExampleUnit {
      key: Some(Key::B),
      task: None,
    },
    &mut services,
    &mut log,
  );
  shell.spawn_unit(
    UnitSpec::new("bar", bar, LayerBand::HostChrome, 0),
    ExampleUnit {
      key: Some(Key::C),
      task: None,
    },
    &mut services,
    &mut log,
  );
  shell.step_tick(now, &mut services, &mut log, &[], vec![], &[]);
  log.clear();

  let cover = shell.spawn_unit(
    UnitSpec::new("cover", overlay, LayerBand::Overlay, 30)
      .with_occlusion(OcclusionPolicy::Opaque)
      .with_occlusion_scope(OcclusionScope::Region(left)),
    ExampleUnit {
      key: None,
      task: None,
    },
    &mut services,
    &mut log,
  );
  assert_eq!(shell.focused_unit(), Some(cover));
  let cover_actions = shell.unit_action_layer(cover).unwrap();
  let left_actions = shell.unit_action_layer(left_id).unwrap();
  let right_actions = shell.unit_action_layer(right_id).unwrap();
  assert_eq!(
    services.actions.layer_mask_policy(cover_actions),
    Some(ActionMaskPolicy::Transparent)
  );
  assert!(
    services
      .actions
      .layer_bindings(cover_actions)
      .unwrap()
      .is_empty()
  );
  assert!(!services.actions.is_layer_enabled(left_actions));
  assert!(services.actions.is_layer_enabled(right_actions));
  services.actions.begin_frame();
  for key in [Key::A, Key::B, Key::C] {
    services.actions.apply_trigger(InputTrigger::Key(key), true);
  }
  let window = Sequenced {
    seq: EventSeq(3),
    event: InputFrameEvent::Window(WindowEvent::FocusChanged { focused: true }),
  };
  let outcome = shell.step_tick(
    now + Duration::from_millis(20),
    &mut services,
    &mut log,
    &[click(2, 23, 3), click(1, 2, 3), window],
    vec![(UnitTarget::Broadcast, "message")],
    &[],
  );
  for entry in [
    ("left", "covered"),
    ("left", "custom"),
    ("left", "frame"),
    ("left", "window"),
    ("cover", "pointer"),
    ("right", "pointer"),
    ("right", "action"),
    ("bar", "action"),
  ] {
    assert!(log.contains(&entry), "missing {entry:?}");
  }
  for name in ["render", "pointer", "action"] {
    assert!(!log.contains(&("left", name)));
  }
  assert_eq!(
    log
      .iter()
      .filter(|&&entry| entry == ("left", "fixed"))
      .count(),
    2
  );
  assert!(outcome.commands.contains(&(left_id, "message")));
  assert_eq!(outcome.cursor, Some((19, 11)));

  let cover_group = shell.unit_layer_group(cover).unwrap();
  let left_group = shell.unit_layer_group(left_id).unwrap();
  shell.set_unit_priority(cover, -20, &mut services, &mut log);
  assert_eq!(shell.focused_unit(), Some(left_id));
  assert!(services.actions.is_layer_enabled(left_actions));
  assert!(
    !services
      .actions
      .is_layer_action_active(left_actions, "shortcut")
  );
  assert_eq!(services.actions.layer_priority(cover_actions), Some(-20));
  assert!(services.layers.group_order_of(cover_group) < services.layers.group_order_of(left_group));
  services
    .actions
    .apply_trigger(InputTrigger::Key(Key::A), false);
  services
    .actions
    .apply_trigger(InputTrigger::Key(Key::A), true);
  assert!(
    services
      .actions
      .is_layer_action_active(left_actions, "shortcut")
  );

  shell.set_unit_priority(cover, 30, &mut services, &mut log);
  assert!(shell.unit_occlusion(left_id).unwrap().render_occluded);
  assert_eq!(
    shell.unit_occlusion(right_id),
    Some(EntryOcclusion::default())
  );
  shell.step_tick(
    now + Duration::from_millis(40),
    &mut services,
    &mut log,
    &[],
    vec![(UnitTarget::Unit(cover), "global")],
    &[],
  );
  assert!(shell.unit_occlusion(right_id).unwrap().render_occluded);
  assert!(!services.actions.is_layer_enabled(right_actions));
  assert_eq!(
    services.actions.layer_mask_policy(cover_actions),
    Some(ActionMaskPolicy::Opaque)
  );
  shell.despawn_unit(cover, &mut services, &mut log);

  let retained_layer = services
    .layers
    .create_layer(tg_service_layer::LayerSpec::new(
      left_group,
      LayerBand::Session,
      Rect {
        x: 0,
        y: 0,
        width: 2,
        height: 1,
      },
    ));
  let second = shell.push_route(
    left,
    UnitSpec::new("details", left, LayerBand::Session, 10),
    ExampleUnit {
      key: None,
      task: None,
    },
    &mut services,
    &mut log,
  );
  assert_eq!(shell.active_route(right), Some(right_id));
  assert_eq!(shell.route_stack(left), &[left_id, second]);
  assert!(log.contains(&("left", "parked")));
  assert!(services.layers.layer(retained_layer).is_none());
  log.clear();
  shell.step_tick(
    now + Duration::from_millis(80),
    &mut services,
    &mut log,
    &[],
    vec![(UnitTarget::Unit(left_id), "parked")],
    &[],
  );
  assert!(log.iter().all(|(tag, _)| *tag != "left"));
  assert_eq!(
    shell.pop_route_keeping_root(left, &mut services, &mut log),
    Some((second, vec![]))
  );
  assert!(log.contains(&("left", "resumed")));
  assert_eq!(shell.active_route(left), Some(left_id));
  let clock = shell.unit_clock(left_id).unwrap();
  assert_eq!(
    shell.despawn_unit(left_id, &mut services, &mut log),
    Some(vec![TaskId(71)])
  );
  assert!(!services.layers.has_group(left_group));
  assert!(services.actions.layer_bindings(left_actions).is_none());
  assert!(!services.frames.contains_clock(clock));
  assert!(log.contains(&("left", "exit")));
  assert!(shell.despawn_all(&mut services, &mut log).is_empty());
  assert_eq!(services.frames.clock_count(), 0);

  let mut recorder = TriggerRecorder::new();
  let ctrl = InputTrigger::Key(Key::LeftCtrl);
  let back = InputTrigger::Mouse(MouseButton::Back);
  assert!(
    recorder
      .record(
        now,
        TriggerTransition {
          trigger: ctrl,
          pressed: true
        }
      )
      .is_none()
  );
  assert!(
    recorder
      .record(
        now + Duration::from_millis(30),
        TriggerTransition {
          trigger: back,
          pressed: true
        }
      )
      .is_none()
  );
  assert!(recorder.poll(now + Duration::from_millis(109)).is_none());
  assert_eq!(
    recorder.poll(now + Duration::from_millis(110)),
    Some(TriggerPattern::pair(ctrl, back).unwrap())
  );
  check_input_routing(now);
  println!(
    "app shell ok: scoped modal input, covered clocks, routes, cleanup, trigger debounce, sequenced split input, pointer passthrough, focused IME and text suppression"
  );
}

type RoutingLog = Vec<(&'static str, EventEnvelope<UnitEvent<()>>)>;

struct RoutedUnit(Vec<InputTrigger>);

impl AppUnit<RoutingLog, (), ()> for RoutedUnit {
  fn init(&mut self, ctx: &mut UnitContext<'_, RoutingLog, ()>) {
    ctx.set_actions(
      self
        .0
        .iter()
        .map(|&trigger| ActionBinding {
          pattern: TriggerPattern::single(trigger),
          action: trigger_token(trigger),
          priority: 0,
        })
        .collect(),
    );
  }

  fn handle_event(
    &mut self,
    ctx: &mut UnitContext<'_, RoutingLog, ()>,
    event: &EventEnvelope<UnitEvent<()>>,
  ) {
    let tag = ctx.tag();
    ctx.env_mut().push((tag, event.clone()));
    if tag == "popup"
      && matches!(event.payload, UnitEvent::Pointer(pointer) if pointer.inside_viewport && pointer.event.kind == MouseEventKind::Press)
    {
      ctx.consume_pointer();
    }
    if matches!(event.payload, UnitEvent::Key(key) if key.key == Key::Space && key.state == KeyState::Pressed)
    {
      ctx.set_text_input_focus(true);
    }
    if matches!(event.payload, UnitEvent::Custom(())) {
      ctx.set_input_subscription(
        InputSubscription::default()
          .with_actions(false)
          .with_mouse(false)
          .with_text_input(true),
      );
    }
  }
}

fn check_input_routing(now: Instant) {
  let mut layout = LayoutService::new();
  let left = layout.allocate_viewport();
  let right = layout.allocate_viewport();
  layout.set_dock_tree(Some(DockNode::Split {
    axis: SplitAxis::Horizontal,
    size: RegionSize::Fill(1),
    visible: true,
    children: [left, right]
      .into_iter()
      .map(|id| DockNode::Slot {
        id,
        size: RegionSize::Fill(1),
        visible: true,
      })
      .collect(),
  }));
  let mut services = ShellServices {
    layout: &mut layout,
    layers: &mut LayerService::new(),
    actions: &mut ActionService::new(),
    frames: &mut FrameService::new(now),
  };
  let (mut shell, mut log, mut input) = (AppShell::new(), RoutingLog::new(), InputService::new());
  let left_click = InputTrigger::Mouse(MouseButton::Left);
  let alternate = InputTrigger::Mouse(MouseButton::Right);
  let back = InputTrigger::Mouse(MouseButton::Back);
  let key = InputTrigger::Key(Key::Space);
  let system = shell.spawn_unit(
    UnitSpec::new("system", left, LayerBand::SystemPopup, 100).with_mouse_enabled(false),
    RoutedUnit(vec![InputTrigger::Key(Key::Fn(4))]),
    &mut services,
    &mut log,
  );
  let panel = |tag, region| {
    UnitSpec::new(tag, region, LayerBand::Session, 0)
      .with_occlusion_scope(OcclusionScope::Region(region))
      .with_raw_key_capture(true)
  };
  let left_id = shell.spawn_unit(
    panel("left", left),
    RoutedUnit(vec![left_click, alternate, back, key]),
    &mut services,
    &mut log,
  );
  let right_id = shell.spawn_unit(
    panel("right", right).with_ime_lock(true),
    RoutedUnit(vec![left_click, alternate, back, key]),
    &mut services,
    &mut log,
  );
  assert!(shell.focus_unit(left_id, &mut services, &mut log));
  services.frames.record_present(now);
  log.clear();

  let point = |kind, button, x| {
    FunnelInputEvent::Pointer(PointerEvent {
      kind,
      button,
      scroll: None,
      position: Some((x, 1)),
      modifiers: ModifiersState::default(),
    })
  };
  let press_key = |key| {
    FunnelInputEvent::Key(KeyTransition {
      key,
      kind: KeyTransitionKind::Press,
      modifiers: ModifiersState::default(),
      source: InputBackendKind::Mock,
      synthetic: false,
    })
  };
  let push = |input: &mut InputService, event| {
    let seq = EventSeq(tg_service_async::next_event_seq());
    input.push_funnel_event(Sequenced { seq, event });
    seq
  };
  input.begin_frame();
  let right_seq = push(
    &mut input,
    point(MouseEventKind::Press, Some(MouseButton::Left), 70),
  );
  push(&mut input, point(MouseEventKind::Move, None, 2));
  input.poll();
  shell.sync_input_actions(&mut services, &input);
  shell.step_tick(
    now,
    &mut services,
    &mut log,
    input.frame_events(),
    vec![],
    &[],
  );
  assert_eq!(shell.focused_unit(), Some(right_id));
  assert!(log.iter().any(|(tag, event)| *tag == "right"
    && matches!(event.payload, UnitEvent::FocusChanged { focused: true })));
  assert!(log.iter().any(|(tag, event)| *tag == "right" && event.frame == 1 && event.sequence == right_seq
    && matches!(&event.payload, UnitEvent::Action(action) if action.pattern.contains(left_click) && action.state == KeyState::Pressed)));
  assert!(
    !log
      .iter()
      .any(|(tag, event)| *tag == "left" && matches!(event.payload, UnitEvent::Action(_)))
  );

  log.clear();
  input.begin_frame();
  let drag_release = push(
    &mut input,
    point(MouseEventKind::Release, Some(MouseButton::Left), 2),
  );
  let right_seq = push(
    &mut input,
    point(MouseEventKind::Press, Some(MouseButton::Left), 70),
  );
  let left_seq = push(
    &mut input,
    point(MouseEventKind::Press, Some(MouseButton::Right), 2),
  );
  let side_seq = push(
    &mut input,
    point(MouseEventKind::Press, Some(MouseButton::Back), 70),
  );
  input.poll();
  shell.sync_input_actions(&mut services, &input);
  shell.step_tick(
    now,
    &mut services,
    &mut log,
    input.frame_events(),
    vec![],
    &[],
  );
  for (owner, seq, trigger, state) in [
    ("right", drag_release, left_click, KeyState::Released),
    ("right", right_seq, left_click, KeyState::Pressed),
    ("left", left_seq, alternate, KeyState::Pressed),
    ("left", side_seq, back, KeyState::Pressed),
  ] {
    assert!(log.iter().any(|(tag, event)| *tag == owner && event.sequence == seq
      && matches!(&event.payload, UnitEvent::Action(action) if action.pattern.contains(trigger) && action.state == state)));
  }
  assert!(
    !shell
      .step_tick(now, &mut services, &mut log, &[], vec![], &[])
      .ime_locked
  );
  assert_eq!(
    shell.cycle_focus_region(&mut services, &mut log),
    Some(right)
  );
  assert_eq!(shell.ordered_units()[0], system);
  let outcome = shell.step_tick(now, &mut services, &mut log, &[], vec![], &[]);
  assert!(outcome.ime_locked);

  let text = |value: &str| {
    FunnelInputEvent::Text(TextInputEvent::Commit {
      text: value.into(),
      is_paste: false,
    })
  };
  input.begin_frame();
  push(&mut input, press_key(Key::Space));
  push(&mut input, text(" "));
  input.poll();
  shell.sync_input_actions(&mut services, &input);
  let outcome = shell.step_tick(
    now,
    &mut services,
    &mut log,
    input.frame_events(),
    vec![(UnitTarget::Unit(right_id), ())],
    &[],
  );
  assert!(outcome.text_input_active && !outcome.ime_locked);
  assert!(outcome.suppress_text_in_frame);
  assert!(
    !log
      .iter()
      .any(|(_, event)| matches!(event.payload, UnitEvent::Text(_)))
  );
  assert!(log.iter().any(|(tag, event)| *tag == "right"
    && matches!(
      event.payload,
      UnitEvent::Key(UnitKeyEvent {
        key: Key::Space,
        state: KeyState::Released,
        synthetic: true,
        ..
      })
    )));
  let cover = shell.spawn_unit(
    UnitSpec::new("cover", left, LayerBand::Overlay, 20)
      .with_occlusion(OcclusionPolicy::Opaque)
      .with_occlusion_scope(OcclusionScope::Region(left)),
    RoutedUnit(vec![]),
    &mut services,
    &mut log,
  );
  log.clear();
  input.begin_frame();
  let text_seq = push(&mut input, text("a"));
  input.poll();
  shell.sync_input_actions(&mut services, &input);
  let outcome = shell.step_tick(
    now,
    &mut services,
    &mut log,
    input.frame_events(),
    vec![],
    &[],
  );
  assert!(!outcome.suppress_text_in_frame);
  assert!(log.iter().any(|(tag, event)| *tag == "right" && event.sequence == text_seq
    && matches!(&event.payload, UnitEvent::Text(TextInputEvent::Commit { text, .. }) if text == "a")));
  for (owner, reason) in [
    ("right", ActionTransitionReason::Disabled),
    ("left", ActionTransitionReason::Occluded),
  ] {
    assert!(log.iter().any(|(tag, event)| *tag == owner
      && matches!(&event.payload, UnitEvent::Action(action) if action.state == KeyState::Released && action.reason == reason)));
  }
  shell.despawn_unit(cover, &mut services, &mut log).unwrap();
  let popup = shell.spawn_unit(
    UnitSpec::new("popup", right, LayerBand::Overlay, 25).with_pointer_passthrough(true),
    RoutedUnit(vec![]),
    &mut services,
    &mut log,
  );
  log.clear();
  shell.step_tick(
    now,
    &mut services,
    &mut log,
    &[click(100, 70, 1), click(101, 2, 1)],
    vec![],
    &[],
  );
  let pointers: Vec<_> = log
    .iter()
    .filter_map(|(tag, event)| match event.payload {
      UnitEvent::Pointer(pointer) => Some((*tag, event.sequence, pointer.inside_viewport)),
      _ => None,
    })
    .collect();
  assert_eq!(
    pointers,
    [
      ("popup", EventSeq(100), true),
      ("popup", EventSeq(101), false),
      ("left", EventSeq(101), true),
    ]
  );
  assert_eq!(shell.focused_unit(), Some(right_id));
  shell.despawn_unit(popup, &mut services, &mut log).unwrap();

  let menu = shell.spawn_unit(
    UnitSpec::new("menu", left, LayerBand::Session, 1).with_ime_lock(true),
    RoutedUnit(vec![]),
    &mut services,
    &mut log,
  );
  assert!(shell.focus_unit(menu, &mut services, &mut log));
  log.clear();
  input.begin_frame();
  push(&mut input, text("b"));
  input.poll();
  shell.sync_input_actions(&mut services, &input);
  let outcome = shell.step_tick(
    now,
    &mut services,
    &mut log,
    input.frame_events(),
    vec![],
    &[],
  );
  assert!(!outcome.text_input_active && !outcome.raw_key_capture_active && outcome.ime_locked);
  assert!(
    !log
      .iter()
      .any(|(_, event)| matches!(event.payload, UnitEvent::Text(_)))
  );
}
