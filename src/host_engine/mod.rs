//! Host lifecycle coordinator handing application state and services through boot, runtime, and shutdown.

pub mod app;

pub mod boot;

pub mod runtime;

pub mod shutdown;

pub mod core;

pub mod services;

pub mod ui;

use std::io::{self, Write};
use std::path::Path;

use tg_core_fault::ProcessExitCode;

use crate::host_engine::app::EngineServices;
use crate::host_engine::core::{
  ExitState, HostFault, HostFaultDomain, LifecyclePhase, catch_host_fault, finalize_host_fault,
  install_panic_hook, set_lifecycle_phase,
};
use crate::host_engine::services::{HostLogMessage, LogSource, TerminalService};

type ProcessFailure = (u8, String);

/// Coordinate boot, application runtime, and shutdown with supervised fault handling.
///
/// # Errors
///
/// Return the classified process status and message for a host failure or an incomplete shutdown.
pub fn run() -> Result<(), ProcessFailure> {
  run_host(None)
}

pub(crate) fn run_package(launch: app::CliLaunch) -> Result<(), ProcessFailure> {
  run_host(Some(launch))
}

fn run_host(launch: Option<app::CliLaunch>) -> Result<(), ProcessFailure> {
  set_lifecycle_phase(LifecyclePhase::Boot);
  let root = app::current_deployment_root().map_err(|error| {
    set_lifecycle_phase(LifecyclePhase::Stopped);
    (ProcessExitCode::BOOT_FAULT, error.to_string())
  })?;
  let path = root.join("data/log/tui_crash.log");
  let boot_record = FaultRecord {
    run_id: "boot",
    path: &path,
  };
  let output = prepare_host(&boot_record, restore_idle_terminal, || {
    install_panic_hook(restore_idle_terminal, path.clone());
    boot::prepare(root)
  });
  let mut output = match output {
    Ok(output) => output,
    Err(failure) => {
      set_lifecycle_phase(LifecyclePhase::Stopped);
      return Err(failure);
    }
  };
  let services = &mut output.services;
  let mut world = output.world;
  world.cli_launch = launch;
  let result = match output.fault {
    Some(fault) => Err(fault),
    None if world.state.is_shutdown() => Ok(ExitState::new()),
    None => {
      set_lifecycle_phase(LifecyclePhase::Runtime);
      catch_host_fault(HostFaultDomain::Runtime, || {
        log_lifecycle(services, "runtime");
        runtime::run(services, &mut world)
      })
    }
  };
  let run_id = services.log.run_id().to_owned();
  let record = FaultRecord {
    run_id: &run_id,
    path: &path,
  };
  let original = result
    .as_ref()
    .err()
    .map(|fault| process_failure(fault, &record));
  let exit = result.unwrap_or_else(|fault| {
    recover_active_fault(
      &fault,
      &record,
      services.terminal.is_active(),
      |can_present| {
        let _ = services.input_method.borrow_mut().release_input_method();
        record.write(&fault);
        services.log.error_message(
          LogSource::Crash,
          HostLogMessage::new("log_info.crash.summary", "Host fault during {phase}.")
            .param("phase", format!("{:?}", fault.phase)),
        );
        if can_present {
          runtime::run_exception(services, &mut world)
        } else {
          ExitState::new()
        }
      },
      restore_idle_terminal,
    )
  });

  let launch_failure = world
    .cli_error
    .take()
    .map(|error| (ProcessExitCode::GENERAL_FAILURE, error));
  let cancelled = world
    .cli_launch
    .is_some()
    .then(|| (ProcessExitCode::CANCELLED, String::new()));
  world.state.enter_shutdown();
  set_lifecycle_phase(world.state.lifecycle_phase());
  let closed = catch_host_fault(HostFaultDomain::Shutdown, || {
    shutdown::close(services, world, exit)
  })
  .and_then(|result| result);
  let dropped = catch_host_fault(HostFaultDomain::Shutdown, || drop(output.services));
  let closed = closed.and_then(|complete| dropped.map(|()| complete));
  let result = finish_host(
    closed,
    original,
    launch_failure.or(cancelled),
    &record,
    restore_idle_terminal,
  );
  set_lifecycle_phase(LifecyclePhase::Stopped);
  result
}

struct FaultRecord<'a> {
  run_id: &'a str,
  path: &'a Path,
}

impl FaultRecord<'_> {
  fn write(&self, fault: &HostFault) {
    if !finalize_host_fault(self.run_id, fault, self.path) {
      let _ = writeln!(
        io::stderr(),
        "Could not write crash log {}: {fault}",
        self.path.display()
      );
    }
  }
}

fn process_failure(fault: &HostFault, record: &FaultRecord<'_>) -> ProcessFailure {
  (
    fault.exit_code(),
    format!("{fault}; crash log: {}", record.path.display()),
  )
}

fn prepare_host<T>(
  record: &FaultRecord<'_>,
  restore: impl FnOnce(),
  prepare: impl FnOnce() -> io::Result<T>,
) -> Result<T, ProcessFailure> {
  catch_host_fault(HostFaultDomain::Boot, || {
    prepare().map_err(|error| HostFault::error(HostFaultDomain::Storage, error.to_string()))
  })
  .and_then(|result| result)
  .map_err(|fault| {
    record.write(&fault);
    force_restore(restore);
    process_failure(&fault, record)
  })
}

fn recover_active_fault(
  fault: &HostFault,
  record: &FaultRecord<'_>,
  terminal_active: bool,
  recover: impl FnOnce(bool) -> ExitState,
  restore: impl FnOnce(),
) -> ExitState {
  let can_present = fault.can_present_exception_ui();
  match catch_host_fault(HostFaultDomain::TerminalRender, || {
    recover(terminal_active && can_present)
  }) {
    Ok(exit) => {
      if !can_present {
        force_restore(restore);
      }
      exit
    }
    Err(secondary) => {
      force_restore(restore);
      record.write(fault);
      let _ = writeln!(
        io::stderr(),
        "{fault}; exception recovery failed: {secondary}; crash log: {}",
        record.path.display()
      );
      ExitState::new()
    }
  }
}

fn finish_host(
  closed: Result<bool, HostFault>,
  original: Option<ProcessFailure>,
  launch_failure: Option<ProcessFailure>,
  record: &FaultRecord<'_>,
  restore: impl FnOnce(),
) -> Result<(), ProcessFailure> {
  match closed {
    Ok(true) => original.or(launch_failure).map_or(Ok(()), Err),
    outcome => {
      let has_crash_log = if let Err(fault) = outcome {
        record.write(&fault);
        true
      } else {
        false
      };
      force_restore(restore);
      Err(original.unwrap_or_else(|| {
        let message = if has_crash_log {
          format!("shutdown incomplete; crash log: {}", record.path.display())
        } else {
          "shutdown incomplete".into()
        };
        (ProcessExitCode::SHUTDOWN_INCOMPLETE, message)
      }))
    }
  }
}

// A supervised fault can reach recovery before shutdown has stopped capture.
// Reserve the reader slot so even emergency restoration cannot race a read.
fn restore_idle_terminal() {
  if let Some(_exclusive) = TerminalService::new().take_event_reader() {
    TerminalService::force_restore();
  }
}

fn force_restore(restore: impl FnOnce()) {
  if let Err(fault) = catch_host_fault(HostFaultDomain::TerminalRender, restore) {
    let _ = writeln!(
      io::stderr(),
      "Fallback terminal restoration failed: {fault}"
    );
  }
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

#[cfg(test)]
mod tests {
  use super::*;
  use std::{cell::Cell, fs, path::PathBuf, process::Command, rc::Rc};

  const CHILD_CASE: &str = "TG_HOST_FAULT_TEST_CASE";
  const CHILD_ROOT: &str = "TG_HOST_FAULT_TEST_ROOT";

  #[test]
  fn fault_paths_preserve_exit_status_and_diagnostics() {
    let root = std::env::temp_dir().join(format!("tg-host-fault-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    for (case, diagnostic) in [
      ("boot_error", "injected storage failure"),
      ("boot_panic", "injected construction panic"),
      ("terminal", "injected render fault"),
      ("exception_ui", "injected runtime fault"),
      ("secondary", "injected runtime fault"),
      ("shutdown", "already borrowed"),
    ] {
      let deployment = root.join(case);
      fs::create_dir(&deployment).unwrap();
      let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "host_engine::tests::fault_child", "--nocapture"])
        .env(CHILD_CASE, case)
        .env(CHILD_ROOT, &deployment)
        .output()
        .unwrap();
      assert!(
        output.status.success(),
        "{case}: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
      );
      let path = deployment.join("data/log/tui_crash.log");
      let text = fs::read_to_string(&path).unwrap();
      assert!(text.contains(diagnostic), "{case}: {text}");
      assert_eq!(text.matches("[HostFault]").count(), 1);
      if case.starts_with("boot") {
        assert!(text.contains("run_id=boot") && text.contains("phase=Boot"));
      } else if case == "secondary" {
        let stderr = String::from_utf8_lossy(&output.stderr);
        for detail in [
          diagnostic,
          "injected exception-page panic",
          path.to_str().unwrap(),
        ] {
          assert!(stderr.contains(detail), "{stderr}");
        }
      } else if case == "shutdown" {
        assert!(text.contains("phase=Shutdown") && text.contains("kind=Panic"));
      }
    }
    fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn fault_child() {
    let Ok(case) = std::env::var(CHILD_CASE) else {
      return;
    };
    let root = PathBuf::from(std::env::var_os(CHILD_ROOT).unwrap());
    let path = root.join("data/log/tui_crash.log");
    install_panic_hook(|| {}, path.clone());
    let restored = Cell::new(false);
    let restore = || restored.set(true);
    match case.as_str() {
      "boot_error" | "boot_panic" => {
        set_lifecycle_phase(LifecyclePhase::Boot);
        let record = FaultRecord {
          run_id: "boot",
          path: &path,
        };
        let (code, message) = prepare_host(&record, restore, || -> io::Result<()> {
          if case == "boot_error" {
            Err(io::Error::other("injected storage failure"))
          } else {
            panic!("injected construction panic");
          }
        })
        .unwrap_err();
        let expected = if case == "boot_error" {
          ProcessExitCode::STORAGE_IO_ERROR
        } else {
          ProcessExitCode::BOOT_FAULT
        };
        assert_eq!(code, expected);
        assert!(message.contains(path.to_str().unwrap()), "{message}");
        assert!(restored.get());
      }
      "terminal" | "exception_ui" | "secondary" => {
        set_lifecycle_phase(LifecyclePhase::Runtime);
        let record = FaultRecord {
          run_id: "test",
          path: &path,
        };
        let (domain, detail, expected) = if case == "terminal" {
          (
            HostFaultDomain::TerminalRender,
            "injected render fault",
            ProcessExitCode::TERMINAL_RENDER_FAULT,
          )
        } else {
          (
            HostFaultDomain::Runtime,
            "injected runtime fault",
            ProcessExitCode::RUNTIME_FAULT,
          )
        };
        let fault = HostFault::error(domain, detail);
        recover_active_fault(
          &fault,
          &record,
          true,
          |show_page| {
            assert_eq!(show_page, case != "terminal");
            if case == "secondary" {
              panic!("injected exception-page panic");
            }
            record.write(&fault);
            ExitState::new()
          },
          restore,
        );
        assert_eq!(restored.get(), case != "exception_ui");
        let (code, message) = finish_host(
          Ok(true),
          Some(process_failure(&fault, &record)),
          None,
          &record,
          || {
            panic!("successful cleanup should not attempt fallback");
          },
        )
        .unwrap_err();
        assert_eq!(code, expected);
        assert!(message.contains(path.to_str().unwrap()), "{message}");
      }
      "shutdown" => {
        let mut services = EngineServices::new(root).unwrap();
        let ime = Rc::clone(&services.input_method);
        let _held = ime.borrow_mut();
        let admission = services.async_runtime.admission();
        set_lifecycle_phase(LifecyclePhase::Shutdown);
        let closed = shutdown::close(&mut services, app::RuntimeWorld::new(), ExitState::new());
        assert!(closed.is_err());
        assert!(admission.reserve(0).is_err());
        let record = FaultRecord {
          run_id: services.log.run_id(),
          path: &path,
        };
        let (code, message) = finish_host(closed, None, None, &record, restore).unwrap_err();
        assert_eq!(code, ProcessExitCode::SHUTDOWN_INCOMPLETE);
        assert!(message.contains(path.to_str().unwrap()), "{message}");
        assert!(restored.get());
      }
      _ => panic!("unexpected fault test case"),
    }
  }
}
