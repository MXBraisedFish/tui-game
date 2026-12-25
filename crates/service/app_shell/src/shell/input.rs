//! Synchronize action edges and maintain interaction focus.

use super::*;
use tg_core_input::TriggerPattern;

impl<Ctx, E, Cmd> Unit<Ctx, E, Cmd> {
  pub(super) fn passes_pointer(&self) -> bool {
    self.spec.occlusion == OcclusionPolicy::Transparent && self.spec.input.pointer_passthrough
  }

  pub(super) fn is_pointer_surface(&self) -> bool {
    let input = self.spec.input;
    !self.passes_pointer()
      && (input.mouse
        || self.spec.occlusion != OcclusionPolicy::Transparent
        || matches!(self.spec.occlusion_scope, OcclusionScope::Region(_))
          && (input.actions || input.raw_keys || input.text_input))
  }

  pub(super) fn pointer_local(
    &self,
    layout: &LayoutService,
    point: (u16, u16),
  ) -> Option<(u16, u16)> {
    let (rect, visible) = region_viewport(layout, self.spec.region);
    (visible && rect.contains(point.0, point.1)).then(|| (point.0 - rect.x, point.1 - rect.y))
  }
}

impl<Ctx, E, Cmd> AppShell<Ctx, E, Cmd> {
  /// Process a polled input frame, resolving each action at its source position.
  ///
  /// Call once after polling and applying layout resizes, before [`Self::step_tick`].
  /// Action edges retain their input sequence, and lifecycle releases already pending
  /// in the action service are preserved across the action frame boundary.
  /// Occlusion and hit testing read the current layout without consuming its diffs.
  pub fn sync_input_actions(&mut self, services: &mut ShellServices<'_>, input: &InputService) {
    self.collect_actions(services.actions, None);
    services.actions.begin_frame();
    if input.backend_generation_changed_in_frame() {
      let seq = input.frame_events().iter().find_map(|event| {
        matches!(
          event.event,
          InputFrameEvent::Window(WindowEvent::BackendChanged(_))
        )
        .then_some(event.seq)
      });
      services.actions.set_modifiers(ModifiersState::default());
      services.actions.on_backend_generation_changed();
      self.collect_actions(services.actions, seq);
    }
    if input.focus_lost_in_frame() {
      let seq = input.frame_events().iter().find_map(|event| {
        matches!(
          event.event,
          InputFrameEvent::Window(WindowEvent::FocusChanged { focused: false })
        )
        .then_some(event.seq)
      });
      services.actions.set_modifiers(ModifiersState::default());
      services.actions.on_focus_lost();
      self.collect_actions(services.actions, seq);
    }
    for &trigger in input.unfocused_trigger_releases() {
      services
        .actions
        .on_trigger_released_while_unfocused(trigger);
    }
    for edge in input.trigger_edges() {
      services.actions.set_modifiers(edge.modifiers);
      if edge.pressed {
        if TriggerPattern::single(edge.trigger).has_primary_mouse_button()
          && let Some(point) = edge.pointer_position
          && let Some(id) = self.pointer_target(services.layout, point)
        {
          self.promote_focus(id, services);
          self.collect_actions(services.actions, Some(edge.seq));
        }
        self.sync_pointer_eligibility(services, edge.pointer_position);
      }
      services.actions.apply_trigger(edge.trigger, edge.pressed);
      self.collect_actions(services.actions, Some(edge.seq));
    }
    services.actions.set_modifiers(input.modifiers());
    self.sync_pointer_eligibility(services, input.mouse_position());
    services.actions.advance_held();
    self.collect_actions(services.actions, None);
  }

  fn collect_actions(&mut self, actions: &mut ActionService, seq: Option<EventSeq>) {
    if !actions.layer_events().is_empty() {
      self.pending_actions.extend(
        actions
          .drain_layer_events()
          .into_iter()
          .map(|event| (seq.unwrap_or_else(next_sequence), event)),
      );
    }
  }

  pub(super) fn pointer_target(&self, layout: &LayoutService, point: (u16, u16)) -> Option<UnitId> {
    self.ordered_units().into_iter().find(|&id| {
      self.get(id).is_some_and(|entry| {
        entry.can_take_input()
          && entry.is_pointer_surface()
          && entry.pointer_local(layout, point).is_some()
      })
    })
  }

  fn sync_pointer_eligibility(
    &self,
    services: &mut ShellServices<'_>,
    position: Option<(u16, u16)>,
  ) {
    let mut covered = false;
    for id in self.ordered_units() {
      let Some(entry) = self.get(id) else { continue };
      let hit = position.is_some_and(|point| entry.pointer_local(services.layout, point).is_some());
      let global = entry.spec.occlusion_scope == OcclusionScope::Global;
      let focused = position.is_none() && self.focused == Some(id);
      let eligible = entry.can_take_input() && !covered && (global || hit || focused);
      services
        .actions
        .set_layer_pointer_eligible(entry.action, eligible);
      covered |= entry.can_take_input() && hit && entry.is_pointer_surface();
    }
  }

  /// Focus an active, unblocked unit and raise it within its priority tier.
  ///
  /// Return whether the unit can receive focus. Notify both owners when focus changes.
  ///
  /// # Arguments
  ///
  /// * `id` - The unit to focus.
  /// * `services` - The services used for this shell.
  /// * `env` - The application environment.
  pub fn focus_unit(
    &mut self,
    id: UnitId,
    services: &mut ShellServices<'_>,
    env: &mut Ctx,
  ) -> bool {
    if !self.promote_focus(id, services) {
      return false;
    }
    self.flush(services, env);
    true
  }

  fn promote_focus(&mut self, id: UnitId, services: &mut ShellServices<'_>) -> bool {
    let Some(entry) = self.get(id).filter(|entry| entry.can_take_input()) else {
      return false;
    };
    let action = entry.action;
    self.requested_focus = Some(id);
    self.stack.bump(&id);
    self.sync_stack(services);
    services.actions.bump_layer_order(action);
    true
  }

  /// Focus the highest-ranked interactive unit in a visible region.
  ///
  /// # Arguments
  ///
  /// * `region` - The region to focus.
  /// * `services` - The services used for this shell.
  /// * `env` - The application environment.
  pub fn focus_region(
    &mut self,
    region: ViewportId,
    services: &mut ShellServices<'_>,
    env: &mut Ctx,
  ) -> bool {
    services.layout.is_region_visible(region)
      && self.ordered_units().into_iter().any(|id| {
        if self.get(id).is_some_and(|entry| {
          entry.spec.region == region && entry.can_take_input() && entry.is_pointer_surface()
        }) {
          self.focus_unit(id, services, env)
        } else {
          false
        }
      })
  }

  /// Return the layout region of the current interaction focus.
  pub fn focused_region(&self) -> Option<ViewportId> {
    Some(self.get(self.focused?)?.spec.region)
  }

  /// Focus the next visible interactive region in viewport ID order, wrapping at the end.
  ///
  /// Return the new region, or None if no region can receive focus.
  pub fn cycle_focus_region(
    &mut self,
    services: &mut ShellServices<'_>,
    env: &mut Ctx,
  ) -> Option<ViewportId> {
    let regions: std::collections::BTreeSet<_> = self
      .ordered_units()
      .into_iter()
      .filter_map(|id| {
        let entry = self.get(id)?;
        let region = entry.spec.region;
        (entry.can_take_input()
          && entry.is_pointer_surface()
          && services.layout.is_region_visible(region))
        .then_some(region.0)
      })
      .collect();
    let current = self.focused_region();
    let next = regions
      .iter()
      .copied()
      .find(|&region| current.is_none_or(|id| id.0 < region))
      .or_else(|| regions.first().copied())?;
    let next = ViewportId(next);
    self.focus_region(next, services, env).then_some(next)
  }

  pub(super) fn refresh_focus(&mut self) {
    let requested = self
      .requested_focus
      .filter(|&id| self.get(id).is_some_and(Unit::can_take_input));
    self.requested_focus = requested;
    let next = requested.or_else(|| {
      self.ordered_units().into_iter().find(|&id| {
        self
          .get(id)
          .is_some_and(|entry| entry.can_take_input() && entry.is_pointer_surface())
      })
    });
    self.set_focus_owner(next);
  }

  pub(super) fn set_focus_owner(&mut self, next: Option<UnitId>) {
    if self.focused == next {
      return;
    }
    if let Some(id) = std::mem::replace(&mut self.focused, next) {
      self
        .notifications
        .push_back((id, UnitEvent::FocusChanged { focused: false }));
    }
    if let Some(id) = next {
      self
        .notifications
        .push_back((id, UnitEvent::FocusChanged { focused: true }));
    }
  }

  pub(super) fn release_raw_keys(&mut self, id: UnitId, modifiers: ModifiersState) {
    let Some(entry) = self.get_mut(id) else {
      return;
    };
    let keys = std::mem::take(&mut entry.raw_keys);
    self.notifications.extend(keys.into_iter().map(|key| {
      (
        id,
        UnitEvent::Key(UnitKeyEvent {
          state: KeyState::Released,
          synthetic: true,
          modifiers,
          ..key
        }),
      )
    }));
  }
}
