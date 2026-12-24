//! Select logo animation state and terminal-cell presentation.

use tg_service_effect::{SelectionBox, SelectionRevealPass};

use super::{LogoRandom, SELECT_TEMPLATE};

const FRAME_SECONDS: f64 = 0.06;
const GHOST: (u8, u8, u8) = (80, 80, 90);
const REVEAL: (u8, u8, u8) = (60, 170, 255);
const WHITE: (u8, u8, u8) = (240, 240, 250);
pub(super) const DOT: (u8, u8, u8) = (110, 110, 125);
const CORNER_TOP_LEFT: (u8, u8, u8) = (255, 55, 55);
const CORNER_BOTTOM_RIGHT: (u8, u8, u8) = (70, 185, 255);

struct SelectionFrame {
  x: usize,
  y: usize,
  width: usize,
  height: usize,
  tick: u32,
}

impl SelectionFrame {
  fn alive(&self) -> bool {
    self.tick < 110
  }
  fn visible_width(&self) -> usize {
    visible_size(self.tick, self.width)
  }
  fn visible_height(&self) -> usize {
    visible_size(self.tick, self.height)
  }
  fn opacity(&self) -> f64 {
    if self.tick < 10 {
      self.tick as f64 / 10.0
    } else if self.tick < 80 {
      1.0
    } else {
      (1.0 - (self.tick - 80) as f64 / 8.0).max(0.0)
    }
  }
}

fn visible_size(tick: u32, size: usize) -> usize {
  if tick < 10 {
    let t = tick as f64 / 10.0;
    (1.0 + (1.0 - (1.0 - t).powi(3)) * (size - 1) as f64) as usize
  } else if tick < 80 {
    size
  } else {
    let t = (tick - 80) as f64 / 8.0;
    size
      .saturating_sub((t * t * (size - 1) as f64) as usize)
      .max(1)
  }
}

/// The select logo representation used by this module.
pub(super) struct SelectLogo {
  frames: Vec<SelectionFrame>,
  tick: u64,
  next_frame: u64,
  steps: u64,
}

impl SelectLogo {
  /// Create a select logo initialized from `rng`.
  pub(super) fn new(rng: &mut LogoRandom) -> Self {
    let mut logo = Self {
      frames: Vec::new(),
      tick: 0,
      next_frame: rng.usize_inclusive(30, 70) as u64,
      steps: 0,
    };
    logo.step(rng);
    logo
  }

  /// Advance the selected logo animation by its timer step.
  pub(super) fn advance(&mut self, seconds: f64, rng: &mut LogoRandom) -> bool {
    let target = 1 + (seconds / FRAME_SECONDS).floor() as u64;
    let changed = self.steps < target;
    while self.steps < target {
      self.step(rng);
    }
    changed
  }

  /// Collect visible rectangles while retaining their paint order.
  pub(super) fn boxes(&self, output: &mut Vec<SelectionBox>) {
    output.clear();
    output.extend(
      self
        .frames
        .iter()
        .filter(|frame| frame.opacity() >= 0.05)
        .map(|frame| SelectionBox {
          x: frame.x as i32,
          y: frame.y as i32,
          width: frame.visible_width() as u16,
          height: frame.visible_height() as u16,
          opacity: frame.opacity() as f32,
        }),
    );
  }

  fn step(&mut self, rng: &mut LogoRandom) {
    self.steps += 1;
    self.tick += 1;
    if self.tick >= self.next_frame && self.frames.len() < 2 {
      self.spawn(rng);
      self.next_frame = self.tick + rng.usize_inclusive(30, 80) as u64;
    }
    for frame in &mut self.frames {
      frame.tick += 1;
    }
    self.frames.retain(SelectionFrame::alive);
  }

  fn spawn(&mut self, rng: &mut LogoRandom) {
    let width = SELECT_TEMPLATE[0].chars().count();
    let height = SELECT_TEMPLATE.len();
    let frame_width = rng.usize_inclusive(15, 30);
    let frame_height = rng.usize_inclusive(5, 7);
    for _ in 0..200 {
      let x = rng.usize_inclusive(0, width - frame_width);
      let y = rng.usize_inclusive(0, height - frame_height);
      let overlaps = self.frames.iter().any(|frame| {
        let ax1 = x.saturating_sub(2);
        let ay1 = y.saturating_sub(2);
        let ax2 = x + frame_width + 1;
        let ay2 = y + frame_height + 1;
        ax1 < frame.x + frame.width
          && ax2 >= frame.x
          && ay1 < frame.y + frame.height
          && ay2 >= frame.y
      });
      if !overlaps {
        self.frames.push(SelectionFrame {
          x,
          y,
          width: frame_width,
          height: frame_height,
          tick: 0,
        });
        return;
      }
    }
  }
}

/// Configure the selection overlay for the template's precomputed dot grid.
pub(super) fn selection_style() -> SelectionRevealPass {
  SelectionRevealPass {
    ghost: GHOST,
    reveal: REVEAL,
    border: WHITE,
    grid_color: DOT,
    template_grid: true,
    top_left_corner: Some(('╋', CORNER_TOP_LEFT)),
    bottom_right_corner: Some(('╋', CORNER_BOTTOM_RIGHT)),
    reveal_opacity_threshold: Some(0.3),
    ..Default::default()
  }
}
