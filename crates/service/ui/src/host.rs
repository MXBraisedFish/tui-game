//! Per-unit animation state and pointer lifecycle.

use std::time::Duration;

use crate::{
  AnimationClock, AnimationObjects, AnimationService, AnimationUpdate, EventEnvelope, EventSeq,
  HitAreaEvent, HitAreaRegistry, PointerDispatchOutcome, PointerEvent,
};

/// A unit's animation objects and pointer hit areas.
///
/// Register visible areas between [`Self::begin_render`] and [`Self::end_render`].
/// Call [`Self::cancel_interactions`] when the unit loses interaction eligibility.
#[derive(Default)]
pub struct UiHost {
  animations: AnimationObjects,
  hit_areas: HitAreaRegistry,
}

impl UiHost {
  /// Create a private host with empty animation and hit area stores.
  pub fn new() -> Self {
    Self::default()
  }

  /// Borrow animation objects for observation.
  pub fn animations(&self) -> &AnimationObjects {
    &self.animations
  }

  /// Borrow animation objects for playback setup and mutation.
  pub fn animations_mut(&mut self) -> &mut AnimationObjects {
    &mut self.animations
  }

  /// Borrow hit area state and registered geometry.
  pub fn hit_areas(&self) -> &HitAreaRegistry {
    &self.hit_areas
  }

  /// Borrow the registry to manage areas and register geometry.
  pub fn hit_areas_mut(&mut self) -> &mut HitAreaRegistry {
    &mut self.hit_areas
  }

  /// Advance the animations associated with one clock.
  ///
  /// # Arguments
  ///
  /// * `service` - The service used to advance local animation objects.
  /// * `clock` - The clock to advance.
  /// * `dt` - The elapsed time for the clock.
  pub fn update_animations(
    &mut self,
    service: &AnimationService,
    clock: AnimationClock,
    dt: Duration,
  ) -> AnimationUpdate {
    service.update(&mut self.animations, clock, dt)
  }

  /// Report whether the given clock has active playback.
  pub fn has_active_animations(&self, service: &AnimationService, clock: AnimationClock) -> bool {
    service.has_active(&self.animations, clock)
  }

  /// Begin registering the hit geometry for a render.
  pub fn begin_render(&mut self) {
    self.hit_areas.begin_frame();
  }

  /// Finish registering hit geometry and return hover exits for vanished areas.
  pub fn end_render(&mut self, seq: EventSeq, frame: u64) -> Vec<EventEnvelope<HitAreaEvent>> {
    self.hit_areas.end_frame(seq, frame)
  }

  /// Route a pointer event and preserve its sequence and frame on the resulting events.
  pub fn handle_pointer(
    &mut self,
    envelope: &EventEnvelope<PointerEvent>,
  ) -> Vec<EventEnvelope<HitAreaEvent>> {
    self.hit_areas.handle_pointer(envelope)
  }

  /// Route a pointer event and report both the hit events and whether input was consumed.
  pub fn dispatch_pointer(
    &mut self,
    envelope: &EventEnvelope<PointerEvent>,
  ) -> PointerDispatchOutcome {
    self.hit_areas.dispatch_pointer(envelope)
  }

  /// Check whether a physical cell absorbs pointer input without changing interaction state.
  pub fn point_is_absorbed(&self, point: (u16, u16)) -> bool {
    self.hit_areas.point_is_absorbed(point)
  }

  /// Cancel active presses and hover when the unit loses interaction eligibility.
  pub fn cancel_interactions(
    &mut self,
    seq: EventSeq,
    frame: u64,
  ) -> Vec<EventEnvelope<HitAreaEvent>> {
    self.hit_areas.cancel_interactions(seq, frame)
  }
}
