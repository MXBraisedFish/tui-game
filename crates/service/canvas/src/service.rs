//! Unified multi-band layer-slice canvas storage, geometry resolution, and low-level drawing.

mod cell_sources;

use std::collections::HashMap;

use tg_core_geometry::{Rect, Size};
use tg_core_style::{CanvasCell, TextColor, TextStyle};
use tg_core_unicode::grapheme_columns;
use tg_service_layout::LayoutService;
use tg_service_rich_text::RichTextSegment;
use tg_service_text_layout::{
  self as text_layout, DrawTextParams, LayoutLine, TextAlign, TextWrapMode,
};

use crate::buffer::CanvasBuffer;
use crate::layer::{
  BackgroundBase, LayerBand, LayerGeometry, LayerGroupId, LayerId, LayerSlice, LayerSpec,
  PointerLayer,
};

const FIRST_DYNAMIC_GROUP_ID: u64 = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
struct LayerGroup {
  viewport: Rect,
  group_order: u32,
  primary_layer: Option<LayerId>,
  composed_override: Option<CanvasBuffer>,
}

/// Unified multi-band layer-slice canvas service anchored on a non-drawable [`BackgroundBase`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanvasService {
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

impl Default for CanvasService {
  fn default() -> Self {
    Self::new()
  }
}

#[allow(dead_code)]
impl CanvasService {
  /// Create a canvas service with an empty physical background base and reserved host groups.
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
    let empty = Rect::default();
    service.ensure_group(LayerGroupId::DEFAULT_SESSION, empty, 0);
    service.ensure_group(LayerGroupId::HOST_CHROME, empty, 0);
    service.ensure_group(LayerGroupId::OVERLAY, empty, 0);
    service.ensure_group(LayerGroupId::SYSTEM_POPUP, empty, 0);
    service
  }

  /// Return the non-drawable physical background base.
  pub fn background(&self) -> &BackgroundBase {
    &self.background
  }

  /// Set the default background color filling uncovered cells of the physical backdrop.
  pub(crate) fn set_background_color(&mut self, color: Option<TextColor>) {
    if self.background.background != color {
      self.background.background = color;
      self.topology_dirty = true;
    }
  }

  /// Resize the physical terminal backdrop and re-clip all registered group viewports.
  pub fn resize_physical(&mut self, width: u16, height: u16) {
    let size = Size { width, height };
    let resized = self.background.size != size;
    self.background.size = size;
    let full = Rect {
      x: 0,
      y: 0,
      width,
      height,
    };
    for (id, group) in &mut self.groups {
      group.composed_override = None;
      if matches!(
        *id,
        LayerGroupId::DEFAULT_SESSION
          | LayerGroupId::HOST_CHROME
          | LayerGroupId::OVERLAY
          | LayerGroupId::SYSTEM_POPUP
      ) && (group.viewport.width == 0 && group.viewport.height == 0 || resized)
      {
        group.viewport = full;
      } else {
        group.viewport = clip_rect_to_size(group.viewport, size);
      }
    }
    if resized {
      self.topology_dirty = true;
    }
  }

  /// Synchronize physical and reserved host group viewports at the start of a frame.
  ///
  /// Preserves layers in other active dynamic session groups so concurrent sessions do not
  /// wipe each other's surfaces.
  pub fn begin_frame(&mut self, layout: &LayoutService) {
    let physical = layout.physical_size();
    let full = Rect {
      x: 0,
      y: 0,
      width: physical.width,
      height: physical.height,
    };
    if self.background.size != physical {
      self.resize_physical(physical.width, physical.height);
    }
    self.ensure_group(
      LayerGroupId::DEFAULT_SESSION,
      layout.developer_viewport_rect(),
      0,
    );
    self.ensure_group(LayerGroupId::HOST_CHROME, full, 0);
    self.ensure_group(LayerGroupId::OVERLAY, full, 0);
    self.ensure_group(LayerGroupId::SYSTEM_POPUP, full, 0);
    for group in self.groups.values_mut() {
      group.composed_override = None;
    }
    self.track_cell_sources = false;
    self.source_backgrounds_resolved = false;
  }

  /// Allocate a new dynamic layer group for an independent session or window.
  pub fn create_group(&mut self, viewport: Rect, group_order: u32) -> LayerGroupId {
    let id = LayerGroupId(self.next_group_id);
    self.next_group_id = self.next_group_id.saturating_add(1);
    self.ensure_group(id, viewport, group_order);
    id
  }

  /// Register or update the viewport and stacking order of `id`.
  pub fn ensure_group(&mut self, id: LayerGroupId, viewport: Rect, group_order: u32) {
    let clipped = clip_rect_to_size(viewport, self.background.size);
    match self.groups.get_mut(&id) {
      Some(group) => {
        if group.viewport != clipped || group.group_order != group_order {
          group.viewport = clipped;
          group.group_order = group_order;
          self.topology_dirty = true;
        }
      }
      None => {
        self.groups.insert(
          id,
          LayerGroup {
            viewport: clipped,
            group_order,
            primary_layer: None,
            composed_override: None,
          },
        );
        self.topology_dirty = true;
      }
    }
  }

  /// Remove `id` and every layer slice belonging to it without disturbing other groups.
  pub(crate) fn remove_group(&mut self, id: LayerGroupId) -> bool {
    let removed = self.groups.remove(&id).is_some();
    let before = self.layers.len();
    self.layers.retain(|_, layer| layer.spec.group != id);
    if removed || self.layers.len() != before {
      self.topology_dirty = true;
    }
    removed
  }

  /// Clear every layer slice owned by `id` while preserving layers in all other groups.
  pub fn clear_group_layers(&mut self, id: LayerGroupId) {
    let before = self.layers.len();
    self.layers.retain(|_, layer| layer.spec.group != id);
    if let Some(group) = self.groups.get_mut(&id) {
      group.primary_layer = None;
      group.composed_override = None;
    }
    if self.layers.len() != before {
      self.topology_dirty = true;
    }
  }

  /// Retain only the layers in `group` satisfying `keep`, leaving all other groups untouched.
  pub fn retain_group_layers(&mut self, group: LayerGroupId, keep: impl Fn(LayerId) -> bool) {
    let before = self.layers.len();
    self
      .layers
      .retain(|id, layer| layer.spec.group != group || keep(*id));
    if let Some(entry) = self.groups.get_mut(&group)
      && let Some(primary) = entry.primary_layer
      && !self.layers.contains_key(&primary)
    {
      entry.primary_layer = None;
    }
    if self.layers.len() != before {
      self.topology_dirty = true;
    }
  }

  /// Return the clipped physical viewport assigned to `id`.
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

  /// Return the within-band stacking order assigned to `id`.
  pub(crate) fn group_order(&self, id: LayerGroupId) -> u32 {
    self
      .groups
      .get(&id)
      .map(|group| group.group_order)
      .unwrap_or(0)
  }

  /// Ensure that `group` has a fresh, cleared primary `"base"` layer slice covering its viewport.
  ///
  /// The primary layer always sits at the bottom of its session group (`layer_order = i32::MIN`)
  /// while remaining a normal unified [`LayerSlice`] above the non-drawable [`BackgroundBase`].
  ///
  /// # Arguments
  ///
  /// * `group` - The session or host group owning the primary layer.
  /// * `band` - The host compositing band for the layer.
  /// * `band_priority` - The priority within `band`.
  /// * `opaque` - Whether unwritten cells cover lower layers.
  /// * `background` - Optional default background color for unwritten cells.
  pub fn ensure_primary_layer(
    &mut self,
    group: LayerGroupId,
    band: LayerBand,
    band_priority: u16,
    opaque: bool,
    background: Option<TextColor>,
  ) -> LayerId {
    if !self.groups.contains_key(&group) {
      let full = Rect {
        x: 0,
        y: 0,
        width: self.background.size.width,
        height: self.background.size.height,
      };
      self.ensure_group(group, full, 0);
    }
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
    spec.hit_rank = 0;

    let id = match self
      .groups
      .get(&group)
      .and_then(|entry| entry.primary_layer)
    {
      Some(existing) if self.layers.contains_key(&existing) => self.upsert_layer(existing, spec),
      _ => {
        let created = self.create_layer(spec);
        if let Some(entry) = self.groups.get_mut(&group) {
          entry.primary_layer = Some(created);
        }
        created
      }
    };
    if let Some(entry) = self.groups.get_mut(&group)
      && entry.composed_override.take().is_some()
    {
      self.topology_dirty = true;
    }
    id
  }

  /// Return the primary `"base"` layer slice identity for `group`, if provisioned.
  pub fn primary_layer(&self, group: LayerGroupId) -> Option<LayerId> {
    self
      .groups
      .get(&group)
      .and_then(|entry| entry.primary_layer)
      .filter(|id| self.layers.contains_key(id))
  }

  /// Store a post-composition buffer override for `group` (for example after canvas-wide shaders).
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

  /// Create a new unified layer slice with a globally unique [`LayerId`].
  pub fn create_layer(&mut self, spec: LayerSpec) -> LayerId {
    let id = LayerId(self.next_layer_id);
    self.next_layer_id = self.next_layer_id.saturating_add(1);
    self.upsert_layer(id, spec)
  }

  /// Create a child layer slice clipped to `clip` under `parent`, inheriting `parent`'s group
  /// and host compositing band.
  ///
  /// # Arguments
  ///
  /// * `parent` - The parent layer slice owning the child.
  /// * `clip` - The ancestor-clipped physical rectangle of the child.
  /// * `origin` - The signed physical position of child logical coordinate `(0, 0)`.
  /// * `hit_rank` - The pointer surface rank inherited by controls drawn inside the child.
  /// * `background` - Optional default background color for unwritten cells in the child.
  /// * `opaque` - Whether unwritten cells cover lower layers.
  pub fn create_embedded_layer(
    &mut self,
    parent: LayerId,
    clip: Rect,
    origin: (i32, i32),
    hit_rank: usize,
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
    spec.visible = true;
    spec.opaque = opaque;
    spec.background = background;
    spec.event_passthrough = parent_spec.event_passthrough;
    spec.hit_rank = hit_rank;
    spec.parent = Some(parent);
    Some(self.create_layer(spec))
  }

  /// Create or reset `id` with `spec`, reusing its backing buffer when dimensions match.
  pub fn upsert_layer(&mut self, id: LayerId, spec: LayerSpec) -> LayerId {
    if !self.groups.contains_key(&spec.group) {
      let full = Rect {
        x: 0,
        y: 0,
        width: self.background.size.width,
        height: self.background.size.height,
      };
      self.ensure_group(spec.group, full, 0);
    }
    let sequence = self.next_sequence;
    self.next_sequence = self.next_sequence.saturating_add(1);
    let width = spec.content_size.width;
    let height = spec.content_size.height;

    match self.layers.get_mut(&id) {
      Some(existing) => {
        if existing.spec != spec {
          self.topology_dirty = true;
        }
        if existing.buffer.width() != width || existing.buffer.height() != height {
          existing.buffer.resize(width, height);
        } else {
          existing.buffer.clear();
        }
        existing.spec = spec;
        existing.sequence = sequence;
        if self.track_cell_sources && existing.spec.visible {
          existing.buffer.track_surface(
            crate::CellSurface(id),
            (
              i32::from(existing.spec.source_x),
              i32::from(existing.spec.source_y),
            ),
          );
        }
      }
      None => {
        let mut buffer = CanvasBuffer::new(width, height);
        if self.track_cell_sources && spec.visible {
          buffer.track_surface(
            crate::CellSurface(id),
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

  /// Remove `id` from the canvas, returning whether it existed.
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

  /// Return immutable access to one layer slice.
  pub fn layer(&self, id: LayerId) -> Option<&LayerSlice> {
    self.layers.get(&id)
  }

  /// Return mutable access to one layer slice.
  pub fn layer_mut(&mut self, id: LayerId) -> Option<&mut LayerSlice> {
    self.layers.get_mut(&id)
  }

  /// Clear all cells in `id`'s backing buffer while retaining its geometry and stacking spec.
  pub fn clear_layer(&mut self, id: LayerId) -> bool {
    let Some(layer) = self.layers.get_mut(&id) else {
      return false;
    };
    layer.buffer.clear();
    true
  }

  /// Toggle visibility of `id` without discarding its backing buffer or tracked source cells.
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

  /// Update whether empty positions on `id` pass pointer events through to lower layers.
  pub fn set_layer_event_passthrough(&mut self, id: LayerId, event_passthrough: bool) -> bool {
    let Some(layer) = self.layers.get_mut(&id) else {
      return false;
    };
    layer.spec.event_passthrough = event_passthrough;
    true
  }

  /// Return whether per-layer cell source tracking is active for the current frame.
  pub(crate) fn is_tracking_cell_sources(&self) -> bool {
    self.track_cell_sources
  }

  /// Return the logical source offset `(source_x, source_y)` of `id`, when present.
  pub fn layer_source_origin(&self, id: LayerId) -> Option<(i32, i32)> {
    let layer = self.layers.get(&id)?;
    Some((
      i32::from(layer.spec.source_x),
      i32::from(layer.spec.source_y),
    ))
  }

  /// Read one cell directly from `layer`'s backing buffer.
  pub fn layer_cell(&self, layer: LayerId, x: u16, y: u16) -> Option<&CanvasCell> {
    self.layers.get(&layer)?.buffer.get(x, y)
  }

  /// Return all layers in deterministic global compositing order.
  ///
  /// Sort key: `(band, band_priority, group_order, layer_order, sequence)`.
  pub fn ordered_layers(&self) -> Vec<&LayerSlice> {
    let mut layers: Vec<&LayerSlice> = self.layers.values().collect();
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

  /// Return all layers belonging to `group` in deterministic within-group compositing order.
  pub fn ordered_group_layers(&self, group: LayerGroupId) -> Vec<&LayerSlice> {
    let mut layers: Vec<&LayerSlice> = self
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

  /// Return all visible descendant layers whose ancestor chain reaches `root`, in compositing order.
  pub fn layer_descendants(&self, root: LayerId) -> Vec<LayerId> {
    self
      .ordered_layers()
      .into_iter()
      .filter(|layer| layer.spec.visible && self.is_descendant_of(layer.id, root))
      .map(|layer| layer.id)
      .collect()
  }

  fn is_descendant_of(&self, candidate: LayerId, ancestor: LayerId) -> bool {
    let mut current = self
      .layers
      .get(&candidate)
      .and_then(|layer| layer.spec.parent);
    let mut visited = 0usize;
    while let Some(parent) = current {
      if parent == ancestor {
        return true;
      }
      visited += 1;
      if visited > self.layers.len() {
        break;
      }
      current = self.layers.get(&parent).and_then(|layer| layer.spec.parent);
    }
    false
  }

  /// Composite a visible child layer into `parent`'s buffer while preserving original cell sources.
  ///
  /// Used when a parent layer interleaves drawing commands both before and after an embedded child.
  pub fn flatten_layer_into(&mut self, child: LayerId, parent: LayerId) -> bool {
    if child == parent {
      return false;
    }
    let Some(child_geom) = self.layer_geometry(child) else {
      return false;
    };
    let Some(parent_geom) = self.layer_geometry(parent) else {
      return false;
    };
    let Some(child_snapshot) = self.layers.get(&child) else {
      return false;
    };
    if !child_snapshot.spec.visible {
      return false;
    }
    let Some(overlap) = intersect_rects(child_geom.physical_clip, parent_geom.physical_clip) else {
      return true;
    };
    let child_viewport = self.group_viewport(child_snapshot.spec.group);
    let child_phys_x = i32::from(child_viewport.x) + i32::from(child_snapshot.spec.rect.x);
    let child_phys_y = i32::from(child_viewport.y) + i32::from(child_snapshot.spec.rect.y);
    let Some(parent_group) = self.layers.get(&parent).map(|layer| layer.spec.group) else {
      return false;
    };
    let parent_viewport = self.group_viewport(parent_group);
    let [Some(child_snapshot), Some(parent_layer)] =
      self.layers.get_disjoint_mut([&child, &parent])
    else {
      return false;
    };
    if !parent_layer.spec.visible {
      return false;
    }
    let parent_phys_x = i32::from(parent_viewport.x) + i32::from(parent_layer.spec.rect.x);
    let parent_phys_y = i32::from(parent_viewport.y) + i32::from(parent_layer.spec.rect.y);

    for py in overlap.y..overlap.y.saturating_add(overlap.height) {
      let src_y = (i32::from(py) - child_phys_y + i32::from(child_snapshot.spec.scroll_y)) as u16;
      if !child_snapshot.spec.opaque && !child_snapshot.buffer.is_row_written(src_y) {
        continue;
      }
      let dst_y = (i32::from(py) - parent_phys_y + i32::from(parent_layer.spec.scroll_y)) as u16;
      for px in overlap.x..overlap.x.saturating_add(overlap.width) {
        let src_x = (i32::from(px) - child_phys_x + i32::from(child_snapshot.spec.scroll_x)) as u16;
        let written = child_snapshot.buffer.is_written(src_x, src_y);
        if !child_snapshot.spec.opaque && !written {
          continue;
        }
        let Some(src_cell) = child_snapshot.buffer.get(src_x, src_y) else {
          continue;
        };
        let dst_x = (i32::from(px) - parent_phys_x + i32::from(parent_layer.spec.scroll_x)) as u16;
        let mut cell = src_cell.clone();
        if !written {
          cell.text.clear();
        }
        if cell.style.background.is_none() {
          cell.style.background = child_snapshot.spec.background;
        }
        if matches!(cell.style.background, Some(TextColor::Transparent)) {
          cell.style.background = parent_layer
            .buffer
            .get(dst_x, dst_y)
            .and_then(|existing| existing.style.background);
        }
        let source = child_snapshot.buffer.cell_source(src_x, src_y);
        parent_layer
          .buffer
          .set_composited(dst_x, dst_y, cell, source);
      }
    }
    true
  }

  /// Write styled text into `layer` at the position carried by `params`.
  pub fn draw_text(&mut self, layer: LayerId, params: &DrawTextParams) -> bool {
    self.draw_text_at(layer, i32::from(params.x), i32::from(params.y), params)
  }

  /// Write styled text into `layer` at signed layer-logical coordinates `(x, y)`.
  pub fn draw_text_at(&mut self, layer: LayerId, x: i32, y: i32, params: &DrawTextParams) -> bool {
    let Some((buffer, bx, by)) = self.layer_write_target(layer, x, y) else {
      return false;
    };
    draw_text_params_to(buffer, bx, by, params);
    true
  }

  /// Write a single-line pre-styled text run into `layer` at signed layer-logical coordinates.
  pub fn draw_styled_text(
    &mut self,
    layer: LayerId,
    x: i32,
    y: i32,
    text: &str,
    style: TextStyle,
  ) -> bool {
    let Some((buffer, bx, by)) = self.layer_write_target(layer, x, y) else {
      return false;
    };
    styled_text_to(buffer, bx, by, text, style);
    true
  }

  /// Write pre-laid-out styled lines into `layer` at signed layer-logical coordinates.
  pub fn draw_layout_lines(
    &mut self,
    layer: LayerId,
    x: i32,
    y: i32,
    align: TextAlign,
    lines: &[LayoutLine],
  ) -> bool {
    let Some((buffer, bx, by)) = self.layer_write_target(layer, x, y) else {
      return false;
    };
    draw_layout_lines_to(buffer, bx, by, align, lines);
    true
  }

  /// Lay out and write rich-text segments into `layer` at signed layer-logical coordinates.
  pub fn draw_rich_text_segments_at(
    &mut self,
    layer: LayerId,
    x: i32,
    y: i32,
    segments: &[RichTextSegment],
    params: &DrawTextParams,
  ) -> bool {
    let Some((buffer, bx, by)) = self.layer_write_target(layer, x, y) else {
      return false;
    };
    let lines = text_layout::layout_rich_text_segments(segments, params);
    draw_layout_lines_to(buffer, bx, by, params.line_align, &lines);
    true
  }

  /// Fill a clipped rectangle in `layer` with a printable ASCII character.
  pub fn fill_ascii_rect(
    &mut self,
    layer: LayerId,
    origin: (i32, i32),
    size: (u16, u16),
    character: char,
    style: TextStyle,
  ) -> bool {
    if character != ' ' && !character.is_ascii_graphic() {
      return false;
    }
    let Some((buffer, x, y)) = self.layer_write_target(layer, origin.0, origin.1) else {
      return false;
    };
    let left = x.clamp(0, i32::from(buffer.width())) as u16;
    let top = y.clamp(0, i32::from(buffer.height())) as u16;
    let right = x
      .saturating_add(i32::from(size.0))
      .clamp(0, i32::from(buffer.width())) as u16;
    let bottom = y
      .saturating_add(i32::from(size.1))
      .clamp(0, i32::from(buffer.height())) as u16;
    let mut encoded = [0; 4];
    let glyph = character.encode_utf8(&mut encoded);
    for row in top..bottom {
      for column in left..right {
        let resolved = resolve_background(style, buffer, column, row);
        buffer.set(column, row, CanvasCell::styled(&*glyph, resolved));
      }
    }
    true
  }

  /// Write one styled cell directly into `layer` at layer-logical coordinates `(x, y)`.
  pub fn set_cell(&mut self, layer: LayerId, x: u16, y: u16, cell: CanvasCell) -> bool {
    let Some((buffer, bx, by)) = self.layer_write_target(layer, i32::from(x), i32::from(y)) else {
      return false;
    };
    let (Ok(ux), Ok(uy)) = (u16::try_from(bx), u16::try_from(by)) else {
      return true;
    };
    buffer.set(ux, uy, cell);
    true
  }

  /// Erase a rectangular region inside `layer` at signed layer-logical coordinates.
  pub fn erase_rect(&mut self, layer: LayerId, x: i32, y: i32, width: u16, height: u16) -> bool {
    let Some((buffer, bx, by)) = self.layer_write_target(layer, x, y) else {
      return false;
    };
    erase_rect_from(buffer, bx, by, width, height);
    true
  }

  fn layer_write_target(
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

  /// Return the visible physical rectangle of `id` after viewport, ancestor, and screen clipping.
  pub fn resolved_layer_clip(&self, id: LayerId) -> Option<Rect> {
    let mut current = id;
    let mut resolved = None;

    // A valid parent chain cannot contain more layers than the canvas. Stop after that many
    // steps to reject cycles without allocating a visited set for each clip query.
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
      let screen = Rect {
        x: 0,
        y: 0,
        width: self.background.size.width,
        height: self.background.size.height,
      };
      let layer_clip = intersect_rects(raw, viewport)?;
      let physical_clip = intersect_rects(layer_clip, screen)?;
      resolved = Some(match resolved {
        Some(child_clip) => intersect_rects(physical_clip, child_clip)?,
        None => physical_clip,
      });

      let Some(parent) = layer.spec.parent else {
        return resolved;
      };
      current = parent;
    }

    None
  }

  /// Resolve the physical clip rect, logical content origin, and hit rank for `id`.
  pub fn layer_geometry(&self, id: LayerId) -> Option<LayerGeometry> {
    let layer = self.layers.get(&id)?;
    let physical_clip = self.resolved_layer_clip(id)?;
    let viewport = self.group_viewport(layer.spec.group);
    let content_origin = (
      i32::from(viewport.x) + i32::from(layer.spec.rect.x)
        - i32::from(layer.spec.source_x)
        - i32::from(layer.spec.scroll_x),
      i32::from(viewport.y) + i32::from(layer.spec.rect.y)
        - i32::from(layer.spec.source_y)
        - i32::from(layer.spec.scroll_y),
    );
    Some(LayerGeometry {
      physical_clip,
      content_origin,
      hit_rank: layer.spec.hit_rank,
    })
  }

  /// Resolve a layer-local rectangle into clipped physical coordinates, logical origin, and rank.
  pub fn layer_hit_rect(&self, id: LayerId, local_rect: Rect) -> Option<(Rect, (i32, i32), usize)> {
    self.layer_hit_rect_at(
      id,
      (i32::from(local_rect.x), i32::from(local_rect.y)),
      Size {
        width: local_rect.width,
        height: local_rect.height,
      },
    )
  }

  /// Resolve a signed layer-local rectangle into clipped physical coordinates, origin, and rank.
  pub fn layer_hit_rect_at(
    &self,
    id: LayerId,
    position: (i32, i32),
    size: Size,
  ) -> Option<(Rect, (i32, i32), usize)> {
    let geom = self.layer_geometry(id)?;
    let px = i64::from(geom.content_origin.0) + i64::from(position.0);
    let py = i64::from(geom.content_origin.1) + i64::from(position.1);
    let right = px + i64::from(size.width);
    let bottom = py + i64::from(size.height);

    let clip_left = i64::from(geom.physical_clip.x);
    let clip_top = i64::from(geom.physical_clip.y);
    let clip_right = clip_left + i64::from(geom.physical_clip.width);
    let clip_bottom = clip_top + i64::from(geom.physical_clip.height);

    let x1 = px.max(clip_left);
    let y1 = py.max(clip_top);
    let x2 = right.min(clip_right);
    let y2 = bottom.min(clip_bottom);
    if x2 <= x1 || y2 <= y1 {
      return None;
    }
    Some((
      Rect {
        x: x1 as u16,
        y: y1 as u16,
        width: (x2 - x1) as u16,
        height: (y2 - y1) as u16,
      },
      geom.content_origin,
      geom.hit_rank,
    ))
  }

  /// Export pointer geometry for every visible layer in bottom-to-top compositing order.
  pub fn pointer_layers(&self) -> Vec<PointerLayer> {
    let mut result = Vec::new();
    for layer in self.ordered_layers() {
      let Some(geom) = self.layer_geometry(layer.id) else {
        continue;
      };
      result.push(PointerLayer {
        id: layer.id,
        group: layer.spec.group,
        band: layer.spec.band,
        rect: geom.physical_clip,
        origin: geom.content_origin,
        event_passthrough: layer.spec.event_passthrough,
        hit_rank: geom.hit_rank,
      });
    }
    result
  }

  /// Return visible layers covering `(physical_x, physical_y)` from top to bottom.
  ///
  /// Stops descending once an opaque (non-passthrough) layer covers the point. Coordinates
  /// returned alongside each [`LayerId`] are in that layer's logical coordinate space.
  pub(crate) fn pointer_layers_at(
    &self,
    physical_x: u16,
    physical_y: u16,
  ) -> Vec<(LayerId, u16, u16)> {
    let mut hits = Vec::new();
    for layer in self.pointer_layers().into_iter().rev() {
      if !layer.rect.contains(physical_x, physical_y) {
        continue;
      }
      let local_x = i32::from(physical_x) - layer.origin.0;
      let local_y = i32::from(physical_y) - layer.origin.1;
      if let (Ok(lx), Ok(ly)) = (u16::try_from(local_x), u16::try_from(local_y)) {
        hits.push((layer.id, lx, ly));
      }
      if !layer.event_passthrough {
        break;
      }
    }
    hits
  }

  /// Report whether layer topology, viewports, or backdrop changed since the last reset.
  pub fn topology_dirty(&self) -> bool {
    self.topology_dirty
  }

  /// Clear topology and per-layer dirty-row markers after presentation consumes them.
  pub fn clear_dirty_tracking(&mut self) {
    self.topology_dirty = false;
    for layer in self.layers.values_mut() {
      layer.buffer.clear_dirty_rows();
    }
  }

  /// Request a forced full presentation on the next frame.
  pub fn request_render(&mut self) {
    self.force_full_redraw = true;
    self.topology_dirty = true;
  }

  /// Take and clear the pending forced full-render flag.
  pub fn take_render_requested(&mut self) -> bool {
    std::mem::replace(&mut self.force_full_redraw, false)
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
  let x1 = a.x.max(b.x);
  let y1 = a.y.max(b.y);
  let x2 = a.x.saturating_add(a.width).min(b.x.saturating_add(b.width));
  let y2 = a
    .y
    .saturating_add(a.height)
    .min(b.y.saturating_add(b.height));
  (x2 > x1 && y2 > y1).then_some(Rect {
    x: x1,
    y: y1,
    width: x2 - x1,
    height: y2 - y1,
  })
}

fn draw_text_params_to(buffer: &mut CanvasBuffer, x: i32, y: i32, params: &DrawTextParams) {
  if let Some(text) = params.direct_plain_text()
    && params.max_width.is_none()
    && params.max_height.is_none()
    && params.line_align == TextAlign::Left
    && !text.contains('\r')
  {
    let has_newline = text.contains('\n');
    if !has_newline {
      styled_text_to(buffer, x, y, text, params.text_style());
      return;
    }
    if params.wrap_mode != TextWrapMode::None {
      let style = params.text_style();
      for (line_idx, line) in text.split('\n').enumerate() {
        let row_y = y.saturating_add(i32::try_from(line_idx).unwrap_or(i32::MAX));
        if row_y >= i32::from(buffer.height()) {
          break;
        }
        styled_text_to(buffer, x, row_y, line, style);
      }
      return;
    }
  }
  let lines = text_layout::layout_text_lines(params);
  draw_layout_lines_to(buffer, x, y, params.line_align, &lines);
}

fn write_grapheme_run<'a>(
  buffer: &mut CanvasBuffer,
  mut cursor_x: i32,
  uy: u16,
  items: impl Iterator<Item = (&'a str, usize, TextStyle)>,
) {
  let buffer_width = i32::from(buffer.width());
  for (text, width, style) in items {
    if cursor_x >= buffer_width {
      break;
    }
    if width == 0 {
      if let Ok(visible_x) = u16::try_from(cursor_x)
        && visible_x < buffer.width()
      {
        let final_style = resolve_background(style, buffer, visible_x, uy);
        buffer.set(visible_x, uy, CanvasCell::styled(text, final_style));
      }
      continue;
    }
    let gw = i32::try_from(width).unwrap_or(i32::MAX);
    let next_x = cursor_x.saturating_add(gw);
    if next_x <= 0 || cursor_x < 0 {
      cursor_x = next_x;
      continue;
    }
    if next_x > buffer_width {
      break;
    }
    let visible_x = cursor_x as u16;
    let final_style = resolve_background(style, buffer, visible_x, uy);
    buffer.set(visible_x, uy, CanvasCell::styled(text, final_style));
    for offset in 1..width {
      buffer.set(
        visible_x.saturating_add(offset as u16),
        uy,
        CanvasCell::continuation(),
      );
    }
    cursor_x = next_x;
  }
}

fn styled_text_to(buffer: &mut CanvasBuffer, x: i32, y: i32, text: &str, style: TextStyle) {
  let Ok(uy) = u16::try_from(y) else {
    return;
  };
  if uy >= buffer.height() || text.is_empty() || x >= i32::from(buffer.width()) {
    return;
  }

  // Printable ASCII fast path: zero Unicode segmentation, zero heap allocations.
  if text.is_ascii() && text.bytes().all(|b| b >= 0x20 && b != 0x7F) {
    let bytes = text.as_bytes();
    let skip = if x < 0 { x.unsigned_abs() as usize } else { 0 };
    if skip >= bytes.len() {
      return;
    }
    let dst_x = x.max(0) as u16;
    buffer.write_ascii_span(dst_x, uy, &bytes[skip..], style);
    return;
  }

  write_grapheme_run(
    buffer,
    x,
    uy,
    grapheme_columns(text).map(|(grapheme, width)| (grapheme, width, style)),
  );
}

fn draw_layout_lines_to(
  buffer: &mut CanvasBuffer,
  x: i32,
  y: i32,
  align: TextAlign,
  lines: &[LayoutLine],
) {
  let block_width = lines.iter().map(|line| line.width).max().unwrap_or(0);
  let block_width = i32::try_from(block_width).unwrap_or(i32::MAX);
  let buffer_height = buffer.height();

  for (line_index, line) in lines.iter().enumerate() {
    let cursor_y = y.saturating_add(i32::try_from(line_index).unwrap_or(i32::MAX));
    let Ok(uy) = u16::try_from(cursor_y) else {
      continue;
    };
    if uy >= buffer_height {
      break;
    }
    let line_width = i32::try_from(line.width).unwrap_or(i32::MAX);
    let offset = match align {
      TextAlign::Left => 0,
      TextAlign::Center => block_width.saturating_sub(line_width) / 2,
      TextAlign::Right => block_width.saturating_sub(line_width),
    };
    write_grapheme_run(
      buffer,
      x.saturating_add(offset),
      uy,
      line
        .items
        .iter()
        .map(|item| (item.text.as_str(), item.width, item.style)),
    );
  }
}

fn erase_rect_from(buffer: &mut CanvasBuffer, x: i32, y: i32, width: u16, height: u16) {
  let left = x.max(0).min(i32::from(buffer.width()));
  let top = y.max(0).min(i32::from(buffer.height()));
  let right = x
    .saturating_add(i32::from(width))
    .max(0)
    .min(i32::from(buffer.width()));
  let bottom = y
    .saturating_add(i32::from(height))
    .max(0)
    .min(i32::from(buffer.height()));
  for row in top..bottom {
    for column in left..right {
      buffer.erase(column as u16, row as u16);
    }
  }
}

fn resolve_background(mut style: TextStyle, buffer: &CanvasBuffer, x: u16, y: u16) -> TextStyle {
  if matches!(style.background, Some(TextColor::Transparent))
    && buffer.is_written(x, y)
    && let Some(existing) = buffer.get(x, y)
  {
    style.background = existing.style.background;
  }
  style
}

#[cfg(test)]
mod tests {
  use super::*;
  use tg_core_style::TerminalColor;
  use tg_service_rich_text::{RichTextParams, TextMode};

  #[test]
  fn concurrent_session_groups_retain_layers_without_wiping_each_other() {
    let mut canvas = CanvasService::new();
    canvas.resize_physical(40, 10);

    let left_group = canvas.create_group(
      Rect {
        x: 0,
        y: 1,
        width: 20,
        height: 9,
      },
      0,
    );
    let right_group = canvas.create_group(
      Rect {
        x: 20,
        y: 1,
        width: 20,
        height: 9,
      },
      1,
    );

    let left_primary = canvas.ensure_primary_layer(left_group, LayerBand::Session, 0, true, None);
    let right_primary = canvas.ensure_primary_layer(right_group, LayerBand::Session, 0, true, None);
    assert!(canvas.draw_styled_text(left_primary, 0, 0, "LEFT", TextStyle::default()));
    assert!(canvas.draw_styled_text(right_primary, 0, 0, "RIGHT", TextStyle::default()));

    // Clearing right_group must not touch left_group.
    canvas.clear_group_layers(right_group);
    assert!(canvas.layer(right_primary).is_none());
    assert_eq!(canvas.layer_cell(left_primary, 0, 0).unwrap().text, "L");
  }

  #[test]
  fn global_band_and_priority_ordering_enforces_host_preemption() {
    let mut canvas = CanvasService::new();
    canvas.resize_physical(20, 10);
    let rect = Rect {
      x: 0,
      y: 0,
      width: 20,
      height: 10,
    };

    // Insert in reverse order and give Session an extreme layer_order.
    let popup = canvas.create_layer(LayerSpec::new(
      LayerGroupId::SYSTEM_POPUP,
      LayerBand::SystemPopup,
      rect,
    ));
    let mut overlay_copy = LayerSpec::new(LayerGroupId::OVERLAY, LayerBand::Overlay, rect);
    overlay_copy.band_priority = 40;
    let copy_layer = canvas.create_layer(overlay_copy);
    let mut overlay_saver = LayerSpec::new(LayerGroupId::OVERLAY, LayerBand::Overlay, rect);
    overlay_saver.band_priority = 25;
    let saver_layer = canvas.create_layer(overlay_saver);
    let chrome = canvas.create_layer(LayerSpec::new(
      LayerGroupId::HOST_CHROME,
      LayerBand::HostChrome,
      rect,
    ));
    let mut session = LayerSpec::new(LayerGroupId::DEFAULT_SESSION, LayerBand::Session, rect);
    session.layer_order = i32::MAX;
    let session_layer = canvas.create_layer(session);

    let ids: Vec<LayerId> = canvas.ordered_layers().into_iter().map(|l| l.id).collect();
    assert_eq!(
      ids,
      vec![session_layer, chrome, saver_layer, copy_layer, popup]
    );
  }

  #[test]
  fn parent_child_clipping_and_pointer_passthrough_respect_bounds() {
    let mut canvas = CanvasService::new();
    canvas.resize_physical(20, 10);
    let parent = canvas.create_layer(LayerSpec::new(
      LayerGroupId::DEFAULT_SESSION,
      LayerBand::Session,
      Rect {
        x: 2,
        y: 2,
        width: 6,
        height: 4,
      },
    ));
    let mut child_spec = LayerSpec::new(
      LayerGroupId::DEFAULT_SESSION,
      LayerBand::Session,
      Rect {
        x: 5,
        y: 3,
        width: 10,
        height: 5,
      },
    );
    child_spec.parent = Some(parent);
    child_spec.layer_order = 1;
    child_spec.event_passthrough = true;
    let child = canvas.create_layer(child_spec);

    assert_eq!(
      canvas.resolved_layer_clip(child),
      Some(Rect {
        x: 5,
        y: 3,
        width: 3,
        height: 3,
      })
    );
    assert_eq!(
      canvas.pointer_layers_at(6, 4),
      vec![(child, 1, 1), (parent, 4, 2)]
    );
  }

  #[test]
  fn parent_clip_cycle_is_rejected_without_traversing_forever() {
    let mut canvas = CanvasService::new();
    canvas.resize_physical(4, 2);
    let first = canvas.create_layer(LayerSpec::new(
      LayerGroupId::DEFAULT_SESSION,
      LayerBand::Session,
      Rect {
        x: 0,
        y: 0,
        width: 4,
        height: 2,
      },
    ));
    let second = canvas.create_layer(LayerSpec::new(
      LayerGroupId::DEFAULT_SESSION,
      LayerBand::Session,
      Rect {
        x: 0,
        y: 0,
        width: 4,
        height: 2,
      },
    ));
    canvas.layer_mut(first).unwrap().spec.parent = Some(second);
    canvas.layer_mut(second).unwrap().spec.parent = Some(first);

    assert_eq!(canvas.resolved_layer_clip(first), None);
    assert_eq!(canvas.resolved_layer_clip(second), None);
  }

  #[test]
  fn unified_text_mode_and_transparent_background_match_measurement() {
    let mut canvas = CanvasService::new();
    canvas.resize_physical(20, 4);
    let layer = canvas.ensure_primary_layer(
      LayerGroupId::DEFAULT_SESSION,
      LayerBand::Session,
      0,
      true,
      None,
    );
    let blue = TextColor::Terminal(TerminalColor::Blue);
    assert!(canvas.fill_ascii_rect(
      layer,
      (0, 0),
      (10, 1),
      ' ',
      TextStyle {
        background: Some(blue),
        ..Default::default()
      },
    ));
    let mut rich_params = RichTextParams::default();
    rich_params.values.insert("k".into(), "OK".into());
    let params = DrawTextParams {
      text: "{value:k}".into(),
      text_mode: TextMode::Auto,
      params: Some(rich_params),
      bg: Some(TextColor::Transparent),
      ..Default::default()
    };
    let formatted = params.host_formatted();
    assert!(canvas.draw_text_at(layer, 1, 0, formatted.as_ref()));
    let cell = canvas.layer_cell(layer, 1, 0).unwrap();
    assert_eq!(cell.text, "O");
    assert_eq!(cell.style.background, Some(blue));
  }
}
