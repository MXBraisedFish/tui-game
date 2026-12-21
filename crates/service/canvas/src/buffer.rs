//! Storage and mutation of the module's buffered data.

use crate::cell_source::{BufferCellSources, OwnedCellBuffer};
use crate::{CellSource, CellSurface};
use tg_core_style::{CanvasCell, TextColor, TextStyle};

/// A terminal-cell buffer retaining explicit writes, wide-grapheme continuation state,
/// row-written masks, and O(1) dirty-row tracking.
#[derive(Clone, Debug)]
pub struct CanvasBuffer {
  width: u16,
  height: u16,
  cells: Vec<CanvasCell>,
  written: Vec<bool>,
  written_rows: Vec<u64>,
  sources: Option<BufferCellSources>,
  dirty_rows: Vec<u64>,
}

impl PartialEq for CanvasBuffer {
  fn eq(&self, other: &Self) -> bool {
    self.width == other.width
      && self.height == other.height
      && self.cells == other.cells
      && self.written == other.written
      && self.sources == other.sources
  }
}

impl Eq for CanvasBuffer {}

impl CanvasBuffer {
  /// Create a canvas buffer initialized from `width`, `height`.
  pub fn new(width: u16, height: u16) -> Self {
    let size = width as usize * height as usize;
    let dirty_words = usize::from(height).div_ceil(64);
    Self {
      width,
      height,
      cells: vec![CanvasCell::blank(); size],
      written: vec![false; size],
      written_rows: vec![0; dirty_words],
      sources: None,
      dirty_rows: vec![0; dirty_words],
    }
  }

  /// Return the current width.
  #[inline]
  pub fn width(&self) -> u16 {
    self.width
  }

  /// Return the current height.
  #[inline]
  pub fn height(&self) -> u16 {
    self.height
  }

  /// Mark row `y` dirty in O(1).
  #[inline]
  pub fn mark_dirty_row(&mut self, y: u16) {
    let idx = usize::from(y);
    let bit = 1u64 << (idx & 63);
    if let Some(word) = self.dirty_rows.get_mut(idx >> 6) {
      *word |= bit;
    }
    if let Some(word) = self.written_rows.get_mut(idx >> 6) {
      *word |= bit;
    }
  }

  /// Report whether row `y` was mutated since the last dirty reset.
  #[inline]
  pub fn is_row_dirty(&self, y: u16) -> bool {
    let idx = usize::from(y);
    self
      .dirty_rows
      .get(idx >> 6)
      .is_some_and(|word| (*word & (1u64 << (idx & 63))) != 0)
  }

  /// Report whether row `y` may contain any written cell in this buffer.
  #[inline]
  pub fn is_row_written(&self, y: u16) -> bool {
    let idx = usize::from(y);
    self
      .written_rows
      .get(idx >> 6)
      .is_some_and(|word| (*word & (1u64 << (idx & 63))) != 0)
  }

  /// Report whether any row in this buffer has been written since the last clear.
  #[inline]
  pub fn any_written_row(&self) -> bool {
    self.written_rows.iter().any(|&word| word != 0)
  }

  /// Report whether any row in this buffer is currently marked dirty.
  #[inline]
  pub fn any_dirty_row(&self) -> bool {
    self.dirty_rows.iter().any(|&word| word != 0)
  }

  /// Return the packed 64-row dirty bitmask for this buffer.
  #[inline]
  #[allow(dead_code)]
  pub(crate) fn dirty_row_mask(&self) -> &[u64] {
    &self.dirty_rows
  }

  /// Clear all dirty-row bits.
  #[inline]
  pub(crate) fn clear_dirty_rows(&mut self) {
    self.dirty_rows.fill(0);
  }

  /// Resize the base terminal-cell buffer and invalidate its previous contents.
  pub fn resize(&mut self, width: u16, height: u16) {
    self.width = width;
    self.height = height;
    let size = width as usize * height as usize;
    let words = usize::from(height).div_ceil(64);
    self.cells = vec![CanvasCell::blank(); size];
    self.written = vec![false; size];
    self.written_rows = vec![0; words];
    self.sources = None;
    self.dirty_rows = vec![u64::MAX; words];
  }

  /// Discard the previously retained canvas contents with zero heap allocations.
  pub fn clear(&mut self) {
    self.sources = None;
    self.cells.fill(CanvasCell::blank());
    self.written.fill(false);
    self.written_rows.fill(0);
    self.dirty_rows.fill(u64::MAX);
  }

  /// Write a cell only when its coordinates lie within the buffer bounds.
  ///
  /// # Arguments
  ///
  /// * `x` - The horizontal coordinate in terminal cells.
  /// * `y` - The vertical coordinate in terminal cells.
  /// * `cell` - The styled terminal cell to write.
  #[inline]
  pub fn set(&mut self, x: u16, y: u16, cell: CanvasCell) {
    let Some(index) = self.index(x, y) else {
      return;
    };
    if let Some(sources) = &mut self.sources {
      if let Some(owned) = &mut sources.owned {
        owned.buffer.set(x, y, cell.clone());
        sources.sources[index] = Some(CellSource {
          surface: owned.surface,
          x: i32::from(x) + owned.offset.0,
          y: i32::from(y) + owned.offset.1,
        });
      } else {
        sources.sources[index] = None;
      }
    }
    self.cells[index] = cell;
    self.written[index] = true;
    self.mark_dirty_row(y);
  }

  /// Bulk-write a clipped slice of printable ASCII bytes onto row `y` starting at `x_start`.
  ///
  /// Avoids per-cell bounds checks, Unicode segmentation, and heap allocations.
  pub(crate) fn write_ascii_span(&mut self, x_start: u16, y: u16, bytes: &[u8], style: TextStyle) {
    if y >= self.height || x_start >= self.width || bytes.is_empty() {
      return;
    }
    let count = bytes.len().min(usize::from(self.width - x_start));
    let row_base = usize::from(y) * usize::from(self.width);
    let start = row_base + usize::from(x_start);
    let end = start + count;
    let transparent_bg = matches!(style.background, Some(TextColor::Transparent));

    if !transparent_bg {
      if let Some(sources) = &mut self.sources {
        if let Some(owned) = &mut sources.owned {
          owned
            .buffer
            .write_ascii_span(x_start, y, &bytes[..count], style);
          let surface = owned.surface;
          let ox = owned.offset.0;
          let sy = i32::from(y) + owned.offset.1;
          for (i, slot) in sources.sources[start..end].iter_mut().enumerate() {
            *slot = Some(CellSource {
              surface,
              x: i32::from(x_start) + i as i32 + ox,
              y: sy,
            });
          }
        } else {
          sources.sources[start..end].fill(None);
        }
      }
      for (cell, &byte) in self.cells[start..end].iter_mut().zip(&bytes[..count]) {
        *cell = CanvasCell::ascii_styled(byte, style);
      }
      self.written[start..end].fill(true);
      self.mark_dirty_row(y);
      return;
    }

    for (i, &byte) in bytes[..count].iter().enumerate() {
      let col = x_start + i as u16;
      let idx = start + i;
      let mut resolved = style;
      if self.written[idx] {
        resolved.background = self.cells[idx].style.background;
      }
      let cell = CanvasCell::ascii_styled(byte, resolved);
      if let Some(sources) = &mut self.sources {
        if let Some(owned) = &mut sources.owned {
          owned.buffer.set(col, y, cell.clone());
          sources.sources[idx] = Some(CellSource {
            surface: owned.surface,
            x: i32::from(col) + owned.offset.0,
            y: i32::from(y) + owned.offset.1,
          });
        } else {
          sources.sources[idx] = None;
        }
      }
      self.cells[idx] = cell;
      self.written[idx] = true;
    }
    self.mark_dirty_row(y);
  }

  /// Remove the written cell contribution at the supplied buffer coordinates.
  pub fn erase(&mut self, x: u16, y: u16) {
    if let Some(owned) = self
      .sources
      .as_mut()
      .and_then(|sources| sources.owned.as_mut())
    {
      owned.buffer.erase(x, y);
    }
    self.erase_visual(x, y);
  }

  pub(crate) fn erase_visual(&mut self, x: u16, y: u16) {
    let Some(index) = self.index(x, y) else {
      return;
    };
    self.cells[index] = CanvasCell::blank();
    self.written[index] = false;
    if let Some(sources) = &mut self.sources {
      sources.sources[index] = None;
    }
    self.mark_dirty_row(y);
  }

  /// Start retaining source identities, assigning unwritten positions to the fallback surface.
  pub fn track_cell_sources(&mut self, surface: CellSurface) {
    let sources = (0..self.height)
      .flat_map(|y| {
        (0..self.width).map(move |x| {
          Some(CellSource {
            surface,
            x: i32::from(x),
            y: i32::from(y),
          })
        })
      })
      .collect();
    self.sources = Some(BufferCellSources {
      sources,
      owned: None,
    });
  }

  pub(crate) fn track_surface(&mut self, surface: CellSurface, offset: (i32, i32)) {
    let original = self.without_cell_sources();
    let sources = (0..self.height)
      .flat_map(|y| {
        (0..self.width).map(move |x| {
          Some(CellSource {
            surface,
            x: i32::from(x) + offset.0,
            y: i32::from(y) + offset.1,
          })
        })
      })
      .collect();
    self.sources = Some(BufferCellSources {
      sources,
      owned: Some(OwnedCellBuffer {
        surface,
        offset,
        buffer: Box::new(original),
      }),
    });
  }

  /// Return the source identity attached to this composition slot, when tracking is enabled.
  #[inline]
  pub fn cell_source(&self, x: u16, y: u16) -> Option<CellSource> {
    self
      .sources
      .as_ref()?
      .sources
      .get(self.index(x, y)?)
      .copied()
      .flatten()
  }

  /// Write a composed cell while preserving its original owning surface.
  ///
  /// # Arguments
  ///
  /// * `x` - The destination buffer column.
  /// * `y` - The destination buffer row.
  /// * `cell` - The cell contribution to compose.
  /// * `source` - The original surface identity, independent of the destination surface.
  #[inline]
  pub fn set_composited(&mut self, x: u16, y: u16, cell: CanvasCell, source: Option<CellSource>) {
    let Some(index) = self.index(x, y) else {
      return;
    };
    self.cells[index] = cell;
    self.written[index] = true;
    if let Some(sources) = &mut self.sources {
      sources.sources[index] = source;
    }
    self.mark_dirty_row(y);
  }

  pub(crate) fn owned_cells(&self) -> Option<&OwnedCellBuffer> {
    self.sources.as_ref()?.owned.as_ref()
  }

  pub(crate) fn owned_cells_mut(&mut self) -> Option<&mut OwnedCellBuffer> {
    self.sources.as_mut()?.owned.as_mut()
  }

  pub(crate) fn without_cell_sources(&self) -> Self {
    Self {
      width: self.width,
      height: self.height,
      cells: self.cells.clone(),
      written: self.written.clone(),
      written_rows: self.written_rows.clone(),
      sources: None,
      dirty_rows: self.dirty_rows.clone(),
    }
  }

  pub(crate) fn resolve_transparent_backgrounds_to_none(&mut self) {
    for (cell, &written) in self.cells.iter_mut().zip(&self.written) {
      if written && matches!(cell.style.background, Some(TextColor::Transparent)) {
        cell.style.background = None;
      }
    }
  }

  pub(crate) fn resolve_default_background(&mut self, background: Option<TextColor>) {
    for cell in &mut self.cells {
      if cell.style.background.is_none() {
        cell.style.background = background;
      }
    }
  }

  /// Borrow the contiguous cell slice in row-major order.
  #[inline]
  pub fn cells_slice(&self) -> &[CanvasCell] {
    &self.cells
  }

  /// Borrow the contiguous cell slice mutably in row-major order.
  #[inline]
  pub fn cells_slice_mut(&mut self) -> &mut [CanvasCell] {
    &mut self.cells
  }

  /// Borrow the contiguous written flags slice in row-major order.
  #[inline]
  pub fn written_slice(&self) -> &[bool] {
    &self.written
  }

  /// Borrow the contiguous written flags slice mutably in row-major order.
  #[inline]
  pub fn written_slice_mut(&mut self) -> &mut [bool] {
    &mut self.written
  }

  /// Return access to the requested canvas buffer value when it exists.
  #[inline]
  pub fn get(&self, x: u16, y: u16) -> Option<&CanvasCell> {
    let index = self.index(x, y)?;
    self.cells.get(index)
  }

  /// Report whether the addressed object is written.
  #[inline]
  pub fn is_written(&self, x: u16, y: u16) -> bool {
    self
      .index(x, y)
      .and_then(|index| self.written.get(index))
      .copied()
      .unwrap_or(false)
  }

  /// Return the visible text stored in the requested buffer row.
  pub fn row_text(&self, y: u16) -> String {
    if y >= self.height {
      return String::new();
    }
    let mut text = String::with_capacity(usize::from(self.width));
    let row_base = usize::from(y) * usize::from(self.width);
    for cell in &self.cells[row_base..row_base + usize::from(self.width)] {
      text.push_str(cell.text.as_str());
    }
    text
  }

  #[inline]
  fn index(&self, x: u16, y: u16) -> Option<usize> {
    if x >= self.width || y >= self.height {
      return None;
    }
    Some(y as usize * self.width as usize + x as usize)
  }
}
