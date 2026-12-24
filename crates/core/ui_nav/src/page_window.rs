use std::ops::Range;

/// Pure fixed-size pagination model computing page counts and item slice ranges.
///
/// `page_size` is always clamped to at least `1`.
///
/// # Examples
///
/// ```rust
/// use tg_core_ui_nav::PageWindow;
///
/// let mut pages = PageWindow::new(23, 10);
/// assert_eq!(pages.total_pages(), 3);
/// assert_eq!(pages.current_range(), 0..10);
/// assert_eq!(pages.jump_to_item(21), 2);
/// assert_eq!(pages.current_range(), 20..23);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageWindow {
  total_items: usize,
  page_size: usize,
  page_index: usize,
}

impl Default for PageWindow {
  fn default() -> Self {
    Self::new(0, 1)
  }
}

impl PageWindow {
  /// Create a page window for `total_items` with `page_size` items per page (clamped to `>= 1`).
  pub fn new(total_items: usize, page_size: usize) -> Self {
    Self {
      total_items,
      page_size: page_size.max(1),
      page_index: 0,
    }
  }

  /// Return the total number of items across all pages.
  pub fn total_items(&self) -> usize {
    self.total_items
  }

  /// Return the configured maximum number of items per page (always `>= 1`).
  pub fn page_size(&self) -> usize {
    self.page_size
  }

  /// Return the zero-based index of the current page.
  pub fn page_index(&self) -> usize {
    self.page_index
  }

  /// Return the total number of pages required to display all items (`0` when empty).
  pub fn total_pages(&self) -> usize {
    self.total_items.div_ceil(self.page_size)
  }

  /// Return the half-open item index range belonging to the current page.
  pub fn current_range(&self) -> Range<usize> {
    if self.total_items == 0 {
      return 0..0;
    }
    let start = self
      .page_index
      .saturating_mul(self.page_size)
      .min(self.total_items);
    let end = start.saturating_add(self.page_size).min(self.total_items);
    start..end
  }

  /// Advance to the next page (clamped at the last page) and return the resulting page index.
  pub fn next_page(&mut self) -> usize {
    let max_page = self.total_pages().saturating_sub(1);
    self.page_index = self.page_index.saturating_add(1).min(max_page);
    self.page_index
  }

  /// Move to the previous page (clamped at `0`) and return the resulting page index.
  pub fn prev_page(&mut self) -> usize {
    self.page_index = self.page_index.saturating_sub(1);
    self.page_index
  }

  /// Jump to `page` (clamped to valid pages) and return the resulting page index.
  pub fn jump_to_page(&mut self, page: usize) -> usize {
    let max_page = self.total_pages().saturating_sub(1);
    self.page_index = page.min(max_page);
    self.page_index
  }

  /// Jump to the page containing `item_index` (clamped to `0..total_items`) and return its index.
  pub fn jump_to_item(&mut self, item_index: usize) -> usize {
    if self.total_items == 0 {
      self.page_index = 0;
      return 0;
    }
    let clamped = item_index.min(self.total_items - 1);
    self.page_index = clamped / self.page_size;
    self.page_index
  }

  /// Update the total item count and clamp `page_index` into the new valid page range.
  pub fn set_total_items(&mut self, total_items: usize) {
    self.total_items = total_items;
    let max_page = self.total_pages().saturating_sub(1);
    self.page_index = self.page_index.min(max_page);
  }

  /// Update the page size (clamped to `>= 1`) and clamp `page_index` into the new valid range.
  pub fn set_page_size(&mut self, page_size: usize) {
    self.page_size = page_size.max(1);
    let max_page = self.total_pages().saturating_sub(1);
    self.page_index = self.page_index.min(max_page);
  }
}

#[cfg(test)]
mod tests {
  use super::PageWindow;

  #[test]
  fn handles_zero_page_size_empty_items_and_boundaries() {
    let mut pages = PageWindow::new(0, 0);
    assert_eq!(pages.page_size(), 1);
    assert_eq!(pages.total_pages(), 0);
    assert_eq!(pages.current_range(), 0..0);
    assert_eq!(pages.next_page(), 0);
    assert_eq!(pages.prev_page(), 0);
    assert_eq!(pages.jump_to_page(5), 0);
    assert_eq!(pages.jump_to_item(5), 0);

    pages.set_total_items(25);
    pages.set_page_size(10);
    assert_eq!(pages.total_pages(), 3);
    assert_eq!(pages.current_range(), 0..10);
    assert_eq!(pages.next_page(), 1);
    assert_eq!(pages.current_range(), 10..20);
    assert_eq!(pages.next_page(), 2);
    assert_eq!(pages.current_range(), 20..25);
    assert_eq!(pages.next_page(), 2);
    assert_eq!(pages.prev_page(), 1);
    assert_eq!(pages.jump_to_item(99), 2);
    assert_eq!(pages.jump_to_page(0), 0);

    pages.jump_to_page(2);
    pages.set_total_items(5);
    assert_eq!(pages.page_index(), 0);
    assert_eq!(pages.current_range(), 0..5);
  }
}
