use std::ops::Range;

/// Pure selection and viewport scrolling model for a vertical list.
///
/// # Examples
///
/// ```rust
/// use tg_core_ui_nav::ListSelection;
///
/// let mut list = ListSelection::new(10, 4);
/// assert_eq!(list.selected(), Some(0));
/// assert_eq!(list.visible_range(), 0..4);
/// assert_eq!(list.page_down(), Some(4));
/// assert_eq!(list.visible_range(), 1..5);
/// assert_eq!(list.end(), Some(9));
/// assert_eq!(list.visible_range(), 6..10);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ListSelection {
  item_count: usize,
  viewport_rows: usize,
  selected: Option<usize>,
  scroll_offset: usize,
}

impl ListSelection {
  /// Create a list selection model with `item_count` items and `viewport_rows` visible rows.
  ///
  /// Selection starts at `Some(0)` when `item_count > 0` and `None` when empty.
  pub fn new(item_count: usize, viewport_rows: usize) -> Self {
    let mut selection = Self {
      item_count,
      viewport_rows,
      selected: (item_count > 0).then_some(0),
      scroll_offset: 0,
    };
    selection.ensure_visible();
    selection
  }

  /// Return the total number of items in the list.
  pub fn item_count(&self) -> usize {
    self.item_count
  }

  /// Return the number of rows visible in the viewport.
  pub fn viewport_rows(&self) -> usize {
    self.viewport_rows
  }

  /// Return the currently selected item index, if any.
  pub fn selected(&self) -> Option<usize> {
    self.selected
  }

  /// Return the index of the first item visible at the top of the viewport.
  pub fn scroll_offset(&self) -> usize {
    self.scroll_offset
  }

  /// Update the total item count and viewport height, clamping selection and scroll offset.
  pub fn set_counts(&mut self, item_count: usize, viewport_rows: usize) {
    self.item_count = item_count;
    self.viewport_rows = viewport_rows;
    if item_count == 0 {
      self.selected = None;
      self.scroll_offset = 0;
    } else {
      self.selected = Some(self.selected.map_or(0, |index| index.min(item_count - 1)));
      self.ensure_visible();
    }
  }

  /// Select `index` directly if within `0..item_count` and adjust scroll offset to keep it visible.
  ///
  /// Return `None` and leave state unchanged when `index >= item_count`.
  pub fn select(&mut self, index: usize) -> Option<usize> {
    if index < self.item_count {
      self.selected = Some(index);
      self.ensure_visible();
      Some(index)
    } else {
      None
    }
  }

  /// Move selection by `delta` rows, either wrapping around or clamping at the list bounds.
  pub fn move_by(&mut self, delta: isize, wrap: bool) -> Option<usize> {
    if self.item_count == 0 {
      return None;
    }
    let current = self
      .selected
      .unwrap_or(if delta < 0 { self.item_count - 1 } else { 0 });
    let next = if wrap {
      (current as i128 + delta as i128).rem_euclid(self.item_count as i128) as usize
    } else {
      (current as i128 + delta as i128).clamp(0, (self.item_count - 1) as i128) as usize
    };
    self.selected = Some(next);
    self.ensure_visible();
    Some(next)
  }

  /// Move selection up by one viewport height (at least 1 row), clamping at index `0`.
  pub fn page_up(&mut self) -> Option<usize> {
    if self.item_count == 0 {
      return None;
    }
    let step = self.viewport_rows.max(1);
    let current = self.selected.unwrap_or(0);
    let next = current.saturating_sub(step);
    self.selected = Some(next);
    self.ensure_visible();
    Some(next)
  }

  /// Move selection down by one viewport height (at least 1 row), clamping at `item_count - 1`.
  pub fn page_down(&mut self) -> Option<usize> {
    if self.item_count == 0 {
      return None;
    }
    let step = self.viewport_rows.max(1);
    let current = self.selected.unwrap_or(0);
    let next = current.saturating_add(step).min(self.item_count - 1);
    self.selected = Some(next);
    self.ensure_visible();
    Some(next)
  }

  /// Move selection to the first item (`0`) and scroll to the top.
  pub fn home(&mut self) -> Option<usize> {
    self.select(0)
  }

  /// Move selection to the last item (`item_count - 1`) and scroll it into view.
  pub fn end(&mut self) -> Option<usize> {
    if self.item_count == 0 {
      return None;
    }
    self.select(self.item_count - 1)
  }

  /// Return the half-open index range currently visible inside the viewport.
  pub fn visible_range(&self) -> Range<usize> {
    if self.item_count == 0 || self.viewport_rows == 0 {
      return 0..0;
    }
    let start = self.scroll_offset.min(self.item_count);
    let end = start
      .saturating_add(self.viewport_rows)
      .min(self.item_count);
    start..end
  }

  /// Adjust `scroll_offset` so the selected item lies within the visible viewport.
  pub fn ensure_visible(&mut self) {
    if self.item_count == 0 || self.viewport_rows == 0 {
      self.scroll_offset = 0;
      return;
    }
    let max_offset = self.item_count.saturating_sub(self.viewport_rows);
    self.scroll_offset = self.scroll_offset.min(max_offset);
    if let Some(selected) = self.selected {
      if selected < self.scroll_offset {
        self.scroll_offset = selected;
      } else if selected >= self.scroll_offset.saturating_add(self.viewport_rows) {
        self.scroll_offset = selected + 1 - self.viewport_rows;
      }
      self.scroll_offset = self.scroll_offset.min(max_offset);
    }
  }
}

#[cfg(test)]
mod tests {
  use super::ListSelection;

  #[test]
  fn move_by_wraps_clamps_and_tracks_viewport() {
    let mut list = ListSelection::new(6, 3);
    assert_eq!(list.visible_range(), 0..3);

    assert_eq!(list.move_by(-1, true), Some(5));
    assert_eq!(list.visible_range(), 3..6);
    assert_eq!(list.scroll_offset(), 3);

    assert_eq!(list.move_by(1, true), Some(0));
    assert_eq!(list.visible_range(), 0..3);

    assert_eq!(list.move_by(100, false), Some(5));
    assert_eq!(list.move_by(-100, false), Some(0));
  }

  #[test]
  fn page_home_end_and_resize_keep_invariants() {
    let mut list = ListSelection::new(12, 4);
    assert_eq!(list.page_down(), Some(4));
    assert_eq!(list.visible_range(), 1..5);
    assert_eq!(list.page_down(), Some(8));
    assert_eq!(list.visible_range(), 5..9);
    assert_eq!(list.page_up(), Some(4));
    assert_eq!(list.visible_range(), 4..8);
    assert_eq!(list.end(), Some(11));
    assert_eq!(list.visible_range(), 8..12);
    assert_eq!(list.home(), Some(0));
    assert_eq!(list.visible_range(), 0..4);

    // Shrinking item_count clamps selection and scroll offset.
    assert_eq!(list.select(10), Some(10));
    list.set_counts(3, 5);
    assert_eq!(list.selected(), Some(2));
    assert_eq!(list.scroll_offset(), 0);
    assert_eq!(list.visible_range(), 0..3);

    // Empty list resets cleanly.
    list.set_counts(0, 5);
    assert_eq!(list.selected(), None);
    assert_eq!(list.visible_range(), 0..0);
    assert_eq!(list.move_by(1, true), None);
    assert_eq!(list.page_down(), None);
    assert_eq!(list.page_up(), None);
    assert_eq!(list.end(), None);
  }
}
