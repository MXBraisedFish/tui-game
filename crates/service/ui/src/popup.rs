//! Render popup layouts and route input through their layer-backed hit areas.

use std::collections::HashMap;

use tg_service_popup::PopupLayout;
use tg_service_render::BorderStyle;

use crate::{
  EventEnvelope, HitAreaEvent, HitAreaId, HitAreaOptions, LayerId, LayerPointerPolicy,
  MouseEventKind, PointerEvent, PopupDismissEvent, PopupId, PopupService, Rect, TextAlign, UiHost,
  UiRenderContext,
};

/// The independent routing and redraw decisions for a pointer event.
///
/// # Fields
///
/// * `consumed` - Whether the owner should stop propagating the event.
/// * `changed` - Whether popup state changed and needs a redraw.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PopupInteraction {
  /// Whether the host absorbed the pointer event.
  pub consumed: bool,
  /// Whether a popup was dismissed, possibly revealing a queued popup.
  pub changed: bool,
}

/// A popup overlay that retains hit area identities across redraws.
///
/// Use a dedicated layer group and the same [`UiHost`] throughout the overlay's lifetime.
/// Rendering scopes the host's automatic pointer blockers to the overlay group.
/// The caller owns the popup queue and advances its timers through [`PopupService`].
///
/// # Examples
///
/// ```rust
/// use tg_service_ui::{PopupDismissEvent, PopupOverlay, PopupService, PopupSpec};
///
/// let mut overlay = PopupOverlay::new();
/// let mut popups = PopupService::new();
/// popups.enqueue(PopupSpec::info("Saved").with_dismiss_event(PopupDismissEvent::KeyPress));
/// assert!(overlay.handle_key_press(&mut popups));
/// assert_eq!(popups.active_count(), 0);
/// ```
#[derive(Default)]
pub struct PopupOverlay {
  areas: HashMap<PopupId, HitAreaId>,
}

impl PopupOverlay {
  /// Create an overlay with no registered popups.
  pub fn new() -> Self {
    Self::default()
  }

  /// Replace the group's slices and return the number of visible popups drawn.
  ///
  /// Call between [`UiHost::begin_render`] and [`UiHost::end_render`], including on the
  /// first empty frame after the last popup disappears.
  ///
  /// # Arguments
  ///
  /// * `host` - The owner of this overlay's hit areas.
  /// * `ctx` - The dedicated layer group, viewport, and drawing services.
  /// * `popups` - The queue supplying layout and dismissal policies.
  pub fn render(
    &mut self,
    host: &mut UiHost,
    ctx: &mut UiRenderContext<'_>,
    popups: &PopupService,
  ) -> usize {
    ctx.layers.clear_group_layers(ctx.layer_group);
    let mut frame = popups.layout_with_direction(ctx.viewport_size(), ctx.text_direction);
    frame
      .items
      .retain(|item| item.frame_rect.width > 0 && item.frame_rect.height > 0);
    let registry = host.hit_areas_mut();
    // An opaque page behind this unit must not absorb the overlay's outside presses.
    registry.set_blocker_group(Some(ctx.layer_group));
    self.areas.retain(|id, area| {
      let visible = frame.is_visible(*id);
      if !visible {
        registry.remove(*area);
      }
      visible
    });

    for (index, item) in frame.items.iter().enumerate() {
      let slice = draw_popup(ctx, index as i32, item);
      let options = HitAreaOptions::new().with_passthrough(item.click_passthrough);
      let area = match self.areas.get(&item.id) {
        Some(&area) if registry.set_options(area, options) => area,
        _ => {
          let area = registry.create(options);
          self.areas.insert(item.id, area);
          area
        }
      };
      let local = Rect {
        x: 0,
        y: 0,
        width: item.frame_rect.width,
        height: item.frame_rect.height,
      };
      registry.register_rect(area, slice, local, ctx.layers);
    }
    frame.items.len()
  }

  /// Route one pointer event and apply the subscribed dismissal rules.
  ///
  /// An outside press may dismiss a popup while passing through to the next unit.
  /// A click targets only the popup that captured the press and received the release.
  ///
  /// # Arguments
  ///
  /// * `host` - The host that registered the visible popups.
  /// * `envelope` - The pointer event in physical coordinates.
  /// * `popups` - The queue that decides whether each dismissal is allowed.
  pub fn handle_pointer(
    &mut self,
    host: &mut UiHost,
    envelope: &EventEnvelope<PointerEvent>,
    popups: &mut PopupService,
  ) -> PopupInteraction {
    if popups.active_count() == 0 {
      return PopupInteraction::default();
    }

    let dispatch = host.dispatch_pointer(envelope);
    let mut changed = false;
    for event in &dispatch.events {
      if let HitAreaEvent::Click { id, .. } = event.payload
        && let Some(popup_id) = self.popup_for_area(id)
      {
        changed |= popups.dismiss_id_on(popup_id, PopupDismissEvent::ClickSelf);
      }
    }

    // A passthrough popup still receives the press inside its own frame.
    let pressed_tracked_popup = dispatch.events.iter().any(|event| {
      matches!(event.payload, HitAreaEvent::Press { id, .. } if self.popup_for_area(id).is_some())
    });
    if envelope.payload.kind == MouseEventKind::Press
      && !dispatch.consumed
      && !pressed_tracked_popup
    {
      changed |= popups.dismiss(PopupDismissEvent::ClickOutside);
    }
    if envelope.payload.kind == MouseEventKind::Move {
      changed |= popups.dismiss(PopupDismissEvent::MouseMove);
    }
    PopupInteraction {
      consumed: dispatch.consumed,
      changed,
    }
  }

  /// Dismiss eligible popups on a key press and report whether the overlay needs redrawing.
  pub fn handle_key_press(&mut self, popups: &mut PopupService) -> bool {
    popups.dismiss(PopupDismissEvent::KeyPress)
  }

  /// Release only the hit areas owned by this overlay, including any active captures.
  pub fn dispose(&mut self, host: &mut UiHost) {
    for (_, area) in self.areas.drain() {
      host.hit_areas_mut().remove(area);
    }
  }

  fn popup_for_area(&self, area: HitAreaId) -> Option<PopupId> {
    self
      .areas
      .iter()
      .find_map(|(&id, &candidate)| (candidate == area).then_some(id))
  }
}

fn draw_popup(ctx: &mut UiRenderContext<'_>, order: i32, item: &PopupLayout) -> LayerId {
  let rect = item.frame_rect;
  let policy = if item.click_passthrough {
    LayerPointerPolicy::Passthrough
  } else {
    LayerPointerPolicy::Block
  };
  let slice = ctx.create_slice_with_policy(rect, order, true, item.background, policy);
  if item.bordered {
    ctx.render.draw_border_rect(
      ctx.layers,
      slice,
      0,
      0,
      rect.width,
      rect.height,
      &BorderStyle::Circle,
      item.border_color,
      item.background,
      item.background,
      None,
    );
  }
  for line in &item.lines {
    // The layout already includes each line's horizontal alignment.
    ctx.render.draw_layout_lines(
      ctx.layers,
      slice,
      i32::from(line.x.saturating_sub(rect.x)),
      i32::from(line.y.saturating_sub(rect.y)),
      TextAlign::Left,
      std::slice::from_ref(&line.line),
    );
  }
  slice
}
