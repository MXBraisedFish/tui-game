//! Shared UI object ownership, surface ordering, and queued interaction events.

pub(crate) mod interactives;
mod pointer_scope;
pub(crate) mod surfaces;
use pointer_scope::PointerScope;
pub use pointer_scope::PointerScopeId;
use std::collections::HashMap;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};

use interactives::hit_area::{HitAreaEvent, HitAreaId, HitAreaObjects};
use interactives::hyperlink::{HyperlinkEvent, HyperlinkId, HyperlinkObjects};
use interactives::pointer::max_hit_order_at;
use interactives::text_input::{TextInputEvent, TextInputObjects};
use surfaces::markdown_view::{MarkdownEvent, MarkdownViewId, MarkdownViewObjects};
use surfaces::progress_bar::ProgressBarObjects;
use surfaces::scroll_box::{ScrollBoxEvent, ScrollBoxObjects};
use surfaces::slice::SliceObjects;
use surfaces::surface::{SurfaceId, SurfaceLayerBindings};
use surfaces::table::TableObjects;
use tg_core_input::InputActionEvent;
use tg_service_layer::{LayerBand, LayerGroupId, LayerId, LayerService};

static NEXT_POOL_ID: AtomicU64 = AtomicU64::new(1);

/// Pointer-routing metadata associated with one visual layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerPointerMeta {
  /// The stable surface rank used for pointer occlusion.
  pub hit_rank: usize,
  /// Whether pointer events may pass through the layer.
  pub event_passthrough: bool,
}

/// Shared UI object state, surface ordering, and interaction events owned by one view or session.
///
/// # Fields
///
/// * `events` - Pending events retained in delivery order.
/// * `surfaces` - The ordered surfaces retained by this owner.
/// * `hit_areas` - The hit areas.
/// * `hyperlinks` - The hyperlinks.
/// * `markdown_views` - The markdown views.
/// * `text_inputs` - The text inputs.
/// * `slices` - The slices.
/// * `scroll_boxes` - The scroll boxes.
/// * `progress_bars` - The progress bars.
/// * `tables` - The tables.
pub struct UiObjectPool {
  id: u64,
  pub(crate) layer_group: LayerGroupId,
  pub(crate) layer_band: LayerBand,
  pub(crate) band_priority: u16,
  pub(crate) primary_layer_opaque: bool,
  pub(crate) layer_bindings: RefCell<SurfaceLayerBindings>,
  layer_pointer_meta: RefCell<HashMap<LayerId, LayerPointerMeta>>,
  render_order: u64,
  next_pointer_scope: u64,
  next_embedded_slice: u64,
  pointer_scopes: HashMap<PointerScopeId, PointerScope>,
  order_scopes: HashMap<u64, PointerScopeId>,
  scope_stack: Vec<PointerScopeId>,
  pointer_regions: Vec<(tg_service_layout::Rect, usize, u64)>,
  // Updated by prepare_canvas while preserving its shared-reference API.
  pointer_surfaces: RefCell<Vec<(tg_service_layout::Rect, usize, bool)>>,
  /// Pending events retained in delivery order.
  pub(crate) events: VecDeque<UiComponentEvent>,
  /// The ordered surfaces retained by this owner.
  pub(crate) surfaces: Vec<SurfaceId>,
  /// The hit areas.
  pub(crate) hit_areas: HitAreaObjects,
  /// The hyperlinks.
  pub(crate) hyperlinks: HyperlinkObjects,
  /// The markdown views.
  pub(crate) markdown_views: MarkdownViewObjects,
  /// The text inputs.
  pub(crate) text_inputs: TextInputObjects,
  /// The slices.
  pub(crate) slices: SliceObjects,
  /// The scroll boxes.
  pub scroll_boxes: ScrollBoxObjects,
  /// The progress bars.
  pub(crate) progress_bars: ProgressBarObjects,
  /// The tables.
  pub(crate) tables: TableObjects,
}

/// A UI event payload queued for its owning consumer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiEvent {
  /// A action notification delivered to the owning consumer.
  Action(InputActionEvent),
  /// A hit area notification delivered to the owning consumer.
  HitArea(HitAreaEvent),
  /// A hyperlink notification delivered to the owning consumer.
  Hyperlink(HyperlinkEvent),
  /// A markdown notification delivered to the owning consumer.
  Markdown(MarkdownEvent),
  /// A text input notification delivered to the owning consumer.
  TextInput(TextInputEvent),
  /// A scroll box notification delivered to the owning consumer.
  ScrollBox(ScrollBoxEvent),
}

/// A UI component event payload queued for its owning consumer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum UiComponentEvent {
  /// A hit area notification delivered to the owning consumer.
  HitArea(HitAreaEvent),
  /// A hyperlink notification delivered to the owning consumer.
  Hyperlink(HyperlinkEvent),
  /// A markdown notification delivered to the owning consumer.
  Markdown(MarkdownEvent),
  /// A text input notification delivered to the owning consumer.
  TextInput(TextInputEvent),
}

impl UiComponentEvent {
  /// Return the current hit area id.
  pub(crate) fn hit_area_id(&self) -> Option<HitAreaId> {
    match self {
      Self::HitArea(event) => Some(event.id()),
      Self::Hyperlink(_) | Self::Markdown(_) | Self::TextInput(_) => None,
    }
  }

  /// Return the current hyperlink id.
  pub(crate) fn hyperlink_id(&self) -> Option<HyperlinkId> {
    match self {
      Self::Hyperlink(HyperlinkEvent::Clicked { id, .. }) => Some(*id),
      Self::HitArea(_) | Self::Markdown(_) | Self::TextInput(_) => None,
    }
  }

  /// Return the current markdown id.
  pub(crate) fn markdown_id(&self) -> Option<MarkdownViewId> {
    match self {
      Self::Markdown(MarkdownEvent::LinkClicked { id, .. }) => Some(*id),
      Self::HitArea(_) | Self::Hyperlink(_) | Self::TextInput(_) => None,
    }
  }

  /// Return the current text input id.
  pub(crate) fn text_input_id(&self) -> Option<interactives::text_input::TextInputId> {
    match self {
      Self::TextInput(event) => Some(match event {
        TextInputEvent::Focused { id, .. }
        | TextInputEvent::Blurred { id, .. }
        | TextInputEvent::Changed { id, .. }
        | TextInputEvent::Submit { id, .. }
        | TextInputEvent::Cancel { id, .. }
        | TextInputEvent::Pressed { id, .. }
        | TextInputEvent::PressedOutside { id, .. } => *id,
      }),
      Self::HitArea(_) | Self::Hyperlink(_) | Self::Markdown(_) => None,
    }
  }
}

impl UiObjectPool {
  /// Create a UI object pool with its initial state.
  pub fn new() -> Self {
    let id = NEXT_POOL_ID.fetch_add(1, Ordering::Relaxed);
    Self {
      id,
      layer_group: LayerGroupId::DEFAULT_SESSION,
      layer_band: LayerBand::Session,
      band_priority: 0,
      primary_layer_opaque: true,
      layer_bindings: RefCell::new(SurfaceLayerBindings::default()),
      layer_pointer_meta: RefCell::new(HashMap::new()),
      render_order: 0,
      next_pointer_scope: 0,
      next_embedded_slice: 0,
      pointer_scopes: HashMap::new(),
      order_scopes: HashMap::new(),
      scope_stack: Vec::new(),
      pointer_regions: Vec::new(),
      pointer_surfaces: RefCell::new(Vec::new()),
      events: VecDeque::new(),
      surfaces: Vec::new(),
      hit_areas: HitAreaObjects::new(),
      hyperlinks: HyperlinkObjects::new(),
      markdown_views: MarkdownViewObjects::new(),
      text_inputs: TextInputObjects::new(),
      slices: SliceObjects::new(),
      scroll_boxes: ScrollBoxObjects::new(),
      progress_bars: ProgressBarObjects::new(),
      tables: TableObjects::new(),
    }
  }

  /// Return the current id.
  pub fn id(&self) -> u64 {
    self.id
  }

  /// Assign the canvas layer group, compositing band, and within-band priority for this pool.
  pub fn set_layer_binding(&mut self, group: LayerGroupId, band: LayerBand, band_priority: u16) {
    self.layer_group = group;
    self.layer_band = band;
    self.band_priority = band_priority;
  }

  /// Configure whether this pool's primary `"base"` layer slice covers lower bands when empty.
  pub fn set_primary_layer_opaque(&mut self, opaque: bool) {
    self.primary_layer_opaque = opaque;
  }

  /// Return the layer group owned by this pool.
  pub fn layer_group(&self) -> LayerGroupId {
    self.layer_group
  }

  /// Return the host compositing band assigned to this pool.
  pub fn layer_band(&self) -> LayerBand {
    self.layer_band
  }

  /// Return the within-band compositing priority assigned to this pool.
  pub fn band_priority(&self) -> u16 {
    self.band_priority
  }

  /// Store pointer-routing metadata for a visual layer.
  pub fn set_layer_pointer_meta(&self, layer: LayerId, hit_rank: usize, event_passthrough: bool) {
    self.layer_pointer_meta.borrow_mut().insert(
      layer,
      LayerPointerMeta {
        hit_rank,
        event_passthrough,
      },
    );
  }

  /// Return pointer-routing metadata for a visual layer.
  pub fn layer_pointer_meta(&self, layer: LayerId) -> Option<LayerPointerMeta> {
    self.layer_pointer_meta.borrow().get(&layer).copied()
  }

  /// Resolve a layer-local rectangle into clipped physical coordinates and pointer rank.
  pub fn layer_hit_rect(
    &self,
    layers: &LayerService,
    layer: LayerId,
    local_rect: tg_service_layout::Rect,
  ) -> Option<(tg_service_layout::Rect, (i32, i32), usize)> {
    self.layer_hit_rect_at(
      layers,
      layer,
      (i32::from(local_rect.x), i32::from(local_rect.y)),
      tg_service_layout::Size {
        width: local_rect.width,
        height: local_rect.height,
      },
    )
  }

  /// Resolve a signed layer-local rectangle into clipped physical coordinates and pointer rank.
  pub fn layer_hit_rect_at(
    &self,
    layers: &LayerService,
    layer: LayerId,
    position: (i32, i32),
    size: tg_service_layout::Size,
  ) -> Option<(tg_service_layout::Rect, (i32, i32), usize)> {
    let geometry = layers.layer_geometry(layer)?;
    let px = i64::from(geometry.content_origin.0) + i64::from(position.0);
    let py = i64::from(geometry.content_origin.1) + i64::from(position.1);
    let right = px + i64::from(size.width);
    let bottom = py + i64::from(size.height);
    let clip_left = i64::from(geometry.physical_clip.x);
    let clip_top = i64::from(geometry.physical_clip.y);
    let clip_right = clip_left + i64::from(geometry.physical_clip.width);
    let clip_bottom = clip_top + i64::from(geometry.physical_clip.height);
    let x1 = px.max(clip_left);
    let y1 = py.max(clip_top);
    let x2 = right.min(clip_right);
    let y2 = bottom.min(clip_bottom);
    if x2 <= x1 || y2 <= y1 {
      return None;
    }
    Some((
      tg_service_layout::Rect {
        x: x1 as u16,
        y: y1 as u16,
        width: (x2 - x1) as u16,
        height: (y2 - y1) as u16,
      },
      geometry.content_origin,
      self
        .layer_pointer_meta(layer)
        .map_or(0, |meta| meta.hit_rank),
    ))
  }

  /// Return this pool's ordered surfaces from bottom to top.
  pub fn surface_order(&self) -> &[SurfaceId] {
    &self.surfaces
  }

  /// Allocate the next drawing-order value for hit-test precedence.
  pub(crate) fn next_render_order(&mut self) -> u64 {
    self.render_order += 1;
    if let Some(scope) = self.scope_stack.last() {
      self.order_scopes.insert(self.render_order, *scope);
    }
    self.render_order
  }

  /// Reset drawing order and per-frame interaction geometry before rendering the pool.
  pub fn begin_render(&mut self) {
    self.render_order = 0;
    self.pointer_scopes.clear();
    self.order_scopes.clear();
    self.scope_stack.clear();
    self.pointer_regions.clear();
    self.hit_areas.clear_hits();
    self.hyperlinks.clear_hits();
    self.markdown_views.clear_hits();
    self.text_inputs.clear_hits();
  }

  /// Return the highest blocking surface rank at a physical terminal point.
  pub(crate) fn pointer_surface_rank(&self, x: u16, y: u16) -> usize {
    self
      .pointer_surfaces
      .borrow()
      .iter()
      .filter(|(rect, _, passthrough)| !passthrough && rect.contains(x, y))
      .map(|(_, rank, _)| *rank)
      .max()
      .unwrap_or(0)
  }

  /// Report whether a pointer remains within a control's original surface.
  pub(crate) fn pointer_parent_contains(&self, rank: usize, order: u64, x: u16, y: u16) -> bool {
    // Captured drags may cross sibling controls, but a later embedded layer still occludes them.
    if let Some((top_rank, top_order)) = self.pointer_order_at(x, y)
      && (top_rank > rank
        || (top_rank == rank
          && top_order > order
          && self.order_scopes.get(&top_order) != self.order_scopes.get(&order)))
    {
      return false;
    }
    if let Some(scope) = self
      .order_scopes
      .get(&order)
      .and_then(|id| self.pointer_scopes.get(id))
      && !scope.clip.contains(x, y)
    {
      return false;
    }
    let surfaces = self.pointer_surfaces.borrow();
    rank == usize::MAX
      || surfaces.is_empty()
      || surfaces
        .iter()
        .any(|(rect, current, _)| *current == rank && rect.contains(x, y))
  }

  /// Return the foremost consuming control or blocking surface at a physical point.
  ///
  /// Controls use their owning surface rank before their frame drawing order. New interactive
  /// components must participate here so lower controls stop at the first consuming control.
  pub(crate) fn pointer_order_at(&self, x: u16, y: u16) -> Option<(usize, u64)> {
    let area = max_hit_order_at(
      x,
      y,
      self
        .hit_areas
        .areas
        .values()
        .filter(|state| !state.options.event_passthrough)
        .filter_map(|state| state.hit),
    );
    let link = max_hit_order_at(
      x,
      y,
      self
        .hyperlinks
        .links
        .values()
        .filter(|state| !state.options.event_passthrough)
        .filter_map(|state| state.hit),
    );
    let input = self.text_inputs.pointer_order_at(x, y);
    let markdown = max_hit_order_at(
      x,
      y,
      self
        .markdown_views
        .views
        .values()
        .filter(|view| !view.options.event_passthrough)
        .flat_map(|view| view.hits.iter().map(|hit| hit.pointer)),
    );
    let surface = self.pointer_surface_rank(x, y);
    let region = self
      .pointer_regions
      .iter()
      .filter(|(rect, _, _)| rect.contains(x, y))
      .map(|(_, rank, order)| (*rank, *order))
      .max();
    [
      area,
      link,
      input,
      markdown,
      region,
      (surface > 0).then_some((surface, 0)),
    ]
    .into_iter()
    .flatten()
    .max()
  }

  /// Report whether a control owns pointer input at a physical terminal point.
  pub(crate) fn pointer_region_is_top(&self, rank: usize, order: u64, x: u16, y: u16) -> bool {
    self
      .pointer_order_at(x, y)
      .is_none_or(|top| (rank, order) >= top)
  }

  /// Queue the hit event in delivery order.
  pub(crate) fn push_hit_event(&mut self, event: HitAreaEvent) {
    self.events.push_back(UiComponentEvent::HitArea(event));
  }

  /// Queue the hyperlink event in delivery order.
  pub(crate) fn push_hyperlink_event(&mut self, event: HyperlinkEvent) {
    self.events.push_back(UiComponentEvent::Hyperlink(event));
  }

  /// Queue the markdown event in delivery order.
  pub(crate) fn push_markdown_event(&mut self, event: MarkdownEvent) {
    self.events.push_back(UiComponentEvent::Markdown(event));
  }

  /// Queue the text event in delivery order.
  pub(crate) fn push_text_event(&mut self, event: TextInputEvent) {
    self.events.push_back(UiComponentEvent::TextInput(event));
  }

  /// Pop the next queued UI interaction event.
  pub fn pop_event(&mut self) -> Option<UiEvent> {
    self.events.pop_front().map(|event| match event {
      UiComponentEvent::HitArea(event) => UiEvent::HitArea(event),
      UiComponentEvent::Hyperlink(event) => UiEvent::Hyperlink(event),
      UiComponentEvent::Markdown(event) => UiEvent::Markdown(event),
      UiComponentEvent::TextInput(event) => UiEvent::TextInput(event),
    })
  }

  /// Report whether the pool contains the specified drawing surface.
  pub(crate) fn surface_exists(&self, surface: SurfaceId) -> bool {
    match surface {
      SurfaceId::Slice(id) => self.slices.slices.contains_key(&id),
      SurfaceId::ScrollBox(id) => self.scroll_boxes.boxes.contains_key(&id),
    }
  }

  /// Move a surface to the front or back of the pool's ordered surface list.
  pub(crate) fn move_surface_to_edge(&mut self, surface: SurfaceId, back: bool) -> bool {
    let Some(index) = self.surfaces.iter().position(|current| *current == surface) else {
      return false;
    };
    self.surfaces.remove(index);
    if back {
      self.surfaces.insert(0, surface);
    } else {
      self.surfaces.push(surface);
    }
    true
  }

  /// Move a surface relative to a peer while retaining valid pool ordering.
  ///
  /// # Arguments
  ///
  /// * `surface` - The destination drawing surface and its clipping bounds.
  /// * `target` - The object or resource affected by the operation.
  /// * `above` - The above.
  pub(crate) fn move_surface_relative(
    &mut self,
    surface: SurfaceId,
    target: SurfaceId,
    above: bool,
  ) -> bool {
    if surface == target || !self.surface_exists(surface) || !self.surface_exists(target) {
      return false;
    }
    self.surfaces.retain(|current| *current != surface);
    let Some(target_index) = self.surfaces.iter().position(|current| *current == target) else {
      return false;
    };
    self
      .surfaces
      .insert(target_index + usize::from(above), surface);
    true
  }
}

impl Default for UiObjectPool {
  fn default() -> Self {
    Self::new()
  }
}

/// The contract for accessing or implementing UI object pool owner.
pub trait UiObjectPoolOwner {
  /// Return the current objects.
  fn objects(&self) -> &UiObjectPool;
  /// Return mutable access to the owned objects.
  fn objects_mut(&mut self) -> &mut UiObjectPool;
}
