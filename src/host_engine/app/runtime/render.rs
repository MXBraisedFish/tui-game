//! Visible page and overlay rendering according to application composition order.

use super::host_viewport::apply_host_viewport;
use super::*;
use crate::host_engine::services::{
  CanvasService, LayerBand, LayerGroupId, LayerId, UiObjectPoolOwner,
};
use tg_service_popup::{PopupPriority, PopupSpec};

const OVERLAY_PRIORITY_ORDINARY: u16 = 20;
const OVERLAY_PRIORITY_SCREENSAVER: u16 = 25;
const OVERLAY_PRIORITY_WINDOW_SIZE: u16 = 30;
const OVERLAY_PRIORITY_COPY_MODE: u16 = 40;

pub(crate) fn ensure_host_page_layer(canvas: &mut CanvasService) -> LayerId {
  let layer = canvas.ensure_primary_layer(
    LayerGroupId::HOST_CHROME,
    LayerBand::HostChrome,
    0,
    false,
    None,
  );
  if let Some(slice) = canvas.layer_mut(layer) {
    slice.spec.hit_rank = usize::MAX;
    slice.spec.event_passthrough = true;
  }
  layer
}

pub(crate) fn ensure_overlay_layer(canvas: &mut CanvasService, priority: u16) -> LayerId {
  let layer = canvas.ensure_primary_layer(
    LayerGroupId::OVERLAY,
    LayerBand::Overlay,
    priority,
    true,
    None,
  );
  if let Some(slice) = canvas.layer_mut(layer) {
    slice.spec.hit_rank = usize::MAX;
  }
  layer
}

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
  sessions: &mut HostSessionHost,
  game_warning_seconds_left: u8,
) -> Option<(u16, u16)> {
  sessions.sync_sessions(world, services);

  if let Some(OverlayKind::WindowSizeWarning) = world.state.current_overlay_kind() {
    apply_host_viewport(services, false);
    let runtime = world.state.runtime().unwrap();
    let overlay = runtime.overlays().top().unwrap();
    let req_w = overlay.render.required_width;
    let req_h = overlay.render.required_height;
    let screensaver_active = runtime.overlays().get(OverlayKind::Screensaver).is_some();
    let ctx = services.session_render_context();
    let term = ctx.layout.physical_size();
    let window_size_ui = sessions.window_size.as_mut().unwrap();

    window_size_ui.objects_mut().set_layer_binding(
      LayerGroupId::OVERLAY,
      LayerBand::Overlay,
      OVERLAY_PRIORITY_WINDOW_SIZE,
    );
    window_size_ui.objects_mut().begin_render();
    window_size_ui
      .objects()
      .prepare_canvas(ctx.canvas, ctx.layout);
    let layer = ensure_overlay_layer(ctx.canvas, OVERLAY_PRIORITY_WINDOW_SIZE);
    window_size_ui.render(
      ctx.render,
      ctx.canvas,
      layer,
      ctx.layout,
      ctx.i18n,
      ctx.hit_area,
      req_w,
      req_h,
      term.width,
      term.height,
      world.state.is_host_mode(),
      screensaver_active,
    );
    return None;
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::CopyMode) {
    apply_host_viewport(services, false);
    let ctx = services.session_render_context();
    let layer = ensure_overlay_layer(ctx.canvas, OVERLAY_PRIORITY_COPY_MODE);
    sessions
      .copy_mode
      .as_mut()
      .unwrap()
      .render(ctx.render, ctx.canvas, layer, ctx.layout, ctx.i18n);
    return None;
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::GameWarning) {
    apply_host_viewport(services, false);
    let ctx = services.session_render_context();
    let game_warning_ui = sessions.game_warning.as_mut().unwrap();
    game_warning_ui.objects_mut().set_layer_binding(
      LayerGroupId::OVERLAY,
      LayerBand::Overlay,
      OVERLAY_PRIORITY_ORDINARY,
    );
    game_warning_ui.objects_mut().begin_render();
    game_warning_ui
      .objects()
      .prepare_canvas(ctx.canvas, ctx.layout);
    let layer = ensure_overlay_layer(ctx.canvas, OVERLAY_PRIORITY_ORDINARY);
    game_warning_ui.render(
      ctx.render,
      ctx.canvas,
      layer,
      ctx.layout,
      ctx.i18n,
      game_warning_seconds_left,
    );
    return None;
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::Screensaver) {
    apply_host_viewport(services, false);
    if world.lua_sessions.has_objects(LuaSessionKind::Screensaver) {
      world
        .lua_sessions
        .with_objects_mut(LuaSessionKind::Screensaver, |objects| {
          objects.ui_mut().set_layer_binding(
            LayerGroupId::OVERLAY,
            LayerBand::Overlay,
            OVERLAY_PRIORITY_SCREENSAVER,
          );
          objects.ui_mut().begin_render();
          objects
            .ui()
            .prepare_canvas(&mut services.canvas, &services.layout);
        });
      if let Err(error) = world.lua_sessions.replay_draw_commands(
        LuaSessionKind::Screensaver,
        &mut services.render,
        &mut services.canvas,
      ) {
        handle_lua_fault(services, world, error);
      }
    } else {
      let ctx = services.session_render_context();
      let screensaver_overlay_ui = sessions.screensaver_overlay.as_mut().unwrap();
      screensaver_overlay_ui.objects_mut().set_layer_binding(
        LayerGroupId::OVERLAY,
        LayerBand::Overlay,
        OVERLAY_PRIORITY_SCREENSAVER,
      );
      screensaver_overlay_ui.objects_mut().begin_render();
      screensaver_overlay_ui
        .objects()
        .prepare_canvas(ctx.canvas, ctx.layout);
      let layer = ensure_overlay_layer(ctx.canvas, OVERLAY_PRIORITY_SCREENSAVER);
      screensaver_overlay_ui.render(ctx.render, ctx.canvas, layer, ctx.layout, ctx.i18n);
    }
    return None;
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::LanguageLoading) {
    apply_host_viewport(services, false);
    let ctx = services.session_render_context();
    let language_loading_ui = sessions.language_loading.as_mut().unwrap();
    language_loading_ui.objects_mut().set_layer_binding(
      LayerGroupId::OVERLAY,
      LayerBand::Overlay,
      OVERLAY_PRIORITY_ORDINARY,
    );
    language_loading_ui.objects_mut().begin_render();
    language_loading_ui
      .objects()
      .prepare_canvas(ctx.canvas, ctx.layout);
    let layer = ensure_overlay_layer(ctx.canvas, OVERLAY_PRIORITY_ORDINARY);
    language_loading_ui.render(
      ctx.render,
      ctx.canvas,
      layer,
      ctx.layout,
      ctx.i18n,
      ctx.progress_bar,
      ctx.time,
    );
    return None;
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::ExportLoading) {
    apply_host_viewport(services, false);
    let ctx = services.session_render_context();
    let export_loading_ui = sessions.export_loading.as_mut().unwrap();
    export_loading_ui.objects_mut().set_layer_binding(
      LayerGroupId::OVERLAY,
      LayerBand::Overlay,
      OVERLAY_PRIORITY_ORDINARY,
    );
    export_loading_ui.objects_mut().begin_render();
    export_loading_ui
      .objects()
      .prepare_canvas(ctx.canvas, ctx.layout);
    let layer = ensure_overlay_layer(ctx.canvas, OVERLAY_PRIORITY_ORDINARY);
    export_loading_ui.render(
      ctx.render,
      ctx.canvas,
      layer,
      ctx.layout,
      ctx.i18n,
      ctx.progress_bar,
      ctx.time,
    );
    return None;
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::ClearWarning) {
    apply_host_viewport(services, false);
    let ctx = services.session_render_context();
    let clear_warning_ui = sessions.clear_warning.as_mut().unwrap();
    clear_warning_ui.objects_mut().set_layer_binding(
      LayerGroupId::OVERLAY,
      LayerBand::Overlay,
      OVERLAY_PRIORITY_ORDINARY,
    );
    clear_warning_ui.objects_mut().begin_render();
    clear_warning_ui
      .objects()
      .prepare_canvas(ctx.canvas, ctx.layout);
    let layer = ensure_overlay_layer(ctx.canvas, OVERLAY_PRIORITY_ORDINARY);
    clear_warning_ui.render(
      ctx.render,
      ctx.canvas,
      layer,
      ctx.layout,
      ctx.i18n,
      ctx.hit_area,
    );
    return None;
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::CoverContinue) {
    apply_host_viewport(services, false);
    let ctx = services.session_render_context();
    let continue_game = ctx
      .storage
      .continue_package_id()
      .and_then(|slot| ctx.package.find_by_id(&slot))
      .and_then(|package| package.game.map(|game| game.name))
      .map(|name| ctx.rich_text.visible_text(&name, None))
      .or_else(|| ctx.storage.continue_package_id().map(|slot| slot.mod_id))
      .unwrap_or_default();
    let cover_continue_ui = sessions.cover_continue.as_mut().unwrap();
    cover_continue_ui.start(continue_game);
    cover_continue_ui.objects_mut().set_layer_binding(
      LayerGroupId::OVERLAY,
      LayerBand::Overlay,
      OVERLAY_PRIORITY_ORDINARY,
    );
    cover_continue_ui.objects_mut().begin_render();
    cover_continue_ui
      .objects()
      .prepare_canvas(ctx.canvas, ctx.layout);
    let layer = ensure_overlay_layer(ctx.canvas, OVERLAY_PRIORITY_ORDINARY);
    cover_continue_ui.render(
      ctx.render,
      ctx.canvas,
      layer,
      ctx.layout,
      ctx.i18n,
      ctx.hit_area,
    );
    return None;
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::ExportSettings) {
    apply_host_viewport(services, false);
    let ctx = services.session_render_context();
    let export_settings_ui = sessions.export_settings.as_mut().unwrap();
    export_settings_ui.objects_mut().set_layer_binding(
      LayerGroupId::OVERLAY,
      LayerBand::Overlay,
      OVERLAY_PRIORITY_ORDINARY,
    );
    export_settings_ui.objects_mut().begin_render();
    export_settings_ui
      .objects()
      .prepare_canvas(ctx.canvas, ctx.layout);
    let layer = ensure_overlay_layer(ctx.canvas, OVERLAY_PRIORITY_ORDINARY);
    return export_settings_ui.render(
      ctx.render,
      ctx.canvas,
      layer,
      ctx.layout,
      ctx.i18n,
      ctx.hit_area,
      ctx.text_input,
    );
  }

  let show_top_toolbar = services.storage.display_settings_profile().top_toolbar;
  apply_host_viewport(services, show_top_toolbar);

  let lua_game_prepared =
    world.state.current_ui_kind().is_none() && world.lua_sessions.is_active(LuaSessionKind::Game);
  if lua_game_prepared && world.lua_sessions.has_objects(LuaSessionKind::Game) {
    world
      .lua_sessions
      .with_objects_mut(LuaSessionKind::Game, |objects| {
        objects.ui_mut().begin_render();
        objects
          .ui()
          .prepare_canvas(&mut services.canvas, &services.layout);
      });
    if let Err(error) = world.lua_sessions.replay_draw_commands(
      LuaSessionKind::Game,
      &mut services.render,
      &mut services.canvas,
    ) {
      handle_lua_fault(services, world, error);
      return None;
    }
  }

  let mut submitted_previews = false;
  let mut input_cursor = None;

  if !lua_game_prepared {
    let ctx = services.session_render_context();
    if world.state.current_ui_kind() == Some(UiNodeKind::ScreensaverList)
      && let Some(ui) = sessions.screensaver_list.as_mut()
    {
      ui.prepare_surfaces(
        ctx.layout,
        ctx.i18n,
        ctx.text_input,
        ctx.scroll_box,
        ctx.package,
        ctx.storage,
        ctx.log,
      );
    }
    if world.state.current_ui_kind() == Some(UiNodeKind::GameKeyBindings)
      && let Some(ui) = sessions.game_key_bindings.as_mut()
    {
      ui.prepare_surfaces(ctx.layout, ctx.i18n, ctx.text_input, ctx.scroll_box);
    }
    if let Some(objects) = sessions.active_page_pool_mut(world) {
      objects.begin_render();
      objects.prepare_canvas(ctx.canvas, ctx.layout);
    }

    let host_layer = ensure_host_page_layer(ctx.canvas);
    match world.state.current_ui_kind() {
      Some(UiNodeKind::Home) => {
        if let Some(home_ui) = sessions.home.as_mut() {
          refresh_continue(
            ctx.storage,
            ctx.package,
            ctx.i18n,
            ctx.rich_text,
            ctx.popup,
            home_ui,
            world.state.current_overlay_kind().is_none(),
          );
          home_ui.render(
            ctx.render,
            ctx.canvas,
            host_layer,
            ctx.layout,
            ctx.i18n,
            ctx.hit_area,
          );
        }
      }
      Some(UiNodeKind::Settings) => {
        if let Some(ui) = sessions.settings.as_mut() {
          ui.render(
            ctx.render,
            ctx.canvas,
            host_layer,
            ctx.layout,
            ctx.i18n,
            ctx.hit_area,
          );
        }
      }
      Some(UiNodeKind::KeyBindings) => {
        if let Some(ui) = sessions.key_bindings.as_mut() {
          ui.render(
            ctx.render,
            ctx.canvas,
            host_layer,
            ctx.layout,
            ctx.i18n,
            ctx.hit_area,
          );
        }
      }
      Some(UiNodeKind::GlobalKeyBindings) => {
        if let Some(ui) = sessions.global_key_bindings.as_mut() {
          ui.render(
            ctx.render,
            ctx.canvas,
            host_layer,
            ctx.layout,
            ctx.i18n,
            ctx.hit_area,
          );
        }
      }
      Some(UiNodeKind::GameKeyBindings) => {
        if let Some(ui) = sessions.game_key_bindings.as_mut() {
          input_cursor = ui.render(
            ctx.render,
            ctx.canvas,
            host_layer,
            ctx.layout,
            ctx.i18n,
            ctx.hit_area,
            ctx.text_input,
            ctx.scroll_box,
          );
        }
      }
      Some(UiNodeKind::DisplaySettings) => {
        if let Some(ui) = sessions.display_settings.as_mut() {
          ui.render(
            ctx.render,
            ctx.canvas,
            host_layer,
            ctx.layout,
            ctx.i18n,
            ctx.hit_area,
          );
        }
      }
      Some(UiNodeKind::ToolbarCustom) => {
        if let Some(ui) = sessions.toolbar_custom.as_mut() {
          input_cursor = ui.render(
            ctx.render,
            ctx.canvas,
            host_layer,
            ctx.layout,
            ctx.i18n,
            ctx.text_input,
          );
        }
      }
      Some(UiNodeKind::ScreensaverList) => {
        if let Some(ui) = sessions.screensaver_list.as_mut() {
          input_cursor = ui.render(
            ctx.render,
            ctx.canvas,
            host_layer,
            ctx.layout,
            ctx.i18n,
            ctx.hit_area,
            ctx.text_input,
            ctx.scroll_box,
          );
        }
      }
      Some(UiNodeKind::SecuritySettings) => {
        if let Some(ui) = sessions.security_settings.as_mut() {
          ui.render(
            ctx.render,
            ctx.canvas,
            host_layer,
            ctx.layout,
            ctx.i18n,
            ctx.hit_area,
          );
        }
      }
      Some(UiNodeKind::StorageManagement) => {
        if let Some(ui) = sessions.storage_management.as_mut() {
          ui.render(
            ctx.render,
            ctx.canvas,
            host_layer,
            ctx.layout,
            ctx.i18n,
            ctx.hit_area,
          );
        }
      }
      Some(UiNodeKind::StorageManagementClear) => {
        if let Some(ui) = sessions.storage_management_clear.as_mut() {
          ui.render(
            ctx.render,
            ctx.canvas,
            host_layer,
            ctx.layout,
            ctx.i18n,
            ctx.hit_area,
          );
        }
      }
      Some(UiNodeKind::StorageManagementExport) => {
        if let Some(ui) = sessions.storage_management_export.as_mut() {
          ui.render(
            ctx.render,
            ctx.canvas,
            host_layer,
            ctx.layout,
            ctx.i18n,
            ctx.hit_area,
          );
        }
      }
      Some(UiNodeKind::StorageManagementView) => {
        if let Some(ui) = sessions.storage_management_view.as_mut() {
          ui.render(
            ctx.render,
            ctx.canvas,
            host_layer,
            ctx.layout,
            ctx.i18n,
            ctx.hit_area,
            ctx.table,
          );
        }
      }
      Some(UiNodeKind::LanguageSelect) => {
        if let Some(ui) = sessions.language_select.as_mut() {
          ui.render(
            ctx.render,
            ctx.canvas,
            host_layer,
            ctx.layout,
            ctx.i18n,
            ctx.hit_area,
          );
        }
      }
      Some(UiNodeKind::Mods) => {
        if let Some(ui) = sessions.mods.as_mut() {
          ui.render(
            ctx.render,
            ctx.canvas,
            host_layer,
            ctx.layout,
            ctx.i18n,
            ctx.hit_area,
          );
        }
      }
      Some(UiNodeKind::GameList) => {
        if let Some(ui) = sessions.game_list.as_mut() {
          input_cursor = ui.render(&mut GameListRenderContext {
            render: ctx.render,
            canvas: ctx.canvas,
            layer: host_layer,
            layout: ctx.layout,
            i18n: ctx.i18n,
            hit_area: ctx.hit_area,
            text_input: ctx.text_input,
            scroll_box: ctx.scroll_box,
            package: ctx.package,
            storage: ctx.storage,
            log: ctx.log,
            mouse_supported: ctx.mouse_supported,
            truecolor_supported: ctx.truecolor_supported,
            top_toolbar: ctx.storage.display_settings_profile().top_toolbar,
          });
        }
      }
      Some(UiNodeKind::GamePackage) => {
        if let Some(ui) = sessions.game_package.as_mut() {
          input_cursor = ui.render(&mut PackageListRenderContext {
            render: ctx.render,
            canvas: ctx.canvas,
            layer: host_layer,
            layout: ctx.layout,
            i18n: ctx.i18n,
            hit_area: ctx.hit_area,
            text_input: ctx.text_input,
            scroll_box: ctx.scroll_box,
            package: ctx.package,
            storage: ctx.storage,
            log: ctx.log,
            previews: ctx.previews,
            mouse_supported: ctx.mouse_supported,
            truecolor_supported: ctx.truecolor_supported,
          });
          submitted_previews = true;
        }
      }
      Some(UiNodeKind::ScreensaverPackage) => {
        if let Some(ui) = sessions.screensaver_package.as_mut() {
          input_cursor = ui.render(&mut PackageListRenderContext {
            render: ctx.render,
            canvas: ctx.canvas,
            layer: host_layer,
            layout: ctx.layout,
            i18n: ctx.i18n,
            hit_area: ctx.hit_area,
            text_input: ctx.text_input,
            scroll_box: ctx.scroll_box,
            package: ctx.package,
            storage: ctx.storage,
            log: ctx.log,
            previews: ctx.previews,
            mouse_supported: ctx.mouse_supported,
            truecolor_supported: ctx.truecolor_supported,
          });
          submitted_previews = true;
        }
      }
      Some(UiNodeKind::TerminalCheck) => {
        if let Some(ui) = sessions.terminal_check.as_mut() {
          ui.render(ctx.render, ctx.canvas, host_layer, ctx.layout, ctx.i18n);
        }
      }
      Some(UiNodeKind::About) => {}
      _ => {}
    }
  }

  if submitted_previews {
    services
      .package_previews
      .submit_queued(&services.image, &services.async_runtime);
  }

  if show_top_toolbar {
    let custom_text = (world.state.current_ui_kind() == Some(UiNodeKind::ToolbarCustom))
      .then(|| {
        sessions
          .display_settings
          .as_ref()
          .map(|ui| ui.custom_text().to_string())
      })
      .flatten();
    sessions
      .top_toolbar
      .render(services, custom_text.as_deref());
  }

  input_cursor
}

fn refresh_continue(
  storage: &crate::host_engine::services::StorageService,
  package: &crate::host_engine::services::PackageService,
  i18n: &crate::host_engine::services::I18nService,
  rich_text: &crate::host_engine::services::RichTextService,
  popup: &mut crate::host_engine::services::PopupService,
  home: &mut HomeUi,
  visible: bool,
) {
  let save = storage.save_revision();
  let version = (
    save,
    storage.package_revision(),
    package.snapshot_revision(),
    package.bindings_revision(),
    i18n.current_language().to_owned(),
    package.settled(),
  );
  if home.continue_version.as_ref() != Some(&version)
    || home
      .continue_retry
      .is_some_and(|deadline| std::time::Instant::now() >= deadline)
  {
    home.continue_retry = None;
    home.continue_version = Some(version);
    home.pending_notice = None;
    popup.clear_source(CONTINUE_POPUP_SOURCE);
    let Some(id) = storage.continue_package_id() else {
      home.set_continue_game_name(None);
      home.continue_notice = None;
      return;
    };
    if !package.settled() {
      home.set_continue_game_name(None);
      return;
    }
    let Ok(profile) = storage.launch_profile() else {
      home.continue_retry = Some(std::time::Instant::now() + Duration::from_secs(1));
      home.set_continue_game_name(None);
      return;
    };
    let reason = match package.find_by_id(&id) {
      None if package.invalid_package(&id) => Some("broken"),
      None => Some("missing"),
      Some(_) if !profile.game_enabled(&id) => Some("disabled"),
      Some(info)
        if !info.game.as_ref().is_some_and(|game| game.save)
          || package.validate_for_launch(&info).is_err() =>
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
    } else if let Some(entry) = package.entry_by_id(&id) {
      home.continue_notice = None;
      let params = crate::host_engine::services::RichTextParams::from_key_action_maps(
        &entry.key_actions,
        &entry.key_default_actions,
      );
      let title = rich_text.parse(&entry.game_name, Some(&params));
      home.set_continue_title(Some(entry.game_name), title.segments);
    }
  }
  if visible
    && let Some(reason) = home.pending_notice
    && let Some(id) = storage.continue_package_id()
  {
    let text = i18n
      .get_runtime_text("home", &format!("home.continue_{reason}"))
      .replace("{value:mod_id}", &id.mod_id);
    let spec = PopupSpec::plain(
      text,
      TextColor::Rgb {
        r: 255,
        g: 130,
        b: 85,
      },
    )
    .with_lifetime(Duration::from_secs(5), false)
    .with_dismiss(
      vec![PopupDismissEvent::UiInput],
      tg_service_popup::CONDITIONAL_DISMISS_DELAY,
    )
    .with_policy(PopupPriority::Normal, false)
    .with_source(CONTINUE_POPUP_SOURCE);
    if popup.enqueue(spec).id().is_some() {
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
    let refresh = |services: &mut EngineServices, home: &mut HomeUi, active: bool| {
      refresh_continue(
        &services.storage,
        &services.package,
        &services.i18n,
        &services.rich_text,
        &mut services.popup,
        home,
        active,
      );
    };
    refresh(&mut services, &mut home, true);
    assert!(services.popup.view().is_none());
    write("scripts/game", true);
    scan(&mut services);
    refresh(&mut services, &mut home, false);
    assert!(services.popup.view().is_none());
    refresh(&mut services, &mut home, true);
    assert!(services.popup.view().is_some());
    services.popup.clear();
    refresh(&mut services, &mut home, true);
    assert!(services.popup.view().is_none());
    write("data/mod/game", false);
    scan(&mut services);
    refresh(&mut services, &mut home, true);
    assert_eq!(home.continue_notice.unwrap().1, "broken");
    services.popup.clear();
    write("data/mod/game", true);
    scan(&mut services);
    services
      .storage
      .update_game_package_state(&id, &mut services.log, |s| s.enabled = false)
      .unwrap();
    refresh(&mut services, &mut home, true);
    assert_eq!(home.continue_notice.unwrap().1, "disabled");
    services
      .storage
      .update_game_package_state(&id, &mut services.log, |s| s.enabled = true)
      .unwrap();
    refresh(&mut services, &mut home, true);
    assert!(home.continue_notice.is_none());
    let path = services.storage.profile_package_state_path();
    let valid = fs::read(&path).unwrap();
    fs::write(&path, "{").unwrap();
    home.continue_version = None;
    refresh(&mut services, &mut home, true);
    assert!(home.continue_retry.is_some());
    fs::write(path, valid).unwrap();
    home.continue_retry = Some(std::time::Instant::now());
    refresh(&mut services, &mut home, true);
    assert!(home.continue_retry.is_none());
    fs::remove_file(root.join("data/mod/game/probe/scripts/main.lua")).unwrap();
    apply_home_command(HomeUiCommand::ContinueGame, &mut services, &mut world);
    assert!(!world.lua_sessions.is_active(LuaSessionKind::Game));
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
    assert!(world.lua_sessions.is_active(LuaSessionKind::Game));
    assert_eq!(
      world
        .lua_sessions
        .game_mut()
        .map_or(Ok(None), |game| game.save_game())
        .unwrap(),
      Some(payload)
    );
    drop(services);
    fs::remove_dir_all(root).unwrap();
  }
}
