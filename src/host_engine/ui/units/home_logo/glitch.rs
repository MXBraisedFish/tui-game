//! Glitch logo animation state and terminal-cell presentation.

use tg_service_effect::ChromaticEdgePass;

use super::{GLITCH_TEMPLATE, LogoRandom};

const CYAN: (u8, u8, u8) = (161, 232, 229);
const WHITE: (u8, u8, u8) = (255, 255, 255);
const RED: (u8, u8, u8) = (255, 196, 196);
const MAGENTA: (u8, u8, u8) = (210, 204, 255);

struct LineState {
  leading: usize,
  offset: f64,
  initial_offset: f64,
  steps: u32,
  total_steps: u32,
}

/// The glitch logo representation used by this module.
pub(super) struct GlitchLogo {
  lines: Vec<LineState>,
  next_step: f64,
  cooldown_until: f64,
  has_triggered: bool,
}

impl GlitchLogo {
  /// Create a glitch logo initialized from `rng`.
  pub(super) fn new(rng: &mut LogoRandom) -> Self {
    let mut logo = Self {
      lines: GLITCH_TEMPLATE
        .iter()
        .map(|line| LineState {
          leading: line.chars().take_while(|ch| *ch == ' ').count(),
          offset: 0.0,
          initial_offset: 0.0,
          steps: 0,
          total_steps: 0,
        })
        .collect(),
      next_step: 0.0,
      cooldown_until: 0.0,
      has_triggered: false,
    };
    logo.step(0.0, rng);
    logo
  }

  /// Advance the selected logo animation by its timer step.
  pub(super) fn advance(&mut self, seconds: f64, rng: &mut LogoRandom) -> bool {
    let changed = seconds >= self.next_step;
    while seconds >= self.next_step {
      let now = self.next_step;
      self.step(now, rng);
      self.next_step += 0.08 + rng.f64() * 0.07;
    }
    changed
  }

  /// Update the row-shift pass from the current transient offsets.
  pub(super) fn offsets(&self, output: &mut Vec<i32>) {
    output.clear();
    output.extend(
      self
        .lines
        .iter()
        .map(|line| (line.offset.round_ties_even() as i32).max(-(line.leading as i32))),
    );
  }

  fn step(&mut self, now: f64, rng: &mut LogoRandom) {
    let glitching = self.lines.iter().any(|line| line.steps > 0);
    if self.has_triggered && !glitching {
      self.cooldown_until = now + 1.0 + rng.f64() * 2.0;
      self.has_triggered = false;
    }
    if !self.has_triggered && !glitching && now >= self.cooldown_until && rng.chance(0.4) {
      let mut indices = (0..self.lines.len()).collect::<Vec<_>>();
      rng.shuffle(&mut indices);
      for index in indices.into_iter().take(5) {
        let offset = rng.choose(&[-2.0, -1.0, 1.0, 2.0]);
        let steps = rng.usize_inclusive(1, 8) as u32;
        self.lines[index].initial_offset = offset;
        self.lines[index].offset = offset;
        self.lines[index].steps = steps;
        self.lines[index].total_steps = steps;
      }
      self.has_triggered = true;
    }
    for line in &mut self.lines {
      if line.steps == 0 {
        continue;
      }
      line.offset -= line.initial_offset / line.total_steps as f64;
      line.steps -= 1;
      if line.steps == 0 {
        line.offset = 0.0;
      }
    }
  }
}

/// Declare the internal color seams of the continuous template runs.
pub(super) fn chromatic_edges() -> ChromaticEdgePass {
  let mut run_overrides = Vec::new();
  for (row, seams) in [
    (1, &[(12, 5, CYAN), (12, 6, RED)][..]),
    (2, &[(12, 3, MAGENTA), (12, 8, MAGENTA)][..]),
    (
      3,
      &[(12, 3, RED), (12, 4, CYAN), (12, 7, RED), (12, 8, CYAN)][..],
    ),
  ] {
    run_overrides.extend(
      seams
        .iter()
        .map(|&(len, offset, color)| ((Some(row), len, offset), color)),
    );
  }
  ChromaticEdgePass {
    junction_min_run: u16::MAX,
    run_overrides,
    palette: tg_service_effect::ChromaticPalette {
      left: CYAN,
      core: WHITE,
      right: RED,
      junction: MAGENTA,
    },
  }
}
