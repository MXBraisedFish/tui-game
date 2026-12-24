//! Register host-wide shortcuts through a standard action layer.

use crate::host_engine::app::host::{HostCommand, HostContext, HostEnv, HostEvent, on_demand};
use crate::host_engine::services::EventEnvelope;
use crate::host_engine::services::app_shell::{AppUnit, UnitEvent, UnitSpec};
use crate::host_engine::services::{LayerBand, ViewportId};
use tg_core_input::{ActionBinding, KeyState, TriggerPattern, parse_trigger_token};

pub(crate) struct SystemHotkeyUnit;

impl SystemHotkeyUnit {
  /// Configure the highest-priority host hotkey unit.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("system-hotkeys", region, LayerBand::SystemPopup, 1000)
      .with_timing(on_demand())
      .with_mouse_enabled(false)
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for SystemHotkeyUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    let env = ctx.env_mut();
    let profile = env.storage.read_key_bindings_profile(&mut env.log);
    let mut bindings = Vec::new();
    for (action, fallback) in [
      ("host.quit", "f4"),
      ("host.toggle_toolbar", "f2"),
      ("host.cycle_toolbar", "f3"),
    ] {
      let configured = if action == "host.quit" {
        profile
          .user
          .global
          .get(action)
          .or_else(|| profile.default.global.get(action))
      } else {
        None
      };
      let mut add = |pattern| {
        bindings.push(ActionBinding {
          pattern,
          action: action.into(),
          priority: 0,
        })
      };
      if let Some(patterns) = configured {
        for pattern in patterns {
          if let Some(triggers) = pattern
            .iter()
            .map(|token| parse_trigger_token(token))
            .collect::<Option<Vec<_>>>()
            && let Ok(pattern) = TriggerPattern::from_triggers(&triggers)
          {
            add(pattern);
          }
        }
      } else if let Some(trigger) = parse_trigger_token(fallback) {
        add(TriggerPattern::single(trigger));
      }
    }
    ctx.set_actions(bindings);
  }

  fn handle_event(
    &mut self,
    ctx: &mut HostContext<'_>,
    event: &EventEnvelope<UnitEvent<HostEvent>>,
  ) {
    if let UnitEvent::Action(action) = &event.payload
      && action.state == KeyState::Pressed
    {
      let command = match action.action.as_str() {
        "host.quit" => HostCommand::Quit,
        "host.toggle_toolbar" => HostCommand::ToggleTopBar,
        "host.cycle_toolbar" => HostCommand::CycleTopBar,
        _ => return,
      };
      ctx.emit_command(command);
    }
  }
}
