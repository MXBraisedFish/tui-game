//! Retain and resolve visual layer slices.

use std::collections::HashMap;

use tg_core_geometry::{Rect, Size};
use tg_core_style::{CanvasCell, TextColor};
use tg_service_canvas::{
  CanvasBuffer, CellEffectCell, CellEffectChange, CellEffectRegion, CellFrameSnapshot, CellSurface,
};
use tg_service_layout::{LayoutService, ViewportId};

use crate::layer::{
  BackgroundBase, LayerBand, LayerGeometry, LayerGroupId, LayerId, LayerSlice, LayerSpec,
};

const FIRST_DYNAMIC_GROUP_ID: u64 = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
struct LayerGroup {
  viewport: Rect,
  viewport_binding: Option<ViewportId>,
  group_order: u32,
  primary_layer: Option<LayerId>,
  composed_override: Option<CanvasBuffer>,
}

/// Manage visual layer placement, clipping, ordering, cells, and source projection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerService {
  background: BackgroundBase,
  groups: HashMap<LayerGroupId, LayerGroup>,
  layers: HashMap<LayerId, LayerSlice>,
  next_group_id: u64,
  next_layer_id: u64,
  next_sequence: u64,
  force_full_redraw: bool,
  topology_dirty: bool,
  track_cell_sources: bool,
  source_backgrounds_resolved: bool,
}

impl Default for LayerService {
  fn default() -> Self {
    Self::new()
  }
}

impl LayerService {
  /// Create an empty layer service with the reserved host groups.
  pub fn new() -> Self {
    let mut service = Self {
      background: BackgroundBase::new(0, 0),
      groups: HashMap::new(),
      layers: HashMap::new(),
      next_group_id: FIRST_DYNAMIC_GROUP_ID,
      next_layer_id: 1,
      next_sequence: 1,
      force_full_redraw: false,
      topology_dirty: true,
      track_cell_sources: false,
      source_backgrounds_resolved: false,
    };
    for id in [
      LayerGroupId::DEFAULT_SESSION,
      LayerGroupId::HOST_CHROME,
      LayerGroupId::OVERLAY,
      LayerGroupId::SYSTEM_POPUP,
    ] {
      service.ensure_group(id, Rect::default(), 0);
    }
    service
  }

  /// Return the physical backdrop.
  pub fn background(&self) -> &BackgroundBase {
    &self.background
  }

  /// Set the fallback color for uncovered physical cells.
  pub fn set_background(&mut self, color: Option<TextColor>) {
    if self.background.background != color {
      self.background.background = color;
      self.topology_dirty = true;
    }
  }

  /// Resize the physical backdrop and clip all group viewports.
  pub fn resize_physical(&mut self, width: u16, height: u16) {
    let size = Size { width, height };
    let changed = self.background.size != size;
    self.background.size = size;
    let full = Rect {
      x: 0,
      y: 0,
      width,
      height,
    };
    let mut override_cleared = false;
    for (id, group) in &mut self.groups {
      let reserved = matches!(
        *id,
        LayerGroupId::DEFAULT_SESSION
          | LayerGroupId::HOST_CHROME
          | LayerGroupId::OVERLAY
          | LayerGroupId::SYSTEM_POPUP
      );
      if reserved && changed {
        group.viewport = full;
      } else {
        group.viewport = clip_rect_to_size(group.viewport, size);
      }
      if changed && group.composed_override.take().is_some() {
        override_cleared = true;
      }
    }
    if changed || override_cleared {
      self.topology_dirty = true;
    }
  }

  /// Synchronize physical size, reserved group viewports, and explicit viewport bindings.
  pub fn begin_frame(&mut self, layout: &LayoutService) {
    let physical = layout.physical_size();
    if self.background.size != physical {
      self.resize_physical(physical.width, physical.height);
    }
    let full = Rect {
      x: 0,
      y: 0,
      width: physical.width,
      height: physical.height,
    };
    for (id, viewport) in [
      (
        LayerGroupId::DEFAULT_SESSION,
        layout.developer_viewport_rect(),
      ),
      (LayerGroupId::HOST_CHROME, full),
      (LayerGroupId::OVERLAY, full),
      (LayerGroupId::SYSTEM_POPUP, full),
    ] {
      if self.group_viewport_binding(id).is_none() {
        self.set_group_viewport(id, viewport, 0);
      }
    }
    self.track_cell_sources = false;
    self.source_backgrounds_resolved = false;
    for group in self.groups.values_mut() {
      if let Some(id) = group.viewport_binding {
        let viewport = layout.group_viewport_rect(id);
        if group.viewport != viewport {
          group.viewport = viewport;
          self.topology_dirty = true;
        }
      }
      if group.composed_override.take().is_some() {
        self.topology_dirty = true;
      }
    }
  }

  /// Allocate a dynamic group.
  pub fn create_group(&mut self, viewport: Rect, group_order: u32) -> LayerGroupId {
    let id = LayerGroupId(self.next_group_id);
    self.next_group_id = self.next_group_id.saturating_add(1);
    self.ensure_group(id, viewport, group_order);
    id
  }

  /// Register or update a group viewport and its within-band order.
  pub fn set_group_viewport(&mut self, id: LayerGroupId, viewport: Rect, group_order: u32) {
    self.ensure_group(id, viewport, group_order);
  }

  /// Report whether a group is registered.
  pub fn has_group(&self, id: LayerGroupId) -> bool {
    self.groups.contains_key(&id)
  }

  /// Return the current within-band order of a registered group.
  pub fn group_order_of(&self, id: LayerGroupId) -> Option<u32> {
    self.groups.get(&id).map(|group| group.group_order)
  }

  /// Update a group's within-band order in place. Return false for an unknown group.
  ///
  /// On frame start, unbound reserved groups use their usual order of zero.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_geometry::Rect;
  /// use tg_service_layer::LayerService;
  /// let mut layers = LayerService::new();
  /// let id = layers.create_group(Rect::default(), 5);
  /// assert!(layers.has_group(id));
  /// assert!(layers.set_group_order(id, 2));
  /// assert_eq!(layers.group_order_of(id), Some(2));
  /// ```
  pub fn set_group_order(&mut self, id: LayerGroupId, group_order: u32) -> bool {
    let Some(group) = self.groups.get_mut(&id) else {
      return false;
    };
    if group.group_order != group_order {
      group.group_order = group_order;
      self.topology_dirty = true;
    }
    true
  }

  /// Set the layout viewport used from the next frame onward.
  ///
  /// Return false for an unknown group. Unbinding a dynamic group keeps its last rectangle.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_geometry::Rect;
  /// use tg_service_layer::LayerService;
  /// use tg_service_layout::LayoutService;
  /// let mut layout = LayoutService::new();
  /// let vp = layout.allocate_viewport();
  /// let rect = Rect { x: 5, y: 3, width: 10, height: 4 };
  /// layout.set_group_viewport(vp, rect);
  /// let mut layers = LayerService::new();
  /// let group = layers.create_group(Rect::default(), 4);
  /// assert!(layers.bind_group_viewport(group, Some(vp)));
  /// assert_eq!(layers.group_viewport_binding(group), Some(vp));
  /// layers.begin_frame(&layout);
  /// assert_eq!(layers.group_viewport(group), rect);
  /// assert_eq!(layers.group_order_of(group), Some(4));
  /// ```
  pub fn bind_group_viewport(&mut self, id: LayerGroupId, viewport: Option<ViewportId>) -> bool {
    let Some(group) = self.groups.get_mut(&id) else {
      return false;
    };
    group.viewport_binding = viewport;
    true
  }

  /// Return the explicitly bound layout viewport, if any.
  pub fn group_viewport_binding(&self, id: LayerGroupId) -> Option<ViewportId> {
    self
      .groups
      .get(&id)
      .and_then(|group| group.viewport_binding)
  }

  /// Return a clipped group viewport.
  pub fn group_viewport(&self, id: LayerGroupId) -> Rect {
    self
      .groups
      .get(&id)
      .map(|group| group.viewport)
      .unwrap_or(Rect {
        x: 0,
        y: 0,
        width: self.background.size.width,
        height: self.background.size.height,
      })
  }

  /// Remove all layers belonging to a group.
  pub fn clear_group_layers(&mut self, id: LayerGroupId) {
    let before = self.layers.len();
    self.layers.retain(|_, layer| layer.spec.group != id);
    if let Some(group) = self.groups.get_mut(&id) {
      group.primary_layer = None;
      if group.composed_override.take().is_some() {
        self.topology_dirty = true;
      }
    }
    if before != self.layers.len() {
      self.topology_dirty = true;
    }
  }

  /// Remove a group and its layers.
  pub fn remove_group(&mut self, id: LayerGroupId) -> bool {
    let removed = self.groups.remove(&id).is_some();
    let before = self.layers.len();
    self.layers.retain(|_, layer| layer.spec.group != id);
    if removed || before != self.layers.len() {
      self.topology_dirty = true;
    }
    removed
  }

  /// Retain selected layers in a group.
  pub fn retain_group_layers(&mut self, group: LayerGroupId, keep: impl Fn(LayerId) -> bool) {
    let before = self.layers.len();
    self
      .layers
      .retain(|id, layer| layer.spec.group != group || keep(*id));
    let primary_missing = self
      .groups
      .get(&group)
      .and_then(|entry| entry.primary_layer)
      .is_some_and(|primary| !self.layers.contains_key(&primary));
    if primary_missing && let Some(entry) = self.groups.get_mut(&group) {
      entry.primary_layer = None;
    }
    if before != self.layers.len() {
      self.topology_dirty = true;
    }
  }

  /// Ensure a base layer covering the current group viewport.
  pub fn ensure_primary_layer(
    &mut self,
    group: LayerGroupId,
    band: LayerBand,
    band_priority: u16,
    opaque: bool,
    background: Option<TextColor>,
  ) -> LayerId {
    let viewport = self.group_viewport(group);
    let mut spec = LayerSpec::new(
      group,
      band,
      Rect {
        x: 0,
        y: 0,
        width: viewport.width,
        height: viewport.height,
      },
    );
    spec.band_priority = band_priority;
    spec.layer_order = i32::MIN;
    spec.opaque = opaque;
    spec.background = background;
    let existing = self
      .groups
      .get(&group)
      .and_then(|entry| entry.primary_layer);
    let id = match existing.filter(|id| self.layers.contains_key(id)) {
      Some(id) => self.upsert_layer(id, spec),
      None => {
        let id = self.create_layer(spec);
        self
          .groups
          .entry(group)
          .or_insert_with(|| LayerGroup {
            viewport,
            viewport_binding: None,
            group_order: 0,
            primary_layer: None,
            composed_override: None,
          })
          .primary_layer = Some(id);
        id
      }
    };
    if let Some(entry) = self.groups.get_mut(&group) {
      entry.primary_layer = Some(id);
    }
    id
  }

  /// Return the base layer in a group.
  pub fn primary_layer(&self, group: LayerGroupId) -> Option<LayerId> {
    self
      .groups
      .get(&group)
      .and_then(|entry| entry.primary_layer)
      .filter(|id| self.layers.contains_key(id))
  }

  /// Store a post-composition buffer override for `group`.
  pub fn set_group_composed_override(&mut self, group: LayerGroupId, buffer: CanvasBuffer) -> bool {
    let viewport = self.group_viewport(group);
    if buffer.width() != viewport.width || buffer.height() != viewport.height {
      return false;
    }
    let Some(entry) = self.groups.get_mut(&group) else {
      return false;
    };
    entry.composed_override = Some(buffer);
    self.topology_dirty = true;
    true
  }

  /// Borrow the post-composition buffer override for `group`, when present.
  pub fn group_composed_override(&self, group: LayerGroupId) -> Option<&CanvasBuffer> {
    self
      .groups
      .get(&group)
      .and_then(|entry| entry.composed_override.as_ref())
  }

  /// Remove and return the post-composition buffer override for `group`, when present.
  pub fn take_group_composed_override(&mut self, group: LayerGroupId) -> Option<CanvasBuffer> {
    let taken = self
      .groups
      .get_mut(&group)
      .and_then(|entry| entry.composed_override.take());
    if taken.is_some() {
      self.topology_dirty = true;
    }
    taken
  }

  /// Report whether `group` contains only its visible primary layer.
  pub fn is_primary_only(&self, group: LayerGroupId) -> bool {
    let Some(primary) = self.primary_layer(group) else {
      return false;
    };
    self
      .ordered_group_layers(group)
      .into_iter()
      .filter(|layer| layer.spec.visible)
      .all(|layer| layer.id == primary)
  }

  /// Create a layer slice.
  pub fn create_layer(&mut self, spec: LayerSpec) -> LayerId {
    let id = LayerId(self.next_layer_id);
    self.next_layer_id = self.next_layer_id.saturating_add(1);
    self.upsert_layer(id, spec)
  }

  /// Create a child layer clipped to `clip` under `parent`.
  pub fn create_embedded_layer(
    &mut self,
    parent: LayerId,
    clip: Rect,
    origin: (i32, i32),
    background: Option<TextColor>,
    opaque: bool,
  ) -> Option<LayerId> {
    if clip.width == 0 || clip.height == 0 {
      return None;
    }
    let parent_spec = self.layers.get(&parent)?.spec.clone();
    let viewport = self.group_viewport(parent_spec.group);
    let local_rect = Rect {
      x: clip.x.saturating_sub(viewport.x),
      y: clip.y.saturating_sub(viewport.y),
      width: clip.width,
      height: clip.height,
    };
    let source_x = (i64::from(clip.x) - i64::from(origin.0)).clamp(0, i64::from(u16::MAX)) as u16;
    let source_y = (i64::from(clip.y) - i64::from(origin.1)).clamp(0, i64::from(u16::MAX)) as u16;
    let mut spec = LayerSpec::new(parent_spec.group, parent_spec.band, local_rect);
    spec.band_priority = parent_spec.band_priority;
    spec.layer_order = parent_spec.layer_order.saturating_add(1);
    spec.content_size = Size {
      width: clip.width,
      height: clip.height,
    };
    spec.source_x = source_x;
    spec.source_y = source_y;
    spec.opaque = opaque;
    spec.background = background;
    spec.parent = Some(parent);
    Some(self.create_layer(spec))
  }

  /// Create or reset a layer while reusing a same-sized buffer.
  pub fn upsert_layer(&mut self, id: LayerId, spec: LayerSpec) -> LayerId {
    if !self.groups.contains_key(&spec.group) {
      self.ensure_group(
        spec.group,
        Rect {
          x: 0,
          y: 0,
          width: self.background.size.width,
          height: self.background.size.height,
        },
        0,
      );
    }
    let sequence = self.next_sequence;
    self.next_sequence = self.next_sequence.saturating_add(1);
    let size = spec.content_size;
    match self.layers.get_mut(&id) {
      Some(layer) => {
        if layer.spec != spec {
          self.topology_dirty = true;
        }
        if layer.buffer.width() != size.width || layer.buffer.height() != size.height {
          layer.buffer.resize(size.width, size.height);
        } else {
          layer.buffer.clear();
        }
        layer.spec = spec;
        layer.sequence = sequence;
        if self.track_cell_sources && layer.spec.visible {
          layer.buffer.track_surface(
            CellSurface(id.0),
            (
              i32::from(layer.spec.source_x),
              i32::from(layer.spec.source_y),
            ),
          );
        }
      }
      None => {
        let mut buffer = CanvasBuffer::new(size.width, size.height);
        if self.track_cell_sources && spec.visible {
          buffer.track_surface(
            CellSurface(id.0),
            (i32::from(spec.source_x), i32::from(spec.source_y)),
          );
        }
        self.layers.insert(
          id,
          LayerSlice {
            id,
            spec,
            sequence,
            buffer,
          },
        );
        self.topology_dirty = true;
      }
    }
    id
  }

  /// Remove a layer slice.
  pub fn remove_layer(&mut self, id: LayerId) -> bool {
    let Some(removed) = self.layers.remove(&id) else {
      return false;
    };
    if let Some(group) = self.groups.get_mut(&removed.spec.group)
      && group.primary_layer == Some(id)
    {
      group.primary_layer = None;
    }
    self.topology_dirty = true;
    true
  }

  /// Borrow one layer.
  pub fn layer(&self, id: LayerId) -> Option<&LayerSlice> {
    self.layers.get(&id)
  }

  /// Borrow one layer mutably.
  pub fn layer_mut(&mut self, id: LayerId) -> Option<&mut LayerSlice> {
    self.layers.get_mut(&id)
  }

  /// Clear a layer buffer without changing its placement.
  pub fn clear_layer(&mut self, id: LayerId) -> bool {
    self
      .layers
      .get_mut(&id)
      .map(|layer| {
        layer.buffer.clear();
        true
      })
      .unwrap_or(false)
  }

  /// Toggle visual participation of a layer.
  pub fn set_layer_visible(&mut self, id: LayerId, visible: bool) -> bool {
    let Some(layer) = self.layers.get_mut(&id) else {
      return false;
    };
    if layer.spec.visible != visible {
      layer.spec.visible = visible;
      self.topology_dirty = true;
    }
    true
  }

  /// Return all layers in global stable order.
  pub fn ordered_layers(&self) -> Vec<&LayerSlice> {
    let mut layers: Vec<_> = self.layers.values().collect();
    layers.sort_by_key(|layer| {
      (
        layer.spec.band,
        layer.spec.band_priority,
        self.group_order(layer.spec.group),
        layer.spec.layer_order,
        layer.sequence,
      )
    });
    layers
  }

  /// Return all layers in one group in stable order.
  pub fn ordered_group_layers(&self, group: LayerGroupId) -> Vec<&LayerSlice> {
    let mut layers: Vec<_> = self
      .layers
      .values()
      .filter(|layer| layer.spec.group == group)
      .collect();
    layers.sort_by_key(|layer| {
      (
        layer.spec.band,
        layer.spec.band_priority,
        layer.spec.layer_order,
        layer.sequence,
      )
    });
    layers
  }

  /// Return visible descendants in stable order.
  pub fn descendant_layers(&self, root: LayerId) -> Vec<LayerId> {
    self
      .ordered_layers()
      .into_iter()
      .filter(|layer| layer.spec.visible && self.is_descendant_of(layer.id, root))
      .map(|layer| layer.id)
      .collect()
  }

  /// Report whether a layer has a visible descendant.
  pub fn has_children(&self, root: LayerId) -> bool {
    self
      .layers
      .values()
      .any(|layer| layer.spec.visible && self.is_descendant_of(layer.id, root))
  }

  /// Resolve a layer's physical clipping rectangle with bounded parent traversal.
  pub fn resolved_layer_clip(&self, id: LayerId) -> Option<Rect> {
    let mut current = id;
    let mut resolved = None;
    for _ in 0..self.layers.len() {
      let layer = self.layers.get(&current)?;
      if !layer.spec.visible {
        return None;
      }
      let viewport = self.group_viewport(layer.spec.group);
      let raw = Rect {
        x: viewport.x.saturating_add(layer.spec.rect.x),
        y: viewport.y.saturating_add(layer.spec.rect.y),
        width: layer.spec.rect.width,
        height: layer.spec.rect.height,
      };
      let clip = intersect_rects(raw, viewport)?;
      let screen = Rect {
        x: 0,
        y: 0,
        width: self.background.size.width,
        height: self.background.size.height,
      };
      let clip = intersect_rects(clip, screen)?;
      resolved = Some(match resolved {
        Some(previous) => intersect_rects(clip, previous)?,
        None => clip,
      });
      let Some(parent) = layer.spec.parent else {
        return resolved;
      };
      current = parent;
    }
    None
  }

  /// Resolve clipping and source geometry for a layer.
  pub fn layer_geometry(&self, id: LayerId) -> Option<LayerGeometry> {
    let layer = self.layers.get(&id)?;
    let physical_clip = self.resolved_layer_clip(id)?;
    let viewport = self.group_viewport(layer.spec.group);
    Some(LayerGeometry {
      physical_clip,
      content_origin: (
        i32::from(viewport.x) + i32::from(layer.spec.rect.x)
          - i32::from(layer.spec.source_x)
          - i32::from(layer.spec.scroll_x),
        i32::from(viewport.y) + i32::from(layer.spec.rect.y)
          - i32::from(layer.spec.source_y)
          - i32::from(layer.spec.scroll_y),
      ),
      scroll_x: layer.spec.scroll_x,
      scroll_y: layer.spec.scroll_y,
      source_x: layer.spec.source_x,
      source_y: layer.spec.source_y,
    })
  }

  /// Write one cell at backing-buffer coordinates.
  pub fn set_cell(&mut self, layer: LayerId, x: u16, y: u16, cell: CanvasCell) -> bool {
    let Some(slice) = self.layers.get_mut(&layer) else {
      return false;
    };
    if !slice.spec.visible {
      return false;
    }
    slice.buffer.set(x, y, cell);
    true
  }

  /// Write one cell at signed logical coordinates, clipping outside the backing buffer.
  pub fn write_cell_clipped(&mut self, layer: LayerId, x: i32, y: i32, cell: CanvasCell) -> bool {
    let Some(slice) = self.layers.get_mut(&layer) else {
      return false;
    };
    if !slice.spec.visible {
      return false;
    }
    let x = x.saturating_sub(i32::from(slice.spec.source_x));
    let y = y.saturating_sub(i32::from(slice.spec.source_y));
    let (Ok(x), Ok(y)) = (u16::try_from(x), u16::try_from(y)) else {
      return true;
    };
    slice.buffer.set(x, y, cell);
    true
  }

  /// Read one cell from a layer buffer.
  pub fn layer_cell(&self, layer: LayerId, x: u16, y: u16) -> Option<&CanvasCell> {
    self.layers.get(&layer)?.buffer.get(x, y)
  }

  /// Return the logical source offset `(source_x, source_y)` of `id`, when present.
  pub fn layer_source_origin(&self, id: LayerId) -> Option<(i32, i32)> {
    let layer = self.layers.get(&id)?;
    Some((
      i32::from(layer.spec.source_x),
      i32::from(layer.spec.source_y),
    ))
  }

  /// Borrow a visible layer buffer and translate logical coordinates to backing coordinates.
  pub fn layer_write_target(
    &mut self,
    layer: LayerId,
    x: i32,
    y: i32,
  ) -> Option<(&mut CanvasBuffer, i32, i32)> {
    let slice = self.layers.get_mut(&layer)?;
    if !slice.spec.visible {
      return None;
    }
    let bx = x.saturating_sub(i32::from(slice.spec.source_x));
    let by = y.saturating_sub(i32::from(slice.spec.source_y));
    Some((&mut slice.buffer, bx, by))
  }

  /// Retain independent source copies for visible layers in a group.
  pub fn begin_cell_source_tracking(&mut self, group: LayerGroupId) {
    self.track_cell_sources = true;
    self.source_backgrounds_resolved = false;
    for layer in self.layers.values_mut() {
      if layer.spec.group == group && layer.spec.visible {
        layer.buffer.track_surface(
          CellSurface(layer.id.0),
          (
            i32::from(layer.spec.source_x),
            i32::from(layer.spec.source_y),
          ),
        );
      }
    }
  }

  /// Borrow one layer buffer and its source offset.
  pub fn cell_effect_buffer(&mut self, layer: LayerId) -> Option<(&mut CanvasBuffer, (i32, i32))> {
    let slice = self.layers.get_mut(&layer)?;
    if !slice.spec.visible {
      return None;
    }
    Some((
      &mut slice.buffer,
      (
        i32::from(slice.spec.source_x),
        i32::from(slice.spec.source_y),
      ),
    ))
  }

  /// Return source cells from a layer buffer.
  pub fn layer_source_cells(
    &self,
    layer: LayerId,
    region: CellEffectRegion,
  ) -> Vec<CellEffectCell> {
    self
      .layers
      .get(&layer)
      .map(|slice| slice.buffer.select_region(region))
      .unwrap_or_default()
  }

  /// Project changes to their original source buffers.
  pub fn project_cell_changes(&mut self, changes: &[CellEffectChange], resolve_backgrounds: bool) {
    if resolve_backgrounds {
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

  /// Project subtree changes while preserving each source layer.
  pub fn apply_subtree_cell_changes(&mut self, root: LayerId, changes: &[CellEffectChange]) {
    if !self.layers.contains_key(&root) {
      return;
    }
    self.project_cell_changes(changes, false);
    for change in changes {
      if let Some(source) = change.original.source {
        if let Some(layer) = self.layers.get_mut(&LayerId(source.surface.0))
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
      let mut wrote = false;
      if let Some(source) = output.source
        && let Some(layer) = self.layers.get_mut(&LayerId(source.surface.0))
      {
        let x = source.x.saturating_sub(i32::from(layer.spec.source_x));
        let y = source.y.saturating_sub(i32::from(layer.spec.source_y));
        if x >= 0
          && y >= 0
          && x < i32::from(layer.buffer.width())
          && y < i32::from(layer.buffer.height())
        {
          layer.buffer.write_effect_cell(CellEffectCell {
            x,
            y,
            cell: output.cell.clone(),
            written: output.written,
            source: Some(source),
          });
          wrote = true;
        }
      }
      if !wrote && let Some(layer) = self.layers.get_mut(&root) {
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

  /// Project changed cells between two subtree buffers.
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
        let Some(old_cell) = before.get(x, y) else {
          continue;
        };
        let Some(new_cell) = after.get(x, y) else {
          continue;
        };
        let old_written = before.is_written(x, y);
        let new_written = after.is_written(x, y);
        if old_cell == new_cell && old_written == new_written {
          continue;
        }
        if old_cell.is_continuation() && new_cell.is_continuation() {
          continue;
        }
        let original = CellEffectCell {
          x: i32::from(x),
          y: i32::from(y),
          cell: old_cell.clone(),
          written: old_written,
          source: before.cell_source(x, y),
        };
        let output = new_written.then(|| CellEffectCell {
          x: i32::from(x),
          y: i32::from(y),
          cell: new_cell.clone(),
          written: true,
          source: after.cell_source(x, y).or(original.source),
        });
        changes.push(CellEffectChange { original, output });
      }
    }
    self.apply_subtree_cell_changes(root, &changes);
  }

  /// Freeze a composed frame and its tracked source layers.
  pub fn snapshot_cells(
    &mut self,
    group: LayerGroupId,
    composed: &CanvasBuffer,
  ) -> CellFrameSnapshot {
    self.resolve_source_backgrounds();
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
    let surfaces = self
      .layers
      .values()
      .filter(|layer| layer.spec.group == group)
      .filter_map(|layer| {
        layer
          .buffer
          .owned_cells()
          .map(|owned| (CellSurface(layer.id.0), owned.clone()))
      })
      .collect();
    CellFrameSnapshot {
      canvas: composed.without_cell_sources(),
      surfaces,
    }
  }

  /// Report whether topology or the backdrop changed.
  pub fn topology_dirty(&self) -> bool {
    self.topology_dirty
  }

  /// Clear topology and buffer dirty rows.
  pub fn clear_dirty_tracking(&mut self) {
    self.topology_dirty = false;
    for layer in self.layers.values_mut() {
      layer.buffer.clear_dirty_rows();
    }
  }

  /// Request a full render.
  pub fn request_render(&mut self) {
    self.force_full_redraw = true;
    self.topology_dirty = true;
  }

  /// Take and clear the pending full-render request.
  pub fn take_render_requested(&mut self) -> bool {
    std::mem::replace(&mut self.force_full_redraw, false)
  }

  fn source_cells_mut(
    &mut self,
    surface: CellSurface,
  ) -> Option<&mut tg_service_canvas::OwnedCellBuffer> {
    self
      .layers
      .get_mut(&LayerId(surface.0))?
      .buffer
      .owned_cells_mut()
  }

  fn project_cell(&mut self, cell: &CellEffectCell) {
    let Some(source) = cell.source else {
      return;
    };
    let Some(owned) = self.source_cells_mut(source.surface) else {
      return;
    };
    owned.buffer.write_effect_cell(CellEffectCell {
      x: source.x.saturating_sub(owned.offset.0),
      y: source.y.saturating_sub(owned.offset.1),
      cell: cell.cell.clone(),
      written: cell.written,
      source: None,
    });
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

  fn ensure_group(&mut self, id: LayerGroupId, viewport: Rect, group_order: u32) {
    let clipped = clip_rect_to_size(viewport, self.background.size);
    match self.groups.get_mut(&id) {
      Some(group) if group.viewport != clipped || group.group_order != group_order => {
        group.viewport = clipped;
        group.group_order = group_order;
        self.topology_dirty = true;
      }
      Some(_) => {}
      None => {
        self.groups.insert(
          id,
          LayerGroup {
            viewport: clipped,
            viewport_binding: None,
            group_order,
            primary_layer: None,
            composed_override: None,
          },
        );
        self.topology_dirty = true;
      }
    }
  }

  fn group_order(&self, id: LayerGroupId) -> u32 {
    self.group_order_of(id).unwrap_or(0)
  }

  fn is_descendant_of(&self, candidate: LayerId, ancestor: LayerId) -> bool {
    let mut current = self
      .layers
      .get(&candidate)
      .and_then(|layer| layer.spec.parent);
    for _ in 0..self.layers.len() {
      let Some(parent) = current else {
        return false;
      };
      if parent == ancestor {
        return true;
      }
      current = self.layers.get(&parent).and_then(|layer| layer.spec.parent);
    }
    false
  }
}

fn clip_rect_to_size(rect: Rect, bounds: Size) -> Rect {
  let x = rect.x.min(bounds.width);
  let y = rect.y.min(bounds.height);
  Rect {
    x,
    y,
    width: rect.width.min(bounds.width.saturating_sub(x)),
    height: rect.height.min(bounds.height.saturating_sub(y)),
  }
}

fn intersect_rects(a: Rect, b: Rect) -> Option<Rect> {
  let x = a.x.max(b.x);
  let y = a.y.max(b.y);
  let right = a.x.saturating_add(a.width).min(b.x.saturating_add(b.width));
  let bottom = a
    .y
    .saturating_add(a.height)
    .min(b.y.saturating_add(b.height));
  (right > x && bottom > y).then_some(Rect {
    x,
    y,
    width: right - x,
    height: bottom - y,
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  fn service() -> LayerService {
    let mut service = LayerService::new();
    service.resize_physical(20, 10);
    service.set_group_viewport(
      LayerGroupId::DEFAULT_SESSION,
      Rect {
        x: 0,
        y: 0,
        width: 20,
        height: 10,
      },
      0,
    );
    service
  }

  fn layer_spec(group: LayerGroupId, band: LayerBand, rect: Rect) -> LayerSpec {
    LayerSpec::new(group, band, rect)
  }

  #[test]
  fn orders_layers_by_band_then_group_order_and_sequence() {
    let mut service = service();
    let session = service.create_layer(layer_spec(
      LayerGroupId::DEFAULT_SESSION,
      LayerBand::Session,
      Rect {
        x: 0,
        y: 0,
        width: 2,
        height: 2,
      },
    ));
    let host = service.create_layer(layer_spec(
      LayerGroupId::HOST_CHROME,
      LayerBand::HostChrome,
      Rect {
        x: 0,
        y: 0,
        width: 2,
        height: 2,
      },
    ));
    let overlay = service.create_layer(layer_spec(
      LayerGroupId::OVERLAY,
      LayerBand::Overlay,
      Rect {
        x: 0,
        y: 0,
        width: 2,
        height: 2,
      },
    ));
    let ordered = service.ordered_layers();
    let position = |id| ordered.iter().position(|layer| layer.id == id).unwrap();
    assert!(position(session) < position(host));
    assert!(position(host) < position(overlay));
  }

  #[test]
  fn switches_group_viewports_and_clips_to_physical_bounds() {
    let mut service = service();
    let group = service.create_group(
      Rect {
        x: 18,
        y: 8,
        width: 10,
        height: 10,
      },
      3,
    );
    assert_eq!(
      service.group_viewport(group),
      Rect {
        x: 18,
        y: 8,
        width: 2,
        height: 2
      }
    );
    service.set_group_viewport(
      group,
      Rect {
        x: 5,
        y: 4,
        width: 6,
        height: 3,
      },
      4,
    );
    assert_eq!(
      service.group_viewport(group),
      Rect {
        x: 5,
        y: 4,
        width: 6,
        height: 3
      }
    );
  }

  #[test]
  fn clips_nested_layers_to_every_visible_parent() {
    let mut service = service();
    let root = service.create_layer(layer_spec(
      LayerGroupId::DEFAULT_SESSION,
      LayerBand::Session,
      Rect {
        x: 2,
        y: 2,
        width: 8,
        height: 5,
      },
    ));
    let mut child_spec = layer_spec(
      LayerGroupId::DEFAULT_SESSION,
      LayerBand::Session,
      Rect {
        x: 4,
        y: 3,
        width: 8,
        height: 4,
      },
    );
    child_spec.parent = Some(root);
    let child = service.create_layer(child_spec);
    assert_eq!(
      service.resolved_layer_clip(child),
      Some(Rect {
        x: 4,
        y: 3,
        width: 6,
        height: 4
      })
    );
    assert_eq!(service.descendant_layers(root), vec![child]);
    assert!(service.has_children(root));
  }

  #[test]
  fn rejects_parent_cycles_with_bounded_traversal() {
    let mut service = service();
    let first = service.create_layer(layer_spec(
      LayerGroupId::DEFAULT_SESSION,
      LayerBand::Session,
      Rect {
        x: 1,
        y: 1,
        width: 3,
        height: 3,
      },
    ));
    let second = service.create_layer(layer_spec(
      LayerGroupId::DEFAULT_SESSION,
      LayerBand::Session,
      Rect {
        x: 2,
        y: 2,
        width: 3,
        height: 3,
      },
    ));
    let mut first_spec = service.layer(first).unwrap().spec.clone();
    first_spec.parent = Some(second);
    service.upsert_layer(first, first_spec);
    let mut second_spec = service.layer(second).unwrap().spec.clone();
    second_spec.parent = Some(first);
    service.upsert_layer(second, second_spec);
    assert_eq!(service.resolved_layer_clip(first), None);
    assert_eq!(service.resolved_layer_clip(second), None);
  }

  #[test]
  fn reports_scroll_and_source_geometry() {
    let mut service = service();
    let group = service.create_group(
      Rect {
        x: 5,
        y: 4,
        width: 8,
        height: 5,
      },
      1,
    );
    let mut spec = layer_spec(
      group,
      LayerBand::Session,
      Rect {
        x: 1,
        y: 2,
        width: 4,
        height: 3,
      },
    );
    spec.source_x = 2;
    spec.source_y = 1;
    spec.scroll_x = 3;
    spec.scroll_y = 2;
    let layer = service.create_layer(spec);
    assert_eq!(
      service.layer_geometry(layer).unwrap(),
      LayerGeometry {
        physical_clip: Rect {
          x: 6,
          y: 6,
          width: 4,
          height: 3
        },
        content_origin: (1, 3),
        scroll_x: 3,
        scroll_y: 2,
        source_x: 2,
        source_y: 1,
      }
    );
  }

  #[test]
  fn projects_source_diffs_and_clears_dirty_rows() {
    let mut service = service();
    let root = service.create_layer(layer_spec(
      LayerGroupId::DEFAULT_SESSION,
      LayerBand::Session,
      Rect {
        x: 0,
        y: 0,
        width: 4,
        height: 2,
      },
    ));
    service.begin_cell_source_tracking(LayerGroupId::DEFAULT_SESSION);
    let mut before = CanvasBuffer::new(4, 2);
    before.track_surface(CellSurface(root.0), (0, 0));
    before.set(0, 0, CanvasCell::new("A"));
    let mut after = before.clone();
    after.set(0, 0, CanvasCell::new("B"));
    service.apply_subtree_buffer_diff(root, &before, &after);
    assert_eq!(service.layer_cell(root, 0, 0).unwrap().text, "B");
    assert!(service.layer(root).unwrap().buffer.any_dirty_row());
    service.clear_dirty_tracking();
    assert!(!service.topology_dirty());
    assert!(!service.layer(root).unwrap().buffer.any_dirty_row());
  }

  #[test]
  fn bound_groups_follow_visibility_and_resize_without_changing_order() {
    use tg_service_layout::{DockNode, RegionSize, SplitAxis};
    let mut layout = LayoutService::new();
    layout.resize_physical(20, 10);
    let (left, right) = (layout.allocate_viewport(), layout.allocate_viewport());
    layout.set_dock_tree(Some(DockNode::Slot {
      id: left,
      size: RegionSize::Fill(1),
      visible: true,
    }));
    layout
      .split_region(
        left,
        SplitAxis::Horizontal,
        right,
        RegionSize::Fixed(5),
        false,
      )
      .unwrap();
    let mut layers = LayerService::new();
    layers.begin_frame(&layout);
    let first = layers.create_group(Rect::default(), 3);
    let second = layers.create_group(Rect::default(), 2);
    let unknown = LayerGroupId(999);
    assert!(!layers.has_group(unknown));
    assert!(!layers.bind_group_viewport(unknown, Some(left)));
    assert!(!layers.set_group_order(unknown, 0));
    assert_eq!(layers.group_order_of(unknown), None);
    assert!(layers.bind_group_viewport(first, Some(left)));
    assert!(layers.bind_group_viewport(second, Some(right)));
    let a = layers.create_layer(layer_spec(
      first,
      LayerBand::Session,
      Rect {
        x: 0,
        y: 0,
        width: 15,
        height: 8,
      },
    ));
    let b = layers.create_layer(layer_spec(
      second,
      LayerBand::Session,
      Rect {
        x: 0,
        y: 0,
        width: 5,
        height: 8,
      },
    ));
    layers.begin_frame(&layout);
    assert_eq!(layers.resolved_layer_clip(b).unwrap().x, 15);
    assert_eq!(
      layers
        .ordered_layers()
        .iter()
        .map(|layer| layer.id)
        .collect::<Vec<_>>(),
      [b, a]
    );
    layers.clear_dirty_tracking();
    assert!(layers.set_group_order(first, 3));
    assert!(!layers.topology_dirty());
    assert!(layers.set_group_order(first, 1));
    assert!(layers.topology_dirty());
    assert_eq!(
      layers
        .ordered_layers()
        .iter()
        .map(|layer| layer.id)
        .collect::<Vec<_>>(),
      [a, b]
    );
    layout.set_region_visible(right, false);
    layers.clear_dirty_tracking();
    layers.begin_frame(&layout);
    assert!(layers.topology_dirty());
    assert_eq!(layers.group_viewport(first).width, 20);
    assert_eq!(layers.group_viewport(second), Rect::default());
    assert_eq!(layers.resolved_layer_clip(b), None);
    assert_eq!(layers.group_order_of(first), Some(1));
    layers.clear_dirty_tracking();
    layers.begin_frame(&layout);
    assert!(!layers.topology_dirty());
    layout.set_region_visible(right, true);
    layout.resize_physical(12, 8);
    layers.begin_frame(&layout);
    assert_eq!(layers.resolved_layer_clip(b).unwrap().x, 7);
    assert!(layers.bind_group_viewport(second, None));
    assert_eq!(layers.group_viewport_binding(second), None);
    layout.set_region_visible(right, false);
    layers.begin_frame(&layout);
    assert_eq!(layers.group_viewport(second).x, 7);
  }
}
