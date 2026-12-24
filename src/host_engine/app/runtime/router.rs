//! Input, update, focus, and pointer ownership across dynamic host page and overlay sessions.

use super::*;
use crate::host_engine::services::{
  HitAreaEvent, KeyState, MouseEvent, UiEvent, UiObjectPool, UiObjectPoolOwner,
};

/// Deliver terminal text-editing events to the current page's owned input pool.
pub(super) fn route_text_input_events(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  sessions: &mut HostSessionHost,
) {
  for sequenced in services.input.frame_events().to_vec() {
    match sequenced.event {
      InputFrameEvent::Text(FunnelTextInputEvent::Commit { text, .. }) => {
        if let Some(objects) = sessions.active_page_pool_mut(world) {
          services.text_input.insert_text(objects, &text);
        }
      }
      InputFrameEvent::Text(FunnelTextInputEvent::Edit(command)) => {
        if let Some(key) = edit_command_to_legacy_terminal_key(command)
          && let Some(objects) = sessions.active_page_pool_mut(world)
        {
          services.text_input.route_terminal_key(
            objects,
            &mut services.clipboard.borrow_mut(),
            key,
          );
        }
      }
      InputFrameEvent::Pointer(pointer) => {
        if let Some(mouse) = pointer_event_to_legacy_mouse(pointer) {
          route_component_mouse(services, world, sessions, mouse);
        }
      }
      InputFrameEvent::Window(WindowEvent::FocusChanged { focused: false }) => {
        if let Some(objects) = sessions.active_page_pool_mut(world) {
          services.hit_area.focus_lost(objects);
        }
      }
      _ => {}
    }
    route_component_events(services, world, sessions);
  }
}

/// Deliver actions and pointer events to the active overlay or uncovered page.
pub(super) fn route_input_events(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  sessions: &mut HostSessionHost,
  overlay_actions: Vec<InputActionEvent>,
  page_actions: Vec<InputActionEvent>,
) {
  if world.state.current_overlay_kind().is_some() {
    world.navigation_repeat.clear();
    match world.state.current_overlay_kind() {
      Some(OverlayKind::WindowSizeWarning) => {
        if let Some(ui) = sessions.window_size.as_mut() {
          route_window_size_overlay_events(services, world, ui, overlay_actions);
        }
      }
      Some(OverlayKind::ClearWarning) => {
        let revision = services.storage.package_revision();
        if let Some(ui) = sessions.clear_warning.as_mut() {
          route_clear_warning_overlay_events(services, world, ui);
        }
        if revision != services.storage.package_revision() {
          if let Some(home) = sessions.home.as_mut() {
            home.set_continue_game_name(None);
          }
          sessions.reload_display_settings(services);
        }
      }
      Some(OverlayKind::CoverContinue) => {
        if let Some(ui) = sessions.cover_continue.as_mut() {
          route_cover_continue_overlay_events(services, world, ui, overlay_actions);
        }
      }
      Some(OverlayKind::ExportSettings) => {
        route_export_settings_overlay_events(services, world, sessions, overlay_actions);
      }
      _ => {}
    }
    sessions.sync_sessions(world, services);
    return;
  }

  let input_owner = (
    world.state.current_ui_kind(),
    world.state.current_overlay_kind(),
  );
  let was_text_active = services.text_input.is_active();
  for event in page_actions {
    world.navigation_repeat.observe(
      input_owner.0,
      &event,
      &services.input,
      &services.actions,
      Instant::now(),
    );
    if handle_host_key_action(event.action.as_str(), event.state, world) {
      if world.is_stopped() {
        break;
      }
      continue;
    }
    route_input_event(&UiEvent::Action(event), services, world, sessions);
    route_component_events(services, world, sessions);
    if !was_text_active && services.text_input.is_active() {
      services.input.set_text_input_active(true);
      services.input.suppress_text_for_current_frame();
    }

    if world.is_stopped()
      || input_owner
        != (
          world.state.current_ui_kind(),
          world.state.current_overlay_kind(),
        )
    {
      world.navigation_repeat.clear();
      services.input.clear();
      services.actions.clear_pending();
      sessions.sync_sessions(world, services);
      return;
    }
  }

  let terminal_positions = (world.state.current_ui_kind() == Some(UiNodeKind::TerminalCheck))
    .then(|| {
      sessions
        .terminal_check
        .as_ref()
        .map(|ui| ui.compute_positions(&services.layout, &services.i18n))
    })
    .flatten();
  for sequenced in services.input.frame_events().to_vec() {
    match sequenced.event {
      InputFrameEvent::Pointer(pointer) => {
        let Some(mouse) = pointer_event_to_legacy_mouse(pointer) else {
          continue;
        };
        if matches!(
          mouse.kind,
          crate::host_engine::services::MouseEventKind::Press
            | crate::host_engine::services::MouseEventKind::Scroll
        ) {
          world.navigation_repeat.clear();
        }
        let consumed = route_mouse_and_events(services, world, sessions, mouse);
        if consumed && mouse.kind == crate::host_engine::services::MouseEventKind::Move {
          world.navigation_repeat.clear();
        }
        if !consumed
          && let Some(positions) = terminal_positions.as_ref()
          && let Some(ui) = sessions.terminal_check.as_mut()
        {
          route_terminal_check_mouse_event(&mouse, positions, services, world, ui);
        }
      }
      InputFrameEvent::Window(WindowEvent::FocusChanged { focused: false }) => {
        world.navigation_repeat.clear();
        if let Some(pool) = sessions.active_page_pool_mut(world) {
          services.hit_area.focus_lost(pool);
        }
        route_component_events(services, world, sessions);
      }
      _ => {}
    }
    if world.is_stopped()
      || input_owner
        != (
          world.state.current_ui_kind(),
          world.state.current_overlay_kind(),
        )
    {
      world.navigation_repeat.clear();
      services.input.clear();
      services.actions.clear_pending();
      sessions.sync_sessions(world, services);
      return;
    }
  }
  if !services.text_input.is_active()
    && !services.input.is_raw_key_capture_enabled()
    && let Some(event) = world.navigation_repeat.next(
      input_owner.0,
      &services.input,
      &services.actions,
      Instant::now(),
    )
  {
    route_input_event(&UiEvent::Action(event), services, world, sessions);
    route_component_events(services, world, sessions);
  }
  sessions.sync_sessions(world, services);
}

/// Advance visible page and overlay state and apply resulting application transitions.
pub(super) fn route_update(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  sessions: &mut HostSessionHost,
) {
  let dt = world.clock.delta_time();
  if let Some(overlay) = world.state.current_overlay_kind() {
    match overlay {
      OverlayKind::LanguageLoading => {
        if let Some(ui) = sessions.language_loading.as_mut() {
          ui.update(&services.time, dt);
        }
      }
      OverlayKind::ExportLoading => {
        if let Some(ui) = sessions.export_loading.as_mut() {
          ui.update(&services.time, dt);
        }
      }
      OverlayKind::ClearWarning => {
        if let Some(ui) = sessions.clear_warning.as_mut() {
          ui.update(dt);
        }
      }
      _ => {}
    }
    if overlay != OverlayKind::CopyMode {
      return;
    }
  }

  match world.state.current_ui_kind() {
    Some(UiNodeKind::Home) => {
      if let Some(ui) = sessions.home.as_mut()
        && let Some(command) = ui.update(dt, &services.animation, &services.random)
      {
        apply_home_command(command, services, world);
      }
    }
    Some(UiNodeKind::Settings) => {
      let _ = sessions.settings.as_mut().and_then(|ui| ui.update(dt));
    }
    Some(UiNodeKind::DisplaySettings) => {
      let _ = sessions
        .display_settings
        .as_mut()
        .and_then(|ui| ui.update(dt));
    }
    Some(UiNodeKind::ScreensaverList) => {
      let _ = sessions
        .screensaver_list
        .as_mut()
        .and_then(|ui| ui.update(dt));
    }
    Some(UiNodeKind::StorageManagement) => {
      let _ = sessions
        .storage_management
        .as_mut()
        .and_then(|ui| ui.update(dt));
    }
    Some(UiNodeKind::StorageManagementClear) => {
      let _ = sessions
        .storage_management_clear
        .as_mut()
        .and_then(|ui| ui.update(dt));
    }
    Some(UiNodeKind::StorageManagementExport) => {
      let _ = sessions
        .storage_management_export
        .as_mut()
        .and_then(|ui| ui.update(dt));
    }
    Some(UiNodeKind::StorageManagementView) => {
      if let Some(ui) = sessions.storage_management_view.as_mut() {
        ui.poll_usage(&services.storage, || {
          services.storage.scan_usage(&services.async_runtime)
        });
        ui.update(dt, &services.layout, &services.i18n);
      }
    }
    Some(UiNodeKind::LanguageSelect) => {
      let _ = sessions
        .language_select
        .as_mut()
        .and_then(|ui| ui.update(dt));
    }
    Some(UiNodeKind::Mods) => {
      let _ = sessions.mods.as_mut().and_then(|ui| ui.update(dt));
    }
    Some(UiNodeKind::GameList) => {
      let _ = sessions.game_list.as_mut().and_then(|ui| ui.update(dt));
    }
    Some(UiNodeKind::GamePackage) => {
      let _ = sessions.game_package.as_mut().and_then(|ui| ui.update(dt));
    }
    Some(UiNodeKind::ScreensaverPackage) => {
      let _ = sessions
        .screensaver_package
        .as_mut()
        .and_then(|ui| ui.update(dt));
    }
    Some(UiNodeKind::TerminalCheck) => {
      if let Some(ui) = sessions.terminal_check.as_mut()
        && let Some(command) = ui.update(dt)
      {
        apply_terminal_check_command(command, ui, services, world);
      }
    }
    _ => {}
  }
  route_component_events(services, world, sessions);
  sessions.sync_sessions(world, services);
}

fn route_window_size_overlay_events(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  window_size_ui: &mut WindowSizeWarningUi,
  overlay_actions: Vec<InputActionEvent>,
) {
  for event in overlay_actions {
    if handle_host_key_action(event.action.as_str(), event.state, world) {
      if world.is_stopped() {
        break;
      }
      continue;
    }
    if let Some(cmd) = window_size_ui.handle_event(&UiEvent::Action(event)) {
      apply_window_size_command(cmd, world);
    }
    if world.is_stopped() {
      break;
    }
  }
  for sequenced in services.input.frame_events().to_vec() {
    match sequenced.event {
      InputFrameEvent::Pointer(pointer) => {
        if let Some(mouse) = pointer_event_to_legacy_mouse(pointer) {
          services.hit_area.route_mouse_event(
            window_size_ui.objects_mut(),
            &mut services.text_input,
            &services.layers,
            mouse,
          );
        }
      }
      InputFrameEvent::Window(WindowEvent::FocusChanged { focused: false }) => {
        services.hit_area.focus_lost(window_size_ui.objects_mut());
      }
      _ => {}
    }
    while let Some(event) = window_size_ui.objects_mut().pop_event() {
      if let Some(command) = window_size_ui.handle_event(&event) {
        apply_window_size_command(command, world);
      }
    }
    if world.is_stopped() {
      break;
    }
  }
}

fn route_clear_warning_overlay_events(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  clear_warning_ui: &mut ClearWarningUi,
) {
  if let Some(command) = clear_warning_ui.handle_raw_key_events(&mut services.input) {
    apply_clear_warning_command(command, clear_warning_ui, services, world);
    return;
  }
  for sequenced in services.input.frame_events().to_vec() {
    match sequenced.event {
      InputFrameEvent::Pointer(pointer) => {
        if let Some(mouse) = pointer_event_to_legacy_mouse(pointer) {
          services.hit_area.route_mouse_event(
            clear_warning_ui.objects_mut(),
            &mut services.text_input,
            &services.layers,
            mouse,
          );
        }
      }
      InputFrameEvent::Window(WindowEvent::FocusChanged { focused: false }) => {
        services.hit_area.focus_lost(clear_warning_ui.objects_mut());
      }
      _ => {}
    }
    while let Some(event) = clear_warning_ui.objects_mut().pop_event() {
      if let Some(command) = clear_warning_ui.handle_event(&event) {
        apply_clear_warning_command(command, clear_warning_ui, services, world);
        return;
      }
    }
  }
}

fn route_cover_continue_overlay_events(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  cover_continue_ui: &mut CoverContinueUi,
  overlay_actions: Vec<InputActionEvent>,
) {
  for event in overlay_actions {
    if handle_host_key_action(event.action.as_str(), event.state, world) {
      if world.is_stopped() {
        return;
      }
      continue;
    }
    if let Some(command) = cover_continue_ui.handle_event(&UiEvent::Action(event)) {
      apply_cover_continue_command(command, cover_continue_ui, services, world);
      return;
    }
  }
  for sequenced in services.input.frame_events().to_vec() {
    match sequenced.event {
      InputFrameEvent::Pointer(pointer) => {
        if let Some(mouse) = pointer_event_to_legacy_mouse(pointer) {
          services.hit_area.route_mouse_event(
            cover_continue_ui.objects_mut(),
            &mut services.text_input,
            &services.layers,
            mouse,
          );
        }
      }
      InputFrameEvent::Window(WindowEvent::FocusChanged { focused: false }) => {
        services
          .hit_area
          .focus_lost(cover_continue_ui.objects_mut());
      }
      _ => {}
    }
    while let Some(event) = cover_continue_ui.objects_mut().pop_event() {
      if let Some(command) = cover_continue_ui.handle_event(&event) {
        apply_cover_continue_command(command, cover_continue_ui, services, world);
        return;
      }
    }
  }
}

fn route_component_mouse(
  services: &mut EngineServices,
  world: &RuntimeWorld,
  sessions: &mut HostSessionHost,
  event: MouseEvent,
) -> bool {
  let Some(pool) = sessions.active_page_pool_mut(world) else {
    return false;
  };
  if services
    .scroll_box
    .route_mouse_event(pool, &services.layers, &services.layout, event)
  {
    services.layers.request_render();
    return true;
  }
  services
    .hit_area
    .route_mouse_event(pool, &mut services.text_input, &services.layers, event)
}

fn route_mouse_and_events(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  sessions: &mut HostSessionHost,
  event: MouseEvent,
) -> bool {
  let consumed = route_component_mouse(services, world, sessions, event);
  route_component_events(services, world, sessions);
  consumed
}

fn route_component_events(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  sessions: &mut HostSessionHost,
) {
  loop {
    let event = sessions
      .active_page_pool_mut(world)
      .and_then(UiObjectPool::pop_event);
    let Some(event) = event else { break };
    route_input_event(&event, services, world, sessions);
    if world.is_stopped() {
      break;
    }
  }
}

fn route_input_event(
  event: &UiEvent,
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  sessions: &mut HostSessionHost,
) {
  if matches!(
    event,
    UiEvent::Action(action) if action.state == KeyState::Pressed
  ) || matches!(
    event,
    UiEvent::HitArea(HitAreaEvent::Click { .. } | HitAreaEvent::Press { .. })
  ) {
    services.popup.dismiss(PopupDismissEvent::UiInput);
  }

  if let UiEvent::Action(action) = event
    && handle_host_key_action(action.action.as_str(), action.state, world)
  {
    return;
  }

  match world.state.current_ui_kind() {
    Some(UiNodeKind::Home) => {
      if let Some(command) = sessions.home.as_mut().and_then(|ui| ui.handle_event(event)) {
        apply_home_command(command, services, world);
      }
    }
    Some(UiNodeKind::Settings) => {
      if let Some(command) = sessions
        .settings
        .as_mut()
        .and_then(|ui| ui.handle_event(event))
      {
        apply_settings_command(command, world);
      }
    }
    Some(UiNodeKind::KeyBindings) => {
      if let Some(command) = sessions
        .key_bindings
        .as_mut()
        .and_then(|ui| ui.handle_event(event))
      {
        apply_key_bindings_command(command, world);
      }
    }
    Some(UiNodeKind::GlobalKeyBindings) => {
      if let Some(command) = sessions
        .global_key_bindings
        .as_mut()
        .and_then(|ui| ui.handle_event(event))
      {
        apply_global_key_bindings_command(command, services, world);
      }
    }
    Some(UiNodeKind::GameKeyBindings) => {
      if let Some(ui) = sessions.game_key_bindings.as_mut()
        && let Some(command) = ui.handle_event(event)
      {
        apply_game_key_bindings_command(command, ui, services, world);
      }
    }
    Some(UiNodeKind::DisplaySettings) => {
      if let Some(command) = sessions
        .display_settings
        .as_mut()
        .and_then(|ui| ui.handle_event(event))
      {
        apply_display_settings_command(command, services, world);
      }
    }
    Some(UiNodeKind::ToolbarCustom) => {
      if let Some(ui) = sessions.toolbar_custom.as_mut()
        && let Some(command) = ui.handle_event(event)
      {
        apply_toolbar_custom_command(
          command,
          sessions.display_settings.as_mut(),
          ui,
          services,
          world,
        );
      }
    }
    Some(UiNodeKind::ScreensaverList) => {
      if let Some(ui) = sessions.screensaver_list.as_mut()
        && let Some(command) = ui.handle_event(event)
      {
        apply_screensaver_list_command(command, ui, services, world);
      }
    }
    Some(UiNodeKind::SecuritySettings) => {
      if let Some(ui) = sessions.security_settings.as_mut()
        && let Some(command) = ui.handle_event(event)
      {
        apply_security_settings_command(command, ui, services, world);
      }
    }
    Some(UiNodeKind::StorageManagement) => {
      if let Some(command) = sessions
        .storage_management
        .as_mut()
        .and_then(|ui| ui.handle_event(event))
      {
        apply_storage_management_command(command, world);
      }
    }
    Some(UiNodeKind::StorageManagementClear) => {
      if let Some(command) = sessions
        .storage_management_clear
        .as_mut()
        .and_then(|ui| ui.handle_event(event))
      {
        apply_storage_management_clear_command(command, sessions, services, world);
      }
    }
    Some(UiNodeKind::StorageManagementExport) => {
      if let Some(command) = sessions
        .storage_management_export
        .as_mut()
        .and_then(|ui| ui.handle_event(event))
      {
        apply_storage_management_export_command(command, sessions, services, world);
      }
    }
    Some(UiNodeKind::StorageManagementView) => {
      if let Some(command) = sessions
        .storage_management_view
        .as_mut()
        .and_then(|ui| ui.handle_event(event, &services.i18n))
      {
        apply_storage_management_view_command(command, services, world);
      }
    }
    Some(UiNodeKind::LanguageSelect) => {
      if let Some(command) = sessions
        .language_select
        .as_mut()
        .and_then(|ui| ui.handle_event(event))
      {
        sessions.ensure_overlay(OverlayKind::LanguageLoading, services);
        let loading_ui = sessions.language_loading.as_mut().unwrap();
        apply_language_select_command(
          command,
          services,
          world,
          loading_ui,
          &mut sessions.language_loading_state,
        );
      }
    }
    Some(UiNodeKind::Mods) => {
      if let Some(command) = sessions.mods.as_mut().and_then(|ui| ui.handle_event(event)) {
        apply_mods_command(command, world);
      }
    }
    Some(UiNodeKind::GameList) => {
      if let Some(ui) = sessions.game_list.as_mut()
        && let Some(command) = ui.handle_event(event)
      {
        apply_game_list_command(command, ui, services, world);
      }
    }
    Some(UiNodeKind::GamePackage) => {
      if let Some(ui) = sessions.game_package.as_mut()
        && let Some(command) = ui.handle_event(event)
      {
        apply_game_package_command(command, ui, services, world);
      }
    }
    Some(UiNodeKind::ScreensaverPackage) => {
      if let Some(ui) = sessions.screensaver_package.as_mut()
        && let Some(command) = ui.handle_event(event)
      {
        apply_screensaver_package_command(command, ui, services, world);
      }
    }
    Some(UiNodeKind::TerminalCheck) => {
      if let Some(ui) = sessions.terminal_check.as_mut()
        && let Some(command) = ui.handle_event(event)
      {
        apply_terminal_check_command(command, ui, services, world);
      }
    }
    Some(UiNodeKind::About) => {
      if matches!(event, UiEvent::Action(action) if action.state == KeyState::Pressed && action.action == "about.back")
      {
        world.state.pop_ui_node();
      }
    }
    _ => {}
  }
  sessions.sync_sessions(world, services);
}

/// Apply a host shortcut to copy mode, toolbar, or application navigation state.
pub(super) fn handle_host_key_action(
  action: &str,
  state: KeyState,
  world: &mut RuntimeWorld,
) -> bool {
  match action {
    HOST_KEY_COPY_MODE
    | HOST_KEY_SCREENSAVER
    | HOST_KEY_TOP_TOOLBAR
    | HOST_KEY_TOP_TOOLBAR_SWITCH => true,
    HOST_KEY_FORCE_STOP => {
      if state == KeyState::Pressed {
        world.state.enter_shutdown();
      }
      true
    }
    _ => false,
  }
}

fn route_terminal_check_mouse_event(
  event: &MouseEvent,
  positions: &TerminalCheckLayout,
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  terminal_check_ui: &mut TerminalCheckUi,
) {
  if world.state.current_ui_kind() == Some(UiNodeKind::TerminalCheck)
    && let Some(command) = terminal_check_ui.handle_mouse_event(event, positions)
  {
    apply_terminal_check_command(command, terminal_check_ui, services, world);
  }
}

/// Dispatch export-settings interactions and apply confirmed or cancelled export commands.
pub(super) fn route_export_settings_overlay_events(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  sessions: &mut HostSessionHost,
  overlay_actions: Vec<InputActionEvent>,
) {
  let was_active = services.text_input.is_active();
  for event in overlay_actions {
    if handle_host_key_action(event.action.as_str(), event.state, world) {
      if world.is_stopped() {
        break;
      }
      continue;
    }
    if let Some(command) = sessions
      .export_settings
      .as_mut()
      .and_then(|ui| ui.handle_event(&UiEvent::Action(event)))
    {
      apply_export_settings_for_sessions(command, sessions, services, world);
    }
    if world.is_stopped() {
      break;
    }
  }
  // Suppress same-frame text/edit events when an action just activated the text input so the
  // activating key cannot immediately submit or insert into the field.
  if !was_active && services.text_input.is_active() {
    services.input.set_text_input_active(true);
    services.input.suppress_text_for_current_frame();
  }

  for sequenced in services.input.frame_events().to_vec() {
    let Some(export_settings_ui) = sessions.export_settings.as_mut() else {
      break;
    };
    match sequenced.event {
      InputFrameEvent::Pointer(pointer) => {
        if let Some(mouse) = pointer_event_to_legacy_mouse(pointer) {
          services.hit_area.route_mouse_event(
            export_settings_ui.objects_mut(),
            &mut services.text_input,
            &services.layers,
            mouse,
          );
        }
      }
      InputFrameEvent::Text(FunnelTextInputEvent::Commit { text, .. }) => {
        services
          .text_input
          .insert_text(export_settings_ui.objects_mut(), &text);
      }
      InputFrameEvent::Text(FunnelTextInputEvent::Edit(command)) => {
        if let Some(key) = edit_command_to_legacy_terminal_key(command) {
          services.text_input.route_terminal_key(
            export_settings_ui.objects_mut(),
            &mut services.clipboard.borrow_mut(),
            key,
          );
        }
      }
      InputFrameEvent::Window(WindowEvent::FocusChanged { focused: false }) => {
        services
          .hit_area
          .focus_lost(export_settings_ui.objects_mut());
      }
      _ => {}
    }
    loop {
      let next_event = sessions
        .export_settings
        .as_mut()
        .and_then(|ui| ui.objects_mut().pop_event());
      let Some(event) = next_event else {
        break;
      };
      if let Some(command) = sessions
        .export_settings
        .as_mut()
        .and_then(|ui| ui.handle_event(&event))
      {
        apply_export_settings_for_sessions(command, sessions, services, world);
        return;
      }
    }
    if world.is_stopped() {
      break;
    }
  }
}

/// Deliver terminal editing events to the export-settings overlay input pool.
pub(super) fn route_export_settings_text_input_events(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  sessions: &mut HostSessionHost,
) {
  for sequenced in services.input.frame_events().to_vec() {
    let Some(export_settings_ui) = sessions.export_settings.as_mut() else {
      break;
    };
    match sequenced.event {
      InputFrameEvent::Pointer(pointer) => {
        if let Some(mouse) = pointer_event_to_legacy_mouse(pointer) {
          services.hit_area.route_mouse_event(
            export_settings_ui.objects_mut(),
            &mut services.text_input,
            &services.layers,
            mouse,
          );
        }
      }
      InputFrameEvent::Text(FunnelTextInputEvent::Commit { text, .. }) => {
        services
          .text_input
          .insert_text(export_settings_ui.objects_mut(), &text);
      }
      InputFrameEvent::Text(FunnelTextInputEvent::Edit(command)) => {
        if let Some(key) = edit_command_to_legacy_terminal_key(command) {
          services.text_input.route_terminal_key(
            export_settings_ui.objects_mut(),
            &mut services.clipboard.borrow_mut(),
            key,
          );
        }
      }
      InputFrameEvent::Window(WindowEvent::FocusChanged { focused: false }) => {
        services
          .hit_area
          .focus_lost(export_settings_ui.objects_mut());
      }
      _ => {}
    }
    loop {
      let next_event = sessions
        .export_settings
        .as_mut()
        .and_then(|ui| ui.objects_mut().pop_event());
      let Some(event) = next_event else {
        break;
      };
      if let Some(command) = sessions
        .export_settings
        .as_mut()
        .and_then(|ui| ui.handle_event(&event))
      {
        apply_export_settings_for_sessions(command, sessions, services, world);
        return;
      }
    }
    if world.is_stopped() {
      break;
    }
  }
}

fn apply_export_settings_for_sessions(
  command: ExportSettingsCommand,
  sessions: &mut HostSessionHost,
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
) {
  sessions.ensure_overlay(OverlayKind::ExportLoading, services);
  if let (Some(settings_ui), Some(loading_ui)) = (
    sessions.export_settings.as_mut(),
    sessions.export_loading.as_mut(),
  ) {
    apply_export_settings_command(
      command,
      settings_ui,
      loading_ui,
      &mut sessions.export_loading_state,
      services,
      world,
    );
  }
  sessions.sync_sessions(world, services);
}
