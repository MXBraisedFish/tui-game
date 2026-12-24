//! Render a full-screen localized warning until the terminal meets the required size.

use crate::host_engine::app::host::{HostCommand, HostContext, HostEnv, HostEvent, on_demand};
use crate::host_engine::core::{HostFaultDomain, with_fault_domain};
use crate::host_engine::services::EventEnvelope;
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, OcclusionPolicy, OcclusionScope, RenderSurface, UnitEvent, UnitSpec,
};
use crate::host_engine::services::{
  ActionMapEntry, DrawTextParams, KeyState, LayerBand, LayoutService, MouseButton, MouseEventKind,
  RichTextParams, Size, ViewportId, measure_text_width, translate_action_bindings,
};

const EXIT_ACTION: &str = "window_size.exit";

/// Full-screen opaque overlay warning the player when the terminal is below minimum dimensions.
pub(crate) struct WindowSizeWarningUnit {
  width: u64,
  height: u64,
}

impl WindowSizeWarningUnit {
  /// Store the required terminal geometry in columns and rows.
  pub(crate) fn new(width: u64, height: u64) -> Self {
    Self { width, height }
  }

  /// Configure a global opaque warning above the ordinary runtime scene.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("window-size-warning", region, LayerBand::Overlay, 800)
      .with_occlusion(OcclusionPolicy::Opaque)
      .with_occlusion_scope(OcclusionScope::Global)
      .with_timing(on_demand())
  }

  fn action_map() -> [ActionMapEntry; 1] {
    [ActionMapEntry {
      action: EXIT_ACTION.to_string(),
      description: "Exit / Back".to_string(),
      keys: vec![vec!["esc".to_string()]],
      priority: 0,
    }]
  }

  fn key_params() -> RichTextParams {
    RichTextParams::from_action_map(&Self::action_map(), "window_size.")
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for WindowSizeWarningUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    let bindings =
      translate_action_bindings(&Self::action_map()).expect("valid window size warning actions");
    ctx.set_actions(bindings);
  }

  fn handle_event(
    &mut self,
    ctx: &mut HostContext<'_>,
    event: &EventEnvelope<UnitEvent<HostEvent>>,
  ) {
    match &event.payload {
      UnitEvent::Action(action)
        if action.state == KeyState::Pressed && action.action == EXIT_ACTION =>
      {
        ctx.emit_command(HostCommand::Quit);
      }
      UnitEvent::Pointer(pointer)
        if pointer.inside_viewport
          && pointer.event.kind == MouseEventKind::Press
          && pointer.event.button == Some(MouseButton::Right) =>
      {
        ctx.emit_command(HostCommand::Quit);
      }
      UnitEvent::Custom(HostEvent::WindowSizeRequirement {
        required_width,
        required_height,
      }) => {
        self.width = *required_width;
        self.height = *required_height;
        ctx.request_render();
      }
      UnitEvent::ViewportChanged { .. } => {
        ctx.request_render();
      }
      _ => {}
    }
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

    let bounds = Size {
      width: viewport.width,
      height: viewport.height,
    };
    let i18n = &ctx.env().i18n;
    let title = i18n.get_runtime_text("window_size", "window_size.title");
    let tip = i18n.get_runtime_text("window_size", "window_size.tip");
    let required_prefix = i18n.get_runtime_text("window_size", "window_size.required");
    let current_prefix = i18n.get_runtime_text("window_size", "window_size.current");
    let hint = i18n.get_runtime_text("window_size", "window_size.action.exit.host");

    let required_line = format_dimension_line(&required_prefix, self.width, self.height);
    let current_line = format_dimension_line(
      &current_prefix,
      u64::from(viewport.width),
      u64::from(viewport.height),
    );
    let key_params = Self::key_params();

    let title_y: u16 = if viewport.height > 1 { 1 } else { 0 };
    let hint_y = viewport.height.saturating_sub(1);
    let content_lines: u16 = 3;
    let available = hint_y.saturating_sub(title_y).saturating_sub(1);
    let content_start_y = if available > content_lines {
      title_y
        .saturating_add(1)
        .saturating_add((available - content_lines) / 2)
    } else {
      title_y.saturating_add(1)
    };

    let title_rich = format!("f%<fg:bright_yellow><b>{title}</b></fg>");
    let required_rich = format!("f%<fg:bright_yellow>{required_line}</fg>");
    let current_rich = format!("f%<fg:bright_red>{current_line}</fg>");
    let hint_rich = format!("f%<fg:rgb(85,87,83)>{hint}</fg>");

    with_fault_domain(HostFaultDomain::TerminalRender, || {
      let (group, band) = (surface.layer_group, surface.band);
      let layers = surface.layers_mut();
      let layer = layers.ensure_primary_layer(group, band, 0, true, None);
      layers.clear_layer(layer);

      let renderer = &mut ctx.env_mut().render;
      draw_centered_line(renderer, layers, layer, bounds, title_y, title_rich, None);
      if content_start_y < viewport.height {
        draw_centered_line(renderer, layers, layer, bounds, content_start_y, tip, None);
      }
      if content_start_y.saturating_add(1) < viewport.height {
        draw_centered_line(
          renderer,
          layers,
          layer,
          bounds,
          content_start_y.saturating_add(1),
          required_rich,
          None,
        );
      }
      if content_start_y.saturating_add(2) < viewport.height {
        draw_centered_line(
          renderer,
          layers,
          layer,
          bounds,
          content_start_y.saturating_add(2),
          current_rich,
          None,
        );
      }
      if hint_y < viewport.height && hint_y != title_y {
        draw_centered_line(
          renderer,
          layers,
          layer,
          bounds,
          hint_y,
          hint_rich,
          Some(key_params),
        );
      }
    });
    None
  }
}

fn format_dimension_line(prefix: &str, width: u64, height: u64) -> String {
  let separator = if prefix.is_empty() || prefix.ends_with([' ', '：', ':']) {
    ""
  } else {
    " "
  };
  format!("{prefix}{separator}{width} x {height}")
}

fn draw_centered_line(
  renderer: &mut crate::host_engine::services::RenderService,
  layers: &mut crate::host_engine::services::LayerService,
  layer: crate::host_engine::services::LayerId,
  bounds: Size,
  y: u16,
  text: String,
  params: Option<RichTextParams>,
) {
  let width = measure_text_width(&text, params.as_ref()).min(bounds.width);
  let x = LayoutService::resolve_x_in(bounds, LayoutService::ALIGN_CENTER, width, 0);
  renderer.draw_text(
    layers,
    layer,
    &DrawTextParams {
      x,
      y,
      text,
      params,
      max_width: Some(bounds.width),
      ..Default::default()
    },
  );
}

#[cfg(test)]
mod tests {
  use std::time::Instant;

  use super::*;
  use crate::host_engine::app::EngineServices;
  use crate::host_engine::app::host::{HostRegions, HostShell, close_scene, spawn};
  use crate::host_engine::services::app_shell::ShellServices;
  use crate::host_engine::services::{
    EventSeq, FrameService, FunnelInputEvent, InputBackendKind, InputFrameEvent, Key,
    KeyTransition, KeyTransitionKind, ModifiersState, PointerEvent, Sequenced, next_event_seq,
  };

  fn with_warning(
    test: impl FnOnce(
      &mut EngineServices,
      &mut HostShell,
      crate::host_engine::services::app_shell::UnitId,
      Instant,
    ),
  ) {
    let root = std::env::temp_dir().join(format!(
      "tg-win-size-unit-{}-{}",
      std::process::id(),
      next_event_seq(),
    ));
    std::fs::create_dir_all(root.join("data/profiles")).unwrap();
    let mut services = EngineServices::for_test(root.clone());
    let now = Instant::now();
    services.frames = FrameService::new(now);
    services.layout.resize_physical(60, 14);
    let regions = HostRegions::initialize(&mut services.layout, false);
    let mut shell = HostShell::new();
    let unit = spawn(
      &mut shell,
      &mut services,
      WindowSizeWarningUnit::spec(regions.global_overlay),
      WindowSizeWarningUnit::new(95, 24),
    );
    test(&mut services, &mut shell, unit, now);
    close_scene(&mut shell, &mut services);
    drop(services);
    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn escape_action_emits_quit() {
    with_warning(|services, shell, unit, now| {
      services.input.begin_frame();
      services.input.push_funnel_event(Sequenced {
        seq: EventSeq(next_event_seq()),
        event: FunnelInputEvent::Key(KeyTransition {
          key: Key::Esc,
          kind: KeyTransitionKind::Press,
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

      let outcome = shell.step_tick(
        now,
        &mut ShellServices {
          layout: &mut services.layout,
          layers: &mut services.layers,
          actions: &mut services.actions,
          frames: &mut services.frames,
        },
        &mut services.env,
        services.input.frame_events(),
        vec![],
        &[],
      );
      assert_eq!(outcome.commands, vec![(unit, HostCommand::Quit)]);
    });
  }

  #[test]
  fn right_click_inside_viewport_emits_quit_and_left_click_does_not() {
    with_warning(|services, shell, unit, now| {
      let left = Sequenced {
        seq: EventSeq(next_event_seq()),
        event: InputFrameEvent::Pointer(PointerEvent {
          kind: MouseEventKind::Press,
          button: Some(MouseButton::Left),
          position: Some((10, 5)),
          scroll: None,
          modifiers: ModifiersState::default(),
        }),
      };
      let outcome = shell.step_tick(
        now,
        &mut ShellServices {
          layout: &mut services.layout,
          layers: &mut services.layers,
          actions: &mut services.actions,
          frames: &mut services.frames,
        },
        &mut services.env,
        &[left],
        vec![],
        &[],
      );
      assert!(outcome.commands.is_empty());

      let right = Sequenced {
        seq: EventSeq(next_event_seq()),
        event: InputFrameEvent::Pointer(PointerEvent {
          kind: MouseEventKind::Press,
          button: Some(MouseButton::Right),
          position: Some((10, 5)),
          scroll: None,
          modifiers: ModifiersState::default(),
        }),
      };
      let outcome = shell.step_tick(
        now + std::time::Duration::from_millis(16),
        &mut ShellServices {
          layout: &mut services.layout,
          layers: &mut services.layers,
          actions: &mut services.actions,
          frames: &mut services.frames,
        },
        &mut services.env,
        &[right],
        vec![],
        &[],
      );
      assert_eq!(outcome.commands, vec![(unit, HostCommand::Quit)]);
    });
  }
}
