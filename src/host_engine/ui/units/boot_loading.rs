//! Display progress reported by the boot driver.

use super::draw_panel;
use crate::host_engine::app::host::{
  BootProgress, HostCommand, HostContext, HostEnv, HostEvent, on_demand,
};
use crate::host_engine::services::EventEnvelope;
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, OcclusionPolicy, RenderSurface, UnitEvent, UnitSpec,
};
use crate::host_engine::services::{LayerBand, ViewportId};

#[derive(Default)]
pub(crate) struct BootLoadingUnit {
  progress: Option<BootProgress>,
}

impl BootLoadingUnit {
  /// Configure the full-screen boot unit.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("boot", region, LayerBand::Overlay, 850)
      .with_occlusion(OcclusionPolicy::Opaque)
      .with_timing(on_demand())
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for BootLoadingUnit {
  fn handle_event(
    &mut self,
    ctx: &mut HostContext<'_>,
    event: &EventEnvelope<UnitEvent<HostEvent>>,
  ) {
    if let UnitEvent::Custom(HostEvent::BootProgress(progress)) = &event.payload {
      self.progress = Some(*progress);
      ctx.request_render();
    }
  }

  fn render(
    &mut self,
    ctx: &mut HostContext<'_>,
    surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    let progress = self
      .progress
      .unwrap_or_else(|| BootProgress::new("Starting", 0));
    let filled = usize::from(progress.percent) / 5;
    let bar = format!(
      "[{}{}] {}%",
      "#".repeat(filled),
      "-".repeat(20 - filled),
      progress.percent
    );
    draw_panel(ctx, surface, &["TUI GAME", progress.label, &bar]);
    None
  }
}
