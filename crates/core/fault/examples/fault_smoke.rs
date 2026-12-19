//! Independent fault smoke entry exercising the public API and checking its results.

use std::sync::atomic::{AtomicBool, Ordering};

use tg_core_fault::{
  HostFaultDomain, LifecyclePhase, ProcessExitCode, catch_host_fault, current_lifecycle_phase,
  finalize_host_fault, install_panic_hook, set_lifecycle_phase,
};

static TERMINAL_RESTORED: AtomicBool = AtomicBool::new(false);

fn restore_terminal() {
  TERMINAL_RESTORED.store(true, Ordering::SeqCst);
}

fn main() {
  let root = std::env::temp_dir().join(format!("tg-fault-smoke-{}", std::process::id()));
  std::fs::create_dir(&root).unwrap();
  let log = root.join("data/log/tui_crash.log");
  install_panic_hook(restore_terminal, log.clone());
  assert!(
    std::thread::spawn(|| panic!("worker fault"))
      .join()
      .is_err()
  );
  assert!(!TERMINAL_RESTORED.load(Ordering::SeqCst));
  set_lifecycle_phase(LifecyclePhase::Runtime);
  assert_eq!(current_lifecycle_phase(), LifecyclePhase::Runtime);
  let fault = catch_host_fault(HostFaultDomain::Runtime, || -> () { panic!("smoke panic") })
    .expect_err("panic must be converted into a fault");
  assert!(fault.to_string().contains("smoke panic"));
  assert_eq!(fault.exit_code(), ProcessExitCode::RUNTIME_FAULT);
  assert!(fault.can_present_exception_ui());
  assert!(
    fault.location.is_some(),
    "supervised panic is captured by the hook"
  );
  assert!(
    !TERMINAL_RESTORED.load(Ordering::SeqCst),
    "supervised panic keeps the terminal"
  );
  let value = catch_host_fault(HostFaultDomain::Runtime, || 7).unwrap();
  assert_eq!(value, 7);
  assert!(!finalize_host_fault("smoke", &fault, &root));
  assert!(finalize_host_fault("smoke", &fault, &log));
  set_lifecycle_phase(LifecyclePhase::Shutdown);
  let second = catch_host_fault(HostFaultDomain::Shutdown, || panic!("secondary")).unwrap_err();
  assert_eq!(second.exit_code(), ProcessExitCode::SHUTDOWN_INCOMPLETE);
  assert!(finalize_host_fault("smoke", &second, &log));
  let text = std::fs::read_to_string(log).unwrap();
  assert!(
    text.contains("worker fault")
      && text.contains("smoke panic")
      && !text.contains("detail=secondary")
  );
  std::fs::remove_dir_all(root).unwrap();
  println!("fault ok: {fault}");
}
