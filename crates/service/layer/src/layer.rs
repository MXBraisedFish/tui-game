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
      background: None,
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
