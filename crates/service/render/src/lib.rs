//! Unified text, rectangle fill, border, and erase drawing primitives targeting [`tg_service_canvas::LayerId`].
//!
//! # Examples
//!
//! ```rust
//! use tg_service_canvas::{CanvasService, LayerBand, LayerGroupId};
//! use tg_service_render::{BorderStyle, RenderService};
//! use tg_service_text_layout::DrawTextParams;
//!
//! fn main() {
//!   let mut canvas = CanvasService::new();
//!   canvas.resize_physical(20, 6);
//!   let layer = canvas.ensure_primary_layer(
//!     LayerGroupId::DEFAULT_SESSION,
//!     LayerBand::Session,
//!     0,
//!     true,
//!     None,
//!   );
//!   let mut render = RenderService::new();
//!
//!   assert!(render.draw_border_rect(
//!     &mut canvas,
//!     layer,
//!     0,
//!     0,
//!     6,
//!     3,
//!     &BorderStyle::Line,
//!     None,
//!     None,
//!     None,
//!     None,
//!   ));
//!   assert!(render.draw_text(
//!     &mut canvas,
//!     layer,
//!     &DrawTextParams::new(8, 1, "hi"),
//!   ));
//!
//!   let text_at = |x, y| canvas.layer_cell(layer, x, y).map(|cell| cell.text.clone());
//!   assert_eq!(text_at(0, 0).as_deref(), Some("\u{250c}"));
//!   assert_eq!(text_at(5, 2).as_deref(), Some("\u{2518}"));
//!   assert_eq!(text_at(8, 1).as_deref(), Some("h"));
//! }
//! ```

mod border;
mod service;

pub use border::{
  BorderCharacter, BorderStyle, BoxGridEdge, BoxGridGlyphs, BoxGridStyle, CustomBorder,
};
pub use service::RenderService;
