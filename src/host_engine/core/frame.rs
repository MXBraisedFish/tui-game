//! Independent deadline tracking for script callbacks and terminal presentation.

use std::time::{Duration, Instant};

/// Pace presentation independently of host polling and fixed simulation.
#[derive(Default)]
pub struct FrameScheduler {
  frame: u64,
  last_started: Option<Instant>,
  previous_limit: Option<u16>,
  next: Option<Instant>,
}

impl FrameScheduler {
  /// Return the identifier of the most recently started presentation.
  pub fn frame_number(&self) -> u64 {
    self.frame
  }

  /// Make the next presentation immediate, with a fresh delta baseline.
  pub fn reset(&mut self) {
    self.last_started = None;
    self.next = None;
  }

  /// Return the presentation deadline, or None when immediately eligible.
  pub fn deadline(&self, limit: Option<u16>) -> Option<Instant> {
    let interval = frame_interval(limit)?;
    if self.previous_limit == limit {
      self.next
    } else {
      self.last_started.map(|started| started + interval)
    }
  }

  /// Start one frame and return its actual delta from the previous start.
  pub fn begin(&mut self, now: Instant, limit: Option<u16>) -> Duration {
    let deadline = self.deadline(limit);
    self.next = frame_interval(limit).map(|interval| {
      // Keep phase through small wake delays, but skip missed presentation slots.
      let next = deadline.unwrap_or(now) + interval;
      if next <= now { now + interval } else { next }
    });
    self.previous_limit = limit;
    self.frame = self.frame.saturating_add(1);
    self
      .last_started
      .replace(now)
      .map_or(Duration::ZERO, |previous| {
        now.saturating_duration_since(previous)
      })
  }
}

fn frame_interval(limit: Option<u16>) -> Option<Duration> {
  limit.map(|fps| Duration::from_secs_f64(1.0 / f64::from(fps.max(1))))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn ten_seconds_of_presentations_after_the_immediate_first_frame() {
    for fps in [1, 5, 10, 30, 60, 120, 240] {
      let mut schedule = FrameScheduler::default();
      let start = Instant::now();
      assert!(schedule.deadline(Some(fps)).is_none());
      assert_eq!(schedule.begin(start, Some(fps)), Duration::ZERO);
      // Allow for rounding the ideal period to nanoseconds.
      let end = start + Duration::from_secs(10) + Duration::from_micros(1);
      let mut count = 0;
      while let Some(next) = schedule.deadline(Some(fps)).filter(|next| *next <= end) {
        assert_eq!(
          schedule.begin(next, Some(fps)),
          frame_interval(Some(fps)).unwrap()
        );
        count += 1;
      }
      assert_eq!(count, 10 * fps);
    }
  }

  #[test]
  fn switching_between_capped_and_uncapped_clocks_retains_actual_delta() {
    let mut clock = FrameScheduler::default();
    let mut now = Instant::now();
    assert_eq!(clock.begin(now, Some(1)), Duration::ZERO);
    for limit in [Some(30), Some(60), Some(240), None, Some(1)] {
      let step = frame_interval(limit).unwrap_or(Duration::from_millis(2));
      assert_eq!(clock.deadline(limit), limit.map(|_| now + step));
      now += step;
      assert_eq!(clock.begin(now, limit), step);
    }
    assert_eq!(clock.frame_number(), 6);
  }

  #[test]
  fn retargets_from_latest_presentation_and_skips_a_stall() {
    let mut schedule = FrameScheduler::default();
    let start = Instant::now();
    schedule.begin(start, Some(1));
    assert_eq!(
      schedule.deadline(Some(1)),
      Some(start + Duration::from_secs(1))
    );
    let fast = schedule.deadline(Some(240)).unwrap();
    assert!(fast < start + Duration::from_millis(5));
    let later = start + Duration::from_millis(150);
    assert_eq!(schedule.begin(later, Some(240)), Duration::from_millis(150));
    assert!(schedule.deadline(Some(240)).unwrap() > later);
    assert_eq!(
      schedule.deadline(Some(1)),
      Some(later + Duration::from_secs(1))
    );
    assert!(schedule.deadline(None).is_none());
    schedule.reset();
    assert_eq!(
      schedule.begin(later + Duration::from_secs(10), Some(1)),
      Duration::ZERO
    );
  }
}
