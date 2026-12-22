//! Column sizing, overflow handling, alignment, and table drawing.

mod grid;
mod state;
mod types;

use std::collections::HashSet;

pub(crate) use self::state::TableObjects;
use self::state::TableState;
pub use self::types::{
  TableAlign, TableBorderMode, TableBorderStyle, TableCell, TableColumn, TableDrawParams, TableId,
  TableOptions, TableOverflow, TableRow, TableStyle,
};
use crate::UiObjectPool;
pub use grid::{GridAlign, GridAlignment, GridLimit, TableGrid, TableGridOptions};
use tg_service_canvas::{CanvasService, LayerId};
use tg_service_render::{BoxGridEdge, BoxGridGlyphs, BoxGridStyle, RenderService};
use tg_service_text_layout::{self as text_layout, DrawTextParams, TextWrapMode};

/// The public entry point for table operations.
#[derive(Default)]
pub struct TableService;

#[derive(Clone, Debug)]
struct Measurements {
  width: u16,
  rows: Vec<TableRow>,
  columns: Vec<EffectiveColumn>,
  header: Vec<TableCell>,
  header_height: u16,
  heights: Vec<std::cell::OnceCell<u16>>,
}

#[derive(Clone, Copy)]
struct TablePosition {
  x: u16,
  y: u16,
}

impl TableService {
  /// Create a table service with its initial state.
  pub fn new() -> Self {
    Self
  }

  /// Create an owned table object and return its identity.
  pub fn create(&self, pool: &mut UiObjectPool, options: TableOptions) -> Option<TableId> {
    validate_options(&options).then(|| {
      let id = TableId(pool.tables.next_id);
      pool.tables.next_id += 1;
      pool.tables.tables.insert(
        id,
        TableState {
          options,
          measurements: Default::default(),
        },
      );
      id
    })
  }

  /// Remove the identified widget object and release its owned state.
  pub fn remove(&self, pool: &mut UiObjectPool, id: TableId) -> bool {
    pool.tables.tables.remove(&id).is_some()
  }

  /// Report whether the identified widget object is still present.
  pub fn exists(&self, pool: &UiObjectPool, id: TableId) -> bool {
    pool.tables.tables.contains_key(&id)
  }

  /// Update the columns used by this table service.
  ///
  /// # Arguments
  ///
  /// * `pool` - The object pool that owns the component.
  /// * `id` - The identifier of the owned object.
  /// * `columns` - The columns.
  pub fn set_columns(
    &self,
    pool: &mut UiObjectPool,
    id: TableId,
    columns: Vec<TableColumn>,
  ) -> bool {
    let Some(state) = pool.tables.tables.get_mut(&id) else {
      return false;
    };
    let options = TableOptions {
      columns,
      style: state.options.style.clone(),
    };
    if !validate_options(&options) {
      return false;
    }
    if state.options.columns != options.columns {
      state.measurements.take();
      state.options.columns = options.columns;
    }
    true
  }

  /// Update the style used by this table service.
  ///
  /// # Arguments
  ///
  /// * `pool` - The object pool that owns the component.
  /// * `id` - The identifier of the owned object.
  /// * `style` - The text style applied to the rendered content.
  pub fn set_style(&self, pool: &mut UiObjectPool, id: TableId, style: TableStyle) -> bool {
    let Some(state) = pool.tables.tables.get_mut(&id) else {
      return false;
    };
    if state.options.style != style {
      state.measurements.take();
      state.options.style = style;
    }
    true
  }

  /// Return the options for the addressed object when it is available.
  pub fn options<'a>(&self, pool: &'a UiObjectPool, id: TableId) -> Option<&'a TableOptions> {
    Some(&pool.tables.tables.get(&id)?.options)
  }

  /// Draw the configured table onto `layer`.
  ///
  /// # Arguments
  ///
  /// * `pool` - The object pool that owns the component.
  /// * `canvas` - The clipped canvas used for drawing.
  /// * `layer` - The target unified layer slice.
  /// * `params` - The formatting or rendering parameters.
  pub fn draw(
    &self,
    pool: &UiObjectPool,
    canvas: &mut CanvasService,
    layer: LayerId,
    params: TableDrawParams<'_>,
  ) -> bool {
    self.draw_to(pool, canvas, layer, params)
  }

  fn draw_to(
    &self,
    pool: &UiObjectPool,
    canvas: &mut CanvasService,
    target: LayerId,
    params: TableDrawParams<'_>,
  ) -> bool {
    if params.width == 0 || params.height == 0 {
      return false;
    }
    let Some(state) = pool.tables.tables.get(&params.id) else {
      return false;
    };
    let options = &state.options;
    if options.columns.is_empty() {
      return false;
    }

    let mut slot = state.measurements.borrow_mut();
    if slot
      .as_ref()
      .is_some_and(|m| m.width != params.width || m.rows != params.rows)
    {
      *slot = None;
    }
    let measured = slot.get_or_insert_with(|| {
      let columns = effective_columns(
        &options.columns,
        &options.style,
        params.width,
        params.rows,
        options.style.show_header,
      );
      let header = options
        .columns
        .iter()
        .map(|column| TableCell {
          text: column.title.clone(),
        })
        .collect::<Vec<_>>();
      Measurements {
        width: params.width,
        rows: params.rows.to_vec(),
        header_height: row_height(&columns, &header),
        header,
        columns,
        heights: vec![Default::default(); params.rows.len()],
      }
    });
    let columns = &measured.columns;
    let mut y = params.y;
    let bottom = params.y.saturating_add(params.height);

    if options.style.border_mode == TableBorderMode::Full {
      if y >= bottom {
        return true;
      }
      self.draw_full_border_line(
        canvas,
        target,
        TablePosition { x: params.x, y },
        columns,
        &options.style,
        BoxGridEdge::Top,
      );
      y = y.saturating_add(1);
    }

    if options.style.show_header && y < bottom {
      let header_height = self.draw_row(
        canvas,
        target,
        TablePosition { x: params.x, y },
        columns,
        (&measured.header, measured.header_height),
        &options.style,
      );
      y = y.saturating_add(header_height);
    }

    if options.style.show_header
      && matches!(
        options.style.border_mode,
        TableBorderMode::HeaderOnly | TableBorderMode::Full
      )
      && y < bottom
    {
      match options.style.border_mode {
        TableBorderMode::Full => {
          self.draw_full_border_line(
            canvas,
            target,
            TablePosition { x: params.x, y },
            columns,
            &options.style,
            BoxGridEdge::Middle,
          );
        }
        _ => self.draw_header_line(canvas, target, params.x, y, columns, &options.style),
      }
      y = y.saturating_add(1);
    }

    if params.rows.is_empty() {
      if options.style.show_empty_message && y < bottom {
        self.draw_text(
          canvas,
          target,
          &DrawTextParams {
            x: content_x(params.x, &options.style),
            y,
            text: options.style.empty_message.clone(),
            max_width: Some(content_width(columns, &options.style)),
            max_height: Some(1),
            overflow_marker: Some("...".to_string()),
            ..Default::default()
          },
        );
      }
    } else {
      for (row, height) in params
        .rows
        .iter()
        .zip(&measured.heights)
        .skip(params.row_offset)
      {
        if y >= bottom {
          break;
        }
        let row_height = self.draw_row(
          canvas,
          target,
          TablePosition { x: params.x, y },
          columns,
          (
            &row.cells,
            *height.get_or_init(|| row_height(columns, &row.cells)),
          ),
          &options.style,
        );
        y = y.saturating_add(row_height);
      }
    }

    if options.style.border_mode == TableBorderMode::Full && bottom > params.y {
      self.draw_full_border_line(
        canvas,
        target,
        TablePosition {
          x: params.x,
          y: bottom.saturating_sub(1),
        },
        columns,
        &options.style,
        BoxGridEdge::Bottom,
      );
    }

    true
  }

  fn draw_row(
    &self,
    canvas: &mut CanvasService,
    target: LayerId,
    position: TablePosition,
    columns: &[EffectiveColumn],
    (cells, row_height): (&[TableCell], u16),
    style: &TableStyle,
  ) -> u16 {
    let TablePosition { x, y } = position;
    let mut cursor = x;
    if style.border_mode == TableBorderMode::Full {
      self.draw_vertical(
        canvas,
        target,
        cursor,
        y,
        row_height,
        table_box_glyphs(style.border_style).outer_v,
      );
      cursor = cursor.saturating_add(1);
    }

    for (index, column) in columns.iter().enumerate() {
      let text = cells
        .get(index)
        .map(|cell| cell.text.as_str())
        .unwrap_or("");
      self.draw_cell(
        canvas,
        target,
        TablePosition { x: cursor, y },
        row_height,
        column,
        text,
      );
      cursor = cursor.saturating_add(column.width);

      if style.border_mode == TableBorderMode::Full {
        let glyphs = table_box_glyphs(style.border_style);
        let ch = if index + 1 == columns.len() {
          glyphs.outer_v
        } else {
          glyphs.inner_v
        };
        self.draw_vertical(canvas, target, cursor, y, row_height, ch);
        cursor = cursor.saturating_add(1);
      } else if index + 1 < columns.len() {
        cursor = cursor.saturating_add(style.column_gap);
      }
    }
    row_height
  }

  fn draw_cell(
    &self,
    canvas: &mut CanvasService,
    target: LayerId,
    position: TablePosition,
    height: u16,
    column: &EffectiveColumn,
    text: &str,
  ) {
    let TablePosition { x, y } = position;
    if column.width == 0 {
      return;
    }
    let text_x = x.saturating_add(u16::from(column.width > 1));
    let text_width = column.width.saturating_sub(u16::from(column.width > 1));
    if text_width == 0 {
      return;
    }
    let wrap = column.overflow == TableOverflow::Wrap;
    self.draw_text(
      canvas,
      target,
      &DrawTextParams {
        x: text_x,
        y,
        text: if wrap {
          text.to_string()
        } else {
          align_cell_text(text, text_width, column.align)
        },
        max_width: Some(text_width),
        max_height: Some(if wrap { height } else { 1 }),
        wrap_mode: if wrap {
          TextWrapMode::Auto
        } else {
          TextWrapMode::Normal
        },
        non_truncate_word_wrap: true,
        line_align: match column.align {
          TableAlign::Left => tg_service_text_layout::TextAlign::Left,
          TableAlign::Center => tg_service_text_layout::TextAlign::Center,
          TableAlign::Right => tg_service_text_layout::TextAlign::Right,
        },
        overflow_marker: match column.overflow {
          TableOverflow::Clip | TableOverflow::Wrap => None,
          TableOverflow::Ellipsis => Some("...".to_string()),
        },
        ..Default::default()
      },
    );
  }

  fn draw_vertical(
    &self,
    canvas: &mut CanvasService,
    target: LayerId,
    x: u16,
    y: u16,
    height: u16,
    ch: &str,
  ) {
    for offset in 0..height {
      self.draw_plain(canvas, target, x, y.saturating_add(offset), ch);
    }
  }

  fn draw_header_line(
    &self,
    canvas: &mut CanvasService,
    target: LayerId,
    x: u16,
    y: u16,
    columns: &[EffectiveColumn],
    style: &TableStyle,
  ) {
    let width = content_width(columns, style);
    self.draw_plain(
      canvas,
      target,
      x,
      y,
      &table_box_glyphs(style.border_style)
        .inner_h
        .repeat(width as usize),
    );
  }

  fn draw_full_border_line(
    &self,
    canvas: &mut CanvasService,
    target: LayerId,
    position: TablePosition,
    columns: &[EffectiveColumn],
    style: &TableStyle,
    edge: BoxGridEdge,
  ) {
    let TablePosition { x, y } = position;
    let widths = columns
      .iter()
      .map(|column| column.width)
      .collect::<Vec<_>>();
    let line = format_table_border(style.border_style, &widths, edge);
    self.draw_plain(canvas, target, x, y, &line);
  }

  fn draw_plain(&self, canvas: &mut CanvasService, target: LayerId, x: u16, y: u16, text: &str) {
    self.draw_text(
      canvas,
      target,
      &DrawTextParams {
        x,
        y,
        text: text.to_string(),
        max_height: Some(1),
        ..Default::default()
      },
    );
  }

  fn draw_text(&self, canvas: &mut CanvasService, target: LayerId, params: &DrawTextParams) {
    RenderService::new().draw_text(canvas, target, params);
  }
}

#[derive(Clone, Debug)]
struct EffectiveColumn {
  width: u16,
  min_width: u16,
  align: TableAlign,
  overflow: TableOverflow,
}

/// Return the canonical box-drawing glyphs for a table border preset.
pub(crate) const fn table_box_glyphs(style: TableBorderStyle) -> BoxGridGlyphs {
  match style {
    TableBorderStyle::Single => BoxGridStyle::Single.glyphs(),
    TableBorderStyle::Double => BoxGridStyle::Double.glyphs(),
    TableBorderStyle::DoubleOuterSingleInner => BoxGridStyle::DoubleOuterSingleInner.glyphs(),
  }
}

/// Format a horizontal table border or row divider line using canonical render glyphs.
pub(crate) fn format_table_border(
  style: TableBorderStyle,
  widths: &[u16],
  edge: BoxGridEdge,
) -> String {
  table_box_glyphs(style).horizontal_rule(widths, edge)
}

/// Compute balanced column widths for multi-column tabular text within `width`.
pub(crate) fn resolve_balanced_column_widths(
  rows: &[Vec<String>],
  width: u16,
  columns: usize,
  allow_overflow: bool,
) -> Vec<u16> {
  if columns == 0 {
    return Vec::new();
  }
  let mut widths = (0..columns)
    .map(|column| {
      rows
        .iter()
        .filter_map(|row| row.get(column))
        .map(|text| single_line_width(text))
        .max()
        .unwrap_or(1)
        .max(1)
    })
    .collect::<Vec<_>>();
  if allow_overflow {
    return widths;
  }
  let available = (width as usize)
    .saturating_sub(columns.saturating_add(1))
    .max(columns);
  let total = |values: &[u16]| values.iter().map(|value| *value as usize).sum::<usize>();
  if total(&widths) > available {
    let (mut low, mut high) = (1u16, *widths.iter().max().unwrap());
    while low < high {
      let middle = (u32::from(low) + u32::from(high)).div_ceil(2);
      if widths
        .iter()
        .map(|value| usize::from((*value).min(middle as u16)))
        .sum::<usize>()
        <= available
      {
        low = middle as u16;
      } else {
        high = middle as u16 - 1;
      }
    }
    for value in &mut widths {
      *value = (*value).min(low);
    }
  }
  let (mut low, mut high) = (1u16, width);
  while low < high {
    let middle = (u32::from(low) + u32::from(high)).div_ceil(2);
    if widths
      .iter()
      .map(|value| usize::from((*value).max(middle as u16)))
      .sum::<usize>()
      <= available
    {
      low = middle as u16;
    } else {
      high = middle as u16 - 1;
    }
  }
  for value in &mut widths {
    *value = (*value).max(low);
  }
  let remainder = available.saturating_sub(total(&widths));
  for value in widths.iter_mut().take(remainder) {
    *value = value.saturating_add(1);
  }
  widths
}

fn single_line_width(text: &str) -> u16 {
  text_layout::measure_draw_text(&DrawTextParams {
    text: text.to_string(),
    max_height: Some(1),
    wrap_mode: TextWrapMode::None,
    ..Default::default()
  })
  .0
}

fn validate_options(options: &TableOptions) -> bool {
  if options.columns.is_empty() {
    return false;
  }
  let mut keys = HashSet::new();
  options.columns.iter().all(|column| {
    !column.key.is_empty()
      && keys.insert(column.key.as_str())
      && column.width > 0
      && column.min_width > 0
      && column.min_width <= column.width
  })
}

fn effective_columns(
  columns: &[TableColumn],
  style: &TableStyle,
  available_width: u16,
  rows: &[TableRow],
  show_header: bool,
) -> Vec<EffectiveColumn> {
  let mut result = columns
    .iter()
    .enumerate()
    .map(|(index, column)| {
      let natural = natural_column_width(column, rows, index, show_header);
      EffectiveColumn {
        width: column.width.max(natural).max(column.min_width),
        min_width: column.min_width,
        align: column.align,
        overflow: column.overflow,
      }
    })
    .collect::<Vec<_>>();

  while required_width(&result, style) > available_width {
    let Some(index) = result
      .iter()
      .enumerate()
      .filter(|(_, column)| column.width > column.min_width)
      .max_by_key(|(_, column)| column.width)
      .map(|(index, _)| index)
    else {
      break;
    };
    result[index].width -= 1;
  }

  while required_width(&result, style) < available_width {
    let Some(index) = result
      .iter()
      .enumerate()
      .min_by_key(|(_, column)| column.width)
      .map(|(index, _)| index)
    else {
      break;
    };
    result[index].width += 1;
  }

  result
}

fn natural_column_width(
  column: &TableColumn,
  rows: &[TableRow],
  index: usize,
  show_header: bool,
) -> u16 {
  let header = if show_header {
    visible_width(&column.title)
  } else {
    0
  };
  let body = rows
    .iter()
    .filter_map(|row| row.cells.get(index))
    .map(|cell| visible_width(&cell.text))
    .max()
    .unwrap_or(0);
  header
    .max(body)
    .saturating_add(u16::from(header.max(body) > 0))
}

fn visible_width(text: &str) -> u16 {
  text_layout::measure_draw_text(&DrawTextParams {
    text: text.to_string(),
    max_height: Some(1),
    wrap_mode: TextWrapMode::None,
    ..Default::default()
  })
  .0
}

fn required_width(columns: &[EffectiveColumn], style: &TableStyle) -> u16 {
  let columns_width = columns.iter().map(|column| column.width).sum::<u16>();
  match style.border_mode {
    TableBorderMode::Full => columns_width.saturating_add(columns.len() as u16 + 1),
    TableBorderMode::None | TableBorderMode::HeaderOnly => columns_width.saturating_add(
      style
        .column_gap
        .saturating_mul(columns.len().saturating_sub(1) as u16),
    ),
  }
}

fn content_x(x: u16, style: &TableStyle) -> u16 {
  x.saturating_add(u16::from(style.border_mode == TableBorderMode::Full))
}

fn content_width(columns: &[EffectiveColumn], style: &TableStyle) -> u16 {
  required_width(columns, style).saturating_sub(match style.border_mode {
    TableBorderMode::Full => 2,
    TableBorderMode::None | TableBorderMode::HeaderOnly => 0,
  })
}

fn align_cell_text(text: &str, width: u16, align: TableAlign) -> String {
  let text_width = visible_width(text);
  if text_width >= width {
    return text.to_string();
  }
  let pad = width - text_width;
  let (left, right) = match align {
    TableAlign::Left => (0, pad),
    TableAlign::Center => (pad / 2, pad - pad / 2),
    TableAlign::Right => (pad, 0),
  };
  pad_rich_text(text, left as usize, right as usize)
}

fn row_height(columns: &[EffectiveColumn], cells: &[TableCell]) -> u16 {
  columns
    .iter()
    .enumerate()
    .map(|(index, column)| {
      let text_width = column.width.saturating_sub(u16::from(column.width > 1));
      if text_width == 0 {
        return 1;
      }
      let text = cells
        .get(index)
        .map(|cell| cell.text.as_str())
        .unwrap_or("");
      if column.overflow != TableOverflow::Wrap {
        return 1;
      }
      text_layout::measure_draw_text(&DrawTextParams {
        text: text.to_string(),
        max_width: Some(text_width),
        wrap_mode: TextWrapMode::Auto,
        non_truncate_word_wrap: true,
        ..Default::default()
      })
      .1
      .max(1)
    })
    .max()
    .unwrap_or(1)
}

fn pad_rich_text(text: &str, left: usize, right: usize) -> String {
  let left = " ".repeat(left);
  let right = " ".repeat(right);
  if let Some(rest) = text.strip_prefix("f%") {
    format!("f%{left}{rest}{right}")
  } else if !left.is_empty() && text.starts_with(r"\f") {
    format!("{left}{}{right}", &text[1..])
  } else {
    format!("{left}{text}{right}")
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use tg_service_canvas::CanvasService;

  #[test]
  fn right_aligned_cells_preserve_a_literal_rich_text_header() {
    let text = align_cell_text(r"\f%<b>A</b>", 12, TableAlign::Right);
    assert_eq!(text, "  f%<b>A</b>");
    assert_eq!(visible_width(&text), 12);
  }

  fn table() -> (TableService, UiObjectPool, TableId) {
    table_with_border_style(TableBorderStyle::Single)
  }

  fn table_with_border_style(
    border_style: TableBorderStyle,
  ) -> (TableService, UiObjectPool, TableId) {
    let service = TableService::new();
    let mut pool = UiObjectPool::new();
    let id = service
      .create(
        &mut pool,
        TableOptions {
          columns: vec![
            TableColumn::fixed("a", "A", 4),
            TableColumn::fixed("b", "B", 4),
          ],
          style: TableStyle {
            border_mode: TableBorderMode::Full,
            border_style,
            column_gap: 1,
            show_header: true,
            show_empty_message: true,
            empty_message: "empty".to_string(),
          },
        },
      )
      .unwrap();
    (service, pool, id)
  }

  #[test]
  fn create_validates_columns() {
    let service = TableService::new();
    let mut pool = UiObjectPool::new();
    assert!(
      service
        .create(&mut pool, TableOptions::new(vec![]))
        .is_none()
    );
    assert!(
      service
        .create(
          &mut pool,
          TableOptions::new(vec![
            TableColumn::fixed("a", "A", 4),
            TableColumn::fixed("a", "B", 4),
          ]),
        )
        .is_none()
    );
  }

  #[test]
  fn remove_clears_state() {
    let (service, mut pool, id) = table();
    assert!(service.exists(&pool, id));
    assert!(service.remove(&mut pool, id));
    assert!(!service.exists(&pool, id));
  }

  #[test]
  fn measurements_follow_rows_width_columns_and_style() {
    let (service, mut pool, id) = table();
    let mut layout = tg_service_layout::LayoutService::new();
    layout.resize_physical(20, 10);
    let mut canvas = CanvasService::new();
    let layer = pool.prepare_canvas(&mut canvas, &layout);
    let mut rows = vec![TableRow::from_texts(["abc", "two"])];
    for width in [11, 14, 14] {
      assert!(service.draw(
        &pool,
        &mut canvas,
        layer,
        TableDrawParams {
          id,
          x: 0,
          y: 0,
          width,
          height: 6,
          rows: &rows,
          row_offset: 0
        }
      ));
      let slot = pool.tables.tables[&id].measurements.borrow();
      let m = slot.as_ref().unwrap();
      assert_eq!(m.width, width);
      assert_eq!(m.rows, rows);
      assert_eq!(
        m.heights[0].get(),
        Some(&row_height(&m.columns, &rows[0].cells))
      );
      rows[0].cells[0].text.push('x');
    }
    let mut style = service.options(&pool, id).unwrap().style.clone();
    style.show_header = false;
    assert!(service.set_style(&mut pool, id, style));
    assert!(pool.tables.tables[&id].measurements.borrow().is_none());
    assert!(service.draw(
      &pool,
      &mut canvas,
      layer,
      TableDrawParams {
        id,
        x: 0,
        y: 0,
        width: 14,
        height: 6,
        rows: &rows,
        row_offset: 0
      }
    ));
    assert!(service.set_columns(&mut pool, id, vec![TableColumn::fixed("c", "C", 6)]));
    assert!(pool.tables.tables[&id].measurements.borrow().is_none());
  }

  #[test]
  fn draw_full_table_writes_cells() {
    let (service, pool, id) = table();
    let mut layout = tg_service_layout::LayoutService::new();
    layout.resize_physical(20, 10);
    let mut canvas = CanvasService::new();
    let primary = pool.prepare_canvas(&mut canvas, &layout);
    let rows = vec![TableRow::from_texts(["one", "two"])];
    assert!(service.draw(
      &pool,
      &mut canvas,
      primary,
      TableDrawParams {
        id,
        x: 0,
        y: 0,
        width: 11,
        height: 5,
        rows: &rows,
        row_offset: 0,
      },
    ));
    assert_eq!(canvas.layer_cell(primary, 0, 0).unwrap().text, "┌");
    assert_eq!(canvas.layer_cell(primary, 2, 3).unwrap().text, "o");
  }

  #[test]
  fn double_border_uses_double_chars() {
    let (service, pool, id) = table_with_border_style(TableBorderStyle::Double);
    let mut layout = tg_service_layout::LayoutService::new();
    layout.resize_physical(20, 10);
    let mut canvas = CanvasService::new();
    let primary = pool.prepare_canvas(&mut canvas, &layout);
    assert!(service.draw(
      &pool,
      &mut canvas,
      primary,
      TableDrawParams {
        id,
        x: 0,
        y: 0,
        width: 11,
        height: 5,
        rows: &[],
        row_offset: 0,
      },
    ));
    assert_eq!(canvas.layer_cell(primary, 0, 0).unwrap().text, "╔");
    assert_eq!(canvas.layer_cell(primary, 5, 0).unwrap().text, "╦");
    assert_eq!(canvas.layer_cell(primary, 0, 2).unwrap().text, "╠");
    assert_eq!(canvas.layer_cell(primary, 5, 2).unwrap().text, "╬");
    assert_eq!(canvas.layer_cell(primary, 0, 4).unwrap().text, "╚");
  }

  #[test]
  fn double_outer_single_inner_border_uses_mixed_chars() {
    let (service, pool, id) = table_with_border_style(TableBorderStyle::DoubleOuterSingleInner);
    let mut layout = tg_service_layout::LayoutService::new();
    layout.resize_physical(20, 10);
    let mut canvas = CanvasService::new();
    let primary = pool.prepare_canvas(&mut canvas, &layout);
    assert!(service.draw(
      &pool,
      &mut canvas,
      primary,
      TableDrawParams {
        id,
        x: 0,
        y: 0,
        width: 11,
        height: 5,
        rows: &[],
        row_offset: 0,
      },
    ));
    assert_eq!(canvas.layer_cell(primary, 0, 0).unwrap().text, "╔");
    assert_eq!(canvas.layer_cell(primary, 5, 0).unwrap().text, "╤");
    assert_eq!(canvas.layer_cell(primary, 0, 2).unwrap().text, "╟");
    assert_eq!(canvas.layer_cell(primary, 5, 2).unwrap().text, "┼");
    assert_eq!(canvas.layer_cell(primary, 5, 4).unwrap().text, "╧");
  }

  #[test]
  fn padding_keeps_rich_text_prefix() {
    assert_eq!(
      pad_rich_text("f%<fg:red>A</fg>", 1, 1),
      "f% <fg:red>A</fg> "
    );
  }

  #[test]
  fn wrap_columns_make_rows_taller() {
    let columns = vec![
      EffectiveColumn {
        width: 5,
        min_width: 3,
        align: TableAlign::Left,
        overflow: TableOverflow::Wrap,
      },
      EffectiveColumn {
        width: 5,
        min_width: 3,
        align: TableAlign::Left,
        overflow: TableOverflow::Ellipsis,
      },
    ];
    let cells = vec![
      TableCell {
        text: "supercalifragilistic".to_string(),
      },
      TableCell {
        text: "ok".to_string(),
      },
    ];

    assert!(row_height(&columns, &cells) > 1);
  }

  #[test]
  fn dynamic_columns_fill_available_width() {
    let columns = vec![
      TableColumn::fixed("a", "A", 4),
      TableColumn::fixed("b", "B", 4),
      TableColumn::fixed("c", "C", 4),
    ];
    let style = TableStyle {
      border_mode: TableBorderMode::Full,
      ..Default::default()
    };
    let rows = vec![TableRow::from_texts(["1", "2", "long long long value"])];
    let effective = effective_columns(&columns, &style, 30, &rows, true);

    assert_eq!(required_width(&effective, &style), 30);
    assert!(effective[2].width >= effective[0].width);
  }
}
