//! Public identifiers, configuration options, and interaction events for hit areas.

use tg_core_input::{EventEnvelope, ModifiersState, MouseButton, ScrollDirection};

/// Stable identifier of a hit area allocated by a [`crate::HitAreaRegistry`].
///
/// # Fields
///
/// * `0` - The numeric identifier unique within its owning registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct HitAreaId(
  /// The numeric identifier unique within its owning registry.
  pub u64,
);

/// Per-area pointer interaction behavior flags.
///
/// # Fields
///
/// * `hover_move` - Whether pointer motion within an already-hovered area emits [`HitAreaEvent::HoverMove`].
/// * `drag` - Whether pointer drag updates while captured emit [`HitAreaEvent::Drag`].
/// * `passthrough` - Whether hits on this area continue through to lower-ranked areas on non-opaque layers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct HitAreaOptions {
  /// Whether pointer motion within an already-hovered area emits [`HitAreaEvent::HoverMove`].
  pub hover_move: bool,
  /// Whether pointer drag updates while captured emit [`HitAreaEvent::Drag`].
  pub drag: bool,
  /// Whether hits on this area continue through to lower-ranked areas on non-opaque layers.
  pub passthrough: bool,
}

impl HitAreaOptions {
  /// Create default options with all optional behaviors disabled.
  pub const fn new() -> Self {
    Self {
      hover_move: false,
      drag: false,
      passthrough: false,
    }
  }

  /// Set whether motion inside an already-hovered area emits [`HitAreaEvent::HoverMove`].
  pub const fn with_hover_move(mut self, enabled: bool) -> Self {
    self.hover_move = enabled;
    self
  }

  /// Set whether drag updates while captured emit [`HitAreaEvent::Drag`].
  pub const fn with_drag(mut self, enabled: bool) -> Self {
    self.drag = enabled;
    self
  }

  /// Set whether pointer hits continue to lower-ranked areas beneath this area.
  pub const fn with_passthrough(mut self, enabled: bool) -> Self {
    self.passthrough = enabled;
    self
  }
}

/// Pointer interaction event emitted for a registered hit area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitAreaEvent {
  /// Pointer entered the hit area.
  HoverEnter {
    /// Target hit area identifier.
    id: HitAreaId,
    /// Zero-based coordinates relative to the hit area's unclipped origin.
    local: (u16, u16),
    /// Active keyboard modifiers reported with the pointer event.
    modifiers: ModifiersState,
  },
  /// Pointer moved while remaining inside an already-hovered area with `hover_move` enabled.
  HoverMove {
    /// Target hit area identifier.
    id: HitAreaId,
    /// Zero-based coordinates relative to the hit area's unclipped origin.
    local: (u16, u16),
    /// Active keyboard modifiers reported with the pointer event.
    modifiers: ModifiersState,
  },
  /// Pointer left the hit area or the area disappeared / was cancelled.
  HoverLeave {
    /// Target hit area identifier.
    id: HitAreaId,
    /// Last known local coordinates inside the hit area.
    local: (u16, u16),
    /// Active keyboard modifiers reported with the pointer event.
    modifiers: ModifiersState,
  },
  /// Pointer button was pressed inside the hit area and captured by it.
  Press {
    /// Target hit area identifier.
    id: HitAreaId,
    /// Pressed pointer button.
    button: MouseButton,
    /// Zero-based coordinates relative to the hit area's unclipped origin.
    local: (u16, u16),
    /// Active keyboard modifiers reported with the pointer event.
    modifiers: ModifiersState,
  },
  /// Captured pointer button remained held on a subsequent frame.
  Hold {
    /// Target hit area identifier.
    id: HitAreaId,
    /// Held pointer button.
    button: MouseButton,
    /// Clamped local coordinates relative to the hit area's unclipped origin.
    local: (u16, u16),
    /// Active keyboard modifiers reported with the pointer event.
    modifiers: ModifiersState,
  },
  /// Captured pointer moved while `drag` is enabled on the hit area.
  Drag {
    /// Target hit area identifier.
    id: HitAreaId,
    /// Dragged pointer button.
    button: MouseButton,
    /// Clamped local coordinates relative to the hit area's unclipped origin.
    local: (u16, u16),
    /// Active keyboard modifiers reported with the pointer event.
    modifiers: ModifiersState,
  },
  /// Captured pointer button was released or cancelled.
  Release {
    /// Target hit area identifier.
    id: HitAreaId,
    /// Released pointer button.
    button: MouseButton,
    /// Clamped local coordinates relative to the hit area's unclipped origin.
    local: (u16, u16),
    /// Whether the release landed inside this unoccluded hit area.
    inside: bool,
    /// Active keyboard modifiers reported with the pointer event.
    modifiers: ModifiersState,
  },
  /// Captured pointer button was pressed and released inside the same unoccluded hit area.
  Click {
    /// Target hit area identifier.
    id: HitAreaId,
    /// Clicked pointer button.
    button: MouseButton,
    /// Zero-based coordinates relative to the hit area's unclipped origin.
    local: (u16, u16),
    /// Active keyboard modifiers reported with the pointer event.
    modifiers: ModifiersState,
  },
  /// Pointer scroll occurred over the hit area.
  Scroll {
    /// Target hit area identifier.
    id: HitAreaId,
    /// Reported wheel or scroll direction.
    direction: ScrollDirection,
    /// Zero-based coordinates relative to the hit area's unclipped origin.
    local: (u16, u16),
    /// Active keyboard modifiers reported with the pointer event.
    modifiers: ModifiersState,
  },
}

impl HitAreaEvent {
  /// Return the target [`HitAreaId`] associated with this event.
  pub const fn id(&self) -> HitAreaId {
    match *self {
      Self::HoverEnter { id, .. }
      | Self::HoverMove { id, .. }
      | Self::HoverLeave { id, .. }
      | Self::Press { id, .. }
      | Self::Hold { id, .. }
      | Self::Drag { id, .. }
      | Self::Release { id, .. }
      | Self::Click { id, .. }
      | Self::Scroll { id, .. } => id,
    }
  }
}

/// Result of dispatching one pointer event through [`crate::HitAreaRegistry::dispatch_pointer`].
///
/// # Fields
///
/// * `events` - Ordered hit-area events emitted for the pointer transition.
/// * `consumed` - Whether a non-passthrough area, active capture, or blocking layer absorbed the event.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PointerDispatchOutcome {
  /// Ordered hit-area events emitted for the pointer transition.
  pub events: Vec<EventEnvelope<HitAreaEvent>>,
  /// Whether a non-passthrough area, active capture, or blocking layer absorbed the event.
  pub consumed: bool,
}
