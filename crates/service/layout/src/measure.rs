//! Physical terminal dimension queries.

use super::types::Size;

/// Query physical terminal dimensions, using the established fallback when the query fails.
pub fn get_terminal_size() -> Size {
  // Use the established fallback dimensions when the terminal size query is unavailable.

  let (width, height) = crossterm::terminal::size().unwrap_or((95, 24));
  Size { width, height }
}
