//! Storage management view page state, user commands, and terminal-cell presentation.

use std::path::Path;
use std::time::Duration;

use crate::host_engine::services::{
  ActionMapEntry, DrawTextParams, HitAreaEvent, HitAreaId, HitAreaOptions, HitAreaService,
  I18nService, KeyState, LayerId, LayerService, LayoutService, MouseButton, Rect, RenderService,
  RichTextParams, RuntimeObjectPool, RuntimeObjectPoolOwner, StorageScan, StorageService,
  TableBorderMode, TableColumn, TableDrawParams, TableId, TableOptions, TableOverflow, TableRow,
  TableService, TableStyle, USAGE_PATHS, UiEvent, UiObjectPool, UiObjectPoolOwner,
};

const ROW_LEN: usize = USAGE_PATHS.len();
const NS: &str = "storage_management_view";
const SCROLL_STEP: Duration = Duration::from_millis(160);

const ROW_KEYS: &[&str] = &[
  "storage_management_view.name.root",
  "storage_management_view.name.data",
  "storage_management_view.name.cache",
  "storage_management_view.name.log",
  "storage_management_view.name.profile",
  "storage_management_view.name.mod",
];

#[derive(Clone)]
struct StorageRow {
  label_key: &'static str,
  display_path: String,
  full_path: String,
  bytes: Option<u64>,
}

/// The state and owned widgets of the storage management view view.
pub struct StorageManagementViewUi {
  objects: UiObjectPool,
  runtime_objects: RuntimeObjectPool,
  back_area: HitAreaId,
  path_areas: [HitAreaId; ROW_LEN],
  table: TableId,
  rows: Vec<StorageRow>,
  scan: Option<StorageScan>,
  root_scroll_x: u16,
  root_scroll_forward: bool,
  scroll_elapsed: Duration,
}

/// Resolved geometry and positions used to display storage management view.
pub(crate) struct StorageManagementViewLayout {
  title_x: u16,
  title_y: u16,
  table: Rect,
  name_col: u16,
  size_col: u16,
  path_col: u16,
  tip_x: u16,
  tip_y: u16,
  hint_x: u16,
  hint_y: u16,
}

/// An application request produced by storage management view interactions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StorageManagementViewCommand {
  /// A request to back.
  Back,
  /// A request to copy all.
  CopyAll(String),
  /// A request to copy path.
  CopyPath(String),
}

impl UiObjectPoolOwner for StorageManagementViewUi {
  fn objects(&self) -> &UiObjectPool {
    &self.objects
  }

  fn objects_mut(&mut self) -> &mut UiObjectPool {
    &mut self.objects
  }
}

impl RuntimeObjectPoolOwner for StorageManagementViewUi {
  fn runtime_objects(&self) -> &RuntimeObjectPool {
    &self.runtime_objects
  }

  fn runtime_objects_mut(&mut self) -> &mut RuntimeObjectPool {
    &mut self.runtime_objects
  }
}

impl StorageManagementViewUi {
  /// Create the storage management view view and allocate its owned UI objects.
  ///
  /// # Panics
  ///
  /// Panic if an internal invariant is violated: `storage management table options are valid`.
  pub fn init(hit_area: &HitAreaService, table: &TableService) -> Self {
    let mut objects = UiObjectPool::new();
    let table_id = table
      .create(&mut objects, Self::table_options(8, 8, 20))
      .expect("storage management table options are valid");
    Self {
      back_area: hit_area.create(&mut objects, HitAreaOptions::default()),
      path_areas: std::array::from_fn(|_| hit_area.create(&mut objects, HitAreaOptions::default())),
      table: table_id,
      objects,
      runtime_objects: RuntimeObjectPool::new(),
      rows: Vec::new(),
      scan: None,
      root_scroll_x: 0,
      root_scroll_forward: true,
      scroll_elapsed: Duration::ZERO,
    }
  }

  /// Return the shortcuts currently enabled by the storage management view view.
  pub fn action_map() -> Vec<ActionMapEntry> {
    vec![
      ActionMapEntry {
        action: "storage_management_view.back".to_string(),
        description: "Back to storage management".to_string(),
        keys: vec![vec!["esc".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "storage_management_view.copy".to_string(),
        description: "Copy all storage paths".to_string(),
        keys: vec![vec!["ctrl".to_string(), "c".to_string()]],
        priority: 0,
      },
    ]
  }

  fn table_options(name_col: u16, size_col: u16, path_col: u16) -> TableOptions {
    TableOptions {
      columns: vec![
        TableColumn::fixed("name", "", name_col).overflow(TableOverflow::Ellipsis),
        TableColumn::fixed("size", "", size_col).overflow(TableOverflow::Ellipsis),
        TableColumn::fixed("path", "", path_col).overflow(TableOverflow::Ellipsis),
      ],
      style: TableStyle {
        border_mode: TableBorderMode::Full,
        border_style: Default::default(),
        column_gap: 0,
        show_header: true,
        show_empty_message: false,
        empty_message: String::new(),
      },
    }
  }

  fn table_columns(
    positions: &StorageManagementViewLayout,
    i18n: &I18nService,
  ) -> Vec<TableColumn> {
    vec![
      TableColumn::fixed(
        "name",
        format!(
          "f%<fg:bright_yellow>{}</fg>",
          i18n.get_runtime_text(NS, "storage_management_view.name")
        ),
        positions.name_col,
      ),
      TableColumn::fixed(
        "size",
        format!(
          "f%<fg:bright_yellow>{}</fg>",
          i18n.get_runtime_text(NS, "storage_management_view.size")
        ),
        positions.size_col,
      ),
      TableColumn::fixed(
        "path",
        format!(
          "f%<fg:bright_yellow>{}</fg>",
          i18n.get_runtime_text(NS, "storage_management_view.path")
        ),
        positions.path_col,
      ),
    ]
  }

  /// Interpret a storage management view UI event and return the requested application command.
  pub fn handle_event(
    &mut self,
    event: &UiEvent,
    i18n: &I18nService,
  ) -> Option<StorageManagementViewCommand> {
    match event {
      UiEvent::HitArea(HitAreaEvent::Click {
        id,
        button: MouseButton::Left,
        ..
      }) => {
        let index = self.path_areas.iter().position(|area| area == id)?;
        self
          .rows
          .get(index)
          .map(|row| StorageManagementViewCommand::CopyPath(row.full_path.clone()))
      }
      UiEvent::HitArea(HitAreaEvent::Press {
        button: MouseButton::Right,
        ..
      }) => Some(StorageManagementViewCommand::Back),
      UiEvent::Action(event) if event.state == KeyState::Pressed => match event.action.as_str() {
        "storage_management_view.back" => Some(StorageManagementViewCommand::Back),
        "storage_management_view.copy" => Some(StorageManagementViewCommand::CopyAll(
          self.copy_all_text(i18n),
        )),
        _ => None,
      },
      _ => None,
    }
  }

  /// Advance the storage management view view's transient state for this host frame.
  ///
  /// # Arguments
  ///
  /// * `dt` - The elapsed duration applied to this update.
  /// * `layout` - The service resolving terminal sizes and positions.
  /// * `i18n` - The service resolving localized text.
  pub fn update(&mut self, dt: Duration, layout: &LayoutService, i18n: &I18nService) {
    self.scroll_elapsed += dt;
    if self.scroll_elapsed < SCROLL_STEP || self.rows.is_empty() {
      return;
    }
    self.scroll_elapsed = Duration::ZERO;

    let positions = self.compute_positions(layout, i18n);
    let max_scroll = self.root_max_scroll(positions.path_col);
    if max_scroll == 0 {
      self.root_scroll_x = 0;
      self.root_scroll_forward = true;
      return;
    }
    if self.root_scroll_forward {
      self.root_scroll_x = self.root_scroll_x.saturating_add(1).min(max_scroll);
      self.root_scroll_forward = self.root_scroll_x < max_scroll;
    } else {
      self.root_scroll_x = self.root_scroll_x.saturating_sub(1);
      self.root_scroll_forward = self.root_scroll_x == 0;
    }
  }

  /// Draw the storage management view view and register interaction regions in its assigned
  /// surfaces.
  ///
  /// # Arguments
  ///
  /// * `render` - The drawing service used to render terminal cells.
  /// * `canvas` - The clipped canvas used for drawing.
  /// * `layer` - The destination host layer slice.
  /// * `layout` - The service resolving terminal sizes and positions.
  /// * `i18n` - The service resolving localized text.
  /// * `hit_area` - The hit area.
  /// * `table` - The Lua table to inspect or convert.
  #[allow(clippy::too_many_arguments)]
  pub fn render(
    &mut self,
    render: &mut RenderService,
    canvas: &mut LayerService,
    layer: LayerId,
    layout: &LayoutService,
    i18n: &I18nService,
    hit_area: &HitAreaService,
    table: &TableService,
  ) {
    let positions = self.compute_positions(layout, i18n);
    self.draw_content(render, canvas, layer, &positions, i18n, table);

    let viewport = layout.developer_viewport_rect();
    hit_area.render(&mut self.objects, self.back_area, layer, viewport, canvas);
    let path_x = positions
      .table
      .x
      .saturating_add(1)
      .saturating_add(positions.name_col)
      .saturating_add(1)
      .saturating_add(positions.size_col)
      .saturating_add(1);
    for (index, id) in self.path_areas.into_iter().enumerate() {
      hit_area.render(
        &mut self.objects,
        id,
        layer,
        Rect {
          x: path_x,
          y: positions
            .table
            .y
            .saturating_add(3)
            .saturating_add(index as u16),
          width: positions.path_col,
          height: 1,
        },
        canvas,
      );
    }
  }

  pub(crate) fn invalidate_usage(&mut self) {
    self.scan = None;
    self.rows.clear();
  }

  pub(crate) fn poll_usage(
    &mut self,
    storage: &StorageService,
    start: impl FnOnce() -> StorageScan,
  ) {
    if let Some(scan) = &self.scan
      && let Some(sizes) = scan.poll()
    {
      for (row, bytes) in self.rows.iter_mut().zip(sizes) {
        row.bytes = bytes;
      }
      self.scan = None;
    }
    if !self.rows.is_empty() {
      return;
    }
    self.scan = Some(start());
    let root = storage.root_dir().to_owned();
    self.rows = ROW_KEYS
      .iter()
      .zip(USAGE_PATHS)
      .map(|(&label_key, relative)| {
        let full = if relative.is_empty() {
          root.clone()
        } else {
          storage.path(relative)
        };
        StorageRow {
          label_key,
          display_path: if relative.is_empty() {
            display_path_string(&full)
          } else {
            format!("[root]/{}", relative.replace('\\', "/"))
          },
          bytes: None,
          full_path: system_path_string(&full),
        }
      })
      .collect();
  }

  fn compute_positions(
    &self,
    layout: &LayoutService,
    i18n: &I18nService,
  ) -> StorageManagementViewLayout {
    let params = self.build_key_params();
    let viewport = layout.developer_viewport_rect();
    let max_width = layout
      .developer_width()
      .saturating_sub(32)
      .max(layout.developer_width().min(48));

    let title = i18n.get_runtime_text(NS, "storage_management_view.title");
    let title_w = crate::host_engine::services::measure_text_width(&title, None);
    let title_x =
      viewport
        .x
        .saturating_add(layout.resolve_x(LayoutService::ALIGN_CENTER, title_w, 0));
    let title_y = viewport.y.saturating_add(1);

    let hint = self.hint(i18n);
    let hint_w = crate::host_engine::services::measure_text_width(&hint, Some(&params));
    let hint_x =
      viewport
        .x
        .saturating_add(layout.resolve_x(LayoutService::ALIGN_CENTER, hint_w, 0));
    let hint_y = viewport
      .y
      .saturating_add(layout.developer_height().saturating_sub(1));

    let tip = i18n.get_runtime_text(NS, "storage_management_view.tip");
    let tip_w = crate::host_engine::services::measure_text_width(&tip, None);
    let tip_x = viewport
      .x
      .saturating_add(layout.resolve_x(LayoutService::ALIGN_CENTER, tip_w, 0));
    let tip_y = hint_y.saturating_sub(1);

    let name_col = self
      .rows
      .iter()
      .map(|row| {
        crate::host_engine::services::measure_text_width(
          &i18n.get_runtime_text(NS, row.label_key),
          None,
        )
      })
      .chain([crate::host_engine::services::measure_text_width(
        &i18n.get_runtime_text(NS, "storage_management_view.name"),
        None,
      )])
      .max()
      .unwrap_or(8)
      .saturating_add(2);
    let size_col = self
      .rows
      .iter()
      .map(|row| {
        crate::host_engine::services::measure_text_width(&self.format_size(row.bytes, i18n), None)
      })
      .chain([crate::host_engine::services::measure_text_width(
        &i18n.get_runtime_text(NS, "storage_management_view.size"),
        None,
      )])
      .max()
      .unwrap_or(8)
      .saturating_add(2);
    let desired_path = self
      .rows
      .iter()
      .map(|row| crate::host_engine::services::measure_text_width(&row.display_path, None))
      .chain([crate::host_engine::services::measure_text_width(
        &i18n.get_runtime_text(NS, "storage_management_view.path"),
        None,
      )])
      .max()
      .unwrap_or(20)
      .saturating_add(2)
      .min(80);
    let desired_width = name_col
      .saturating_add(size_col)
      .saturating_add(desired_path)
      .saturating_add(4);
    let table_width = desired_width.min(max_width).max(32.min(max_width));
    let fixed = name_col.saturating_add(size_col).saturating_add(4);
    let path_col = table_width.saturating_sub(fixed).max(8);
    let table_width = fixed.saturating_add(path_col);
    let table_height = ROW_LEN as u16 + 4;
    let table_x =
      viewport
        .x
        .saturating_add(layout.resolve_x(LayoutService::ALIGN_CENTER, table_width, 0));
    let upper = title_y.saturating_add(2);
    let lower = tip_y.saturating_sub(1);
    let available = lower.saturating_sub(upper);
    let table_y = if available > table_height {
      upper.saturating_add((available - table_height) / 2)
    } else {
      upper
    };

    StorageManagementViewLayout {
      title_x,
      title_y,
      table: Rect {
        x: table_x,
        y: table_y,
        width: table_width,
        height: table_height,
      },
      name_col,
      size_col,
      path_col,
      tip_x,
      tip_y,
      hint_x,
      hint_y,
    }
  }

  #[allow(clippy::too_many_arguments)]
  fn draw_content(
    &mut self,
    render: &mut RenderService,
    canvas: &mut LayerService,
    layer: LayerId,
    positions: &StorageManagementViewLayout,
    i18n: &I18nService,
    table: &TableService,
  ) {
    self.draw_text(
      render,
      canvas,
      layer,
      positions.title_x,
      positions.title_y,
      format!(
        "f%<fg:bright_magenta>{}</fg>",
        i18n.get_runtime_text(NS, "storage_management_view.title")
      ),
    );
    self.draw_table(canvas, layer, positions, i18n, table);
    self.draw_text(
      render,
      canvas,
      layer,
      positions.tip_x,
      positions.tip_y,
      format!(
        "f%<fg:white>{}</fg>",
        i18n.get_runtime_text(NS, "storage_management_view.tip")
      ),
    );
    self.draw_text_with_params(
      render,
      canvas,
      layer,
      positions.hint_x,
      positions.hint_y,
      self.hint(i18n),
      Some(self.build_key_params()),
    );
  }

  fn draw_table(
    &mut self,
    canvas: &mut LayerService,
    layer: LayerId,
    positions: &StorageManagementViewLayout,
    i18n: &I18nService,
    table: &TableService,
  ) {
    let _ = table.set_columns(
      &mut self.objects,
      self.table,
      Self::table_columns(positions, i18n),
    );
    let rows = self
      .rows
      .iter()
      .enumerate()
      .map(|(index, row)| {
        TableRow::from_texts([
          format!(
            "f%<fg:bright_cyan>{}</fg>",
            i18n.get_runtime_text(NS, row.label_key)
          ),
          self.format_size(row.bytes, i18n),
          tg_service_rich_text::RichTextService::new().literal_markup(&self.visible_path(
            index,
            row,
            positions.path_col,
          )),
        ])
      })
      .collect::<Vec<_>>();
    let _ = table.draw(
      &self.objects,
      canvas,
      layer,
      TableDrawParams {
        id: self.table,
        x: positions.table.x,
        y: positions.table.y,
        width: positions.table.width,
        height: positions.table.height,
        rows: &rows,
        row_offset: 0,
      },
    );
  }

  fn visible_path(&self, index: usize, row: &StorageRow, width: u16) -> String {
    if index != 0 {
      return row.display_path.clone();
    }
    let content_width = width.saturating_sub(1);
    scroll_window(&row.display_path, self.root_scroll_x, content_width)
  }

  fn root_max_scroll(&self, width: u16) -> u16 {
    let Some(row) = self.rows.first() else {
      return 0;
    };
    let columns: usize = tg_core_unicode::grapheme_columns(&row.display_path)
      .map(|(_, columns)| columns)
      .sum();
    u16::try_from(columns.saturating_sub(usize::from(width.saturating_sub(1)))).unwrap_or(u16::MAX)
  }

  fn format_size(&self, bytes: Option<u64>, i18n: &I18nService) -> String {
    let Some(bytes) = bytes else {
      return if self.scan.is_some() { "..." } else { "—" }.into();
    };
    let mut value = bytes as f64 / 1024.0;
    let mut key = "storage_management_view.size.k";
    if value >= 1024.0 {
      value /= 1024.0;
      key = "storage_management_view.size.m";
    }
    if value >= 1024.0 {
      value /= 1024.0;
      key = "storage_management_view.size.g";
    }
    format!("{:.1} {}", value, i18n.get_runtime_text(NS, key))
  }

  fn copy_all_text(&self, i18n: &I18nService) -> String {
    self
      .rows
      .iter()
      .map(|row| {
        format!(
          "{}: {}",
          i18n.get_runtime_text(NS, row.label_key),
          row.full_path
        )
      })
      .collect::<Vec<_>>()
      .join("\n")
  }

  fn hint(&self, i18n: &I18nService) -> String {
    format!(
      "f%<fg:rgb(85,87,83)>{}  {}</fg>",
      i18n.get_runtime_text(NS, "storage_management_view.action.copy"),
      i18n.get_runtime_text(NS, "storage_management_view.action.back")
    )
  }

  fn build_key_params(&self) -> RichTextParams {
    RichTextParams::from_action_map(&Self::action_map(), "storage_management_view.")
  }

  fn draw_text(
    &self,
    render: &mut RenderService,
    canvas: &mut LayerService,
    layer: LayerId,
    x: u16,
    y: u16,
    text: impl Into<String>,
  ) {
    self.draw_text_with_params(render, canvas, layer, x, y, text, None);
  }

  #[allow(clippy::too_many_arguments)]
  fn draw_text_with_params(
    &self,
    render: &mut RenderService,
    canvas: &mut LayerService,
    layer: LayerId,
    x: u16,
    y: u16,
    text: impl Into<String>,
    params: Option<RichTextParams>,
  ) {
    render.draw_text(
      canvas,
      layer,
      &DrawTextParams {
        x,
        y,
        text: text.into(),
        params,
        ..Default::default()
      },
    );
  }
}

fn system_path_string(path: &Path) -> String {
  let value = path.to_string_lossy().to_string();
  strip_windows_verbatim_prefix(&value)
}

fn display_path_string(path: &Path) -> String {
  system_path_string(path).replace('\\', "/")
}

fn strip_windows_verbatim_prefix(path: &str) -> String {
  if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
    return format!(r"\\{}", rest);
  }
  path.strip_prefix(r"\\?\").unwrap_or(path).to_string()
}

fn scroll_window(text: &str, offset: u16, width: u16) -> String {
  if width == 0 {
    return String::new();
  }
  let start = usize::from(offset);
  let end = start + usize::from(width);
  let mut current = 0;
  let mut result = String::new();
  for (grapheme, columns) in tg_core_unicode::grapheme_columns(text) {
    let next = current + columns;
    if next > end {
      break;
    }
    if columns != 0 && next > start {
      if current < start {
        // Leave the clipped portion blank so following glyphs keep their columns.
        result.push_str(&" ".repeat(next - start));
      } else {
        result.push_str(grapheme);
      }
    }
    current = next;
  }
  result
}

#[cfg(test)]
mod tests {
  use super::scroll_window;

  #[test]
  fn path_window_keeps_clusters_and_columns_at_both_edges() {
    for wide in [
      "\u{4e2d}",
      "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
      "\u{1f1e8}\u{1f1f3}",
      "\u{1f44d}\u{1f3fd}",
      "\u{2708}\u{fe0f}",
    ] {
      let path = format!("e\u{0301}{wide}z");
      assert_eq!(scroll_window(&path, 0, 0), "");
      assert_eq!(scroll_window(&path, 0, 1), "e\u{0301}");
      assert_eq!(scroll_window(&path, 0, 2), "e\u{0301}");
      assert_eq!(scroll_window(&path, 0, 3), format!("e\u{0301}{wide}"));
      assert_eq!(scroll_window(&path, 2, 2), " z");
    }
    assert_eq!(scroll_window("a\u{200b}bc", 1, 2), "bc");
  }
}
