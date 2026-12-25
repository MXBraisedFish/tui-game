//! Own unit registrations and synchronize their resources after callbacks.

use crate::unit::Edits;
use crate::*;
use std::collections::{HashMap, VecDeque};
use tg_core_arena::Arena;
use tg_core_ui_nav::{PriorityEntrySpec, PriorityStack, RouteStack};

mod input;
mod routes;
mod tick;

#[derive(Default)]
struct TaskScope {
  pending: Vec<TaskId>,
}

impl TaskScope {
  fn apply(&mut self, changes: Vec<(TaskId, bool)>) {
    for (task, track) in changes {
      if track {
        if !self.pending.contains(&task) {
          self.pending.push(task);
        }
      } else {
        self.pending.retain(|id| *id != task);
      }
    }
  }
}

struct Unit<Ctx, E, Cmd> {
  unit: Box<dyn AppUnit<Ctx, E, Cmd>>,
  spec: UnitSpec,
  group: LayerGroupId,
  action: ActionLayerId,
  clock: FrameClockId,
  task_scope: TaskScope,
  route_active: bool,
  raw_keys: Vec<UnitKeyEvent>,
  occlusion: EntryOcclusion,
  viewport: Rect,
  visible: bool,
}

impl<Ctx, E, Cmd> Unit<Ctx, E, Cmd> {
  fn can_render(&self) -> bool {
    self.route_active && self.visible && !self.occlusion.render_occluded
  }

  fn can_take_input(&self) -> bool {
    self.route_active && !self.occlusion.input_blocked
  }

  fn actions_enabled(&self) -> bool {
    self.can_take_input() && self.spec.input.actions
  }

  fn clock_policy(&self) -> SessionTimingPolicy {
    if self.route_active {
      self.spec.timing
    } else {
      self
        .spec
        .timing
        .with_fixed_rate(None)
        .with_target_fps(TargetFps::OnDemand)
    }
  }

  fn invoke<R>(
    &mut self,
    id: UnitId,
    layout: &LayoutService,
    env: &mut Ctx,
    run: impl FnOnce(&mut dyn AppUnit<Ctx, E, Cmd>, &mut UnitContext<'_, Ctx, Cmd>) -> R,
  ) -> (R, Edits<Cmd>) {
    let mut edits = Edits::new(self.spec);
    let mut ctx = UnitContext {
      id,
      spec: self.spec,
      viewport: self.viewport,
      layer_group: self.group,
      occlusion: self.occlusion,
      route_active: self.route_active,
      layout,
      env,
      edits: &mut edits,
    };
    let result = run(self.unit.as_mut(), &mut ctx);
    (result, edits)
  }
}

fn next_sequence() -> EventSeq {
  EventSeq(tg_service_async::next_event_seq())
}

fn group_order(priority: i32) -> u32 {
  (priority as u32) ^ 0x8000_0000
}

fn region_viewport(layout: &LayoutService, region: ViewportId) -> (Rect, bool) {
  let visible = layout.is_region_visible(region);
  (
    if visible {
      layout.group_viewport_rect(region)
    } else {
      Rect::default()
    },
    visible,
  )
}

/// Schedule application units and own their route, action, layer, clock, and task registrations.
///
/// Give one shell ownership of the frame service's tick planning and the action service's
/// dynamic event drain. The application owns input ingestion, drawing, command execution,
/// and presentation.
pub struct AppShell<Ctx, E, Cmd> {
  units: Arena<Unit<Ctx, E, Cmd>>,
  stack: PriorityStack<UnitId, ViewportId>,
  routes: HashMap<ViewportId, RouteStack<UnitId>>,
  notifications: VecDeque<(UnitId, UnitEvent<E>)>,
  pending_actions: VecDeque<(EventSeq, LayeredActionEvent)>,
  focused: Option<UnitId>,
  requested_focus: Option<UnitId>,
  suppress_text_this_frame: bool,
  commands: Vec<(UnitId, Cmd)>,
}

impl<Ctx, E, Cmd> Default for AppShell<Ctx, E, Cmd> {
  fn default() -> Self {
    Self::new()
  }
}

impl<Ctx, E, Cmd> AppShell<Ctx, E, Cmd> {
  /// Create an empty shell.
  pub fn new() -> Self {
    Self {
      units: Arena::new(),
      stack: PriorityStack::new(),
      routes: HashMap::new(),
      notifications: VecDeque::new(),
      pending_actions: VecDeque::new(),
      focused: None,
      requested_focus: None,
      suppress_text_this_frame: false,
      commands: Vec::new(),
    }
  }

  fn get(&self, id: UnitId) -> Option<&Unit<Ctx, E, Cmd>> {
    self.units.get(id.0.0, id.0.1)
  }

  fn get_mut(&mut self, id: UnitId) -> Option<&mut Unit<Ctx, E, Cmd>> {
    self.units.get_mut(id.0.0, id.0.1)
  }

  /// Report whether the generational handle still names a unit.
  pub fn contains(&self, id: UnitId) -> bool {
    self.get(id).is_some()
  }

  /// Count all units, including parked routes.
  pub fn unit_count(&self) -> usize {
    self.stack.len()
  }

  /// Return the active units in descending priority and recency order.
  pub fn ordered_units(&self) -> Vec<UnitId> {
    self.stack.ordered()
  }

  /// Return the unit that currently owns interaction focus.
  pub fn focused_unit(&self) -> Option<UnitId> {
    self.focused
  }

  /// Return the current occlusion of a live unit.
  pub fn unit_occlusion(&self, id: UnitId) -> Option<EntryOcclusion> {
    self.stack.occlusion(&id)
  }

  /// Return the visual group allocated to a live unit.
  pub fn unit_layer_group(&self, id: UnitId) -> Option<LayerGroupId> {
    self.get(id).map(|u| u.group)
  }

  /// Return the action layer allocated to a live unit.
  pub fn unit_action_layer(&self, id: UnitId) -> Option<ActionLayerId> {
    self.get(id).map(|u| u.action)
  }

  /// Return the stable frame-clock handle allocated to a live unit.
  pub fn unit_clock(&self, id: UnitId) -> Option<FrameClockId> {
    self.get(id).map(|u| u.clock)
  }

  /// Allocate a unit and initialize it with its own group, action layer, and clock.
  ///
  /// # Arguments
  ///
  /// * `spec` - The unit's initial configuration.
  /// * `unit` - The callbacks for the new unit.
  /// * `services` - The services used for this shell.
  /// * `env` - The application environment.
  pub fn spawn_unit(
    &mut self,
    spec: UnitSpec,
    unit: impl AppUnit<Ctx, E, Cmd> + 'static,
    services: &mut ShellServices<'_>,
    env: &mut Ctx,
  ) -> UnitId {
    let id = self.mount(spec, unit, services);
    self.call(id, services, env, |unit, ctx| unit.init(ctx));
    self.flush(services, env);
    id
  }

  fn mount(
    &mut self,
    spec: UnitSpec,
    unit: impl AppUnit<Ctx, E, Cmd> + 'static,
    services: &mut ShellServices<'_>,
  ) -> UnitId {
    let physical = services.layout.physical_size();
    if services.layers.background().size != physical {
      services
        .layers
        .resize_physical(physical.width, physical.height);
    }
    let (viewport, visible) = region_viewport(services.layout, spec.region);
    let group = services
      .layers
      .create_group(viewport, group_order(spec.priority));
    services
      .layers
      .bind_group_viewport(group, Some(spec.region));
    // Activate the action only after the stack has resolved this unit's input visibility.
    let action = services
      .actions
      .create_layer(spec.priority, ActionMaskPolicy::Transparent);
    services.actions.set_layer_enabled(action, false);
    let id = UnitId(self.units.insert(Unit {
      unit: Box::new(unit),
      spec,
      group,
      action,
      clock: services.frames.register_clock(spec.timing),
      task_scope: TaskScope::default(),
      route_active: true,
      raw_keys: Vec::new(),
      occlusion: EntryOcclusion::default(),
      viewport,
      visible,
    }));
    self.stack.insert(
      id,
      PriorityEntrySpec {
        region: spec.region,
        priority: spec.priority,
        occlusion: spec.occlusion,
        scope: spec.occlusion_scope,
        enabled: true,
      },
    );
    self.sync_stack(services);
    id
  }

  /// Change a live unit's priority and synchronize all three stacks.
  ///
  /// # Arguments
  ///
  /// * `id` - The unit to change.
  /// * `priority` - The new priority.
  /// * `services` - The services used for this shell.
  /// * `env` - The application environment.
  pub fn set_unit_priority(
    &mut self,
    id: UnitId,
    priority: i32,
    services: &mut ShellServices<'_>,
    env: &mut Ctx,
  ) -> bool {
    let Some(mut edits) = self.edits(id) else {
      return false;
    };
    edits.spec.priority = priority;
    self.commit(id, edits, services);
    self.flush(services, env);
    true
  }

  /// Change a live unit's occlusion policy and notify affected units.
  ///
  /// # Arguments
  ///
  /// * `id` - The unit to change.
  /// * `policy` - The new occlusion policy.
  /// * `services` - The services used for this shell.
  /// * `env` - The application environment.
  pub fn set_unit_occlusion(
    &mut self,
    id: UnitId,
    policy: OcclusionPolicy,
    services: &mut ShellServices<'_>,
    env: &mut Ctx,
  ) -> bool {
    let Some(mut edits) = self.edits(id) else {
      return false;
    };
    edits.spec.occlusion = policy;
    self.commit(id, edits, services);
    self.flush(services, env);
    true
  }

  fn edits(&self, id: UnitId) -> Option<Edits<Cmd>> {
    let entry = self.get(id)?;
    Some(Edits::new(entry.spec))
  }

  fn call<R>(
    &mut self,
    id: UnitId,
    services: &mut ShellServices<'_>,
    env: &mut Ctx,
    run: impl FnOnce(&mut dyn AppUnit<Ctx, E, Cmd>, &mut UnitContext<'_, Ctx, Cmd>) -> R,
  ) -> Option<R> {
    let (result, edits) = self.get_mut(id)?.invoke(id, services.layout, env, run);
    self.commit(id, edits, services);
    Some(result)
  }

  fn commit(&mut self, id: UnitId, edits: Edits<Cmd>, services: &mut ShellServices<'_>) {
    let entry = self.get_mut(id).expect("callback unit stays live");
    let old = entry.spec;
    let enable_changed = old.input.actions != edits.spec.input.actions;
    let spec = edits.spec;
    entry.spec = spec;

    entry.task_scope.apply(edits.tasks);
    let (action, clock, group) = (entry.action, entry.clock, entry.group);
    if old.timing != spec.timing {
      services.frames.set_policy(clock, entry.clock_policy());
    }
    if edits.reset_fixed {
      services.frames.reset_fixed_accumulator(clock);
    }
    if edits.redraw && entry.route_active {
      services.frames.mark_dirty(clock);
    }
    self.suppress_text_this_frame |=
      edits.suppress_text || (!old.input.text_input && spec.input.text_input);
    self
      .commands
      .extend(edits.commands.into_iter().map(|cmd| (id, cmd)));

    if old.input.raw_keys && !spec.input.raw_keys {
      self.release_raw_keys(id, services.actions.modifiers());
    }
    let priority_changed = old.priority != spec.priority;
    let occlusion_changed =
      old.occlusion != spec.occlusion || old.occlusion_scope != spec.occlusion_scope;
    if priority_changed {
      services
        .layers
        .set_group_order(group, group_order(spec.priority));
      services.frames.mark_global_dirty();
      self.stack.set_priority(&id, spec.priority);
    }
    if old.occlusion != spec.occlusion {
      self.stack.set_occlusion(&id, spec.occlusion);
    }
    if old.occlusion_scope != spec.occlusion_scope {
      self.stack.set_scope(&id, spec.occlusion_scope);
    }
    if priority_changed
      || occlusion_changed
      || enable_changed
      || old.action_mask != spec.action_mask
    {
      self.sync_stack(services);
    } else if old.input.pointer_passthrough != spec.input.pointer_passthrough {
      self.refresh_focus();
    }
    if let Some(bindings) = edits.actions {
      services.actions.set_layer_bindings(action, bindings);
    }
  }

  fn sync_stack(&mut self, services: &mut ShellServices<'_>) {
    let mut ids = self.stack.ordered();
    ids.extend(
      self
        .units
        .keys()
        .into_iter()
        .map(UnitId)
        .filter(|&id| self.get(id).is_some_and(|entry| !entry.route_active)),
    );
    // Disable newly blocked layers before changing priorities or enabling others.
    for &id in &ids {
      let current = self
        .stack
        .occlusion(&id)
        .expect("live unit has a stack entry");
      let entry = self.get_mut(id).expect("unit ID from arena");
      let previous = std::mem::replace(&mut entry.occlusion, current);
      if !entry.actions_enabled() {
        let reason = if entry.route_active && entry.spec.input.actions && current.input_blocked {
          ActionTransitionReason::Occluded
        } else {
          ActionTransitionReason::Disabled
        };
        services
          .actions
          .set_layer_enabled_with_reason(entry.action, false, reason);
      }
      services
        .frames
        .set_render_eligible(entry.clock, entry.can_render());
      if !entry.can_take_input() {
        services
          .actions
          .set_layer_pointer_eligible(entry.action, false);
        self.release_raw_keys(id, services.actions.modifiers());
      }
      if previous != current && self.get(id).is_some_and(|entry| entry.route_active) {
        self
          .notifications
          .push_back((id, UnitEvent::OcclusionChanged { previous, current }));
        if previous.render_occluded != current.render_occluded {
          services.frames.mark_global_dirty();
        }
      }
    }

    for &id in &ids {
      let entry = self.get(id).expect("unit ID from arena");
      services
        .actions
        .set_layer_priority(entry.action, entry.spec.priority);
      services
        .actions
        .set_layer_mask_policy(entry.action, entry.spec.effective_mask());
    }
    for id in ids {
      let entry = self.get(id).expect("unit ID from arena");
      if entry.actions_enabled() {
        services.actions.set_layer_enabled(entry.action, true);
      }
    }
    self.refresh_focus();
  }

  fn flush(&mut self, services: &mut ShellServices<'_>, env: &mut Ctx) {
    while let Some((id, event)) = self.notifications.pop_front() {
      let frame = services.frames.present_frame_number();
      self.call(id, services, env, |unit, ctx| {
        unit.handle_event(ctx, &EventEnvelope::new(next_sequence(), frame, event))
      });
    }
  }

  fn notify(
    &mut self,
    id: UnitId,
    event: &EventEnvelope<UnitEvent<E>>,
    services: &mut ShellServices<'_>,
    env: &mut Ctx,
  ) {
    self.call(id, services, env, |unit, ctx| unit.handle_event(ctx, event));
    self.flush(services, env);
  }

  fn unmount(
    &mut self,
    id: UnitId,
    services: &mut ShellServices<'_>,
    env: &mut Ctx,
  ) -> Option<Vec<TaskId>> {
    self.get(id)?;
    self.release_raw_keys(id, services.actions.modifiers());
    if self.focused == Some(id) {
      self.set_focus_owner(None);
    }
    self.flush(services, env);
    let mut entry = self.units.remove(id.0.0, id.0.1)?;
    let (_, edits) = entry.invoke(id, services.layout, env, |unit, ctx| unit.exit(ctx));
    entry.task_scope.apply(edits.tasks);
    self
      .commands
      .extend(edits.commands.into_iter().map(|cmd| (id, cmd)));
    self.stack.remove(&id);
    services.actions.remove_layer(entry.action);
    services.layers.remove_group(entry.group);
    services.frames.unregister_clock(entry.clock);
    services.frames.mark_global_dirty();
    Some(entry.task_scope.pending)
  }

  fn sync_viewport(&mut self, id: UnitId, services: &mut ShellServices<'_>, notify: bool) {
    let Some(entry) = self.get_mut(id) else {
      return;
    };
    let (current, visible) = region_viewport(services.layout, entry.spec.region);
    let previous = entry.viewport;
    let changed = previous != current || entry.visible != visible;
    entry.viewport = current;
    entry.visible = visible;
    // Removed viewport IDs fall back to the physical terminal in the layout service.
    // A shell unit without a registered region must instead keep an empty visual group.
    services
      .layers
      .set_group_viewport(entry.group, current, group_order(entry.spec.priority));
    services
      .frames
      .set_render_eligible(entry.clock, entry.can_render());
    if changed && entry.route_active {
      services.frames.mark_global_dirty();
      services.frames.mark_dirty(entry.clock);
      if notify {
        self.notifications.push_back((
          id,
          UnitEvent::ViewportChanged {
            previous: Some(previous),
            current,
            visible,
          },
        ));
      }
    }
  }
}
