//! Render the host toolbar in the dedicated chrome region with 2-second sampling.

use std::time::Duration;

use sysinfo::{Networks, System};

use super::page::join_rich_fragments;
use crate::host_engine::app::host::{DomainMask, HostCommand, HostContext, HostEnv, HostEvent};
use crate::host_engine::core::{HostFaultDomain, with_fault_domain};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, FixedRate, OcclusionPolicy, OcclusionScope, RenderSurface,
  SessionTimingPolicy, TargetFps, UnitEvent, UnitSpec,
};
use crate::host_engine::services::{
  DrawTextParams, LayerBand, LayoutService, RichTextParams, Size, TextMode, ViewportId,
  measure_draw_text_width,
};
use crate::host_engine::services::{EventEnvelope, InputSubscription};

const SAMPLE_INTERVAL: Duration = Duration::from_secs(2);
const SMOOTHING: f32 = 0.25;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum TopBarView {
  #[default]
  SystemInfo,
  Custom,
}

impl TopBarView {
  fn next(self) -> Self {
    match self {
      Self::SystemInfo => Self::Custom,
      Self::Custom => Self::SystemInfo,
    }
  }
}

#[derive(Default)]
struct SystemSnapshot {
  cpu: f32,
  memory: f32,
  upload: f64,
  download: f64,
  fps: f32,
  initialized: bool,
}

/// Host chrome unit displaying smoothed system metrics or user-defined custom text.
pub(crate) struct TopBarUnit {
  view: TopBarView,
  preview: Option<String>,
  system: System,
  networks: Networks,
  snapshot: SystemSnapshot,
}

impl Default for TopBarUnit {
  fn default() -> Self {
    Self::new()
  }
}

impl TopBarUnit {
  /// Create a top bar unit initialized with baseline CPU, memory, and network counters.
  pub(crate) fn new() -> Self {
    let mut system = System::new();
    system.refresh_cpu_usage();
    system.refresh_memory();
    Self {
      view: TopBarView::default(),
      preview: None,
      system,
      networks: Networks::new_with_refreshed_list(),
      snapshot: SystemSnapshot::default(),
    }
  }

  /// Configure the toolbar's independent chrome layer group and 2-second on-demand schedule.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("top-bar", region, LayerBand::HostChrome, 500)
      .with_input(
        InputSubscription::default()
          .with_mouse(false)
          .with_actions(false),
      )
      .with_occlusion(OcclusionPolicy::Transparent)
      .with_occlusion_scope(OcclusionScope::Region(region))
      .with_timing(
        SessionTimingPolicy::new()
          .with_fixed_rate(Some(
            FixedRate::from_interval(SAMPLE_INTERVAL).expect("nonzero toolbar sample interval"),
          ))
          .with_max_delta(SAMPLE_INTERVAL)
          .with_target_fps(TargetFps::OnDemand),
      )
  }

  fn set_visible(ctx: &mut HostContext<'_>, visible: bool) {
    // Hidden chrome must not keep an otherwise idle scene awake.
    ctx.reset_fixed_accumulator();
    ctx.set_fixed_rate(if visible {
      Some(FixedRate::from_interval(SAMPLE_INTERVAL).expect("nonzero toolbar sample interval"))
    } else {
      None
    });
    if visible {
      ctx.request_render();
    }
  }

  fn system_info_draw_params(&self, env: &HostEnv, max_width: u16) -> DrawTextParams {
    let cpu = percent_field(self.snapshot.cpu);
    let memory = percent_field(self.snapshot.memory);
    let upload = rate_field(self.snapshot.upload);
    let download = rate_field(self.snapshot.download);
    let shown_fps = if self.snapshot.initialized {
      self.snapshot.fps
    } else {
      env.global_fps() as f32
    };
    let fps = format!("{:<6.1}", shown_fps.clamp(0.0, 9999.9));

    let [
      cpu_frag,
      mem_frag,
      net_frag,
      upload_frag,
      download_frag,
      fps_frag,
    ] = [
      "toolbar.system_info.cpu",
      "toolbar.system_info.mem",
      "toolbar.system_info.net",
      "toolbar.system_info.net.upload",
      "toolbar.system_info.net.download",
      "toolbar.system_info.fps",
    ]
    .map(|key| env.i18n.get_runtime_text("toolbar", key));

    let net_group = join_rich_fragments(
      [
        net_frag.as_str(),
        upload_frag.as_str(),
        download_frag.as_str(),
      ],
      " ",
    );
    let text = join_rich_fragments(
      [
        cpu_frag.as_str(),
        mem_frag.as_str(),
        net_group.as_str(),
        fps_frag.as_str(),
      ],
      "  ",
    );

    let mut params = RichTextParams::default();
    params.values.insert("cpu".into(), cpu);
    params.values.insert("mem".into(), memory);
    params.values.insert("upload".into(), upload);
    params.values.insert("download".into(), download);
    params.values.insert("fps".into(), fps);

    DrawTextParams {
      x: 0,
      y: 0,
      text,
      text_mode: TextMode::Rich,
      params: Some(params),
      text_direction: env.i18n.text_direction(),
      max_width: Some(max_width),
      ..Default::default()
    }
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for TopBarUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    let viewport = ctx.viewport();
    Self::set_visible(ctx, viewport.width != 0 && viewport.height != 0);
  }

  fn handle_event(
    &mut self,
    ctx: &mut HostContext<'_>,
    event: &EventEnvelope<UnitEvent<HostEvent>>,
  ) {
    match &event.payload {
      UnitEvent::Custom(HostEvent::TopBarPreview(text)) => {
        self.preview.clone_from(text);
        ctx.request_render();
      }
      UnitEvent::Custom(HostEvent::TopBarCycleRequested) if self.preview.is_none() => {
        self.view = self.view.next();
        ctx.request_render();
      }
      UnitEvent::Custom(HostEvent::DomainChanged(mask))
        if mask.contains(DomainMask::I18N) || mask.contains(DomainMask::DISPLAY) =>
      {
        ctx.request_render();
      }
      UnitEvent::Custom(HostEvent::TopBarVisibilityChanged(visible))
      | UnitEvent::ViewportChanged { visible, .. } => Self::set_visible(ctx, *visible),
      _ => {}
    }
  }

  fn update(&mut self, ctx: &mut HostContext<'_>, fixed_dt: Duration) {
    let seconds = fixed_dt.as_secs_f64().max(0.001);
    self.system.refresh_cpu_usage();
    self.system.refresh_memory();
    self.networks.refresh(true);

    let upload = self
      .networks
      .values()
      .map(|data| data.transmitted())
      .sum::<u64>() as f64
      / seconds;
    let download = self
      .networks
      .values()
      .map(|data| data.received())
      .sum::<u64>() as f64
      / seconds;
    let memory = if self.system.total_memory() == 0 {
      0.0
    } else {
      self.system.used_memory() as f32 / self.system.total_memory() as f32 * 100.0
    };
    let fps = ctx.env().global_fps() as f32;
    let initialized = self.snapshot.initialized;

    self.snapshot.cpu = smooth(
      self.snapshot.cpu,
      self.system.global_cpu_usage(),
      initialized,
    );
    self.snapshot.memory = smooth(self.snapshot.memory, memory, initialized);
    self.snapshot.upload = smooth64(self.snapshot.upload, upload, initialized);
    self.snapshot.download = smooth64(self.snapshot.download, download, initialized);
    self.snapshot.fps = smooth(self.snapshot.fps, fps, initialized);
    self.snapshot.initialized = true;

    ctx.request_render();
  }

  fn render(
    &mut self,
    ctx: &mut HostContext<'_>,
    surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    let viewport = surface.viewport;
    if viewport.width == 0 || viewport.height == 0 {
      return None;
    }

    let mut draw = match (&self.preview, self.view) {
      (None, TopBarView::SystemInfo) => self.system_info_draw_params(ctx.env(), viewport.width),
      (preview, _) => DrawTextParams {
        x: 0,
        y: 0,
        text: preview.clone().unwrap_or_else(|| {
          ctx
            .env()
            .effective_display_settings()
            .top_toolbar_custom_text
        }),
        text_mode: TextMode::Auto,
        text_direction: ctx.env().i18n.text_direction(),
        max_width: Some(viewport.width),
        ..Default::default()
      },
    };

    with_fault_domain(HostFaultDomain::TerminalRender, || {
      let (group, band) = (surface.layer_group, surface.band);
      let layers = surface.layers_mut();
      let layer = layers.ensure_primary_layer(group, band, 0, true, None);
      layers.clear_layer(layer);

      let renderer = &mut ctx.env_mut().render;
      let bounds = Size {
        width: viewport.width,
        height: viewport.height,
      };
      let width = measure_draw_text_width(&draw).min(viewport.width);
      draw.x = LayoutService::resolve_x_in(bounds, LayoutService::ALIGN_CENTER, width, 0);
      draw.max_width = Some(width);
      renderer.draw_text(layers, layer, &draw);

      if viewport.height >= 2 {
        renderer.draw_text(
          layers,
          layer,
          &DrawTextParams {
            x: 0,
            y: 1,
            text: "─".repeat(viewport.width as usize),
            max_width: Some(viewport.width),
            ..Default::default()
          },
        );
      }
    });
    None
  }
}

fn smooth(current: f32, sample: f32, initialized: bool) -> f32 {
  if initialized {
    current + (sample - current) * SMOOTHING
  } else {
    sample
  }
}

fn smooth64(current: f64, sample: f64, initialized: bool) -> f64 {
  if initialized {
    current + (sample - current) * f64::from(SMOOTHING)
  } else {
    sample
  }
}

fn byte_rate(mut bytes: f64) -> String {
  let units = ["B/s", "KB/s", "MB/s", "GB/s"];
  let mut unit = 0;
  while bytes >= 1024.0 && unit + 1 < units.len() {
    bytes /= 1024.0;
    unit += 1;
  }
  format!("{bytes:.1}{}", units[unit])
}

fn percent_field(value: f32) -> String {
  format!("{:<6}", format!("{:.1}%", value.clamp(0.0, 100.0)))
}

fn rate_field(bytes: f64) -> String {
  format!("{:<10}", byte_rate(bytes.max(0.0)))
}

#[cfg(test)]
mod tests {
  use std::time::{Duration, Instant};

  use super::*;
  use crate::host_engine::app::EngineServices;
  use crate::host_engine::app::host::{HostRegions, HostShell, close_scene, spawn};
  use crate::host_engine::services::app_shell::{ShellServices, UnitTarget};
  use crate::host_engine::services::{FrameService, next_event_seq};

  fn with_top_bar(
    test: impl FnOnce(
      &mut EngineServices,
      &mut HostShell,
      crate::host_engine::services::app_shell::UnitId,
      Instant,
    ),
  ) {
    let root = std::env::temp_dir().join(format!(
      "tg-top-bar-unit-{}-{}",
      std::process::id(),
      next_event_seq(),
    ));
    std::fs::create_dir_all(root.join("data/profiles")).unwrap();
    let mut services = EngineServices::for_test(root.clone());
    let now = Instant::now();
    services.frames = FrameService::new(now);
    services.layout.resize_physical(120, 40);
    let regions = HostRegions::initialize(&mut services.layout, true);
    let mut shell = HostShell::new();
    let unit = spawn(
      &mut shell,
      &mut services,
      TopBarUnit::spec(regions.top_chrome),
      TopBarUnit::new(),
    );
    test(&mut services, &mut shell, unit, now);
    close_scene(&mut shell, &mut services);
    drop(services);
    std::fs::remove_dir_all(root).unwrap();
  }

  fn rendered_rows(
    services: &EngineServices,
    shell: &HostShell,
    id: crate::host_engine::services::app_shell::UnitId,
  ) -> Vec<String> {
    let group = shell.unit_layer_group(id).unwrap();
    let layer = services
      .layers
      .layer(services.layers.primary_layer(group).unwrap())
      .unwrap();
    (0..layer.buffer.height())
      .map(|y| {
        (0..layer.buffer.width())
          .filter_map(|x| services.layers.layer_cell(layer.id, x, y))
          .map(|cell| cell.text.as_str())
          .collect::<String>()
      })
      .collect()
  }

  #[test]
  fn spec_uses_two_second_fixed_rate_and_on_demand_rendering() {
    let spec = TopBarUnit::spec(ViewportId(7));
    assert_eq!(spec.priority, 500);
    assert_eq!(spec.band, LayerBand::HostChrome);
    assert_eq!(spec.occlusion, OcclusionPolicy::Transparent);
    assert_eq!(spec.occlusion_scope, OcclusionScope::Region(ViewportId(7)));
    assert_eq!(spec.timing.target_fps, TargetFps::OnDemand);
    assert_eq!(
      spec.timing.fixed_rate.map(|rate| rate.interval()),
      Some(Duration::from_secs(2))
    );
  }

  fn step_top_bar(
    services: &mut EngineServices,
    shell: &mut HostShell,
    at: Instant,
    custom: Vec<(UnitTarget, HostEvent)>,
  ) -> crate::host_engine::services::app_shell::StepOutcome<HostCommand> {
    shell.step_tick(
      at,
      &mut ShellServices {
        layout: &mut services.layout,
        layers: &mut services.layers,
        actions: &mut services.actions,
        frames: &mut services.frames,
      },
      &mut services.env,
      &[],
      custom,
      &[],
    )
  }

  #[test]
  fn samples_at_two_second_boundary_and_cycles_custom_text() {
    with_top_bar(|services, shell, unit, now| {
      let mut profile = services.env.storage.display_settings_profile().clone();
      profile.top_toolbar_custom_text = "CUSTOM BAR".into();
      services
        .env
        .storage
        .write_display_settings_profile(&profile, &mut services.env.log)
        .unwrap();

      // Initial render draws system info and the row-1 separator.
      assert!(step_top_bar(services, shell, now, vec![]).should_present);
      let rows = rendered_rows(services, shell, unit);
      assert_eq!(rows.len(), 2);
      assert!(rows[1].starts_with("───"));

      // No redundant presentation before the 2-second fixed sample elapses.
      assert!(
        !step_top_bar(services, shell, now + Duration::from_millis(500), vec![]).should_present
      );

      // Crossing 2 seconds runs fixed sampling, scheduling an immediate on-demand render wakeup.
      let sample_outcome = step_top_bar(services, shell, now + Duration::from_secs(2), vec![]);
      assert_eq!(
        sample_outcome.next_wakeup_deadline,
        Some(now + Duration::from_secs(2))
      );
      assert!(step_top_bar(services, shell, now + Duration::from_secs(2), vec![]).should_present);

      // Cycling switches to Custom view and renders the configured text.
      let outcome = step_top_bar(
        services,
        shell,
        now + Duration::from_millis(2100),
        vec![(UnitTarget::Broadcast, HostEvent::TopBarCycleRequested)],
      );
      assert!(outcome.should_present);
      let rows = rendered_rows(services, shell, unit);
      assert!(rows[0].contains("CUSTOM BAR"));
      assert!(rows[1].starts_with("───"));

      // Cycling again returns to SystemInfo.
      let outcome = step_top_bar(
        services,
        shell,
        now + Duration::from_millis(2200),
        vec![(UnitTarget::Broadcast, HostEvent::TopBarCycleRequested)],
      );
      assert!(outcome.should_present);
      let rows = rendered_rows(services, shell, unit);
      assert!(!rows[0].contains("CUSTOM BAR"));
    });
  }

  #[test]
  fn preview_preserves_view_and_reads_session_text_on_restore() {
    with_top_bar(|services, shell, unit, now| {
      let mut settings = services.env.effective_display_settings();
      settings.top_toolbar_custom_text = "Session text".into();
      services.env.session_display_override = Some(settings);
      let mut send = |event| {
        step_top_bar(services, shell, now, vec![(UnitTarget::Unit(unit), event)]);
        rendered_rows(services, shell, unit)[0].clone()
      };
      assert!(send(HostEvent::TopBarPreview(Some("Draft".into()))).contains("Draft"));
      assert!(send(HostEvent::TopBarCycleRequested).contains("Draft"));
      let original = send(HostEvent::TopBarPreview(None));
      assert!(!original.contains("Draft") && !original.contains("Session text"));
      assert!(send(HostEvent::TopBarCycleRequested).contains("Session text"));
      assert!(send(HostEvent::TopBarPreview(Some("Draft 2".into()))).contains("Draft 2"));
      assert!(send(HostEvent::TopBarPreview(None)).contains("Session text"));
      assert_ne!(
        services
          .env
          .storage
          .display_settings_profile()
          .top_toolbar_custom_text,
        "Session text"
      );
    });
  }

  #[test]
  fn smoothing_and_unit_formatters_remain_stable() {
    assert_eq!(smooth(10.0, 30.0, false), 30.0);
    assert_eq!(smooth(10.0, 30.0, true), 15.0);
    assert_eq!(byte_rate(512.0), "512.0B/s");
    assert_eq!(byte_rate(1536.0), "1.5KB/s");
    assert_eq!(percent_field(80.7), "80.7% ");
    assert_eq!(rate_field(1536.0), "1.5KB/s   ");
  }

  #[test]
  fn system_info_renders_localized_metrics_without_prefix_or_placeholder_leaks() {
    with_top_bar(|services, shell, unit, now| {
      services.env.i18n.load_embedded_fallback();
      assert!(step_top_bar(services, shell, now, vec![]).should_present);
      let rows = rendered_rows(services, shell, unit);
      for token in ["CPU", "MEM", "NET", "FPS"] {
        assert!(rows[0].contains(token), "missing {token} in {:?}", rows[0]);
      }
      assert!(!rows[0].contains("f%"), "literal f% leaked: {:?}", rows[0]);
      assert!(
        !rows[0].contains("{value:"),
        "unresolved placeholder leaked: {:?}",
        rows[0]
      );

      // DomainChanged(I18N) and DomainChanged(DISPLAY) both schedule a redraw.
      assert!(
        step_top_bar(
          services,
          shell,
          now + Duration::from_millis(100),
          vec![(
            UnitTarget::Broadcast,
            HostEvent::DomainChanged(DomainMask::I18N),
          )],
        )
        .should_present
      );
      assert!(
        step_top_bar(
          services,
          shell,
          now + Duration::from_millis(200),
          vec![(
            UnitTarget::Broadcast,
            HostEvent::DomainChanged(DomainMask::DISPLAY),
          )],
        )
        .should_present
      );
    });
  }
}
