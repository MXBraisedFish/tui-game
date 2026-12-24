//! Error logo animation state and terminal-cell presentation.

use tg_service_effect::{CorruptionCommand, MAX_SPATIAL_COMMANDS};

use super::{DYNAMIC_TEMPLATE, LogoRandom};

const FRAME_SECONDS: f64 = 0.16;
const GLITCH_CHARS: &[char] = &[
  '#', '@', '$', '%', '&', '!', '?', '*', '=', '+', '~', 'x', 'X', 'O', '0', 'a', 'b', 'c', 'd',
  'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l', 'm', 'n', 'o', 'p', 'q', 'r', 's', 't', 'u', 'v', 'w',
  'x', 'y', 'z',
];
const BLOCK_FRAGMENTS: &[char] = &[
  '▀', '▄', '▌', '▐', '▖', '▗', '▘', '▙', '▚', '▛', '▜', '▝', '▞', '▟',
];
const NOISE_CHARS: &[char] = &[
  '░', '▒', '▓', '▏', '▎', '▍', '▌', '▋', '▊', '▉', '╶', '╴', '╵', '╷', '╸', '╹', '╺', '╻', '·',
  '∙',
];

struct Corruption {
  row: usize,
  start: usize,
  end: usize,
  color: (u8, u8, u8),
  remaining: u32,
}
struct Cross {
  row: usize,
  column: usize,
  ch: char,
  bg: (u8, u8, u8),
  remaining: u32,
}
struct BlueBlock {
  row: usize,
  column: usize,
  height: usize,
  width: usize,
  gray: (u8, u8, u8),
  remaining: u32,
}
struct Noise {
  row: usize,
  column: usize,
  ch: char,
  remaining: u32,
}
struct Flicker {
  row: usize,
  reverse: bool,
  remaining: u32,
}
struct Fragment {
  row: usize,
  column: usize,
  ch: char,
  remaining: u32,
}

/// The error logo representation used by this module.
pub(super) struct ErrorLogo {
  rows: Vec<Vec<char>>,
  corruptions: Vec<Corruption>,
  crosses: Vec<Cross>,
  blue_blocks: Vec<BlueBlock>,
  noises: Vec<Noise>,
  flickers: Vec<Flicker>,
  fragments: Vec<Fragment>,
  steps: u64,
}

impl ErrorLogo {
  /// Create an error logo initialized from `rng`.
  pub(super) fn new(rng: &mut LogoRandom) -> Self {
    let width = DYNAMIC_TEMPLATE
      .iter()
      .map(|line| line.chars().count())
      .max()
      .unwrap_or(0);
    let mut rows = vec![vec![' '; width]];
    rows.extend(DYNAMIC_TEMPLATE.iter().map(|line| {
      let mut row = line.chars().collect::<Vec<_>>();
      row.resize(width, ' ');
      row
    }));
    rows.push(vec![' '; width]);
    let mut logo = Self {
      rows,
      corruptions: Vec::new(),
      crosses: Vec::new(),
      blue_blocks: Vec::new(),
      noises: Vec::new(),
      flickers: Vec::new(),
      fragments: Vec::new(),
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

  /// Collect paint instructions in their original compositing order.
  pub(super) fn commands(&self, output: &mut Vec<CorruptionCommand>) {
    output.clear();
    output.extend(
      self
        .flickers
        .iter()
        .map(|item| CorruptionCommand::RowFlicker {
          row: item.row as i32,
          reverse: item.reverse,
          dim: !item.reverse,
        }),
    );
    output.extend(
      self
        .corruptions
        .iter()
        .map(|item| CorruptionCommand::SpanTint {
          row: item.row as i32,
          start: item.start as i32,
          width: (item.end - item.start) as u16,
          color: item.color,
        }),
    );
    output.extend(
      self
        .blue_blocks
        .iter()
        .map(|item| CorruptionCommand::WindowBlock {
          origin: (item.column as i32, item.row as i32),
          size: (item.width as u16, item.height as u16),
          body_fg: (0, 102, 255),
          title_bg: item.gray,
          close_bg: (255, 68, 68),
        }),
    );
    output.extend(self.noises.iter().map(|item| CorruptionCommand::CellGlyph {
      at: (item.column as i32, item.row as i32),
      glyph: item.ch,
      dim: true,
    }));
    output.extend(self.crosses.iter().map(|item| CorruptionCommand::Cross {
      center: (item.column as i32, item.row as i32),
      radius: 0,
      glyph: item.ch,
      background: item.bg,
      reverse: true,
    }));
    output.extend(
      self
        .fragments
        .iter()
        .map(|item| CorruptionCommand::CellGlyph {
          at: (item.column as i32, item.row as i32),
          glyph: item.ch,
          dim: false,
        }),
    );
    debug_assert!(output.len() <= MAX_SPATIAL_COMMANDS);
  }

  fn step(&mut self, rng: &mut LogoRandom) {
    self.steps += 1;
    for _ in 0..rng.usize_inclusive(0, 2) {
      self.spawn_corruption(rng);
    }
    for _ in 0..rng.usize_inclusive(0, 2) {
      self.spawn_cross(rng);
    }
    for _ in 0..rng.usize_inclusive(0, 1) {
      self.spawn_blue(rng);
    }
    self.spawn_noise(rng);
    self.spawn_flicker(rng);
    for _ in 0..rng.usize_inclusive(0, 1) {
      self.spawn_fragment(rng);
    }
    tick_and_retain(&mut self.corruptions, |v| &mut v.remaining);
    tick_and_retain(&mut self.crosses, |v| &mut v.remaining);
    tick_and_retain(&mut self.blue_blocks, |v| &mut v.remaining);
    tick_and_retain(&mut self.noises, |v| &mut v.remaining);
    tick_and_retain(&mut self.flickers, |v| &mut v.remaining);
    tick_and_retain(&mut self.fragments, |v| &mut v.remaining);
  }

  fn spawn_corruption(&mut self, rng: &mut LogoRandom) {
    if self.corruptions.len() >= 5 || !rng.chance(0.4) {
      return;
    }
    let row = rng.usize_inclusive(1, 5);
    let width = self.rows[row].len();
    let start = rng.usize_inclusive(0, width - 2);
    let end = rng.usize_inclusive(start + 1, (start + 15).min(width));
    self.corruptions.push(Corruption {
      row,
      start,
      end,
      color: rng.rgb(),
      remaining: rng.usize_inclusive(5, 25) as u32,
    });
  }
  fn spawn_cross(&mut self, rng: &mut LogoRandom) {
    if self.crosses.len() >= 4 || !rng.chance(0.45) {
      return;
    }
    self.crosses.push(Cross {
      row: rng.usize_inclusive(0, 6),
      column: rng.usize_inclusive(0, self.rows[0].len() - 1),
      ch: rng.choose(GLITCH_CHARS),
      bg: rng.rgb(),
      remaining: rng.usize_inclusive(8, 30) as u32,
    });
  }
  fn spawn_blue(&mut self, rng: &mut LogoRandom) {
    if self.blue_blocks.len() >= 6 || !rng.chance(0.15) {
      return;
    }
    let height = rng.usize_inclusive(1, 3);
    let width = rng.usize_inclusive(3, 6);
    let gray = rng.usize_inclusive(90, 160) as u8;
    self.blue_blocks.push(BlueBlock {
      row: rng.usize_inclusive(0, 7 - height),
      column: rng.usize_inclusive(0, self.rows[0].len() - width),
      height,
      width,
      gray: (gray, gray, gray),
      remaining: rng.usize_inclusive(20, 55) as u32,
    });
  }
  fn spawn_noise(&mut self, rng: &mut LogoRandom) {
    if self.noises.len() >= 6 || !rng.chance(0.12) {
      return;
    }
    for _ in 0..rng.usize_inclusive(5, 15) {
      self.noises.push(Noise {
        row: rng.usize_inclusive(0, 6),
        column: rng.usize_inclusive(0, self.rows[0].len() - 1),
        ch: rng.choose(NOISE_CHARS),
        remaining: rng.usize_inclusive(1, 4) as u32,
      });
    }
  }
  fn spawn_flicker(&mut self, rng: &mut LogoRandom) {
    if !self.flickers.is_empty() || !rng.chance(0.08) {
      return;
    }
    self.flickers.push(Flicker {
      row: rng.usize_inclusive(0, 6),
      reverse: rng.chance(0.5),
      remaining: rng.usize_inclusive(1, 3) as u32,
    });
  }
  fn spawn_fragment(&mut self, rng: &mut LogoRandom) {
    if self.fragments.len() >= 4 || !rng.chance(0.20) {
      return;
    }
    let row = rng.usize_inclusive(1, 5);
    let mut positions = self.rows[row]
      .iter()
      .enumerate()
      .filter_map(|(x, ch)| (*ch == '█').then_some(x))
      .collect::<Vec<_>>();
    rng.shuffle(&mut positions);
    for column in positions.into_iter().take(rng.usize_inclusive(1, 5)) {
      self.fragments.push(Fragment {
        row,
        column,
        ch: rng.choose(BLOCK_FRAGMENTS),
        remaining: rng.usize_inclusive(2, 10) as u32,
      });
    }
  }
}

fn tick_and_retain<T>(items: &mut Vec<T>, mut remaining: impl FnMut(&mut T) -> &mut u32) {
  for item in items.iter_mut() {
    *remaining(item) = remaining(item).saturating_sub(1);
  }
  items.retain_mut(|item| *remaining(item) > 0);
}
