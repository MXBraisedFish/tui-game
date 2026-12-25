//! Resolution of symbolic positions against available terminal-cell bounds.

use tg_core_unicode::TextDirection;

use super::types::{Position, Size};

/// The align left used by this module.
pub const ALIGN_LEFT: &str = "left";

/// The align center used by this module.
pub const ALIGN_CENTER: &str = "center";

/// The align right used by this module.
pub const ALIGN_RIGHT: &str = "right";

/// Logical horizontal start anchor (`left` in LTR, `right` in RTL).
pub const ALIGN_START: &str = "start";

/// Logical horizontal end anchor (`right` in LTR, `left` in RTL).
pub const ALIGN_END: &str = "end";

/// The align top used by this module.
pub const ALIGN_TOP: &str = "top";

/// The align middle used by this module.
pub const ALIGN_MIDDLE: &str = "middle";

/// The align bottom used by this module.
pub const ALIGN_BOTTOM: &str = "bottom";

/// Resolve a symbolic horizontal position within the available terminal columns.
///
/// Logical anchors ([`ALIGN_START`], [`ALIGN_END`]) default to [`TextDirection::Ltr`].
///
/// # Arguments
///
/// * `size` - The size.
/// * `x_anchor` - The x anchor.
/// * `content_width` - The content width in terminal columns.
/// * `offset_x` - The offset x.
pub fn resolve_x(size: Size, x_anchor: &str, content_width: u16, offset_x: u16) -> u16 {
  resolve_x_for_direction(size, x_anchor, content_width, offset_x, TextDirection::Ltr)
}

/// Resolve a symbolic horizontal position within the available terminal columns for `direction`.
///
/// Logical anchors ([`ALIGN_START`], [`ALIGN_END`]) mirror between left and right under
/// [`TextDirection::Rtl`], whereas physical anchors ([`ALIGN_LEFT`], [`ALIGN_CENTER`],
/// [`ALIGN_RIGHT`]) keep fixed physical edges.
///
/// # Arguments
///
/// * `size` - The available container size in terminal cells.
/// * `x_anchor` - The horizontal anchor keyword.
/// * `content_width` - The content width in terminal columns.
/// * `offset_x` - The horizontal inset from the resolved anchor edge.
/// * `direction` - The writing direction used to resolve logical anchors.
pub fn resolve_x_for_direction(
  size: Size,
  x_anchor: &str,
  content_width: u16,
  offset_x: u16,
  direction: TextDirection,
) -> u16 {
  let resolved_anchor = match (x_anchor, direction) {
    (ALIGN_START, TextDirection::Ltr) | (ALIGN_END, TextDirection::Rtl) => ALIGN_LEFT,
    (ALIGN_START, TextDirection::Rtl) | (ALIGN_END, TextDirection::Ltr) => ALIGN_RIGHT,
    (other, _) => other,
  };
  let term_w = size.width;
  match resolved_anchor {
    ALIGN_LEFT => offset_x,
    ALIGN_CENTER => (term_w.saturating_sub(content_width) / 2).saturating_add(offset_x),
    ALIGN_RIGHT => term_w
      .saturating_sub(content_width)
      .saturating_sub(offset_x),
    _ => offset_x,
  }
}

/// Resolve a symbolic vertical position within the available terminal rows.
///
/// # Arguments
///
/// * `size` - The size.
/// * `y_anchor` - The y anchor.
/// * `content_height` - The content height in terminal rows.
/// * `offset_y` - The offset y.
pub fn resolve_y(size: Size, y_anchor: &str, content_height: u16, offset_y: u16) -> u16 {
  let term_h = size.height;
  match y_anchor {
    ALIGN_TOP => offset_y,
    ALIGN_MIDDLE => (term_h.saturating_sub(content_height) / 2).saturating_add(offset_y),
    ALIGN_BOTTOM => term_h
      .saturating_sub(content_height)
      .saturating_sub(offset_y),
    _ => offset_y,
  }
}

/// Resolve a rectangular request against its coordinate space and available bounds.
///
/// # Arguments
///
/// * `size` - The size.
/// * `x_anchor` - The x anchor.
/// * `y_anchor` - The y anchor.
/// * `content_width` - The content width in terminal columns.
/// * `content_height` - The content height in terminal rows.
/// * `offset_x` - The offset x.
/// * `offset_y` - The offset y.
pub fn resolve_rect(
  size: Size,
  x_anchor: &str,
  y_anchor: &str,
  content_width: u16,
  content_height: u16,
  offset_x: u16,
  offset_y: u16,
) -> Position {
  Position {
    x: resolve_x(size, x_anchor, content_width, offset_x),
    y: resolve_y(size, y_anchor, content_height, offset_y),
  }
}
