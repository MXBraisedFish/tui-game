//! Full-screen loading overlay with a 2 Hz animated ellipsis and two-part progress bar.

use std::time::Duration;

use super::page::{host_render_context, t};
use crate::host_engine::app::host::{
  DomainMask, HostCommand, HostContext, HostEnv, HostEvent, LoadingKind, on_demand,
};
use crate::host_engine::core::{HostFaultDomain, with_fault_domain};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, FixedRate, OcclusionPolicy, OcclusionScope, RenderSurface, TargetFps,
  UnitEvent, UnitSpec,
};
use crate::host_engine::services::ui::{
  ProgressBar, ProgressBarStyle, ProgressFillOrigin, ProgressSegmentStyle, TextWrapMode, UiHost,
};
use crate::host_engine::services::{
  DrawTextParams, EventEnvelope, EventSeq, LayerBand, Rect, TerminalColor, TextColor, TextMode,
  TextStyle, ViewportId, measure_draw_text_width,
};

const DOT_INTERVAL: Duration = Duration::from_millis(500);

/// Loading overlay showing localized progress for language reloads and archive exports.
pub(crate) struct LoadingOverlayUnit {
  kind: LoadingKind,
  completed: f32,
  preview: f32,
  elapsed: Duration,
  host: UiHost,
}

impl LoadingOverlayUnit {
  /// Create the loading overlay unit.
  pub(crate) fn new(kind: LoadingKind) -> Self {
    Self {
      kind,
      completed: 0.0,
      preview: 0.0,
      elapsed: Duration::ZERO,
      host: UiHost::new(),
    }
  }

  /// Configure the global overlay.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("loading-overlay", region, LayerBand::Overlay, 700)
      .with_occlusion(OcclusionPolicy::Opaque)
      .with_occlusion_scope(OcclusionScope::Global)
      .with_timing(
        on_demand()
          .with_fixed_rate(Some(
            FixedRate::from_interval(DOT_INTERVAL).expect("nonzero loading dot interval"),
          ))
          .with_max_delta(DOT_INTERVAL),
      )
      .with_ime_lock(true)
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for LoadingOverlayUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    ctx.set_target_fps(TargetFps::OnDemand);
    ctx.request_render();
  }

  fn handle_event(
    &mut self,
    ctx: &mut HostContext<'_>,
    event: &EventEnvelope<UnitEvent<HostEvent>>,
  ) {
    match &event.payload {
      UnitEvent::Custom(HostEvent::LoadingProgress { completed, preview }) => {
        self.completed = completed.clamp(0.0, 1.0);
        self.preview = preview.clamp(0.0, 1.0);
        ctx.request_render();
      }
      UnitEvent::Custom(HostEvent::DomainChanged(mask)) if mask.contains(DomainMask::I18N) => {
        ctx.request_render();
      }
      UnitEvent::RouteActiveChanged { active: true } | UnitEvent::ViewportChanged { .. } => {
        ctx.request_render();
      }
      UnitEvent::Window(_) => ctx.request_render(),
      _ => {}
    }
  }

  fn update(&mut self, ctx: &mut HostContext<'_>, fixed_dt: Duration) {
    let previous = self.dot_phase();
    self.elapsed = self.elapsed.saturating_add(fixed_dt);
    if self.dot_phase() != previous {
      ctx.request_render();
    }
  }

  fn render(
    &mut self,
    ctx: &mut HostContext<'_>,
    surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    let viewport = surface.viewport;
    if viewport.width == 0 || viewport.height < 3 {
      return None;
    }
    let tip = self.tip(ctx.env());
    with_fault_domain(HostFaultDomain::TerminalRender, || {
      let mut render = host_render_context(ctx, surface);
      let layer = render.ensure_primary_layer(0, true, None);
      render.clear_primary_layer();
      let start_y = viewport.height.saturating_sub(3) / 2;
      let mut draw = DrawTextParams::new(0, start_y, tip);
      draw.text_mode = TextMode::Auto;
      draw.text_direction = render.text_direction;
      draw.wrap_mode = TextWrapMode::None;
      draw.max_width = Some(viewport.width);
      draw.max_height = Some(1);
      draw.x = render.center_x(measure_draw_text_width(&draw).min(viewport.width));
      render.render.draw_text(render.layers, layer, &draw);
      let bar_width = viewport.width.saturating_sub(24);
      if bar_width > 0 {
        let bar_y = start_y.saturating_add(2);
        if bar_y < viewport.height {
          let bar_x = render.center_x(bar_width);
          progress_bar().render(
            &mut render,
            layer,
            Rect {
              x: bar_x,
              y: bar_y,
              width: bar_width,
              height: 1,
            },
            self.completed,
            Some(self.preview),
          );
        }
      }
    });
    None
  }

  fn exit(&mut self, _ctx: &mut HostContext<'_>) {
    self.host.cancel_interactions(EventSeq(0), 0);
  }
}

impl LoadingOverlayUnit {
  fn dot_phase(&self) -> u8 {
    ((self.elapsed.as_millis() / DOT_INTERVAL.as_millis()) % 3) as u8
  }

  fn tip(&self, env: &HostEnv) -> String {
    let (namespace, key) = match &self.kind {
      LoadingKind::LanguageReload { .. } => ("language_loading", "language_loading.tip"),
      LoadingKind::ExportArchive { .. } => ("export_loading", "export_loading.tip"),
    };
    let base = t(env, namespace, key);
    let dots = ".".repeat(usize::from(self.dot_phase()) + 1);
    format!("{base}{dots}")
  }
}

fn progress_bar() -> ProgressBar {
  let segment = |color: TerminalColor| {
    ProgressSegmentStyle::new(
      '█',
      TextStyle {
        foreground: Some(TextColor::Terminal(color)),
        ..Default::default()
      },
    )
  };
  ProgressBar::new(ProgressBarStyle {
    completed: segment(TerminalColor::Green),
    preview: segment(TerminalColor::BrightBlue),
    remaining: segment(TerminalColor::White),
    origin: ProgressFillOrigin::Start,
    ..ProgressBarStyle::default()
  })
}

#[cfg(test)]
mod tests {
  use std::time::{Duration, Instant};

  use super::*;
  use crate::host_engine::app::EngineServices;
  use crate::host_engine::app::host::{HostRegions, HostShell, close_scene, spawn};
  use crate::host_engine::services::app_shell::{ShellServices, UnitId, UnitTarget};
  use crate::host_engine::services::{
    EventSeq, ExportScope, FrameService, FunnelInputEvent, InputBackendKind, Key, KeyTransition,
    KeyTransitionKind, ModifiersState, Sequenced, next_event_seq,
  };

  fn with_loading(
    kind: LoadingKind,
    test: impl FnOnce(&mut EngineServices, &mut HostShell, UnitId, Instant),
  ) {
    let root = std::env::temp_dir().join(format!(
      "tg-loading-overlay-{}-{}",
      std::process::id(),
      next_event_seq(),
    ));
    std::fs::create_dir_all(root.join("data/profiles")).unwrap();
    let mut services = EngineServices::for_test(root.clone());
    services.env.i18n.load_embedded_fallback();
    let now = Instant::now();
    services.frames = FrameService::new(now);
    services.layout.resize_physical(120, 40);
    let regions = HostRegions::initialize(&mut services.layout, false);
    let mut shell = HostShell::new();
    let id = spawn(
      &mut shell,
      &mut services,
      LoadingOverlayUnit::spec(regions.global_overlay),
      LoadingOverlayUnit::new(kind),
    );
    test(&mut services, &mut shell, id, now);
    close_scene(&mut shell, &mut services);
    drop(services);
    let _ = std::fs::remove_dir_all(root);
  }

  fn step(
    services: &mut EngineServices,
    shell: &mut HostShell,
    now: Instant,
  ) -> crate::host_engine::services::app_shell::StepOutcome<HostCommand> {
    shell.step_tick(
      now,
      &mut ShellServices {
        layout: &mut services.layout,
        layers: &mut services.layers,
        actions: &mut services.actions,
        frames: &mut services.frames,
      },
      &mut services.env,
      &[],
      vec![],
      &[],
    )
  }

  fn send_key(
    services: &mut EngineServices,
    shell: &mut HostShell,
    key: Key,
    kind: KeyTransitionKind,
  ) {
    services.input.begin_frame();
    services.input.push_funnel_event(Sequenced {
      seq: EventSeq(next_event_seq()),
      event: FunnelInputEvent::Key(KeyTransition {
        key,
        kind,
        modifiers: ModifiersState::default(),
        source: InputBackendKind::Mock,
        synthetic: false,
      }),
    });
    services.input.poll();
    shell.sync_input_actions(
      &mut ShellServices {
        layout: &mut services.layout,
        layers: &mut services.layers,
        actions: &mut services.actions,
        frames: &mut services.frames,
      },
      &services.input,
    );
  }

  fn rendered_text(services: &EngineServices, shell: &HostShell, id: UnitId) -> String {
    let group = shell.unit_layer_group(id).unwrap();
    let Some(layer_id) = services.layers.primary_layer(group) else {
      return String::new();
    };
    let Some(layer) = services.layers.layer(layer_id) else {
      return String::new();
    };
    layer
      .buffer
      .cells_slice()
      .iter()
      .map(|cell| cell.text.as_str())
      .collect()
  }

  #[test]
  fn spec_uses_global_p700_opaque_overlay_with_a_two_hz_clock() {
    let spec = LoadingOverlayUnit::spec(ViewportId(4));
    assert_eq!(spec.tag, "loading-overlay");
    assert_eq!(spec.region, ViewportId(4));
    assert_eq!(spec.band, LayerBand::Overlay);
    assert_eq!(spec.priority, 700);
    assert_eq!(spec.occlusion, OcclusionPolicy::Opaque);
    assert_eq!(spec.occlusion_scope, OcclusionScope::Global);
    assert_eq!(
      spec.timing.fixed_rate,
      Some(FixedRate::from_interval(DOT_INTERVAL).unwrap())
    );
    assert_eq!(spec.timing.target_fps, TargetFps::OnDemand);
    assert!(spec.input.ime_lock);
  }

  #[test]
  fn loading_progress_advances_dots_and_blocks_escape() {
    with_loading(
      LoadingKind::ExportArchive {
        scope: ExportScope::Log,
      },
      |services, shell, id, now| {
        let first = step(services, shell, now);
        assert!(first.commands.is_empty());
        let text = rendered_text(services, shell, id);
        assert!(text.contains("Exporting backup data."));
        assert!(!text.contains("Exporting backup data.."));

        let next = now + Duration::from_millis(500);
        step(services, shell, next);
        step(services, shell, next);
        let text = rendered_text(services, shell, id);
        assert!(text.contains("Exporting backup data.."));
        assert!(!text.contains("Exporting backup data..."));

        let next = now + Duration::from_millis(1000);
        step(services, shell, next);
        step(services, shell, next);
        let text = rendered_text(services, shell, id);
        assert!(text.contains("Exporting backup data..."));

        let next = now + Duration::from_millis(1500);
        step(services, shell, next);
        step(services, shell, next);
        assert!(rendered_text(services, shell, id).contains("Exporting backup data."));

        send_key(services, shell, Key::Esc, KeyTransitionKind::Press);
        let outcome = step(services, shell, next + Duration::from_millis(10));
        send_key(services, shell, Key::Esc, KeyTransitionKind::Release);
        step(services, shell, next + Duration::from_millis(20));
        assert!(outcome.commands.is_empty());
        assert!(shell.contains(id));
      },
    );
  }

  #[test]
  fn progress_event_updates_the_two_part_bar_and_language_tip_uses_its_own_namespace() {
    with_loading(
      LoadingKind::LanguageReload {
        target_code: "zh_cn".into(),
        enter_terminal_check: false,
      },
      |services, shell, id, now| {
        step(services, shell, now);
        let text = rendered_text(services, shell, id);
        assert!(text.contains("Teaching the terminal new languages."));
        let events = vec![(
          UnitTarget::Unit(id),
          HostEvent::LoadingProgress {
            completed: 0.25,
            preview: 0.75,
          },
        )];
        let outcome = shell.step_tick(
          now + Duration::from_millis(10),
          &mut ShellServices {
            layout: &mut services.layout,
            layers: &mut services.layers,
            actions: &mut services.actions,
            frames: &mut services.frames,
          },
          &mut services.env,
          &[],
          events,
          &[],
        );
        assert!(outcome.commands.is_empty());
        let group = shell.unit_layer_group(id).unwrap();
        let layer_id = services.layers.primary_layer(group).unwrap();
        let layer = services.layers.layer(layer_id).unwrap();
        let progress_row = layer
          .buffer
          .cells_slice()
          .chunks_exact(120)
          .position(|row| {
            row
              .iter()
              .any(|cell| cell.style.foreground == Some(TextColor::Terminal(TerminalColor::Green)))
          })
          .expect("completed progress cells");
        let row: Vec<_> = (0..120)
          .filter_map(|x| services.layers.layer_cell(layer.id, x, progress_row as u16))
          .cloned()
          .collect();
        let count = |color| {
          row
            .iter()
            .filter(|cell| cell.style.foreground == Some(TextColor::Terminal(color)))
            .count()
        };
        assert_eq!(count(TerminalColor::Green), 24);
        assert_eq!(count(TerminalColor::BrightBlue), 48);
        assert_eq!(count(TerminalColor::White), 24);
      },
    );
  }

  #[test]
  fn small_viewport_skips_rendering_without_panicking() {
    with_loading(
      LoadingKind::ExportArchive {
        scope: ExportScope::Cache,
      },
      |services, shell, id, now| {
        services.layout.resize_physical(120, 2);
        let outcome = step(services, shell, now);
        assert!(outcome.commands.is_empty());
        assert_eq!(rendered_text(services, shell, id), "");
        assert!(shell.contains(id));
      },
    );
  }
}
