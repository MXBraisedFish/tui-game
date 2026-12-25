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

use crate::host_engine::app::host::{HostContext, HostEnv};
use crate::host_engine::services::{
  ActionMapEntry, DrawTextParams, PopupService, RichTextParams, TextAlign,
  app_shell::RenderSurface, translate_action_bindings, ui::UiRenderContext,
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

/// Resolve a runtime key in the current language.
///
/// # Arguments
///
/// * `env` - The unit's read-only view of the host.
/// * `namespace` - The runtime language file name.
/// * `key` - The fully qualified translation key.
pub(super) fn t(env: &HostEnv, namespace: &str, key: &str) -> String {
  env.i18n.get_runtime_text(namespace, key)
}

/// Return the effective and default global key names for rich-text hints.
pub(crate) fn host_key_rich_params(env: &HostEnv) -> RichTextParams {
  env.host_keys.clone()
}

/// Center a wrapped panel in the unit's own viewport.
///
/// # Arguments
///
/// * `ctx` - Current host callback.
/// * `surface` - Unit-owned destination.
/// * `draw` - Text and substitutions with the caller's markup policy.
pub(super) fn render_centered_panel(
  ctx: &mut HostContext<'_>,
  surface: &mut RenderSurface<'_>,
  mut draw: DrawTextParams,
) {
  use crate::host_engine::services::{measure_draw_text_size, text_layout::TextWrapMode};
  let mut render = host_render_context(ctx, surface);
  let layer = render.ensure_primary_layer(0, true, None);
  render.clear_primary_layer();
  if render.viewport.width == 0 || render.viewport.height == 0 {
    return;
  }
  draw.max_width = Some(render.viewport.width);
  draw.max_height = Some(render.viewport.height);
  draw.text_direction = render.text_direction;
  draw.wrap_mode = TextWrapMode::Auto;
  draw.line_align = TextAlign::Center;
  let size = measure_draw_text_size(&draw);
  draw.x = render.center_x(size.width);
  draw.y = render.middle_y(size.height);
  render.render.draw_text(render.layers, layer, &draw);
}
