//! Independent fault smoke entry exercising the public API and checking its results.

use std::sync::atomic::{AtomicBool, Ordering};

use tg_core_fault::{
  CrashPhase, HostFaultDomain, HostFaultPhase, catch_host_fault, finalize_host_fault,
  install_panic_hook, set_crash_phase,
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
  set_crash_phase(CrashPhase::Runtime);
  let fault = catch_host_fault(HostFaultPhase::Runtime, HostFaultDomain::Other, || -> () {
    panic!("smoke panic")
  })
  .expect_err("panic must be converted into a fault");
  assert!(fault.to_string().contains("smoke panic"));
  assert!(
    fault.location.is_some(),
    "supervised panic is captured by the hook"
  );
  assert!(
    !TERMINAL_RESTORED.load(Ordering::SeqCst),
    "supervised panic keeps the terminal"
  );
  let value = catch_host_fault(HostFaultPhase::Runtime, HostFaultDomain::Other, || 7).unwrap();
  assert_eq!(value, 7);
  assert!(!finalize_host_fault("smoke", &fault, &root));
  assert!(finalize_host_fault("smoke", &fault, &log));
  let second = catch_host_fault(HostFaultPhase::Shutdown, HostFaultDomain::Other, || {
    panic!("secondary")
  })
  .unwrap_err();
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
