//! Boot results carried into the initialized application state.

use crate::host_engine::app::{EngineServices, RuntimeWorld};
use crate::host_engine::core::HostFault;

/// Initialized services, retained application state, and an optional supervised boot fault.
///
/// # Fields
///
/// * `services` - The application services supplied by the lifecycle phase.
/// * `world` - The application-owned runtime state.
/// * `fault` - The fault.
pub struct BootOutput {
  /// The application services supplied by the lifecycle phase.
  pub services: EngineServices,
  /// The application-owned runtime state.
  pub world: RuntimeWorld,
  /// The fault.
  pub fault: Option<HostFault>,
}

impl BootOutput {
  /// Retain initialized services and application state, extracting any returned or caught boot
  /// fault.
  ///
  /// # Arguments
  ///
  /// * `services` - The application services supplied by the lifecycle phase.
  /// * `world` - The application-owned runtime state.
  /// * `result` - The result.
  pub(crate) fn from_boot_result(
    services: EngineServices,
    world: RuntimeWorld,
    result: Result<Result<(), HostFault>, HostFault>,
  ) -> Self {
    let fault = match result {
      Ok(Ok(())) => None,
      Ok(Err(fault)) | Err(fault) => Some(fault),
    };
    Self {
      services,
      world,
      fault,
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::host_engine::core::ExitState;
  use crate::host_engine::core::{HostFaultDomain, LifecyclePhase};

  #[test]
  fn boot_fault_keeps_the_partially_initialized_services_available() {
    let root = std::env::temp_dir().join(format!(
      "tg-boot-fault-{}-{}",
      std::process::id(),
      std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos()
    ));
    std::fs::create_dir_all(root.join("data/profiles")).unwrap();
    let services = EngineServices::for_test(root.clone());
    let fault = HostFault {
      phase: LifecyclePhase::Boot,
      ..HostFault::error(HostFaultDomain::Boot, "test boot failure")
    };

    let mut output = BootOutput::from_boot_result(services, RuntimeWorld::new(), Err(fault));

    assert_eq!(output.services.env.storage.root_dir(), root);
    assert_eq!(output.fault.unwrap().phase, LifecyclePhase::Boot);
    let admission = output.services.async_runtime.admission();
    assert!(matches!(
      crate::host_engine::shutdown::close(&mut output.services, output.world, ExitState::new()),
      Ok(true)
    ));
    assert!(admission.reserve(0).is_err());
    assert!(!output.services.terminal.is_active());
    drop(output.services);
    std::fs::remove_dir_all(root).unwrap();
  }
}
