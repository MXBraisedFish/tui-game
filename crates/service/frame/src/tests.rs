//! Regression tests for session ownership and scheduling decisions.

use super::*;

#[test]
fn slot_reuse_preserves_registration_order_and_invalidates_stale_handles() {
  let now = Instant::now();
  let mut service = FrameService::new(now);
  let first = service.register_clock(SessionTimingPolicy::new());
  let second = service.register_clock(SessionTimingPolicy::new());
  assert!(service.unregister_clock(first));
  let replacement = service.register_clock(SessionTimingPolicy::new());
  assert_ne!(first, replacement);
  assert!(!service.contains_clock(first));
  assert!(!service.unregister_clock(first));
  assert!(!service.set_policy(first, SessionTimingPolicy::new()));
  assert!(!service.record_clock_frame(first, now));
  assert_eq!(service.clock_fps(first), None);
  assert_eq!(service.clock_count(), 2);
  let plans = service.begin_tick(now).clocks;
  assert_eq!([plans[0].id, plans[1].id], [second, replacement]);
}

#[test]
fn hiding_does_not_pause_frames_and_revealing_respects_periodic_deadlines() {
  let now = Instant::now();
  let mut service = FrameService::new(now);
  let rate = FixedRate::hz(50).unwrap();
  let policy = SessionTimingPolicy::new()
    .with_fixed_rate(Some(rate))
    .with_target_fps(TargetFps::limited(25).unwrap());
  let id = service.register_clock(policy);
  assert!(service.begin_tick(now).clocks[0].render_due);
  assert!(service.set_render_eligible(id, false));
  let hidden_time = now + Duration::from_millis(40);
  let hidden = service.begin_tick(hidden_time);
  assert_eq!(hidden.clocks[0].fixed_steps, 2);
  assert_eq!(hidden.clocks[0].frame_due.unwrap().frame_number, 2);
  assert!(!hidden.clocks[0].render_due);
  assert!(!hidden.should_present);
  assert!(service.set_render_eligible(id, true));
  assert_eq!(service.is_render_eligible(id), Some(true));
  assert!(!service.begin_tick(hidden_time).should_present);
  assert!(service.begin_tick(now + Duration::from_millis(80)).clocks[0].render_due);
}

#[test]
fn newly_visible_on_demand_clock_requests_a_redraw() {
  let now = Instant::now();
  let mut service = FrameService::new(now);
  let id = service.register_clock(SessionTimingPolicy::new().with_target_fps(TargetFps::OnDemand));
  assert!(service.begin_tick(now).should_present);
  assert!(service.set_render_eligible(id, false));
  assert_eq!(service.next_wakeup_deadline(now, &[]), None);
  assert!(service.mark_dirty(id));
  let hidden = service.begin_tick(now);
  assert!(hidden.clocks[0].frame_due.is_some());
  assert!(!hidden.should_present);
  // After consuming its dynamic update once, a covered on-demand clock sleeps instead of spinning.
  assert_eq!(service.next_wakeup_deadline(now, &[]), None);
  let idle_hidden = service.begin_tick(now);
  assert!(idle_hidden.clocks[0].frame_due.is_none());
  assert!(!idle_hidden.should_present);
  assert!(service.set_render_eligible(id, true));
  assert_eq!(service.next_wakeup_deadline(now, &[]), Some(now));
  assert!(service.begin_tick(now).clocks[0].render_due);
  assert_eq!(service.next_wakeup_deadline(now, &[]), None);
}

#[test]
fn switching_fixed_rates_preserves_time_until_explicit_reset() {
  let start = Instant::now();
  let mut service = FrameService::new(start);
  let id = service
    .register_clock(SessionTimingPolicy::new().with_fixed_rate(Some(FixedRate::hz(50).unwrap())));
  let now = start + Duration::from_millis(15);
  assert_eq!(service.begin_tick(now).clocks[0].fixed_steps, 0);
  assert!(service.set_fixed_rate(id, None));
  let now = now + Duration::from_millis(10);
  let disabled = service.begin_tick(now);
  assert_eq!(disabled.clocks[0].fixed_dt, None);
  assert_eq!(disabled.clocks[0].frame_due.unwrap().alpha, 0.0);
  assert!(service.set_fixed_rate(id, Some(FixedRate::hz(100).unwrap())));
  let resumed = service.begin_tick(now);
  assert_eq!(resumed.clocks[0].fixed_steps, 1);
  assert_eq!(resumed.clocks[0].frame_due.unwrap().alpha, 0.5);
  assert!(service.reset_fixed_accumulator(id));
  assert_eq!(
    service.begin_tick(now).clocks[0].frame_due.unwrap().alpha,
    0.0
  );
}

#[test]
fn combines_deadlines_and_tracks_actual_presentations() {
  let start = Instant::now();
  let mut service = FrameService::new(start);
  let id = service.register_clock(SessionTimingPolicy::new().with_target_fps(TargetFps::OnDemand));
  let later = start + Duration::from_millis(20);
  service.begin_tick(start);
  assert_eq!(service.next_wakeup_deadline(start, &[later]), Some(later));
  service.mark_global_dirty();
  assert_eq!(service.next_wakeup_deadline(start, &[later]), Some(start));
  let plan = service.begin_tick(start);
  assert!(plan.should_present);
  assert!(!plan.clocks[0].render_due);
  assert!(!service.begin_tick(start).should_present);
  service.record_clock_frame(id, start);
  service.record_clock_frame(id, later);
  service.record_present(start);
  service.record_present(start + Duration::from_millis(40));
  assert_eq!(service.clock_fps(id), Some(50.0));
  assert_eq!(service.global_fps(), 25.0);
  assert_eq!(service.present_frame_number(), 2);
}
