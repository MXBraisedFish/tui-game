//! Cell ownership and immutable completed-frame views of source layers.

use std::collections::HashMap;

use crate::{CellEffectCell, CellEffectRegion, LayerId, buffer::CanvasBuffer};

/// The original drawable layer slice owning a rendered cell.
///
/// # Fields
///
/// * `0` - The owning layer slice identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CellSurface(
  /// The owning layer slice identity.
  pub LayerId,
);

/// A rendered cell's current coordinates within its owning layer slice.
///
/// # Fields
///
/// * `surface` - The layer slice owning the character.
/// * `x`, `y` - The character's current logical layer coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellSource {
  /// The original owning layer slice.
  pub surface: CellSurface,
  /// The logical column within the owning layer slice.
  pub x: i32,
  /// The logical row within the owning layer slice.
  pub y: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BufferCellSources {
  pub sources: Vec<Option<CellSource>>,
  pub owned: Option<OwnedCellBuffer>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OwnedCellBuffer {
  pub surface: CellSurface,
  pub offset: (i32, i32),
  pub buffer: Box<CanvasBuffer>,
}

/// A completed session frame with independent, occlusion-preserving source-layer views.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellFrameSnapshot {
  pub(crate) canvas: CanvasBuffer,
  pub(crate) primary_only: Option<CellSurface>,
  pub(crate) surfaces: HashMap<CellSurface, OwnedCellBuffer>,
}

impl CellFrameSnapshot {
  /// Select final cells in row order, using `None` for the composed session canvas.
  ///
  /// Pass `Some(CellSurface(layer_id))` to inspect one source layer's independent contribution
  /// underneath covering layers. Clip selection to the source layer's rendered bounds; returned
  /// positions remain logical layer coordinates. Undrawn layers return an empty collection.
  pub fn cells(
    &self,
    surface: Option<CellSurface>,
    mut region: CellEffectRegion,
  ) -> Vec<CellEffectCell> {
    let (buffer, offset) = match surface {
      None => (&self.canvas, (0, 0)),
      Some(requested) if self.primary_only == Some(requested) => (&self.canvas, (0, 0)),
      Some(requested) => match self.surfaces.get(&requested) {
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
