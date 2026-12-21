//! Supervised panic capture and best-effort crash-log persistence.

use std::backtrace::Backtrace;
use std::io::Write;
use std::panic;
use std::path::{Path, PathBuf};

use std::sync::atomic::{AtomicBool, Ordering};

use crate::{
  CapturedPanic, HostFault, capture_panic, current_fault_domain, current_lifecycle_phase,
  is_supervised,
};

static WORKER_RECORDED: AtomicBool = AtomicBool::new(false);
static CRASH_RECORDED: AtomicBool = AtomicBool::new(false);

/// Install panic reporting that captures supervised faults and restores the terminal for other
/// panics.
pub fn install_panic_hook(restore_terminal: fn(), crash_log_path: PathBuf) {
  CRASH_RECORDED.store(false, Ordering::SeqCst);
  WORKER_RECORDED.store(false, Ordering::SeqCst);
  let owner = std::thread::current().id();
  let previous_hook = panic::take_hook();

  panic::set_hook(Box::new(move |panic_info| {
    let phase = current_lifecycle_phase();

    if is_supervised() {
      capture_panic(CapturedPanic {
        phase,
        domain: current_fault_domain(),
        detail: panic_info
          .payload_as_str()
          .unwrap_or("panic with non-string payload")
          .to_string(),
        location: panic_info.location().map(ToString::to_string),
        backtrace: Backtrace::force_capture().to_string(),
      });
      return;
    }

    let host = std::thread::current().id() == owner;
    if host {
      restore_terminal();
    } else if WORKER_RECORDED.swap(true, Ordering::SeqCst) {
      return;
    }
    let record = format!(
      "phase={phase:?}\nkind=Panic\nlocation={}\ndetail={}\nbacktrace={}\n",
      panic_info
        .location()
        .map(ToString::to_string)
        .unwrap_or_else(|| "unknown".to_string()),
      panic_info
        .payload_as_str()
        .unwrap_or("panic with non-string payload"),
      Backtrace::force_capture(),
    );
    if !host {
      // A recoverable worker panic must not consume the first host fault slot.
      let _ = write_record(&crash_log_path, "WorkerFault", &record);
      return;
    }
    if CRASH_RECORDED.load(Ordering::SeqCst) || !append_crash_record(&crash_log_path, &record) {
      eprintln!("[Crash] {:?} phase: {}", phase, panic_info);
      previous_hook(panic_info);
    }
  }))
}

/// Append a supervised fault record and report whether the record was written.
///
/// # Arguments
///
/// * `run_id` - The identifier of the current host run.
/// * `fault` - The fault.
/// * `crash_log_path` - The destination path for crash records.
pub fn finalize_host_fault(run_id: &str, fault: &HostFault, crash_log_path: &Path) -> bool {
  if CRASH_RECORDED.load(Ordering::SeqCst) {
    return true;
  }
  append_crash_record(
    crash_log_path,
    &format!(
      "run_id={run_id}\nphase={:?}\ndomain={:?}\nkind={:?}\nlocation={}\ndetail={}\nbacktrace={}\n",
      fault.phase,
      fault.domain,
      fault.kind,
      fault.location.as_deref().unwrap_or("unknown"),
      fault.detail,
      fault.backtrace,
    ),
  )
}

fn append_crash_record(crash_log_path: &Path, record: &str) -> bool {
  if CRASH_RECORDED.swap(true, Ordering::SeqCst) {
    return false;
  }
  let written = write_record(crash_log_path, "HostFault", record);
  if !written {
    CRASH_RECORDED.store(false, Ordering::SeqCst);
  }
  written
}

fn write_record(crash_log_path: &Path, kind: &str, record: &str) -> bool {
  let Some(log_dir) = crash_log_path.parent() else {
    return false;
  };
  std::fs::create_dir_all(log_dir)
    .and_then(|_| {
      std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(crash_log_path)
    })
    .and_then(|mut file| writeln!(file, "[{kind}]\n{record}---"))
    .is_ok()
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::{
    HostFaultDomain, LifecyclePhase, catch_host_fault, set_lifecycle_phase, with_fault_domain,
  };
  use std::process::Command;

  const CHILD_CRASH_PATH: &str = "TUI_GAME_FAULT_TEST_CRASH_PATH";
  const CHILD_MODE: &str = "TUI_GAME_FAULT_TEST_CHILD";

  fn leave_terminal_unchanged() {}

  #[test]
  fn lifecycle_phase_round_trips_through_the_global_slot() {
    for phase in [
      LifecyclePhase::Runtime,
      LifecyclePhase::Shutdown,
      LifecyclePhase::Stopped,
      LifecyclePhase::Boot,
    ] {
      set_lifecycle_phase(phase);
      assert_eq!(
        std::thread::spawn(current_lifecycle_phase).join().unwrap(),
        phase
      );
    }
  }

  #[test]
  fn panic_hook_writes_to_the_injected_path_from_an_external_working_directory() {
    let nonce = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .unwrap()
      .as_nanos();
    let base = std::env::temp_dir().join(format!("fault hook cwd {nonce}"));
    let deployment = base.join("deployment 根");
    let caller = base.join("caller");
    std::fs::create_dir_all(deployment.join("data/log")).unwrap();
    std::fs::create_dir_all(caller.join("assets")).unwrap();
    std::fs::write(caller.join("Cargo.toml"), "fake cwd marker").unwrap();
    let crash_log = deployment.join("data/log/tui_crash.log");

    let output = Command::new(std::env::current_exe().unwrap())
      .arg("--exact")
      .arg("crash::tests::panic_hook_child_entry")
      .arg("--nocapture")
      .current_dir(&caller)
      .env(CHILD_MODE, "1")
      .env(CHILD_CRASH_PATH, &crash_log)
      .output()
      .unwrap();

    assert!(!output.status.success(), "controlled child must panic");
    let record = std::fs::read_to_string(&crash_log).unwrap();
    assert!(record.contains("controlled child panic"));
    assert!(
      !caller.join("data/log/tui_crash.log").exists(),
      "the working directory must not receive a crash log"
    );

    std::fs::remove_dir_all(base).unwrap();
  }

  #[test]
  fn panic_hook_child_entry() {
    if std::env::var_os(CHILD_MODE).is_none() {
      return;
    }
    let crash_log_path = PathBuf::from(std::env::var_os(CHILD_CRASH_PATH).unwrap());
    install_panic_hook(leave_terminal_unchanged, crash_log_path.clone());
    if std::env::var_os(CHILD_MODE).is_some_and(|mode| mode == "worker") {
      assert!(
        std::thread::spawn(|| panic!("worker failure"))
          .join()
          .is_err()
      );
      set_lifecycle_phase(LifecyclePhase::Runtime);
      let fault = catch_host_fault(HostFaultDomain::Runtime, || {
        with_fault_domain(HostFaultDomain::TerminalRender, || {
          panic!("first host fault")
        })
      })
      .unwrap_err();
      assert_eq!(fault.phase, LifecyclePhase::Runtime);
      assert_eq!(fault.domain, HostFaultDomain::TerminalRender);
      assert!(fault.location.is_some());
      assert!(finalize_host_fault("test", &fault, &crash_log_path));
      let later = HostFault::error(HostFaultDomain::Shutdown, "later host fault");
      assert!(finalize_host_fault("test", &later, &crash_log_path));
    } else {
      panic!("controlled child panic");
    }
  }

  #[test]
  fn worker_fault_does_not_consume_the_first_host_fault_record() {
    let root = std::env::temp_dir().join(format!("tg-fault-worker-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let log = root.join("tui_crash.log");
    let output = Command::new(std::env::current_exe().unwrap())
      .args(["--exact", "crash::tests::panic_hook_child_entry"])
      .env(CHILD_MODE, "worker")
      .env(CHILD_CRASH_PATH, &log)
      .output()
      .unwrap();
    assert!(
      output.status.success(),
      "{}",
      String::from_utf8_lossy(&output.stdout)
    );
    let text = std::fs::read_to_string(log).unwrap();
    assert!(text.contains("[WorkerFault]") && text.contains("worker failure"));
    assert!(text.contains("detail=first host fault"));
    assert_eq!(text.matches("[HostFault]").count(), 1);
    assert!(!text.contains("detail=later host fault"));
    std::fs::remove_dir_all(root).unwrap();
  }
}
