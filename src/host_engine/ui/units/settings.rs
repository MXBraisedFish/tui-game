//! Main settings route with localized navigation.

use std::time::Duration;

use crate::host_engine::app::host::{
  DomainMask, HostCommand, HostContext, HostEnv, HostEvent, HostRoute, on_demand,
};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, FixedRate, NavRepeater, OcclusionScope, RenderSurface, UnitEvent, UnitSpec,
};
use crate::host_engine::services::ui::{
  MenuList, MenuListEvent, MenuListItem, PageScaffold, PageScaffoldSpec, UiHost,
};
use crate::host_engine::services::{
  ActionMapEntry, EventEnvelope, EventSeq, KeyState, LayerBand, ViewportId, WindowEvent,
  next_event_seq,
};

use super::page::{host_render_context, register_action_map, t};

const UP: &str = "settings.up";
const DOWN: &str = "settings.down";
const CONFIRM: &str = "settings.confirm";
const CANCEL: &str = "settings.cancel";
const INITIAL_DELAY: Duration = Duration::from_millis(350);
const REPEAT_INTERVAL: Duration = Duration::from_millis(70);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NavDirection {
  Up,
  Down,
}

/// The settings index and its owned controls.
pub(crate) struct SettingsUnit {
  host: UiHost,
  page: PageScaffold,
  menu: MenuList,
  repeater: NavRepeater<NavDirection>,
  repeat_armed: bool,
}

impl SettingsUnit {
  /// Create the settings unit.
  pub(crate) fn new() -> Self {
    let mut host = UiHost::new();
    let page = PageScaffold::new(&mut host);
    let menu = MenuList::new(&mut host, Vec::new(), Default::default());
    Self {
      host,
      page,
      menu,
      repeater: NavRepeater::new(INITIAL_DELAY, REPEAT_INTERVAL),
      repeat_armed: false,
    }
  }

  /// Configure the main-slot route.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("settings", region, LayerBand::Session, 100)
      .with_occlusion_scope(OcclusionScope::Region(region))
      .with_timing(on_demand())
      .with_ime_lock(true)
  }

  fn action_map() -> [ActionMapEntry; 4] {
    [
      (UP, "Focus previous setting", &["up", "w"][..]),
      (DOWN, "Focus next setting", &["down", "s"][..]),
      (CONFIRM, "Open selected setting", &["enter", "space"][..]),
      (CANCEL, "Return to the previous page", &["esc"][..]),
    ]
    .map(|(action, description, keys)| ActionMapEntry {
      action: action.into(),
      description: description.into(),
      keys: keys.iter().map(|key| vec![(*key).into()]).collect(),
      priority: 0,
    })
  }

  fn refresh(&mut self, env: &HostEnv) {
    let items = [
      "settings.language",
      "settings.key_bindings",
      "settings.mod",
      "settings.storage_management",
      "settings.security_settings",
      "settings.display_settings",
      "settings.screensaver_list",
    ]
    .map(|key| MenuListItem::new(t(env, "settings", key)));
    self.menu.set_items(&mut self.host, Vec::from(items));
  }

  fn move_focus(&mut self, direction: NavDirection) {
    match direction {
      NavDirection::Up => {
        self.menu.focus_prev();
      }
      NavDirection::Down => {
        self.menu.focus_next();
      }
    }
  }

  fn repeat_action(&mut self, ctx: &mut HostContext<'_>, direction: NavDirection, state: KeyState) {
    match state {
      KeyState::Pressed if self.repeater.press(direction) => {
        self.repeat_armed = false;
        ctx.reset_fixed_accumulator();
        ctx.set_fixed_rate(Some(
          FixedRate::hz(60).expect("valid settings navigation rate"),
        ));
        self.move_focus(direction);
        ctx.request_render();
      }
      KeyState::Released if self.repeater.release(&direction) => self.stop_repeat(ctx),
      _ => {}
    }
  }

  fn stop_repeat(&mut self, ctx: &mut HostContext<'_>) {
    self.repeater.clear();
    self.repeat_armed = false;
    ctx.set_fixed_rate(None);
  }

  fn cancel_interactions(&mut self, ctx: &mut HostContext<'_>, sequence: EventSeq, frame: u64) {
    self.stop_repeat(ctx);
    self.host.cancel_interactions(sequence, frame);
  }

  fn route_for(index: usize) -> Option<HostRoute> {
    Some(match index {
      0 => HostRoute::LanguageSelect {
        first_selection: false,
      },
      1 => HostRoute::KeyBindings,
      2 => HostRoute::Mods,
      3 => HostRoute::StorageManagement,
      4 => HostRoute::SecuritySettings,
      5 => HostRoute::DisplaySettings,
      6 => HostRoute::ScreensaverList,
      _ => return None,
    })
  }

  fn activate(&self, ctx: &mut HostContext<'_>, index: usize) {
    if let Some(route) = Self::route_for(index) {
      ctx.emit_command(HostCommand::PushRoute(route));
    }
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for SettingsUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    self
      .host
      .hit_areas_mut()
      .set_blocker_group(Some(ctx.layer_group()));
    let actions = Self::action_map();
    register_action_map(ctx, &actions);
    self.refresh(ctx.env());
    ctx.request_render();
  }

  fn handle_event(
    &mut self,
    ctx: &mut HostContext<'_>,
    event: &EventEnvelope<UnitEvent<HostEvent>>,
  ) {
    match &event.payload {
      UnitEvent::Action(action) => match (action.action.as_str(), action.state) {
        (UP, state) => self.repeat_action(ctx, NavDirection::Up, state),
        (DOWN, state) => self.repeat_action(ctx, NavDirection::Down, state),
        (CONFIRM, KeyState::Pressed) => {
          if let Some(index) = self.menu.activate_selected() {
            self.activate(ctx, index);
          }
        }
        (CANCEL, KeyState::Pressed) => ctx.emit_command(HostCommand::PopRoute),
        _ => {}
      },
      UnitEvent::Pointer(pointer) => {
        let envelope = EventEnvelope::new(event.sequence, event.frame, pointer.event);
        let hits = self.host.handle_pointer(&envelope);
        let previous = self.menu.selected();
        for result in self.menu.handle_hit_events(&hits) {
          match result {
            MenuListEvent::Hovered(_) => ctx.request_render(),
            MenuListEvent::Activated(index) => self.activate(ctx, index),
            MenuListEvent::StepPrev(_) | MenuListEvent::StepNext(_) => {}
          }
        }
        if self.page.handle_hit_events(&hits).iter().any(|_| true) {
          ctx.emit_command(HostCommand::PopRoute);
        }
        if self.menu.selected() != previous {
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
      UnitEvent::Custom(HostEvent::DomainChanged(mask)) if mask.contains(DomainMask::I18N) => {
        self.refresh(ctx.env());
        ctx.request_render();
      }
      UnitEvent::RouteActiveChanged { active: true } | UnitEvent::ViewportChanged { .. } => {
        self.refresh(ctx.env());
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
      let previous = self.menu.selected();
      for _ in 0..count {
        self.move_focus(direction);
      }
      if self.menu.selected() != previous {
        ctx.request_render();
      }
    }
  }

  fn update_frame(&mut self, _ctx: &mut HostContext<'_>, _frame_dt: Duration, _alpha: f64) {
    self.repeat_armed = self.repeater.active().is_some();
  }

  fn render(
    &mut self,
    ctx: &mut HostContext<'_>,
    surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    let env = ctx.env();
    let spec = PageScaffoldSpec::new(t(env, "settings", "settings.title")).with_footer_hints(vec![
      t(env, "settings", "settings.action.select"),
      t(env, "settings", "settings.action.confirm"),
      t(env, "settings", "settings.action.back"),
    ]);
    let mut render = host_render_context(ctx, surface);
    let layer = render.ensure_primary_layer(0, true, None);
    render.clear_primary_layer();
    self.host.begin_render();
    let body = self
      .page
      .render(&mut self.host, &mut render, layer, &spec)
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

#[cfg(test)]
mod tests {
  use super::*;
  use crate::host_engine::services::Key;

  #[test]
  fn routes_all_seven_rows_to_their_typed_destinations() {
    assert!(matches!(
      SettingsUnit::route_for(0),
      Some(HostRoute::LanguageSelect {
        first_selection: false
      })
    ));
    assert!(matches!(
      SettingsUnit::route_for(1),
      Some(HostRoute::KeyBindings)
    ));
    assert!(matches!(SettingsUnit::route_for(2), Some(HostRoute::Mods)));
    assert!(matches!(
      SettingsUnit::route_for(3),
      Some(HostRoute::StorageManagement)
    ));
    assert!(matches!(
      SettingsUnit::route_for(4),
      Some(HostRoute::SecuritySettings)
    ));
    assert!(matches!(
      SettingsUnit::route_for(5),
      Some(HostRoute::DisplaySettings)
    ));
    assert!(matches!(
      SettingsUnit::route_for(6),
      Some(HostRoute::ScreensaverList)
    ));
    assert!(SettingsUnit::route_for(7).is_none());
  }

  #[test]
  fn escape_pops_the_settings_route_and_small_viewport_is_safe() {
    let mut scene = super::super::confirm::test_support::Scene::new();
    scene.mount(SettingsUnit::spec, SettingsUnit::new());
    assert!(matches!(
      scene.key(Key::Esc).commands.as_slice(),
      [(_, HostCommand::PopRoute)]
    ));
    scene.tiny();
    assert!(scene.text().is_empty() || !scene.text().contains("panicked"));
  }
}
