//! Shared template for application pages and overlay units.
//!
//! Use the same six sections for both kinds of unit. An overlay declares its own
//! region, occlusion and input policy in its specification, just like a page.
//!
//! 1. Constants and action map, when applicable.
//! 2. Unit state, including a private [`UiHost`](crate::host_engine::services::ui::UiHost).
//! 3. Construction and the unit specification.
//! 4. The six phases of [`AppUnit`](crate::host_engine::services::app_shell::AppUnit)
//!    in order (`init`, `handle_event`, `update`, `update_frame`, `render`, `exit`).
//!    Use the trait defaults for unused phases.
//! 5. Private helpers.
//! 6. Tests.

use crate::host_engine::app::host::HostContext;
use crate::host_engine::services::{
  ActionMapEntry, PopupService, app_shell::RenderSurface, translate_action_bindings,
  ui::UiRenderContext,
};

/// Borrow the unit's drawing services and render metadata for one callback.
pub(super) fn host_render_context<'a>(
  ctx: &'a mut HostContext<'_>,
  surface: &'a mut RenderSurface<'_>,
) -> UiRenderContext<'a> {
  host_render_context_with_popup(ctx, surface).0
}

/// Borrow the popup queue alongside the disjoint mutable rendering services.
pub(super) fn host_render_context_with_popup<'a>(
  ctx: &'a mut HostContext<'_>,
  surface: &'a mut RenderSurface<'_>,
) -> (UiRenderContext<'a>, &'a PopupService) {
  let (layout, env) = ctx.layout_and_env_mut();
  let (layer_group, band, viewport, frame_number) = (
    surface.layer_group,
    surface.band,
    surface.viewport,
    surface.frame_number,
  );
  let render = UiRenderContext {
    layout,
    layers: surface.layers_mut(),
    render: &mut env.render,
    effect: &mut env.effect,
    layer_group,
    band,
    viewport,
    frame_number,
    text_direction: env.i18n.text_direction(),
  };
  (render, &env.popup)
}

/// Translate a unit's built-in action map and install it in its action layer.
///
/// # Panics
///
/// Panic if the built-in map contains an invalid action or trigger binding.
pub(super) fn register_action_map(ctx: &mut HostContext<'_>, entries: &[ActionMapEntry]) {
  ctx.set_actions(translate_action_bindings(entries).expect("valid built-in page action map"));
}

/// Strip optional `f%` rich-text prefixes from localized fragments and join them with `separator`.
///
/// Use with [`TextMode::Rich`](crate::host_engine::services::TextMode::Rich) when composing
/// multiple localized entries onto a single line so literal `f%` markers never leak.
pub(super) fn join_rich_fragments<'a>(
  fragments: impl IntoIterator<Item = &'a str>,
  separator: &str,
) -> String {
  let mut joined = String::new();
  for (index, fragment) in fragments.into_iter().enumerate() {
    if index > 0 {
      joined.push_str(separator);
    }
    joined.push_str(fragment.strip_prefix("f%").unwrap_or(fragment));
  }
  joined
}
