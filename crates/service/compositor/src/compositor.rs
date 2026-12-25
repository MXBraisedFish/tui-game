//! Multi-band unified layer-slice composition over a non-drawable background base.

use std::collections::HashSet;

use tg_core_geometry::Rect;
use tg_core_style::{CanvasCell, ComposedCell, ComposedFrame, TextColor};
use tg_core_unicode::grapheme_columns;
use tg_service_canvas::{CanvasBuffer, CellSource, CellSurface};
use tg_service_layer::{LayerBand, LayerGroupId, LayerId, LayerService, LayerSlice};

trait CompositionTarget {
  fn background(&self, x: u16, y: u16) -> Option<Option<TextColor>>;
  fn write(&mut self, x: u16, y: u16, cell: CanvasCell, source: Option<CellSource>);
}

struct PresentationGrid<'a> {
  cells: &'a mut [ComposedCell],
  width: u16,
  height: u16,
}

#[inline]
const fn neutralized_space(background: Option<TextColor>) -> CanvasCell {
  let mut cell = CanvasCell::blank();
  cell.style.background = background;
  cell
}

fn clip_wide_cell(cell: &mut CanvasCell, px: u16, clip_left: u16, clip_right: u16) {
  if cell.is_continuation() && px == clip_left {
    // Clip a wide grapheme whose head sits left of the visible clip edge.
    *cell = CanvasCell::blank();
    cell.text.clear();
  } else if !cell.is_continuation() {
    let width = grapheme_width(&cell.text);
    if width > 1 && px.saturating_add(width as u16) > clip_right {
      *cell = CanvasCell::blank();
      cell.text.clear();
    }
  }
}

impl PresentationGrid<'_> {
  fn index(&self, x: u16, y: u16) -> Option<usize> {
    (x < self.width && y < self.height)
      .then(|| usize::from(y) * usize::from(self.width) + usize::from(x))
  }

  fn clear_split_wide_neighbors(&mut self, x: u16, y: u16, writing_continuation: bool) {
    let Some(index) = self.index(x, y) else {
      return;
    };
    let row_base = usize::from(y) * usize::from(self.width);
    let overwritten_bg = match &self.cells[index] {
      ComposedCell::Text(cell) => cell.style.background,
      ComposedCell::Empty => None,
    };

    if !writing_continuation
      && matches!(&self.cells[index], ComposedCell::Text(cell) if cell.is_continuation())
    {
      let mut col = x;
      while col > 0 {
        col -= 1;
        let left_idx = row_base + usize::from(col);
        let ComposedCell::Text(left_cell) = &self.cells[left_idx] else {
          break;
        };
        let was_cont = left_cell.is_continuation();
        let bg = left_cell.style.background;
        self.cells[left_idx] = ComposedCell::Text(neutralized_space(bg));
        if !was_cont {
          break;
        }
      }
    }

    let mut col = x.saturating_add(1);
    while col < self.width {
      let right_idx = row_base + usize::from(col);
      let ComposedCell::Text(right_cell) = &self.cells[right_idx] else {
        break;
      };
      if !right_cell.is_continuation() {
        break;
      }
      let bg = right_cell.style.background.or(overwritten_bg);
      self.cells[right_idx] = ComposedCell::Text(neutralized_space(bg));
      col += 1;
    }
  }
}

impl CompositionTarget for PresentationGrid<'_> {
  fn background(&self, x: u16, y: u16) -> Option<Option<TextColor>> {
    self.index(x, y).map(|index| match &self.cells[index] {
      ComposedCell::Text(cell) => cell.style.background,
      ComposedCell::Empty => None,
    })
  }

  fn write(&mut self, x: u16, y: u16, mut cell: CanvasCell, _source: Option<CellSource>) {
    // Presentation needs a physical space; completed-frame queries retain logical empty text.
    if cell.text.is_empty() && !cell.is_continuation() {
      cell.text.push(' ');
    }
    if let Some(index) = self.index(x, y) {
      self.clear_split_wide_neighbors(x, y, cell.is_continuation());
      self.cells[index] = ComposedCell::Text(cell);
    }
  }
}

impl CompositionTarget for CanvasBuffer {
  fn background(&self, x: u16, y: u16) -> Option<Option<TextColor>> {
    self.get(x, y).map(|cell| cell.style.background)
  }

  fn write(&mut self, x: u16, y: u16, cell: CanvasCell, source: Option<CellSource>) {
    self.set_composited(x, y, cell, source);
  }
}

/// Stateless compositor turning unified multi-band layer slices into a [`ComposedFrame`].
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameCompositor;

impl FrameCompositor {
  /// Create a frame compositor instance.
  pub fn new() -> Self {
    Self
  }

  /// Combine all visible layer slices over the non-drawable background base in strict host band
  /// order: `Session < HostChrome < Overlay < SystemPopup`.
  pub fn compose(&self, canvas: &LayerService) -> ComposedFrame {
    let layers = canvas.ordered_layers();
    self.compose_ordered_layers(canvas, &layers)
  }

  /// Compose popup-free capture and final presentation frames from one ordered layer pass.
  ///
  /// Compose all non-popup layers once, clone that frame when a popup-free capture is requested,
  /// then apply the system popup layers to the presentation frame. The frame clone shares storage
  /// until popup composition begins, preserving an immutable capture snapshot while avoiding a
  /// second traversal of the underlying layers. Also return the physical dirty-row mask computed
  /// from the same ordered layer list.
  ///
  /// # Arguments
  ///
  /// * `canvas` - The canvas whose visible layers are composed.
  /// * `capture_popup_free` - Whether to return a snapshot taken before system popup layers.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_geometry::Rect;
  /// use tg_core_style::{CanvasCell, TextStyle};
  /// use tg_service_layer::{LayerBand, LayerGroupId, LayerService, LayerSpec};
  /// use tg_service_compositor::FrameCompositor;
  ///
  /// let mut canvas = LayerService::new();
  /// canvas.resize_physical(4, 1);
  /// let session = canvas.ensure_primary_layer(
  ///     LayerGroupId::DEFAULT_SESSION,
  ///     LayerBand::Session,
  ///     0,
  ///     true,
  ///     None,
  /// );
  /// canvas.set_cell(session, 0, 0, CanvasCell::styled("b", TextStyle::default()));
  /// let popup = canvas.create_layer(LayerSpec::new(
  ///     LayerGroupId::SYSTEM_POPUP,
  ///     LayerBand::SystemPopup,
  ///     Rect { x: 0, y: 0, width: 1, height: 1 },
  /// ));
  /// canvas.set_cell(popup, 0, 0, CanvasCell::styled("P", TextStyle::default()));
  ///
  /// let (presented, capture, _dirty_rows) =
  ///     FrameCompositor::new().compose_with_popup_capture(&canvas, true);
  /// let capture = capture.expect("requested popup-free capture");
  /// assert!(matches!(capture.get(0, 0), Some(tg_core_style::ComposedCell::Text(cell)) if cell.text == "b"));
  /// assert!(matches!(presented.get(0, 0), Some(tg_core_style::ComposedCell::Text(cell)) if cell.text == "P"));
  /// ```
  pub fn compose_with_popup_capture(
    &self,
    canvas: &LayerService,
    capture_popup_free: bool,
  ) -> (ComposedFrame, Option<ComposedFrame>, Vec<u64>) {
    let layers = canvas.ordered_layers();
    let dirty_rows = Self::dirty_rows_for_layers(canvas, &layers);
    let popup_start = layers
      .iter()
      .position(|layer| layer.spec.band == LayerBand::SystemPopup)
      .unwrap_or(layers.len());

    let mut frame = Self::new_presentation_frame(canvas);
    let mut overridden_groups = HashSet::new();
    let mut drew_any = false;
    self.compose_layers_into(
      canvas,
      &layers[..popup_start],
      &mut frame,
      &mut overridden_groups,
      &mut drew_any,
    );
    let capture = capture_popup_free.then(|| frame.clone());
    self.compose_layers_into(
      canvas,
      &layers[popup_start..],
      &mut frame,
      &mut overridden_groups,
      &mut drew_any,
    );

    (frame, capture, dirty_rows)
  }

  fn compose_ordered_layers(&self, canvas: &LayerService, layers: &[&LayerSlice]) -> ComposedFrame {
    let mut composed = Self::new_presentation_frame(canvas);
    self.compose_layers_into(
      canvas,
      layers,
      &mut composed,
      &mut HashSet::new(),
      &mut false,
    );
    composed
  }

  fn new_presentation_frame(canvas: &LayerService) -> ComposedFrame {
    let backdrop = canvas.background();
    let width = backdrop.size.width;
    let height = backdrop.size.height;
    let mut composed = ComposedFrame::new(width, height);
    let mut blank = CanvasCell::blank();
    blank.style.background = backdrop.background;
    let cells = composed.cells_mut();
    cells.fill(ComposedCell::Text(blank));

    composed
  }

  fn compose_layers_into(
    &self,
    canvas: &LayerService,
    layers: &[&LayerSlice],
    composed: &mut ComposedFrame,
    overridden_groups: &mut HashSet<LayerGroupId>,
    drew_any: &mut bool,
  ) {
    let width = composed.width();
    let height = composed.height();
    let backdrop = canvas.background();
    for layer in layers {
      if !layer.spec.visible {
        continue;
      }
      if layer.spec.band == LayerBand::Session
        && let Some(override_buf) = canvas.group_composed_override(layer.spec.group)
      {
        if overridden_groups.insert(layer.spec.group) {
          let viewport = canvas.group_viewport(layer.spec.group);
          if !*drew_any
            && viewport.x == 0
            && viewport.y == 0
            && override_buf.width() == width
            && override_buf.height() == height
            && backdrop.background.is_none()
          {
            blit_opaque_full(composed.cells_mut(), override_buf);
          } else {
            let opaque = canvas
              .primary_layer(layer.spec.group)
              .and_then(|id| canvas.layer(id))
              .is_none_or(|primary| primary.spec.opaque);
            let mut frame = PresentationGrid {
              cells: composed.cells_mut(),
              width,
              height,
            };
            overlay_buffer(&mut frame, override_buf, viewport.x, viewport.y, opaque);
          }
          *drew_any = true;
        }
        continue;
      }

      let Some(clip) = canvas.resolved_layer_clip(layer.id) else {
        continue;
      };
      let viewport = canvas.group_viewport(layer.spec.group);
      let layer_origin_x = viewport.x.saturating_add(layer.spec.rect.x);
      let layer_origin_y = viewport.y.saturating_add(layer.spec.rect.y);

      if !*drew_any
        && layer.spec.opaque
        && layer.spec.background.is_none()
        && layer.spec.scroll_x == 0
        && layer.spec.scroll_y == 0
        && clip.x == 0
        && clip.y == 0
        && clip.width == width
        && clip.height == height
        && layer_origin_x == 0
        && layer_origin_y == 0
        && layer.buffer.width() == width
        && layer.buffer.height() == height
        && backdrop.background.is_none()
      {
        blit_opaque_full(composed.cells_mut(), &layer.buffer);
        *drew_any = true;
        continue;
      }

      let mut frame = PresentationGrid {
        cells: composed.cells_mut(),
        width,
        height,
      };
      composite_layer(&mut frame, layer, clip, layer_origin_x, layer_origin_y);
      *drew_any = true;
    }
  }

  /// Flatten a visible child layer into its parent while retaining source ownership.
  pub fn flatten_layer_into(
    &self,
    layers: &mut LayerService,
    child: LayerId,
    parent: LayerId,
  ) -> bool {
    if child == parent {
      return false;
    }
    let Some(child_geometry) = layers.layer_geometry(child) else {
      return false;
    };
    let Some(parent_geometry) = layers.layer_geometry(parent) else {
      return false;
    };
    let Some(child_snapshot) = layers.layer(child).cloned() else {
      return false;
    };
    if !child_snapshot.spec.visible {
      return false;
    }
    let Some(overlap) =
      intersect_rects(child_geometry.physical_clip, parent_geometry.physical_clip)
    else {
      return true;
    };
    let child_viewport = layers.group_viewport(child_snapshot.spec.group);
    let child_phys_x = i32::from(child_viewport.x) + i32::from(child_snapshot.spec.rect.x);
    let child_phys_y = i32::from(child_viewport.y) + i32::from(child_snapshot.spec.rect.y);
    let Some(parent_snapshot) = layers.layer(parent).cloned() else {
      return false;
    };
    if !parent_snapshot.spec.visible {
      return false;
    }
    let parent_viewport = layers.group_viewport(parent_snapshot.spec.group);
    let parent_phys_x = i32::from(parent_viewport.x) + i32::from(parent_snapshot.spec.rect.x);
    let parent_phys_y = i32::from(parent_viewport.y) + i32::from(parent_snapshot.spec.rect.y);
    let Some(parent_layer) = layers.layer_mut(parent) else {
      return false;
    };
    for py in overlap.y..overlap.y.saturating_add(overlap.height) {
      let py_i32 = i32::from(py);
      let src_y = (py_i32 - child_phys_y + i32::from(child_snapshot.spec.scroll_y)) as u16;
      if !child_snapshot.spec.opaque && !child_snapshot.buffer.is_row_written(src_y) {
        continue;
      }
      let dst_y = (py_i32 - parent_phys_y + i32::from(parent_layer.spec.scroll_y)) as u16;
      let overlap_right = overlap.x.saturating_add(overlap.width);
      for px in overlap.x..overlap_right {
        let px_i32 = i32::from(px);
        let src_x = (px_i32 - child_phys_x + i32::from(child_snapshot.spec.scroll_x)) as u16;
        let written = child_snapshot.buffer.is_written(src_x, src_y);
        if !child_snapshot.spec.opaque && !written {
          continue;
        }
        let Some(src_cell) = child_snapshot.buffer.get(src_x, src_y) else {
          continue;
        };
        let dst_x = (px_i32 - parent_phys_x + i32::from(parent_layer.spec.scroll_x)) as u16;
        let mut cell = src_cell.clone();
        if !written {
          cell.text.clear();
        } else {
          clip_wide_cell(&mut cell, px, overlap.x, overlap_right);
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
        parent_layer.buffer.set_composited(
          dst_x,
          dst_y,
          cell,
          child_snapshot.buffer.cell_source(src_x, src_y),
        );
      }
    }
    true
  }

  /// Compose only the visible layers belonging to a group in group-local coordinates.
  ///
  /// Preserves unwritten cells and original [`CellSource`] ownership so per-session shaders and
  /// completed-frame queries remain isolated from other sessions and host bands.
  pub fn compose_group(&self, canvas: &LayerService, group: LayerGroupId) -> CanvasBuffer {
    let viewport = canvas.group_viewport(group);
    let mut frame = CanvasBuffer::new(viewport.width, viewport.height);
    if let Some(primary) = canvas.primary_layer(group) {
      frame.track_cell_sources(CellSurface(primary.0));
    }
    for layer in canvas.ordered_group_layers(group) {
      if !layer.spec.visible {
        continue;
      }
      let Some(phys_clip) = canvas.resolved_layer_clip(layer.id) else {
        continue;
      };
      let local_clip = Rect {
        x: phys_clip.x.saturating_sub(viewport.x),
        y: phys_clip.y.saturating_sub(viewport.y),
        width: phys_clip.width,
        height: phys_clip.height,
      };
      composite_layer(
        &mut frame,
        layer,
        local_clip,
        layer.spec.rect.x,
        layer.spec.rect.y,
      );
    }
    frame
  }

  /// Temporarily compose `root` and all visible descendant layers into a root-local buffer while
  /// keeping each underlying [`LayerSlice`] buffer independent.
  ///
  /// Preserves original [`CellSource`] ownership so parent-level slice shaders can read embedded
  /// child characters and project updates back to each cell's original owning layer.
  pub fn compose_layer_subtree(
    &self,
    canvas: &LayerService,
    root: LayerId,
  ) -> Option<CanvasBuffer> {
    let root_layer = canvas.layer(root)?;
    if !root_layer.spec.visible {
      return None;
    }
    let root_viewport = canvas.group_viewport(root_layer.spec.group);
    let root_origin_x = i32::from(root_viewport.x) + i32::from(root_layer.spec.rect.x);
    let root_origin_y = i32::from(root_viewport.y) + i32::from(root_layer.spec.rect.y);

    let mut frame = CanvasBuffer::new(root_layer.buffer.width(), root_layer.buffer.height());
    frame.track_cell_sources(CellSurface(root.0));

    let root_clip = Rect {
      x: 0,
      y: 0,
      width: root_layer.buffer.width(),
      height: root_layer.buffer.height(),
    };
    composite_layer(&mut frame, root_layer, root_clip, 0, 0);

    for child_id in canvas.descendant_layers(root) {
      let Some(child) = canvas.layer(child_id) else {
        continue;
      };
      let Some(child_phys_clip) = canvas.resolved_layer_clip(child_id) else {
        continue;
      };
      let Some(root_phys_clip) = canvas.resolved_layer_clip(root) else {
        continue;
      };
      let Some(overlap) = intersect_rects(child_phys_clip, root_phys_clip) else {
        continue;
      };
      let child_viewport = canvas.group_viewport(child.spec.group);
      let child_origin_x = i32::from(child_viewport.x) + i32::from(child.spec.rect.x);
      let child_origin_y = i32::from(child_viewport.y) + i32::from(child.spec.rect.y);

      for py in overlap.y..overlap.y.saturating_add(overlap.height) {
        let src_y = (i32::from(py) - child_origin_y + i32::from(child.spec.scroll_y)) as u16;
        if !child.spec.opaque && !child.buffer.is_row_written(src_y) {
          continue;
        }
        let dst_y = (i32::from(py) - root_origin_y + i32::from(root_layer.spec.scroll_y)) as u16;
        if dst_y >= frame.height() {
          continue;
        }
        let overlap_right = overlap.x.saturating_add(overlap.width);
        for px in overlap.x..overlap_right {
          let src_x = (i32::from(px) - child_origin_x + i32::from(child.spec.scroll_x)) as u16;
          let written = child.buffer.is_written(src_x, src_y);
          if !child.spec.opaque && !written {
            continue;
          }
          let Some(src_cell) = child.buffer.get(src_x, src_y) else {
            continue;
          };
          let dst_x = (i32::from(px) - root_origin_x + i32::from(root_layer.spec.scroll_x)) as u16;
          if dst_x >= frame.width() {
            continue;
          }
          let mut cell = src_cell.clone();
          if !written {
            cell.text.clear();
          } else {
            clip_wide_cell(&mut cell, px, overlap.x, overlap_right);
          }
          if cell.style.background.is_none() {
            cell.style.background = child.spec.background;
          }
          let source = child.buffer.cell_source(src_x, src_y);
          write_cell(&mut frame, dst_x, dst_y, cell, source);
        }
      }
    }
    Some(frame)
  }

  /// Compute the packed 64-row physical dirty bitmask from topology state and every visible
  /// layer's [`CanvasBuffer::is_row_dirty`] bits.
  pub fn dirty_rows(&self, canvas: &LayerService) -> Vec<u64> {
    let layers = canvas.ordered_layers();
    Self::dirty_rows_for_layers(canvas, &layers)
  }

  fn dirty_rows_for_layers(canvas: &LayerService, layers: &[&LayerSlice]) -> Vec<u64> {
    let height = usize::from(canvas.background().size.height);
    let words = height.div_ceil(64);
    if canvas.topology_dirty() {
      return vec![u64::MAX; words];
    }
    let mut mask = vec![0u64; words];
    for layer in layers {
      if !layer.spec.visible || !layer.buffer.any_dirty_row() {
        continue;
      }
      let Some(clip) = canvas.resolved_layer_clip(layer.id) else {
        continue;
      };
      let viewport = canvas.group_viewport(layer.spec.group);
      let origin_y = viewport.y.saturating_add(layer.spec.rect.y);
      for py in clip.y..clip.y.saturating_add(clip.height) {
        let src_y = py
          .saturating_sub(origin_y)
          .saturating_add(layer.spec.scroll_y);
        if layer.buffer.is_row_dirty(src_y) {
          let idx = usize::from(py);
          if let Some(word) = mask.get_mut(idx >> 6) {
            *word |= 1u64 << (idx & 63);
          }
        }
      }
    }
    mask
  }
}

fn blit_opaque_full(dst: &mut [ComposedCell], buffer: &CanvasBuffer) {
  let src_cells = buffer.cells_slice();
  let src_written = buffer.written_slice();
  for ((slot, cell), &written) in dst.iter_mut().zip(src_cells).zip(src_written) {
    let mut out = cell.clone();
    if !written || (out.text.is_empty() && !out.is_continuation()) {
      out.text = tg_core_style::CellText::space();
    }
    if out.style.background == Some(TextColor::Transparent) {
      out.style.background = None;
    }
    *slot = ComposedCell::Text(out);
  }
}

fn overlay_buffer(
  frame: &mut impl CompositionTarget,
  buffer: &CanvasBuffer,
  ox: u16,
  oy: u16,
  opaque: bool,
) {
  let w = usize::from(buffer.width());
  let h = usize::from(buffer.height());
  let cells = buffer.cells_slice();
  let written = buffer.written_slice();
  if !opaque && !buffer.any_written_row() {
    return;
  }
  for y in 0..h {
    if !opaque && !buffer.is_row_written(y as u16) {
      continue;
    }
    let row_base = y * w;
    for x in 0..w {
      let idx = row_base + x;
      let is_written = written[idx];
      if !opaque && !is_written {
        continue;
      }
      let source = &cells[idx];
      let px = ox.saturating_add(x as u16);
      let py = oy.saturating_add(y as u16);
      if !is_written {
        let mut empty = source.clone();
        empty.text.clear();
        write_cell(frame, px, py, empty, buffer.cell_source(x as u16, y as u16));
      } else {
        write_cell(
          frame,
          px,
          py,
          source.clone(),
          buffer.cell_source(x as u16, y as u16),
        );
      }
    }
  }
}

fn composite_layer(
  frame: &mut impl CompositionTarget,
  layer: &LayerSlice,
  clip: Rect,
  origin_x: u16,
  origin_y: u16,
) {
  if !layer.spec.opaque && !layer.buffer.any_written_row() {
    return;
  }
  let buf_w = layer.buffer.width();
  let buf_h = layer.buffer.height();
  let clip_right = clip.x.saturating_add(clip.width);
  let clip_bottom = clip.y.saturating_add(clip.height);

  for py in clip.y..clip_bottom {
    let src_y = py
      .saturating_sub(origin_y)
      .saturating_add(layer.spec.scroll_y);
    if src_y >= buf_h {
      if !layer.spec.opaque {
        continue;
      }
      for px in clip.x..clip_right {
        let mut blank = CanvasCell::blank();
        blank.text.clear();
        blank.style.background = layer.spec.background;
        write_cell(frame, px, py, blank, None);
      }
      continue;
    }
    if !layer.spec.opaque && !layer.buffer.is_row_written(src_y) {
      continue;
    }

    for px in clip.x..clip_right {
      let src_x = px
        .saturating_sub(origin_x)
        .saturating_add(layer.spec.scroll_x);
      if src_x >= buf_w {
        if layer.spec.opaque {
          let mut blank = CanvasCell::blank();
          blank.text.clear();
          blank.style.background = layer.spec.background;
          write_cell(frame, px, py, blank, None);
        }
        continue;
      }
      let is_written = layer.buffer.is_written(src_x, src_y);
      if !layer.spec.opaque && !is_written {
        continue;
      }
      let Some(raw) = layer.buffer.get(src_x, src_y) else {
        continue;
      };
      let mut cell = raw.clone();
      if !is_written {
        cell.text.clear();
      } else {
        clip_wide_cell(&mut cell, px, clip.x, clip_right);
      }
      if cell.style.background.is_none() {
        cell.style.background = layer.spec.background;
      }
      write_cell(frame, px, py, cell, layer.buffer.cell_source(src_x, src_y));
    }
  }
}

fn grapheme_width(text: &str) -> usize {
  if text.is_ascii() {
    return 1;
  }
  grapheme_columns(text)
    .next()
    .map(|(_, display_width)| display_width.max(1))
    .unwrap_or(1)
}

fn write_cell(
  frame: &mut impl CompositionTarget,
  x: u16,
  y: u16,
  mut cell: CanvasCell,
  cell_source: Option<CellSource>,
) {
  let Some(existing_bg) = frame.background(x, y) else {
    return;
  };
  if matches!(cell.style.background, Some(TextColor::Transparent)) {
    cell.style.background = existing_bg;
  }
  frame.write(x, y, cell, cell_source);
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

#[cfg(test)]
mod tests {
  use super::*;
  use tg_core_style::{CanvasCell, TerminalColor, TextStyle};
  use tg_service_layer::LayerSpec;

  fn write_text(
    canvas: &mut LayerService,
    layer: LayerId,
    x: u16,
    y: u16,
    text: &str,
    style: TextStyle,
  ) {
    for (offset, character) in text.chars().enumerate() {
      let _ = canvas.set_cell(
        layer,
        x.saturating_add(offset as u16),
        y,
        CanvasCell::styled(character.to_string(), style),
      );
    }
  }

  fn text_at(frame: &ComposedFrame, x: u16, y: u16) -> &str {
    match frame.get(x, y) {
      Some(ComposedCell::Text(cell)) => cell.text.as_str(),
      _ => "",
    }
  }

  #[test]
  fn concurrent_session_groups_compose_into_independent_viewports() {
    let mut canvas = LayerService::new();
    canvas.resize_physical(12, 4);

    let left = canvas.create_group(
      Rect {
        x: 0,
        y: 1,
        width: 6,
        height: 3,
      },
      0,
    );
    let right = canvas.create_group(
      Rect {
        x: 6,
        y: 1,
        width: 6,
        height: 3,
      },
      1,
    );

    let left_primary = canvas.ensure_primary_layer(left, LayerBand::Session, 0, true, None);
    let right_primary = canvas.ensure_primary_layer(right, LayerBand::Session, 0, true, None);
    write_text(
      &mut canvas,
      left_primary,
      0,
      0,
      "LEFT",
      TextStyle::default(),
    );
    write_text(
      &mut canvas,
      right_primary,
      0,
      0,
      "RIGHT",
      TextStyle::default(),
    );

    let compositor = FrameCompositor::new();
    let frame = compositor.compose(&canvas);
    assert_eq!(text_at(&frame, 0, 1), "L");
    assert_eq!(text_at(&frame, 3, 1), "T");
    assert_eq!(text_at(&frame, 6, 1), "R");
    assert_eq!(text_at(&frame, 10, 1), "T");

    // Per-group composition isolates left from right.
    let left_only = compositor.compose_group(&canvas, left);
    assert_eq!(left_only.width(), 6);
    assert_eq!(left_only.get(0, 0).unwrap().text, "L");
  }

  #[test]
  fn host_bands_enforce_strict_preemption_over_session_layers() {
    let mut canvas = LayerService::new();
    canvas.resize_physical(10, 3);
    let rect = Rect {
      x: 0,
      y: 0,
      width: 10,
      height: 3,
    };

    let mut session_spec = LayerSpec::new(LayerGroupId::DEFAULT_SESSION, LayerBand::Session, rect);
    session_spec.layer_order = i32::MAX;
    let session = canvas.create_layer(session_spec);
    write_text(&mut canvas, session, 0, 0, "SSSS", TextStyle::default());

    let chrome = canvas.create_layer(LayerSpec::new(
      LayerGroupId::HOST_CHROME,
      LayerBand::HostChrome,
      rect,
    ));
    write_text(&mut canvas, chrome, 1, 0, "CCC", TextStyle::default());

    let mut overlay_spec = LayerSpec::new(LayerGroupId::OVERLAY, LayerBand::Overlay, rect);
    overlay_spec.band_priority = 40;
    let overlay = canvas.create_layer(overlay_spec);
    write_text(&mut canvas, overlay, 2, 0, "OO", TextStyle::default());

    let popup = canvas.create_layer(LayerSpec::new(
      LayerGroupId::SYSTEM_POPUP,
      LayerBand::SystemPopup,
      rect,
    ));
    write_text(&mut canvas, popup, 3, 0, "P", TextStyle::default());

    let frame = FrameCompositor::new().compose(&canvas);
    assert_eq!(text_at(&frame, 0, 0), "S");
    assert_eq!(text_at(&frame, 1, 0), "C");
    assert_eq!(text_at(&frame, 2, 0), "O");
    assert_eq!(text_at(&frame, 3, 0), "P");
  }

  #[test]
  fn popup_capture_composes_underlay_once_and_returns_matching_frames() {
    let mut canvas = LayerService::new();
    canvas.resize_physical(4, 1);
    let base = canvas.ensure_primary_layer(
      LayerGroupId::DEFAULT_SESSION,
      LayerBand::Session,
      0,
      true,
      None,
    );
    write_text(&mut canvas, base, 0, 0, "base", TextStyle::default());
    let popup = canvas.create_layer(LayerSpec::new(
      LayerGroupId::SYSTEM_POPUP,
      LayerBand::SystemPopup,
      Rect {
        x: 0,
        y: 0,
        width: 1,
        height: 1,
      },
    ));
    write_text(&mut canvas, popup, 0, 0, "P", TextStyle::default());

    let compositor = FrameCompositor::new();
    canvas.set_layer_visible(popup, false);
    let expected_capture = compositor.compose(&canvas);
    canvas.set_layer_visible(popup, true);
    let expected_presented = compositor.compose(&canvas);

    let (presented, capture, _dirty_rows) = compositor.compose_with_popup_capture(&canvas, true);
    assert_eq!(capture, Some(expected_capture));
    assert_eq!(presented, expected_presented);

    let (presented_without_capture, capture, _) =
      compositor.compose_with_popup_capture(&canvas, false);
    assert!(capture.is_none());
    assert_eq!(presented_without_capture, expected_presented);
  }

  #[test]
  fn parent_slice_subtree_shader_reads_embedded_child_and_projects_back_by_source() {
    let mut canvas = LayerService::new();
    canvas.resize_physical(8, 2);
    let parent = canvas.create_layer(LayerSpec::new(
      LayerGroupId::DEFAULT_SESSION,
      LayerBand::Session,
      Rect {
        x: 0,
        y: 0,
        width: 6,
        height: 1,
      },
    ));
    let mut child_spec = LayerSpec::new(
      LayerGroupId::DEFAULT_SESSION,
      LayerBand::Session,
      Rect {
        x: 1,
        y: 0,
        width: 2,
        height: 1,
      },
    );
    child_spec.parent = Some(parent);
    child_spec.layer_order = 1;
    let child = canvas.create_layer(child_spec);

    canvas.begin_cell_source_tracking(LayerGroupId::DEFAULT_SESSION);
    write_text(&mut canvas, child, 0, 0, "A", TextStyle::default());

    let compositor = FrameCompositor::new();
    let mut subtree = compositor.compose_layer_subtree(&canvas, parent).unwrap();
    let green = TextColor::Terminal(TerminalColor::Green);
    let changes = subtree
      .transform_region_with_sources(
        tg_service_canvas::CellEffectRegion {
          x: 0,
          y: 0,
          width: 6,
          height: 1,
          include_continuation: false,
        },
        |mut cell| {
          if cell.cell.text == "A" {
            cell.cell.style.foreground = Some(green);
          }
          Ok::<_, ()>(cell)
        },
      )
      .unwrap();
    canvas.project_cell_changes(&changes, false);

    // Parent buffer remained untouched and independent of child pixels.
    assert!(!canvas.layer(parent).unwrap().buffer.is_written(1, 0));
    let composed = compositor.compose_group(&canvas, LayerGroupId::DEFAULT_SESSION);
    let snapshot = canvas.snapshot_cells(LayerGroupId::DEFAULT_SESSION, &composed);
    let child_cells = snapshot.cells(
      Some(CellSurface(child.0)),
      tg_service_canvas::CellEffectRegion {
        x: 0,
        y: 0,
        width: 2,
        height: 1,
        include_continuation: false,
      },
    );
    assert_eq!(child_cells[0].cell.text, "A");
    assert_eq!(child_cells[0].cell.style.foreground, Some(green));
  }

  #[test]
  fn popup_slicing_underlay_wide_glyphs_neutralizes_both_cut_edges() {
    let mut canvas = LayerService::new();
    canvas.resize_physical(10, 1);
    let base = canvas.ensure_primary_layer(
      LayerGroupId::DEFAULT_SESSION,
      LayerBand::Session,
      0,
      true,
      None,
    );
    let bg = TextStyle {
      background: Some(TextColor::Terminal(TerminalColor::Blue)),
      ..TextStyle::default()
    };
    // Place four wide glyphs across columns 0..8: "组"(0..2) "交"(2..4) "互"(4..6) "滚"(6..8).
    for (col, glyph) in [(0u16, "组"), (2, "交"), (4, "互"), (6, "滚")] {
      canvas.set_cell(base, col, 0, CanvasCell::styled(glyph, bg));
      canvas.set_cell(base, col + 1, 0, CanvasCell::continuation());
    }
    canvas.set_cell(base, 8, 0, CanvasCell::styled("2", TextStyle::default()));
    canvas.set_cell(base, 9, 0, CanvasCell::styled("0", TextStyle::default()));

    // Overlay covers columns 3..7: cuts the continuation of "交" on the left and the head of "滚" on the right.
    let mut popup_spec = LayerSpec::new(
      LayerGroupId::SYSTEM_POPUP,
      LayerBand::SystemPopup,
      Rect {
        x: 3,
        y: 0,
        width: 4,
        height: 1,
      },
    );
    popup_spec.opaque = true;
    let popup = canvas.create_layer(popup_spec);
    let green = TextStyle {
      foreground: Some(TextColor::Terminal(TerminalColor::Green)),
      ..TextStyle::default()
    };
    write_text(&mut canvas, popup, 0, 0, "╭──╮", green);

    let frame = FrameCompositor::new().compose(&canvas);
    assert_eq!(text_at(&frame, 0, 0), "组");
    assert!(matches!(frame.get(1, 0), Some(ComposedCell::Text(c)) if c.is_continuation()));
    // Left cut: head of "交" at col 2 neutralized to space with its original background.
    assert_eq!(text_at(&frame, 2, 0), " ");
    assert!(
      matches!(frame.get(2, 0), Some(ComposedCell::Text(c)) if !c.is_continuation() && c.style.background == bg.background)
    );
    assert_eq!(text_at(&frame, 3, 0), "╭");
    assert_eq!(text_at(&frame, 4, 0), "─");
    assert_eq!(text_at(&frame, 5, 0), "─");
    assert_eq!(text_at(&frame, 6, 0), "╮");
    // Right cut: continuation of "滚" at col 7 neutralized to space with its head's background.
    assert_eq!(text_at(&frame, 7, 0), " ");
    assert!(
      matches!(frame.get(7, 0), Some(ComposedCell::Text(c)) if !c.is_continuation() && c.style.background == bg.background)
    );
    assert_eq!(text_at(&frame, 8, 0), "2");
    assert_eq!(text_at(&frame, 9, 0), "0");
  }
}
