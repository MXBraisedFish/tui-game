//! Lua game and screensaver session scheduling, event delivery, host commands, and fault isolation.

use super::*;

pub(super) fn queue_game_input_releases(
  services: &mut EngineServices,
  router: &mut LuaEventBroker,
  frame: u64,
  releases: Vec<LuaEventData>,
) {
  if let Some(token) = services.game.session_token() {
    for data in releases {
      if let Err(error) = router.push_owned(token, frame, data, LuaEventRoute::InputRelease) {
        log_lua_enqueue_error(services, error);
      }
    }
  }
}

pub(super) fn dispatch_lua_events(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  router: &mut LuaEventBroker,
) {
  for token in router.take_overflowed_sessions() {
    handle_lua_queue_overflow(services, world, token);
  }
  synchronize_lua_event_sessions(services, router);

  // Snapshot receivers and batches before callbacks. Closing input releases are the only
  // callback-generated deliveries allowed in this frame, within its existing event budget.
  let game_owner = services.game.session_token();
  let screensaver_owner = services.screensaver.session_token();
  let game_deliveries = router.drain_frame(LuaSessionKind::Game);
  let screensaver_deliveries = router.drain_frame(LuaSessionKind::Screensaver);
  for (kind, owner, deliveries) in [
    (LuaSessionKind::Game, game_owner, game_deliveries),
    (
      LuaSessionKind::Screensaver,
      screensaver_owner,
      screensaver_deliveries,
    ),
  ] {
    let mut deliveries = std::collections::VecDeque::from(deliveries);
    let mut delivered_count = 0;
    let started = Instant::now();
    let allowance = router.event_allowance(kind, started);
    loop {
      if world.state.is_shutdown() || world.is_stopped() || owner != session_owner(services, kind) {
        break;
      }
      if delivered_count >= allowance
        || delivered_count > 0 && started.elapsed() >= Duration::from_millis(4)
      {
        router.requeue_front(kind, deliveries.into_iter());
        break;
      }
      let releases = router.take_input_releases(kind);
      for release in releases.into_iter().rev() {
        deliveries.push_front(release);
      }
      let Some(mut delivery) = deliveries.pop_front() else {
        break;
      };
      delivered_count += 1;
      router.charge_event(kind);
      if let LuaEventData::Resize { width, height } = &delivery.event.data {
        let physical = crate::host_engine::services::Size {
          width: *width,
          height: *height,
        };
        let size = lua_session_base_size_for_physical(services, kind, physical);
        replace_lua_resize_size(&mut delivery.event.data, size);
        match kind {
          LuaSessionKind::Game => services.game.set_base_size(size),
          LuaSessionKind::Screensaver => services.screensaver.set_base_size(size),
        }
      }
      let result = match kind {
        LuaSessionKind::Game => services.game.dispatch_event(&delivery),
        LuaSessionKind::Screensaver => services.screensaver.dispatch_event(&delivery),
      };
      if let Err(error) = result {
        handle_lua_fault(services, world, error);
        break;
      }
      match apply_lua_host_commands(kind, services, world, router) {
        LuaEventFlow::Continue => {}
        LuaEventFlow::Skip => {
          deliveries = defer_script_actions(router, kind, deliveries);
        }
        LuaEventFlow::Clear => {
          deliveries.retain(|delivery| {
            !matches!(
              delivery.event.data,
              LuaEventData::Action {
                state: LuaActionState::Pressed | LuaActionState::Held,
                ..
              }
            ) || delivery.route == LuaEventRoute::InputRelease
          });
          router.clear_pending_actions(kind);
        }
      }
    }
  }
  synchronize_lua_event_sessions(services, router);
}

// Keep complete action lifetimes together when a script postpones ordinary input.
pub(super) fn defer_script_actions(
  router: &mut LuaEventBroker,
  kind: LuaSessionKind,
  deliveries: std::collections::VecDeque<tg_service_lua::LuaEventDelivery>,
) -> std::collections::VecDeque<tg_service_lua::LuaEventDelivery> {
  let (deferred, remaining): (Vec<_>, Vec<_>) = deliveries.into_iter().partition(|delivery| {
    matches!(delivery.event.data, LuaEventData::Action { .. })
      && delivery.route != LuaEventRoute::InputRelease
  });
  router.requeue_front(kind, deferred);
  remaining.into()
}

pub(super) fn synchronize_lua_event_sessions(
  services: &mut EngineServices,
  router: &mut LuaEventBroker,
) {
  router.synchronize_sessions(
    services.game.session_token(),
    services.screensaver.session_token(),
  );
  services
    .async_runtime
    .cancel_tasks(router.take_orphaned_tasks());
}

pub(super) fn update_lua_object_pool(
  objects: &mut crate::host_engine::services::LuaObjectPool,
  time: &crate::host_engine::services::TimeService,
  animation: &crate::host_engine::services::AnimationService,
  frame_delta: Duration,
) {
  objects.begin_frame();
  time.update(&mut objects.runtime_mut().time, frame_delta);
  animation.update(
    &mut objects.runtime_mut().animation,
    crate::host_engine::services::AnimationClock::Ui,
    frame_delta,
  );
  animation.update(
    &mut objects.runtime_mut().animation,
    crate::host_engine::services::AnimationClock::Game,
    frame_delta,
  );
}

pub(super) fn queue_lua_object_events(
  services: &mut EngineServices,
  router: &mut LuaEventBroker,
  frame: u64,
) {
  router.set_current_frame(frame);
  for kind in [LuaSessionKind::Game, LuaSessionKind::Screensaver] {
    let (token, events) = match kind {
      LuaSessionKind::Game => (
        services.game.session_token(),
        services.game.with_objects_mut(|objects| {
          let mut events = objects.take_timer_events();
          events.extend(objects.take_widget_events());
          events
        }),
      ),
      LuaSessionKind::Screensaver => (
        services.screensaver.session_token(),
        services.screensaver.with_objects_mut(|objects| {
          let mut events = objects.take_timer_events();
          events.extend(objects.take_widget_events());
          events
        }),
      ),
    };
    let Some(token) = token else {
      continue;
    };
    for event in events.unwrap_or_default() {
      if kind == LuaSessionKind::Screensaver
        && matches!(
          event,
          tg_service_lua::LuaEventData::ScrollBox(_) | tg_service_lua::LuaEventData::Markdown(_)
        )
      {
        continue;
      }
      if let Err(error) = router.push_owned(token, frame, event, LuaEventRoute::HandleEvent) {
        log_lua_enqueue_error(services, error);
      }
    }
  }
}

pub(super) fn handle_lua_queue_overflow(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  token: LuaSessionToken,
) {
  if session_owner(services, token.kind) != Some(token) {
    return;
  }
  let package_id = match token.kind {
    LuaSessionKind::Game => services.game.package_id(),
    LuaSessionKind::Screensaver => services.screensaver.package_id(),
  }
  .unwrap_or("<stale-session>")
  .to_string();
  handle_lua_fault(
    services,
    world,
    LuaSessionError {
      package_id,
      session_kind: token.kind,
      stage: LuaErrorStage::EventQueue,
      callback: None,
      message: "pending event queue exceeded 1024 events".to_string(),
      diagnostic_commands: Vec::new(),
    },
  );
}

pub(super) fn log_lua_enqueue_error(services: &mut EngineServices, error: LuaEnqueueError) {
  if !matches!(error, LuaEnqueueError::QueueOverflow(_)) {
    services.log.warn_operation_failed(
      LogSource::Lua,
      "queue_lua_event",
      "session_event_queue",
      format!("{error:?}"),
    );
  }
}

pub(super) fn queue_lua_overlay_transitions(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  router: &mut LuaEventBroker,
  frame: u64,
) {
  for transition in world.state.take_overlay_transitions() {
    if matches!(
      transition,
      OverlayStackTransition::ScreensaverCovered | OverlayStackTransition::ScreensaverUncovered
    ) {
      let started = transition == OverlayStackTransition::ScreensaverCovered;
      if let Some(token) = services.screensaver.session_token()
        && let Err(error) = router.push_owned(
          token,
          frame,
          LuaEventData::Overlay { started },
          LuaEventRoute::HandleEvent,
        )
      {
        log_lua_enqueue_error(services, error);
      }
      continue;
    }
    let started = matches!(transition, OverlayStackTransition::Started);
    if started {
      services
        .game
        .with_objects_mut(|objects| services.hit_area.deactivate(objects.ui_mut()));
      let releases = services.game.focus_lost_input();
      queue_game_input_releases(services, router, frame, releases);
      // Discard undelivered script input when an overlay acquires interaction ownership.
      router.clear_pending_interactive(LuaSessionKind::Game);
    }
    if let Err(error) = router.push_system(frame, LuaEventData::Overlay { started }) {
      log_lua_enqueue_error(services, error);
    }
  }
}

pub(super) fn update_lua_sessions(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  router: &mut LuaEventBroker,
  frame_delta: Duration,
) {
  let game_size = lua_session_base_size(services, LuaSessionKind::Game);
  let screensaver_size = lua_session_base_size(services, LuaSessionKind::Screensaver);
  services.game.set_base_size(game_size);
  services.screensaver.set_base_size(screensaver_size);

  if services.game.is_active()
    && let Err(error) = services.game.advance(frame_delta)
  {
    handle_lua_fault(services, world, error);
  }
  let _ = apply_lua_host_commands(LuaSessionKind::Game, services, world, router);
  if world.is_stopped() || world.state.is_shutdown() {
    return;
  }
  if services.screensaver.is_active()
    && let Err(error) = services.screensaver.advance(frame_delta)
  {
    handle_lua_fault(services, world, error);
  }
  let _ = apply_lua_host_commands(LuaSessionKind::Screensaver, services, world, router);
}

pub(super) fn visible_script(
  services: &EngineServices,
  world: &RuntimeWorld,
) -> Option<tg_service_lua::LuaSessionToken> {
  match world.state.current_overlay_kind() {
    Some(OverlayKind::Screensaver) => services.screensaver.session_token(),
    None if world.state.current_ui_kind().is_none() => services.game.session_token(),
    _ => None,
  }
}

pub(super) fn player_fps_limit(services: &EngineServices) -> Option<u16> {
  services
    .storage
    .display_settings_profile()
    .game_list_fps
    .target_fps()
}

pub(super) fn presentation_limit(services: &EngineServices, world: &RuntimeWorld) -> Option<u16> {
  match visible_script(services, world).map(|token| token.kind) {
    Some(kind) => session_limit(services, kind),
    None => player_fps_limit(services),
  }
}

pub(super) fn wait_for_host_work(
  schedule: &FrameScheduler,
  limit: Option<u16>,
  next_update: Option<Instant>,
) {
  // The input and async queues have separate producers. Bound polling latency without
  // sleeping through a presentation deadline or spinning while on a capped display.
  const POLL_INTERVAL: Duration = Duration::from_millis(4);
  if let Some(deadline) = schedule.deadline(limit) {
    let deadline = next_update.map_or(deadline, |update| deadline.min(update));
    let wait = deadline
      .saturating_duration_since(Instant::now())
      .min(POLL_INTERVAL);
    if !wait.is_zero() {
      std::thread::sleep(wait);
    }
  } else {
    std::thread::yield_now();
  }
}

#[derive(Default)]
pub(super) struct SessionClocks {
  slots: [Option<(tg_service_lua::LuaSessionToken, FrameScheduler)>; 2],
}

pub(super) fn session_owner(
  services: &EngineServices,
  kind: LuaSessionKind,
) -> Option<tg_service_lua::LuaSessionToken> {
  match kind {
    LuaSessionKind::Game => services.game.session_token(),
    LuaSessionKind::Screensaver => services.screensaver.session_token(),
  }
}

impl SessionClocks {
  pub(super) fn advance(
    &mut self,
    services: &mut EngineServices,
    world: &mut RuntimeWorld,
    router: &mut LuaEventBroker,
    now: Instant,
  ) -> Option<Instant> {
    let mut wake: Option<Instant> = None;
    for (slot, kind) in self
      .slots
      .iter_mut()
      .zip([LuaSessionKind::Game, LuaSessionKind::Screensaver])
    {
      if world.state.is_shutdown() || world.is_stopped() {
        break;
      }
      let Some(token) = session_owner(services, kind) else {
        *slot = None;
        continue;
      };
      if slot
        .as_ref()
        .is_some_and(|(previous, _)| *previous != token)
      {
        *slot = None;
      }
      let (_, clock) = slot.get_or_insert_with(|| (token, FrameScheduler::default()));
      let limit = session_limit(services, kind);
      if clock.deadline(limit).is_none_or(|deadline| now >= deadline) {
        let delta = clock.begin(now, limit);
        let result = match kind {
          LuaSessionKind::Game => services.game.update_frame(delta),
          LuaSessionKind::Screensaver => services.screensaver.update_frame(delta),
        };
        if let Err(error) = result {
          handle_lua_fault(services, world, error);
          continue;
        }
        let _ = apply_lua_host_commands(kind, services, world, router);
      }
      if session_owner(services, kind) != Some(token) {
        continue;
      }
      if visible_script(services, world) != Some(token) {
        match kind {
          LuaSessionKind::Game => {
            services.game.take_draw_commands();
          }
          LuaSessionKind::Screensaver => {
            services.screensaver.take_draw_commands();
          }
        }
      }
      // Uncapped sessions run once per host turn without scheduling an extra wakeup.
      if let Some(deadline) = clock.deadline(session_limit(services, kind)) {
        wake = Some(wake.map_or(deadline, |old| old.min(deadline)));
      }
    }
    wake
  }
}

pub(super) fn session_limit(services: &EngineServices, kind: LuaSessionKind) -> Option<u16> {
  match kind {
    LuaSessionKind::Game => services.game.effective_fps_limit(),
    LuaSessionKind::Screensaver => services.screensaver.effective_fps_limit(),
  }
}

pub(super) fn render_lua_session(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  router: &mut LuaEventBroker,
  owner: Option<tg_service_lua::LuaSessionToken>,
) {
  let Some(kind) = owner.map(|token| token.kind) else {
    return;
  };
  let result = match kind {
    LuaSessionKind::Game => services.game.render(),
    LuaSessionKind::Screensaver => services.screensaver.render(),
  };
  if let Err(error) = result {
    handle_lua_fault(services, world, error);
    return;
  }
  let _ = apply_lua_host_commands(kind, services, world, router);
}

pub(super) fn lua_session_base_size(services: &EngineServices, kind: LuaSessionKind) -> Size {
  lua_session_base_size_for_physical(services, kind, services.layout.physical_size())
}

pub(super) fn lua_session_base_size_for_physical(
  services: &EngineServices,
  kind: LuaSessionKind,
  physical: Size,
) -> Size {
  match kind {
    LuaSessionKind::Game => host_viewport::developer_size(
      physical,
      services.storage.display_settings_profile().top_toolbar,
    ),
    LuaSessionKind::Screensaver => physical,
  }
}

pub(super) fn replace_lua_resize_size(data: &mut LuaEventData, size: Size) {
  if let LuaEventData::Resize { width, height } = data {
    *width = size.width;
    *height = size.height;
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LuaEventFlow {
  Continue,
  Skip,
  Clear,
}

pub(super) fn apply_lua_host_commands(
  kind: LuaSessionKind,
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  router: &mut LuaEventBroker,
) -> LuaEventFlow {
  let owner = session_owner(services, kind);
  let commands = take_lua_host_commands(kind, services);
  let mut flow = LuaEventFlow::Continue;
  for command in commands {
    if owner.is_none()
      || session_owner(services, kind) != owner
      || world.is_stopped()
      || world.state.is_shutdown()
    {
      break;
    }
    if apply_lua_diagnostic_host_command(services, kind, &command) {
      continue;
    }
    match command {
      LuaHostCommand::OpenLink {
        assets_root,
        target,
        copy,
      } => {
        let _ = tg_service_widget::open_link_target(
          &assets_root,
          &target,
          copy,
          &mut services.clipboard.borrow_mut(),
        );
      }
      LuaHostCommand::FileRequest {
        assets_root,
        reservation,
        request_id,
        task,
        operation,
        virtual_path,
      } => {
        let token = match kind {
          LuaSessionKind::Game => services.game.session_token(),
          LuaSessionKind::Screensaver => services.screensaver.session_token(),
        };
        let Some(token) = token else {
          continue;
        };
        let task = task.checked(assets_root, virtual_path.clone());
        let Some(reservation) = reservation else {
          continue;
        };
        let task_id = reservation.id();
        if let Err(error) = router.register_task(
          task_id,
          token,
          LuaTaskOperation::File {
            request_id,
            kind: operation,
            virtual_path,
          },
          LuaEventRoute::HandleEvent,
        ) {
          let failure = LuaEventData::Error(tg_service_lua::LuaAsyncErrorEvent {
            source: tg_service_lua::LuaAsyncErrorSource::File,
            request_id,
            code: tg_service_lua::LuaAsyncErrorCode::Internal,
            i18n_kind: None,
          });
          if let Err(e) = router.push_owned(
            token,
            router.current_frame(),
            failure,
            LuaEventRoute::HandleEvent,
          ) {
            log_lua_enqueue_error(services, e);
          }
          log_lua_session_message(
            services,
            kind,
            "warn",
            format!("Lua file request rejected: {error:?}"),
          );
        } else {
          services.async_runtime.submit_reserved(reservation, task);
        }
      }
      LuaHostCommand::I18nRequest {
        reservation,
        request_id,
        task,
        kind: event_kind,
        language_code,
        callback_language_code,
      } => {
        let token = match kind {
          LuaSessionKind::Game => services.game.session_token(),
          LuaSessionKind::Screensaver => services.screensaver.session_token(),
        };
        let Some(token) = token else {
          continue;
        };
        let Some(reservation) = reservation else {
          continue;
        };
        let task_id = reservation.id();
        if let Err(error) = router.register_task(
          task_id,
          token,
          LuaTaskOperation::I18n {
            request_id,
            kind: event_kind,
            language_code,
            callback_language_code,
          },
          LuaEventRoute::HandleEvent,
        ) {
          let failure = LuaEventData::Error(tg_service_lua::LuaAsyncErrorEvent {
            source: tg_service_lua::LuaAsyncErrorSource::I18n,
            request_id,
            code: tg_service_lua::LuaAsyncErrorCode::Internal,
            i18n_kind: Some(event_kind),
          });
          if let Err(e) = router.push_owned(
            token,
            router.current_frame(),
            failure,
            LuaEventRoute::HandleEvent,
          ) {
            log_lua_enqueue_error(services, e);
          }
          log_lua_session_message(
            services,
            kind,
            "warn",
            format!("Lua i18n request rejected: {error:?}"),
          );
        } else {
          services.async_runtime.submit_reserved(reservation, task);
        }
      }
      LuaHostCommand::ImageRequest {
        reservation,
        request_id,
        params,
      } => {
        let token = match kind {
          LuaSessionKind::Game => services.game.session_token(),
          LuaSessionKind::Screensaver => services.screensaver.session_token(),
        };
        let Some(token) = token else {
          continue;
        };
        let Some(reservation) = reservation else {
          continue;
        };
        let task_id = reservation.id();
        if let Err(error) = router.register_task(
          task_id,
          token,
          LuaTaskOperation::ImageConvert { request_id },
          LuaEventRoute::HandleEvent,
        ) {
          let failure = LuaEventData::Error(tg_service_lua::LuaAsyncErrorEvent {
            source: tg_service_lua::LuaAsyncErrorSource::Image,
            request_id,
            code: tg_service_lua::LuaAsyncErrorCode::Internal,
            i18n_kind: None,
          });
          if let Err(e) = router.push_owned(
            token,
            router.current_frame(),
            failure,
            LuaEventRoute::HandleEvent,
          ) {
            log_lua_enqueue_error(services, e);
          }
          log_lua_session_message(
            services,
            kind,
            "warn",
            format!("Lua image request rejected: {error:?}"),
          );
        } else {
          services
            .async_runtime
            .submit_reserved(reservation, services.image.conversion_job(params));
        }
      }
      LuaHostCommand::ExitGame if kind == LuaSessionKind::Game => {
        if let Some(id) = services.game.stop() {
          services.log.close_session(id);
        }
        let return_host = world
          .state
          .runtime()
          .and_then(|runtime| runtime.main_host().game())
          .map(|game| (*game.return_host).clone());
        if let (Some(runtime), Some(host)) = (world.state.runtime_mut(), return_host) {
          runtime.set_main_host(MainHostState::Host(host));
        }
        services.canvas.request_render();
        services.presenter.request_render();
      }
      LuaHostCommand::SaveGame if kind == LuaSessionKind::Game => {
        let identity = services.game.package().cloned();
        match services.game.save_game() {
          Ok(Some(value)) => {
            if let Some(package) = identity {
              services.important_write_failed |= services
                .storage
                .write_game_results(&package, Some(value), None, &mut services.log)
                .is_err();
            }
          }
          Ok(None) => {}
          Err(error) => {
            handle_lua_fault(services, world, error);
            return flow;
          }
        }
      }
      LuaHostCommand::SaveBest if kind == LuaSessionKind::Game => {
        let identity = services.game.package().cloned();
        match services.game.save_best() {
          Ok(Some(value)) => match crate::host_engine::services::BestGameSave::try_from(value) {
            Ok(best) => {
              if let Some(package) = identity {
                services.important_write_failed |= services
                  .storage
                  .write_game_results(&package, None, Some(best), &mut services.log)
                  .is_err();
              }
            }
            Err(error) => log_lua_session_message(services, LuaSessionKind::Game, "error", error),
          },
          Ok(None) => {}
          Err(error) => {
            handle_lua_fault(services, world, error);
            return flow;
          }
        }
      }
      LuaHostCommand::InputRejected { actions, keys } if kind == LuaSessionKind::Game => {
        if actions {
          router.clear_pending_actions(kind);
        }
        if keys {
          router.clear_pending_keys(kind);
        }
        let releases = services.game.take_input_releases();
        queue_game_input_releases(services, router, router.current_frame(), releases);
      }
      LuaHostCommand::SkipActions if kind == LuaSessionKind::Game => flow = LuaEventFlow::Skip,
      LuaHostCommand::ClearActions if kind == LuaSessionKind::Game => flow = LuaEventFlow::Clear,
      LuaHostCommand::Draw(_) => {}
      LuaHostCommand::Log { .. }
      | LuaHostCommand::Print { .. }
      | LuaHostCommand::Ignored { .. } => {}
      LuaHostCommand::ExitGame
      | LuaHostCommand::SaveGame
      | LuaHostCommand::SaveBest
      | LuaHostCommand::InputRejected { .. }
      | LuaHostCommand::SkipActions
      | LuaHostCommand::ClearActions => {}
    }
  }
  flow
}

fn take_lua_host_commands(
  kind: LuaSessionKind,
  services: &mut EngineServices,
) -> Vec<LuaHostCommand> {
  match kind {
    LuaSessionKind::Game => services.game.take_host_commands(),
    LuaSessionKind::Screensaver => services.screensaver.take_host_commands(),
  }
}

/// Translate a Lua diagnostic host command into the owning package/session log route.
///
/// # Arguments
///
/// * `services` - The application services supplied by the lifecycle phase.
/// * `kind` - The requested event, object, or path kind.
/// * `command` - The command.
fn apply_lua_diagnostic_host_command(
  services: &mut EngineServices,
  kind: LuaSessionKind,
  command: &LuaHostCommand,
) -> bool {
  match command {
    LuaHostCommand::Log { level, message } => {
      log_lua_session_message(services, kind, level, message.clone());
    }
    LuaHostCommand::Print {
      message,
      title,
      time,
      level,
      type_head,
    } => print_lua_session_message(
      services,
      kind,
      message.clone(),
      LogPrintOptions {
        time: *time,
        level: level.as_deref().and_then(lua_log_level),
        type_head: *type_head,
        title: title.clone(),
      },
    ),
    LuaHostCommand::Ignored { method, reason } => log_lua_session_message(
      services,
      kind,
      "debug",
      format!("{method} ignored: {reason}"),
    ),
    _ => return false,
  }
  true
}

/// Flush diagnostics collected during package startup to their host or package log destinations.
///
/// # Arguments
///
/// * `services` - The application services supplied by the lifecycle phase.
/// * `log_session` - The log session.
/// * `kind` - The requested event, object, or path kind.
/// * `commands` - The commands.
pub(super) fn flush_lua_startup_diagnostics(
  services: &mut EngineServices,
  log_session: Option<crate::host_engine::services::LogSessionId>,
  kind: LuaSessionKind,
  commands: &[LuaHostCommand],
) {
  let Some(id) = log_session else {
    return;
  };
  let print_source = match kind {
    LuaSessionKind::Game => LogSource::Game,
    LuaSessionKind::Screensaver => LogSource::Screensaver,
  };
  for command in commands {
    match command {
      LuaHostCommand::Log { level, message } => match level.as_str() {
        "error" => services.log.error_session(id, LogSource::Lua, message),
        "warn" => services.log.warn_session(id, LogSource::Lua, message),
        "debug" => services.log.debug_session(id, LogSource::Lua, message),
        _ => services.log.info_session(id, LogSource::Lua, message),
      },
      LuaHostCommand::Print {
        message,
        title,
        time,
        level,
        type_head,
      } => services.log.print_session(
        id,
        print_source,
        message,
        LogPrintOptions {
          time: *time,
          level: level.as_deref().and_then(lua_log_level),
          type_head: *type_head,
          title: title.clone(),
        },
      ),
      LuaHostCommand::Ignored { method, reason } => {
        services
          .log
          .debug_session(id, LogSource::Lua, format!("{method} ignored: {reason}"))
      }
      _ => {}
    }
  }
}

/// Flush retained Lua diagnostics after a session fault before releasing its ownership.
fn flush_lua_fault_diagnostics(services: &mut EngineServices, kind: LuaSessionKind) {
  for command in take_lua_host_commands(kind, services) {
    let _ = apply_lua_diagnostic_host_command(services, kind, &command);
  }
}

pub(super) fn handle_lua_fault(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  error: LuaSessionError,
) {
  flush_lua_fault_diagnostics(services, error.session_kind);
  let package = match error.session_kind {
    LuaSessionKind::Game => services.game.package(),
    LuaSessionKind::Screensaver => services.screensaver.package(),
  }
  .cloned();
  let diagnostics = match error.session_kind {
    LuaSessionKind::Game => services.game.diagnostics(),
    LuaSessionKind::Screensaver => services.screensaver.diagnostics(),
  };
  let message = format_lua_fault_message(&error, diagnostics.as_ref());
  log_lua_session_message(services, error.session_kind, "error", message);
  if let Some(package) = &package {
    services.log.error_message(
      LogSource::Runtime,
      HostLogMessage::new(
        "log_info.session.faulted",
        "{kind} session for {package} was isolated after a fault; see its package log.",
      )
      .param("kind", error.session_kind.as_str())
      .param("package", package.to_string()),
    );
  }
  if world.cli_session.as_ref().is_some_and(|session| {
    let current = match error.session_kind {
      LuaSessionKind::Game => services.game.session_token(),
      LuaSessionKind::Screensaver => services.screensaver.session_token(),
    };
    current == Some(session.token)
  }) {
    world.cli_error = Some(format!(
      "Package {} stopped after a Lua error. See its package log.",
      error.package_id
    ));
  }
  match error.session_kind {
    LuaSessionKind::Game => {
      if let Some(id) = services.game.stop() {
        services.log.close_session(id);
      }
      world.state.push_game_warning_overlay();
    }
    LuaSessionKind::Screensaver => {
      if let Some(id) = services.screensaver.stop() {
        services.log.close_session(id);
      }
      let _ = world
        .state
        .remove_overlay_kind(OverlayKind::WindowSizeWarning);
      let _ = world.state.remove_overlay_kind(OverlayKind::Screensaver);
    }
  }
  services.canvas.request_render();
  services.presenter.request_render();
}

pub(super) fn format_lua_fault_message(
  error: &LuaSessionError,
  diagnostics: Option<&LuaSessionDiagnostics>,
) -> String {
  diagnostics.map_or_else(
    || error.to_string(),
    |diagnostics| {
      format!(
        "{error}; entry={}; memory_bytes={}",
        diagnostics.entry_path.display(),
        diagnostics.memory_bytes,
      )
    },
  )
}

pub(super) fn update_game_warning(world: &RuntimeWorld, delta: Duration, elapsed: &mut Duration) {
  let visible = world
    .state
    .runtime()
    .is_some_and(|runtime| runtime.overlays().get(OverlayKind::GameWarning).is_some());
  if visible {
    *elapsed = elapsed.saturating_add(delta);
  } else {
    *elapsed = Duration::ZERO;
  }
}

pub(super) fn game_warning_seconds_left(elapsed: Duration) -> u8 {
  5_u8.saturating_sub(elapsed.as_secs().min(5) as u8)
}

pub(super) fn return_from_game_warning(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  lua_events: &mut LuaEventBroker,
) {
  let return_host = world
    .state
    .runtime()
    .and_then(|runtime| runtime.main_host().game())
    .map(|game| (*game.return_host).clone());
  if let Some(id) = services.screensaver.stop() {
    services.log.close_session(id);
  }
  let _ = world.state.remove_overlay_kind(OverlayKind::GameWarning);
  let _ = world
    .state
    .remove_overlay_kind(OverlayKind::WindowSizeWarning);
  let _ = world.state.remove_overlay_kind(OverlayKind::Screensaver);
  if let (Some(runtime), Some(host)) = (world.state.runtime_mut(), return_host) {
    runtime.set_main_host(MainHostState::Host(host));
  }
  synchronize_lua_event_sessions(services, lua_events);
  services.input.clear();
  services.canvas.request_render();
  services.presenter.request_render();
}

pub(super) fn log_lua_session_message(
  services: &mut EngineServices,
  kind: LuaSessionKind,
  level: &str,
  message: impl Into<String>,
) {
  let message = message.into();
  let id = match kind {
    LuaSessionKind::Game => services.game.log_session(),
    LuaSessionKind::Screensaver => services.screensaver.log_session(),
  };
  if let Some(id) = id {
    match level {
      "error" => services.log.error_session(id, LogSource::Lua, message),
      "warn" => services.log.warn_session(id, LogSource::Lua, message),
      "debug" => services.log.debug_session(id, LogSource::Lua, message),
      _ => services.log.info_session(id, LogSource::Lua, message),
    }
  } else if let Some(package) = match kind {
    LuaSessionKind::Game => services.game.package(),
    LuaSessionKind::Screensaver => services.screensaver.package(),
  }
  .cloned()
  {
    match level {
      "error" => services
        .log
        .error_package(&package, LogSource::Lua, message),
      "warn" => services.log.warn_package(&package, LogSource::Lua, message),
      "debug" => services
        .log
        .debug_package(&package, LogSource::Lua, message),
      _ => services.log.info_package(&package, LogSource::Lua, message),
    }
  } else {
    services.log.error_operation_failed(
      LogSource::Lua,
      "route_package_log",
      format!("{kind:?}"),
      message,
    );
  }
}

fn print_lua_session_message(
  services: &mut EngineServices,
  kind: LuaSessionKind,
  message: String,
  options: LogPrintOptions,
) {
  let id = match kind {
    LuaSessionKind::Game => services.game.log_session(),
    LuaSessionKind::Screensaver => services.screensaver.log_session(),
  };
  let source = match kind {
    LuaSessionKind::Game => LogSource::Game,
    LuaSessionKind::Screensaver => LogSource::Screensaver,
  };
  if let Some(id) = id {
    services.log.print_session(id, source, message, options);
    return;
  }
  if let Some(package) = match kind {
    LuaSessionKind::Game => services.game.package(),
    LuaSessionKind::Screensaver => services.screensaver.package(),
  }
  .cloned()
  {
    services
      .log
      .print_package(&package, source, message, options);
  } else {
    services.log.warn_operation_failed(
      LogSource::Lua,
      "route_package_print",
      format!("{kind:?}"),
      message,
    );
  }
}

fn lua_log_level(level: &str) -> Option<LogLevel> {
  match level {
    "trace" => Some(LogLevel::Trace),
    "debug" => Some(LogLevel::Debug),
    "info" => Some(LogLevel::Info),
    "warn" => Some(LogLevel::Warn),
    "error" => Some(LogLevel::Error),
    "fatal" => Some(LogLevel::Fatal),
    _ => None,
  }
}
