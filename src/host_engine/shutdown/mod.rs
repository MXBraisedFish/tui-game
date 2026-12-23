//! Stop services, protect pending writes, and release terminal ownership during shutdown.

use std::io::{self, Write};
use std::time::{Duration, Instant};

use crate::host_engine::app::{EngineServices, RuntimeWorld};
use crate::host_engine::core::{ExitState, HostFault, HostFaultDomain, catch_host_fault};

use super::services::{HostLogMessage, LogSource, TerminalService};

/// Stop capture, release the input method and terminal, then stop scripts and pending work.
///
/// Return whether cleanup completed when no cleanup step panicked.
///
/// # Arguments
///
/// * `services` - Services that still own runtime resources.
/// * `world` - The application state being shut down.
/// * `_exit_state` - The runtime exit context.
///
/// # Errors
///
/// Return the first cleanup panic after attempting the remaining cleanup steps.
pub fn close(
  services: &mut EngineServices,
  mut world: RuntimeWorld,
  _exit_state: ExitState,
) -> Result<bool, HostFault> {
  world.state.enter_shutdown();
  let mut cleanup = Cleanup {
    complete: !world.important_write_failed,
    first_fault: None,
  };
  let deadline = Instant::now() + Duration::from_secs(10);

  cleanup.require(|| {
    services
      .input_capture
      .stop(&mut services.async_runtime, deadline)
  });
  cleanup.require(|| services.input_method.borrow_mut().release_input_method());
  // Reserve the vacated slot during restoration. A timed-out reader must never
  // race a terminal mode change, even on the fallback path.
  if let Some(_exclusive) = services.terminal.take_event_reader() {
    restore_terminal(
      &mut cleanup,
      || services.terminal.try_exit(),
      TerminalService::force_restore,
    );
  } else {
    cleanup.complete = false;
    services
      .input_capture
      .defer_terminal_restore(std::mem::take(&mut services.terminal));
    let _ = writeln!(io::stderr(), "Shutdown: terminal reader still active");
  }
  let (logs, faults) = world.lua_sessions.stop_all_sessions();
  for fault in faults {
    cleanup.record_fault(fault);
  }
  for log in logs {
    cleanup.run(HostFaultDomain::Shutdown, || {
      services.log.close_session(log)
    });
  }

  let write_barrier = cleanup.run(HostFaultDomain::Shutdown, || {
    services.async_runtime.write_barrier()
  });
  if let Some(barrier) = &write_barrier {
    cleanup.run(HostFaultDomain::Shutdown, || barrier.stop_new_writes());
  }
  cleanup.run(HostFaultDomain::Shutdown, || {
    services.async_runtime.stop_admission()
  });

  if let Some(barrier) = &write_barrier {
    cleanup.require(|| {
      let writes = barrier.snapshot();
      let profiles = services.storage.profiles_dir_path();
      let important = writes
        .writing
        .iter()
        .chain(&writes.queued)
        .any(|path| path.starts_with(&profiles));
      let remaining = deadline.saturating_duration_since(Instant::now());
      let timeout = remaining.min(Duration::from_secs(if important { 5 } else { 3 }));
      let written = barrier.wait_for(timeout);
      if !written {
        let _ = writeln!(io::stderr(), "Outstanding writes: {:?}", barrier.snapshot());
      }
      written
    });
  }
  cleanup.require(|| {
    let stopped = services.async_runtime.shutdown_until(deadline);
    if !stopped {
      let _ = writeln!(
        io::stderr(),
        "Shutdown: asynchronous workers did not stop cleanly before the deadline"
      );
    }
    stopped
  });
  if let Some(barrier) = write_barrier {
    cleanup.require(|| {
      let mut saved = true;
      for (path, error) in barrier.snapshot().failed {
        if path == services.storage.profile_game_save_path() {
          saved = false;
        }
        services.log.error_message(
          LogSource::Shutdown,
          HostLogMessage::new(
            "log_info.shutdown.write_failed",
            "A pending write could not be completed for {path}: {error}",
          )
          .param("path", path.display().to_string())
          .param("error", error),
        );
      }
      saved
    });
  }

  let complete = cleanup.complete;
  cleanup.run(HostFaultDomain::Shutdown, || {
    if complete {
      services.log.info_message(
        LogSource::Shutdown,
        HostLogMessage::new(
          "log_info.shutdown.completed",
          "Shutdown completed and terminal ownership was released.",
        ),
      );
    } else {
      services.log.error_message(
        LogSource::Shutdown,
        HostLogMessage::new(
          "log_info.shutdown.cleanup_failed",
          "Shutdown cleanup was incomplete.",
        ),
      );
    }
  });
  world.state.enter_stopped();
  cleanup.result()
}

struct Cleanup {
  complete: bool,
  first_fault: Option<HostFault>,
}

impl Cleanup {
  fn run<T>(&mut self, domain: HostFaultDomain, operation: impl FnOnce() -> T) -> Option<T> {
    match catch_host_fault(domain, operation) {
      Ok(value) => Some(value),
      Err(fault) => {
        self.record_fault(fault);
        None
      }
    }
  }

  fn record_fault(&mut self, fault: HostFault) {
    self.complete = false;
    let _ = writeln!(io::stderr(), "Shutdown: {fault}");
    if self.first_fault.is_none() {
      self.first_fault = Some(fault);
    }
  }

  fn require(&mut self, operation: impl FnOnce() -> bool) {
    if self.run(HostFaultDomain::Shutdown, operation) != Some(true) {
      self.complete = false;
    }
  }

  fn result(self) -> Result<bool, HostFault> {
    self.first_fault.map_or(Ok(self.complete), Err)
  }
}

fn restore_terminal(cleanup: &mut Cleanup, exit: impl FnOnce() -> bool, fallback: impl FnOnce()) {
  match cleanup.run(HostFaultDomain::TerminalRender, exit) {
    Some(true) => return,
    Some(false) => {
      let _ = writeln!(io::stderr(), "Shutdown: terminal restoration failed");
    }
    None => {}
  }
  cleanup.complete = false;
  cleanup.run(HostFaultDomain::TerminalRender, fallback);
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn failed_terminal_cleanup_attempts_fallback_and_keeps_failure_status() {
    let mut cleanup = Cleanup {
      complete: true,
      first_fault: None,
    };
    let mut calls = 0;
    restore_terminal(&mut cleanup, || true, || calls += 1);
    assert!(cleanup.complete);
    assert_eq!(calls, 0);

    restore_terminal(&mut cleanup, || false, || calls += 1);
    assert!(!cleanup.complete);
    assert_eq!(calls, 1);
    assert!(matches!(cleanup.result(), Ok(false)));
  }

  #[test]
  fn cleanup_runs_later_steps_and_retains_the_first_panic() {
    let mut cleanup = Cleanup {
      complete: true,
      first_fault: None,
    };
    let mut steps = Vec::new();
    cleanup.require(|| {
      steps.push("first");
      panic!("injected cleanup panic");
    });
    restore_terminal(&mut cleanup, || false, || steps.push("terminal fallback"));
    cleanup.require(|| {
      steps.push("last");
      true
    });
    assert_eq!(steps, ["first", "terminal fallback", "last"]);
    let fault = cleanup.result().unwrap_err();
    assert_eq!(fault.domain, HostFaultDomain::Shutdown);
    assert_eq!(fault.detail, "injected cleanup panic");
  }
}
