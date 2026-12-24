//! State retained across host lifecycle phases.

use super::host::HostRegions;
use crate::host_engine::core::LifecyclePhase;

/// Cross-phase lifecycle, shutdown, and region state.
///
/// # Fields
///
/// * `lifecycle_phase` - The current host phase.
/// * `shutdown_requested` - Whether to leave the host loop.
/// * `important_write_failed` - Whether a required write failed.
/// * `regions` - The stable layout region identifiers.
pub struct RuntimeWorld {
  /// The current host phase.
  pub lifecycle_phase: LifecyclePhase,
  /// Whether to stop scheduling host frames.
  pub shutdown_requested: bool,
  /// Whether a required write failed.
  pub important_write_failed: bool,
  /// The layout regions allocated during boot.
  pub regions: HostRegions,
}

impl RuntimeWorld {
  /// Create state before the application regions are registered.
  pub fn new() -> Self {
    Self {
      lifecycle_phase: LifecyclePhase::Boot,
      shutdown_requested: false,
      important_write_failed: false,
      regions: HostRegions::default(),
    }
  }
}
