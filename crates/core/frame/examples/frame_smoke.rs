//! Validate the public API with `cargo run --offline --locked -p tg-core-frame --example frame_smoke`.
//!
//! Requires a Rust toolchain and the locked workspace. No feature or external resource is needed.

use std::time::{Duration, Instant};

use tg_core_frame::{
  FixedRate, FixedStepClock, FpsMeter, FramePacer, SessionTimingPolicy, TargetFps,
  earliest_deadline, wait_duration,
};

fn main() {
  let start = Instant::now();
  let rate = FixedRate::hz(60).unwrap();
  let mut clock = FixedStepClock::new();
  let mut pacer = FramePacer::new();
  let mut policy = SessionTimingPolicy::new().with_fixed_rate(Some(rate));
  let mut steps = 0;
  let mut frame_counts = [0; 4];
  for tick in 0..240 {
    let phase = tick / 60;
    policy.target_fps = [
      TargetFps::limited(15).unwrap(),
      TargetFps::limited(120).unwrap(),
      TargetFps::limited(240).unwrap(),
      TargetFps::OnDemand,
    ][phase];
    let now = start + rate.interval() * tick as u32;
    let outcome = clock.advance_with_policy(rate.interval(), &policy).unwrap();
    assert_eq!((outcome.steps, outcome.alpha), (1, 0.0));
    steps += outcome.steps;
    let target = policy.target_fps;
    let limit = target.effective_limit(None);
    if target.is_on_demand() {
      if pacer.is_due(now, target, None, tick % 10 == 0) {
        pacer.begin(now, limit);
        frame_counts[phase] += 1;
      }
    } else {
      let end = now + rate.interval();
      while let Some(deadline) = pacer.next_deadline(target, None, false, now) {
        let render_at = deadline.max(now);
        if render_at >= end {
          break;
        }
        pacer.begin(render_at, limit);
        frame_counts[phase] += 1;
      }
    }
  }
  assert_eq!(steps, 240);
  // The first 60 simulation slots end just after the 15th render interval.
  assert_eq!(frame_counts, [16, 120, 240, 6]);

  let long = clock
    .advance_with_policy(Duration::from_secs(4), &policy)
    .unwrap();
  assert_eq!(long.steps, 8);
  assert!(long.dropped_backlog);
  assert_eq!(
    clock.accumulator().as_nanos(),
    policy.max_delta.as_nanos() % rate.interval().as_nanos()
  );
  assert!((0.0..1.0).contains(&long.alpha));

  let mut meter = FpsMeter::new();
  meter.record(start);
  meter.record(start + Duration::from_millis(20));
  meter.record(start + Duration::from_millis(60));
  let expected = (0.02_f64 + (1.0 - (-0.04_f64).exp()) * 0.02).recip();
  assert_eq!(meter.sample_count(), 2);
  assert!((meter.fps() - expected).abs() < 1e-10);

  let fixed_deadline = start + clock.time_until_next(rate);
  let render_deadline = pacer.next_deadline(TargetFps::OnDemand, None, false, start);
  let deadline = earliest_deadline([Some(fixed_deadline), render_deadline]);
  assert_eq!(deadline, Some(fixed_deadline));
  assert_eq!(
    wait_duration(start, deadline),
    Some(clock.time_until_next(rate))
  );
  println!(
    "frame smoke passed: 240 fixed steps, render counts {frame_counts:?}, bounded catch-up, EMA, wakeup"
  );
}
