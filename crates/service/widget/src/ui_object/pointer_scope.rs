//! Frame-local clipping and pointer ownership for embedded layer components.

use super::*;
use std::collections::HashSet;
use tg_service_layout::Rect;

/// The identity of an embedded pointer scope within one object pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PointerScopeId(pub u64);

pub(super) struct PointerScope {
  pub parent: Option<PointerScopeId>,
  pub clip: Rect,
}

impl UiObjectPool {
  /// Route one physical mouse event through visible controls in drawing order.
  ///
  /// Passing controls respond while allowing lower controls to receive the same event.
  /// Preserve pending notifications and order newly generated control events from front to back.
  ///
  /// # Arguments
  ///
  /// * `text_input` - The text editing service retaining keyboard focus and drag selection.
  /// * `canvas` - The frame whose clipped geometry is used for interaction.
  /// * `scrollboxes` - The frame's dynamic containers, including document scrollboxes.
  /// * `event` - The physical mouse observation.
  pub fn route_mouse_event(
    &mut self,
    text_input: &mut crate::TextInputService,
    canvas: &tg_service_layer::LayerService,
    scrollboxes: &mut [&mut crate::ScrollBoxWidget],
    event: tg_core_input::MouseEvent,
  ) -> bool {
    let pending = self.events.len();
    scrollboxes.sort_by_key(|widget| std::cmp::Reverse(widget.frame_order()));
    let mut consumed = false;
    for widget in scrollboxes {
      if widget.route_mouse(self, event) && !widget.options().event_passthrough {
        consumed = true;
        break;
      }
    }
    consumed |= crate::MarkdownService::new().route_mouse_event(self, text_input, event);
    consumed |= crate::HyperlinkService::new().route_mouse_event(self, text_input, event);
    consumed |=
      crate::HitAreaService::new().route_widget_mouse_event(self, text_input, canvas, event);
    let mut generated = self
      .events
      .split_off(pending)
      .into_iter()
      .collect::<Vec<_>>();
    generated.sort_by_key(|event| {
      let order = if let Some(id) = event.hit_area_id() {
        self
          .hit_areas
          .areas
          .get(&id)
          .and_then(|state| state.hit)
          .map(|hit| hit.z_key())
      } else if let Some(id) = event.hyperlink_id() {
        self
          .hyperlinks
          .links
          .get(&id)
          .and_then(|state| state.hit)
          .map(|hit| hit.z_key())
      } else if let Some(id) = event.text_input_id() {
        self.text_inputs.pointer_order(id)
      } else if let Some(id) = event.markdown_id() {
        self
          .markdown_views
          .views
          .get(&id)
          .and_then(|state| state.hits.iter().map(|hit| hit.pointer.z_key()).max())
      } else {
        None
      };
      let phase = if matches!(
        event,
        UiComponentEvent::HitArea(HitAreaEvent::HoverLeave { .. })
      ) {
        0
      } else {
        1
      };
      (phase, std::cmp::Reverse(order))
    });
    self.events.extend(generated);
    consumed
  }

  /// Release pointer captures invalidated by the just-completed drawing pass.
  pub fn finish_pointer_frame(&mut self, text_input: &mut crate::TextInputService) {
    let mut pressed = std::mem::take(&mut self.hit_areas.pressed);
    pressed.retain(|_, capture| {
      self
        .hit_areas
        .areas
        .get(&capture.id)
        .and_then(|state| state.hit)
        .is_some_and(|hit| {
          self.pointer_parent_contains(hit.surface_rank, hit.order, capture.last_x, capture.last_y)
        })
    });
    self.hit_areas.pressed = pressed;

    let mut pressed_links = std::mem::take(&mut self.hyperlinks.pressed);
    pressed_links.retain(|id| {
      self
        .hyperlinks
        .links
        .get(id)
        .and_then(|state| state.hit)
        .is_some_and(|hit| hit.is_visible(self))
    });
    self.hyperlinks.pressed = pressed_links;
    text_input.release_hidden_focus(self);
  }

  pub(crate) fn pointer_rect_is_visible(&self, rect: Rect, rank: usize, order: u64) -> bool {
    (rect.y..rect.y.saturating_add(rect.height)).any(|y| {
      (rect.x..rect.x.saturating_add(rect.width))
        .any(|x| self.pointer_parent_contains(rank, order, x, y))
    })
  }

  /// Allocate a pointer scope independent of user widget identities.
  pub fn allocate_pointer_scope(&mut self) -> PointerScopeId {
    self.next_pointer_scope += 1;
    PointerScopeId(self.next_pointer_scope)
  }
  /// Allocate a private surface identity outside the user slice identifier range.
  pub fn allocate_embedded_slice(&mut self) -> crate::SliceId {
    self.next_embedded_slice += 1;
    crate::SliceId(u64::MAX - self.next_embedded_slice)
  }
  /// Enter an ancestor-clipped pointer scope; reject cycles and nesting deeper than 32.
  pub fn begin_pointer_scope(&mut self, id: PointerScopeId, clip: Rect) -> bool {
    if self.scope_stack.len() >= 32 || self.scope_stack.contains(&id) {
      return false;
    }
    self.pointer_scopes.insert(
      id,
      PointerScope {
        parent: self.scope_stack.last().copied(),
        clip,
      },
    );
    self.scope_stack.push(id);
    true
  }
  /// Leave the current pointer scope after replaying its descendants.
  pub fn end_pointer_scope(&mut self) {
    self.scope_stack.pop();
  }
  /// Register an opaque component rectangle at the current drawing position.
  pub fn register_pointer_region(&mut self, rank: usize, rect: Rect) -> u64 {
    let order = self.next_render_order();
    if rect.width > 0 && rect.height > 0 {
      self.pointer_regions.push((rect, rank, order));
    }
    order
  }
  /// Refresh root-layer occlusion after detaching embedded surfaces from global composition.
  pub fn refresh_pointer_surfaces(&self, canvas: &tg_service_layer::LayerService) {
    let mut surfaces = Vec::new();
    for layer in canvas.ordered_group_layers(self.layer_group) {
      let Some(meta) = self.layer_pointer_meta(layer.id) else {
        continue;
      };
      if meta.hit_rank > 0
        && let Some(rect) = canvas.resolved_layer_clip(layer.id)
      {
        surfaces.push((rect, meta.hit_rank, meta.event_passthrough));
      }
    }
    let viewport = canvas.group_viewport(self.layer_group);
    let bindings = self.layer_bindings.borrow();
    for binding in bindings.scroll_boxes.values() {
      if !binding.visible {
        continue;
      }
      let occupied = Rect {
        x: viewport.x.saturating_add(binding.layout.occupied_rect.x),
        y: viewport.y.saturating_add(binding.layout.occupied_rect.y),
        width: binding.layout.occupied_rect.width,
        height: binding.layout.occupied_rect.height,
      };
      if occupied.width > 0 && occupied.height > 0 {
        surfaces.push((occupied, binding.rank, false));
      }
    }
    *self.pointer_surfaces.borrow_mut() = surfaces;
  }
  pub(crate) fn scope_contains_order(&self, scope: PointerScopeId, order: u64) -> bool {
    let mut current = self.order_scopes.get(&order).copied();
    for _ in 0..32 {
      let Some(id) = current else {
        return false;
      };
      if id == scope {
        return true;
      }
      current = self.pointer_scopes.get(&id).and_then(|scope| scope.parent);
    }
    false
  }
  pub(crate) fn is_pointer_region(&self, rank: usize, order: u64) -> bool {
    self
      .pointer_regions
      .iter()
      .any(|(_, current_rank, current_order)| (*current_rank, *current_order) == (rank, order))
  }
  /// Invalidate only hit geometry belonging to a removed embedded container.
  pub fn invalidate_pointer_scope(&mut self, id: PointerScopeId) {
    let orders = self
      .order_scopes
      .keys()
      .copied()
      .filter(|order| self.scope_contains_order(id, *order))
      .collect::<HashSet<_>>();
    self
      .pointer_regions
      .retain(|(_, _, order)| !orders.contains(order));
    for state in self.hit_areas.areas.values_mut() {
      if state.hit.is_some_and(|hit| orders.contains(&hit.order)) {
        state.hit = None;
      }
    }
    for state in self.hyperlinks.links.values_mut() {
      if state.hit.is_some_and(|hit| orders.contains(&hit.order)) {
        state.hit = None;
      }
    }
    self.text_inputs.invalidate_orders(&orders);
    for view in self.markdown_views.views.values_mut() {
      if view
        .hits
        .iter()
        .any(|hit| orders.contains(&hit.pointer.order))
      {
        view.pressed = None;
      }
      view.hits.retain(|hit| !orders.contains(&hit.pointer.order));
    }
  }
}
