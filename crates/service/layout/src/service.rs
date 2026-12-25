//! Service support for the layout service.

use std::collections::HashMap;

mod regions;
pub use regions::{
  DockNode, FloatingBase, FloatingPlacement, FloatingRegionSpec, RegionChange, RegionSize,
  SplitAxis,
};

use tg_core_unicode::TextDirection;

use super::position;
use super::types::{Position, Rect, Size};

/// Identifier for an independently positioned logical viewport within the physical terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ViewportId(pub u64);

/// The public entry point for layout operations.
pub struct LayoutService {
  physical: Size,
  viewport_request: Option<Rect>,
  viewport: Rect,
  group_requests: HashMap<ViewportId, Rect>,
  group_viewports: HashMap<ViewportId, Rect>,
  regions: regions::Regions,
}

impl Default for LayoutService {
  fn default() -> Self {
    Self::new()
  }
}

impl LayoutService {
  /// Create a 95-column by 24-row layout without querying a terminal.
  pub fn new() -> Self {
    Self::with_physical_size(Size {
      width: 95,
      height: 24,
    })
  }

  /// Create a layout service with an explicitly supplied physical size.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_geometry::Size;
  /// use tg_service_layout::LayoutService;
  /// let layout = LayoutService::with_physical_size(Size { width: 120, height: 36 });
  /// assert_eq!(layout.physical_size(), Size { width: 120, height: 36 });
  /// ```
  pub fn with_physical_size(physical: Size) -> Self {
    Self {
      physical,
      viewport_request: None,
      viewport: Rect {
        x: 0,
        y: 0,
        width: physical.width,
        height: physical.height,
      },
      group_requests: HashMap::new(),
      group_viewports: HashMap::new(),
      regions: regions::Regions::default(),
    }
  }

  /// Return the current physical size.
  pub fn physical_size(&self) -> Size {
    self.physical
  }

  /// Return the current physical width.
  pub fn physical_width(&self) -> u16 {
    self.physical.width
  }

  /// Return the current physical height.
  pub fn physical_height(&self) -> u16 {
    self.physical.height
  }

  /// Return the current developer size.
  pub fn developer_size(&self) -> Size {
    Size {
      width: self.viewport.width,
      height: self.viewport.height,
    }
  }

  /// Return the current developer width.
  pub fn developer_width(&self) -> u16 {
    self.viewport.width
  }

  /// Return the current developer height.
  pub fn developer_height(&self) -> u16 {
    self.viewport.height
  }

  /// Return the resolved developer viewport clipped to physical terminal bounds.
  pub fn developer_viewport_rect(&self) -> Rect {
    self.viewport
  }

  /// Update the physical terminal dimensions used by subsequent layout resolution.
  pub fn resize_physical(&mut self, width: u16, height: u16) {
    self.physical = Size { width, height };
    self.resolve_viewport();
    self.recompute_regions();
  }

  /// Apply the requested developer viewport within the physical terminal.
  pub fn set_developer_viewport(&mut self, rect: Rect) {
    self.viewport_request = Some(rect);
    self.resolve_viewport();
  }

  /// Register or update a clipped viewport for an independent session or window group.
  /// Return the resolved rectangle without modifying an ID owned by a dynamic region.
  pub fn set_group_viewport(&mut self, id: ViewportId, rect: Rect) -> Rect {
    if self.regions.resolved_ids.contains(&id) {
      return self.group_viewport_rect(id);
    }
    self.group_requests.insert(id, rect);
    let clipped = self.clip_to_physical(rect);
    self.group_viewports.insert(id, clipped);
    self.recompute_regions();
    clipped
  }

  /// Remove a manually registered group viewport.
  pub fn remove_group_viewport(&mut self, id: ViewportId) -> bool {
    if self.group_requests.remove(&id).is_none() {
      return false;
    }
    self.group_viewports.remove(&id);
    self.recompute_regions();
    true
  }

  /// Return the clipped viewport for `id`, falling back to the full physical terminal bounds.
  pub fn group_viewport_rect(&self, id: ViewportId) -> Rect {
    self.group_viewports.get(&id).copied().unwrap_or(Rect {
      x: 0,
      y: 0,
      width: self.physical.width,
      height: self.physical.height,
    })
  }

  /// Return the size of the resolved viewport for `id`.
  pub fn group_viewport_size(&self, id: ViewportId) -> Size {
    let rect = self.group_viewport_rect(id);
    Size {
      width: rect.width,
      height: rect.height,
    }
  }

  /// Resolve a symbolic horizontal position within an explicit container size.
  ///
  /// # Arguments
  ///
  /// * `bounds` - The target viewport size in terminal cells.
  /// * `x_anchor` - The horizontal anchor keyword.
  /// * `content_width` - The content width in terminal columns.
  /// * `offset_x` - The horizontal anchor offset.
  pub fn resolve_x_in(bounds: Size, x_anchor: &str, content_width: u16, offset_x: u16) -> u16 {
    position::resolve_x(bounds, x_anchor, content_width, offset_x)
  }

  /// Resolve a symbolic horizontal position within an explicit container size for `direction`.
  ///
  /// # Arguments
  ///
  /// * `bounds` - The target viewport size in terminal cells.
  /// * `x_anchor` - The horizontal anchor keyword.
  /// * `content_width` - The content width in terminal columns.
  /// * `offset_x` - The horizontal inset from the resolved anchor edge.
  /// * `direction` - The writing direction used to resolve logical anchors.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_geometry::Size;
  /// use tg_service_layout::{LayoutService, TextDirection};
  ///
  /// let bounds = Size { width: 20, height: 5 };
  /// assert_eq!(
  ///   LayoutService::resolve_x_in_direction(bounds, LayoutService::ALIGN_START, 4, 1, TextDirection::Ltr),
  ///   1
  /// );
  /// assert_eq!(
  ///   LayoutService::resolve_x_in_direction(bounds, LayoutService::ALIGN_START, 4, 1, TextDirection::Rtl),
  ///   15
  /// );
  /// ```
  pub fn resolve_x_in_direction(
    bounds: Size,
    x_anchor: &str,
    content_width: u16,
    offset_x: u16,
    direction: TextDirection,
  ) -> u16 {
    position::resolve_x_for_direction(bounds, x_anchor, content_width, offset_x, direction)
  }

  /// Resolve a symbolic vertical position within an explicit container size.
  ///
  /// # Arguments
  ///
  /// * `bounds` - The target viewport size in terminal cells.
  /// * `y_anchor` - The vertical anchor keyword.
  /// * `content_height` - The content height in terminal rows.
  /// * `offset_y` - The vertical anchor offset.
  pub fn resolve_y_in(bounds: Size, y_anchor: &str, content_height: u16, offset_y: u16) -> u16 {
    position::resolve_y(bounds, y_anchor, content_height, offset_y)
  }

  /// Resolve a rectangular anchor position within an explicit container size.
  ///
  /// # Arguments
  ///
  /// * `bounds` - The target viewport size in terminal cells.
  /// * `x_anchor` - The horizontal anchor keyword.
  /// * `y_anchor` - The vertical anchor keyword.
  /// * `content_width` - The content width in terminal columns.
  /// * `content_height` - The content height in terminal rows.
  /// * `offset_x` - The horizontal anchor offset.
  /// * `offset_y` - The vertical anchor offset.
  #[allow(clippy::too_many_arguments)]
  pub fn resolve_rect_in(
    bounds: Size,
    x_anchor: &str,
    y_anchor: &str,
    content_width: u16,
    content_height: u16,
    offset_x: u16,
    offset_y: u16,
  ) -> Position {
    position::resolve_rect(
      bounds,
      x_anchor,
      y_anchor,
      content_width,
      content_height,
      offset_x,
      offset_y,
    )
  }

  /// Restore the developer viewport to the full physical terminal.
  #[cfg(test)]
  pub(crate) fn reset_developer_viewport(&mut self) {
    self.viewport_request = None;
    self.resolve_viewport();
  }

  /// Resolve a symbolic horizontal position within the available terminal columns.
  ///
  /// # Arguments
  ///
  /// * `x_anchor` - The x anchor.
  /// * `content_width` - The content width in terminal columns.
  /// * `offset_x` - The offset x.
  pub fn resolve_x(&self, x_anchor: &str, content_width: u16, offset_x: u16) -> u16 {
    position::resolve_x(self.developer_size(), x_anchor, content_width, offset_x)
  }

  /// Resolve a symbolic horizontal position within the developer viewport for `direction`.
  ///
  /// # Arguments
  ///
  /// * `x_anchor` - The horizontal anchor keyword.
  /// * `content_width` - The content width in terminal columns.
  /// * `offset_x` - The horizontal inset from the resolved anchor edge.
  /// * `direction` - The writing direction used to resolve logical anchors.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_geometry::Size;
  /// use tg_service_layout::{LayoutService, TextDirection};
  ///
  /// let layout = LayoutService::with_physical_size(Size { width: 30, height: 10 });
  /// assert_eq!(
  ///   layout.resolve_x_with_direction(LayoutService::ALIGN_END, 6, 2, TextDirection::Ltr),
  ///   22
  /// );
  /// assert_eq!(
  ///   layout.resolve_x_with_direction(LayoutService::ALIGN_END, 6, 2, TextDirection::Rtl),
  ///   2
  /// );
  /// ```
  pub fn resolve_x_with_direction(
    &self,
    x_anchor: &str,
    content_width: u16,
    offset_x: u16,
    direction: TextDirection,
  ) -> u16 {
    position::resolve_x_for_direction(
      self.developer_size(),
      x_anchor,
      content_width,
      offset_x,
      direction,
    )
  }

  /// Resolve a horizontal position relative to the base/developer viewport.
  ///
  /// # Arguments
  ///
  /// * `x_anchor` - The x anchor.
  /// * `content_width` - The content width in terminal columns.
  /// * `offset_x` - The offset x.
  pub fn resolve_base_x(&self, x_anchor: &str, content_width: u16, offset_x: u16) -> u16 {
    self.resolve_x(x_anchor, content_width, offset_x)
  }

  /// Resolve a symbolic vertical position within the available terminal rows.
  ///
  /// # Arguments
  ///
  /// * `y_anchor` - The y anchor.
  /// * `content_height` - The content height in terminal rows.
  /// * `offset_y` - The offset y.
  pub fn resolve_y(&self, y_anchor: &str, content_height: u16, offset_y: u16) -> u16 {
    position::resolve_y(self.developer_size(), y_anchor, content_height, offset_y)
  }

  /// Resolve a vertical position relative to the base/developer viewport.
  ///
  /// # Arguments
  ///
  /// * `y_anchor` - The y anchor.
  /// * `content_height` - The content height in terminal rows.
  /// * `offset_y` - The offset y.
  pub fn resolve_base_y(&self, y_anchor: &str, content_height: u16, offset_y: u16) -> u16 {
    self.resolve_y(y_anchor, content_height, offset_y)
  }

  /// Resolve a rectangular request against its coordinate space and available bounds.
  ///
  /// # Arguments
  ///
  /// * `x_anchor` - The x anchor.
  /// * `y_anchor` - The y anchor.
  /// * `content_width` - The content width in terminal columns.
  /// * `content_height` - The content height in terminal rows.
  /// * `offset_x` - The offset x.
  /// * `offset_y` - The offset y.
  pub fn resolve_rect(
    &self,
    x_anchor: &str,
    y_anchor: &str,
    content_width: u16,
    content_height: u16,
    offset_x: u16,
    offset_y: u16,
  ) -> Position {
    position::resolve_rect(
      self.developer_size(),
      x_anchor,
      y_anchor,
      content_width,
      content_height,
      offset_x,
      offset_y,
    )
  }

  /// Resolve a rectangle relative to the base/developer viewport.
  ///
  /// # Arguments
  ///
  /// * `x_anchor` - The x anchor.
  /// * `y_anchor` - The y anchor.
  /// * `content_width` - The content width in terminal columns.
  /// * `content_height` - The content height in terminal rows.
  /// * `offset_x` - The offset x.
  /// * `offset_y` - The offset y.
  pub fn resolve_base_rect(
    &self,
    x_anchor: &str,
    y_anchor: &str,
    content_width: u16,
    content_height: u16,
    offset_x: u16,
    offset_y: u16,
  ) -> Position {
    self.resolve_rect(
      x_anchor,
      y_anchor,
      content_width,
      content_height,
      offset_x,
      offset_y,
    )
  }

  /// Resolve a horizontal position relative to the physical terminal.
  ///
  /// # Arguments
  ///
  /// * `x_anchor` - The x anchor.
  /// * `content_width` - The content width in terminal columns.
  /// * `offset_x` - The offset x.
  pub fn resolve_host_x(&self, x_anchor: &str, content_width: u16, offset_x: u16) -> u16 {
    position::resolve_x(self.physical, x_anchor, content_width, offset_x)
  }

  fn clip_to_physical(&self, requested: Rect) -> Rect {
    Rect {
      x: requested.x.min(self.physical.width),
      y: requested.y.min(self.physical.height),
      width: requested
        .width
        .min(self.physical.width.saturating_sub(requested.x)),
      height: requested
        .height
        .min(self.physical.height.saturating_sub(requested.y)),
    }
  }

  fn resolve_viewport(&mut self) {
    let requested = self.viewport_request.unwrap_or(Rect {
      x: 0,
      y: 0,
      width: self.physical.width,
      height: self.physical.height,
    });
    self.viewport = self.clip_to_physical(requested);
    let physical = self.physical;
    for (id, request) in &self.group_requests {
      let clipped = Rect {
        x: request.x.min(physical.width),
        y: request.y.min(physical.height),
        width: request.width.min(physical.width.saturating_sub(request.x)),
        height: request
          .height
          .min(physical.height.saturating_sub(request.y)),
      };
      self.group_viewports.insert(*id, clipped);
    }
  }

  /// The align left used by this module.
  pub const ALIGN_LEFT: &'static str = position::ALIGN_LEFT;
  /// The align center used by this module.
  pub const ALIGN_CENTER: &'static str = position::ALIGN_CENTER;
  /// The align right used by this module.
  pub const ALIGN_RIGHT: &'static str = position::ALIGN_RIGHT;
  /// Logical horizontal start anchor (`left` in LTR, `right` in RTL).
  pub const ALIGN_START: &'static str = position::ALIGN_START;
  /// Logical horizontal end anchor (`right` in LTR, `left` in RTL).
  pub const ALIGN_END: &'static str = position::ALIGN_END;
  /// The align top used by this module.
  pub const ALIGN_TOP: &'static str = position::ALIGN_TOP;
  /// The align middle used by this module.
  pub const ALIGN_MIDDLE: &'static str = position::ALIGN_MIDDLE;
  /// The align bottom used by this module.
  pub const ALIGN_BOTTOM: &'static str = position::ALIGN_BOTTOM;
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn initial_viewport_uses_the_supplied_or_default_dimensions() {
    let default = LayoutService::default();
    assert_eq!(
      default.physical_size(),
      Size {
        width: 95,
        height: 24
      }
    );
    assert_eq!(default.developer_size(), default.physical_size());
    let size = Size {
      width: 132,
      height: 48,
    };
    let injected = LayoutService::with_physical_size(size);
    assert_eq!(injected.physical_size(), size);
    assert_eq!(injected.developer_size(), size);
  }

  #[test]
  fn viewport_clips_resizes_and_resets() {
    let mut layout = LayoutService::new();
    layout.resize_physical(100, 40);
    assert_eq!(layout.physical_width(), 100);
    assert_eq!(layout.physical_height(), 40);
    assert_eq!(
      layout.developer_size(),
      Size {
        width: 100,
        height: 40
      }
    );
    layout.set_developer_viewport(Rect {
      x: 80,
      y: 30,
      width: 50,
      height: 20,
    });
    assert_eq!(
      layout.developer_viewport_rect(),
      Rect {
        x: 80,
        y: 30,
        width: 20,
        height: 10
      }
    );
    assert_eq!(layout.developer_width(), 20);
    assert_eq!(layout.developer_height(), 10);
    layout.resize_physical(90, 35);
    assert_eq!(
      layout.developer_viewport_rect(),
      Rect {
        x: 80,
        y: 30,
        width: 10,
        height: 5
      }
    );
    layout.reset_developer_viewport();
    assert_eq!(
      layout.developer_viewport_rect(),
      Rect {
        x: 0,
        y: 0,
        width: 90,
        height: 35
      }
    );
  }

  #[test]
  fn base_layout_aliases_match_developer_layout() {
    let mut layout = LayoutService::new();
    layout.resize_physical(100, 40);

    assert_eq!(
      layout.resolve_base_x(LayoutService::ALIGN_CENTER, 20, 0),
      layout.resolve_x(LayoutService::ALIGN_CENTER, 20, 0)
    );
    assert_eq!(
      layout.resolve_base_y(LayoutService::ALIGN_MIDDLE, 10, 0),
      layout.resolve_y(LayoutService::ALIGN_MIDDLE, 10, 0)
    );
    assert_eq!(
      layout.resolve_base_rect(
        LayoutService::ALIGN_CENTER,
        LayoutService::ALIGN_MIDDLE,
        20,
        10,
        0,
        0,
      ),
      layout.resolve_rect(
        LayoutService::ALIGN_CENTER,
        LayoutService::ALIGN_MIDDLE,
        20,
        10,
        0,
        0,
      )
    );
  }

  #[test]
  fn independent_group_viewports_clip_and_resolve_without_interference() {
    let mut layout = LayoutService::new();
    layout.resize_physical(100, 40);
    let left = ViewportId(1);
    let right = ViewportId(2);

    assert_eq!(
      layout.set_group_viewport(
        left,
        Rect {
          x: 0,
          y: 1,
          width: 50,
          height: 39,
        },
      ),
      Rect {
        x: 0,
        y: 1,
        width: 50,
        height: 39,
      }
    );
    assert_eq!(
      layout.set_group_viewport(
        right,
        Rect {
          x: 50,
          y: 1,
          width: 80,
          height: 50,
        },
      ),
      Rect {
        x: 50,
        y: 1,
        width: 50,
        height: 39,
      }
    );

    assert_eq!(
      LayoutService::resolve_x_in(
        layout.group_viewport_size(left),
        LayoutService::ALIGN_CENTER,
        10,
        0
      ),
      20
    );
    layout.resize_physical(80, 20);
    assert_eq!(
      layout.group_viewport_rect(right),
      Rect {
        x: 50,
        y: 1,
        width: 30,
        height: 19,
      }
    );
    assert!(layout.remove_group_viewport(left));
    assert_eq!(
      layout.group_viewport_rect(left),
      Rect {
        x: 0,
        y: 0,
        width: 80,
        height: 20,
      }
    );
  }

  #[test]
  fn directional_horizontal_anchors_mirror_logical_and_preserve_physical_edges() {
    let bounds = Size {
      width: 20,
      height: 10,
    };
    assert_eq!(
      position::resolve_x_for_direction(
        bounds,
        LayoutService::ALIGN_START,
        4,
        1,
        TextDirection::Ltr
      ),
      1
    );
    assert_eq!(
      position::resolve_x_for_direction(
        bounds,
        LayoutService::ALIGN_START,
        4,
        1,
        TextDirection::Rtl
      ),
      15
    );
    assert_eq!(
      position::resolve_x_for_direction(bounds, LayoutService::ALIGN_END, 4, 1, TextDirection::Ltr),
      15
    );
    assert_eq!(
      position::resolve_x_for_direction(bounds, LayoutService::ALIGN_END, 4, 1, TextDirection::Rtl),
      1
    );
    assert_eq!(
      LayoutService::resolve_x_in_direction(
        bounds,
        LayoutService::ALIGN_LEFT,
        4,
        1,
        TextDirection::Rtl
      ),
      1
    );
    assert_eq!(
      LayoutService::resolve_x_in_direction(
        bounds,
        LayoutService::ALIGN_RIGHT,
        4,
        1,
        TextDirection::Rtl
      ),
      15
    );
    assert_eq!(
      LayoutService::resolve_x_in_direction(
        bounds,
        LayoutService::ALIGN_CENTER,
        4,
        1,
        TextDirection::Rtl
      ),
      9
    );

    let layout = LayoutService::with_physical_size(bounds);
    assert_eq!(layout.resolve_x(LayoutService::ALIGN_START, 4, 1), 1);
    assert_eq!(layout.resolve_x(LayoutService::ALIGN_END, 4, 1), 15);
    assert_eq!(
      layout.resolve_x_with_direction(LayoutService::ALIGN_START, 4, 1, TextDirection::Rtl),
      15
    );
    assert_eq!(
      layout.resolve_x_with_direction(LayoutService::ALIGN_END, 4, 1, TextDirection::Rtl),
      1
    );
  }
}
