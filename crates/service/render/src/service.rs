//! Stateless drawing primitives over layer and canvas buffers.

use tg_core_style::{CanvasCell, TextColor, TextStyle};
use tg_core_unicode::{char_width, contains_rtl_or_bidi_controls, grapheme_columns};
use tg_service_canvas::CanvasBuffer;
use tg_service_layer::{LayerId, LayerService};
use tg_service_text_layout::{
  self as text_layout, DrawTextParams, LayoutLine, TextAlign, TextDirection, TextMode,
};

use super::BorderStyle;

/// Stateless drawing primitive entry point for retained layers and standalone buffers.
#[derive(Clone, Copy, Debug, Default)]
pub struct RenderService;

impl RenderService {
  /// Create a render service instance.
  pub fn new() -> Self {
    Self
  }

  /// Draw text into `layer` at the coordinates carried by `params`.
  pub fn draw_text(
    &mut self,
    layers: &mut LayerService,
    layer: LayerId,
    params: &DrawTextParams,
  ) -> bool {
    self.draw_text_at(
      layers,
      layer,
      i32::from(params.x),
      i32::from(params.y),
      params,
    )
  }

  /// Draw text into `layer` at signed layer-local coordinates.
  pub fn draw_text_at(
    &mut self,
    layers: &mut LayerService,
    layer: LayerId,
    x: i32,
    y: i32,
    params: &DrawTextParams,
  ) -> bool {
    let Some((buffer, bx, by)) = layers.layer_write_target(layer, x, y) else {
      return false;
    };
    draw_text_params_to(buffer, bx, by, params);
    true
  }

  /// Draw a single-line pre-styled literal into `layer`.
  pub fn draw_styled_text(
    &mut self,
    layers: &mut LayerService,
    layer: LayerId,
    x: i32,
    y: i32,
    text: &str,
    style: TextStyle,
  ) -> bool {
    let Some((buffer, bx, by)) = layers.layer_write_target(layer, x, y) else {
      return false;
    };
    styled_text_to(buffer, bx, by, text, style);
    true
  }

  /// Draw pre-laid-out styled lines into `layer` using left-to-right logical alignment.
  pub fn draw_layout_lines(
    &mut self,
    layers: &mut LayerService,
    layer: LayerId,
    x: i32,
    y: i32,
    align: TextAlign,
    lines: &[LayoutLine],
  ) -> bool {
    self.draw_layout_lines_with_direction(layers, layer, x, y, align, TextDirection::Ltr, lines)
  }

  /// Draw pre-laid-out styled lines into `layer`, resolving logical alignment against `direction`.
  ///
  /// # Arguments
  ///
  /// * `layers` - Retained layer storage receiving the rendered cells.
  /// * `layer` - Target layer identifier.
  /// * `x` - Leftmost column of the text block in layer-local coordinates.
  /// * `y` - Top row of the text block in layer-local coordinates.
  /// * `align` - Horizontal alignment within the longest resolved line.
  /// * `direction` - Writing direction used to resolve [`TextAlign::Start`] and [`TextAlign::End`].
  /// * `lines` - Pre-laid-out lines to write sequentially from `y`.
  #[allow(clippy::too_many_arguments)]
  pub fn draw_layout_lines_with_direction(
    &mut self,
    layers: &mut LayerService,
    layer: LayerId,
    x: i32,
    y: i32,
    align: TextAlign,
    direction: TextDirection,
    lines: &[LayoutLine],
  ) -> bool {
    let Some((buffer, bx, by)) = layers.layer_write_target(layer, x, y) else {
      return false;
    };
    draw_layout_lines_to(buffer, bx, by, align.resolve(direction), lines);
    true
  }

  /// Fill a rectangle in `layer` with one styled cell character.
  #[allow(clippy::too_many_arguments)]
  pub fn draw_filled_rect_styled(
    &mut self,
    layers: &mut LayerService,
    layer: LayerId,
    x: impl Into<i32>,
    y: impl Into<i32>,
    width: u16,
    height: u16,
    fill_char: char,
    style: TextStyle,
  ) -> bool {
    let Some((buffer, bx, by)) = layers.layer_write_target(layer, x.into(), y.into()) else {
      return false;
    };
    draw_filled_rect_buffer(buffer, bx, by, width, height, fill_char, style);
    true
  }

  /// Fill a rectangle in `layer`, using optional foreground and background colors.
  #[allow(clippy::too_many_arguments)]
  pub fn draw_filled_rect(
    &mut self,
    layers: &mut LayerService,
    layer: LayerId,
    x: impl Into<i32>,
    y: impl Into<i32>,
    width: u16,
    height: u16,
    fill_char: Option<String>,
    fill_fg: Option<TextColor>,
    fill_bg: Option<TextColor>,
  ) -> bool {
    let ch = fill_char
      .as_deref()
      .and_then(|value| value.chars().next())
      .filter(|&value| char_width(value) == 1)
      .unwrap_or(' ');
    self.draw_filled_rect_styled(
      layers,
      layer,
      x,
      y,
      width,
      height,
      ch,
      TextStyle {
        foreground: fill_fg,
        background: fill_bg,
        ..Default::default()
      },
    )
  }

  /// Draw a rectangular border in `layer`.
  #[allow(clippy::too_many_arguments)]
  pub fn draw_border_rect(
    &mut self,
    layers: &mut LayerService,
    layer: LayerId,
    x: impl Into<i32>,
    y: impl Into<i32>,
    width: u16,
    height: u16,
    border_style: &BorderStyle,
    border_fg: Option<TextColor>,
    border_bg: Option<TextColor>,
    fill_bg: Option<TextColor>,
    border_attrs: Option<TextStyle>,
  ) -> bool {
    let Some((buffer, bx, by)) = layers.layer_write_target(layer, x.into(), y.into()) else {
      return false;
    };
    draw_border_rect_buffer(
      buffer,
      bx,
      by,
      width,
      height,
      border_style,
      border_fg,
      border_bg,
      fill_bg,
      border_attrs,
    );
    true
  }

  /// Erase a rectangle in `layer`.
  pub fn erase_rect(
    &mut self,
    layers: &mut LayerService,
    layer: LayerId,
    x: i32,
    y: i32,
    width: u16,
    height: u16,
  ) -> bool {
    let Some((buffer, bx, by)) = layers.layer_write_target(layer, x, y) else {
      return false;
    };
    erase_rect_to_buffer(buffer, bx, by, width, height);
    true
  }

  /// Draw text into a standalone canvas buffer at the coordinates carried by `params`.
  pub fn draw_text_to_buffer(
    &mut self,
    buffer: &mut CanvasBuffer,
    params: &DrawTextParams,
  ) -> bool {
    draw_text_params_to(buffer, i32::from(params.x), i32::from(params.y), params);
    true
  }

  /// Draw a pre-styled literal into a standalone canvas buffer.
  pub fn draw_styled_text_to_buffer(
    &mut self,
    buffer: &mut CanvasBuffer,
    x: i32,
    y: i32,
    text: &str,
    style: TextStyle,
  ) -> bool {
    styled_text_to(buffer, x, y, text, style);
    true
  }

  /// Draw pre-laid-out lines into a standalone canvas buffer using left-to-right logical alignment.
  pub fn draw_layout_lines_to_buffer(
    &mut self,
    buffer: &mut CanvasBuffer,
    x: i32,
    y: i32,
    align: TextAlign,
    lines: &[LayoutLine],
  ) -> bool {
    self.draw_layout_lines_to_buffer_with_direction(buffer, x, y, align, TextDirection::Ltr, lines)
  }

  /// Draw pre-laid-out lines into a standalone canvas buffer, resolving logical alignment against `direction`.
  ///
  /// # Arguments
  ///
  /// * `buffer` - Standalone canvas buffer receiving the rendered cells.
  /// * `x` - Leftmost column of the text block.
  /// * `y` - Top row of the text block.
  /// * `align` - Horizontal alignment within the longest resolved line.
  /// * `direction` - Writing direction used to resolve [`TextAlign::Start`] and [`TextAlign::End`].
  /// * `lines` - Pre-laid-out lines to write sequentially from `y`.
  #[allow(clippy::too_many_arguments)]
  pub fn draw_layout_lines_to_buffer_with_direction(
    &mut self,
    buffer: &mut CanvasBuffer,
    x: i32,
    y: i32,
    align: TextAlign,
    direction: TextDirection,
    lines: &[LayoutLine],
  ) -> bool {
    draw_layout_lines_to(buffer, x, y, align.resolve(direction), lines);
    true
  }

  /// Fill a standalone canvas buffer with one styled cell character.
  #[allow(clippy::too_many_arguments)]
  pub fn draw_filled_rect_to_buffer(
    &mut self,
    buffer: &mut CanvasBuffer,
    x: i32,
    y: i32,
    width: u16,
    height: u16,
    fill_char: char,
    style: TextStyle,
  ) -> bool {
    draw_filled_rect_buffer(buffer, x, y, width, height, fill_char, style);
    true
  }

  /// Draw a border into a standalone canvas buffer.
  #[allow(clippy::too_many_arguments)]
  pub fn draw_border_rect_to_buffer(
    &mut self,
    buffer: &mut CanvasBuffer,
    x: i32,
    y: i32,
    width: u16,
    height: u16,
    border_style: &BorderStyle,
    border_fg: Option<TextColor>,
    border_bg: Option<TextColor>,
    fill_bg: Option<TextColor>,
    border_attrs: Option<TextStyle>,
  ) -> bool {
    draw_border_rect_buffer(
      buffer,
      x,
      y,
      width,
      height,
      border_style,
      border_fg,
      border_bg,
      fill_bg,
      border_attrs,
    );
    true
  }

  /// Erase a rectangle in a standalone canvas buffer.
  pub fn erase_rect_to_buffer(
    &mut self,
    buffer: &mut CanvasBuffer,
    x: i32,
    y: i32,
    width: u16,
    height: u16,
  ) -> bool {
    erase_rect_to_buffer(buffer, x, y, width, height);
    true
  }
}

fn draw_text_params_to(buffer: &mut CanvasBuffer, x: i32, y: i32, params: &DrawTextParams) {
  let resolved_align = params.line_align.resolve(params.text_direction);
  if params.params.is_none()
    && matches!(
      params.text_mode,
      TextMode::Plain
        | TextMode::Auto if params.text_mode == TextMode::Plain
          || (!params.text.starts_with("f%") && !params.text.starts_with(r"\f"))
    )
    && params.max_width.is_none()
    && params.max_height.is_none()
    && resolved_align == TextAlign::Left
    && params.text_direction == TextDirection::Ltr
    && !contains_rtl_or_bidi_controls(&params.text)
    && !params.text.contains('\r')
  {
    let style = params.text_style();
    if params.text.contains('\n') && params.wrap_mode != tg_service_text_layout::TextWrapMode::None
    {
      for (index, line) in params.text.split('\n').enumerate() {
        let row = y.saturating_add(i32::try_from(index).unwrap_or(i32::MAX));
        if row >= i32::from(buffer.height()) {
          break;
        }
        styled_text_to(buffer, x, row, line, style);
      }
    } else if !params.text.contains('\n') {
      styled_text_to(buffer, x, y, &params.text, style);
    } else {
      let lines = text_layout::layout_text_lines(params);
      draw_layout_lines_to(buffer, x, y, resolved_align, &lines);
    }
    return;
  }
  let lines = text_layout::layout_text_lines(params);
  draw_layout_lines_to(buffer, x, y, resolved_align, &lines);
}

fn styled_text_to(buffer: &mut CanvasBuffer, x: i32, y: i32, text: &str, style: TextStyle) {
  let Ok(row) = u16::try_from(y) else {
    return;
  };
  if row >= buffer.height() || text.is_empty() || x >= i32::from(buffer.width()) {
    return;
  }
  if text.is_ascii() && text.bytes().all(|byte| byte >= 0x20 && byte != 0x7f) {
    let bytes = text.as_bytes();
    let skip = if x < 0 { x.unsigned_abs() as usize } else { 0 };
    if skip < bytes.len() {
      buffer.write_ascii_span(x.max(0) as u16, row, &bytes[skip..], style);
    }
    return;
  }
  write_grapheme_run(
    buffer,
    x,
    row,
    grapheme_columns(text).map(|(grapheme, width)| (grapheme, width, style)),
  );
}

fn write_grapheme_run<'a>(
  buffer: &mut CanvasBuffer,
  mut cursor_x: i32,
  row: u16,
  items: impl Iterator<Item = (&'a str, usize, TextStyle)>,
) {
  let buffer_width = i32::from(buffer.width());
  for (text, width, style) in items {
    if cursor_x >= buffer_width {
      break;
    }
    if width == 0 {
      if let Ok(column) = u16::try_from(cursor_x)
        && column < buffer.width()
      {
        let style = resolve_background(style, buffer, column, row);
        buffer.set(column, row, CanvasCell::styled(text, style));
      }
      continue;
    }
    let columns = i32::try_from(width).unwrap_or(i32::MAX);
    let next = cursor_x.saturating_add(columns);
    if next <= 0 || cursor_x < 0 {
      cursor_x = next;
      continue;
    }
    if next > buffer_width {
      break;
    }
    let column = cursor_x as u16;
    let style = resolve_background(style, buffer, column, row);
    buffer.set(column, row, CanvasCell::styled(text, style));
    for offset in 1..width {
      buffer.set(
        column.saturating_add(offset as u16),
        row,
        CanvasCell::continuation(),
      );
    }
    cursor_x = next;
  }
}

fn draw_layout_lines_to(
  buffer: &mut CanvasBuffer,
  x: i32,
  y: i32,
  align: TextAlign,
  lines: &[LayoutLine],
) {
  let block_width =
    i32::try_from(lines.iter().map(|line| line.width).max().unwrap_or(0)).unwrap_or(i32::MAX);
  for (index, line) in lines.iter().enumerate() {
    let row = y.saturating_add(i32::try_from(index).unwrap_or(i32::MAX));
    let Ok(row) = u16::try_from(row) else {
      continue;
    };
    if row >= buffer.height() {
      break;
    }
    let line_width = i32::try_from(line.width).unwrap_or(i32::MAX);
    let offset = match align {
      TextAlign::Left | TextAlign::Start => 0,
      TextAlign::Center => block_width.saturating_sub(line_width) / 2,
      TextAlign::Right | TextAlign::End => block_width.saturating_sub(line_width),
    };
    write_grapheme_run(
      buffer,
      x.saturating_add(offset),
      row,
      line
        .items
        .iter()
        .map(|item| (item.text.as_str(), item.width, item.style)),
    );
  }
}

fn draw_filled_rect_buffer(
  buffer: &mut CanvasBuffer,
  x: i32,
  y: i32,
  width: u16,
  height: u16,
  fill_char: char,
  style: TextStyle,
) {
  if width == 0 || height == 0 {
    return;
  }
  let character = if char_width(fill_char) == 1 {
    fill_char
  } else {
    ' '
  };
  if character.is_ascii() {
    let left = x.max(0).min(i32::from(buffer.width())) as u16;
    let top = y.max(0).min(i32::from(buffer.height())) as u16;
    let right = x
      .saturating_add(i32::from(width))
      .max(0)
      .min(i32::from(buffer.width())) as u16;
    let bottom = y
      .saturating_add(i32::from(height))
      .max(0)
      .min(i32::from(buffer.height())) as u16;
    let mut encoded = [0; 4];
    let glyph = character.encode_utf8(&mut encoded);
    if let Some(byte) = glyph.as_bytes().first().copied() {
      let mut chunk = [0; 256];
      chunk.fill(byte);
      for row in top..bottom {
        let mut remaining = usize::from(right.saturating_sub(left));
        let mut column = left;
        while remaining > 0 {
          let count = remaining.min(chunk.len());
          buffer.write_ascii_span(column, row, &chunk[..count], style);
          column += count as u16;
          remaining -= count;
        }
      }
    }
    return;
  }
  let row_text: String = std::iter::repeat_n(character, usize::from(width)).collect();
  for row in 0..height {
    styled_text_to(
      buffer,
      x,
      y.saturating_add(i32::from(row)),
      &row_text,
      style,
    );
  }
}

#[allow(clippy::too_many_arguments)]
fn draw_border_rect_buffer(
  buffer: &mut CanvasBuffer,
  x: i32,
  y: i32,
  width: u16,
  height: u16,
  border_style: &BorderStyle,
  border_fg: Option<TextColor>,
  border_bg: Option<TextColor>,
  fill_bg: Option<TextColor>,
  border_attrs: Option<TextStyle>,
) {
  let Some(custom) = border_style.to_custom() else {
    return;
  };
  if width < 2 || height < 2 {
    return;
  }
  let fg = border_fg.as_ref();
  let bg = border_bg.as_ref();
  let attrs = border_attrs.as_ref();
  let positions = [
    (&custom.left_top, x, y),
    (&custom.right_top, x.saturating_add(i32::from(width - 1)), y),
    (
      &custom.left_bottom,
      x,
      y.saturating_add(i32::from(height - 1)),
    ),
    (
      &custom.right_bottom,
      x.saturating_add(i32::from(width - 1)),
      y.saturating_add(i32::from(height - 1)),
    ),
  ];
  for (character, px, py) in positions {
    draw_char_to_buffer(
      buffer,
      px,
      py,
      character.char.unwrap_or(' '),
      character.resolve(fg, bg, attrs),
    );
  }
  let mid_width = width.saturating_sub(2);
  let mid_height = height.saturating_sub(2);
  if mid_width > 0 {
    let top: String =
      std::iter::repeat_n(custom.top.char.unwrap_or(' '), usize::from(mid_width)).collect();
    let bottom: String =
      std::iter::repeat_n(custom.bottom.char.unwrap_or(' '), usize::from(mid_width)).collect();
    styled_text_to(buffer, x + 1, y, &top, custom.top.resolve(fg, bg, attrs));
    styled_text_to(
      buffer,
      x + 1,
      y + i32::from(height - 1),
      &bottom,
      custom.bottom.resolve(fg, bg, attrs),
    );
  }
  if let Some(background) = fill_bg
    && mid_width > 0
    && mid_height > 0
  {
    draw_filled_rect_buffer(
      buffer,
      x + 1,
      y + 1,
      mid_width,
      mid_height,
      ' ',
      TextStyle {
        background: Some(background),
        ..Default::default()
      },
    );
  }
  for row in 1..=mid_height {
    let py = y + i32::from(row);
    draw_char_to_buffer(
      buffer,
      x,
      py,
      custom.left.char.unwrap_or(' '),
      custom.left.resolve(fg, bg, attrs),
    );
    draw_char_to_buffer(
      buffer,
      x + i32::from(width - 1),
      py,
      custom.right.char.unwrap_or(' '),
      custom.right.resolve(fg, bg, attrs),
    );
  }
}

fn draw_char_to_buffer(
  buffer: &mut CanvasBuffer,
  x: i32,
  y: i32,
  character: char,
  style: TextStyle,
) {
  let mut encoded = [0; 4];
  styled_text_to(buffer, x, y, character.encode_utf8(&mut encoded), style);
}

fn erase_rect_to_buffer(buffer: &mut CanvasBuffer, x: i32, y: i32, width: u16, height: u16) {
  let left = x.max(0).min(i32::from(buffer.width()));
  let top = y.max(0).min(i32::from(buffer.height()));
  let right = x
    .saturating_add(i32::from(width))
    .max(0)
    .min(i32::from(buffer.width()));
  let bottom = y
    .saturating_add(i32::from(height))
    .max(0)
    .min(i32::from(buffer.height()));
  for row in top..bottom {
    for column in left..right {
      buffer.erase(column as u16, row as u16);
    }
  }
}

fn resolve_background(mut style: TextStyle, buffer: &CanvasBuffer, x: u16, y: u16) -> TextStyle {
  if matches!(style.background, Some(TextColor::Transparent))
    && buffer.is_written(x, y)
    && let Some(existing) = buffer.get(x, y)
  {
    style.background = existing.style.background;
  }
  style
}

#[cfg(test)]
mod tests {
  use super::*;
  use tg_core_style::TerminalColor;
  use tg_service_layer::{LayerBand, LayerGroupId};

  fn layers() -> (LayerService, LayerId) {
    let mut layers = LayerService::new();
    layers.resize_physical(12, 6);
    let layer = layers.ensure_primary_layer(
      LayerGroupId::DEFAULT_SESSION,
      LayerBand::Session,
      0,
      true,
      None,
    );
    (layers, layer)
  }

  #[test]
  fn text_modes_wide_graphemes_and_transparent_backgrounds_are_preserved() {
    let (mut layers, layer) = layers();
    let mut auto = DrawTextParams::new(0, 0, "f%<bold>A");
    let mut render = RenderService::new();
    assert!(render.draw_text(&mut layers, layer, &auto));
    assert_eq!(layers.layer_cell(layer, 0, 0).unwrap().text, "A");
    assert!(layers.layer_cell(layer, 0, 0).unwrap().style.bold);

    auto.y = 1;
    auto.text_mode = TextMode::Plain;
    assert!(render.draw_text(&mut layers, layer, &auto));
    assert_eq!(layers.layer_cell(layer, 0, 1).unwrap().text, "f");
    assert_eq!(layers.layer_cell(layer, 1, 1).unwrap().text, "%");
    assert_eq!(layers.layer_cell(layer, 2, 1).unwrap().text, "<");

    let mut rich = DrawTextParams::new(0, 2, "<bold>R");
    rich.text_mode = TextMode::Rich;
    assert!(render.draw_text(&mut layers, layer, &rich));
    assert_eq!(layers.layer_cell(layer, 0, 2).unwrap().text, "R");
    assert!(layers.layer_cell(layer, 0, 2).unwrap().style.bold);

    assert!(render.draw_styled_text(&mut layers, layer, 5, 3, "界Z", TextStyle::default()));
    assert_eq!(layers.layer_cell(layer, 5, 3).unwrap().text, "界");
    assert!(layers.layer_cell(layer, 6, 3).unwrap().is_continuation());
    assert_eq!(layers.layer_cell(layer, 7, 3).unwrap().text, "Z");

    let background = TextColor::Terminal(TerminalColor::Blue);
    assert!(layers.set_cell(
      layer,
      9,
      3,
      CanvasCell::styled(
        "x",
        TextStyle {
          background: Some(background),
          ..Default::default()
        },
      ),
    ));
    assert!(render.draw_styled_text(
      &mut layers,
      layer,
      9,
      3,
      "y",
      TextStyle {
        background: Some(TextColor::Transparent),
        ..Default::default()
      },
    ));
    assert_eq!(
      layers.layer_cell(layer, 9, 3).unwrap().style.background,
      Some(background)
    );

    let mut clipped = LayerService::new();
    clipped.resize_physical(12, 6);
    let clipped_layer = clipped.ensure_primary_layer(
      LayerGroupId::DEFAULT_SESSION,
      LayerBand::Session,
      0,
      true,
      None,
    );
    assert!(render.draw_styled_text(
      &mut clipped,
      clipped_layer,
      -1,
      4,
      "界Z",
      TextStyle::default()
    ));
    assert_eq!(clipped.layer_cell(clipped_layer, 0, 4).unwrap().text, " ");
    assert_eq!(clipped.layer_cell(clipped_layer, 1, 4).unwrap().text, "Z");
  }

  #[test]
  fn shapes_and_standalone_buffer_methods_cover_the_same_primitives() {
    let mut render = RenderService::new();
    let mut buffer = CanvasBuffer::new(10, 5);
    assert!(
      render.draw_filled_rect_to_buffer(&mut buffer, 0, 0, 10, 5, '#', TextStyle::default(),)
    );
    assert!(render.draw_border_rect_to_buffer(
      &mut buffer,
      1,
      1,
      5,
      3,
      &BorderStyle::Line,
      None,
      None,
      None,
      None,
    ));
    assert!(render.erase_rect_to_buffer(&mut buffer, 2, 2, 1, 1));
    assert_eq!(buffer.get(1, 1).unwrap().text, "┌");
    assert_eq!(buffer.get(2, 2).unwrap().text, " ");
    assert_eq!(buffer.get(8, 4).unwrap().text, "#");

    let mut params = DrawTextParams::new(0, 0, "T");
    params.text_mode = TextMode::Plain;
    assert!(render.draw_text_to_buffer(&mut buffer, &params));
    assert!(render.draw_styled_text_to_buffer(&mut buffer, 1, 0, "S", TextStyle::default()));
    let lines = text_layout::layout_text_lines(&DrawTextParams::new(2, 0, "L"));
    assert!(render.draw_layout_lines_to_buffer(&mut buffer, 2, 0, TextAlign::Left, &lines));
    assert_eq!(buffer.get(0, 0).unwrap().text, "T");
    assert_eq!(buffer.get(1, 0).unwrap().text, "S");
    assert_eq!(buffer.get(2, 0).unwrap().text, "L");
  }

  #[test]
  fn invisible_layers_reject_rendering() {
    let mut layers = LayerService::new();
    layers.resize_physical(12, 6);
    let layer = layers.ensure_primary_layer(
      LayerGroupId::DEFAULT_SESSION,
      LayerBand::Session,
      0,
      true,
      None,
    );
    let mut render = RenderService::new();
    assert!(render.draw_styled_text(&mut layers, layer, 2, 1, "A", TextStyle::default()));
    assert_eq!(layers.layer_cell(layer, 2, 1).unwrap().text, "A");
    layers.set_layer_visible(layer, false);
    assert!(!render.draw_styled_text(&mut layers, layer, 2, 1, "B", TextStyle::default()));
  }

  #[test]
  fn logical_alignment_and_rtl_text_resolve_cells_by_direction() {
    let (mut layers, layer) = layers();
    let mut render = RenderService::new();

    let ltr_start = DrawTextParams {
      x: 1,
      y: 0,
      text: "ABCD\nX".into(),
      line_align: TextAlign::Start,
      text_direction: TextDirection::Ltr,
      ..Default::default()
    };
    assert!(render.draw_text(&mut layers, layer, &ltr_start));
    assert_eq!(layers.layer_cell(layer, 1, 1).unwrap().text, "X");
    assert_eq!(layers.layer_cell(layer, 4, 1).unwrap().text, " ");

    let rtl_start = DrawTextParams {
      x: 1,
      y: 2,
      text: "ABCD\nX".into(),
      line_align: TextAlign::Start,
      text_direction: TextDirection::Rtl,
      ..Default::default()
    };
    assert!(render.draw_text(&mut layers, layer, &rtl_start));
    assert_eq!(layers.layer_cell(layer, 1, 3).unwrap().text, " ");
    assert_eq!(layers.layer_cell(layer, 4, 3).unwrap().text, "X");

    let rtl_word = DrawTextParams {
      x: 6,
      y: 0,
      text: "مرحبا".into(),
      text_direction: TextDirection::Rtl,
      ..Default::default()
    };
    assert!(render.draw_text(&mut layers, layer, &rtl_word));
    let rendered: String = (6..11)
      .map(|col| layers.layer_cell(layer, col, 0).unwrap().text.as_str())
      .collect();
    assert_eq!(rendered, "ابحرم");

    let lines = text_layout::layout_text_lines(&DrawTextParams::new(0, 0, "ABCD\nY"));
    assert!(render.draw_layout_lines_with_direction(
      &mut layers,
      layer,
      6,
      2,
      TextAlign::End,
      TextDirection::Rtl,
      &lines,
    ));
    assert_eq!(layers.layer_cell(layer, 6, 3).unwrap().text, "Y");
    assert_eq!(layers.layer_cell(layer, 9, 3).unwrap().text, " ");

    let mut buffer = CanvasBuffer::new(10, 4);
    assert!(render.draw_layout_lines_to_buffer_with_direction(
      &mut buffer,
      2,
      0,
      TextAlign::End,
      TextDirection::Ltr,
      &lines,
    ));
    assert_eq!(buffer.get(5, 1).unwrap().text, "Y");
    assert_eq!(buffer.get(2, 1).unwrap().text, " ");

    assert!(render.draw_layout_lines_to_buffer_with_direction(
      &mut buffer,
      2,
      2,
      TextAlign::Start,
      TextDirection::Rtl,
      &lines,
    ));
    assert_eq!(buffer.get(5, 3).unwrap().text, "Y");
    assert_eq!(buffer.get(2, 3).unwrap().text, " ");
  }
}
