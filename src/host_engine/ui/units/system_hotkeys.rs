//! Resolve the host-wide action layer and its toolbar chord window.

use crate::host_engine::app::host::{
  DomainMask, HostCommand, HostContext, HostEnv, HostEvent, on_demand,
};
use crate::host_engine::services::app_shell::{AppUnit, UnitEvent, UnitSpec};
use crate::host_engine::services::{
  ActionMapEntry, EventEnvelope, KeyState, LayerBand, RichTextParams, ViewportId, WindowEvent,
  translate_action_bindings,
};
use std::time::Duration;

const COPY_MODE: &str = "host_key.copy_mode";
const SCREENSAVER: &str = "host_key.screensaver";
const FORCE_STOP: &str = "host_key.force_stop";
const CYCLE: &str = "host_key.top_toolbar";
const TOGGLE: &str = "host_key.top_toolbar.switch";
// TODO(remove-debug-route-picker): Remove temporary F9 debug route picker shortcut.
const DEBUG_ROUTE_PICKER: &str = "debug.route_picker";
const CHORD_WINDOW: Duration = Duration::from_millis(100);
const HOST_DEFAULTS: [(&str, &[&str]); 5] = [
  (COPY_MODE, &["f1"]),
  (SCREENSAVER, &["f3"]),
  (FORCE_STOP, &["f4"]),
  (CYCLE, &["f5"]),
  (TOGGLE, &["f5", "q"]),
];

/// The always-active host shortcut layer.
pub(crate) struct SystemHotkeyUnit;

impl SystemHotkeyUnit {
  /// Configure the highest-priority host hotkey unit.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("system-hotkeys", region, LayerBand::SystemPopup, 1000)
      .with_timing(on_demand())
      .with_mouse_enabled(false)
  }

  fn reload(ctx: &mut HostContext<'_>) {
    let env = ctx.env_mut();
    env.toolbar_cycle_deadline = None;
    let profile = env.storage.read_key_bindings_profile(&mut env.log);
    let mut params = RichTextParams::default();
    let mut bindings = Vec::new();
    for (action, keys) in HOST_DEFAULTS {
      let defaults = vec![keys.iter().map(|key| (*key).to_owned()).collect()];
      let mut entry = ActionMapEntry {
        action: action.into(),
        description: String::new(),
        priority: 0,
        keys: profile.user.global.get(action).unwrap_or(&defaults).clone(),
      };
      // An empty list explicitly unbinds an action. A malformed override only affects that action.
      if !entry.keys.is_empty() {
        let resolved =
          translate_action_bindings(std::slice::from_ref(&entry)).unwrap_or_else(|_| {
            entry.keys.clone_from(&defaults);
            translate_action_bindings(std::slice::from_ref(&entry)).expect("valid host shortcuts")
          });
        bindings.extend(resolved);
      }
      params.key_default_actions.insert(action.into(), defaults);
      params.key_actions.insert(action.into(), entry.keys);
    }
    env.host_keys = params;
    // TODO(remove-debug-route-picker): Remove temporary F9 debug route picker binding.
    let debug_entry = ActionMapEntry {
      action: DEBUG_ROUTE_PICKER.into(),
      description: String::new(),
      priority: 0,
      keys: vec![vec!["f9".into()]],
    };
    bindings.extend(
      translate_action_bindings(std::slice::from_ref(&debug_entry))
        .expect("valid temporary F9 debug shortcut"),
    );
    ctx.set_actions(bindings);
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for SystemHotkeyUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    Self::reload(ctx);
  }

  fn handle_event(
    &mut self,
    ctx: &mut HostContext<'_>,
    event: &EventEnvelope<UnitEvent<HostEvent>>,
  ) {
    match &event.payload {
      // TODO(remove-debug-route-picker): Keep temporary F9 switcher reachable from any page.
      UnitEvent::Action(action)
        if action.state == KeyState::Pressed && action.action == DEBUG_ROUTE_PICKER =>
      {
        ctx.emit_command(HostCommand::ToggleDebugRoutePicker);
      }
      UnitEvent::Action(action)
        if action.state == KeyState::Pressed && !ctx.env().suppress_system_hotkeys =>
      {
        match action.action.as_str() {
          COPY_MODE => ctx.emit_command(HostCommand::ToggleCopyMode),
          SCREENSAVER => ctx.emit_command(HostCommand::ToggleScreensaver),
          FORCE_STOP => ctx.emit_command(HostCommand::Quit),
          CYCLE => {
            let env = ctx.env_mut();
            env.toolbar_cycle_deadline = env.tick_now.checked_add(CHORD_WINDOW);
          }
          TOGGLE => {
            ctx.env_mut().toolbar_cycle_deadline = None;
            ctx.emit_command(HostCommand::ToggleTopBar);
          }
          _ => {}
        }
      }
      // Actions precede custom events, so a chord arriving on the deadline wins.
      UnitEvent::Custom(HostEvent::ToolbarChordExpired)
        if !ctx.env().suppress_system_hotkeys
          && ctx
            .env()
            .toolbar_cycle_deadline
            .is_some_and(|at| at <= ctx.env().tick_now) =>
      {
        ctx.env_mut().toolbar_cycle_deadline = None;
        ctx.emit_command(HostCommand::CycleTopBar);
      }
      UnitEvent::Custom(HostEvent::DomainChanged(mask))
        if mask.contains(DomainMask::KEY_BINDINGS) =>
      {
        Self::reload(ctx)
      }
      UnitEvent::Window(
        WindowEvent::FocusChanged { focused: false } | WindowEvent::BackendChanged(_),
      ) => {
        ctx.env_mut().toolbar_cycle_deadline = None;
      }
      _ => {}
    }
  }

  fn exit(&mut self, ctx: &mut HostContext<'_>) {
    ctx.env_mut().toolbar_cycle_deadline = None;
  }
}
