//! Boot-phase resource initialization and preparation of application-owned runtime state.

use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::host_engine::app::{BootOutput, EngineEvent, EngineServices, RuntimeWorld};
use crate::host_engine::core::{HostFault, HostFaultDomain, catch_host_fault, with_fault_domain};
use crate::host_engine::services::{
  EventSeq, GlobalHookPolicy, HOST_VERSION, HostLogMessage, Key, LayerBand, LayerGroupId,
  LogSource, PackageEvent, TerminalService,
};
use crate::host_engine::ui::{BootLoadingUi, BootProgress, BootStage};

/// Initialize deployment resources and services, then return the application state or retained
/// boot fault.
///
/// # Errors
///
/// Return an error when deployment paths, essential services, or boot resources cannot be
/// initialized.
pub fn prepare(deployment_root: PathBuf) -> io::Result<BootOutput> {
  let mut world = RuntimeWorld::new();
  let mut services = EngineServices::new(deployment_root)?;

  let result = catch_host_fault(HostFaultDomain::Boot, || {
    let terminal_profile = with_fault_domain(HostFaultDomain::Storage, || {
      services
        .storage
        .read_terminal_profile_or_default(&mut services.log)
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
    // Negotiation has released its reader. Start capture before the package scan.
    let reader = services.terminal.take_event_reader().ok_or_else(|| {
      HostFault::error(
        HostFaultDomain::TerminalRender,
        "terminal reader already in use",
      )
    })?;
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
    prepare_supervised(&mut services, &mut world)
  });
  Ok(BootOutput::from_boot_result(services, world, result))
}

fn prepare_supervised(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
) -> Result<(), HostFault> {
  present_progress(services, BootProgress::at(BootStage::Storage))?;
  present_progress(services, BootProgress::at(BootStage::Terminal))?;
  present_progress(services, BootProgress::at(BootStage::Language))?;

  with_fault_domain(HostFaultDomain::Boot, || {
    services
      .i18n
      .refresh_language_registry(&services.storage, &mut services.log);
    let default_code = services.storage.default_language_code().to_string();
    let preferred = services.storage.read_language_code(&mut services.log);
    let selected_language = match preferred {
      None => default_code,
      Some(ref code) => {
        let in_registry = services
          .i18n
          .language_registry()
          .iter()
          .any(|entry| entry.code == *code);
        let available =
          services
            .i18n
            .is_language_package_available(&services.storage, &mut services.log, code);
        if in_registry && available {
          code.clone()
        } else {
          services.log.warn_message(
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

    services.i18n.load_language_package_info(
      &services.storage,
      &mut services.log,
      &selected_language,
    );
    services
      .i18n
      .load_runtime_language(&services.storage, &mut services.log, &selected_language);
    let _ = services.i18n.apply_log_translations(&mut services.log);
  });

  let run_id = services.log.run_id().to_string();
  services.log.info_message(
    LogSource::Boot,
    HostLogMessage::new(
      "log_info.run.started",
      "Run {run_id} started with TUI GAME {version}.",
    )
    .param("run_id", run_id)
    .param("version", HOST_VERSION),
  );
  services.log.info_message(
    LogSource::Boot,
    HostLogMessage::new(
      "log_info.lifecycle.enter",
      "Lifecycle entered the {phase} phase.",
    )
    .param("phase", "boot"),
  );
  log_stage_complete(services, BootStage::Storage);
  log_stage_complete(services, BootStage::Terminal);
  log_stage_complete(services, BootStage::Language);

  present_progress(services, BootProgress::at(BootStage::Services))?;
  log_stage_complete(services, BootStage::Services);

  let scanned = with_fault_domain(HostFaultDomain::Boot, || {
    let root_dir = services.storage.root_dir().to_path_buf();
    let package_language = services.i18n.current_language().to_string();
    let missing_template = services
      .i18n
      .get_runtime_text("language_warning", "language_warning.missing");
    services
      .package
      .configure_scan(&root_dir, &package_language, &missing_template);
    if !services.package.request_rescan(&services.async_runtime) {
      return Err(HostFault::error(
        HostFaultDomain::Boot,
        "initial package scan could not be submitted",
      ));
    }
    wait_for_initial_package_scan(services)
  })?;
  if !scanned {
    world.state.enter_shutdown();
    return Ok(());
  }
  log_stage_complete(services, BootStage::Packages);

  present_progress(services, BootProgress::at(BootStage::Listeners))?;
  services.package.start_watcher(&mut services.async_runtime);
  log_stage_complete(services, BootStage::Listeners);

  present_progress(services, BootProgress::at(BootStage::Runtime))?;
  log_stage_complete(services, BootStage::Runtime);
  present_progress(services, BootProgress::ready())?;
  log_stage_complete(services, BootStage::Ready);
  let ready_until = Instant::now() + Duration::from_millis(80);
  while Instant::now() < ready_until {
    services.async_runtime.wait_until(ready_until);
    services.ingest_input_outside_runtime();
    services
      .frame_events
      .ingest_background(services.async_runtime.poll_sequenced_events());
  }
  Ok(())
}

fn wait_for_initial_package_scan(services: &mut EngineServices) -> Result<bool, HostFault> {
  let mut scanned = 0usize;
  let mut total = 0usize;
  let mut finished = false;
  let deadline = Instant::now() + Duration::from_secs(30);
  while !finished {
    if Instant::now() >= deadline {
      return Err(HostFault::error(
        HostFaultDomain::Boot,
        services
          .i18n
          .get_runtime_text("boot_loading", "boot_loading.scan_timeout"),
      ));
    }
    services.ingest_input_outside_runtime();
    services.input.begin_frame();
    services.input.poll();
    if services.input.was_pressed(Key::Fn(4)) {
      return Ok(false);
    }
    for (seq, event) in services.async_runtime.poll_sequenced_events() {
      match event {
        EngineEvent::Package(event) => {
          let Some(event) = services
            .package
            .handle_async_event(event, &mut services.log)
          else {
            continue;
          };
          match event {
            PackageEvent::ScanStarted { total: value } => total = value,
            PackageEvent::ScanProgress {
              scanned: value,
              total: maximum,
            } => {
              scanned = value;
              total = maximum;
            }
            PackageEvent::ScanFinished { .. } => finished = true,
            _ => {}
          }
        }
        EngineEvent::Task(tg_service_async::TaskStatusEvent::Finished { .. }) => {}
        EngineEvent::Task(error) => {
          return Err(HostFault::error(
            HostFaultDomain::Boot,
            format!("initial package scan failed: {error:?}"),
          ));
        }
        other => services.frame_events.push_background(EventSeq(seq), other),
      }
    }
    if !finished {
      present_progress(services, BootProgress::package(scanned, total))?;
      services.async_runtime.wait_until(deadline);
    }
  }
  present_progress(services, BootProgress::package(total, total))?;
  Ok(true)
}

fn present_progress(
  services: &mut EngineServices,
  progress: BootProgress,
) -> Result<(), HostFault> {
  with_fault_domain(HostFaultDomain::TerminalRender, || {
    if let Ok((width, height)) = TerminalService::query_physical_size()
      && (width != services.layout.physical_width() || height != services.layout.physical_height())
    {
      services.layout.resize_physical(width, height);
      services.layers.resize_physical(width, height);
      services.presenter.request_render();
    }
    services.layers.begin_frame(&services.layout);
    services
      .layers
      .clear_group_layers(LayerGroupId::DEFAULT_SESSION);
    services
      .layers
      .clear_group_layers(LayerGroupId::HOST_CHROME);
    services.layers.clear_group_layers(LayerGroupId::OVERLAY);
    services
      .layers
      .clear_group_layers(LayerGroupId::SYSTEM_POPUP);
    let layer = services.layers.ensure_primary_layer(
      LayerGroupId::OVERLAY,
      LayerBand::Overlay,
      50,
      true,
      None,
    );
    BootLoadingUi::render(
      &mut services.render,
      &mut services.layers,
      layer,
      &services.layout,
      &services.i18n,
      progress,
    );
    let force_redraw = services.layers.take_render_requested();
    let dirty_rows = services.compositor.dirty_rows(&services.layers);
    let composed = services.compositor.compose(&services.layers);
    services.layers.clear_dirty_tracking();
    services.presenter.present_with_dirty_rows(
      &composed,
      &dirty_rows,
      &mut services.terminal,
      force_redraw,
      None,
    )
  })
  .map_err(|error| {
    HostFault::error(
      HostFaultDomain::TerminalRender,
      format!("boot loading page presentation failed: {error}"),
    )
  })
}

fn log_stage_complete(services: &mut EngineServices, stage: BootStage) {
  services.log.info_message(
    LogSource::Boot,
    HostLogMessage::new(
      "log_info.boot.stage_complete",
      "Boot stage completed: {stage}.",
    )
    .param("stage", format!("{stage:?}")),
  );
}
