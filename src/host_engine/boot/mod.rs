//! Boot-phase resource initialization and preparation of application-owned runtime state.

use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::host_engine::app::host::{
  BootProgress, HostDriver, HostRegions, HostShell, close_scene,
};
use crate::host_engine::app::{BootOutput, EngineServices, RuntimeWorld};
use crate::host_engine::core::{HostFault, HostFaultDomain, catch_host_fault, with_fault_domain};
use crate::host_engine::runtime::{run_loop, step_once};
use crate::host_engine::services::{
  ForegroundFocusState, GlobalHookPolicy, HOST_VERSION, HostLogMessage, LogSource, TerminalService,
};

/// Initialize host services and run the boot unit to completion.
///
/// # Errors
///
/// Return a deployment or essential service initialization error. A fault after service
/// construction is retained in the boot output for supervised cleanup.
pub fn prepare(deployment_root: PathBuf) -> io::Result<BootOutput> {
  let mut world = RuntimeWorld::new();
  let mut services = EngineServices::new(deployment_root)?;
  let mut shell = HostShell::new();

  let result = catch_host_fault(HostFaultDomain::Boot, || {
    let terminal_profile = with_fault_domain(HostFaultDomain::Storage, || {
      services
        .env
        .storage
        .read_terminal_profile_or_default(&mut services.env.log)
    });
    with_fault_domain(HostFaultDomain::TerminalRender, || {
      services.terminal.apply_capability_profile(
        terminal_profile.unicode,
        terminal_profile.color.as_deref(),
        terminal_profile.mouse,
      );
      services.terminal.enter()?;
      services.terminal.set_title("Tui Game")
    })
    .map_err(|error| {
      HostFault::error(
        HostFaultDomain::TerminalRender,
        format!("failed to enter terminal mode: {error}"),
      )
    })?;
    services.env.terminal_capabilities = services.terminal.capabilities().clone();
    services.env.keyboard_enhancement_status = services.terminal.keyboard_enhancement_status();
    services.env.clipboard_available = services.clipboard.borrow().is_available();
    let reader = services.terminal.take_event_reader().ok_or_else(|| {
      HostFault::error(
        HostFaultDomain::TerminalRender,
        "terminal reader already in use",
      )
    })?;
    services
      .input_capture
      .set_pointer_enabled(services.terminal.capabilities().mouse);
    services
      .input_capture
      .restrict_terminal_shortcut_repeats(true);
    if !services.input_capture.start(
      &mut services.async_runtime,
      reader,
      services.terminal.keyboard_enhancement_status(),
      GlobalHookPolicy::Auto,
    ) {
      return Err(HostFault::error(
        HostFaultDomain::Boot,
        "input capture already running",
      ));
    }
    match services.terminal.probe_foreground_focus() {
      ForegroundFocusState::Focused => {
        services.input.confirm_initial_focus(true);
      }
      ForegroundFocusState::Unfocused => {
        services.input.confirm_initial_focus(false);
      }
      ForegroundFocusState::Unknown => {}
    }
    services.env.input_backend_status = services.input.backend_status().clone();

    if let Ok((width, height)) = TerminalService::query_physical_size() {
      services.layout.resize_physical(width, height);
    }
    world.regions = HostRegions::initialize(&mut services.layout, false);
    prepare_supervised(&mut services, &mut world, &mut shell)
  });
  let cleanup = catch_host_fault(HostFaultDomain::Boot, || {
    close_scene(&mut shell, &mut services)
  });
  let result = result.map(|result| result.and(cleanup));
  Ok(BootOutput::from_boot_result(services, world, result))
}

fn prepare_supervised(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  shell: &mut HostShell,
) -> Result<(), HostFault> {
  let mut driver = HostDriver::boot(shell, services, world.regions);
  let mut previous = Instant::now();
  driver.progress(BootProgress::new("language", 30));
  step_once(
    &mut driver,
    services,
    world,
    shell,
    Instant::now(),
    &mut previous,
  )?;
  if world.shutdown_requested {
    return Ok(());
  }

  with_fault_domain(HostFaultDomain::Boot, || {
    services
      .env
      .i18n
      .refresh_language_registry(&services.env.storage, &mut services.env.log);
    let default_code = services.env.storage.default_language_code().to_string();
    let preferred = services
      .env
      .storage
      .read_language_code(&mut services.env.log);
    let selected_language = match preferred {
      None => default_code,
      Some(ref code) => {
        let in_registry = services
          .env
          .i18n
          .language_registry()
          .iter()
          .any(|entry| entry.code == *code);
        let available = services.env.i18n.is_language_package_available(
          &services.env.storage,
          &mut services.env.log,
          code,
        );
        if in_registry && available {
          code.clone()
        } else {
          services.env.language_selection_required = true;
          services.env.log.warn_message(
            LogSource::Boot,
            HostLogMessage::new(
              "log_info.boot.language_fallback",
              "Saved language '{code}' is invalid; language selection will be shown again.",
            )
            .param("code", code)
            .param("in_reg", in_registry.to_string())
            .param("avail", available.to_string()),
          );
          default_code
        }
      }
    };

    services.env.i18n.load_language_package_info(
      &services.env.storage,
      &mut services.env.log,
      &selected_language,
    );
    let _ = services.env.i18n.load_runtime_language(
      &services.env.storage,
      &mut services.env.log,
      &selected_language,
    );
    services.env.revisions.i18n = services.env.i18n.revision();
    let _ = services
      .env
      .i18n
      .apply_log_translations(&mut services.env.log);
  });

  let run_id = services.env.log.run_id().to_owned();
  services.env.log.info_message(
    LogSource::Boot,
    HostLogMessage::new(
      "log_info.run.started",
      "Run {run_id} started with TUI GAME {version}.",
    )
    .param("run_id", run_id)
    .param("version", HOST_VERSION),
  );
  services.env.log.info_message(
    LogSource::Boot,
    HostLogMessage::new(
      "log_info.lifecycle.enter",
      "Lifecycle entered the {phase} phase.",
    )
    .param("phase", "boot"),
  );
  driver.progress(BootProgress::new("packages", 58));
  step_once(
    &mut driver,
    services,
    world,
    shell,
    Instant::now(),
    &mut previous,
  )?;
  if world.shutdown_requested {
    return Ok(());
  }

  let root = services.env.storage.root_dir().to_path_buf();
  let language = services.env.i18n.current_language().to_string();
  let missing = services
    .env
    .i18n
    .get_runtime_text("language_warning", "language_warning.missing");
  let missing = missing.strip_prefix("f%").unwrap_or(&missing);
  services
    .env
    .package
    .configure_scan(&root, &language, missing);
  if !services.env.package.request_rescan(&services.async_runtime) {
    return Err(HostFault::error(
      HostFaultDomain::Boot,
      "initial package scan could not be submitted",
    ));
  }
  driver.wait_for_scan(Instant::now() + Duration::from_secs(30));
  run_loop(&mut driver, services, world, shell, &mut previous)?;
  if world.shutdown_requested {
    return Ok(());
  }

  services
    .env
    .package
    .start_watcher(&mut services.async_runtime);
  driver.progress(BootProgress::new("ready", 100));
  step_once(
    &mut driver,
    services,
    world,
    shell,
    Instant::now(),
    &mut previous,
  )?;
  Ok(())
}
