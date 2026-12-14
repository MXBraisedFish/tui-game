//! Visible page and overlay rendering according to application composition order.

use super::*;
use super::{host_viewport::apply_host_viewport, router::current_objects_mut};
use crate::host_engine::services::UiObjectPoolOwner;

/// Draw the active page and visible overlays in composition order, returning any requested
/// terminal cursor.
///
/// # Arguments
///
/// * `services` - The application services supplied by the lifecycle phase.
/// * `world` - The application-owned runtime state.
/// * `context` - The state and services needed for the operation.
/// * `game_warning_seconds_left` - The game warning seconds left.
pub(super) fn route_render(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  context: &mut RuntimeUiContext<'_>,
  game_warning_seconds_left: u8,
) -> Option<(u16, u16)> {
  let RuntimeUiContext {
    home_ui,
    settings_ui,
    display_settings_ui,
    screensaver_list_ui,
    security_settings_ui,
    storage_management_ui,
    storage_management_clear_ui,
    storage_management_export_ui,
    storage_management_view_ui,
    language_select_ui,
    terminal_check_ui,
    mods_ui,
    game_list_ui,
    game_package_ui,
    screensaver_package_ui,
    input_demo_ui,
    window_size_ui,
    game_warning_ui,
    clear_warning_ui,
    cover_continue_ui,
    export_settings_ui,
    screenshot_capture_ui,
    exit_warning_ui,
    screensaver_overlay_ui,
    export_loading_ui,
    language_loading_ui,
    top_toolbar,
    pending_screenshot_saves,
    ..
  } = context;
  let image_queue = pending_screenshot_saves.len();
  let image_progress = pending_screenshot_saves
    .iter()
    .min_by_key(|(task_id, _)| task_id.0)
    .map(|(_, save)| save.progress);
  if let Some(OverlayKind::WindowSizeWarning) = world.state.current_overlay_kind() {
    apply_host_viewport(services, false);
    let runtime = world.state.runtime().unwrap();
    let overlay = runtime.overlays().top().unwrap();
    let req_w = overlay.render.required_width;
    let req_h = overlay.render.required_height;
    let term = services.layout.physical_size();

    window_size_ui.objects_mut().begin_render();
    window_size_ui
      .objects()
      .prepare_canvas(&mut services.canvas, &services.layout);
    window_size_ui.render(
      &mut services.render,
      &mut services.canvas,
      &services.layout,
      &services.i18n,
      &services.hit_area,
      req_w,
      req_h,
      term.width,
      term.height,
      world.state.is_host_mode(),
      runtime.overlays().get(OverlayKind::Screensaver).is_some(),
    );
    return None;
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::ScreenshotCapture) {
    apply_host_viewport(services, false);
    screenshot_capture_ui.render(
      &mut services.render,
      &mut services.canvas,
      &services.layout,
      &services.i18n,
    );
    return None;
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::GameWarning) {
    apply_host_viewport(services, false);
    game_warning_ui.objects_mut().begin_render();
    game_warning_ui
      .objects()
      .prepare_canvas(&mut services.canvas, &services.layout);
    game_warning_ui.render(
      &mut services.render,
      &mut services.canvas,
      &services.layout,
      &services.i18n,
      game_warning_seconds_left,
    );
    return None;
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::Screensaver) {
    apply_host_viewport(services, false);
    if services.screensaver.has_objects() {
      services.screensaver.with_objects_mut(|objects| {
        objects.ui_mut().begin_render();
        objects
          .ui()
          .prepare_canvas(&mut services.canvas, &services.layout);
      });
      if let Err(error) = services
        .screensaver
        .replay_draw_commands(&mut services.render, &mut services.canvas)
      {
        handle_lua_fault(services, world, error);
      }
    } else {
      screensaver_overlay_ui.objects_mut().begin_render();
      screensaver_overlay_ui
        .objects()
        .prepare_canvas(&mut services.canvas, &services.layout);
      screensaver_overlay_ui.render(
        &mut services.render,
        &mut services.canvas,
        &services.layout,
        &services.i18n,
      );
    }
    return None;
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::LanguageLoading) {
    apply_host_viewport(services, false);
    language_loading_ui.objects_mut().begin_render();
    language_loading_ui
      .objects()
      .prepare_canvas(&mut services.canvas, &services.layout);
    language_loading_ui.render(
      &mut services.render,
      &mut services.canvas,
      &services.layout,
      &services.i18n,
      &services.progress_bar,
      &services.time,
    );
    return None;
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::ExportLoading) {
    apply_host_viewport(services, false);
    export_loading_ui.objects_mut().begin_render();
    export_loading_ui
      .objects()
      .prepare_canvas(&mut services.canvas, &services.layout);
    export_loading_ui.render(
      &mut services.render,
      &mut services.canvas,
      &services.layout,
      &services.i18n,
      &services.progress_bar,
      &services.time,
    );
    return None;
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::ClearWarning) {
    apply_host_viewport(services, false);
    clear_warning_ui.objects_mut().begin_render();
    clear_warning_ui
      .objects()
      .prepare_canvas(&mut services.canvas, &services.layout);
    clear_warning_ui.render(
      &mut services.render,
      &mut services.canvas,
      &services.layout,
      &services.i18n,
      &services.hit_area,
    );
    return None;
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::CoverContinue) {
    apply_host_viewport(services, false);
    let continue_game = services
      .storage
      .continue_package_id()
      .and_then(|slot| services.package.find_by_id(&slot))
      .and_then(|package| package.game.map(|game| game.name))
      .map(|name| services.rich_text.visible_text(&name, None))
      .or_else(|| {
        services
          .storage
          .continue_package_id()
          .map(|slot| slot.mod_id)
      })
      .unwrap_or_default();
    cover_continue_ui.start(continue_game);
    cover_continue_ui.objects_mut().begin_render();
    cover_continue_ui
      .objects()
      .prepare_canvas(&mut services.canvas, &services.layout);
    cover_continue_ui.render(
      &mut services.render,
      &mut services.canvas,
      &services.layout,
      &services.i18n,
      &services.hit_area,
    );
    return None;
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::ExportSettings) {
    apply_host_viewport(services, false);
    export_settings_ui.objects_mut().begin_render();
    export_settings_ui
      .objects()
      .prepare_canvas(&mut services.canvas, &services.layout);
    let input_cursor = export_settings_ui.render(
      &mut services.render,
      &mut services.canvas,
      &services.layout,
      &services.i18n,
      &services.hit_area,
      &services.text_input,
    );
    return input_cursor;
  }

  let show_top_toolbar = services.storage.display_settings_profile().top_toolbar;
  apply_host_viewport(services, show_top_toolbar);

  let lua_game_prepared = world.state.current_ui_kind().is_none() && services.game.is_active();
  if lua_game_prepared && services.game.has_objects() {
    services.game.with_objects_mut(|objects| {
      objects.ui_mut().begin_render();
      objects
        .ui()
        .prepare_canvas(&mut services.canvas, &services.layout);
    });
    if let Err(error) = services
      .game
      .replay_draw_commands(&mut services.render, &mut services.canvas)
    {
      handle_lua_fault(services, world, error);
      return None;
    }
  }

  if world.state.current_ui_kind() == Some(UiNodeKind::ScreensaverList) {
    screensaver_list_ui.prepare_surfaces(
      &services.layout,
      &services.i18n,
      &services.text_input,
      &services.scroll_box,
      &services.package,
      &services.storage,
      &mut services.log,
    );
  }
  if world.state.current_ui_kind() == Some(UiNodeKind::GameKeyBindings) {
    settings_ui.key_bindings_mut().game_mut().prepare_surfaces(
      &services.layout,
      &services.i18n,
      &services.text_input,
      &services.scroll_box,
    );
  }
  if world.state.current_ui_kind() == Some(UiNodeKind::ScreenshotSettings) {
    settings_ui
      .screenshot_recording_mut()
      .screenshot_settings_mut()
      .prepare_surfaces(&services.scroll_box, &services.layout, &services.i18n);
  }
  if world.state.current_ui_kind() == Some(UiNodeKind::RecordingSettings) {
    settings_ui
      .screenshot_recording_mut()
      .recording_settings_mut()
      .prepare_surfaces(&services.scroll_box, &services.layout, &services.i18n);
  }
  if world.state.current_ui_kind() == Some(UiNodeKind::ScreenshotList) {
    settings_ui
      .screenshot_recording_mut()
      .screenshot_list_mut()
      .prepare_surfaces(
        &services.layout,
        &services.i18n,
        &services.text_input,
        &services.scroll_box,
      );
  }
  if world.state.current_ui_kind() == Some(UiNodeKind::RecordingList) {
    settings_ui
      .screenshot_recording_mut()
      .recording_list_mut()
      .prepare_surfaces(
        &services.layout,
        &services.i18n,
        &services.text_input,
        &services.scroll_box,
      );
  }

  if world.state.current_ui_kind() == Some(UiNodeKind::ExitWarning) {
    exit_warning_ui.objects_mut().begin_render();
    exit_warning_ui
      .objects()
      .prepare_canvas(&mut services.canvas, &services.layout);
  } else if !lua_game_prepared
    && let Some(objects) = current_objects_mut(
      world,
      home_ui,
      settings_ui,
      display_settings_ui,
      screensaver_list_ui,
      security_settings_ui,
      storage_management_ui,
      storage_management_clear_ui,
      storage_management_export_ui,
      storage_management_view_ui,
      language_select_ui.as_deref_mut(),
      terminal_check_ui,
      mods_ui,
      game_list_ui,
      game_package_ui,
      screensaver_package_ui,
      input_demo_ui,
    )
  {
    objects.begin_render();
    objects.prepare_canvas(&mut services.canvas, &services.layout);
  }

  let mut input_cursor = None;
  match world.state.current_ui_kind() {
    Some(UiNodeKind::Home) => {
      refresh_continue(
        services,
        home_ui,
        world.state.current_overlay_kind().is_none(),
      );
      home_ui.render(
        &mut services.render,
        &mut services.canvas,
        &services.layout,
        &services.i18n,
        &services.hit_area,
      );
    }
    Some(UiNodeKind::Settings) => {
      settings_ui.render(
        &mut services.render,
        &mut services.canvas,
        &services.layout,
        &services.i18n,
        &services.hit_area,
      );
    }
    Some(UiNodeKind::KeyBindings) => {
      settings_ui.key_bindings_mut().render(
        &mut services.render,
        &mut services.canvas,
        &services.layout,
        &services.i18n,
        &services.hit_area,
      );
    }
    Some(UiNodeKind::GlobalKeyBindings) => {
      settings_ui.key_bindings_mut().global_mut().render(
        &mut services.render,
        &mut services.canvas,
        &services.layout,
        &services.i18n,
        &services.hit_area,
      );
    }
    Some(UiNodeKind::GameKeyBindings) => {
      input_cursor = settings_ui.key_bindings_mut().game_mut().render(
        &mut services.render,
        &mut services.canvas,
        &services.layout,
        &services.i18n,
        &services.hit_area,
        &services.text_input,
        &services.scroll_box,
      );
    }
    Some(UiNodeKind::DisplaySettings) => {
      display_settings_ui.render(
        &mut services.render,
        &mut services.canvas,
        &services.layout,
        &services.i18n,
        &services.hit_area,
      );
    }
    Some(UiNodeKind::ToolbarCustom) => {
      input_cursor = display_settings_ui.custom_mut().render(
        &mut services.render,
        &mut services.canvas,
        &services.layout,
        &services.i18n,
        &services.text_input,
      );
    }
    Some(UiNodeKind::ScreensaverList) => {
      input_cursor = screensaver_list_ui.render(
        &mut services.render,
        &mut services.canvas,
        &services.layout,
        &services.i18n,
        &services.hit_area,
        &services.text_input,
        &services.scroll_box,
      );
    }
    Some(UiNodeKind::ScreenshotRecording) => {
      settings_ui.screenshot_recording_mut().render(
        &mut services.render,
        &mut services.canvas,
        &services.layout,
        &services.i18n,
        &services.hit_area,
      );
    }
    Some(UiNodeKind::ScreenshotSettings) => {
      input_cursor = settings_ui
        .screenshot_recording_mut()
        .screenshot_settings_mut()
        .render(
          &mut services.render,
          &mut services.canvas,
          &services.layout,
          &services.i18n,
          &services.hit_area,
          &services.text_input,
          &services.scroll_box,
        );
    }
    Some(UiNodeKind::RecordingSettings) => {
      input_cursor = settings_ui
        .screenshot_recording_mut()
        .recording_settings_mut()
        .render(
          &mut services.render,
          &mut services.canvas,
          &services.layout,
          &services.i18n,
          &services.hit_area,
          &services.text_input,
          &services.scroll_box,
        );
    }
    Some(UiNodeKind::ScreenshotList) => {
      input_cursor = settings_ui
        .screenshot_recording_mut()
        .screenshot_list_mut()
        .render(
          &mut services.render,
          &mut services.canvas,
          &services.layout,
          &services.i18n,
          &services.hit_area,
          &services.text_input,
          &services.scroll_box,
        );
    }
    Some(UiNodeKind::RecordingList) => {
      input_cursor = settings_ui
        .screenshot_recording_mut()
        .recording_list_mut()
        .render(
          &mut services.render,
          &mut services.canvas,
          &services.layout,
          &services.i18n,
          &services.hit_area,
          &services.text_input,
          &services.scroll_box,
        );
    }
    Some(UiNodeKind::SecuritySettings) => {
      security_settings_ui.render(
        &mut services.render,
        &mut services.canvas,
        &services.layout,
        &services.i18n,
        &services.hit_area,
      );
    }
    Some(UiNodeKind::StorageManagement) => {
      storage_management_ui.render(
        &mut services.render,
        &mut services.canvas,
        &services.layout,
        &services.i18n,
        &services.hit_area,
      );
    }
    Some(UiNodeKind::StorageManagementClear) => {
      storage_management_clear_ui.render(
        &mut services.render,
        &mut services.canvas,
        &services.layout,
        &services.i18n,
        &services.hit_area,
      );
    }
    Some(UiNodeKind::StorageManagementExport) => {
      storage_management_export_ui.render(
        &mut services.render,
        &mut services.canvas,
        &services.layout,
        &services.i18n,
        &services.hit_area,
      );
    }
    Some(UiNodeKind::StorageManagementView) => {
      storage_management_view_ui.render(
        &mut services.render,
        &mut services.canvas,
        &services.layout,
        &services.i18n,
        &services.hit_area,
        &services.table,
      );
    }
    Some(UiNodeKind::LanguageSelect) => {
      if let Some(ui) = language_select_ui {
        ui.render(
          &mut services.render,
          &mut services.canvas,
          &services.layout,
          &services.i18n,
          &services.hit_area,
        );
      }
    }
    Some(UiNodeKind::Mods) => {
      mods_ui.render(
        &mut services.render,
        &mut services.canvas,
        &services.layout,
        &services.i18n,
        &services.hit_area,
      );
    }
    Some(UiNodeKind::GameList) => {
      let capabilities = services.terminal.capabilities();
      input_cursor = game_list_ui.render(&mut GameListRenderContext {
        render: &mut services.render,
        canvas: &mut services.canvas,
        layout: &services.layout,
        i18n: &services.i18n,
        hit_area: &services.hit_area,
        text_input: &services.text_input,
        scroll_box: &services.scroll_box,
        package: &services.package,
        storage: &services.storage,
        log: &mut services.log,
        mouse_supported: capabilities.mouse,
        truecolor_supported: capabilities.truecolor,
        top_toolbar: services.storage.display_settings_profile().top_toolbar,
      });
    }
    Some(UiNodeKind::GamePackage) => {
      let capabilities = services.terminal.capabilities();
      input_cursor = game_package_ui.render(&mut PackageListRenderContext {
        render: &mut services.render,
        canvas: &mut services.canvas,
        layout: &services.layout,
        i18n: &services.i18n,
        hit_area: &services.hit_area,
        text_input: &services.text_input,
        scroll_box: &services.scroll_box,
        package: &services.package,
        storage: &services.storage,
        log: &mut services.log,
        image: &mut services.image,
        mouse_supported: capabilities.mouse,
        truecolor_supported: capabilities.truecolor,
      });
    }
    Some(UiNodeKind::ScreensaverPackage) => {
      let capabilities = services.terminal.capabilities();
      input_cursor = screensaver_package_ui.render(&mut PackageListRenderContext {
        render: &mut services.render,
        canvas: &mut services.canvas,
        layout: &services.layout,
        i18n: &services.i18n,
        hit_area: &services.hit_area,
        text_input: &services.text_input,
        scroll_box: &services.scroll_box,
        package: &services.package,
        storage: &services.storage,
        log: &mut services.log,
        image: &mut services.image,
        mouse_supported: capabilities.mouse,
        truecolor_supported: capabilities.truecolor,
      });
    }
    Some(UiNodeKind::TerminalCheck) => {
      terminal_check_ui.render(
        &mut services.render,
        &mut services.canvas,
        &services.layout,
        &services.i18n,
      );
    }
    Some(UiNodeKind::InputDemo) => {
      input_demo_ui.render(
        &mut services.render,
        &mut services.canvas,
        &services.layout,
        &services.hit_area,
        &services.progress_bar,
      );
    }
    Some(UiNodeKind::ExitWarning) => {
      if let Some(mode @ (ExitWarningMode::ExportWarning | ExitWarningMode::WaitingForExports)) =
        exit_warning_mode(world)
      {
        let image = (image_queue > 0).then_some((image_queue, image_progress.unwrap_or(0.0)));
        let video_count = services.video.active_export_count();
        let video = (video_count > 0).then(|| {
          (
            video_count,
            services
              .video
              .first_active_progress()
              .map(|progress| progress.ratio)
              .unwrap_or(0.0),
          )
        });
        exit_warning_ui.render(
          &mut services.render,
          &mut services.canvas,
          &services.layout,
          &services.i18n,
          &services.progress_bar,
          &services.hit_area,
          mode,
          image,
          video,
        );
      }
    }
    _ => {}
  }

  if show_top_toolbar {
    let custom_text = (world.state.current_ui_kind() == Some(UiNodeKind::ToolbarCustom))
      .then(|| display_settings_ui.custom_text().to_string());
    top_toolbar.render(
      services,
      image_queue,
      image_progress,
      custom_text.as_deref(),
    );
  }

  input_cursor
}

fn refresh_continue(services: &mut EngineServices, home: &mut HomeUi, visible: bool) {
  let save = services.storage.save_revision();
  let version = (
    save,
    services.storage.package_revision(),
    services.package.snapshot_revision(),
    services.package.bindings_revision(),
    services.i18n.current_language().to_owned(),
    services.package.settled(),
  );
  if home.continue_version.as_ref() != Some(&version)
    || home
      .continue_retry
      .is_some_and(|deadline| std::time::Instant::now() >= deadline)
  {
    home.continue_retry = None;
    home.continue_version = Some(version);
    home.pending_notice = None;
    let Some(id) = services.storage.continue_package_id() else {
      home.set_continue_game_name(None);
      home.continue_notice = None;
      return;
    };
    if !services.package.settled() {
      home.set_continue_game_name(None);
      return;
    }
    let Ok(profile) = services.storage.launch_profile() else {
      home.continue_retry = Some(std::time::Instant::now() + Duration::from_secs(1));
      home.set_continue_game_name(None);
      return;
    };
    let reason = match services.package.find_by_id(&id) {
      None if services.package.invalid_package(&id) => Some("broken"),
      None => Some("missing"),
      Some(_) if !profile.game_enabled(&id) => Some("disabled"),
      Some(info)
        if !info.game.as_ref().is_some_and(|game| game.save)
          || services.package.validate_for_launch(&info).is_err() =>
      {
        Some("broken")
      }
      Some(_) => None,
    };
    if let Some(reason) = reason {
      home.set_continue_game_name(None);
      if home.continue_notice != Some((save, reason)) {
        home.pending_notice = Some(reason);
      }
    } else if let Some(entry) = services.package.entry_by_id(&id) {
      home.continue_notice = None;
      let params = crate::host_engine::services::RichTextParams::from_key_action_maps(
        &entry.key_actions,
        &entry.key_default_actions,
      );
      let title = services.rich_text.parse(&entry.game_name, Some(&params));
      home.set_continue_title(Some(entry.game_name), title.segments);
    }
  }
  if visible
    && let Some(reason) = home.pending_notice
    && services.popup.view().is_none()
    && let Some(id) = services.storage.continue_package_id()
  {
    let text = services
      .i18n
      .get_runtime_text("home", &format!("home.continue_{reason}"))
      .replace("{value:mod_id}", &id.mod_id);
    if services.popup.show(PopupRequest {
      text,
      color: TextColor::Rgb {
        r: 255,
        g: 130,
        b: 85,
      },
      duration: Duration::from_secs(5),
      dismiss_on: vec![PopupDismissEvent::UiInput],
      replaceable: true,
      persistent: false,
    }) {
      home.continue_notice = Some((save, reason));
      home.pending_notice = None;
    }
  }
}

#[cfg(test)]
fn apply_lua_draw_commands(
  render: &mut crate::host_engine::services::RenderService,
  canvas: &mut crate::host_engine::services::CanvasService,
  commands: Vec<tg_service_lua::LuaDrawCommand>,
  objects: &mut tg_service_lua::LuaObjectPool,
) {
  objects
    .replay_draw_commands(render, canvas, commands)
    .unwrap();
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::host_engine::services::{
    CanvasService, ComposedCell, FrameCompositor, LayoutService, RenderService, Size,
  };
  use std::time::{Duration, SystemTime, UNIX_EPOCH};
  use tg_service_lua::{LuaPolicy, LuaService, LuaSessionKind, LuaSessionSpec};

  fn row_text(frame: &crate::host_engine::services::ComposedFrame, y: u16) -> String {
    (0..6)
      .map(|x| match frame.get(x, y).unwrap() {
        ComposedCell::Text(cell) => cell.text.as_str(),
        ComposedCell::Empty => " ",
      })
      .collect()
  }

  #[test]
  fn lua_links_replay_signed_slice_geometry_and_clicks() {
    let nonce = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos();
    struct Deployment(std::path::PathBuf);
    impl Drop for Deployment {
      fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
      }
    }
    let root =
      Deployment(std::env::temp_dir().join(format!("tg-host-link-{}-{nonce}", std::process::id())));
    std::fs::create_dir_all(root.0.join("scripts")).unwrap();
    let entry = root.0.join("scripts/main.lua");
    std::fs::write(
      &entry,
      r#"
      function Init(ctx)
        owner = slice.create(3, 1)
        id = widget.link.create("abcd", "./manual.txt")
      end
      function Render()
        slice.draw(owner, 0, 0)
        widget.link.draw(id, -1, 0, {slice_id=owner})
      end
      function Update(dt) end
      function UpdateFrame(dt, alpha) end
      function HandleEvent(event) end
    "#,
    )
    .unwrap();
    for kind in [LuaSessionKind::Game, LuaSessionKind::Screensaver] {
      let mut session = LuaService::new()
        .create_session(LuaSessionSpec {
          package_id: "host_link".into(),
          session_kind: kind,
          entry_path: entry.clone(),
          fixed_delta: Duration::from_secs_f64(1.0 / 60.0),
          base_size: Size {
            width: 6,
            height: 4,
          },
          continue_data: None,
          best_data: None,
          save_game_enabled: false,
          save_best_enabled: false,
        })
        .unwrap();
      session.render().unwrap();
      let commands = session.take_draw_commands();
      let mut layout = LayoutService::new();
      layout.resize_physical(6, 6);
      layout.set_developer_viewport(crate::host_engine::services::Rect {
        x: 0,
        y: 2,
        width: 6,
        height: 4,
      });
      let mut canvas = CanvasService::new();
      canvas.begin_frame(&layout);
      session.with_objects_mut(|objects| {
        objects.ui_mut().begin_render();objects.ui().prepare_canvas(&mut canvas,&layout);
        apply_lua_draw_commands(&mut RenderService::new(),&mut canvas,commands,objects);
        let mouse=|kind| crate::host_engine::services::MouseEvent{kind,button:Some(crate::host_engine::services::MouseButton::Left),scroll:None,x:0,y:2};
        objects.route_widget_mouse(&canvas,mouse(crate::host_engine::services::MouseEventKind::Press));
        let events=objects.route_widget_mouse(&canvas,mouse(crate::host_engine::services::MouseEventKind::Release));
        assert!(events.iter().any(|data|matches!(data,tg_service_lua::LuaEventData::Hyperlink(event) if event.id==1&&event.link=="./manual.txt")));
      }).unwrap();
      let frame = FrameCompositor::new().compose(&canvas);
      assert_eq!(row_text(&frame, 2), "bcd   ");
      assert_eq!(row_text(&frame, 0), "      ");
      session.stop();
    }
  }

  #[test]
  fn lua_inputs_replay_signed_geometry_in_game_and_screensaver_frames() {
    let nonce = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos();
    let root = std::env::temp_dir().join(format!("tg-host-input-{}-{nonce}", std::process::id()));
    struct Deployment(std::path::PathBuf);
    impl Drop for Deployment {
      fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
      }
    }
    let root = Deployment(root);
    std::fs::create_dir_all(root.0.join("scripts")).unwrap();
    let entry = root.0.join("scripts/main.lua");
    std::fs::write(&entry, r#"
      function Init(ctx)
        id = widget.input.create(4, 2, {text="abcd\nef", mouse=true, input_mode=widget.input.MULTILINE})
      end
      function Render() widget.input.draw(id, -1, -1) end
      function Update(dt) end
      function UpdateFrame(dt, alpha) end
      function HandleEvent(event) end
    "#).unwrap();
    for kind in [LuaSessionKind::Game, LuaSessionKind::Screensaver] {
      let mut session = LuaService::new()
        .create_session(LuaSessionSpec {
          package_id: "host_input".into(),
          session_kind: kind,
          entry_path: entry.clone(),
          fixed_delta: Duration::from_secs_f64(1.0 / 60.0),
          base_size: Size {
            width: 6,
            height: 4,
          },
          continue_data: None,
          best_data: None,
          save_game_enabled: false,
          save_best_enabled: false,
        })
        .unwrap();
      session.render().unwrap();
      let commands = session.take_draw_commands();
      let mut layout = LayoutService::new();
      layout.resize_physical(6, 6);
      layout.set_developer_viewport(crate::host_engine::services::Rect {
        x: 0,
        y: 2,
        width: 6,
        height: 4,
      });
      let mut canvas = CanvasService::new();
      canvas.begin_frame(&layout);
      session
        .with_objects_mut(|objects| {
          objects.ui_mut().begin_render();
          objects.ui().prepare_canvas(&mut canvas, &layout);
          apply_lua_draw_commands(&mut RenderService::new(), &mut canvas, commands, objects);
        })
        .unwrap();
      let frame = FrameCompositor::new().compose(&canvas);
      assert_eq!(row_text(&frame, 2), "f     ");
      assert_eq!(row_text(&frame, 0), "      ");
      session.stop();
    }
  }

  #[test]
  fn lua_hitboxes_replay_in_their_own_pool_and_respect_the_host_viewport() {
    let nonce = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos();
    let root = std::env::temp_dir().join(format!("tg-host-hitbox-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(root.join("scripts")).unwrap();
    let entry = root.join("scripts/main.lua");
    std::fs::write(
      &entry,
      r#"
      function Init(ctx) id = widget.hitbox.create(4, 3) end
      function Update(dt) end
      function UpdateFrame(dt, alpha) end
      function Render() widget.hitbox.draw(id, -2, -1) end
      function HandleEvent(event)
        debug.assert(event.type == "hitbox" and event.data.id == id)
        debug.assert(event.data.x == 1 and event.data.y == 1)
      end
    "#,
    )
    .unwrap();
    for kind in [LuaSessionKind::Game, LuaSessionKind::Screensaver] {
      let mut session = LuaService::new()
        .create_session(LuaSessionSpec {
          package_id: "host_hitbox".into(),
          session_kind: kind,
          entry_path: entry.clone(),
          fixed_delta: Duration::from_secs_f64(1.0 / 60.0),
          base_size: Size {
            width: 6,
            height: 4,
          },
          continue_data: None,
          best_data: None,
          save_game_enabled: false,
          save_best_enabled: false,
        })
        .unwrap();
      session.render().unwrap();
      let commands = session.take_draw_commands();
      let mut layout = LayoutService::new();
      layout.resize_physical(6, 6);
      layout.set_developer_viewport(crate::host_engine::services::Rect {
        x: 0,
        y: 2,
        width: 6,
        height: 4,
      });
      let mut canvas = CanvasService::new();
      canvas.begin_frame(&layout);
      session.with_objects_mut(|objects| {
        objects.ui_mut().begin_render();
        objects.ui().prepare_canvas(&mut canvas, &layout);
        apply_lua_draw_commands(&mut RenderService::new(), &mut canvas, commands, objects);
        let mouse = |x, y| crate::host_engine::services::MouseEvent {
          kind: crate::host_engine::services::MouseEventKind::Press, button: Some(crate::host_engine::services::MouseButton::Left),
          scroll: None, x, y,
        };
        assert!(objects.route_hitbox_mouse(&canvas, mouse(1, 0)).is_empty());
        let events = objects.route_hitbox_mouse(&canvas, mouse(1, 3));
        assert!(events.iter().any(|event| matches!(event, tg_service_lua::LuaEventData::HitArea(data) if data.kind == "pressed" && data.x == 1 && data.y == 1)));
        assert!(!objects.route_hitbox_mouse(&canvas, mouse(2, 3)).iter().any(|event| matches!(event, tg_service_lua::LuaEventData::HitArea(data) if data.kind == "pressed")));
        objects.ui_mut().begin_render();
        assert!(!objects.route_hitbox_mouse(&canvas, mouse(1, 3)).iter().any(|event| matches!(event, tg_service_lua::LuaEventData::HitArea(data) if data.kind == "pressed")));
      }).unwrap();
      let frame = FrameCompositor::new().compose(&canvas);
      assert_eq!((frame.width(), frame.height()), (6, 6));
      assert!((0..6).all(|y| row_text(&frame, y) == "      "));
      session.stop();
    }
    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn lua_slice_draws_are_clipped_in_game_and_screensaver_frames() {
    let suffix = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos();
    let directory = std::env::temp_dir().join(format!(
      "tg_slice_composition_{}_{}",
      std::process::id(),
      suffix
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let entry_path = directory.join("main.lua");
    std::fs::write(
      &entry_path,
      r#"
        function Init(ctx)
          layer = slice.create(10, 5)
        end
        function HandleEvent(event) end
        function Update(dt) end
        function UpdateFrame(dt, alpha) end
        function Render()
          slice.draw(layer, -4, 1)
          draw.text(0, 0, "abcdefghij", { slice_id = layer })
          draw.fill_rect(0, 1, 10, 1, { char = "F", slice_id = layer })
          draw.stroke_rect(0, 2, 10, 3, {
            border_chars = {
              top_left = "A", top = "T", top_right = "C",
              left = "L", right = "R",
              bottom_left = "D", bottom = "B", bottom_right = "E",
            },
            slice_id = layer,
          })
          draw.erase_rect(4, 0, 1, 1, { slice_id = layer })
          draw.text(8, 1, "BASE")
        end
      "#,
    )
    .unwrap();

    for kind in [LuaSessionKind::Game, LuaSessionKind::Screensaver] {
      let mut session = LuaService::with_policy(LuaPolicy::default())
        .create_session(LuaSessionSpec {
          package_id: format!("slice_test_{}", kind.as_str()),
          session_kind: kind,
          entry_path: entry_path.clone(),
          fixed_delta: Duration::from_secs_f64(1.0 / 60.0),
          base_size: Size {
            width: 12,
            height: 6,
          },
          continue_data: None,
          best_data: None,
          save_game_enabled: false,
          save_best_enabled: false,
        })
        .unwrap();
      session
        .with_objects_mut(|objects| objects.begin_frame())
        .unwrap();
      session.render().unwrap();
      let commands = session.take_draw_commands();

      let mut layout = LayoutService::new();
      layout.resize_physical(12, 6);
      let mut canvas = CanvasService::new();
      canvas.begin_frame(&layout);
      session
        .with_objects(|objects| objects.ui().prepare_canvas(&mut canvas, &layout))
        .unwrap();
      session
        .with_objects_mut(|objects| {
          apply_lua_draw_commands(&mut RenderService::new(), &mut canvas, commands, objects)
        })
        .unwrap();
      let frame = FrameCompositor::new().compose(&canvas);

      assert_eq!((frame.width(), frame.height()), (12, 6));
      assert_eq!(row_text(&frame, 1), " fghij");
      assert_eq!(row_text(&frame, 2), "FFFFFF");
      assert_eq!(row_text(&frame, 3), "TTTTTC");
      assert_eq!(row_text(&frame, 4), "     R");
      assert_eq!(row_text(&frame, 5), "BBBBBE");
      let base_tail = (8..12)
        .map(|x| match frame.get(x, 1).unwrap() {
          ComposedCell::Text(cell) => cell.text.as_str(),
          ComposedCell::Empty => " ",
        })
        .collect::<String>();
      assert_eq!(base_tail, "BASE");
    }

    std::fs::remove_dir_all(directory).unwrap();
  }

  #[test]
  fn resume_rechecks_identity_and_preserves_raw_progress() {
    use crate::host_engine::services::{PackageId, PackageSource, PackageType};
    use std::fs;
    let root = std::env::temp_dir().join(format!(
      "tg-resume-{}",
      SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos()
    ));
    fs::create_dir_all(root.join("data/profiles")).unwrap();
    let mut services = EngineServices::for_test(root.clone());
    services.i18n.load_embedded_fallback();
    let mut world = RuntimeWorld::new();
    world.state.enter_runtime();
    let mut home = HomeUi::init(
      &services.hit_area,
      &services.animation,
      &services.random,
      DisplayLogoMode::Classic,
      1,
    );
    let id = PackageId::new(PackageSource::Mod, PackageType::Game, "probe").unwrap();
    let payload = serde_json::json!({"package":"lua","data":{"nested":[1,2,3]}});
    services
      .storage
      .write_continue_game_save(&id, payload.clone(), &mut services.log)
      .unwrap();
    let original = fs::read(services.storage.profile_game_save_path()).unwrap();
    let scan = |services: &mut EngineServices| {
      services
        .package
        .scan_all(&root, &mut services.log, "en_us", "missing: {key}")
    };
    let write = |base: &str, save: bool| {
      let dir = root.join(base).join("probe");
      fs::create_dir_all(dir.join("scripts")).unwrap();
      fs::write(dir.join("package.json"),r#"{"mod_id":"probe","manifest_version":[1],"type":"game","version":"1.0","version_code":1,"api_version":"1.0"}"#).unwrap();
      fs::write(
        dir.join("display.json"),
        r#"{"title":"Probe","description":"Test","author":"Tester"}"#,
      )
      .unwrap();
      fs::write(dir.join("game.json"),serde_json::json!({"name":"Probe","detail":"Test","command":"probe","entry":"main","save_game":save,"language":["en_us"]}).to_string()).unwrap();
      fs::write(
        dir.join("scripts/main.lua"),
        r#"
      function Init(ctx)
        debug.assert(ctx.continue_data.package=="lua")
        debug.assert(ctx.continue_data.data.nested[3]==3)
        debug.assert(ctx.best_data==nil)
        progress=ctx.continue_data
      end
      function SaveGame() return progress end
      function HandleEvent(e) end
      function Update(dt) end
      function UpdateFrame(dt,alpha) end
      function Render() end
    "#,
      )
      .unwrap();
    };
    refresh_continue(&mut services, &mut home, true);
    assert!(services.popup.view().is_none());
    write("scripts/game", true);
    scan(&mut services);
    refresh_continue(&mut services, &mut home, false);
    assert!(services.popup.view().is_none());
    refresh_continue(&mut services, &mut home, true);
    assert!(services.popup.view().is_some());
    services.popup.clear();
    refresh_continue(&mut services, &mut home, true);
    assert!(services.popup.view().is_none());
    write("data/mod/game", false);
    scan(&mut services);
    refresh_continue(&mut services, &mut home, true);
    assert_eq!(home.continue_notice.unwrap().1, "broken");
    services.popup.clear();
    write("data/mod/game", true);
    scan(&mut services);
    services
      .storage
      .update_game_package_state(&id, &mut services.log, |s| s.enabled = false)
      .unwrap();
    refresh_continue(&mut services, &mut home, true);
    assert_eq!(home.continue_notice.unwrap().1, "disabled");
    services
      .storage
      .update_game_package_state(&id, &mut services.log, |s| s.enabled = true)
      .unwrap();
    refresh_continue(&mut services, &mut home, true);
    assert!(home.continue_notice.is_none());
    let path = services.storage.profile_package_state_path();
    let valid = fs::read(&path).unwrap();
    fs::write(&path, "{").unwrap();
    home.continue_version = None;
    refresh_continue(&mut services, &mut home, true);
    assert!(home.continue_retry.is_some());
    fs::write(path, valid).unwrap();
    home.continue_retry = Some(std::time::Instant::now());
    refresh_continue(&mut services, &mut home, true);
    assert!(home.continue_retry.is_none());
    fs::remove_file(root.join("data/mod/game/probe/scripts/main.lua")).unwrap();
    apply_home_command(HomeUiCommand::ContinueGame, &mut services, &mut world);
    assert!(!services.game.is_active());
    assert_eq!(
      fs::read(services.storage.profile_game_save_path()).unwrap(),
      original
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !services.package.settled() {
      for event in services.async_runtime.poll_events() {
        if let crate::host_engine::app::EngineEvent::Package(event) = event {
          services
            .package
            .handle_async_event(event, &mut services.log);
        }
      }
      assert!(std::time::Instant::now() < deadline);
      std::thread::sleep(Duration::from_millis(2));
    }
    write("data/mod/game", true);
    scan(&mut services);
    apply_home_command(HomeUiCommand::ContinueGame, &mut services, &mut world);
    assert!(services.game.is_active());
    assert_eq!(services.game.save_game().unwrap(), Some(payload));
    drop(services);
    fs::remove_dir_all(root).unwrap();
  }
}
