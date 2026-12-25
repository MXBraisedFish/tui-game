//! Draw progress bars and render pointer- and keyboard-driven button and tab strips.

use tg_core_unicode::{char_width, mirror_char};
use tg_service_text_layout::{LayoutLine, layout_text_lines};

use crate::scaffold::visible_layer_rect;
use crate::{
  DrawTextParams, EventEnvelope, FocusRing, HitAreaEvent, HitAreaId, HitAreaOptions, LayerId,
  MouseButton, Rect, RichTextParams, TerminalColor, TextAlign, TextColor, TextDirection, TextMode,
  TextStyle, TextWrapMode, UiHost, UiRenderContext,
};

/// The edge or center from which a determinate progress bar grows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProgressFillOrigin {
  /// The starting edge of the writing direction.
  #[default]
  Start,
  /// The trailing edge of the writing direction.
  End,
  /// The physical left edge.
  Left,
  /// The physical right edge.
  Right,
  /// The center of the bar, growing in both directions.
  Center,
}

/// The appearance of a segment in a progress bar.
///
/// # Fields
///
/// * `ch` - A one-cell glyph.
/// * `style` - Terminal attributes of the glyph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProgressSegmentStyle {
  /// The segment glyph.
  pub ch: char,
  /// The segment's terminal style.
  pub style: TextStyle,
}

impl ProgressSegmentStyle {
  /// Create a segment using the supplied glyph and style.
  pub const fn new(ch: char, style: TextStyle) -> Self {
    Self { ch, style }
  }
}

/// The appearance and fill direction of a progress bar.
///
/// # Fields
///
/// * `completed` - Style of the completed interval.
/// * `preview` - Style between completed and preview progress.
/// * `remaining` - Style of unfilled cells.
/// * `origin` - Edge or center used to fill the bar.
/// * `indeterminate_width` - Width of the moving indicator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProgressBarStyle {
  /// The completed interval.
  pub completed: ProgressSegmentStyle,
  /// The preview interval.
  pub preview: ProgressSegmentStyle,
  /// The unfilled interval.
  pub remaining: ProgressSegmentStyle,
  /// The fill origin.
  pub origin: ProgressFillOrigin,
  /// Cells occupied by an indeterminate indicator.
  pub indeterminate_width: u16,
}

impl Default for ProgressBarStyle {
  fn default() -> Self {
    Self {
      completed: ProgressSegmentStyle::new('█', foreground(TerminalColor::Green)),
      preview: ProgressSegmentStyle::new('▒', foreground(TerminalColor::Cyan)),
      remaining: ProgressSegmentStyle::new('░', foreground(TerminalColor::BrightBlack)),
      origin: ProgressFillOrigin::default(),
      indeterminate_width: 3,
    }
  }
}

/// Draw a styled progress indicator from a caller-provided value or animation phase.
///
/// # Fields
///
/// * `style` - Segment appearance and fill origin.
///
/// # Examples
///
/// ```rust
/// use tg_service_ui::{ProgressBar, ProgressBarStyle, ProgressFillOrigin};
///
/// let bar = ProgressBar::new(ProgressBarStyle {
///   origin: ProgressFillOrigin::Center,
///   ..Default::default()
/// });
/// assert_eq!(bar.style.origin, ProgressFillOrigin::Center);
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct ProgressBar {
  /// The appearance and fill direction.
  pub style: ProgressBarStyle,
}

impl ProgressBar {
  /// Create an indicator with the supplied appearance.
  pub const fn new(style: ProgressBarStyle) -> Self {
    Self { style }
  }

  /// Draw completed, optional preview, and remaining intervals.
  ///
  /// A preview at or below completed progress adds no visible interval.
  ///
  /// # Arguments
  ///
  /// * `ctx` - Drawing context and writing direction.
  /// * `layer` - Target layer.
  /// * `rect` - Bar rectangle in layer-local cells.
  /// * `progress` - Completed fraction, clamped to the unit interval.
  /// * `preview` - Optional total fraction including completed progress.
  pub fn render(
    &self,
    ctx: &mut UiRenderContext<'_>,
    layer: LayerId,
    rect: Rect,
    progress: f32,
    preview: Option<f32>,
  ) {
    let count = |fraction: f32| (fraction.clamp(0.0, 1.0) * f32::from(rect.width)).round() as u16;
    let completed = count(progress);
    let preview = preview.map_or(completed, count).max(completed);
    let origin = physical_origin(self.style.origin, ctx.text_direction);
    let interval = |count| {
      let start = match origin {
        ProgressFillOrigin::Right => rect.width - count,
        ProgressFillOrigin::Center => (rect.width - count) / 2,
        _ => 0,
      };
      start..start + count
    };
    let completed = interval(completed);
    let preview = interval(preview);
    self.paint(ctx, layer, rect, |column| {
      if completed.contains(&column) {
        self.style.completed
      } else if preview.contains(&column) {
        self.style.preview
      } else {
        self.style.remaining
      }
    });
  }

  /// Draw a moving indicator which wraps at the end of the bar.
  ///
  /// # Arguments
  ///
  /// * `ctx` - Drawing context and writing direction.
  /// * `layer` - Target layer.
  /// * `rect` - Bar rectangle in layer-local cells.
  /// * `phase` - Animation phase in cycles. Non-finite values use the initial phase.
  pub fn render_indeterminate(
    &self,
    ctx: &mut UiRenderContext<'_>,
    layer: LayerId,
    rect: Rect,
    phase: f32,
  ) {
    let width = i32::from(rect.width);
    if width == 0 {
      return;
    }
    let phase = if phase.is_finite() {
      phase.rem_euclid(1.0)
    } else {
      0.0
    };
    let start = (phase * width as f32).floor() as i32;
    let indicator = i32::from(self.style.indeterminate_width.min(rect.width));
    let origin = physical_origin(self.style.origin, ctx.text_direction);
    self.paint(ctx, layer, rect, |column| {
      let column = i32::from(column);
      let distance = match origin {
        ProgressFillOrigin::Right => width - 1 - column,
        ProgressFillOrigin::Center => column - width / 2,
        _ => column,
      };
      if (distance - start).rem_euclid(width) < indicator {
        self.style.completed
      } else {
        self.style.remaining
      }
    });
  }

  fn paint(
    &self,
    ctx: &mut UiRenderContext<'_>,
    layer: LayerId,
    rect: Rect,
    segment_at: impl Fn(u16) -> ProgressSegmentStyle,
  ) {
    let Some(clipped) = visible_layer_rect(ctx, layer, Some(rect)) else {
      return;
    };
    for x in clipped.x..clipped.x + clipped.width {
      let segment = segment_at(x - rect.x);
      ctx.render.draw_filled_rect_styled(
        ctx.layers,
        layer,
        x,
        clipped.y,
        1,
        clipped.height,
        single_cell(segment.ch),
        segment.style,
      );
    }
  }
}

fn physical_origin(origin: ProgressFillOrigin, direction: TextDirection) -> ProgressFillOrigin {
  use ProgressFillOrigin::{End, Left, Right, Start};
  match (origin, direction) {
    (Start, TextDirection::Ltr) | (End, TextDirection::Rtl) => Left,
    (Start, TextDirection::Rtl) | (End, TextDirection::Ltr) => Right,
    _ => origin,
  }
}

fn single_cell(ch: char) -> char {
  if !ch.is_control() && char_width(ch) == 1 {
    ch
  } else {
    ' '
  }
}

fn foreground(color: TerminalColor) -> TextStyle {
  TextStyle {
    foreground: Some(TextColor::Terminal(color)),
    ..Default::default()
  }
}

/// The default visual emphasis for an action.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ActionButtonTone {
  /// A standard action.
  #[default]
  Neutral,
  /// The primary action.
  Primary,
  /// A destructive or high-impact action.
  Danger,
}

/// Foreground colors and affixes used by a row of action buttons.
///
/// # Fields
///
/// * `neutral_fg`, `primary_fg`, `danger_fg` - Base colors by tone.
/// * `selected_fg` - Color of the focused enabled button.
/// * `disabled_fg` - Color of a disabled button.
/// * `left_cap` and `right_cap` - Literal affixes mirrored in RTL.
#[derive(Clone, Debug)]
pub struct ActionButtonStyle {
  /// Default neutral foreground.
  pub neutral_fg: TextColor,
  /// Default primary foreground.
  pub primary_fg: TextColor,
  /// Default danger foreground.
  pub danger_fg: TextColor,
  /// Focused foreground.
  pub selected_fg: TextColor,
  /// Disabled foreground.
  pub disabled_fg: TextColor,
  /// Leading cap in LTR.
  pub left_cap: String,
  /// Trailing cap in LTR.
  pub right_cap: String,
}

impl Default for ActionButtonStyle {
  fn default() -> Self {
    Self {
      neutral_fg: TextColor::Terminal(TerminalColor::White),
      primary_fg: TextColor::Terminal(TerminalColor::Cyan),
      danger_fg: TextColor::Terminal(TerminalColor::Red),
      selected_fg: TextColor::Terminal(TerminalColor::BrightYellow),
      disabled_fg: TextColor::Terminal(TerminalColor::BrightBlack),
      left_cap: "[ ".into(),
      right_cap: " ]".into(),
    }
  }
}

/// A labeled action in a button row.
///
/// # Fields
///
/// * `label` - Text with automatic rich-text detection.
/// * `rich_params` - Optional rich-text substitutions.
/// * `enabled` - Keyboard and pointer eligibility.
/// * `tone` - Base visual emphasis.
#[derive(Clone, Debug)]
pub struct ActionButton {
  /// The button label.
  pub label: String,
  /// The label's rich-text substitutions.
  pub rich_params: Option<RichTextParams>,
  /// Whether the action can receive focus or clicks.
  pub enabled: bool,
  /// The action's visual emphasis.
  pub tone: ActionButtonTone,
}

impl ActionButton {
  /// Create an enabled neutral action with `label`.
  pub fn new(label: impl Into<String>) -> Self {
    Self {
      label: label.into(),
      rich_params: None,
      enabled: true,
      tone: ActionButtonTone::Neutral,
    }
  }

  /// Set whether this action can receive focus or clicks.
  pub fn with_enabled(mut self, enabled: bool) -> Self {
    self.enabled = enabled;
    self
  }

  /// Set the action's tone.
  pub fn with_tone(mut self, tone: ActionButtonTone) -> Self {
    self.tone = tone;
    self
  }

  /// Set optional rich-text substitutions for the label.
  pub fn with_rich_params(mut self, params: Option<RichTextParams>) -> Self {
    self.rich_params = params;
    self
  }
}

/// A pointer event from a button row. Indices refer to the original item order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonRowEvent {
  /// The pointer entered an enabled button.
  Hovered(usize),
  /// The pointer completed a left click on an enabled button.
  Activated(usize),
}

/// A horizontally centered set of actions with keyboard selection and mouse activation.
///
/// # Examples
///
/// ```rust
/// use tg_service_ui::{ActionButton, ButtonRow, UiHost};
///
/// let mut host = UiHost::new();
/// let mut row = ButtonRow::new(&mut host, vec![
///   ActionButton::new("Continue"),
///   ActionButton::new("Unavailable").with_enabled(false),
/// ], Default::default());
/// assert_eq!(row.focus_next(), Some(0));
/// assert_eq!(row.activate_selected(), Some(0));
/// row.dispose(&mut host);
/// assert!(host.hit_areas().is_empty());
/// ```
pub struct ButtonRow {
  buttons: Vec<ActionButton>,
  style: ActionButtonStyle,
  slots: StripFocus,
}

impl ButtonRow {
  /// Create a row with the first enabled button focused.
  ///
  /// # Arguments
  ///
  /// * `host` - The owner of the new hit areas.
  /// * `buttons` - Actions in logical order.
  /// * `style` - Row colors and button caps.
  pub fn new(host: &mut UiHost, buttons: Vec<ActionButton>, style: ActionButtonStyle) -> Self {
    let mut row = Self {
      buttons: Vec::new(),
      style,
      slots: StripFocus::default(),
    };
    row.set_buttons(host, buttons);
    row
  }

  /// Replace the buttons, preserving the focused index if it stays eligible.
  pub fn set_buttons(&mut self, host: &mut UiHost, buttons: Vec<ActionButton>) {
    self
      .slots
      .replace(host, buttons.len(), |index| buttons[index].enabled);
    self.buttons = buttons;
  }

  /// Change a button's eligibility and report whether the index exists.
  pub fn set_enabled(&mut self, index: usize, enabled: bool) -> bool {
    let Some(button) = self.buttons.get_mut(index) else {
      return false;
    };
    button.enabled = enabled;
    self.slots.recover(|index| self.buttons[index].enabled);
    true
  }

  /// Return the focused enabled button.
  pub fn selected(&self) -> Option<usize> {
    self.slots.focus.current()
  }

  /// Focus a button if it exists and is enabled.
  pub fn focus_index(&mut self, index: usize) -> bool {
    self.buttons.get(index).is_some_and(|button| button.enabled)
      && self.slots.focus.focus(index).is_some()
  }

  /// Focus the next enabled action, wrapping at the end.
  pub fn focus_next(&mut self) -> Option<usize> {
    self
      .slots
      .focus
      .next_matching(|index| self.buttons[index].enabled)
  }

  /// Focus the previous enabled action, wrapping at the beginning.
  pub fn focus_prev(&mut self) -> Option<usize> {
    self
      .slots
      .focus
      .prev_matching(|index| self.buttons[index].enabled)
  }

  /// Return the selected enabled action for keyboard activation.
  pub fn activate_selected(&self) -> Option<usize> {
    self.selected()
  }

  /// Focus hovered buttons and emit activation for completed left clicks.
  pub fn handle_hit_events(
    &mut self,
    events: &[EventEnvelope<HitAreaEvent>],
  ) -> Vec<ButtonRowEvent> {
    let mut output = Vec::new();
    for event in events.iter().map(|event| event.payload) {
      let Some((index, click)) = self.slots.target(event) else {
        continue;
      };
      if self.focus_index(index) {
        output.push(if click {
          ButtonRowEvent::Activated(index)
        } else {
          ButtonRowEvent::Hovered(index)
        });
      }
    }
    output
  }

  /// Remove hit areas and empty the row.
  pub fn dispose(&mut self, host: &mut UiHost) {
    self.set_buttons(host, Vec::new());
  }

  /// Draw a centered row and register its visible enabled buttons.
  ///
  /// Return one layer-local rectangle per button in logical order. An undrawn button
  /// has an empty rectangle.
  ///
  /// # Arguments
  ///
  /// * `host` - The owner of the row's hit areas.
  /// * `ctx` - Drawing services and writing direction.
  /// * `layer` - Target layer.
  /// * `bounds` - Available layer-local rectangle.
  /// * `gap` - Empty columns between buttons.
  pub fn render(
    &self,
    host: &mut UiHost,
    ctx: &mut UiRenderContext<'_>,
    layer: LayerId,
    bounds: Rect,
    gap: u16,
  ) -> Vec<Rect> {
    let direction = ctx.text_direction;
    let lines = self
      .buttons
      .iter()
      .enumerate()
      .map(|(index, button)| {
        let fg = if !button.enabled {
          self.style.disabled_fg
        } else if self.selected() == Some(index) {
          self.style.selected_fg
        } else {
          match button.tone {
            ActionButtonTone::Neutral => self.style.neutral_fg,
            ActionButtonTone::Primary => self.style.primary_fg,
            ActionButtonTone::Danger => self.style.danger_fg,
          }
        };
        let label = single_line(
          &button.label,
          button.rich_params.as_ref(),
          fg,
          direction,
          TextMode::Auto,
        );
        let (left, right) = if direction == TextDirection::Rtl {
          (
            mirror_affix(&self.style.right_cap),
            mirror_affix(&self.style.left_cap),
          )
        } else {
          (self.style.left_cap.clone(), self.style.right_cap.clone())
        };
        let left = single_line(&left, None, fg, TextDirection::Ltr, TextMode::Plain);
        let right = single_line(&right, None, fg, TextDirection::Ltr, TextMode::Plain);
        let mut line = left;
        for part in [label, right] {
          line.width = line.width.saturating_add(part.width);
          line.items.extend(part.items);
        }
        line
      })
      .collect::<Vec<_>>();
    let rects = draw_strip(ctx, layer, bounds, lines, None, gap, true);
    self.slots.register(host, ctx, layer, &rects, |index| {
      self.buttons[index].enabled
    });
    rects
  }
}

fn mirror_affix(affix: &str) -> String {
  tg_core_unicode::grapheme_columns(affix)
    .collect::<Vec<_>>()
    .into_iter()
    .rev()
    .flat_map(|(grapheme, _)| grapheme.chars().map(mirror_char))
    .collect()
}

/// One tab in a horizontal tab bar.
///
/// # Fields
///
/// * `label` - Text with automatic rich-text detection.
/// * `rich_params` - Optional rich-text substitutions.
/// * `enabled` - Whether this tab can be selected.
#[derive(Clone, Debug)]
pub struct TabBarItem {
  /// The tab label.
  pub label: String,
  /// The label's rich-text substitutions.
  pub rich_params: Option<RichTextParams>,
  /// Whether the tab can be selected.
  pub enabled: bool,
}

impl TabBarItem {
  /// Create an enabled tab with `label`.
  pub fn new(label: impl Into<String>) -> Self {
    Self {
      label: label.into(),
      rich_params: None,
      enabled: true,
    }
  }

  /// Set whether this tab can be selected.
  pub fn with_enabled(mut self, enabled: bool) -> Self {
    self.enabled = enabled;
    self
  }

  /// Set optional substitutions for the label.
  pub fn with_rich_params(mut self, params: Option<RichTextParams>) -> Self {
    self.rich_params = params;
    self
  }
}

/// Tab text colors, separator, and active marker.
///
/// # Fields
///
/// * `active_fg`, `normal_fg`, `disabled_fg` - Foregrounds by tab state.
/// * `separator` - Literal text between labels.
/// * `underline_ch` and `underline_fg` - Appearance of the active marker.
/// * `centered` - Center the strip, or align it to the logical start edge.
#[derive(Clone, Debug)]
pub struct TabBarStyle {
  /// The foreground of the active tab.
  pub active_fg: TextColor,
  /// The foreground of other enabled tabs and the separator.
  pub normal_fg: TextColor,
  /// The foreground of disabled tabs.
  pub disabled_fg: TextColor,
  /// Literal separator between labels.
  pub separator: String,
  /// Glyph repeated underneath the active label.
  pub underline_ch: char,
  /// The foreground of the active underline.
  pub underline_fg: TextColor,
  /// Center the strip within its bounds when true.
  pub centered: bool,
}

impl Default for TabBarStyle {
  fn default() -> Self {
    Self {
      active_fg: TextColor::Terminal(TerminalColor::BrightCyan),
      normal_fg: TextColor::Terminal(TerminalColor::White),
      disabled_fg: TextColor::Terminal(TerminalColor::BrightBlack),
      separator: " | ".into(),
      underline_ch: '─',
      underline_fg: TextColor::Terminal(TerminalColor::BrightCyan),
      centered: true,
    }
  }
}

/// A pointer event from a tab bar. Indices refer to the original item order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabBarEvent {
  /// The pointer selected an enabled tab.
  Selected(usize),
  /// The pointer entered an enabled tab.
  Hovered(usize),
}

/// A horizontal tab selector with a persistent active tab.
///
/// # Examples
///
/// ```rust
/// use tg_service_ui::{TabBar, TabBarItem, UiHost};
///
/// let mut host = UiHost::new();
/// let mut tabs = TabBar::new(&mut host, vec![TabBarItem::new("A"), TabBarItem::new("B")],
///   Default::default());
/// assert_eq!(tabs.active(), Some(0));
/// assert_eq!(tabs.select_next(), Some(1));
/// tabs.dispose(&mut host);
/// assert!(host.hit_areas().is_empty());
/// ```
pub struct TabBar {
  tabs: Vec<TabBarItem>,
  style: TabBarStyle,
  slots: StripFocus,
}

impl TabBar {
  /// Create a tab bar with the first enabled tab selected.
  ///
  /// # Arguments
  ///
  /// * `host` - The owner of the new hit areas.
  /// * `tabs` - Items in logical order.
  /// * `style` - Colors and decorations of the strip.
  pub fn new(host: &mut UiHost, tabs: Vec<TabBarItem>, style: TabBarStyle) -> Self {
    let mut bar = Self {
      tabs: Vec::new(),
      style,
      slots: StripFocus::default(),
    };
    bar.set_tabs(host, tabs);
    bar
  }

  /// Replace the tabs, preserving the active index if it stays eligible.
  pub fn set_tabs(&mut self, host: &mut UiHost, tabs: Vec<TabBarItem>) {
    self
      .slots
      .replace(host, tabs.len(), |index| tabs[index].enabled);
    self.tabs = tabs;
  }

  /// Return the active enabled tab.
  pub fn active(&self) -> Option<usize> {
    self.slots.focus.current()
  }

  /// Activate the requested tab if it exists and is enabled.
  pub fn select(&mut self, index: usize) -> bool {
    self.tabs.get(index).is_some_and(|tab| tab.enabled) && self.slots.focus.focus(index).is_some()
  }

  /// Activate the next enabled tab, wrapping at the end.
  pub fn select_next(&mut self) -> Option<usize> {
    self
      .slots
      .focus
      .next_matching(|index| self.tabs[index].enabled)
  }

  /// Activate the previous enabled tab, wrapping at the beginning.
  pub fn select_prev(&mut self) -> Option<usize> {
    self
      .slots
      .focus
      .prev_matching(|index| self.tabs[index].enabled)
  }

  /// Emit hover and completed left-click events for enabled tabs.
  pub fn handle_hit_events(&mut self, events: &[EventEnvelope<HitAreaEvent>]) -> Vec<TabBarEvent> {
    let mut output = Vec::new();
    for event in events.iter().map(|event| event.payload) {
      let Some((index, click)) = self.slots.target(event) else {
        continue;
      };
      if click {
        if self.select(index) {
          output.push(TabBarEvent::Selected(index));
        }
      } else if self.tabs[index].enabled {
        output.push(TabBarEvent::Hovered(index));
      }
    }
    output
  }

  /// Remove hit areas and empty the tab bar.
  pub fn dispose(&mut self, host: &mut UiHost) {
    self.set_tabs(host, Vec::new());
  }

  /// Draw labels and underline the active tab when a second row is available.
  ///
  /// Return one layer-local label rectangle per tab in logical order. An undrawn
  /// tab has an empty rectangle.
  ///
  /// # Arguments
  ///
  /// * `host` - The owner of the tab bar's hit areas.
  /// * `ctx` - Drawing services and writing direction.
  /// * `layer` - Target layer.
  /// * `bounds` - Available layer-local rectangle.
  pub fn render(
    &self,
    host: &mut UiHost,
    ctx: &mut UiRenderContext<'_>,
    layer: LayerId,
    bounds: Rect,
  ) -> Vec<Rect> {
    let direction = ctx.text_direction;
    let lines = self
      .tabs
      .iter()
      .enumerate()
      .map(|(index, tab)| {
        let fg = if !tab.enabled {
          self.style.disabled_fg
        } else if self.active() == Some(index) {
          self.style.active_fg
        } else {
          self.style.normal_fg
        };
        single_line(
          &tab.label,
          tab.rich_params.as_ref(),
          fg,
          direction,
          TextMode::Auto,
        )
      })
      .collect();
    let separator = if direction == TextDirection::Rtl {
      mirror_affix(&self.style.separator)
    } else {
      self.style.separator.clone()
    };
    let separator = single_line(
      &separator,
      None,
      self.style.normal_fg,
      TextDirection::Ltr,
      TextMode::Plain,
    );
    let rects = draw_strip(
      ctx,
      layer,
      bounds,
      lines,
      Some(&separator),
      0,
      self.style.centered,
    );
    for (index, &rect) in rects.iter().enumerate() {
      let marker = Rect {
        y: rect.y + 1,
        ..rect
      };
      if marker.y < bounds.y.saturating_add(bounds.height)
        && let Some(marker) = visible_layer_rect(ctx, layer, Some(marker))
      {
        let active = self.active() == Some(index);
        let glyph = if active {
          single_cell(self.style.underline_ch)
        } else {
          ' '
        };
        let style = TextStyle {
          foreground: active.then_some(self.style.underline_fg),
          ..Default::default()
        };
        ctx.render.draw_filled_rect_styled(
          ctx.layers,
          layer,
          marker.x,
          marker.y,
          marker.width,
          1,
          glyph,
          style,
        );
      }
    }
    self
      .slots
      .register(host, ctx, layer, &rects, |index| self.tabs[index].enabled);
    rects
  }
}

#[derive(Default)]
struct StripFocus {
  areas: Vec<HitAreaId>,
  focus: FocusRing,
}

impl StripFocus {
  fn replace(&mut self, host: &mut UiHost, len: usize, enabled: impl Fn(usize) -> bool) {
    let registry = host.hit_areas_mut();
    for id in self.areas.drain(..) {
      registry.remove(id);
    }
    self
      .areas
      .resize_with(len, || registry.create(HitAreaOptions::new()));
    self.focus.set_wrap(true);
    self.focus.set_len(len);
    self.recover(enabled);
  }

  fn recover(&mut self, enabled: impl Fn(usize) -> bool) {
    if self.focus.current().is_none_or(|index| !enabled(index))
      && self.focus.next_matching(enabled).is_none()
    {
      self.focus.clear_focus();
    }
  }

  fn target(&self, event: HitAreaEvent) -> Option<(usize, bool)> {
    let click = match event {
      HitAreaEvent::HoverEnter { .. } => false,
      HitAreaEvent::Click {
        button: MouseButton::Left,
        ..
      } => true,
      _ => return None,
    };
    self
      .areas
      .binary_search(&event.id())
      .ok()
      .map(|index| (index, click))
  }

  fn register(
    &self,
    host: &mut UiHost,
    ctx: &UiRenderContext<'_>,
    layer: LayerId,
    rects: &[Rect],
    enabled: impl Fn(usize) -> bool,
  ) {
    for (index, (&rect, &area)) in rects.iter().zip(&self.areas).enumerate() {
      if rect.width != 0 && enabled(index) {
        host
          .hit_areas_mut()
          .register_rect(area, layer, rect, ctx.layers);
      }
    }
  }
}

fn single_line(
  text: &str,
  params: Option<&RichTextParams>,
  fg: TextColor,
  direction: TextDirection,
  mode: TextMode,
) -> LayoutLine {
  let sanitized: String = text
    .chars()
    .map(|ch| if ch.is_control() { ' ' } else { ch })
    .collect();
  let mut draw = DrawTextParams::new(0, 0, sanitized);
  draw.text_mode = mode;
  draw.text_direction = direction;
  draw.fg = Some(fg);
  draw.params = params.cloned();
  draw.wrap_mode = TextWrapMode::None;
  layout_text_lines(&draw)
    .into_iter()
    .next()
    .unwrap_or_default()
}

fn draw_strip(
  ctx: &mut UiRenderContext<'_>,
  layer: LayerId,
  bounds: Rect,
  mut lines: Vec<LayoutLine>,
  separator: Option<&LayoutLine>,
  gap: u16,
  centered: bool,
) -> Vec<Rect> {
  let mut rects = vec![Rect::default(); lines.len()];
  let row = Rect {
    height: bounds.height.min(1),
    ..bounds
  };
  let Some(clip) = visible_layer_rect(ctx, layer, Some(row)) else {
    return rects;
  };
  let gap = usize::from(gap) + separator.map_or(0, |line| line.width);
  let width = lines
    .iter()
    .map(|line| line.width)
    .fold(0usize, usize::saturating_add)
    .saturating_add(gap.saturating_mul(lines.len().saturating_sub(1)));
  let free = usize::from(bounds.width).saturating_sub(width);
  let rtl = ctx.text_direction == TextDirection::Rtl;
  let offset = if centered {
    free / 2
  } else if rtl {
    free
  } else {
    0
  };
  let overflow = if rtl {
    width.saturating_sub(usize::from(bounds.width))
  } else {
    0
  };
  let mut x = i64::from(bounds.x) + offset as i64 - i64::try_from(overflow).unwrap_or(i64::MAX);
  for slot in 0..lines.len() {
    let index = if rtl { lines.len() - 1 - slot } else { slot };
    if slot > 0 {
      if let Some(separator) = separator {
        draw_clipped_line(ctx, layer, clip, x, separator.clone());
      }
      x = x.saturating_add(i64::try_from(gap).unwrap_or(i64::MAX));
    }
    let line = std::mem::take(&mut lines[index]);
    let width = i64::try_from(line.width).unwrap_or(i64::MAX);
    rects[index] = draw_clipped_line(ctx, layer, clip, x, line);
    x = x.saturating_add(width);
  }
  rects
}

fn draw_clipped_line(
  ctx: &mut UiRenderContext<'_>,
  layer: LayerId,
  clip: Rect,
  mut x: i64,
  line: LayoutLine,
) -> Rect {
  let mut clipped = LayoutLine::default();
  let mut left = None;
  for item in line.items {
    let end = x.saturating_add(i64::try_from(item.width).unwrap_or(i64::MAX));
    if end > i64::from(clip.x) + i64::from(clip.width) {
      break;
    }
    if x >= i64::from(clip.x) && (item.width != 0 || left.is_some()) {
      left.get_or_insert(x as u16);
      clipped.width += item.width;
      clipped.items.push(item);
    }
    x = end;
  }
  let Some(x) = left else {
    return Rect::default();
  };
  let rect = Rect {
    x,
    y: clip.y,
    width: clipped.width as u16,
    height: 1,
  };
  if ctx.render.draw_layout_lines(
    ctx.layers,
    layer,
    x.into(),
    clip.y.into(),
    TextAlign::Left,
    &[clipped],
  ) {
    rect
  } else {
    Rect::default()
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::MouseEventKind;
  use crate::scaffold::tests::{pointer, rect, row, with_context};

  #[test]
  fn progress_resolves_logical_origins_preview_colors_and_center() {
    for (direction, start, end) in [
      (TextDirection::Ltr, "CCPP....", "....PPCC"),
      (TextDirection::Rtl, "....PPCC", "CCPP...."),
    ] {
      with_context(20, 5, direction, |ctx, layer| {
        let area = rect(0, 0, 8, 1);
        let mut bar = ProgressBar::new(ProgressBarStyle {
          completed: ProgressSegmentStyle::new('C', foreground(TerminalColor::Green)),
          preview: ProgressSegmentStyle::new('P', foreground(TerminalColor::Yellow)),
          remaining: ProgressSegmentStyle::new('.', TextStyle::default()),
          ..Default::default()
        });
        bar.render(ctx, layer, area, 0.25, Some(0.5));
        assert_eq!(row(ctx, layer, area), start);
        let preview_column = if direction == TextDirection::Ltr {
          2
        } else {
          4
        };
        assert_eq!(
          ctx
            .layers
            .layer_cell(layer, preview_column, 0)
            .unwrap()
            .style,
          foreground(TerminalColor::Yellow)
        );
        bar.style.origin = ProgressFillOrigin::End;
        bar.render(ctx, layer, area, 0.25, Some(0.5));
        assert_eq!(row(ctx, layer, area), end);
        bar.style.origin = ProgressFillOrigin::Center;
        bar.render(ctx, layer, area, 0.25, Some(0.5));
        assert_eq!(row(ctx, layer, area), "..PCCP..");
        bar.render(ctx, layer, area, 2.0, Some(-1.0));
        assert_eq!(row(ctx, layer, area), "CCCCCCCC");
      });
    }
  }

  #[test]
  fn indeterminate_progress_wraps_and_accepts_empty_bounds() {
    with_context(20, 5, TextDirection::Ltr, |ctx, layer| {
      let bar = ProgressBar::new(ProgressBarStyle {
        completed: ProgressSegmentStyle::new('C', TextStyle::default()),
        remaining: ProgressSegmentStyle::new('.', TextStyle::default()),
        indeterminate_width: 3,
        ..Default::default()
      });
      let area = rect(0, 0, 8, 1);
      bar.render_indeterminate(ctx, layer, area, 0.875);
      assert_eq!(row(ctx, layer, area), "CC.....C");
      bar.render_indeterminate(ctx, layer, area, 1.0);
      bar.render_indeterminate(ctx, layer, rect(0, 0, 0, 1), f32::NAN);
      bar.render(ctx, layer, rect(0, 0, 0, 1), f32::NAN, None);
      assert_eq!(row(ctx, layer, area), "CCC.....");
    });
  }

  #[test]
  fn buttons_skip_disabled_and_activate_only_on_paired_left_clicks() {
    with_context(32, 5, TextDirection::Ltr, |ctx, layer| {
      let mut host = UiHost::new();
      let mut buttons = ButtonRow::new(
        &mut host,
        vec![
          ActionButton::new("First"),
          ActionButton::new("Off").with_enabled(false),
          ActionButton::new("f%<b>Last</b>"),
        ],
        Default::default(),
      );
      assert_eq!(buttons.focus_next(), Some(2));
      assert_eq!(buttons.focus_prev(), Some(0));
      assert!(!buttons.focus_index(1));
      host.begin_render();
      let rects = buttons.render(&mut host, ctx, layer, rect(0, 0, 32, 1), 1);
      assert_eq!(row(ctx, layer, rects[2]), "[ Last ]");
      assert!(
        ctx
          .layers
          .layer_cell(layer, rects[2].x + 2, 0)
          .unwrap()
          .style
          .bold
      );
      assert_eq!(
        host.hit_areas().registered_rect(buttons.slots.areas[1]),
        None
      );
      let point = (rects[2].x, rects[2].y);
      let send =
        |host: &mut UiHost, kind, button| host.handle_pointer(&pointer(ctx, kind, button, point));
      assert_eq!(
        buttons.handle_hit_events(&send(&mut host, MouseEventKind::Move, None)),
        vec![ButtonRowEvent::Hovered(2)]
      );
      assert_eq!(buttons.activate_selected(), Some(2));
      for (kind, button) in [
        (MouseEventKind::Release, MouseButton::Left),
        (MouseEventKind::Press, MouseButton::Right),
        (MouseEventKind::Release, MouseButton::Right),
        (MouseEventKind::Press, MouseButton::Left),
      ] {
        assert!(
          buttons
            .handle_hit_events(&send(&mut host, kind, Some(button)))
            .is_empty()
        );
      }
      assert_eq!(
        buttons.handle_hit_events(&send(
          &mut host,
          MouseEventKind::Release,
          Some(MouseButton::Left)
        )),
        vec![ButtonRowEvent::Activated(2)]
      );
      assert!(buttons.set_enabled(2, false));
      assert_eq!(buttons.selected(), Some(0));
      buttons.dispose(&mut host);
      assert!(host.hit_areas().is_empty());
    });
  }

  #[test]
  fn button_rtl_reorders_slots_and_mirrors_the_affixes() {
    with_context(32, 5, TextDirection::Rtl, |ctx, layer| {
      let mut host = UiHost::new();
      let buttons = ButtonRow::new(
        &mut host,
        vec![ActionButton::new("A"), ActionButton::new("B")],
        ActionButtonStyle {
          left_cap: "{ ".into(),
          right_cap: " ]".into(),
          ..Default::default()
        },
      );
      let rects = buttons.render(&mut host, ctx, layer, rect(0, 0, 32, 1), 1);
      assert!(rects[0].x > rects[1].x);
      assert_eq!(row(ctx, layer, rects[0]), "[ A }");
      assert_eq!(row(ctx, layer, rects[1]), "[ B }");
    });
  }

  #[test]
  fn tabs_skip_disabled_render_rich_labels_and_change_using_paired_clicks() {
    with_context(30, 5, TextDirection::Rtl, |ctx, layer| {
      let mut host = UiHost::new();
      let mut tabs = TabBar::new(
        &mut host,
        vec![
          TabBarItem::new("f%<b>One</b>"),
          TabBarItem::new("Off").with_enabled(false),
          TabBarItem::new("Three"),
        ],
        TabBarStyle {
          centered: false,
          ..Default::default()
        },
      );
      assert_eq!(tabs.select_next(), Some(2));
      assert_eq!(tabs.select_prev(), Some(0));
      host.begin_render();
      let rects = tabs.render(&mut host, ctx, layer, rect(0, 0, 30, 2));
      assert_eq!(rects[0].x + rects[0].width, 30);
      assert!(rects[0].x > rects[1].x && rects[1].x > rects[2].x);
      assert_eq!(row(ctx, layer, rects[0]), "One");
      assert!(
        ctx
          .layers
          .layer_cell(layer, rects[0].x, 0)
          .unwrap()
          .style
          .bold
      );
      assert_eq!(row(ctx, layer, Rect { y: 1, ..rects[0] }), "───");
      let point = (rects[2].x, rects[2].y);
      let events = host.handle_pointer(&pointer(
        ctx,
        MouseEventKind::Press,
        Some(MouseButton::Left),
        point,
      ));
      assert_eq!(
        tabs.handle_hit_events(&events),
        vec![TabBarEvent::Hovered(2)]
      );
      assert_eq!(tabs.active(), Some(0));
      let events = host.handle_pointer(&pointer(
        ctx,
        MouseEventKind::Release,
        Some(MouseButton::Left),
        point,
      ));
      assert_eq!(
        tabs.handle_hit_events(&events),
        vec![TabBarEvent::Selected(2)]
      );
      assert_eq!(tabs.active(), Some(2));
      host.begin_render();
      tabs.render(&mut host, ctx, layer, rect(0, 0, 30, 2));
      assert_eq!(row(ctx, layer, Rect { y: 1, ..rects[0] }), "   ");
      assert_eq!(row(ctx, layer, Rect { y: 1, ..rects[2] }), "─────");
      tabs.dispose(&mut host);
      assert!(host.hit_areas().is_empty());
    });
  }
}
