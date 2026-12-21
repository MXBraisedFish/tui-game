//! Active Lua session ownership and frame scheduling.

use std::time::{Duration, Instant};

use crate::host_engine::core::{
  FrameScheduler, HostFault, HostFaultDomain, PackageId, catch_host_fault,
};
use crate::host_engine::services::{
  AnimationClock, AnimationService, CanvasService, GameService, GameStartOptions, LogSessionId,
  LuaObjectPool, RenderService, ScreensaverService, Size, TimeService,
};
use tg_service_lua::{
  LuaEventBroker, LuaEventDelivery, LuaHostCommand, LuaSession, LuaSessionDiagnostics,
  LuaSessionError, LuaSessionKind, LuaSessionToken,
};

enum Session {
  Game(GameService),
  Screensaver(ScreensaverService),
}

// The two service types expose the same frame operations and retain their own product APIs.
macro_rules! with_session {
  ($session:expr, $owner:ident => $operation:expr) => {
    match $session {
      Session::Game($owner) => $operation,
      Session::Screensaver($owner) => $operation,
    }
  };
}

struct ActiveSession {
  token: LuaSessionToken,
  service: Session,
  clock: FrameScheduler,
}

/// The live Lua runtimes and their independent presentation clocks.
#[derive(Default)]
pub struct LuaSessionManager {
  active: Vec<ActiveSession>,
  generation: u64,
}

impl LuaSessionManager {
  fn session(&self, kind: LuaSessionKind) -> Option<&ActiveSession> {
    self.active.iter().find(|entry| entry.token.kind == kind)
  }

  fn session_mut(&mut self, kind: LuaSessionKind) -> Option<&mut ActiveSession> {
    self
      .active
      .iter_mut()
      .find(|entry| entry.token.kind == kind)
  }

  pub(super) fn game(&self) -> Option<&GameService> {
    match &self.session(LuaSessionKind::Game)?.service {
      Session::Game(game) => Some(game),
      Session::Screensaver(_) => None,
    }
  }

  pub(super) fn game_mut(&mut self) -> Option<&mut GameService> {
    match &mut self.session_mut(LuaSessionKind::Game)?.service {
      Session::Game(game) => Some(game),
      Session::Screensaver(_) => None,
    }
  }

  pub(super) fn token(&self, kind: LuaSessionKind) -> Option<LuaSessionToken> {
    self.session(kind).map(|entry| entry.token)
  }

  pub(super) fn is_active(&self, kind: LuaSessionKind) -> bool {
    self.session(kind).is_some()
  }

  pub(super) fn tokens(&self) -> impl Iterator<Item = LuaSessionToken> + '_ {
    self.active.iter().map(|entry| entry.token)
  }

  /// Start a game and return the outgoing game's log session, if any.
  ///
  /// # Arguments
  ///
  /// * `session` - The loaded Lua game runtime.
  /// * `package` - The identity of the game package.
  /// * `options` - The package's game settings.
  /// * `log` - The log session to route output to.
  pub(super) fn start_game(
    &mut self,
    session: LuaSession,
    package: PackageId,
    options: GameStartOptions,
    log: Option<LogSessionId>,
  ) -> Option<LogSessionId> {
    let mut game = GameService::new();
    game.start(session, package, options, log);
    self.start(LuaSessionKind::Game, Session::Game(game))
  }

  /// Start a screensaver and return the outgoing screensaver's log session, if any.
  ///
  /// # Arguments
  ///
  /// * `session` - The loaded Lua screensaver runtime.
  /// * `package` - The identity of the screensaver package.
  /// * `log` - The log session to route output to.
  pub(super) fn start_screensaver(
    &mut self,
    session: LuaSession,
    package: PackageId,
    log: Option<LogSessionId>,
  ) -> Option<LogSessionId> {
    let mut saver = ScreensaverService::new();
    saver.start(session, package, log);
    self.start(LuaSessionKind::Screensaver, Session::Screensaver(saver))
  }

  fn start(&mut self, kind: LuaSessionKind, service: Session) -> Option<LogSessionId> {
    let previous = self.stop(kind);
    // A token must outlive its entry's identity so queued work cannot reach replacements.
    self.generation = self.generation.wrapping_add(1).max(1);
    let entry = ActiveSession {
      token: LuaSessionToken {
        kind,
        generation: self.generation,
      },
      service,
      clock: FrameScheduler::default(),
    };
    match kind {
      LuaSessionKind::Game => self.active.insert(0, entry),
      LuaSessionKind::Screensaver => self.active.push(entry),
    }
    previous
  }

  pub(super) fn stop(&mut self, kind: LuaSessionKind) -> Option<LogSessionId> {
    let index = self
      .active
      .iter()
      .position(|entry| entry.token.kind == kind)?;
    let log = with_session!(&mut self.active[index].service, owner => owner.stop());
    self.active.remove(index);
    log
  }

  /// Stop all sessions independently and return their log IDs and any cleanup faults.
  pub(crate) fn stop_all_sessions(&mut self) -> (Vec<LogSessionId>, Vec<HostFault>) {
    let mut logs = Vec::new();
    let mut faults = Vec::new();
    // Release the screensaver before the game it may cover.
    while let Some(mut entry) = self.active.pop() {
      logs.extend(with_session!(&entry.service, owner => owner.log_session()));
      if let Err(fault) = catch_host_fault(HostFaultDomain::Shutdown, move || {
        with_session!(&mut entry.service, owner => owner.stop());
      }) {
        faults.push(fault);
      }
    }
    (logs, faults)
  }

  pub(super) fn synchronize_events(&self, router: &mut LuaEventBroker) {
    router.synchronize_sessions(
      self.token(LuaSessionKind::Game),
      self.token(LuaSessionKind::Screensaver),
    );
  }

  pub(super) fn set_player_fps_limit(&self, limit: Option<u16>) {
    for entry in &self.active {
      with_session!(&entry.service, owner => owner.set_player_fps_limit(limit));
    }
  }

  pub(super) fn advance_objects(
    &self,
    time: &TimeService,
    animation: &AnimationService,
    delta: Duration,
  ) {
    for entry in &self.active {
      with_session!(&entry.service, owner => owner.with_objects_mut(|objects| {
        objects.begin_frame();
        time.update(&mut objects.runtime_mut().time, delta);
        animation.update(&mut objects.runtime_mut().animation, AnimationClock::Ui, delta);
        animation.update(&mut objects.runtime_mut().animation, AnimationClock::Game, delta);
      }));
    }
  }

  pub(super) fn next_fixed_update(&self, host_tick: Instant) -> Option<Instant> {
    self
      .active
      .iter()
      .filter_map(|entry| {
        with_session!(&entry.service, owner => owner.time_until_update())
          .map(|wait| host_tick + wait)
      })
      .min()
  }

  pub(super) fn next_frame_deadline(&self) -> Option<Instant> {
    self
      .active
      .iter()
      .filter_map(|entry| {
        entry
          .clock
          .deadline(with_session!(&entry.service, owner => owner.effective_fps_limit()))
      })
      .min()
  }

  /// Run a due frame and return its result for the current owner of the token.
  ///
  /// Return no result while waiting for the next frame or after the owner is replaced.
  ///
  /// # Errors
  ///
  /// Return the session error if its frame callback fails or exceeds its budget.
  pub(super) fn advance_frame(
    &mut self,
    token: LuaSessionToken,
    now: Instant,
  ) -> Option<Result<(), LuaSessionError>> {
    let entry = self
      .session_mut(token.kind)
      .filter(|entry| entry.token == token)?;
    let limit = with_session!(&entry.service, owner => owner.effective_fps_limit());
    if entry
      .clock
      .deadline(limit)
      .is_some_and(|deadline| now < deadline)
    {
      return None;
    }
    let delta = entry.clock.begin(now, limit);
    Some(with_session!(&mut entry.service, owner => owner.update_frame(delta)))
  }

  pub(super) fn reset_frame_samples(&self) {
    for entry in &self.active {
      with_session!(&entry.service, owner => owner.reset_frame_samples());
    }
  }

  pub(super) fn finish_frame_samples(&self) {
    for entry in &self.active {
      // Taking the samples clears the per-frame counters inside the Lua session.
      with_session!(&entry.service, owner => owner.take_frame_stats());
    }
  }

  pub(super) fn package_id(&self, kind: LuaSessionKind) -> Option<&str> {
    let entry = self.session(kind)?;
    with_session!(& entry.service, owner => owner.package_id())
  }

  pub(super) fn package(&self, kind: LuaSessionKind) -> Option<&PackageId> {
    let entry = self.session(kind)?;
    with_session!(& entry.service, owner => owner.package())
  }

  pub(super) fn diagnostics(&self, kind: LuaSessionKind) -> Option<LuaSessionDiagnostics> {
    let entry = self.session(kind)?;
    with_session!(& entry.service, owner => owner.diagnostics())
  }

  pub(super) fn log_session(&self, kind: LuaSessionKind) -> Option<LogSessionId> {
    let entry = self.session(kind)?;
    with_session!(& entry.service, owner => owner.log_session())
  }

  pub(super) fn effective_fps_limit(&self, kind: LuaSessionKind) -> Option<u16> {
    let entry = self.session(kind)?;
    with_session!(& entry.service, owner => owner.effective_fps_limit())
  }

  pub(super) fn has_objects(&self, kind: LuaSessionKind) -> bool {
    self
      .session(kind)
      .is_some_and(|entry| with_session!(&entry.service, owner => owner.has_objects()))
  }

  pub(super) fn with_objects_mut<R>(
    &self,
    kind: LuaSessionKind,
    operation: impl FnOnce(&mut LuaObjectPool) -> R,
  ) -> Option<R> {
    let entry = self.session(kind)?;
    with_session!(& entry.service, owner => owner.with_objects_mut(operation))
  }

  pub(super) fn set_base_size(&mut self, kind: LuaSessionKind, size: Size) {
    if let Some(entry) = self.session_mut(kind) {
      with_session!(&mut entry.service, owner => owner.set_base_size(size));
    }
  }

  /// Dispatch an event to the active session of the given kind.
  ///
  /// # Errors
  ///
  /// Return the session error for invalid state or event data, callback failure, or budget
  /// exhaustion.
  pub(super) fn dispatch_event(
    &mut self,
    kind: LuaSessionKind,
    delivery: &LuaEventDelivery,
  ) -> Result<(), LuaSessionError> {
    self.session_mut(kind).map_or(
      Ok(()),
      |entry| with_session!(&mut entry.service, owner => owner.dispatch_event(delivery)),
    )
  }

  /// Advance the session by a fixed-step simulation delta and return the number of updates.
  ///
  /// # Errors
  ///
  /// Return the session error if an update fails or exceeds its budget.
  pub(super) fn advance_fixed(
    &mut self,
    kind: LuaSessionKind,
    delta: Duration,
  ) -> Result<usize, LuaSessionError> {
    self.session_mut(kind).map_or(
      Ok(0),
      |entry| with_session!(&mut entry.service, owner => owner.advance(delta)),
    )
  }

  /// Prepare the session's draw commands.
  ///
  /// # Errors
  ///
  /// Return the session error if rendering fails or exceeds its budget.
  pub(super) fn render(&mut self, kind: LuaSessionKind) -> Result<(), LuaSessionError> {
    self.session_mut(kind).map_or(
      Ok(()),
      |entry| with_session!(&mut entry.service, owner => owner.render()),
    )
  }

  /// Replay a session's prepared drawing frame into the host canvas.
  ///
  /// # Arguments
  ///
  /// * `kind` - The active session kind.
  /// * `render` - The renderer that replays the commands.
  /// * `canvas` - The destination canvas.
  ///
  /// # Errors
  ///
  /// Return the session error for invalid draw data, shader failure, or budget exhaustion.
  pub(super) fn replay_draw_commands(
    &mut self,
    kind: LuaSessionKind,
    render: &mut RenderService,
    canvas: &mut CanvasService,
  ) -> Result<(), LuaSessionError> {
    let Some(entry) = self.session_mut(kind) else {
      return Ok(());
    };
    with_session!(&mut entry.service, owner => owner.replay_draw_commands(render, canvas))
  }

  pub(super) fn take_host_commands(&mut self, kind: LuaSessionKind) -> Vec<LuaHostCommand> {
    self
      .session_mut(kind)
      .map(|entry| with_session!(&mut entry.service, owner => owner.take_host_commands()))
      .unwrap_or_default()
  }

  pub(super) fn discard_draw_commands(&mut self, kind: LuaSessionKind) {
    if let Some(entry) = self.session_mut(kind) {
      with_session!(&mut entry.service, owner => owner.take_draw_commands());
    }
  }

  pub(super) fn record_presented_frame(&self, kind: LuaSessionKind, now: Instant) {
    if let Some(entry) = self.session(kind) {
      with_session!(& entry.service, owner => owner.record_presented_frame(now));
    }
  }
}
