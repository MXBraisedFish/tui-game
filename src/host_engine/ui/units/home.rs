//! Formal home screen with a shared menu, keyboard navigation, and a cell-rendered logo.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::host_engine::app::host::{
  DomainMask, HostCommand, HostContext, HostEnv, HostEvent, HostRoute, on_demand,
};
use crate::host_engine::core::{HostFaultDomain, with_fault_domain};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, FixedRate, NavRepeater, OcclusionPolicy, OcclusionScope, RenderSurface,
  TargetFps, UnitEvent, UnitSpec,
};
use crate::host_engine::services::ui::{
  MenuList, MenuListEvent, MenuListItem, MenuListStyle, UiHost, UiRenderContext,
};
use crate::host_engine::services::{
  ActionMapEntry, DisplayLogoMode, DrawTextParams, EventEnvelope, EventSeq, HOST_VERSION, KeyState,
  LayerBand, LayerId, PopupSpec, RichTextParams, RichTextService, TerminalColor, TextColor,
  TextMode, ViewportId, WindowEvent, measure_draw_text_width, next_event_seq,
};

use super::home_logo::{HomeLogoRenderer, dynamic_mode_for_cursor};
use super::page::{host_render_context, join_rich_fragments, register_action_map};

const CONTINUE_POPUP_SOURCE: &str = "continue";
const MENU_LABELS: [&str; 5] = [
  "home.game_list",
  "home.continue",
  "home.settings",
  "home.about",
  "home.exit",
];
const START_GAME: usize = 0;
const CONTINUE_GAME: usize = 1;
const SETTINGS: usize = 2;
const ABOUT: usize = 3;
const EXIT: usize = 4;

const HOME_RATE: u16 = 60;
const REPEAT_INITIAL_DELAY: Duration = Duration::from_millis(350);
const REPEAT_INTERVAL: Duration = Duration::from_millis(70);
const VERSION_COLOR: TextColor = TextColor::Rgb {
  r: 85,
  g: 87,
  b: 83,
};

const ACTION_UP: &str = "home.focus_up";
const ACTION_DOWN: &str = "home.focus_down";
const ACTION_CONFIRM: &str = "home.confirm";
const ACTION_FOCUS_EXIT: &str = "home.focus_exit";
const ACTION_FOCUS_START: &str = "home.focus_start_game";
const ACTION_FOCUS_CONTINUE: &str = "home.focus_continue_game";
const ACTION_FOCUS_SETTINGS: &str = "home.focus_settings";
const ACTION_FOCUS_ABOUT: &str = "home.focus_about";

impl HomeUnit {
  fn action_map() -> [ActionMapEntry; 8] {
    [
      (ACTION_FOCUS_START, "Focus start game", &["1"][..]),
      (ACTION_FOCUS_CONTINUE, "Focus continue game", &["2"][..]),
      (ACTION_FOCUS_SETTINGS, "Focus settings", &["3"][..]),
      (ACTION_FOCUS_ABOUT, "Focus about", &["4"][..]),
      (ACTION_FOCUS_EXIT, "Focus exit", &["esc"][..]),
      (ACTION_UP, "Focus previous menu item", &["up", "w"][..]),
      (ACTION_DOWN, "Focus next menu item", &["down", "s"][..]),
      (
        ACTION_CONFIRM,
        "Confirm selected menu item",
        &["enter", "space"][..],
      ),
    ]
    .map(|(action, description, keys)| ActionMapEntry {
      action: action.into(),
      description: description.into(),
      keys: keys.iter().map(|&key| vec![key.into()]).collect(),
      priority: 0,
    })
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NavDirection {
  Up,
  Down,
}

/// The full-screen landing page and its private UI state.
pub(crate) struct HomeUnit {
  ui: UiHost,
  menu: MenuList,
  logo: Option<HomeLogoRenderer>,
  repeater: NavRepeater<NavDirection>,
  repeat_armed: bool,
  version: DrawTextParams,
  action_hint: DrawTextParams,
}

impl HomeUnit {
  /// Create a home unit ready to mount in the shell.
  pub(crate) fn new() -> Self {
    let mut ui = UiHost::new();
    let menu = MenuList::new(&mut ui, Vec::new(), MenuListStyle::default());
    let mut version = DrawTextParams::new(0, 0, format!("v{HOST_VERSION}"));
    version.fg = Some(VERSION_COLOR);
    Self {
      ui,
      menu,
      logo: None,
      repeater: NavRepeater::new(REPEAT_INITIAL_DELAY, REPEAT_INTERVAL),
      repeat_armed: false,
      version,
      action_hint: DrawTextParams::default(),
    }
  }

  /// Configure the main-slot home unit.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("home", region, LayerBand::Session, 100)
      .with_occlusion(OcclusionPolicy::Transparent)
      .with_occlusion_scope(OcclusionScope::Region(region))
      .with_timing(on_demand())
      .with_ime_lock(true)
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for HomeUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    // AppShell routes other units. A popup may disappear without a home redraw.
    self
      .ui
      .hit_areas_mut()
      .set_blocker_group(Some(ctx.layer_group()));
    let actions = Self::action_map();
    register_action_map(ctx, &actions);
    let mode = configured_logo_mode(ctx.env_mut());
    let seed = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .map_or(0, |duration| duration.as_nanos() as u64);
    let env = ctx.env();
    let logo = HomeLogoRenderer::new(mode, seed, &env.animation, self.ui.animations_mut());
    let target = if logo.is_animated() {
      TargetFps::limited(HOME_RATE).expect("60 Hz home logo refresh rate")
    } else {
      TargetFps::OnDemand
    };
    self.logo = Some(logo);

    self.sync_localized_content(env);

    ctx.set_target_fps(target);
    ctx.request_render();
  }

  fn handle_event(
    &mut self,
    ctx: &mut HostContext<'_>,
    event: &EventEnvelope<UnitEvent<HostEvent>>,
  ) {
    match &event.payload {
      UnitEvent::Action(action) => match (action.action.as_str(), action.state) {
        (ACTION_UP, state) => self.repeat_action(ctx, NavDirection::Up, state),
        (ACTION_DOWN, state) => self.repeat_action(ctx, NavDirection::Down, state),
        (ACTION_FOCUS_START, KeyState::Pressed) => self.focus_item(ctx, START_GAME),
        (ACTION_FOCUS_CONTINUE, KeyState::Pressed) => self.focus_item(ctx, CONTINUE_GAME),
        (ACTION_FOCUS_SETTINGS, KeyState::Pressed) => self.focus_item(ctx, SETTINGS),
        (ACTION_FOCUS_ABOUT, KeyState::Pressed) => self.focus_item(ctx, ABOUT),
        (ACTION_FOCUS_EXIT, KeyState::Pressed) => self.focus_item(ctx, EXIT),
        (ACTION_CONFIRM, KeyState::Pressed) => {
          if let Some(index) = self.menu.activate_selected() {
            self.activate(ctx, index);
          }
        }
        _ => {}
      },
      UnitEvent::Pointer(pointer) => {
        let envelope = EventEnvelope::new(event.sequence, event.frame, pointer.event);
        let hits = self.ui.handle_pointer(&envelope);
        let selection = self.menu.selected();
        let mut redraw = false;
        for result in self.menu.handle_hit_events(&hits) {
          match result {
            MenuListEvent::Hovered(_) => redraw = true,
            MenuListEvent::Activated(index) => {
              self.activate(ctx, index);
              redraw |= self.menu.selected() != selection;
            }
            MenuListEvent::StepPrev(_) | MenuListEvent::StepNext(_) => {}
          }
        }
        if redraw {
          ctx.request_render();
        }
      }
      UnitEvent::OcclusionChanged { current, .. } if current.input_blocked => {
        self.cancel_interactions(ctx, event.sequence, event.frame);
      }
      UnitEvent::FocusChanged { focused: false }
      | UnitEvent::RouteActiveChanged { active: false }
      | UnitEvent::Window(WindowEvent::FocusChanged { focused: false }) => {
        self.cancel_interactions(ctx, event.sequence, event.frame);
      }
      UnitEvent::Custom(HostEvent::DomainChanged(mask))
        if [
          DomainMask::I18N,
          DomainMask::SAVES,
          DomainMask::PACKAGES,
          DomainMask::PACKAGE_STATE,
        ]
        .iter()
        .any(|domain| mask.contains(*domain)) =>
      {
        self.sync_localized_content(ctx.env());
        ctx.request_render();
      }
      UnitEvent::RouteActiveChanged { active: true } => {
        // A covered page receives no custom events, so resolve the current save on return.
        self.sync_localized_content(ctx.env());
        ctx.request_render();
      }
      UnitEvent::ViewportChanged { .. } => {
        ctx.request_render();
      }
      _ => {}
    }
  }

  fn update(&mut self, ctx: &mut HostContext<'_>, fixed_dt: Duration) {
    if !self.repeat_armed {
      return;
    }
    let count = self.repeater.advance(fixed_dt);
    if let Some(direction) = self.repeater.active().copied().filter(|_| count > 0) {
      let selected = self.menu.selected();
      for _ in 0..count {
        self.move_focus(direction);
      }
      if self.menu.selected() != selected {
        ctx.request_render();
      }
    }
  }

  fn update_frame(&mut self, ctx: &mut HostContext<'_>, frame_dt: Duration, _alpha: f64) {
    self.repeat_armed = self.repeater.active().is_some();
    if let Some(logo) = &mut self.logo
      && logo.update(frame_dt, &ctx.env().animation, self.ui.animations_mut())
    {
      ctx.request_render();
    }
  }

  fn render(
    &mut self,
    ctx: &mut HostContext<'_>,
    surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    let logo = self.logo.as_ref()?;
    with_fault_domain(HostFaultDomain::TerminalRender, || {
      let mut render = host_render_context(ctx, surface);
      let layer = render.ensure_primary_layer(0, true, None);
      render.clear_primary_layer();

      let logo_size = logo.template_size();
      let menu_height = self.menu.height();
      let total_height = logo_size.height + 2 + menu_height + 2 + 1 + 1;
      let logo_y = render.middle_y(total_height);
      let logo_x = render.center_x(logo_size.width);
      let menu_y = logo_y + logo_size.height + 2;
      let version_y = menu_y + menu_height + 2;

      self.ui.begin_render();
      logo
        .render(
          render.layers,
          layer,
          (logo_x, logo.render_y(logo_y)),
          render.effect,
        )
        .expect("apply home logo effects to its primary layer");
      self
        .menu
        .render(&mut self.ui, &mut render, layer, 0, menu_y);
      draw_centered(&mut render, layer, &mut self.version, version_y);
      self.action_hint.text_direction = render.text_direction;
      draw_centered(&mut render, layer, &mut self.action_hint, version_y + 2);
      self
        .ui
        .end_render(EventSeq(next_event_seq()), render.frame_number);
    });
    None
  }

  fn exit(&mut self, _ctx: &mut HostContext<'_>) {
    self.menu.dispose(&mut self.ui);
  }
}

impl HomeUnit {
  fn move_focus(&mut self, direction: NavDirection) {
    match direction {
      NavDirection::Up => self.menu.focus_prev(),
      NavDirection::Down => self.menu.focus_next(),
    };
  }

  fn focus_item(&mut self, ctx: &mut HostContext<'_>, index: usize) {
    if self.menu.selected() != Some(index) && self.menu.focus_index(index) {
      ctx.request_render();
    }
  }

  fn repeat_action(&mut self, ctx: &mut HostContext<'_>, direction: NavDirection, state: KeyState) {
    match state {
      KeyState::Pressed if self.repeater.press(direction) => {
        // The first fixed batch can include time elapsed before the press reached the shell.
        self.repeat_armed = false;
        ctx.reset_fixed_accumulator();
        ctx.set_fixed_rate(Some(
          FixedRate::hz(HOME_RATE).expect("60 Hz home navigation rate"),
        ));
        self.move_focus(direction);
        ctx.request_render();
      }
      KeyState::Released => {
        if self.repeater.release(&direction) {
          self.stop_repeat(ctx);
        }
      }
      _ => {}
    }
  }

  fn activate(&self, ctx: &mut HostContext<'_>, index: usize) {
    match index {
      START_GAME => ctx.emit_command(HostCommand::PushRoute(HostRoute::GameList)),
      CONTINUE_GAME => ctx.emit_command(continue_command(ctx.env())),
      SETTINGS => ctx.emit_command(HostCommand::PushRoute(HostRoute::Settings)),
      ABOUT => ctx.emit_command(HostCommand::ShowStubToast {
        todo_tag: "about",
        detail: "About".into(),
      }),
      EXIT => ctx.emit_command(HostCommand::Quit),
      _ => unreachable!("the home menu exposes only its five registered items"),
    }
  }

  fn stop_repeat(&mut self, ctx: &mut HostContext<'_>) {
    self.repeater.clear();
    self.repeat_armed = false;
    ctx.set_fixed_rate(None);
  }

  fn cancel_interactions(&mut self, ctx: &mut HostContext<'_>, seq: EventSeq, frame: u64) {
    self.stop_repeat(ctx);
    self.ui.cancel_interactions(seq, frame);
  }

  fn sync_localized_content(&mut self, env: &HostEnv) {
    let actions = Self::action_map();
    let mut items =
      MENU_LABELS.map(|key| MenuListItem::new(env.i18n.get_runtime_text("home", key)));
    let saved = env.storage.continue_package_id();
    let item = &mut items[CONTINUE_GAME];
    item.enabled = saved.is_some();
    if let Some(id) = saved {
      let title = env
        .package
        .entry_by_id(&id)
        .map(|entry| {
          let params =
            RichTextParams::from_key_action_maps(&entry.key_actions, &entry.key_default_actions);
          RichTextService::new().visible_text(&entry.game_name, TextMode::Auto, Some(&params))
        })
        .unwrap_or(id.mod_id);
      let name = continue_title(&title);
      if !name.is_empty() {
        // Substitution keeps a package name literal after its own markup has been resolved.
        let mut params = RichTextParams::default();
        params.values.insert("game".into(), name);
        item.label = format!(
          "f%{}",
          join_rich_fragments([item.label.as_str(), "{value:game}"], " - ")
        );
        item.rich_params = Some(params);
      }
    }
    items[EXIT].selected_fg = Some(TextColor::Terminal(TerminalColor::BrightRed));
    self.menu.set_items(&mut self.ui, Vec::from(items));
    self.action_hint = action_hint(env, &actions);
  }
}

fn continue_title(title: &str) -> String {
  let line = title.split(['\r', '\n']).next().unwrap_or_default();
  if tg_core_unicode::display_width(line) <= 12 {
    return line.to_owned();
  }
  let mut remaining = 9;
  let mut visible = String::new();
  for (grapheme, columns) in tg_core_unicode::grapheme_columns(line) {
    if columns > remaining {
      break;
    }
    remaining -= columns;
    visible.push_str(grapheme);
  }
  visible.push_str("...");
  visible
}

fn continue_command(env: &HostEnv) -> HostCommand {
  let saved = env.storage.continue_package_id();
  let reason = match (&saved, env.storage.launch_profile()) {
    (Some(id), Ok(profile)) => match env.package.find_by_id(id) {
      None if env.package.invalid_package(id) => "home.continue_broken",
      None => "home.continue_missing",
      Some(_) if !profile.game_enabled(id) => "home.continue_disabled",
      Some(info)
        if !info.game.as_ref().is_some_and(|game| game.save)
          || env.package.validate_for_launch(&info).is_err() =>
      {
        "home.continue_broken"
      }
      Some(_) => return HostCommand::LaunchContinueGame,
    },
    _ => "home.continue_unavailable",
  };
  let mut params = RichTextParams::default();
  if let Some(id) = saved {
    params.values.insert("mod_id".into(), id.mod_id);
  }
  let mut spec = PopupSpec::error(env.i18n.get_runtime_text("home", reason))
    .with_source(CONTINUE_POPUP_SOURCE)
    .with_duration(Duration::from_secs(5));
  spec.text_mode = TextMode::Auto;
  spec.rich_text_params = Some(params);
  HostCommand::ShowPopup(spec)
}

fn configured_logo_mode(env: &mut HostEnv) -> DisplayLogoMode {
  let mut profile = env.effective_display_settings();
  if profile.logo_mode != DisplayLogoMode::Order {
    return profile.logo_mode;
  }
  let mode = dynamic_mode_for_cursor(profile.logo_sequence_cursor);
  profile.logo_sequence_cursor = profile.logo_sequence_cursor.wrapping_add(1);
  // Keep the ordered logo cursor in this session along with other display previews.
  env.session_display_override = Some(profile);
  mode
}

fn action_hint(env: &HostEnv, actions: &[ActionMapEntry]) -> DrawTextParams {
  let [focus, select, confirm] = [
    "home.action.focus",
    "home.action.select",
    "home.action.confirm",
  ]
  .map(|key| env.i18n.get_runtime_text("home", key));
  let text = join_rich_fragments([focus.as_str(), select.as_str(), confirm.as_str()], "  ");
  let mut hint = DrawTextParams::new(0, 0, text);
  hint.text_mode = TextMode::Rich;
  hint.text_direction = env.i18n.text_direction();
  hint.fg = Some(VERSION_COLOR);
  hint.params = Some(RichTextParams::from_action_map(actions, "home."));
  hint
}

fn draw_centered(
  render: &mut UiRenderContext<'_>,
  layer: LayerId,
  params: &mut DrawTextParams,
  y: u16,
) {
  params.x = render.center_x(measure_draw_text_width(params));
  params.y = y;
  render.render.draw_text(render.layers, layer, params);
}

#[cfg(test)]
mod tests {
  use std::time::{Duration, Instant};

  use super::*;
  use crate::host_engine::app::EngineServices;
  use crate::host_engine::app::host::{HostRegions, HostShell, close_scene, spawn};
  use crate::host_engine::services::app_shell::{ShellServices, UnitId};
  use crate::host_engine::services::{
    EventSeq, FrameService, FunnelInputEvent, InputBackendKind, InputFrameEvent, Key,
    KeyTransition, KeyTransitionKind, ModifiersState, MouseButton, MouseEventKind, PackageId,
    PackageSource, PackageType, PointerEvent, Sequenced, next_event_seq,
  };
  use crate::host_engine::ui::units::WindowSizeWarningUnit;

  fn with_home(
    logo_mode: DisplayLogoMode,
    setup: impl FnOnce(&mut EngineServices, &std::path::Path),
    test: impl FnOnce(&mut EngineServices, HostRegions, &mut HostShell, UnitId, Instant),
  ) {
    let root = std::env::temp_dir().join(format!(
      "tg-home-unit-{}-{}",
      std::process::id(),
      next_event_seq(),
    ));
    std::fs::create_dir_all(root.join("data/profiles")).unwrap();
    let mut services = EngineServices::for_test(root.clone());
    services.env.i18n.load_embedded_fallback();
    let mut profile = services.env.storage.display_settings_profile().clone();
    profile.logo_mode = logo_mode;
    services
      .env
      .storage
      .write_display_settings_profile(&profile, &mut services.env.log)
      .unwrap();
    setup(&mut services, &root);

    let now = Instant::now();
    services.frames = FrameService::new(now);
    services.layout.resize_physical(120, 40);
    let regions = HostRegions::initialize(&mut services.layout, false);
    let mut shell = HostShell::new();
    let home = spawn(
      &mut shell,
      &mut services,
      HomeUnit::spec(regions.main_slot),
      HomeUnit::new(),
    );
    test(&mut services, regions, &mut shell, home, now);
    close_scene(&mut shell, &mut services);
    drop(services);
    std::fs::remove_dir_all(root).unwrap();
  }

  fn push_key(
    services: &mut EngineServices,
    shell: &mut HostShell,
    key: Key,
    kind: KeyTransitionKind,
  ) {
    services.input.begin_frame();
    services.input.push_funnel_event(Sequenced {
      seq: EventSeq(next_event_seq()),
      event: FunnelInputEvent::Key(KeyTransition {
        key,
        kind,
        modifiers: ModifiersState::default(),
        source: InputBackendKind::Mock,
        synthetic: false,
      }),
    });
    services.input.poll();
    shell.sync_input_actions(
      &mut ShellServices {
        layout: &mut services.layout,
        layers: &mut services.layers,
        actions: &mut services.actions,
        frames: &mut services.frames,
      },
      &services.input,
    );
  }

  fn step(
    services: &mut EngineServices,
    shell: &mut HostShell,
    at: Instant,
    frame_events: &[Sequenced<InputFrameEvent>],
  ) -> crate::host_engine::services::app_shell::StepOutcome<HostCommand> {
    shell.step_tick(
      at,
      &mut ShellServices {
        layout: &mut services.layout,
        layers: &mut services.layers,
        actions: &mut services.actions,
        frames: &mut services.frames,
      },
      &mut services.env,
      frame_events,
      vec![],
      &[],
    )
  }

  fn rendered_rows(services: &EngineServices, shell: &HostShell, id: UnitId) -> Vec<String> {
    let layer = services.layers.layer(primary(services, shell, id)).unwrap();
    layer
      .buffer
      .cells_slice()
      .chunks_exact(usize::from(layer.buffer.width()))
      .map(|row| row.iter().map(|cell| cell.text.as_str()).collect())
      .collect()
  }

  fn primary(services: &EngineServices, shell: &HostShell, id: UnitId) -> LayerId {
    let group = shell.unit_layer_group(id).unwrap();
    services.layers.primary_layer(group).unwrap()
  }

  fn selected_marker_row(services: &EngineServices, shell: &HostShell, id: UnitId) -> usize {
    rendered_rows(services, shell, id)
      .iter()
      .position(|row| row.contains('❯'))
      .expect("one selected menu row")
  }

  fn install_probe(root: &std::path::Path, category: &str) {
    let dir = root.join(category).join("probe");
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(
          dir.join("package.json"),
          r#"{"mod_id":"probe","manifest_version":[1],"type":"game","version":"1.0","version_code":1,"api_version":"1.0"}"#,
        )
        .unwrap();
    std::fs::write(
      dir.join("display.json"),
      r#"{"title":"Probe","description":"Test","author":"Tester"}"#,
    )
    .unwrap();
    std::fs::write(
          dir.join("game.json"),
          r#"{"name":"Probe","detail":"Test","command":"probe","entry":"main","save_game":true,"language":["en_us"]}"#,
        )
        .unwrap();
    std::fs::write(dir.join("scripts/main.lua"), "return {}").unwrap();
  }

  #[test]
  fn continue_title_clips_only_at_display_column_and_grapheme_boundaries() {
    assert_eq!(continue_title("一二三四五六\r\nignored"), "一二三四五六");
    assert_eq!(continue_title("一二三四五六七"), "一二三四...");
    assert_eq!(
      continue_title("12345678e\u{301}abcd"),
      "12345678e\u{301}..."
    );
  }

  #[test]
  fn failed_continue_distinguishes_missing_disabled_and_broken_mods_and_keeps_the_save() {
    fn check_failure(env: &HostEnv, reason: &str) {
      let HostCommand::ShowPopup(popup) = continue_command(env) else {
        panic!("invalid continue package must produce a popup");
      };
      assert_eq!(popup.source.as_deref(), Some(CONTINUE_POPUP_SOURCE));
      assert_eq!(popup.duration, Duration::from_secs(5));
      assert_eq!(
        popup.border_color,
        Some(crate::host_engine::services::PopupTone::Error.border_color())
      );
      assert_eq!(popup.text, env.i18n.get_runtime_text("home", reason));
      assert_eq!(popup.rich_text_params.unwrap().values["mod_id"], "probe");
    }
    with_home(
      DisplayLogoMode::Classic,
      |services, root| {
        let env = &mut services.env;
        let id = PackageId::new(PackageSource::Mod, PackageType::Game, "probe").unwrap();
        env
          .storage
          .write_continue_game_save(&id, serde_json::json!({"level": 3}), &mut env.log)
          .unwrap();
        let saved = env.storage.continue_game_save().unwrap();
        check_failure(env, "home.continue_missing");
        install_probe(root, "data/mod/game");
        env
          .package
          .scan_all(root, &mut env.log, "en_us", "missing: {key}");
        env
          .storage
          .set_game_package_enabled(&id, false, &mut env.log)
          .unwrap();
        check_failure(env, "home.continue_disabled");
        env
          .storage
          .set_game_package_enabled(&id, true, &mut env.log)
          .unwrap();
        assert!(matches!(
          continue_command(env),
          HostCommand::LaunchContinueGame
        ));
        std::fs::write(root.join("data/mod/game/probe/game.json"), "invalid").unwrap();
        check_failure(env, "home.continue_broken");
        assert_eq!(env.storage.continue_game_save(), Some(saved));
      },
      |services, _, shell, home, now| {
        step(services, shell, now, &[]);
        push_key(services, shell, Key::Num(2), KeyTransitionKind::Press);
        step(services, shell, now, &[]);
        push_key(services, shell, Key::Enter, KeyTransitionKind::Press);
        let outcome = step(services, shell, now, &[]);
        assert!(
          matches!(outcome.commands.as_slice(), [(id, HostCommand::ShowPopup(spec))] if *id == home && spec.source.as_deref() == Some(CONTINUE_POPUP_SOURCE))
        );
      },
    );
  }

  #[test]
  fn continue_requires_a_save_and_resolves_the_actual_package() {
    // Without a continue save, Down from StartGame (row 0) skips Continue (row 1) to Settings (row 2).
    with_home(
      DisplayLogoMode::Classic,
      |_, _| {},
      |services, _, shell, home, now| {
        step(services, shell, now, &[]);
        let start_row = selected_marker_row(services, shell, home);

        push_key(services, shell, Key::Down, KeyTransitionKind::Press);
        step(services, shell, now + Duration::from_millis(10), &[]);
        push_key(services, shell, Key::Down, KeyTransitionKind::Release);
        step(services, shell, now + Duration::from_millis(20), &[]);

        let after_down = selected_marker_row(services, shell, home);
        assert_eq!(after_down, start_row + 2);
      },
    );

    // A valid save makes Continue selectable and keeps the original payload intact.
    with_home(
      DisplayLogoMode::Classic,
      |services, root| {
        install_probe(root, "scripts/game");
        services
          .env
          .package
          .scan_all(root, &mut services.env.log, "en_us", "missing: {key}");
        let id = PackageId::new(PackageSource::Official, PackageType::Game, "probe").unwrap();
        services
          .env
          .storage
          .write_continue_game_save(&id, serde_json::json!({"ok": true}), &mut services.env.log)
          .unwrap();
      },
      |services, _, shell, home, now| {
        step(services, shell, now, &[]);
        let start_row = selected_marker_row(services, shell, home);

        push_key(services, shell, Key::Down, KeyTransitionKind::Press);
        step(services, shell, now + Duration::from_millis(10), &[]);
        push_key(services, shell, Key::Down, KeyTransitionKind::Release);
        step(services, shell, now + Duration::from_millis(20), &[]);

        let after_down = selected_marker_row(services, shell, home);
        assert_eq!(after_down, start_row + 1);
        assert!(rendered_rows(services, shell, home)[after_down].contains("Continue - Probe"));
        push_key(services, shell, Key::Enter, KeyTransitionKind::Press);
        let outcome = step(services, shell, now + Duration::from_millis(30), &[]);
        assert!(
          matches!(outcome.commands.as_slice(),[(id,HostCommand::LaunchContinueGame)] if *id==home)
        );
        assert!(services.env.storage.continue_game_save().is_some());
      },
    );
  }

  #[test]
  fn repeats_navigation_at_60hz_and_clears_repeater_on_input_occlusion() {
    with_home(
      DisplayLogoMode::Classic,
      |_, _| {},
      |services, regions, shell, home, now| {
        step(services, shell, now, &[]);
        let start_row = selected_marker_row(services, shell, home);

        // Hold Down: immediate move lands on Settings (+2), then 60Hz fixed updates repeat after 350ms.
        push_key(services, shell, Key::Down, KeyTransitionKind::Press);
        step(services, shell, now + Duration::from_millis(16), &[]);
        assert_eq!(selected_marker_row(services, shell, home), start_row + 2);
        let clock = shell.unit_clock(home).unwrap();
        assert_eq!(
          services.frames.policy(clock).unwrap().fixed_rate,
          Some(FixedRate::hz(60).unwrap())
        );

        // Advance in 16ms ticks past the 350ms initial delay so one repeat moves to About (+3).
        let mut cursor = now + Duration::from_millis(16);
        for _ in 0..23 {
          cursor += Duration::from_millis(16);
          step(services, shell, cursor, &[]);
        }
        assert_eq!(selected_marker_row(services, shell, home), start_row + 3);

        // Spawn an opaque global overlay to block input; HomeUnit must clear its repeater.
        let overlay = spawn(
          shell,
          services,
          WindowSizeWarningUnit::spec(regions.global_overlay),
          WindowSizeWarningUnit::new(
            95,
            24,
            crate::host_engine::app::host::WindowSizeExitMode::Host,
          ),
        );
        cursor += Duration::from_millis(16);
        step(services, shell, cursor, &[]);
        assert_eq!(services.frames.policy(clock).unwrap().fixed_rate, None);
        // Advance well past multiple repeat intervals while occluded.
        for _ in 0..10 {
          cursor += Duration::from_millis(16);
          step(services, shell, cursor, &[]);
        }

        // Removing the overlay leaves selection unchanged at About (+3) with no stale repeat firing.
        let (mut parts, env) = (
          ShellServices {
            layout: &mut services.layout,
            layers: &mut services.layers,
            actions: &mut services.actions,
            frames: &mut services.frames,
          },
          &mut services.env,
        );
        shell.despawn_unit(overlay, &mut parts, env);
        for _ in 0..10 {
          cursor += Duration::from_millis(16);
          step(services, shell, cursor, &[]);
        }
        assert_eq!(selected_marker_row(services, shell, home), start_row + 3);
      },
    );
  }

  fn pointer(
    kind: MouseEventKind,
    button: Option<MouseButton>,
    y: u16,
  ) -> Sequenced<InputFrameEvent> {
    Sequenced {
      seq: EventSeq(next_event_seq()),
      event: InputFrameEvent::Pointer(PointerEvent {
        kind,
        button,
        position: Some((60, y)),
        scroll: None,
        modifiers: ModifiersState::default(),
      }),
    }
  }

  #[test]
  fn pointer_hover_and_left_click_activate_only_enabled_rows() {
    with_home(
      DisplayLogoMode::Classic,
      |_, _| {},
      |services, _, shell, home, now| {
        step(services, shell, now, &[]);
        let start = selected_marker_row(services, shell, home) as u16;
        let left = Some(MouseButton::Left);
        let disabled = [
          pointer(MouseEventKind::Move, None, start + 1),
          pointer(MouseEventKind::Press, left, start + 1),
          pointer(MouseEventKind::Release, left, start + 1),
        ];
        let outcome = step(services, shell, now + Duration::from_millis(10), &disabled);
        assert!(outcome.commands.is_empty());
        assert_eq!(
          selected_marker_row(services, shell, home),
          usize::from(start)
        );
        let layer = primary(services, shell, home);
        assert_eq!(
          services
            .layers
            .layer_cell(layer, 60, start + 1)
            .unwrap()
            .style
            .foreground,
          Some(VERSION_COLOR)
        );

        let hover = pointer(MouseEventKind::Move, None, start + 2);
        let outcome = step(services, shell, now + Duration::from_millis(20), &[hover]);
        assert!(outcome.commands.is_empty());
        assert_eq!(
          selected_marker_row(services, shell, home),
          usize::from(start + 2)
        );

        let press = pointer(MouseEventKind::Press, left, start + 2);
        assert!(
          step(services, shell, now + Duration::from_millis(30), &[press])
            .commands
            .is_empty()
        );
        let release = pointer(MouseEventKind::Release, left, start + 2);
        let commands = step(services, shell, now + Duration::from_millis(40), &[release]).commands;
        assert!(
          matches!(commands.as_slice(),[(id,HostCommand::PushRoute(HostRoute::Settings))] if *id==home)
        );
        assert_eq!(
          selected_marker_row(services, shell, home),
          usize::from(start + 2)
        );

        let click_exit = [
          pointer(MouseEventKind::Press, left, start + 4),
          pointer(MouseEventKind::Release, left, start + 4),
        ];
        let outcome = step(
          services,
          shell,
          now + Duration::from_millis(50),
          &click_exit,
        );
        assert!(matches!(outcome.commands.as_slice(),[(id,HostCommand::Quit)] if *id==home));
        let selected = services.layers.layer_cell(layer, 60, start + 4).unwrap();
        assert_eq!(
          selected.style.foreground,
          Some(TextColor::Terminal(TerminalColor::BrightRed))
        );
      },
    );
  }

  #[test]
  fn key_bindings_focus_and_confirm_through_the_home_action_layer() {
    with_home(
      DisplayLogoMode::Classic,
      |_, _| {},
      |services, _, shell, home, now| {
        step(services, shell, now, &[]);
        let start = selected_marker_row(services, shell, home);
        let mut time = now;
        for (key, row) in [
          (Key::Num(3), 2),
          (Key::Num(4), 3),
          (Key::Num(1), 0),
          (Key::Num(2), 0),
          (Key::Up, 4),
          (Key::Down, 0),
          (Key::W, 4),
          (Key::S, 0),
          (Key::Esc, 4),
        ] {
          push_key(services, shell, key, KeyTransitionKind::Press);
          time += Duration::from_millis(20);
          assert!(
            step(services, shell, time, &[]).commands.is_empty(),
            "{key:?}"
          );
          assert_eq!(
            selected_marker_row(services, shell, home),
            start + row,
            "{key:?}"
          );
          push_key(services, shell, key, KeyTransitionKind::Release);
          time += Duration::from_millis(1);
          step(services, shell, time, &[]);
          if key == Key::Num(3) {
            push_key(services, shell, Key::Enter, KeyTransitionKind::Press);
            time += Duration::from_millis(20);
            assert!(
              matches!(step(services, shell, time, &[]).commands.as_slice(),[(id,HostCommand::PushRoute(HostRoute::Settings))] if *id==home)
            );
            assert_eq!(selected_marker_row(services, shell, home), start + SETTINGS);
            push_key(services, shell, Key::Enter, KeyTransitionKind::Release);
            time += Duration::from_millis(1);
            step(services, shell, time, &[]);
          }
        }
        push_key(services, shell, Key::Enter, KeyTransitionKind::Press);
        assert!(
          matches!(step(services, shell, time+Duration::from_millis(20), &[]).commands.as_slice(),[(id,HostCommand::Quit)] if *id==home)
        );
      },
    );
  }

  #[test]
  fn focus_loss_cancels_captured_click_and_held_navigation() {
    struct Peer;
    impl AppUnit<HostEnv, HostEvent, HostCommand> for Peer {}

    for host_window in [false, true] {
      with_home(
        DisplayLogoMode::Classic,
        |_, _| {},
        |services, regions, shell, home, now| {
          step(services, shell, now, &[]);
          let start = selected_marker_row(services, shell, home) as u16;
          let left = Some(MouseButton::Left);
          push_key(services, shell, Key::Down, KeyTransitionKind::Press);
          let press = pointer(MouseEventKind::Press, left, start + 2);
          assert!(
            step(services, shell, now + Duration::from_millis(20), &[press])
              .commands
              .is_empty()
          );

          let boundary = if host_window {
            vec![Sequenced {
              seq: EventSeq(next_event_seq()),
              event: InputFrameEvent::Window(WindowEvent::FocusChanged { focused: false }),
            }]
          } else {
            let peer = spawn(
              shell,
              services,
              UnitSpec::new("peer", regions.main_slot, LayerBand::Session, 50)
                .with_timing(on_demand()),
              Peer,
            );
            assert!(shell.focus_unit(
              peer,
              &mut ShellServices {
                layout: &mut services.layout,
                layers: &mut services.layers,
                actions: &mut services.actions,
                frames: &mut services.frames,
              },
              &mut services.env
            ));
            assert_eq!(shell.focused_unit(), Some(peer));
            Vec::new()
          };
          step(services, shell, now + Duration::from_millis(40), &boundary);
          let clock = shell.unit_clock(home).unwrap();
          assert_eq!(services.frames.policy(clock).unwrap().fixed_rate, None);

          let release = pointer(MouseEventKind::Release, left, start + 2);
          let outcome = step(services, shell, now + Duration::from_millis(60), &[release]);
          assert!(outcome.commands.is_empty());
          step(services, shell, now + Duration::from_secs(1), &[]);
          assert_eq!(
            selected_marker_row(services, shell, home),
            usize::from(start + 2)
          );
        },
      );
    }
  }

  #[test]
  fn classic_logo_uses_on_demand_and_dynamic_logo_runs_at_60fps() {
    with_home(
      DisplayLogoMode::Classic,
      |_, _| {},
      |services, _, shell, home, now| {
        let first = step(services, shell, now, &[]);
        assert!(first.should_present);
        assert_eq!(first.next_wakeup_deadline, None);
        let clock = shell.unit_clock(home).unwrap();
        assert_eq!(
          services.frames.policy(clock).unwrap().target_fps,
          TargetFps::OnDemand
        );
        // Idle Classic home does not redraw when no events occur.
        assert!(!step(services, shell, now + Duration::from_millis(50), &[]).should_present);
        let rows = rendered_rows(services, shell, home);
        let version = format!("v{HOST_VERSION}");
        assert_eq!(rows[26].trim(), version);
        assert_eq!(rows[26].find(&version), Some((120 - version.len()) / 2));
        assert!(rows[28].contains("Focus") && rows[28].contains("Confirm"));
        assert!(!rows[28].contains("{key:"));
        let layer = primary(services, shell, home);
        for x in 0..120 {
          let cell = services.layers.layer_cell(layer, x, 28).unwrap();
          if !cell.text.as_str().trim().is_empty() {
            assert_eq!(cell.style.foreground, Some(VERSION_COLOR));
          }
        }
      },
    );

    with_home(
      DisplayLogoMode::Neon,
      |_, _| {},
      |services, _, shell, home, now| {
        assert!(step(services, shell, now, &[]).should_present);
        let clock = shell.unit_clock(home).unwrap();
        assert_eq!(
          services.frames.policy(clock).unwrap().target_fps,
          TargetFps::limited(60).unwrap()
        );
        let layer = primary(services, shell, home);
        let first = services
          .layers
          .layer(layer)
          .unwrap()
          .buffer
          .cells_slice()
          .to_vec();
        assert!(!step(services, shell, now + Duration::from_millis(8), &[]).should_present);
        assert!(step(services, shell, now + Duration::from_millis(20), &[]).should_present);
        assert!(step(services, shell, now + Duration::from_millis(60), &[]).should_present);
        assert_ne!(
          first.as_slice(),
          services.layers.layer(layer).unwrap().buffer.cells_slice()
        );
      },
    );
  }

  #[test]
  fn ordered_logo_resolves_the_saved_mode_and_advances_the_cursor() {
    with_home(
      DisplayLogoMode::Order,
      |services, _| {
        let mut profile = services.env.storage.display_settings_profile().clone();
        profile.logo_sequence_cursor = u64::MAX;
        services
          .env
          .storage
          .write_display_settings_profile(&profile, &mut services.env.log)
          .unwrap();
      },
      |services, _, shell, home, now| {
        assert_eq!(
          services.env.storage.display_settings_profile().logo_mode,
          DisplayLogoMode::Order
        );
        assert_eq!(
          services
            .env
            .storage
            .display_settings_profile()
            .logo_sequence_cursor,
          u64::MAX
        );
        assert_eq!(
          services
            .env
            .effective_display_settings()
            .logo_sequence_cursor,
          0
        );
        assert!(step(services, shell, now, &[]).should_present);
        assert_eq!(
          services
            .frames
            .policy(shell.unit_clock(home).unwrap())
            .unwrap()
            .target_fps,
          TargetFps::limited(60).unwrap()
        );
      },
    );
  }

  #[test]
  fn home_spec_enables_ime_lock_and_renders_without_rich_prefix_leaks() {
    let spec = HomeUnit::spec(ViewportId(1));
    assert!(spec.input.ime_lock);

    with_home(
      DisplayLogoMode::Classic,
      |_, _| {},
      |services, _, shell, home, now| {
        let outcome = step(services, shell, now, &[]);
        assert!(outcome.ime_locked);
        let screen = rendered_rows(services, shell, home).join("\n");
        for expected in ["Start Game", "Continue", "Settings", "About", "Quit"] {
          assert!(screen.contains(expected), "missing {expected}");
        }
        assert!(!screen.contains("f%"), "literal f% leaked:\n{screen}");
      },
    );
  }

  #[test]
  fn parked_home_refreshes_translations_on_route_return_and_domain_change() {
    use crate::host_engine::services::app_shell::UnitTarget;
    use std::collections::HashMap;

    struct SubPage;
    impl AppUnit<HostEnv, HostEvent, HostCommand> for SubPage {}

    with_home(
      DisplayLogoMode::Classic,
      |_, _| {},
      |services, regions, _shell, _home, now| {
        // Re-mount HomeUnit via push_route so route parking/return can be exercised.
        let mut route_shell = HostShell::new();
        let mut parts = ShellServices {
          layout: &mut services.layout,
          layers: &mut services.layers,
          actions: &mut services.actions,
          frames: &mut services.frames,
        };
        let parked_home = route_shell.push_route(
          regions.main_slot,
          HomeUnit::spec(regions.main_slot),
          HomeUnit::new(),
          &mut parts,
          &mut services.env,
        );
        step(services, &mut route_shell, now, &[]);
        assert!(
          rendered_rows(services, &route_shell, parked_home)
            .join("\n")
            .contains("Start Game")
        );

        let mut parts = ShellServices {
          layout: &mut services.layout,
          layers: &mut services.layers,
          actions: &mut services.actions,
          frames: &mut services.frames,
        };
        route_shell.push_route(
          regions.main_slot,
          UnitSpec::new("sub", regions.main_slot, LayerBand::Session, 100).with_timing(on_demand()),
          SubPage,
          &mut parts,
          &mut services.env,
        );

        // Mutate runtime language while HomeUnit is parked.
        services.env.i18n.insert_runtime_namespace(
          "home",
          HashMap::from([
            ("home.game_list".into(), "f%开始游戏".into()),
            ("home.continue".into(), "f%继续游戏".into()),
            ("home.settings".into(), "f%设置".into()),
            ("home.about".into(), "f%关于".into()),
            ("home.exit".into(), "f%退出".into()),
            (
              "home.action.focus".into(),
              "f%{key:home.focus_start_game} 聚焦".into(),
            ),
            (
              "home.action.select".into(),
              "f%{key:home.focus_up} 选择".into(),
            ),
            (
              "home.action.confirm".into(),
              "f%{key:home.confirm} 确认".into(),
            ),
          ]),
        );
        services.env.i18n.set_current_language("zh_cn");

        // Returning to the parked route refreshes menus and action hints without f% leaks.
        let mut parts = ShellServices {
          layout: &mut services.layout,
          layers: &mut services.layers,
          actions: &mut services.actions,
          frames: &mut services.frames,
        };
        route_shell.pop_route(regions.main_slot, &mut parts, &mut services.env);
        step(
          services,
          &mut route_shell,
          now + Duration::from_millis(20),
          &[],
        );
        let zh_screen = rendered_rows(services, &route_shell, parked_home).join("\n");
        assert!(zh_screen.contains("开始游戏"));
        assert!(zh_screen.contains("继续游戏"));
        assert!(zh_screen.contains("确认"));
        assert!(!zh_screen.contains("f%"));

        // Live DomainChanged(I18N) updates active HomeUnit immediately as well.
        services.env.i18n.load_embedded_fallback();
        route_shell.step_tick(
          now + Duration::from_millis(40),
          &mut ShellServices {
            layout: &mut services.layout,
            layers: &mut services.layers,
            actions: &mut services.actions,
            frames: &mut services.frames,
          },
          &mut services.env,
          &[],
          vec![(
            UnitTarget::Broadcast,
            HostEvent::DomainChanged(DomainMask::I18N),
          )],
          &[],
        );
        let en_screen = rendered_rows(services, &route_shell, parked_home).join("\n");
        assert!(en_screen.contains("Start Game"));
        assert!(!en_screen.contains("f%"));
        close_scene(&mut route_shell, services);
      },
    );
  }
}
