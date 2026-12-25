//! Security preferences and confirmed destructive operations.

use crate::host_engine::app::host::{
  ConfirmAction, ConfirmSpec, DomainMask, HostCommand, HostContext, HostEnv, HostEvent, on_demand,
};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, OcclusionScope, RenderSurface, UnitEvent, UnitSpec,
};
use crate::host_engine::services::ui::{
  MenuList, MenuListEvent, MenuListItem, PageScaffold, PageScaffoldSpec, UiHost,
};
use crate::host_engine::services::{
  ActionMapEntry, EventEnvelope, EventSeq, KeyState, LayerBand, PackageDefaultState, ViewportId,
  WindowEvent, next_event_seq,
};

use super::page::{host_render_context, register_action_map, t};

const UP: &str = "security_settings.up";
const DOWN: &str = "security_settings.down";
const PREVIOUS: &str = "security_settings.previous";
const NEXT: &str = "security_settings.next";
const CONFIRM: &str = "security_settings.confirm";
const CANCEL: &str = "security_settings.back";

/// Security settings and their page-local navigation state.
pub(crate) struct SecuritySettingsUnit {
  host: UiHost,
  page: PageScaffold,
  menu: MenuList,
  defaults: PackageDefaultState,
}

impl SecuritySettingsUnit {
  /// Create the security settings unit.
  pub(crate) fn new() -> Self {
    let mut host = UiHost::new();
    let page = PageScaffold::new(&mut host);
    let menu = MenuList::new(&mut host, Vec::new(), Default::default());
    Self {
      host,
      page,
      menu,
      defaults: PackageDefaultState::default(),
    }
  }

  /// Configure the main-slot route.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("security-settings", region, LayerBand::Session, 100)
      .with_occlusion_scope(OcclusionScope::Region(region))
      .with_timing(on_demand())
      .with_ime_lock(true)
  }

  fn action_map() -> [ActionMapEntry; 6] {
    [
      (UP, "Focus previous setting", &["up", "w"][..]),
      (DOWN, "Focus next setting", &["down", "s"][..]),
      (PREVIOUS, "Switch to the previous value", &["left"][..]),
      (NEXT, "Switch to the next value", &["right"][..]),
      (
        CONFIRM,
        "Confirm the selected operation",
        &["enter", "space"][..],
      ),
      (CANCEL, "Return to security settings", &["esc"][..]),
    ]
    .map(|(action, description, keys)| ActionMapEntry {
      action: action.into(),
      description: description.into(),
      keys: keys.iter().map(|key| vec![(*key).into()]).collect(),
      priority: 0,
    })
  }

  fn refresh_from_env(&mut self, env: &mut HostEnv) {
    self.defaults = env
      .storage
      .read_package_state_or_default(&mut env.log)
      .defaults;
    self.refresh_items(env);
  }

  fn refresh_items(&mut self, env: &HostEnv) {
    let on = t(
      env,
      "security_settings",
      if self.defaults.enabled {
        "security_settings.reset.status.on"
      } else {
        "security_settings.reset.status.off"
      },
    );
    let debug = t(
      env,
      "security_settings",
      if self.defaults.debug {
        "security_settings.reset.debug.on"
      } else {
        "security_settings.reset.debug.off"
      },
    );
    self.menu.set_items(
      &mut self.host,
      vec![
        MenuListItem::new(t(
          env,
          "security_settings",
          "security_settings.reset_terminal",
        )),
        MenuListItem::new(t(
          env,
          "security_settings",
          "security_settings.mod.reset.status",
        )),
        MenuListItem::new(t(
          env,
          "security_settings",
          "security_settings.mod.reset.debug",
        )),
        MenuListItem::new(t(
          env,
          "security_settings",
          "security_settings.mod.default.status",
        ))
        .with_value(on),
        MenuListItem::new(t(
          env,
          "security_settings",
          "security_settings.mod.default.debug",
        ))
        .with_value(debug),
      ],
    );
  }

  fn confirm_spec(index: usize) -> Option<ConfirmSpec> {
    let (title_key, description_key, action) = match index {
      0 => (
        "security_settings.confirm.reset_terminal.title",
        "security_settings.confirm.reset_terminal.description",
        ConfirmAction::SecurityResetTerminal,
      ),
      1 => (
        "security_settings.confirm.disable_mods.title",
        "security_settings.confirm.disable_mods.description",
        ConfirmAction::SecurityDisableAllMods,
      ),
      2 => (
        "security_settings.confirm.disable_debug.title",
        "security_settings.confirm.disable_debug.description",
        ConfirmAction::SecurityDisableAllModDebug,
      ),
      _ => return None,
    };
    Some(ConfirmSpec {
      namespace: "security_settings",
      title_key,
      description_key,
      description_params: None,
      path_line: None,
      confirm_key: "security_settings.confirm.yes",
      cancel_key: "security_settings.confirm.no",
      cooldown_secs: 3,
      action,
    })
  }

  fn toggle_defaults(&mut self, index: usize) -> bool {
    match index {
      3 => self.defaults.enabled = !self.defaults.enabled,
      4 => self.defaults.debug = !self.defaults.debug,
      _ => return false,
    }
    true
  }

  fn activate(&mut self, ctx: &mut HostContext<'_>, index: usize) {
    if let Some(spec) = Self::confirm_spec(index) {
      ctx.emit_command(HostCommand::PushRoute(
        crate::host_engine::app::host::HostRoute::Confirm(spec),
      ));
      return;
    }
    if self.toggle_defaults(index) {
      self.refresh_items(ctx.env());
      // TODO(biz-security-defaults-persist): Persist session choices through the security command.
      ctx.emit_command(HostCommand::ShowStubToast {
        todo_tag: "security-defaults-persist",
        detail: "Security defaults changed for this session".into(),
      });
      ctx.request_render();
    }
  }

  fn step_value(&mut self, ctx: &mut HostContext<'_>, index: usize) {
    self.activate(ctx, index);
  }

  fn cancel_interactions(&mut self, ctx: &mut HostContext<'_>, sequence: EventSeq, frame: u64) {
    self.host.cancel_interactions(sequence, frame);
    ctx.set_text_input_focus(false);
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for SecuritySettingsUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    self
      .host
      .hit_areas_mut()
      .set_blocker_group(Some(ctx.layer_group()));
    let actions = Self::action_map();
    register_action_map(ctx, &actions);
    self.refresh_from_env(ctx.env_mut());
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
            if let Some(index) = self.menu.selected()
              && index >= 3
            {
              self.step_value(ctx, index);
            }
          }
          CONFIRM => {
            if let Some(index) = self.menu.activate_selected() {
              self.activate(ctx, index);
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
            MenuListEvent::Activated(index) => self.activate(ctx, index),
            MenuListEvent::StepPrev(index) | MenuListEvent::StepNext(index) => {
              self.step_value(ctx, index)
            }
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
        if mask.contains(DomainMask::I18N) || mask.contains(DomainMask::PACKAGE_STATE) =>
      {
        self.refresh_from_env(ctx.env_mut());
        ctx.request_render();
      }
      UnitEvent::RouteActiveChanged { active: true } | UnitEvent::ViewportChanged { .. } => {
        self.refresh_items(ctx.env());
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
    let title = t(ctx.env(), "security_settings", "security_settings.title");
    let hints = vec![
      t(
        ctx.env(),
        "security_settings",
        "security_settings.action.select",
      ),
      t(
        ctx.env(),
        "security_settings",
        if self.menu.selected().is_some_and(|index| index < 3) {
          "security_settings.action.confirm"
        } else {
          "security_settings.action.switch"
        },
      ),
      t(
        ctx.env(),
        "security_settings",
        "security_settings.action.back",
      ),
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

#[cfg(test)]
mod tests {
  use super::*;
  use crate::host_engine::app::host::HostRoute;
  use crate::host_engine::services::Key;

  #[test]
  fn destructive_rows_open_the_matching_three_second_confirmation() {
    for (index, expected) in [
      ConfirmAction::SecurityResetTerminal,
      ConfirmAction::SecurityDisableAllMods,
      ConfirmAction::SecurityDisableAllModDebug,
    ]
    .into_iter()
    .enumerate()
    {
      let spec = SecuritySettingsUnit::confirm_spec(index).unwrap();
      assert_eq!(spec.cooldown_secs, 3);
      assert_eq!(spec.action, expected);
    }
    assert!(SecuritySettingsUnit::confirm_spec(3).is_none());

    let mut scene = super::super::confirm::test_support::Scene::new();
    scene.mount(SecuritySettingsUnit::spec, SecuritySettingsUnit::new());
    assert!(matches!(
      scene.key(Key::Enter).commands.as_slice(),
      [(_, HostCommand::PushRoute(HostRoute::Confirm(spec)))]
        if spec.cooldown_secs == 3 && spec.action == ConfirmAction::SecurityResetTerminal
    ));
  }

  #[test]
  fn default_status_and_debug_values_toggle_independently() {
    let mut unit = SecuritySettingsUnit::new();
    assert!(unit.toggle_defaults(3));
    assert!(!unit.defaults.enabled);
    assert!(!unit.defaults.debug);
    assert!(unit.toggle_defaults(4));
    assert!(!unit.defaults.enabled);
    assert!(unit.defaults.debug);
    assert!(!unit.toggle_defaults(0));
  }
}
