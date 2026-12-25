//! Session-scoped display preferences and toolbar customization routing.

use crate::host_engine::app::host::{
  DomainMask, HostCommand, HostContext, HostEnv, HostEvent, HostRoute, on_demand,
};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, OcclusionScope, RenderSurface, UnitEvent, UnitSpec,
};
use crate::host_engine::services::ui::{
  MenuList, MenuListEvent, MenuListItem, PageScaffold, PageScaffoldSpec, UiHost,
};
use crate::host_engine::services::{
  ActionMapEntry, DisplayFpsLimit, DisplayLogoMode, DisplayOrderMode, DisplaySettingsProfile,
  DisplaySourceMode, EventEnvelope, EventSeq, KeyState, LayerBand, TextDirection, ViewportId,
  WindowEvent, next_event_seq,
};

use super::page::{host_render_context, register_action_map, t};

const UP: &str = "display_settings.up";
const DOWN: &str = "display_settings.down";
const PREVIOUS: &str = "display_settings.previous";
const NEXT: &str = "display_settings.next";
const CONFIRM: &str = "display_settings.confirm";
const CANCEL: &str = "display_settings.back";
const TOOLBAR_CUSTOM_ROW: usize = 2;

/// Display preferences with an in-memory session profile.
pub(crate) struct DisplaySettingsUnit {
  host: UiHost,
  page: PageScaffold,
  menu: MenuList,
  profile: DisplaySettingsProfile,
}

impl DisplaySettingsUnit {
  /// Create the display settings unit.
  pub(crate) fn new() -> Self {
    let mut host = UiHost::new();
    let page = PageScaffold::new(&mut host);
    let menu = MenuList::new(&mut host, Vec::new(), Default::default());
    Self {
      host,
      page,
      menu,
      profile: DisplaySettingsProfile::default(),
    }
  }

  /// Configure the main-slot route.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("display-settings", region, LayerBand::Session, 100)
      .with_occlusion_scope(OcclusionScope::Region(region))
      .with_timing(on_demand())
      .with_ime_lock(true)
  }

  fn action_map() -> [ActionMapEntry; 6] {
    [
      (UP, "Focus previous display setting", &["up", "w"][..]),
      (DOWN, "Focus next display setting", &["down", "s"][..]),
      (
        PREVIOUS,
        "Move left or to the previous value",
        &["left"][..],
      ),
      (NEXT, "Move right or to the next value", &["right"][..]),
      (
        CONFIRM,
        "Apply or open the selected setting",
        &["enter", "space"][..],
      ),
      (CANCEL, "Return to settings", &["esc"][..]),
    ]
    .map(|(action, description, keys)| ActionMapEntry {
      action: action.into(),
      description: description.into(),
      keys: keys.iter().map(|key| vec![(*key).into()]).collect(),
      priority: 0,
    })
  }

  fn refresh_from_env(&mut self, env: &HostEnv) {
    self.profile = env.effective_display_settings();
    self.refresh_items(env);
  }

  fn refresh_items(&mut self, env: &HostEnv) {
    let was_custom_selected = self.menu.selected() == Some(TOOLBAR_CUSTOM_ROW);
    let items = vec![
      MenuListItem::new(t(env, "display_settings", "display_settings.logo.random")).with_value(t(
        env,
        "display_settings",
        logo_mode_key(self.profile.logo_mode),
      )),
      MenuListItem::new(t(
        env,
        "display_settings",
        "display_settings.tool.top_toolbar",
      ))
      .with_value(t(
        env,
        "display_settings",
        if self.profile.top_toolbar {
          "display_settings.tool.top_toolbar.on"
        } else {
          "display_settings.tool.top_toolbar.off"
        },
      )),
      MenuListItem::new(t(
        env,
        "display_settings",
        "display_settings.tool.top_toolbar.custom",
      ))
      .with_enabled(self.profile.top_toolbar),
      MenuListItem::new(t(
        env,
        "display_settings",
        "display_settings.screensaver.source",
      ))
      .with_value(t(
        env,
        "display_settings",
        screensaver_source_key(self.profile.screensaver_source),
      )),
      MenuListItem::new(t(
        env,
        "display_settings",
        "display_settings.screensaver.random",
      ))
      .with_value(t(
        env,
        "display_settings",
        screensaver_order_key(self.profile.screensaver_order),
      )),
      MenuListItem::new(t(
        env,
        "display_settings",
        "display_settings.game_list.source",
      ))
      .with_value(t(
        env,
        "display_settings",
        game_list_source_key(self.profile.game_list_source),
      )),
      MenuListItem::new(t(
        env,
        "display_settings",
        "display_settings.game_list.error",
      ))
      .with_value(t(
        env,
        "display_settings",
        if self.profile.game_list_warnings {
          "display_settings.game_list.error.yes"
        } else {
          "display_settings.game_list.error.no"
        },
      )),
      MenuListItem::new(t(env, "display_settings", "display_settings.game_list.fps")).with_value(
        t(
          env,
          "display_settings",
          fps_limit_key(self.profile.game_list_fps),
        ),
      ),
    ];
    self.menu.set_items(&mut self.host, items);
    if was_custom_selected && !self.profile.top_toolbar {
      self.menu.focus_index(1);
    }
  }

  fn step(&mut self, index: usize, forward: bool) -> bool {
    match index {
      0 => {
        self.profile.logo_mode = if forward {
          self.profile.logo_mode.next()
        } else {
          previous_logo_mode(self.profile.logo_mode)
        };
      }
      1 => self.profile.top_toolbar = !self.profile.top_toolbar,
      2 => return false,
      3 => {
        self.profile.screensaver_source = if forward {
          self.profile.screensaver_source.next()
        } else {
          previous_source(self.profile.screensaver_source)
        };
      }
      4 => {
        self.profile.screensaver_order = if forward {
          self.profile.screensaver_order.next()
        } else {
          previous_order(self.profile.screensaver_order)
        };
      }
      5 => {
        self.profile.game_list_source = if forward {
          self.profile.game_list_source.next()
        } else {
          previous_source(self.profile.game_list_source)
        };
      }
      6 => self.profile.game_list_warnings = !self.profile.game_list_warnings,
      7 => {
        self.profile.game_list_fps = if forward {
          self.profile.game_list_fps.next()
        } else {
          previous_fps(self.profile.game_list_fps)
        };
      }
      _ => return false,
    }
    true
  }

  fn apply_step(&mut self, ctx: &mut HostContext<'_>, index: usize, forward: bool) {
    if self.step(index, forward) {
      let env = ctx.env();
      self.refresh_items(env);
      // TODO(biz-display-settings-persist): Persist through the display settings command.
      ctx.emit_command(HostCommand::ApplySessionDisplaySettings(
        self.profile.clone(),
      ));
      ctx.request_render();
    }
  }

  fn cancel_interactions(&mut self, ctx: &mut HostContext<'_>, sequence: EventSeq, frame: u64) {
    self.host.cancel_interactions(sequence, frame);
    ctx.set_text_input_focus(false);
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for DisplaySettingsUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    self
      .host
      .hit_areas_mut()
      .set_blocker_group(Some(ctx.layer_group()));
    let actions = Self::action_map();
    register_action_map(ctx, &actions);
    self.refresh_from_env(ctx.env());
    ctx.request_render();
  }

  fn handle_event(
    &mut self,
    ctx: &mut HostContext<'_>,
    event: &EventEnvelope<UnitEvent<HostEvent>>,
  ) {
    match &event.payload {
      UnitEvent::Action(action) if action.state == KeyState::Pressed => {
        match action.action.as_str() {
          UP => {
            self.menu.focus_prev();
            ctx.request_render();
          }
          DOWN => {
            self.menu.focus_next();
            ctx.request_render();
          }
          PREVIOUS | NEXT => {
            if let Some(index) = self.menu.selected() {
              let rtl = ctx.env().i18n.text_direction() == TextDirection::Rtl;
              let forward = (action.action == NEXT) != rtl;
              self.apply_step(ctx, index, forward);
            }
          }
          CONFIRM => {
            if let Some(index) = self.menu.activate_selected() {
              if index == TOOLBAR_CUSTOM_ROW {
                ctx.emit_command(HostCommand::PushRoute(HostRoute::ToolbarCustom));
              } else {
                self.apply_step(ctx, index, true);
              }
            }
          }
          CANCEL => ctx.emit_command(HostCommand::PopRoute),
          _ => {}
        }
      }
      UnitEvent::Pointer(pointer) => {
        let envelope = EventEnvelope::new(event.sequence, event.frame, pointer.event);
        let hits = self.host.handle_pointer(&envelope);
        for result in self.menu.handle_hit_events(&hits) {
          match result {
            MenuListEvent::Hovered(_) => ctx.request_render(),
            MenuListEvent::Activated(index) if index == TOOLBAR_CUSTOM_ROW => {
              ctx.emit_command(HostCommand::PushRoute(HostRoute::ToolbarCustom));
            }
            MenuListEvent::Activated(index) => self.apply_step(ctx, index, true),
            MenuListEvent::StepPrev(index) => self.apply_step(ctx, index, false),
            MenuListEvent::StepNext(index) => self.apply_step(ctx, index, true),
          }
        }
        if !self.page.handle_hit_events(&hits).is_empty() {
          ctx.emit_command(HostCommand::PopRoute);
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
        if mask.contains(DomainMask::I18N.union(DomainMask::DISPLAY)) =>
      {
        self.refresh_from_env(ctx.env());
        ctx.request_render();
      }
      UnitEvent::RouteActiveChanged { active: true } | UnitEvent::ViewportChanged { .. } => {
        self.refresh_from_env(ctx.env());
        ctx.request_render();
      }
      _ => {}
    }
  }

  fn render(
    &mut self,
    ctx: &mut HostContext<'_>,
    surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    let env = ctx.env();
    let title = t(env, "display_settings", "display_settings.title");
    let action_type = if self.menu.selected() == Some(TOOLBAR_CUSTOM_ROW) {
      "display_settings.action.type.confirm"
    } else {
      "display_settings.action.type.select"
    };
    let hints = vec![
      t(env, "display_settings", "display_settings.action.select"),
      t(env, "display_settings", action_type),
      t(env, "display_settings", "display_settings.action.back"),
    ];
    let mut render = host_render_context(ctx, surface);
    let layer = render.ensure_primary_layer(0, true, None);
    render.clear_primary_layer();
    self.host.begin_render();
    let body = self
      .page
      .render(
        &mut self.host,
        &mut render,
        layer,
        &PageScaffoldSpec::new(title).with_footer_hints(hints),
      )
      .body_rect;
    let y = body
      .y
      .saturating_add(body.height.saturating_sub(self.menu.height()) / 2);
    self
      .menu
      .render(&mut self.host, &mut render, layer, body.x, y);
    self
      .host
      .end_render(EventSeq(next_event_seq()), render.frame_number);
    None
  }

  fn exit(&mut self, _ctx: &mut HostContext<'_>) {
    self.menu.dispose(&mut self.host);
    self.page.dispose(&mut self.host);
    debug_assert!(self.host.hit_areas().is_empty());
  }
}

fn logo_mode_key(mode: DisplayLogoMode) -> &'static str {
  match mode {
    DisplayLogoMode::Order => "display_settings.logo.random.order",
    DisplayLogoMode::Random => "display_settings.logo.random.random",
    DisplayLogoMode::Classic => "display_settings.logo.random.classic",
    DisplayLogoMode::Neon => "display_settings.logo.random.only.neon",
    DisplayLogoMode::Wave => "display_settings.logo.random.only.wave",
    DisplayLogoMode::Error => "display_settings.logo.random.only.error",
    DisplayLogoMode::Glitch => "display_settings.logo.random.only.glitch",
    DisplayLogoMode::Select => "display_settings.logo.random.only.select",
    DisplayLogoMode::Char => "display_settings.logo.random.only.char",
  }
}

fn previous_logo_mode(value: DisplayLogoMode) -> DisplayLogoMode {
  match value {
    DisplayLogoMode::Order => DisplayLogoMode::Char,
    DisplayLogoMode::Random => DisplayLogoMode::Order,
    DisplayLogoMode::Classic => DisplayLogoMode::Random,
    DisplayLogoMode::Neon => DisplayLogoMode::Classic,
    DisplayLogoMode::Wave => DisplayLogoMode::Neon,
    DisplayLogoMode::Error => DisplayLogoMode::Wave,
    DisplayLogoMode::Glitch => DisplayLogoMode::Error,
    DisplayLogoMode::Select => DisplayLogoMode::Glitch,
    DisplayLogoMode::Char => DisplayLogoMode::Select,
  }
}

fn screensaver_source_key(value: DisplaySourceMode) -> &'static str {
  match value {
    DisplaySourceMode::All => "display_settings.screensaver.source.all",
    DisplaySourceMode::Mod => "display_settings.screensaver.source.mod",
    DisplaySourceMode::Official => "display_settings.screensaver.source.official",
    DisplaySourceMode::No => "display_settings.screensaver.source.no",
  }
}

fn game_list_source_key(value: DisplaySourceMode) -> &'static str {
  match value {
    DisplaySourceMode::All => "display_settings.game_list.source.all",
    DisplaySourceMode::Mod => "display_settings.game_list.source.mod",
    DisplaySourceMode::Official => "display_settings.game_list.source.official",
    DisplaySourceMode::No => "display_settings.game_list.source.no",
  }
}

fn previous_source(value: DisplaySourceMode) -> DisplaySourceMode {
  match value {
    DisplaySourceMode::All => DisplaySourceMode::No,
    DisplaySourceMode::Mod => DisplaySourceMode::All,
    DisplaySourceMode::Official => DisplaySourceMode::Mod,
    DisplaySourceMode::No => DisplaySourceMode::Official,
  }
}

fn screensaver_order_key(value: DisplayOrderMode) -> &'static str {
  match value {
    DisplayOrderMode::Random => "display_settings.screensaver.random.random",
    DisplayOrderMode::Order => "display_settings.screensaver.random.order",
  }
}

fn previous_order(value: DisplayOrderMode) -> DisplayOrderMode {
  match value {
    DisplayOrderMode::Random => DisplayOrderMode::Order,
    DisplayOrderMode::Order => DisplayOrderMode::Random,
  }
}

fn fps_limit_key(value: DisplayFpsLimit) -> &'static str {
  match value {
    DisplayFpsLimit::Fps30 => "display_settings.game_list.fps.30",
    DisplayFpsLimit::Fps60 => "display_settings.game_list.fps.60",
    DisplayFpsLimit::Fps120 => "display_settings.game_list.fps.120",
    DisplayFpsLimit::Unlimited => "display_settings.game_list.fps.unlimited",
  }
}

fn previous_fps(value: DisplayFpsLimit) -> DisplayFpsLimit {
  match value {
    DisplayFpsLimit::Fps30 => DisplayFpsLimit::Unlimited,
    DisplayFpsLimit::Fps60 => DisplayFpsLimit::Fps30,
    DisplayFpsLimit::Fps120 => DisplayFpsLimit::Fps60,
    DisplayFpsLimit::Unlimited => DisplayFpsLimit::Fps120,
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::host_engine::services::Key;

  #[test]
  fn values_step_both_ways_and_disabled_toolbar_custom_is_skipped() {
    let mut scene = super::super::confirm::test_support::Scene::new();
    scene.mount(DisplaySettingsUnit::spec, DisplaySettingsUnit::new());
    assert!(matches!(
      scene.key(Key::Left).commands.as_slice(),
      [(_, HostCommand::ApplySessionDisplaySettings(profile))]
        if profile.logo_mode == DisplayLogoMode::Char
    ));
    assert!(matches!(
      scene.key(Key::Right).commands.as_slice(),
      [(_, HostCommand::ApplySessionDisplaySettings(profile))]
        if profile.logo_mode == DisplayLogoMode::Order
    ));

    scene.key(Key::Down);
    assert!(matches!(
      scene.key(Key::Enter).commands.as_slice(),
      [(_, HostCommand::ApplySessionDisplaySettings(profile))] if !profile.top_toolbar
    ));
    scene.key(Key::Down);
    assert!(matches!(
      scene.key(Key::Enter).commands.as_slice(),
      [(_, HostCommand::ApplySessionDisplaySettings(profile))]
        if profile.screensaver_source == DisplaySourceMode::Mod
    ));
    scene.tiny();
  }

  #[test]
  fn direction_helpers_wrap_every_supported_value() {
    assert_eq!(
      previous_logo_mode(DisplayLogoMode::Order),
      DisplayLogoMode::Char
    );
    assert_eq!(
      previous_source(DisplaySourceMode::All),
      DisplaySourceMode::No
    );
    assert_eq!(
      previous_order(DisplayOrderMode::Random),
      DisplayOrderMode::Order
    );
    assert_eq!(
      previous_fps(DisplayFpsLimit::Fps30),
      DisplayFpsLimit::Unlimited
    );
  }
}
