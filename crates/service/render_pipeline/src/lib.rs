//! Multi-band layer frame composition and incremental terminal presentation.
//!
//! # Examples
//!
//! ```rust
//! use tg_core_style::{ComposedCell, TextStyle};
//! use tg_service_canvas::{CanvasService, LayerBand, LayerGroupId};
//! use tg_service_render_pipeline::FrameCompositor;
//!
//! fn main() {
//!   let mut canvas = CanvasService::new();
//!   canvas.resize_physical(10, 4);
//!   let primary = canvas.ensure_primary_layer(
//!     LayerGroupId::DEFAULT_SESSION,
//!     LayerBand::Session,
//!     0,
//!     true,
//!     None,
//!   );
//!   canvas.draw_styled_text(primary, 1, 2, "a", TextStyle::default());
//!
//!   let frame = FrameCompositor::new().compose(&canvas);
//!
//!   assert!(matches!(
//!     frame.get(1, 2),
//!     Some(ComposedCell::Text(cell)) if cell.text == "a"
//!   ));
//!   println!("render_pipeline ok: composed cell (1, 2) = \"a\"");
//! }
//! ```

mod compositor;
mod presenter;

pub use compositor::FrameCompositor;
pub use presenter::FramePresenter;
pub use tg_core_style::{ComposedCell, ComposedFrame};
