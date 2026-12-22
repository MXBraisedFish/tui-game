//! Per-frame source retention and projection of shader results back to their owning layers.

use super::*;
use crate::{
  CellEffectCell, CellEffectChange, CellEffectRegion, CellFrameSnapshot, CellSource, CellSurface,
};

impl CanvasService {
  /// Retain independent source contributions for all visible layers belonging to `group`.
  ///
  /// Call once after provisioning the frame's layers and before replaying drawing submissions.
  pub fn begin_cell_source_tracking(&mut self, group: LayerGroupId) {
    self.track_cell_sources = true;
    self.source_backgrounds_resolved = false;
    for layer in self.layers.values_mut() {
      if layer.spec.group == group && layer.spec.visible {
        layer.buffer.track_surface(
          CellSurface(layer.id),
          (
            i32::from(layer.spec.source_x),
            i32::from(layer.spec.source_y),
          ),
        );
      }
    }
  }

  /// Borrow one visible layer's backing buffer and logical origin for in-place cell shaders.
  pub fn cell_effect_buffer(&mut self, layer: LayerId) -> Option<(&mut CanvasBuffer, (i32, i32))> {
    let slice = self.layers.get_mut(&layer)?;
    if !slice.spec.visible {
      return None;
    }
    let origin = (
      i32::from(slice.spec.source_x),
      i32::from(slice.spec.source_y),
    );
    Some((&mut slice.buffer, origin))
  }

  /// Project one atomic shader batch back to its original owning layers without exposing
  /// occluded cells.
  pub fn project_cell_changes(&mut self, changes: &[CellEffectChange], final_canvas: bool) {
    if final_canvas {
      self.resolve_source_backgrounds();
    }
    for change in changes {
      if let Some(source) = change.original.source
        && let Some(owned) = self.source_cells_mut(source.surface)
        && let (Ok(x), Ok(y)) = (
          u16::try_from(source.x - owned.offset.0),
          u16::try_from(source.y - owned.offset.1),
        )
      {
        owned.buffer.erase_grapheme(x, y);
      }
    }
    for change in changes {
      if let Some(output) = &change.output {
        self.project_cell(output);
      }
    }
  }

  /// Apply an atomic shader batch executed on a temporarily composited subtree buffer back to
  /// each affected cell's owning live layer buffer and tracked source mirror without permanently
  /// flattening child layers into `root`.
  pub fn apply_subtree_cell_changes(&mut self, root: LayerId, changes: &[CellEffectChange]) {
    if !self.layers.contains_key(&root) {
      return;
    }
    self.project_cell_changes(changes, false);
    for change in changes {
      if let Some(source) = change.original.source {
        if let Some(layer) = self.layers.get_mut(&source.surface.0)
          && let (Ok(x), Ok(y)) = (
            u16::try_from(source.x - i32::from(layer.spec.source_x)),
            u16::try_from(source.y - i32::from(layer.spec.source_y)),
          )
        {
          layer.buffer.erase_grapheme(x, y);
        }
      } else if let Some(layer) = self.layers.get_mut(&root)
        && let (Ok(x), Ok(y)) = (
          u16::try_from(change.original.x),
          u16::try_from(change.original.y),
        )
      {
        layer.buffer.erase_grapheme(x, y);
      }
    }
    for change in changes {
      let Some(output) = &change.output else {
        continue;
      };
      let wrote_to_source = if let Some(source) = output.source
        && let Some(layer) = self.layers.get_mut(&source.surface.0)
      {
        let lx = source.x.saturating_sub(i32::from(layer.spec.source_x));
        let ly = source.y.saturating_sub(i32::from(layer.spec.source_y));
        if lx >= 0
          && ly >= 0
          && lx < i32::from(layer.buffer.width())
          && ly < i32::from(layer.buffer.height())
        {
          layer.buffer.write_effect_cell(CellEffectCell {
            x: lx,
            y: ly,
            cell: output.cell.clone(),
            written: output.written,
            source: Some(source),
          });
          true
        } else {
          false
        }
      } else {
        false
      };
      if !wrote_to_source && let Some(layer) = self.layers.get_mut(&root) {
        layer.buffer.write_effect_cell(CellEffectCell {
          x: output.x,
          y: output.y,
          cell: output.cell.clone(),
          written: output.written,
          source: output.source,
        });
      }
    }
  }

  /// Project cell-level mutations from a Rust-native or compiled shader executed on a temporary
  /// subtree buffer back to each cell's original owning live layer and tracked source mirror.
  pub fn apply_subtree_buffer_diff(
    &mut self,
    root: LayerId,
    before: &CanvasBuffer,
    after: &CanvasBuffer,
  ) {
    if !self.layers.contains_key(&root) {
      return;
    }
    let width = before.width().min(after.width());
    let height = before.height().min(after.height());
    let mut changes = Vec::new();
    for y in 0..height {
      for x in 0..width {
        let old_cell = before.get(x, y);
        let new_cell = after.get(x, y);
        let old_written = before.is_written(x, y);
        let new_written = after.is_written(x, y);
        if old_cell == new_cell && old_written == new_written {
          continue;
        }
        let Some(old_cell) = old_cell else {
          continue;
        };
        if old_cell.is_continuation() && new_cell.is_none_or(|c| c.is_continuation()) {
          continue;
        }
        let bx = i32::from(x);
        let by = i32::from(y);
        let original = CellEffectCell {
          x: bx,
          y: by,
          cell: old_cell.clone(),
          written: old_written,
          source: before.cell_source(x, y),
        };
        let output = new_cell.filter(|_| new_written).map(|cell| CellEffectCell {
          x: bx,
          y: by,
          cell: cell.clone(),
          written: true,
          source: after.cell_source(x, y).or(original.source),
        });
        changes.push(CellEffectChange { original, output });
      }
    }
    if !changes.is_empty() {
      self.apply_subtree_cell_changes(root, &changes);
    }
  }

  /// Report whether `group` has only its primary layer visible (no other visible layers).
  pub fn is_primary_only(&self, group: LayerGroupId) -> bool {
    let primary = self.primary_layer(group);
    self
      .layers
      .values()
      .filter(|layer| layer.spec.group == group && layer.spec.visible)
      .all(|layer| Some(layer.id) == primary)
  }

  /// Freeze a primary-only session frame with zero redundant mirror double-writes.
  pub fn snapshot_primary_only(&self, group: LayerGroupId) -> Option<CellFrameSnapshot> {
    let primary = self.primary_layer(group)?;
    let layer = self.layers.get(&primary)?;
    let mut canvas = layer.buffer.without_cell_sources();
    canvas.resolve_transparent_backgrounds_to_none();
    Some(CellFrameSnapshot {
      canvas,
      primary_only: Some(CellSurface(primary)),
      surfaces: HashMap::new(),
    })
  }

  /// Freeze final composed session cells and all independent source-layer contributions for `group`.
  pub fn snapshot_cells(
    &mut self,
    group: LayerGroupId,
    composed: &CanvasBuffer,
  ) -> CellFrameSnapshot {
    self.resolve_source_backgrounds();
    let primary = self.primary_layer(group);
    if self.is_primary_only(group) && !self.track_cell_sources {
      let mut frozen = composed.without_cell_sources();
      frozen.resolve_transparent_backgrounds_to_none();
      return CellFrameSnapshot {
        canvas: frozen,
        primary_only: primary.map(CellSurface),
        surfaces: HashMap::new(),
      };
    }
    composed.visit_region(
      CellEffectRegion {
        x: 0,
        y: 0,
        width: composed.width(),
        height: composed.height(),
        include_continuation: false,
      },
      |cell| self.project_cell(&cell),
    );
    let mut surfaces = HashMap::new();
    for layer in self.layers.values() {
      if layer.spec.group == group
        && let Some(owned) = layer.buffer.owned_cells()
      {
        surfaces.insert(CellSurface(layer.id), owned.clone());
      }
    }
    CellFrameSnapshot {
      canvas: composed.without_cell_sources(),
      primary_only: None,
      surfaces,
    }
  }

  fn source_cells_mut(
    &mut self,
    surface: CellSurface,
  ) -> Option<&mut crate::cell_source::OwnedCellBuffer> {
    self.layers.get_mut(&surface.0)?.buffer.owned_cells_mut()
  }

  fn resolve_source_backgrounds(&mut self) {
    if self.source_backgrounds_resolved {
      return;
    }
    for layer in self.layers.values_mut() {
      if let Some(owned) = layer.buffer.owned_cells_mut() {
        owned
          .buffer
          .resolve_default_background(layer.spec.background);
      }
    }
    self.source_backgrounds_resolved = true;
  }

  fn project_cell(&mut self, cell: &CellEffectCell) {
    let Some(CellSource { surface, x, y }) = cell.source else {
      return;
    };
    let Some(owned) = self.source_cells_mut(surface) else {
      return;
    };
    owned.buffer.write_effect_cell(CellEffectCell {
      x: x.saturating_sub(owned.offset.0),
      y: y.saturating_sub(owned.offset.1),
      cell: cell.cell.clone(),
      written: cell.written,
      source: None,
    });
  }
}
