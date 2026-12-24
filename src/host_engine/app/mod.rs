//! Application state, services, and business orchestration.

#[allow(
  dead_code,
  clippy::large_enum_variant,
  reason = "Preserve completion payloads for lower-level services"
)]
mod async_runtime;
mod boot_output;
#[allow(
  dead_code,
  clippy::large_enum_variant,
  reason = "Preserve the existing event queue payloads"
)]
mod event_queue;
pub(crate) mod host;
mod services;
mod world;

pub use async_runtime::{AsyncRuntime, EngineEvent};
pub use boot_output::BootOutput;
pub use services::EngineServices;
pub(crate) use services::current_deployment_root;
pub use world::RuntimeWorld;
