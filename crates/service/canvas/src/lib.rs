//! Non-drawable physical backdrop and unified multi-band layer-slice canvas storage.
//!
//! Every visible surface above the physical [`BackgroundBase`] is represented uniformly as a
//! [`LayerSlice`] belonging to a [`LayerGroupId`] and host-authoritative [`LayerBand`].
//!
//! # Examples
//!
//! ```rust
//! use tg_core_geometry::Rect;
//! use tg_service_canvas::{CanvasService, LayerBand, LayerGroupId, LayerSpec};
//! use tg_service_text_layout::DrawTextParams;
//!
//! fn main() {
//!   let mut canvas = CanvasService::new();
//!   canvas.resize_physical(20, 5);
//!   let primary = canvas.ensure_primary_layer(
//!     LayerGroupId::DEFAULT_SESSION,
//!     LayerBand::Session,
//!     0,
//!     true,
//!     None,
//!   );
//!   let child = canvas.create_layer(LayerSpec::new(
//!     LayerGroupId::DEFAULT_SESSION,
//!     LayerBand::Session,
//!     Rect {
//!       x: 2,
//!       y: 1,
//!       width: 4,
//!       height: 2,
//!     },
//!   ));
//!   let text = DrawTextParams::new(0, 0, "hello");
//!   assert!(canvas.draw_text_at(primary, 0, 0, &text));
//!   assert!(canvas.draw_text_at(child, 0, 0, &text));
//!   assert_eq!(
//!     canvas.layer_cell(primary, 1, 0).map(|cell| cell.text.as_str()),
//!     Some("e")
//!   );
//!   assert_eq!(canvas.layer(child).map(|layer| layer.spec.rect.width), Some(4));
//! }
//! ```

pub mod buffer;
mod cell_effect;
mod cell_source;
mod layer;
mod service;

pub use cell_effect::{CellEffectCell, CellEffectChange, CellEffectRegion};
pub use cell_source::{CellFrameSnapshot, CellSource, CellSurface};
pub use layer::{
  BackgroundBase, LayerBand, LayerGeometry, LayerGroupId, LayerId, LayerSlice, LayerSpec,
  PointerLayer,
};
pub use service::CanvasService;
pub use tg_core_style::CanvasCell;
