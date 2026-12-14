//! Shutdown-phase ordering of pending writes, script stops, service release, and terminal restoration.

use crate::host_engine::app::{EngineServices, RuntimeWorld};
use crate::host_engine::core::{ExitState, set_crash_phase};

use super::services::{HostLogMessage, LogSource, TerminalService};

/// Stop script sessions, wait for pending writes, release services, and restore terminal state.
///
/// # Arguments
///
/// * `services` - The application services supplied by the lifecycle phase.
/// * `world` - The application-owned runtime state.
/// * `_exit_state` - The exit state.
pub fn close(
  services: &mut EngineServices,
  mut world: RuntimeWorld,
  _exit_state: ExitState,
) -> bool {
  use crate::host_engine::core::{HostFaultDomain, HostFaultPhase, catch_host_fault};
  let mut ok = !services.important_write_failed;
  macro_rules! cleanup {
    ($domain:ident,$operation:expr) => {
      if let Err(error) =
        catch_host_fault(HostFaultPhase::Shutdown, HostFaultDomain::$domain, || {
          $operation;
        })
      {
        ok = false;
        eprintln!("Shutdown: {error}");
      }
    };
  }
  let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
  cleanup!(
    Input,
    services.input_method.borrow_mut().release_input_method()
  );
  ok &= restore_terminal(
    || services.terminal.try_exit(),
    TerminalService::force_restore,
  );
  cleanup!(
    Lua,
    if let Some(id) = services.screensaver.stop() {
      services.log.close_session(id);
    }
  );
  cleanup!(
    Lua,
    if let Some(id) = services.game.stop() {
      services.log.close_session(id);
    }
  );
  let write_barrier = services.async_runtime.write_barrier();
  services
    .async_runtime
    .cancel_tasks(services.video.active_task_ids());
  write_barrier.stop_new_writes();
  services.async_runtime.stop_admission();
  cleanup!(
    Input,
    if !services.async_runtime.stop_all_managed_threads() {
      ok = false;
    }
  );
  cleanup!(Async, ok &= services.ffmpeg.shutdown());
  cleanup!(Audio, ok &= services.audio.try_shutdown());
  let writes = write_barrier.snapshot();
  let profiles = services.storage.profiles_dir_path();
  let important = writes
    .writing
    .iter()
    .chain(&writes.queued)
    .any(|path| path.starts_with(&profiles));
  if !write_barrier.wait_for(
    deadline
      .saturating_duration_since(std::time::Instant::now())
      .min(std::time::Duration::from_secs(if important {
        5
      } else {
        3
      })),
  ) {
    ok = false;
    eprintln!("Outstanding writes: {:?}", write_barrier.snapshot());
  }
  cleanup!(
    Async,
    if !services
      .async_runtime
      .shutdown_until(deadline.min(std::time::Instant::now() + std::time::Duration::from_secs(2)))
    {
      ok = false;
      eprintln!("Shutdown: asynchronous workers did not stop cleanly before the deadline");
    }
  );
  for (path, error) in write_barrier.snapshot().failed {
    if path == services.storage.profile_game_save_path() {
      ok = false;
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

  if ok {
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
  world.state.enter_stopped();
  set_crash_phase(world.state.crash_phase());
  ok
}

fn restore_terminal(exit: impl FnOnce() -> bool, fallback: impl FnOnce()) -> bool {
  use crate::host_engine::core::{HostFaultDomain, HostFaultPhase, catch_host_fault};
  match catch_host_fault(HostFaultPhase::Shutdown, HostFaultDomain::Terminal, exit) {
    Ok(true) => return true,
    Ok(false) => eprintln!("Shutdown: terminal restoration failed"),
    Err(error) => eprintln!("Shutdown: {error}"),
  }
  if let Err(error) = catch_host_fault(
    HostFaultPhase::Shutdown,
    HostFaultDomain::Terminal,
    fallback,
  ) {
    eprintln!("Shutdown: {error}");
  }
  false
}

#[cfg(test)]
#[test]
fn failed_terminal_cleanup_attempts_fallback_and_keeps_failure_status() {
  let mut calls = 0;
  assert!(restore_terminal(|| true, || calls += 1));
  assert_eq!(calls, 0);
  assert!(!restore_terminal(|| false, || calls += 1));
  assert_eq!(calls, 1);
  assert!(!restore_terminal(
    || panic!("injected terminal fault"),
    || calls += 1
  ));
  assert_eq!(calls, 2);
  assert!(!restore_terminal(
    || false,
    || panic!("injected fallback fault")
  ));
}
