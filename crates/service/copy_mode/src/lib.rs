//! Freeze composed terminal frames and extract plain or styled text from selections.
//!
//! # Examples
//!
//! ```rust
//! use tg_core_style::ComposedFrame;
//! use tg_service_copy_mode::CopyModeService;
//!
//! let mut copy_mode = CopyModeService::new();
//! copy_mode.remember_presented_frame(ComposedFrame::new(3, 2));
//! let frame = copy_mode.freeze_frame().expect("a frame was presented");
//! let selection = CopyModeService::whole_frame_rect(&frame).expect("nonempty frame");
//! assert_eq!(CopyModeService::plain_text(&frame, selection), "\n");
//! assert_eq!(CopyModeService::rich_text(&frame, selection), "f%   \n   ");
//! ```

use tg_core_style::{CanvasCell, ComposedCell, ComposedFrame, TerminalColor, TextColor, TextStyle};
use unicode_width::UnicodeWidthStr;

/// A capture selection in terminal-cell coordinates.
///
/// # Fields
///
/// * `x` - The horizontal coordinate in terminal cells.
/// * `y` - The vertical coordinate in terminal cells.
/// * `width` - The width in terminal columns.
/// * `height` - The height in terminal rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CopyRect {
  /// The horizontal coordinate in terminal cells.
  pub x: u16,
  /// The vertical coordinate in terminal cells.
  pub y: u16,
  /// The width in terminal columns.
  pub width: u16,
  /// The height in terminal rows.
  pub height: u16,
}

/// A retained terminal frame from which copy selections can be made.
#[derive(Default)]
pub struct CopyModeService {
  last_presented_frame: Option<ComposedFrame>,
}

impl CopyModeService {
  /// Create an empty copy-mode service.
  pub fn new() -> Self {
    Self::default()
  }

  /// Retain the latest fully composed frame for selection.
  pub fn remember_presented_frame(&mut self, frame: ComposedFrame) {
    self.last_presented_frame = Some(frame);
  }

  /// Return a snapshot of the most recently presented frame.
  pub fn freeze_frame(&self) -> Option<ComposedFrame> {
    self.last_presented_frame.clone()
  }

  /// Return the rectangle covering the retained physical terminal frame.
  pub fn whole_frame_rect(frame: &ComposedFrame) -> Option<CopyRect> {
    (frame.width() > 0 && frame.height() > 0).then_some(CopyRect {
      x: 0,
      y: 0,
      width: frame.width(),
      height: frame.height(),
    })
  }

  /// Clamp a capture selection to the retained frame bounds.
  pub fn normalize_selection(frame: &ComposedFrame, rect: CopyRect) -> Option<CopyRect> {
    if rect.width == 0 || rect.height == 0 || frame.width() == 0 || frame.height() == 0 {
      return None;
    }
    let mut left = rect.x.min(frame.width().saturating_sub(1));
    let mut top = rect.y.min(frame.height().saturating_sub(1));
    let mut right = rect
      .x
      .saturating_add(rect.width.saturating_sub(1))
      .min(frame.width().saturating_sub(1));
    let mut bottom = rect
      .y
      .saturating_add(rect.height.saturating_sub(1))
      .min(frame.height().saturating_sub(1));

    if left > right {
      std::mem::swap(&mut left, &mut right);
    }
    if top > bottom {
      std::mem::swap(&mut top, &mut bottom);
    }

    for y in top..=bottom {
      if is_continuation(frame, left, y) {
        while left > 0 && is_continuation(frame, left, y) {
          left -= 1;
        }
      }
      let mut x = left;
      while x <= right {
        if let Some(ComposedCell::Text(cell)) = frame.get(x, y)
          && !cell.is_continuation()
        {
          let w = cell.text.width().max(1) as u16;
          right = right.max(x.saturating_add(w.saturating_sub(1)).min(frame.width() - 1));
        }
        x = x.saturating_add(1);
      }
    }

    Some(CopyRect {
      x: left,
      y: top,
      width: right.saturating_sub(left).saturating_add(1),
      height: bottom.saturating_sub(top).saturating_add(1),
    })
  }

  /// Convert captured cells to plain text while skipping wide-cell continuation markers.
  pub fn plain_text(frame: &ComposedFrame, rect: CopyRect) -> String {
    let mut lines = Vec::new();
    for y in rect.y..rect.y.saturating_add(rect.height) {
      let mut line = String::new();
      for x in rect.x..rect.x.saturating_add(rect.width) {
        match frame.get(x, y) {
          Some(ComposedCell::Text(cell)) if cell.is_continuation() => {}
          Some(ComposedCell::Text(cell)) => line.push_str(&cell.text),
          _ => line.push(' '),
        }
      }
      lines.push(line.trim_end().to_string());
    }
    lines.join("\n")
  }

  /// Convert captured styled cells to tagged text while preserving their colors and styles.
  pub fn rich_text(frame: &ComposedFrame, rect: CopyRect) -> String {
    let mut output = String::from("f%");
    for y in rect.y..rect.y.saturating_add(rect.height) {
      if y != rect.y {
        output.push('\n');
      }
      for x in rect.x..rect.x.saturating_add(rect.width) {
        match frame.get(x, y) {
          Some(ComposedCell::Text(cell)) if cell.is_continuation() => {}
          Some(ComposedCell::Text(cell)) => push_rich_cell(&mut output, cell),
          _ => output.push(' '),
        }
      }
    }
    output
  }
}

fn is_continuation(frame: &ComposedFrame, x: u16, y: u16) -> bool {
  matches!(frame.get(x, y), Some(ComposedCell::Text(cell)) if cell.is_continuation())
}

fn push_rich_cell(output: &mut String, cell: &CanvasCell) {
  let tags = style_open_tags(&cell.style);
  if tags.is_empty() {
    output.push_str(&escape_rich_text(&cell.text));
    return;
  }
  for tag in &tags {
    output.push_str(tag);
  }
  output.push_str(&escape_rich_text(&cell.text));
  output.push_str("<reset>");
}

fn style_open_tags(style: &TextStyle) -> Vec<String> {
  let mut tags = Vec::new();
  if let Some(color) = &style.foreground {
    tags.push(format!("<fg:{}>", rich_color_name(color)));
  }
  if let Some(color) = &style.background
    && !matches!(color, TextColor::Transparent)
  {
    tags.push(format!("<bg:{}>", rich_color_name(color)));
  }
  for (enabled, tag) in [
    (style.bold, "b"),
    (style.italic, "i"),
    (style.underline, "u"),
    (style.strike, "s"),
    (style.blink, "l"),
    (style.reverse, "r"),
    (style.hidden, "h"),
    (style.dim, "d"),
  ] {
    if enabled {
      tags.push(format!("<{tag}>"));
    }
  }
  tags
}

fn escape_rich_text(text: &str) -> String {
  let mut output = String::new();
  for ch in text.chars() {
    if matches!(ch, '\\' | '<' | '{') {
      output.push('\\');
    }
    output.push(ch);
  }
  output
}

fn rich_color_name(color: &TextColor) -> String {
  match color {
    TextColor::Terminal(color) => terminal_color_name(color).to_string(),
    TextColor::Rgb { r, g, b } | TextColor::ForceRgb { r, g, b } => {
      format!("#{r:02X}{g:02X}{b:02X}")
    }
    TextColor::Transparent => "transparent".to_string(),
  }
}

fn terminal_color_name(color: &TerminalColor) -> &'static str {
  match color {
    TerminalColor::Black => "black",
    TerminalColor::Red => "red",
    TerminalColor::Green => "green",
    TerminalColor::Yellow => "yellow",
    TerminalColor::Blue => "blue",
    TerminalColor::Magenta => "magenta",
    TerminalColor::Cyan => "cyan",
    TerminalColor::White => "white",
    TerminalColor::BrightBlack => "bright_black",
    TerminalColor::BrightRed => "bright_red",
    TerminalColor::BrightGreen => "bright_green",
    TerminalColor::BrightYellow => "bright_yellow",
    TerminalColor::BrightBlue => "bright_blue",
    TerminalColor::BrightMagenta => "bright_magenta",
    TerminalColor::BrightCyan => "bright_cyan",
    TerminalColor::BrightWhite => "bright_white",
  }
}
