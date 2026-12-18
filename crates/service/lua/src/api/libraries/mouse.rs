//! Session subscriptions for native mouse events.

use super::*;

/// Register the game-only mouse event subscription methods.
///
/// # Errors
///
/// Return a Lua error when allocating the library, validating arguments, or calling a method
/// outside a game session.
pub(super) fn mouse(lua: &Lua, state: SharedApiState) -> mlua::Result<Table> {
  let source = lua.create_table()?;
  let setter_state = state.clone();
  source.raw_set(
    "set_mouse_event",
    lua.create_function(move |_, values: MultiValue| {
      let method = "mouse.set_mouse_event";
      require_game(&setter_state.borrow(), method)?;
      let enabled = args::boolean(args::one(method, "enabled", values)?, method, "enabled")?;
      setter_state.borrow_mut().input.set_mouse_enabled(enabled);
      Ok(true)
    })?,
  )?;
  source.raw_set(
    "get_mouse_event",
    lua.create_function(move |_, values: MultiValue| {
      let method = "mouse.get_mouse_event";
      let api = state.borrow();
      require_game(&api, method)?;
      args::no_args(method, values)?;
      Ok(api.input.mouse)
    })?,
  )?;
  readonly::proxy(lua, source)
}
