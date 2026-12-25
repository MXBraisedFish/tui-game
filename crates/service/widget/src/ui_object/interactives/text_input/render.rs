//! Render support for the widget service.

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use super::super::pointer::PointerHit;
use super::layout::VisualLayout;
use super::state::{HitSnapshot, TextInputState};
use super::types::{TextAlign, TextInputCursorShape, TextInputRenderParams, VerticalAlign};
use tg_core_style::TextStyle;
use tg_service_layer::{LayerId, LayerService};
use tg_service_render::RenderService;

#[derive(Clone, Copy)]
pub(super) struct LayerOrigin {
  pub layer: LayerId,
  pub origin: (i32, i32),
}

fn align_offset(align: TextAlign, container: u16, content: u16) -> u16 {
  let clamped = content.min(container);
  match align.resolve(tg_service_text_layout::TextDirection::Ltr) {
    TextAlign::Left | TextAlign::Start => 0,
    TextAlign::Center => (container - clamped) / 2,
    TextAlign::Right | TextAlign::End => container - clamped,
  }
}

/// Draw a single-line input with its scroll offset, selection, and visible cursor.
///
/// # Arguments
///
/// * `state` - The state.
/// * `active` - The active.
/// * `cursor_visible` - The cursor visible.
/// * `params` - The formatting or rendering parameters.
/// * `canvas` - The clipped canvas used for drawing.
/// * `surface` - The destination drawing surface and its clipping bounds.
/// * `order` - The order.
pub(super) fn render_single_line(
  state: &mut TextInputState,
  active: bool,
  cursor_visible: bool,
  params: &TextInputRenderParams,
  canvas: &mut LayerService,
  surface: LayerOrigin,
  order: u64,
) -> Option<(u16, u16)> {
  let y = match params.vertical_align {
    VerticalAlign::Top => params.rect.y,
    VerticalAlign::Center => params.rect.y + (params.rect.height - 1) / 2,
    VerticalAlign::Bottom => params.rect.y + params.rect.height - 1,
  };
  if state.buffer.text().is_empty() {
    draw_placeholder(canvas, surface, y, params);
  }
  let layout = VisualLayout::new(state.buffer.text(), usize::MAX / 2);
  let (_, cursor_x_full) = layout.position(state.buffer.cursor(), Some(0));
  let cursor_glyph = layout
    .glyphs
    .iter()
    .find(|glyph| glyph.start == state.buffer.cursor());
  let cursor_width = cursor_glyph.map(|glyph| glyph.width).unwrap_or_else(|| {
    cursor_marker(params)
      .map(UnicodeWidthStr::width)
      .unwrap_or(0)
  });
  let mut start = state.buffer.cursor();
  let mut used = cursor_width;
  for glyph in layout
    .glyphs
    .iter()
    .rev()
    .filter(|glyph| glyph.end <= state.buffer.cursor())
  {
    if used + glyph.width > params.rect.width as usize {
      break;
    }
    used += glyph.width;
    start = glyph.start;
  }
  used = layout
    .glyphs
    .iter()
    .filter(|glyph| glyph.end > start)
    .scan(0, |width, glyph| {
      *width += glyph.width;
      (*width <= params.rect.width as usize).then_some(glyph.width)
    })
    .sum::<usize>()
    + if cursor_glyph.is_none() {
      cursor_width
    } else {
      0
    };
  let offset_x = align_offset(
    params.text_align,
    params.rect.width,
    used.min(params.rect.width as usize) as u16,
  );
  let start_x = layout.position(start, Some(0)).1;
  let mut x = 0;
  let selection = active.then(|| state.buffer.selection()).flatten();
  for glyph in layout.glyphs.iter().filter(|glyph| glyph.end > start) {
    if x + glyph.width > params.rect.width as usize {
      break;
    }
    let at_cursor = active && glyph.start == state.buffer.cursor();
    let selected = selection
      .as_ref()
      .is_some_and(|range| range.start < glyph.end && glyph.start < range.end);
    let style = if (at_cursor && cursor_visible) || selected {
      reversed_text_style(params)
    } else {
      input_text_style(params)
    };
    draw_styled(
      canvas,
      surface,
      params.rect.x + offset_x + x as u16,
      y,
      &glyph.text,
      style,
    );
    x += glyph.width;
  }
  let cursor_x = cursor_x_full.saturating_sub(start_x);
  if active
    && cursor_glyph.is_none()
    && cursor_visible
    && let Some(marker) = cursor_marker(params)
  {
    draw_styled(
      canvas,
      surface,
      params.rect.x + offset_x + cursor_x as u16,
      y,
      marker,
      input_cursor_style(params),
    );
  }
  state.hit = Some(HitSnapshot {
    pointer: PointerHit {
      rect: params.rect,
      origin: (0, 0),
      surface_rank: 0,
      order,
    },
    content_origin: (i32::from(offset_x), i32::from(y)),
    width: params.rect.width as usize,
    text_align: params.text_align,
    max_line_width: params.rect.width,
    first_line: 0,
    single_start: start,
  });
  active.then_some((params.rect.x + offset_x + cursor_x as u16, y))
}

/// Draw a multi-line input with wrapped lines, selection, alignment, and visible cursor.
///
/// # Arguments
///
/// * `state` - The state.
/// * `active` - The active.
/// * `cursor_visible` - The cursor visible.
/// * `params` - The formatting or rendering parameters.
/// * `canvas` - The clipped canvas used for drawing.
/// * `surface` - The destination drawing surface and its clipping bounds.
/// * `order` - The order.
pub(super) fn render_multi_line(
  state: &mut TextInputState,
  active: bool,
  cursor_visible: bool,
  params: &TextInputRenderParams,
  canvas: &mut LayerService,
  surface: LayerOrigin,
  order: u64,
) -> Option<(u16, u16)> {
  let layout = VisualLayout::new(state.buffer.text(), params.rect.width as usize);
  let (mut cursor_line, mut cursor_x) = layout.position(state.buffer.cursor(), state.visual_line);
  let cursor_at_end = !layout
    .glyphs
    .iter()
    .any(|glyph| glyph.start == state.buffer.cursor());
  if active && cursor_at_end && cursor_x >= params.rect.width as usize {
    cursor_line += 1;
    cursor_x = 0;
  }
  let first_line = if active {
    cursor_line.saturating_sub(params.rect.height as usize - 1)
  } else {
    0
  };

  let mut line_widths: Vec<usize> = Vec::new();
  for glyph in &layout.glyphs {
    let line_end = glyph.x + glyph.width;
    while line_widths.len() <= glyph.line {
      line_widths.push(0);
    }
    if line_end > line_widths[glyph.line] {
      line_widths[glyph.line] = line_end;
    }
  }

  let max_line_width = line_widths.iter().copied().max().unwrap_or(0) as u16;
  let total_lines = layout
    .lines
    .len()
    .max(if active { cursor_line + 1 } else { 0 });
  let visible_lines =
    (total_lines.saturating_sub(first_line)).min(params.rect.height as usize) as u16;
  let offset_y = match params.vertical_align {
    VerticalAlign::Top => 0,
    VerticalAlign::Center => (params.rect.height - visible_lines) / 2,
    VerticalAlign::Bottom => params.rect.height - visible_lines,
  };
  if state.buffer.text().is_empty() {
    draw_placeholder(canvas, surface, offset_y, params);
  }
  let cursor_line_width = line_widths.get(cursor_line).copied().unwrap_or(0) as u16;
  let cursor_offset_x = align_offset(params.text_align, max_line_width, cursor_line_width).min(
    params
      .rect
      .width
      .saturating_sub((cursor_x + 1).min(u16::MAX as usize) as u16),
  );
  let selection = active.then(|| state.buffer.selection()).flatten();
  for glyph in layout
    .glyphs
    .iter()
    .filter(|glyph| (first_line..first_line + params.rect.height as usize).contains(&glyph.line))
  {
    let line_w = line_widths.get(glyph.line).copied().unwrap_or(0) as u16;
    let offset_x = align_offset(params.text_align, max_line_width, line_w);
    let at_cursor = active && glyph.start == state.buffer.cursor();
    let selected = selection
      .as_ref()
      .is_some_and(|range| range.start < glyph.end && glyph.start < range.end);
    let style = if (at_cursor && cursor_visible) || selected {
      reversed_text_style(params)
    } else {
      input_text_style(params)
    };
    draw_styled(
      canvas,
      surface,
      params.rect.x + offset_x + glyph.x as u16,
      params.rect.y + offset_y + (glyph.line - first_line) as u16,
      &glyph.text,
      style,
    );
  }
  if active
    && cursor_at_end
    && cursor_visible
    && let Some(marker) = cursor_marker(params)
  {
    draw_styled(
      canvas,
      surface,
      params.rect.x + cursor_offset_x + cursor_x as u16,
      params.rect.y + offset_y + (cursor_line - first_line) as u16,
      marker,
      input_cursor_style(params),
    );
  }
  state.hit = Some(HitSnapshot {
    pointer: PointerHit {
      rect: params.rect,
      origin: (0, 0),
      surface_rank: 0,
      order,
    },
    content_origin: (0, i32::from(offset_y)),
    width: params.rect.width as usize,
    text_align: params.text_align,
    max_line_width,
    first_line,
    single_start: 0,
  });
  active.then_some((
    params.rect.x + cursor_offset_x + cursor_x as u16,
    params.rect.y + offset_y + (cursor_line - first_line) as u16,
  ))
}

fn cursor_marker(params: &TextInputRenderParams) -> Option<&str> {
  if let Some(character) = &params.cursor_character {
    return Some(character);
  }
  match params.cursor_shape.unwrap_or_default() {
    TextInputCursorShape::Block => Some("█"),
    TextInputCursorShape::Underline => Some("_"),
    TextInputCursorShape::None => None,
    TextInputCursorShape::Line => Some("▏"),
  }
}

/// Fill the clipped input rectangle using its resolved background style.
///
/// # Arguments
///
/// * `canvas` - The clipped canvas used for drawing.
/// * `surface` - The destination drawing surface and its clipping bounds.
/// * `params` - The formatting or rendering parameters.
pub(super) fn fill_input_background(
  canvas: &mut LayerService,
  surface: LayerOrigin,
  params: &TextInputRenderParams,
) {
  RenderService::new().draw_filled_rect_styled(
    canvas,
    surface.layer,
    surface.origin.0.saturating_add(i32::from(params.rect.x)),
    surface.origin.1.saturating_add(i32::from(params.rect.y)),
    params.rect.width,
    params.rect.height,
    ' ',
    TextStyle {
      background: params.bg,
      ..Default::default()
    },
  );
}

fn input_text_style(params: &TextInputRenderParams) -> TextStyle {
  TextStyle {
    foreground: params.fg,
    background: params.bg,
    ..params.text_style
  }
}

fn input_placeholder_style(params: &TextInputRenderParams) -> TextStyle {
  TextStyle {
    foreground: params.placeholder_fg,
    background: params.bg,
    ..params.placeholder_style
  }
}

fn input_cursor_style(params: &TextInputRenderParams) -> TextStyle {
  TextStyle {
    background: params.bg,
    ..params.cursor_style
  }
}

fn reversed_text_style(params: &TextInputRenderParams) -> TextStyle {
  let mut style = input_text_style(params);
  style.reverse = !style.reverse;
  style
}

fn draw_prefix(
  canvas: &mut LayerService,
  surface: LayerOrigin,
  x: u16,
  y: u16,
  text: &str,
  width: u16,
  style: TextStyle,
) {
  let mut used = 0;
  let text: String = text
    .graphemes(true)
    .take_while(|grapheme| {
      let next = used + UnicodeWidthStr::width(*grapheme);
      if next > width as usize {
        false
      } else {
        used = next;
        true
      }
    })
    .collect();
  draw_styled(canvas, surface, x, y, &text, style);
}

fn draw_placeholder(
  canvas: &mut LayerService,
  surface: LayerOrigin,
  y: u16,
  params: &TextInputRenderParams,
) {
  let max_w = params.rect.width.saturating_sub(1) as usize;
  let placeholder_w = params.placeholder.graphemes(true).fold(0usize, |acc, g| {
    let w = UnicodeWidthStr::width(g);
    if acc + w > max_w { acc } else { acc + w }
  }) as u16;
  let offset = align_offset(params.text_align, params.rect.width, placeholder_w + 1);
  draw_prefix(
    canvas,
    surface,
    params.rect.x + offset + 1,
    y,
    &params.placeholder,
    params.rect.width.saturating_sub(offset + 1),
    input_placeholder_style(params),
  );
}

fn draw_styled(
  canvas: &mut LayerService,
  surface: LayerOrigin,
  x: u16,
  y: u16,
  text: &str,
  style: TextStyle,
) {
  RenderService::new().draw_styled_text(
    canvas,
    surface.layer,
    surface.origin.0.saturating_add(i32::from(x)),
    surface.origin.1.saturating_add(i32::from(y)),
    text,
    style,
  );
}
