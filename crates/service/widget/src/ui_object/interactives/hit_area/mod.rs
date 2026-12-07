//! Pointer hit regions resolved against the surface used for drawing.

mod state;
mod types;

pub(crate) use self::state::HitAreaObjects;
use self::state::{HitAreaState, HitSnapshot, PressState};
pub use self::types::{HitAreaEvent, HitAreaId, HitAreaOptions};
use crate::UiObjectPool;
use crate::{ScrollBoxId, SliceId, TextInputService};
use tg_core_input::{MouseButton, MouseEvent, MouseEventKind};
use tg_service_canvas::CanvasService;
use tg_service_layout::Rect;

/// The public entry point for hit area operations.
#[derive(Default)]
pub struct HitAreaService;

impl HitAreaService {
  /// Create a hit area service with its initial state.
  pub fn new() -> Self {
    Self
  }

  /// Create an owned hit area object and return its identity.
  pub fn create(&self, pool: &mut UiObjectPool, options: HitAreaOptions) -> HitAreaId {
    let id = HitAreaId(pool.hit_areas.next_id);
    pool.hit_areas.next_id += 1;
    pool
      .hit_areas
      .areas
      .insert(id, HitAreaState { hit: None, options });
    id
  }

  /// Remove the identified widget object and release its owned state.
  pub fn remove(&self, pool: &mut UiObjectPool, id: HitAreaId) -> bool {
    if pool.hit_areas.areas.remove(&id).is_none() {
      return false;
    }
    pool.hit_areas.hovered.retain(|current| *current != id);
    pool.hit_areas.pressed.retain(|_, state| state.id != id);
    pool.events.retain(|event| event.hit_area_id() != Some(id));
    true
  }

  /// Report whether the identified widget object is still present.
  pub fn exists(&self, pool: &UiObjectPool, id: HitAreaId) -> bool {
    pool.hit_areas.areas.contains_key(&id)
  }

  /// Replace the event options of an existing hit region.
  ///
  /// # Arguments
  ///
  /// * `pool` - The pool owning the region.
  /// * `id` - The region to change.
  /// * `options` - The replacement hover and drag options.
  pub fn set_options(
    &self,
    pool: &mut UiObjectPool,
    id: HitAreaId,
    options: HitAreaOptions,
  ) -> bool {
    let Some(area) = pool.hit_areas.areas.get_mut(&id) else {
      return false;
    };
    area.options = options;
    true
  }

  /// Register a signed base-surface region, clipping negative coordinates before hit testing.
  ///
  /// # Arguments
  ///
  /// * `pool` - The pool owning the region.
  /// * `id` - The region to submit for this frame.
  /// * `position` - The signed column and row in the base surface.
  /// * `size` - The width and height in terminal cells.
  /// * `canvas` - The canvas providing the current viewport and clipping bounds.
  pub fn render_at(
    &self,
    pool: &mut UiObjectPool,
    id: HitAreaId,
    position: (i32, i32),
    size: tg_service_layout::Size,
    canvas: &CanvasService,
  ) -> bool {
    let resolved = canvas.base_hit_rect_at(position, size);
    self.render_resolved(pool, id, resolved)
  }

  /// Register a signed hit region clipped to its owning slice.
  ///
  /// # Arguments
  ///
  /// * `pool` - The owning UI pool.
  /// * `id` - The hit region identity.
  /// * `slice` - The owning slice identity.
  /// * `position` - Coordinates in the original slice.
  /// * `size` - The original region dimensions.
  /// * `canvas` - The prepared surfaces and viewport.
  pub fn render_at_on(
    &self,
    pool: &mut UiObjectPool,
    id: HitAreaId,
    slice: SliceId,
    position: (i32, i32),
    size: tg_service_layout::Size,
    canvas: &CanvasService,
  ) -> bool {
    self.render_resolved(pool, id, canvas.slice_hit_rect_at(slice, position, size))
  }

  /// Report whether the addressed object is hovered.
  pub fn is_hovered(&self, pool: &UiObjectPool, id: HitAreaId) -> bool {
    pool.hit_areas.areas.contains_key(&id) && pool.hit_areas.hovered.contains(&id)
  }

  /// Report whether the addressed object is pressed.
  ///
  /// # Arguments
  ///
  /// * `pool` - The object pool that owns the component.
  /// * `id` - The identifier of the owned object.
  /// * `button` - The mouse button to query.
  pub fn is_pressed(&self, pool: &UiObjectPool, id: HitAreaId, button: MouseButton) -> bool {
    pool
      .hit_areas
      .pressed
      .get(&(button, id))
      .is_some_and(|pressed| pressed.id == id)
  }

  /// Return the current pointer location in developer-viewport coordinates.
  pub fn pointer_position(&self, pool: &UiObjectPool) -> Option<(u16, u16)> {
    pool.hit_areas.pointer
  }

  /// Return the pointer coordinates relative to the identified hit region.
  pub fn local_pointer_position(&self, pool: &UiObjectPool, id: HitAreaId) -> Option<(u16, u16)> {
    let (x, y) = pool.hit_areas.physical_pointer?;
    let hit = pool.hit_areas.areas.get(&id)?.hit?;
    hit
      .rect
      .contains(x, y)
      .then(|| (x - hit.rect.x, y - hit.rect.y))
  }

  /// Render the hit area service into its requested terminal-cell surface.
  ///
  /// # Arguments
  ///
  /// * `pool` - The object pool that owns the component.
  /// * `id` - The identifier of the owned object.
  /// * `rect` - The rectangular region in terminal cells.
  /// * `canvas` - The clipped canvas used for drawing.
  pub fn render(
    &self,
    pool: &mut UiObjectPool,
    id: HitAreaId,
    rect: Rect,
    canvas: &CanvasService,
  ) -> bool {
    self.render_resolved(pool, id, canvas.base_hit_rect(rect))
  }

  /// Render the component into the identified clipped slice and update its interaction geometry.
  ///
  /// # Arguments
  ///
  /// * `pool` - The object pool that owns the component.
  /// * `id` - The identifier of the owned object.
  /// * `slice` - The slice.
  /// * `rect` - The rectangular region in terminal cells.
  /// * `canvas` - The clipped canvas used for drawing.
  pub fn render_on(
    &self,
    pool: &mut UiObjectPool,
    id: HitAreaId,
    slice: SliceId,
    rect: Rect,
    canvas: &CanvasService,
  ) -> bool {
    self.render_resolved(pool, id, canvas.slice_hit_rect(slice, rect))
  }

  /// Register a hit region in scroll-box content coordinates, clipped to its viewport.
  ///
  /// # Arguments
  ///
  /// * `pool` - The owning UI pool.
  /// * `id` - The region to submit for this frame.
  /// * `scroll_box` - The prepared scroll box containing the region.
  /// * `rect` - The region in unscrolled content coordinates.
  /// * `canvas` - The prepared canvas providing viewport clipping and surface order.
  pub fn render_in_scroll_box(
    &self,
    pool: &mut UiObjectPool,
    id: HitAreaId,
    scroll_box: ScrollBoxId,
    rect: Rect,
    canvas: &CanvasService,
  ) -> bool {
    self.render_resolved(pool, id, canvas.scroll_box_hit_rect(scroll_box, rect))
  }

  /// Render the component into the physical host surface and update its interaction geometry.
  ///
  /// # Arguments
  ///
  /// * `pool` - The object pool that owns the component.
  /// * `id` - The identifier of the owned object.
  /// * `rect` - The rectangular region in terminal cells.
  /// * `canvas` - The clipped canvas used for drawing.
  pub fn render_host(
    &self,
    pool: &mut UiObjectPool,
    id: HitAreaId,
    rect: Rect,
    canvas: &CanvasService,
  ) -> bool {
    self.render_resolved(pool, id, canvas.host_hit_rect(rect))
  }

  fn render_resolved(
    &self,
    pool: &mut UiObjectPool,
    id: HitAreaId,
    resolved: Option<(Rect, (i32, i32), usize)>,
  ) -> bool {
    if !pool.hit_areas.areas.contains_key(&id) {
      return false;
    }
    let order = pool.next_render_order();
    let state = pool.hit_areas.areas.get_mut(&id).unwrap();
    state.hit = resolved.map(|(rect, origin, surface_rank)| HitSnapshot {
      rect,
      order,
      origin,
      surface_rank,
    });
    true
  }

  /// Route a pointer event through the component's current hit regions and focus state.
  ///
  /// # Arguments
  ///
  /// * `pool` - The object pool that owns the component.
  /// * `text_input` - The text input.
  /// * `canvas` - The clipped canvas used for drawing.
  /// * `event` - The event to apply or route.
  pub fn route_mouse_event(
    &self,
    pool: &mut UiObjectPool,
    text_input: &mut TextInputService,
    canvas: &CanvasService,
    event: MouseEvent,
  ) -> bool {
    self.route_pointer(pool, text_input, canvas, event, false)
  }

  pub(crate) fn route_widget_mouse_event(
    &self,
    pool: &mut UiObjectPool,
    text_input: &mut TextInputService,
    canvas: &CanvasService,
    event: MouseEvent,
  ) -> bool {
    self.route_pointer(pool, text_input, canvas, event, true)
  }

  fn route_pointer(
    &self,
    pool: &mut UiObjectPool,
    text_input: &mut TextInputService,
    canvas: &CanvasService,
    event: MouseEvent,
    raw_transitions: bool,
  ) -> bool {
    let pointer_order = pool.pointer_order_at(event.x, event.y);
    let blocking_rank = pointer_order.map_or(0, |order| order.0);
    let areas = &pool.hit_areas.areas;
    pool.hit_areas.pressed.retain(|_, pressed| {
      areas
        .get(&pressed.id)
        .and_then(|area| area.hit)
        .is_some_and(|hit| hit.surface_rank >= blocking_rank)
    });
    let blocked =
      pointer_order.is_some_and(|(rank, order)| order == 0 || pool.is_pointer_region(rank, order));
    if !raw_transitions && matches!(event.kind, MouseEventKind::Hold | MouseEventKind::Scroll) {
      let captured = event.button.is_some_and(|button| {
        pool.hit_areas.pressed.keys().any(|(pressed_button, id)| {
          *pressed_button == button && !pool.hit_areas.areas[id].options.event_passthrough
        })
      });
      return text_input.route_mouse_event(pool, event) || captured || blocked;
    }
    let mut hits = pool
      .hit_areas
      .areas
      .iter()
      .filter_map(|(id, state)| {
        let hit = state.hit?;
        (hit.rect.contains(event.x, event.y)
          && pool.pointer_region_is_top(hit.surface_rank, hit.order, event.x, event.y))
        .then_some((*id, (hit.surface_rank, hit.order)))
      })
      .collect::<Vec<_>>();
    hits.sort_by_key(|(_, order)| std::cmp::Reverse(*order));
    let ids = hits.iter().map(|(id, _)| *id).collect::<Vec<_>>();
    let consumes = ids
      .iter()
      .any(|id| !pool.hit_areas.areas[id].options.event_passthrough);
    let text_order = text_input.mouse_hit_order(pool, event.x, event.y);
    pool.hit_areas.pointer = canvas.viewport_point(event.x, event.y);
    pool.hit_areas.physical_pointer = Some((event.x, event.y));
    if !matches!(event.kind, MouseEventKind::Hold | MouseEventKind::Scroll) {
      self.update_hover(pool, ids.clone(), event.x, event.y);
    }
    if blocked && ids.is_empty() && text_order.is_none() {
      if event.kind == MouseEventKind::Release {
        if let Some(button) = event.button {
          pool
            .hit_areas
            .pressed
            .retain(|(pressed_button, _), _| *pressed_button != button);
        }
        text_input.route_mouse_event(pool, event);
      }
      return true;
    }
    match event.kind {
      MouseEventKind::Move => consumes || pointer_order.is_some(),
      MouseEventKind::Press => {
        let Some(button) = event.button else {
          return blocked;
        };
        pool
          .hit_areas
          .pressed
          .retain(|(pressed_button, _), _| *pressed_button != button);
        for id in ids {
          pool.hit_areas.pressed.insert(
            (button, id),
            PressState {
              id,
              last_x: event.x,
              last_y: event.y,
            },
          );
          let (x, y) = event_point(pool, id, event.x, event.y);
          pool.push_hit_event(HitAreaEvent::Press { id, button, x, y });
        }
        text_input.route_mouse_event(pool, event) || consumes || blocked
      }
      MouseEventKind::Drag => {
        let Some(button) = event.button else {
          return blocked;
        };
        let mut captured = pool
          .hit_areas
          .pressed
          .iter()
          .filter(|((pressed_button, _), _)| *pressed_button == button)
          .map(|((_, id), press)| (*id, *press))
          .collect::<Vec<_>>();
        captured.sort_by_key(|(id, _)| {
          std::cmp::Reverse(
            pool.hit_areas.areas[id]
              .hit
              .map(|hit| (hit.surface_rank, hit.order)),
          )
        });
        let mut captured_consumes = false;
        for (id, press) in captured {
          let state = &pool.hit_areas.areas[&id];
          let options = state.options;
          let Some(hit) = state.hit else {
            continue;
          };
          if !pool.pointer_parent_contains(hit.surface_rank, hit.order, event.x, event.y)
            || pointer_order.is_some_and(|top| top.0 > hit.surface_rank)
          {
            continue;
          }
          captured_consumes |= !options.event_passthrough;
          if let Some(current) = pool.hit_areas.pressed.get_mut(&(button, id)) {
            current.last_x = event.x;
            current.last_y = event.y;
          }
          if options.drag {
            let (x, y) = event_point(pool, id, event.x, event.y);
            pool.push_hit_event(HitAreaEvent::Drag {
              id,
              button,
              x,
              y,
              dx: i32::from(event.x) - i32::from(press.last_x),
              dy: i32::from(event.y) - i32::from(press.last_y),
            });
          }
        }
        text_input.route_mouse_event(pool, event) || captured_consumes || consumes || blocked
      }
      MouseEventKind::Release => {
        let Some(button) = event.button else {
          return blocked;
        };
        for id in ids {
          let (x, y) = event_point(pool, id, event.x, event.y);
          pool.push_hit_event(HitAreaEvent::Release { id, button, x, y });
          if !raw_transitions && pool.hit_areas.pressed.contains_key(&(button, id)) {
            pool.push_hit_event(HitAreaEvent::Click { id, button, x, y });
          }
        }
        pool
          .hit_areas
          .pressed
          .retain(|(pressed_button, _), _| *pressed_button != button);
        text_input.route_mouse_event(pool, event) || consumes || blocked
      }
      MouseEventKind::Hold | MouseEventKind::Scroll => {
        for id in ids {
          let (x, y) = event_point(pool, id, event.x, event.y);
          let notification = match (event.kind, event.button, event.scroll) {
            (MouseEventKind::Hold, Some(button), _) => HitAreaEvent::Hold { id, button, x, y },
            (MouseEventKind::Scroll, _, Some(direction)) => HitAreaEvent::Scroll {
              id,
              direction,
              x,
              y,
            },
            _ => break,
          };
          pool.push_hit_event(notification);
        }
        text_input.route_mouse_event(pool, event) || consumes || blocked
      }
    }
  }

  /// Clear pressed and hovered state after terminal focus is lost.
  pub fn focus_lost(&self, pool: &mut UiObjectPool) {
    let previous = std::mem::take(&mut pool.hit_areas.hovered);
    if let Some((x, y)) = pool.hit_areas.physical_pointer {
      for id in previous {
        let (x, y) = event_point(pool, id, x, y);
        pool.push_hit_event(HitAreaEvent::HoverLeave { id, x, y });
      }
    }
    pool.hit_areas.pressed.clear();
  }

  /// Clear the component's active pointer state when its surface loses input ownership.
  pub fn deactivate(&self, pool: &mut UiObjectPool) {
    pool.hit_areas.hovered.clear();
    pool.hit_areas.pressed.clear();
    pool.hit_areas.pointer = None;
    pool.hit_areas.physical_pointer = None;
    for state in pool.hit_areas.areas.values_mut() {
      state.hit = None;
    }
    pool.events.clear();
  }

  fn update_hover(&self, pool: &mut UiObjectPool, current: Vec<HitAreaId>, x: u16, y: u16) {
    let previous = std::mem::take(&mut pool.hit_areas.hovered);
    for id in previous.iter().filter(|id| !current.contains(id)) {
      let (x, y) = event_point(pool, *id, x, y);
      pool.push_hit_event(HitAreaEvent::HoverLeave { id: *id, x, y });
    }
    for id in &current {
      let (x, y) = event_point(pool, *id, x, y);
      if !previous.contains(id) {
        pool.push_hit_event(HitAreaEvent::HoverEnter { id: *id, x, y });
      } else if pool.hit_areas.areas[id].options.hover_move {
        pool.push_hit_event(HitAreaEvent::HoverMove { id: *id, x, y });
      }
    }
    pool.hit_areas.hovered = current;
  }
}

fn event_point(pool: &UiObjectPool, id: HitAreaId, x: u16, y: u16) -> (u16, u16) {
  pool.hit_areas.areas[&id]
    .hit
    .map(|hit| {
      (
        i32::from(x)
          .saturating_sub(hit.origin.0)
          .clamp(0, i32::from(u16::MAX)) as u16,
        i32::from(y)
          .saturating_sub(hit.origin.1)
          .clamp(0, i32::from(u16::MAX)) as u16,
      )
    })
    .unwrap_or((x, y))
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::{
    SliceLength, SliceOptions, SliceRect, SliceService, TextInputEvent, TextInputMode,
    TextInputOptions, TextInputRenderParams, UiEvent,
  };
  use tg_service_canvas::CanvasService;
  use tg_service_layout::LayoutService;

  fn mouse(kind: MouseEventKind, button: Option<MouseButton>, x: u16, y: u16) -> MouseEvent {
    MouseEvent {
      kind,
      button,
      scroll: None,
      x,
      y,
    }
  }

  fn events(pool: &mut UiObjectPool) -> Vec<UiEvent> {
    std::iter::from_fn(|| pool.pop_event()).collect()
  }

  fn rect(x: u16, y: u16, width: u16, height: u16) -> Rect {
    Rect {
      x,
      y,
      width,
      height,
    }
  }

  #[test]
  fn omitted_region_releases_capture_before_dragging() {
    let service = HitAreaService::new();
    let mut pool = UiObjectPool::new();
    let canvas = CanvasService::new();
    let mut input = TextInputService::new();
    let id = service.create(
      &mut pool,
      HitAreaOptions {
        hover_move: false,
        drag: true,
        event_passthrough: false,
      },
    );
    service.render(&mut pool, id, rect(0, 0, 3, 2), &canvas);
    service.route_mouse_event(
      &mut pool,
      &mut input,
      &canvas,
      mouse(MouseEventKind::Press, Some(MouseButton::Left), 0, 0),
    );
    events(&mut pool);
    pool.begin_render();
    service.route_mouse_event(
      &mut pool,
      &mut input,
      &canvas,
      mouse(MouseEventKind::Drag, Some(MouseButton::Left), 1, 0),
    );
    assert!(!service.is_pressed(&pool, id, MouseButton::Left));
    assert!(
      !events(&mut pool)
        .iter()
        .any(|event| matches!(event, UiEvent::HitArea(HitAreaEvent::Drag { .. })))
    );
  }

  #[test]
  fn signed_regions_clip_without_overflow_and_options_can_change() {
    let service = HitAreaService::new();
    let mut pool = UiObjectPool::new();
    let canvas = CanvasService::new();
    let mut input = TextInputService::new();
    let id = service.create(&mut pool, HitAreaOptions::default());
    let size = tg_service_layout::Size {
      width: 4,
      height: 3,
    };
    assert!(service.render_at(&mut pool, id, (-2, -1), size, &canvas));
    assert!(service.route_mouse_event(
      &mut pool,
      &mut input,
      &canvas,
      mouse(MouseEventKind::Move, None, 1, 1)
    ));
    assert!(!service.route_mouse_event(
      &mut pool,
      &mut input,
      &canvas,
      mouse(MouseEventKind::Move, None, 2, 1)
    ));
    assert!(service.set_options(
      &mut pool,
      id,
      HitAreaOptions {
        hover_move: true,
        drag: true,
        event_passthrough: false,
      }
    ));
    assert_eq!(
      pool.hit_areas.areas[&id].options,
      HitAreaOptions {
        hover_move: true,
        drag: true,
        event_passthrough: false,
      }
    );
    for position in [(i32::MIN, 0), (i32::MAX, i32::MAX)] {
      assert!(service.render_at(&mut pool, id, position, size, &canvas));
      assert!(!service.route_mouse_event(
        &mut pool,
        &mut input,
        &canvas,
        mouse(MouseEventKind::Press, Some(MouseButton::Left), 0, 0)
      ));
    }
    assert!(!service.set_options(&mut pool, HitAreaId(999), HitAreaOptions::default()));
  }

  #[test]
  fn lifecycle_zero_rect_and_missing_render_are_consistent() {
    let service = HitAreaService::new();
    let mut text_input = TextInputService::new();
    let mut pool = UiObjectPool::new();
    let canvas = CanvasService::new();
    let first = service.create(&mut pool, HitAreaOptions::default());
    let second = service.create(&mut pool, HitAreaOptions::default());
    assert_eq!((first, second), (HitAreaId(1), HitAreaId(2)));
    assert!(service.exists(&pool, first));
    assert!(service.render(&mut pool, first, rect(0, 0, 0, 2), &canvas));
    assert!(!service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Move, None, 0, 0),
    ));

    service.render(&mut pool, first, rect(0, 0, 3, 2), &canvas);
    assert!(service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Move, None, 1, 1),
    ));
    pool.begin_render();
    assert!(!service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Move, None, 1, 1),
    ));
    assert!(service.remove(&mut pool, first));
    assert!(!service.remove(&mut pool, first));
  }

  #[test]
  fn overlap_hover_and_click_use_last_rendered_area() {
    let service = HitAreaService::new();
    let mut text_input = TextInputService::new();
    let mut pool = UiObjectPool::new();
    let canvas = CanvasService::new();
    let a = service.create(&mut pool, HitAreaOptions::default());
    let b = service.create(&mut pool, HitAreaOptions::default());
    service.render(&mut pool, a, rect(0, 0, 4, 4), &canvas);
    service.render(&mut pool, b, rect(2, 0, 4, 4), &canvas);

    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Move, None, 1, 1),
    );
    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Move, None, 2, 1),
    );
    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Press, Some(MouseButton::Right), 2, 1),
    );
    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Release, Some(MouseButton::Right), 2, 1),
    );

    let events = events(&mut pool);
    assert!(events.contains(&UiEvent::HitArea(HitAreaEvent::HoverLeave {
      id: a,
      x: 2,
      y: 1,
    })));
    assert!(events.contains(&UiEvent::HitArea(HitAreaEvent::HoverEnter {
      id: b,
      x: 2,
      y: 1,
    })));
    assert!(events.contains(&UiEvent::HitArea(HitAreaEvent::Click {
      id: b,
      button: MouseButton::Right,
      x: 2,
      y: 1,
    })));
  }

  #[test]
  fn slice_surface_beats_later_base_hit_and_reports_local_coordinates() {
    let service = HitAreaService::new();
    let slices = SliceService::new();
    let mut text_input = TextInputService::new();
    let mut pool = UiObjectPool::new();
    let mut layout = LayoutService::new();
    layout.resize_physical(20, 10);
    layout.set_developer_viewport(rect(3, 2, 10, 6));
    let slice = slices
      .create(
        &mut pool,
        SliceOptions {
          rect: SliceRect {
            x: 2,
            y: 1,
            width: SliceLength::Fixed(4),
            height: SliceLength::Fixed(3),
          },
          ..Default::default()
        },
      )
      .unwrap();
    let slice_area = service.create(&mut pool, HitAreaOptions::default());
    let base_area = service.create(&mut pool, HitAreaOptions::default());
    let mut canvas = CanvasService::new();
    canvas.begin_frame(&layout);
    pool.prepare_canvas(&mut canvas, &layout);

    service.render_on(&mut pool, slice_area, slice, rect(1, 1, 2, 1), &canvas);
    service.render(&mut pool, base_area, rect(3, 2, 2, 1), &canvas);
    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Move, None, 6, 4),
    );

    assert_eq!(
      events(&mut pool),
      vec![UiEvent::HitArea(HitAreaEvent::HoverEnter {
        id: slice_area,
        x: 1,
        y: 1,
      })]
    );
    assert_eq!(service.pointer_position(&pool), Some((3, 2)));
    assert_eq!(
      service.local_pointer_position(&pool, slice_area),
      Some((0, 0))
    );
  }

  #[test]
  fn negative_slice_hit_uses_the_original_slice_coordinates() {
    let service = HitAreaService::new();
    let slices = SliceService::new();
    let mut text_input = TextInputService::new();
    let mut pool = UiObjectPool::new();
    let mut layout = LayoutService::new();
    layout.resize_physical(12, 6);
    let slice = slices
      .create(
        &mut pool,
        SliceOptions {
          rect: SliceRect {
            x: 0,
            y: 0,
            width: SliceLength::Fixed(10),
            height: SliceLength::Fixed(2),
          },
          ..Default::default()
        },
      )
      .unwrap();
    assert!(slices.draw(&mut pool, slice, -4, 1));
    let area = service.create(&mut pool, HitAreaOptions::default());
    let mut canvas = CanvasService::new();
    canvas.begin_frame(&layout);
    pool.prepare_canvas(&mut canvas, &layout);
    service.render_on(&mut pool, area, slice, rect(0, 0, 10, 2), &canvas);

    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Move, None, 0, 1),
    );

    assert_eq!(
      events(&mut pool),
      vec![UiEvent::HitArea(HitAreaEvent::HoverEnter {
        id: area,
        x: 4,
        y: 0,
      })]
    );
    assert_eq!(service.local_pointer_position(&pool, area), Some((0, 0)));
  }

  #[test]
  fn default_continuous_events_are_query_only() {
    let service = HitAreaService::new();
    let mut text_input = TextInputService::new();
    let mut pool = UiObjectPool::new();
    let canvas = CanvasService::new();
    let id = service.create(&mut pool, HitAreaOptions::default());
    service.render(&mut pool, id, rect(10, 5, 4, 3), &canvas);

    assert_eq!(service.pointer_position(&pool), None);
    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Move, None, 11, 6),
    );
    events(&mut pool);
    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Move, None, 12, 6),
    );
    assert!(events(&mut pool).is_empty());
    assert!(service.is_hovered(&pool, id));
    assert_eq!(service.pointer_position(&pool), Some((12, 6)));
    assert_eq!(service.local_pointer_position(&pool, id), Some((2, 1)));

    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Press, Some(MouseButton::Left), 12, 6),
    );
    events(&mut pool);
    assert!(service.is_pressed(&pool, id, MouseButton::Left));
    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Drag, Some(MouseButton::Left), 20, 6),
    );
    assert!(
      events(&mut pool)
        .iter()
        .all(|event| !matches!(event, UiEvent::HitArea(HitAreaEvent::Drag { .. })))
    );
    assert!(service.is_pressed(&pool, id, MouseButton::Left));
    assert_eq!(service.local_pointer_position(&pool, id), None);
    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Release, Some(MouseButton::Left), 20, 6),
    );
    assert!(!service.is_pressed(&pool, id, MouseButton::Left));
    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Move, None, 5, 5),
    );
    assert_eq!(service.local_pointer_position(&pool, id), None);
  }

  #[test]
  fn subscribed_hover_move_is_queued() {
    let service = HitAreaService::new();
    let mut text_input = TextInputService::new();
    let mut pool = UiObjectPool::new();
    let canvas = CanvasService::new();
    let id = service.create(
      &mut pool,
      HitAreaOptions {
        hover_move: true,
        drag: false,
        event_passthrough: false,
      },
    );
    service.render(&mut pool, id, rect(0, 0, 3, 3), &canvas);
    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Move, None, 1, 1),
    );
    events(&mut pool);
    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Move, None, 2, 1),
    );
    assert_eq!(
      events(&mut pool),
      vec![UiEvent::HitArea(HitAreaEvent::HoverMove { id, x: 2, y: 1 })]
    );
  }

  #[test]
  fn all_mouse_buttons_have_press_release_and_click() {
    for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
      let service = HitAreaService::new();
      let mut text_input = TextInputService::new();
      let mut pool = UiObjectPool::new();
      let canvas = CanvasService::new();
      let id = service.create(&mut pool, HitAreaOptions::default());
      service.render(&mut pool, id, rect(0, 0, 3, 3), &canvas);
      service.route_mouse_event(
        &mut pool,
        &mut text_input,
        &canvas,
        mouse(MouseEventKind::Press, Some(button), 1, 1),
      );
      service.route_mouse_event(
        &mut pool,
        &mut text_input,
        &canvas,
        mouse(MouseEventKind::Release, Some(button), 1, 1),
      );
      let events = events(&mut pool);
      let kinds = events
        .iter()
        .filter_map(|event| match event {
          UiEvent::HitArea(HitAreaEvent::Press { button: actual, .. }) if *actual == button => {
            Some("press")
          }
          UiEvent::HitArea(HitAreaEvent::Release { button: actual, .. }) if *actual == button => {
            Some("release")
          }
          UiEvent::HitArea(HitAreaEvent::Click { button: actual, .. }) if *actual == button => {
            Some("click")
          }
          _ => None,
        })
        .collect::<Vec<_>>();
      assert_eq!(kinds, ["press", "release", "click"]);
    }
  }

  #[test]
  fn drag_is_captured_and_click_requires_matching_release_target() {
    let service = HitAreaService::new();
    let mut text_input = TextInputService::new();
    let mut pool = UiObjectPool::new();
    let canvas = CanvasService::new();
    let a = service.create(
      &mut pool,
      HitAreaOptions {
        hover_move: false,
        drag: true,
        event_passthrough: false,
      },
    );
    let b = service.create(&mut pool, HitAreaOptions::default());
    service.render(&mut pool, a, rect(0, 0, 3, 3), &canvas);
    service.render(&mut pool, b, rect(5, 0, 3, 3), &canvas);
    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Press, Some(MouseButton::Left), 1, 1),
    );
    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Drag, Some(MouseButton::Left), 4, 2),
    );
    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Drag, Some(MouseButton::Left), 6, 1),
    );
    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Release, Some(MouseButton::Left), 6, 1),
    );
    let events = events(&mut pool);
    assert!(events.contains(&UiEvent::HitArea(HitAreaEvent::Drag {
      id: a,
      button: MouseButton::Left,
      x: 4,
      y: 2,
      dx: 3,
      dy: 1,
    })));
    assert!(events.contains(&UiEvent::HitArea(HitAreaEvent::Drag {
      id: a,
      button: MouseButton::Left,
      x: 6,
      y: 1,
      dx: 2,
      dy: -1,
    })));
    assert!(
      !events
        .iter()
        .any(|event| matches!(event, UiEvent::HitArea(HitAreaEvent::Click { .. })))
    );
  }

  #[test]
  fn later_text_input_blocks_hit_area_and_hit_area_can_report_pressed_outside() {
    let hit_area = HitAreaService::new();
    let mut text_input = TextInputService::new();
    let mut pool = UiObjectPool::new();
    let mut canvas = CanvasService::new();
    let area = hit_area.create(&mut pool, HitAreaOptions::default());
    let input = text_input.create(
      &mut pool,
      TextInputOptions {
        mode: TextInputMode::SingleLine,
        mouse: true,
        ..Default::default()
      },
    );
    hit_area.render(&mut pool, area, rect(0, 0, 5, 1), &canvas);
    text_input.render(
      &mut pool,
      input,
      &TextInputRenderParams {
        rect: rect(0, 0, 5, 1),
        ..Default::default()
      },
      &mut canvas,
    );
    hit_area.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Press, Some(MouseButton::Left), 1, 0),
    );
    assert_eq!(
      events(&mut pool),
      vec![UiEvent::TextInput(TextInputEvent::Pressed {
        id: input,
        value: String::new(),
      })]
    );

    pool.begin_render();
    text_input.render(
      &mut pool,
      input,
      &TextInputRenderParams {
        rect: rect(0, 0, 5, 1),
        ..Default::default()
      },
      &mut canvas,
    );
    hit_area.render(&mut pool, area, rect(0, 0, 5, 1), &canvas);
    text_input.focus(&mut pool, input);
    events(&mut pool);
    hit_area.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Press, Some(MouseButton::Left), 1, 0),
    );
    let events = events(&mut pool);
    assert!(
      events.contains(&UiEvent::TextInput(TextInputEvent::PressedOutside {
        id: input,
        value: String::new(),
      }))
    );
    assert!(events.contains(&UiEvent::HitArea(HitAreaEvent::Press {
      id: area,
      button: MouseButton::Left,
      x: 1,
      y: 0,
    })));
  }

  #[test]
  fn focus_lost_leaves_hover_and_cancels_click() {
    let service = HitAreaService::new();
    let mut text_input = TextInputService::new();
    let mut pool = UiObjectPool::new();
    let canvas = CanvasService::new();
    let id = service.create(&mut pool, HitAreaOptions::default());
    service.render(&mut pool, id, rect(0, 0, 3, 3), &canvas);
    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Press, Some(MouseButton::Middle), 1, 1),
    );
    events(&mut pool);
    service.focus_lost(&mut pool);
    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Release, Some(MouseButton::Middle), 1, 1),
    );
    let events = events(&mut pool);
    assert_eq!(
      events[0],
      UiEvent::HitArea(HitAreaEvent::HoverLeave { id, x: 1, y: 1 })
    );
    assert!(
      !events
        .iter()
        .any(|event| matches!(event, UiEvent::HitArea(HitAreaEvent::Click { .. })))
    );
  }

  #[test]
  fn deactivate_silently_clears_hits_events_and_capture() {
    let service = HitAreaService::new();
    let mut text_input = TextInputService::new();
    let mut pool = UiObjectPool::new();
    let canvas = CanvasService::new();
    let id = service.create(&mut pool, HitAreaOptions::default());
    service.render(&mut pool, id, rect(0, 0, 3, 3), &canvas);
    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Press, Some(MouseButton::Left), 1, 1),
    );
    service.deactivate(&mut pool);
    service.route_mouse_event(
      &mut pool,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Release, Some(MouseButton::Left), 1, 1),
    );
    assert!(events(&mut pool).is_empty());
  }
}
