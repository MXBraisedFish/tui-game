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

  /// Keep the last application frame intact while a copy overlay is displayed.
  fn copy_mode_active(&self) -> bool {
    false
  }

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
  services.env.input_backend_status = services.input.backend_status().clone();
  for error in services.input_capture.drain_errors() {
    services.env.log.warn_operation_failed(
      LogSource::Input,
      "input_listener",
      "input_channel",
      error.0,
    );
  }
  let mut focus_gained = false;
  for event in services.input.frame_events() {
    match event.event {
      InputFrameEvent::Window(WindowEvent::Resized { width, height }) => {
        services.layout.resize_physical(width, height);
        services.layers.resize_physical(width, height);
        services.frames.mark_global_dirty();
        services.presenter.request_render();
      }
      InputFrameEvent::Window(WindowEvent::FocusChanged { focused: true }) => {
        focus_gained = true;
      }
      _ => {}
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
  if outcome.suppress_text_in_frame {
    services.input.suppress_text_for_current_frame();
  }
  let policy = desired_im_policy(services.input.has_confirmed_focus(), outcome.ime_locked);
  if services.terminal.is_active() {
    // Apply policy before ticking so focus loss releases ASCII lock without touching another window.
    let mut input_method = services.input_method.borrow_mut();
    input_method.set_policy(policy);
    if focus_gained && policy == ImPolicy::ForceAscii {
      input_method.reconcile_now();
    } else {
      input_method.update(dt);
    }
  }
  services.async_runtime.cancel_tasks(outcome.orphaned_tasks);
  // A close command runs after rendering. That last overlay frame must not become the new snapshot.
  let was_copying = driver.copy_mode_active();
  driver.handle_commands(now, services, world, shell, outcome.commands);
  if outcome.should_present {
    let cursor = outcome.cursor.filter(|_| services.input.is_focused());
    with_fault_domain(HostFaultDomain::TerminalRender, || {
      present(
        services,
        now,
        cursor,
        was_copying || driver.copy_mode_active(),
      )
    })?;
  }
  // Callbacks and commands can both change clocks and retire application deadlines.
  let im_retry_in = services.input_method.borrow().next_retry_in();
  let (deadlines, count) =
    collect_external_deadlines(now, driver.deadline(services, now), im_retry_in);
  Ok(
    services
      .frames
      .next_wakeup_deadline(now, &deadlines[..count]),
  )
}

/// Decide the platform input-method policy from confirmed foreground focus and unit lock state.
pub(crate) const fn desired_im_policy(has_confirmed_focus: bool, ime_locked: bool) -> ImPolicy {
  if has_confirmed_focus && ime_locked {
    ImPolicy::ForceAscii
  } else {
    ImPolicy::Free
  }
}

fn collect_external_deadlines(
  now: Instant,
  driver_deadline: Option<Instant>,
  im_retry_in: Option<Duration>,
) -> ([Instant; 2], usize) {
  let mut deadlines = [now; 2];
  let mut count = 0usize;
  if let Some(deadline) = driver_deadline {
    deadlines[count] = deadline;
    count += 1;
  }
  if let Some(retry_deadline) = im_retry_in.and_then(|delay| now.checked_add(delay)) {
    deadlines[count] = retry_deadline;
    count += 1;
  }
  (deadlines, count)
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
  copy_mode_active: bool,
) -> Result<(), HostFault> {
  let capture_popup_free = !copy_mode_active
    && services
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
  if !copy_mode_active {
    services
      .copy_mode
      .remember_presented_frame(without_popups.unwrap_or(frame));
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::host_engine::app::host::{
    HostContext, HostEnv, HostRegions, close_scene, on_demand, spawn,
  };
  use crate::host_engine::services::app_shell::{AppUnit, UnitEvent, UnitSpec};
  use crate::host_engine::services::{
    EventEnvelope, EventSeq, FrameService, FunnelInputEvent, FunnelTextInputEvent,
    InputBackendKind, InputBackendStatus, InputSubscription, Key, KeyTransition, KeyTransitionKind,
    ModifiersState, Sequenced, next_event_seq,
  };

  struct NullDriver;
  impl RuntimeDriver for NullDriver {
    fn on_background_events(
      &mut self,
      _now: Instant,
      _services: &mut EngineServices,
      _world: &mut RuntimeWorld,
      _shell: &mut HostShell,
      _events: BackgroundEvents,
    ) -> Result<CustomEvents, HostFault> {
      Ok(Vec::new())
    }

    fn handle_commands(
      &mut self,
      _now: Instant,
      _services: &mut EngineServices,
      _world: &mut RuntimeWorld,
      _shell: &mut HostShell,
      _commands: Vec<(UnitId, HostCommand)>,
    ) {
    }
  }

  struct TextSuppressUnit;
  impl AppUnit<HostEnv, HostEvent, HostCommand> for TextSuppressUnit {
    fn handle_event(
      &mut self,
      ctx: &mut HostContext<'_>,
      event: &EventEnvelope<UnitEvent<HostEvent>>,
    ) {
      if matches!(event.payload, UnitEvent::Key(_)) {
        ctx.suppress_text_this_frame();
      }
    }
  }

  #[test]
  fn desired_im_policy_guards_on_confirmed_focus_and_ime_lock() {
    assert_eq!(desired_im_policy(false, false), ImPolicy::Free);
    assert_eq!(desired_im_policy(false, true), ImPolicy::Free);
    assert_eq!(desired_im_policy(true, false), ImPolicy::Free);
    assert_eq!(desired_im_policy(true, true), ImPolicy::ForceAscii);
  }

  #[test]
  fn collect_external_deadlines_merges_driver_and_im_retry_into_frame_wakeup() {
    let now = Instant::now();
    let frames = FrameService::new(now);

    let (none, count) = collect_external_deadlines(now, None, None);
    assert_eq!(count, 0);
    assert_eq!(frames.next_wakeup_deadline(now, &none[..count]), None);

    let driver_at = now + Duration::from_millis(800);
    let (both, count) =
      collect_external_deadlines(now, Some(driver_at), Some(Duration::from_millis(250)));
    assert_eq!(count, 2);
    assert_eq!(
      frames.next_wakeup_deadline(now, &both[..count]),
      Some(now + Duration::from_millis(250))
    );

    let earlier_driver = now + Duration::from_millis(100);
    let (both, count) =
      collect_external_deadlines(now, Some(earlier_driver), Some(Duration::from_millis(250)));
    assert_eq!(count, 2);
    assert_eq!(
      frames.next_wakeup_deadline(now, &both[..count]),
      Some(earlier_driver)
    );
  }

  #[test]
  fn step_once_syncs_suppress_text_in_frame_and_backend_status_without_touching_os_ime() {
    let root = std::env::temp_dir().join(format!(
      "tg-runtime-step-{}-{}",
      std::process::id(),
      next_event_seq(),
    ));
    std::fs::create_dir_all(root.join("data/profiles")).unwrap();
    let mut services = EngineServices::for_test(root.clone());
    assert!(!services.terminal.is_active());
    let now = Instant::now();
    services.frames = FrameService::new(now);
    services.layout.resize_physical(100, 30);
    let mut world = RuntimeWorld::new();
    world.regions = HostRegions::initialize(&mut services.layout, false);
    let mut shell = HostShell::new();
    let spec = UnitSpec::new(
      "suppress-probe",
      world.regions.main_slot,
      LayerBand::Session,
      100,
    )
    .with_timing(on_demand())
    .with_input(
      InputSubscription::default()
        .with_raw_keys(true)
        .with_text_input(true),
    );
    spawn(&mut shell, &mut services, spec, TextSuppressUnit);

    let status = InputBackendStatus {
      active_backend: InputBackendKind::Mock,
      generation: 4,
      ..Default::default()
    };
    services.input.push_funnel_event(Sequenced {
      seq: EventSeq(next_event_seq()),
      event: FunnelInputEvent::Window(WindowEvent::BackendChanged(status.clone())),
    });
    services.input.push_funnel_event(Sequenced {
      seq: EventSeq(next_event_seq()),
      event: FunnelInputEvent::Key(KeyTransition {
        key: Key::T,
        kind: KeyTransitionKind::Press,
        modifiers: ModifiersState::default(),
        source: InputBackendKind::Mock,
        synthetic: false,
      }),
    });
    services.input.push_funnel_event(Sequenced {
      seq: EventSeq(next_event_seq()),
      event: FunnelInputEvent::Text(FunnelTextInputEvent::Commit {
        text: "t".into(),
        is_paste: false,
      }),
    });

    let mut driver = NullDriver;
    let mut previous = now;
    step_once(
      &mut driver,
      &mut services,
      &mut world,
      &mut shell,
      now,
      &mut previous,
    )
    .unwrap();

    assert_eq!(services.env.input_backend_status, status);
    assert!(services.input.is_text_input_active());
    assert!(
      !services
        .input
        .frame_events()
        .iter()
        .any(|event| matches!(event.event, InputFrameEvent::Text(_)))
    );

    close_scene(&mut shell, &mut services);
    drop(services);
    std::fs::remove_dir_all(root).unwrap();
  }
}
