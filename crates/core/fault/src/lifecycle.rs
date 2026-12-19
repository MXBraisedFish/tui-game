//! Process-wide lifecycle tracking and the shared process status assignments.

use std::sync::atomic::{AtomicU8, Ordering};

/// The current stage of the host lifecycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LifecyclePhase {
  /// Prepare services and enter the terminal.
  Boot = 0,
  /// Run the application's frames and callbacks.
  Runtime = 1,
  /// Stop services and release process-owned resources.
  Shutdown = 2,
  /// The lifecycle has ended.
  Stopped = 3,
}

static LIFECYCLE_PHASE: AtomicU8 = AtomicU8::new(LifecyclePhase::Boot as u8);

/// Record the host lifecycle phase for diagnostics on all threads.
pub fn set_lifecycle_phase(phase: LifecyclePhase) {
  LIFECYCLE_PHASE.store(phase as u8, Ordering::SeqCst);
}

/// Return the most recently recorded lifecycle phase.
pub fn current_lifecycle_phase() -> LifecyclePhase {
  match LIFECYCLE_PHASE.load(Ordering::SeqCst) {
    1 => LifecyclePhase::Runtime,
    2 => LifecyclePhase::Shutdown,
    3 => LifecyclePhase::Stopped,
    _ => LifecyclePhase::Boot,
  }
}

/// The shared process exit statuses used by the host and CLI.
pub struct ProcessExitCode;

impl ProcessExitCode {
  /// The requested operation completed successfully.
  pub const SUCCESS: u8 = 0;
  /// A general operation or environment check failed.
  pub const GENERAL_FAILURE: u8 = 1;
  /// The command line arguments or usage were invalid.
  pub const USAGE_ERROR: u8 = 2;
  /// The selected package was absent, disabled, or ambiguous.
  pub const PACKAGE_UNAVAILABLE: u8 = 3;
  /// The selected package failed validation.
  pub const PACKAGE_INVALID: u8 = 4;
  /// A file or storage operation failed.
  pub const STORAGE_IO_ERROR: u8 = 5;
  /// Host startup failed.
  pub const BOOT_FAULT: u8 = 10;
  /// A severe terminal or rendering fault occurred.
  pub const TERMINAL_RENDER_FAULT: u8 = 11;
  /// A severe runtime engine fault occurred.
  pub const RUNTIME_FAULT: u8 = 12;
  /// Shutdown or an important pending write did not complete.
  pub const SHUTDOWN_INCOMPLETE: u8 = 13;
  /// The user cancelled the requested operation.
  pub const CANCELLED: u8 = 130;
}
