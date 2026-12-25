//! A list of selectable rows with shared keyboard focus and pointer hit areas.

use std::cell::Cell;
use std::ops::Range;

use tg_core_unicode::{grapheme_columns, mirror_char};
use tg_service_rich_text::RichTextService;
use tg_service_text_layout::{
  LayoutLine, TextWrapMode, layout_rich_text_segments, layout_text_lines,
};

use crate::{
  DrawTextParams, EventEnvelope, FocusRing, HitAreaEvent, HitAreaId, HitAreaOptions,
  HitAreaRegistry, LayerId, LayoutService, MouseButton, Rect, RichTextParams, TerminalColor,
  TextAlign, TextColor, TextDirection, TextMode, UiHost, UiRenderContext,
};

/// The horizontal placement of menu rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuListAlign {
  /// Use the caller's layer-local starting column.
  Left,
  /// Center each row in the unit viewport.
  Center,
  /// Align each row to the physical right edge of the unit viewport, inset by `origin_x`.
  Right,
  /// Align each row to the logical start edge of the active writing direction, inset by `origin_x`.
  Start,
  /// Align each row to the logical end edge of the active writing direction, inset by `origin_x`.
  End,
}

/// A single row of a menu.
///
/// # Fields
///
/// * `label` - Row text rendered in [`TextMode::Auto`] (plain by default, or rich with `f%`).
/// * `rich_params` - Optional substitutions shared by the label and displayed value.
/// * `value` - An optional value whose enabled row offers previous and next steps.
/// * `enabled` - Whether the row accepts focus and activation.
/// * `selected_fg` - The optional per-item focus color.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuListItem {
  /// Row text rendered in [`TextMode::Auto`] (plain by default, or rich with `f%`).
  pub label: String,
  /// Named substitutions for the rich portions of this row.
  pub rich_params: Option<RichTextParams>,
  /// Displayed value in [`TextMode::Auto`], or `None` for an ordinary row.
  pub value: Option<String>,
  /// Whether the row is selectable.
  pub enabled: bool,
  /// A foreground color used when this row is selected.
  pub selected_fg: Option<TextColor>,
}

impl MenuListItem {
  /// Create an enabled item using the menu's focus color.
  pub fn new(label: impl Into<String>) -> Self {
    Self {
      label: label.into(),
      rich_params: None,
      value: None,
      enabled: true,
      selected_fg: None,
    }
  }

  /// Supply substitutions for both the label and the value in [`TextMode::Auto`].
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_ui::{MenuListItem, RichTextParams};
  ///
  /// let mut params = RichTextParams::default();
  /// params.values.insert("unit".into(), "Hz".into());
  /// let item = MenuListItem::new("f%Rate ({value:unit})").with_rich_params(params);
  /// assert_eq!(item.rich_params.unwrap().values["unit"], "Hz");
  /// ```
  pub fn with_rich_params(mut self, params: RichTextParams) -> Self {
    self.rich_params = Some(params);
    self
  }

  /// Display a value with previous and next arrows when the row is enabled.
  ///
  /// The caller owns the available choices and supplies the new value after a step.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_ui::MenuListItem;
  ///
  /// let item = MenuListItem::new("Quality").with_value("f%<b>High</b>");
  /// assert_eq!(item.value.as_deref(), Some("f%<b>High</b>"));
  /// ```
  pub fn with_value(mut self, value: impl Into<String>) -> Self {
    self.value = Some(value.into());
    self
  }

  fn can_step(&self) -> bool {
    self.enabled && self.value.is_some()
  }

  /// Set whether the item can be selected.
  pub fn with_enabled(mut self, enabled: bool) -> Self {
    self.enabled = enabled;
    self
  }

  /// Override the foreground used for this item's selection.
  pub fn with_selected_fg(mut self, foreground: TextColor) -> Self {
    self.selected_fg = Some(foreground);
    self
  }
}

/// The appearance and spacing of a menu.
///
/// # Fields
///
/// * `selected_prefix` - Text before a selected label.
/// * `selected_suffix` - Text after a selected label.
/// * `selected_fg` - Default selected foreground.
/// * `disabled_fg` - Disabled foreground.
/// * `normal_fg` - Unselected foreground or the terminal default.
/// * `value_separator` - Literal separator between the label and value controls.
/// * `value_left_arrow` - Previous-step marker in left-to-right order.
/// * `value_right_arrow` - Next-step marker in left-to-right order.
/// * `value_fg` - Optional base color for the value, falling back to the row's foreground.
/// * `align` - Horizontal alignment.
/// * `row_gap` - Empty rows inserted between items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuListStyle {
  /// Text before a selected label.
  pub selected_prefix: String,
  /// Text after a selected label.
  pub selected_suffix: String,
  /// Default selected foreground.
  pub selected_fg: TextColor,
  /// Disabled foreground.
  pub disabled_fg: TextColor,
  /// Unselected foreground or the terminal default.
  pub normal_fg: Option<TextColor>,
  /// Literal separator, mirrored along with the arrows in right-to-left layouts.
  pub value_separator: String,
  /// Previous-step marker, mirrored to the right of the value in RTL.
  pub value_left_arrow: String,
  /// Next-step marker, mirrored to the left of the value in RTL.
  pub value_right_arrow: String,
  /// Base foreground for the value, overridden by its inline rich colors.
  pub value_fg: Option<TextColor>,
  /// Horizontal alignment.
  pub align: MenuListAlign,
  /// Empty rows between consecutive items.
  pub row_gap: u16,
}

impl Default for MenuListStyle {
  fn default() -> Self {
    Self {
      selected_prefix: "❯ ".into(),
      selected_suffix: " ❮".into(),
      selected_fg: TextColor::Terminal(TerminalColor::BrightCyan),
      disabled_fg: TextColor::Rgb {
        r: 85,
        g: 87,
        b: 83,
      },
      normal_fg: None,
      value_separator: ": ".into(),
      value_left_arrow: "❮ ".into(),
      value_right_arrow: " ❯".into(),
      value_fg: None,
      align: MenuListAlign::Center,
      row_gap: 0,
    }
  }
}

/// An item interaction reported by a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuListEvent {
  /// Pointer entry moved focus to the item at this index.
  Hovered(usize),
  /// A primary left-button click activated the item at this index.
  Activated(usize),
  /// Request the previous value via the visual left arrow in LTR or right arrow in RTL.
  StepPrev(usize),
  /// Request the next value via the visual right arrow in LTR or left arrow in RTL.
  StepNext(usize),
}

struct RowAreas {
  body: HitAreaId,
  // set_item_enabled has no host. Reconcile the two logical steps on the next render.
  steps: Cell<Option<[HitAreaId; 2]>>,
}

impl RowAreas {
  fn sync_steps(&self, registry: &mut HitAreaRegistry, enabled: bool) {
    match (enabled, self.steps.get()) {
      (true, None) => self.steps.set(Some(std::array::from_fn(|_| {
        registry.create(HitAreaOptions::default())
      }))),
      (false, Some(ids)) => {
        for id in ids {
          registry.remove(id);
        }
        self.steps.set(None);
      }
      _ => {}
    }
  }
}

/// A menu with wrapping keyboard navigation, row hit areas, and optional value controls.
///
/// Use the same [`UiHost`] throughout the menu's lifetime. Call [`Self::dispose`]
/// when removing the menu while that host stays alive.
pub struct MenuList {
  items: Vec<MenuListItem>,
  style: MenuListStyle,
  focus: FocusRing,
  areas: Vec<RowAreas>,
}

impl MenuList {
  /// Allocate hit areas and select the first enabled item, if any.
  ///
  /// # Arguments
  ///
  /// * `host` - The host that will own the menu's hit areas.
  /// * `items` - Rows in display order.
  /// * `style` - The appearance and spacing of the rows.
  pub fn new(host: &mut UiHost, items: Vec<MenuListItem>, style: MenuListStyle) -> Self {
    let mut menu = Self {
      items: Vec::new(),
      style,
      focus: FocusRing::new(0, true),
      areas: Vec::new(),
    };
    menu.set_items(host, items);
    menu
  }

  /// Replace menu rows, reusing hit area identities for existing slots.
  ///
  /// Preserve the selected label when possible, preferring its existing slot among
  /// duplicate labels. Otherwise fall back to the previous slot. If the resulting
  /// slot is disabled, advance to the next enabled slot, wrapping as needed.
  pub fn set_items(&mut self, host: &mut UiHost, items: Vec<MenuListItem>) {
    let previous = self.selected().map(|index| {
      let label = &self.items[index].label;
      if items.get(index).is_some_and(|item| &item.label == label) {
        index
      } else {
        items
          .iter()
          .enumerate()
          .filter(|(_, item)| &item.label == label)
          .min_by_key(|(_, item)| !item.enabled)
          .map_or(index, |(index, _)| index)
      }
    });
    let len = items.len();
    let registry = host.hit_areas_mut();
    for row in self.areas.drain(len.min(self.areas.len())..) {
      registry.remove(row.body);
      row.sync_steps(registry, false);
    }
    self.areas.resize_with(len, || RowAreas {
      body: registry.create(HitAreaOptions::default()),
      steps: Cell::new(None),
    });
    for (row, item) in self.areas.iter().zip(&items) {
      row.sync_steps(registry, item.can_step());
    }
    self.items = items;

    self.focus.set_len(len);
    self.focus.clear_focus();
    if let Some(previous) = previous {
      self.focus.focus(previous);
    }
    self.ensure_enabled_focus();
  }

  /// Change the item's eligibility and report whether the index exists.
  ///
  /// Focus and keyboard commands reflect the change immediately. The next visible
  /// render creates or releases the value row's arrow areas on the owning host.
  pub fn set_item_enabled(&mut self, index: usize, enabled: bool) -> bool {
    let Some(item) = self.items.get_mut(index) else {
      return false;
    };
    item.enabled = enabled;
    self.ensure_enabled_focus();
    true
  }

  /// Borrow the current menu items in display order.
  pub fn items(&self) -> &[MenuListItem] {
    &self.items
  }

  /// Return the selected enabled item, if any.
  pub fn selected(&self) -> Option<usize> {
    self.focus.current()
  }

  /// Return the hit area identity for an existing item slot.
  pub fn hit_area_id(&self, index: usize) -> Option<HitAreaId> {
    self.areas.get(index).map(|row| row.body)
  }

  /// Return the total row count including internal gaps, saturating at `u16::MAX`.
  pub fn height(&self) -> u16 {
    let count = self.items.len();
    let gaps = count
      .saturating_sub(1)
      .saturating_mul(usize::from(self.style.row_gap));
    u16::try_from(count.saturating_add(gaps)).unwrap_or(u16::MAX)
  }

  /// Focus an enabled item, returning whether the index accepted focus.
  pub fn focus_index(&mut self, index: usize) -> bool {
    self.items.get(index).is_some_and(|item| item.enabled) && self.focus.focus(index).is_some()
  }

  /// Focus the next enabled item, wrapping at the end of the list.
  pub fn focus_next(&mut self) -> Option<usize> {
    self.focus.next_matching(|index| self.items[index].enabled)
  }

  /// Focus the previous enabled item, wrapping at the start of the list.
  pub fn focus_prev(&mut self) -> Option<usize> {
    self.focus.prev_matching(|index| self.items[index].enabled)
  }

  /// Return the selected index for keyboard activation.
  pub fn activate_selected(&self) -> Option<usize> {
    self.selected()
  }

  /// Return the focused, enabled value row for a previous-value command.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_ui::{MenuList, MenuListItem, UiHost};
  ///
  /// let mut host = UiHost::new();
  /// let item = MenuListItem::new("Rate").with_value("60");
  /// let mut menu = MenuList::new(&mut host, vec![item], Default::default());
  /// assert_eq!(menu.step_prev(), Some(0));
  /// menu.set_item_enabled(0, false);
  /// assert_eq!(menu.step_prev(), None);
  /// ```
  pub fn step_prev(&self) -> Option<usize> {
    self
      .selected()
      .filter(|&index| self.items[index].can_step())
  }

  /// Return the focused, enabled value row for a next-value command.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_ui::{MenuList, MenuListItem, UiHost};
  ///
  /// let mut host = UiHost::new();
  /// let rows = vec![MenuListItem::new("Apply"), MenuListItem::new("Rate").with_value("60")];
  /// let mut menu = MenuList::new(&mut host, rows, Default::default());
  /// assert_eq!(menu.step_next(), None);
  /// menu.focus_next();
  /// assert_eq!(menu.step_next(), Some(1));
  /// ```
  pub fn step_next(&self) -> Option<usize> {
    self
      .selected()
      .filter(|&index| self.items[index].can_step())
  }

  /// Process pointer entry and left clicks for this menu in event order.
  ///
  /// Emit [`MenuListEvent::Hovered`] only when an enabled row gains focus through
  /// pointer entry, including entry on an arrow. An arrow click emits only its logical
  /// step event. A click elsewhere on the row emits [`MenuListEvent::Activated`].
  pub fn handle_hit_events(
    &mut self,
    events: &[EventEnvelope<HitAreaEvent>],
  ) -> Vec<MenuListEvent> {
    let mut output = Vec::new();
    for envelope in events {
      match envelope.payload {
        HitAreaEvent::HoverEnter { id, .. } => {
          if let Some((index, _)) = self.hit_action(id)
            && self.selected() != Some(index)
            && self.focus_index(index)
          {
            output.push(MenuListEvent::Hovered(index));
          }
        }
        HitAreaEvent::Click {
          id,
          button: MouseButton::Left,
          ..
        } => {
          if let Some((index, action)) = self.hit_action(id)
            && self.focus_index(index)
          {
            output.push(action);
          }
        }
        _ => {}
      }
    }
    output
  }

  fn hit_action(&self, id: HitAreaId) -> Option<(usize, MenuListEvent)> {
    if let Ok(index) = self.areas.binary_search_by_key(&id, |row| row.body) {
      return Some((index, MenuListEvent::Activated(index)));
    }
    self.areas.iter().enumerate().find_map(|(index, row)| {
      let [prev, next] = row.steps.get()?;
      if id == prev {
        Some((index, MenuListEvent::StepPrev(index)))
      } else if id == next {
        Some((index, MenuListEvent::StepNext(index)))
      } else {
        None
      }
    })
  }

  /// Draw the visible rows and register the exact rectangles of enabled rows.
  ///
  /// Return the nonempty drawn rectangles in display order, including disabled rows.
  /// Coordinates are layer-local. Clip at whole grapheme boundaries and render control
  /// characters as spaces to keep every label on one line.
  ///
  /// # Arguments
  ///
  /// * `host` - The host used when creating the menu.
  /// * `ctx` - The shared rendering context for the current unit.
  /// * `layer` - The target slice for text and hit geometry.
  /// * `origin_x` - The first column when using left alignment.
  /// * `origin_y` - The first row of the menu in the slice.
  pub fn render(
    &self,
    host: &mut UiHost,
    ctx: &mut UiRenderContext<'_>,
    layer: LayerId,
    origin_x: u16,
    origin_y: u16,
  ) -> Vec<Rect> {
    let Some(geometry) = ctx.layers.layer_geometry(layer) else {
      return Vec::new();
    };
    let Some(slice) = ctx.layers.layer(layer) else {
      return Vec::new();
    };
    let clip = geometry.physical_clip;
    let (layer_x, layer_y) = geometry.content_origin;
    let columns = visible_axis(
      i32::from(clip.x)..i32::from(clip.x) + i32::from(clip.width),
      i32::from(ctx.viewport.x)..i32::from(ctx.viewport.x) + i32::from(ctx.viewport.width),
      slice.spec.source_x,
      slice.buffer.width(),
      layer_x,
    );
    let rows = visible_axis(
      i32::from(clip.y)..i32::from(clip.y) + i32::from(clip.height),
      i32::from(ctx.viewport.y)..i32::from(ctx.viewport.y) + i32::from(ctx.viewport.height),
      slice.spec.source_y,
      slice.buffer.height(),
      layer_y,
    );

    let step = usize::from(self.style.row_gap) + 1;
    let mut drawn = Vec::new();
    for (index, (item, areas)) in self.items.iter().zip(&self.areas).enumerate() {
      let y = usize::from(origin_y).saturating_add(index.saturating_mul(step));
      let Ok(y) = u16::try_from(y) else {
        break;
      };
      if i32::from(y) >= rows.end {
        break;
      }
      if i32::from(y) < rows.start {
        continue;
      }
      if item.value.is_some() {
        areas.sync_steps(host.hit_areas_mut(), item.enabled);
      }
      let row = self.layout_row(index, item, ctx.text_direction);
      let row_width = u16::try_from(row.line.width).unwrap_or(u16::MAX);
      let viewport_offset = i32::from(ctx.viewport.x) - layer_x;
      let row_x = match self.style.align {
        MenuListAlign::Left => i32::from(origin_x),
        MenuListAlign::Center => viewport_offset + i32::from(ctx.center_x(row_width)),
        MenuListAlign::Right => {
          viewport_offset
            + i32::from(ctx.resolve_x(LayoutService::ALIGN_RIGHT, row_width, origin_x))
        }
        MenuListAlign::Start => {
          viewport_offset
            + i32::from(ctx.resolve_x(LayoutService::ALIGN_START, row_width, origin_x))
        }
        MenuListAlign::End => {
          viewport_offset + i32::from(ctx.resolve_x(LayoutService::ALIGN_END, row_width, origin_x))
        }
      };
      if let Some((clipped, x, width)) = clip_layout_line(row.line, row_x, &columns)
        && ctx.render.draw_layout_lines(
          ctx.layers,
          layer,
          i32::from(x),
          i32::from(y),
          TextAlign::Left,
          std::slice::from_ref(&clipped),
        )
      {
        let rect = Rect {
          x,
          y,
          width,
          height: 1,
        };
        if item.enabled {
          let registry = host.hit_areas_mut();
          registry.register_rect(areas.body, layer, rect, ctx.layers);
          // Later registrations on the same layer win, so an arrow cannot also activate the row.
          if let Some([prev, next]) = areas.steps.get() {
            for (id, span) in [(prev, row.prev), (next, row.next)] {
              if let Some(arrow) = clipped_arrow(span, row_x, rect) {
                registry.register_rect(id, layer, arrow, ctx.layers);
              }
            }
          }
        }
        drawn.push(rect);
      }
    }
    drawn
  }

  /// Release the hit areas and empty the menu so it can be safely reused.
  pub fn dispose(&mut self, host: &mut UiHost) {
    self.set_items(host, Vec::new());
  }

  fn ensure_enabled_focus(&mut self) {
    if self
      .selected()
      .is_none_or(|index| !self.items[index].enabled)
      && self.focus_next().is_none()
    {
      self.focus.clear_focus();
    }
  }

  /// Compose visual runs and retain the logical step spans before clipping.
  ///
  /// # Arguments
  ///
  /// * `index` - Row index used for focus styling.
  /// * `item` - Label and optional value to lay out.
  /// * `direction` - Base direction of each run and the row as a whole.
  fn layout_row(&self, index: usize, item: &MenuListItem, direction: TextDirection) -> RowLayout {
    let (prefix, suffix, fg) = if !item.enabled {
      ("", "", Some(self.style.disabled_fg))
    } else if self.selected() == Some(index) {
      (
        self.style.selected_prefix.as_str(),
        self.style.selected_suffix.as_str(),
        item.selected_fg.or(Some(self.style.selected_fg)),
      )
    } else {
      ("", "", self.style.normal_fg)
    };
    let content = |text: &str, color| {
      layout_single_line(
        text,
        TextMode::Auto,
        item.rich_params.as_ref(),
        color,
        direction,
      )
    };
    let affix = |text: &str| {
      let line = layout_single_line(text, TextMode::Plain, None, fg, TextDirection::Ltr);
      if direction.is_rtl() {
        mirror_affix_line(line)
      } else {
        line
      }
    };
    let (leading, trailing) = if direction.is_rtl() {
      (suffix, prefix)
    } else {
      (prefix, suffix)
    };
    let mut row = RowLayout::default();
    row.append(affix(leading));
    let label = content(&item.label, fg);
    if let Some(value) = &item.value {
      let value = content(value, self.style.value_fg.or(fg));
      let separator = affix(&self.style.value_separator);
      let prev = affix(if item.enabled {
        &self.style.value_left_arrow
      } else {
        ""
      });
      let next = affix(if item.enabled {
        &self.style.value_right_arrow
      } else {
        ""
      });
      match direction {
        TextDirection::Ltr => {
          row.append(label);
          row.append(separator);
          row.prev = row.append(prev);
          row.append(value);
          row.next = row.append(next);
        }
        TextDirection::Rtl => {
          row.next = row.append(next);
          row.append(value);
          row.prev = row.append(prev);
          row.append(separator);
          row.append(label);
        }
      }
    } else {
      row.append(label);
    }
    row.append(affix(trailing));
    row
  }
}

#[derive(Default)]
struct RowLayout {
  line: LayoutLine,
  prev: Range<usize>,
  next: Range<usize>,
}

impl RowLayout {
  fn append(&mut self, part: LayoutLine) -> Range<usize> {
    let start = self.line.width;
    self.line.width = start.saturating_add(part.width);
    self.line.items.extend(part.items);
    start..self.line.width
  }
}

/// Intersect one arrow with the visible, whole-grapheme portion of the row.
///
/// # Arguments
///
/// * `span` - Arrow columns relative to the original, uncut row.
/// * `origin` - Signed row start in layer coordinates.
/// * `visible` - The rectangle actually drawn on the layer.
fn clipped_arrow(span: Range<usize>, origin: i32, visible: Rect) -> Option<Rect> {
  let column = |offset| origin.saturating_add(i32::try_from(offset).unwrap_or(i32::MAX));
  let start = column(span.start).max(i32::from(visible.x));
  let end = column(span.end).min(i32::from(visible.x) + i32::from(visible.width));
  (start < end).then(|| Rect {
    x: start as u16,
    width: (end - start) as u16,
    ..visible
  })
}

fn sanitize_single_line(text: &str) -> String {
  text
    .chars()
    .map(|ch| if ch.is_control() { ' ' } else { ch })
    .collect()
}

/// Lay out one run without wrapping it across menu rows.
///
/// # Arguments
///
/// * `text` - Content or decoration for the row.
/// * `text_mode` - Automatic markup recognition or literal text.
/// * `rich_params` - Shared substitutions for the item's label and value.
/// * `fg` - Base foreground for this run.
/// * `text_direction` - Base writing direction for inline reordering.
fn layout_single_line(
  text: &str,
  text_mode: TextMode,
  rich_params: Option<&RichTextParams>,
  fg: Option<TextColor>,
  text_direction: TextDirection,
) -> LayoutLine {
  if text.is_empty() {
    return LayoutLine::default();
  }
  let mut params = DrawTextParams::new(0, 0, sanitize_single_line(text));
  params.text_mode = text_mode;
  params.fg = fg;
  params.text_direction = text_direction;
  params.wrap_mode = TextWrapMode::None;
  let lines = if rich_params.is_some() {
    // Borrow the substitution maps for both runs instead of cloning a key map per draw.
    let mut rich = RichTextService::new().parse_mode(&params.text, text_mode, rich_params);
    // A substitution can introduce controls after the template has been sanitized.
    for segment in &mut rich.segments {
      if segment.text.chars().any(char::is_control) {
        segment.text = sanitize_single_line(&segment.text);
      }
    }
    layout_rich_text_segments(&rich.segments, &params)
  } else {
    layout_text_lines(&params)
  };
  lines.into_iter().next().unwrap_or_default()
}

fn mirror_affix_line(line: LayoutLine) -> LayoutLine {
  let mut result = LayoutLine::default();
  for mut item in line.items.into_iter().rev() {
    let mirrored: String = item.text.chars().map(mirror_char).collect();
    if mirrored != item.text {
      item.width = grapheme_columns(&mirrored).map(|(_, width)| width).sum();
      item.text = mirrored;
    }
    result.width = result.width.saturating_add(item.width);
    result.items.push(item);
  }
  result
}

// Intersect the layer clip, the unit viewport, and the available backing storage.
fn visible_axis(
  layer: Range<i32>,
  viewport: Range<i32>,
  source: u16,
  extent: u16,
  origin: i32,
) -> Range<i32> {
  let source = i32::from(source);
  let start = (layer.start.max(viewport.start) - origin).max(source);
  let end = (layer.end.min(viewport.end) - origin).min(source + i32::from(extent));
  start..end.min(i32::from(u16::MAX) + 1)
}

fn clip_layout_line(
  line: LayoutLine,
  mut column: i32,
  bounds: &Range<i32>,
) -> Option<(LayoutLine, u16, u16)> {
  let mut clipped = LayoutLine::default();
  let mut start_col = None;
  let mut end_col = 0i32;
  for item in line.items {
    let width = i32::try_from(item.width).unwrap_or(i32::MAX);
    let next = column.saturating_add(width);
    if next > bounds.end {
      break;
    }
    if item.width == 0 {
      if start_col.is_some() && column >= bounds.start {
        clipped.items.push(item);
      }
    } else if column >= bounds.start {
      start_col.get_or_insert(column);
      end_col = next;
      clipped.width = clipped.width.saturating_add(item.width);
      clipped.items.push(item);
    }
    column = next;
  }
  let start = start_col?;
  Some((clipped, start as u16, (end_col - start) as u16))
}
