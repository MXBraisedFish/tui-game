//! Route input and run the due lifecycle phases.

use super::*;
use std::time::Instant;

impl<Ctx, E, Cmd> AppShell<Ctx, E, Cmd> {
  /// Dispatch events, advance fixed and dynamic updates, and render eligible units.
  ///
  /// Call [`Self::sync_input_actions`] before this method to process physical edges. The
  /// application executes returned commands and presents the composed frame.
  ///
  /// # Arguments
  ///
  /// * `now` - The supplied monotonic frame time.
  /// * `services` - The services used for this shell.
  /// * `env` - The application environment.
  /// * `input_events` - Normalized input, dispatched in sequence order.
  /// * `custom_events` - Application events and their recipients.
  /// * `external_deadlines` - Wakeups to merge with clock deadlines.
  pub fn step_tick(
    &mut self,
    now: Instant,
    services: &mut ShellServices<'_>,
    env: &mut Ctx,
    input_events: &[Sequenced<InputFrameEvent>],
    custom_events: Vec<(UnitTarget, E)>,
    external_deadlines: &[Instant],
  ) -> StepOutcome<Cmd> {
    self.suppress_text_this_frame = false;
    let changes = services.layout.take_region_changes();
    services.layers.begin_frame(services.layout);
    let changed_regions: std::collections::HashSet<_> =
      changes.iter().map(|change| change.id).collect();
    // Keep bindings at final geometry while delivering the layout's diffs in order.
    let ordered = self.ordered_units();
    for &id in &ordered {
      let changed = self
        .get(id)
        .is_some_and(|entry| changed_regions.contains(&entry.spec.region));
      self.sync_viewport(id, services, !changed);
    }
    for key in self.units.keys() {
      let id = UnitId(key);
      if self.get(id).is_some_and(|entry| !entry.route_active) {
        self.sync_viewport(id, services, false);
      }
    }
    for change in changes {
      for &id in &ordered {
        if self
          .get(id)
          .is_some_and(|entry| entry.spec.region == change.id)
        {
          self.notifications.push_back((
            id,
            UnitEvent::ViewportChanged {
              previous: change.previous,
              current: change.current,
              visible: change.visible,
            },
          ));
        }
      }
    }
    self.flush(services, env);

    let action_owners: HashMap<_, _> = self
      .units
      .keys()
      .into_iter()
      .filter_map(|key| {
        let id = UnitId(key);
        Some((self.get(id)?.action, id))
      })
      .collect();
    let frame = services.frames.present_frame_number();
    // Keep a release staged between ticks ahead of a new press whose source
    // sequence was assigned before the release was staged.
    while let Some((seq, action)) = self.pending_actions.pop_front() {
      self.dispatch_action(seq, frame, action, &action_owners, services, env);
    }
    for action in services.actions.drain_layer_events() {
      self.dispatch_action(
        next_sequence(),
        frame,
        action,
        &action_owners,
        services,
        env,
      );
    }
    let mut input: Vec<_> = input_events.iter().collect();
    input.sort_by_key(|event| event.seq);
    for event in input {
      self.route_input(event, frame, services, env);
    }
    for (target, event) in custom_events {
      let event = EventEnvelope::new(next_sequence(), frame, UnitEvent::Custom(event));
      match target {
        UnitTarget::Unit(id) => {
          if self.get(id).is_some_and(|entry| entry.route_active) {
            self.notify(id, &event, services, env);
          }
        }
        UnitTarget::Broadcast => self.broadcast(&event, services, env),
      }
    }

    let plan = services.frames.begin_tick(now);
    let mut by_clock: HashMap<_, _> = plan
      .clocks
      .into_iter()
      .map(|item| (item.id, item))
      .collect();
    let due: Vec<_> = self
      .ordered_units()
      .into_iter()
      .filter_map(|id| {
        by_clock
          .remove(&self.unit_clock(id)?)
          .map(|clock| (id, clock))
      })
      .collect();

    for &(id, clock) in &due {
      if let Some(dt) = clock.fixed_dt {
        for _ in 0..clock.fixed_steps {
          self.call(id, services, env, |unit, ctx| unit.update(ctx, dt));
          self.flush(services, env);
        }
      }
    }

    for &(id, clock) in &due {
      if let Some(frame) = clock.frame_due {
        self.call(id, services, env, |unit, ctx| {
          unit.update_frame(ctx, frame.frame_dt, frame.alpha)
        });
        self.flush(services, env);
      }
    }

    let render_frames: HashMap<_, _> = due
      .into_iter()
      .filter_map(|(id, clock)| {
        clock
          .frame_due
          .filter(|_| clock.render_due)
          .map(|frame| (id, frame.frame_number))
      })
      .collect();
    let mut rendered = HashMap::new();
    for id in self.ordered_units() {
      let Some(&frame_number) = render_frames.get(&id) else {
        continue;
      };
      let Some(entry) = self.get_mut(id).filter(|entry| entry.can_render()) else {
        continue;
      };
      let viewport = entry.viewport;
      let clock = entry.clock;
      let mut surface = RenderSurface {
        layers: services.layers,
        unit_id: id,
        region: entry.spec.region,
        viewport,
        layer_group: entry.group,
        band: entry.spec.band,
        priority: entry.spec.priority,
        frame_number,
      };
      let (anchor, edits) = entry.invoke(id, services.layout, env, |unit, ctx| {
        unit.render(ctx, &mut surface)
      });
      self.commit(id, edits, services);
      services.frames.record_clock_frame(clock, now);
      rendered.insert(id, anchor.and_then(|anchor| anchor.resolve(viewport)));
      self.flush(services, env);
    }

    let cursor = self
      .ordered_units()
      .into_iter()
      .find_map(|id| rendered.get(&id))
      .copied()
      .flatten();
    let text_input_active = self
      .keyboard_target(|entry| entry.spec.input.text_input)
      .is_some();
    let ime_locked = !text_input_active
      && self
        .keyboard_target(|entry| entry.spec.input.ime_lock)
        .is_some();
    StepOutcome {
      commands: std::mem::take(&mut self.commands),
      orphaned_tasks: Vec::new(),
      should_present: plan.should_present,
      cursor,
      next_wakeup_deadline: services
        .frames
        .next_wakeup_deadline(now, external_deadlines),
      text_input_active,
      suppress_text_in_frame: self.suppress_text_this_frame,
      raw_key_capture_active: self
        .keyboard_target(|entry| entry.spec.input.raw_keys)
        .is_some(),
      ime_locked,
    }
  }

  fn dispatch_action(
    &mut self,
    sequence: EventSeq,
    frame: u64,
    action: LayeredActionEvent,
    owners: &HashMap<ActionLayerId, UnitId>,
    services: &mut ShellServices<'_>,
    env: &mut Ctx,
  ) {
    if let Some(&id) = owners.get(&action.layer)
      && (action.state == KeyState::Released
        || !services.actions.is_layer_masked(action.layer)
          && self.get(id).is_some_and(Unit::actions_enabled))
    {
      let event = EventEnvelope::new(sequence, frame, UnitEvent::Action(action));
      self.notify(id, &event, services, env);
    }
  }

  fn broadcast(
    &mut self,
    event: &EventEnvelope<UnitEvent<E>>,
    services: &mut ShellServices<'_>,
    env: &mut Ctx,
  ) {
    for id in self.ordered_units() {
      self.notify(id, event, services, env);
    }
  }

  fn input_target(&self, accepts: impl Fn(&Unit<Ctx, E, Cmd>) -> bool) -> Option<UnitId> {
    self.ordered_units().into_iter().find(|&id| {
      self
        .get(id)
        .is_some_and(|entry| entry.can_take_input() && accepts(entry))
    })
  }

  fn keyboard_target(&self, accepts: impl Fn(&Unit<Ctx, E, Cmd>) -> bool) -> Option<UnitId> {
    if let Some(id) = self.focused
      && let Some(entry) = self.get(id).filter(|entry| entry.can_take_input())
    {
      // An eligible focus owner may decline input without passing it to another region.
      return accepts(entry).then_some(id);
    }
    self.input_target(accepts)
  }

  fn route_input(
    &mut self,
    input: &Sequenced<InputFrameEvent>,
    frame: u64,
    services: &mut ShellServices<'_>,
    env: &mut Ctx,
  ) {
    let sequence = input.seq;
    match &input.event {
      InputFrameEvent::Window(window) => {
        if matches!(window, WindowEvent::FocusChanged { focused: false }) {
          for id in self.ordered_units() {
            self.release_raw_keys(id, ModifiersState::default());
          }
          self.flush(services, env);
        }
        self.broadcast(
          &EventEnvelope::new(sequence, frame, UnitEvent::Window(window.clone())),
          services,
          env,
        );
      }
      InputFrameEvent::Text(text) => {
        if !self.suppress_text_this_frame
          && let Some(id) = self.keyboard_target(|entry| entry.spec.input.text_input)
        {
          self.notify(
            id,
            &EventEnvelope::new(sequence, frame, UnitEvent::Text(text.clone())),
            services,
            env,
          );
        }
      }
      &InputFrameEvent::Key {
        key,
        state,
        modifiers,
        source,
        synthetic,
      } => {
        let key = UnitKeyEvent {
          key,
          state,
          modifiers,
          source,
          synthetic,
        };
        let event = EventEnvelope::new(sequence, frame, UnitEvent::Key(key));
        let mut observers = self.ordered_units();
        observers.retain(|&id| {
          let observes = self
            .get(id)
            .is_some_and(|entry| entry.can_take_input() && entry.spec.input.observe_keys);
          if observes {
            self.notify(id, &event, services, env);
          }
          observes
        });
        if let Some(id) = self.route_raw_key(key)
          && !observers.contains(&id)
        {
          self.notify(id, &event, services, env);
        }
      }
      &InputFrameEvent::Pointer(event) => {
        self.route_pointer(EventEnvelope::new(sequence, frame, event), services, env);
      }
    }
  }

  fn route_pointer(
    &mut self,
    source: EventEnvelope<PointerEvent>,
    services: &mut ShellServices<'_>,
    env: &mut Ctx,
  ) {
    let focused = self.focused;
    let mut focused_received = false;
    for id in self.ordered_units() {
      let Some(entry) = self.get(id).filter(|entry| entry.can_take_input()) else {
        continue;
      };
      let local = source
        .payload
        .position
        .and_then(|point| entry.pointer_local(services.layout, point));
      if entry.passes_pointer() {
        if entry.spec.input.mouse {
          focused_received |= focused == Some(id);
          if self.deliver_pointer(id, source, local, services, env) {
            return;
          }
        }
      } else if local.is_some() && entry.is_pointer_surface() {
        if entry.spec.input.mouse {
          self.deliver_pointer(id, source, local, services, env);
        }
        return;
      }
    }

    if source.payload.position.is_none()
      && !focused_received
      && let Some(id) = focused
      && self
        .get(id)
        .is_some_and(|entry| entry.can_take_input() && entry.spec.input.mouse)
    {
      self.deliver_pointer(id, source, None, services, env);
    }
  }

  fn deliver_pointer(
    &mut self,
    id: UnitId,
    source: EventEnvelope<PointerEvent>,
    local: Option<(u16, u16)>,
    services: &mut ShellServices<'_>,
    env: &mut Ctx,
  ) -> bool {
    let event = source.map(|event| {
      UnitEvent::Pointer(UnitPointerEvent {
        event,
        local,
        inside_viewport: local.is_some(),
      })
    });
    let consumed = self.call(id, services, env, |unit, ctx| {
      ctx.edits.pointer_consumed = Some(false);
      unit.handle_event(ctx, &event);
      ctx.edits.pointer_consumed == Some(true)
    });
    self.flush(services, env);
    consumed.unwrap_or(false)
  }

  fn route_raw_key(&mut self, key: UnitKeyEvent) -> Option<UnitId> {
    let owner =
      self.input_target(|entry| entry.raw_keys.iter().any(|pressed| pressed.key == key.key));
    match key.state {
      KeyState::Pressed if owner.is_none() => {
        let id = self.keyboard_target(|entry| entry.spec.input.raw_keys)?;
        self.get_mut(id)?.raw_keys.push(key);
        Some(id)
      }
      KeyState::Pressed | KeyState::Held => owner,
      KeyState::Released => {
        let id = owner?;
        self
          .get_mut(id)?
          .raw_keys
          .retain(|pressed| pressed.key != key.key);
        Some(id)
      }
    }
  }
}
