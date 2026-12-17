//! Fonts settings page state, user commands, and terminal-cell presentation.

use crate::host_engine::services::{
  ActionMapEntry, BorderStyle, CanvasService, DrawTextParams, HitAreaEvent, HitAreaId,
  HitAreaOptions, HitAreaService, I18nService, KeyState, LayoutService, MouseButton, Overflow,
  Rect, RenderService, RichTextParams, RichTextService, ScrollBoxId, ScrollBoxOptions,
  ScrollBoxService, ScrollbarLayout, ScrollbarPolicy, ScrollbarVisibility, TextColor,
  TextInputEvent, TextInputId, TextInputMode, TextInputOptions, TextInputRenderParams,
  TextInputService, UiEvent, UiObjectPool,
};

const NS: &str = "fonts_settings";

/// The services and view state needed to draw fonts settings.
///
/// # Fields
///
/// * `render` - The &'a mut render service instance used by this owner.
/// * `canvas` - The &'a mut canvas service instance used by this owner.
/// * `layout` - The &'a layout service instance used by this owner.
/// * `i18n` - The &'a i18n service instance used by this owner.
/// * `hit_area` - The &'a hit area service instance used by this owner.
/// * `text_input` - The &'a text input service instance used by this owner.
/// * `scroll_box` - The &'a scroll box service instance used by this owner.
pub(crate) struct FontsSettingsRenderContext<'a> {
  /// The &'a mut render service instance used by this owner.
  pub(crate) render: &'a mut RenderService,
  /// The &'a mut canvas service instance used by this owner.
  pub(crate) canvas: &'a mut CanvasService,
  /// The &'a layout service instance used by this owner.
  pub(crate) layout: &'a LayoutService,
  /// The &'a i18n service instance used by this owner.
  pub(crate) i18n: &'a I18nService,
  /// The &'a hit area service instance used by this owner.
  pub(crate) hit_area: &'a HitAreaService,
  /// The &'a text input service instance used by this owner.
  pub(crate) text_input: &'a TextInputService,
  /// The &'a scroll box service instance used by this owner.
  pub(crate) scroll_box: &'a ScrollBoxService,
}

/// An application request produced by fonts settings interactions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FontsSettingsCommand {
  /// A request to back.
  Back(Vec<String>),
  /// A request to export preview.
  ExportPreview(Vec<String>),
  /// A request to start add.
  StartAdd,
  /// A request to start modify.
  StartModify,
  /// The finish edit setting for fonts settings command.
  FinishEdit(String),
  /// A request to cancel edit.
  CancelEdit,
  /// The scroll setting for fonts settings command.
  Scroll(i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FontEditMode {
  Add,
  Modify(usize),
}

/// The state and owned widgets of the fonts settings view.
pub struct FontsSettingsUi {
  scroll: ScrollBoxId,
  input: TextInputId,
  fonts: Vec<String>,
  selected: usize,
  locked: bool,
  edit_mode: Option<FontEditMode>,
  back_area: HitAreaId,
  item_areas: Vec<HitAreaId>,
}

impl FontsSettingsUi {
  /// Create an owned fonts settings ui object and return its identity.
  ///
  /// # Arguments
  ///
  /// * `objects` - The session or page object pool.
  /// * `hit_area` - The hit area.
  /// * `text_input` - The text input.
  /// * `scroll_box` - The scroll box.
  ///
  /// # Panics
  ///
  /// Panic if an internal invariant is violated: `failed to create font settings scroll box`.
  pub fn create(
    objects: &mut UiObjectPool,
    hit_area: &HitAreaService,
    text_input: &TextInputService,
    scroll_box: &ScrollBoxService,
  ) -> Self {
    let scroll = scroll_box
      .create(
        objects,
        ScrollBoxOptions {
          rect: Rect::default(),
          content_width: 1,
          content_height: 1,
          overflow_x: Overflow::Hidden,
          overflow_y: Overflow::Auto,
          scrollbar: ScrollbarPolicy {
            vertical: ScrollbarVisibility::Auto,
            horizontal: ScrollbarVisibility::Never,
          },
          scrollbar_layout: ScrollbarLayout::Inside,
          ..Default::default()
        },
      )
      .expect("failed to create font settings scroll box");
    let input = text_input.create(
      objects,
      TextInputOptions {
        mode: TextInputMode::SingleLine,
        mouse: true,
        ..Default::default()
      },
    );
    Self {
      scroll,
      input,
      fonts: Vec::new(),
      selected: 0,
      locked: false,
      edit_mode: None,
      back_area: hit_area.create(objects, HitAreaOptions::default()),
      item_areas: Vec::new(),
    }
  }

  /// Load font preferences and reset selection, scrolling, and pending edits.
  pub fn enter(&mut self, fonts: Vec<String>) {
    self.fonts = fonts;
    self.selected = self.selected.min(self.fonts.len().saturating_sub(1));
    self.locked = false;
    self.edit_mode = None;
  }

  /// Clear and focus the font-name input for appending a font preference.
  pub fn start_add(&mut self, objects: &mut UiObjectPool, text_input: &mut TextInputService) {
    self.edit_mode = Some(FontEditMode::Add);
    let _ = text_input.clear(objects, self.input);
    let _ = text_input.focus(objects, self.input);
  }

  /// Focus the font-name input with the selected existing preference.
  pub fn start_modify(&mut self, objects: &mut UiObjectPool, text_input: &mut TextInputService) {
    let Some(value) = self.fonts.get(self.selected).cloned() else {
      return;
    };
    self.edit_mode = Some(FontEditMode::Modify(self.selected));
    let _ = text_input.set_text(objects, self.input, &value);
    let _ = text_input.focus(objects, self.input);
  }

  /// Apply a nonempty trimmed font preference, then end editing and release input focus.
  ///
  /// # Arguments
  ///
  /// * `objects` - The session or page object pool.
  /// * `text_input` - The text input.
  /// * `value` - The value to store or convert.
  pub fn finish_edit(
    &mut self,
    objects: &mut UiObjectPool,
    text_input: &mut TextInputService,
    value: String,
  ) {
    let value = value.trim();
    if !value.is_empty() {
      match self.edit_mode {
        Some(FontEditMode::Add) => {
          self.fonts.push(value.to_string());
          self.selected = self.fonts.len() - 1;
        }
        Some(FontEditMode::Modify(index)) if index < self.fonts.len() => {
          self.fonts[index] = value.to_string();
          self.selected = index;
        }
        _ => {}
      }
    }
    self.edit_mode = None;
    let _ = text_input.blur(objects);
  }

  /// Discard the pending font edit and release input focus.
  pub fn cancel_edit(&mut self, objects: &mut UiObjectPool, text_input: &mut TextInputService) {
    self.edit_mode = None;
    let _ = text_input.blur(objects);
  }

  /// Return the shortcuts currently enabled by the fonts settings view.
  pub fn action_map() -> Vec<ActionMapEntry> {
    [
      ("fonts_settings.focus_up.move_up", "up"),
      ("fonts_settings.focus_down.move_down", "down"),
      ("fonts_settings.scroll_up", "w"),
      ("fonts_settings.scroll_down", "s"),
      ("fonts_settings.confirm", "enter"),
      ("fonts_settings.back", "esc"),
      ("fonts_settings.lock_unlock", "b"),
      ("fonts_settings.export_preview", "v"),
      ("fonts_settings.add", "a"),
      ("fonts_settings.del", "d"),
      ("fonts_settings.modify", "f"),
    ]
    .into_iter()
    .map(|(action, key)| ActionMapEntry {
      action: action.to_string(),
      description: action.to_string(),
      keys: vec![vec![key.to_string()]],
      priority: 0,
    })
    .collect()
  }

  /// Interpret a fonts settings UI event and return the requested application command.
  pub fn handle_event(&mut self, event: &UiEvent) -> Option<FontsSettingsCommand> {
    if self.edit_mode.is_some() {
      return match event {
        UiEvent::TextInput(TextInputEvent::Submit { id, value }) if *id == self.input => {
          Some(FontsSettingsCommand::FinishEdit(value.clone()))
        }
        UiEvent::TextInput(TextInputEvent::Cancel { id, .. }) if *id == self.input => {
          Some(FontsSettingsCommand::CancelEdit)
        }
        _ => None,
      };
    }
    match event {
      UiEvent::HitArea(HitAreaEvent::HoverEnter { id, .. }) => {
        if let Some(index) = self.item_areas.iter().position(|area| area == id) {
          self.selected = index;
        }
        return None;
      }
      UiEvent::HitArea(HitAreaEvent::Click {
        id,
        button: MouseButton::Left,
        ..
      }) => {
        if let Some(index) = self.item_areas.iter().position(|area| area == id) {
          self.selected = index;
          return Some(FontsSettingsCommand::StartModify);
        }
        return None;
      }
      UiEvent::HitArea(HitAreaEvent::Press {
        button: MouseButton::Right,
        ..
      }) => return Some(FontsSettingsCommand::Back(self.fonts.clone())),
      _ => {}
    }
    let UiEvent::Action(event) = event else {
      return None;
    };
    if event.state != KeyState::Pressed {
      return None;
    }
    match event.action.as_str() {
      "fonts_settings.focus_up.move_up"
      | "screenshot_settings.focus_up"
      | "recording_settings.focus_up" => self.move_selection(-1),
      "fonts_settings.focus_down.move_down"
      | "screenshot_settings.focus_down"
      | "recording_settings.focus_down" => self.move_selection(1),
      "fonts_settings.scroll_up" => return Some(FontsSettingsCommand::Scroll(-3)),
      "fonts_settings.scroll_down" => return Some(FontsSettingsCommand::Scroll(3)),
      "fonts_settings.lock_unlock" if !self.fonts.is_empty() => self.locked = !self.locked,
      "fonts_settings.export_preview" => {
        return Some(FontsSettingsCommand::ExportPreview(self.fonts.clone()));
      }
      "fonts_settings.add" => return Some(FontsSettingsCommand::StartAdd),
      "fonts_settings.confirm" | "screenshot_settings.confirm" | "recording_settings.confirm"
        if !self.fonts.is_empty() =>
      {
        return Some(FontsSettingsCommand::StartModify);
      }
      "fonts_settings.modify" if !self.fonts.is_empty() => {
        return Some(FontsSettingsCommand::StartModify);
      }
      "fonts_settings.del" if !self.fonts.is_empty() => {
        self.fonts.remove(self.selected);
        self.selected = self.selected.min(self.fonts.len().saturating_sub(1));
      }
      "fonts_settings.back" | "screenshot_settings.back" | "recording_settings.back" => {
        return Some(FontsSettingsCommand::Back(self.fonts.clone()));
      }
      _ => {}
    }
    None
  }

  pub(super) fn is_reordering(&self) -> bool {
    self.locked
  }

  fn move_selection(&mut self, delta: isize) {
    if self.fonts.is_empty() {
      return;
    }
    let next = (self.selected as isize + delta).clamp(0, self.fonts.len() as isize - 1) as usize;
    if self.locked && next != self.selected {
      self.fonts.swap(self.selected, next);
    }
    self.selected = next;
  }

  /// Scroll font preferences and keep selection aligned with the visible viewport.
  ///
  /// # Arguments
  ///
  /// * `objects` - The session or page object pool.
  /// * `service` - The service.
  /// * `layout` - The service resolving terminal sizes and positions.
  /// * `dy` - The dy.
  pub fn scroll(
    &mut self,
    objects: &mut UiObjectPool,
    service: &ScrollBoxService,
    layout: &LayoutService,
    dy: i32,
  ) {
    let _ = service.scroll_by(objects, self.scroll, 0, dy, layout);
    self.follow_scroll(objects, service, layout);
  }

  fn follow_scroll(
    &mut self,
    objects: &UiObjectPool,
    service: &ScrollBoxService,
    layout: &LayoutService,
  ) {
    if self.fonts.is_empty() {
      return;
    }
    let top = service.scroll_y(objects, self.scroll).unwrap_or(0) as usize;
    let height = service
      .visible_content_height(objects, self.scroll, layout)
      .unwrap_or(0) as usize;
    if height == 0 {
      return;
    }
    self.selected = self.selected.clamp(
      top,
      top.saturating_add(height - 1).min(self.fonts.len() - 1),
    );
  }

  /// Prepare the font-list and input surfaces within the available settings region.
  ///
  /// # Arguments
  ///
  /// * `objects` - The session or page object pool.
  /// * `service` - The service.
  /// * `layout` - The service resolving terminal sizes and positions.
  /// * `i18n` - The service resolving localized text.
  pub fn prepare(
    &mut self,
    objects: &mut UiObjectPool,
    service: &ScrollBoxService,
    layout: &LayoutService,
    i18n: &I18nService,
  ) {
    let viewport = layout.developer_viewport_rect();
    let hint_height = self.hint_lines(i18n, viewport.width).len().max(1) as u16;
    let frame_height = viewport.height.saturating_sub(1 + hint_height);
    let rect = Rect {
      x: 1,
      y: 2,
      width: viewport.width.saturating_sub(2),
      height: frame_height.saturating_sub(2),
    };
    let _ = service.set_rect(objects, self.scroll, rect, layout);
    let _ = service.set_content_size(
      objects,
      self.scroll,
      rect.width.saturating_sub(2).max(1),
      (self.fonts.len() as u16).max(rect.height).max(1),
      layout,
    );
    if rect.height > 0 {
      let visible = rect.height as usize;
      let top = service.scroll_y(objects, self.scroll).unwrap_or(0) as usize;
      if self.selected < top {
        let _ = service.scroll_to(objects, self.scroll, 0, self.selected as u16, layout);
      } else if self.selected >= top.saturating_add(visible) {
        let y = self.selected.saturating_add(1).saturating_sub(visible);
        let _ = service.scroll_to(objects, self.scroll, 0, y as u16, layout);
      }
    }
  }

  /// Draw the fonts settings view and register interaction regions in its assigned surfaces.
  pub fn render(
    &mut self,
    objects: &mut UiObjectPool,
    context: &mut FontsSettingsRenderContext<'_>,
  ) -> Option<(u16, u16)> {
    let viewport = context.layout.developer_viewport_rect();
    let title = context.i18n.get_runtime_text(NS, "fonts_settings.title");
    context.render.draw_host_text(
      context.canvas,
      &DrawTextParams {
        x: viewport.x
          + viewport
            .width
            .saturating_sub(context.layout.get_text_width(&title, None))
            / 2,
        y: viewport.y,
        text: format!("f%<fg:bright_magenta><b>{title}</b></fg>"),
        ..Default::default()
      },
    );
    let hint_lines = self.hint_lines(context.i18n, viewport.width);
    let hint_height = hint_lines.len().max(1) as u16;
    let frame = Rect {
      x: viewport.x,
      y: viewport.y.saturating_add(1),
      width: viewport.width,
      height: viewport.height.saturating_sub(1 + hint_height),
    };
    context.render.draw_host_border_rect(
      context.canvas,
      frame.x,
      frame.y,
      frame.width,
      frame.height,
      &BorderStyle::Line,
      None,
      None,
      None,
      None,
    );

    if self.fonts.is_empty() {
      let no = context.i18n.get_runtime_text(NS, "fonts_settings.no");
      context.render.draw_host_text(
        context.canvas,
        &DrawTextParams {
          x: frame.x
            + frame
              .width
              .saturating_sub(context.layout.get_text_width(&no, None))
              / 2,
          y: frame.y + frame.height / 2,
          text: format!("f%<fg:rgb(85,87,83)>{no}</fg>"),
          ..Default::default()
        },
      );
    } else {
      for (index, font) in self.fonts.iter().enumerate() {
        let number = format!("{:>4}", index + 1);
        context.render.draw_text_in_scroll_box(
          context.canvas,
          self.scroll,
          &DrawTextParams {
            x: 0,
            y: index as u16,
            text: format!("f%<fg:#FFFFFF><bg:rgb(85,87,83)>{number}</bg></fg>"),
            ..Default::default()
          },
        );
        if index == self.selected {
          let color = if self.locked {
            "bright_red"
          } else {
            "bright_cyan"
          };
          context.render.draw_text_in_scroll_box(
            context.canvas,
            self.scroll,
            &DrawTextParams {
              x: 4,
              y: index as u16,
              text: format!("f%<fg:{color}>▌</fg>"),
              ..Default::default()
            },
          );
        }
        context.render.draw_text_in_scroll_box(
          context.canvas,
          self.scroll,
          &DrawTextParams {
            x: 6,
            y: index as u16,
            text: font.clone(),
            max_width: Some(frame.width.saturating_sub(9)),
            max_height: Some(1),
            overflow_marker: Some("...".to_string()),
            ..Default::default()
          },
        );
      }
    }

    let params = RichTextParams::from_action_map(&Self::action_map(), "fonts_settings.");
    let hint_y = viewport
      .y
      .saturating_add(viewport.height.saturating_sub(hint_height));
    for (index, hint) in hint_lines.iter().enumerate() {
      context.render.draw_host_text(
        context.canvas,
        &DrawTextParams {
          x: viewport.x
            + viewport
              .width
              .saturating_sub(context.layout.get_text_width(hint, Some(&params)))
              / 2,
          y: hint_y.saturating_add(index as u16),
          text: format!(
            "f%<fg:rgb(85,87,83)>{}</fg>",
            hint.strip_prefix("f%").unwrap_or(hint)
          ),
          params: Some(params.clone()),
          ..Default::default()
        },
      );
    }

    self.register_hit_areas(
      objects,
      context.hit_area,
      context.scroll_box,
      context.canvas,
      viewport,
      frame,
    );

    self.edit_mode?;
    self.render_add_dialog(
      objects,
      context.render,
      context.canvas,
      context.layout,
      context.i18n,
      context.text_input,
    )
  }

  fn render_add_dialog(
    &mut self,
    objects: &mut UiObjectPool,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    layout: &LayoutService,
    i18n: &I18nService,
    text_input: &TextInputService,
  ) -> Option<(u16, u16)> {
    let viewport = layout.developer_viewport_rect();
    let hint = i18n.get_runtime_text(NS, "fonts_settings.hint");
    let lines: Vec<_> = hint.lines().collect();
    let actions = format!(
      "{}  {}",
      i18n.get_runtime_text(NS, "fonts_settings.action.cancel"),
      i18n.get_runtime_text(NS, "fonts_settings.action.confirm")
    );
    let params = RichTextParams::from_action_map(&Self::action_map(), "fonts_settings.");
    let placeholder = i18n.get_runtime_text(NS, "fonts_settings.placeholder");
    let max_line = lines
      .iter()
      .map(|line| layout.get_text_width(line, None))
      .max()
      .unwrap_or(1)
      .max(layout.get_text_width(&actions, Some(&params)))
      .max(layout.get_text_width(&placeholder, None));
    let width = max_line
      .saturating_add(4)
      .min(viewport.width.saturating_sub(4))
      .max(8);
    let height = (lines.len() as u16)
      .saturating_add(6)
      .min(viewport.height.saturating_sub(2));
    let rect = Rect {
      x: viewport.x + viewport.width.saturating_sub(width) / 2,
      y: viewport.y + viewport.height.saturating_sub(height) / 2,
      width,
      height,
    };
    render.draw_host_border_rect(
      canvas,
      rect.x,
      rect.y,
      rect.width,
      rect.height,
      &BorderStyle::Line,
      Some(TextColor::Terminal(
        crate::host_engine::services::TerminalColor::BrightBlue,
      )),
      None,
      None,
      None,
    );
    for (index, line) in lines
      .iter()
      .take(rect.height.saturating_sub(5) as usize)
      .enumerate()
    {
      render.draw_host_text(
        canvas,
        &DrawTextParams {
          x: rect.x.saturating_add(2),
          y: rect.y.saturating_add(1 + index as u16),
          text: (*line).to_string(),
          max_width: Some(rect.width.saturating_sub(4)),
          ..Default::default()
        },
      );
    }
    let separator_style = "f%<fg:bright_blue>";
    let separator = format!(
      "{separator_style}├{}┤</fg>",
      "─".repeat(rect.width.saturating_sub(2) as usize)
    );
    let first_separator_y = rect.y.saturating_add(1 + lines.len() as u16);
    for y in [first_separator_y, first_separator_y.saturating_add(2)] {
      render.draw_host_text(
        canvas,
        &DrawTextParams {
          x: rect.x,
          y,
          text: separator.clone(),
          max_width: Some(rect.width),
          max_height: Some(1),
          ..Default::default()
        },
      );
    }
    let input_y = first_separator_y.saturating_add(1);
    let cursor = text_input.render_host(
      objects,
      self.input,
      &TextInputRenderParams {
        rect: Rect {
          x: rect.x + 1,
          y: input_y,
          width: rect.width.saturating_sub(2),
          height: 1,
        },
        placeholder,
        placeholder_fg: Some(TextColor::Rgb {
          r: 85,
          g: 87,
          b: 83,
        }),
        ..Default::default()
      },
      canvas,
    );
    render.draw_host_text(
      canvas,
      &DrawTextParams {
        x: rect.x
          + rect
            .width
            .saturating_sub(layout.get_text_width(&actions, Some(&params)))
            / 2,
        y: rect.y.saturating_add(rect.height.saturating_sub(2)),
        text: format!("f%<fg:rgb(85,87,83)>{actions}</fg>"),
        params: Some(params),
        ..Default::default()
      },
    );
    cursor
  }

  fn hint(&self, i18n: &I18nService) -> String {
    let select = if self.locked {
      "fonts_settings.action.move"
    } else {
      "fonts_settings.action.select"
    };
    let lock = if self.locked {
      "fonts_settings.action.unlock"
    } else {
      "fonts_settings.action.lock"
    };
    [
      "fonts_settings.action.scroll",
      select,
      "fonts_settings.action.back",
      lock,
      "fonts_settings.action.add",
      "fonts_settings.action.modify",
      "fonts_settings.action.del",
      "fonts_settings.action.export_preview",
    ]
    .into_iter()
    .map(|key| i18n.get_runtime_text(NS, key))
    .collect::<Vec<_>>()
    .join("  ")
  }

  fn hint_lines(&self, i18n: &I18nService, width: u16) -> Vec<String> {
    let params = RichTextParams::from_action_map(&Self::action_map(), "fonts_settings.");
    let rich = RichTextService::new();
    let mut lines = vec![String::new()];
    let mut line_width = 0usize;
    for item in self.hint(i18n).split("  ") {
      let item_width = layout_width(&rich.visible_text(item, Some(&params)));
      if line_width > 0 && line_width + 2 + item_width > width as usize {
        lines.push(String::new());
        line_width = 0;
      }
      if line_width > 0 {
        lines.last_mut().unwrap().push_str("  ");
        line_width += 2;
      }
      lines.last_mut().unwrap().push_str(item);
      line_width += item_width;
    }
    lines
  }

  fn register_hit_areas(
    &mut self,
    objects: &mut UiObjectPool,
    hit_area: &HitAreaService,
    scroll_box: &ScrollBoxService,
    canvas: &mut CanvasService,
    viewport: Rect,
    frame: Rect,
  ) {
    while self.item_areas.len() < self.fonts.len() {
      self
        .item_areas
        .push(hit_area.create(objects, HitAreaOptions::default()));
    }
    while self.item_areas.len() > self.fonts.len() {
      if let Some(id) = self.item_areas.pop() {
        let _ = hit_area.remove(objects, id);
      }
    }
    hit_area.render_host(objects, self.back_area, viewport, canvas);
    let top = scroll_box.scroll_y(objects, self.scroll).unwrap_or(0) as usize;
    let height = frame.height.saturating_sub(2) as usize;
    for (index, id) in self.item_areas.iter().enumerate().skip(top).take(height) {
      hit_area.render_host(
        objects,
        *id,
        Rect {
          x: frame.x.saturating_add(1),
          y: frame.y.saturating_add(1 + (index - top) as u16),
          width: frame.width.saturating_sub(2),
          height: 1,
        },
        canvas,
      );
    }
  }
}

/// Extend a parent page's action map with font-editor actions whose keys are not already bound.
///
/// Parent pages keep ownership of conflicting navigation keys (up, down, enter, exit) while the
/// font-only keys stay available whenever the shared editor is open.
pub(crate) fn append_font_actions_without_key_conflicts(actions: &mut Vec<ActionMapEntry>) {
  let bound_keys = actions
    .iter()
    .flat_map(|entry| entry.keys.iter().cloned())
    .collect::<std::collections::HashSet<_>>();
  actions.extend(
    FontsSettingsUi::action_map()
      .into_iter()
      .filter(|entry| !entry.keys.iter().any(|keys| bound_keys.contains(keys))),
  );
}

fn layout_width(text: &str) -> usize {
  unicode_width::UnicodeWidthStr::width(text)
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::host_engine::services::{InputActionEvent, InputEventType};

  fn key_event(action: &str) -> UiEvent {
    UiEvent::Action(InputActionEvent {
      event_type: InputEventType::Keyboard,
      action: action.to_string(),
      state: KeyState::Pressed,
    })
  }

  #[test]
  fn recording_settings_escape_exits_the_shared_fonts_page() {
    let mut objects = UiObjectPool::new();
    let mut ui = FontsSettingsUi::create(
      &mut objects,
      &HitAreaService::new(),
      &TextInputService::new(),
      &ScrollBoxService::new(),
    );
    ui.enter(vec!["shared-font".to_string()]);

    let command = ui.handle_event(&UiEvent::Action(InputActionEvent {
      event_type: InputEventType::Keyboard,
      action: "recording_settings.back".to_string(),
      state: KeyState::Pressed,
    }));

    assert_eq!(
      command,
      Some(FontsSettingsCommand::Back(vec!["shared-font".to_string()]))
    );
  }

  #[test]
  fn fonts_normal_key_matrix_executes_once_for_each_owner_and_empty_guards_hold() {
    let mut objects = UiObjectPool::new();
    let text_input = TextInputService::new();
    let mut ui = FontsSettingsUi::create(
      &mut objects,
      &HitAreaService::new(),
      &text_input,
      &ScrollBoxService::new(),
    );
    ui.enter(vec!["a".to_string(), "b".to_string(), "c".to_string()]);

    for action in [
      "fonts_settings.focus_down.move_down",
      "screenshot_settings.focus_down",
      "recording_settings.focus_down",
    ] {
      ui.selected = 0;
      assert_eq!(ui.handle_event(&key_event(action)), None);
      assert_eq!(ui.selected, 1, "one {action} press moves one row");
    }
    for action in [
      "fonts_settings.focus_up.move_up",
      "screenshot_settings.focus_up",
      "recording_settings.focus_up",
    ] {
      ui.selected = 2;
      assert_eq!(ui.handle_event(&key_event(action)), None);
      assert_eq!(ui.selected, 1, "one {action} press moves one row");
    }
    assert_eq!(
      ui.handle_event(&key_event("fonts_settings.scroll_up")),
      Some(FontsSettingsCommand::Scroll(-3))
    );
    assert_eq!(
      ui.handle_event(&key_event("fonts_settings.scroll_down")),
      Some(FontsSettingsCommand::Scroll(3))
    );
    assert_eq!(
      ui.handle_event(&key_event("fonts_settings.export_preview")),
      Some(FontsSettingsCommand::ExportPreview(vec![
        "a".to_string(),
        "b".to_string(),
        "c".to_string()
      ]))
    );
    assert_eq!(
      ui.handle_event(&key_event("fonts_settings.add")),
      Some(FontsSettingsCommand::StartAdd)
    );
    for action in [
      "fonts_settings.modify",
      "fonts_settings.confirm",
      "screenshot_settings.confirm",
      "recording_settings.confirm",
    ] {
      assert_eq!(
        ui.handle_event(&key_event(action)),
        Some(FontsSettingsCommand::StartModify),
        "normal confirm/modify must request one modify for {action}"
      );
    }
    assert_eq!(
      ui.handle_event(&key_event("fonts_settings.lock_unlock")),
      None
    );
    assert!(ui.locked);
    assert_eq!(ui.handle_event(&key_event("fonts_settings.del")), None);
    assert_eq!(
      ui.fonts,
      vec!["a".to_string(), "c".to_string()],
      "delete removes only the selected row once"
    );
    assert_eq!(ui.selected, 1);
    for action in [
      "fonts_settings.back",
      "screenshot_settings.back",
      "recording_settings.back",
    ] {
      assert_eq!(
        ui.handle_event(&key_event(action)),
        Some(FontsSettingsCommand::Back(vec![
          "a".to_string(),
          "c".to_string()
        ]))
      );
    }

    ui.fonts.clear();
    ui.selected = 0;
    ui.locked = false;
    for action in [
      "fonts_settings.confirm",
      "screenshot_settings.confirm",
      "fonts_settings.modify",
      "fonts_settings.del",
      "fonts_settings.lock_unlock",
    ] {
      assert_eq!(ui.handle_event(&key_event(action)), None);
    }
    assert!(ui.fonts.is_empty());
    assert!(!ui.locked);
  }

  #[test]
  fn fonts_edit_mode_ignores_page_actions_and_uses_input_submit_cancel() {
    let mut objects = UiObjectPool::new();
    let mut text_input = TextInputService::new();
    let mut ui = FontsSettingsUi::create(
      &mut objects,
      &HitAreaService::new(),
      &text_input,
      &ScrollBoxService::new(),
    );
    ui.enter(vec!["a".to_string()]);
    ui.start_modify(&mut objects, &mut text_input);

    for action in [
      "fonts_settings.focus_up.move_up",
      "screenshot_settings.focus_down",
      "fonts_settings.scroll_down",
      "fonts_settings.add",
      "fonts_settings.modify",
      "fonts_settings.del",
      "fonts_settings.lock_unlock",
      "fonts_settings.export_preview",
      "fonts_settings.confirm",
      "screenshot_settings.confirm",
      "recording_settings.confirm",
      "fonts_settings.back",
      "recording_settings.back",
    ] {
      assert_eq!(
        ui.handle_event(&key_event(action)),
        None,
        "edit mode must not execute page action {action}"
      );
      assert!(ui.edit_mode.is_some());
    }
    assert_eq!(
      ui.handle_event(&UiEvent::TextInput(TextInputEvent::Submit {
        id: ui.input,
        value: "new".to_string(),
      })),
      Some(FontsSettingsCommand::FinishEdit("new".to_string()))
    );
    ui.finish_edit(&mut objects, &mut text_input, "new".to_string());
    assert_eq!(ui.fonts, vec!["new".to_string()]);
    assert!(ui.edit_mode.is_none());

    ui.start_add(&mut objects, &mut text_input);
    assert_eq!(
      ui.handle_event(&UiEvent::TextInput(TextInputEvent::Cancel {
        id: ui.input,
        value: "discard".to_string(),
      })),
      Some(FontsSettingsCommand::CancelEdit)
    );
    ui.cancel_edit(&mut objects, &mut text_input);
    assert!(ui.edit_mode.is_none());
    assert_eq!(ui.fonts, vec!["new".to_string()]);
  }
}
