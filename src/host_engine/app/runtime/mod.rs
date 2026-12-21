//! Application runtime loop, exception screen, and submodule coordination.

const CONTINUE_POPUP_SOURCE: &str = "continue";
const COPY_MODE_GUIDE_SOURCE: &str = "copy-mode-guide";

mod action_map;
mod commands;
mod context;
mod engine_events;
#[cfg(test)]
mod frame_tests;
mod host_viewport;
mod hotkeys;
mod input;
mod lua_session;
mod overlay;
mod render;
mod router;
mod session_host;
#[cfg(test)]
mod storage_tests;
#[cfg(test)]
mod tests;
mod toolbar;

pub(crate) use host_viewport::required_physical_size;

use action_map::*;
use commands::*;
use engine_events::{drain_engine_events, reconcile_game_save_profile};
use hotkeys::*;
use input::*;
use lua_session::*;
use overlay::*;
use render::route_render;
use router::*;
use session_host::HostSessionHost;
use toolbar::TopToolbarRuntime;

use crate::host_engine::app::{
  EngineEvent, EngineServices, HostState, MainHostState, OverlayKind, OverlayStackTransition,
  RuntimeClosingState, RuntimeWorld, UiNodeKind, UiNodeState,
};
use crate::host_engine::core::{ExitState, FrameScheduler, HostFaultDomain, with_fault_domain};
use crate::host_engine::services::{
  ActionKeyMap, ActionMapEntry, BorderStyle, CopyModeService, DisplayLogoMode, DisplayOrderMode,
  DrawTextParams, HostAreaKind, HostLogMessage, ImPolicy, InputActionEvent, InputNotification,
  KeyBindingsProfile, KeyState, LogLevel, LogPrintOptions, LogSource, LuaActionState,
  LuaEnqueueError, LuaErrorStage, LuaEventBroker, LuaEventData, LuaEventRoute, LuaHostCommand,
  LuaSessionDiagnostics, LuaSessionError, LuaSessionKind, LuaSessionToken, LuaTaskOperation,
  PackageEvent, PackageListEntry, PopupDismissEvent, PopupRequest, PopupSpec, RandomGeneratorId,
  RandomSeed, Size, SystemEvent, TaskId, TerminalKeyCode, TextColor, UiEvent, translate_action_map,
};
use crate::host_engine::ui::{
  AboutUi, ClearWarningCommand, ClearWarningTarget, ClearWarningUi, CopyModeCommand, CopyModeUi,
  CoverContinueCommand, CoverContinueUi, DisplaySettingsCommand, DisplaySettingsUi,
  ExitWarningCommand, ExitWarningMode, ExitWarningUi, ExportFormat, ExportLoadingUi,
  ExportSettingsCommand, ExportSettingsUi, ExportType, GameKeyBindingsCommand, GameKeyBindingsUi,
  GameListCommand, GameListRenderContext, GameListUi, GamePackageCommand, GamePackageUi,
  GameWarningCommand, GameWarningUi, GlobalKeyBindingsCommand, GlobalKeyBindingsUi, HomeUi,
  HomeUiCommand, KeyBindingsCommand, KeyBindingsUi, LanguageLoadingUi, LanguageSelectCommand,
  LanguageSelectUi, ModsCommand, ModsUi, PackageListRenderContext, ScreensaverListCommand,
  ScreensaverListUi, ScreensaverOverlayUi, ScreensaverPackageCommand, ScreensaverPackageUi,
  SecuritySettingsCommand, SecuritySettingsUi, SettingsUi, SettingsUiCommand,
  StorageManagementClearCommand, StorageManagementClearUi, StorageManagementCommand,
  StorageManagementExportCommand, StorageManagementExportUi, StorageManagementUi,
  StorageManagementViewCommand, StorageManagementViewUi, TerminalCheckCommand, TerminalCheckLayout,
  TerminalCheckUi, ToolbarCustomCommand, ToolbarCustomUi, WindowSizeWarningCommand,
  WindowSizeWarningUi,
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The language loading runtime representation used by this module.
#[derive(Default)]
pub(super) struct LanguageLoadingRuntime {
  pub active: bool,
  pub pending_language: Option<String>,
  pub enter_terminal_check_after_finish: bool,
}

/// The export loading runtime representation used by this module.
#[derive(Default)]
pub(super) struct ExportLoadingRuntime {
  pub active: bool,
  pub task_id: Option<TaskId>,
}

/// Run application frames until shutdown, coordinating input, services, scripts, and
/// presentation.
///
/// # Panics
///
/// Panic when terminal frame presentation fails; the lifecycle supervisor converts this into a
/// host fault.
pub fn run(services: &mut EngineServices, world: &mut RuntimeWorld) -> ExitState {
  load_host_key_action_map(services);
  reconcile_game_save_profile(services);

  let mut scheduler = FrameScheduler::default();
  let mut clocks = SessionClocks::default();
  let mut previous_view = None;
  let mut previous_owner = None;
  let mut game_bindings_owner = None;
  let mut installed_game_bindings = None;
  let mut scan_failure_notified = false;
  let mut previous_cursor = None;

  world.state.enter_runtime();
  services.log.info_message(
    LogSource::Runtime,
    HostLogMessage::new("log_info.runtime.started", "Runtime event loop started."),
  );

  let mut display_profile = services.storage.display_settings_profile().clone();
  let logo_mode = if display_profile.logo_mode == DisplayLogoMode::Order {
    let mode = HomeUi::sequential_logo_mode(display_profile.logo_sequence_cursor);
    display_profile.logo_sequence_cursor = display_profile.logo_sequence_cursor.wrapping_add(1);
    if services
      .storage
      .write_display_settings_profile(&display_profile, &mut services.log)
      .is_err()
    {
      storage_notice(services, "save_failed");
    }
    mode
  } else {
    display_profile.logo_mode
  };
  let logo_seed = SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .map(|duration| duration.as_nanos() as u64)
    .unwrap_or(0);
  let screensaver_random = services.random.create(
    &mut services.runtime_objects.random_generators,
    RandomSeed::U64(
      SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64,
    ),
  );
  let mut sessions = HostSessionHost::new(logo_mode, logo_seed, screensaver_random);
  let mut input_mode_scope = None;
  let mut game_warning_elapsed = Duration::ZERO;

  if LanguageSelectUi::needs_first_selection(
    services.i18n.language_registry(),
    &services.storage,
    &mut services.log,
  ) {
    world.state.enter_ui_node(UiNodeState::language_select());
  } else if !services
    .storage
    .is_terminal_profile_complete(&mut services.log)
  {
    world.state.enter_ui_node(UiNodeState::terminal_check());
  }
  sessions.sync_sessions(world, services);

  let mut logged_ui = world.state.current_ui_kind();
  let mut logged_overlay = world.state.current_overlay_kind();

  while !world.state.is_shutdown() && !world.is_stopped() {
    if let Some(session) = &world.cli_session
      && services.game.session_token() != Some(session.token)
      && services.screensaver.session_token() != Some(session.token)
    {
      let quick = session.quick;
      world.cli_session = None;
      if quick {
        world.state.request_shutdown();
      }
    }
    if world.state.current_ui_kind() == Some(UiNodeKind::Home)
      && world.state.current_overlay_kind().is_none()
      && let Some(launch) = world.cli_launch.take()
    {
      let is_game = launch.id.package_type == tg_core_package_id::PackageType::Game;
      let token = if is_game {
        if services.storage.continue_game_save() != launch.confirmed_save {
          world.cli_error =
            Some("The continuation save changed before startup. It was preserved.".into());
          None
        } else {
          world.state.enter_ui_node(UiNodeState::game_list());
          sessions.sync_sessions(world, services);
          if let Some(game_list_ui) = sessions.game_list.as_mut() {
            game_list_ui.select_package_on_render(launch.id.clone());
          }
          start_game(
            launch.id.clone(),
            None,
            launch.confirmed_save.is_some(),
            launch.debug,
            services,
            world,
          )
          .then(|| services.game.session_token())
          .flatten()
        }
      } else {
        world.state.enter_ui_node(UiNodeState::settings());
        world.state.enter_ui_node(UiNodeState::display_settings());
        world.state.enter_ui_node(UiNodeState::screensaver_list());
        sessions.sync_sessions(world, services);
        if let Some(screensaver_list_ui) = sessions.screensaver_list.as_mut() {
          screensaver_list_ui.select_package_on_render(launch.id.clone());
        }
        let entry = services
          .storage
          .launch_profile()
          .ok()
          .filter(|profile| profile.screensaver_enabled(&launch.id))
          .and_then(|profile| {
            services.package.entry_by_id(&launch.id).map(|mut entry| {
              entry.debug = profile
                .screensaver(&launch.id)
                .map_or(profile.defaults.debug, |state| state.debug);
              entry
            })
          });
        sessions.ensure_overlay(OverlayKind::Screensaver, services);
        let started = entry
          .filter(|entry| {
            let ui = sessions.screensaver_overlay.as_mut().unwrap();
            start_screensaver_session(
              services,
              world,
              ui,
              &mut sessions.lua_events,
              entry.clone(),
              Some(launch.debug),
            )
          })
          .and_then(|_| services.screensaver.session_token());
        sessions.sync_sessions(world, services);
        started
      };
      if let Some(token) = token {
        world.cli_session = Some(super::world::CliSession {
          token,
          quick: launch.quick,
        });
      } else {
        world.cli_error.get_or_insert_with(|| {
          format!(
            "Could not start {}. See its package log.",
            launch.id.storage_key()
          )
        });
        world.state.request_shutdown();
      }
    }
    if world.state.closing_state() == Some(RuntimeClosingState::Requested) {
      world.state.enter_shutdown();
      break;
    }

    let frame = scheduler.frame_number();
    sessions.frame = frame;
    let player_limit = player_fps_limit(services);
    services.game.set_player_fps_limit(player_limit);
    services.screensaver.set_player_fps_limit(player_limit);
    let host_tick = Instant::now();
    world.clock.tick();
    let frame_delta = world.clock.delta_time();
    services
      .popup
      .update_with_viewport(frame_delta, services.layout.physical_size());
    services
      .time
      .update(&mut services.runtime_objects.time, frame_delta);
    services.animation.update(
      &mut services.runtime_objects.animation,
      crate::host_engine::services::AnimationClock::Ui,
      frame_delta,
    );
    services.animation.update(
      &mut services.runtime_objects.animation,
      crate::host_engine::services::AnimationClock::Game,
      frame_delta,
    );
    let time = &services.time;
    let animation = &services.animation;
    services
      .game
      .with_objects_mut(|objects| update_lua_object_pool(objects, time, animation, frame_delta));
    services
      .screensaver
      .with_objects_mut(|objects| update_lua_object_pool(objects, time, animation, frame_delta));
    sessions.top_toolbar.update(frame_delta);

    let engine_events = with_fault_domain(HostFaultDomain::Runtime, || {
      services
        .engine_events
        .extend(services.async_runtime.poll_events());
      synchronize_lua_event_sessions(services, &mut sessions.lua_events);
      queue_lua_object_events(services, &mut sessions.lua_events, frame);
      drain_engine_events(
        services,
        &mut sessions.lua_events,
        frame,
        sessions.export_loading_state.task_id,
      )
    });

    let batch_owner = (
      world.state.current_ui_kind(),
      world.state.current_overlay_kind(),
    );
    with_fault_domain(HostFaultDomain::Runtime, || {
      services.input.restrict_terminal_shortcut_repeats(
        !world.state.is_game_mode() || world.state.current_overlay_kind().is_some(),
      );
      services.input.begin_frame();
      let owner = if world.state.is_game_mode() && world.state.current_overlay_kind().is_none() {
        services.game.session_token().map(|token| {
          (
            token,
            services.package.snapshot_revision(),
            services.package.bindings_revision(),
          )
        })
      } else {
        None
      };
      let reuse = owner.is_some() && owner == game_bindings_owner;
      game_bindings_owner = owner;
      let previous_bindings =
        (!reuse && world.state.is_game_mode()).then(|| services.input.key_bindings().to_vec());
      match world.state.current_overlay_kind() {
        Some(OverlayKind::WindowSizeWarning) => load_window_size_action_map(services),
        Some(OverlayKind::GameWarning) => load_game_warning_action_map(services),
        Some(OverlayKind::CoverContinue) => load_cover_continue_action_map(services),
        Some(OverlayKind::ExportSettings) => load_export_settings_action_map(services),
        Some(OverlayKind::CopyMode) => load_copy_mode_action_map(services),
        Some(_) => services.input.load_key_bindings(Vec::new()),
        None if reuse => {}
        None if world.state.is_game_mode() => {
          if load_game_action_map(services) {
            installed_game_bindings = services
              .game
              .session_token()
              .map(|token| (token, services.input.key_bindings().to_vec()));
          } else {
            let previous = installed_game_bindings
              .as_ref()
              .filter(|(token, _)| Some(*token) == services.game.session_token())
              .map(|(_, bindings)| bindings.clone())
              .unwrap_or_default();
            services.input.load_key_bindings(previous);
          }
        }
        None => load_current_action_map(services, world),
      }
      if previous_bindings.is_some_and(|previous| previous != services.input.key_bindings()) {
        let releases = services.game.close_input(true, false);
        queue_game_input_releases(services, &mut sessions.lua_events, frame, releases);
        sessions
          .lua_events
          .clear_pending_actions(LuaSessionKind::Game);
      }
      services.input.poll();
      if world.state.current_overlay_kind().is_some()
        || world.state.is_game_mode()
        || services.text_input.is_active()
        || services.input.is_raw_key_capture_enabled()
        || !services.input.is_focused()
        || services
          .input
          .notifications()
          .iter()
          .any(|event| matches!(event, InputNotification::Focus { gained: false }))
      {
        world.navigation_repeat.clear();
      }
    });

    if !services.package.scan_failed() {
      scan_failure_notified = false;
    } else if !scan_failure_notified
      && world.state.current_overlay_kind().is_none()
      && services.popup.view().is_none()
    {
      scan_failure_notified = services
        .popup
        .enqueue(PopupSpec::from(PopupRequest {
          text: services
            .i18n
            .get_runtime_text("home", "home.continue_scan_failed"),
          color: TextColor::Rgb {
            r: 255,
            g: 130,
            b: 85,
          },
          duration: Duration::from_secs(5),
          dismiss_on: vec![PopupDismissEvent::UiInput],
          replaceable: true,
          persistent: false,
        }))
        .id()
        .is_some();
    }

    let packages_changed = engine_events
      .package
      .iter()
      .any(|e| matches!(e, PackageEvent::ScanFinished { .. }));
    if world.state.current_ui_kind() == Some(UiNodeKind::GameKeyBindings)
      && packages_changed
      && let Some(ui) = sessions.game_key_bindings.as_mut()
    {
      let profile = synchronize_key_bindings_profile(services, false);
      ui.refresh(services.package.games(), profile);
    }
    if sessions.language_loading_state.active {
      sessions.ensure_overlay(OverlayKind::LanguageLoading, services);
      if let Some(ui) = sessions.language_loading.as_mut() {
        apply_language_loading_package_events(
          &engine_events.package,
          &mut sessions.language_loading_state,
          ui,
          services,
          world,
        );
      }
      sessions.sync_sessions(world, services);
    }
    if sessions.export_loading_state.task_id.is_some() {
      sessions.ensure_overlay(OverlayKind::ExportLoading, services);
      if let Some(ui) = sessions.export_loading.as_mut() {
        apply_export_loading_events(
          &engine_events.export,
          &mut sessions.export_loading_state,
          ui,
          services,
          world,
        );
      }
      sessions.sync_sessions(world, services);
    }
    if engine_events.export.iter().any(|event| {
      matches!(
        event,
        crate::host_engine::services::ExportAsyncEvent::Finished { .. }
      )
    }) && let Some(view_ui) = sessions.storage_management_view.as_mut()
    {
      view_ui.invalidate_usage();
    }

    update_game_warning(world, frame_delta, &mut game_warning_elapsed);
    if game_warning_elapsed >= Duration::from_secs(5) {
      return_from_game_warning(services, world, &mut sessions.lua_events);
      game_warning_elapsed = Duration::ZERO;
    }
    if world.state.is_shutdown() || world.is_stopped() {
      break;
    }

    services.input.poll_resize_events(|w, h| {
      with_fault_domain(HostFaultDomain::TerminalRender, || {
        services.layout.resize_physical(w, h);
        services.canvas.resize_physical(w, h);
        services.canvas.request_render();
        services.presenter.request_render();
      });
      let _ = sessions.lua_events.push_system(
        frame,
        LuaEventData::Resize {
          width: w,
          height: h,
        },
      );
    });

    manage_window_size_overlay(services, world);
    sessions.sync_sessions(world, services);
    cancel_interrupted_capture(services, world, &mut sessions, packages_changed);
    if batch_owner
      != (
        world.state.current_ui_kind(),
        world.state.current_overlay_kind(),
      )
    {
      services.input.clear();
    }
    restore_input_modes_if_scope_changed(services, world, &mut input_mode_scope);
    sessions.deactivate_hidden_pools(world, services);
    with_fault_domain(HostFaultDomain::Runtime, || {
      route_frame_input(services, world, &mut sessions);
    });
    if world.state.is_shutdown() || world.is_stopped() {
      break;
    }
    update_pending_host_hotkeys(services, world, &mut sessions, world.clock.delta_time());
    queue_lua_overlay_transitions(services, world, &mut sessions.lua_events, frame);
    let player_limit = player_fps_limit(services);
    services.game.set_player_fps_limit(player_limit);
    services.screensaver.set_player_fps_limit(player_limit);
    dispatch_lua_events(services, world, &mut sessions.lua_events);
    sessions.sync_sessions(world, services);
    sync_input_method_policy(world, services);
    restore_input_modes_if_scope_changed(services, world, &mut input_mode_scope);

    if world.state.is_shutdown() || world.is_stopped() {
      break;
    }

    with_fault_domain(HostFaultDomain::Runtime, || {
      route_update(services, world, &mut sessions);
      update_lua_sessions(services, world, &mut sessions.lua_events, frame_delta);
    });
    sessions.sync_sessions(world, services);
    sync_input_method_policy(world, services);
    services
      .input_method
      .borrow_mut()
      .update(world.clock.delta_time());
    restore_input_modes_if_scope_changed(services, world, &mut input_mode_scope);
    log_host_view_changes(services, world, &mut logged_ui, &mut logged_overlay);

    if world.state.is_shutdown() || world.is_stopped() {
      break;
    }

    // A frame-rate change requested in UpdateFrame affects the next scheduling decision.
    let scheduled_owner = visible_script(services, world);
    let scheduled_limit = presentation_limit(services, world);
    let frame_deadline = with_fault_domain(HostFaultDomain::Runtime, || {
      clocks.advance(services, world, &mut sessions.lua_events, Instant::now())
    });
    if world.state.is_shutdown() || world.is_stopped() {
      break;
    }
    let next_update = [
      services.game.time_until_update(),
      services.screensaver.time_until_update(),
    ]
    .into_iter()
    .flatten()
    .min()
    .map(|wait| host_tick + wait)
    .into_iter()
    .chain(frame_deadline)
    .min();
    let owner = visible_script(services, world);
    let view = (
      world.state.current_ui_kind(),
      world.state.current_overlay_kind(),
      owner,
      services.layout.physical_size(),
      services.storage.display_settings_profile().top_toolbar,
    );
    if previous_owner != owner {
      services.game.reset_frame_samples();
      services.screensaver.reset_frame_samples();
      scheduler.reset();
      previous_owner = owner;
    }

    let limit = if owner == scheduled_owner {
      scheduled_limit
    } else {
      presentation_limit(services, world)
    };
    let now = Instant::now();
    let view_changed = previous_view != Some(view);
    if !view_changed
      && scheduler
        .deadline(limit)
        .is_some_and(|deadline| now < deadline)
    {
      let force = services.canvas.take_render_requested();
      let cursor = cursor_when_terminal_focused(previous_cursor, services.input.is_focused());
      with_fault_domain(HostFaultDomain::TerminalRender, || {
        services
          .presenter
          .redraw_cached(&mut services.terminal, force, cursor)
          .unwrap_or_else(|error| panic!("cached frame presentation failed: {error}"));
      });
      wait_for_host_work(&scheduler, limit, next_update);
      continue;
    }
    if view_changed {
      previous_view = Some(view);
    }
    scheduler.begin(now, limit);
    let frame = scheduler.frame_number();
    sessions.frame = frame;
    sessions.lua_events.set_current_frame(frame);
    with_fault_domain(HostFaultDomain::TerminalRender, || {
      services.canvas.begin_frame(&services.layout);
      services
        .canvas
        .clear_group_layers(crate::host_engine::services::LayerGroupId::HOST_CHROME);
      services
        .canvas
        .clear_group_layers(crate::host_engine::services::LayerGroupId::OVERLAY);
      services
        .canvas
        .clear_group_layers(crate::host_engine::services::LayerGroupId::SYSTEM_POPUP);
    });
    render_lua_session(services, world, &mut sessions.lua_events, owner);
    services.previous_lua_frame = [
      services.game.take_frame_stats(),
      services.screensaver.take_frame_stats(),
    ];

    let input_cursor = with_fault_domain(HostFaultDomain::TerminalRender, || {
      route_render(
        services,
        world,
        &mut sessions,
        game_warning_seconds_left(game_warning_elapsed),
      )
    });
    previous_cursor = input_cursor;
    let input_cursor = cursor_when_terminal_focused(input_cursor, services.input.is_focused());
    let overlay = world.state.current_overlay_kind();
    if world.state.current_ui_kind() == Some(UiNodeKind::Home) && overlay.is_none() {
      services.popup.resume_source(CONTINUE_POPUP_SOURCE);
    } else {
      services.popup.suspend_source(CONTINUE_POPUP_SOURCE);
    }
    let capture_allowed = overlay != Some(OverlayKind::CopyMode);
    let (composed, capture_without_popups) =
      with_fault_domain(HostFaultDomain::TerminalRender, || {
        let popup_layout = services.popup.layout(services.layout.physical_size());
        let capture_without_popups = (capture_allowed && !popup_layout.items.is_empty())
          .then(|| services.compositor.compose(&services.canvas));
        draw_popup(services, popup_layout);
        let text_force_redraw = services.canvas.take_render_requested();
        let dirty_rows = services.compositor.dirty_rows(&services.canvas);
        let composed = services.compositor.compose(&services.canvas);
        services.canvas.clear_dirty_tracking();
        services
          .presenter
          .present_with_dirty_rows(
            &composed,
            &dirty_rows,
            &mut services.terminal,
            text_force_redraw,
            input_cursor,
          )
          .unwrap_or_else(|error| panic!("frame presentation failed: {error}"));
        (composed, capture_without_popups)
      });

    if capture_allowed {
      services
        .copy_mode
        .remember_presented_frame(capture_without_popups.unwrap_or(composed));
    }
    sessions.top_toolbar.record_frame();

    if services.terminal.is_active() && visible_script(services, world) == owner {
      let completed = Instant::now();
      match owner.map(|token| token.kind) {
        Some(LuaSessionKind::Game) => services.game.record_presented_frame(completed),
        Some(LuaSessionKind::Screensaver) => services.screensaver.record_presented_frame(completed),
        None => {}
      }
    }
    wait_for_host_work(&scheduler, presentation_limit(services, world), next_update);
  }

  // Detach broker task ownership and request cancellation before shutdown waits for work whose
  // Lua session no longer receives completion.
  sessions.lua_events.synchronize_sessions(None, None);
  services
    .async_runtime
    .cancel_tasks(sessions.lua_events.take_orphaned_tasks());
  services.log.info_message(
    LogSource::Runtime,
    HostLogMessage::new(
      "log_info.runtime.stopped",
      "Runtime event loop stopped with exit mode {mode}.",
    )
    .param("mode", "shutdown-requested"),
  );

  ExitState::new()
}

fn log_host_view_changes(
  services: &mut EngineServices,
  world: &RuntimeWorld,
  logged_ui: &mut Option<UiNodeKind>,
  logged_overlay: &mut Option<OverlayKind>,
) {
  let current_ui = world.state.current_ui_kind();
  if current_ui != *logged_ui {
    services.log.info_message(
      LogSource::Ui,
      HostLogMessage::new(
        "log_info.ui.changed",
        "Host UI changed from {from} to {to}.",
      )
      .param("from", format_optional_state(*logged_ui))
      .param("to", format_optional_state(current_ui)),
    );
    *logged_ui = current_ui;
  }

  let current_overlay = world.state.current_overlay_kind();
  if current_overlay != *logged_overlay {
    services.log.info_message(
      LogSource::Overlay,
      HostLogMessage::new(
        "log_info.overlay.changed",
        "Overlay state changed from {from} to {to}.",
      )
      .param("from", format_optional_state(*logged_overlay))
      .param("to", format_optional_state(current_overlay)),
    );
    *logged_overlay = current_overlay;
  }
}

fn format_optional_state<T: std::fmt::Debug>(state: Option<T>) -> String {
  state.map_or_else(|| "none".to_string(), |value| format!("{value:?}"))
}

/// Run the bounded exceptional-exit display before returning shutdown context.
///
/// # Panics
///
/// Panic when the exceptional-exit page cannot be presented to the terminal.
pub fn run_exception(services: &mut EngineServices, world: &mut RuntimeWorld) -> ExitState {
  const EXCEPTION_EXIT_COUNTDOWN_SECONDS: u8 = 3;

  services.input.clear();
  apply_input_mode_policy(services, InputModePolicy::normal());
  load_exit_warning_action_map(services);

  let ui = ExitWarningUi::init();
  let mut scheduler = FrameScheduler::default();
  let deadline = Instant::now() + Duration::from_secs(u64::from(EXCEPTION_EXIT_COUNTDOWN_SECONDS));
  loop {
    let now = Instant::now();
    if now >= deadline {
      break;
    }
    let until_exit = deadline - now;
    let remaining = (until_exit.as_secs() + u64::from(until_exit.subsec_nanos() > 0)) as u8;
    scheduler.begin(now, Some(30));

    services.input.begin_frame();
    for event in services.async_runtime.poll_events() {
      match event {
        EngineEvent::InputKey(key) => services.input.queue_key_event(key, &mut services.log),
        EngineEvent::System(
          event @ (SystemEvent::TerminalKey(_) | SystemEvent::Resize(_) | SystemEvent::Focus(_)),
        ) => {
          services.input.queue_system_event(event, &mut services.log);
        }
        EngineEvent::System(_) | EngineEvent::CommittedText(_) => {}
        completion => services.engine_events.push(completion),
      }
    }
    services.input.poll();
    services.input.poll_resize_events(|width, height| {
      services.layout.resize_physical(width, height);
      services.canvas.resize_physical(width, height);
      services.canvas.request_render();
      services.presenter.request_render();
    });
    services.input.poll_system_events();
    services.input.dispatch_action_events(&mut services.log);
    let mode = ExitWarningMode::Exception {
      seconds_left: remaining,
    };
    let escape = services.input.notifications().iter().any(|event| {
      matches!(event, InputNotification::TerminalKey(key) if key.code == TerminalKeyCode::Esc && !key.ctrl && !key.shift)
    });
    let exit_now = std::iter::from_fn(|| services.input.next_action_event())
      .any(|event| ui.handle_event(&UiEvent::Action(event)) == Some(ExitWarningCommand::ExitNow));
    if escape || exit_now {
      break;
    }

    services.canvas.begin_frame(&services.layout);
    services
      .canvas
      .clear_group_layers(crate::host_engine::services::LayerGroupId::DEFAULT_SESSION);
    services
      .canvas
      .clear_group_layers(crate::host_engine::services::LayerGroupId::HOST_CHROME);
    services
      .canvas
      .clear_group_layers(crate::host_engine::services::LayerGroupId::OVERLAY);
    services
      .canvas
      .clear_group_layers(crate::host_engine::services::LayerGroupId::SYSTEM_POPUP);
    let layer = services.canvas.ensure_primary_layer(
      crate::host_engine::services::LayerGroupId::OVERLAY,
      crate::host_engine::services::LayerBand::Overlay,
      60,
      true,
      None,
    );
    ui.render(
      &mut services.render,
      &mut services.canvas,
      layer,
      &services.layout,
      &services.i18n,
      mode,
    );
    let force_redraw = services.canvas.take_render_requested();
    let dirty_rows = services.compositor.dirty_rows(&services.canvas);
    let composed = services.compositor.compose(&services.canvas);
    services.canvas.clear_dirty_tracking();
    if let Err(error) = services.presenter.present_with_dirty_rows(
      &composed,
      &dirty_rows,
      &mut services.terminal,
      force_redraw,
      None,
    ) {
      panic!("exception page presentation failed: {error}");
    }
    if let Some(next_frame) = scheduler.deadline(Some(30)) {
      std::thread::sleep(
        next_frame
          .min(deadline)
          .saturating_duration_since(Instant::now()),
      );
    }
  }

  world.state.enter_shutdown();
  ExitState::new()
}

fn draw_popup(services: &mut EngineServices, layout: tg_service_popup::PopupFrameLayout) {
  use crate::host_engine::services::{LayerBand, LayerGroupId, LayerSpec, TextAlign};

  for (index, popup) in layout.items.into_iter().enumerate() {
    let rect = popup.frame_rect;
    if rect.width == 0 || rect.height == 0 {
      continue;
    }
    let mut spec = LayerSpec::new(LayerGroupId::SYSTEM_POPUP, LayerBand::SystemPopup, rect);
    spec.layer_order = index as i32;
    spec.opaque = true;
    spec.background = popup.background;
    let layer = services.canvas.create_layer(spec);
    if popup.bordered {
      services.render.draw_border_rect(
        &mut services.canvas,
        layer,
        0,
        0,
        rect.width,
        rect.height,
        &BorderStyle::Circle,
        popup.border_color,
        popup.background,
        popup.background,
        None,
      );
    }
    for line in popup.lines {
      services.render.draw_layout_lines(
        &mut services.canvas,
        layer,
        i32::from(line.x.saturating_sub(rect.x)),
        i32::from(line.y.saturating_sub(rect.y)),
        TextAlign::Left,
        &[line.line],
      );
    }
  }
}
