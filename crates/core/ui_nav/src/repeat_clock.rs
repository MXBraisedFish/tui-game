use std::time::Duration;

/// Pure fixed-timestep key-repeat metronome.
///
/// Pressing a new key triggers immediately once (`press` returns `true`). Subsequent
/// calls to [`RepeatClock::advance`] wait for `initial_delay` before emitting repeats
/// every `repeat_interval` with exact remainder preservation.
///
/// # Examples
///
/// ```rust
/// use std::time::Duration;
/// use tg_core_ui_nav::RepeatClock;
///
/// let mut clock = RepeatClock::new(Duration::from_millis(300), Duration::from_millis(50));
/// assert!(clock.press("down"));
/// assert!(!clock.press("down"));
/// assert_eq!(clock.advance(Duration::from_millis(250)), 0);
/// assert_eq!(clock.advance(Duration::from_millis(50)), 1);
/// assert_eq!(clock.advance(Duration::from_millis(120)), 2);
/// assert_eq!(clock.advance(Duration::from_millis(30)), 1);
/// assert!(clock.release(&"down"));
/// assert_eq!(clock.active(), None);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepeatClock<K> {
  initial_delay: Duration,
  repeat_interval: Duration,
  active: Option<K>,
  elapsed: Duration,
  repeating: bool,
}

impl<K> RepeatClock<K> {
  /// Create a repeat clock with the given initial delay and steady repeat interval.
  pub fn new(initial_delay: Duration, repeat_interval: Duration) -> Self {
    Self {
      initial_delay,
      repeat_interval,
      active: None,
      elapsed: Duration::ZERO,
      repeating: false,
    }
  }

  /// Return the delay before the first repeated trigger fires.
  pub fn initial_delay(&self) -> Duration {
    self.initial_delay
  }

  /// Return the steady interval between repeated triggers after the initial delay.
  pub fn repeat_interval(&self) -> Duration {
    self.repeat_interval
  }

  /// Return a reference to the currently held key, if any.
  pub fn active(&self) -> Option<&K> {
    self.active.as_ref()
  }

  /// Clear any active key and reset elapsed repeat state.
  pub fn clear(&mut self) {
    self.active = None;
    self.elapsed = Duration::ZERO;
    self.repeating = false;
  }

  /// Advance the clock by `fixed_dt` and return how many repeat triggers fall in this step.
  ///
  /// Return `0` when no key is active or `fixed_dt` is zero. When `repeat_interval` is
  /// zero, at most one repeat fires per non-zero advance step once `initial_delay` elapses.
  pub fn advance(&mut self, fixed_dt: Duration) -> usize {
    if self.active.is_none() || fixed_dt.is_zero() {
      return 0;
    }

    self.elapsed = self.elapsed.saturating_add(fixed_dt);
    let mut triggers = 0usize;

    if !self.repeating {
      if self.elapsed < self.initial_delay {
        return 0;
      }
      self.elapsed -= self.initial_delay;
      self.repeating = true;
      triggers = 1;
    }

    if self.repeat_interval.is_zero() {
      if triggers == 0 {
        triggers = 1;
      }
      self.elapsed = Duration::ZERO;
      return triggers;
    }

    let interval_nanos = self.repeat_interval.as_nanos();
    let elapsed_nanos = self.elapsed.as_nanos();
    let extra = (elapsed_nanos / interval_nanos).min(usize::MAX as u128) as usize;
    let remainder_nanos = elapsed_nanos % interval_nanos;
    triggers = triggers.saturating_add(extra);
    self.elapsed = Duration::new(
      (remainder_nanos / 1_000_000_000) as u64,
      (remainder_nanos % 1_000_000_000) as u32,
    );
    triggers
  }
}

impl<K: PartialEq> RepeatClock<K> {
  /// Press `key`, triggering immediately on a fresh press and returning `true`.
  ///
  /// If `key` is already the active key, leave the repeat timer running and return `false`.
  /// Pressing a different key replaces the active key, resets the timer, and returns `true`.
  pub fn press(&mut self, key: K) -> bool {
    if self.active.as_ref() == Some(&key) {
      return false;
    }
    self.active = Some(key);
    self.elapsed = Duration::ZERO;
    self.repeating = false;
    true
  }

  /// Release `key` if it matches the active key, returning `true` when cleared.
  pub fn release(&mut self, key: &K) -> bool {
    if self.active.as_ref() == Some(key) {
      self.clear();
      true
    } else {
      false
    }
  }
}

#[cfg(test)]
mod tests {
  use std::time::Duration;

  use super::RepeatClock;

  #[test]
  fn emits_initial_press_then_exact_fixed_step_repeats() {
    let mut clock = RepeatClock::new(Duration::from_millis(300), Duration::from_millis(50));
    assert_eq!(clock.advance(Duration::from_millis(100)), 0);

    assert!(clock.press("down"));
    assert!(!clock.press("down"));
    assert_eq!(clock.active(), Some(&"down"));

    // Large step crossing initial delay + 2 steady intervals, leaving 25ms remainder.
    assert_eq!(clock.advance(Duration::from_millis(425)), 3);
    assert_eq!(clock.advance(Duration::from_millis(24)), 0);
    assert_eq!(clock.advance(Duration::from_millis(1)), 1);

    // Switching to another key resets the clock and triggers immediately.
    assert!(clock.press("up"));
    assert_eq!(clock.active(), Some(&"up"));
    assert_eq!(clock.advance(Duration::from_millis(299)), 0);
    assert_eq!(clock.advance(Duration::from_millis(1)), 1);

    // Releasing an inactive key does not stop the active one.
    assert!(!clock.release(&"down"));
    assert_eq!(clock.active(), Some(&"up"));
    assert!(clock.release(&"up"));
    assert_eq!(clock.active(), None);
    assert_eq!(clock.advance(Duration::from_millis(500)), 0);
  }

  #[test]
  fn handles_zero_delay_and_zero_interval_safely() {
    let mut clock = RepeatClock::new(Duration::ZERO, Duration::ZERO);
    assert!(clock.press(1u8));
    assert_eq!(clock.advance(Duration::ZERO), 0);
    assert_eq!(clock.advance(Duration::from_millis(16)), 1);
    assert_eq!(clock.advance(Duration::from_millis(16)), 1);
    clock.clear();
    assert_eq!(clock.active(), None);
  }
}
