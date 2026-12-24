//! Presentation deadlines and timing measurements.

use std::time::{Duration, Instant};

use crate::FrameTimingError;

/// A session's requested presentation schedule.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TargetFps {
  /// A target rate in frames per second.
  Limited(u16),
  /// Present on each opportunity, subject to the player cap.
  Unlimited,
  /// Present only when a redraw is requested.
  OnDemand,
}

impl TargetFps {
  /// Construct a positive presentation limit.
  ///
  /// # Errors
  ///
  /// Return [`FrameTimingError::ZeroTargetFps`] for a zero limit.
  ///
  /// # Examples
  ///
  /// ```
  /// use tg_core_frame::TargetFps;
  ///
  /// assert_eq!(TargetFps::limited(120).unwrap().effective_limit(Some(60)), Some(60));
  /// ```
  pub fn limited(fps: u16) -> Result<Self, FrameTimingError> {
    if fps == 0 {
      return Err(FrameTimingError::ZeroTargetFps);
    }
    Ok(Self::Limited(fps))
  }

  /// Return the effective periodic frame limit after applying the player cap.
  ///
  /// A limited target is bounded below by one. An unlimited target inherits the cap.
  /// An on-demand target has no periodic limit.
  pub fn effective_limit(self, player_cap: Option<u16>) -> Option<u16> {
    match self {
      Self::Limited(target) => Some(player_cap.map_or(target, |cap| cap.min(target)).max(1)),
      Self::Unlimited => player_cap,
      Self::OnDemand => None,
    }
  }

  /// Report whether presentation requires a redraw request.
  pub fn is_on_demand(self) -> bool {
    self == Self::OnDemand
  }
}

/// A presentation clock with a phase-preserving deadline and a monotonic frame number.
///
/// # Fields
///
/// * `frame` - The number of frames started.
/// * `last_started` - The previous frame's actual start timestamp.
/// * `previous_limit` - The effective limit at the previous start.
/// * `next` - The next slot at the previous limit.
#[derive(Clone, Debug, Default)]
pub struct FramePacer {
  frame: u64,
  last_started: Option<Instant>,
  previous_limit: Option<u16>,
  next: Option<Instant>,
}

impl FramePacer {
  /// Create a clock that can immediately start its first frame.
  pub fn new() -> Self {
    Self::default()
  }

  /// Return the number of frames started.
  pub fn frame_number(&self) -> u64 {
    self.frame
  }

  /// Return the next periodic deadline, or `None` when immediately eligible.
  ///
  /// Recompute the deadline from the last actual start if the effective limit changes.
  pub fn deadline(&self, limit: Option<u16>) -> Option<Instant> {
    let interval = frame_interval(limit)?;
    if self.previous_limit == limit {
      self.next
    } else {
      self.last_started?.checked_add(interval)
    }
  }

  /// Return the next presentation wakeup for the supplied target.
  ///
  /// Return `None` for a clean on-demand session and `Some(now)` for an immediately eligible
  /// presentation with no scheduled deadline. Dirty only gates on-demand presentation.
  ///
  /// # Arguments
  ///
  /// * `target` - The requested presentation policy.
  /// * `player_cap` - The optional player limit in frames per second.
  /// * `dirty` - Whether a redraw was requested.
  /// * `now` - The caller's current monotonic timestamp.
  ///
  /// # Examples
  ///
  /// ```
  /// use std::time::Instant;
  /// use tg_core_frame::{FramePacer, TargetFps};
  ///
  /// let now = Instant::now();
  /// let pacer = FramePacer::new();
  /// assert_eq!(pacer.next_deadline(TargetFps::OnDemand, None, false, now), None);
  /// assert_eq!(pacer.next_deadline(TargetFps::OnDemand, None, true, now), Some(now));
  /// ```
  pub fn next_deadline(
    &self,
    target: TargetFps,
    player_cap: Option<u16>,
    dirty: bool,
    now: Instant,
  ) -> Option<Instant> {
    if target.is_on_demand() && !dirty {
      return None;
    }
    Some(
      self
        .deadline(target.effective_limit(player_cap))
        .unwrap_or(now),
    )
  }

  /// Report whether a frame is eligible to start now.
  ///
  /// # Arguments
  ///
  /// * `now` - The caller's current monotonic timestamp.
  /// * `target` - The requested presentation policy.
  /// * `player_cap` - The optional player limit in frames per second.
  /// * `dirty` - Whether a redraw was requested.
  pub fn is_due(
    &self,
    now: Instant,
    target: TargetFps,
    player_cap: Option<u16>,
    dirty: bool,
  ) -> bool {
    self
      .next_deadline(target, player_cap, dirty, now)
      .is_some_and(|deadline| deadline <= now)
  }

  /// Start a frame and return its serial number and elapsed time since the previous start.
  ///
  /// Preserve phase through small delays and reschedule from the actual start after missing a
  /// slot. The first start after construction or reset has zero elapsed time.
  ///
  /// # Examples
  ///
  /// ```
  /// use std::time::{Duration, Instant};
  /// use tg_core_frame::FramePacer;
  ///
  /// let start = Instant::now();
  /// let mut pacer = FramePacer::new();
  /// assert_eq!(pacer.begin(start, Some(50)), (1, Duration::ZERO));
  /// assert_eq!(pacer.deadline(Some(50)), Some(start + Duration::from_millis(20)));
  /// ```
  pub fn begin(&mut self, now: Instant, limit: Option<u16>) -> (u64, Duration) {
    let deadline = self.deadline(limit);
    self.next = frame_interval(limit).and_then(|interval| {
      deadline
        .unwrap_or(now)
        .checked_add(interval)
        .filter(|next| *next > now)
        .or_else(|| now.checked_add(interval))
    });
    self.previous_limit = limit;
    self.frame = self.frame.saturating_add(1);
    let delta = self
      .last_started
      .replace(now)
      .map_or(Duration::ZERO, |previous| {
        now.saturating_duration_since(previous)
      });
    (self.frame, delta)
  }

  /// Clear the deadline and elapsed-time baseline while retaining the frame number.
  pub fn reset(&mut self) {
    self.last_started = None;
    self.previous_limit = None;
    self.next = None;
  }
}

fn frame_interval(limit: Option<u16>) -> Option<Duration> {
  limit.map(|fps| Duration::from_secs_f64(1.0 / f64::from(fps.max(1))))
}

/// An exponentially smoothed measurement of presentation intervals.
///
/// # Fields
///
/// * `last_completion` - The latest accepted completion timestamp.
/// * `smoothed_interval` - The smoothed interval in seconds.
/// * `samples` - The count of accepted positive intervals.
#[derive(Clone, Debug, Default)]
pub struct FpsMeter {
  last_completion: Option<Instant>,
  smoothed_interval: Option<f64>,
  samples: u64,
}

impl FpsMeter {
  /// Create a meter with no presentation samples.
  pub fn new() -> Self {
    Self::default()
  }

  /// Record a presentation completion timestamp.
  ///
  /// Use the first completion as a baseline and ignore duplicate or earlier timestamps.
  /// Weight each subsequent positive interval by `1 - exp(-seconds)`.
  ///
  /// # Examples
  ///
  /// ```
  /// use std::time::{Duration, Instant};
  /// use tg_core_frame::FpsMeter;
  ///
  /// let start = Instant::now();
  /// let mut meter = FpsMeter::new();
  /// meter.record(start);
  /// meter.record(start + Duration::from_millis(20));
  /// assert_eq!(meter.sample_count(), 1);
  /// assert_eq!(meter.fps(), 50.0);
  /// ```
  pub fn record(&mut self, now: Instant) {
    if let Some(previous) = self.last_completion {
      let seconds = now.saturating_duration_since(previous).as_secs_f64();
      if seconds == 0.0 {
        return;
      }
      self.smoothed_interval = Some(self.smoothed_interval.map_or(seconds, |average| {
        let weight = 1.0 - (-seconds).exp();
        average + weight * (seconds - average)
      }));
      self.samples = self.samples.saturating_add(1);
    }
    self.last_completion = Some(now);
  }

  /// Return smoothed frames per second, or zero before the first positive interval.
  pub fn fps(&self) -> f64 {
    self.smoothed_interval.map_or(0.0, f64::recip)
  }

  /// Return the number of positive presentation intervals observed.
  pub fn sample_count(&self) -> u64 {
    self.samples
  }

  /// Clear the baseline, smoothed interval, and sample count.
  pub fn reset(&mut self) {
    *self = Self::new();
  }
}

/// Return the earliest scheduled wakeup, ignoring absent deadlines.
///
/// # Examples
///
/// ```
/// use std::time::{Duration, Instant};
/// use tg_core_frame::earliest_deadline;
///
/// let now = Instant::now();
/// assert_eq!(earliest_deadline([None, Some(now + Duration::from_secs(1)), Some(now)]), Some(now));
/// ```
pub fn earliest_deadline(deadlines: impl IntoIterator<Item = Option<Instant>>) -> Option<Instant> {
  deadlines.into_iter().flatten().min()
}

/// Return the time until a scheduled wakeup, saturating overdue deadlines to zero.
///
/// # Examples
///
/// ```
/// use std::time::{Duration, Instant};
/// use tg_core_frame::wait_duration;
///
/// let now = Instant::now();
/// assert_eq!(wait_duration(now, Some(now)), Some(Duration::ZERO));
/// assert_eq!(wait_duration(now, None), None);
/// ```
pub fn wait_duration(now: Instant, deadline: Option<Instant>) -> Option<Duration> {
  deadline.map(|deadline| deadline.saturating_duration_since(now))
}
