//! Game-session lifecycle, frame callbacks, host commands, and optional save support.

use std::time::Duration;

use serde_json::Value as JsonValue;

use tg_core_package_id::{PackageId, PackageSource};
use tg_service_layout::Size;
use tg_service_log::LogSessionId;

use super::controller::{LuaSessionController, session_operations};
use super::{
  LuaDrawCommand, LuaEventDelivery, LuaExecutionStats, LuaHostCommand, LuaObjectPool, LuaSession,
  LuaSessionError, LuaSessionKind, LuaSessionState, LuaSessionToken,
};

/// The Lua session diagnostics representation used by this module.
///
/// # Fields
///
/// * `entry_path` - The filesystem path for entry.
/// * `stats` - The stats.
/// * `memory_bytes` - The memory measured in bytes.
#[derive(Clone, Debug)]
pub struct LuaSessionDiagnostics {
  /// The filesystem path for entry.
  pub entry_path: std::path::PathBuf,
  /// The stats.
  pub stats: LuaExecutionStats,
  /// The memory measured in bytes.
  pub memory_bytes: usize,
}

/// The loading, active, stopped, or faulted state of the game session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameSessionState {
  /// The operation is inactive.
  Inactive,
  /// The operation is running.
  Running,
  /// The operation is faulted.
  Faulted,
}

/// Initial save data, dimensions, capabilities, and bindings supplied when starting a game.
///
/// # Fields
///
/// * `target_fps` - The requested frame rate, or no explicit limit.
/// * `min_size` - The min size.
/// * `save_game_enabled` - The save game enabled.
/// * `save_best_enabled` - The save best enabled.
#[derive(Clone, Copy, Debug)]
pub struct GameStartOptions {
  /// The requested frame rate, or no explicit limit.
  pub target_fps: Option<u32>,
  /// The min size.
  pub min_size: Size,
  /// The save game enabled.
  pub save_game_enabled: bool,
  /// The save best enabled.
  pub save_best_enabled: bool,
}

/// The lifecycle owner of one active game session and its save results.
pub struct GameService {
  controller: LuaSessionController,
  target_fps: Option<u32>,
  min_size: Size,
  save_game_enabled: bool,
  save_best_enabled: bool,
}

impl GameService {
  session_operations!();

  /// Create a game service with its initial state.
  pub fn new() -> Self {
    Self {
      controller: LuaSessionController::new(LuaSessionKind::Game),
      target_fps: None,
      min_size: Size::default(),
      save_game_enabled: false,
      save_best_enabled: false,
    }
  }

  /// Start the game state addressed by this operation.
  ///
  /// # Arguments
  ///
  /// * `session` - The Lua session receiving the operation.
  /// * `package` - The validated package snapshot.
  /// * `options` - The validated options for the operation.
  /// * `log_session` - The log session.
  pub fn start(
    &mut self,
    session: LuaSession,
    package: PackageId,
    options: GameStartOptions,
    log_session: Option<LogSessionId>,
  ) -> Option<LogSessionId> {
    let previous_log = self.controller.start(session, package, log_session);
    self.target_fps = options.target_fps;
    self.min_size = options.min_size;
    self.save_game_enabled = options.save_game_enabled;
    self.save_best_enabled = options.save_best_enabled;
    previous_log
  }

  /// Stop the game state addressed by this operation.
  pub fn stop(&mut self) -> Option<LogSessionId> {
    let log = self.controller.stop();
    self.target_fps = None;
    self.min_size = Size::default();
    self.save_game_enabled = false;
    self.save_best_enabled = false;
    log
  }

  /// Return the state for the addressed object.
  pub fn state(&self) -> GameSessionState {
    match self.controller.session.as_ref().map(LuaSession::state) {
      Some(LuaSessionState::Running) => GameSessionState::Running,
      Some(LuaSessionState::Faulted) => GameSessionState::Faulted,
      _ => GameSessionState::Inactive,
    }
  }

  /// Return the current package source.
  pub fn package_source(&self) -> Option<&PackageSource> {
    self.controller.package().map(|package| &package.source)
  }

  /// Return the package's requested frame-rate limit, if one was declared.
  pub fn target_fps(&self) -> Option<u32> {
    self.target_fps
  }

  /// Return the terminal dimensions required by the package.
  pub fn min_size(&self) -> Size {
    self.min_size
  }

  /// Return the active input subscription generation, or `None` when input is rejected.
  pub fn input_generation(&self, data: &crate::LuaEventData) -> Option<u64> {
    self
      .controller
      .session
      .as_ref()
      .and_then(|session| session.input_generation(data))
  }

  /// Report the current game's input-method preference, defaulting to a restriction.
  pub fn input_method_locked(&self) -> bool {
    self
      .controller
      .session
      .as_ref()
      .is_none_or(LuaSession::input_method_locked)
  }

  /// Close live game input and collect releases before an ownership boundary.
  pub fn close_input(&mut self, actions: bool, keys: bool) -> Vec<crate::LuaEventData> {
    self
      .controller
      .session
      .as_mut()
      .map_or_else(Vec::new, |session| session.close_input(actions, keys))
  }

  /// Forget game input on terminal focus loss or overlay takeover under its session policy.
  pub fn focus_lost_input(&mut self) -> Vec<crate::LuaEventData> {
    self
      .controller
      .session
      .as_mut()
      .map_or_else(Vec::new, LuaSession::focus_lost_input)
  }

  /// Drain closing releases created by a script subscription change.
  pub fn take_input_releases(&mut self) -> Vec<crate::LuaEventData> {
    self
      .controller
      .session
      .as_mut()
      .map_or_else(Vec::new, LuaSession::take_input_releases)
  }

  /// Publish the same action snapshots used by input routing and the Lua key hint queries.
  ///
  /// # Arguments
  ///
  /// * `effective` - Currently installed bindings for all declared actions.
  /// * `defaults` - Original bindings declared by the package.
  /// * `provenance` - Explicit player values and package locks.
  pub fn replace_keyboard_bindings(
    &self,
    effective: std::collections::HashMap<String, Vec<Vec<String>>>,
    defaults: std::collections::HashMap<String, Vec<Vec<String>>>,
    provenance: crate::LuaKeyboardProvenance,
  ) {
    if let Some(session) = &self.controller.session {
      session.replace_keyboard_bindings(effective, defaults, provenance);
    }
  }

  /// Invoke the game-save callback and return its validated serializable result.
  ///
  /// # Errors
  ///
  /// Return a session error for a failing save callback or a result that violates the supported
  /// save-data contract.
  pub fn save_game(&mut self) -> Result<Option<JsonValue>, LuaSessionError> {
    if !self.save_game_enabled {
      return Ok(None);
    }
    self
      .controller
      .session
      .as_mut()
      .map_or(Ok(None), LuaSession::save_game)
  }

  /// Invoke the best-score callback and return its validated score result.
  ///
  /// # Errors
  ///
  /// Return a session error for a failing score callback or a score that violates the supported
  /// result contract.
  pub fn save_best(&mut self) -> Result<Option<JsonValue>, LuaSessionError> {
    if !self.save_best_enabled {
      return Ok(None);
    }
    self
      .controller
      .session
      .as_mut()
      .map_or(Ok(None), LuaSession::save_best)
  }
}

impl Default for GameService {
  fn default() -> Self {
    Self::new()
  }
}

#[cfg(test)]
mod tests {
  use std::fs;
  use std::sync::atomic::{AtomicU64, Ordering};

  use super::*;
  use tg_core_package_id::{PackageSource, PackageType};

  fn test_package_id() -> PackageId {
    PackageId::new(PackageSource::Mod, PackageType::Game, "test_game").unwrap()
  }
  use crate::{LuaPolicy, LuaSessionKind, LuaSessionSpec};

  static TEST_ID: AtomicU64 = AtomicU64::new(1);

  fn test_session() -> LuaSession {
    let directory = std::env::temp_dir().join(format!(
      "tui_game_service_{}_{}",
      std::process::id(),
      TEST_ID.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&directory).unwrap();
    let entry_path = directory.join("main.lua");
    fs::write(
      &entry_path,
      r#"
        local updates = 0
        local frames = 0
        function Init(ctx) end
        function HandleEvent(event) end
        function Update(dt) updates = updates + 1 end
        function UpdateFrame(dt, alpha) frames = frames + 1 end
        function Render() end
        function SaveGame() return { updates = updates, frames = frames } end
      "#,
    )
    .unwrap();
    LuaSession::load(
      LuaSessionSpec {
        package_id: "test_game_service".to_string(),
        session_kind: LuaSessionKind::Game,
        entry_path,
        fixed_delta: Duration::from_secs_f64(1.0 / 60.0),
        base_size: Size {
          width: 80,
          height: 24,
        },
        continue_data: None,
        best_data: None,
        save_game_enabled: true,
        save_best_enabled: false,
      },
      LuaPolicy::default(),
    )
    .unwrap()
  }

  #[test]
  fn inactive_service_ignores_updates() {
    let mut service = GameService::new();
    assert_eq!(service.advance(Duration::from_secs(1)).unwrap(), 0);
    assert_eq!(service.state(), GameSessionState::Inactive);
  }

  #[test]
  fn package_target_fps_remains_optional_for_the_host_scheduler() {
    let mut service = GameService::new();
    service.start(
      test_session(),
      test_package_id(),
      GameStartOptions {
        target_fps: None,
        min_size: Size {
          width: 40,
          height: 12,
        },
        save_game_enabled: false,
        save_best_enabled: false,
      },
      None,
    );

    assert_eq!(service.target_fps(), None);
    service.stop();
    assert_eq!(service.target_fps(), None);
  }

  #[test]
  fn fixed_update_clamps_delta_and_catches_up_at_most_eight_times() {
    let mut service = GameService::new();
    service.start(
      test_session(),
      test_package_id(),
      GameStartOptions {
        target_fps: Some(120),
        min_size: Size {
          width: 40,
          height: 12,
        },
        save_game_enabled: true,
        save_best_enabled: false,
      },
      None,
    );

    assert_eq!(service.advance(Duration::from_secs(2)).unwrap(), 8);
    assert_eq!(
      service
        .advance(Duration::from_secs_f64(1.0 / 60.0))
        .unwrap(),
      1
    );
    let save = service.save_game().unwrap().unwrap();
    assert_eq!(save["updates"], 9);
    assert_eq!(save["frames"], 0);
    service.update_frame(Duration::from_secs(1)).unwrap();
    assert_eq!(service.save_game().unwrap().unwrap()["frames"], 1);
    service.stop();
  }

  #[test]
  fn each_started_session_receives_a_new_generation() {
    let mut service = GameService::new();
    assert!(!service.has_objects());
    service.start(
      test_session(),
      test_package_id(),
      GameStartOptions {
        target_fps: Some(60),
        min_size: Size {
          width: 40,
          height: 12,
        },
        save_game_enabled: true,
        save_best_enabled: false,
      },
      None,
    );
    let first = service.session_token().unwrap();
    assert!(service.has_objects());
    assert_eq!(service.advance(Duration::from_millis(15)).unwrap(), 0);
    service.stop();
    assert!(service.session_token().is_none());
    assert!(!service.has_objects());

    service.start(
      test_session(),
      test_package_id(),
      GameStartOptions {
        target_fps: Some(60),
        min_size: Size {
          width: 40,
          height: 12,
        },
        save_game_enabled: true,
        save_best_enabled: false,
      },
      None,
    );
    let second = service.session_token().unwrap();
    assert_eq!(first.kind, LuaSessionKind::Game);
    assert_eq!(second.kind, LuaSessionKind::Game);
    assert_eq!(second.generation, first.generation + 1);
    assert_eq!(service.advance(Duration::from_millis(16)).unwrap(), 0);
    assert_eq!(service.advance(Duration::from_millis(1)).unwrap(), 1);
  }
}
