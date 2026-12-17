//! Application state retained across lifecycle phases.

use super::HostMachineState;
use super::navigation_repeat::NavigationRepeat;
use crate::host_engine::core::{EngineClock, PackageId};

/// A selected package and its one-time command-line launch settings.
pub(crate) struct CliLaunch {
  pub(crate) id: PackageId,
  pub(crate) quick: bool,
  pub(crate) debug: bool,
  pub(crate) confirmed_save: Option<tg_service_storage::ContinueGameSave>,
}

pub(super) struct CliSession {
  pub(super) token: tg_service_lua::LuaSessionToken,
  pub(super) quick: bool,
}

/// Application state retained while lifecycle phases initialize, run, and close the host.
///
/// # Fields
///
/// * `clock` - The clock.
/// * `state` - The host machine state carried by this runtime world.
/// * `pending_new_game` - The pending new game.
pub struct RuntimeWorld {
  /// The clock.
  pub clock: EngineClock,
  /// The host machine state carried by this runtime world.
  pub state: HostMachineState,
  /// The pending new game.
  pub pending_new_game: Option<PackageId>,
  /// The repeat timer for navigation on the active page.
  pub(super) navigation_repeat: NavigationRepeat,
  pub(crate) cli_launch: Option<CliLaunch>,
  pub(super) cli_session: Option<CliSession>,
  pub(crate) cli_error: Option<String>,
}

impl RuntimeWorld {
  /// Create a runtime world with its initial state.
  pub fn new() -> Self {
    Self {
      clock: EngineClock::new(),
      state: HostMachineState::new(),
      pending_new_game: None,
      navigation_repeat: NavigationRepeat::default(),
      cli_launch: None,
      cli_session: None,
      cli_error: None,
    }
  }

  /// Report whether this runtime world is stopped.
  pub fn is_stopped(&self) -> bool {
    self.state.is_stopped()
  }
}
