//! Display system popups inside the main content region and observe dismissal input.

use std::time::Duration;

use super::page::host_render_context_with_popup;
use crate::host_engine::app::host::{HostCommand, HostContext, HostEnv, HostEvent, on_demand};
use crate::host_engine::core::{HostFaultDomain, with_fault_domain};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, OcclusionPolicy, OcclusionScope, RenderSurface, UnitEvent, UnitSpec,
};
use crate::host_engine::services::ui::{PopupId, PopupOverlay, UiHost};
use crate::host_engine::services::{
  EventEnvelope, EventSeq, KeyState, LayerBand, PopupService, Rect, Size, ViewportId, WindowEvent,
  next_event_seq,
};

const POPUP_PRIORITY: i32 = 980;

/// A transparent unit with a dedicated group of popup slices and hit areas.
pub(crate) struct PopupUnit {
  ui: UiHost,
  overlay: PopupOverlay,
}

impl PopupUnit {
  /// Create an overlay that reads the shared queue when mounted.
  pub(crate) fn new() -> Self {
    Self {
      ui: UiHost::new(),
      overlay: PopupOverlay::new(),
    }
  }

  /// Observe keys without claiming focus and pass unconsumed pointers to the page.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new(
      "system-popup",
      region,
      LayerBand::SystemPopup,
      POPUP_PRIORITY,
    )
    .with_occlusion(OcclusionPolicy::Transparent)
    .with_occlusion_scope(OcclusionScope::Region(region))
    .with_timing(on_demand())
    .with_mouse_enabled(true)
    .with_pointer_passthrough(true)
    .with_observe_keys(true)
    .with_ime_lock(false)
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for PopupUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    if ctx.env().popup.active_count() != 0 {
      ctx.request_render();
    }
  }

  fn handle_event(
    &mut self,
    ctx: &mut HostContext<'_>,
    event: &EventEnvelope<UnitEvent<HostEvent>>,
  ) {
    // Charge elapsed time to the popup that was visible before a click or key press.
    if matches!(&event.payload, UnitEvent::Pointer(_) | UnitEvent::Key(_))
      && let Some(elapsed) = ctx.env_mut().popup_input_elapsed.as_mut()
      && !elapsed.is_zero()
    {
      let dt = std::mem::take(elapsed);
      advance_popups(ctx, dt);
    }
    match &event.payload {
      UnitEvent::Pointer(pointer) => {
        let envelope = EventEnvelope::new(event.sequence, event.frame, pointer.event);
        let interaction =
          self
            .overlay
            .handle_pointer(&mut self.ui, &envelope, &mut ctx.env_mut().popup);
        if interaction.consumed {
          ctx.consume_pointer();
        }
        if interaction.changed {
          ctx.request_render();
        }
      }
      UnitEvent::Key(key)
        if key.state == KeyState::Pressed
          && self.overlay.handle_key_press(&mut ctx.env_mut().popup) =>
      {
        ctx.request_render();
      }
      UnitEvent::Custom(HostEvent::PopupTick(dt)) => {
        let remaining = ctx.env_mut().popup_input_elapsed.take().unwrap_or(*dt);
        advance_popups(ctx, remaining);
      }
      UnitEvent::Custom(HostEvent::PopupUpdated) | UnitEvent::ViewportChanged { .. } => {
        ctx.request_render();
      }
      UnitEvent::Window(WindowEvent::FocusChanged { focused: false })
      | UnitEvent::RouteActiveChanged { active: false } => {
        self.ui.cancel_interactions(event.sequence, event.frame);
      }
      UnitEvent::OcclusionChanged { current, .. } if current.input_blocked => {
        self.ui.cancel_interactions(event.sequence, event.frame);
      }
      _ => {}
    }
  }

  fn render(
    &mut self,
    ctx: &mut HostContext<'_>,
    surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    with_fault_domain(HostFaultDomain::TerminalRender, || {
      let (mut render, popups) = host_render_context_with_popup(ctx, surface);
      self.ui.begin_render();
      self.overlay.render(&mut self.ui, &mut render, popups);
      self
        .ui
        .end_render(EventSeq(next_event_seq()), render.frame_number);
    });
    None
  }

  fn exit(&mut self, _ctx: &mut HostContext<'_>) {
    self.overlay.dispose(&mut self.ui);
  }
}

fn advance_popups(ctx: &mut HostContext<'_>, dt: Duration) {
  let viewport = ctx.viewport();
  let size = Size {
    width: viewport.width,
    height: viewport.height,
  };
  let popups = &mut ctx.env_mut().popup;
  if dt.is_zero() && popups.next_deadline_in() != Some(Duration::ZERO) {
    return;
  }
  let before = visible_items(popups, size);
  popups.update_with_viewport(dt, size);
  if before != visible_items(popups, size) {
    ctx.request_render();
  }
}

// A promotion can change the displayed message without changing the active count.
fn visible_items(popups: &PopupService, size: Size) -> Vec<(PopupId, Rect, usize, usize)> {
  popups
    .layout(size)
    .items
    .into_iter()
    .map(|item| (item.id, item.frame_rect, item.page_index, item.merged_count))
    .collect()
}

#[cfg(test)]
mod tests {
  use super::*;

  use crate::host_engine::app::EngineServices;
  use crate::host_engine::app::host::HostShell;
  use crate::host_engine::app::host::tests::{input, press, rendered_text, with_home_scene};
  use crate::host_engine::runtime::{RuntimeDriver, step_once};
  use crate::host_engine::services::app_shell::UnitId;
  use crate::host_engine::services::{
    FunnelInputEvent, Key, LayerId, ModifiersState, MouseButton, MouseEventKind, PointerEvent,
    PopupDismissEvent, PopupSpec, TerminalColor, TextColor,
  };

  fn popup_layer(services: &EngineServices) -> Option<LayerId> {
    let mut slices = services
      .layers
      .ordered_layers()
      .into_iter()
      .filter(|layer| layer.spec.band == LayerBand::SystemPopup);
    let slice = slices.next()?;
    assert!(slice.spec.visible && slices.next().is_none());
    Some(slice.id)
  }

  fn quit_point(services: &EngineServices, shell: &HostShell, home: UnitId) -> (u16, u16) {
    let screen = rendered_text(services, shell, home);
    let row = screen
      .lines()
      .position(|line| line.trim() == "Quit")
      .unwrap();
    (services.layout.physical_size().width / 2, row as u16)
  }

  fn pointer(services: &mut EngineServices, kind: MouseEventKind, position: (u16, u16)) {
    input(
      services,
      FunnelInputEvent::Pointer(PointerEvent {
        kind,
        button: Some(MouseButton::Left),
        position: Some(position),
        scroll: None,
        modifiers: ModifiersState::default(),
      }),
    );
  }

  #[test]
  fn notice_wakes_the_overlay_follows_main_slot_and_stays_out_of_copy_mode() {
    with_home_scene(|driver, services, world, shell, now| {
      let mut previous = now;
      let slot = world.regions.main_slot;
      let home = shell.active_route(slot).unwrap();
      assert_eq!(
        step_once(driver, services, world, shell, now, &mut previous).unwrap(),
        None
      );
      let bare = services.copy_mode.freeze_frame().unwrap();
      let submitted = now + Duration::from_secs(30);
      driver.handle_commands(
        submitted,
        services,
        world,
        shell,
        vec![(
          home,
          HostCommand::ShowNotice {
            text: "Saved\nOK".into(),
          },
        )],
      );
      assert_eq!(driver.deadline(services, submitted), Some(submitted));
      assert_eq!(
        services.frames.next_wakeup_deadline(submitted, &[]),
        Some(submitted)
      );
      for (toolbar, main_y, popup_y) in [(false, 0, 1), (true, 2, 3)] {
        if toolbar {
          driver.handle_commands(
            submitted,
            services,
            world,
            shell,
            vec![(home, HostCommand::ToggleTopBar)],
          );
        }
        let deadline = step_once(driver, services, world, shell, submitted, &mut previous).unwrap();
        assert_eq!(
          driver.deadline(services, submitted),
          Some(submitted + Duration::from_secs(3))
        );
        // Visible chrome samples system metrics one second before the popup expires.
        assert_eq!(
          deadline,
          Some(submitted + Duration::from_secs(if toolbar { 2 } else { 3 }))
        );
        assert_eq!(services.layout.group_viewport_rect(slot).y, main_y);
        let id = popup_layer(services).unwrap();
        let slice = services.layers.layer(id).unwrap();
        assert_eq!(slice.spec.rect.y, 1);
        assert_eq!(
          services.layers.layer_geometry(id).unwrap().physical_clip.y,
          popup_y
        );
        let cell = |x, y| services.layers.layer_cell(id, x, y).unwrap();
        let corner = cell(0, 0);
        assert_eq!(corner.text, "╭");
        assert_eq!(
          corner.style.foreground,
          Some(TextColor::Terminal(TerminalColor::White))
        );
        for (row, label) in [(1, "Saved"), (2, "OK")] {
          let x = (slice.spec.rect.width - label.len() as u16) / 2;
          let text: String = (x..x + label.len() as u16)
            .map(|x| cell(x, row).text.as_str())
            .collect();
          assert_eq!(text, label);
        }
        if !toolbar {
          assert_eq!(services.copy_mode.freeze_frame().as_ref(), Some(&bare));
        }
      }
    });
  }

  #[test]
  fn inside_click_blocks_quit_and_only_click_self_promotes_on_release() {
    for dismiss in [false, true] {
      with_home_scene(|driver, services, world, shell, now| {
        let mut previous = now;
        let home = shell.active_route(world.regions.main_slot).unwrap();
        let mut spec = PopupSpec::new(["Covered"; 26].join("\n"));
        if dismiss {
          spec = spec.with_dismiss_event(PopupDismissEvent::ClickSelf);
        }
        driver.enqueue_popup(now, services, shell, spec);
        driver.enqueue_popup(now, services, shell, PopupSpec::new("Next"));
        step_once(driver, services, world, shell, now, &mut previous).unwrap();
        let point = quit_point(services, shell, home);
        let first = popup_layer(services).unwrap();
        let rect = services.layers.layer_geometry(first).unwrap().physical_clip;
        assert!(rect.contains(point.0, point.1));
        pointer(services, MouseEventKind::Press, point);
        step_once(driver, services, world, shell, now, &mut previous).unwrap();
        assert_eq!(services.env.popup.queued_count(), 1);
        assert_eq!(popup_layer(services), Some(first));
        pointer(services, MouseEventKind::Release, point);
        let release = now + Duration::from_millis(250);
        let deadline = step_once(driver, services, world, shell, release, &mut previous).unwrap();
        assert!(!world.shutdown_requested);
        assert!(
          rendered_text(services, shell, home)
            .lines()
            .any(|row| row.contains('❯') && row.contains("Start Game"))
        );
        assert_eq!(services.env.popup.active_count(), 1);
        if dismiss {
          assert_eq!(services.env.popup.view().unwrap().text, "Next");
          assert_eq!(services.env.popup.queued_count(), 0);
          assert_ne!(popup_layer(services).unwrap(), first);
          assert_eq!(deadline, Some(release + Duration::from_secs(3)));
        } else {
          assert_eq!(services.env.popup.queued_count(), 1);
          assert_eq!(popup_layer(services), Some(first));
          assert_eq!(deadline, Some(now + Duration::from_secs(3)));
        }
      });
    }
  }

  #[test]
  fn timed_promotion_replaces_the_slice_and_uncovers_the_home_hit_area() {
    with_home_scene(|driver, services, world, shell, now| {
      let mut previous = now;
      let home = shell.active_route(world.regions.main_slot).unwrap();
      let first = PopupSpec::new(["Covered"; 26].join("\n"));
      let second = PopupSpec::info("Ready").with_lifetime(Duration::ZERO, true);
      driver.enqueue_popup(now, services, shell, first);
      driver.enqueue_popup(now, services, shell, second);
      step_once(driver, services, world, shell, now, &mut previous).unwrap();
      let covered = popup_layer(services).unwrap();
      // Redraw the menu while its Quit row is covered, then expire just the overlay.
      press(services, Key::Num(3));
      step_once(driver, services, world, shell, now, &mut previous).unwrap();
      let point = quit_point(services, shell, home);
      let expires = now + Duration::from_secs(3);
      let deadline = step_once(driver, services, world, shell, expires, &mut previous).unwrap();
      assert_eq!(deadline, None);
      assert_eq!(services.env.popup.view().unwrap().text, "Ready");
      assert_ne!(popup_layer(services).unwrap(), covered);
      pointer(services, MouseEventKind::Press, point);
      pointer(services, MouseEventKind::Release, point);
      step_once(driver, services, world, shell, expires, &mut previous).unwrap();
      assert!(world.shutdown_requested);
    });
  }

  #[test]
  fn outside_click_dismisses_and_activates_quit_on_the_same_click() {
    with_home_scene(|driver, services, world, shell, now| {
      let mut previous = now;
      let home = shell.active_route(world.regions.main_slot).unwrap();
      let spec = PopupSpec::new("Saved").with_dismiss_event(PopupDismissEvent::ClickOutside);
      driver.enqueue_popup(now, services, shell, spec);
      step_once(driver, services, world, shell, now, &mut previous).unwrap();
      let point = quit_point(services, shell, home);
      let id = popup_layer(services).unwrap();
      let rect = services.layers.layer_geometry(id).unwrap().physical_clip;
      assert!(!rect.contains(point.0, point.1));
      pointer(services, MouseEventKind::Press, point);
      pointer(services, MouseEventKind::Release, point);
      step_once(driver, services, world, shell, now, &mut previous).unwrap();
      assert_eq!(services.env.popup.active_count(), 0);
      assert_eq!(popup_layer(services), None);
      assert!(world.shutdown_requested);
    });
  }

  #[test]
  fn key_dismissal_preserves_home_focus_and_navigation() {
    with_home_scene(|driver, services, world, shell, now| {
      let mut previous = now;
      let home = shell.active_route(world.regions.main_slot).unwrap();
      let spec = PopupSpec::new("Press any key").with_dismiss_event(PopupDismissEvent::KeyPress);
      driver.enqueue_popup(now, services, shell, spec);
      step_once(driver, services, world, shell, now, &mut previous).unwrap();
      assert!(popup_layer(services).is_some());
      assert_eq!(shell.focused_unit(), Some(home));
      press(services, Key::Num(3));
      step_once(driver, services, world, shell, now, &mut previous).unwrap();
      assert_eq!(popup_layer(services), None);
      assert_eq!(services.env.popup.active_count(), 0);
      assert_eq!(shell.focused_unit(), Some(home));
      assert!(
        rendered_text(services, shell, home)
          .lines()
          .any(|row| row.contains('❯') && row.contains("Settings"))
      );
    });
  }

  #[test]
  fn expiry_uses_the_exact_deadline_without_polling_or_idle_redraws() {
    for intermediate_tick in [false, true] {
      with_home_scene(|driver, services, world, shell, now| {
        let mut previous = now;
        let expires = now + Duration::from_secs(3);
        driver.enqueue_popup(now, services, shell, PopupSpec::new("Saved"));
        let deadline = step_once(driver, services, world, shell, now, &mut previous).unwrap();
        assert_eq!(deadline, Some(expires));
        let id = popup_layer(services).unwrap();
        if intermediate_tick {
          let remaining = Duration::from_millis(1);
          let before = expires - remaining;
          let deadline = step_once(driver, services, world, shell, before, &mut previous).unwrap();
          assert_eq!(deadline, Some(expires));
          assert_eq!(services.env.popup.next_deadline_in(), Some(remaining));
          assert_eq!(popup_layer(services), Some(id));
        }
        let deadline = step_once(driver, services, world, shell, expires, &mut previous).unwrap();
        assert_eq!(deadline, None);
        assert_eq!(services.env.popup.next_deadline_in(), None);
        assert_eq!(services.env.popup.active_count(), 0);
        assert_eq!(popup_layer(services), None);
      });
    }
  }
}
