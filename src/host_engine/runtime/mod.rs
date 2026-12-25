//! Advance the host's services and application units in a single loop.

use std::time::{Duration, Instant};

use super::app::host::{HostCommand, HostEvent, HostShell};
use super::app::{EngineEvent, EngineServices, RuntimeWorld};
use super::core::{HostFault, HostFaultDomain, with_fault_domain};
use super::services::app_shell::{ShellServices, UnitId, UnitTarget};
use super::services::{ImPolicy, InputFrameEvent, LayerBand, LogSource, WindowEvent};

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
  fn deadline(&self, _services: &EngineServices, _now: Instant) -> Option<Instant> {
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

  services
    .env
    .time
    .update(&mut services.env.runtime_objects.time, dt);
  services.input_method.borrow_mut().update(dt);
  services.sample_global_fps();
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
    &[],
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
  // Callbacks and commands can both change clocks and retire application deadlines.
  let deadline = driver.deadline(services, now);
  Ok(
    services
      .frames
      .next_wakeup_deadline(now, deadline.as_slice()),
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

fn present(
  services: &mut EngineServices,
  now: Instant,
  cursor: Option<(u16, u16)>,
) -> Result<(), HostFault> {
  let capture_popup_free = services
    .layers
    .ordered_layers()
    .into_iter()
    .any(|layer| layer.spec.visible && layer.spec.band == LayerBand::SystemPopup);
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
