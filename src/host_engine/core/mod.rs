//! Host scheduling helpers and re-exported independent fault and package-identity cores.

pub mod clock;
pub mod exit_state;
pub use tg_core_fault as fault;
pub mod frame;
pub use clock::EngineClock;
pub use exit_state::ExitState;
pub use fault::{
  HostFault, HostFaultDomain, LifecyclePhase, catch_host_fault, finalize_host_fault,
  install_panic_hook, set_lifecycle_phase, with_fault_domain,
};
pub use frame::FrameScheduler;
pub use package_id::PackageId;
pub use tg_core_package_id as package_id;
