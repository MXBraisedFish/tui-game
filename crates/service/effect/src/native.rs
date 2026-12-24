//! In-place passes that allocate no temporary cell storage.

use crate::region::{Region, glyph, non_space, replace_cell, style_cell};
use crate::{CanvasBuffer, CanvasCell, Rgb, TextColor};
use tg_core_style::TerminalColor;

/// Select which cells can be processed by a style pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShaderCellFilter {
  /// Process every cell that is not a wide-glyph continuation.
  #[default]
  All,
  /// Process explicitly written cells.
  Written,
  /// Process explicitly written, nonempty cells other than ASCII space.
  NonSpace,
}

impl ShaderCellFilter {
  pub(crate) fn accepts(self, cell: &CanvasCell, written: bool) -> bool {
    !cell.is_continuation()
      && match self {
        Self::All => true,
        Self::Written => written,
        Self::NonSpace => written && non_space(cell),
      }
  }
}

/// Generate a blend weight from region-local coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum NativePattern {
  /// Use weight one throughout the region.
  #[default]
  Uniform,
  /// Fall off from a center measured in region-local cells.
  Radial {
    /// Center column.
    cx: f32,
    /// Center row.
    cy: f32,
    /// Falloff radius in cells.
    radius: f32,
  },
  /// Sweep from the local left edge.
  LinearSweep {
    /// Fraction of the region width traversed.
    progress: f32,
    /// Width of the feather measured in cells.
    feather: f32,
  },
  /// Alternate weights one and zero, starting with one at the origin.
  Checkerboard,
}

impl NativePattern {
  fn weight(self, lx: usize, ly: usize, region: Region) -> f32 {
    match self {
      Self::Uniform => 1.0,
      Self::Radial { cx, cy, radius } => {
        unit(1.0 - (lx as f32 - cx).hypot(ly as f32 - cy) / radius.max(0.001))
      }
      Self::LinearSweep { progress, feather } => {
        unit((unit(progress) * region.width() as f32 - lx as f32) / feather.max(0.001))
      }
      Self::Checkerboard => {
        if (lx + ly).is_multiple_of(2) {
          1.0
        } else {
          0.0
        }
      }
    }
  }
}

/// Blend colors and toggle attributes using a local spatial weight.
///
/// A default pass is an identity pass. Tint and inversion preserve the input at zero weight.
///
/// # Fields
///
/// * `pattern` - Spatial weighting function.
/// * `filter` - Cell eligibility.
/// * `tint_fg` - Foreground blend target.
/// * `tint_bg` - Background blend target.
/// * `intensity` - Global scale for color blending.
/// * `inner_bold` - Minimum spatial weight for bold.
/// * `outer_dim` - Maximum spatial weight for dim outside bold cells.
/// * `invert_rgb` - Whether to invert the foreground after tinting.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeEffectPass {
  /// Spatial weight before global intensity.
  pub pattern: NativePattern,
  /// Cells to include in the operation.
  pub filter: ShaderCellFilter,
  /// Foreground blend target.
  pub tint_fg: Option<Rgb>,
  /// Background blend target.
  pub tint_bg: Option<Rgb>,
  /// Blend strength clamped to the unit interval.
  pub intensity: f32,
  /// Enable bold at or above this spatial weight.
  pub inner_bold: Option<f32>,
  /// Enable dim at or below this spatial weight outside the bold threshold.
  pub outer_dim: Option<f32>,
  /// Blend the foreground toward its inverse after tinting.
  pub invert_rgb: bool,
}

impl Default for NativeEffectPass {
  fn default() -> Self {
    Self {
      pattern: NativePattern::Uniform,
      filter: ShaderCellFilter::All,
      tint_fg: None,
      tint_bg: None,
      intensity: 1.0,
      inner_bold: None,
      outer_dim: None,
      invert_rgb: false,
    }
  }
}

impl NativeEffectPass {
  pub(crate) fn apply(&self, buffer: &mut CanvasBuffer, region: Region) {
    let intensity = unit(self.intensity);
    for ly in 0..region.height() {
      let mut dirty = false;
      for lx in 0..region.width() {
        let index = region.row(ly) + lx;
        let cell = &buffer.cells_slice()[index];
        if !self.filter.accepts(cell, buffer.written_slice()[index]) {
          continue;
        }
        let mut style = cell.style;
        let weight = self.pattern.weight(lx, ly, region);
        let t = weight * intensity;
        if t > 0.0 {
          if let Some(target) = self.tint_fg {
            style.foreground = Some(rgb(mix(
              color_to_rgb(style.foreground, (220, 220, 220)),
              target,
              t,
            )));
          }
          if let Some(target) = self.tint_bg {
            style.background = Some(rgb(mix(
              color_to_rgb(style.background, (0, 0, 0)),
              target,
              t,
            )));
          }
          if self.invert_rgb {
            let from = color_to_rgb(style.foreground, (220, 220, 220));
            style.foreground = Some(rgb(mix(
              from,
              (255 - from.0, 255 - from.1, 255 - from.2),
              t,
            )));
          }
        }
        if let Some(threshold) = self.inner_bold {
          style.bold = weight >= threshold;
        }
        if let Some(threshold) = self.outer_dim {
          style.dim = weight <= threshold && !self.inner_bold.is_some_and(|bold| weight >= bold);
        }
        dirty |= style_cell(buffer, index, style);
      }
      if dirty {
        buffer.mark_dirty_row(region.canvas_row(ly));
      }
    }
  }
}

/// Color each written glyph by its non-space rank on the row and its local diagonal.
///
/// # Fields
///
/// * `diagonal` - Hue advance per row, in glyph ranks.
/// * `period` - Number of ranks in a hue cycle.
/// * `phase` - External animation phase in hue turns.
/// * `saturation` - HSV saturation.
/// * `value` - HSV value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiagonalNeonPass {
  /// Amount added to the glyph rank per local row.
  pub diagonal: f32,
  /// Glyph ranks per full hue cycle.
  pub period: f32,
  /// Animation phase in hue turns.
  pub phase: f32,
  /// HSV saturation in the unit interval.
  pub saturation: f32,
  /// HSV value in the unit interval.
  pub value: f32,
}

impl Default for DiagonalNeonPass {
  fn default() -> Self {
    Self {
      diagonal: 1.8,
      period: 22.0,
      phase: 0.0,
      saturation: 0.5,
      value: 1.0,
    }
  }
}

impl DiagonalNeonPass {
  pub(crate) fn apply(self, buffer: &mut CanvasBuffer, region: Region) {
    let period = f64::from(finite(self.period).abs().max(0.001));
    let (s, v) = (
      f64::from(unit(self.saturation)),
      f64::from(unit(self.value)),
    );
    let phase = f64::from(finite(self.phase));
    for ly in 0..region.height() {
      let offset = ly as f64 * f64::from(finite(self.diagonal));
      let mut rank = 0;
      let mut dirty = false;
      let start = region.row(ly);
      for index in start..start + region.width() {
        let cell = &buffer.cells_slice()[index];
        if !ShaderCellFilter::NonSpace.accepts(cell, buffer.written_slice()[index]) {
          continue;
        }
        let hue = (f64::from(rank) + offset) / period + phase;
        rank += 1;
        let mut style = cell.style;
        style.foreground = Some(rgb(hsv(hue.rem_euclid(1.0), s, v)));
        dirty |= style_cell(buffer, index, style);
      }
      if dirty {
        buffer.mark_dirty_row(region.canvas_row(ly));
      }
    }
  }
}

/// Flip a template mask up to a diagonal front and populate active cells with glyphs.
///
/// Apply to a restored template for each frame. The seed and frame determine the same
/// character at a given local cell regardless of layer placement or iteration history.
///
/// # Fields
///
/// * `sweep_diagonal` - Last local diagonal to flip, inclusive.
/// * `invert_mask` - Whether to invert the template before sweeping.
/// * `seed` - Seed for the deterministic glyph stream.
/// * `frame` - Animation frame index.
/// * `pool` - Glyph choices for active cells.
/// * `foreground` - Foreground of active cells.
/// * `cell_refresh_range` - Inclusive per-cell refresh periods in animation frames.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharMatrixPass {
  /// Flip the template mask at columns and rows whose sum is at most this value.
  pub sweep_diagonal: i32,
  /// Invert the original glyph mask before applying the sweep.
  pub invert_mask: bool,
  /// Seed for deterministic glyph choices.
  pub seed: u64,
  /// Refresh counter for the glyph stream.
  pub frame: u64,
  /// Single-cell glyph pool. Invalid entries render as spaces.
  pub pool: Vec<char>,
  /// Foreground color of active cells.
  pub foreground: Rgb,
  /// Inclusive per-cell refresh periods. Bounds are normalized to at least one.
  pub cell_refresh_range: (u32, u32),
}

impl Default for CharMatrixPass {
  fn default() -> Self {
    Self {
      sweep_diagonal: -1,
      invert_mask: true,
      seed: 0,
      frame: 0,
      pool: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"
        .chars()
        .collect(),
      foreground: (81, 209, 107),
      cell_refresh_range: (1, 1),
    }
  }
}

impl CharMatrixPass {
  pub(crate) fn apply(&self, buffer: &mut CanvasBuffer, region: Region) {
    if self.pool.is_empty() {
      return;
    }
    let (first, last) = self.cell_refresh_range;
    let min = u64::from(first.min(last).max(1));
    let max = u64::from(first.max(last).max(1));
    for ly in 0..region.height() {
      let mut dirty = false;
      for lx in 0..region.width() {
        let index = region.row(ly) + lx;
        let cells = buffer.cells_slice();
        let cell = &cells[index];
        if cell.is_continuation() || region.has_trailing_cell(cells, index) {
          continue;
        }
        let mask = buffer.written_slice()[index] && non_space(cell);
        if mask ^ self.invert_mask ^ ((lx + ly) as i32 <= self.sweep_diagonal) {
          let epoch = if max == 1 {
            self.frame
          } else {
            let period = min + random_at(self.seed, 1, lx, ly) % (max - min + 1);
            let phase = random_at(self.seed, 2, lx, ly) % period;
            self.frame / period + (self.frame % period + phase) / period
          };
          let sample = (random_at(self.seed, epoch, lx, ly) % self.pool.len() as u64) as usize;
          let mut style = cell.style;
          style.foreground = Some(rgb(self.foreground));
          dirty |= replace_cell(buffer, index, glyph(single_cell(self.pool[sample]), style));
        } else if mask {
          dirty |= replace_cell(buffer, index, CanvasCell::blank());
        }
      }
      if dirty {
        buffer.mark_dirty_row(region.canvas_row(ly));
      }
    }
  }
}

pub(crate) fn random_at(seed: u64, frame: u64, lx: usize, ly: usize) -> u64 {
  // Mix the local cell and frame independently so skipped cells do not change the pattern.
  let value = seed ^ ((ly as u64) << 16 | lx as u64) ^ frame.wrapping_mul(0x9e3779b97f4a7c15);
  let value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
  let value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
  value ^ (value >> 31)
}

pub(crate) fn single_cell(ch: char) -> char {
  if !ch.is_control() && tg_core_unicode::char_width(ch) == 1 {
    ch
  } else {
    ' '
  }
}

pub(crate) fn finite(value: f32) -> f32 {
  if value.is_finite() { value } else { 0.0 }
}

pub(crate) fn unit(value: f32) -> f32 {
  finite(value).clamp(0.0, 1.0)
}

pub(crate) fn rgb((r, g, b): Rgb) -> TextColor {
  TextColor::Rgb { r, g, b }
}

pub(crate) fn channel(value: f32) -> u8 {
  finite(value).round().clamp(0.0, 255.0) as u8
}

pub(crate) fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
  let lerp = |a: u8, b: u8| channel(f32::from(a) + (f32::from(b) - f32::from(a)) * t);
  (lerp(a.0, b.0), lerp(a.1, b.1), lerp(a.2, b.2))
}

fn hsv(hue: f64, s: f64, v: f64) -> Rgb {
  let hue = hue * 6.0;
  let fraction = hue.fract();
  let low = v * (1.0 - s);
  let falling = v * (1.0 - s * fraction);
  let rising = v * (1.0 - s * (1.0 - fraction));
  let (r, g, b) = match hue as u8 {
    0 => (v, rising, low),
    1 => (falling, v, low),
    2 => (low, v, rising),
    3 => (low, falling, v),
    4 => (rising, low, v),
    _ => (v, low, falling),
  };
  ((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
}

pub(crate) fn color_to_rgb(color: Option<TextColor>, default_rgb: (u8, u8, u8)) -> (u8, u8, u8) {
  match color {
    Some(TextColor::Rgb { r, g, b } | TextColor::ForceRgb { r, g, b }) => (r, g, b),
    Some(TextColor::Terminal(t)) => match t {
      TerminalColor::Black => (0, 0, 0),
      TerminalColor::Red => (170, 0, 0),
      TerminalColor::Green => (0, 170, 0),
      TerminalColor::Yellow => (170, 85, 0),
      TerminalColor::Blue => (0, 0, 170),
      TerminalColor::Magenta => (170, 0, 170),
      TerminalColor::Cyan => (0, 170, 170),
      TerminalColor::White => (170, 170, 170),
      TerminalColor::BrightBlack => (85, 85, 85),
      TerminalColor::BrightRed => (255, 85, 85),
      TerminalColor::BrightGreen => (85, 255, 85),
      TerminalColor::BrightYellow => (255, 255, 85),
      TerminalColor::BrightBlue => (85, 85, 255),
      TerminalColor::BrightMagenta => (255, 85, 255),
      TerminalColor::BrightCyan => (85, 255, 255),
      TerminalColor::BrightWhite => (255, 255, 255),
    },
    None | Some(TextColor::Transparent) => default_rgb,
  }
}
