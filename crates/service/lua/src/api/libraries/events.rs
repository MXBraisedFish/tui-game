//! Lua events library bindings with validated arguments and session-owned host access.

use super::*;

/// Build and register the Lua events API in the supplied VM and host context.
///
/// # Errors
///
/// Propagate Lua allocation, table construction, or function registration errors while installing
/// this library.
pub(super) fn events(lua: &Lua, state: SharedApiState) -> mlua::Result<Table> {
  let source = lua.create_table()?;
  for (name, command) in [
    ("skip_actions", LuaHostCommand::SkipActions),
    ("clear_actions", LuaHostCommand::ClearActions),
  ] {
    let state = state.clone();
    source.raw_set(
      name,
      lua.create_function(move |_, values: MultiValue| {
        let method = if matches!(command, LuaHostCommand::SkipActions) {
          "events.skip_actions"
        } else {
          "events.clear_actions"
        };
        require_game(&state.borrow(), method)?;
        if !state.borrow().context.debug_enabled {
          ignore_once(&mut state.borrow_mut(), method, "debug mode is disabled");
          return Ok(());
        }
        args::no_args(method, values)?;
        push_host_command(&mut state.borrow_mut(), command.clone());
        Ok(())
      })?,
    )?;
  }
  let setter_state = state.clone();
  source.raw_set(
    "set_focus_release_events",
    lua.create_function(move |_, values: MultiValue| {
      let method = "events.set_focus_release_events";
      require_game(&setter_state.borrow(), method)?;
      let enabled = args::boolean(args::one(method, "enabled", values)?, method, "enabled")?;
      setter_state.borrow_mut().input.focus_release = enabled;
      Ok(true)
    })?,
  )?;
  source.raw_set(
    "get_focus_release_events",
    lua.create_function(move |_, values: MultiValue| {
      let method = "events.get_focus_release_events";
      let api = state.borrow();
      require_game(&api, method)?;
      args::no_args(method, values)?;
      Ok(api.input.focus_release)
    })?,
  )?;
  readonly::proxy(lua, source)
}
