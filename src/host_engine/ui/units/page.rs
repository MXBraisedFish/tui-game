//! Shared setup for formal application pages.
//!
//! Keep each page in this order:
//!
//! 1. Constants and action map.
//! 2. Page state, including its owned [`UiHost`](crate::host_engine::services::ui::UiHost).
//! 3. Construction and the unit specification.
//! 4. The six AppUnit phases: init, handle_event, update, update_frame, render, and exit.
//! 5. Private helpers.
//! 6. Tests.

use crate::host_engine::app::host::HostContext;
use crate::host_engine::services::{
  ActionMapEntry, app_shell::RenderSurface, translate_action_bindings, ui::UiRenderContext,
};

/// Borrow the unit's drawing services and render metadata for one callback.
pub(super) fn host_render_context<'a>(
  ctx: &'a mut HostContext<'_>,
  surface: &'a mut RenderSurface<'_>,
) -> UiRenderContext<'a> {
  let (layout, env) = ctx.layout_and_env_mut();
  let (layer_group, band, viewport, frame_number) = (
    surface.layer_group,
    surface.band,
    surface.viewport,
    surface.frame_number,
  );
  UiRenderContext {
    layout,
    layers: surface.layers_mut(),
    render: &mut env.render,
    effect: &mut env.effect,
    layer_group,
    band,
    viewport,
    frame_number,
  }
}

/// Translate a page's built-in action map and install it in the page's action layer.
///
/// # Panics
///
/// Panic if the built-in map contains an invalid action or trigger binding.
pub(super) fn register_action_map(ctx: &mut HostContext<'_>, entries: &[ActionMapEntry]) {
  ctx.set_actions(translate_action_bindings(entries).expect("valid built-in page action map"));
}
