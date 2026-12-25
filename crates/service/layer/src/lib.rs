//! Spatial ownership and clipping for terminal-cell layer slices.
//!
//! The layer service stores visual geometry and backing buffers. Text parsing, drawing primitives,
//! composition, and pointer interaction remain in their owning services.
//!
//! # Examples
//!
//! ```rust
//! use tg_core_geometry::Rect;
//! use tg_service_layer::{LayerBand, LayerGroupId, LayerService, LayerSpec};
//!
//! let mut layers = LayerService::new();
//! layers.resize_physical(20, 5);
//! let id = layers.create_layer(LayerSpec::new(LayerGroupId::DEFAULT_SESSION, LayerBand::Session, Rect { x: 2, y: 1, width: 4, height: 2 }));
//! assert_eq!(layers.layer(id).unwrap().buffer.width(), 4);
//! assert_eq!(layers.resolved_layer_clip(id).unwrap().x, 2);
//! ```

mod layer;
mod service;

pub use layer::{
  BackgroundBase, LayerBand, LayerGeometry, LayerGroupId, LayerId, LayerPointerPolicy, LayerSlice,
  LayerSpec,
};
pub use service::LayerService;
