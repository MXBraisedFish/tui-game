//! Host units sharing the AppShell lifecycle and drawing access.

mod boot_loading;
mod exit_warning;
mod home;
pub(crate) mod home_logo;
mod page;
mod popup;
mod system_hotkeys;
#[allow(dead_code, reason = "The toolbar is reserved for settings integration")]
mod top_bar;
mod window_size_warning;

pub(crate) use boot_loading::BootLoadingUnit;
pub(crate) use exit_warning::ExitWarningUnit;
pub(crate) use home::HomeUnit;
pub(crate) use popup::PopupUnit;
pub(crate) use system_hotkeys::SystemHotkeyUnit;
pub(crate) use window_size_warning::WindowSizeWarningUnit;

use crate::host_engine::app::host::HostContext;
use crate::host_engine::core::{HostFaultDomain, with_fault_domain};
use crate::host_engine::services::{DrawTextParams, app_shell::RenderSurface};

fn draw_panel(ctx: &mut HostContext<'_>, surface: &mut RenderSurface<'_>, lines: &[&str]) {
  with_fault_domain(HostFaultDomain::TerminalRender, || {
    let (group, band, viewport) = (surface.layer_group, surface.band, surface.viewport);
    let layers = surface.layers_mut();
    let layer = layers.ensure_primary_layer(group, band, 0, true, None);
    layers.clear_layer(layer);
    let renderer = &mut ctx.env_mut().render;
    let row = viewport
      .height
      .saturating_sub(lines.len().min(u16::MAX as usize) as u16)
      / 2;
    for (index, text) in lines.iter().take(viewport.height as usize).enumerate() {
      renderer.draw_text(
        layers,
        layer,
        &DrawTextParams::new(1, row + index as u16, *text),
      );
    }
  });
}
