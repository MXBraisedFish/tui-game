//! Resolve terminal-cell coordinates within physical and developer viewports.
//!
//! # Examples
//!
//! ```rust
//! use tg_core_geometry::{Rect, Size};
//! use tg_service_layout::LayoutService;
//!
//! fn main() {
//!   let mut layout = LayoutService::new();
//!   layout.resize_physical(100, 40);
//!   layout.set_developer_viewport(Rect {
//!     x: 10,
//!     y: 5,
//!     width: 200,
//!     height: 20,
//!   });
//!   assert_eq!(
//!     layout.developer_width(),
//!     90,
//!     "viewport is clipped to the physical width"
//!   );
//!   let x = layout.resolve_x(LayoutService::ALIGN_CENTER, 10, 0);
//!   assert_eq!(x, 40);
//!   assert_eq!(
//!     LayoutService::resolve_x_in(Size { width: 20, height: 5 }, LayoutService::ALIGN_RIGHT, 4, 1),
//!     15
//!   );
//!   println!(
//!     "layout ok: viewport {:?}, centered x {x}",
//!     layout.developer_viewport_rect()
//!   );
//! }
//! ```

mod position;
mod service;
use tg_core_geometry as types;

pub use position::{ALIGN_END, ALIGN_START, resolve_x_for_direction};
pub use service::{
  DockNode, FloatingBase, FloatingPlacement, FloatingRegionSpec, LayoutService, RegionChange,
  RegionSize, SplitAxis, ViewportId,
};
pub use tg_core_unicode::TextDirection;
pub use types::{Position, Rect, Size};
