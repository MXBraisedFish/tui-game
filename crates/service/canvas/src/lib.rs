//! Two-dimensional terminal-cell storage and source-preserving cell effects.
//!
//! The canvas crate owns cell buffers, wide-cell continuation handling, dirty-row tracking,
//! source identities, and atomic cell transformations. Spatial layer placement belongs to
//! tg-service-layer.

pub mod buffer;
mod cell_effect;
mod cell_source;

pub use buffer::CanvasBuffer;
pub use cell_effect::{CellEffectCell, CellEffectChange, CellEffectRegion};
pub use cell_source::{
  CellFrameSnapshot, CellSource, CellSurface, CellSurfaceBuffer, OwnedCellBuffer,
};
pub use tg_core_style::CanvasCell;
