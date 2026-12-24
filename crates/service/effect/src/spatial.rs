//! Snapshot-based effects with bounded work per local cell.

use crate::native::{finite, mix, rgb, single_cell, unit};
use crate::region::{Region, RegionSnapshot, glyph, replace_cell, style_cell, whole_glyph_range};
use crate::{CanvasBuffer, CanvasCell, Rgb};

/// Maximum number of overlapping descriptors accepted by a single pass.
///
/// A fixed cap keeps overlapping selection and corruption commands bounded per cell.
pub const MAX_SPATIAL_COMMANDS: usize = 64;

/// Translate each row along its local horizontal axis.
///
/// # Fields
///
/// * `row_offsets` - Signed displacement in cells for each local row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowShiftPass {
  /// Signed offsets indexed by local row. Missing rows have zero offset.
  pub row_offsets: Vec<i32>,
}

impl RowShiftPass {
  pub(crate) fn apply(
    &self,
    buffer: &mut CanvasBuffer,
    region: Region,
    snapshot: &mut RegionSnapshot,
  ) {
    for ly in 0..region.height() {
      let offset = self.row_offsets.get(ly).copied().unwrap_or(0);
      if offset == 0 {
        continue;
      }
      let safe = whole_glyph_range(buffer, region, ly);
      let start = region.row(ly);
      let saved = &mut snapshot.shifted_cells;
      saved.clear();
      saved.reserve(safe.len());
      for lx in safe.clone() {
        let index = start + lx;
        let cell = std::mem::replace(&mut buffer.cells_slice_mut()[index], CanvasCell::blank());
        let written = std::mem::replace(&mut buffer.written_slice_mut()[index], true);
        saved.push((cell, written));
      }

      // Copy whole glyphs. A clipped destination drops the entire glyph, including its tail.
      let mut head = 0;
      while head < saved.len() {
        let mut tail = head + 1;
        while tail < saved.len() && saved[tail].0.is_continuation() {
          tail += 1;
        }
        let target = (safe.start + head) as i64 + i64::from(offset);
        if target >= safe.start as i64 && target + (tail - head) as i64 <= safe.end as i64 {
          let target = start + target as usize;
          for (column, (cell, written)) in saved[head..tail].iter_mut().enumerate() {
            buffer.cells_slice_mut()[target + column] =
              std::mem::replace(cell, CanvasCell::blank());
            buffer.written_slice_mut()[target + column] = *written;
          }
        }
        head = tail;
      }
      if !safe.is_empty() {
        buffer.mark_dirty_row(region.canvas_row(ly));
      }
    }
  }
}

/// Colors assigned to consecutive glyph runs by [`ChromaticEdgePass`].
///
/// # Fields
///
/// * `left` - First glyph of a run.
/// * `core` - Interior glyphs away from the junction.
/// * `right` - Last glyph of a run.
/// * `junction` - Isolated glyph or center glyph of a long run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChromaticPalette {
  /// Color of the first glyph in a run.
  pub left: Rgb,
  /// Color of the interior glyphs.
  pub core: Rgb,
  /// Color of the last glyph in a run.
  pub right: Rgb,
  /// Color of isolated glyphs and the center junction of long runs.
  pub junction: Rgb,
}

impl Default for ChromaticPalette {
  fn default() -> Self {
    Self {
      left: (161, 232, 229),
      core: (255, 255, 255),
      right: (255, 196, 196),
      junction: (210, 204, 255),
    }
  }
}

/// A run override keyed by optional row, run length, and offset.
pub type ChromaticRunOverride = ((Option<u16>, u16, u16), Rgb);

/// Color the edges and junctions of runs of written non-space glyphs.
///
/// # Fields
///
/// * `palette` - Color for each position within a run.
/// * `junction_min_run` - Minimum length at which a run gains a center junction.
/// * `run_overrides` - Position-specific replacements for palette colors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChromaticEdgePass {
  /// Edge, center, and junction colors.
  pub palette: ChromaticPalette,
  /// Minimum run length for an interior junction, with a lower bound of three.
  pub junction_min_run: u16,
  /// Segment colors keyed by optional local row, run length, and offset.
  ///
  /// A zero length matches any run. Later entries override earlier entries.
  /// Only the first [`MAX_SPATIAL_COMMANDS`] entries are evaluated.
  pub run_overrides: Vec<ChromaticRunOverride>,
}

impl Default for ChromaticEdgePass {
  fn default() -> Self {
    Self {
      palette: ChromaticPalette::default(),
      junction_min_run: 8,
      run_overrides: Vec::new(),
    }
  }
}

impl ChromaticEdgePass {
  pub(crate) fn apply(
    &self,
    buffer: &mut CanvasBuffer,
    region: Region,
    snapshot: &mut RegionSnapshot,
  ) {
    snapshot.capture(buffer, region);
    let width = region.width();
    for (ly, row) in snapshot.cells.chunks_exact(width).enumerate() {
      let mut end = 0;
      let mut dirty = false;
      while end < width {
        let start = end;
        end += 1;
        if !row[start].solid {
          continue;
        }
        while end < width && row[end].solid {
          end += 1;
        }
        let length = end - start;
        for (offset, cell) in row[start..end].iter().enumerate() {
          let color = if length == 1 {
            self.palette.junction
          } else if offset == 0 {
            self.palette.left
          } else if offset + 1 == length {
            self.palette.right
          } else if length >= usize::from(self.junction_min_run.max(3)) && offset == length / 2 {
            self.palette.junction
          } else {
            self.palette.core
          };
          let color = self
            .run_overrides
            .iter()
            .take(MAX_SPATIAL_COMMANDS)
            .rev()
            .find_map(|&((row, run_len, column), color)| {
              (row.is_none_or(|row| usize::from(row) == ly)
                && (run_len == 0 || usize::from(run_len) == length)
                && usize::from(column) == offset)
                .then_some(color)
            })
            .unwrap_or(color);
          let mut style = cell.style;
          style.foreground = Some(rgb(color));
          dirty |= style_cell(buffer, region.row(ly) + start + offset, style);
        }
      }
      if dirty {
        buffer.mark_dirty_row(region.canvas_row(ly));
      }
    }
  }
}

pub(crate) const UNREACHED: u32 = u32::MAX / 2;

pub(crate) fn manhattan_transform(width: usize, height: usize, distances: &mut [u32]) {
  for ly in 0..height {
    for lx in 0..width {
      let i = ly * width + lx;
      if lx > 0 {
        distances[i] = distances[i].min(distances[i - 1] + 1);
      }
      if ly > 0 {
        distances[i] = distances[i].min(distances[i - width] + 1);
      }
    }
  }
  for ly in (0..height).rev() {
    for lx in (0..width).rev() {
      let i = ly * width + lx;
      if lx + 1 < width {
        distances[i] = distances[i].min(distances[i + 1] + 1);
      }
      if ly + 1 < height {
        distances[i] = distances[i].min(distances[i + width] + 1);
      }
    }
  }
}

/// Render a wave by sampling the Manhattan distance to the nearest written glyph.
///
/// # Fields
///
/// * `phase` - External animation phase.
/// * `ramp` - Single-cell glyphs ordered by increasing intensity.
/// * `palette` - RGB color stops ordered by increasing intensity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DistanceWavePass {
  /// External animation phase.
  pub phase: f32,
  /// Eight single-cell glyphs from lowest to highest intensity.
  pub ramp: [char; 8],
  /// Five RGB gradient stops from lowest to highest intensity.
  pub palette: [Rgb; 5],
}

impl Default for DistanceWavePass {
  fn default() -> Self {
    Self {
      phase: 0.0,
      ramp: [' ', '·', '.', '-', '+', '*', '#', '@'],
      palette: [
        (10, 25, 55),
        (30, 60, 120),
        (65, 105, 195),
        (120, 190, 235),
        (200, 230, 255),
      ],
    }
  }
}

impl DistanceWavePass {
  pub(crate) fn apply(
    self,
    buffer: &mut CanvasBuffer,
    region: Region,
    snapshot: &mut RegionSnapshot,
  ) {
    snapshot.capture(buffer, region);
    snapshot.distances.clear();
    snapshot.distances.extend(
      snapshot
        .cells
        .iter()
        .map(|cell| if cell.solid { 0 } else { UNREACHED }),
    );
    let width = region.width();
    manhattan_transform(width, region.height(), &mut snapshot.distances);
    let phase = finite(self.phase);
    let glyphs = self.ramp.map(single_cell);
    for ly in 0..region.height() {
      let mut dirty = false;
      for lx in 0..width {
        let offset = ly * width + lx;
        if snapshot.cells[offset].wide {
          continue;
        }
        let distance = snapshot.distances[offset];
        let distance = if distance == UNREACHED {
          width as f32
        } else {
          distance as f32
        };
        let harmonic = (distance * 0.30 - phase * 1.2).sin() * 0.6
          + (distance * 0.55 - phase * 0.8).sin() * 0.25
          + ((lx + ly) as f32 * 0.08 - phase * 0.3).sin() * 0.15;
        let height = unit(
          (harmonic + 1.0) * 0.5
            + if snapshot.cells[offset].solid {
              0.45
            } else {
              0.0
            },
        );
        let ch = glyphs[(height * 7.0) as usize];
        let t = height * 4.0;
        let stop = (t as usize).min(3);
        let mut style = snapshot.cells[offset].style;
        style.foreground = (ch != ' ').then(|| {
          rgb(mix(
            self.palette[stop],
            self.palette[stop + 1],
            t - stop as f32,
          ))
        });
        dirty |= replace_cell(buffer, region.row(ly) + lx, glyph(ch, style));
      }
      if dirty {
        buffer.mark_dirty_row(region.canvas_row(ly));
      }
    }
  }
}

/// A selection rectangle in region-local coordinates.
///
/// # Fields
///
/// * `x` - Signed left edge before clipping.
/// * `y` - Signed top edge before clipping.
/// * `width` - Horizontal extent in cells.
/// * `height` - Vertical extent in cells.
/// * `opacity` - Intensity of the reveal and border.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectionBox {
  /// Signed local left edge before clipping.
  pub x: i32,
  /// Signed local top edge before clipping.
  pub y: i32,
  /// Width in cells.
  pub width: u16,
  /// Height in cells.
  pub height: u16,
  /// Reveal and border intensity, clamped to the unit interval.
  pub opacity: f32,
}

/// Reveal a glyph template beneath a dotted grid and animated selection rectangles.
///
/// # Fields
///
/// * `boxes` - The selection rectangles in paint order.
/// * `grid_spacing` - Grid interval in cells, or zero to hide the grid.
/// * `ghost` - Foreground of unrevealed glyphs.
/// * `reveal` - Foreground of fully revealed glyphs.
/// * `border` - Foreground of fully opaque borders.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectionRevealPass {
  /// Active boxes in ascending paint order, up to [`MAX_SPATIAL_COMMANDS`].
  pub boxes: Vec<SelectionBox>,
  /// Spacing of the dotted grid lines. Zero suppresses grid dots.
  pub grid_spacing: u16,
  /// Foreground outside the selection.
  pub ghost: Rgb,
  /// Foreground of revealed glyphs.
  pub reveal: Rgb,
  /// Foreground of a fully opaque selection border.
  pub border: Rgb,
  /// Foreground of grid dots.
  pub grid_color: Rgb,
  /// Recognize dots in the grid color from the template and suppress the generated grid.
  pub template_grid: bool,
  /// Override the upper-left corner glyph and color.
  pub top_left_corner: Option<(char, Rgb)>,
  /// Override the lower-right corner glyph and color.
  pub bottom_right_corner: Option<(char, Rgb)>,
  /// Reveal glyphs and clear grid dots in the strict interior at this opacity.
  pub reveal_opacity_threshold: Option<f32>,
}

impl Default for SelectionRevealPass {
  fn default() -> Self {
    Self {
      boxes: Vec::new(),
      grid_spacing: 5,
      ghost: (80, 80, 90),
      reveal: (60, 170, 255),
      border: (240, 240, 250),
      grid_color: (80, 80, 90),
      template_grid: false,
      top_left_corner: None,
      bottom_right_corner: None,
      reveal_opacity_threshold: None,
    }
  }
}

impl SelectionRevealPass {
  pub(crate) fn apply(
    &self,
    buffer: &mut CanvasBuffer,
    region: Region,
    snapshot: &mut RegionSnapshot,
  ) {
    snapshot.capture(buffer, region);
    let width = region.width();
    let height = region.height();
    let grid = usize::from(self.grid_spacing);
    for ly in 0..height {
      let mut dirty = false;
      for lx in 0..width {
        let cell = snapshot.cells[ly * width + lx];
        let mut style = cell.style;
        let mut output = None;
        let index = region.row(ly) + lx;
        let marked_grid = self.template_grid
          && style.foreground == Some(rgb(self.grid_color))
          && buffer.cells_slice()[index].text.as_str() == "▪";
        let solid = cell.solid && !marked_grid;
        let selection = self.boxes.iter().rev().find_map(|area| {
          let opacity = unit(area.opacity);
          let (dx, dy) = local_offset((lx, ly), (area.x, area.y), (area.width, area.height))?;
          (opacity > 0.0).then_some((dx, dy, area.width - 1, area.height - 1, opacity))
        });
        let discrete = self.reveal_opacity_threshold;
        let revealed = discrete.is_some_and(|threshold| {
          selection.is_some_and(|(dx, dy, right, bottom, opacity)| {
            dx > 0 && dx < right && dy > 0 && dy < bottom && opacity >= unit(threshold)
          })
        });
        if solid {
          let opacity = if discrete.is_some() {
            f32::from(u8::from(revealed))
          } else {
            selection.map_or(0.0, |value| value.4)
          };
          style.foreground = Some(rgb(mix(self.ghost, self.reveal, opacity)));
          style.dim = opacity < 0.5;
          style.bold = !style.dim;
        } else if marked_grid && revealed {
          output = Some(' ');
          style = Default::default();
        }
        if let Some((dx, dy, right, bottom, opacity)) = selection {
          let edge = match (dx == 0, dx == right, dy == 0, dy == bottom) {
            (true, _, true, _) => Some('┏'),
            (_, true, true, _) => Some('┓'),
            (true, _, _, true) => Some('┗'),
            (_, true, _, true) => Some('┛'),
            (_, _, true, _) | (_, _, _, true) => Some('╍'),
            (true, _, _, _) | (_, true, _, _) => Some('┇'),
            _ => None,
          };
          if let Some(edge) = edge.filter(|_| !cell.wide) {
            let corner = match edge {
              '┏' => self.top_left_corner,
              '┛' => self.bottom_right_corner,
              _ => None,
            };
            let color = if discrete.is_some() {
              let is_corner = (dx == 0 || dx == right) && (dy == 0 || dy == bottom);
              style.background = (solid && corner.is_none()).then_some(rgb(self.ghost));
              style.dim = false;
              style.bold = is_corner;
              if is_corner || opacity > 0.7 {
                self.border
              } else {
                self.ghost
              }
            } else {
              mix(self.ghost, self.border, opacity)
            };
            let (ch, color) = corner.unwrap_or((edge, color));
            output = Some(single_cell(ch));
            style.foreground = Some(rgb(color));
          }
        } else if !solid
          && !self.template_grid
          && grid != 0
          && (lx.is_multiple_of(grid)
            || ly.is_multiple_of(grid)
            || lx + 1 == width
            || ly + 1 == height)
        {
          output = Some('▪');
          style.foreground = Some(rgb(self.grid_color));
        }
        if let Some(ch) = output.filter(|_| !cell.wide) {
          dirty |= replace_cell(buffer, index, glyph(ch, style));
        } else if solid {
          dirty |= style_cell(buffer, index, style);
        }
      }
      if dirty {
        buffer.mark_dirty_row(region.canvas_row(ly));
      }
    }
  }
}

fn local_offset(point: (usize, usize), origin: (i32, i32), size: (u16, u16)) -> Option<(u16, u16)> {
  let dx = point.0 as i64 - i64::from(origin.0);
  let dy = point.1 as i64 - i64::from(origin.1);
  (dx >= 0 && dx < i64::from(size.0) && dy >= 0 && dy < i64::from(size.1))
    .then_some((dx as u16, dy as u16))
}

/// A visual corruption instruction evaluated against region-local coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CorruptionCommand {
  /// Change reverse and dim attributes along one row.
  RowFlicker {
    /// Local row.
    row: i32,
    /// Reverse foreground and background.
    reverse: bool,
    /// Apply the dim attribute.
    dim: bool,
  },
  /// Replace the foreground of written glyphs along a row segment.
  SegmentTint {
    /// Local row.
    row: i32,
    /// Local starting column.
    start: i32,
    /// Segment width.
    width: u16,
    /// Replacement foreground.
    color: Rgb,
  },
  /// Set the foreground across a row segment, including spaces.
  SpanTint {
    /// Local row.
    row: i32,
    /// Local starting column.
    start: i32,
    /// Segment width.
    width: u16,
    /// Replacement foreground.
    color: Rgb,
  },
  /// Draw a styled error block with a patterned interior.
  BlueBlock {
    /// Local block origin.
    origin: (i32, i32),
    /// Block dimensions.
    size: (u16, u16),
    /// Block background.
    background: Rgb,
    /// Block foreground.
    foreground: Rgb,
  },
  /// Draw a block with a colored title row and a closing cell.
  WindowBlock {
    /// Local block origin.
    origin: (i32, i32),
    /// Block dimensions.
    size: (u16, u16),
    /// Foreground of the title and body.
    body_fg: Rgb,
    /// Background of the title.
    title_bg: Rgb,
    /// Background of the last title cell.
    close_bg: Rgb,
  },
  /// Replace a glyph and preserve its colors.
  CellGlyph {
    /// Local cell location.
    at: (i32, i32),
    /// Replacement single-cell glyph.
    glyph: char,
    /// Add the dim attribute when true.
    dim: bool,
  },
  /// Replace a single cell with a noise glyph.
  Noise {
    /// Local cell location.
    at: (i32, i32),
    /// Replacement single-cell glyph.
    glyph: char,
    /// Replacement foreground.
    foreground: Rgb,
  },
  /// Draw cross-shaped interference centered on a local cell.
  Cross {
    /// Cross center.
    center: (i32, i32),
    /// Arm length in cells.
    radius: u16,
    /// Center glyph.
    glyph: char,
    /// Interference background.
    background: Rgb,
    /// Add the reverse attribute when true.
    reverse: bool,
  },
  /// Replace a written glyph with a block fragment.
  Fragment {
    /// Local cell location.
    at: (i32, i32),
    /// Replacement single-cell fragment.
    glyph: char,
    /// Replacement foreground.
    foreground: Rgb,
  },
}

/// Compose bounded corruption commands in a single pass over a glyph snapshot.
///
/// # Fields
///
/// * `commands` - The corruption instructions in paint order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ErrorCorruptionPass {
  /// Commands in paint order, up to [`MAX_SPATIAL_COMMANDS`].
  pub commands: Vec<CorruptionCommand>,
}

impl ErrorCorruptionPass {
  pub(crate) fn apply(
    &self,
    buffer: &mut CanvasBuffer,
    region: Region,
    snapshot: &mut RegionSnapshot,
  ) {
    snapshot.capture(buffer, region);
    for ly in 0..region.height() {
      let mut dirty = false;
      for lx in 0..region.width() {
        let original = snapshot.cells[ly * region.width() + lx];
        let mut style = original.style;
        let mut output = None;
        let at = (lx as i32, ly as i32);
        for &command in &self.commands {
          match command {
            CorruptionCommand::RowFlicker { row, reverse, dim } if at.1 == row => {
              style.reverse = reverse;
              style.dim = dim;
            }
            CorruptionCommand::SegmentTint {
              row,
              start,
              width,
              color,
            } if original.solid && local_offset((lx, ly), (start, row), (width, 1)).is_some() => {
              style.foreground = Some(rgb(color));
            }
            CorruptionCommand::SpanTint {
              row,
              start,
              width,
              color,
            } if local_offset((lx, ly), (start, row), (width, 1)).is_some() => {
              style.foreground = Some(rgb(color));
            }
            CorruptionCommand::BlueBlock {
              origin,
              size,
              background,
              foreground,
            } => {
              if let Some((dx, dy)) = local_offset((lx, ly), origin, size) {
                style.background = Some(rgb(background));
                style.foreground = Some(rgb(foreground));
                output = Some(if (dx ^ dy).is_multiple_of(2) {
                  '▓'
                } else {
                  '▒'
                });
              }
            }
            CorruptionCommand::Noise {
              at: point,
              glyph,
              foreground,
            } if at == point => {
              output = Some(glyph);
              style.foreground = Some(rgb(foreground));
            }
            CorruptionCommand::WindowBlock {
              origin,
              size,
              body_fg,
              title_bg,
              close_bg,
            } => {
              if let Some((dx, dy)) = local_offset((lx, ly), origin, size) {
                style.foreground = Some(rgb(body_fg));
                style.background =
                  (dy == 0).then(|| rgb(if dx + 1 == size.0 { close_bg } else { title_bg }));
                output = Some(if dy == 0 { '▅' } else { '█' });
              }
            }
            CorruptionCommand::CellGlyph {
              at: point,
              glyph,
              dim,
            } if at == point => {
              output = Some(glyph);
              style.dim |= dim;
            }
            CorruptionCommand::Cross {
              center,
              radius,
              glyph,
              background,
              reverse,
            } => {
              let dx = at.0.abs_diff(center.0);
              let dy = at.1.abs_diff(center.1);
              if (dx == 0 || dy == 0) && dx.max(dy) <= u32::from(radius) {
                style.background = Some(rgb(background));
                style.reverse |= reverse;
                output = Some(if dx == 0 && dy == 0 {
                  glyph
                } else if dx == 0 {
                  '│'
                } else {
                  '─'
                });
              }
            }
            CorruptionCommand::Fragment {
              at: point,
              glyph,
              foreground,
            } if at == point && original.solid => {
              output = Some(glyph);
              style.foreground = Some(rgb(foreground));
            }
            _ => {}
          }
        }
        let index = region.row(ly) + lx;
        if let Some(ch) = output.filter(|_| !original.wide) {
          dirty |= replace_cell(buffer, index, glyph(single_cell(ch), style));
        } else if !original.wide || !buffer.cells_slice()[index].is_continuation() {
          dirty |= style_cell(buffer, index, style);
        }
      }
      if dirty {
        buffer.mark_dirty_row(region.canvas_row(ly));
      }
    }
  }
}
