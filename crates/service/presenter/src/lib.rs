//! Differential ANSI presentation for composed terminal frames.

mod presenter;

pub use presenter::FramePresenter;
pub use tg_core_style::{ComposedCell, ComposedFrame};
