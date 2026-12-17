//! Screenshot capture overlay state, owned interactions, and clipped terminal presentation.

use std::time::Duration;

use crate::host_engine::services::{
  ActionMapEntry, CanvasCell, CanvasService, ComposedCell, ComposedFrame, DrawTextParams,
  I18nService, InputActionEvent, InputService, Key, KeyEventKind, KeyState, LayoutService,
  LogService, MouseButton, MouseEventKind, RenderService, RichTextParams, ScreenshotRect,
  ScreenshotService, StorageService, SystemEvent, TerminalColor, TextColor,
};
use tg_service_input::ScrollDirection;
use tg_service_popup::{
  PopupAnchor, PopupMargin, PopupPadding, PopupPriority, PopupService, PopupSpec,
};

const DOUBLE_SCREENSHOT_ACTION_WINDOW: Duration = Duration::from_millis(300);
const DOUBLE_MOUSE_CLICK_WINDOW: Duration = Duration::from_millis(300);

/// An application request produced by screenshot capture interactions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenshotCaptureCommand {
  /// The exit setting for screenshot capture command.
  Exit,
  /// A request to copy.
  Copy,
  /// A request to copy rich text.
  CopyRichText,
  /// A request to save png.
  SavePng,
  /// The all setting for screenshot capture command.
  All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MenuState {
  x: u16,
  y: u16,
  width: u16,
  height: u16,
}

/// The state and owned widgets of the screenshot capture view.
pub struct ScreenshotCaptureUi {
  frame: Option<ComposedFrame>,
  selection: Option<ScreenshotRect>,
  drag_anchor: Option<(u16, u16)>,
  drag_cursor: Option<(u16, u16)>,
  last_left_press: Option<((u16, u16), Duration)>,
  menu: Option<MenuState>,
  guide_visible: bool,
  opened_elapsed: Duration,
  user_touched: bool,
  mode_toast_dismiss_requested: bool,
  operation_toast_dismiss_requested: bool,
  auto_exit: bool,
  host_key_params: RichTextParams,
}

impl ScreenshotCaptureUi {
  /// Create the screenshot capture view and allocate its owned UI objects.
  pub fn init() -> Self {
    Self {
      frame: None,
      selection: None,
      drag_anchor: None,
      drag_cursor: None,
      last_left_press: None,
      menu: None,
      guide_visible: false,
      opened_elapsed: Duration::ZERO,
      user_touched: false,
      mode_toast_dismiss_requested: false,
      operation_toast_dismiss_requested: false,
      auto_exit: false,
      host_key_params: RichTextParams::default(),
    }
  }

  /// Update the host key params used by this screenshot capture ui.
  pub fn set_host_key_params(&mut self, params: RichTextParams) {
    self.host_key_params = params;
  }

  /// Return the shortcuts currently enabled by the screenshot capture view.
  pub fn action_map() -> Vec<ActionMapEntry> {
    vec![
      entry("screenshot.copy", "Copy screenshot", "c"),
      entry(
        "screenshot.copy_rich_text",
        "Copy screenshot rich text",
        "r",
      ),
      entry("screenshot.save_png", "Save screenshot PNG", "s"),
      entry("screenshot.all", "Copy and save screenshot", "a"),
    ]
  }

  /// Start the screenshot capture ui state addressed by this operation.
  ///
  /// # Arguments
  ///
  /// * `frame` - The composed terminal-cell frame.
  /// * `show_guide` - The show guide.
  /// * `auto_exit` - The auto exit.
  pub fn start(&mut self, frame: ComposedFrame, show_guide: bool, auto_exit: bool) {
    self.frame = Some(frame);
    self.selection = None;
    self.drag_anchor = None;
    self.drag_cursor = None;
    self.last_left_press = None;
    self.menu = None;
    self.guide_visible = show_guide;
    self.opened_elapsed = Duration::ZERO;
    self.user_touched = false;
    self.mode_toast_dismiss_requested = false;
    self.operation_toast_dismiss_requested = false;
    self.auto_exit = auto_exit;
  }

  /// Finish the screenshot capture ui state addressed by this operation.
  pub fn finish(&mut self) {
    self.frame = None;
    self.selection = None;
    self.drag_anchor = None;
    self.drag_cursor = None;
    self.last_left_press = None;
    self.menu = None;
    self.guide_visible = false;
    self.user_touched = false;
  }

  /// Report whether completing a capture operation should close screenshot mode automatically.
  pub fn auto_exit(&self) -> bool {
    self.auto_exit
  }

  /// Advance the screenshot capture view's transient state for this host frame.
  pub fn update(&mut self, dt: Duration) {
    self.opened_elapsed = self.opened_elapsed.saturating_add(dt);
  }

  /// Report whether the untouched selection is still inside the repeated-shortcut action window.
  pub fn can_run_double_action(&self) -> bool {
    !self.user_touched && self.opened_elapsed <= DOUBLE_SCREENSHOT_ACTION_WINDOW
  }

  /// Report whether this screenshot capture ui is guide visible.
  pub fn is_guide_visible(&self) -> bool {
    self.guide_visible
  }

  /// Report whether the visible guide has passed the one-second dismissal delay.
  pub fn can_dismiss_guide_by_screenshot_action(&self) -> bool {
    self.guide_visible && self.opened_elapsed >= Duration::from_millis(1000)
  }

  /// Close and persist dismissal of the screenshot guide when it is visible.
  pub fn dismiss_guide(&mut self, storage: &StorageService, log: &mut LogService) {
    if self.guide_visible {
      self.close_guide(storage, log);
      self.mode_toast_dismiss_requested = true;
    }
  }

  /// Return and clear the pending request to dismiss the capture-mode notification.
  pub fn take_mode_toast_dismiss_requested(&mut self) -> bool {
    let requested = self.mode_toast_dismiss_requested;
    self.mode_toast_dismiss_requested = false;
    requested
  }

  /// Return and clear the pending request to dismiss the capture-operation notification.
  pub fn take_operation_toast_dismiss_requested(&mut self) -> bool {
    let requested = self.operation_toast_dismiss_requested;
    self.operation_toast_dismiss_requested = false;
    requested
  }

  /// Consume screenshot-mode events, updating selection or returning the requested capture
  /// command.
  ///
  /// # Arguments
  ///
  /// * `input` - The input value to validate or transform.
  /// * `layout` - The service resolving terminal sizes and positions.
  /// * `i18n` - The service resolving localized text.
  /// * `storage` - The deployment-relative storage service.
  /// * `log` - The service receiving diagnostic records.
  /// * `actions` - The actions.
  #[allow(clippy::too_many_arguments)]
  pub fn handle_input(
    &mut self,
    input: &mut InputService,
    popup: &mut PopupService,
    layout: &LayoutService,
    i18n: &I18nService,
    storage: &StorageService,
    log: &mut LogService,
    actions: &[InputActionEvent],
  ) -> Option<ScreenshotCaptureCommand> {
    if let Some(menu) = &mut self.menu {
      let size = layout.physical_size();
      menu.x = menu.x.min(size.width.saturating_sub(menu.width));
      menu.y = menu.y.min(size.height.saturating_sub(menu.height));
    }
    let raw_keys = input.take_raw_key_events();
    let system_events = input.drain_system_events();
    if self.guide_visible
      && (action_command(actions).is_some() || guide_should_close(&system_events))
    {
      self.close_guide(storage, log);
      self.mode_toast_dismiss_requested = true;
      return None;
    }
    if self.guide_visible {
      let page = raw_keys
        .iter()
        .filter(|key| key.kind == KeyEventKind::Press)
        .find_map(|key| match key.key {
          Key::PageDown => Some(ScrollDirection::Down),
          Key::PageUp => Some(ScrollDirection::Up),
          _ => None,
        })
        .or_else(|| {
          system_events.iter().find_map(|event| match event {
            SystemEvent::Mouse(mouse) if mouse.kind == MouseEventKind::Scroll => mouse.scroll,
            _ => None,
          })
        });
      match page {
        Some(ScrollDirection::Down) => {
          popup.next_page(PopupAnchor::TopLeft, layout.physical_size())
        }
        Some(ScrollDirection::Up) => popup.prev_page(PopupAnchor::TopLeft, layout.physical_size()),
        _ => false,
      };
      return None;
    }

    if mode_toast_should_close(&raw_keys, &system_events) {
      self.mode_toast_dismiss_requested = true;
    }
    if operation_toast_should_close(&raw_keys, &system_events) {
      self.operation_toast_dismiss_requested = true;
    }

    if let Some(command) = action_command(actions) {
      self.user_touched = true;
      self.mode_toast_dismiss_requested = false;
      self.operation_toast_dismiss_requested = false;
      return Some(command);
    }

    for event in raw_keys {
      if event.kind != KeyEventKind::Press {
        continue;
      }
      self.user_touched = true;
      return None;
    }

    let frame_origin = self.frame_origin(layout);
    for event in system_events {
      let SystemEvent::Mouse(mouse) = event else {
        continue;
      };
      self.user_touched = true;
      let local = self.to_frame_pos(mouse.x, mouse.y, frame_origin);
      match mouse.kind {
        MouseEventKind::Press if mouse.button == Some(MouseButton::Left) => {
          if let Some(cmd) = self.menu_command_at(mouse.x, mouse.y) {
            self.mode_toast_dismiss_requested = false;
            self.operation_toast_dismiss_requested = false;
            return Some(cmd);
          }
          self.menu = None;
          if let Some(pos) = local {
            if self.register_left_press((mouse.x, mouse.y)) {
              self.select_all();
            } else {
              self.drag_anchor = Some(pos);
              self.drag_cursor = Some(pos);
              self.selection = self.selection_from_drag();
            }
          }
        }
        MouseEventKind::Drag if mouse.button == Some(MouseButton::Left) => {
          self.last_left_press = None;
          if let Some(pos) = local {
            self.drag_cursor = Some(pos);
            self.selection = self.selection_from_drag();
          }
        }
        MouseEventKind::Release if mouse.button == Some(MouseButton::Left) => {
          if self.drag_anchor.is_some()
            && let Some(pos) = local
          {
            self.drag_cursor = Some(pos);
            self.selection = self.selection_from_drag();
          }
          self.drag_anchor = None;
          self.drag_cursor = None;
        }
        MouseEventKind::Press if mouse.button == Some(MouseButton::Right) => {
          self.last_left_press = None;
          if self.selection.is_some() {
            self.open_menu(mouse.x, mouse.y, layout, i18n);
          }
        }
        _ => {}
      }
    }
    None
  }

  /// Return the current current selection.
  pub fn current_selection(&self) -> Option<(ComposedFrame, ScreenshotRect)> {
    let frame = self.frame.clone()?;
    let rect = ScreenshotService::normalize_selection(&frame, self.selection?)?;
    Some((frame, rect))
  }

  /// Clear the selection retained by this screenshot capture ui.
  pub fn clear_selection(&mut self) {
    self.selection = None;
    self.drag_anchor = None;
    self.drag_cursor = None;
    self.menu = None;
  }

  /// Draw the screenshot capture view and register interaction regions in its assigned surfaces.
  ///
  /// # Arguments
  ///
  /// * `render` - The drawing service used to render terminal cells.
  /// * `canvas` - The clipped canvas used for drawing.
  /// * `layout` - The service resolving terminal sizes and positions.
  /// * `i18n` - The service resolving localized text.
  pub fn render(
    &self,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    layout: &LayoutService,
    i18n: &I18nService,
  ) {
    let Some(frame) = &self.frame else {
      return;
    };
    canvas.prepare(0, Vec::new(), layout);
    let origin = self.frame_origin(layout);
    let normalized = self
      .selection
      .and_then(|rect| ScreenshotService::normalize_selection(frame, rect));
    self.draw_frame(
      canvas,
      frame,
      origin,
      normalized,
      layout.physical_size().width,
      layout.physical_size().height,
    );
    if let Some(menu) = self.menu {
      self.draw_menu(render, canvas, i18n, menu);
    }
  }

  fn close_guide(&mut self, storage: &StorageService, log: &mut LogService) {
    self.guide_visible = false;
    storage.mark_screenshot_guide_seen(log);
  }

  fn selection_from_drag(&self) -> Option<ScreenshotRect> {
    let (ax, ay) = self.drag_anchor?;
    let (cx, cy) = self.drag_cursor?;
    Some(ScreenshotRect {
      x: ax.min(cx),
      y: ay.min(cy),
      width: ax.max(cx).saturating_sub(ax.min(cx)).saturating_add(1),
      height: ay.max(cy).saturating_sub(ay.min(cy)).saturating_add(1),
    })
  }

  fn register_left_press(&mut self, position: (u16, u16)) -> bool {
    let is_double = self.last_left_press.is_some_and(|(previous, time)| {
      previous == position && self.opened_elapsed.saturating_sub(time) <= DOUBLE_MOUSE_CLICK_WINDOW
    });
    self.last_left_press = (!is_double).then_some((position, self.opened_elapsed));
    is_double
  }

  fn select_all(&mut self) {
    self.selection = self
      .frame
      .as_ref()
      .and_then(ScreenshotService::whole_frame_rect);
    self.drag_anchor = None;
    self.drag_cursor = None;
    self.menu = None;
  }

  /// Select all terminal cells in the captured frame.
  pub fn select_whole_frame(&mut self) {
    self.select_all();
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
    let params = RichTextParams::from_action_map(&Self::action_map(), "screenshot.");
    let labels = menu_labels(i18n);
    let width = labels
      .iter()
      .map(|label| layout.get_text_width(label, Some(&params)))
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

  fn menu_command_at(&self, x: u16, y: u16) -> Option<ScreenshotCaptureCommand> {
    let menu = self.menu?;
    if x < menu.x || x >= menu.x.saturating_add(menu.width) || y < menu.y {
      return None;
    }
    match y.saturating_sub(menu.y) {
      0 => Some(ScreenshotCaptureCommand::Copy),
      1 => Some(ScreenshotCaptureCommand::CopyRichText),
      2 => Some(ScreenshotCaptureCommand::SavePng),
      3 => Some(ScreenshotCaptureCommand::All),
      _ => None,
    }
  }

  fn draw_frame(
    &self,
    canvas: &mut CanvasService,
    frame: &ComposedFrame,
    origin: (u16, u16),
    selection: Option<ScreenshotRect>,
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
        canvas.host_cell(tx, ty, cell);
      }
    }
  }

  pub(crate) const GUIDE_SOURCE: &str = "screenshot-guide";

  pub(crate) fn guide_popup(&self, i18n: &I18nService) -> PopupSpec {
    PopupSpec::rich(
      i18n.get_runtime_text("screenshot", "screenshot.guide"),
      Some(self.guide_rich_text_params()),
      TextColor::Terminal(TerminalColor::White),
    )
    .with_anchor(PopupAnchor::TopLeft)
    .with_limits(Some(72), None)
    .with_box(
      false,
      PopupPadding {
        horizontal: 1,
        vertical: 1,
      },
      PopupMargin {
        horizontal: 0,
        vertical: 0,
      },
    )
    .with_colors(
      Some(TextColor::Rgb {
        r: 40,
        g: 40,
        b: 40,
      }),
      None,
    )
    .with_lifetime(Duration::ZERO, true)
    .with_policy(PopupPriority::Normal, false)
    .with_paginated(true)
    .with_source(Self::GUIDE_SOURCE)
    .with_dedup_key(Self::GUIDE_SOURCE)
  }

  fn guide_rich_text_params(&self) -> RichTextParams {
    let mut params = RichTextParams::from_action_map(&Self::action_map(), "screenshot.");
    params
      .key_actions
      .extend(self.host_key_params.key_actions.clone());
    params
      .key_default_actions
      .extend(self.host_key_params.key_default_actions.clone());
    params
  }

  fn draw_menu(
    &self,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    i18n: &I18nService,
    menu: MenuState,
  ) {
    render.draw_host_filled_rect(
      canvas,
      menu.x,
      menu.y,
      menu.width,
      menu.height,
      Some(" ".to_string()),
      Some(TextColor::Terminal(TerminalColor::White)),
      Some(TextColor::Terminal(TerminalColor::Blue)),
    );
    let params = RichTextParams::from_action_map(&Self::action_map(), "screenshot.");
    for (index, label) in menu_labels(i18n).into_iter().enumerate() {
      render.draw_host_text(
        canvas,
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
    i18n.get_runtime_text("screenshot", "screenshot.menu.copy"),
    i18n.get_runtime_text("screenshot", "screenshot.menu.copy_rich_text"),
    i18n.get_runtime_text("screenshot", "screenshot.menu.save_png"),
    i18n.get_runtime_text("screenshot", "screenshot.menu.all"),
  ]
}

fn action_command(actions: &[InputActionEvent]) -> Option<ScreenshotCaptureCommand> {
  actions
    .iter()
    .filter(|event| event.state == KeyState::Pressed)
    .find_map(|event| match event.action.as_str() {
      "screenshot.all" => Some(ScreenshotCaptureCommand::All),
      "screenshot.save_png" => Some(ScreenshotCaptureCommand::SavePng),
      "screenshot.copy" => Some(ScreenshotCaptureCommand::Copy),
      "screenshot.copy_rich_text" => Some(ScreenshotCaptureCommand::CopyRichText),
      _ => None,
    })
}

fn contains(rect: ScreenshotRect, x: u16, y: u16) -> bool {
  x >= rect.x
    && x < rect.x.saturating_add(rect.width)
    && y >= rect.y
    && y < rect.y.saturating_add(rect.height)
}

fn guide_should_close(system_events: &[SystemEvent]) -> bool {
  system_events.iter().any(|event| {
    matches!(
      event,
      SystemEvent::Mouse(mouse)
        if matches!(
          mouse.kind,
          MouseEventKind::Press
            | MouseEventKind::Drag
        )
        && matches!(mouse.button, Some(MouseButton::Left | MouseButton::Right))
    )
  })
}

fn mode_toast_should_close(
  raw_keys: &[crate::host_engine::services::RawKeyEvent],
  system_events: &[SystemEvent],
) -> bool {
  raw_keys
    .iter()
    .any(|event| event.kind == KeyEventKind::Press)
    || system_events.iter().any(|event| {
      matches!(
        event,
        SystemEvent::Mouse(mouse)
          if !matches!(mouse.kind, MouseEventKind::Move | MouseEventKind::Hold)
      )
    })
}

fn operation_toast_should_close(
  raw_keys: &[crate::host_engine::services::RawKeyEvent],
  system_events: &[SystemEvent],
) -> bool {
  raw_keys
    .iter()
    .any(|event| event.kind == KeyEventKind::Press)
    || system_events
      .iter()
      .any(|event| matches!(event, SystemEvent::Mouse(_)))
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::host_engine::services::{InputEventType, RichTextService};
  use std::collections::HashMap;

  #[test]
  fn double_left_press_selects_the_whole_frozen_frame() {
    let mut ui = ScreenshotCaptureUi::init();
    ui.start(ComposedFrame::new(12, 7), false, false);
    ui.opened_elapsed = Duration::from_millis(100);
    assert!(!ui.register_left_press((4, 3)));
    ui.opened_elapsed = Duration::from_millis(350);
    assert!(ui.register_left_press((4, 3)));
    ui.select_all();
    assert_eq!(
      ui.selection,
      Some(ScreenshotRect {
        x: 0,
        y: 0,
        width: 12,
        height: 7,
      })
    );
  }

  #[test]
  fn screenshot_commands_are_selected_by_action_name() {
    let events = vec![InputActionEvent {
      event_type: InputEventType::Keyboard,
      action: "screenshot.copy_rich_text".to_string(),
      state: KeyState::Pressed,
    }];
    assert_eq!(
      action_command(&events),
      Some(ScreenshotCaptureCommand::CopyRichText)
    );
  }

  #[test]
  fn screenshot_session_caches_auto_exit_and_finish_releases_the_frozen_frame() {
    let mut ui = ScreenshotCaptureUi::init();
    ui.start(ComposedFrame::new(12, 7), false, true);
    ui.select_all();

    assert!(ui.auto_exit());
    assert!(ui.current_selection().is_some());

    ui.finish();

    assert!(ui.current_selection().is_none());
    assert!(ui.frame.is_none());
    assert!(ui.selection.is_none());
    assert!(ui.menu.is_none());
  }

  #[test]
  fn guide_uses_custom_global_keys_and_fixed_ui_keys_on_separate_routes() {
    let mut ui = ScreenshotCaptureUi::init();
    let user = HashMap::from([(
      "host_key.screenshot".to_string(),
      vec![vec!["1".to_string()], vec!["2".to_string()]],
    )]);
    let defaults = HashMap::from([(
      "host_key.screenshot".to_string(),
      vec![vec!["f1".to_string()]],
    )]);
    ui.set_host_key_params(RichTextParams::from_key_action_maps(&user, &defaults));

    let params = ui.guide_rich_text_params();
    let visible = RichTextService::new().visible_text(
      "f%{key:host_key.screenshot}|{key_default:host_key.screenshot}|\
       {key:screenshot.copy}|{key_default:screenshot.copy}",
      Some(&params),
    );

    assert_eq!(visible, "[1]/[2]|[F1]|[C]|[C]");
  }
}
