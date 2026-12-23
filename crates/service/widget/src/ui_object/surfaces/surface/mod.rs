//! Prepared drawing surfaces, widget layer bindings, and scrollbar chrome painting.

use std::collections::{HashMap, HashSet};

use super::scroll_box::resolve_scroll_box_layout;
use super::slice::resolve_rect_with_source;
use crate::UiObjectPool;
use tg_core_style::{TextColor, TextStyle};
use tg_service_layer::{LayerId, LayerService, LayerSpec};
use tg_service_layout::{LayoutService, Rect, Size};

/// The identity of a slice within its owning pool or session.
///
/// # Fields
///
/// * `0` - The wrapped pool-local identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SliceId(
  /// The wrapped pool-local identifier.
  pub u64,
);

/// The identity of a scroll box within its owning pool or session.
///
/// # Fields
///
/// * `0` - The wrapped pool-local identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScrollBoxId(
  /// The wrapped pool-local identifier.
  pub u64,
);

/// The identity of a slice or scroll-box surface within an object pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SurfaceId {
  /// A clipped slice surface.
  Slice(SliceId),
  /// A scrollable container surface.
  ScrollBox(ScrollBoxId),
}

/// The side of a viewport on which a vertical scrollbar is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollbarSide {
  /// Place the vertical scrollbar on the right edge.
  Right,
}

/// Characters and colors used to draw scrollbar tracks and thumbs.
///
/// # Fields
///
/// * `track_char` - The vertical track character.
/// * `thumb_char` - The vertical thumb character.
/// * `track_style` - The vertical track style.
/// * `thumb_style` - The vertical thumb style.
/// * `h_track_char` - The horizontal track character.
/// * `h_thumb_char` - The horizontal thumb character.
/// * `h_track_style` - The horizontal track style.
/// * `h_thumb_style` - The horizontal thumb style.
/// * `minimum_thumb_height` - The minimum thumb size in terminal cells.
/// * `side` - The vertical scrollbar side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScrollbarStyle {
  /// The vertical track character.
  pub track_char: char,
  /// The vertical thumb character.
  pub thumb_char: char,
  /// The vertical track style.
  pub track_style: TextStyle,
  /// The vertical thumb style.
  pub thumb_style: TextStyle,
  /// The horizontal track character.
  pub h_track_char: char,
  /// The horizontal thumb character.
  pub h_thumb_char: char,
  /// The horizontal track style.
  pub h_track_style: TextStyle,
  /// The horizontal thumb style.
  pub h_thumb_style: TextStyle,
  /// The minimum thumb size in terminal cells.
  pub minimum_thumb_height: u16,
  /// The vertical scrollbar side.
  pub side: ScrollbarSide,
}

impl Default for ScrollbarStyle {
  fn default() -> Self {
    Self {
      track_char: '│',
      thumb_char: '█',
      track_style: TextStyle {
        foreground: Some(TextColor::Rgb {
          r: 85,
          g: 87,
          b: 83,
        }),
        ..Default::default()
      },
      thumb_style: TextStyle {
        foreground: Some(TextColor::Rgb {
          r: 220,
          g: 223,
          b: 218,
        }),
        ..Default::default()
      },
      h_track_char: '─',
      h_thumb_char: '█',
      h_track_style: TextStyle {
        foreground: Some(TextColor::Rgb {
          r: 85,
          g: 87,
          b: 83,
        }),
        ..Default::default()
      },
      h_thumb_style: TextStyle {
        foreground: Some(TextColor::Rgb {
          r: 220,
          g: 223,
          b: 218,
        }),
        ..Default::default()
      },
      minimum_thumb_height: 1,
      side: ScrollbarSide::Right,
    }
  }
}

/// Content bounds and scrollbar occupancy resolved against the visible viewport.
///
/// # Fields
///
/// * `viewport_rect` - The configured viewport clamped to the group viewport.
/// * `content_viewport_rect` - The visible content area excluding scrollbar cells.
/// * `occupied_rect` - The bounding union of content and scrollbar tracks.
/// * `vertical_track_rect` - The vertical scrollbar track rect, when visible.
/// * `horizontal_track_rect` - The horizontal scrollbar track rect, when visible.
/// * `vertical_thumb_rect` - The vertical scrollbar thumb rect, when visible.
/// * `horizontal_thumb_rect` - The horizontal scrollbar thumb rect, when visible.
/// * `max_scroll_x` - The maximum horizontal scroll offset.
/// * `max_scroll_y` - The maximum vertical scroll offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedScrollBoxLayout {
  /// The configured viewport clamped to the group viewport.
  pub viewport_rect: Rect,
  /// The visible content area excluding scrollbar cells.
  pub content_viewport_rect: Rect,
  /// The bounding union of content and scrollbar tracks.
  pub occupied_rect: Rect,
  /// The vertical scrollbar track rect, when visible.
  pub vertical_track_rect: Option<Rect>,
  /// The horizontal scrollbar track rect, when visible.
  pub horizontal_track_rect: Option<Rect>,
  /// The vertical scrollbar thumb rect, when visible.
  pub vertical_thumb_rect: Option<Rect>,
  /// The horizontal scrollbar thumb rect, when visible.
  pub horizontal_thumb_rect: Option<Rect>,
  /// The maximum horizontal scroll offset.
  pub max_scroll_x: u16,
  /// The maximum vertical scroll offset.
  pub max_scroll_y: u16,
}

#[derive(Clone, Copy)]
pub(crate) struct ScrollBoxLayerBinding {
  pub content_layer: LayerId,
  pub chrome_layer: Option<LayerId>,
  pub layout: ResolvedScrollBoxLayout,
  pub rank: usize,
  pub visible: bool,
}

#[derive(Default)]
pub(crate) struct SurfaceLayerBindings {
  pub primary: Option<LayerId>,
  pub slices: HashMap<SliceId, LayerId>,
  pub scroll_boxes: HashMap<ScrollBoxId, ScrollBoxLayerBinding>,
}

impl UiObjectPool {
  /// Resolve widget surfaces and provision their unified layer slices in this pool's layer group.
  ///
  /// Return the provisioned primary `"base"` [`LayerId`] for this pool's group. Existing layers
  /// in other sessions, host chrome, overlays, or popups are preserved untouched.
  pub fn prepare_canvas(&self, canvas: &mut LayerService, layout: &LayoutService) -> LayerId {
    let physical = layout.physical_size();
    if canvas.background().size != physical {
      canvas.resize_physical(physical.width, physical.height);
    }
    if self.layer_group == tg_service_layer::LayerGroupId::DEFAULT_SESSION {
      canvas.set_group_viewport(
        tg_service_layer::LayerGroupId::DEFAULT_SESSION,
        layout.developer_viewport_rect(),
        0,
      );
    }

    let viewport = canvas.group_viewport(self.layer_group);
    let group_size = Size {
      width: viewport.width,
      height: viewport.height,
    };

    let primary = canvas.ensure_primary_layer(
      self.layer_group,
      self.layer_band,
      self.band_priority,
      self.primary_layer_opaque,
      None,
    );

    let mut previous = self.layer_bindings.borrow_mut();
    let mut kept = HashSet::with_capacity(self.surfaces.len() * 2 + 1);
    kept.insert(primary);

    let mut next_slices = HashMap::with_capacity(self.slices.slices.len());
    let mut next_scroll_boxes = HashMap::with_capacity(self.scroll_boxes.boxes.len());
    self.set_layer_pointer_meta(primary, 0, false);

    for (index, surface) in self.surfaces.iter().enumerate() {
      let rank = index + 1;
      let layer_order = ((index as i32) + 1).saturating_mul(256);
      match *surface {
        SurfaceId::Slice(id) => {
          let Some(state) = self.slices.slices.get(&id) else {
            continue;
          };
          let (rect, source_x, source_y) = resolve_rect_with_source(state.rect, group_size);
          let visible = state.visible && (!state.frame_scoped || state.drawn_this_frame);
          let mut spec = LayerSpec::new(self.layer_group, self.layer_band, rect);
          spec.band_priority = self.band_priority;
          spec.layer_order = layer_order;
          spec.content_size = Size {
            width: rect.width,
            height: rect.height,
          };
          spec.source_x = source_x;
          spec.source_y = source_y;
          spec.visible = visible;
          spec.opaque = state.opaque;
          spec.background = state.background;

          let layer_id = match previous.slices.get(&id).copied() {
            Some(existing) if canvas.layer(existing).is_some() => {
              canvas.upsert_layer(existing, spec)
            }
            _ => canvas.create_layer(spec),
          };
          kept.insert(layer_id);
          self.set_layer_pointer_meta(layer_id, rank, state.event_passthrough);
          next_slices.insert(id, layer_id);
        }
        SurfaceId::ScrollBox(id) => {
          let Some(state) = self.scroll_boxes.boxes.get(&id) else {
            continue;
          };
          let options = &state.options;
          let resolved = resolve_scroll_box_layout(state, group_size);
          let mut content_spec = LayerSpec::new(
            self.layer_group,
            self.layer_band,
            resolved.content_viewport_rect,
          );
          content_spec.band_priority = self.band_priority;
          content_spec.layer_order = layer_order;
          content_spec.content_size = Size {
            width: options.content_width,
            height: options.content_height,
          };
          content_spec.scroll_x = state.scroll_x;
          content_spec.scroll_y = state.scroll_y;
          content_spec.visible = options.visible;
          content_spec.opaque = options.opaque;

          let prev_sb = previous.scroll_boxes.get(&id).copied();
          let content_layer = match prev_sb.map(|binding| binding.content_layer) {
            Some(existing) if canvas.layer(existing).is_some() => {
              canvas.upsert_layer(existing, content_spec)
            }
            _ => canvas.create_layer(content_spec),
          };
          kept.insert(content_layer);
          self.set_layer_pointer_meta(content_layer, rank, false);

          let has_chrome = options.visible
            && (resolved.vertical_track_rect.is_some() || resolved.horizontal_track_rect.is_some())
            && resolved.occupied_rect.width > 0
            && resolved.occupied_rect.height > 0;
          let chrome_layer = if has_chrome {
            let mut chrome_spec =
              LayerSpec::new(self.layer_group, self.layer_band, resolved.occupied_rect);
            chrome_spec.band_priority = self.band_priority;
            chrome_spec.layer_order = layer_order.saturating_add(1);
            chrome_spec.content_size = Size {
              width: resolved.occupied_rect.width,
              height: resolved.occupied_rect.height,
            };
            chrome_spec.visible = true;
            chrome_spec.opaque = false;

            let layer_id = match prev_sb.and_then(|binding| binding.chrome_layer) {
              Some(existing) if canvas.layer(existing).is_some() => {
                canvas.upsert_layer(existing, chrome_spec)
              }
              _ => canvas.create_layer(chrome_spec),
            };
            draw_scroll_box_chrome(canvas, layer_id, &resolved, &options.scrollbar_style);
            kept.insert(layer_id);
            self.set_layer_pointer_meta(layer_id, rank, true);
            Some(layer_id)
          } else {
            None
          };

          next_scroll_boxes.insert(
            id,
            ScrollBoxLayerBinding {
              content_layer,
              chrome_layer,
              layout: resolved,
              rank,
              visible: options.visible,
            },
          );
        }
      }
    }

    canvas.retain_group_layers(self.layer_group, |id| kept.contains(&id));
    self
      .layer_pointer_meta
      .borrow_mut()
      .retain(|id, _| kept.contains(id));
    previous.primary = Some(primary);
    previous.slices = next_slices;
    previous.scroll_boxes = next_scroll_boxes;
    drop(previous);

    self.refresh_pointer_surfaces(canvas);
    primary
  }

  /// Return the primary `"base"` [`LayerId`] provisioned during the latest [`Self::prepare_canvas`].
  pub fn primary_layer(&self) -> Option<LayerId> {
    self.layer_bindings.borrow().primary
  }

  /// Return the unified [`LayerId`] bound to `id`, if prepared.
  pub fn slice_layer(&self, id: SliceId) -> Option<LayerId> {
    self.layer_bindings.borrow().slices.get(&id).copied()
  }

  /// Return the [`SliceId`] currently bound to `layer`, if any.
  pub fn slice_for_layer(&self, layer: LayerId) -> Option<SliceId> {
    self
      .layer_bindings
      .borrow()
      .slices
      .iter()
      .find_map(|(slice, bound)| (*bound == layer).then_some(*slice))
  }

  /// Snapshot all current `(SliceId, LayerId)` bindings in this pool.
  pub fn slice_layer_bindings(&self) -> Vec<(SliceId, LayerId)> {
    self
      .layer_bindings
      .borrow()
      .slices
      .iter()
      .map(|(slice, layer)| (*slice, *layer))
      .collect()
  }

  /// Return the unified content [`LayerId`] bound to scroll box `id`, if prepared.
  pub fn scroll_box_layer(&self, id: ScrollBoxId) -> Option<LayerId> {
    self
      .layer_bindings
      .borrow()
      .scroll_boxes
      .get(&id)
      .map(|binding| binding.content_layer)
  }

  /// Resolve `Some(slice)` to its bound [`LayerId`] or `None` to this pool's primary [`LayerId`].
  pub fn resolve_slice_layer(&self, slice: Option<SliceId>) -> Option<LayerId> {
    match slice {
      Some(id) => self.slice_layer(id),
      None => self.primary_layer(),
    }
  }

  /// Bind an embedded or dynamically created [`SliceId`] to a unified [`LayerId`] for this frame.
  pub fn bind_slice_layer(&self, slice: SliceId, layer: LayerId) {
    self.layer_bindings.borrow_mut().slices.insert(slice, layer);
  }

  /// Remove the [`LayerId`] binding for `slice`, returning the previous binding if any.
  pub fn unbind_slice_layer(&self, slice: SliceId) -> Option<LayerId> {
    self.layer_bindings.borrow_mut().slices.remove(&slice)
  }

  /// Return the visible prepared rectangle of slice `id` in group-local coordinates.
  pub fn prepared_slice_rect(&self, id: SliceId, canvas: &LayerService) -> Option<Rect> {
    let layer_id = self.slice_layer(id)?;
    let clip = canvas.resolved_layer_clip(layer_id)?;
    let viewport = canvas.group_viewport(self.layer_group);
    Some(Rect {
      x: clip.x.saturating_sub(viewport.x),
      y: clip.y.saturating_sub(viewport.y),
      width: clip.width,
      height: clip.height,
    })
  }

  /// Return the visible prepared size of slice `id`.
  pub fn prepared_slice_size(&self, id: SliceId, canvas: &LayerService) -> Option<Size> {
    let rect = self.prepared_slice_rect(id, canvas)?;
    Some(Size {
      width: rect.width,
      height: rect.height,
    })
  }

  /// Return the visible prepared rectangle of scroll box `id` in group-local coordinates.
  pub fn prepared_scroll_box_rect(&self, id: ScrollBoxId, canvas: &LayerService) -> Option<Rect> {
    let bindings = self.layer_bindings.borrow();
    let binding = bindings.scroll_boxes.get(&id)?;
    if !binding.visible {
      return None;
    }
    let layer = canvas.layer(binding.content_layer)?;
    if !layer.spec.visible {
      return None;
    }
    Some(binding.layout.viewport_rect)
  }

  /// Return the visible prepared size of scroll box `id`.
  pub fn prepared_scroll_box_size(&self, id: ScrollBoxId, canvas: &LayerService) -> Option<Size> {
    let rect = self.prepared_scroll_box_rect(id, canvas)?;
    Some(Size {
      width: rect.width,
      height: rect.height,
    })
  }

  /// Resolve a scroll-box-local content rectangle into clipped physical coordinates, origin, and rank.
  pub fn scroll_box_hit_rect(
    &self,
    id: ScrollBoxId,
    local_rect: Rect,
    canvas: &LayerService,
  ) -> Option<(Rect, (i32, i32), usize)> {
    let layer_id = self.scroll_box_layer(id)?;
    self.layer_hit_rect(canvas, layer_id, local_rect)
  }

  /// Return the topmost visible scroll box covering physical coordinate `(x, y)` in this pool.
  ///
  /// Return `None` if an opaque non-passthrough slice above the scroll box covers `(x, y)`.
  pub fn top_scroll_box_at(&self, canvas: &LayerService, x: u16, y: u16) -> Option<ScrollBoxId> {
    let viewport = canvas.group_viewport(self.layer_group);
    let bindings = self.layer_bindings.borrow();
    for surface in self.surfaces.iter().rev() {
      match *surface {
        SurfaceId::Slice(id) => {
          let Some(layer_id) = bindings.slices.get(&id).copied() else {
            continue;
          };
          let Some(_layer) = canvas.layer(layer_id) else {
            continue;
          };
          if !self
            .slices
            .slices
            .get(&id)
            .is_some_and(|slice| slice.event_passthrough)
            && canvas
              .resolved_layer_clip(layer_id)
              .is_some_and(|clip| clip.contains(x, y))
          {
            return None;
          }
        }
        SurfaceId::ScrollBox(id) => {
          let Some(binding) = bindings.scroll_boxes.get(&id) else {
            continue;
          };
          if !binding.visible {
            continue;
          }
          let occupied = Rect {
            x: viewport.x.saturating_add(binding.layout.occupied_rect.x),
            y: viewport.y.saturating_add(binding.layout.occupied_rect.y),
            width: binding.layout.occupied_rect.width,
            height: binding.layout.occupied_rect.height,
          };
          if occupied.contains(x, y) && viewport.contains(x, y) {
            return Some(id);
          }
        }
      }
    }
    None
  }
}

fn draw_scroll_box_chrome(
  canvas: &mut LayerService,
  chrome_layer: LayerId,
  layout: &ResolvedScrollBoxLayout,
  style: &ScrollbarStyle,
) {
  super::scroll_box::paint_scrollbars(
    canvas,
    chrome_layer,
    (0, 0),
    (
      i32::from(layout.occupied_rect.x),
      i32::from(layout.occupied_rect.y),
    ),
    None,
    layout
      .horizontal_track_rect
      .zip(layout.horizontal_thumb_rect),
    layout.vertical_track_rect.zip(layout.vertical_thumb_rect),
    style,
    None,
  );
}

#[cfg(test)]
mod tests {
  use crate::{
    Overflow, ScrollBoxOptions, ScrollBoxService, ScrollbarPolicy, ScrollbarVisibility,
    SliceLength, SliceOptions, SliceRect, SliceService, UiObjectPool,
  };
  use tg_service_layer::LayerService;
  use tg_service_layout::{LayoutService, Rect, Size};

  #[test]
  fn prepared_slice_queries_return_visible_prepared_size() {
    let mut layout = LayoutService::new();
    layout.resize_physical(20, 10);
    let mut pool = UiObjectPool::new();
    let slice = SliceService::new()
      .create(
        &mut pool,
        SliceOptions {
          rect: SliceRect {
            x: 1,
            y: 2,
            width: SliceLength::Fixed(5),
            height: SliceLength::Fixed(3),
          },
          ..Default::default()
        },
      )
      .unwrap();
    let mut canvas = LayerService::new();

    canvas.begin_frame(&layout);
    pool.prepare_canvas(&mut canvas, &layout);

    assert_eq!(
      pool.prepared_slice_rect(slice, &canvas),
      Some(Rect {
        x: 1,
        y: 2,
        width: 5,
        height: 3
      })
    );
    assert_eq!(
      pool.prepared_slice_size(slice, &canvas),
      Some(Size {
        width: 5,
        height: 3
      })
    );
  }

  #[test]
  fn frame_scoped_slice_is_prepared_only_after_current_frame_draw() {
    let mut layout = LayoutService::new();
    layout.resize_physical(20, 10);
    let mut pool = UiObjectPool::new();
    let service = SliceService::new();
    let slice = service
      .create(
        &mut pool,
        SliceOptions {
          rect: SliceRect {
            x: 0,
            y: 0,
            width: SliceLength::Fixed(5),
            height: SliceLength::Fixed(3),
          },
          ..Default::default()
        },
      )
      .unwrap();
    assert!(service.set_frame_scoped(&mut pool, slice, true));
    let mut canvas = LayerService::new();

    canvas.begin_frame(&layout);
    pool.prepare_canvas(&mut canvas, &layout);
    assert_eq!(pool.prepared_slice_rect(slice, &canvas), None);

    assert!(service.draw(&mut pool, slice, 2, 1));
    pool.prepare_canvas(&mut canvas, &layout);
    assert_eq!(
      pool.prepared_slice_rect(slice, &canvas),
      Some(Rect {
        x: 2,
        y: 1,
        width: 5,
        height: 3,
      })
    );

    service.begin_frame(&mut pool);
    pool.prepare_canvas(&mut canvas, &layout);
    assert_eq!(pool.prepared_slice_rect(slice, &canvas), None);
  }

  #[test]
  fn prepared_scroll_box_queries_return_visible_prepared_size() {
    let mut layout = LayoutService::new();
    layout.resize_physical(20, 10);
    let mut pool = UiObjectPool::new();
    let id = ScrollBoxService::new()
      .create(
        &mut pool,
        ScrollBoxOptions {
          rect: Rect {
            x: 18,
            y: 8,
            width: 10,
            height: 10,
          },
          content_width: 10,
          content_height: 20,
          ..Default::default()
        },
      )
      .unwrap();
    let mut canvas = LayerService::new();

    canvas.begin_frame(&layout);
    pool.prepare_canvas(&mut canvas, &layout);

    assert_eq!(
      pool.prepared_scroll_box_rect(id, &canvas),
      Some(Rect {
        x: 18,
        y: 8,
        width: 2,
        height: 2
      })
    );
    assert_eq!(
      pool.prepared_scroll_box_size(id, &canvas),
      Some(Size {
        width: 2,
        height: 2
      })
    );
  }

  #[test]
  fn scroll_box_hit_rect_excludes_scrollbar_cells() {
    let mut layout = LayoutService::new();
    layout.resize_physical(4, 3);
    let service = ScrollBoxService::new();
    let mut pool = UiObjectPool::new();
    let id = service
      .create(
        &mut pool,
        ScrollBoxOptions {
          rect: Rect {
            x: 0,
            y: 0,
            width: 4,
            height: 3,
          },
          content_width: 4,
          content_height: 4,
          overflow_x: Overflow::Auto,
          scrollbar: ScrollbarPolicy {
            vertical: ScrollbarVisibility::Auto,
            horizontal: ScrollbarVisibility::Auto,
          },
          ..Default::default()
        },
      )
      .unwrap();
    let mut canvas = LayerService::new();
    canvas.begin_frame(&layout);
    pool.prepare_canvas(&mut canvas, &layout);

    assert!(
      pool
        .scroll_box_hit_rect(
          id,
          Rect {
            x: 2,
            y: 1,
            width: 1,
            height: 1
          },
          &canvas,
        )
        .is_some()
    );
    assert_eq!(
      pool.scroll_box_hit_rect(
        id,
        Rect {
          x: 3,
          y: 0,
          width: 1,
          height: 1
        },
        &canvas,
      ),
      None
    );
    assert_eq!(
      pool.scroll_box_hit_rect(
        id,
        Rect {
          x: 0,
          y: 2,
          width: 1,
          height: 1
        },
        &canvas,
      ),
      None
    );
  }
}
