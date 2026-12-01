//! Verify the complete table widget scenario through the Lua service.

#[path = "../examples/lua_table_smoke.rs"]
mod scenario;

#[test]
fn table_grid_lifecycle_rendering_and_scrolling() {
  scenario::main();
}
