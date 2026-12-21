//! Screensaver-session lifecycle and frame callbacks isolated from the game session.

use std::time::Duration;

use tg_core_package_id::PackageId;
use tg_service_layout::Size;
use tg_service_log::LogSessionId;

use super::controller::{LuaSessionController, session_operations};
use super::{
  LuaDrawCommand, LuaEventDelivery, LuaHostCommand, LuaObjectPool, LuaSession,
  LuaSessionDiagnostics, LuaSessionError, LuaSessionKind, LuaSessionState, LuaSessionToken,
};

/// The lifecycle owner of one screensaver session independent of game-session state.
pub struct ScreensaverService {
  controller: LuaSessionController,
}

impl ScreensaverService {
  session_operations!();

  /// Create a screensaver service with its initial state.
  pub fn new() -> Self {
    Self {
      controller: LuaSessionController::new(LuaSessionKind::Screensaver),
    }
  }

  /// Start the screensaver state addressed by this operation.
  ///
  /// # Arguments
  ///
  /// * `session` - The Lua session receiving the operation.
  /// * `package` - The validated package snapshot.
  /// * `log_session` - The log session.
  pub fn start(
    &mut self,
    session: LuaSession,
    package: PackageId,
    log_session: Option<LogSessionId>,
  ) -> Option<LogSessionId> {
    self.controller.start(session, package, log_session)
  }

  /// Stop the screensaver state addressed by this operation.
  pub fn stop(&mut self) -> Option<LogSessionId> {
    self.controller.stop()
  }

  /// Report whether this screensaver service is faulted.
  pub fn is_faulted(&self) -> bool {
    self
      .controller
      .session
      .as_ref()
      .is_some_and(|session| session.state() == LuaSessionState::Faulted)
  }
}

impl Default for ScreensaverService {
  fn default() -> Self {
    Self::new()
  }
}

#[cfg(test)]
mod tests {
  use std::path::PathBuf;

  use super::*;
  use crate::{LuaPolicy, LuaSessionSpec};
  use tg_core_package_id::{PackageSource, PackageType};

  #[test]
  fn checked_in_screensaver_runs_and_releases_its_object_pool() {
    let entry_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
      .join("../../..")
      .join("tests/packages/screensaver/layer_waves/scripts/main.lua");
    let load = || {
      LuaSession::load(
        LuaSessionSpec {
          package_id: "test_layer_waves".to_string(),
          session_kind: LuaSessionKind::Screensaver,
          entry_path: entry_path.clone(),
          fixed_delta: Duration::from_secs_f64(1.0 / 60.0),
          base_size: Size {
            width: 100,
            height: 30,
          },
          continue_data: None,
          best_data: None,
          save_game_enabled: false,
          save_best_enabled: false,
        },
        LuaPolicy::default(),
      )
      .expect("test screensaver should load")
    };

    let mut service = ScreensaverService::new();
    let package = PackageId::new(
      PackageSource::Official,
      PackageType::Screensaver,
      "test_layer_waves",
    )
    .unwrap();
    service.start(load(), package.clone(), None);
    let first = service.session_token().unwrap();
    assert!(service.is_active());
    assert!(service.has_objects());
    assert_eq!(service.advance(Duration::from_millis(20)).unwrap(), 1);
    service.render().unwrap();
    assert!(!service.take_draw_commands().is_empty());

    service.stop();
    assert!(!service.is_active());
    assert!(!service.has_objects());
    assert!(service.session_token().is_none());

    service.start(load(), package, None);
    assert_eq!(
      service.session_token().unwrap().generation,
      first.generation + 1
    );
    assert_eq!(service.advance(Duration::from_millis(16)).unwrap(), 0);
    assert_eq!(service.advance(Duration::from_millis(1)).unwrap(), 1);
    service.stop();
  }
}
