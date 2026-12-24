//! Deterministic multi-session fixed-step and presentation scheduling.
//!
//! Inject a monotonic time at each host tick. Execute the returned plans in registration order
//! and record completed frames to measure their actual presentation rates.

use std::time::{Duration, Instant};

use tg_core_arena::Arena;
use tg_core_frame::{FixedStepClock, FpsMeter, FramePacer, earliest_deadline};

pub use tg_core_frame::{
  FixedRate, FixedStepOutcome, FrameTimingError, SessionTimingPolicy, TargetFps,
};

/// A service-local generational handle for a registered clock.
///
/// # Fields
///
/// * The arena slot and generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FrameClockId((u32, u32));

/// The timing information for a scheduled dynamic frame.
///
/// # Fields
///
/// * `frame_number` - The session's dynamic frame number.
/// * `frame_dt` - The time since the previous dynamic frame.
/// * `alpha` - The fixed-step interpolation fraction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameStep {
  /// The session's dynamic frame number.
  pub frame_number: u64,
  /// The time since the previous dynamic frame, or zero on the first.
  pub frame_dt: Duration,
  /// The fixed-step interpolation fraction in `[0.0, 1.0)`.
  pub alpha: f64,
}

/// The simulation, dynamic update, and render work due for one clock.
///
/// # Fields
///
/// * `id` - The clock that owns this work.
/// * `fixed_steps` - The number of due simulation steps.
/// * `fixed_dt` - The duration of each simulation step, if enabled.
/// * `dropped_backlog` - Whether excess fixed steps were discarded.
/// * `frame_due` - The timing for a due dynamic update.
/// * `render_due` - Whether to render after the update.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClockTickPlan {
  /// The clock that owns this work.
  pub id: FrameClockId,
  /// The number of due simulation steps.
  pub fixed_steps: usize,
  /// The duration of each simulation step, if enabled.
  pub fixed_dt: Option<Duration>,
  /// Whether excess fixed steps were discarded.
  pub dropped_backlog: bool,
  /// The timing for a due dynamic update, even if rendering is hidden.
  pub frame_due: Option<FrameStep>,
  /// Whether to render after the update.
  pub render_due: bool,
}

/// The scheduling decisions for one host tick.
///
/// # Fields
///
/// * `host_dt` - The elapsed time since the previous tick.
/// * `clocks` - The active clocks' work in registration order.
/// * `should_present` - Whether to present the composed output.
#[derive(Clone, Debug, PartialEq)]
pub struct TickPlan {
  /// The elapsed time since the previous tick.
  pub host_dt: Duration,
  /// The active clocks' work in registration order.
  pub clocks: Vec<ClockTickPlan>,
  /// Whether a session render is scheduled or a global redraw was requested.
  pub should_present: bool,
}

struct Clock {
  policy: SessionTimingPolicy,
  fixed: FixedStepClock,
  pacer: FramePacer,
  meter: FpsMeter,
  render_eligible: bool,
  update_dirty: bool,
  render_dirty: bool,
}

impl Clock {
  fn on_demand_due(&self) -> bool {
    self.update_dirty || (self.render_dirty && self.render_eligible)
  }
}

/// The owner of active session clocks and global presentation measurements.
///
/// # Fields
///
/// * `clocks` - The generational storage for live clock state.
/// * `registration_order` - The live handles in scheduling order.
/// * `last_tick` - The host timestamp used to compute the next delta.
/// * `global_cap` - The optional presentation cap used by session pacers.
/// * `global_dirty` - Whether host composition needs to be presented.
/// * `present_meter` - The FPS meter for completed global presentations.
/// * `present_frame_number` - The number of recorded global presentations.
///
/// # Examples
///
/// ```
/// use std::time::Instant;
/// use tg_service_frame::{FrameService, SessionTimingPolicy, TargetFps};
///
/// let now = Instant::now();
/// let mut frames = FrameService::new(now);
/// let id = frames.register_clock(SessionTimingPolicy::new().with_target_fps(TargetFps::OnDemand));
/// assert!(frames.begin_tick(now).should_present);
/// assert!(!frames.begin_tick(now).should_present);
/// assert!(frames.mark_dirty(id));
/// assert!(frames.begin_tick(now).clocks[0].render_due);
/// ```
pub struct FrameService {
  clocks: Arena<Clock>,
  registration_order: Vec<FrameClockId>,
  last_tick: Instant,
  global_cap: Option<u16>,
  global_dirty: bool,
  present_meter: FpsMeter,
  present_frame_number: u64,
}

impl FrameService {
  /// Create an empty scheduler with the supplied host time baseline.
  pub fn new(now: Instant) -> Self {
    Self {
      clocks: Arena::new(),
      registration_order: Vec::new(),
      last_tick: now,
      global_cap: None,
      global_dirty: false,
      present_meter: FpsMeter::new(),
      present_frame_number: 0,
    }
  }

  /// Set the optional player cap used by periodic presentation clocks.
  pub fn set_global_fps_cap(&mut self, cap: Option<u16>) {
    self.global_cap = cap;
  }

  /// Return the configured player cap.
  pub fn global_fps_cap(&self) -> Option<u16> {
    self.global_cap
  }

  /// Register a visible, dirty clock with fresh timing state.
  pub fn register_clock(&mut self, policy: SessionTimingPolicy) -> FrameClockId {
    let id = FrameClockId(self.clocks.insert(Clock {
      policy,
      fixed: FixedStepClock::new(),
      pacer: FramePacer::new(),
      meter: FpsMeter::new(),
      render_eligible: true,
      update_dirty: true,
      render_dirty: true,
    }));
    self.registration_order.push(id);
    id
  }

  /// Remove a live clock and invalidate its handle.
  ///
  /// Return whether the handle referred to a live clock.
  pub fn unregister_clock(&mut self, id: FrameClockId) -> bool {
    let (slot, generation) = id.0;
    if self.clocks.remove(slot, generation).is_none() {
      return false;
    }
    self.registration_order.retain(|&entry| entry != id);
    true
  }

  /// Report whether the handle refers to a live clock.
  pub fn contains_clock(&self, id: FrameClockId) -> bool {
    self.clock(id).is_some()
  }

  /// Return the number of registered clocks.
  pub fn clock_count(&self) -> usize {
    self.registration_order.len()
  }

  /// Return the live clock's timing policy, if any.
  pub fn policy(&self, id: FrameClockId) -> Option<SessionTimingPolicy> {
    self.clock(id).map(|clock| clock.policy)
  }

  /// Replace a live clock's policy while preserving its timing state.
  pub fn set_policy(&mut self, id: FrameClockId, policy: SessionTimingPolicy) -> bool {
    self.update_clock(id, |clock| clock.policy = policy)
  }

  /// Set or disable the fixed frequency while preserving the accumulator.
  pub fn set_fixed_rate(&mut self, id: FrameClockId, rate: Option<FixedRate>) -> bool {
    self.update_clock(id, |clock| clock.policy.fixed_rate = rate)
  }

  /// Discard a live clock's accumulated fixed time.
  pub fn reset_fixed_accumulator(&mut self, id: FrameClockId) -> bool {
    self.update_clock(id, |clock| clock.fixed.reset())
  }

  /// Set a live clock's dynamic frame target.
  pub fn set_target_fps(&mut self, id: FrameClockId, target: TargetFps) -> bool {
    self.update_clock(id, |clock| clock.policy.target_fps = target)
  }

  /// Change render eligibility without pausing fixed steps or dynamic updates.
  ///
  /// Mark a newly visible clock dirty for its next eligible presentation slot.
  pub fn set_render_eligible(&mut self, id: FrameClockId, eligible: bool) -> bool {
    self.update_clock(id, |clock| {
      if eligible && !clock.render_eligible {
        clock.update_dirty = true;
        clock.render_dirty = true;
      }
      clock.render_eligible = eligible;
    })
  }

  /// Return whether the live clock is eligible to render.
  pub fn is_render_eligible(&self, id: FrameClockId) -> Option<bool> {
    self.clock(id).map(|clock| clock.render_eligible)
  }

  /// Request a redraw on the clock's next eligible frame.
  pub fn mark_dirty(&mut self, id: FrameClockId) -> bool {
    self.update_clock(id, |clock| {
      clock.update_dirty = true;
      clock.render_dirty = true;
    })
  }

  /// Request presentation on the next host tick independently of session rendering.
  pub fn mark_global_dirty(&mut self) {
    self.global_dirty = true;
  }

  /// Plan due simulation and presentation work at the supplied host timestamp.
  ///
  /// Consume each clock's dynamic update dirty bit when `frame_due` runs, and retain its
  /// pending render dirty bit until a visible render is actually scheduled so covered
  /// on-demand clocks run their dynamic update once without busy-spinning. Consume the
  /// global dirty bit once, independently of the session clocks.
  pub fn begin_tick(&mut self, now: Instant) -> TickPlan {
    let host_dt = now.saturating_duration_since(std::mem::replace(&mut self.last_tick, now));
    let mut should_present = std::mem::take(&mut self.global_dirty);
    let mut plans = Vec::with_capacity(self.registration_order.len());

    for &id in &self.registration_order {
      let (slot, generation) = id.0;
      let Some(clock) = self.clocks.get_mut(slot, generation) else {
        continue;
      };
      let fixed = clock.fixed.advance_with_policy(host_dt, &clock.policy);
      let target = clock.policy.target_fps;
      let due_flag = clock.on_demand_due();
      let frame_due = clock
        .pacer
        .is_due(now, target, self.global_cap, due_flag)
        .then(|| {
          let (frame_number, frame_dt) = clock
            .pacer
            .begin(now, target.effective_limit(self.global_cap));
          FrameStep {
            frame_number,
            frame_dt,
            alpha: fixed.map_or(0.0, |outcome| outcome.alpha),
          }
        });

      if frame_due.is_some() {
        clock.update_dirty = false;
      }
      let render_due = frame_due.is_some() && clock.render_eligible;
      if render_due {
        clock.render_dirty = false;
        should_present = true;
      }
      plans.push(ClockTickPlan {
        id,
        fixed_steps: fixed.map_or(0, |outcome| outcome.steps),
        fixed_dt: fixed.map(|outcome| outcome.fixed_dt),
        dropped_backlog: fixed.is_some_and(|outcome| outcome.dropped_backlog),
        frame_due,
        render_due,
      });
    }

    TickPlan {
      host_dt,
      clocks: plans,
      should_present,
    }
  }

  /// Record completion of a rendered clock frame.
  pub fn record_clock_frame(&mut self, id: FrameClockId, now: Instant) -> bool {
    self.update_clock(id, |clock| clock.meter.record(now))
  }

  /// Return the clock's measured FPS, if the handle is live.
  pub fn clock_fps(&self, id: FrameClockId) -> Option<f64> {
    self.clock(id).map(|clock| clock.meter.fps())
  }

  /// Record a completed global presentation.
  pub fn record_present(&mut self, now: Instant) {
    self.present_frame_number = self.present_frame_number.saturating_add(1);
    self.present_meter.record(now);
  }

  /// Return the measured global presentation FPS.
  pub fn global_fps(&self) -> f64 {
    self.present_meter.fps()
  }

  /// Return the number of recorded global presentations.
  pub fn present_frame_number(&self) -> u64 {
    self.present_frame_number
  }

  /// Return the earliest fixed, dynamic, global redraw, or external wakeup.
  ///
  /// Query after planning a tick at `now` to express fixed deadlines relative to the
  /// most recently advanced simulation state.
  pub fn next_wakeup_deadline(
    &self,
    now: Instant,
    external_deadlines: &[Instant],
  ) -> Option<Instant> {
    let session_deadlines = self
      .registration_order
      .iter()
      .filter_map(|&id| self.clock(id))
      .flat_map(|clock| {
        [
          clock
            .policy
            .fixed_rate
            .and_then(|rate| now.checked_add(clock.fixed.time_until_next(rate))),
          clock.pacer.next_deadline(
            clock.policy.target_fps,
            self.global_cap,
            clock.on_demand_due(),
            now,
          ),
        ]
      });
    earliest_deadline(
      session_deadlines
        .chain([self.global_dirty.then_some(now)])
        .chain(external_deadlines.iter().copied().map(Some)),
    )
  }

  fn clock(&self, id: FrameClockId) -> Option<&Clock> {
    let (slot, generation) = id.0;
    self.clocks.get(slot, generation)
  }

  fn update_clock(&mut self, id: FrameClockId, update: impl FnOnce(&mut Clock)) -> bool {
    let (slot, generation) = id.0;
    let Some(clock) = self.clocks.get_mut(slot, generation) else {
      return false;
    };
    update(clock);
    true
  }
}

#[cfg(test)]
mod tests;
