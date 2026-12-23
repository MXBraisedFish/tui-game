//! Multi-band composition of retained layer buffers into presentation frames.

mod compositor;

pub use compositor::FrameCompositor;
pub use tg_core_style::{ComposedCell, ComposedFrame};
