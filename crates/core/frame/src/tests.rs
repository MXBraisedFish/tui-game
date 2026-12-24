//! Regression coverage for timing bounds and scheduling transitions.

use std::time::{Duration, Instant};

use crate::*;

#[test]
fn validates_timing_settings_and_caps() {
  assert_eq!(FixedRate::hz(0), Err(FrameTimingError::ZeroFixedRate));
  assert_eq!(
    FixedRate::from_interval(Duration::ZERO),
    Err(FrameTimingError::ZeroFixedInterval)
  );
  assert_eq!(TargetFps::limited(0), Err(FrameTimingError::ZeroTargetFps));
  assert_eq!(
    SessionTimingPolicy::new().with_max_fixed_steps(0),
    Err(FrameTimingError::ZeroMaxSteps)
  );
  assert_eq!(TargetFps::Limited(0).effective_limit(Some(0)), Some(1));
  assert_eq!(TargetFps::Unlimited.effective_limit(Some(75)), Some(75));
  assert_eq!(TargetFps::OnDemand.effective_limit(Some(75)), None);
  let policy = SessionTimingPolicy::default();
  assert_eq!(policy.max_delta, Duration::from_millis(250));
  assert_eq!(policy.max_fixed_steps, 8);
}

#[test]
fn clamps_before_stepping_and_preserves_fractional_time() {
  let mut clock = FixedStepClock::new();
  let rate = FixedRate::hz(50).unwrap();
  let policy = SessionTimingPolicy::new()
    .with_fixed_rate(Some(rate))
    .with_max_delta(Duration::from_millis(75))
    .with_max_fixed_steps(2)
    .unwrap();
  let outcome = clock
    .advance_with_policy(Duration::from_secs(1), &policy)
    .unwrap();
  assert_eq!(outcome.steps, 2);
  assert!(outcome.dropped_backlog);
  assert_eq!(clock.accumulator(), Duration::from_millis(15));
  assert_eq!(clock.time_until_next(rate), Duration::from_millis(5));
  assert!(
    clock
      .advance_with_policy(Duration::from_secs(1), &SessionTimingPolicy::new())
      .is_none()
  );
  let outcome = clock
    .advance_with_policy(Duration::from_millis(5), &policy)
    .unwrap();
  assert_eq!(outcome.steps, 1);
  assert!(!outcome.dropped_backlog);
  clock.reset();
  assert_eq!(clock.accumulator(), Duration::ZERO);
}

#[test]
fn preserves_nanosecond_remainders_at_extreme_intervals() {
  let mut clock = FixedStepClock::new();
  let rate = FixedRate::from_interval(Duration::MAX).unwrap();
  let nearly_complete = Duration::MAX - Duration::from_nanos(1);
  let outcome = clock.advance(nearly_complete, rate, Duration::MAX, 1);
  assert!(outcome.alpha < 1.0);
  assert_eq!(clock.time_until_next(rate), Duration::from_nanos(1));
  let outcome = clock.advance(Duration::MAX, rate, Duration::MAX, 0);
  assert_eq!(outcome.steps, 0);
  assert!(outcome.dropped_backlog);
  assert_eq!(clock.accumulator(), nearly_complete);
}

#[test]
fn render_cadence_spans_slow_and_fast_simulation_ratios() {
  let start = Instant::now();
  for fps in [15, 120, 240] {
    let mut pacer = FramePacer::new();
    let limit = Some(fps);
    pacer.begin(start, limit);
    let end = start + Duration::from_secs(10) + Duration::from_micros(2);
    let mut rendered = 0;
    while let Some(next) = pacer.deadline(limit).filter(|next| *next <= end) {
      pacer.begin(next, limit);
      rendered += 1;
    }
    assert_eq!(rendered, 10 * fps);
  }
}

#[test]
fn pacing_keeps_phase_skips_missed_slots_and_retargets() {
  let start = Instant::now();
  let mut pacer = FramePacer::new();
  let limit = Some(50);
  assert_eq!(pacer.begin(start, limit), (1, Duration::ZERO));
  let late = start + Duration::from_millis(25);
  assert_eq!(pacer.begin(late, limit), (2, Duration::from_millis(25)));
  assert_eq!(
    pacer.deadline(limit),
    Some(start + Duration::from_millis(40))
  );
  let stalled = start + Duration::from_millis(125);
  assert_eq!(pacer.begin(stalled, limit), (3, Duration::from_millis(100)));
  assert_eq!(
    pacer.deadline(limit),
    Some(stalled + Duration::from_millis(20))
  );
  assert_eq!(
    pacer.deadline(Some(100)),
    Some(stalled + Duration::from_millis(10))
  );
  assert!(!pacer.is_due(stalled, TargetFps::OnDemand, Some(1), false));
  assert!(pacer.is_due(stalled, TargetFps::OnDemand, Some(1), true));
  pacer.reset();
  assert_eq!(pacer.begin(stalled, limit), (4, Duration::ZERO));
}

#[test]
fn meter_ignores_non_increasing_timestamps_and_resets() {
  let start = Instant::now();
  let later = start + Duration::from_millis(20);
  let mut meter = FpsMeter::new();
  meter.record(start);
  meter.record(later);
  meter.record(later);
  meter.record(start);
  meter.record(later + Duration::from_millis(20));
  assert_eq!(meter.sample_count(), 2);
  assert_eq!(meter.fps(), 50.0);
  meter.reset();
  assert_eq!((meter.sample_count(), meter.fps()), (0, 0.0));
  assert_eq!(earliest_deadline([None, None]), None);
  assert_eq!(wait_duration(later, Some(start)), Some(Duration::ZERO));
}
