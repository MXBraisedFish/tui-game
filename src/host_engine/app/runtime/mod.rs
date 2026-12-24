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
  EngineEvent, EngineServices, FrameEvent, HostState, MainHostState, OverlayKind,
  OverlayStackTransition, RuntimeClosingState, RuntimeWorld, UiNodeKind, UiNodeState,
};
use crate::host_engine::core::{ExitState, FrameScheduler, HostFaultDomain, with_fault_domain};
use crate::host_engine::services::{
  ActionEvent, ActionKeyMap, ActionScope, BorderStyle, CopyModeService, DisplayLogoMode,
  DisplayOrderMode, DrawTextParams, EditCommand, EventSeq, FunnelTextInputEvent, HostAreaKind,
  HostLogMessage, ImPolicy, InputActionEvent, InputFrameEvent, KeyBindingsProfile, KeyState,
  LogLevel, LogPrintOptions, LogSource, LuaActionState, LuaEnqueueError, LuaErrorStage,
  LuaEventBroker, LuaEventData, LuaEventRoute, LuaHostCommand, LuaSessionDiagnostics,
  LuaSessionError, LuaSessionKind, LuaSessionToken, LuaTaskOperation, PackageEvent,
  PackageListEntry, PopupDismissEvent, PopupRequest, PopupSpec, RandomGeneratorId, RandomSeed,
  Size, TaskId, TextColor, UiEvent, WindowEvent, action_event_to_legacy,
  edit_command_to_legacy_terminal_key, next_event_seq, pointer_event_to_legacy_mouse,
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
      && world.lua_sessions.token(session.token.kind) != Some(session.token)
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
          .then(|| world.lua_sessions.token(LuaSessionKind::Game))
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
          .and_then(|_| world.lua_sessions.token(LuaSessionKind::Screensaver));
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
    world.lua_sessions.set_player_fps_limit(player_limit);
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
    world
      .lua_sessions
      .advance_objects(&services.time, &services.animation, frame_delta);
    sessions.top_toolbar.update(frame_delta);

    let engine_events = with_fault_domain(HostFaultDomain::Runtime, || {
      services
        .frame_events
        .ingest_background(services.async_runtime.poll_sequenced_events());
      synchronize_lua_event_sessions(services, world, &mut sessions.lua_events);
      queue_lua_object_events(services, world, &mut sessions.lua_events, frame);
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
      services.input_capture.restrict_terminal_shortcut_repeats(
        !world.state.is_game_mode() || world.state.current_overlay_kind().is_some(),
      );
      services.input.begin_frame();
      services
        .input
        .set_text_input_active(services.text_input.is_active());
      let owner = if world.state.is_game_mode() && world.state.current_overlay_kind().is_none() {
        world.lua_sessions.token(LuaSessionKind::Game).map(|token| {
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
      let previous_bindings = (!reuse && world.state.is_game_mode())
        .then(|| services.actions.bindings(ActionScope::Page).to_vec());
      match world.state.current_overlay_kind() {
        Some(OverlayKind::WindowSizeWarning) => {
          let _ = services
            .actions
            .set_scope_enabled(ActionScope::Overlay, true);
          load_window_size_action_map(services);
        }
        Some(OverlayKind::GameWarning) => {
          let _ = services
            .actions
            .set_scope_enabled(ActionScope::Overlay, true);
          load_game_warning_action_map(services);
        }
        Some(OverlayKind::CoverContinue) => {
          let _ = services
            .actions
            .set_scope_enabled(ActionScope::Overlay, true);
          load_cover_continue_action_map(services);
        }
        Some(OverlayKind::ExportSettings) => {
          if services.text_input.is_active() {
            let _ = services
              .actions
              .set_scope_enabled(ActionScope::Overlay, false);
          } else {
            let _ = services
              .actions
              .set_scope_enabled(ActionScope::Overlay, true);
            load_export_settings_action_map(services);
          }
        }
        Some(OverlayKind::CopyMode) => {
          let _ = services
            .actions
            .set_scope_enabled(ActionScope::Overlay, true);
          load_copy_mode_action_map(services);
        }
        Some(_) => services.actions.clear_scope(ActionScope::Overlay),
        None => {
          let _ = services
            .actions
            .set_scope_enabled(ActionScope::Overlay, true);
          services.actions.clear_scope(ActionScope::Overlay);
          if reuse {
          } else if world.state.is_game_mode() {
            if load_game_action_map(services, world) {
              installed_game_bindings = world
                .lua_sessions
                .token(LuaSessionKind::Game)
                .map(|token| (token, services.actions.bindings(ActionScope::Page).to_vec()));
            } else {
              let previous = installed_game_bindings
                .as_ref()
                .filter(|(token, _)| Some(*token) == world.lua_sessions.token(LuaSessionKind::Game))
                .map(|(_, bindings)| bindings.clone())
                .unwrap_or_default();
              services.actions.set_bindings(ActionScope::Page, previous);
            }
          } else {
            load_current_action_map(services, world);
          }
        }
      }
      if previous_bindings
        .is_some_and(|previous| previous != services.actions.bindings(ActionScope::Page))
      {
        let releases = world
          .lua_sessions
          .game_mut()
          .map_or_else(Vec::new, |game| game.close_input(true, false));
        queue_game_input_releases(services, world, &mut sessions.lua_events, frame, releases);
        sessions
          .lua_events
          .clear_pending_actions(LuaSessionKind::Game);
      }
      services
        .input
        .ingest_funnel_events(services.input_capture.drain_funnel_events());
      for error in services.input_capture.drain_errors() {
        services.log.warn_operation_failed(
          LogSource::Input,
          "input_listener",
          "input_channel",
          error.0,
        );
      }
      services.input.poll();
      services.sync_actions_from_input();
      if world.state.current_overlay_kind().is_some()
        || world.state.is_game_mode()
        || services.text_input.is_active()
        || services.input.is_raw_key_capture_enabled()
        || !services.input.is_focused()
        || services.input.focus_lost_in_frame()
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

    for sequenced in services.input.frame_events().to_vec() {
      if let InputFrameEvent::Window(WindowEvent::Resized { width, height }) = sequenced.event {
        with_fault_domain(HostFaultDomain::TerminalRender, || {
          services.layout.resize_physical(width, height);
          services.layers.resize_physical(width, height);
          services.layers.request_render();
          services.presenter.request_render();
        });
        if let Err(error) = sessions
          .lua_events
          .push_system(frame, LuaEventData::Resize { width, height })
        {
          log_lua_enqueue_error(services, error);
        }
      }
    }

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
      services.actions.clear_pending();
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
    world.lua_sessions.set_player_fps_limit(player_limit);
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
    let scheduled_owner = visible_script(world);
    let scheduled_limit = presentation_limit(services, world);
    let frame_deadline = with_fault_domain(HostFaultDomain::Runtime, || {
      advance_lua_frames(services, world, &mut sessions.lua_events, Instant::now())
    });
    if world.state.is_shutdown() || world.is_stopped() {
      break;
    }
    let next_update = world
      .lua_sessions
      .next_fixed_update(host_tick)
      .into_iter()
      .chain(frame_deadline)
      .min();
    let owner = visible_script(world);
    let view = (
      world.state.current_ui_kind(),
      world.state.current_overlay_kind(),
      owner,
      services.layout.physical_size(),
      services.storage.display_settings_profile().top_toolbar,
    );
    if previous_owner != owner {
      world.lua_sessions.reset_frame_samples();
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
      let force = services.layers.take_render_requested();
      let cursor = cursor_when_terminal_focused(previous_cursor, services.input.is_focused());
      with_fault_domain(HostFaultDomain::TerminalRender, || {
        services
          .presenter
          .redraw_cached(&mut services.terminal, force, cursor)
          .unwrap_or_else(|error| panic!("cached frame presentation failed: {error}"));
      });
      wait_for_host_work(
        &services.async_runtime,
        &scheduler,
        limit,
        next_update,
        owner.is_some() && services.terminal.is_active(),
      );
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
      services.layers.begin_frame(&services.layout);
      services
        .layers
        .clear_group_layers(crate::host_engine::services::LayerGroupId::HOST_CHROME);
      services
        .layers
        .clear_group_layers(crate::host_engine::services::LayerGroupId::OVERLAY);
      services
        .layers
        .clear_group_layers(crate::host_engine::services::LayerGroupId::SYSTEM_POPUP);
    });
    render_lua_session(services, world, &mut sessions.lua_events, owner);
    world.lua_sessions.finish_frame_samples();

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
        let capture_popup_free = capture_allowed && !popup_layout.items.is_empty();
        draw_popup(services, popup_layout);
        let text_force_redraw = services.layers.take_render_requested();
        let (composed, capture_without_popups, dirty_rows) = services
          .compositor
          .compose_with_popup_capture(&services.layers, capture_popup_free);
        services.layers.clear_dirty_tracking();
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

    if services.terminal.is_active() && visible_script(world) == owner {
      let completed = Instant::now();
      if let Some(token) = owner {
        world
          .lua_sessions
          .record_presented_frame(token.kind, completed);
      }
    }
    wait_for_host_work(
      &services.async_runtime,
      &scheduler,
      presentation_limit(services, world),
      next_update,
      visible_script(world).is_some() && services.terminal.is_active(),
    );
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

  services.input.begin_frame();
  let _ = services.input.take_raw_key_events();
  let _ = services.input.take_raw_mouse_events();
  services.actions.clear_pending();
  services.actions.clear_scope(ActionScope::Overlay);
  services
    .input_capture
    .restrict_terminal_shortcut_repeats(true);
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
    services.input.begin_frame();
    services.ingest_input_outside_runtime();
    services
      .frame_events
      .ingest_background(services.async_runtime.poll_sequenced_events());
    services.input.poll();
    services.sync_actions_from_input();
    for sequenced in services.input.frame_events().to_vec() {
      if let InputFrameEvent::Window(WindowEvent::Resized { width, height }) = sequenced.event {
        services.layout.resize_physical(width, height);
        services.layers.resize_physical(width, height);
        services.layers.request_render();
        services.presenter.request_render();
      }
    }
    let mode = ExitWarningMode::Exception {
      seconds_left: remaining,
    };
    let escape = services.input.frame_events().iter().any(|sequenced| {
      matches!(
        sequenced.event,
        InputFrameEvent::Text(FunnelTextInputEvent::Edit(EditCommand::Escape))
      )
    });
    let exit_now = services.actions.drain_events().into_iter().any(|event| {
      event.scope == ActionScope::Page
        && ui.handle_event(&UiEvent::Action(action_event_to_legacy(&event)))
          == Some(ExitWarningCommand::ExitNow)
    });
    if escape || exit_now {
      break;
    }
    if let Some(next_frame) = scheduler.deadline(Some(30))
      && now < next_frame
    {
      services.async_runtime.wait_until(next_frame.min(deadline));
      continue;
    }
    scheduler.begin(now, Some(30));

    services.layers.begin_frame(&services.layout);
    services
      .layers
      .clear_group_layers(crate::host_engine::services::LayerGroupId::DEFAULT_SESSION);
    services
      .layers
      .clear_group_layers(crate::host_engine::services::LayerGroupId::HOST_CHROME);
    services
      .layers
      .clear_group_layers(crate::host_engine::services::LayerGroupId::OVERLAY);
    services
      .layers
      .clear_group_layers(crate::host_engine::services::LayerGroupId::SYSTEM_POPUP);
    let layer = services.layers.ensure_primary_layer(
      crate::host_engine::services::LayerGroupId::OVERLAY,
      crate::host_engine::services::LayerBand::Overlay,
      60,
      true,
      None,
    );
    ui.render(
      &mut services.render,
      &mut services.layers,
      layer,
      &services.layout,
      &services.i18n,
      mode,
    );
    let force_redraw = services.layers.take_render_requested();
    let dirty_rows = services.compositor.dirty_rows(&services.layers);
    let composed = services.compositor.compose(&services.layers);
    services.layers.clear_dirty_tracking();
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
      services.async_runtime.wait_until(next_frame.min(deadline));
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
    let layer = services.layers.create_layer(spec);
    if popup.bordered {
      services.render.draw_border_rect(
        &mut services.layers,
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
        &mut services.layers,
        layer,
        i32::from(line.x.saturating_sub(rect.x)),
        i32::from(line.y.saturating_sub(rect.y)),
        TextAlign::Left,
        &[line.line],
      );
    }
  }
}
