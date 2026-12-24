//! Host scheduling helpers and re-exported independent fault and package-identity cores.

pub mod exit_state;
pub use exit_state::ExitState;
pub use fault::{
  HostFault, HostFaultDomain, LifecyclePhase, catch_host_fault, finalize_host_fault,
  install_panic_hook, set_lifecycle_phase, with_fault_domain,
};
pub use tg_core_fault as fault;

#[allow(unused_imports, reason = "Host package identity import boundary")]
pub use package_id::PackageId;
#[allow(unused_imports, reason = "Host frame and navigation import boundary")]
pub use {tg_core_frame as frame, tg_core_package_id as package_id, tg_core_ui_nav as ui_nav};
