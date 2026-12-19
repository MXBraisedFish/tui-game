//! Panic supervision, fault classification, terminal restoration, and crash records.
//!
//! # Examples
//!
//! ```rust
//! use tg_core_fault::{HostFaultDomain, LifecyclePhase, catch_host_fault, set_lifecycle_phase};
//!
//! set_lifecycle_phase(LifecyclePhase::Runtime);
//! let result = catch_host_fault(HostFaultDomain::Runtime, || 42);
//! assert_eq!(result.expect("successful operation"), 42);
//! ```

use std::backtrace::Backtrace;
use std::cell::{Cell, RefCell};
use std::fmt;
use std::panic::{self, AssertUnwindSafe};

mod crash;

pub use crash::{finalize_host_fault, install_panic_hook};
pub use lifecycle::{
  LifecyclePhase, ProcessExitCode, current_lifecycle_phase, set_lifecycle_phase,
};

mod lifecycle;

/// The host failure domain used to select recovery and process status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostFaultDomain {
  /// Startup preparation and initialization.
  Boot,
  /// Terminal ownership, drawing, or frame presentation.
  TerminalRender,
  /// Deployment, configuration, or player-data I/O.
  Storage,
  /// Internal engine work during runtime.
  Runtime,
  /// Incomplete shutdown or failed required cleanup.
  Shutdown,
}

/// The classification of a returned failure or captured panic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostFaultKind {
  /// The error failure condition.
  Error,
  /// The panic failure condition.
  Panic,
}

/// A classified host failure with phase, domain, diagnostic detail, and captured panic context.
///
/// # Fields
///
/// * `phase` - The host fault phase carried by this host fault.
/// * `domain` - The subsystem used to classify a fault.
/// * `kind` - The host fault kind carried by this host fault.
/// * `detail` - The diagnostic detail attached to the fault.
/// * `location` - The location.
/// * `backtrace` - The backtrace.
#[derive(Clone, Debug)]
pub struct HostFault {
  /// The host fault phase carried by this host fault.
  pub phase: LifecyclePhase,
  /// The subsystem used to classify a fault.
  pub domain: HostFaultDomain,
  /// The host fault kind carried by this host fault.
  pub kind: HostFaultKind,
  /// The diagnostic detail attached to the fault.
  pub detail: String,
  /// The location.
  pub location: Option<String>,
  /// The backtrace.
  pub backtrace: String,
}

impl HostFault {
  /// Create a returned host fault in the current lifecycle phase.
  pub fn error(domain: HostFaultDomain, detail: impl Into<String>) -> Self {
    Self {
      phase: current_lifecycle_phase(),
      domain,
      kind: HostFaultKind::Error,
      detail: detail.into(),
      location: None,
      backtrace: Backtrace::force_capture().to_string(),
    }
  }

  /// Report whether the fault permits presenting an exception page on an active terminal.
  pub fn can_present_exception_ui(&self) -> bool {
    self.domain != HostFaultDomain::TerminalRender
  }

  /// Return the process status for this fault's domain and lifecycle phase.
  pub fn exit_code(&self) -> u8 {
    match self.domain {
      HostFaultDomain::TerminalRender => ProcessExitCode::TERMINAL_RENDER_FAULT,
      HostFaultDomain::Storage => ProcessExitCode::STORAGE_IO_ERROR,
      HostFaultDomain::Shutdown => ProcessExitCode::SHUTDOWN_INCOMPLETE,
      HostFaultDomain::Boot => ProcessExitCode::BOOT_FAULT,
      HostFaultDomain::Runtime if self.phase == LifecyclePhase::Boot => ProcessExitCode::BOOT_FAULT,
      HostFaultDomain::Runtime => ProcessExitCode::RUNTIME_FAULT,
    }
  }
}

impl fmt::Display for HostFault {
  fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(
      formatter,
      "{:?} fault in {:?}: {}",
      self.kind, self.domain, self.detail
    )
  }
}

impl std::error::Error for HostFault {}

/// A panic payload, source location, and backtrace retained by the panic hook.
///
/// # Fields
///
/// * `phase` - The lifecycle phase at the time of the panic.
/// * `domain` - The subsystem used to classify a fault.
/// * `detail` - The diagnostic detail attached to the fault.
/// * `location` - The location.
/// * `backtrace` - The backtrace.
#[derive(Clone, Debug)]
pub struct CapturedPanic {
  /// The lifecycle phase at the time of the panic.
  pub phase: LifecyclePhase,
  /// The subsystem used to classify a fault.
  pub domain: HostFaultDomain,
  /// The diagnostic detail attached to the fault.
  pub detail: String,
  /// The location.
  pub location: Option<String>,
  /// The backtrace.
  pub backtrace: String,
}

// Keep the lint override local: these thread-local initializers already use const blocks.

thread_local! {
  #[allow(clippy::missing_const_for_thread_local)]
  static SUPERVISED: Cell<bool> = const { Cell::new(false) };
  #[allow(clippy::missing_const_for_thread_local)]
  static CURRENT_DOMAIN: Cell<HostFaultDomain> = const { Cell::new(HostFaultDomain::Runtime) };
  #[allow(clippy::missing_const_for_thread_local)]
  static CAPTURED_PANIC: RefCell<Option<CapturedPanic>> = const { RefCell::new(None) };
}

/// Report whether the current thread is inside a host fault boundary.
pub fn is_supervised() -> bool {
  SUPERVISED.get()
}

/// Return the fault domain assigned to the current thread.
pub fn current_fault_domain() -> HostFaultDomain {
  CURRENT_DOMAIN.get()
}

/// Run an operation with a temporary fault domain and restore the previous domain afterward.
pub fn with_fault_domain<T>(domain: HostFaultDomain, operation: impl FnOnce() -> T) -> T {
  struct Restore(HostFaultDomain);
  impl Drop for Restore {
    fn drop(&mut self) {
      CURRENT_DOMAIN.set(self.0);
    }
  }
  let _restore = Restore(CURRENT_DOMAIN.replace(domain));
  operation()
}

/// Store the current supervised panic report for the enclosing fault boundary.
pub fn capture_panic(report: CapturedPanic) {
  CAPTURED_PANIC.with_borrow_mut(|slot| *slot = Some(report));
}

/// Run an operation under panic supervision and return its value or a classified host fault.
///
/// # Errors
///
/// Return a panic-classified host fault when the operation panics; ordinary errors returned by
/// the operation remain part of its successful return value.
pub fn catch_host_fault<T>(
  domain: HostFaultDomain,
  operation: impl FnOnce() -> T,
) -> Result<T, HostFault> {
  let phase_at_entry = current_lifecycle_phase();
  let was_supervised = SUPERVISED.replace(true);
  let previous_domain = CURRENT_DOMAIN.replace(domain);
  let outer = CAPTURED_PANIC.with_borrow_mut(Option::take);
  let result = panic::catch_unwind(AssertUnwindSafe(operation));
  SUPERVISED.set(was_supervised);
  CURRENT_DOMAIN.set(previous_domain);

  let captured = CAPTURED_PANIC.replace(outer);
  match result {
    Ok(value) => Ok(value),
    Err(payload) => {
      let detail = captured
        .as_ref()
        .map(|report| report.detail.clone())
        .unwrap_or_else(|| panic_payload(&payload));
      Err(HostFault {
        phase: captured
          .as_ref()
          .map_or(phase_at_entry, |report| report.phase),
        domain: captured.as_ref().map_or(domain, |report| report.domain),
        kind: HostFaultKind::Panic,
        detail,
        location: captured.as_ref().and_then(|report| report.location.clone()),
        backtrace: captured
          .map(|report| report.backtrace)
          .unwrap_or_else(|| Backtrace::force_capture().to_string()),
      })
    }
  }
}

/// Extract a string panic payload, using a stable fallback for other payload types.
pub(crate) fn panic_payload(payload: &Box<dyn std::any::Any + Send>) -> String {
  if let Some(message) = payload.downcast_ref::<&str>() {
    (*message).to_string()
  } else if let Some(message) = payload.downcast_ref::<String>() {
    message.clone()
  } else {
    "panic with non-string payload".to_string()
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn nested_guards_restore_domains() {
    let first = catch_host_fault(HostFaultDomain::Storage, || {
      let inner = catch_host_fault(HostFaultDomain::Runtime, || panic!("inner")).unwrap_err();
      assert_eq!(inner.domain, HostFaultDomain::Runtime);
      assert!(is_supervised());
      assert_eq!(current_fault_domain(), HostFaultDomain::Storage);
      panic!("outer")
    })
    .unwrap_err();
    assert_eq!(first.detail, "outer");
    assert_eq!(first.domain, HostFaultDomain::Storage);
    assert!(!is_supervised());
  }

  #[test]
  fn supervised_panic_becomes_host_fault() {
    let result = catch_host_fault(HostFaultDomain::Runtime, || panic!("broken runtime state"));
    let fault = result.unwrap_err();
    assert_eq!(fault.domain, HostFaultDomain::Runtime);
    assert_eq!(fault.kind, HostFaultKind::Panic);
    assert!(fault.detail.contains("broken runtime state"));
  }

  #[test]
  fn domains_have_one_exit_code_and_exception_policy() {
    for phase in [
      LifecyclePhase::Boot,
      LifecyclePhase::Runtime,
      LifecyclePhase::Shutdown,
      LifecyclePhase::Stopped,
    ] {
      for (domain, code, can_present) in [
        (HostFaultDomain::Boot, 10, true),
        (HostFaultDomain::TerminalRender, 11, false),
        (HostFaultDomain::Storage, 5, true),
        (
          HostFaultDomain::Runtime,
          if phase == LifecyclePhase::Boot {
            10
          } else {
            12
          },
          true,
        ),
        (HostFaultDomain::Shutdown, 13, true),
      ] {
        let fault = HostFault {
          phase,
          ..HostFault::error(domain, "test")
        };
        assert_eq!(fault.exit_code(), code);
        assert_eq!(fault.can_present_exception_ui(), can_present);
      }
    }
  }

  #[test]
  fn process_exit_codes_keep_the_public_numeric_contract() {
    assert_eq!(
      [
        ProcessExitCode::SUCCESS,
        ProcessExitCode::GENERAL_FAILURE,
        ProcessExitCode::USAGE_ERROR,
        ProcessExitCode::PACKAGE_UNAVAILABLE,
        ProcessExitCode::PACKAGE_INVALID,
        ProcessExitCode::STORAGE_IO_ERROR,
        ProcessExitCode::BOOT_FAULT,
        ProcessExitCode::TERMINAL_RENDER_FAULT,
        ProcessExitCode::RUNTIME_FAULT,
        ProcessExitCode::SHUTDOWN_INCOMPLETE,
        ProcessExitCode::CANCELLED,
      ],
      [0, 1, 2, 3, 4, 5, 10, 11, 12, 13, 130]
    );
  }
}
