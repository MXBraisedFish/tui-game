//! Spatial metadata for retained visual layer slices.

use tg_core_geometry::{Rect, Size};
use tg_core_style::TextColor;
use tg_service_canvas::CanvasBuffer;

/// The physical backdrop beneath every visual layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundBase {
  /// Physical terminal dimensions in cells.
  pub size: Size,
  /// Fill color for uncovered cells.
  pub background: Option<TextColor>,
}

impl BackgroundBase {
  /// Create a backdrop with no fill color.
  pub fn new(width: u16, height: u16) -> Self {
    Self {
      size: Size { width, height },
      background: None,
    }
  }
}

/// Global visual stacking band.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum LayerBand {
  /// Application and session content.
  Session = 0,
  /// Persistent host chrome.
  HostChrome = 1,
  /// Priority overlays.
  Overlay = 2,
  /// System popups.
  SystemPopup = 3,
}

/// Identity of an isolated layer group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LayerGroupId(
  /// Numeric group identity.
  pub u64,
);

impl LayerGroupId {
  /// Default application session.
  pub const DEFAULT_SESSION: Self = Self(1);
  /// Host chrome group.
  pub const HOST_CHROME: Self = Self(2);
  /// Overlay group.
  pub const OVERLAY: Self = Self(3);
  /// System popup group.
  pub const SYSTEM_POPUP: Self = Self(4);
}

/// Identity of one visual layer slice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LayerId(
  /// Numeric layer identity.
  pub u64,
);

/// How a visible layer slice participates in pointer occlusion beneath it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LayerPointerPolicy {
  /// Follow visual opacity (`opaque == true` blocks lower layers; `false` passes through).
  #[default]
  Auto,
  /// Block pointers beneath this layer's clipped region even when visually transparent.
  Block,
  /// Do not block lower layers as a whole surface even when visually opaque.
  Passthrough,
}

/// Visual placement and clipping properties of one layer slice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerSpec {
  /// Owning layer group.
  pub group: LayerGroupId,
  /// Global visual stacking band.
  pub band: LayerBand,
  /// Ordering within the band.
  pub band_priority: u16,
  /// Ordering within the group and priority.
  pub layer_order: i32,
  /// Optional parent layer for clipping.
  pub parent: Option<LayerId>,
  /// Rectangle relative to the group viewport.
  pub rect: Rect,
  /// Backing buffer dimensions.
  pub content_size: Size,
  /// Backing-buffer horizontal source offset.
  pub source_x: u16,
  /// Backing-buffer vertical source offset.
  pub source_y: u16,
  /// Horizontal scroll offset.
  pub scroll_x: u16,
  /// Vertical scroll offset.
  pub scroll_y: u16,
  /// Whether the layer participates in composition.
  pub visible: bool,
  /// Whether unwritten cells cover lower layers.
  pub opaque: bool,
  /// Policy controlling whether this slice blocks pointers to lower layers.
  pub pointer_policy: LayerPointerPolicy,
  /// Fallback background color.
  pub background: Option<TextColor>,
}

impl LayerSpec {
  /// Create a visible layer whose backing size matches its rectangle.
  pub fn new(group: LayerGroupId, band: LayerBand, rect: Rect) -> Self {
    Self {
      group,
      band,
      band_priority: 0,
      layer_order: 0,
      parent: None,
      rect,
      content_size: Size {
        width: rect.width,
        height: rect.height,
      },
      source_x: 0,
      source_y: 0,
      scroll_x: 0,
      scroll_y: 0,
      visible: true,
      opaque: false,
      pointer_policy: LayerPointerPolicy::Auto,
      background: None,
    }
  }

  /// Return whether this layer slice blocks pointer events from reaching lower layers.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_geometry::Rect;
  /// use tg_service_layer::{LayerBand, LayerGroupId, LayerPointerPolicy, LayerSpec};
  ///
  /// let mut spec = LayerSpec::new(LayerGroupId::OVERLAY, LayerBand::Overlay, Rect::default());
  /// assert!(!spec.blocks_pointer());
  /// spec.opaque = true;
  /// assert!(spec.blocks_pointer());
  /// spec.pointer_policy = LayerPointerPolicy::Passthrough;
  /// assert!(!spec.blocks_pointer());
  /// spec.opaque = false;
  /// spec.pointer_policy = LayerPointerPolicy::Block;
  /// assert!(spec.blocks_pointer());
  /// ```
  pub const fn blocks_pointer(&self) -> bool {
    match self.pointer_policy {
      LayerPointerPolicy::Auto => self.opaque,
      LayerPointerPolicy::Block => true,
      LayerPointerPolicy::Passthrough => false,
    }
  }
}

/// A retained layer slice and its backing cell buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerSlice {
  /// Layer identity.
  pub id: LayerId,
  /// Visual placement properties.
  pub spec: LayerSpec,
  /// Stable insertion sequence.
  pub sequence: u64,
  /// Backing cell buffer.
  pub buffer: CanvasBuffer,
}

/// Resolved physical clipping and source geometry for a layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerGeometry {
  /// Visible physical clipping rectangle.
  pub physical_clip: Rect,
  /// Physical origin corresponding to logical content coordinate zero.
  pub content_origin: (i32, i32),
  /// Horizontal scroll offset.
  pub scroll_x: u16,
  /// Vertical scroll offset.
  pub scroll_y: u16,
  /// Horizontal source offset.
  pub source_x: u16,
  /// Vertical source offset.
  pub source_y: u16,
}

#[cfg(test)]
mod tests {
  use tg_core_geometry::Rect;

  use super::{LayerBand, LayerGroupId, LayerPointerPolicy, LayerSpec};

  #[test]
  fn pointer_policy_decouples_pointer_blocking_from_visual_opacity() {
    let mut spec = LayerSpec::new(
      LayerGroupId::OVERLAY,
      LayerBand::Overlay,
      Rect {
        x: 0,
        y: 0,
        width: 10,
        height: 4,
      },
    );
    assert_eq!(spec.pointer_policy, LayerPointerPolicy::Auto);
    assert!(!spec.blocks_pointer());

    spec.opaque = true;
    assert!(spec.blocks_pointer());

    spec.pointer_policy = LayerPointerPolicy::Passthrough;
    assert!(!spec.blocks_pointer());
    spec.opaque = false;
    assert!(!spec.blocks_pointer());

    spec.pointer_policy = LayerPointerPolicy::Block;
    assert!(spec.blocks_pointer());
    spec.opaque = true;
    assert!(spec.blocks_pointer());
  }
}
