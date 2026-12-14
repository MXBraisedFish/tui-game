//! Target and presentation measurements owned by one Lua session.

use std::time::Instant;

#[derive(Clone, Copy, Debug)]
pub(crate) enum TargetFps {
  Limited(u16),
  Unlimited,
}

#[derive(Debug, Default)]
pub(crate) struct FrameRate {
  package: Option<u16>,
  pub player: Option<u16>,
  // None inherits the package. Unlimited explicitly overrides it.
  pub requested: Option<TargetFps>,
  last_completion: Option<Instant>,
  smoothed_interval: Option<f64>,
}

impl FrameRate {
  pub fn configure(&mut self, package: Option<u16>, player: Option<u16>) {
    self.package = package;
    self.player = player;
  }

  pub fn target(&self) -> Option<TargetFps> {
    self.requested.or(self.package.map(TargetFps::Limited))
  }

  pub fn effective_limit(&self) -> Option<u16> {
    match self.target() {
      Some(TargetFps::Limited(target)) => {
        Some(self.player.map_or(target, |player| player.min(target)))
      }
      _ => self.player,
    }
  }

  pub fn record(&mut self, now: Instant) {
    if let Some(previous) = self.last_completion.replace(now) {
      let seconds = now.saturating_duration_since(previous).as_secs_f64();
      if seconds > 0.0 {
        self.smoothed_interval = Some(self.smoothed_interval.map_or(seconds, |average| {
          let weight = 1.0 - (-seconds).exp();
          average + weight * (seconds - average)
        }));
      }
    }
  }

  pub fn fps(&self) -> f64 {
    self.smoothed_interval.map_or(0.0, f64::recip)
  }

  pub fn reset_samples(&mut self) {
    self.last_completion = None;
    self.smoothed_interval = None;
  }
}
