//! Global host hotkeys, chord disambiguation, screensaver rotation, and Copy Mode toggles.

use super::*;

const HOST_KEY_CHORD_WINDOW: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PendingHostHotkey {
  elapsed: Duration,
}

impl PendingHostHotkey {
  pub(super) fn new() -> Self {
    Self {
      elapsed: Duration::ZERO,
    }
  }

  pub(super) fn update(&mut self, dt: Duration) -> bool {
    self.elapsed = self.elapsed.saturating_add(dt);
    self.elapsed < HOST_KEY_CHORD_WINDOW
  }
}

/// The specific host commands captured by one physical key change.
pub(super) struct HostChordFlags {
  toolbar_switch: bool,
}

impl HostChordFlags {
  /// Capture the specific toolbar command before handling their base actions.
  pub(super) fn new(events: &[InputActionEvent]) -> Self {
    Self {
      toolbar_switch: has_pressed_action(events, HOST_KEY_TOP_TOOLBAR_SWITCH),
    }
  }

  /// Allow an action unless a specific command from the same key change replaces it.
  pub(super) fn allows(&self, action: &str) -> bool {
    match action {
      HOST_KEY_TOP_TOOLBAR => !self.toolbar_switch,
      _ => true,
    }
  }
}

pub(super) fn toggle_screensaver_session(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  sessions: &mut HostSessionHost,
) {
  sessions.ensure_overlay(OverlayKind::Screensaver, services);
  let random_id = sessions.screensaver_random;
  if let Some(ui) = sessions.screensaver_overlay.as_mut() {
    toggle_screensaver(services, world, ui, random_id, &mut sessions.lua_events);
  }
  sessions.sync_sessions(world, services);
}

pub(super) fn toggle_screensaver(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  screensaver_ui: &mut ScreensaverOverlayUi,
  random_id: RandomGeneratorId,
  lua_events: &mut LuaEventBroker,
) {
  let screensaver_active = world
    .state
    .runtime()
    .is_some_and(|runtime| runtime.overlays().get(OverlayKind::Screensaver).is_some());
  if screensaver_active {
    if let Some(id) = world.lua_sessions.stop(LuaSessionKind::Screensaver) {
      services.log.close_session(id);
    }
    synchronize_lua_event_sessions(services, world, lua_events);
    let _ = world
      .state
      .remove_overlay_kind(OverlayKind::WindowSizeWarning);
    let _ = world.state.remove_overlay_kind(OverlayKind::Screensaver);
    services.input.clear();
    return;
  }

  let Some(entry) = select_screensaver(services, random_id) else {
    services.input.clear();
    return;
  };
  start_screensaver_session(services, world, screensaver_ui, lua_events, entry, None);
}

pub(super) fn start_screensaver_session(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  screensaver_ui: &mut ScreensaverOverlayUi,
  lua_events: &mut LuaEventBroker,
  entry: PackageListEntry,
  manual_debug: Option<bool>,
) -> bool {
  let Some(package) = services.package.find_by_id(&entry.id) else {
    commands::log_package_start_error(
      services,
      &entry.id,
      "screensaver package was not found".to_string(),
    );
    services.input.clear();
    return false;
  };
  let entry_path = match services.package.validate_for_launch(&package) {
    Ok(path) => path,
    Err(error) => {
      commands::log_package_start_error(
        services,
        &package.id,
        format!("screensaver launch validation failed: {error}"),
      );
      services.input.clear();
      return false;
    }
  };
  let log_entry_path = entry_path.clone();
  let spec = crate::host_engine::services::LuaSessionSpec {
    package_id: package.mod_id.clone(),
    session_kind: LuaSessionKind::Screensaver,
    entry_path,
    fixed_delta: Duration::from_secs_f64(1.0 / 60.0),
    base_size: lua_session_base_size(services, LuaSessionKind::Screensaver),
    continue_data: None,
    best_data: None,
    save_game_enabled: false,
    save_best_enabled: false,
  };
  let api = crate::host_engine::services::LuaApiConfig {
    package_target_fps: package
      .screensaver
      .as_ref()
      .and_then(|config| config.target_fps)
      .map(|fps| fps as u16),
    player_fps_limit: services
      .storage
      .display_settings_profile()
      .game_list_fps
      .target_fps(),
    admission: Some(services.async_runtime.admission()),
    input_method: None,
    clipboard: None,
    debug_enabled: entry.debug || manual_debug.unwrap_or(false),
    key_actions: entry.key_actions.clone(),
    key_default_actions: entry.key_default_actions.clone(),
    keyboard: Default::default(),
    language_code: services.i18n.current_language_code().to_string(),
    missing_i18n_template: services
      .i18n
      .get_runtime_text("language_warning", "language_warning.missing"),
  };
  let session_log = services
    .log
    .open_session(
      crate::host_engine::services::LogSessionKind::Screensaver,
      &package.id,
    )
    .ok();
  let session = match services.lua.create_session_with_api(spec, api) {
    Ok(session) => session,
    Err(error) => {
      flush_lua_startup_diagnostics(
        services,
        session_log,
        LuaSessionKind::Screensaver,
        &error.diagnostic_commands,
      );
      let message = format!("{error}; entry={}", log_entry_path.display());
      if let Some(id) = session_log {
        services.log.error_session(id, LogSource::Lua, message);
        services.log.close_session(id);
      } else {
        commands::log_package_start_error(services, &package.id, message);
      }
      services.input.clear();
      return false;
    }
  };
  if let Some(previous) =
    world
      .lua_sessions
      .start_screensaver(session, package.id.clone(), session_log)
  {
    services.log.close_session(previous);
  }
  synchronize_lua_event_sessions(services, world, lua_events);
  let _ = world
    .state
    .remove_overlay_kind(OverlayKind::WindowSizeWarning);
  let mut display = services.storage.display_settings_profile().clone();
  if manual_debug.is_none() && display.screensaver_order == DisplayOrderMode::Order {
    display.screensaver_sequence_cursor = display.screensaver_sequence_cursor.wrapping_add(1);
    if services
      .storage
      .write_display_settings_profile(&display, &mut services.log)
      .is_err()
    {
      storage_notice(services, "save_failed");
    }
  }
  screensaver_ui.start(&entry);
  world
    .state
    .push_screensaver_overlay(entry.min_width, entry.min_height);
  services.input.clear();
  true
}

pub(super) fn handle_host_chord_input(
  services: &mut EngineServices,
  world: &RuntimeWorld,
  display_settings_ui: Option<&mut DisplaySettingsUi>,
  pending_screensaver: &mut Option<PendingHostHotkey>,
  pending_toolbar: &mut Option<PendingHostHotkey>,
  host_actions: &[InputActionEvent],
) -> bool {
  let screensaver_pressed = has_pressed_action(host_actions, HOST_KEY_SCREENSAVER);
  let toolbar_pressed = has_pressed_action(host_actions, HOST_KEY_TOP_TOOLBAR);
  let toolbar_switch_pressed = has_pressed_action(host_actions, HOST_KEY_TOP_TOOLBAR_SWITCH);

  if world.state.current_ui_kind() == Some(UiNodeKind::ToolbarCustom)
    && (toolbar_pressed || toolbar_switch_pressed)
  {
    *pending_toolbar = None;
    return true;
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::CopyMode) && screensaver_pressed {
    return true;
  }

  if toolbar_switch_pressed {
    *pending_toolbar = None;
    toggle_toolbar_enabled(services, display_settings_ui);
  }
  if screensaver_pressed {
    *pending_screensaver = Some(PendingHostHotkey::new());
  }
  if toolbar_pressed {
    *pending_toolbar = Some(PendingHostHotkey::new());
  }
  false
}

/// Group host matches by physical key or focus change without altering the input journal.
pub(super) fn host_action_batches(
  notifications: &[InputNotification],
) -> Vec<Vec<InputActionEvent>> {
  let mut batches = Vec::new();
  let mut actions = Vec::new();
  for notification in notifications {
    match notification {
      InputNotification::Key { .. } | InputNotification::Focus { .. } => {
        if !actions.is_empty() {
          batches.push(std::mem::take(&mut actions));
        }
      }
      InputNotification::Action {
        event,
        system: true,
      } => actions.push(event.clone()),
      InputNotification::Action { system: false, .. }
      | InputNotification::Text { .. }
      | InputNotification::TerminalKey(_) => {}
    }
  }
  if !actions.is_empty() {
    batches.push(actions);
  }
  batches
}

pub(super) fn has_pressed_action(events: &[InputActionEvent], action: &str) -> bool {
  events
    .iter()
    .any(|event| event.state == KeyState::Pressed && event.action == action)
}

pub(super) fn update_pending_host_hotkeys(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  sessions: &mut HostSessionHost,
  dt: Duration,
) {
  if sessions
    .pending_screensaver_hotkey
    .as_mut()
    .is_some_and(|pending| !pending.update(dt))
  {
    sessions.pending_screensaver_hotkey = None;
    toggle_screensaver_session(services, world, sessions);
  }
  if sessions
    .pending_toolbar_hotkey
    .as_mut()
    .is_some_and(|pending| !pending.update(dt))
  {
    sessions.pending_toolbar_hotkey = None;
    if world.state.current_ui_kind() != Some(UiNodeKind::ToolbarCustom) {
      sessions.top_toolbar.cycle();
    }
  }
}

fn toggle_toolbar_enabled(
  services: &mut EngineServices,
  display_settings_ui: Option<&mut DisplaySettingsUi>,
) {
  let mut profile = services.storage.display_settings_profile().clone();
  profile.top_toolbar = !profile.top_toolbar;
  if services
    .storage
    .write_display_settings_profile(&profile, &mut services.log)
    .is_ok()
  {
    if let Some(ui) = display_settings_ui {
      ui.set_top_toolbar(profile.top_toolbar);
    }
  } else {
    storage_notice(services, "save_failed");
  }
}

pub(super) fn select_screensaver(
  services: &mut EngineServices,
  random_id: RandomGeneratorId,
) -> Option<PackageListEntry> {
  let profile = services.storage.launch_profile().ok()?;
  let mut entries = services.package.screensaver_list();
  entries.retain(|entry| profile.in_rotation(&entry.id));
  for entry in &mut entries {
    entry.debug = profile
      .screensaver(&entry.id)
      .map_or(profile.defaults.debug, |state| state.debug);
  }
  if entries.is_empty() {
    return None;
  }
  entries.sort_by(|a, b| profile.compare_rotation(&a.id, &b.id));
  let display = services.storage.display_settings_profile();
  let index = match display.screensaver_order {
    DisplayOrderMode::Random => services.random.int_range(
      &mut services.runtime_objects.random_generators,
      random_id,
      0,
      entries.len() as i64,
    )? as usize,
    DisplayOrderMode::Order => {
      sequential_screensaver_index(display.screensaver_sequence_cursor, entries.len())?
    }
  };
  entries.get(index).cloned()
}

pub(super) fn sequential_screensaver_index(cursor: u64, enabled_count: usize) -> Option<usize> {
  (enabled_count > 0).then(|| (cursor % enabled_count as u64) as usize)
}

pub(super) fn toggle_copy_mode_session(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  sessions: &mut HostSessionHost,
) {
  let ui = sessions.ensure_copy_mode_mut(services);
  toggle_copy_mode(services, world, ui);
  sessions.sync_sessions(world, services);
}

pub(super) fn toggle_copy_mode(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  ui: &mut CopyModeUi,
) {
  if world.state.current_overlay_kind() == Some(OverlayKind::CopyMode) {
    finish_copy_mode(services, world, ui);
  } else if let Some(frame) = services.copy_mode.freeze_frame() {
    ui.start(frame);
    world.state.push_copy_mode_overlay();
    let profile = services
      .storage
      .read_key_bindings_profile(&mut services.log);
    let guide = tg_service_popup::PopupSpec::rich(
      services
        .i18n
        .get_runtime_text("copy_mode", "copy_mode.guide"),
      Some(host_key_rich_text_params(&profile)),
      TextColor::Rgb {
        r: 220,
        g: 220,
        b: 220,
      },
    )
    .with_lifetime(Duration::from_secs(4), false)
    .with_source(COPY_MODE_GUIDE_SOURCE);
    services.popup.enqueue(guide);
    services.popup.suspend_source(CONTINUE_POPUP_SOURCE);
    services.input.clear();
    services.canvas.request_render();
  }
}

pub(super) fn finish_copy_mode(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  ui: &mut CopyModeUi,
) {
  let _ = world.state.remove_overlay_kind(OverlayKind::CopyMode);
  ui.finish();
  services.popup.clear_source(COPY_MODE_GUIDE_SOURCE);
  services.canvas.request_render();
  // Keys observed while copy mode owns input must not leak into restored game action bindings.
  services.input.clear();
  let _ = services.input.take_raw_key_events();
  while services.input.next_action_event().is_some() {}
}
