//! Run with `cargo run --offline --locked -p tg-service-frame --example frame_service_smoke`.
//!
//! Requires a Rust toolchain and the locked workspace. No feature or external resource is needed.

use std::time::{Duration, Instant};

use tg_service_frame::{FixedRate, FrameService, SessionTimingPolicy, TargetFps};

fn exercise(cap: Option<u16>) -> usize {
  let start = Instant::now();
  let rate = FixedRate::hz(60).unwrap();
  let periodic = SessionTimingPolicy::new().with_fixed_rate(Some(rate));
  let mut frames = FrameService::new(start);
  frames.set_global_fps_cap(cap);
  assert_eq!(frames.global_fps_cap(), cap);
  let page = frames.register_clock(periodic.with_target_fps(TargetFps::limited(120).unwrap()));
  let toolbar = frames.register_clock(
    SessionTimingPolicy::new()
      .with_fixed_rate(Some(FixedRate::hz(2).unwrap()))
      .with_target_fps(TargetFps::OnDemand),
  );
  let hidden = frames.register_clock(periodic.with_target_fps(TargetFps::limited(30).unwrap()));
  assert!(frames.set_render_eligible(hidden, false));

  let mut page_renders = 0;
  let mut hidden_updates = 0;
  let mut fixed_steps = [0; 3];
  let mut toolbar_renders = 0;
  let end = start + rate.interval() * 60;
  for now in (0..=1000)
    .map(|millis| start + Duration::from_millis(millis))
    .chain([end])
  {
    let plan = frames.begin_tick(now);
    assert_eq!(
      [plan.clocks[0].id, plan.clocks[1].id, plan.clocks[2].id],
      [page, toolbar, hidden]
    );
    for (total, clock) in fixed_steps.iter_mut().zip(&plan.clocks) {
      *total += clock.fixed_steps;
      assert!(!clock.dropped_backlog);
    }
    page_renders += usize::from(plan.clocks[0].render_due);
    toolbar_renders += usize::from(plan.clocks[1].render_due);
    hidden_updates += usize::from(plan.clocks[2].frame_due.is_some());
    assert!(!plan.clocks[2].render_due);
  }
  assert_eq!(fixed_steps, [60, 2, 60]);
  assert_eq!(toolbar_renders, 1);
  assert!(hidden_updates >= if cap.is_some() { 15 } else { 30 });

  // Reveal at the next eligible periodic slot.
  frames.set_global_fps_cap(None);
  assert!(frames.set_render_eligible(hidden, true));
  let now = end + Duration::from_millis(34);
  let visible = frames.begin_tick(now);
  assert!(visible.clocks[2].frame_due.is_some());
  assert!(visible.clocks[2].render_due);

  assert!(frames.unregister_clock(page));
  assert!(frames.unregister_clock(hidden));
  assert_eq!(
    frames.next_wakeup_deadline(now, &[]),
    Some(start + Duration::from_millis(1500))
  );
  assert!(frames.mark_dirty(toolbar));
  assert_eq!(frames.next_wakeup_deadline(now, &[]), Some(now));
  assert!(frames.begin_tick(now).clocks[0].render_due);
  assert!(frames.unregister_clock(toolbar));
  assert!(!frames.mark_dirty(toolbar));
  assert_eq!(frames.next_wakeup_deadline(now, &[]), None);

  let replacement =
    frames.register_clock(SessionTimingPolicy::new().with_target_fps(TargetFps::OnDemand));
  assert_ne!(replacement, page);
  assert!(!frames.contains_clock(page));
  page_renders
}

fn main() {
  let uncapped = exercise(None);
  let capped = exercise(Some(15));
  assert!((120..=121).contains(&uncapped));
  assert!((15..=16).contains(&capped));
  assert!(capped < uncapped);
  println!(
    "frame service smoke passed: page renders {uncapped} -> {capped}, 60/2/60 fixed steps, hidden updates, on-demand wakeups, stale handles"
  );
}
