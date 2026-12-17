//! Host lifecycle coordinator handing application state and services through boot, runtime, and shutdown.

pub mod app;

pub mod boot;

pub mod runtime;

pub mod shutdown;

pub mod core;

pub mod services;

pub mod ui;

use crate::host_engine::app::EngineServices;
use crate::host_engine::core::{
  CrashPhase, HostFaultDomain, HostFaultPhase, catch_host_fault, finalize_host_fault,
  install_panic_hook, set_crash_phase,
};
use crate::host_engine::services::{HostLogMessage, LogSource, TerminalService};

/// Coordinate boot, application runtime, and shutdown with supervised fault handling.
///
/// # Errors
///
/// Propagate boot preparation errors before the runtime and normal shutdown phases can be
/// entered.
pub fn run() -> Result<(), (u8, String)> {
  run_host(None)
}

pub(crate) fn run_package(launch: app::CliLaunch) -> Result<(), (u8, String)> {
  run_host(Some(launch))
}

fn run_host(launch: Option<app::CliLaunch>) -> Result<(), (u8, String)> {
  let root = app::current_deployment_root().map_err(|e| (3, e.to_string()))?;
  let path = root.join("data/log/tui_crash.log");
  install_panic_hook(TerminalService::force_restore, path.clone());
  set_crash_phase(CrashPhase::Init);
  let output = catch_host_fault(HostFaultPhase::Boot, HostFaultDomain::Other, || {
    boot::prepare(root)
  })
  .map_err(|e| (3, e.to_string()))?
  .map_err(|e| (5, e.to_string()))?;
  let mut services = output.services;
  let mut world = output.world;
  world.cli_launch = launch;
  let result = match output.fault {
    Some(fault) => Err(fault),
    None if world.state.is_shutdown() => Ok(core::ExitState::new()),
    None => catch_host_fault(HostFaultPhase::Runtime, HostFaultDomain::Other, || {
      set_crash_phase(CrashPhase::Runtime);
      log_lifecycle(&mut services, "runtime");
      runtime::run(&mut services, &mut world)
    }),
  };
  let original = result.as_ref().err().map(|fault| {
    let code = match fault.domain {
      HostFaultDomain::Terminal | HostFaultDomain::Render => 4,
      HostFaultDomain::Storage => 5,
      HostFaultDomain::Async => 7,
      _ if fault.phase == HostFaultPhase::Boot => 3,
      _ => 6,
    };
    (code, fault.to_string())
  });
  let exit = match result {
    Ok(exit) => exit,
    Err(fault) => {
      let page = catch_host_fault(HostFaultPhase::Runtime, HostFaultDomain::Ui, || {
        services.input_method.borrow_mut().release_input_method();
        let _ = finalize_host_fault(services.log.run_id(), &fault, &path);
        services.log.error_message(
          LogSource::Crash,
          HostLogMessage::new("log_info.crash.summary", "Host fault during {phase}.")
            .param("phase", format!("{:?}", fault.phase)),
        );
        if services.terminal.is_active()
          && !matches!(
            fault.domain,
            HostFaultDomain::Render | HostFaultDomain::Terminal | HostFaultDomain::Ui
          )
        {
          runtime::run_exception(&mut services, &mut world)
        } else {
          core::ExitState::new()
        }
      });
      page.unwrap_or_else(|secondary| {
        TerminalService::force_restore();
        eprintln!("{fault}; exception UI failed: {secondary}");
        core::ExitState::new()
      })
    }
  };
  let launch_failure = world.cli_error.take().map(|error| (1, error));
  let cancelled = world.cli_launch.is_some().then(|| (130, String::new()));
  set_crash_phase(CrashPhase::Shutdown);
  let closed = catch_host_fault(HostFaultPhase::Shutdown, HostFaultDomain::Other, || {
    shutdown::close(&mut services, world, exit)
  });
  if !matches!(closed, Ok(true)) {
    TerminalService::force_restore();
    return Err(original.unwrap_or((8, "shutdown incomplete".into())));
  }
  original
    .or(launch_failure)
    .or(cancelled)
    .map_or(Ok(()), Err)
}

fn log_lifecycle(services: &mut EngineServices, phase: &'static str) {
  services.log.info_message(
    LogSource::Engine,
    HostLogMessage::new(
      "log_info.lifecycle.enter",
      "Lifecycle entered the {phase} phase.",
    )
    .param("phase", phase),
  );
}
