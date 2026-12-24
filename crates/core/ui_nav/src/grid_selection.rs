/// Pure two-dimensional grid selection model supporting ragged final rows.
///
/// Horizontal moves traverse the active row, and vertical moves traverse the active column.
/// Wrapping on ragged rows wraps within the valid items of that row or column so `move_up`
/// and `move_down` remain exact inverses without column drift.
///
/// # Examples
///
/// ```rust
/// use tg_core_ui_nav::GridSelection;
///
/// // 3 columns, 7 items:
/// // [0, 1, 2]
/// // [3, 4, 5]
/// // [6]
/// let mut grid = GridSelection::new(3, 7);
/// assert_eq!(grid.select_row_col(1, 2), Some(5));
/// assert_eq!(grid.move_down(true), Some(2));
/// assert_eq!(grid.move_up(true), Some(5));
/// assert_eq!(grid.row_col(), Some((1, 2)));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GridSelection {
  cols: usize,
  item_count: usize,
  selected: Option<usize>,
}

impl GridSelection {
  /// Create a grid selection model with `cols` columns and `item_count` items.
  ///
  /// Selection starts at `Some(0)` when both `cols > 0` and `item_count > 0`, otherwise `None`.
  pub fn new(cols: usize, item_count: usize) -> Self {
    Self {
      cols,
      item_count,
      selected: (cols > 0 && item_count > 0).then_some(0),
    }
  }

  /// Return the configured column count.
  pub fn cols(&self) -> usize {
    self.cols
  }

  /// Return the number of rows required to hold `item_count` items (`0` when empty or `cols == 0`).
  pub fn rows(&self) -> usize {
    if self.cols == 0 {
      0
    } else {
      self.item_count.div_ceil(self.cols)
    }
  }

  /// Return the total number of items in the grid.
  pub fn item_count(&self) -> usize {
    self.item_count
  }

  /// Return the currently selected linear item index, if any.
  pub fn selected(&self) -> Option<usize> {
    self.selected
  }

  /// Update grid dimensions and clamp or clear the current selection accordingly.
  pub fn set_dimensions(&mut self, cols: usize, item_count: usize) {
    self.cols = cols;
    self.item_count = item_count;
    if cols == 0 || item_count == 0 {
      self.selected = None;
    } else {
      self.selected = Some(self.selected.map_or(0, |index| index.min(item_count - 1)));
    }
  }

  /// Select a linear item index directly if within bounds.
  ///
  /// Return `None` and leave selection unchanged when `cols == 0` or `index >= item_count`.
  pub fn select(&mut self, index: usize) -> Option<usize> {
    if self.cols > 0 && index < self.item_count {
      self.selected = Some(index);
      Some(index)
    } else {
      None
    }
  }

  /// Select the item at `(row, col)` if that cell exists in the grid.
  ///
  /// Return `None` and leave selection unchanged when out of bounds or in an empty ragged tail.
  pub fn select_row_col(&mut self, row: usize, col: usize) -> Option<usize> {
    if self.cols == 0 || col >= self.cols {
      return None;
    }
    let index = row.checked_mul(self.cols)?.checked_add(col)?;
    self.select(index)
  }

  /// Return the `(row, col)` coordinates of the currently selected item, if any.
  pub fn row_col(&self) -> Option<(usize, usize)> {
    if self.cols == 0 {
      return None;
    }
    self
      .selected
      .map(|index| (index / self.cols, index % self.cols))
  }

  /// Move selection one cell to the left within the current row.
  pub fn move_left(&mut self, wrap: bool) -> Option<usize> {
    if self.cols == 0 || self.item_count == 0 {
      return None;
    }
    let index = match self.selected {
      Some(idx) => idx,
      None => {
        self.selected = Some(0);
        return Some(0);
      }
    };
    let row = index / self.cols;
    let col = index % self.cols;
    let next = if col > 0 {
      index - 1
    } else if wrap {
      (row + 1)
        .saturating_mul(self.cols)
        .min(self.item_count)
        .saturating_sub(1)
    } else {
      index
    };
    self.selected = Some(next);
    Some(next)
  }

  /// Move selection one cell to the right within the current row.
  pub fn move_right(&mut self, wrap: bool) -> Option<usize> {
    if self.cols == 0 || self.item_count == 0 {
      return None;
    }
    let index = match self.selected {
      Some(idx) => idx,
      None => {
        self.selected = Some(0);
        return Some(0);
      }
    };
    let row = index / self.cols;
    let row_start = row * self.cols;
    let row_end = (row + 1)
      .saturating_mul(self.cols)
      .min(self.item_count)
      .saturating_sub(1);
    let next = if index < row_end {
      index + 1
    } else if wrap {
      row_start
    } else {
      index
    };
    self.selected = Some(next);
    Some(next)
  }

  /// Move selection one cell up within the current column.
  pub fn move_up(&mut self, wrap: bool) -> Option<usize> {
    if self.cols == 0 || self.item_count == 0 {
      return None;
    }
    let index = match self.selected {
      Some(idx) => idx,
      None => {
        self.selected = Some(0);
        return Some(0);
      }
    };
    let row = index / self.cols;
    let col = index % self.cols;
    let next = if row > 0 {
      (row - 1) * self.cols + col
    } else if wrap {
      // Bottom-most row that actually contains `col`.
      let last_row_for_col = (self.item_count - 1 - col) / self.cols;
      last_row_for_col * self.cols + col
    } else {
      index
    };
    self.selected = Some(next);
    Some(next)
  }

  /// Move selection one cell down within the current column.
  pub fn move_down(&mut self, wrap: bool) -> Option<usize> {
    if self.cols == 0 || self.item_count == 0 {
      return None;
    }
    let index = match self.selected {
      Some(idx) => idx,
      None => {
        self.selected = Some(0);
        return Some(0);
      }
    };
    let col = index % self.cols;
    let candidate = index.checked_add(self.cols);
    let next = match candidate {
      Some(down) if down < self.item_count => down,
      _ if wrap => col,
      _ => index,
    };
    self.selected = Some(next);
    Some(next)
  }
}

#[cfg(test)]
mod tests {
  use super::GridSelection;

  #[test]
  fn navigates_ragged_grid_symmetrically() {
    // [0, 1, 2]
    // [3, 4, 5]
    // [6]
    let mut grid = GridSelection::new(3, 7);
    assert_eq!(grid.rows(), 3);
    assert_eq!(grid.row_col(), Some((0, 0)));

    // Column 0 cycle: 0 -> 3 -> 6 -> 0.
    assert_eq!(grid.move_down(true), Some(3));
    assert_eq!(grid.move_down(true), Some(6));
    assert_eq!(grid.move_left(true), Some(6));
    assert_eq!(grid.move_right(true), Some(6));
    assert_eq!(grid.move_down(true), Some(0));
    assert_eq!(grid.move_up(true), Some(6));

    // Column 2 cycle: 2 <-> 5 (no (2, 2) cell).
    assert_eq!(grid.select_row_col(2, 2), None);
    assert_eq!(grid.select_row_col(0, 2), Some(2));
    assert_eq!(grid.move_down(false), Some(5));
    assert_eq!(grid.move_down(false), Some(5));
    assert_eq!(grid.move_down(true), Some(2));
    assert_eq!(grid.move_up(true), Some(5));

    // Row 1 wrap: 5 -> 3 -> 5.
    assert_eq!(grid.move_right(true), Some(3));
    assert_eq!(grid.move_left(true), Some(5));
    assert_eq!(grid.move_right(false), Some(5));
  }

  #[test]
  fn handles_zero_cols_and_resizing() {
    let mut grid = GridSelection::new(0, 5);
    assert_eq!(grid.selected(), None);
    assert_eq!(grid.rows(), 0);
    assert_eq!(grid.row_col(), None);
    assert_eq!(grid.move_down(true), None);

    grid.set_dimensions(2, 5);
    assert_eq!(grid.selected(), Some(0));
    assert_eq!(grid.select(4), Some(4));
    grid.set_dimensions(2, 3);
    assert_eq!(grid.selected(), Some(2));
    assert_eq!(grid.row_col(), Some((1, 0)));
  }
}
