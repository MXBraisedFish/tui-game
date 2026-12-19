//! Unified drawing primitives targeting [`tg_service_canvas::LayerId`].

use tg_core_style::{RichTextSegment, TextColor, TextStyle};
use tg_core_unicode::char_width;
use tg_service_canvas::{CanvasService, LayerId};
use tg_service_text_layout::{DrawTextParams, LayoutLine, TextAlign};

use super::BorderStyle;

/// Stateless drawing primitive entry point operating on any unified [`LayerId`].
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
    canvas: &mut CanvasService,
    layer: LayerId,
    params: &DrawTextParams,
  ) -> bool {
    canvas.draw_text(layer, params)
  }

  /// Draw text into `layer` at explicit signed layer-logical coordinates `(x, y)`.
  ///
  /// # Arguments
  ///
  /// * `canvas` - The layer canvas service.
  /// * `layer` - The target layer slice.
  /// * `x` - The signed horizontal coordinate in layer-local cells.
  /// * `y` - The signed vertical coordinate in layer-local cells.
  /// * `params` - The text layout and styling parameters.
  pub fn draw_text_at(
    &mut self,
    canvas: &mut CanvasService,
    layer: LayerId,
    x: i32,
    y: i32,
    params: &DrawTextParams,
  ) -> bool {
    canvas.draw_text_at(layer, x, y, params)
  }

  /// Draw host-formatted text into `layer`, promoting parameterized `Auto` text to rich text.
  pub fn draw_formatted_text(
    &mut self,
    canvas: &mut CanvasService,
    layer: LayerId,
    params: &DrawTextParams,
  ) -> bool {
    let formatted = params.host_formatted();
    canvas.draw_text(layer, formatted.as_ref())
  }

  /// Draw host-formatted text into `layer` at explicit signed layer-logical coordinates.
  ///
  /// # Arguments
  ///
  /// * `canvas` - The layer canvas service.
  /// * `layer` - The target layer slice.
  /// * `x` - The signed horizontal coordinate in layer-local cells.
  /// * `y` - The signed vertical coordinate in layer-local cells.
  /// * `params` - The text layout and styling parameters.
  pub fn draw_formatted_text_at(
    &mut self,
    canvas: &mut CanvasService,
    layer: LayerId,
    x: i32,
    y: i32,
    params: &DrawTextParams,
  ) -> bool {
    let formatted = params.host_formatted();
    canvas.draw_text_at(layer, x, y, formatted.as_ref())
  }

  /// Draw a single-line pre-styled text run into `layer` without re-parsing rich-text markup.
  ///
  /// # Arguments
  ///
  /// * `canvas` - The layer canvas service.
  /// * `layer` - The target layer slice.
  /// * `x` - The signed horizontal coordinate in layer-local cells.
  /// * `y` - The signed vertical coordinate in layer-local cells.
  /// * `text` - The literal text run.
  /// * `style` - The cell style applied to every character in the run.
  pub fn draw_styled_text(
    &mut self,
    canvas: &mut CanvasService,
    layer: LayerId,
    x: i32,
    y: i32,
    text: &str,
    style: TextStyle,
  ) -> bool {
    canvas.draw_styled_text(layer, x, y, text, style)
  }

  /// Draw pre-parsed rich-text segments into `layer` at explicit signed layer-logical coordinates.
  ///
  /// # Arguments
  ///
  /// * `canvas` - The layer canvas service.
  /// * `layer` - The target layer slice.
  /// * `x` - The signed horizontal coordinate in layer-local cells.
  /// * `y` - The signed vertical coordinate in layer-local cells.
  /// * `segments` - The styled text segments to lay out and draw.
  /// * `params` - The layout, alignment, and clipping parameters.
  pub fn draw_rich_text_segments_at(
    &mut self,
    canvas: &mut CanvasService,
    layer: LayerId,
    x: i32,
    y: i32,
    segments: &[RichTextSegment],
    params: &DrawTextParams,
  ) -> bool {
    canvas.draw_rich_text_segments_at(layer, x, y, segments, params)
  }

  /// Draw pre-laid-out [`LayoutLine`] slices into `layer` at signed layer-logical coordinates.
  ///
  /// # Arguments
  ///
  /// * `canvas` - The layer canvas service.
  /// * `layer` - The target layer slice.
  /// * `x` - The signed horizontal coordinate in layer-local cells.
  /// * `y` - The signed vertical coordinate in layer-local cells.
  /// * `align` - Horizontal alignment applied across the lines.
  /// * `lines` - The pre-measured styled lines to draw.
  pub fn draw_layout_lines(
    &mut self,
    canvas: &mut CanvasService,
    layer: LayerId,
    x: i32,
    y: i32,
    align: TextAlign,
    lines: &[LayoutLine],
  ) -> bool {
    canvas.draw_layout_lines(layer, x, y, align, lines)
  }

  /// Draw a filled rectangle into `layer` using a full [`TextStyle`] and single-cell fill char.
  ///
  /// # Arguments
  ///
  /// * `canvas` - The layer canvas service.
  /// * `layer` - The target layer slice.
  /// * `x` - The signed horizontal origin.
  /// * `y` - The signed vertical origin.
  /// * `width` - Rectangle width in terminal columns.
  /// * `height` - Rectangle height in terminal rows.
  /// * `fill_char` - Single-cell fill character (invalid-width characters fall back to `' '`).
  /// * `style` - Cell style applied to every filled cell.
  #[allow(clippy::too_many_arguments)]
  pub fn draw_filled_rect_styled(
    &mut self,
    canvas: &mut CanvasService,
    layer: LayerId,
    x: impl Into<i32>,
    y: impl Into<i32>,
    width: u16,
    height: u16,
    fill_char: char,
    style: TextStyle,
  ) -> bool {
    if width == 0 || height == 0 {
      return canvas.layer(layer).is_some_and(|l| l.spec.visible);
    }
    let ch = if char_width(fill_char) == 1 {
      fill_char
    } else {
      ' '
    };
    let x = x.into();
    let y = y.into();
    if ch == ' ' || ch.is_ascii_graphic() {
      return canvas.fill_ascii_rect(layer, (x, y), (width, height), ch, style);
    }
    let row_text: String = std::iter::repeat_n(ch, usize::from(width)).collect();
    let mut ok = true;
    for row in 0..height {
      ok &= canvas.draw_styled_text(layer, x, y.saturating_add(i32::from(row)), &row_text, style);
    }
    ok
  }

  /// Draw a filled rectangle into `layer` at signed layer-logical coordinates.
  ///
  /// # Arguments
  ///
  /// * `canvas` - The layer canvas service.
  /// * `layer` - The target layer slice.
  /// * `x` - The signed horizontal origin.
  /// * `y` - The signed vertical origin.
  /// * `width` - Rectangle width in terminal columns.
  /// * `height` - Rectangle height in terminal rows.
  /// * `fill_char` - Optional single-cell fill character (defaults to space).
  /// * `fill_fg` - Optional foreground color.
  /// * `fill_bg` - Optional background color.
  #[allow(clippy::too_many_arguments)]
  pub fn draw_filled_rect(
    &mut self,
    canvas: &mut CanvasService,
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
      .and_then(|value| value.chars().next())
      .filter(|&c| char_width(c) == 1)
      .unwrap_or(' ');
    self.draw_filled_rect_styled(
      canvas,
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

  /// Draw a rectangular border (and optional interior background fill) into `layer`.
  ///
  /// # Arguments
  ///
  /// * `canvas` - The layer canvas service.
  /// * `layer` - The target layer slice.
  /// * `x` - Signed horizontal origin.
  /// * `y` - Signed vertical origin.
  /// * `width` - Total border width in terminal columns (must be at least 2).
  /// * `height` - Total border height in terminal rows (must be at least 2).
  /// * `border_style` - Preset or custom border glyph definition.
  /// * `border_fg` - Optional border foreground color.
  /// * `border_bg` - Optional border background color.
  /// * `fill_bg` - Optional interior fill background color.
  /// * `border_attrs` - Optional extra border text attributes.
  #[allow(clippy::too_many_arguments)]
  pub fn draw_border_rect(
    &mut self,
    canvas: &mut CanvasService,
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
    if !canvas.layer(layer).is_some_and(|l| l.spec.visible) {
      return false;
    }
    let Some(custom) = border_style.to_custom() else {
      return true;
    };
    if width < 2 || height < 2 {
      return true;
    }

    let x = x.into();
    let y = y.into();
    let mid_w = width.saturating_sub(2);
    let mid_h = height.saturating_sub(2);
    let fg_ref = border_fg.as_ref();
    let bg_ref = border_bg.as_ref();
    let attrs_ref = border_attrs.as_ref();

    let lt_s = custom.left_top.resolve(fg_ref, bg_ref, attrs_ref);
    let t_s = custom.top.resolve(fg_ref, bg_ref, attrs_ref);
    let rt_s = custom.right_top.resolve(fg_ref, bg_ref, attrs_ref);
    let r_s = custom.right.resolve(fg_ref, bg_ref, attrs_ref);
    let rb_s = custom.right_bottom.resolve(fg_ref, bg_ref, attrs_ref);
    let b_s = custom.bottom.resolve(fg_ref, bg_ref, attrs_ref);
    let lb_s = custom.left_bottom.resolve(fg_ref, bg_ref, attrs_ref);
    let l_s = custom.left.resolve(fg_ref, bg_ref, attrs_ref);

    let lt_ch = custom.left_top.char.unwrap_or(' ');
    let t_ch = custom.top.char.unwrap_or(' ');
    let rt_ch = custom.right_top.char.unwrap_or(' ');
    let r_ch = custom.right.char.unwrap_or(' ');
    let rb_ch = custom.right_bottom.char.unwrap_or(' ');
    let b_ch = custom.bottom.char.unwrap_or(' ');
    let lb_ch = custom.left_bottom.char.unwrap_or(' ');
    let l_ch = custom.left.char.unwrap_or(' ');

    draw_char(canvas, layer, x, y, lt_ch, lt_s);
    if mid_w > 0 {
      let top_span: String = std::iter::repeat_n(t_ch, usize::from(mid_w)).collect();
      canvas.draw_styled_text(layer, x.saturating_add(1), y, &top_span, t_s);
    }
    draw_char(
      canvas,
      layer,
      x.saturating_add(i32::from(width - 1)),
      y,
      rt_ch,
      rt_s,
    );

    if let Some(bg) = fill_bg
      && mid_w > 0
      && mid_h > 0
    {
      canvas.fill_ascii_rect(
        layer,
        (x.saturating_add(1), y.saturating_add(1)),
        (mid_w, mid_h),
        ' ',
        TextStyle {
          background: Some(bg),
          ..Default::default()
        },
      );
    }
    for row in 1..=mid_h {
      let cy = y.saturating_add(i32::from(row));
      draw_char(canvas, layer, x, cy, l_ch, l_s);
      draw_char(
        canvas,
        layer,
        x.saturating_add(i32::from(width - 1)),
        cy,
        r_ch,
        r_s,
      );
    }

    let bot_y = y.saturating_add(i32::from(height - 1));
    draw_char(canvas, layer, x, bot_y, lb_ch, lb_s);
    if mid_w > 0 {
      let bot_span: String = std::iter::repeat_n(b_ch, usize::from(mid_w)).collect();
      canvas.draw_styled_text(layer, x.saturating_add(1), bot_y, &bot_span, b_s);
    }
    draw_char(
      canvas,
      layer,
      x.saturating_add(i32::from(width - 1)),
      bot_y,
      rb_ch,
      rb_s,
    );
    true
  }

  /// Erase a rectangular region inside `layer`.
  pub fn erase_rect(
    &mut self,
    canvas: &mut CanvasService,
    layer: LayerId,
    x: i32,
    y: i32,
    width: u16,
    height: u16,
  ) -> bool {
    canvas.erase_rect(layer, x, y, width, height)
  }
}

fn draw_char(
  canvas: &mut CanvasService,
  layer: LayerId,
  x: i32,
  y: i32,
  ch: char,
  style: TextStyle,
) {
  let mut buf = [0u8; 4];
  let glyph = ch.encode_utf8(&mut buf);
  canvas.draw_styled_text(layer, x, y, glyph, style);
}
