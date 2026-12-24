//! Text selection and clipboard commands on a frozen terminal frame.

use crate::host_engine::services::{
  ActionMapEntry, CanvasCell, ComposedCell, ComposedFrame, CopyModeService, CopyRect,
  DrawTextParams, I18nService, InputActionEvent, InputFrameEvent, InputService, KeyState, LayerId,
  LayerService, LayoutService, MouseButton, MouseEventKind, RenderService, RichTextParams,
  TerminalColor, TextColor, WindowEvent,
};

/// A command selected in copy mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyModeCommand {
  /// Leave the frozen screen.
  Exit,
  /// Copy the selected cells as plain text.
  Copy,
  /// Copy the selected cells as tagged rich text.
  CopyRichText,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MenuState {
  x: u16,
  y: u16,
  width: u16,
  height: u16,
}

/// Selection and context-menu state for a frozen terminal frame.
#[derive(Default)]
pub struct CopyModeUi {
  frame: Option<ComposedFrame>,
  selection: Option<CopyRect>,
  drag_anchor: Option<(u16, u16)>,
  drag_cursor: Option<(u16, u16)>,
  menu: Option<MenuState>,
}

impl CopyModeUi {
  /// Return the keyboard shortcuts available while selecting cells.
  pub fn action_map() -> Vec<ActionMapEntry> {
    vec![
      entry("copy_mode.copy", "Copy plain text", "c"),
      entry("copy_mode.copy_rich_text", "Copy rich text", "r"),
      entry("copy_mode.select_all", "Select all", "a"),
      entry("copy_mode.exit", "Exit copy mode", "esc"),
    ]
  }

  /// Start selection on a snapshot of the last presented frame.
  pub fn start(&mut self, frame: ComposedFrame) {
    *self = Self {
      frame: Some(frame),
      ..Self::default()
    };
  }

  /// Release the frozen frame and any active selection.
  pub fn finish(&mut self) {
    *self = Self::default();
  }

  /// Apply ordered pointer and shortcut input and return a requested clipboard or exit command.
  ///
  /// # Arguments
  ///
  /// * `input` - The input service supplying the frame's pointer events.
  /// * `layout` - The current terminal dimensions.
  /// * `i18n` - The localized context-menu labels.
  /// * `actions` - The translated shortcuts observed in the frame.
  pub fn handle_input(
    &mut self,
    input: &InputService,
    layout: &LayoutService,
    i18n: &I18nService,
    actions: &[InputActionEvent],
  ) -> Option<CopyModeCommand> {
    if let Some(menu) = &mut self.menu {
      let size = layout.physical_size();
      menu.x = menu.x.min(size.width.saturating_sub(menu.width));
      menu.y = menu.y.min(size.height.saturating_sub(menu.height));
    }
    for event in actions
      .iter()
      .filter(|event| event.state == KeyState::Pressed)
    {
      match event.action.as_str() {
        "copy_mode.copy" => return Some(CopyModeCommand::Copy),
        "copy_mode.copy_rich_text" => return Some(CopyModeCommand::CopyRichText),
        "copy_mode.exit" => return Some(CopyModeCommand::Exit),
        "copy_mode.select_all" => self.select_all(),
        _ => continue,
      }
      break;
    }

    let origin = self.frame_origin(layout);
    for sequenced in input.frame_events() {
      match &sequenced.event {
        InputFrameEvent::Window(WindowEvent::FocusChanged { focused: false }) => {
          self.drag_anchor = None;
          self.drag_cursor = None;
        }
        InputFrameEvent::Pointer(mouse) => {
          let Some((mx, my)) = mouse.position else {
            continue;
          };
          let local = self.to_frame_pos(mx, my, origin);
          match (mouse.kind, mouse.button) {
            (MouseEventKind::Press, Some(MouseButton::Left)) => {
              if let Some(y) = self
                .menu
                .filter(|menu| {
                  mx >= menu.x
                    && mx < menu.x.saturating_add(menu.width)
                    && my >= menu.y
                    && my < menu.y.saturating_add(menu.height)
                })
                .map(|menu| my - menu.y)
              {
                self.menu = None;
                match y {
                  0 => return Some(CopyModeCommand::Copy),
                  1 => return Some(CopyModeCommand::CopyRichText),
                  2 => self.select_all(),
                  3 => return Some(CopyModeCommand::Exit),
                  _ => {}
                }
                continue;
              }
              self.menu = None;
              self.drag_anchor = local;
              self.drag_cursor = local;
              if local.is_some() {
                self.selection = self.selection_from_drag();
              }
            }
            (MouseEventKind::Drag | MouseEventKind::Release, Some(MouseButton::Left)) => {
              if self.drag_anchor.is_some() && local.is_some() {
                self.drag_cursor = local;
                self.selection = self.selection_from_drag();
              }
              if mouse.kind == MouseEventKind::Release {
                self.drag_anchor = None;
                self.drag_cursor = None;
              }
            }
            (MouseEventKind::Press, Some(MouseButton::Right)) => {
              self.drag_anchor = None;
              self.drag_cursor = None;
              self.open_menu(mx, my, layout, i18n);
            }
            _ => {}
          }
        }
        _ => {}
      }
    }
    None
  }

  /// Borrow the frozen frame and its clipped, wide-cell-aware selection.
  pub fn current_selection(&self) -> Option<(&ComposedFrame, CopyRect)> {
    let frame = self.frame.as_ref()?;
    let rect = CopyModeService::normalize_selection(frame, self.selection?)?;
    Some((frame, rect))
  }

  /// Draw the frozen frame, its selection, and the context menu.
  ///
  /// # Arguments
  ///
  /// * `render` - The drawing service used to render terminal cells.
  /// * `canvas` - The clipped canvas used for drawing.
  /// * `layer` - The destination overlay layer slice.
  /// * `layout` - The service resolving terminal sizes and positions.
  /// * `i18n` - The service resolving localized text.
  pub fn render(
    &self,
    render: &mut RenderService,
    canvas: &mut LayerService,
    layer: LayerId,
    layout: &LayoutService,
    i18n: &I18nService,
  ) {
    let Some(frame) = &self.frame else {
      return;
    };
    let origin = self.frame_origin(layout);
    let normalized = self
      .selection
      .and_then(|rect| CopyModeService::normalize_selection(frame, rect));
    self.draw_frame(
      canvas,
      layer,
      frame,
      origin,
      normalized,
      layout.physical_size().width,
      layout.physical_size().height,
    );
    if let Some(menu) = self.menu {
      self.draw_menu(render, canvas, layer, i18n, menu);
    }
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
    self.selection = self
      .frame
      .as_ref()
      .and_then(CopyModeService::whole_frame_rect);
    self.drag_anchor = None;
    self.drag_cursor = None;
    self.menu = None;
  }

  fn frame_origin(&self, layout: &LayoutService) -> (u16, u16) {
    let size = layout.physical_size();
    let Some(frame) = &self.frame else {
      return (0, 0);
    };
    (
      size.width.saturating_sub(frame.width()) / 2,
      size.height.saturating_sub(frame.height()) / 2,
    )
  }

  fn to_frame_pos(&self, x: u16, y: u16, origin: (u16, u16)) -> Option<(u16, u16)> {
    let frame = self.frame.as_ref()?;
    let fx = x.checked_sub(origin.0)?;
    let fy = y.checked_sub(origin.1)?;
    (fx < frame.width() && fy < frame.height()).then_some((fx, fy))
  }

  fn open_menu(&mut self, x: u16, y: u16, layout: &LayoutService, i18n: &I18nService) {
    let params = RichTextParams::from_action_map(&Self::action_map(), "copy_mode.");
    let labels = menu_labels(i18n);
    let width = labels
      .iter()
      .map(|label| crate::host_engine::services::measure_text_width(label, Some(&params)))
      .max()
      .unwrap_or(1)
      .saturating_add(2);
    let height = labels.len() as u16;
    let size = layout.physical_size();
    let mx = if x.saturating_add(width) <= size.width {
      x
    } else {
      x.saturating_sub(width.saturating_sub(1))
    };
    let my = if y.saturating_add(height) <= size.height {
      y
    } else {
      y.saturating_sub(height.saturating_sub(1))
    };
    self.menu = Some(MenuState {
      x: mx.min(size.width.saturating_sub(width)),
      y: my.min(size.height.saturating_sub(height)),
      width,
      height,
    });
  }

  #[allow(clippy::too_many_arguments)]
  fn draw_frame(
    &self,
    canvas: &mut LayerService,
    layer: LayerId,
    frame: &ComposedFrame,
    origin: (u16, u16),
    selection: Option<CopyRect>,
    width: u16,
    height: u16,
  ) {
    for y in 0..frame.height().min(height) {
      for x in 0..frame.width().min(width) {
        let tx = origin.0.saturating_add(x);
        let ty = origin.1.saturating_add(y);
        let mut cell = match frame.get(x, y) {
          Some(ComposedCell::Text(cell)) => cell.clone(),
          _ => CanvasCell::blank(),
        };
        if tx + 1 == width
          && matches!(frame.get(x+1,y),Some(ComposedCell::Text(next)) if next.is_continuation())
        {
          cell = CanvasCell::blank();
        }
        if selection.is_some_and(|r| contains(r, x, y)) {
          cell.style.reverse = !cell.style.reverse;
        }
        canvas.set_cell(layer, tx, ty, cell);
      }
    }
  }

  fn draw_menu(
    &self,
    render: &mut RenderService,
    canvas: &mut LayerService,
    layer: LayerId,
    i18n: &I18nService,
    menu: MenuState,
  ) {
    render.draw_filled_rect(
      canvas,
      layer,
      i32::from(menu.x),
      i32::from(menu.y),
      menu.width,
      menu.height,
      Some(" ".to_string()),
      Some(TextColor::Terminal(TerminalColor::White)),
      Some(TextColor::Terminal(TerminalColor::Blue)),
    );
    let params = RichTextParams::from_action_map(&Self::action_map(), "copy_mode.");
    for (index, label) in menu_labels(i18n).into_iter().enumerate() {
      render.draw_text(
        canvas,
        layer,
        &DrawTextParams {
          x: menu.x.saturating_add(1),
          y: menu.y.saturating_add(index as u16),
          text: label,
          params: Some(params.clone()),
          fg: Some(TextColor::Terminal(TerminalColor::White)),
          bg: Some(TextColor::Terminal(TerminalColor::Blue)),
          max_width: Some(menu.width.saturating_sub(2)),
          ..Default::default()
        },
      );
    }
  }
}

fn entry(action: &str, description: &str, key: &str) -> ActionMapEntry {
  ActionMapEntry {
    action: action.to_string(),
    description: description.to_string(),
    keys: vec![vec![key.to_string()]],
    priority: 0,
  }
}

fn menu_labels(i18n: &I18nService) -> [String; 4] {
  [
    i18n.get_runtime_text("copy_mode", "copy_mode.menu.copy"),
    i18n.get_runtime_text("copy_mode", "copy_mode.menu.copy_rich_text"),
    i18n.get_runtime_text("copy_mode", "copy_mode.menu.select_all"),
    i18n.get_runtime_text("copy_mode", "copy_mode.menu.exit"),
  ]
}

fn contains(rect: CopyRect, x: u16, y: u16) -> bool {
  x >= rect.x
    && x < rect.x.saturating_add(rect.width)
    && y >= rect.y
    && y < rect.y.saturating_add(rect.height)
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::host_engine::services::{
    EventSeq, FunnelInputEvent, InputEventType, ModifiersState, PointerEvent, Sequenced,
  };

  #[test]
  fn pointer_drag_selects_cells_and_only_explicit_select_all_expands_to_the_frame() {
    let mut layout = LayoutService::new();
    layout.resize_physical(6, 3);
    let mut ui = CopyModeUi::default();
    let mut frame = ComposedFrame::new(6, 3);
    frame.set(1, 1, ComposedCell::Text(CanvasCell::new("x")));
    frame.set(2, 1, ComposedCell::Text(CanvasCell::new("y")));
    ui.start(frame);
    let mut input = InputService::new();
    let i18n = I18nService::new();

    input.begin_frame();
    for (index, (kind, x)) in [
      (MouseEventKind::Press, 1),
      (MouseEventKind::Release, 1),
      (MouseEventKind::Press, 1),
      (MouseEventKind::Drag, 2),
      (MouseEventKind::Release, 2),
    ]
    .into_iter()
    .enumerate()
    {
      input.push_funnel_event(Sequenced {
        seq: EventSeq(index as u64 + 1),
        event: FunnelInputEvent::Pointer(PointerEvent {
          kind,
          button: Some(MouseButton::Left),
          scroll: None,
          position: Some((x, 1)),
          modifiers: ModifiersState::default(),
        }),
      });
    }
    input.poll();
    assert_eq!(ui.handle_input(&input, &layout, &i18n, &[]), None);
    let (frame, rect) = ui.current_selection().unwrap();
    assert_eq!(CopyModeService::plain_text(frame, rect), "xy");
    input.begin_frame();
    input.poll();

    let action = |name: &str| InputActionEvent {
      action: format!("copy_mode.{name}"),
      state: KeyState::Pressed,
      event_type: InputEventType::Keyboard,
    };
    assert_eq!(
      ui.handle_input(&input, &layout, &i18n, &[action("select_all")]),
      None
    );
    assert_eq!(
      ui.current_selection().unwrap().1,
      CopyRect {
        x: 0,
        y: 0,
        width: 6,
        height: 3
      }
    );
    assert_eq!(
      ui.handle_input(&input, &layout, &i18n, &[action("copy")]),
      Some(CopyModeCommand::Copy)
    );
    assert_eq!(
      ui.handle_input(&input, &layout, &i18n, &[action("copy_rich_text")]),
      Some(CopyModeCommand::CopyRichText)
    );
    assert_eq!(
      ui.handle_input(&input, &layout, &i18n, &[action("exit")]),
      Some(CopyModeCommand::Exit)
    );
    ui.finish();
    assert!(ui.current_selection().is_none());
  }
}
