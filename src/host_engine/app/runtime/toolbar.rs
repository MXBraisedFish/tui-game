//! Host toolbar state, controls, and terminal-cell rendering.

use std::time::Duration;

use sysinfo::{Networks, System};

use super::*;
use crate::host_engine::services::{LayerBand, LayerGroupId, LayerId, LayerSpec, Rect};

const SAMPLE_INTERVAL: Duration = Duration::from_secs(2);
const SMOOTHING: f32 = 0.25;

/// The top toolbar view representation used by this module.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum TopToolbarView {
  /// The system info setting for top toolbar view.
  #[default]
  SystemInfo,
  /// The custom setting for top toolbar view.
  Custom,
}

impl TopToolbarView {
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

/// The current toolbar mode and its temporary interaction state.
pub(super) struct TopToolbarRuntime {
  view: TopToolbarView,
  system: System,
  networks: Networks,
  sample_elapsed: Duration,
  sampled_frames: u64,
  snapshot: SystemSnapshot,
}

impl TopToolbarRuntime {
  /// Create a toolbar with no accumulated performance samples.
  pub(super) fn new() -> Self {
    Self {
      view: TopToolbarView::default(),
      system: System::new_all(),
      networks: Networks::new_with_refreshed_list(),
      sample_elapsed: Duration::ZERO,
      sampled_frames: 0,
      snapshot: SystemSnapshot::default(),
    }
  }

  /// Advance to the next toolbar display mode.
  pub(super) fn cycle(&mut self) {
    self.view = self.view.next();
  }

  /// Count one completed presentation for the next toolbar sample.
  pub(super) fn record_frame(&mut self) {
    self.sampled_frames = self.sampled_frames.saturating_add(1);
  }

  /// Advance host state using the elapsed host time.
  pub(super) fn update(&mut self, dt: Duration) {
    self.sample_elapsed = self.sample_elapsed.saturating_add(dt);
    if self.sample_elapsed < SAMPLE_INTERVAL {
      return;
    }

    let seconds = self.sample_elapsed.as_secs_f64().max(0.001);
    let fps = self.sampled_frames as f32 / seconds as f32;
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
    self.sample_elapsed = Duration::ZERO;
    self.sampled_frames = 0;
  }

  /// Render the top toolbar runtime into its requested terminal-cell surface.
  ///
  /// # Arguments
  ///
  /// * `services` - The application services supplied by the lifecycle phase.
  /// * `custom_text` - The custom text.
  pub(super) fn render(&mut self, services: &mut EngineServices, custom_text: Option<&str>) {
    let Some(top) = services.host_objects.area_rect(HostAreaKind::TopBar) else {
      return;
    };
    let Some(separator) = services.host_objects.area_rect(HostAreaKind::Separator) else {
      return;
    };
    if top.width == 0 {
      return;
    }

    let physical = services.layout.physical_size();
    let mut spec = LayerSpec::new(
      LayerGroupId::HOST_CHROME,
      LayerBand::HostChrome,
      Rect {
        x: 0,
        y: 0,
        width: physical.width,
        height: physical.height,
      },
    );
    spec.band_priority = 10;
    spec.opaque = false;
    spec.event_passthrough = true;
    let layer = services.canvas.create_layer(spec);

    services.render.draw_formatted_text(
      &mut services.canvas,
      layer,
      &DrawTextParams {
        x: separator.x,
        y: separator.y,
        text: "─".repeat(separator.width as usize),
        max_width: Some(separator.width),
        ..Default::default()
      },
    );

    let view = if custom_text.is_some() {
      TopToolbarView::Custom
    } else {
      self.view
    };
    match view {
      TopToolbarView::SystemInfo => self.draw_system_info(services, layer, top),
      TopToolbarView::Custom => {
        let text = custom_text.map(str::to_owned).unwrap_or_else(|| {
          services
            .storage
            .display_settings_profile()
            .top_toolbar_custom_text
            .clone()
        });
        self.draw_centered(services, layer, top, text);
      }
    }
  }

  fn draw_system_info(&self, services: &mut EngineServices, layer: LayerId, rect: Rect) {
    let cpu = percent_field(self.snapshot.cpu);
    let memory = percent_field(self.snapshot.memory);
    let upload = rate_field(self.snapshot.upload);
    let download = rate_field(self.snapshot.download);
    let fps = format!("{:<6.1}", self.snapshot.fps.min(9999.9));
    let cpu = toolbar_value(services, "toolbar.system_info.cpu", "{cpu}", &cpu);
    let memory = toolbar_value(services, "toolbar.system_info.mem", "{mem}", &memory);
    let net = services
      .i18n
      .get_runtime_text("toolbar", "toolbar.system_info.net");
    let upload = toolbar_value(
      services,
      "toolbar.system_info.net.upload",
      "{upload}",
      &upload,
    );
    let download = toolbar_value(
      services,
      "toolbar.system_info.net.download",
      "{download}",
      &download,
    );
    let fps = toolbar_value(services, "toolbar.system_info.net.fps", "{fps}", &fps);
    let text = format!("{cpu}  {memory}  {net} {upload} {download}  {fps}");
    self.draw_centered(services, layer, rect, format!("f%{text}"));
  }

  fn draw_centered(&self, services: &mut EngineServices, layer: LayerId, rect: Rect, text: String) {
    let width = services.layout.get_text_width(&text, None).min(rect.width);
    services.render.draw_formatted_text(
      &mut services.canvas,
      layer,
      &DrawTextParams {
        x: rect.x.saturating_add(rect.width.saturating_sub(width) / 2),
        y: rect.y,
        text,
        max_width: Some(width),
        ..Default::default()
      },
    );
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
    current + (sample - current) * SMOOTHING as f64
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
  format!("{:<10}", byte_rate(bytes))
}

fn toolbar_value(services: &EngineServices, key: &str, placeholder: &str, value: &str) -> String {
  services
    .i18n
    .get_runtime_text("toolbar", key)
    .replace(placeholder, value)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn toolbar_view_cycles_through_every_view() {
    let mut view = TopToolbarView::SystemInfo;
    for expected in [TopToolbarView::Custom, TopToolbarView::SystemInfo] {
      view = view.next();
      assert_eq!(view, expected);
    }
  }

  #[test]
  fn byte_rate_uses_binary_units() {
    assert_eq!(byte_rate(512.0), "512.0B/s");
    assert_eq!(byte_rate(1536.0), "1.5KB/s");
    assert_eq!(byte_rate(1024.0 * 1024.0), "1.0MB/s");
    assert_eq!(byte_rate(1024.0 * 1024.0 * 1024.0), "1.0GB/s");
  }

  #[test]
  fn toolbar_numeric_fields_are_left_aligned_and_fixed_width() {
    assert_eq!(percent_field(80.7), "80.7% ");
    assert_eq!(percent_field(100.0), "100.0%");
    assert_eq!(rate_field(1536.0), "1.5KB/s   ");
  }

  #[test]
  fn smoothing_keeps_only_a_fraction_of_the_new_sample() {
    assert_eq!(smooth(10.0, 30.0, false), 30.0);
    assert_eq!(smooth(10.0, 30.0, true), 15.0);
  }
}
