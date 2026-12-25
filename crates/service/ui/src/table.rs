//! Fixed-height single-line data table and pagination bar.

use std::collections::HashMap;
use std::ops::Range;

use tg_core_unicode::display_width;
use tg_service_text_layout::layout_text_lines;

use crate::{
  BorderStyle, DrawTextParams, EventEnvelope, GridSelection, HitAreaEvent, HitAreaId,
  HitAreaOptions, LayerId, ListSelection, MouseButton, PageWindow, Rect, ScrollDirection,
  TerminalColor, TextAlign, TextColor, TextDirection, TextMode, TextStyle, TextWrapMode, UiHost,
  UiRenderContext,
};

/// How a column participates in horizontal space allocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnWidth {
  /// Reserve this many terminal columns before weight distribution.
  Fixed(u16),
  /// Take a proportional share of the remaining space, treating zero as one.
  Weight(u16),
}

/// Single-line overflow behavior at whole grapheme boundaries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TableOverflow {
  /// Reserve one column for an ellipsis when the text overflows.
  #[default]
  Ellipsis,
  /// Clip without an overflow marker.
  Clip,
}

/// The selectable unit of a table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TableSelectionMode {
  /// Select entire rows, including their internal gaps.
  #[default]
  Row,
  /// Select individual cells, excluding gaps.
  Cell,
}

/// A column in logical reading order.
///
/// # Fields
///
/// * `title` - Header label.
/// * `width` - Preferred allocation.
/// * `min_width` - Minimum when all minima fit.
/// * `align` - Placement within the allocated width.
/// * `overflow` - Clipping rule for header and body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataTableColumn {
  /// Single-line header interpreted with [`TextMode::Auto`].
  pub title: String,
  /// Preferred width or weight.
  pub width: ColumnWidth,
  /// Minimum width in terminal cells.
  pub min_width: u16,
  /// Alignment resolved against the current writing direction.
  pub align: TextAlign,
  /// Clipping rule for all cells of this column.
  pub overflow: TableOverflow,
}

impl DataTableColumn {
  /// Create a start-aligned column with a one-cell minimum and ellipsis overflow.
  pub fn new(title: impl Into<String>, width: ColumnWidth) -> Self {
    Self {
      title: title.into(),
      width,
      min_width: 1,
      align: TextAlign::Start,
      overflow: TableOverflow::Ellipsis,
    }
  }

  /// Lay out one header or value in its allocated display columns.
  ///
  /// # Arguments
  ///
  /// * `ctx` - Shared drawing services and reading direction.
  /// * `layer` - Destination slice.
  /// * `rect` - Layer-local cell bounds.
  /// * `text` - Header or body label.
  /// * `fg` - Default foreground for this cell.
  fn draw(
    &self,
    ctx: &mut UiRenderContext<'_>,
    layer: LayerId,
    rect: Rect,
    text: &str,
    fg: TextColor,
  ) {
    if rect.width == 0 || text.is_empty() {
      return;
    }
    let text: String = text
      .chars()
      .map(|c| if c.is_control() { ' ' } else { c })
      .collect();
    let params = DrawTextParams {
      text_mode: TextMode::Auto,
      text_direction: ctx.text_direction,
      wrap_mode: TextWrapMode::None,
      max_width: Some(rect.width),
      max_height: Some(1),
      fg: Some(fg),
      overflow_marker: (self.overflow == TableOverflow::Ellipsis).then(|| "…".to_owned()),
      ..DrawTextParams::new(0, 0, text)
    };
    let lines = layout_text_lines(&params);
    let Some(line) = lines.first() else {
      return;
    };
    let spare = usize::from(rect.width).saturating_sub(line.width);
    let offset = match self.align.resolve(ctx.text_direction) {
      TextAlign::Right => spare,
      TextAlign::Center => spare / 2,
      _ => 0,
    };
    ctx.render.draw_layout_lines(
      ctx.layers,
      layer,
      i32::from(rect.x) + offset as i32,
      i32::from(rect.y),
      TextAlign::Left,
      &lines,
    );
  }
}

/// A single terminal row of table data.
///
/// # Fields
///
/// * `cells` - Values in logical column order. Missing entries are empty.
/// * `enabled` - Whether keyboard and pointer selection are available.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataTableRow {
  /// Cell values interpreted with [`TextMode::Auto`].
  pub cells: Vec<String>,
  /// Whether the row accepts selection and activation.
  pub enabled: bool,
}

impl DataTableRow {
  /// Create an enabled row from cell labels.
  pub fn new(cells: impl IntoIterator<Item = impl Into<String>>) -> Self {
    Self {
      cells: cells.into_iter().map(Into::into).collect(),
      enabled: true,
    }
  }
}

/// Table colors and spacing in terminal cells.
///
/// # Fields
///
/// * `header_fg` - Column heading foreground.
/// * `normal_fg` - Enabled row foreground.
/// * `selected_row_fg` - Selected row foreground.
/// * `selected_cell_fg` - Selected cell foreground.
/// * `disabled_fg` - Disabled row foreground.
/// * `border_fg` - Outer border foreground.
/// * `separator_fg` - Column divider foreground.
/// * `border` - Optional outer border.
/// * `show_header` - Whether to reserve one row for titles.
/// * `column_gap` - Cells between adjacent columns, including the divider.
#[derive(Clone, Debug)]
pub struct DataTableStyle {
  /// Header foreground.
  pub header_fg: TextColor,
  /// Normal body foreground.
  pub normal_fg: TextColor,
  /// Selected row foreground in row mode.
  pub selected_row_fg: TextColor,
  /// Selected cell foreground in cell mode.
  pub selected_cell_fg: TextColor,
  /// Disabled row foreground.
  pub disabled_fg: TextColor,
  /// Border foreground.
  pub border_fg: TextColor,
  /// Divider foreground.
  pub separator_fg: TextColor,
  /// Optional one-cell outer border.
  pub border: Option<BorderStyle>,
  /// Whether to draw the column titles.
  pub show_header: bool,
  /// Width of the divider gap, zero to omit dividers.
  pub column_gap: u16,
}

impl Default for DataTableStyle {
  fn default() -> Self {
    Self {
      header_fg: TextColor::Terminal(TerminalColor::BrightWhite),
      normal_fg: TextColor::Terminal(TerminalColor::White),
      selected_row_fg: TextColor::Terminal(TerminalColor::BrightCyan),
      selected_cell_fg: TextColor::Terminal(TerminalColor::BrightYellow),
      disabled_fg: TextColor::Terminal(TerminalColor::BrightBlack),
      border_fg: TextColor::Terminal(TerminalColor::White),
      separator_fg: TextColor::Terminal(TerminalColor::BrightBlack),
      border: None,
      show_header: true,
      column_gap: 1,
    }
  }
}

/// Pointer notifications using zero-based data coordinates, independent of scrolling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataTableEvent {
  /// The pointer entered an enabled row or cell.
  Hovered { row: usize, col: Option<usize> },
  /// Pointer input changed the selection.
  Selected { row: usize, col: Option<usize> },
  /// A primary click activated an enabled row or cell.
  Activated { row: usize, col: Option<usize> },
  /// A secondary click targeted the specified row or cell.
  SecondaryClicked { row: usize, col: Option<usize> },
  /// A wheel event occurred over an enabled row or cell.
  Scrolled(ScrollDirection),
}

/// Reserve minima first, then grow fixed columns. Freeze weighted columns whose
/// proportional share would violate a minimum and redistribute the balance.
///
/// # Arguments
///
/// * `columns` - Columns in logical order.
/// * `width` - Available width inside the border.
/// * `gap` - Reserved space between adjacent columns.
fn column_widths(columns: &[DataTableColumn], width: u16, gap: u16) -> Vec<u16> {
  let mut free = width;
  let mut widths = Vec::with_capacity(columns.len());
  for (index, col) in columns.iter().enumerate() {
    if index != 0 {
      free = free.saturating_sub(gap);
    }
    let min = col.min_width.min(free);
    widths.push(min);
    free -= min;
  }
  let mut weighted = Vec::new();
  let mut weight_sum = 0u64;
  for (index, col) in columns.iter().enumerate() {
    match col.width {
      ColumnWidth::Fixed(w) => {
        let extra = w.saturating_sub(widths[index]).min(free);
        widths[index] += extra;
        free -= extra;
      }
      ColumnWidth::Weight(w) => {
        let weight = u64::from(w.max(1));
        weighted.push((index, weight));
        weight_sum += weight;
      }
    }
  }
  if free == 0 {
    return widths;
  }
  let mut pool = u64::from(free)
    + weighted
      .iter()
      .map(|&(i, _)| u64::from(widths[i]))
      .sum::<u64>();
  loop {
    let previous = weight_sum;
    weighted.retain(|&(i, w)| {
      let min = u64::from(widths[i]);
      if min * weight_sum <= pool * w {
        return true;
      }
      pool -= min;
      weight_sum -= w;
      false
    });
    if previous == weight_sum {
      break;
    }
  }
  for (i, w) in weighted {
    let share = pool * w / weight_sum;
    widths[i] = share as u16;
    pool -= share;
    weight_sum -= w;
  }
  widths
}

type Target = (usize, Option<usize>);

/// A single-line-per-row table with a scrolling selection and visible hit targets.
///
/// Pointer entry reports a hover without moving the selection. A primary click
/// selects and activates. Secondary clicks report their exact logical target.
///
/// # Fields
///
/// * `columns` and `rows` - Headers, width constraints and body values.
/// * `mode` and `style` - Selection granularity and presentation.
/// * `list` and `grid` - Row viewport and logical cell selection.
/// * `direction` - Last rendered direction for horizontal navigation.
/// * `areas` - Retained hit IDs keyed by logical row or cell.
///
/// # Examples
///
/// ```rust
/// use tg_service_ui::*;
/// let mut table = DataTable::new(
///   vec![DataTableColumn::new("Name", ColumnWidth::Weight(1)),
///        DataTableColumn::new("Key", ColumnWidth::Fixed(5))],
///   vec![DataTableRow::new(["Open", "O"]), DataTableRow::new(["Save", "S"])],
///   TableSelectionMode::Cell, DataTableStyle::default(),
/// );
/// table.move_down();
/// table.move_right();
/// assert_eq!(table.selected_cell(), Some((1, 1)));
/// ```
pub struct DataTable {
  columns: Vec<DataTableColumn>,
  rows: Vec<DataTableRow>,
  mode: TableSelectionMode,
  style: DataTableStyle,
  list: ListSelection,
  grid: GridSelection,
  direction: TextDirection,
  areas: HashMap<Target, HitAreaId>,
}

impl DataTable {
  /// Create a table and select the first enabled row, if any.
  ///
  /// # Arguments
  ///
  /// * `columns` - Column specifications in logical order.
  /// * `rows` - Body rows, excluding the header.
  /// * `mode` - Select entire rows or individual cells.
  /// * `style` - Table colors and spacing.
  pub fn new(
    columns: Vec<DataTableColumn>,
    rows: Vec<DataTableRow>,
    mode: TableSelectionMode,
    style: DataTableStyle,
  ) -> Self {
    let mut table = Self {
      columns,
      rows,
      mode,
      style,
      list: ListSelection::default(),
      grid: GridSelection::default(),
      direction: TextDirection::Ltr,
      areas: HashMap::new(),
    };
    table.refresh_selection();
    table
  }

  /// Replace the rows and retire all previous captures before reusing row indices.
  pub fn set_rows(&mut self, host: &mut UiHost, rows: Vec<DataTableRow>) {
    self.dispose(host);
    self.rows = rows;
    self.refresh_selection();
  }

  /// Replace the columns and clamp the current logical selection to the new grid.
  pub fn set_columns(&mut self, host: &mut UiHost, columns: Vec<DataTableColumn>) {
    self.dispose(host);
    self.columns = columns;
    self.refresh_selection();
  }

  /// Return the selected enabled row, if any.
  pub fn selected_row(&self) -> Option<usize> {
    self
      .list
      .selected()
      .filter(|&row| self.rows[row].enabled && !self.columns.is_empty())
  }

  /// Return the logical coordinates of the selected cell in cell mode.
  pub fn selected_cell(&self) -> Option<(usize, usize)> {
    self.selected_row()?;
    if self.mode == TableSelectionMode::Cell {
      self.grid.row_col()
    } else {
      None
    }
  }

  /// Return the visible data indices, excluding the optional header.
  pub fn visible_range(&self) -> Range<usize> {
    self.list.visible_range()
  }

  /// Select an enabled row, preserving the current logical column in cell mode.
  pub fn select_row(&mut self, row: usize) -> bool {
    if self.columns.is_empty() || !self.rows.get(row).is_some_and(|r| r.enabled) {
      return false;
    }
    let col = self.grid.row_col().map_or(0, |(_, c)| c);
    self.grid.select_row_col(row, col);
    self.list.select(row);
    true
  }

  /// Select an enabled cell by logical row and column, rejecting invalid targets.
  pub fn select_cell(&mut self, row: usize, col: usize) -> bool {
    if self.mode != TableSelectionMode::Cell || col >= self.columns.len() || !self.select_row(row) {
      return false;
    }
    self.grid.select_row_col(row, col);
    true
  }

  /// Move to the previous enabled row without wrapping.
  pub fn move_up(&mut self) -> Option<usize> {
    let row = self.selected_row()?;
    if row > 0 {
      self.seek(row - 1, false);
    }
    self.selected_row()
  }

  /// Move to the next enabled row without wrapping.
  pub fn move_down(&mut self) -> Option<usize> {
    let row = self.selected_row()?;
    self.seek(row + 1, true);
    self.selected_row()
  }

  /// Move up by one body viewport, skipping disabled rows.
  pub fn page_up(&mut self) -> Option<usize> {
    let mut candidate = self.list;
    let row = candidate.page_up()?;
    if !self.seek(row, false) {
      self.home();
    }
    self.selected_row()
  }

  /// Move down by one body viewport, skipping disabled rows.
  pub fn page_down(&mut self) -> Option<usize> {
    let mut candidate = self.list;
    let row = candidate.page_down()?;
    if !self.seek(row, true) {
      self.end();
    }
    self.selected_row()
  }

  /// Select the first enabled row.
  pub fn home(&mut self) -> Option<usize> {
    self.seek(0, true);
    self.selected_row()
  }

  /// Select the last enabled row.
  pub fn end(&mut self) -> Option<usize> {
    self.seek(self.rows.len().saturating_sub(1), false);
    self.selected_row()
  }

  /// Move one visual cell left, respecting the last rendered direction.
  pub fn move_left(&mut self) -> Option<(usize, usize)> {
    self.step_column(self.direction == TextDirection::Rtl)
  }

  /// Move one visual cell right, respecting the last rendered direction.
  pub fn move_right(&mut self) -> Option<(usize, usize)> {
    self.step_column(self.direction == TextDirection::Ltr)
  }

  fn step_column(&mut self, forward: bool) -> Option<(usize, usize)> {
    self.selected_cell()?;
    if forward {
      self.grid.move_right(false);
    } else {
      self.grid.move_left(false);
    }
    self.grid.row_col()
  }

  fn seek(&mut self, start: usize, forward: bool) -> bool {
    if forward {
      (start..self.rows.len()).any(|i| self.select_row(i))
    } else {
      (0..=start).rev().any(|i| self.select_row(i))
    }
  }

  fn refresh_selection(&mut self) {
    let col = self
      .grid
      .row_col()
      .map_or(0, |(_, c)| c)
      .min(self.columns.len().saturating_sub(1));
    self
      .list
      .set_counts(self.rows.len(), self.list.viewport_rows());
    self.grid.set_dimensions(
      self.columns.len(),
      self.columns.len().saturating_mul(self.rows.len()),
    );
    if let Some(row) = self.list.selected() {
      if !self.seek(row, true) {
        self.home();
      }
      if let Some(row) = self.selected_row() {
        self.grid.select_row_col(row, col);
      }
    }
  }

  /// Apply hit events, advancing one enabled row per vertical wheel step.
  pub fn handle_hit_events(
    &mut self,
    events: &[EventEnvelope<HitAreaEvent>],
  ) -> Vec<DataTableEvent> {
    let mut output = Vec::new();
    for envelope in events {
      let event = envelope.payload;
      let Some((&(row, col), _)) = self.areas.iter().find(|(_, id)| **id == event.id()) else {
        continue;
      };
      let before = (self.selected_row(), self.selected_cell());
      match event {
        HitAreaEvent::HoverEnter { .. } => output.push(DataTableEvent::Hovered { row, col }),
        HitAreaEvent::Click {
          button: MouseButton::Left,
          ..
        } => {
          if let Some(c) = col {
            self.select_cell(row, c);
          } else {
            self.select_row(row);
          }
          if before != (self.selected_row(), self.selected_cell()) {
            output.push(DataTableEvent::Selected { row, col });
          }
          output.push(DataTableEvent::Activated { row, col });
        }
        HitAreaEvent::Click {
          button: MouseButton::Right,
          ..
        } => output.push(DataTableEvent::SecondaryClicked { row, col }),
        HitAreaEvent::Scroll { direction, .. } => {
          output.push(DataTableEvent::Scrolled(direction));
          match direction {
            ScrollDirection::Up => {
              self.move_up();
            }
            ScrollDirection::Down => {
              self.move_down();
            }
            _ => {}
          }
          if let Some(selected) = self.selected_row()
            && before.0 != Some(selected)
          {
            output.push(DataTableEvent::Selected {
              row: selected,
              col: self.selected_cell().map(|(_, c)| c),
            });
          }
        }
        _ => {}
      }
    }
    output
  }

  /// Paint a single header and the visible data rows, reusing hit IDs by logical target.
  ///
  /// # Arguments
  ///
  /// * `host` - Owner of visible row or cell hit areas.
  /// * `ctx` - Shared drawing services and writing direction.
  /// * `layer` - Destination slice.
  /// * `rect` - Layer-local bounds including the optional border.
  pub fn render(
    &mut self,
    host: &mut UiHost,
    ctx: &mut UiRenderContext<'_>,
    layer: LayerId,
    mut rect: Rect,
  ) {
    self.direction = ctx.text_direction;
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
      rect = Rect {
        x: rect.x.saturating_add(1),
        y: rect.y.saturating_add(1),
        width: rect.width.saturating_sub(2),
        height: rect.height.saturating_sub(2),
      };
    }
    let header = u16::from(self.style.show_header && rect.height > 0);
    self
      .list
      .set_counts(self.rows.len(), usize::from(rect.height - header));
    ctx.render.draw_filled_rect_styled(
      ctx.layers,
      layer,
      rect.x,
      rect.y,
      rect.width,
      rect.height,
      ' ',
      TextStyle::default(),
    );
    let Some(clip) = crate::scaffold::visible_layer_rect(ctx, layer, Some(rect)) else {
      self.dispose(host);
      return;
    };
    let widths = column_widths(&self.columns, rect.width, self.style.column_gap);
    let mut offset = 0u16;
    let mut cells = Vec::with_capacity(widths.len());
    let rtl = self.direction == TextDirection::Rtl;
    for width in widths {
      let x = if rtl {
        rect.width.saturating_sub(offset).saturating_sub(width)
      } else {
        offset
      };
      cells.push(Rect {
        x: rect.x.saturating_add(x),
        y: rect.y,
        width,
        height: 1,
      });
      if offset != 0 && width > 0 && self.style.column_gap > 0 {
        let gap = offset - self.style.column_gap.div_ceil(2);
        let column = if rtl { rect.width - 1 - gap } else { gap };
        ctx.render.draw_filled_rect_styled(
          ctx.layers,
          layer,
          rect.x.saturating_add(column),
          rect.y,
          1,
          rect.height,
          '│',
          TextStyle {
            foreground: Some(self.style.separator_fg),
            ..Default::default()
          },
        );
      }
      offset = offset
        .saturating_add(width)
        .saturating_add(self.style.column_gap);
    }
    if header != 0 {
      for (column, &cell) in self.columns.iter().zip(&cells) {
        column.draw(ctx, layer, cell, &column.title, self.style.header_fg);
      }
    }
    let mut previous = std::mem::take(&mut self.areas);
    let mut register = |target, bounds, layers: &crate::LayerService| {
      let registry = host.hit_areas_mut();
      let id = previous
        .remove(&target)
        .unwrap_or_else(|| registry.create(HitAreaOptions::default()));
      if registry.register_rect(id, layer, bounds, layers) {
        self.areas.insert(target, id);
      } else {
        registry.remove(id);
      }
    };
    let selected = self.list.selected();
    let active_cell = self.grid.row_col();
    for (index, row) in self.list.visible_range().enumerate() {
      let y = rect.y.saturating_add(header).saturating_add(index as u16);
      if !clip.contains(clip.x, y) {
        continue;
      }
      let data = &self.rows[row];
      if data.enabled && self.mode == TableSelectionMode::Row && !cells.is_empty() {
        register(
          (row, None),
          Rect {
            y,
            height: 1,
            ..rect
          },
          ctx.layers,
        );
      }
      for (col, (column, &bounds)) in self.columns.iter().zip(&cells).enumerate() {
        if bounds.width == 0
          || bounds.x >= clip.x.saturating_add(clip.width)
          || bounds.x.saturating_add(bounds.width) <= clip.x
        {
          continue;
        }
        let cell = Rect { y, ..bounds };
        let fg = if !data.enabled {
          self.style.disabled_fg
        } else if self.mode == TableSelectionMode::Row && selected == Some(row) {
          self.style.selected_row_fg
        } else if self.mode == TableSelectionMode::Cell && active_cell == Some((row, col)) {
          self.style.selected_cell_fg
        } else {
          self.style.normal_fg
        };
        if let Some(value) = data.cells.get(col) {
          column.draw(ctx, layer, cell, value, fg);
        }
        if data.enabled && self.mode == TableSelectionMode::Cell {
          register((row, Some(col)), cell, ctx.layers);
        }
      }
    }
    for id in previous.into_values() {
      host.hit_areas_mut().remove(id);
    }
  }

  /// Release all row and cell hit areas without changing the data or selection.
  pub fn dispose(&mut self, host: &mut UiHost) {
    for (_, id) in self.areas.drain() {
      host.hit_areas_mut().remove(id);
    }
  }
}

/// Colors for the page counter and navigation arrows.
///
/// # Fields
///
/// * `label_fg` - Counter foreground.
/// * `arrow_fg` - Enabled arrow foreground.
/// * `disabled_fg` - Unavailable arrow foreground.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaginationBarStyle {
  /// Counter foreground.
  pub label_fg: TextColor,
  /// Enabled arrow foreground.
  pub arrow_fg: TextColor,
  /// Disabled arrow foreground.
  pub disabled_fg: TextColor,
}

impl Default for PaginationBarStyle {
  fn default() -> Self {
    Self {
      label_fg: TextColor::Terminal(TerminalColor::White),
      arrow_fg: TextColor::Terminal(TerminalColor::BrightCyan),
      disabled_fg: TextColor::Terminal(TerminalColor::BrightBlack),
    }
  }
}

/// A request to change the page owned by the caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaginationBarEvent {
  /// Show the preceding page.
  PrevPage,
  /// Show the following page.
  NextPage,
}

/// A centered page counter with logical previous and next arrow targets.
///
/// The caller owns the [`PageWindow`] and applies navigation requests. Only
/// arrows leading to an existing page have registered hit geometry.
///
/// # Fields
///
/// * `style` - Counter and arrow colors.
/// * `previous` and `next` - Logical navigation targets, mirrored in RTL.
/// * `can_go_back` and `can_advance` - Whether the corresponding targets are active.
///
/// # Examples
///
/// ```rust
/// use tg_service_ui::*;
/// let mut host = UiHost::new();
/// let mut bar = PaginationBar::new(&mut host, PaginationBarStyle::default());
/// assert_eq!(host.hit_areas().len(), 2);
/// bar.dispose(&mut host);
/// assert!(host.hit_areas().is_empty());
/// ```
pub struct PaginationBar {
  style: PaginationBarStyle,
  previous: HitAreaId,
  next: HitAreaId,
  can_go_back: bool,
  can_advance: bool,
}

impl PaginationBar {
  /// Allocate the two arrow targets in a host.
  pub fn new(host: &mut UiHost, style: PaginationBarStyle) -> Self {
    let registry = host.hit_areas_mut();
    Self {
      style,
      previous: registry.create(HitAreaOptions::default()),
      next: registry.create(HitAreaOptions::default()),
      can_go_back: false,
      can_advance: false,
    }
  }

  /// Draw a one-based counter, mirroring the logical arrow actions for RTL.
  ///
  /// If only the arrows fit, omit the counter. Empty lists show `0 / 0`.
  ///
  /// # Arguments
  ///
  /// * `host` - Owner of the two arrow hit areas.
  /// * `ctx` - Shared drawing services and writing direction.
  /// * `layer` - Destination slice.
  /// * `rect` - Layer-local bounds whose first row receives the counter.
  /// * `pages` - Page window to display without modifying it.
  pub fn render(
    &mut self,
    host: &mut UiHost,
    ctx: &mut UiRenderContext<'_>,
    layer: LayerId,
    rect: Rect,
    pages: &PageWindow,
  ) {
    self.can_go_back = false;
    self.can_advance = false;
    let row = Rect {
      height: rect.height.min(1),
      ..rect
    };
    if crate::scaffold::visible_layer_rect(ctx, layer, Some(row)).is_none() {
      return;
    }
    ctx.render.draw_filled_rect_styled(
      ctx.layers,
      layer,
      rect.x,
      rect.y,
      rect.width,
      1,
      ' ',
      TextStyle::default(),
    );
    if rect.width < 2 {
      return;
    }
    let count = pages.total_pages();
    let current = (pages.page_index() + 1).min(count);
    let label = format!("{current} / {count}");
    let label_width = display_width(&label) as u16;
    let width = (label_width + 6).min(rect.width);
    let start = rect.x.saturating_add((rect.width - width) / 2);
    if width >= label_width + 2 {
      ctx.render.draw_styled_text(
        ctx.layers,
        layer,
        i32::from(start) + i32::from((width - label_width) / 2),
        i32::from(rect.y),
        &label,
        TextStyle {
          foreground: Some(self.style.label_fg),
          ..Default::default()
        },
      );
    }
    let rtl = ctx.text_direction == TextDirection::Rtl;
    for (x, arrow, previous) in [
      (start, "❮", !rtl),
      (start.saturating_add(width - 1), "❯", rtl),
    ] {
      let (id, enabled, registered) = if previous {
        (self.previous, current > 1, &mut self.can_go_back)
      } else {
        (self.next, current < count, &mut self.can_advance)
      };
      let fg = if enabled {
        self.style.arrow_fg
      } else {
        self.style.disabled_fg
      };
      ctx.render.draw_styled_text(
        ctx.layers,
        layer,
        x.into(),
        rect.y.into(),
        arrow,
        TextStyle {
          foreground: Some(fg),
          ..Default::default()
        },
      );
      *registered = enabled
        && host.hit_areas_mut().register_rect(
          id,
          layer,
          Rect {
            x,
            y: rect.y,
            width: 1,
            height: 1,
          },
          ctx.layers,
        );
    }
  }

  /// Translate enabled primary clicks into logical page requests.
  pub fn handle_hit_events(
    &self,
    events: &[EventEnvelope<HitAreaEvent>],
  ) -> Vec<PaginationBarEvent> {
    events
      .iter()
      .filter_map(|event| match event.payload {
        HitAreaEvent::Click {
          id,
          button: MouseButton::Left,
          ..
        } if id == self.previous && self.can_go_back => Some(PaginationBarEvent::PrevPage),
        HitAreaEvent::Click {
          id,
          button: MouseButton::Left,
          ..
        } if id == self.next && self.can_advance => Some(PaginationBarEvent::NextPage),
        _ => None,
      })
      .collect()
  }

  /// Release both arrow hit areas and any active presses.
  pub fn dispose(&mut self, host: &mut UiHost) {
    host.hit_areas_mut().remove(self.previous);
    host.hit_areas_mut().remove(self.next);
    self.can_go_back = false;
    self.can_advance = false;
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::MouseEventKind;
  use crate::text_input::test_ui::*;
  use DataTableEvent::*;
  use PaginationBarEvent::*;

  /// Return all events for a paired pointer click.
  ///
  /// # Arguments
  ///
  /// * `host` - Registry owner.
  /// * `pos` - Physical pointer position.
  /// * `button` - Button pressed and released.
  fn click(
    host: &mut UiHost,
    pos: (u16, u16),
    button: MouseButton,
  ) -> Vec<EventEnvelope<HitAreaEvent>> {
    let mut events = pointer(host, pos, MouseEventKind::Press, Some(button), None);
    events.extend(pointer(
      host,
      pos,
      MouseEventKind::Release,
      Some(button),
      None,
    ));
    events
  }

  fn sample(mode: TableSelectionMode) -> DataTable {
    let columns = vec![
      DataTableColumn::new("Name", ColumnWidth::Fixed(4)),
      DataTableColumn::new("Key", ColumnWidth::Weight(1)),
    ];
    let mut rows: Vec<_> = ["a", "b", "c", "d", "e", "f"]
      .into_iter()
      .map(|name| DataTableRow::new([name, "X"]))
      .collect();
    rows[2].enabled = false;
    DataTable::new(columns, rows, mode, DataTableStyle::default())
  }

  #[test]
  fn fixed_columns_weights_minima_and_overconstrained_widths() {
    let mut columns = [
      DataTableColumn::new("A", ColumnWidth::Fixed(4)),
      DataTableColumn::new("B", ColumnWidth::Weight(1)),
      DataTableColumn::new("C", ColumnWidth::Weight(2)),
    ];
    assert_eq!(column_widths(&columns, 18, 1), [4, 4, 8]);
    columns[1].min_width = 6;
    assert_eq!(column_widths(&columns, 18, 1), [4, 6, 6]);
    assert_eq!(column_widths(&columns, 12, 1), [3, 6, 1]);
    assert_eq!(column_widths(&columns, 1, 1), [1, 0, 0]);
    assert_eq!(column_widths(&[], 10, 1), []);
  }

  #[test]
  fn headers_and_cells_fit_whole_styled_graphemes_in_one_row() {
    scene(|host, ctx, layer| {
      let mut clipped = DataTableColumn::new("clip", ColumnWidth::Fixed(3));
      clipped.overflow = TableOverflow::Clip;
      let mut table = DataTable::new(
        vec![
          DataTableColumn::new("表格", ColumnWidth::Fixed(3)),
          clipped,
          DataTableColumn::new("X", ColumnWidth::Weight(1)),
        ],
        vec![DataTableRow::new(["f%<b>中文</b>", "中文", "e\u{301}\nA"])],
        TableSelectionMode::Row,
        DataTableStyle::default(),
      );
      table.render(host, ctx, layer, rect(0, 0, 11, 3));
      let cell = |x, y| ctx.layers.layer_cell(layer, x, y).unwrap();
      assert_eq!(cell(0, 0).text, "表");
      assert_eq!(cell(2, 0).text, "…");
      assert_eq!(cell(0, 1).text, "中");
      assert!(cell(0, 1).style.bold && cell(1, 1).is_continuation());
      assert_eq!(cell(2, 1).text, "…");
      assert_eq!(cell(3, 1).text, "│");
      assert_eq!(cell(4, 1).text, "中");
      assert_eq!(cell(6, 1).text, " ");
      assert_eq!(cell(8, 1).text, "e\u{301}");
      assert_eq!(cell(10, 1).text, "A");
      assert_eq!(cell(8, 2).text, " ");
    });
  }

  #[test]
  fn rows_scroll_skip_disabled_items_and_release_offscreen_captures() {
    scene(|host, ctx, layer| {
      let mut table = sample(TableSelectionMode::Row);
      let bounds = rect(1, 2, 10, 4);
      table.render(host, ctx, layer, bounds);
      assert_eq!(table.visible_range(), 0..3);
      assert_eq!(host.hit_areas().len(), 2);
      assert!(!table.select_row(2));
      let events = click(host, (5, 4), MouseButton::Left);
      assert_eq!(
        table.handle_hit_events(&events),
        [
          Hovered { row: 1, col: None },
          Selected { row: 1, col: None },
          Activated { row: 1, col: None }
        ]
      );
      assert_eq!(
        table.handle_hit_events(&click(host, (5, 4), MouseButton::Right)),
        [SecondaryClicked { row: 1, col: None }]
      );
      let wheel = pointer(
        host,
        (1, 4),
        MouseEventKind::Scroll,
        None,
        Some(ScrollDirection::Down),
      );
      assert_eq!(
        table.handle_hit_events(&wheel),
        [
          Scrolled(ScrollDirection::Down),
          Selected { row: 3, col: None }
        ]
      );
      assert_eq!(table.visible_range(), 1..4);
      let retained = table.areas[&(1, None)];
      let old = table.areas[&(0, None)];
      pointer(
        host,
        (1, 3),
        MouseEventKind::Press,
        Some(MouseButton::Left),
        None,
      );
      host.begin_render();
      table.render(host, ctx, layer, bounds);
      assert_eq!(table.areas[&(1, None)], retained);
      assert!(!host.hit_areas().exists(old));
      let release = pointer(
        host,
        (1, 3),
        MouseEventKind::Release,
        Some(MouseButton::Left),
        None,
      );
      assert!(
        !table
          .handle_hit_events(&release)
          .iter()
          .any(|e| matches!(e, Activated { .. }))
      );
      assert_eq!(table.move_up(), Some(1));
      assert_eq!(table.page_down(), Some(4));
      assert_eq!(table.end(), Some(5));
      assert_eq!(table.page_up(), Some(1));
      assert_eq!(table.home(), Some(0));
      assert_eq!(table.selected_cell(), None);
      table.dispose(host);
      assert!(host.hit_areas().is_empty());
    });
  }

  #[test]
  fn cells_obey_logical_indices_and_reclaim_all_replaced_targets() {
    scene(|host, ctx, layer| {
      let mut table = sample(TableSelectionMode::Cell);
      let bounds = rect(0, 0, 10, 4);
      table.render(host, ctx, layer, bounds);
      assert_eq!(host.hit_areas().len(), 4);
      let events = click(host, (8, 2), MouseButton::Left);
      assert_eq!(
        table.handle_hit_events(&events),
        [
          Hovered {
            row: 1,
            col: Some(1)
          },
          Selected {
            row: 1,
            col: Some(1)
          },
          Activated {
            row: 1,
            col: Some(1)
          }
        ]
      );
      let right = click(host, (1, 1), MouseButton::Right);
      assert_eq!(
        table.handle_hit_events(&right),
        [
          Hovered {
            row: 0,
            col: Some(0)
          },
          SecondaryClicked {
            row: 0,
            col: Some(0)
          }
        ]
      );
      assert_eq!(table.selected_cell(), Some((1, 1)));
      assert_eq!(table.move_down(), Some(3));
      assert_eq!(table.move_left(), Some((3, 0)));
      assert_eq!(table.move_right(), Some((3, 1)));
      assert_eq!(table.move_up(), Some(1));
      assert!(table.select_cell(0, 0));
      assert!(!table.select_cell(0, 2));
      assert!(!table.select_cell(2, 1));
      table.set_rows(host, vec![DataTableRow::new(["A", "B"])]);
      assert!(host.hit_areas().is_empty());
      table.render(host, ctx, layer, bounds);
      assert_eq!(host.hit_areas().len(), 2);
      table.set_columns(
        host,
        vec![DataTableColumn::new("key", ColumnWidth::Weight(1))],
      );
      assert!(host.hit_areas().is_empty());
      table.render(host, ctx, layer, bounds);
      assert_eq!(host.hit_areas().len(), 1);
      table.dispose(host);
      assert!(host.hit_areas().is_empty());
    });
  }

  #[test]
  fn rtl_columns_mirror_navigation_and_resolve_start_and_end() {
    scene(|host, ctx, layer| {
      ctx.text_direction = TextDirection::Rtl;
      let mut table = sample(TableSelectionMode::Cell);
      table.columns[1].align = TextAlign::End;
      table.style.show_header = false;
      table.render(host, ctx, layer, rect(0, 0, 10, 1));
      assert_eq!(ctx.layers.layer_cell(layer, 9, 0).unwrap().text, "a");
      assert_eq!(ctx.layers.layer_cell(layer, 0, 0).unwrap().text, "X");
      assert_eq!(table.move_left(), Some((0, 1)));
      assert_eq!(table.move_right(), Some((0, 0)));
      let right = click(host, (0, 0), MouseButton::Right);
      assert!(table.handle_hit_events(&right).contains(&SecondaryClicked {
        row: 0,
        col: Some(1)
      }));
      let gap = click(host, (5, 0), MouseButton::Left);
      assert!(table.handle_hit_events(&gap).is_empty());
    });
  }

  #[test]
  fn pagination_handles_empty_pages_and_clipped_or_narrow_rows() {
    scene(|host, ctx, layer| {
      let mut bar = PaginationBar::new(host, PaginationBarStyle::default());
      bar.render(host, ctx, layer, rect(0, 0, 11, 1), &PageWindow::default());
      for x in [3, 7] {
        assert_eq!(ctx.layers.layer_cell(layer, x, 0).unwrap().text, "0");
      }
      assert!(!host.point_is_absorbed((0, 0)) && !host.point_is_absorbed((10, 0)));
      let pages = PageWindow::new(3, 1);
      host.begin_render();
      bar.render(host, ctx, layer, rect(0, 1, 2, 1), &pages);
      assert_eq!(ctx.layers.layer_cell(layer, 0, 1).unwrap().text, "❮");
      assert_eq!(ctx.layers.layer_cell(layer, 1, 1).unwrap().text, "❯");
      let click = click(host, (1, 1), MouseButton::Left);
      assert_eq!(bar.handle_hit_events(&click), [NextPage]);
      for area in [rect(0, 1, 1, 1), rect(u16::MAX, 0, 11, 1), Rect::default()] {
        host.begin_render();
        bar.render(host, ctx, layer, area, &pages);
        assert!(!host.point_is_absorbed((1, 1)));
        assert!(bar.handle_hit_events(&click).is_empty());
      }
      bar.dispose(host);
      assert!(host.hit_areas().is_empty());
    });
  }

  #[test]
  fn pagination_mirrors_actions_and_never_registers_disabled_arrows() {
    scene(|host, ctx, layer| {
      let mut bar = PaginationBar::new(host, PaginationBarStyle::default());
      let mut pages = PageWindow::new(25, 5);
      for direction in [TextDirection::Ltr, TextDirection::Rtl] {
        ctx.text_direction = direction;
        let (previous, next) = if direction == TextDirection::Ltr {
          ((1, 2), (11, 2))
        } else {
          ((11, 2), (1, 2))
        };
        for page in [0, 2, 4] {
          pages.jump_to_page(page);
          host.begin_render();
          bar.render(host, ctx, layer, rect(1, 2, 11, 1), &pages);
          assert_eq!(ctx.layers.layer_cell(layer, 1, 2).unwrap().text, "❮");
          assert_eq!(ctx.layers.layer_cell(layer, 11, 2).unwrap().text, "❯");
          assert_eq!(
            ctx.layers.layer_cell(layer, 4, 2).unwrap().text,
            (page + 1).to_string().as_str()
          );
          assert_eq!(ctx.layers.layer_cell(layer, 6, 2).unwrap().text, "/");
          assert_eq!(ctx.layers.layer_cell(layer, 8, 2).unwrap().text, "5");
          assert_eq!(host.point_is_absorbed(previous), page > 0);
          assert_eq!(host.point_is_absorbed(next), page < 4);
          assert_eq!(
            bar.handle_hit_events(&click(host, previous, MouseButton::Left)),
            if page > 0 { vec![PrevPage] } else { vec![] }
          );
          assert_eq!(
            bar.handle_hit_events(&click(host, next, MouseButton::Left)),
            if page < 4 { vec![NextPage] } else { vec![] }
          );
        }
      }
      bar.dispose(host);
      assert!(host.hit_areas().is_empty());
    });
  }
}
