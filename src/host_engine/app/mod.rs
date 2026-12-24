//! Application-owned state, service composition, event routing, and business orchestration.

mod async_runtime;
mod boot_output;
mod event_queue;
pub(crate) mod host_object;
mod lua_sessions;
mod navigation_repeat;
mod runtime;
mod services;
mod state_machine;
mod world;

pub use async_runtime::{AsyncRuntime, EngineEvent};
pub use boot_output::BootOutput;
pub use event_queue::{FrameEvent, FrameEventQueue};
pub use lua_sessions::LuaSessionManager;
pub(crate) use runtime::{required_physical_size, run, run_exception};
pub use services::EngineServices;
pub(crate) use services::current_deployment_root;
pub use state_machine::{
  GameState, HostMachineState, HostState, MainHostState, OverlayKind, OverlayStackTransition,
  RuntimeClosingState, UiNodeKind, UiNodeState,
};
pub(crate) use world::CliLaunch;
pub use world::RuntimeWorld;
