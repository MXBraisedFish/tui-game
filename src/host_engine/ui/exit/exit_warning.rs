//! The exceptional shutdown message and immediate-exit shortcut.

use crate::host_engine::services::text_layout::TextWrapMode;
use crate::host_engine::services::{
  ActionMapEntry, DrawTextParams, I18nService, KeyState, LayerId, LayerService, LayoutService,
  RenderService, RichTextParams, TerminalColor, TextAlign, TextMode, UiEvent,
};

const NS: &str = "exit_warning";
const EXIT_NOW: &str = "exit_warning.exit_now";

/// The remaining time shown on the exceptional shutdown page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitWarningMode {
  /// The countdown after a host fault.
  Exception {
    /// The number of seconds left before automatic exit.
    seconds_left: u8,
  },
}

/// A request to close the exceptional shutdown page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitWarningCommand {
  /// Request immediate exit.
  ExitNow,
}

/// Render and handle the exceptional shutdown page.
pub struct ExitWarningUi {
  params: RichTextParams,
}

impl ExitWarningUi {
  /// Create the warning page with the current exit shortcut.
  pub fn init() -> Self {
    Self {
      params: RichTextParams::from_action_map(&Self::action_map(), "exit_warning."),
    }
  }

  /// Return the immediate-exit shortcut.
  pub fn action_map() -> Vec<ActionMapEntry> {
    vec![ActionMapEntry {
      action: EXIT_NOW.to_string(),
      description: "Exit now".to_string(),
      keys: vec![vec!["esc".to_string()]],
      priority: 0,
    }]
  }

  /// Return an exit request when the immediate-exit key is pressed.
  pub fn handle_event(&self, event: &UiEvent) -> Option<ExitWarningCommand> {
    matches!(event, UiEvent::Action(event) if event.state == KeyState::Pressed && event.action == EXIT_NOW)
      .then_some(ExitWarningCommand::ExitNow)
  }

  /// Draw the exceptional shutdown message and countdown.
  ///
  /// # Arguments
  ///
  /// * `render` - The renderer for terminal cells.
  /// * `canvas` - The terminal canvas.
  /// * `layer` - The destination overlay layer slice.
  /// * `layout` - The current terminal dimensions.
  /// * `i18n` - The localized text source.
  /// * `mode` - The countdown state.
  pub fn render(
    &self,
    render: &mut RenderService,
    canvas: &mut LayerService,
    layer: LayerId,
    layout: &LayoutService,
    i18n: &I18nService,
    mode: ExitWarningMode,
  ) {
    let ExitWarningMode::Exception { seconds_left } = mode;
    self.draw_title(
      render,
      canvas,
      layer,
      layout,
      i18n.get_runtime_text(NS, "exit_warning.title.exception"),
      TerminalColor::BrightRed,
    );
    let tip = i18n.get_runtime_text(NS, "exit_warning.exception.tip");
    let countdown = color_text(
      i18n
        .get_runtime_text(NS, "exit_warning.exception.countdown")
        .replace("{value:second}", &seconds_left.to_string()),
      TerminalColor::BrightRed,
    );
    let exit = color_text(
      i18n.get_runtime_text(NS, "exit_warning.exception.exit"),
      TerminalColor::BrightRed,
    );
    self.draw_centered_text_block(render, canvas, layer, layout, &[tip, countdown, exit], 1);
  }

  fn draw_title(
    &self,
    render: &mut RenderService,
    canvas: &mut LayerService,
    layer: LayerId,
    layout: &LayoutService,
    text: String,
    color: TerminalColor,
  ) {
    let width = crate::host_engine::services::measure_text_width(&text, Some(&self.params));
    render.draw_text(
      canvas,
      layer,
      &DrawTextParams {
        x: layout.resolve_host_x(LayoutService::ALIGN_CENTER, width, 0),
        y: 1,
        text: format!("f%<fg:{}><b>{text}</b></fg>", terminal_color_name(color)),
        params: Some(self.params.clone()),
        ..Default::default()
      },
    );
  }

  fn draw_centered_text_block(
    &self,
    render: &mut RenderService,
    canvas: &mut LayerService,
    layer: LayerId,
    layout: &LayoutService,
    lines: &[String],
    gap: u16,
  ) {
    let width = content_width(layout, 100);
    let heights = lines
      .iter()
      .map(|line| self.wrapped_height(layout, line, width))
      .collect::<Vec<_>>();
    let height = heights
      .iter()
      .copied()
      .fold(0u16, u16::saturating_add)
      .saturating_add(gap.saturating_mul(lines.len().saturating_sub(1) as u16));
    let mut y = layout.physical_height().saturating_sub(height) / 2;
    for (line, line_height) in lines.iter().zip(heights) {
      let line_width = crate::host_engine::services::measure_draw_text_size(&DrawTextParams {
        text: line.clone(),
        text_mode: TextMode::Rich,
        params: Some(self.params.clone()),
        wrap_mode: TextWrapMode::Auto,
        max_width: Some(width),
        ..Default::default()
      })
      .width
      .max(1);
      render.draw_text(
        canvas,
        layer,
        &DrawTextParams {
          x: layout.resolve_host_x(LayoutService::ALIGN_CENTER, line_width, 0),
          y,
          text: line.clone(),
          text_mode: TextMode::Rich,
          params: Some(self.params.clone()),
          line_align: TextAlign::Center,
          wrap_mode: TextWrapMode::Auto,
          max_width: Some(width),
          ..Default::default()
        },
      );
      y = y.saturating_add(line_height).saturating_add(gap);
    }
  }

  fn wrapped_height(&self, _layout: &LayoutService, text: &str, width: u16) -> u16 {
    crate::host_engine::services::measure_draw_text_size(&DrawTextParams {
      text: text.to_string(),
      text_mode: TextMode::Rich,
      params: Some(self.params.clone()),
      wrap_mode: TextWrapMode::Auto,
      max_width: Some(width),
      ..Default::default()
    })
    .height
    .max(1)
  }
}

fn content_width(layout: &LayoutService, preferred: u16) -> u16 {
  let screen = layout.developer_width();
  let margin: u16 = if screen >= 40 { 16 } else { 1 };
  preferred
    .min(screen.saturating_sub(margin.saturating_mul(2)))
    .max(1)
}

fn color_text(text: String, color: TerminalColor) -> String {
  format!("<fg:{}>{text}</fg>", terminal_color_name(color))
}

fn terminal_color_name(color: TerminalColor) -> &'static str {
  match color {
    TerminalColor::BrightYellow => "bright_yellow",
    TerminalColor::BrightGreen => "bright_green",
    TerminalColor::BrightRed => "bright_red",
    _ => "white",
  }
}
