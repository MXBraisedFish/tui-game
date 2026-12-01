//! Content-sized table grids with styled cells and independent axis alignment.

use std::{collections::BTreeMap, num::NonZeroU16, ops::Range, time::Duration};

use tg_core_style::TextStyle;
use tg_service_canvas::{CanvasService, SliceId};
use tg_service_layout::Size;
use tg_service_text_layout::{DrawTextParams, LayoutLine, TextWrapMode, layout_text_lines};

use super::{TableBorderStyle, TableStyle, border_chars};

/// A single alignment setting, applied to the axes it addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridAlign {
  /// Use the natural start of each axis.
  Auto,
  /// Align horizontally to the left.
  Left,
  /// Center horizontally.
  HorizontalCenter,
  /// Align horizontally to the right.
  Right,
  /// Align vertically to the top.
  Top,
  /// Center vertically.
  VerticalCenter,
  /// Align vertically to the bottom.
  Bottom,
  /// Center on both axes.
  Center,
}

#[derive(Clone, Copy)]
enum Placement {
  Start,
  Center,
  End,
}

impl Placement {
  fn offset(self, free: usize) -> usize {
    match self {
      Self::Start => 0,
      Self::Center => free / 2,
      Self::End => free,
    }
  }
}

impl GridAlign {
  fn axes(self) -> (Option<Placement>, Option<Placement>) {
    use Placement::{Center, End, Start};
    match self {
      Self::Auto => (Some(Start), Some(Start)),
      Self::Left => (Some(Start), None),
      Self::HorizontalCenter => (Some(Center), None),
      Self::Right => (Some(End), None),
      Self::Top => (None, Some(Start)),
      Self::VerticalCenter => (None, Some(Center)),
      Self::Bottom => (None, Some(End)),
      Self::Center => (Some(Center), Some(Center)),
    }
  }
}

/// Default and per-position settings, with zero-based row and column indices.
///
/// # Fields
///
/// * `default` - The fallback alignment for each axis.
/// * `rows`, `cols`, `cells` - Overrides for the indicated positions.
#[derive(Clone, Debug)]
pub struct GridAlignment {
  /// The horizontal setting followed by the vertical setting.
  pub default: (GridAlign, GridAlign),
  /// Overrides for a row, applied after overrides for a column.
  pub rows: BTreeMap<usize, GridAlign>,
  /// Overrides for a column, applied after the defaults.
  pub cols: BTreeMap<usize, GridAlign>,
  /// Overrides for individual cells, applied last.
  pub cells: BTreeMap<usize, BTreeMap<usize, GridAlign>>,
}

impl Default for GridAlignment {
  fn default() -> Self {
    Self {
      default: (GridAlign::Left, GridAlign::Top),
      rows: BTreeMap::new(),
      cols: BTreeMap::new(),
      cells: BTreeMap::new(),
    }
  }
}

impl GridAlignment {
  fn resolve(&self, row: usize, col: usize) -> (Placement, Placement) {
    let mut horizontal = self.default.0.axes().0.unwrap_or(Placement::Start);
    let mut vertical = self.default.1.axes().1.unwrap_or(Placement::Start);
    for alignment in [
      self.cols.get(&col),
      self.rows.get(&row),
      self.cells.get(&row).and_then(|row| row.get(&col)),
    ]
    .into_iter()
    .flatten()
    {
      let (next_horizontal, next_vertical) = alignment.axes();
      horizontal = next_horizontal.unwrap_or(horizontal);
      vertical = next_vertical.unwrap_or(vertical);
    }
    (horizontal, vertical)
  }
}

/// A finite size limit or an unbounded size, shared or indexed by row or column.
#[derive(Clone, Debug)]
pub enum GridLimit {
  /// Apply the same limit to every index. `None` means unbounded.
  Uniform(Option<NonZeroU16>),
  /// Apply limits to zero-based indices. Unspecified entries are unbounded.
  Indexed(BTreeMap<usize, Option<NonZeroU16>>),
}

impl GridLimit {
  fn at(&self, index: usize) -> Option<u16> {
    match self {
      Self::Uniform(limit) => *limit,
      Self::Indexed(limits) => limits.get(&index).copied().flatten(),
    }
    .map(NonZeroU16::get)
  }
}

/// Presentation settings for a content-sized grid.
///
/// # Fields
///
/// * `auto_wrap`, `overflow_scroll` - The policies for overflow within a column.
/// * `align` - Position-specific alignment settings.
/// * `max_width`, `max_height` - Limits for column width and row height.
/// * `fixed_width`, `fixed_height` - Whether to use each finite limit as the actual size.
#[derive(Clone, Debug)]
pub struct TableGridOptions {
  /// Wrap words within columns that have a finite width limit.
  pub auto_wrap: bool,
  /// Scroll overflowing lines horizontally when wrapping is disabled.
  pub overflow_scroll: bool,
  /// Default and per-position text alignment.
  pub align: GridAlignment,
  /// Width limits indexed by column.
  pub max_width: GridLimit,
  /// Height limits indexed by row.
  pub max_height: GridLimit,
  /// Fill the finite column width even if the content is narrower.
  pub fixed_width: bool,
  /// Fill the finite row height even if the content is shorter.
  pub fixed_height: bool,
}

impl Default for TableGridOptions {
  fn default() -> Self {
    Self {
      auto_wrap: true,
      overflow_scroll: true,
      align: GridAlignment::default(),
      max_width: GridLimit::Uniform(None),
      max_height: GridLimit::Uniform(None),
      fixed_width: true,
      fixed_height: true,
    }
  }
}

struct CellLine {
  line: LayoutLine,
  offsets: Vec<usize>,
}

struct GridCell {
  lines: Vec<CellLine>,
  width: usize,
}

impl CellLine {
  fn paint_window(
    &self,
    source: Range<usize>,
    target_x: usize,
    y: usize,
    paint: &mut impl FnMut(usize, usize, &str, TextStyle),
  ) {
    let index = self
      .offsets
      .partition_point(|offset| *offset < source.start);
    for (&offset, item) in self.offsets[index..].iter().zip(&self.line.items[index..]) {
      if offset + item.width > source.end {
        break;
      }
      paint(
        target_x + offset - source.start,
        y,
        &item.text,
        item.style.clone(),
      );
    }
  }
}

impl From<LayoutLine> for CellLine {
  fn from(line: LayoutLine) -> Self {
    let mut offset = 0;
    let offsets = line
      .items
      .iter()
      .map(|item| {
        let start = offset;
        offset += item.width;
        start
      })
      .collect();
    Self { line, offsets }
  }
}

/// An owned grid and its cached layout, independent of the target surface or animation clock.
pub struct TableGrid {
  content: Vec<Vec<String>>,
  options: TableGridOptions,
  cells: Vec<Vec<GridCell>>,
  column_edges: Vec<usize>,
  row_edges: Vec<usize>,
}

impl TableGrid {
  /// Resolve cell text into lines and measure the grid including its borders.
  pub fn new(content: Vec<Vec<String>>, options: TableGridOptions) -> Self {
    let columns = content.iter().map(Vec::len).max().unwrap_or(0);
    let mut widths = vec![1; columns];
    let mut heights = vec![1; content.len()];
    let cells = content
      .iter()
      .enumerate()
      .map(|(row, cells)| {
        cells
          .iter()
          .enumerate()
          .map(|(col, text)| {
            let limit = options.max_width.at(col);
            let wrap = options.auto_wrap && limit.is_some();
            let lines = layout_text_lines(&DrawTextParams {
              text: text.clone(),
              max_width: if wrap { limit } else { None },
              wrap_mode: if wrap {
                TextWrapMode::Auto
              } else {
                TextWrapMode::Normal
              },
              ..Default::default()
            });
            let width = lines.iter().map(|line| line.width).max().unwrap_or(0);
            widths[col] = widths[col].max(width);
            heights[row] = heights[row].max(lines.len());
            GridCell {
              lines: lines.into_iter().map(CellLine::from).collect(),
              width,
            }
          })
          .collect()
      })
      .collect();
    Self {
      content,
      column_edges: axis_edges(widths, &options.max_width, options.fixed_width),
      row_edges: axis_edges(heights, &options.max_height, options.fixed_height),
      options,
      cells,
    }
  }

  /// Return the table's stored cell text.
  pub fn content(&self) -> &[Vec<String>] {
    &self.content
  }

  /// Return the stored presentation settings.
  pub fn options(&self) -> &TableGridOptions {
    &self.options
  }

  /// Measure the grid's border-inclusive extent from the target surface's origin.
  pub fn extent_at(&self, position: (i32, i32)) -> Size {
    if self.column_edges.len() <= 1 || self.row_edges.len() <= 1 {
      return Size::default();
    }
    let extent = |edge: usize, coordinate: i32| {
      (edge as i64 + 1 + i64::from(coordinate)).clamp(0, i64::from(u16::MAX)) as u16
    };
    Size {
      width: extent(*self.column_edges.last().unwrap(), position.0),
      height: extent(*self.row_edges.last().unwrap(), position.1),
    }
  }

  /// Paint the visible part of the grid without shifting its layout when clipped.
  ///
  /// # Arguments
  ///
  /// * `canvas` - The destination canvas for the current frame.
  /// * `target` - The destination slice, or `None` for the base.
  /// * `position` - The signed grid origin within the target.
  /// * `elapsed` - Time since the table's scroll animation began.
  pub fn draw(
    &self,
    canvas: &mut CanvasService,
    target: Option<SliceId>,
    position: (i32, i32),
    elapsed: Duration,
  ) {
    if self.column_edges.len() <= 1 || self.row_edges.len() <= 1 {
      return;
    }
    let Some((clip, origin, _)) = canvas.surface_geometry(target) else {
      return;
    };
    let table_x = i64::from(origin.0) + i64::from(position.0);
    let table_y = i64::from(origin.1) + i64::from(position.1);
    let columns = visible_range(
      clip.x,
      clip.width,
      table_x,
      *self.column_edges.last().unwrap(),
    );
    let rows = visible_range(
      clip.y,
      clip.height,
      table_y,
      *self.row_edges.last().unwrap(),
    );
    if columns.is_empty() || rows.is_empty() {
      return;
    }
    let mut paint = |x, y, text: &str, style| {
      let Ok(x) = i32::try_from(i64::from(position.0) + x as i64) else {
        return;
      };
      let Ok(y) = i32::try_from(i64::from(position.1) + y as i64) else {
        return;
      };
      if let Some(id) = target {
        canvas.styled_text_on(id, x, y, text, style);
      } else {
        canvas.styled_text(x, y, text, style);
      }
    };
    let border = border_chars(&TableStyle {
      border_style: TableBorderStyle::Single,
      ..Default::default()
    });
    let first_col = self
      .column_edges
      .partition_point(|edge| *edge < columns.start);
    let last_col = self
      .column_edges
      .partition_point(|edge| *edge < columns.end);
    for y in rows {
      match self.row_edges.binary_search(&y) {
        Ok(edge) => {
          let (left, join, right) = if edge == 0 {
            (border.top_left, border.top_sep, border.top_right)
          } else if edge + 1 == self.row_edges.len() {
            (border.bottom_left, border.bottom_sep, border.bottom_right)
          } else {
            (border.mid_left, border.mid_sep, border.mid_right)
          };
          let mut edges = (first_col..last_col).peekable();
          for x in columns.clone() {
            let text = if edges.peek().is_some_and(|&col| self.column_edges[col] == x) {
              let col = edges.next().unwrap();
              if col == 0 {
                left
              } else if col + 1 == self.column_edges.len() {
                right
              } else {
                join
              }
            } else {
              border.outer_h
            };
            paint(x, y, text, TextStyle::default());
          }
        }
        Err(edge) => {
          for &x in &self.column_edges[first_col..last_col] {
            paint(x, y, border.outer_v, TextStyle::default());
          }
          for col in first_col.saturating_sub(1)..last_col.min(self.column_edges.len() - 1) {
            self.paint_cell_line((edge - 1, col), y, &columns, elapsed, &mut paint);
          }
        }
      }
    }
  }

  fn paint_cell_line(
    &self,
    (row, col): (usize, usize),
    y: usize,
    visible: &Range<usize>,
    elapsed: Duration,
    paint: &mut impl FnMut(usize, usize, &str, TextStyle),
  ) {
    let Some(cell) = self.cells[row].get(col) else {
      return;
    };
    let (horizontal, vertical) = self.options.align.resolve(row, col);
    let height = self.row_edges[row + 1] - self.row_edges[row] - 1;
    let offset_y = y - self.row_edges[row] - 1;
    let line_count = cell.lines.len();
    let line = if line_count > height {
      cell
        .lines
        .get(offset_y + vertical.offset(line_count - height))
    } else {
      offset_y
        .checked_sub(vertical.offset(height - line_count))
        .and_then(|index| cell.lines.get(index))
    };
    let Some(line) = line else {
      return;
    };

    let start = self.column_edges[col] + 1;
    let end = self.column_edges[col + 1];
    let width = end - start;
    let clip = visible.start.max(start)..visible.end.min(end);
    if clip.is_empty() {
      return;
    }
    let line_width = line.line.width;
    if self.options.overflow_scroll && !self.options.auto_wrap && cell.width > width {
      // Move every line of the cell through one viewport so multiline content stays aligned.
      let scroll = scroll_offset(cell.width - width, elapsed);
      let line_start = horizontal.offset(cell.width - line_width);
      let clip_start = scroll + clip.start - start;
      let clip_end = scroll + clip.end - start;
      let first = clip_start.max(line_start);
      let last = clip_end.min(line_start + line_width);
      if first < last {
        line.paint_window(
          first - line_start..last - line_start,
          clip.start + first - clip_start,
          y,
          paint,
        );
      }
      return;
    }

    let overflow = line_width.saturating_sub(width);
    let (left_dots, right_dots) = if overflow > 0 && !self.options.auto_wrap {
      match horizontal {
        Placement::Start => (0, 3.min(width)),
        Placement::Center => (3.min(width.div_ceil(2)), 3.min(width / 2)),
        Placement::End => (3.min(width), 0),
      }
    } else {
      (0, 0)
    };
    for x in (start..start + left_dots).chain(end - right_dots..end) {
      if clip.contains(&x) {
        paint(x, y, ".", TextStyle::default());
      }
    }
    let text_x = start + left_dots + horizontal.offset(width.saturating_sub(line_width));
    let source = horizontal.offset(overflow) + left_dots;
    let first = clip.start.max(text_x);
    let last = clip.end.min(end - right_dots);
    if first < last {
      line.paint_window(
        source + first - text_x..source + last - text_x,
        first,
        y,
        paint,
      );
    }
  }
}

fn axis_edges(natural: Vec<usize>, limits: &GridLimit, fixed: bool) -> Vec<usize> {
  let mut edges = Vec::with_capacity(natural.len() + 1);
  edges.push(0);
  for (index, size) in natural.into_iter().enumerate() {
    let size = match limits.at(index).map(usize::from) {
      Some(limit) if fixed => limit,
      Some(limit) => size.min(limit),
      None => size,
    };
    edges.push(edges[index] + size + 1);
  }
  edges
}

fn visible_range(start: u16, length: u16, origin: i64, last_edge: usize) -> Range<usize> {
  let start = i64::from(start) - origin;
  let end = start + i64::from(length);
  let limit = last_edge as i64 + 1;
  start.clamp(0, limit) as usize..end.clamp(0, limit) as usize
}

fn scroll_offset(overflow: usize, elapsed: Duration) -> usize {
  let duration = overflow as u128 * 700;
  let leg = duration + 2_000;
  let time = elapsed.as_millis() % (2 * leg);
  if time < leg {
    (time.saturating_sub(2_000) / 700) as usize
  } else {
    overflow - ((time - leg).saturating_sub(2_000) / 700) as usize
  }
}
