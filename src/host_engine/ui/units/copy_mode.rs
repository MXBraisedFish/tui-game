//! Frozen-frame copy mode with wide-cell selection, context menu, and clipboard commands.

use super::page::{host_render_context, register_action_map, t};
use crate::host_engine::app::host::{
  ClipboardFeedback, HostCommand, HostContext, HostEnv, HostEvent, on_demand,
};
use crate::host_engine::core::{HostFaultDomain, with_fault_domain};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, OcclusionPolicy, OcclusionScope, RenderSurface, UnitEvent, UnitSpec,
};
use crate::host_engine::services::ui::{
  BorderStyle, ChildSliceSpec, HitAreaEvent, HitAreaId, HitAreaOptions, TextWrapMode, UiHost,
  UiRenderContext,
};
use crate::host_engine::services::{
  ActionMapEntry, CanvasCell, ComposedCell, ComposedFrame, CopyModeService, CopyRect,
  DrawTextParams, EventEnvelope, EventSeq, KeyState, LayerBand, LayerId, MouseButton,
  MouseEventKind, Rect, RichTextParams, Size, TerminalColor, TextColor, TextMode, TextStyle,
  ViewportId, WindowEvent, measure_text_width, next_event_seq,
};

const MENU_COPY: usize = 0;
const MENU_RICH: usize = 1;
const MENU_ALL: usize = 2;
const MENU_EXIT: usize = 3;
const MENU_HEIGHT: u16 = 6;
const MENU_ORDER: i32 = 10;

/// Copy mode overlay with an opaque frame snapshot and its own action layer.
pub(crate) struct CopyModeUnit {
  frozen: ComposedFrame,
  selection: Option<CopyRect>,
  drag_anchor: Option<(u16, u16)>,
  drag_cursor: Option<(u16, u16)>,
  menu_anchor: Option<(u16, u16)>,
  menu_slice: Option<LayerId>,
  host: UiHost,
  menu_areas: [HitAreaId; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MenuRect {
  x: u16,
  y: u16,
  width: u16,
  height: u16,
}

struct MenuView {
  rect: MenuRect,
  labels: [String; 4],
  params: RichTextParams,
}

impl CopyModeUnit {
  /// Create the copy mode unit.
  pub(crate) fn new(frozen: ComposedFrame) -> Self {
    let mut host = UiHost::new();
    let menu_areas =
      std::array::from_fn(|_| host.hit_areas_mut().create(HitAreaOptions::default()));
    Self {
      frozen,
      selection: None,
      drag_anchor: None,
      drag_cursor: None,
      menu_anchor: None,
      menu_slice: None,
      host,
      menu_areas,
    }
  }

  /// Configure the global overlay.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("copy-mode", region, LayerBand::Overlay, 950)
      .with_occlusion(OcclusionPolicy::Opaque)
      .with_occlusion_scope(OcclusionScope::Global)
      .with_timing(on_demand())
      .with_mouse_enabled(true)
      .with_ime_lock(true)
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for CopyModeUnit {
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
      UnitEvent::Action(action) if action.state == KeyState::Pressed => {
        match action.action.as_str() {
          "copy_mode.copy" => self.copy_selected(ctx, false),
          "copy_mode.copy_rich_text" => self.copy_selected(ctx, true),
          "copy_mode.select_all" => {
            self.select_all();
            ctx.request_render();
          }
          "copy_mode.exit" => {
            if self.menu_anchor.take().is_some() {
              ctx.request_render();
            } else {
              ctx.emit_command(HostCommand::ToggleCopyMode);
            }
          }
          _ => {}
        }
      }
      UnitEvent::Pointer(pointer) => {
        let viewport = ctx.viewport();
        let viewport_size = Size {
          width: viewport.width,
          height: viewport.height,
        };
        let menu_before = self
          .menu_view(ctx.env(), viewport_size)
          .map(|menu| menu.rect);
        let envelope = EventEnvelope::new(event.sequence, event.frame, pointer.event);
        let hits = self.host.handle_pointer(&envelope);
        let mut redraw = false;
        for hit in hits {
          if let HitAreaEvent::Click {
            id,
            button: MouseButton::Left,
            ..
          } = hit.payload
            && let Some(index) = self.menu_areas.iter().position(|area| *area == id)
          {
            self.menu_anchor = None;
            match index {
              MENU_COPY => self.copy_selected(ctx, false),
              MENU_RICH => self.copy_selected(ctx, true),
              MENU_ALL => self.select_all(),
              MENU_EXIT => ctx.emit_command(HostCommand::ToggleCopyMode),
              _ => {}
            }
            redraw = true;
            ctx.consume_pointer();
          }
        }
        let local = pointer.local;
        match (pointer.event.kind, pointer.event.button) {
          (MouseEventKind::Press, Some(MouseButton::Left)) => {
            if let Some(local) = local {
              if menu_before.is_some_and(|rect| Self::menu_contains(rect, local)) {
                ctx.consume_pointer();
              } else {
                self.menu_anchor = None;
                let target = self.pointer_to_frame(local, viewport_size);
                self.drag_anchor = target;
                self.drag_cursor = target;
                self.selection = self.selection_from_drag();
                redraw = true;
                ctx.consume_pointer();
              }
            }
          }
          (MouseEventKind::Drag, Some(MouseButton::Left)) => {
            if self.drag_anchor.is_some() {
              if let Some(local) = local
                && let Some(target) = self.drag_target(local, viewport_size)
              {
                self.drag_cursor = Some(target);
                self.selection = self.selection_from_drag();
                redraw = true;
              }
              ctx.consume_pointer();
            }
          }
          (MouseEventKind::Release, Some(MouseButton::Left)) => {
            if self.drag_anchor.is_some() {
              if let Some(local) = local
                && let Some(target) = self.drag_target(local, viewport_size)
              {
                self.drag_cursor = Some(target);
                self.selection = self.selection_from_drag();
              }
              self.drag_anchor = None;
              self.drag_cursor = None;
              redraw = true;
              ctx.consume_pointer();
            }
          }
          (MouseEventKind::Press, Some(MouseButton::Right)) => {
            if let Some(local) = local {
              self.drag_anchor = None;
              self.drag_cursor = None;
              self.menu_anchor = Some(local);
              redraw = true;
              ctx.consume_pointer();
            }
          }
          _ => {}
        }
        if redraw {
          ctx.request_render();
        }
      }
      UnitEvent::OcclusionChanged { current, .. } if current.input_blocked => {
        self.drag_anchor = None;
        self.drag_cursor = None;
        self.host.cancel_interactions(event.sequence, event.frame);
        ctx.request_render();
      }
      UnitEvent::FocusChanged { focused: false }
      | UnitEvent::RouteActiveChanged { active: false }
      | UnitEvent::Window(WindowEvent::FocusChanged { focused: false }) => {
        self.drag_anchor = None;
        self.drag_cursor = None;
        self.host.cancel_interactions(event.sequence, event.frame);
        ctx.request_render();
      }
      UnitEvent::RouteActiveChanged { active: true }
      | UnitEvent::ViewportChanged { .. }
      | UnitEvent::Window(_) => {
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
    let viewport_size = Size {
      width: viewport.width,
      height: viewport.height,
    };
    let menu_view = self.menu_view(ctx.env(), viewport_size);
    let selection = self.normalized_selection();
    let frame = &self.frozen;
    let origin = frame_origin(frame, viewport_size);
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
      draw_frozen_frame(&mut render, layer, frame, origin, viewport_size, selection);
      self.host.begin_render();
      if let Some(menu) = &menu_view {
        draw_menu(
          &mut render,
          &mut self.host,
          &mut self.menu_slice,
          layer,
          menu,
          &self.menu_areas,
        );
      } else if let Some(slice) = self.menu_slice.take() {
        render.layers.remove_layer(slice);
      }
      let _ = self
        .host
        .end_render(EventSeq(next_event_seq()), render.frame_number);
    });
    None
  }

  fn exit(&mut self, _ctx: &mut HostContext<'_>) {
    let menu_areas = self.menu_areas;
    dispose(&mut self.host, &menu_areas);
    self.menu_slice = None;
  }
}

impl CopyModeUnit {
  fn action_map() -> Vec<ActionMapEntry> {
    [
      ("copy_mode.copy", "Copy plain text", "c"),
      ("copy_mode.copy_rich_text", "Copy rich text", "r"),
      ("copy_mode.select_all", "Select all", "a"),
      ("copy_mode.exit", "Exit copy mode", "esc"),
    ]
    .into_iter()
    .map(|(action, description, key)| ActionMapEntry {
      action: action.into(),
      description: description.into(),
      keys: vec![vec![key.into()]],
      priority: 0,
    })
    .collect()
  }

  fn normalized_selection(&self) -> Option<CopyRect> {
    self
      .selection
      .and_then(|rect| CopyModeService::normalize_selection(&self.frozen, rect))
  }

  fn selection_from_drag(&self) -> Option<CopyRect> {
    let (ax, ay) = self.drag_anchor?;
    let (cx, cy) = self.drag_cursor?;
    Some(CopyRect {
      x: ax.min(cx),
      y: ay.min(cy),
      width: ax.max(cx).saturating_sub(ax.min(cx)).saturating_add(1),
      height: ay.max(cy).saturating_sub(ay.min(cy)).saturating_add(1),
    })
  }

  fn select_all(&mut self) {
    self.selection = CopyModeService::whole_frame_rect(&self.frozen);
    self.drag_anchor = None;
    self.drag_cursor = None;
    self.menu_anchor = None;
  }

  fn copy_selected(&self, ctx: &mut HostContext<'_>, rich: bool) {
    let Some(rect) = self.normalized_selection() else {
      return;
    };
    let text = if rich {
      CopyModeService::rich_text(&self.frozen, rect)
    } else {
      CopyModeService::plain_text(&self.frozen, rect)
    };
    let success = t(ctx.env(), "copy_mode", "copy_mode.copied");
    let failure = t(ctx.env(), "copy_mode", "copy_mode.copy_failed");
    ctx.emit_command(HostCommand::CopyToClipboard {
      text,
      feedback: Some(ClipboardFeedback { success, failure }),
    });
  }

  fn menu_view(&self, env: &HostEnv, viewport: Size) -> Option<MenuView> {
    let params = RichTextParams::from_action_map(&Self::action_map(), "copy_mode.");
    let labels = [
      t(env, "copy_mode", "copy_mode.menu.copy"),
      t(env, "copy_mode", "copy_mode.menu.copy_rich_text"),
      t(env, "copy_mode", "copy_mode.menu.select_all"),
      t(env, "copy_mode", "copy_mode.menu.exit"),
    ];
    let max_label_width = labels
      .iter()
      .map(|label| measure_text_width(label, Some(&params)))
      .max()
      .unwrap_or(0);
    let rect = menu_geometry(self.menu_anchor?, viewport, max_label_width)?;
    Some(MenuView {
      rect,
      labels,
      params,
    })
  }

  fn pointer_to_frame(&self, local: (u16, u16), viewport: Size) -> Option<(u16, u16)> {
    let origin = frame_origin(&self.frozen, viewport);
    let fx = local.0.checked_sub(origin.0)?;
    let fy = local.1.checked_sub(origin.1)?;
    (fx < self.frozen.width() && fy < self.frozen.height()).then_some((fx, fy))
  }

  fn drag_target(&self, local: (u16, u16), viewport: Size) -> Option<(u16, u16)> {
    let (origin_x, origin_y) = frame_origin(&self.frozen, viewport);
    let width = self.frozen.width().min(viewport.width);
    let height = self.frozen.height().min(viewport.height);
    Some((
      local.0.saturating_sub(origin_x).min(width.checked_sub(1)?),
      local.1.saturating_sub(origin_y).min(height.checked_sub(1)?),
    ))
  }

  fn menu_contains(rect: MenuRect, local: (u16, u16)) -> bool {
    local.0 >= rect.x
      && local.0 < rect.x.saturating_add(rect.width)
      && local.1 >= rect.y
      && local.1 < rect.y.saturating_add(rect.height)
  }
}

fn dispose(host: &mut UiHost, menu_areas: &[HitAreaId; 4]) {
  for id in menu_areas {
    host.hit_areas_mut().remove(*id);
  }
}

fn frame_origin(frame: &ComposedFrame, viewport: Size) -> (u16, u16) {
  (
    viewport.width.saturating_sub(frame.width()) / 2,
    viewport.height.saturating_sub(frame.height()) / 2,
  )
}

fn menu_geometry(anchor: (u16, u16), viewport: Size, max_label_width: u16) -> Option<MenuRect> {
  if viewport.width == 0 || viewport.height == 0 {
    return None;
  }
  let width = max_label_width.saturating_add(4).min(viewport.width);
  let height = MENU_HEIGHT.min(viewport.height);
  if width == 0 || height == 0 {
    return None;
  }
  let ax = anchor.0.min(viewport.width.saturating_sub(1));
  let ay = anchor.1.min(viewport.height.saturating_sub(1));
  let x = if ax.saturating_add(width) <= viewport.width {
    ax
  } else {
    ax.saturating_sub(width.saturating_sub(1))
  }
  .min(viewport.width.saturating_sub(width));
  let y = if ay.saturating_add(height) <= viewport.height {
    ay
  } else {
    ay.saturating_sub(height.saturating_sub(1))
  }
  .min(viewport.height.saturating_sub(height));
  Some(MenuRect {
    x,
    y,
    width,
    height,
  })
}

fn frame_cell(
  frame: &ComposedFrame,
  x: u16,
  y: u16,
  target_x: u16,
  viewport_width: u16,
  selection: Option<CopyRect>,
) -> CanvasCell {
  let mut cell = match frame.get(x, y) {
    Some(ComposedCell::Text(cell)) => cell.clone(),
    _ => CanvasCell::blank(),
  };
  if target_x.saturating_add(1) == viewport_width
    && matches!(
      frame.get(x.saturating_add(1), y),
      Some(ComposedCell::Text(next)) if next.is_continuation()
    )
  {
    cell = CanvasCell::blank();
  }
  if selection.is_some_and(|rect| {
    x >= rect.x
      && x < rect.x.saturating_add(rect.width)
      && y >= rect.y
      && y < rect.y.saturating_add(rect.height)
  }) {
    cell.style.reverse = !cell.style.reverse;
  }
  cell
}

fn draw_frozen_frame(
  render: &mut UiRenderContext<'_>,
  layer: LayerId,
  frame: &ComposedFrame,
  origin: (u16, u16),
  viewport: Size,
  selection: Option<CopyRect>,
) {
  let max_x = frame.width().min(viewport.width.saturating_sub(origin.0));
  let max_y = frame.height().min(viewport.height.saturating_sub(origin.1));
  for y in 0..max_y {
    for x in 0..max_x {
      let target_x = origin.0.saturating_add(x);
      let target_y = origin.1.saturating_add(y);
      let cell = frame_cell(frame, x, y, target_x, viewport.width, selection);
      render.layers.set_cell(layer, target_x, target_y, cell);
    }
  }
}

fn draw_menu(
  render: &mut UiRenderContext<'_>,
  host: &mut UiHost,
  slice: &mut Option<LayerId>,
  parent: LayerId,
  menu: &MenuView,
  areas: &[HitAreaId; 4],
) {
  let rect = Rect {
    x: menu.rect.x,
    y: menu.rect.y,
    width: menu.rect.width,
    height: menu.rect.height,
  };
  if rect.width == 0 || rect.height == 0 {
    return;
  }
  let mut spec = ChildSliceSpec::new(parent, rect);
  spec.order = MENU_ORDER;
  spec.opaque = true;
  spec.background = Some(TextColor::Terminal(TerminalColor::Blue));
  let layer = render.ensure_child_slice(*slice, spec);
  *slice = Some(layer);
  render.layers.clear_layer(layer);
  let fill = TextStyle {
    foreground: Some(TextColor::Terminal(TerminalColor::White)),
    background: Some(TextColor::Terminal(TerminalColor::Blue)),
    ..Default::default()
  };
  render.render.draw_filled_rect_styled(
    render.layers,
    layer,
    0,
    0,
    rect.width,
    rect.height,
    ' ',
    fill,
  );
  if rect.width < 2 || rect.height < 2 {
    return;
  }
  render.render.draw_border_rect(
    render.layers,
    layer,
    0,
    0,
    rect.width,
    rect.height,
    &BorderStyle::Line,
    Some(TextColor::Terminal(TerminalColor::White)),
    None,
    Some(TextColor::Terminal(TerminalColor::Blue)),
    None,
  );
  for (index, label) in menu.labels.iter().enumerate() {
    let row_y = 1u16.saturating_add(index as u16);
    if row_y >= rect.height.saturating_sub(1) {
      break;
    }
    let mut draw = DrawTextParams::new(2, row_y, label.clone());
    draw.params = Some(menu.params.clone());
    draw.text_mode = TextMode::Auto;
    draw.text_direction = render.text_direction;
    draw.wrap_mode = TextWrapMode::None;
    draw.max_width = Some(rect.width.saturating_sub(3));
    draw.max_height = Some(1);
    draw.fg = Some(TextColor::Terminal(TerminalColor::White));
    draw.bg = Some(TextColor::Terminal(TerminalColor::Blue));
    render.render.draw_text(render.layers, layer, &draw);
    if let Some(id) = areas.get(index) {
      let _ = host.hit_areas_mut().register_rect(
        *id,
        layer,
        Rect {
          x: 1,
          y: row_y,
          width: rect.width.saturating_sub(2),
          height: 1,
        },
        render.layers,
      );
    }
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
    FrameService, FunnelInputEvent, InputBackendKind, InputFrameEvent, Key, KeyTransition,
    KeyTransitionKind, ModifiersState, PointerEvent, Sequenced, next_event_seq,
  };

  fn sample_frame() -> ComposedFrame {
    let mut frame = ComposedFrame::new(8, 2);
    frame.set(0, 0, ComposedCell::Text(CanvasCell::new("a")));
    frame.set(1, 0, ComposedCell::Text(CanvasCell::new("b")));
    frame.set(2, 0, ComposedCell::Text(CanvasCell::new("c")));
    frame
  }

  fn with_copy_mode(
    frozen: ComposedFrame,
    test: impl FnOnce(&mut EngineServices, &mut HostShell, UnitId, Instant),
  ) {
    let root = std::env::temp_dir().join(format!(
      "tg-copy-mode-unit-{}-{}",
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
      CopyModeUnit::spec(regions.global_overlay),
      CopyModeUnit::new(frozen),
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
    step_with_events(services, shell, at, &[])
  }

  fn step_with_events(
    services: &mut EngineServices,
    shell: &mut HostShell,
    at: Instant,
    events: &[Sequenced<InputFrameEvent>],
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
      events,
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

  fn pointer(
    kind: MouseEventKind,
    button: Option<MouseButton>,
    x: u16,
    y: u16,
  ) -> Sequenced<InputFrameEvent> {
    Sequenced {
      seq: crate::host_engine::services::EventSeq(next_event_seq()),
      event: InputFrameEvent::Pointer(PointerEvent {
        kind,
        button,
        scroll: None,
        position: Some((x, y)),
        modifiers: ModifiersState::default(),
      }),
    }
  }

  fn window_focus_frame(focused: bool) -> Sequenced<InputFrameEvent> {
    Sequenced {
      seq: crate::host_engine::services::EventSeq(next_event_seq()),
      event: InputFrameEvent::Window(WindowEvent::FocusChanged { focused }),
    }
  }

  fn tap_key(
    services: &mut EngineServices,
    shell: &mut HostShell,
    at: Instant,
    key: Key,
  ) -> crate::host_engine::services::app_shell::StepOutcome<HostCommand> {
    send_event(
      services,
      shell,
      FunnelInputEvent::Key(KeyTransition {
        key,
        kind: KeyTransitionKind::Press,
        modifiers: ModifiersState::default(),
        source: InputBackendKind::Mock,
        synthetic: false,
      }),
    );
    let outcome = step(services, shell, at);
    send_event(
      services,
      shell,
      FunnelInputEvent::Key(KeyTransition {
        key,
        kind: KeyTransitionKind::Release,
        modifiers: ModifiersState::default(),
        source: InputBackendKind::Mock,
        synthetic: false,
      }),
    );
    step(services, shell, at);
    outcome
  }

  fn group_text(services: &EngineServices, shell: &HostShell, id: UnitId) -> String {
    let group = shell.unit_layer_group(id).unwrap();
    let mut text = String::new();
    for layer in services
      .layers
      .ordered_layers()
      .into_iter()
      .filter(|layer| layer.spec.group == group)
    {
      for cell in layer.buffer.cells_slice() {
        text.push_str(&cell.text);
      }
    }
    text
  }

  #[test]
  fn spec_is_global_p950_opaque_with_mouse_and_ime_lock() {
    let spec = CopyModeUnit::spec(ViewportId(3));
    assert_eq!(spec.tag, "copy-mode");
    assert_eq!(spec.region, ViewportId(3));
    assert_eq!(spec.band, LayerBand::Overlay);
    assert_eq!(spec.priority, 950);
    assert_eq!(spec.occlusion, OcclusionPolicy::Opaque);
    assert_eq!(spec.occlusion_scope, OcclusionScope::Global);
    assert!(spec.input.mouse);
    assert!(spec.input.ime_lock);
  }

  #[test]
  fn centered_frame_draws_selection_reverse_and_truncates_wide_cells() {
    let mut frame = ComposedFrame::new(2, 1);
    frame.set(0, 0, ComposedCell::Text(CanvasCell::new("中")));
    frame.set(1, 0, ComposedCell::Text(CanvasCell::continuation()));
    let clipped = frame_cell(&frame, 0, 0, 0, 1, None);
    assert_eq!(clipped.text, " ");
    let kept = frame_cell(&frame, 0, 0, 0, 2, None);
    assert_eq!(kept.text, "中");
    let selected = frame_cell(
      &frame,
      0,
      0,
      0,
      2,
      Some(CopyRect {
        x: 0,
        y: 0,
        width: 2,
        height: 1,
      }),
    );
    assert!(selected.style.reverse);
    assert_eq!(
      frame_origin(
        &frame,
        Size {
          width: 8,
          height: 5
        }
      ),
      (3, 2)
    );

    with_copy_mode(sample_frame(), |services, shell, id, now| {
      step(services, shell, now);
      let group = shell.unit_layer_group(id).unwrap();
      let layer_id = services.layers.primary_layer(group).unwrap();
      let text: String = services
        .layers
        .layer(layer_id)
        .unwrap()
        .buffer
        .cells_slice()
        .iter()
        .map(|cell| cell.text.as_str())
        .collect();
      assert!(text.contains("abc"));
      let row = text.find('a').unwrap() / 40;
      assert!((3..=5).contains(&row));
    });
  }

  #[test]
  fn drag_selection_copies_plain_and_rich_text_without_exiting_copy_mode() {
    with_copy_mode(sample_frame(), |services, shell, id, now| {
      step(services, shell, now);
      step_with_events(
        services,
        shell,
        now,
        &[pointer(
          MouseEventKind::Press,
          Some(MouseButton::Left),
          16,
          4,
        )],
      );
      step_with_events(
        services,
        shell,
        now,
        &[pointer(
          MouseEventKind::Drag,
          Some(MouseButton::Left),
          17,
          4,
        )],
      );
      let outcome = step_with_events(
        services,
        shell,
        now,
        &[pointer(
          MouseEventKind::Release,
          Some(MouseButton::Left),
          17,
          4,
        )],
      );
      assert!(outcome.commands.is_empty());

      let group = shell.unit_layer_group(id).unwrap();
      let layer_id = services.layers.primary_layer(group).unwrap();
      let selected = services.layers.layer_cell(layer_id, 16, 4).unwrap();
      assert!(selected.style.reverse);
      let selected_second = services.layers.layer_cell(layer_id, 17, 4).unwrap();
      assert!(selected_second.style.reverse);
      let outside = services.layers.layer_cell(layer_id, 18, 4).unwrap();
      assert!(!outside.style.reverse);

      let outcome = tap_key(services, shell, now + Duration::from_millis(10), Key::C);
      let copied = outcome
        .commands
        .iter()
        .find_map(|(_, command)| match command {
          HostCommand::CopyToClipboard { text, feedback } => Some((text.clone(), feedback.clone())),
          _ => None,
        })
        .expect("plain copy command");
      assert_eq!(copied.0, "ab");
      let feedback = copied.1.expect("copy feedback");
      assert!(feedback.success.contains("Copied to clipboard"));
      assert!(feedback.failure.contains("Could not copy to clipboard"));
      assert!(shell.contains(id));
      assert!(
        !outcome
          .commands
          .iter()
          .any(|(_, command)| matches!(command, HostCommand::ToggleCopyMode))
      );

      let outcome = tap_key(services, shell, now + Duration::from_millis(20), Key::R);
      let copied = outcome
        .commands
        .iter()
        .find_map(|(_, command)| match command {
          HostCommand::CopyToClipboard { text, .. } => Some(text.clone()),
          _ => None,
        })
        .expect("rich copy command");
      assert!(copied.starts_with("f%"));
      assert!(copied.contains('a') && copied.contains('b'));
    });
  }

  #[test]
  fn drag_endpoint_clamps_to_the_visible_frame() {
    let unit = CopyModeUnit::new(sample_frame());
    let viewport = Size {
      width: 20,
      height: 10,
    };
    assert_eq!(unit.pointer_to_frame((19, 9), viewport), None);
    assert_eq!(unit.drag_target((19, 9), viewport), Some((7, 1)));
    assert_eq!(unit.drag_target((0, 0), viewport), Some((0, 0)));
    let smaller = Size {
      width: 4,
      height: 1,
    };
    assert_eq!(unit.drag_target((3, 0), smaller), Some((3, 0)));
  }

  #[test]
  fn right_click_menu_avoids_edges_and_clicking_an_item_copies() {
    let size = Size {
      width: 30,
      height: 10,
    };
    let top_left = menu_geometry((0, 0), size, 20).unwrap();
    assert_eq!((top_left.x, top_left.y), (0, 0));
    let corner = menu_geometry((29, 9), size, 20).unwrap();
    assert!(corner.x.saturating_add(corner.width) <= 30);
    assert!(corner.y.saturating_add(corner.height) <= 10);
    assert_eq!((corner.width, corner.height), (24, 6));

    with_copy_mode(sample_frame(), |services, shell, id, now| {
      step(services, shell, now);
      tap_key(services, shell, now, Key::A);
      step_with_events(
        services,
        shell,
        now,
        &[pointer(
          MouseEventKind::Press,
          Some(MouseButton::Right),
          2,
          1,
        )],
      );
      step_with_events(
        services,
        shell,
        now,
        &[pointer(
          MouseEventKind::Release,
          Some(MouseButton::Right),
          2,
          1,
        )],
      );
      let text = group_text(services, shell, id);
      assert!(text.contains("Copy plain text"));
      assert!(text.contains("Copy rich text"));
      assert!(text.contains("Select all"));
      assert!(text.contains("Exit Copy Mode"));

      let env = &services.env;
      let params = RichTextParams::from_action_map(&CopyModeUnit::action_map(), "copy_mode.");
      let labels = [
        t(env, "copy_mode", "copy_mode.menu.copy"),
        t(env, "copy_mode", "copy_mode.menu.copy_rich_text"),
        t(env, "copy_mode", "copy_mode.menu.select_all"),
        t(env, "copy_mode", "copy_mode.menu.exit"),
      ];
      let max_width = labels
        .iter()
        .map(|label| measure_text_width(label, Some(&params)))
        .max()
        .unwrap();
      let rect = menu_geometry(
        (2, 1),
        Size {
          width: 40,
          height: 10,
        },
        max_width,
      )
      .unwrap();
      let target = (rect.x.saturating_add(2), rect.y.saturating_add(1));
      step_with_events(
        services,
        shell,
        now,
        &[pointer(
          MouseEventKind::Press,
          Some(MouseButton::Left),
          target.0,
          target.1,
        )],
      );
      let outcome = step_with_events(
        services,
        shell,
        now,
        &[pointer(
          MouseEventKind::Release,
          Some(MouseButton::Left),
          target.0,
          target.1,
        )],
      );
      assert!(
        outcome
          .commands
          .iter()
          .any(|(_, command)| matches!(command, HostCommand::CopyToClipboard { .. })),
        "menu click should copy the selection"
      );
      assert!(!group_text(services, shell, id).contains("Copy plain text"));
      assert!(shell.contains(id));
    });
  }

  #[test]
  fn focus_loss_cancels_drag_and_escape_closes_menu_before_exiting() {
    with_copy_mode(sample_frame(), |services, shell, id, now| {
      step(services, shell, now);
      step_with_events(
        services,
        shell,
        now,
        &[pointer(
          MouseEventKind::Press,
          Some(MouseButton::Left),
          16,
          4,
        )],
      );
      step_with_events(services, shell, now, &[window_focus_frame(false)]);
      step_with_events(
        services,
        shell,
        now,
        &[pointer(
          MouseEventKind::Drag,
          Some(MouseButton::Left),
          17,
          4,
        )],
      );
      step_with_events(
        services,
        shell,
        now,
        &[pointer(
          MouseEventKind::Release,
          Some(MouseButton::Left),
          17,
          4,
        )],
      );
      let outcome = tap_key(services, shell, now + Duration::from_millis(10), Key::C);
      let text = outcome
        .commands
        .iter()
        .find_map(|(_, command)| match command {
          HostCommand::CopyToClipboard { text, .. } => Some(text.clone()),
          _ => None,
        })
        .expect("single-cell copy");
      assert_eq!(text, "a");

      step_with_events(
        services,
        shell,
        now + Duration::from_millis(20),
        &[pointer(
          MouseEventKind::Press,
          Some(MouseButton::Right),
          1,
          1,
        )],
      );
      step_with_events(
        services,
        shell,
        now + Duration::from_millis(20),
        &[pointer(
          MouseEventKind::Release,
          Some(MouseButton::Right),
          1,
          1,
        )],
      );
      assert!(group_text(services, shell, id).contains("Copy plain text"));
      let outcome = tap_key(services, shell, now + Duration::from_millis(30), Key::Esc);
      assert!(
        !outcome
          .commands
          .iter()
          .any(|(_, command)| matches!(command, HostCommand::ToggleCopyMode))
      );
      assert!(!group_text(services, shell, id).contains("Copy plain text"));
      assert!(shell.contains(id));

      let outcome = tap_key(services, shell, now + Duration::from_millis(40), Key::Esc);
      assert!(
        outcome
          .commands
          .iter()
          .any(|(_, command)| matches!(command, HostCommand::ToggleCopyMode))
      );
    });
  }

  #[test]
  fn small_viewport_renders_menu_without_panicking() {
    with_copy_mode(sample_frame(), |services, shell, _id, now| {
      for (width, height) in [(6, 3), (2, 2), (1, 1)] {
        services.layout.resize_physical(width, height);
        let outcome = step(services, shell, now);
        assert!(outcome.commands.is_empty());
        step_with_events(
          services,
          shell,
          now,
          &[pointer(
            MouseEventKind::Press,
            Some(MouseButton::Right),
            0,
            0,
          )],
        );
        step_with_events(
          services,
          shell,
          now,
          &[pointer(
            MouseEventKind::Release,
            Some(MouseButton::Right),
            0,
            0,
          )],
        );
      }
    });
  }
}
