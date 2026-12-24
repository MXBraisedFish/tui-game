//! A list of selectable rows with shared keyboard focus and pointer hit areas.

use std::ops::Range;

use tg_core_unicode::grapheme_columns;
use tg_service_text_layout::TextMode;

use crate::{
  DrawTextParams, EventEnvelope, FocusRing, HitAreaEvent, HitAreaId, HitAreaOptions, LayerId,
  MouseButton, Rect, TerminalColor, TextColor, UiHost, UiRenderContext,
};

/// The horizontal placement of menu rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuListAlign {
  /// Use the caller's layer-local starting column.
  Left,
  /// Center each row in the unit viewport.
  Center,
}

/// A single row of a menu.
///
/// # Fields
///
/// * `label` - The literal row text.
/// * `enabled` - Whether the row accepts focus and activation.
/// * `selected_fg` - The optional per-item focus color.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuListItem {
  /// Literal text displayed on one row.
  pub label: String,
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
      enabled: true,
      selected_fg: None,
    }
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
}

/// A menu with wrapping keyboard navigation and one hit area per item slot.
///
/// Use the same [`UiHost`] throughout the menu's lifetime. Call [`Self::dispose`]
/// when removing the menu while that host stays alive.
pub struct MenuList {
  items: Vec<MenuListItem>,
  style: MenuListStyle,
  focus: FocusRing,
  areas: Vec<HitAreaId>,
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
    for id in self.areas.drain(len.min(self.areas.len())..) {
      registry.remove(id);
    }
    self
      .areas
      .resize_with(len, || registry.create(HitAreaOptions::default()));
    self.items = items;

    self.focus.set_len(len);
    self.focus.clear_focus();
    if let Some(previous) = previous {
      self.focus.focus(previous);
    }
    self.ensure_enabled_focus();
  }

  /// Change the item's eligibility and report whether the index exists.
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
    self.areas.get(index).copied()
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

  /// Process pointer entry and left clicks for this menu in event order.
  ///
  /// Emit [`MenuListEvent::Hovered`] only when an enabled row gains focus through
  /// pointer entry. Emit [`MenuListEvent::Activated`] on each enabled row's left click.
  pub fn handle_hit_events(
    &mut self,
    events: &[EventEnvelope<HitAreaEvent>],
  ) -> Vec<MenuListEvent> {
    let mut output = Vec::new();
    for envelope in events {
      let event = envelope.payload;
      if let Ok(index) = self.areas.binary_search(&event.id()) {
        match event {
          HitAreaEvent::HoverEnter { .. }
            if self.selected() != Some(index) && self.focus_index(index) =>
          {
            output.push(MenuListEvent::Hovered(index));
          }
          HitAreaEvent::Click {
            button: MouseButton::Left,
            ..
          } if self.focus_index(index) => {
            output.push(MenuListEvent::Activated(index));
          }
          _ => {}
        }
      }
    }
    output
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
    for (index, (item, &area)) in self.items.iter().zip(&self.areas).enumerate() {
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
      let (text, fg) = self.row_text(index, item);
      let x = match self.style.align {
        MenuListAlign::Left => i32::from(origin_x),
        MenuListAlign::Center => {
          let width = grapheme_columns(&text)
            .map(|(_, width)| width)
            .sum::<usize>();
          let width = u16::try_from(width).unwrap_or(u16::MAX);
          i32::from(ctx.viewport.x) - layer_x + i32::from(ctx.center_x(width))
        }
      };
      if let Some((text, x, width)) = clip_text(&text, x, &columns) {
        let mut params = DrawTextParams::new(x, y, text);
        params.text_mode = TextMode::Plain;
        params.fg = fg;
        if ctx.render.draw_text(ctx.layers, layer, &params) {
          let rect = Rect {
            x,
            y,
            width,
            height: 1,
          };
          if item.enabled {
            host
              .hit_areas_mut()
              .register_rect(area, layer, rect, ctx.layers);
          }
          drawn.push(rect);
        }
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

  fn row_text(&self, index: usize, item: &MenuListItem) -> (String, Option<TextColor>) {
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
    let text = [prefix, item.label.as_str(), suffix]
      .into_iter()
      .flat_map(str::chars)
      .map(|ch| if ch.is_control() { ' ' } else { ch })
      .collect();
    (text, fg)
  }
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

fn clip_text<'a>(
  text: &'a str,
  mut column: i32,
  bounds: &Range<i32>,
) -> Option<(&'a str, u16, u16)> {
  let mut start = None;
  let mut byte = 0;
  let mut end = (0, 0);
  for (glyph, width) in grapheme_columns(text) {
    let next = column + width as i32;
    if next > bounds.end {
      break;
    }
    if width != 0 && column >= bounds.start {
      start.get_or_insert((byte, column));
      end = (byte + glyph.len(), next);
    }
    byte += glyph.len();
    column = next;
  }
  let (byte, column) = start?;
  Some((&text[byte..end.0], column as u16, (end.1 - column) as u16))
}
