//! Advance the host's services and application units in a single loop.

use std::time::{Duration, Instant};

use super::app::host::{HostCommand, HostEvent, HostShell};
use super::app::{EngineEvent, EngineServices, RuntimeWorld};
use super::core::{HostFault, HostFaultDomain, with_fault_domain};
use super::services::app_shell::{ShellServices, UnitId, UnitTarget};
use super::services::{
  BorderStyle, ImPolicy, InputFrameEvent, LayerBand, LayerGroupId, LayerSpec, LogSource, TextAlign,
  WindowEvent,
};

type BackgroundEvents = Vec<(u64, EngineEvent)>;
type CustomEvents = Vec<(UnitTarget, HostEvent)>;

/// Apply phase-specific application policy around a shared frame tick.
pub(crate) trait RuntimeDriver {
  /// Consume background notifications and enqueue unit events before the frame.
  fn on_background_events(
    &mut self,
    now: Instant,
    services: &mut EngineServices,
    world: &mut RuntimeWorld,
    shell: &mut HostShell,
    events: BackgroundEvents,
  ) -> Result<CustomEvents, HostFault>;

  /// Apply commands returned by the application units.
  fn handle_commands(
    &mut self,
    now: Instant,
    services: &mut EngineServices,
    world: &mut RuntimeWorld,
    shell: &mut HostShell,
    commands: Vec<(UnitId, HostCommand)>,
  );

  /// Report whether this phase has finished its own work.
  fn is_finished(&self) -> bool {
    false
  }

  /// Return the next application-owned wakeup, if any.
  fn deadline(&self) -> Option<Instant> {
    None
  }
}

/// Drive one deterministic frame and return its next wakeup.
///
/// # Arguments
///
/// * `driver` - The phase's application policy.
/// * `services` - The owned host services.
/// * `world` - Cross-phase state.
/// * `shell` - The active unit registry.
/// * `now` - The current monotonic sample.
/// * `previous` - The preceding sample, updated by this tick.
///
/// # Errors
///
/// Return a driver or terminal presentation fault.
pub(crate) fn step_once(
  driver: &mut impl RuntimeDriver,
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  shell: &mut HostShell,
  now: Instant,
  previous: &mut Instant,
) -> Result<Option<Instant>, HostFault> {
  let dt = now.saturating_duration_since(std::mem::replace(previous, now));
  services.input.begin_frame();
  services
    .input
    .ingest_funnel_events(services.input_capture.drain_funnel_events());
  services.input.poll();
  for error in services.input_capture.drain_errors() {
    services.env.log.warn_operation_failed(
      LogSource::Input,
      "input_listener",
      "input_channel",
      error.0,
    );
  }
  for event in services.input.frame_events() {
    if let InputFrameEvent::Window(WindowEvent::Resized { width, height }) = event.event {
      services.layout.resize_physical(width, height);
      services.layers.resize_physical(width, height);
      services.frames.mark_global_dirty();
      services.presenter.request_render();
    }
  }
  shell.sync_input_actions(
    &mut ShellServices {
      layout: &mut services.layout,
      layers: &mut services.layers,
      actions: &mut services.actions,
      frames: &mut services.frames,
    },
    &services.input,
  );

  let events = services.async_runtime.poll_sequenced_events();
  let custom_events = driver.on_background_events(now, services, world, shell, events)?;

  let physical = services.layout.physical_size();
  let had_popups = services.env.popup.active_count() != 0;
  services.env.popup.update_with_viewport(dt, physical);
  if had_popups {
    services.frames.mark_global_dirty();
  }
  services
    .env
    .time
    .update(&mut services.env.runtime_objects.time, dt);
  services.input_method.borrow_mut().update(dt);
  services.sample_global_fps();
  let deadlines = external_deadlines(driver, services, now);
  let outcome = shell.step_tick(
    now,
    &mut ShellServices {
      layout: &mut services.layout,
      layers: &mut services.layers,
      actions: &mut services.actions,
      frames: &mut services.frames,
    },
    &mut services.env,
    services.input.frame_events(),
    custom_events,
    &deadlines,
  );

  services
    .input
    .set_text_input_active(outcome.text_input_active);
  if services.terminal.is_active() {
    let policy = if outcome.ime_locked {
      ImPolicy::ForceAscii
    } else {
      ImPolicy::Free
    };
    services.input_method.borrow_mut().set_policy(policy);
  }
  services.async_runtime.cancel_tasks(outcome.orphaned_tasks);
  driver.handle_commands(now, services, world, shell, outcome.commands);
  if outcome.should_present {
    let cursor = outcome.cursor.filter(|_| services.input.is_focused());
    with_fault_domain(HostFaultDomain::TerminalRender, || {
      present(services, now, cursor)
    })?;
  }
  // Commands can spawn a unit or request a redraw after the shell computed its deadline.
  let deadlines = external_deadlines(driver, services, now);
  Ok(
    outcome
      .next_wakeup_deadline
      .into_iter()
      .chain(services.frames.next_wakeup_deadline(now, &deadlines))
      .min(),
  )
}

/// Drive the same tick and wait path for any active host phase.
///
/// # Arguments
///
/// * `driver` - The phase's application policy.
/// * `services` - The owned host services.
/// * `world` - Cross-phase state.
/// * `shell` - The active unit registry.
/// * `previous` - The last sample from any preceding boot tick.
///
/// # Errors
///
/// Return the first driver or presentation fault.
pub(crate) fn run_loop(
  driver: &mut impl RuntimeDriver,
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  shell: &mut HostShell,
  previous: &mut Instant,
) -> Result<(), HostFault> {
  while !world.shutdown_requested && !driver.is_finished() {
    let now = Instant::now();
    let deadline = step_once(driver, services, world, shell, now, previous)?;
    if !world.shutdown_requested && !driver.is_finished() {
      // An idle scene still wakes on input or background work via the runtime channel.
      services
        .async_runtime
        .wait_until(deadline.unwrap_or_else(|| now + Duration::from_secs(3600)));
    }
  }
  Ok(())
}

fn external_deadlines(
  driver: &impl RuntimeDriver,
  services: &EngineServices,
  now: Instant,
) -> Vec<Instant> {
  driver
    .deadline()
    .into_iter()
    .chain((services.env.popup.active_count() != 0).then(|| now + Duration::from_millis(50)))
    .collect()
}

fn present(
  services: &mut EngineServices,
  now: Instant,
  cursor: Option<(u16, u16)>,
) -> Result<(), HostFault> {
  let layout = services.env.popup.layout(services.layout.physical_size());
  let capture_popup_free = !layout.items.is_empty();
  services
    .layers
    .clear_group_layers(LayerGroupId::SYSTEM_POPUP);
  for (index, popup) in layout.items.into_iter().enumerate() {
    let rect = popup.frame_rect;
    if rect.width == 0 || rect.height == 0 {
      continue;
    }
    let mut spec = LayerSpec::new(LayerGroupId::SYSTEM_POPUP, LayerBand::SystemPopup, rect);
    spec.layer_order = index as i32;
    spec.opaque = true;
    spec.background = popup.background;
    let layer = services.layers.create_layer(spec);
    if popup.bordered {
      services.env.render.draw_border_rect(
        &mut services.layers,
        layer,
        0,
        0,
        rect.width,
        rect.height,
        &BorderStyle::Circle,
        popup.border_color,
        popup.background,
        popup.background,
        None,
      );
    }
    for line in popup.lines {
      services.env.render.draw_layout_lines(
        &mut services.layers,
        layer,
        i32::from(line.x.saturating_sub(rect.x)),
        i32::from(line.y.saturating_sub(rect.y)),
        TextAlign::Left,
        &[line.line],
      );
    }
  }
  let redraw = services.layers.take_render_requested();
  let (frame, without_popups, dirty_rows) = services
    .compositor
    .compose_with_popup_capture(&services.layers, capture_popup_free);
  if services.terminal.is_active() {
    services
      .presenter
      .present_with_dirty_rows(&frame, &dirty_rows, &mut services.terminal, redraw, cursor)
      .map_err(|error| HostFault::error(HostFaultDomain::TerminalRender, error.to_string()))?;
    services.frames.record_present(now);
  }
  services.layers.clear_dirty_tracking();
  services
    .copy_mode
    .remember_presented_frame(without_popups.unwrap_or(frame));
  Ok(())
}
