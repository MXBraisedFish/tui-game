//! Shared lifecycle and frame execution for Lua sessions.

use std::time::Duration;

use tg_core_package_id::PackageId;
use tg_service_layout::Size;
use tg_service_log::LogSessionId;

use super::{
  LuaDrawCommand, LuaEventDelivery, LuaHostCommand, LuaObjectPool, LuaSession,
  LuaSessionDiagnostics, LuaSessionError, LuaSessionKind, LuaSessionToken,
};

const MAX_REAL_DELTA: Duration = Duration::from_millis(250);
const MAX_FIXED_UPDATES_PER_FRAME: usize = 8;

/// The active Lua runtime and its fixed-step update state.
pub(crate) struct LuaSessionController {
  pub(super) session: Option<LuaSession>,
  kind: LuaSessionKind,
  package: Option<PackageId>,
  accumulator: Duration,
  generation: u64,
  log_session: Option<LogSessionId>,
}

impl LuaSessionController {
  pub(super) fn new(kind: LuaSessionKind) -> Self {
    Self {
      session: None,
      kind,
      package: None,
      accumulator: Duration::ZERO,
      generation: 0,
      log_session: None,
    }
  }

  pub(super) fn start(
    &mut self,
    session: LuaSession,
    package: PackageId,
    log_session: Option<LogSessionId>,
  ) -> Option<LogSessionId> {
    let previous_log = self.stop();
    self.generation = self.generation.wrapping_add(1).max(1);
    self.package = Some(package);
    self.session = Some(session);
    self.log_session = log_session;
    previous_log
  }

  pub(super) fn take_frame_stats(&self) -> Option<crate::LuaFrameStats> {
    self.session.as_ref().map(LuaSession::take_frame_stats)
  }

  pub(super) fn stop(&mut self) -> Option<LogSessionId> {
    if let Some(mut session) = self.session.take() {
      session.stop();
    }
    self.package = None;
    self.accumulator = Duration::ZERO;
    self.log_session.take()
  }

  pub(super) fn log_session(&self) -> Option<LogSessionId> {
    self.log_session
  }

  pub(super) fn is_active(&self) -> bool {
    self.session.is_some()
  }

  pub(super) fn package_id(&self) -> Option<&str> {
    self.package.as_ref().map(|package| package.mod_id.as_str())
  }

  pub(super) fn package(&self) -> Option<&PackageId> {
    self.package.as_ref()
  }

  pub(super) fn session_token(&self) -> Option<LuaSessionToken> {
    self.session.as_ref().map(|_| LuaSessionToken {
      kind: self.kind,
      generation: self.generation,
    })
  }

  pub(super) fn diagnostics(&self) -> Option<LuaSessionDiagnostics> {
    self.session.as_ref().map(|session| LuaSessionDiagnostics {
      entry_path: session.entry_path().to_path_buf(),
      stats: session.last_stats(),
      memory_bytes: session.memory_used(),
    })
  }

  pub(super) fn set_base_size(&mut self, size: Size) {
    if let Some(session) = self.session.as_mut() {
      session.set_base_size(size);
    }
  }

  pub(super) fn has_objects(&self) -> bool {
    self.session.as_ref().is_some_and(LuaSession::has_objects)
  }

  pub(super) fn with_objects<R>(&self, operation: impl FnOnce(&LuaObjectPool) -> R) -> Option<R> {
    self.session.as_ref()?.with_objects(operation)
  }

  pub(super) fn with_objects_mut<R>(
    &self,
    operation: impl FnOnce(&mut LuaObjectPool) -> R,
  ) -> Option<R> {
    self.session.as_ref()?.with_objects_mut(operation)
  }

  pub(super) fn dispatch_event(
    &mut self,
    delivery: &LuaEventDelivery,
  ) -> Result<(), LuaSessionError> {
    let Some(session) = self.session.as_mut() else {
      return Ok(());
    };
    session.dispatch_event(delivery)
  }

  pub(super) fn advance(&mut self, real_delta: Duration) -> Result<usize, LuaSessionError> {
    let Some(session) = self.session.as_mut() else {
      return Ok(0);
    };
    let real_delta = real_delta.min(MAX_REAL_DELTA);
    let fixed_delta = Duration::from_secs_f64(1.0 / 60.0);
    self.accumulator = self.accumulator.saturating_add(real_delta);

    let mut updates = 0;
    while self.accumulator >= fixed_delta && updates < MAX_FIXED_UPDATES_PER_FRAME {
      session.update()?;
      self.accumulator = self.accumulator.saturating_sub(fixed_delta);
      updates += 1;
    }
    if updates == MAX_FIXED_UPDATES_PER_FRAME && self.accumulator >= fixed_delta {
      self.accumulator =
        Duration::from_secs_f64(self.accumulator.as_secs_f64() % fixed_delta.as_secs_f64());
    }
    Ok(updates)
  }

  pub(super) fn time_until_update(&self) -> Option<Duration> {
    let fixed_delta = Duration::from_secs_f64(1.0 / 60.0);
    self
      .session
      .as_ref()
      .map(|_| fixed_delta.saturating_sub(self.accumulator))
  }

  pub(super) fn update_frame(&mut self, elapsed: Duration) -> Result<(), LuaSessionError> {
    let fixed_delta = Duration::from_secs_f64(1.0 / 60.0);
    let alpha = self.accumulator.as_secs_f64() / fixed_delta.as_secs_f64();
    self
      .session
      .as_mut()
      .map_or(Ok(()), |session| session.update_frame(elapsed, alpha))
  }

  pub(super) fn set_player_fps_limit(&self, limit: Option<u16>) {
    if let Some(session) = &self.session {
      session.set_player_fps_limit(limit);
    }
  }

  pub(super) fn effective_fps_limit(&self) -> Option<u16> {
    self
      .session
      .as_ref()
      .and_then(LuaSession::effective_fps_limit)
  }

  pub(super) fn record_presented_frame(&self, now: std::time::Instant) {
    if let Some(session) = &self.session {
      session.record_presented_frame(now);
    }
  }

  pub(super) fn reset_frame_samples(&self) {
    if let Some(session) = &self.session {
      session.reset_frame_samples();
    }
  }

  pub(super) fn render(&mut self) -> Result<(), LuaSessionError> {
    let Some(session) = self.session.as_mut() else {
      return Ok(());
    };
    session.render()
  }

  pub(super) fn replay_draw_commands(
    &mut self,
    render: &mut tg_service_render::RenderService,
    canvas: &mut tg_service_canvas::CanvasService,
  ) -> Result<(), LuaSessionError> {
    self.session.as_mut().map_or(Ok(()), |session| {
      session.replay_draw_commands(render, canvas)
    })
  }

  pub(super) fn take_host_commands(&mut self) -> Vec<LuaHostCommand> {
    self
      .session
      .as_mut()
      .map(LuaSession::take_host_commands)
      .unwrap_or_default()
  }

  pub(super) fn take_draw_commands(&mut self) -> Vec<LuaDrawCommand> {
    self
      .session
      .as_mut()
      .map(LuaSession::take_draw_commands)
      .unwrap_or_default()
  }
}

// Keep the public operations of each product facade in sync without exposing the controller.
macro_rules! session_operations {
  () => {
    /// Collect samples before delivering the next frame.
    pub fn take_frame_stats(&self) -> Option<crate::LuaFrameStats> {
      self.controller.take_frame_stats()
    }

    /// Return the current log session.
    pub fn log_session(&self) -> Option<LogSessionId> {
      self.controller.log_session()
    }

    /// Report whether this service owns a Lua session.
    pub fn is_active(&self) -> bool {
      self.controller.is_active()
    }

    /// Return the current package id.
    pub fn package_id(&self) -> Option<&str> {
      self.controller.package_id()
    }

    /// Return the current package.
    pub fn package(&self) -> Option<&PackageId> {
      self.controller.package()
    }

    /// Return the current session token.
    pub fn session_token(&self) -> Option<LuaSessionToken> {
      self.controller.session_token()
    }

    /// Return the current diagnostics.
    pub fn diagnostics(&self) -> Option<LuaSessionDiagnostics> {
      self.controller.diagnostics()
    }

    /// Update the base dimensions exposed to subsequent script drawing callbacks.
    pub fn set_base_size(&mut self, size: Size) {
      self.controller.set_base_size(size)
    }

    /// Report whether the session owns a host object pool.
    pub fn has_objects(&self) -> bool {
      self.controller.has_objects()
    }

    /// Read the session-owned object pool through the supplied callback when it exists.
    pub fn with_objects<R>(&self, operation: impl FnOnce(&LuaObjectPool) -> R) -> Option<R> {
      self.controller.with_objects(operation)
    }

    /// Mutate the session-owned object pool through the supplied callback when it exists.
    pub fn with_objects_mut<R>(
      &self,
      operation: impl FnOnce(&mut LuaObjectPool) -> R,
    ) -> Option<R> {
      self.controller.with_objects_mut(operation)
    }

    /// Deliver one owned event to its callback or HandleEvent under the session budget.
    ///
    /// # Errors
    ///
    /// Return a session error for invalid session state, callback failures, invalid script data, or
    /// execution/memory budget exhaustion.
    pub fn dispatch_event(&mut self, delivery: &LuaEventDelivery) -> Result<(), LuaSessionError> {
      self.controller.dispatch_event(delivery)
    }

    /// Execute fixed 60 Hz updates, returning the fixed-update count.
    ///
    /// # Errors
    ///
    /// Return a session error for invalid session state, callback failures, invalid script data, or
    /// execution/memory budget exhaustion.
    pub fn advance(&mut self, real_delta: Duration) -> Result<usize, LuaSessionError> {
      self.controller.advance(real_delta)
    }

    /// Return how soon the next fixed update will be due for this session.
    pub fn time_until_update(&self) -> Option<Duration> {
      self.controller.time_until_update()
    }

    /// Run the frame update immediately before rendering, using an independent presentation delta.
    ///
    /// # Errors
    ///
    /// Propagate frame callback failures and exceeded execution budgets.
    pub fn update_frame(&mut self, elapsed: Duration) -> Result<(), LuaSessionError> {
      self.controller.update_frame(elapsed)
    }

    /// Update the player frame limit available to the active session.
    pub fn set_player_fps_limit(&self, limit: Option<u16>) {
      self.controller.set_player_fps_limit(limit)
    }

    /// Return the current effective frame rate limit.
    pub fn effective_fps_limit(&self) -> Option<u16> {
      self.controller.effective_fps_limit()
    }

    /// Record one finished presentation for this owner.
    pub fn record_presented_frame(&self, now: std::time::Instant) {
      self.controller.record_presented_frame(now)
    }

    /// Start frame measurements again when the visual owner changes.
    pub fn reset_frame_samples(&self) {
      self.controller.reset_frame_samples()
    }

    /// Invoke the script Render callback and collect bounded draw commands for the frame.
    ///
    /// # Errors
    ///
    /// Return a session error for invalid session state, callback failures, invalid script data, or
    /// execution/memory budget exhaustion.
    pub fn render(&mut self) -> Result<(), LuaSessionError> {
      self.controller.render()
    }

    /// Replay the session's prepared drawing frame and budgeted character shaders.
    ///
    /// # Errors
    ///
    /// Propagate drawing, shader validation, or execution-budget failures from the session.
    pub fn replay_draw_commands(
      &mut self,
      render: &mut tg_service_render::RenderService,
      canvas: &mut tg_service_canvas::CanvasService,
    ) -> Result<(), LuaSessionError> {
      self.controller.replay_draw_commands(render, canvas)
    }

    /// Drain host commands produced by the session callbacks.
    pub fn take_host_commands(&mut self) -> Vec<LuaHostCommand> {
      self.controller.take_host_commands()
    }

    /// Drain the structured drawing commands produced for the current frame.
    pub fn take_draw_commands(&mut self) -> Vec<LuaDrawCommand> {
      self.controller.take_draw_commands()
    }
  };
}

pub(super) use session_operations;
