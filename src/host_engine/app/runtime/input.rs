//! Frame input routing, key-binding capture guards, and input-method policy.

use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct InputModeScope {
  overlay: Option<OverlayKind>,
  ui_path: Vec<UiNodeKind>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct InputModePolicy {
  pub action_map_dispatch: bool,
  pub raw_key_capture: bool,
}

impl InputModePolicy {
  pub(super) fn normal() -> Self {
    Self {
      action_map_dispatch: true,
      raw_key_capture: false,
    }
  }

  pub(super) fn clear_warning() -> Self {
    Self {
      action_map_dispatch: false,
      raw_key_capture: true,
    }
  }
}

pub(super) fn sync_input_method_policy(world: &RuntimeWorld, services: &mut EngineServices) {
  let unrestricted_game = world.state.is_game_mode()
    && world.state.current_overlay_kind().is_none()
    && !world
      .lua_sessions
      .game()
      .is_none_or(|game| game.input_method_locked());
  let policy = input_method_policy(
    &services.input,
    services.text_input.is_active(),
    unrestricted_game,
  );
  let _ = services.input_method.borrow_mut().set_policy(policy);
}

pub(super) fn input_method_policy(
  input: &crate::host_engine::services::InputService,
  text_input_active: bool,
  unrestricted_game: bool,
) -> ImPolicy {
  if !input.has_confirmed_focus() || text_input_active || unrestricted_game {
    ImPolicy::Free
  } else {
    ImPolicy::ForceAscii
  }
}

pub(super) fn cursor_when_terminal_focused(
  cursor: Option<(u16, u16)>,
  terminal_focused: bool,
) -> Option<(u16, u16)> {
  if terminal_focused { cursor } else { None }
}

pub(super) fn cancel_interrupted_capture(
  services: &mut EngineServices,
  world: &RuntimeWorld,
  sessions: &mut HostSessionHost,
  rescanned: bool,
) {
  let interrupted = rescanned
    || world.state.current_overlay_kind().is_some()
    || !services.input.is_focused()
    || services
      .input
      .notifications()
      .iter()
      .any(|event| matches!(event, InputNotification::Focus { gained: false }));
  let page = world.state.current_ui_kind();
  let global = (interrupted || page != Some(UiNodeKind::GlobalKeyBindings))
    && sessions
      .global_key_bindings
      .as_mut()
      .is_some_and(GlobalKeyBindingsUi::cancel_capture);
  let game = (interrupted || page != Some(UiNodeKind::GameKeyBindings))
    && sessions
      .game_key_bindings
      .as_mut()
      .is_some_and(GameKeyBindingsUi::cancel_capture);
  if global || game {
    services.input.take_raw_key_events();
    services.input.clear();
    apply_input_mode_policy(services, input_mode_policy(world));
    services.layers.request_render();
  }
}

pub(super) fn restore_input_modes_if_scope_changed(
  services: &mut EngineServices,
  world: &RuntimeWorld,
  previous: &mut Option<InputModeScope>,
) {
  let current = InputModeScope {
    overlay: world.state.current_overlay_kind(),
    ui_path: world.state.current_ui_path_kinds(),
  };
  if previous.as_ref() == Some(&current) {
    return;
  }
  apply_input_mode_policy(services, input_mode_policy(world));
  *previous = Some(current);
}

pub(super) fn input_mode_policy(world: &RuntimeWorld) -> InputModePolicy {
  match world.state.current_overlay_kind() {
    Some(OverlayKind::ClearWarning) => InputModePolicy::clear_warning(),
    _ => InputModePolicy::normal(),
  }
}

pub(super) fn apply_input_mode_policy(services: &mut EngineServices, policy: InputModePolicy) {
  if policy.action_map_dispatch {
    let _ = services.input.enable_action_map_dispatch();
  } else {
    let _ = services.input.disable_action_map_dispatch();
  }

  if policy.raw_key_capture {
    let _ = services.input.enable_raw_key_capture();
  } else {
    let _ = services.input.disable_raw_key_capture();
  }
}

pub(super) fn route_frame_input(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  sessions: &mut HostSessionHost,
) {
  let frame = sessions.frame;
  for event in services.input.drain_system_event_observations(128) {
    let data = match event {
      SystemEvent::Focus(_) => None,
      SystemEvent::Resize(event) => Some(LuaEventData::Resize {
        width: event.width,
        height: event.height,
      }),
      SystemEvent::Mouse(_) | SystemEvent::TerminalKey(_) => None,
    };
    if let Some(data) = data
      && let Err(error) = sessions.lua_events.push_system(frame, data)
    {
      log_lua_enqueue_error(services, error);
    }
  }

  // Snapshot input ownership before executing host behavior; callbacks run after host routing.
  let accepts_game_keyboard = services.input.has_confirmed_focus()
    && world.state.is_game_mode()
    && world.state.current_overlay_kind().is_none()
    && !services.text_input.is_active();
  let notifications = services.input.notifications().to_vec();
  for notification in notifications.iter().cloned() {
    let data = match notification {
      InputNotification::TerminalKey(_) => None,
      InputNotification::Text { text } => Some(LuaEventData::Input { text }),
      InputNotification::Key { key, state } => Some(LuaEventData::Key {
        key: crate::host_engine::services::key_token(key),
        state: LuaActionState::from(state),
      }),
      InputNotification::Action { system: true, .. } => None,
      InputNotification::Action {
        event,
        system: false,
      } => Some(LuaEventData::Action {
        action: event.action,
        state: LuaActionState::from(event.state),
      }),
      InputNotification::Focus { gained } => {
        if !gained {
          world
            .lua_sessions
            .with_objects_mut(LuaSessionKind::Game, |objects| {
              services.hit_area.deactivate(objects.ui_mut())
            });
          let releases = world
            .lua_sessions
            .game_mut()
            .map_or_else(Vec::new, |game| game.focus_lost_input());
          queue_game_input_releases(services, world, &mut sessions.lua_events, frame, releases);
          sessions
            .lua_events
            .clear_pending_interactive(LuaSessionKind::Game);
        }
        if let Err(error) = sessions
          .lua_events
          .push_system(frame, LuaEventData::Focus { gained })
        {
          log_lua_enqueue_error(services, error);
        }
        None
      }
    };
    if accepts_game_keyboard
      && let Some(data) = data
      && let Some(token) = world.lua_sessions.token(LuaSessionKind::Game)
      && let Some(generation) = world
        .lua_sessions
        .game()
        .and_then(|game| game.input_generation(&data))
    {
      let route = LuaEventRoute::Input { generation };
      if let Err(error) = sessions.lua_events.push_owned(token, frame, data, route) {
        log_lua_enqueue_error(services, error);
      }
    }
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::CopyMode) {
    load_copy_mode_action_map(services);
  }
  if world.state.current_overlay_kind().is_none() {
    let capture_finished = match world.state.current_ui_kind() {
      Some(UiNodeKind::GlobalKeyBindings) => sessions
        .global_key_bindings
        .as_mut()
        .filter(|ui| ui.is_capturing())
        .map(|ui| ui.handle_raw_key_events(&mut services.input, world.clock.delta_time())),
      Some(UiNodeKind::GameKeyBindings) => sessions
        .game_key_bindings
        .as_mut()
        .filter(|ui| ui.is_capturing())
        .map(|ui| ui.handle_raw_key_events(&mut services.input, world.clock.delta_time())),
      _ => None,
    };
    if let Some(finished) = capture_finished {
      if finished {
        services.layers.request_render();
        let _ = services.input.disable_raw_key_capture();
      }
      // Binding capture owns raw key events and must not trigger host shortcuts or page actions.
      services.input.clear();
      let _ = services.input.drain_system_events();
      return;
    }
    if matches!(
      world.state.current_ui_kind(),
      Some(UiNodeKind::GlobalKeyBindings | UiNodeKind::GameKeyBindings)
    ) {
      let _ = services.input.take_raw_key_events();
    }
  }

  let host_actions = services.input.collect_action_events();
  let owner = (
    world.state.current_ui_kind(),
    world.state.current_overlay_kind(),
  );
  let mut ordinary_input_valid = true;
  for batch in host_action_batches(services.input.notifications()) {
    let chord_flags = HostChordFlags::new(&batch);
    for event in batch {
      let events = std::slice::from_ref(&event);
      if event.action == HOST_KEY_COPY_MODE && event.state == KeyState::Pressed {
        toggle_copy_mode_session(services, world, sessions);
      }
      if chord_flags.allows(&event.action) {
        let _ = handle_host_chord_input(
          services,
          world,
          sessions.display_settings.as_mut(),
          &mut sessions.pending_screensaver_hotkey,
          &mut sessions.pending_toolbar_hotkey,
          events,
        );
      }
      let _ = handle_host_key_action(&event.action, event.state, world);
      if world.state.is_shutdown() {
        services.input.clear();
        sessions
          .lua_events
          .clear_pending_interactive(LuaSessionKind::Game);
        return;
      }
      if owner
        != (
          world.state.current_ui_kind(),
          world.state.current_overlay_kind(),
        )
      {
        // Host matches remain valid; the old page/game must not receive the rest of this batch.
        ordinary_input_valid = false;
        services.input.clear();
      }
    }
  }

  sessions.sync_sessions(world, services);
  if !ordinary_input_valid {
    return;
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::WindowSizeWarning) {
    let screensaver_was_active = world.lua_sessions.is_active(LuaSessionKind::Screensaver);
    let game_was_active = world.lua_sessions.is_active(LuaSessionKind::Game);
    load_window_size_action_map(services);
    services.input.dispatch_action_events(&mut services.log);
    route_input_events(services, world, sessions);
    if screensaver_was_active
      && world
        .state
        .runtime()
        .is_none_or(|runtime| runtime.overlays().get(OverlayKind::Screensaver).is_none())
    {
      if let Some(id) = world.lua_sessions.stop(LuaSessionKind::Screensaver) {
        services.log.close_session(id);
      }
      synchronize_lua_event_sessions(services, world, &mut sessions.lua_events);
    }
    if game_was_active && world.state.is_host_mode() {
      if let Some(id) = world.lua_sessions.stop(LuaSessionKind::Game) {
        services.log.close_session(id);
      }
      synchronize_lua_event_sessions(services, world, &mut sessions.lua_events);
    }
  } else if world.state.current_overlay_kind() == Some(OverlayKind::GameWarning) {
    load_game_warning_action_map(services);
    services.input.dispatch_action_events(&mut services.log);
    while let Some(event) = services.input.next_action_event() {
      if sessions
        .game_warning
        .as_mut()
        .and_then(|ui| ui.handle_event(&UiEvent::Action(event)))
        == Some(GameWarningCommand::Back)
      {
        return_from_game_warning(services, world, &mut sessions.lua_events);
        break;
      }
    }
    services.input.clear();
    let _ = services.input.drain_system_events();
  } else if world.state.current_overlay_kind() == Some(OverlayKind::ClearWarning) {
    services.input.dispatch_action_events(&mut services.log);
    route_input_events(services, world, sessions);
  } else if world.state.current_overlay_kind() == Some(OverlayKind::CoverContinue) {
    load_cover_continue_action_map(services);
    services.input.dispatch_action_events(&mut services.log);
    route_input_events(services, world, sessions);
  } else if world.state.current_overlay_kind() == Some(OverlayKind::ExportSettings) {
    if services.text_input.is_active() {
      // Suspend action dispatch while editing so Enter does not interrupt IME composition.
      services
        .input
        .dispatch_system_action_events(&mut services.log);
      while let Some(event) = services.input.next_action_event() {
        let _ = handle_host_key_action(event.action.as_str(), event.state, world);
      }
      route_export_settings_text_input_events(services, world, sessions);
    } else {
      load_export_settings_action_map(services);
      services.input.dispatch_action_events(&mut services.log);
      route_export_settings_overlay_events(services, world, sessions);
    }
  } else if world.state.current_overlay_kind() == Some(OverlayKind::CopyMode) {
    if let Some(copy_mode_ui) = sessions.copy_mode.as_mut()
      && let Some(command) = copy_mode_ui.handle_input(
        &mut services.input,
        &services.layout,
        &services.i18n,
        &host_actions,
      )
    {
      match command {
        CopyModeCommand::Exit => finish_copy_mode(services, world, copy_mode_ui),
        CopyModeCommand::Copy | CopyModeCommand::CopyRichText => {
          if let Some((frame, rect)) = copy_mode_ui.current_selection() {
            let text = if command == CopyModeCommand::Copy {
              CopyModeService::plain_text(frame, rect)
            } else {
              CopyModeService::rich_text(frame, rect)
            };
            let copied = services.clipboard.borrow_mut().write_text(&text);
            if !copied {
              services.log.warn_operation_failed(
                LogSource::Storage,
                "copy_selection",
                "clipboard",
                "clipboard rejected the text",
              );
            }
            services.popup.enqueue(PopupSpec::from(PopupRequest {
              text: services.i18n.get_runtime_text(
                "copy_mode",
                if copied {
                  "copy_mode.copied"
                } else {
                  "copy_mode.copy_failed"
                },
              ),
              color: if copied {
                TextColor::Rgb {
                  r: 110,
                  g: 218,
                  b: 140,
                }
              } else {
                TextColor::Rgb {
                  r: 255,
                  g: 120,
                  b: 105,
                }
              },
              duration: Duration::from_secs(2),
              dismiss_on: vec![PopupDismissEvent::UiInput],
              replaceable: true,
              persistent: false,
            }));
          }
        }
      }
    }
  } else if world.state.current_overlay_kind() == Some(OverlayKind::Screensaver) {
    services
      .input
      .dispatch_system_action_events(&mut services.log);
    while let Some(event) = services.input.next_action_event() {
      let _ = handle_host_key_action(event.action.as_str(), event.state, world);
    }
    let _ = services.input.drain_system_events();
    services.input.clear();
  } else if matches!(
    world.state.current_overlay_kind(),
    Some(OverlayKind::LanguageLoading | OverlayKind::ExportLoading)
  ) {
    services
      .input
      .dispatch_system_action_events(&mut services.log);
    while let Some(event) = services.input.next_action_event() {
      let _ = handle_host_key_action(event.action.as_str(), event.state, world);
    }
    services.input.clear();
    let _ = services.input.drain_system_events();
  } else if world.state.is_game_mode() {
    if accepts_game_keyboard && world.state.current_overlay_kind().is_none() {
      world
        .lua_sessions
        .with_objects_mut(LuaSessionKind::Game, |objects| {
          for notification in &notifications {
            match notification {
              InputNotification::Text { text } => objects.route_input_text(text),
              InputNotification::TerminalKey(key) => {
                objects.route_input_key(&mut services.clipboard.borrow_mut(), *key)
              }
              _ => {}
            }
          }
        });
      if let Some(token) = world.lua_sessions.token(LuaSessionKind::Game) {
        let events = world
          .lua_sessions
          .with_objects_mut(LuaSessionKind::Game, |objects| objects.take_widget_events())
          .unwrap_or_default();
        for data in events {
          if let Err(error) =
            sessions
              .lua_events
              .push_owned(token, frame, data, LuaEventRoute::HandleEvent)
          {
            log_lua_enqueue_error(services, error);
          }
        }
      }
    }
    let allow_mouse = services.input.is_focused() && world.state.current_overlay_kind().is_none();
    for event in services.input.drain_system_events() {
      if let SystemEvent::Mouse(mouse) = event
        && allow_mouse
        && let Some(token) = world.lua_sessions.token(LuaSessionKind::Game)
      {
        let events = world
          .lua_sessions
          .with_objects_mut(LuaSessionKind::Game, |objects| {
            let mut events = objects.route_widget_mouse(&services.layers, mouse);
            events.extend(objects.route_canvas_mouse(&services.layers, mouse));
            events
          })
          .unwrap_or_default();
        for data in events {
          let route = if matches!(data, LuaEventData::Mouse { .. }) {
            let Some(generation) = world
              .lua_sessions
              .game()
              .and_then(|game| game.input_generation(&data))
            else {
              continue;
            };
            LuaEventRoute::Input { generation }
          } else {
            LuaEventRoute::HandleEvent
          };
          if let Err(error) = sessions.lua_events.push_owned(token, frame, data, route) {
            log_lua_enqueue_error(services, error);
          }
        }
      }
    }
  } else if services.text_input.is_active() {
    services
      .input
      .dispatch_system_action_events(&mut services.log);
    while let Some(event) = services.input.next_action_event() {
      let _ = handle_host_key_action(event.action.as_str(), event.state, world);
    }
    route_text_input_events(services, world, sessions);
  } else {
    load_current_action_map(services, world);
    services.input.dispatch_action_events(&mut services.log);
    route_input_events(services, world, sessions);
  }

  sessions.sync_sessions(world, services);
}
