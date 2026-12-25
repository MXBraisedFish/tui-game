//! Full-screen black screensaver shell that blocks ordinary input until a system hotkey toggles it.

use super::page::host_render_context;
use crate::host_engine::app::host::{
  DomainMask, HostCommand, HostContext, HostEnv, HostEvent, on_demand,
};
use crate::host_engine::core::{HostFaultDomain, with_fault_domain};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, OcclusionPolicy, OcclusionScope, RenderSurface, UnitEvent, UnitSpec,
};
use crate::host_engine::services::ui::{TextWrapMode, UiHost};
use crate::host_engine::services::{
  DrawTextParams, EventEnvelope, EventSeq, LayerBand, TerminalColor, TextAlign, TextColor,
  TextMode, TextStyle, ViewportId, measure_draw_text_size,
};

/// Screensaver shell presenting the active title over an opaque black frame.
pub(crate) struct ScreensaverUnit {
  title: String,
  host: UiHost,
}

impl ScreensaverUnit {
  /// Create the screensaver unit.
  pub(crate) fn new(title: String) -> Self {
    Self {
      title,
      host: UiHost::new(),
    }
  }

  /// Configure the global overlay.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("screensaver", region, LayerBand::Overlay, 750)
      .with_occlusion(OcclusionPolicy::Opaque)
      .with_occlusion_scope(OcclusionScope::Global)
      .with_timing(on_demand())
      .with_ime_lock(true)
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for ScreensaverUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    ctx.request_render();
  }

  fn handle_event(
    &mut self,
    ctx: &mut HostContext<'_>,
    event: &EventEnvelope<UnitEvent<HostEvent>>,
  ) {
    match &event.payload {
      // TODO(biz-lua-screensaver): Render the active Lua screensaver frames behind this shell.
      UnitEvent::Pointer(_) => {
        // Screensavers block ordinary pointer interaction; system hotkeys toggle dismissal.
        ctx.consume_pointer();
      }
      UnitEvent::Custom(HostEvent::DomainChanged(mask)) if mask.contains(DomainMask::I18N) => {
        ctx.request_render();
      }
      UnitEvent::RouteActiveChanged { active: true }
      | UnitEvent::ViewportChanged { .. }
      | UnitEvent::Window(_) => ctx.request_render(),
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
    with_fault_domain(HostFaultDomain::TerminalRender, || {
      let mut render = host_render_context(ctx, surface);
      let layer =
        render.ensure_primary_layer(0, true, Some(TextColor::Terminal(TerminalColor::Black)));
      render.clear_primary_layer();
      render.render.draw_filled_rect_styled(
        render.layers,
        layer,
        0,
        0,
        viewport.width,
        viewport.height,
        ' ',
        TextStyle {
          background: Some(TextColor::Terminal(TerminalColor::Black)),
          ..Default::default()
        },
      );
      let mut draw = DrawTextParams::new(0, 0, &self.title);
      draw.text_mode = TextMode::Auto;
      draw.text_direction = render.text_direction;
      draw.bg = Some(TextColor::Terminal(TerminalColor::Black));
      draw.wrap_mode = TextWrapMode::Auto;
      draw.line_align = TextAlign::Center;
      draw.max_width = Some(viewport.width);
      draw.max_height = Some(viewport.height);
      let size = measure_draw_text_size(&draw);
      draw.x = render.center_x(size.width.min(viewport.width));
      draw.y = render.middle_y(size.height.min(viewport.height));
      self.host.begin_render();
      render.render.draw_text(render.layers, layer, &draw);
      let _ = self.host.end_render(EventSeq(0), render.frame_number);
    });
    None
  }

  fn exit(&mut self, _ctx: &mut HostContext<'_>) {
    self.host.cancel_interactions(EventSeq(0), 0);
  }
}

#[cfg(test)]
mod tests {
  use std::time::{Duration, Instant};

  use super::*;
  use crate::host_engine::app::EngineServices;
  use crate::host_engine::app::host::{HostRegions, HostShell, close_scene, spawn};
  use crate::host_engine::services::app_shell::{ShellServices, UnitId};
  use crate::host_engine::services::{
    FrameService, FunnelInputEvent, InputBackendKind, Key, KeyTransition, KeyTransitionKind,
    ModifiersState, MouseButton, MouseEventKind, PointerEvent, Sequenced, WindowEvent,
    next_event_seq,
  };

  fn with_screensaver(test: impl FnOnce(&mut EngineServices, &mut HostShell, UnitId, Instant)) {
    let root = std::env::temp_dir().join(format!(
      "tg-screensaver-unit-{}-{}",
      std::process::id(),
      next_event_seq(),
    ));
    std::fs::create_dir_all(root.join("data/profiles")).unwrap();
    let mut services = EngineServices::for_test(root.clone());
    services.env.i18n.load_embedded_fallback();
    let now = Instant::now();
    services.frames = FrameService::new(now);
    services.layout.resize_physical(40, 10);
    let regions = HostRegions::initialize(&mut services.layout, false);
    let mut shell = HostShell::new();
    let id = spawn(
      &mut shell,
      &mut services,
      ScreensaverUnit::spec(regions.global_overlay),
      ScreensaverUnit::new("Screensaver".into()),
    );
    test(&mut services, &mut shell, id, now);
    close_scene(&mut shell, &mut services);
    drop(services);
    let _ = std::fs::remove_dir_all(root);
  }

  fn step(
    services: &mut EngineServices,
    shell: &mut HostShell,
    at: Instant,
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
      vec![],
      &[],
    )
  }

  fn send_event(services: &mut EngineServices, shell: &mut HostShell, event: FunnelInputEvent) {
    services.input.begin_frame();
    services.input.push_funnel_event(Sequenced {
      seq: crate::host_engine::services::EventSeq(next_event_seq()),
      event,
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

  fn layer_text(services: &EngineServices, shell: &HostShell, id: UnitId) -> String {
    let group = shell.unit_layer_group(id).unwrap();
    let layer_id = services.layers.primary_layer(group).unwrap();
    let layer = services.layers.layer(layer_id).unwrap();
    layer
      .buffer
      .cells_slice()
      .iter()
      .map(|cell| cell.text.as_str())
      .collect()
  }

  #[test]
  fn spec_is_global_p750_opaque_overlay() {
    let spec = ScreensaverUnit::spec(ViewportId(9));
    assert_eq!(spec.tag, "screensaver");
    assert_eq!(spec.region, ViewportId(9));
    assert_eq!(spec.band, LayerBand::Overlay);
    assert_eq!(spec.priority, 750);
    assert_eq!(spec.occlusion, OcclusionPolicy::Opaque);
    assert_eq!(spec.occlusion_scope, OcclusionScope::Global);
    assert!(spec.input.ime_lock);
  }

  #[test]
  fn renders_centered_black_screen_and_blocks_keys_and_pointer() {
    with_screensaver(|services, shell, id, now| {
      step(services, shell, now);
      let group = shell.unit_layer_group(id).unwrap();
      let layer_id = services.layers.primary_layer(group).unwrap();
      let layer = services.layers.layer(layer_id).unwrap();
      let text = layer_text(services, shell, id);
      assert!(text.contains("Screensaver"));
      let positions: Vec<_> = text
        .match_indices("Screensaver")
        .map(|(index, _)| (index % 40, index / 40))
        .collect();
      assert!(!positions.is_empty());
      let (x, _) = positions[0];
      assert!((x as i32 - 14).abs() <= 1, "unexpected title x: {x}");
      assert!(layer.spec.opaque);
      assert_eq!(
        layer.spec.background,
        Some(TextColor::Terminal(TerminalColor::Black))
      );
      assert!(
        layer
          .buffer
          .cells_slice()
          .iter()
          .all(|cell| cell.style.background == Some(TextColor::Terminal(TerminalColor::Black)))
      );

      send_event(
        services,
        shell,
        FunnelInputEvent::Key(KeyTransition {
          key: Key::Esc,
          kind: KeyTransitionKind::Press,
          modifiers: ModifiersState::default(),
          source: InputBackendKind::Mock,
          synthetic: false,
        }),
      );
      let outcome = step(services, shell, now + Duration::from_millis(10));
      assert!(outcome.commands.is_empty());
      assert!(shell.contains(id));

      send_event(
        services,
        shell,
        FunnelInputEvent::Pointer(PointerEvent {
          kind: MouseEventKind::Press,
          button: Some(MouseButton::Right),
          scroll: None,
          position: Some((5, 5)),
          modifiers: ModifiersState::default(),
        }),
      );
      let outcome = step(services, shell, now + Duration::from_millis(20));
      assert!(outcome.commands.is_empty());
      assert!(shell.contains(id));

      send_event(
        services,
        shell,
        FunnelInputEvent::Window(WindowEvent::FocusChanged { focused: false }),
      );
      let outcome = step(services, shell, now + Duration::from_millis(30));
      assert!(outcome.commands.is_empty());
      assert!(shell.contains(id));
    });
  }

  #[test]
  fn zero_sized_viewport_renders_without_panicking() {
    with_screensaver(|services, shell, id, now| {
      services.layout.resize_physical(0, 0);
      let outcome = step(services, shell, now);
      assert!(outcome.commands.is_empty());
      assert!(shell.contains(id));
    });
  }
}
