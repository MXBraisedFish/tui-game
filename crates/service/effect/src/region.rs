//! Map region-local cells to canvas storage and protect clipped wide glyphs.

use std::ops::Range;

use crate::{CanvasBuffer, CanvasCell, Rect, TextStyle};

#[derive(Clone, Copy)]
pub(crate) struct Region {
  rect: Rect,
  stride: usize,
}

impl Region {
  pub(crate) fn new(buffer: &CanvasBuffer, rect: Option<Rect>) -> Self {
    let width = buffer.width();
    let height = buffer.height();
    let rect = rect.unwrap_or(Rect {
      x: 0,
      y: 0,
      width,
      height,
    });
    let rect = Rect {
      width: rect.width.min(width.saturating_sub(rect.x)),
      height: rect.height.min(height.saturating_sub(rect.y)),
      ..rect
    };
    Self {
      rect,
      stride: usize::from(width),
    }
  }

  pub(crate) fn width(self) -> usize {
    self.rect.width.into()
  }

  pub(crate) fn height(self) -> usize {
    self.rect.height.into()
  }

  pub(crate) fn area(self) -> usize {
    self.width() * self.height()
  }

  pub(crate) fn row(self, ly: usize) -> usize {
    (usize::from(self.rect.y) + ly) * self.stride + usize::from(self.rect.x)
  }

  pub(crate) fn canvas_row(self, ly: usize) -> u16 {
    self.rect.y + ly as u16
  }

  pub(crate) fn has_trailing_cell(self, cells: &[CanvasCell], index: usize) -> bool {
    // Check the full backing row, including the column just outside a clipped region.
    index % self.stride + 1 < self.stride && cells[index + 1].is_continuation()
  }

  pub(crate) fn normalized(offset: usize, extent: usize) -> f32 {
    offset as f32 / extent.saturating_sub(1).max(1) as f32
  }
}

pub(crate) fn non_space(cell: &CanvasCell) -> bool {
  !cell.is_continuation() && !cell.text.is_empty() && cell.text.as_str() != " "
}

pub(crate) fn style_cell(buffer: &mut CanvasBuffer, index: usize, style: TextStyle) -> bool {
  if buffer.cells_slice()[index].style == style {
    return false;
  }
  buffer.cells_slice_mut()[index].style = style;
  buffer.written_slice_mut()[index] = true;
  true
}

pub(crate) fn replace_cell(buffer: &mut CanvasBuffer, index: usize, cell: CanvasCell) -> bool {
  if buffer.written_slice()[index] && buffer.cells_slice()[index] == cell {
    return false;
  }
  buffer.cells_slice_mut()[index] = cell;
  buffer.written_slice_mut()[index] = true;
  true
}

pub(crate) fn glyph(ch: char, style: TextStyle) -> CanvasCell {
  let mut utf8 = [0_u8; 4];
  CanvasCell::styled(ch.encode_utf8(&mut utf8) as &str, style)
}

/// Reusable row-major metadata and scratch storage for spatial passes.
#[derive(Default)]
pub(crate) struct RegionSnapshot {
  pub(crate) cells: Vec<SnapshotCell>,
  pub(crate) distances: Vec<u32>,
  pub(crate) shifted_cells: Vec<(CanvasCell, bool)>,
}

#[derive(Clone, Copy)]
pub(crate) struct SnapshotCell {
  pub(crate) solid: bool,
  pub(crate) style: TextStyle,
  /// Whether replacing this column would split a wide glyph.
  pub(crate) wide: bool,
}

impl RegionSnapshot {
  pub(crate) fn capture(&mut self, buffer: &CanvasBuffer, region: Region) {
    self.cells.clear();
    self.cells.reserve(region.area());
    let cells = buffer.cells_slice();
    let written = buffer.written_slice();
    for ly in 0..region.height() {
      let start = region.row(ly);
      for index in start..start + region.width() {
        let cell = &cells[index];
        self.cells.push(SnapshotCell {
          solid: written[index] && non_space(cell),
          style: cell.style,
          wide: cell.is_continuation() || region.has_trailing_cell(cells, index),
        });
      }
    }
  }
}

/// Exclude wide glyphs that cross the left or right edge of a region row.
pub(crate) fn whole_glyph_range(buffer: &CanvasBuffer, region: Region, ly: usize) -> Range<usize> {
  let row = region.row(ly);
  let mut start = row;
  let mut end = row + region.width();
  let cells = buffer.cells_slice();
  while start < end && cells[start].is_continuation() {
    start += 1;
  }
  if end > start && region.has_trailing_cell(cells, end - 1) {
    end -= 1;
    while end > start && cells[end].is_continuation() {
      end -= 1;
    }
  }
  start - row..end - row
}
