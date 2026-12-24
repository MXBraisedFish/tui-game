//! Deterministic simulation steps, presentation pacing, and FPS measurement.
//!
//! Supply elapsed durations and monotonic timestamps from the caller. The clocks can be
//! advanced independently and do not sleep or read the system clock.

mod fixed;
mod pacing;

#[cfg(test)]
mod tests;

pub use fixed::{FixedRate, FixedStepClock, FixedStepOutcome, SessionTimingPolicy};
pub use pacing::{FpsMeter, FramePacer, TargetFps, earliest_deadline, wait_duration};

/// An invalid fixed-step or presentation timing setting.
///
/// # Examples
///
/// ```
/// use tg_core_frame::{FixedRate, FrameTimingError};
///
/// assert_eq!(FixedRate::hz(0), Err(FrameTimingError::ZeroFixedRate));
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameTimingError {
  /// A fixed frequency of zero hertz.
  ZeroFixedRate,
  /// A fixed interval of zero duration.
  ZeroFixedInterval,
  /// A limited presentation target of zero frames per second.
  ZeroTargetFps,
  /// A fixed-step policy with a zero step budget.
  ZeroMaxSteps,
}

impl std::fmt::Display for FrameTimingError {
  fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    formatter.write_str(match self {
      Self::ZeroFixedRate => "fixed rate must be positive",
      Self::ZeroFixedInterval => "fixed interval must be positive",
      Self::ZeroTargetFps => "target FPS must be positive",
      Self::ZeroMaxSteps => "maximum fixed steps must be positive",
    })
  }
}

impl std::error::Error for FrameTimingError {}
