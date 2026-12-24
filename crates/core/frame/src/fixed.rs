//! Independent fixed-step simulation timing and session policy.

use std::time::Duration;

use crate::{FrameTimingError, TargetFps};

/// A positive fixed-step interval represented at nanosecond precision.
///
/// # Fields
///
/// * `interval` - The duration of one simulation step.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FixedRate {
  interval: Duration,
}

impl FixedRate {
  /// Construct a fixed rate from an integer frequency in hertz.
  ///
  /// # Errors
  ///
  /// Return [`FrameTimingError::ZeroFixedRate`] for zero hertz.
  ///
  /// # Examples
  ///
  /// ```
  /// use tg_core_frame::FixedRate;
  ///
  /// let rate = FixedRate::hz(60).unwrap();
  /// assert!((rate.hz_approx() - 60.0).abs() < 0.001);
  /// ```
  pub fn hz(hz: u16) -> Result<Self, FrameTimingError> {
    if hz == 0 {
      return Err(FrameTimingError::ZeroFixedRate);
    }
    Ok(Self {
      interval: Duration::from_secs_f64(1.0 / f64::from(hz)),
    })
  }

  /// Construct a fixed rate from a positive step interval.
  ///
  /// # Errors
  ///
  /// Return [`FrameTimingError::ZeroFixedInterval`] for a zero interval.
  ///
  /// # Examples
  ///
  /// ```
  /// use std::time::Duration;
  /// use tg_core_frame::FixedRate;
  ///
  /// let interval = Duration::from_millis(20);
  /// assert_eq!(FixedRate::from_interval(interval).unwrap().interval(), interval);
  /// ```
  pub fn from_interval(interval: Duration) -> Result<Self, FrameTimingError> {
    if interval.is_zero() {
      return Err(FrameTimingError::ZeroFixedInterval);
    }
    Ok(Self { interval })
  }

  /// Return the duration of one simulation step.
  pub fn interval(&self) -> Duration {
    self.interval
  }

  /// Return the reciprocal of the stored interval in hertz.
  pub fn hz_approx(&self) -> f64 {
    self.interval.as_secs_f64().recip()
  }
}

/// The independently configurable simulation and presentation settings for a session.
///
/// # Fields
///
/// * `fixed_rate` - The optional simulation frequency.
/// * `target_fps` - The presentation pacing policy.
/// * `max_delta` - The elapsed time admitted to simulation on one advance.
/// * `max_fixed_steps` - The simulation step budget per advance.
///
/// # Examples
///
/// ```
/// use tg_core_frame::{FixedRate, SessionTimingPolicy, TargetFps};
///
/// let policy = SessionTimingPolicy::new()
///   .with_fixed_rate(Some(FixedRate::hz(60).unwrap()))
///   .with_target_fps(TargetFps::OnDemand)
///   .with_max_fixed_steps(4).unwrap();
/// assert_eq!(policy.max_fixed_steps, 4);
/// assert!(policy.target_fps.is_on_demand());
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SessionTimingPolicy {
  /// The optional simulation frequency.
  pub fixed_rate: Option<FixedRate>,
  /// The presentation pacing policy.
  pub target_fps: TargetFps,
  /// The elapsed time admitted to simulation on one advance.
  pub max_delta: Duration,
  /// The simulation step budget per advance.
  pub max_fixed_steps: usize,
}

impl Default for SessionTimingPolicy {
  fn default() -> Self {
    Self::new()
  }
}

impl SessionTimingPolicy {
  /// Create a policy with simulation disabled, an unlimited render target, and bounded catch-up.
  pub fn new() -> Self {
    Self {
      fixed_rate: None,
      target_fps: TargetFps::Unlimited,
      max_delta: Duration::from_millis(250),
      max_fixed_steps: 8,
    }
  }

  /// Set the optional simulation frequency.
  pub fn with_fixed_rate(mut self, rate: Option<FixedRate>) -> Self {
    self.fixed_rate = rate;
    self
  }

  /// Set the presentation pacing policy.
  pub fn with_target_fps(mut self, target: TargetFps) -> Self {
    self.target_fps = target;
    self
  }

  /// Set the maximum elapsed time accepted per advance.
  pub fn with_max_delta(mut self, max_delta: Duration) -> Self {
    self.max_delta = max_delta;
    self
  }

  /// Set the maximum number of fixed steps per advance.
  ///
  /// # Errors
  ///
  /// Return [`FrameTimingError::ZeroMaxSteps`] if the step budget is zero.
  pub fn with_max_fixed_steps(mut self, max_steps: usize) -> Result<Self, FrameTimingError> {
    if max_steps == 0 {
      return Err(FrameTimingError::ZeroMaxSteps);
    }
    self.max_fixed_steps = max_steps;
    Ok(self)
  }
}

/// The simulation work and interpolation state produced by one advance.
///
/// # Fields
///
/// * `steps` - The number of complete steps to execute.
/// * `fixed_dt` - The duration to pass to each simulation step.
/// * `alpha` - The fraction of the next step accumulated so far.
/// * `dropped_backlog` - Whether complete steps beyond the budget were discarded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FixedStepOutcome {
  /// The number of complete steps to execute.
  pub steps: usize,
  /// The duration to pass to each simulation step.
  pub fixed_dt: Duration,
  /// The interpolation fraction in `[0.0, 1.0)`.
  pub alpha: f64,
  /// Whether the step budget caused complete steps to be discarded.
  pub dropped_backlog: bool,
}

/// An accumulator for simulation time between fixed steps.
///
/// # Fields
///
/// * `accumulator` - The unconsumed elapsed simulation time.
#[derive(Clone, Debug, Default)]
pub struct FixedStepClock {
  accumulator: Duration,
}

impl FixedStepClock {
  /// Create a clock with no accumulated time.
  pub fn new() -> Self {
    Self::default()
  }

  /// Accumulate bounded time and return the number of fixed simulation steps to execute.
  ///
  /// Keep the fractional step after discarding complete steps beyond the budget.
  /// A zero step budget discards all complete steps.
  ///
  /// # Arguments
  ///
  /// * `real_dt` - The elapsed wall time since the previous advance.
  /// * `rate` - The simulation frequency.
  /// * `max_delta` - The maximum wall time to accumulate on this advance.
  /// * `max_steps` - The maximum number of complete steps to return.
  ///
  /// # Examples
  ///
  /// ```
  /// use std::time::Duration;
  /// use tg_core_frame::{FixedRate, FixedStepClock};
  ///
  /// let mut clock = FixedStepClock::new();
  /// let rate = FixedRate::hz(50).unwrap();
  /// let result = clock.advance(Duration::from_millis(95), rate, Duration::from_secs(1), 2);
  /// assert_eq!(result.steps, 2);
  /// assert!(result.dropped_backlog);
  /// assert_eq!(result.alpha, 0.75);
  /// ```
  pub fn advance(
    &mut self,
    real_dt: Duration,
    rate: FixedRate,
    max_delta: Duration,
    max_steps: usize,
  ) -> FixedStepOutcome {
    let fixed_dt = rate.interval();
    let interval_ns = fixed_dt.as_nanos();
    let total_ns = self.accumulator.as_nanos() + real_dt.min(max_delta).as_nanos();
    let whole_steps = total_ns / interval_ns;
    let remainder_ns = total_ns % interval_ns;
    const NANOS_PER_SECOND: u128 = 1_000_000_000;
    self.accumulator = Duration::new(
      (remainder_ns / NANOS_PER_SECOND) as u64,
      (remainder_ns % NANOS_PER_SECOND) as u32,
    );
    FixedStepOutcome {
      steps: whole_steps.min(max_steps as u128) as usize,
      fixed_dt,
      alpha: self.alpha(rate),
      dropped_backlog: whole_steps > max_steps as u128,
    }
  }

  /// Apply a policy's simulation settings, leaving the accumulator intact when disabled.
  pub fn advance_with_policy(
    &mut self,
    real_dt: Duration,
    policy: &SessionTimingPolicy,
  ) -> Option<FixedStepOutcome> {
    let rate = policy.fixed_rate?;
    Some(self.advance(real_dt, rate, policy.max_delta, policy.max_fixed_steps))
  }

  /// Return the accumulated fraction of the next step, bounded below one.
  pub fn alpha(&self, rate: FixedRate) -> f64 {
    let fraction = self.accumulator.as_secs_f64() / rate.interval().as_secs_f64();
    fraction.min(1.0_f64.next_down())
  }

  /// Return the remaining time until the next simulation step is due.
  pub fn time_until_next(&self, rate: FixedRate) -> Duration {
    rate.interval().saturating_sub(self.accumulator)
  }

  /// Return the accumulated duration awaiting simulation.
  pub fn accumulator(&self) -> Duration {
    self.accumulator
  }

  /// Discard all accumulated simulation time.
  pub fn reset(&mut self) {
    self.accumulator = Duration::ZERO;
  }
}
