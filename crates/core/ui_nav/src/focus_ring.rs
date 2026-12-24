/// Pure focus index model supporting wrapping and predicate-based skipping.
///
/// # Examples
///
/// ```rust
/// use tg_core_ui_nav::FocusRing;
///
/// let mut ring = FocusRing::new(4, true);
/// assert_eq!(ring.current(), Some(0));
/// // Skip disabled index 1.
/// assert_eq!(ring.next_matching(|idx| idx != 1), Some(2));
/// assert_eq!(ring.prev_matching(|idx| idx != 1), Some(0));
/// assert_eq!(ring.prev(), Some(3));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FocusRing {
  len: usize,
  current: Option<usize>,
  wrap: bool,
}

impl FocusRing {
  /// Create a focus ring of `len` slots with the given wrap behavior.
  ///
  /// Focus starts at `Some(0)` when `len > 0` and `None` when `len == 0`.
  pub fn new(len: usize, wrap: bool) -> Self {
    Self {
      len,
      current: (len > 0).then_some(0),
      wrap,
    }
  }

  /// Return the number of focusable slots.
  pub fn len(&self) -> usize {
    self.len
  }

  /// Return whether the ring contains zero slots.
  pub fn is_empty(&self) -> bool {
    self.len == 0
  }

  /// Return the currently focused index, if any.
  pub fn current(&self) -> Option<usize> {
    self.current
  }

  /// Return whether navigation wraps around the ring boundaries.
  pub fn wrap(&self) -> bool {
    self.wrap
  }

  /// Update whether navigation wraps around the ring boundaries.
  pub fn set_wrap(&mut self, wrap: bool) {
    self.wrap = wrap;
  }

  /// Clear the current focus without changing the slot count.
  pub fn clear_focus(&mut self) {
    self.current = None;
  }

  /// Resize the focus ring and return the resulting focused index.
  ///
  /// When `len == 0`, focus becomes `None`. When `len > 0`, an existing index is clamped
  /// to `len - 1`, and an unfocused ring focuses index `0`.
  pub fn set_len(&mut self, len: usize) -> Option<usize> {
    self.len = len;
    if len == 0 {
      self.current = None;
    } else {
      self.current = Some(self.current.map_or(0, |index| index.min(len - 1)));
    }
    self.current
  }

  /// Focus `index` directly if it lies within `0..len`.
  ///
  /// Return `None` and leave focus unchanged when `index >= len`.
  pub fn focus(&mut self, index: usize) -> Option<usize> {
    if index < self.len {
      self.current = Some(index);
      Some(index)
    } else {
      None
    }
  }

  /// Move focus to the next slot and return the resulting index.
  #[allow(clippy::should_implement_trait)]
  pub fn next(&mut self) -> Option<usize> {
    if self.len == 0 {
      return None;
    }
    let next = match self.current {
      None => 0,
      Some(index) if index + 1 < self.len => index + 1,
      Some(_) if self.wrap => 0,
      Some(_) => self.len - 1,
    };
    self.current = Some(next);
    Some(next)
  }

  /// Move focus to the previous slot and return the resulting index.
  pub fn prev(&mut self) -> Option<usize> {
    if self.len == 0 {
      return None;
    }
    let prev = match self.current {
      None => self.len - 1,
      Some(index) if index > 0 => index - 1,
      Some(_) if self.wrap => self.len - 1,
      Some(_) => 0,
    };
    self.current = Some(prev);
    Some(prev)
  }

  /// Move focus forward to the first slot satisfying `predicate`.
  ///
  /// Return `None` and leave focus unchanged if no candidate matches.
  pub fn next_matching(&mut self, mut predicate: impl FnMut(usize) -> bool) -> Option<usize> {
    if self.len == 0 {
      return None;
    }
    let found = match self.current {
      None => (0..self.len).find(|&idx| predicate(idx)),
      Some(current) if self.wrap => (1..=self.len)
        .map(|step| (current + step) % self.len)
        .find(|&idx| predicate(idx)),
      Some(current) => ((current + 1)..self.len).find(|&idx| predicate(idx)),
    };
    if let Some(index) = found {
      self.current = Some(index);
    }
    found
  }

  /// Move focus backward to the first slot satisfying `predicate`.
  ///
  /// Return `None` and leave focus unchanged if no candidate matches.
  pub fn prev_matching(&mut self, mut predicate: impl FnMut(usize) -> bool) -> Option<usize> {
    if self.len == 0 {
      return None;
    }
    let found = match self.current {
      None => (0..self.len).rev().find(|&idx| predicate(idx)),
      Some(current) if self.wrap => (1..=self.len)
        .map(|step| (current + self.len - (step % self.len)) % self.len)
        .find(|&idx| predicate(idx)),
      Some(current) => (0..current).rev().find(|&idx| predicate(idx)),
    };
    if let Some(index) = found {
      self.current = Some(index);
    }
    found
  }
}

#[cfg(test)]
mod tests {
  use super::FocusRing;

  #[test]
  fn wraps_and_clamps_according_to_wrap_flag() {
    let mut wrapped = FocusRing::new(3, true);
    assert_eq!(wrapped.current(), Some(0));
    assert_eq!(wrapped.prev(), Some(2));
    assert_eq!(wrapped.next(), Some(0));

    let mut clamped = FocusRing::new(3, false);
    assert_eq!(clamped.prev(), Some(0));
    assert_eq!(clamped.focus(2), Some(2));
    assert_eq!(clamped.next(), Some(2));
    assert_eq!(clamped.focus(3), None);
    assert_eq!(clamped.current(), Some(2));
  }

  #[test]
  fn matching_navigation_handles_wrap_nowrap_and_empty_matches() {
    let mut ring = FocusRing::new(5, false);
    assert_eq!(ring.next_matching(|i| i == 3), Some(3));
    assert_eq!(ring.next_matching(|i| i == 1), None);
    assert_eq!(ring.current(), Some(3));
    assert_eq!(ring.prev_matching(|i| i == 1), Some(1));
    assert_eq!(ring.prev_matching(|_| false), None);
    assert_eq!(ring.current(), Some(1));

    ring.set_wrap(true);
    assert_eq!(ring.next_matching(|i| i == 0), Some(0));
    assert_eq!(ring.prev_matching(|i| i == 4), Some(4));
    assert_eq!(ring.next_matching(|i| i == 4), Some(4));
    assert_eq!(ring.next_matching(|_| false), None);

    ring.clear_focus();
    assert_eq!(ring.next_matching(|i| i >= 2), Some(2));
    ring.clear_focus();
    assert_eq!(ring.prev_matching(|i| i <= 3), Some(3));
  }

  #[test]
  fn set_len_handles_empty_growth_and_shrinking() {
    let mut ring = FocusRing::new(0, true);
    assert!(ring.is_empty());
    assert_eq!(ring.next(), None);
    assert_eq!(ring.prev(), None);
    assert_eq!(ring.set_len(4), Some(0));
    assert_eq!(ring.focus(3), Some(3));
    assert_eq!(ring.set_len(2), Some(1));
    assert_eq!(ring.set_len(0), None);
  }
}
