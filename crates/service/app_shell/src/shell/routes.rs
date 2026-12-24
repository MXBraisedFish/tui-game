//! Manage active routes and parked history independently in each viewport.

use super::*;

impl<Ctx, E, Cmd> AppShell<Ctx, E, Cmd> {
  /// Exit a live unit and return its unfinished tasks.
  ///
  /// If the unit was an active route, restore the preceding route in that region.
  ///
  /// # Arguments
  ///
  /// * `id` - The unit to exit.
  /// * `services` - The services used for this shell.
  /// * `env` - The application environment.
  pub fn despawn_unit(
    &mut self,
    id: UnitId,
    services: &mut ShellServices<'_>,
    env: &mut Ctx,
  ) -> Option<Vec<TaskId>> {
    let region = self.get(id)?.spec.region;
    let restore = self.detach_route(region, id);
    let tasks = self.unmount(id, services, env)?;
    if let Some(previous) = restore {
      self.activate_route(previous, true, services);
    }
    self.sync_stack(services);
    self.flush(services, env);
    Some(tasks)
  }

  /// Exit all active and parked units and return their unfinished tasks.
  pub fn despawn_all(&mut self, services: &mut ShellServices<'_>, env: &mut Ctx) -> Vec<TaskId> {
    self.routes.clear();
    let mut ordered = self.ordered_units();
    ordered.extend(
      self
        .units
        .keys()
        .into_iter()
        .map(UnitId)
        .filter(|&id| self.get(id).is_some_and(|entry| !entry.route_active)),
    );
    let mut tasks = Vec::new();
    for id in ordered {
      tasks.extend(self.unmount(id, services, env).unwrap_or_default());
    }
    self.notifications.clear();
    tasks
  }

  /// Move a unit to a different region and rebind its visual group.
  ///
  /// A routed unit becomes the active route of the destination. Moving the source
  /// region's active route restores its predecessor.
  ///
  /// # Arguments
  ///
  /// * `id` - The unit to move.
  /// * `region` - The new layout region.
  /// * `services` - The services used for this shell.
  /// * `env` - The application environment.
  pub fn set_unit_region(
    &mut self,
    id: UnitId,
    region: ViewportId,
    services: &mut ShellServices<'_>,
    env: &mut Ctx,
  ) -> bool {
    let Some(entry) = self.get(id) else {
      return false;
    };
    let previous = entry.spec.region;
    if previous == region {
      return true;
    }
    let routed = self.route_stack(previous).contains(&id);
    if routed {
      if let Some(restore) = self.detach_route(previous, id) {
        self.activate_route(restore, true, services);
      }
      if let Some(displaced) = self.active_route(region) {
        self.activate_route(displaced, false, services);
      }
      self.routes.entry(region).or_default().push(id);
    }

    let entry = self.get_mut(id).expect("moved unit is still registered");
    entry.spec.region = region;
    services
      .layers
      .bind_group_viewport(entry.group, Some(region));
    self.stack.set_region(&id, region);
    if routed {
      self.activate_route(id, true, services);
    }
    self.sync_viewport(id, services, true);
    self.sync_stack(services);
    services.frames.mark_global_dirty();
    self.flush(services, env);
    true
  }

  /// Park the active route in a region and mount a new route there.
  ///
  /// # Arguments
  ///
  /// * `region` - The destination route stack and layout region.
  /// * `spec` - The new unit configuration. Its region is overridden by `region`.
  /// * `unit` - The new route's callbacks.
  /// * `services` - The services used for this shell.
  /// * `env` - The application environment.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use std::time::Instant;
  /// use tg_service_app_shell::*;
  /// struct Page;
  /// impl AppUnit<(), (), ()> for Page {}
  /// let mut layout = LayoutService::new();
  /// let region = layout.allocate_viewport();
  /// let mut services = ShellServices {
  ///   layout: &mut layout, layers: &mut LayerService::new(), actions: &mut ActionService::new(),
  ///   frames: &mut FrameService::new(Instant::now()),
  /// };
  /// let mut shell = AppShell::new();
  /// let spec = UnitSpec::new("page", region, LayerBand::Session, 0);
  /// let root = shell.push_route(region, spec, Page, &mut services, &mut ());
  /// let tail = shell.push_route(region, spec, Page, &mut services, &mut ());
  /// assert_eq!(shell.route_stack(region), &[root, tail]);
  /// assert_eq!(shell.pop_route_keeping_root(region, &mut services, &mut ()), Some((tail, vec![])));
  /// assert_eq!(shell.active_route(region), Some(root));
  /// ```
  pub fn push_route(
    &mut self,
    region: ViewportId,
    mut spec: UnitSpec,
    unit: impl AppUnit<Ctx, E, Cmd> + 'static,
    services: &mut ShellServices<'_>,
    env: &mut Ctx,
  ) -> UnitId {
    if let Some(previous) = self.active_route(region) {
      self.activate_route(previous, false, services);
      self.sync_stack(services);
      self.flush(services, env);
    }
    spec.region = region;
    let id = self.mount(spec, unit, services);
    self.routes.entry(region).or_default().push(id);
    self.call(id, services, env, |unit, ctx| unit.init(ctx));
    self.flush(services, env);
    id
  }

  /// Exit the active route and resume its predecessor, if present.
  ///
  /// # Arguments
  ///
  /// * `region` - The region whose top route should exit.
  /// * `services` - The services used for this shell.
  /// * `env` - The application environment.
  pub fn pop_route(
    &mut self,
    region: ViewportId,
    services: &mut ShellServices<'_>,
    env: &mut Ctx,
  ) -> Option<(UnitId, Vec<TaskId>)> {
    let id = self.active_route(region)?;
    self
      .despawn_unit(id, services, env)
      .map(|tasks| (id, tasks))
  }

  /// Pop the region's active route only when a predecessor can be resumed.
  ///
  /// # Arguments
  ///
  /// * `region` - The region whose top route may exit.
  /// * `services` - The services used for this shell.
  /// * `env` - The application environment.
  pub fn pop_route_keeping_root(
    &mut self,
    region: ViewportId,
    services: &mut ShellServices<'_>,
    env: &mut Ctx,
  ) -> Option<(UnitId, Vec<TaskId>)> {
    if self.route_stack(region).len() < 2 {
      return None;
    }
    self.pop_route(region, services, env)
  }

  /// Replace the active route without temporarily resuming its predecessor.
  ///
  /// # Arguments
  ///
  /// * `region` - The destination region.
  /// * `spec` - The new unit configuration. Its region is overridden by `region`.
  /// * `unit` - The new route's callbacks.
  /// * `services` - The services used for this shell.
  /// * `env` - The application environment.
  pub fn replace_route(
    &mut self,
    region: ViewportId,
    mut spec: UnitSpec,
    unit: impl AppUnit<Ctx, E, Cmd> + 'static,
    services: &mut ShellServices<'_>,
    env: &mut Ctx,
  ) -> (UnitId, Option<(UnitId, Vec<TaskId>)>) {
    let removed = self
      .routes
      .get_mut(&region)
      .and_then(RouteStack::pop)
      .and_then(|id| self.unmount(id, services, env).map(|tasks| (id, tasks)));
    spec.region = region;
    let id = self.mount(spec, unit, services);
    self.routes.entry(region).or_default().push(id);
    self.call(id, services, env, |unit, ctx| unit.init(ctx));
    self.flush(services, env);
    (id, removed)
  }

  /// Borrow the region's route history from oldest to active.
  pub fn route_stack(&self, region: ViewportId) -> &[UnitId] {
    self.routes.get(&region).map_or(&[], RouteStack::as_slice)
  }

  /// Return the region's top route.
  pub fn active_route(&self, region: ViewportId) -> Option<UnitId> {
    self.routes.get(&region)?.current().copied()
  }

  fn detach_route(&mut self, region: ViewportId, id: UnitId) -> Option<UnitId> {
    let route = self.routes.get_mut(&region)?;
    if route.current() == Some(&id) {
      route.pop();
      let previous = route.current().copied();
      if previous.is_none() {
        self.routes.remove(&region);
      }
      return previous;
    }
    if route.as_slice().contains(&id) {
      let remaining: Vec<_> = route
        .as_slice()
        .iter()
        .copied()
        .filter(|entry| *entry != id)
        .collect();
      *route = RouteStack::new();
      for entry in remaining {
        route.push(entry);
      }
    }
    None
  }

  fn activate_route(&mut self, id: UnitId, active: bool, services: &mut ShellServices<'_>) {
    let entry = self.get_mut(id).expect("route stack holds a live unit");
    if entry.route_active == active {
      return;
    }
    entry.route_active = active;
    let (group, clock) = (entry.group, entry.clock);
    services.frames.set_policy(clock, entry.clock_policy());
    services.frames.reset_fixed_accumulator(clock);
    if active {
      services.frames.mark_dirty(clock);
    } else {
      services.layers.clear_group_layers(group);
      self.release_raw_keys(id, services.actions.modifiers());
    }
    self.stack.set_enabled(&id, active);
    self
      .notifications
      .push_back((id, UnitEvent::RouteActiveChanged { active }));
    services.frames.mark_global_dirty();
  }
}
