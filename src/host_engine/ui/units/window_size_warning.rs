//! Render a full-screen localized warning until the terminal meets the required size.

use super::page::{host_render_context, register_action_map};
use crate::host_engine::app::host::{
  DomainMask, HostCommand, HostContext, HostEnv, HostEvent, WindowSizeExitMode, on_demand,
};
use crate::host_engine::core::{HostFaultDomain, with_fault_domain};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, OcclusionPolicy, OcclusionScope, RenderSurface, UnitEvent, UnitSpec,
};
use crate::host_engine::services::ui::{UiHost, UiRenderContext};
use crate::host_engine::services::{
  ActionMapEntry, DrawTextParams, EventEnvelope, EventSeq, KeyState, LayerBand, LayerId,
  MouseButton, MouseEventKind, RichTextParams, TerminalColor, TextColor, TextMode, ViewportId,
  measure_draw_text_width, next_event_seq,
};

const EXIT_ACTION: &str = "window_size.exit";
const HINT_COLOR: TextColor = TextColor::Rgb {
  r: 85,
  g: 87,
  b: 83,
};

impl WindowSizeWarningUnit {
  fn action_map() -> [ActionMapEntry; 1] {
    [ActionMapEntry {
      action: EXIT_ACTION.to_string(),
      description: "Exit / Back".to_string(),
      keys: vec![vec!["esc".to_string()]],
      priority: 0,
    }]
  }
}

/// Full-screen opaque overlay warning the player when the terminal is below minimum dimensions.
pub(crate) struct WindowSizeWarningUnit {
  ui: UiHost,
  width: u64,
  height: u64,
  mode: WindowSizeExitMode,
}

impl WindowSizeWarningUnit {
  /// Store the required terminal geometry in columns and rows.
  ///
  /// # Arguments
  ///
  /// * `width` - Minimum physical columns.
  /// * `height` - Minimum physical rows including visible chrome.
  /// * `mode` - The session that will handle the exit command.
  pub(crate) fn new(width: u64, height: u64, mode: WindowSizeExitMode) -> Self {
    Self {
      ui: UiHost::new(),
      width,
      height,
      mode,
    }
  }

  /// Configure a global opaque warning above the ordinary runtime scene.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("window-size-warning", region, LayerBand::Overlay, 800)
      .with_occlusion(OcclusionPolicy::Opaque)
      .with_occlusion_scope(OcclusionScope::Global)
      .with_timing(on_demand())
      .with_ime_lock(true)
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for WindowSizeWarningUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    register_action_map(ctx, &Self::action_map());
    ctx.request_render();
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
        ctx.emit_command(HostCommand::WindowSizeExit);
      }
      UnitEvent::Pointer(pointer)
        if pointer.inside_viewport
          && pointer.event.kind == MouseEventKind::Press
          && pointer.event.button == Some(MouseButton::Right) =>
      {
        ctx.emit_command(HostCommand::WindowSizeExit);
      }
      UnitEvent::Custom(HostEvent::WindowSizeContext {
        required_width,
        required_height,
        mode,
      }) => {
        self.width = *required_width;
        self.height = *required_height;
        self.mode = *mode;
        ctx.request_render();
      }
      UnitEvent::Custom(HostEvent::DomainChanged(mask)) if mask.contains(DomainMask::I18N) => {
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

    let i18n = &ctx.env().i18n;
    let title = i18n.get_runtime_text("window_size", "window_size.title");
    let tip = i18n.get_runtime_text("window_size", "window_size.tip");
    let required_prefix = i18n.get_runtime_text("window_size", "window_size.required");
    let current_prefix = i18n.get_runtime_text("window_size", "window_size.current");
    let hint = i18n.get_runtime_text(
      "window_size",
      match self.mode {
        WindowSizeExitMode::Host => "window_size.action.exit.host",
        WindowSizeExitMode::Game => "window_size.action.exit.game",
        WindowSizeExitMode::Screensaver => "window_size.action.exit.screensaver",
      },
    );

    let required_line = format_dimension_line(&required_prefix, self.width, self.height);
    let current_line = format_dimension_line(
      &current_prefix,
      u64::from(viewport.width),
      u64::from(viewport.height),
    );
    let key_params = RichTextParams::from_action_map(&Self::action_map(), "window_size.");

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

    let yellow = Some(TextColor::Terminal(TerminalColor::BrightYellow));
    let red = Some(TextColor::Terminal(TerminalColor::BrightRed));

    with_fault_domain(HostFaultDomain::TerminalRender, || {
      let mut render = host_render_context(ctx, surface);
      let layer = render.ensure_primary_layer(0, true, None);
      render.clear_primary_layer();
      self.ui.begin_render();
      draw_centered_line(&mut render, layer, title_y, title, yellow, None);
      for (offset, (line, fg)) in [(tip, None), (required_line, yellow), (current_line, red)]
        .into_iter()
        .enumerate()
      {
        let y = content_start_y.saturating_add(offset as u16);
        if y < viewport.height {
          draw_centered_line(&mut render, layer, y, line, fg, None);
        }
      }
      if hint_y != title_y {
        draw_centered_line(
          &mut render,
          layer,
          hint_y,
          hint,
          Some(HINT_COLOR),
          Some(key_params),
        );
      }
      self
        .ui
        .end_render(EventSeq(next_event_seq()), render.frame_number);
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
  render: &mut UiRenderContext<'_>,
  layer: LayerId,
  y: u16,
  text: String,
  fg: Option<TextColor>,
  params: Option<RichTextParams>,
) {
  let mut draw = DrawTextParams {
    x: 0,
    y,
    text,
    text_mode: TextMode::Auto,
    params,
    fg,
    text_direction: render.text_direction,
    max_width: Some(render.viewport.width),
    ..Default::default()
  };
  let width = measure_draw_text_width(&draw).min(render.viewport.width);
  draw.x = render.center_x(width);
  render.render.draw_text(render.layers, layer, &draw);
}

#[cfg(test)]
mod tests {
  use std::time::Instant;

  use super::*;
  use crate::host_engine::app::EngineServices;
  use crate::host_engine::app::host::{HostRegions, HostShell, close_scene, spawn};
  use crate::host_engine::services::app_shell::ShellServices;
  use crate::host_engine::services::{
    FrameService, FunnelInputEvent, InputBackendKind, InputFrameEvent, Key, KeyTransition,
    KeyTransitionKind, ModifiersState, PointerEvent, Sequenced,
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
      WindowSizeWarningUnit::new(95, 24, WindowSizeExitMode::Host),
    );
    test(&mut services, &mut shell, unit, now);
    close_scene(&mut shell, &mut services);
    drop(services);
    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn centers_the_localized_total_requirement_and_current_terminal_size() {
    use crate::host_engine::app::host::required_terminal_size;
    use crate::host_engine::services::app_shell::UnitTarget;
    use crate::host_engine::services::{TerminalColor, TextColor};

    with_warning(|services, shell, unit, now| {
      services.env.i18n.load_embedded_fallback();
      let (required_width, required_height) = required_terminal_size(true);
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
        vec![(
          UnitTarget::Unit(unit),
          HostEvent::WindowSizeContext {
            required_width,
            required_height,
            mode: WindowSizeExitMode::Host,
          },
        )],
        &[],
      );
      let group = shell.unit_layer_group(unit).unwrap();
      let layer = services.layers.primary_layer(group).unwrap();
      let rows = services.layers.layer(layer).unwrap().buffer.cells_slice();
      for (y, text, color) in [
        (1, "Terminal Too Small", TerminalColor::BrightYellow),
        (
          7,
          "Terminal needs at least: 95 x 26",
          TerminalColor::BrightYellow,
        ),
        (8, "Current terminal: 60 x 14", TerminalColor::BrightRed),
      ] {
        let row = &rows[y * 60..(y + 1) * 60];
        let line: String = row.iter().map(|cell| cell.text.as_str()).collect();
        let x = (60 - text.len()) / 2;
        assert_eq!(line.trim(), text);
        assert_eq!(line.find(text), Some(x));
        assert_eq!(row[x].style.foreground, Some(TextColor::Terminal(color)));
      }
    });
  }

  #[test]
  fn changing_session_mode_updates_the_localized_exit_action() {
    use crate::host_engine::services::app_shell::UnitTarget;
    with_warning(|services, shell, unit, now| {
      services.env.i18n.load_embedded_fallback();
      for (mode, hint) in [
        (WindowSizeExitMode::Game, "Back to Game List"),
        (WindowSizeExitMode::Screensaver, "Exit Screensaver"),
        (WindowSizeExitMode::Host, "Quit"),
      ] {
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
          vec![(
            UnitTarget::Unit(unit),
            HostEvent::WindowSizeContext {
              required_width: 95,
              required_height: 24,
              mode,
            },
          )],
          &[],
        );
        let text = crate::host_engine::app::host::tests::rendered_text(services, shell, unit);
        assert!(text.lines().last().unwrap().contains(hint), "{text}");
      }
    });
  }

  #[test]
  fn escape_action_requests_window_exit() {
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
      assert!(
        matches!(outcome.commands.as_slice(), [(id,HostCommand::WindowSizeExit)] if *id == unit)
      );
    });
  }

  #[test]
  fn right_click_inside_viewport_requests_window_exit_and_left_click_does_not() {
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
      assert!(
        matches!(outcome.commands.as_slice(), [(id,HostCommand::WindowSizeExit)] if *id == unit)
      );
    });
  }

  #[test]
  fn spec_enables_ime_lock_and_language_pack_styles_override_default_fg() {
    use crate::host_engine::services::app_shell::UnitTarget;
    use std::collections::HashMap;

    let spec = WindowSizeWarningUnit::spec(ViewportId(1));
    assert!(spec.input.ime_lock);

    with_warning(|services, shell, unit, now| {
      services.env.i18n.load_embedded_fallback();
      let outcome = shell.step_tick(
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
      );
      assert!(outcome.ime_locked);

      services.env.i18n.insert_runtime_namespace(
        "window_size",
        HashMap::from([
          (
            "window_size.title".into(),
            "f%<fg:cyan><b>Custom</b></fg>".into(),
          ),
          ("window_size.tip".into(), "f%Resize".into()),
          ("window_size.required".into(), "f%Need: ".into()),
          ("window_size.current".into(), "f%Now: ".into()),
          (
            "window_size.action.exit.host".into(),
            "f%{key:window_size.exit} Bye".into(),
          ),
        ]),
      );
      services.env.i18n.set_current_language("en_us");
      shell.step_tick(
        now + std::time::Duration::from_millis(16),
        &mut ShellServices {
          layout: &mut services.layout,
          layers: &mut services.layers,
          actions: &mut services.actions,
          frames: &mut services.frames,
        },
        &mut services.env,
        &[],
        vec![(
          UnitTarget::Broadcast,
          HostEvent::DomainChanged(DomainMask::I18N),
        )],
        &[],
      );

      let group = shell.unit_layer_group(unit).unwrap();
      let layer = services.layers.primary_layer(group).unwrap();
      let cells = services.layers.layer(layer).unwrap().buffer.cells_slice();
      let all_text: String = cells.iter().map(|cell| cell.text.as_str()).collect();
      assert!(!all_text.contains("f%"));
      let title_row = &cells[60..120];
      let title_line: String = title_row.iter().map(|cell| cell.text.as_str()).collect();
      assert_eq!(title_line.trim(), "Custom");
      let start = title_line.find("Custom").unwrap();
      assert_eq!(
        title_row[start].style.foreground,
        Some(TextColor::Terminal(TerminalColor::Cyan))
      );
      assert!(title_row[start].style.bold);
    });
  }
}
