//! Reusable navigation timing and physical shortcut recording.

use std::time::{Duration, Instant};
use tg_core_input::{InputTrigger, TriggerPattern, TriggerTransition};
use tg_core_ui_nav::RepeatClock;

/// A fixed-step navigation repeater for any application unit.
///
/// # Examples
///
/// ```rust
/// use std::time::Duration;
/// use tg_service_app_shell::NavRepeater;
/// let mut nav = NavRepeater::new(Duration::from_millis(200), Duration::from_millis(50));
/// assert!(nav.press("down"));
/// assert_eq!(nav.advance(Duration::from_millis(250)), 2);
/// assert!(nav.release(&"down"));
/// ```
#[derive(Clone, Debug)]
pub struct NavRepeater<K>(RepeatClock<K>);

impl<K> NavRepeater<K> {
  /// Construct a repeater with the specified delay and interval.
  pub fn new(initial_delay: Duration, repeat_interval: Duration) -> Self {
    Self(RepeatClock::new(initial_delay, repeat_interval))
  }

  /// Return the current direction or action while it is held.
  pub fn active(&self) -> Option<&K> {
    self.0.active()
  }

  /// Advance one fixed step and return the number of due repeats.
  pub fn advance(&mut self, fixed_dt: Duration) -> usize {
    self.0.advance(fixed_dt)
  }

  /// Clear repeat state, for example after an input boundary.
  pub fn clear(&mut self) {
    self.0.clear();
  }
}

impl<K: PartialEq> NavRepeater<K> {
  /// Start a direction or action and report whether it should fire immediately.
  pub fn press(&mut self, key: K) -> bool {
    self.0.press(key)
  }

  /// Stop repeating a matching direction or action.
  pub fn release(&mut self, key: &K) -> bool {
    self.0.release(key)
  }
}

/// Collect up to three distinct keyboard or pointer trigger presses.
///
/// The window closes 80 ms after the last accepted press. Releases and duplicate presses
/// do not extend the window. Use [`Self::deadline`] to schedule a wakeup and [`Self::poll`]
/// to obtain the pattern even when no further input arrives.
///
/// # Examples
///
/// ```rust
/// use std::time::{Duration, Instant};
/// use tg_core_input::{InputTrigger, Key, MouseButton, TriggerTransition};
/// use tg_service_app_shell::TriggerRecorder;
/// let t = Instant::now();
/// let mut recorder = TriggerRecorder::new();
/// for trigger in [InputTrigger::Key(Key::LeftCtrl), InputTrigger::Mouse(MouseButton::Back)] {
///   assert!(recorder.record(t, TriggerTransition { trigger, pressed: true }).is_none());
/// }
/// assert_eq!(recorder.poll(t + Duration::from_millis(80)).unwrap().len(), 2);
/// ```
#[derive(Debug, Default)]
pub struct TriggerRecorder {
  pending: Vec<InputTrigger>,
  last_press: Option<Instant>,
}

impl TriggerRecorder {
  /// The quiet period required to complete a combination.
  pub const DEBOUNCE: Duration = Duration::from_millis(80);

  /// Create an empty recorder.
  pub fn new() -> Self {
    Self::default()
  }

  /// Return the deadline of the pending combination.
  pub fn deadline(&self) -> Option<Instant> {
    self.last_press?.checked_add(Self::DEBOUNCE)
  }

  /// Apply a trigger edge and return any previous combination whose window closed.
  pub fn record(&mut self, now: Instant, edge: TriggerTransition) -> Option<TriggerPattern> {
    let completed = self.poll(now);
    if edge.pressed && self.pending.len() < 3 && !self.pending.contains(&edge.trigger) {
      self.pending.push(edge.trigger);
      self.last_press = Some(self.last_press.map_or(now, |last| last.max(now)));
    }
    completed
  }

  /// Finish and return the pending combination when its debounce window closes.
  pub fn poll(&mut self, now: Instant) -> Option<TriggerPattern> {
    let elapsed = now.saturating_duration_since(self.last_press?);
    if elapsed < Self::DEBOUNCE {
      return None;
    }
    let pattern = TriggerPattern::from_triggers(&self.pending).ok();
    self.reset();
    pattern
  }

  /// Cancel the pending recording and report whether it contained any presses.
  pub fn cancel(&mut self) -> bool {
    let pending = !self.pending.is_empty();
    self.reset();
    pending
  }

  /// Clear the pending recording.
  pub fn reset(&mut self) {
    self.pending.clear();
    self.last_press = None;
  }
}
