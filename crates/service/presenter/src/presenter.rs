//! Terminal frame diffs and flushing of the currently composed frame.

use std::io::{self, Write};

use crossterm::{
  QueueableCommand,
  cursor::MoveTo,
  style::{Attribute, Color, ResetColor, SetAttribute, SetBackgroundColor, SetForegroundColor},
};
use once_cell::sync::Lazy;
use palette::{IntoColor, Lab, Srgb, color_difference::Ciede2000};

use tg_core_style::{ComposedCell, ComposedFrame, TerminalColor, TextColor, TextStyle};
use tg_service_terminal::TerminalService;

/// The frame presenter representation used by this module.
pub struct FramePresenter {
  previous: Option<ComposedFrame>,
  previous_cursor: Option<(u16, u16)>,
  force_full_redraw: bool,
  output_buffer: Vec<u8>,
}

impl Default for FramePresenter {
  fn default() -> Self {
    Self::new()
  }
}

impl FramePresenter {
  /// Create a frame presenter with its initial state.
  pub fn new() -> Self {
    Self {
      previous: None,
      previous_cursor: None,
      force_full_redraw: true,
      output_buffer: Vec::new(),
    }
  }

  /// Mark the current drawing state as needing presentation.
  pub fn request_render(&mut self) {
    self.force_full_redraw = true;
  }

  /// Write the composed frame's changed cells to the active terminal and flush the output.
  ///
  /// # Arguments
  ///
  /// * `frame` - The composed terminal-cell frame.
  /// * `terminal` - The terminal service that owns output and terminal mode.
  /// * `text_force_redraw` - The text force redraw.
  /// * `final_cursor` - The final cursor.
  ///
  /// # Errors
  ///
  /// Propagate terminal I/O errors from cursor movement, style changes, cell output, or flushing.
  pub fn present(
    &mut self,
    frame: &ComposedFrame,
    terminal: &mut TerminalService,
    text_force_redraw: bool,
    final_cursor: Option<(u16, u16)>,
  ) -> io::Result<()> {
    let truecolor = terminal.capabilities().truecolor;

    let Some(writer) = terminal.writer_mut() else {
      // Without a terminal writer, keep the latest composed frame cached while preserving
      // `force_full_redraw` so a later attached writer flushes the entire screen.
      self.previous = Some(frame.clone());
      return Ok(());
    };

    self.present_to_writer(
      frame,
      writer,
      text_force_redraw,
      final_cursor,
      truecolor,
      None,
    )
  }

  /// Write only the rows marked dirty in `dirty_rows` (or the entire frame when full redraw is
  /// required), skipping clean rows in O(1) while preserving cell-exact output equivalence.
  ///
  /// # Arguments
  ///
  /// * `frame` - The composed terminal-cell frame.
  /// * `dirty_rows` - Packed 64-row dirty bitmask produced by [`crate::FrameCompositor::dirty_rows`].
  /// * `terminal` - The terminal service that owns output and terminal mode.
  /// * `text_force_redraw` - Whether the caller requested a full redraw.
  /// * `final_cursor` - Optional terminal cursor position after flushing.
  ///
  /// # Errors
  ///
  /// Propagate terminal I/O errors from cursor movement, style changes, cell output, or flushing.
  pub fn present_with_dirty_rows(
    &mut self,
    frame: &ComposedFrame,
    dirty_rows: &[u64],
    terminal: &mut TerminalService,
    text_force_redraw: bool,
    final_cursor: Option<(u16, u16)>,
  ) -> io::Result<()> {
    let truecolor = terminal.capabilities().truecolor;

    let Some(writer) = terminal.writer_mut() else {
      self.previous = Some(frame.clone());
      return Ok(());
    };

    self.present_to_writer(
      frame,
      writer,
      text_force_redraw,
      final_cursor,
      truecolor,
      Some(dirty_rows),
    )
  }

  /// Restore a previously presented frame when presentation has been invalidated.
  ///
  /// # Arguments
  ///
  /// * `terminal` - The active terminal.
  /// * `force` - Whether the canvas requested a redraw.
  /// * `cursor` - The cursor from the last presentation, when focus permits it.
  ///
  /// # Errors
  ///
  /// Propagate terminal output errors.
  pub fn redraw_cached(
    &mut self,
    terminal: &mut TerminalService,
    force: bool,
    cursor: Option<(u16, u16)>,
  ) -> io::Result<()> {
    if (force || self.force_full_redraw)
      && let Some(frame) = self.previous.take()
    {
      let result = self.present(&frame, terminal, true, cursor);
      if self.previous.is_none() {
        self.previous = Some(frame);
      }
      result?;
    }
    Ok(())
  }

  /// Encode a frame relative to the last successful presentation and flush it to a writer.
  ///
  /// Request a full redraw when switching output destinations or color capabilities.
  ///
  /// # Arguments
  ///
  /// * `frame` - The composed terminal-cell frame.
  /// * `writer` - The destination for encoded terminal commands.
  /// * `text_force_redraw` - Whether to redraw every cell regardless of previous output.
  /// * `final_cursor` - Optional cursor position to restore after drawing.
  /// * `truecolor` - Whether the destination supports 24-bit colors.
  /// * `dirty_rows` - Optional packed mask from [`crate::FrameCompositor::dirty_rows`].
  ///   Include every changed row or pass `None` to compare all rows.
  ///
  /// # Errors
  ///
  /// Propagate encoding, write and flush errors. A failed write or flush forces a full redraw
  /// on the next presentation.
  pub fn present_to_writer(
    &mut self,
    frame: &ComposedFrame,
    writer: &mut impl Write,
    text_force_redraw: bool,
    final_cursor: Option<(u16, u16)>,
    truecolor: bool,
    dirty_rows: Option<&[u64]>,
  ) -> io::Result<()> {
    let full_redraw = self.force_full_redraw
      || text_force_redraw
      || self.previous.as_ref().is_none_or(|previous| {
        previous.width() != frame.width() || previous.height() != frame.height()
      });

    let mut output = std::mem::take(&mut self.output_buffer);
    output.clear();
    let encode_result = (|| {
      let active_style =
        self.present_cells(&mut output, frame, full_redraw, truecolor, dirty_rows)?;
      if active_style.is_some_and(|style| style != TextStyle::default()) {
        output.queue(ResetColor)?;
      }
      // Any cell write moves the terminal cursor, so re-anchor `final_cursor` for IME/cursor
      // placement while keeping 0-byte no-op frames untouched.
      if let Some((x, y)) = final_cursor
        && (full_redraw || !output.is_empty() || self.previous_cursor != final_cursor)
      {
        output.queue(MoveTo(x, y))?;
      }
      Ok::<(), io::Error>(())
    })();
    self.output_buffer = output;
    encode_result?;

    if self.output_buffer.is_empty() {
      self.previous = Some(frame.clone());
      self.previous_cursor = final_cursor;
      self.force_full_redraw = false;
      return Ok(());
    }

    if let Err(error) = writer.write_all(&self.output_buffer) {
      self.force_full_redraw = true;
      return Err(error);
    }
    if let Err(error) = writer.flush() {
      self.force_full_redraw = true;
      return Err(error);
    }

    self.previous = Some(frame.clone());
    self.previous_cursor = final_cursor;
    self.force_full_redraw = false;

    Ok(())
  }

  fn present_cells(
    &self,
    stdout: &mut Vec<u8>,
    frame: &ComposedFrame,
    full_redraw: bool,
    truecolor: bool,
    dirty_rows: Option<&[u64]>,
  ) -> io::Result<Option<TextStyle>> {
    let mut active_style: Option<TextStyle> = None;
    let mut cursor_pos: Option<(u16, u16)> = None;

    for y in 0..frame.height() {
      if !full_redraw {
        if let Some(mask) = dirty_rows {
          let idx = usize::from(y);
          let is_dirty = mask
            .get(idx >> 6)
            .is_some_and(|word| (*word & (1u64 << (idx & 63))) != 0);
          if !is_dirty {
            continue;
          }
        }
        if let Some(previous) = self.previous.as_ref()
          && previous.row(y) == frame.row(y)
        {
          continue;
        }
      }
      let mut run: Option<(u16, TextStyle)> = None;
      let mut x = 0u16;

      while x < frame.width() {
        let current = frame.get(x, y).unwrap_or(&ComposedCell::Empty);

        match current {
          ComposedCell::Text(current_cell) => {
            if current_cell.is_continuation() {
              // An orphaned continuation cannot advance the cursor; close any open run and force
              // an explicit MoveTo before emitting subsequent cells on this row.
              if let Some((start, style)) = run.take() {
                queue_text_run_delta(
                  stdout,
                  frame,
                  y,
                  start,
                  x,
                  &style,
                  truecolor,
                  &mut active_style,
                  &mut cursor_pos,
                )?;
              }
              cursor_pos = None;
              x += 1;
              continue;
            }

            let span = cell_span(frame, x, y);
            let changed = full_redraw
              || (0..span).any(|offset| {
                let col = x + offset;
                self.previous_cell(col, y) != frame.get(col, y).unwrap_or(&ComposedCell::Empty)
              });

            match run {
              None if changed => run = Some((x, current_cell.style)),
              Some((_, style)) if changed && style == current_cell.style => {}
              _ => {
                if let Some((start, style)) = run {
                  queue_text_run_delta(
                    stdout,
                    frame,
                    y,
                    start,
                    x,
                    &style,
                    truecolor,
                    &mut active_style,
                    &mut cursor_pos,
                  )?;
                }

                if changed {
                  run = Some((x, current_cell.style));
                } else {
                  run = None;
                }
              }
            }
            x += span;
          }
          ComposedCell::Empty => {
            if let Some((start, style)) = run {
              queue_text_run_delta(
                stdout,
                frame,
                y,
                start,
                x,
                &style,
                truecolor,
                &mut active_style,
                &mut cursor_pos,
              )?;
            }
            run = None;
            x += 1;
          }
        }
      }

      if let Some((start, style)) = run {
        queue_text_run_delta(
          stdout,
          frame,
          y,
          start,
          frame.width(),
          &style,
          truecolor,
          &mut active_style,
          &mut cursor_pos,
        )?;
      }
    }

    Ok(active_style)
  }

  fn previous_cell(&self, x: u16, y: u16) -> &ComposedCell {
    self
      .previous
      .as_ref()
      .and_then(|previous| previous.get(x, y))
      .unwrap_or(&ComposedCell::Empty)
  }
}

fn cell_span(frame: &ComposedFrame, x: u16, y: u16) -> u16 {
  let mut span = 1u16;
  while x.saturating_add(span) < frame.width()
    && matches!(
      frame.get(x + span, y),
      Some(ComposedCell::Text(cell)) if cell.is_continuation()
    )
  {
    span += 1;
  }
  span
}

#[allow(clippy::too_many_arguments)]
fn queue_text_run_delta(
  stdout: &mut Vec<u8>,
  frame: &ComposedFrame,
  y: u16,
  start: u16,
  end: u16,
  style: &TextStyle,
  truecolor: bool,
  active_style: &mut Option<TextStyle>,
  cursor_pos: &mut Option<(u16, u16)>,
) -> io::Result<()> {
  let mut has_any = false;
  for x in start..end {
    if let Some(ComposedCell::Text(cell)) = frame.get(x, y)
      && !cell.is_continuation()
      && !cell.text.is_empty()
    {
      has_any = true;
      break;
    }
  }
  if !has_any {
    return Ok(());
  }

  if *cursor_pos != Some((start, y)) {
    stdout.queue(MoveTo(start, y))?;
  }
  queue_style_delta(stdout, style, truecolor, active_style)?;
  for x in start..end {
    if let Some(ComposedCell::Text(cell)) = frame.get(x, y)
      && !cell.is_continuation()
    {
      if cell.text.is_empty() {
        stdout.push(b' ');
      } else {
        stdout.extend_from_slice(cell.text.as_bytes());
      }
    }
  }
  *cursor_pos = Some((end, y));

  Ok(())
}

#[cfg(test)]
fn queue_text_run(
  stdout: &mut Vec<u8>,
  frame: &ComposedFrame,
  y: u16,
  start: u16,
  end: u16,
  style: &TextStyle,
  truecolor: bool,
) -> io::Result<()> {
  let mut active = None;
  let mut cursor = None;
  queue_text_run_delta(
    stdout,
    frame,
    y,
    start,
    end,
    style,
    truecolor,
    &mut active,
    &mut cursor,
  )
}

fn terminal_color_to_crossterm(color: &TerminalColor) -> Color {
  match color {
    TerminalColor::Black => Color::Black,
    TerminalColor::Red => Color::DarkRed,
    TerminalColor::Green => Color::DarkGreen,
    TerminalColor::Yellow => Color::DarkYellow,
    TerminalColor::Blue => Color::DarkBlue,
    TerminalColor::Magenta => Color::DarkMagenta,
    TerminalColor::Cyan => Color::DarkCyan,
    TerminalColor::White => Color::White,
    TerminalColor::BrightBlack => Color::Grey,
    TerminalColor::BrightRed => Color::Red,
    TerminalColor::BrightGreen => Color::Green,
    TerminalColor::BrightYellow => Color::Yellow,
    TerminalColor::BrightBlue => Color::Blue,
    TerminalColor::BrightMagenta => Color::Magenta,
    TerminalColor::BrightCyan => Color::Cyan,
    TerminalColor::BrightWhite => Color::White,
  }
}

fn text_color_to_crossterm(color: &TextColor, truecolor: bool) -> Color {
  match color {
    TextColor::Terminal(color) => terminal_color_to_crossterm(color),
    TextColor::Rgb { r, g, b } => {
      if truecolor {
        Color::Rgb {
          r: *r,
          g: *g,
          b: *b,
        }
      } else {
        nearest_ansi256(*r, *g, *b)
      }
    }
    TextColor::ForceRgb { r, g, b } => Color::Rgb {
      r: *r,
      g: *g,
      b: *b,
    },

    TextColor::Transparent => Color::Reset,
  }
}

type LabPalette = Vec<(u8, Lab)>;

static LAB_PALETTE: Lazy<LabPalette> = Lazy::new(|| {
  let mut entries = Vec::with_capacity(240);

  for r_idx in 0u8..6 {
    for g_idx in 0u8..6 {
      for b_idx in 0u8..6 {
        let code = 16 + 36 * r_idx + 6 * g_idx + b_idx;
        let rgb = cube_level_to_rgb(r_idx, g_idx, b_idx);
        let lab = rgb_to_lab(rgb);
        entries.push((code, lab));
      }
    }
  }

  for gray in 0u8..24 {
    let code = 232 + gray;
    let v = gray * 10 + 8;
    let rgb = (v, v, v);
    let lab = rgb_to_lab(rgb);
    entries.push((code, lab));
  }

  entries
});

fn cube_level_to_rgb(r: u8, g: u8, b: u8) -> (u8, u8, u8) {
  fn level(l: u8) -> u8 {
    if l == 0 { 0 } else { l * 40 + 55 }
  }
  (level(r), level(g), level(b))
}

fn rgb_to_lab(rgb: (u8, u8, u8)) -> Lab {
  let linear = Srgb::new(
    rgb.0 as f32 / 255.0,
    rgb.1 as f32 / 255.0,
    rgb.2 as f32 / 255.0,
  );
  linear.into_color()
}

static ANSI256_LUT: Lazy<Box<[u8; 16 * 16 * 16]>> = Lazy::new(|| {
  let mut lut = vec![0u8; 16 * 16 * 16].into_boxed_slice();
  for r4 in 0u8..16 {
    let r = (r4 << 4) | r4;
    for g4 in 0u8..16 {
      let g = (g4 << 4) | g4;
      for b4 in 0u8..16 {
        let b = (b4 << 4) | b4;
        let target = rgb_to_lab((r, g, b));
        let best = LAB_PALETTE
          .iter()
          .min_by(|(_, a), (_, b)| {
            let da = target.difference(*a);
            let db = target.difference(*b);
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
          })
          .expect("LAB_PALETTE non-empty");
        let idx = ((r4 as usize) << 8) | ((g4 as usize) << 4) | (b4 as usize);
        lut[idx] = best.0;
      }
    }
  }
  lut.try_into().expect("exact 4096-byte LUT")
});

fn nearest_ansi256(r: u8, g: u8, b: u8) -> Color {
  let idx = (((r >> 4) as usize) << 8) | (((g >> 4) as usize) << 4) | ((b >> 4) as usize);
  Color::AnsiValue(ANSI256_LUT[idx])
}

#[inline]
fn style_attr_mask(style: &TextStyle) -> u8 {
  u8::from(style.reverse)
    | (u8::from(style.bold) << 1)
    | (u8::from(style.italic) << 2)
    | (u8::from(style.underline) << 3)
    | (u8::from(style.strike) << 4)
    | (u8::from(style.blink) << 5)
    | (u8::from(style.hidden) << 6)
    | (u8::from(style.dim) << 7)
}

#[inline]
fn effective_bg(style: &TextStyle) -> Option<TextColor> {
  match style.background {
    Some(TextColor::Transparent) => None,
    other => other,
  }
}

fn queue_style_delta(
  stdout: &mut impl Write,
  style: &TextStyle,
  truecolor: bool,
  active: &mut Option<TextStyle>,
) -> io::Result<()> {
  if active.as_ref() == Some(style) {
    return Ok(());
  }
  let target_mask = style_attr_mask(style);
  let target_fg = style.foreground;
  let target_bg = effective_bg(style);

  let needs_reset = match active {
    None => true,
    Some(prev) => {
      let prev_mask = style_attr_mask(prev);
      (prev_mask & !target_mask) != 0
        || (prev.foreground.is_some() && target_fg.is_none())
        || (effective_bg(prev).is_some() && target_bg.is_none())
    }
  };

  let (prev_mask, prev_fg, prev_bg) = if needs_reset {
    stdout.queue(SetAttribute(Attribute::Reset))?;
    (0u8, None, None)
  } else {
    let prev = active.as_ref().unwrap();
    (style_attr_mask(prev), prev.foreground, effective_bg(prev))
  };

  if target_fg != prev_fg
    && let Some(foreground) = target_fg
  {
    stdout.queue(SetForegroundColor(text_color_to_crossterm(
      &foreground,
      truecolor,
    )))?;
  }
  if target_bg != prev_bg
    && let Some(background) = target_bg
  {
    stdout.queue(SetBackgroundColor(text_color_to_crossterm(
      &background,
      truecolor,
    )))?;
  }

  let newly_enabled = target_mask & !prev_mask;
  if newly_enabled != 0 {
    const ATTRS: [Attribute; 8] = [
      Attribute::Reverse,
      Attribute::Bold,
      Attribute::Italic,
      Attribute::Underlined,
      Attribute::CrossedOut,
      Attribute::SlowBlink,
      Attribute::Hidden,
      Attribute::Dim,
    ];
    for (bit, attr) in ATTRS.iter().enumerate() {
      if (newly_enabled & (1 << bit)) != 0 {
        stdout.queue(SetAttribute(*attr))?;
      }
    }
  }

  *active = Some(*style);
  Ok(())
}

#[cfg(test)]
fn queue_style(stdout: &mut impl Write, style: &TextStyle, truecolor: bool) -> io::Result<()> {
  let mut active = None;
  queue_style_delta(stdout, style, truecolor, &mut active)
}

#[cfg(test)]
mod tests {
  use super::*;
  use tg_core_style::CanvasCell;

  #[derive(Default)]
  struct TrackingWriter {
    bytes: Vec<u8>,
    writes: usize,
    flushes: usize,
    fail_on_write: Option<usize>,
    fail_flush: bool,
  }

  impl Write for TrackingWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
      self.writes += 1;
      if self.fail_on_write == Some(self.writes) {
        return Err(io::Error::other("configured write failure"));
      }
      self.bytes.extend_from_slice(bytes);
      Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
      self.flushes += 1;
      if self.fail_flush {
        return Err(io::Error::other("configured flush failure"));
      }
      Ok(())
    }
  }

  #[derive(Default)]
  struct ShortWriter {
    bytes: Vec<u8>,
    write_limit: usize,
    writes: usize,
    flushes: usize,
    fail_on_write: Option<usize>,
  }

  impl Write for ShortWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
      self.writes += 1;
      if self.fail_on_write == Some(self.writes) {
        return Err(io::Error::other("configured short-write failure"));
      }
      let written = bytes.len().min(self.write_limit);
      self.bytes.extend_from_slice(&bytes[..written]);
      Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
      self.flushes += 1;
      Ok(())
    }
  }

  fn text_frame(text: &str) -> ComposedFrame {
    let mut frame = ComposedFrame::new(text.chars().count() as u16, 1);
    for (x, character) in text.chars().enumerate() {
      let grapheme = character.to_string();
      frame.set(
        x as u16,
        0,
        ComposedCell::Text(CanvasCell::styled(grapheme, TextStyle::default())),
      );
    }
    frame
  }

  #[test]
  fn previous_cell_returns_empty_for_missing_previous_frame() {
    let presenter = FramePresenter::new();

    assert_eq!(presenter.previous_cell(0, 0), &ComposedCell::Empty);
  }

  #[test]
  fn queue_text_run_writes_complete_graphemes() {
    let mut frame = ComposedFrame::new(3, 1);
    frame.set(
      0,
      0,
      ComposedCell::Text(CanvasCell::styled("e\u{301}", TextStyle::default())),
    );
    frame.set(
      1,
      0,
      ComposedCell::Text(CanvasCell::styled("👨‍👩", TextStyle::default())),
    );
    frame.set(2, 0, ComposedCell::Text(CanvasCell::continuation()));
    let mut output = Vec::new();

    queue_text_run(&mut output, &frame, 0, 0, 3, &TextStyle::default(), true).unwrap();

    let output = String::from_utf8(output).unwrap();
    assert!(output.ends_with("e\u{301}👨‍👩"));
  }

  #[test]
  fn present_to_writer_emits_expected_bytes_and_flushes_once() {
    let mut presenter = FramePresenter::new();
    let frame = text_frame("AB");
    let mut writer = TrackingWriter::default();

    presenter
      .present_to_writer(&frame, &mut writer, false, None, true, None)
      .unwrap();

    assert_eq!(writer.bytes, b"\x1b[1;1H\x1b[0mAB");
    assert_eq!(writer.writes, 1);
    assert_eq!(writer.flushes, 1);
    assert_eq!(presenter.previous.as_ref(), Some(&frame));
  }

  #[test]
  fn final_cursor_is_counted_and_written_after_the_frame_reset() {
    let mut presenter = FramePresenter::new();
    let frame = text_frame("AB");
    let mut writer = TrackingWriter::default();

    presenter
      .present_to_writer(&frame, &mut writer, false, Some((1, 0)), true, None)
      .unwrap();

    assert_eq!(writer.bytes, b"\x1b[1;1H\x1b[0mAB\x1b[1;2H");
    assert_eq!(writer.bytes.len(), 18);
    assert_eq!(writer.writes, 1);
    assert_eq!(writer.flushes, 1);
  }

  #[test]
  fn partial_redraw_reanchors_unchanged_final_cursor() {
    let mut presenter = FramePresenter::new();
    let mut frame = ComposedFrame::new(4, 2);
    for (x, ch) in "AB  ".chars().enumerate() {
      frame.set(
        x as u16,
        0,
        ComposedCell::Text(CanvasCell::styled(ch.to_string(), TextStyle::default())),
      );
    }
    for (x, ch) in "FPS1".chars().enumerate() {
      frame.set(
        x as u16,
        1,
        ComposedCell::Text(CanvasCell::styled(ch.to_string(), TextStyle::default())),
      );
    }

    let cursor = Some((2, 0));
    let mut first_writer = TrackingWriter::default();
    presenter
      .present_to_writer(&frame, &mut first_writer, false, cursor, true, None)
      .unwrap();
    assert!(first_writer.bytes.ends_with(b"\x1b[1;3H"));

    // Modify only row 1 (e.g., footer FPS update) while keeping `final_cursor` unchanged.
    frame.set(
      3,
      1,
      ComposedCell::Text(CanvasCell::styled("2", TextStyle::default())),
    );
    let dirty_row_1 = [1u64 << 1];
    let mut partial_writer = TrackingWriter::default();
    presenter
      .present_to_writer(
        &frame,
        &mut partial_writer,
        false,
        cursor,
        true,
        Some(&dirty_row_1),
      )
      .unwrap();
    assert!(!partial_writer.bytes.is_empty());
    assert!(partial_writer.bytes.ends_with(b"\x1b[1;3H"));

    // A subsequent identical frame with unchanged `final_cursor` must remain a 0-byte no-op.
    let mut noop_writer = TrackingWriter::default();
    presenter
      .present_to_writer(&frame, &mut noop_writer, false, cursor, true, Some(&[0u64]))
      .unwrap();
    assert!(noop_writer.bytes.is_empty());
    assert_eq!(noop_writer.writes, 0);
    assert_eq!(noop_writer.flushes, 0);
  }

  #[test]
  fn merged_frame_write_handles_short_writes() {
    let mut presenter = FramePresenter::new();
    let frame = text_frame("AB");
    let mut writer = ShortWriter {
      write_limit: 3,
      ..Default::default()
    };

    presenter
      .present_to_writer(&frame, &mut writer, false, Some((1, 0)), true, None)
      .unwrap();

    assert_eq!(writer.bytes, b"\x1b[1;1H\x1b[0mAB\x1b[1;2H");
    assert_eq!(writer.writes, writer.bytes.len().div_ceil(3));
    assert_eq!(writer.flushes, 1);
    assert_eq!(presenter.previous.as_ref(), Some(&frame));
  }

  #[test]
  fn partial_merged_write_failure_after_a_frame_forces_full_redraw() {
    let mut presenter = FramePresenter::new();
    let previous = text_frame("AB");
    let frame = text_frame("AC");
    presenter
      .present_to_writer(
        &previous,
        &mut TrackingWriter::default(),
        false,
        None,
        true,
        None,
      )
      .unwrap();
    let mut failing_writer = ShortWriter {
      write_limit: 3,
      fail_on_write: Some(3),
      ..Default::default()
    };

    assert!(
      presenter
        .present_to_writer(&frame, &mut failing_writer, false, Some((1, 0)), true, None)
        .is_err()
    );
    assert_eq!(failing_writer.bytes.len(), 6);
    assert_eq!(presenter.previous.as_ref(), Some(&previous));
    assert!(presenter.force_full_redraw);

    let mut retry_writer = TrackingWriter::default();
    presenter
      .present_to_writer(&frame, &mut retry_writer, false, Some((1, 0)), true, None)
      .unwrap();

    assert!(
      String::from_utf8(retry_writer.bytes)
        .unwrap()
        .contains("AC")
    );
    assert_eq!(presenter.previous.as_ref(), Some(&frame));
  }

  #[test]
  fn cursor_output_counts_cover_static_local_and_full_frames() {
    let first = text_frame("AB");
    let changed = text_frame("AC");
    let mut presenter = FramePresenter::new();
    presenter
      .present_to_writer(
        &first,
        &mut TrackingWriter::default(),
        false,
        None,
        true,
        None,
      )
      .unwrap();

    let mut static_writer = TrackingWriter::default();
    presenter
      .present_to_writer(&first, &mut static_writer, false, Some((1, 0)), true, None)
      .unwrap();

    let mut local_writer = TrackingWriter::default();
    presenter
      .present_to_writer(&changed, &mut local_writer, false, Some((1, 0)), true, None)
      .unwrap();

    let mut full_writer = TrackingWriter::default();
    presenter
      .present_to_writer(&changed, &mut full_writer, true, Some((1, 0)), true, None)
      .unwrap();

    assert_eq!(static_writer.bytes, b"\x1b[1;2H");
    // Writing 'C' at (1, 0) advances the terminal cursor to (2, 0), so `final_cursor` must be
    // re-anchored to (1, 0) after the local cell update.
    assert_eq!(local_writer.bytes, b"\x1b[1;2H\x1b[0mC\x1b[1;2H");
    assert_eq!(full_writer.bytes, b"\x1b[1;1H\x1b[0mAC\x1b[1;2H");
    assert_eq!(
      [
        static_writer.bytes.len(),
        local_writer.bytes.len(),
        full_writer.bytes.len(),
      ],
      [6, 17, 18]
    );
  }

  #[test]
  fn unchanged_frame_and_cursor_skip_write_and_flush() {
    let frame = text_frame("AB");
    let mut presenter = FramePresenter::new();
    presenter
      .present_to_writer(
        &frame,
        &mut TrackingWriter::default(),
        false,
        Some((1, 0)),
        true,
        None,
      )
      .unwrap();

    let mut writer = TrackingWriter::default();
    presenter
      .present_to_writer(&frame, &mut writer, false, Some((1, 0)), true, None)
      .unwrap();

    assert!(writer.bytes.is_empty());
    assert_eq!(writer.writes, 0);
    assert_eq!(writer.flushes, 0);
  }

  #[test]
  fn write_failure_does_not_mark_the_frame_as_presented() {
    let mut presenter = FramePresenter::new();
    let frame = text_frame("A");
    let mut failing_writer = TrackingWriter {
      fail_on_write: Some(1),
      ..TrackingWriter::default()
    };

    assert!(
      presenter
        .present_to_writer(&frame, &mut failing_writer, false, None, true, None)
        .is_err()
    );
    assert!(presenter.previous.is_none());
    assert!(presenter.force_full_redraw);

    let mut retry_writer = TrackingWriter::default();
    presenter
      .present_to_writer(&frame, &mut retry_writer, false, None, true, None)
      .unwrap();
    assert_eq!(presenter.previous.as_ref(), Some(&frame));
    assert!(
      String::from_utf8(retry_writer.bytes)
        .unwrap()
        .contains("\x1b[1;1H")
    );
  }

  #[test]
  fn flush_failure_keeps_previous_frame_and_forces_full_redraw() {
    let mut presenter = FramePresenter::new();
    let first = text_frame("A");
    let second = text_frame("B");
    presenter
      .present_to_writer(
        &first,
        &mut TrackingWriter::default(),
        false,
        None,
        true,
        None,
      )
      .unwrap();

    let mut failing_writer = TrackingWriter {
      fail_flush: true,
      ..TrackingWriter::default()
    };
    assert!(
      presenter
        .present_to_writer(&second, &mut failing_writer, false, None, true, None)
        .is_err()
    );
    assert_eq!(presenter.previous.as_ref(), Some(&first));
    assert!(presenter.force_full_redraw);

    let mut retry_writer = TrackingWriter::default();
    presenter
      .present_to_writer(&second, &mut retry_writer, false, None, true, None)
      .unwrap();
    assert_eq!(presenter.previous.as_ref(), Some(&second));
    assert!(String::from_utf8(retry_writer.bytes).unwrap().contains("B"));
    assert_eq!(retry_writer.writes, 1);
  }

  #[test]
  fn compositor_clear_changes_text_to_a_printed_blank_cell() {
    let mut first = ComposedFrame::new(1, 1);
    first.set(
      0,
      0,
      ComposedCell::Text(CanvasCell::styled("A", TextStyle::default())),
    );
    assert!(matches!(
      first.get(0, 0),
      Some(ComposedCell::Text(cell)) if cell.text == "A"
    ));

    let mut presenter = FramePresenter::new();
    presenter
      .present_to_writer(
        &first,
        &mut TrackingWriter::default(),
        false,
        None,
        true,
        None,
      )
      .unwrap();

    let mut cleared = ComposedFrame::new(1, 1);
    cleared.set(
      0,
      0,
      ComposedCell::Text(CanvasCell::styled(" ", TextStyle::default())),
    );
    assert!(matches!(
      cleared.get(0, 0),
      Some(ComposedCell::Text(cell)) if cell.text == " "
    ));
    let mut writer = TrackingWriter::default();
    presenter
      .present_to_writer(&cleared, &mut writer, false, None, true, None)
      .unwrap();

    assert_eq!(writer.bytes, b"\x1b[1;1H\x1b[0m ");
  }

  #[test]
  fn narrowing_a_wide_cell_overwrites_its_previous_continuation() {
    let mut wide = ComposedFrame::new(2, 1);
    wide.set(
      0,
      0,
      ComposedCell::Text(CanvasCell::styled("界", TextStyle::default())),
    );
    wide.set(1, 0, ComposedCell::Text(CanvasCell::continuation()));
    let narrow = text_frame("A ");
    let mut presenter = FramePresenter::new();
    presenter
      .present_to_writer(
        &wide,
        &mut TrackingWriter::default(),
        false,
        None,
        true,
        None,
      )
      .unwrap();
    let mut writer = TrackingWriter::default();

    presenter
      .present_to_writer(&narrow, &mut writer, false, None, true, None)
      .unwrap();

    assert!(String::from_utf8(writer.bytes).unwrap().ends_with("A "));
  }

  #[test]
  fn wide_cell_redraws_when_its_continuation_differs_from_previous_frame() {
    let mut previous = ComposedFrame::new(3, 1);
    previous.set(
      0,
      0,
      ComposedCell::Text(CanvasCell::styled("交", TextStyle::default())),
    );
    previous.set(
      1,
      0,
      ComposedCell::Text(CanvasCell::styled("╭", TextStyle::default())),
    );
    previous.set(
      2,
      0,
      ComposedCell::Text(CanvasCell::styled("2", TextStyle::default())),
    );

    let mut restored = ComposedFrame::new(3, 1);
    restored.set(
      0,
      0,
      ComposedCell::Text(CanvasCell::styled("交", TextStyle::default())),
    );
    restored.set(1, 0, ComposedCell::Text(CanvasCell::continuation()));
    restored.set(
      2,
      0,
      ComposedCell::Text(CanvasCell::styled("2", TextStyle::default())),
    );

    let mut presenter = FramePresenter::new();
    presenter
      .present_to_writer(
        &previous,
        &mut TrackingWriter::default(),
        false,
        None,
        true,
        None,
      )
      .unwrap();

    let mut writer = TrackingWriter::default();
    presenter
      .present_to_writer(&restored, &mut writer, false, None, true, None)
      .unwrap();
    let output = String::from_utf8(writer.bytes).unwrap();
    assert!(
      output.contains("\x1b[1;1H") && output.contains("交"),
      "wide glyph head must redraw when its continuation column changed: {output:?}"
    );
  }

  #[test]
  fn orphaned_continuation_forces_explicit_move_for_following_run() {
    let mut orphan_start = ComposedFrame::new(2, 1);
    orphan_start.set(0, 0, ComposedCell::Text(CanvasCell::continuation()));
    orphan_start.set(
      1,
      0,
      ComposedCell::Text(CanvasCell::styled("B", TextStyle::default())),
    );
    let mut presenter = FramePresenter::new();
    let mut writer = TrackingWriter::default();
    presenter
      .present_to_writer(&orphan_start, &mut writer, true, None, true, None)
      .unwrap();
    assert_eq!(
      String::from_utf8(writer.bytes).unwrap(),
      "\x1b[1;2H\x1b[0mB"
    );

    let mut orphan_after_empty = ComposedFrame::new(4, 1);
    orphan_after_empty.set(
      0,
      0,
      ComposedCell::Text(CanvasCell::styled("A", TextStyle::default())),
    );
    orphan_after_empty.set(1, 0, ComposedCell::Empty);
    orphan_after_empty.set(2, 0, ComposedCell::Text(CanvasCell::continuation()));
    orphan_after_empty.set(
      3,
      0,
      ComposedCell::Text(CanvasCell::styled("B", TextStyle::default())),
    );
    let mut writer2 = TrackingWriter::default();
    presenter
      .present_to_writer(&orphan_after_empty, &mut writer2, true, None, true, None)
      .unwrap();
    let output2 = String::from_utf8(writer2.bytes).unwrap();
    assert!(
      output2.contains("\x1b[1;1H") && output2.contains("\x1b[1;4H") && output2.ends_with('B'),
      "expected explicit cursor reposition past orphan continuation: {output2:?}"
    );
  }

  #[test]
  fn changing_styles_resets_attributes_before_the_next_run() {
    let mut frame = ComposedFrame::new(2, 1);
    frame.set(
      0,
      0,
      ComposedCell::Text(CanvasCell::styled(
        "A",
        TextStyle {
          bold: true,
          ..TextStyle::default()
        },
      )),
    );
    frame.set(
      1,
      0,
      ComposedCell::Text(CanvasCell::styled("B", TextStyle::default())),
    );
    let mut presenter = FramePresenter::new();
    let mut writer = TrackingWriter::default();

    presenter
      .present_to_writer(&frame, &mut writer, false, None, true, None)
      .unwrap();

    let output = String::from_utf8(writer.bytes).unwrap();
    assert!(output.contains("\x1b[1m"), "{output:?}");
    assert!(output.contains("\x1b[0mB"), "{output:?}");
  }

  #[test]
  fn resize_forces_equal_cells_to_be_redrawn_and_cursor_is_last() {
    let first = text_frame("B");
    let resized = text_frame("BC");
    let mut presenter = FramePresenter::new();
    presenter
      .present_to_writer(
        &first,
        &mut TrackingWriter::default(),
        false,
        None,
        true,
        None,
      )
      .unwrap();
    let mut writer = TrackingWriter::default();

    presenter
      .present_to_writer(&resized, &mut writer, false, Some((1, 0)), true, None)
      .unwrap();

    let output = String::from_utf8(writer.bytes).unwrap();
    assert!(output.contains("BC"));
    assert!(output.ends_with("\x1b[1;2H"));
  }

  #[test]
  fn dirty_rows_presentation_matches_full_diff_across_partial_overlay_wide_and_resize() {
    fn frame_with_rows(rows: &[&str], width: u16) -> ComposedFrame {
      let mut frame = ComposedFrame::new(width, rows.len() as u16);
      for y in 0..frame.height() {
        for x in 0..width {
          frame.set(
            x,
            y,
            ComposedCell::Text(CanvasCell::styled(" ", TextStyle::default())),
          );
        }
      }
      for (y, row) in rows.iter().enumerate() {
        let mut x = 0u16;
        for character in row.chars() {
          if x >= width {
            break;
          }
          if character == '界' && x + 1 < width {
            frame.set(
              x,
              y as u16,
              ComposedCell::Text(CanvasCell::styled("界", TextStyle::default())),
            );
            frame.set(
              x + 1,
              y as u16,
              ComposedCell::Text(CanvasCell::continuation()),
            );
            x += 2;
          } else {
            frame.set(
              x,
              y as u16,
              ComposedCell::Text(CanvasCell::styled(
                character.to_string(),
                TextStyle::default(),
              )),
            );
            x += 1;
          }
        }
      }
      frame
    }

    let initial = frame_with_rows(&["ROW0", "界X", "ROW2", "ROW3"], 8);
    let narrow = frame_with_rows(&["ROW0", "AB", "ROW2", "ROW3"], 8);
    let overlay = frame_with_rows(&["ROW0", "AB", "OVER", "ROW3"], 8);
    let resized = frame_with_rows(&["ROW0", "AB", "ROW2", "ROW3"], 10);
    let mut full_presenter = FramePresenter::new();
    let mut dirty_presenter = FramePresenter::new();

    let assert_equivalent = |frame: &ComposedFrame,
                             mask: &[u64],
                             full: &mut FramePresenter,
                             dirty: &mut FramePresenter,
                             force_redraw: bool| {
      let mut full_out = TrackingWriter::default();
      let mut dirty_out = TrackingWriter::default();
      full
        .present_to_writer(frame, &mut full_out, force_redraw, None, true, None)
        .unwrap();
      dirty
        .present_to_writer(frame, &mut dirty_out, force_redraw, None, true, Some(mask))
        .unwrap();
      assert_eq!(dirty_out.bytes, full_out.bytes);
    };

    assert_equivalent(
      &initial,
      &[u64::MAX],
      &mut full_presenter,
      &mut dirty_presenter,
      false,
    );
    assert_equivalent(
      &initial,
      &[0],
      &mut full_presenter,
      &mut dirty_presenter,
      false,
    );
    assert_equivalent(
      &narrow,
      &[1 << 1],
      &mut full_presenter,
      &mut dirty_presenter,
      false,
    );
    assert_equivalent(
      &overlay,
      &[1 << 2],
      &mut full_presenter,
      &mut dirty_presenter,
      false,
    );
    assert_equivalent(
      &narrow,
      &[1 << 2],
      &mut full_presenter,
      &mut dirty_presenter,
      false,
    );
    assert_equivalent(
      &narrow,
      &[0],
      &mut full_presenter,
      &mut dirty_presenter,
      true,
    );

    let mut full_out = TrackingWriter::default();
    let mut dirty_out = TrackingWriter::default();
    full_presenter
      .present_to_writer(&resized, &mut full_out, false, None, true, None)
      .unwrap();
    dirty_presenter
      .present_to_writer(&resized, &mut dirty_out, false, None, true, Some(&[0]))
      .unwrap();
    assert_eq!(dirty_out.bytes, full_out.bytes);
  }

  #[test]
  fn writerless_present_caches_frame_while_preserving_full_redraw_for_attached_writer() {
    let mut presenter = FramePresenter::new();
    let mut terminal = TerminalService::new();
    let frame = text_frame("HI");

    presenter
      .present(&frame, &mut terminal, false, None)
      .unwrap();
    assert_eq!(presenter.previous.as_ref(), Some(&frame));
    assert!(presenter.force_full_redraw);

    let mut writer = TrackingWriter::default();
    presenter
      .present_to_writer(&frame, &mut writer, false, None, true, None)
      .unwrap();
    assert_eq!(writer.bytes, b"\x1b[1;1H\x1b[0mHI");
    assert!(!presenter.force_full_redraw);
  }

  #[test]
  fn queue_style_emits_and_resets_reverse_attribute() {
    let mut output = Vec::new();
    queue_style(
      &mut output,
      &TextStyle {
        reverse: true,
        ..Default::default()
      },
      true,
    )
    .unwrap();
    let output = String::from_utf8(output).unwrap();

    assert!(output.contains("\x1b[0m"));
    assert!(output.contains("\x1b[7m"));
  }

  #[test]
  fn nearest_ansi256_maps_primary_colors() {
    assert!(matches!(nearest_ansi256(0, 0, 0), Color::AnsiValue(_)));
    assert!(matches!(
      nearest_ansi256(255, 255, 255),
      Color::AnsiValue(_)
    ));
    assert!(matches!(nearest_ansi256(255, 0, 0), Color::AnsiValue(_)));
    assert!(matches!(nearest_ansi256(0, 0, 255), Color::AnsiValue(_)));
  }

  #[test]
  fn nearest_ansi256_gray_vs_cube_is_consistent() {
    let gray128 = nearest_ansi256(128, 128, 128);
    assert!(matches!(gray128, Color::AnsiValue(_)));
  }

  #[test]
  fn text_color_to_crossterm_falls_back_to_256_when_truecolor_disabled() {
    let rgb = TextColor::Rgb { r: 255, g: 0, b: 0 };

    assert_eq!(
      text_color_to_crossterm(&rgb, true),
      Color::Rgb { r: 255, g: 0, b: 0 }
    );

    assert!(matches!(
      text_color_to_crossterm(&rgb, false),
      Color::AnsiValue(_)
    ));
  }

  #[test]
  fn forced_rgb_ignores_truecolor_capability_flag() {
    let rgb = TextColor::ForceRgb { r: 1, g: 2, b: 3 };

    assert_eq!(
      text_color_to_crossterm(&rgb, false),
      Color::Rgb { r: 1, g: 2, b: 3 }
    );
  }

  struct MeasuredWriter<'a, W> {
    inner: &'a mut W,
    bytes: u64,
    writes: u64,
    flushes: u64,
  }

  impl<'a, W> MeasuredWriter<'a, W> {
    fn new(inner: &'a mut W) -> Self {
      Self {
        inner,
        bytes: 0,
        writes: 0,
        flushes: 0,
      }
    }

    fn reset_counts(&mut self) {
      self.bytes = 0;
      self.writes = 0;
      self.flushes = 0;
    }
  }

  impl<W: Write> Write for MeasuredWriter<'_, W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
      self.writes += 1;
      let written = self.inner.write(bytes)?;
      self.bytes = self.bytes.saturating_add(written as u64);
      Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
      self.flushes += 1;
      self.inner.flush()
    }
  }

  #[derive(Clone, Copy)]
  enum BenchmarkMode {
    Static,
    Local,
    Full,
  }

  impl BenchmarkMode {
    fn label(self) -> &'static str {
      match self {
        Self::Static => "static",
        Self::Local => "local",
        Self::Full => "full",
      }
    }
  }

  fn benchmark_frame(width: u16, height: u16) -> ComposedFrame {
    const SAMPLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut frame = ComposedFrame::new(width, height);
    for y in 0..height {
      for x in 0..width {
        if y % 3 == 1 {
          if x.is_multiple_of(2) {
            frame.set(
              x,
              y,
              ComposedCell::Text(CanvasCell::styled("界", TextStyle::default())),
            );
            frame.set(x + 1, y, ComposedCell::Text(CanvasCell::continuation()));
          }
          continue;
        }
        let character = SAMPLE[(usize::from(x) + usize::from(y) * 7) % SAMPLE.len()] as char;
        let style = if y % 3 == 2 {
          TextStyle {
            bold: x.is_multiple_of(2),
            underline: x.is_multiple_of(3),
            reverse: x.is_multiple_of(5),
            ..TextStyle::default()
          }
        } else {
          TextStyle::default()
        };
        frame.set(
          x,
          y,
          ComposedCell::Text(CanvasCell::styled(character.to_string(), style)),
        );
      }
    }
    frame
  }

  fn percentile_microseconds(samples: &[u64], percentile: f64) -> f64 {
    if samples.is_empty() {
      return 0.0;
    }
    let mut ordered = samples.to_vec();
    ordered.sort_unstable();
    let index = ((ordered.len() - 1) as f64 * percentile).ceil() as usize;
    ordered[index.min(ordered.len() - 1)] as f64 / 1_000.0
  }

  #[cfg(windows)]
  fn process_cpu_time() -> Option<std::time::Duration> {
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
      low: u32,
      high: u32,
    }

    impl FileTime {
      fn ticks(&self) -> u64 {
        (u64::from(self.high) << 32) | u64::from(self.low)
      }
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
      fn GetCurrentProcess() -> *mut std::ffi::c_void;
      fn GetProcessTimes(
        process: *mut std::ffi::c_void,
        creation: *mut FileTime,
        exit: *mut FileTime,
        kernel: *mut FileTime,
        user: *mut FileTime,
      ) -> i32;
    }

    let mut creation = FileTime::default();
    let mut exit = FileTime::default();
    let mut kernel = FileTime::default();
    let mut user = FileTime::default();
    // SAFETY: The no-argument Win32 call returns the current process pseudo-handle without
    // transferring ownership.
    let process = unsafe { GetCurrentProcess() };
    // SAFETY: The current-process handle is valid, and all four pointers refer to distinct
    // writable repr(C) FILETIME values for the duration of the call.
    let succeeded =
      unsafe { GetProcessTimes(process, &mut creation, &mut exit, &mut kernel, &mut user) };
    if succeeded == 0 {
      return None;
    }
    Some(std::time::Duration::from_nanos(
      kernel
        .ticks()
        .saturating_add(user.ticks())
        .saturating_mul(100),
    ))
  }

  #[cfg(not(windows))]
  fn process_cpu_time() -> Option<std::time::Duration> {
    None
  }

  #[test]
  #[ignore = "requires an interactive terminal; runs the 30-second-per-mode B8.3 baseline"]
  fn terminal_presenter_performance_baseline() {
    use std::{fs, thread, time::Instant};

    let seconds_per_target = std::env::var("TG_B8_SECONDS_PER_TARGET")
      .ok()
      .and_then(|value| value.parse::<u64>().ok())
      .filter(|seconds| *seconds > 0)
      .unwrap_or(10);
    let report_path = std::env::var_os("TG_B8_REPORT")
      .map(std::path::PathBuf::from)
      .unwrap_or_else(|| std::env::temp_dir().join("tg_b8_presenter_baseline.csv"));
    if let Some(parent) = report_path
      .parent()
      .filter(|parent| !parent.as_os_str().is_empty())
    {
      fs::create_dir_all(parent).expect("benchmark report directory should be writable");
    }
    let (terminal_width, terminal_height) = crossterm::terminal::size().unwrap_or((0, 0));
    let mut terminal = TerminalService::new();
    terminal
      .enter()
      .expect("B8.3 requires a usable terminal attached to this process");
    let truecolor = terminal.capabilities().truecolor;
    let mut report = "terminal_width,terminal_height,frame_width,frame_height,mode,target_fps,frames,elapsed_ms,actual_fps,p50_us,p95_us,max_us,cpu_one_core_percent,bytes,writes,flushes\n".to_string();
    fs::write(&report_path, &report).expect("benchmark report should be writable");
    {
      let mut measured = MeasuredWriter::new(
        terminal
          .writer_mut()
          .expect("terminal writer is available after entering the terminal"),
      );

      for (width, height) in [(80u16, 24u16), (160, 50), (240, 80)] {
        for mode in [
          BenchmarkMode::Static,
          BenchmarkMode::Local,
          BenchmarkMode::Full,
        ] {
          let mut frame = benchmark_frame(width, height);
          let mut presenter = FramePresenter::new();
          presenter
            .present_to_writer(&frame, &mut measured, true, None, truecolor, None)
            .expect("initial benchmark frame should render");

          for target_fps in [30u64, 60, 120] {
            measured.reset_counts();
            let target_interval = std::time::Duration::from_nanos(1_000_000_000 / target_fps);
            let segment_duration = std::time::Duration::from_secs(seconds_per_target);
            let segment_start = Instant::now();
            let cpu_start = process_cpu_time();
            let mut frame_times = Vec::new();
            let mut frames = 0u64;

            while segment_start.elapsed() < segment_duration {
              if !matches!(mode, BenchmarkMode::Static) {
                let next = if frames.is_multiple_of(2) { "X" } else { "Y" };
                frame.set(
                  0,
                  0,
                  ComposedCell::Text(CanvasCell::styled(next, TextStyle::default())),
                );
              }
              let draw_start = Instant::now();
              presenter
                .present_to_writer(
                  &frame,
                  &mut measured,
                  matches!(mode, BenchmarkMode::Full),
                  None,
                  truecolor,
                  None,
                )
                .expect("benchmark frame should render");
              let draw_time = draw_start.elapsed();
              frame_times.push(draw_time.as_nanos().min(u64::MAX as u128) as u64);
              frames += 1;
              thread::sleep(target_interval.saturating_sub(draw_time));
            }

            let elapsed = segment_start.elapsed();
            let cpu_time = cpu_start
              .zip(process_cpu_time())
              .map(|(start, end)| end.saturating_sub(start));
            let mut ordered = frame_times;
            ordered.sort_unstable();
            let maximum_us = ordered.last().copied().unwrap_or_default() as f64 / 1_000.0;
            let p50_us = percentile_microseconds(&ordered, 0.50);
            let p95_us = percentile_microseconds(&ordered, 0.95);
            let actual_fps = frames as f64 / elapsed.as_secs_f64();
            let cpu_percent = cpu_time
              .map(|cpu| 100.0 * cpu.as_secs_f64() / elapsed.as_secs_f64())
              .map(|percent| format!("{percent:.2}"))
              .unwrap_or_default();
            report.push_str(&format!(
              "{terminal_width},{terminal_height},{width},{height},{},{target_fps},{frames},{},{actual_fps:.2},{p50_us:.2},{p95_us:.2},{maximum_us:.2},{cpu_percent},{},{},{}\n",
              mode.label(),
              elapsed.as_millis(),
              measured.bytes,
              measured.writes,
              measured.flushes,
            ));
            fs::write(&report_path, &report).expect("benchmark report should be writable");
          }
        }
      }
    }

    terminal.clear_all_and_home().unwrap();
    terminal.exit();
    fs::write(&report_path, &report).expect("benchmark report should be writable");
    println!(
      "B8.3 terminal baseline written to {}",
      report_path.display()
    );
    println!("{report}");
  }

  #[test]
  #[ignore = "requires an interactive terminal; measures static, local, and full frames with a final cursor move"]
  fn terminal_presenter_cursor_output_baseline() {
    use std::{fs, thread, time::Instant};

    let seconds_per_target = std::env::var("TG_B9_SECONDS_PER_TARGET")
      .ok()
      .and_then(|value| value.parse::<u64>().ok())
      .filter(|seconds| *seconds > 0)
      .unwrap_or(10);
    let report_path = std::env::var_os("TG_B9_REPORT")
      .map(std::path::PathBuf::from)
      .unwrap_or_else(|| std::env::temp_dir().join("tg_b9_cursor_baseline.csv"));
    if let Some(parent) = report_path
      .parent()
      .filter(|parent| !parent.as_os_str().is_empty())
    {
      fs::create_dir_all(parent).expect("benchmark report directory should be writable");
    }

    let (terminal_width, terminal_height) = crossterm::terminal::size().unwrap_or((0, 0));
    let mut terminal = TerminalService::new();
    terminal
      .enter()
      .expect("B9.2 requires a usable terminal attached to this process");
    let truecolor = terminal.capabilities().truecolor;
    let mut report = "terminal_width,terminal_height,frame_width,frame_height,mode,target_fps,frames,elapsed_ms,actual_fps,p50_us,p95_us,max_us,cpu_one_core_percent,bytes,writes,flushes\n".to_string();
    fs::write(&report_path, &report).expect("benchmark report should be writable");
    {
      let mut measured = MeasuredWriter::new(
        terminal
          .writer_mut()
          .expect("terminal writer is available after entering the terminal"),
      );
      let mut frame = benchmark_frame(80, 24);
      let mut presenter = FramePresenter::new();
      presenter
        .present_to_writer(&frame, &mut measured, true, Some((40, 12)), truecolor, None)
        .expect("initial cursor benchmark frame should render");

      for mode in [
        BenchmarkMode::Static,
        BenchmarkMode::Local,
        BenchmarkMode::Full,
      ] {
        for target_fps in [30u64, 60, 120] {
          measured.reset_counts();
          let target_interval = std::time::Duration::from_nanos(1_000_000_000 / target_fps);
          let segment_duration = std::time::Duration::from_secs(seconds_per_target);
          let segment_start = Instant::now();
          let cpu_start = process_cpu_time();
          let mut frame_times = Vec::new();
          let mut frames = 0u64;

          while segment_start.elapsed() < segment_duration {
            if !matches!(mode, BenchmarkMode::Static) {
              let next = if frames.is_multiple_of(2) { "X" } else { "Y" };
              frame.set(
                0,
                0,
                ComposedCell::Text(CanvasCell::styled(next, TextStyle::default())),
              );
            }
            let draw_start = Instant::now();
            presenter
              .present_to_writer(
                &frame,
                &mut measured,
                matches!(mode, BenchmarkMode::Full),
                Some((40, 12)),
                truecolor,
                None,
              )
              .expect("cursor benchmark frame should render");
            let draw_time = draw_start.elapsed();
            frame_times.push(draw_time.as_nanos().min(u64::MAX as u128) as u64);
            frames += 1;
            thread::sleep(target_interval.saturating_sub(draw_time));
          }

          let elapsed = segment_start.elapsed();
          let cpu_time = cpu_start
            .zip(process_cpu_time())
            .map(|(start, end)| end.saturating_sub(start));
          let mut ordered = frame_times;
          ordered.sort_unstable();
          let maximum_us = ordered.last().copied().unwrap_or_default() as f64 / 1_000.0;
          let p50_us = percentile_microseconds(&ordered, 0.50);
          let p95_us = percentile_microseconds(&ordered, 0.95);
          let actual_fps = frames as f64 / elapsed.as_secs_f64();
          let cpu_percent = cpu_time
            .map(|cpu| 100.0 * cpu.as_secs_f64() / elapsed.as_secs_f64())
            .map(|percent| format!("{percent:.2}"))
            .unwrap_or_default();
          report.push_str(&format!(
            "{terminal_width},{terminal_height},80,24,{},{target_fps},{frames},{},{actual_fps:.2},{p50_us:.2},{p95_us:.2},{maximum_us:.2},{cpu_percent},{},{},{}\n",
            mode.label(),
            elapsed.as_millis(),
            measured.bytes,
            measured.writes,
            measured.flushes,
          ));
          fs::write(&report_path, &report).expect("benchmark report should be writable");
        }
      }
    }

    terminal.clear_all_and_home().unwrap();
    terminal.exit();
    fs::write(&report_path, &report).expect("benchmark report should be writable");
    println!(
      "B9.2 terminal cursor baseline written to {}",
      report_path.display()
    );
    println!("{report}");
  }
}
