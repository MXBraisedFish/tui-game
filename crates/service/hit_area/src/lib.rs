//! Lightweight layer-backed pointer hit regions and interaction state tracking.
//!
//! [`HitAreaRegistry`] binds hit regions directly to authoritative [`LayerService`] slices,
//! deriving clipping rectangles and Z order without maintaining a parallel object pool or
//! shadow layer metadata table.
//!
//! # Examples
//!
//! ```rust
//! use tg_core_geometry::Rect;
//! use tg_core_input::{
//!   EventEnvelope, EventSeq, ModifiersState, MouseButton, MouseEventKind, PointerEvent,
//! };
//! use tg_service_hit_area::{HitAreaEvent, HitAreaOptions, HitAreaRegistry};
//! use tg_service_layer::{LayerBand, LayerGroupId, LayerService, LayerSpec};
//!
//! let mut layers = LayerService::new();
//! layers.resize_physical(30, 10);
//! let base = layers.create_layer(LayerSpec::new(
//!   LayerGroupId::DEFAULT_SESSION,
//!   LayerBand::Session,
//!   Rect { x: 0, y: 0, width: 30, height: 10 },
//! ));
//!
//! let mut registry = HitAreaRegistry::new();
//! let area = registry.create(HitAreaOptions::new().with_hover_move(true));
//! registry.begin_frame();
//! assert!(registry.register_rect(area, base, Rect { x: 2, y: 1, width: 6, height: 2 }, &layers));
//!
//! let move_in = EventEnvelope::new(
//!   EventSeq(10),
//!   3,
//!   PointerEvent {
//!     kind: MouseEventKind::Move,
//!     button: None,
//!     scroll: None,
//!     position: Some((4, 2)),
//!     modifiers: ModifiersState::default(),
//!   },
//! );
//! let events = registry.handle_pointer(&move_in);
//! assert_eq!(
//!   events,
//!   vec![EventEnvelope::new(
//!     EventSeq(10),
//!     3,
//!     HitAreaEvent::HoverEnter {
//!       id: area,
//!       local: (2, 1),
//!       modifiers: ModifiersState::default(),
//!     },
//!   )]
//! );
//! assert!(registry.is_hovered(area));
//! ```

mod registry;
mod types;

#[cfg(test)]
mod tests;

pub use registry::HitAreaRegistry;
pub use types::{HitAreaEvent, HitAreaId, HitAreaOptions, PointerDispatchOutcome};

pub use tg_core_geometry::{Rect, Size};
pub use tg_core_input::{
  EventEnvelope, EventSeq, ModifiersState, MouseButton, MouseEventKind, PointerEvent,
  ScrollDirection,
};
pub use tg_service_layer::{LayerGroupId, LayerId, LayerPointerPolicy, LayerService};
