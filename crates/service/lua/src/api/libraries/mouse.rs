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
  for (name, method, enabled) in [
    ("enable_mouse_event", "mouse.enable_mouse_event", true),
    ("disable_mouse_event", "mouse.disable_mouse_event", false),
  ] {
    let state = state.clone();
    source.raw_set(
      name,
      lua.create_function(move |_, values: MultiValue| {
        require_game(&state.borrow(), method)?;
        args::no_args(method, values)?;
        state.borrow_mut().input.set_mouse_enabled(enabled);
        Ok(true)
      })?,
    )?;
  }
  readonly::proxy(lua, source)
}
