//! Toolbar custom page state, user commands, and terminal-cell presentation.

use crate::host_engine::services::{
  ActionMapEntry, BorderStyle, DrawTextParams, I18nService, LayerId, LayerService, LayoutService,
  Rect, RenderService, RichTextParams, RuntimeObjectPool, RuntimeObjectPoolOwner, TextColor,
  TextInputEvent, TextInputId, TextInputMode, TextInputOptions, TextInputRenderParams,
  TextInputService, UiEvent, UiObjectPool, UiObjectPoolOwner,
};

const NS: &str = "toolbar_custom";

/// The state and owned widgets of the toolbar custom view.
pub struct ToolbarCustomUi {
  objects: UiObjectPool,
  runtime_objects: RuntimeObjectPool,
  input: TextInputId,
}

/// An application request produced by toolbar custom interactions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolbarCustomCommand {
  /// The changed setting for toolbar custom command.
  Changed(String),
  /// The submit setting for toolbar custom command.
  Submit(String),
}

impl UiObjectPoolOwner for ToolbarCustomUi {
  fn objects(&self) -> &UiObjectPool {
    &self.objects
  }

  fn objects_mut(&mut self) -> &mut UiObjectPool {
    &mut self.objects
  }
}

impl RuntimeObjectPoolOwner for ToolbarCustomUi {
  fn runtime_objects(&self) -> &RuntimeObjectPool {
    &self.runtime_objects
  }

  fn runtime_objects_mut(&mut self) -> &mut RuntimeObjectPool {
    &mut self.runtime_objects
  }
}

impl ToolbarCustomUi {
  /// Create the toolbar custom view and allocate its owned UI objects.
  pub fn init(text_input: &TextInputService, initial_text: String) -> Self {
    let mut objects = UiObjectPool::new();
    let input = text_input.create(
      &mut objects,
      TextInputOptions {
        initial_text,
        mode: TextInputMode::SingleLine,
        mouse: true,
        ..Default::default()
      },
    );
    Self {
      objects,
      runtime_objects: RuntimeObjectPool::new(),
      input,
    }
  }

  /// Load toolbar settings and select the first editable control.
  pub fn enter(&mut self, text_input: &mut TextInputService) {
    let _ = text_input.focus(&mut self.objects, self.input);
  }

  /// Restore the saved toolbar mode after leaving its customization preview.
  pub fn leave(&mut self, text_input: &mut TextInputService) {
    let _ = text_input.blur(&mut self.objects);
  }

  /// Interpret a toolbar custom UI event and return the requested application command.
  pub fn handle_event(&mut self, event: &UiEvent) -> Option<ToolbarCustomCommand> {
    match event {
      UiEvent::TextInput(TextInputEvent::Changed { id, value }) if *id == self.input => {
        Some(ToolbarCustomCommand::Changed(value.clone()))
      }
      UiEvent::TextInput(TextInputEvent::Submit { id, value }) if *id == self.input => {
        Some(ToolbarCustomCommand::Submit(value.clone()))
      }
      _ => None,
    }
  }

  /// Draw the toolbar custom view and register interaction regions in its assigned surfaces.
  ///
  /// # Arguments
  ///
  /// * `render` - The drawing service used to render terminal cells.
  /// * `canvas` - The clipped canvas used for drawing.
  /// * `layer` - The destination host layer slice.
  /// * `layout` - The service resolving terminal sizes and positions.
  /// * `i18n` - The service resolving localized text.
  /// * `text_input` - The text input.
  pub fn render(
    &mut self,
    render: &mut RenderService,
    canvas: &mut LayerService,
    layer: LayerId,
    layout: &LayoutService,
    i18n: &I18nService,
    text_input: &TextInputService,
  ) -> Option<(u16, u16)> {
    let viewport = layout.developer_viewport_rect();
    let tip_params = RichTextParams::from_action_map(
      &[ActionMapEntry {
        action: "host_key.top_toolbar".to_string(),
        description: "Switch top toolbar view".to_string(),
        keys: vec![vec!["f5".to_string()]],
        priority: 0,
      }],
      "toolbar_custom.",
    );
    let margin = if viewport.width >= 36 {
      24
    } else {
      (viewport.width / 6) * 2
    };
    let border_width = viewport
      .width
      .saturating_sub(margin)
      .max(3)
      .min(viewport.width);
    let border_x = viewport
      .x
      .saturating_add(viewport.width.saturating_sub(border_width) / 2);
    let border_y = viewport
      .y
      .saturating_add(viewport.height.saturating_sub(3) / 2);
    let hint_y = viewport.y.saturating_add(viewport.height.saturating_sub(1));

    let tip = i18n.get_runtime_text(NS, "toolbar_custom.tip");
    for (line_index, line) in tip.strip_prefix("f%").unwrap_or(&tip).lines().enumerate() {
      let y = viewport.y.saturating_add(line_index as u16);
      if y >= border_y || y >= hint_y {
        break;
      }
      let text = format!("f%{line}");
      let width = crate::host_engine::services::measure_text_width(&text, Some(&tip_params))
        .min(viewport.width);
      render.draw_text(
        canvas,
        layer,
        &DrawTextParams {
          x: viewport
            .x
            .saturating_add(viewport.width.saturating_sub(width) / 2),
          y,
          text,
          params: Some(tip_params.clone()),
          max_width: Some(viewport.width),
          max_height: Some(1),
          ..Default::default()
        },
      );
    }

    if border_width >= 2 && viewport.height >= 3 {
      render.draw_border_rect(
        canvas,
        layer,
        i32::from(border_x),
        i32::from(border_y),
        border_width,
        3,
        &BorderStyle::Line,
        None,
        None,
        None,
        None,
      );
    }
    let inner_width = border_width.saturating_sub(2);
    let cursor = if inner_width > 0 && viewport.height >= 2 {
      text_input.render(
        &mut self.objects,
        self.input,
        layer,
        &TextInputRenderParams {
          rect: Rect {
            x: border_x.saturating_add(1),
            y: border_y.saturating_add(1).min(hint_y),
            width: inner_width,
            height: 1,
          },
          placeholder: i18n.get_runtime_text(NS, "toolbar_custom.placeholder"),
          fg: Some(TextColor::Rgb {
            r: 255,
            g: 255,
            b: 255,
          }),
          bg: Some(TextColor::Rgb {
            r: 30,
            g: 30,
            b: 30,
          }),
          placeholder_fg: Some(TextColor::Rgb {
            r: 85,
            g: 87,
            b: 83,
          }),
          ..Default::default()
        },
        canvas,
      )
    } else {
      None
    };

    let hint = format!(
      "f%<fg:rgb(85,87,83)>{}</fg>",
      i18n.get_runtime_text(NS, "toolbar_custom.action.confirm")
    );
    let hint_width =
      crate::host_engine::services::measure_text_width(&hint, None).min(viewport.width);
    if viewport.width > 0 && viewport.height > 0 {
      render.draw_text(
        canvas,
        layer,
        &DrawTextParams {
          x: viewport
            .x
            .saturating_add(viewport.width.saturating_sub(hint_width) / 2),
          y: hint_y,
          text: hint,
          max_width: Some(viewport.width),
          max_height: Some(1),
          ..Default::default()
        },
      );
    }
    cursor
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn changed_and_submit_events_return_current_text() {
    let service = TextInputService::new();
    let mut ui = ToolbarCustomUi::init(&service, "old".to_string());

    assert_eq!(
      ui.handle_event(&UiEvent::TextInput(TextInputEvent::Changed {
        id: ui.input,
        value: "live".to_string(),
      })),
      Some(ToolbarCustomCommand::Changed("live".to_string()))
    );
    assert_eq!(
      ui.handle_event(&UiEvent::TextInput(TextInputEvent::Submit {
        id: ui.input,
        value: "saved".to_string(),
      })),
      Some(ToolbarCustomCommand::Submit("saved".to_string()))
    );
  }

  #[test]
  fn focus_lifecycle_ignores_foreign_events_and_renders_narrow_viewports() {
    let mut text_input = TextInputService::new();
    let mut ui = ToolbarCustomUi::init(&text_input, "init".to_string());
    ui.enter(&mut text_input);
    assert!(text_input.is_focused(ui.objects(), ui.input));

    // Cancel and PressedOutside do not fabricate unplanned commands; focus stays active until Submit/leave.
    assert_eq!(
      ui.handle_event(&UiEvent::TextInput(TextInputEvent::Cancel {
        id: ui.input,
        value: "init".to_string(),
      })),
      None
    );
    assert_eq!(
      ui.handle_event(&UiEvent::TextInput(TextInputEvent::PressedOutside {
        id: ui.input,
        value: "init".to_string(),
      })),
      None
    );
    assert_eq!(
      ui.handle_event(&UiEvent::TextInput(TextInputEvent::Submit {
        id: TextInputId(u64::MAX),
        value: "foreign".to_string(),
      })),
      None
    );

    let mut render = RenderService::new();
    let mut canvas = LayerService::new();
    let mut layout = LayoutService::new();
    let i18n = I18nService::new();
    for (w, h) in [(80u16, 24u16), (30, 10), (12, 6), (2, 2)] {
      layout.resize_physical(w, h);
      canvas.begin_frame(&layout);
      ui.objects_mut().begin_render();
      let layer = ui.objects().prepare_canvas(&mut canvas, &layout);
      let _ = ui.render(&mut render, &mut canvas, layer, &layout, &i18n, &text_input);
    }

    ui.leave(&mut text_input);
    assert!(!text_input.is_focused(ui.objects(), ui.input));
  }
}
