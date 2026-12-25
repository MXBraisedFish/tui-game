//! Display progress reported by the boot driver.

use super::page::{host_render_context, join_rich_fragments};
use crate::host_engine::app::host::{
  BootProgress, HostCommand, HostContext, HostEnv, HostEvent, on_demand,
};
use crate::host_engine::services::EventEnvelope;
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, OcclusionPolicy, RenderSurface, UnitEvent, UnitSpec,
};
use crate::host_engine::services::{
  DrawTextParams, Rect, TextMode, measure_draw_text_width, ui::ProgressBar,
};
use crate::host_engine::services::{LayerBand, ViewportId};

const STAGES: [(&str, &str); 8] = [
  ("storage", "Reading storage and loading logs"),
  ("terminal", "Starting terminal renderer"),
  ("language", "Loading language packs"),
  ("services", "Starting core services"),
  ("packages", "Preparing mod packages"),
  ("listeners", "Registering event listeners"),
  ("runtime", "Starting engine environment"),
  ("ready", "Ready"),
];

/// A startup checklist that also works before translations are available.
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
    match event.payload {
      UnitEvent::Custom(HostEvent::BootProgress(progress)) => {
        self.progress = Some(progress);
        ctx.request_render();
      }
      UnitEvent::ViewportChanged { .. } => ctx.request_render(),
      _ => {}
    }
  }

  fn render(
    &mut self,
    ctx: &mut HostContext<'_>,
    surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    let progress = self
      .progress
      .unwrap_or_else(|| BootProgress::new("storage", 0));
    let viewport = surface.viewport;
    if viewport.height == 0 || viewport.width == 0 {
      return None;
    }
    let i18n = &ctx.env().i18n;
    let current = STAGES.iter().position(|(name, _)| *name == progress.label);
    let full = viewport.height >= 12 && current.is_some();
    let mut lines = Vec::new();
    if viewport.height >= 3 {
      lines.push(
        i18n
          .try_get_runtime_text("boot_loading", "boot_loading.title")
          .unwrap_or("TUI GAME is starting")
          .to_owned(),
      );
    }
    if viewport.height >= 2 {
      for (i, (name, english)) in STAGES.iter().enumerate() {
        if !full && current != Some(i) {
          continue;
        }
        let text = i18n
          .try_get_runtime_text("boot_loading", &format!("boot_loading.stage.{name}"))
          .unwrap_or(english);
        let mark = match current {
          Some(index) if i < index || progress.percent == 100 => "[+]",
          Some(index) if i == index => "[>]",
          _ => "[ ]",
        };
        lines.push(format!("f%{}", join_rich_fragments([mark, text], " ")));
      }
      if current.is_none() {
        lines.push(progress.label.to_owned());
      }
    }
    lines.push(format!("{}%", progress.percent));
    let mut render = host_render_context(ctx, surface);
    let layer = render.ensure_primary_layer(0, true, None);
    render.clear_primary_layer();
    let width = viewport.width.saturating_sub(36);
    let show_bar = width > 0 && usize::from(viewport.height) > lines.len();
    let mut y = render.middle_y(lines.len() as u16 + u16::from(show_bar));
    for text in lines {
      let mut draw = DrawTextParams {
        text,
        y,
        text_mode: TextMode::Auto,
        max_width: Some(viewport.width),
        max_height: Some(1),
        text_direction: render.text_direction,
        ..Default::default()
      };
      draw.x = render.center_x(measure_draw_text_width(&draw).min(viewport.width));
      render.render.draw_text(render.layers, layer, &draw);
      y += 1;
    }
    if show_bar {
      let rect = Rect {
        x: render.center_x(width),
        y,
        width,
        height: 1,
      };
      ProgressBar::default().render(
        &mut render,
        layer,
        rect,
        f32::from(progress.percent) / 100.0,
        None,
      );
    }
    None
  }
}
