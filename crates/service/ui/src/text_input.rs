//! Single-line and multi-line text input with grapheme-safe editing and selection.

use crate::{
  BorderStyle, DrawTextParams, EditCommand, EventEnvelope, HitAreaEvent, HitAreaId, HitAreaOptions,
  LayerId, MouseButton, Rect, TerminalColor, TextColor, TextInputEvent, TextMode, TextStyle,
  TextWrapMode, UiHost, UiRenderContext,
};
use std::ops::Range;
use tg_core_unicode::grapheme_columns;

/// How the field treats line breaks and Enter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextInputMode {
  /// Replace line breaks with spaces and submit on Enter.
  #[default]
  SingleLine,
  /// Preserve hard line breaks and insert a newline on Enter.
  MultiLine,
}

/// Initial contents and editing constraints.
///
/// # Fields
///
/// * `mode` - Line-break behavior.
/// * `initial_text` - Initial value and cancellation snapshot.
/// * `max_chars` - Optional grapheme limit, including newlines.
/// * `placeholder` - Hint for an empty field.
/// * `enabled` - Whether focus and editing are allowed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextInputOptions {
  /// Line-break behavior.
  pub mode: TextInputMode,
  /// Initial literal text.
  pub initial_text: String,
  /// Maximum number of extended grapheme clusters.
  pub max_chars: Option<usize>,
  /// Empty-field hint rendered with [`TextMode::Auto`].
  pub placeholder: String,
  /// Whether the field accepts input.
  pub enabled: bool,
}

impl Default for TextInputOptions {
  fn default() -> Self {
    Self {
      mode: TextInputMode::SingleLine,
      initial_text: String::new(),
      max_chars: None,
      placeholder: String::new(),
      enabled: true,
    }
  }
}

/// Text and decoration colors for an input field.
///
/// # Fields
///
/// * `normal_fg` - Idle foreground.
/// * `focused_fg` - Active foreground.
/// * `disabled_fg` - Inactive foreground.
/// * `placeholder_fg` - Hint foreground.
/// * `selection_fg` - Selected text foreground.
/// * `selection_bg` - Selected text background.
/// * `border_fg` - Frame foreground.
/// * `border` - Optional one-cell frame.
#[derive(Clone, Debug)]
pub struct TextInputStyle {
  /// Idle foreground.
  pub normal_fg: TextColor,
  /// Active foreground.
  pub focused_fg: TextColor,
  /// Inactive foreground.
  pub disabled_fg: TextColor,
  /// Hint foreground.
  pub placeholder_fg: TextColor,
  /// Selected text foreground.
  pub selection_fg: TextColor,
  /// Selected text background.
  pub selection_bg: TextColor,
  /// Frame foreground.
  pub border_fg: TextColor,
  /// Optional border consuming one cell on each edge.
  pub border: Option<BorderStyle>,
}

impl Default for TextInputStyle {
  fn default() -> Self {
    Self {
      normal_fg: TextColor::Terminal(TerminalColor::White),
      focused_fg: TextColor::Terminal(TerminalColor::BrightWhite),
      disabled_fg: TextColor::Terminal(TerminalColor::BrightBlack),
      placeholder_fg: TextColor::Terminal(TerminalColor::BrightBlack),
      selection_fg: TextColor::Terminal(TerminalColor::Black),
      selection_bg: TextColor::Terminal(TerminalColor::BrightCyan),
      border_fg: TextColor::Terminal(TerminalColor::White),
      border: None,
    }
  }
}

/// An editing notification or clipboard request for the owning application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextInputAction {
  /// The complete value after a mutation.
  Changed(String),
  /// The single-line value confirmed with Enter.
  Submitted(String),
  /// The restored snapshot.
  Cancelled(String),
  /// Copy this selection to the clipboard.
  Copy(String),
  /// Copy this removed selection to the clipboard.
  Cut(String),
  /// Supply clipboard text through [`TextInput::paste`].
  RequestPaste,
  /// The field gained focus.
  Focused,
  /// The field lost focus.
  Blurred,
}

/// The effects of routing input to a field.
///
/// # Fields
///
/// * `actions` - Notifications in delivery order.
/// * `redraw` - Whether the field needs repainting.
/// * `handled` - Whether the field accepted the input.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextInputOutcome {
  /// Ordered application notifications.
  pub actions: Vec<TextInputAction>,
  /// Whether repainting is needed.
  pub redraw: bool,
  /// Whether the input was accepted.
  pub handled: bool,
}

// Every endpoint indexes a grapheme boundary, including the final one.
#[derive(Clone, Copy, Default)]
struct Stop {
  byte: usize,
  row: usize,
  column: usize,
}

struct Buffer {
  text: String,
  stops: Vec<Stop>,
  lines: Vec<usize>,
}

impl Buffer {
  fn new(text: String) -> Self {
    let mut pos = Stop::default();
    let mut stops = vec![pos];
    let mut lines = vec![0];
    for (cluster, width) in grapheme_columns(&text) {
      pos.byte += cluster.len();
      if cluster == "\n" {
        lines.push(stops.len());
        pos.row += 1;
        pos.column = 0;
      } else {
        pos.column += width;
      }
      stops.push(pos);
    }
    Self { text, stops, lines }
  }

  fn len(&self) -> usize {
    self.stops.len() - 1
  }

  fn slice(&self, range: Range<usize>) -> &str {
    &self.text[self.stops[range.start].byte..self.stops[range.end].byte]
  }

  fn line_end(&self, row: usize) -> usize {
    self
      .lines
      .get(row + 1)
      .map_or(self.len(), |start| start - 1)
  }

  // A click on the trailing cell of a wide glyph chooses its far boundary.
  fn closest(&self, row: usize, col: usize) -> usize {
    let Some(&start) = self.lines.get(row) else {
      return self.len();
    };
    let end = self.line_end(row);
    let right = start + self.stops[start..=end].partition_point(|stop| stop.column < col);
    if right > end {
      end
    } else if right > start && col - self.stops[right - 1].column < self.stops[right].column - col {
      right - 1
    } else {
      right
    }
  }

  fn word_boundary(&self, mut index: usize, right: bool) -> usize {
    // Classify the leading scalar only, always moving across the entire cluster.
    let class = |i| {
      self
        .slice(i..i + 1)
        .chars()
        .next()
        .and_then(|c| (!c.is_whitespace()).then_some(c.is_alphanumeric() || c == '_'))
    };
    if right {
      if index < self.len() {
        let current = class(index);
        while index < self.len() && class(index) == current {
          index += 1;
        }
      }
      while index < self.len() && class(index).is_none() {
        index += 1;
      }
    } else {
      while index > 0 && class(index - 1).is_none() {
        index -= 1;
      }
      if index > 0 {
        let current = class(index - 1);
        while index > 0 && class(index - 1) == current {
          index -= 1;
        }
      }
    }
    index
  }
}

fn normalize(text: &str, mode: TextInputMode) -> String {
  text
    .replace("\r\n", "\n")
    .chars()
    .map(|c| match c {
      '\n' | '\r' if mode == TextInputMode::MultiLine => '\n',
      c if c.is_control() => ' ',
      c => c,
    })
    .collect()
}

fn truncate(text: &mut String, limit: usize) {
  let bytes = grapheme_columns(text)
    .take(limit)
    .map(|(g, _)| g.len())
    .sum();
  text.truncate(bytes);
}

/// A literal text editor with grapheme-indexed selection and a cancellable draft.
///
/// Clipboard access stays with the caller. Call [`Self::dispose`] when removing the field.
///
/// # Fields
///
/// * `area` - Draggable hit target for the editable interior.
/// * `mode`, `enabled` and `max_chars` - Active editing constraints.
/// * `placeholder` and `style` - Empty-field hint and presentation.
/// * `buffer` - Literal contents with byte, row and column positions at each boundary.
/// * `anchor` and `head` - Fixed and moving selection endpoints in graphemes.
/// * `snapshot` - Value restored on cancellation.
/// * `focused` - Whether this field accepts text events.
/// * `preferred_column` - Display column retained during vertical navigation.
/// * `viewport` - Last rendered inner rectangle used to reveal the caret.
/// * `scroll_x` and `scroll_y` - First visible display column and hard line.
///
/// # Examples
///
/// ```rust
/// use tg_service_ui::*;
/// let mut host = UiHost::new();
/// let mut field = TextInput::new(&mut host, TextInputOptions::default(), TextInputStyle::default());
/// field.begin_edit();
/// field.paste("e\u{301}界");
/// assert_eq!(field.cursor(), 2);
/// field.handle_text_event(&TextInputEvent::Edit(EditCommand::Backspace));
/// assert_eq!(field.text(), "e\u{301}");
/// field.cancel_edit();
/// assert!(field.text().is_empty());
/// field.dispose(&mut host);
/// assert!(host.hit_areas().is_empty());
/// ```
pub struct TextInput {
  area: HitAreaId,
  mode: TextInputMode,
  enabled: bool,
  max_chars: Option<usize>,
  placeholder: String,
  style: TextInputStyle,
  buffer: Buffer,
  snapshot: String,
  focused: bool,
  anchor: usize,
  head: usize,
  preferred_column: Option<usize>,
  viewport: Rect,
  scroll_x: usize,
  scroll_y: usize,
}

impl TextInput {
  /// Allocate one draggable hit area and place the caret after the initial text.
  ///
  /// # Arguments
  ///
  /// * `host` - Owner of the field's hit area.
  /// * `options` - Editing constraints and initial contents.
  /// * `style` - Text and frame appearance.
  pub fn new(host: &mut UiHost, options: TextInputOptions, style: TextInputStyle) -> Self {
    let mut snapshot = normalize(&options.initial_text, options.mode);
    if let Some(limit) = options.max_chars {
      truncate(&mut snapshot, limit);
    }
    let buffer = Buffer::new(snapshot.clone());
    Self {
      area: host
        .hit_areas_mut()
        .create(HitAreaOptions::new().with_drag(true)),
      mode: options.mode,
      enabled: options.enabled,
      max_chars: options.max_chars,
      placeholder: options.placeholder,
      style,
      head: buffer.len(),
      anchor: buffer.len(),
      buffer,
      snapshot,
      focused: false,
      preferred_column: None,
      viewport: Rect::default(),
      scroll_x: 0,
      scroll_y: 0,
    }
  }

  /// Borrow the current literal text.
  pub fn text(&self) -> &str {
    &self.buffer.text
  }

  /// Return the caret index in grapheme clusters.
  pub fn cursor(&self) -> usize {
    self.head
  }

  /// Return the selected grapheme range, empty for a collapsed selection.
  pub fn selection(&self) -> Range<usize> {
    self.head.min(self.anchor)..self.head.max(self.anchor)
  }

  /// Borrow the selected text in document order.
  pub fn selected_text(&self) -> &str {
    self.buffer.slice(self.selection())
  }

  /// Return the first visible display column and hard line.
  pub fn scroll_offset(&self) -> (usize, usize) {
    (self.scroll_x, self.scroll_y)
  }

  /// Report whether the field accepts text events.
  pub fn is_focused(&self) -> bool {
    self.focused
  }

  /// Enable or disable editing, releasing focus when disabled.
  pub fn set_enabled(&mut self, enabled: bool) -> TextInputOutcome {
    if self.enabled == enabled {
      return TextInputOutcome::default();
    }
    self.enabled = enabled;
    let mut out = self.set_focused(false);
    out.redraw = true;
    out
  }

  /// Change focus, taking a fresh snapshot only when gaining focus.
  pub fn set_focused(&mut self, focused: bool) -> TextInputOutcome {
    if self.focused == focused || (focused && !self.enabled) {
      return TextInputOutcome::default();
    }
    self.focused = focused;
    if focused {
      self.commit_edit();
    }
    TextInputOutcome {
      actions: vec![if focused {
        TextInputAction::Focused
      } else {
        TextInputAction::Blurred
      }],
      redraw: true,
      handled: true,
    }
  }

  /// Focus the field and start a new draft, even if it already has focus.
  pub fn begin_edit(&mut self) -> TextInputOutcome {
    if self.focused {
      self.commit_edit();
    }
    self.set_focused(true)
  }

  /// Make the current value the cancellation snapshot without changing focus.
  pub fn commit_edit(&mut self) {
    self.snapshot.clone_from(&self.buffer.text);
  }

  /// Restore the snapshot and collapse the selection at its end.
  pub fn cancel_edit(&mut self) {
    self.buffer = Buffer::new(self.snapshot.clone());
    self.move_to(self.buffer.len(), false);
  }

  /// Insert clipboard text into the focused field, replacing any selection.
  pub fn paste(&mut self, text: &str) -> TextInputOutcome {
    if !self.focused || text.is_empty() {
      return TextInputOutcome::default();
    }
    let mut out = TextInputOutcome {
      handled: true,
      ..Default::default()
    };
    self.replace(&normalize(text, self.mode), &mut out);
    out
  }

  /// Apply a commit or editing command to the focused field.
  ///
  /// Tab and single-line vertical motion remain available to the owning page.
  pub fn handle_text_event(&mut self, event: &TextInputEvent) -> TextInputOutcome {
    use EditCommand::*;
    if !self.focused {
      return TextInputOutcome::default();
    }
    let command = match event {
      TextInputEvent::Commit { text, .. } => return self.paste(text),
      TextInputEvent::Edit(command) => *command,
    };
    let mut out = TextInputOutcome {
      handled: true,
      ..Default::default()
    };
    let before = (self.anchor, self.head);
    let pos = self.buffer.stops[self.head];
    let range = self.selection();
    match command {
      Copy | Cut if !range.is_empty() => {
        let value = self.selected_text().to_owned();
        if command == Cut {
          out.actions.push(TextInputAction::Cut(value));
          self.replace("", &mut out);
        } else {
          out.actions.push(TextInputAction::Copy(value));
        }
      }
      Copy | Cut => {}
      Paste => out.actions.push(TextInputAction::RequestPaste),
      Enter if self.mode == TextInputMode::SingleLine => {
        out
          .actions
          .push(TextInputAction::Submitted(self.text().to_owned()));
      }
      Enter => self.replace("\n", &mut out),
      Escape => {
        self.cancel_edit();
        out
          .actions
          .push(TextInputAction::Cancelled(self.text().to_owned()));
        out.redraw = true;
      }
      Backspace | Delete => {
        if range.is_empty() {
          self.anchor = if command == Backspace {
            self.head.saturating_sub(1)
          } else {
            (self.head + 1).min(self.buffer.len())
          };
        }
        if self.head != self.anchor {
          self.replace("", &mut out);
        }
      }
      SelectAll => {
        self.anchor = 0;
        self.move_to(self.buffer.len(), true);
      }
      Home { select } => self.move_to(self.buffer.lines[pos.row], select),
      End { select } => self.move_to(self.buffer.line_end(pos.row), select),
      MoveLeft { select, word } | MoveRight { select, word } => {
        let right = matches!(command, MoveRight { .. });
        let next = if !select && !range.is_empty() {
          if right { range.end } else { range.start }
        } else if word {
          self.buffer.word_boundary(self.head, right)
        } else if right {
          (self.head + 1).min(self.buffer.len())
        } else {
          self.head.saturating_sub(1)
        };
        self.move_to(next, select);
      }
      MoveUp { select } | MoveDown { select } if self.mode == TextInputMode::MultiLine => {
        let col = self.preferred_column.unwrap_or(pos.column);
        let row = if matches!(command, MoveUp { .. }) {
          pos.row.saturating_sub(1)
        } else {
          (pos.row + 1).min(self.buffer.lines.len() - 1)
        };
        self.move_to(self.buffer.closest(row, col), select);
        self.preferred_column = Some(col);
      }
      Tab | MoveUp { .. } | MoveDown { .. } => out.handled = false,
    }
    out.redraw |= before != (self.anchor, self.head);
    out
  }

  /// Handle primary-button presses and captured drags in local display cells.
  pub fn handle_hit_events(&mut self, events: &[EventEnvelope<HitAreaEvent>]) -> TextInputOutcome {
    let mut out = TextInputOutcome::default();
    if !self.enabled {
      return out;
    }
    for envelope in events {
      if envelope.payload.id() != self.area {
        continue;
      }
      let (local, extend) = match envelope.payload {
        HitAreaEvent::Press {
          button: MouseButton::Left,
          local,
          modifiers,
          ..
        } => {
          out.actions.extend(self.set_focused(true).actions);
          (local, modifiers.shift)
        }
        HitAreaEvent::Drag {
          button: MouseButton::Left,
          local,
          ..
        } if self.focused => (local, true),
        _ => continue,
      };
      let index = self.buffer.closest(
        self.scroll_y + usize::from(local.1),
        self.scroll_x + usize::from(local.0),
      );
      self.move_to(index, extend);
      out.handled = true;
      out.redraw = true;
    }
    out
  }

  /// Release the hit area and stop accepting input.
  pub fn dispose(&mut self, host: &mut UiHost) {
    host.hit_areas_mut().remove(self.area);
    self.focused = false;
    self.enabled = false;
  }

  /// Draw literal text or the hint and return the visible, focused caret in layer coordinates.
  ///
  /// # Arguments
  ///
  /// * `host` - Owner of the field's hit area.
  /// * `ctx` - Current drawing services.
  /// * `layer` - Target slice.
  /// * `rect` - Layer-local bounds including the optional border.
  pub fn render(
    &mut self,
    host: &mut UiHost,
    ctx: &mut UiRenderContext<'_>,
    layer: LayerId,
    rect: Rect,
  ) -> Option<(u16, u16)> {
    let mut inner = rect;
    if let Some(border) = &self.style.border
      && !matches!(border, BorderStyle::None)
    {
      ctx.render.draw_border_rect(
        ctx.layers,
        layer,
        rect.x,
        rect.y,
        rect.width,
        rect.height,
        border,
        Some(self.style.border_fg),
        None,
        None,
        None,
      );
      inner.x = rect.x.saturating_add(1);
      inner.y = rect.y.saturating_add(1);
      inner.width = rect.width.saturating_sub(2);
      inner.height = rect.height.saturating_sub(2);
    }
    if self.mode == TextInputMode::SingleLine {
      inner.height = inner.height.min(1);
    }
    self.viewport = inner;
    if inner.width == 0 || inner.height == 0 {
      return None;
    }
    self.reveal_caret();
    if self.enabled {
      host
        .hit_areas_mut()
        .register_rect(self.area, layer, inner, ctx.layers);
    }
    ctx.render.draw_filled_rect_styled(
      ctx.layers,
      layer,
      inner.x,
      inner.y,
      inner.width,
      inner.height,
      ' ',
      TextStyle::default(),
    );
    if self.text().is_empty() {
      let params = DrawTextParams {
        text_mode: TextMode::Auto,
        text_direction: ctx.text_direction,
        wrap_mode: TextWrapMode::None,
        max_width: Some(inner.width),
        max_height: Some(1),
        fg: Some(if self.enabled {
          self.style.placeholder_fg
        } else {
          self.style.disabled_fg
        }),
        ..DrawTextParams::new(inner.x, inner.y, &self.placeholder)
      };
      ctx.render.draw_text(ctx.layers, layer, &params);
    } else {
      let end = (self.scroll_y + usize::from(inner.height)).min(self.buffer.lines.len());
      for row in self.scroll_y..end {
        self.draw_line(ctx, layer, row);
      }
    }
    if !self.focused {
      return None;
    }
    let pos = self.buffer.stops[self.head];
    let x = inner.x.checked_add((pos.column - self.scroll_x) as u16)?;
    let y = inner.y.checked_add((pos.row - self.scroll_y) as u16)?;
    crate::scaffold::visible_layer_rect(ctx, layer, Some(inner))?
      .contains(x, y)
      .then_some((x, y))
  }

  /// Draw the fully visible graphemes of a hard line.
  ///
  /// # Arguments
  ///
  /// * `ctx` - Current drawing services.
  /// * `layer` - Destination slice.
  /// * `row` - Logical line index before scrolling.
  fn draw_line(&self, ctx: &mut UiRenderContext<'_>, layer: LayerId, row: usize) {
    let start = self.buffer.lines[row];
    let end = self.buffer.line_end(row);
    let stops = &self.buffer.stops[start..=end];
    let first = start + stops.partition_point(|stop| stop.column < self.scroll_x);
    let last = start
      + stops
        .partition_point(|stop| stop.column <= self.scroll_x + usize::from(self.viewport.width))
      - 1;
    let selection = self.selection();
    let y = i32::from(self.viewport.y) + (row - self.scroll_y) as i32;
    let normal = TextStyle {
      foreground: Some(if !self.enabled {
        self.style.disabled_fg
      } else if self.focused {
        self.style.focused_fg
      } else {
        self.style.normal_fg
      }),
      ..Default::default()
    };
    let highlight = TextStyle {
      foreground: Some(self.style.selection_fg),
      background: Some(self.style.selection_bg),
      ..Default::default()
    };
    let x = |index: usize| {
      i32::from(self.viewport.x) + (self.buffer.stops[index].column - self.scroll_x) as i32
    };
    // Draw whole grapheme runs, splitting only at the selection boundaries.
    let mut at = first;
    for until in [selection.start, selection.end, last] {
      let until = until.min(last);
      if until <= at {
        continue;
      }
      let style = if self.focused && selection.contains(&at) {
        highlight
      } else {
        normal
      };
      ctx.render.draw_styled_text(
        ctx.layers,
        layer,
        x(at),
        y,
        self.buffer.slice(at..until),
        style,
      );
      at = until;
    }
    if self.focused
      && selection.contains(&end)
      && end >= first
      && last == end
      && x(end) < i32::from(self.viewport.x) + i32::from(self.viewport.width)
    {
      ctx
        .render
        .draw_styled_text(ctx.layers, layer, x(end), y, " ", highlight);
    }
  }

  fn replace(&mut self, insert: &str, out: &mut TextInputOutcome) {
    let range = self.selection();
    let suffix = self.buffer.slice(range.end..self.buffer.len());
    let mut text = self.buffer.slice(0..range.start).to_owned();
    text.push_str(insert);
    text.push_str(suffix);
    // A commit can extend a cluster on either side of the insertion point.
    // Reserve the untouched suffix only if the resegmented result exceeds the limit.
    if let Some(limit) = self.max_chars
      && grapheme_columns(&text).nth(limit).is_some()
    {
      text.truncate(text.len() - suffix.len());
      truncate(
        &mut text,
        limit.saturating_sub(self.buffer.len() - range.end),
      );
      text.push_str(suffix);
    }
    let caret_byte = text.len() - suffix.len();
    if text != self.buffer.text {
      self.buffer = Buffer::new(text);
      out
        .actions
        .push(TextInputAction::Changed(self.text().to_owned()));
      out.redraw = true;
    }
    out.redraw |= !range.is_empty();
    self.move_to(
      self
        .buffer
        .stops
        .partition_point(|stop| stop.byte < caret_byte),
      false,
    );
  }

  fn move_to(&mut self, index: usize, extend: bool) {
    self.head = index;
    if !extend {
      self.anchor = index;
    }
    self.preferred_column = None;
    self.reveal_caret();
  }

  fn reveal_caret(&mut self) {
    let pos = self.buffer.stops[self.head];
    let width = usize::from(self.viewport.width);
    let height = usize::from(self.viewport.height);
    if width == 0 || height == 0 {
      return;
    }
    let end = self.buffer.stops[self.buffer.line_end(pos.row)].column;
    self.scroll_x = self
      .scroll_x
      .min((end + 1).saturating_sub(width))
      .clamp((pos.column + 1).saturating_sub(width), pos.column);
    self.scroll_y = self
      .scroll_y
      .min(self.buffer.lines.len().saturating_sub(height))
      .clamp((pos.row + 1).saturating_sub(height), pos.row);
  }
}

#[cfg(test)]
pub(super) mod test_ui {
  use crate::*;

  /// Build cell bounds for a component test.
  ///
  /// # Arguments
  ///
  /// * `x` - Left column.
  /// * `y` - Top row.
  /// * `width` - Number of columns.
  /// * `height` - Number of rows.
  pub(crate) fn rect(x: u16, y: u16, width: u16, height: u16) -> Rect {
    Rect {
      x,
      y,
      width,
      height,
    }
  }

  pub(crate) fn scene(test: impl FnOnce(&mut UiHost, &mut UiRenderContext<'_>, LayerId)) {
    let mut layout = LayoutService::new();
    layout.resize_physical(80, 25);
    let mut layers = LayerService::new();
    layers.begin_frame(&layout);
    let viewport = rect(0, 0, 80, 25);
    let group = layers.create_group(viewport, 0);
    let mut ctx = UiRenderContext {
      layout: &layout,
      layers: &mut layers,
      render: &mut RenderService::new(),
      effect: &mut EffectService::new(),
      layer_group: group,
      band: LayerBand::Session,
      viewport,
      frame_number: 1,
      text_direction: TextDirection::Ltr,
    };
    let primary = ctx.ensure_primary_layer(0, false, None);
    let mut host = UiHost::new();
    host.begin_render();
    test(&mut host, &mut ctx, primary);
  }

  /// Dispatch a physical pointer sample to the registered component targets.
  ///
  /// # Arguments
  ///
  /// * `host` - Registry owner.
  /// * `pos` - Physical pointer position.
  /// * `kind` - Gesture phase.
  /// * `button` - Button associated with a press, drag or release.
  /// * `scroll` - Direction of a wheel event.
  pub(crate) fn pointer(
    host: &mut UiHost,
    pos: (u16, u16),
    kind: MouseEventKind,
    button: Option<MouseButton>,
    scroll: Option<ScrollDirection>,
  ) -> Vec<EventEnvelope<HitAreaEvent>> {
    host.handle_pointer(&EventEnvelope::new(
      EventSeq(1),
      1,
      PointerEvent {
        kind,
        button,
        scroll,
        position: Some(pos),
        modifiers: ModifiersState::default(),
      },
    ))
  }
}

#[cfg(test)]
mod tests {
  use super::test_ui::*;
  use super::*;
  use crate::MouseEventKind;
  use EditCommand::*;
  use TextInputAction as Action;

  fn edit(field: &mut TextInput, command: EditCommand) -> Vec<Action> {
    field
      .handle_text_event(&TextInputEvent::Edit(command))
      .actions
  }

  #[test]
  fn single_line_scroll_submit_and_restore_draft() {
    scene(|host, ctx, layer| {
      let mut field = TextInput::new(host, TextInputOptions::default(), TextInputStyle::default());
      assert!(!field.paste("ignored").handled);
      assert_eq!(field.begin_edit().actions, [Action::Focused]);
      field.paste("a\r\n界\nb");
      assert_eq!(
        edit(&mut field, Enter),
        [Action::Submitted("a 界 b".into())]
      );
      field.commit_edit();
      let area = rect(3, 2, 4, 1);
      assert_eq!(field.render(host, ctx, layer, area), Some((6, 2)));
      assert_eq!(field.scroll_offset(), (3, 0));
      assert_eq!(ctx.layers.layer_cell(layer, 5, 2).unwrap().text, "b");
      edit(&mut field, SelectAll);
      field.paste("other");
      assert_eq!(
        edit(&mut field, Escape),
        [Action::Cancelled("a 界 b".into())]
      );
      assert!(field.selection().is_empty());
      edit(&mut field, Home { select: false });
      assert_eq!(field.scroll_offset(), (0, 0));
      assert_eq!(field.set_enabled(false).actions, [Action::Blurred]);
      assert_eq!(field.render(host, ctx, layer, area), None);
      assert!(!field.begin_edit().handled);
      field.dispose(host);
      assert!(host.hit_areas().is_empty());
    });
  }

  #[test]
  fn grapheme_limit_keeps_combining_commits_and_the_unselected_suffix() {
    let mut host = UiHost::new();
    let mut field = TextInput::new(
      &mut host,
      TextInputOptions {
        max_chars: Some(3),
        initial_text: "界👩‍💻e!".into(),
        ..Default::default()
      },
      TextInputStyle::default(),
    );
    field.begin_edit();
    assert_eq!(field.text(), "界👩‍💻e");
    field.paste("\u{301}!");
    assert_eq!(field.text(), "界👩‍💻e\u{301}");
    assert_eq!(field.cursor(), 3);
    edit(
      &mut field,
      MoveLeft {
        word: false,
        select: false,
      },
    );
    edit(&mut field, Backspace);
    assert_eq!(field.text(), "界e\u{301}");
    field.handle_text_event(&TextInputEvent::Commit {
      text: "中AB".into(),
      is_paste: true,
    });
    assert_eq!(field.text(), "界中e\u{301}");
    edit(&mut field, Delete);
    assert_eq!(field.text(), "界中");
    edit(&mut field, SelectAll);
    field.paste("界 e\u{301}");
    edit(
      &mut field,
      MoveLeft {
        word: true,
        select: true,
      },
    );
    assert_eq!(field.selected_text(), "e\u{301}");
    edit(
      &mut field,
      MoveLeft {
        word: true,
        select: true,
      },
    );
    assert_eq!(field.selected_text(), field.text());
    edit(&mut field, Home { select: false });
    edit(
      &mut field,
      MoveRight {
        word: true,
        select: false,
      },
    );
    assert_eq!(field.cursor(), 2);
  }

  #[test]
  fn insertion_before_a_combining_mark_and_word_motion_preserve_graphemes() {
    let mut host = UiHost::new();
    let mut field = TextInput::new(
      &mut host,
      TextInputOptions {
        initial_text: "\u{301}，👩‍💻abc".into(),
        max_chars: Some(6),
        ..Default::default()
      },
      TextInputStyle::default(),
    );
    field.begin_edit();
    edit(&mut field, Home { select: false });
    field.paste("e");
    assert_eq!(field.cursor(), 1);
    assert_eq!(field.text(), "e\u{301}，👩‍💻abc");
    edit(
      &mut field,
      MoveRight {
        word: true,
        select: true,
      },
    );
    assert_eq!(field.selected_text(), "，👩‍💻");
  }

  #[test]
  fn multiline_preferred_column_cross_line_clipboard_and_merging() {
    scene(|host, ctx, layer| {
      let mut field = TextInput::new(
        host,
        TextInputOptions {
          mode: TextInputMode::MultiLine,
          ..Default::default()
        },
        TextInputStyle::default(),
      );
      field.begin_edit();
      field.paste("界abc\r\nx");
      edit(&mut field, Enter);
      field.paste("12345");
      assert_eq!(
        field.render(host, ctx, layer, rect(2, 3, 4, 2)),
        Some((5, 4))
      );
      assert_eq!(field.scroll_offset(), (2, 1));
      edit(&mut field, MoveUp { select: false });
      assert_eq!(field.cursor(), 6);
      edit(&mut field, MoveUp { select: false });
      assert_eq!(field.cursor(), 4);
      edit(&mut field, MoveDown { select: true });
      edit(&mut field, MoveDown { select: true });
      let selected = "\nx\n12345";
      assert_eq!(edit(&mut field, Copy), [Action::Copy(selected.into())]);
      assert_eq!(
        edit(&mut field, Cut),
        [
          Action::Cut(selected.into()),
          Action::Changed("界abc".into())
        ]
      );
      assert_eq!(edit(&mut field, Paste), [Action::RequestPaste]);
      field.paste(selected);
      edit(&mut field, Home { select: false });
      edit(&mut field, Backspace);
      assert_eq!(field.text(), "界abc\nx12345");
      edit(&mut field, MoveUp { select: false });
      edit(&mut field, End { select: false });
      edit(&mut field, Delete);
      assert_eq!(field.text(), "界abcx12345");
      assert_eq!(field.cursor(), 4);
    });
  }

  #[test]
  fn pointer_selection_and_hint_match_the_bordered_inner_cells() {
    scene(|host, ctx, layer| {
      let mut field = TextInput::new(
        host,
        TextInputOptions {
          placeholder: "f%<b>Hint</b>".into(),
          ..Default::default()
        },
        TextInputStyle {
          border: Some(BorderStyle::Line),
          ..Default::default()
        },
      );
      let area = rect(2, 1, 12, 3);
      assert_eq!(field.render(host, ctx, layer, area), None);
      assert_eq!(ctx.layers.layer_cell(layer, 2, 1).unwrap().text, "┌");
      assert!(ctx.layers.layer_cell(layer, 3, 2).unwrap().style.bold);
      let left = Some(MouseButton::Left);
      let pressed = pointer(host, (3, 2), MouseEventKind::Press, left, None);
      assert_eq!(field.handle_hit_events(&pressed).actions, [Action::Focused]);
      field.paste("中e\u{301}b");
      assert_eq!(field.render(host, ctx, layer, area), Some((7, 2)));
      let events = pointer(host, (4, 2), MouseEventKind::Press, left, None);
      field.handle_hit_events(&events);
      assert_eq!(field.cursor(), 1);
      let events = pointer(host, (7, 2), MouseEventKind::Drag, left, None);
      field.handle_hit_events(&events);
      assert_eq!(field.selected_text(), "e\u{301}b");
      field.render(host, ctx, layer, area);
      assert_eq!(
        ctx.layers.layer_cell(layer, 5, 2).unwrap().style.background,
        Some(field.style.selection_bg)
      );
      assert_eq!(field.render(host, ctx, layer, rect(1, 1, 2, 2)), None);
      assert_eq!(field.render(host, ctx, layer, rect(82, 1, 12, 3)), None);
      field.dispose(host);
      assert!(host.hit_areas().is_empty());
    });
  }

  #[test]
  fn scrolled_drag_replaces_a_cross_line_selection_at_capacity() {
    scene(|host, ctx, layer| {
      let mut field = TextInput::new(
        host,
        TextInputOptions {
          mode: TextInputMode::MultiLine,
          initial_text: "0\n12345\n67890".into(),
          max_chars: Some(13),
          ..Default::default()
        },
        TextInputStyle::default(),
      );
      field.begin_edit();
      assert!(edit(&mut field, Enter).is_empty());
      assert_eq!(
        field.render(host, ctx, layer, rect(0, 0, 4, 2)),
        Some((3, 1))
      );
      field.handle_hit_events(&pointer(
        host,
        (0, 0),
        MouseEventKind::Press,
        Some(MouseButton::Left),
        None,
      ));
      field.handle_hit_events(&pointer(
        host,
        (1, 1),
        MouseEventKind::Drag,
        Some(MouseButton::Left),
        None,
      ));
      assert_eq!(field.selected_text(), "345\n678");
      field.paste("界");
      assert_eq!(field.text(), "0\n12界90");
    });
  }
}
