//! Non-drawable background base and unified layer-slice types for multi-band composition.

use tg_core_geometry::{Rect, Size};
use tg_core_style::TextColor;

use crate::buffer::CanvasBuffer;

/// The non-drawable physical backdrop beneath every composed layer slice.
///
/// # Fields
///
/// * `size` - The physical terminal dimensions in cells.
/// * `background` - Optional default background color filling uncovered terminal cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundBase {
  /// The physical terminal dimensions in cells.
  pub size: Size,
  /// Optional default background color filling uncovered terminal cells.
  pub background: Option<TextColor>,
}

impl BackgroundBase {
  /// Create a non-drawable physical background base with no explicit fill color.
  pub fn new(width: u16, height: u16) -> Self {
    Self {
      size: Size { width, height },
      background: None,
    }
  }
}

/// Host-authoritative global compositing band ordered strictly from bottom to top.
///
/// Higher bands always preempt lower bands regardless of insertion order or per-session
/// layer order values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum LayerBand {
  /// Application and session windows (host pages, Lua games, and their child slices).
  Session = 0,
  /// Persistent host chrome rendered above session content (for example, the top toolbar).
  HostChrome = 1,
  /// Priority-stacked overlays preempting sessions and chrome.
  Overlay = 2,
  /// Highest-priority preemptive system notifications and popups.
  SystemPopup = 3,
}

/// Identity of an isolated session, window, or host layer group.
///
/// # Fields
///
/// * `0` - The wrapped group identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LayerGroupId(
  /// The wrapped group identifier.
  pub u64,
);

impl LayerGroupId {
  /// Default session group for the primary active application or Lua session.
  pub const DEFAULT_SESSION: Self = Self(1);
  /// Reserved group for persistent host chrome layers.
  pub const HOST_CHROME: Self = Self(2);
  /// Reserved group for priority-stacked overlays.
  pub const OVERLAY: Self = Self(3);
  /// Reserved group for top-level preemptive system popups.
  pub const SYSTEM_POPUP: Self = Self(4);
}

/// Globally unique identity of one drawable layer slice inside [`crate::CanvasService`].
///
/// # Fields
///
/// * `0` - The wrapped layer identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LayerId(
  /// The wrapped layer identifier.
  pub u64,
);

/// Configuration describing one unified layer slice for layout, clipping, and composition.
///
/// # Fields
///
/// * `group` - The owning session or host group whose viewport anchors this layer.
/// * `band` - The global host compositing band governing cross-system preemption.
/// * `band_priority` - Priority within `band` (higher values render above lower values).
/// * `layer_order` - Ordering within the same group and priority.
/// * `parent` - Optional parent layer whose clipped region constrains this layer.
/// * `rect` - The layer's visible rectangle relative to its owning group's viewport.
/// * `content_size` - The backing buffer dimensions (may exceed `rect` for scrollable content).
/// * `source_x` - Logical X offset clipped off the left edge of the backing buffer.
/// * `source_y` - Logical Y offset clipped off the top edge of the backing buffer.
/// * `scroll_x` - Horizontal scroll offset sampled from the backing buffer during composition.
/// * `scroll_y` - Vertical scroll offset sampled from the backing buffer during composition.
/// * `visible` - Whether this layer participates in composition and pointer routing.
/// * `opaque` - Whether unwritten cells cover lower layers instead of letting them show through.
/// * `background` - Optional fallback background color for cells without an explicit background.
/// * `event_passthrough` - Whether unwritten/unhandled pointer positions pass through to lower layers.
/// * `hit_rank` - Interaction ordering rank inherited by controls drawn on this layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerSpec {
  /// The owning session or host group whose viewport anchors this layer.
  pub group: LayerGroupId,
  /// The global host compositing band governing cross-system preemption.
  pub band: LayerBand,
  /// Priority within `band` (higher values render above lower values).
  pub band_priority: u16,
  /// Ordering within the same group and priority.
  pub layer_order: i32,
  /// Optional parent layer whose clipped region constrains this layer.
  pub parent: Option<LayerId>,
  /// The layer's visible rectangle relative to its owning group's viewport.
  pub rect: Rect,
  /// The backing buffer dimensions (may exceed `rect` for scrollable content).
  pub content_size: Size,
  /// Logical X offset clipped off the left edge of the backing buffer.
  pub source_x: u16,
  /// Logical Y offset clipped off the top edge of the backing buffer.
  pub source_y: u16,
  /// Horizontal scroll offset sampled from the backing buffer during composition.
  pub scroll_x: u16,
  /// Vertical scroll offset sampled from the backing buffer during composition.
  pub scroll_y: u16,
  /// Whether this layer participates in composition and pointer routing.
  pub visible: bool,
  /// Whether unwritten cells cover lower layers instead of letting them show through.
  pub opaque: bool,
  /// Optional fallback background color for cells without an explicit background.
  pub background: Option<TextColor>,
  /// Whether unwritten/unhandled pointer positions pass through to lower layers.
  pub event_passthrough: bool,
  /// Interaction ordering rank inherited by controls drawn on this layer.
  pub hit_rank: usize,
}

impl LayerSpec {
  /// Create a visible layer specification with content dimensions matching `rect`.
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
      event_passthrough: false,
      hit_rank: 0,
    }
  }
}

/// One retained drawable layer slice and its backing terminal-cell buffer.
///
/// # Fields
///
/// * `id` - Globally unique layer identity.
/// * `spec` - Current placement, band, visibility, clipping, and scroll configuration.
/// * `sequence` - Deterministic tie-breaking insertion sequence.
/// * `buffer` - Backing terminal-cell buffer for this layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerSlice {
  /// Globally unique layer identity.
  pub id: LayerId,
  /// Current placement, band, visibility, clipping, and scroll configuration.
  pub spec: LayerSpec,
  /// Deterministic tie-breaking insertion sequence.
  pub sequence: u64,
  /// Backing terminal-cell buffer for this layer.
  pub buffer: CanvasBuffer,
}

/// Resolved physical clipping bounds and logical content origin for one layer slice.
///
/// # Fields
///
/// * `physical_clip` - Visible physical terminal rectangle after viewport and ancestor clipping.
/// * `content_origin` - Physical screen position corresponding to logical `(0, 0)` in the layer.
/// * `hit_rank` - Interaction rank for pointer tie-breaking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerGeometry {
  /// Visible physical terminal rectangle after viewport and ancestor clipping.
  pub physical_clip: Rect,
  /// Physical screen position corresponding to logical `(0, 0)` in the layer.
  pub content_origin: (i32, i32),
  /// Interaction rank for pointer tie-breaking.
  pub hit_rank: usize,
}

/// Physical pointer geometry exported for one visible layer in compositing order.
///
/// # Fields
///
/// * `id` - The layer identity.
/// * `group` - The owning session or host group.
/// * `band` - The host compositing band.
/// * `rect` - Clipped physical terminal rectangle.
/// * `origin` - Physical screen origin corresponding to logical `(0, 0)` in the layer.
/// * `event_passthrough` - Whether unhandled pointer events pass through this layer.
/// * `hit_rank` - Interaction rank for pointer tie-breaking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PointerLayer {
  /// The layer identity.
  pub id: LayerId,
  /// The owning session or host group.
  pub group: LayerGroupId,
  /// The host compositing band.
  pub band: LayerBand,
  /// Clipped physical terminal rectangle.
  pub rect: Rect,
  /// Physical screen origin corresponding to logical `(0, 0)` in the layer.
  pub origin: (i32, i32),
  /// Whether unhandled pointer events pass through this layer.
  pub event_passthrough: bool,
  /// Interaction rank for pointer tie-breaking.
  pub hit_rank: usize,
}
