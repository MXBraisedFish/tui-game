//! Cell ownership and immutable completed-frame views.

use std::collections::HashMap;

use crate::{CellEffectCell, CellEffectRegion, buffer::CanvasBuffer};

/// The numeric identity of the layer owning a rendered cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CellSurface(
  /// The owning layer identity.
  pub u64,
);

/// The original owning surface and logical coordinates of a rendered cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellSource {
  /// The original owning surface.
  pub surface: CellSurface,
  /// The logical column in the owning surface.
  pub x: i32,
  /// The logical row in the owning surface.
  pub y: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BufferCellSources {
  pub sources: Vec<Option<CellSource>>,
  pub owned: Option<OwnedCellBuffer>,
}

/// A retained independent copy of one source surface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnedCellBuffer {
  /// The source surface identity.
  pub surface: CellSurface,
  /// The logical offset represented by the buffer origin.
  pub offset: (i32, i32),
  /// The independent source buffer.
  pub buffer: Box<CanvasBuffer>,
}

/// Alias used by callers that want to name a source surface buffer explicitly.
pub type CellSurfaceBuffer = OwnedCellBuffer;

/// An immutable completed frame with optional independent source-layer views.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellFrameSnapshot {
  /// The final composed canvas.
  pub canvas: CanvasBuffer,
  /// Independent source surfaces keyed by their identity.
  pub surfaces: HashMap<CellSurface, OwnedCellBuffer>,
}

impl CellFrameSnapshot {
  /// Select final cells or one source surface in row order.
  pub fn cells(
    &self,
    surface: Option<CellSurface>,
    mut region: CellEffectRegion,
  ) -> Vec<CellEffectCell> {
    let (buffer, offset) = match surface {
      None => (&self.canvas, (0, 0)),
      Some(surface) => match self.surfaces.get(&surface) {
        Some(owned) => (&*owned.buffer, owned.offset),
        None => return Vec::new(),
      },
    };
    region.x = region.x.saturating_sub(offset.0);
    region.y = region.y.saturating_sub(offset.1);
    let mut cells = buffer.select_region(region);
    for cell in &mut cells {
      cell.x += offset.0;
      cell.y += offset.1;
    }
    cells
  }
}
