//! Structured frame capture and shared text rasterization for image and video export.
//!
//! # Examples
//!
//! ```rust
//! use tg_service_screenshot::ScreenshotService;
//!
//! let frame = ScreenshotService::font_preview_frame();
//! let rect = ScreenshotService::whole_frame_rect(&frame).expect("nonempty frame");
//! let text = ScreenshotService::plain_text(&frame, rect);
//! assert!(text.contains("CJK:"));
//! ```

use std::{
  collections::{HashMap, HashSet},
  env, fs,
  path::{Path, PathBuf},
};

use chrono::Local;
use crossbeam_channel::Sender;
use harfrust::{
  BufferFlags, Direction as ShapeDirection, FontRef as ShapingFontRef, ShapeOptions, ShaperData,
  UnicodeBuffer,
};
use image::{ImageBuffer, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use serde_json::json;
use unicode_bidi::{BidiInfo, Level};
use unicode_script::{Script, UnicodeScript};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use tg_core_atomic_fs::{atomic_replace_with, atomic_write};
use tg_core_log::LogSource;
use tg_core_style::{CanvasCell, ComposedCell, ComposedFrame, TerminalColor, TextColor, TextStyle};
use tg_core_version::MEDIA_MANIFEST_VERSION;
use tg_service_async::TaskCancellation;
use tg_service_async::TaskId;
use tg_service_log::LogService;
use tg_service_storage::{RecordingPixelScale, StorageService};

// Default cell metrics come from the measured Maple Mono NF CN reference at 12 pt and 144 DPI.

const REFERENCE_FONT_SIZE: f32 = 24.0;
const REFERENCE_LINE_HEIGHT: f32 = 31.68;
const REFERENCE_CELL_HEIGHT: u32 = 36;
const REFERENCE_CELL_WIDTH: f32 = 15.0;
const REFERENCE_CELL_LEADING: f32 = REFERENCE_CELL_HEIGHT as f32 - REFERENCE_LINE_HEIGHT;

#[derive(Clone, Copy)]
struct RasterMetrics {
  cell_width: f32,
  cell_height: u32,
  font_size: f32,
  baseline: f32,
  scale: f32,
}

impl RasterMetrics {
  /// Derive export font size and baseline from valid primary-font line metrics while retaining
  /// the reference terminal cell geometry.
  ///
  /// # Errors
  ///
  /// Return an error if horizontal line metrics are missing/invalid or the primary face has no
  /// positive finite monospace advance.
  fn for_font(font: &fontdue::Font) -> Result<Self, String> {
    let font_name = font.name().unwrap_or("unknown font");
    let line_metrics = font
      .horizontal_line_metrics(REFERENCE_FONT_SIZE)
      .ok_or_else(|| format!("Screenshot font '{font_name}' has no horizontal line metrics"))?;
    if !line_metrics.new_line_size.is_finite() || line_metrics.new_line_size <= 0.0 {
      return Err(format!(
        "Screenshot font '{font_name}' has invalid line height {}",
        line_metrics.new_line_size
      ));
    }

    let font_size = REFERENCE_FONT_SIZE * REFERENCE_LINE_HEIGHT / line_metrics.new_line_size;
    let line_metrics = font
      .horizontal_line_metrics(font_size)
      .ok_or_else(|| format!("Screenshot font '{font_name}' has no horizontal line metrics"))?;
    let cell_width = font.metrics('M', font_size).advance_width;
    if !cell_width.is_finite() || cell_width <= 0.0 {
      return Err(format!(
        "Screenshot font '{font_name}' has invalid monospace advance {cell_width}"
      ));
    }

    Ok(Self {
      cell_width: REFERENCE_CELL_WIDTH,
      cell_height: REFERENCE_CELL_HEIGHT,
      font_size,
      baseline: line_metrics.ascent + REFERENCE_CELL_LEADING / 2.0,
      scale: 1.0,
    })
  }

  /// Scale the cell geometry, font size, and baseline together for final-resolution
  /// rasterization.
  fn for_scale(self, scale: RecordingPixelScale) -> Self {
    let (numerator, denominator) = scale.multiplier();
    let multiplier = numerator as f32 / denominator as f32;
    Self {
      cell_width: (self.cell_width * multiplier).max(1.0),
      cell_height: (self.cell_height * numerator / denominator).max(1),
      font_size: self.font_size * multiplier,
      baseline: self.baseline * multiplier,
      scale: self.scale * multiplier,
    }
  }

  fn cell_x(self, column: u32) -> u32 {
    (column as f32 * self.cell_width).round() as u32
  }

  fn cell_span_width(self, column: u32, cells: u32) -> u32 {
    self.cell_x(column.saturating_add(cells)) - self.cell_x(column)
  }

  fn image_width(self, columns: u16) -> u32 {
    even_dimension((f32::from(columns) * self.cell_width).round() as u32)
  }

  fn image_height(self, rows: u16) -> u32 {
    even_dimension(u32::from(rows) * self.cell_height)
  }
}

/// A capture selection in terminal-cell coordinates.
///
/// # Fields
///
/// * `x` - The horizontal coordinate in terminal cells.
/// * `y` - The vertical coordinate in terminal cells.
/// * `width` - The width in terminal columns.
/// * `height` - The height in terminal rows.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScreenshotRect {
  /// The horizontal coordinate in terminal cells.
  pub x: u16,
  /// The vertical coordinate in terminal cells.
  pub y: u16,
  /// The width in terminal columns.
  pub width: u16,
  /// The height in terminal rows.
  pub height: u16,
}

/// The inputs of an asynchronous screenshot operation.
///
/// # Fields
///
/// * `frame` - The composed terminal-cell frame.
/// * `selection` - The currently selected text or frame region.
/// * `png_path` - The filesystem path for png.
/// * `fonts` - The ordered fonts retained by this owner.
/// * `deployment_root` - The deployment root.
#[derive(Clone, Debug)]
pub struct ScreenshotTask {
  /// The composed terminal-cell frame.
  pub frame: ComposedFrame,
  /// The currently selected text or frame region.
  pub selection: ScreenshotRect,
  /// The filesystem path for png.
  pub png_path: PathBuf,
  /// The ordered fonts retained by this owner.
  pub fonts: Vec<String>,
  /// The deployment root.
  pub deployment_root: PathBuf,
}

/// A screenshot async event payload queued for its owning consumer.
#[derive(Clone, Debug)]
pub enum ScreenshotAsyncEvent {
  /// A progress notification delivered to the owning consumer.
  Progress {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The completed rows.
    completed_rows: u16,
    /// The total rows.
    total_rows: u16,
  },
  /// A saved notification delivered to the owning consumer.
  Saved {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The filesystem path for png.
    png_path: PathBuf,
  },
  /// A failed notification delivered to the owning consumer.
  Failed {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The error.
    error: String,
  },
}

/// The screenshot operation feedback representation used by this module.
///
/// # Fields
///
/// * `copy_succeeded` - The copy succeeded.
/// * `save_task` - The save task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenshotOperationFeedback {
  /// The copy succeeded.
  pub copy_succeeded: Option<bool>,
  /// The save task.
  pub save_task: Option<TaskId>,
}

/// The public entry point for screenshot operations.
#[derive(Default)]
pub struct ScreenshotService {
  last_presented_frame: Option<ComposedFrame>,
  pending_font_preview: Option<Vec<String>>,
  pending_operation_feedback: Option<ScreenshotOperationFeedback>,
  active_export_sources: HashMap<TaskId, Vec<PathBuf>>,
}

impl ScreenshotService {
  /// Create a screenshot service with its initial state.
  pub fn new() -> Self {
    Self::default()
  }

  /// Queue a preview-frame request using the configured export font settings.
  pub fn request_font_preview(&mut self, fonts: Vec<String>) {
    self.pending_font_preview = Some(fonts);
  }

  /// Take and clear the pending export-font preview request.
  pub fn take_font_preview_request(&mut self) -> Option<Vec<String>> {
    self.pending_font_preview.take()
  }

  /// Queue screenshot operation feedback for the host UI.
  pub fn report_operation(&mut self, copy_succeeded: Option<bool>, save_task: Option<TaskId>) {
    self.pending_operation_feedback = Some(ScreenshotOperationFeedback {
      copy_succeeded,
      save_task,
    });
  }

  /// Drain pending screenshot operation feedback.
  pub fn take_operation_feedback(&mut self) -> Option<ScreenshotOperationFeedback> {
    self.pending_operation_feedback.take()
  }

  /// Track an export task by the screenshot or recording source it reads.
  pub fn register_source_export(&mut self, task_id: TaskId, source_path: PathBuf) {
    let sources = self.active_export_sources.entry(task_id).or_default();
    if !sources.contains(&source_path) {
      sources.push(source_path);
    }
  }

  /// Apply a matching asynchronous completion event to screenshot state.
  pub fn handle_engine_event(&mut self, event: &ScreenshotAsyncEvent) {
    match event {
      ScreenshotAsyncEvent::Saved { task_id, .. }
      | ScreenshotAsyncEvent::Failed { task_id, .. } => {
        self.active_export_sources.remove(task_id);
      }
      ScreenshotAsyncEvent::Progress { .. } => {}
    }
  }

  /// Report whether the source is currently used by an active export.
  pub fn is_source_exporting(&self, path: &Path) -> bool {
    self
      .active_export_sources
      .values()
      .flatten()
      .any(|source| source == path)
  }

  /// Build the shared font, style, ANSI-color, and continuous-spectrum preview frame.
  pub fn font_preview_frame() -> ComposedFrame {
    let lines = font_preview_lines();
    let width = lines
      .iter()
      .map(|line| preview_line_width(line))
      .max()
      .unwrap_or(1)
      .saturating_add(4)
      .min(u16::MAX as usize) as u16;
    let height = lines.len().saturating_add(8).min(u16::MAX as usize) as u16;
    let mut frame = ComposedFrame::new(width, height);
    for (index, line) in lines.iter().enumerate() {
      write_preview_line(&mut frame, 2, index as u16 + 2, line);
    }
    write_preview_references(&mut frame, lines.len() as u16 + 3);
    frame
  }

  /// Retain the latest fully composed frame for capture and recording.
  pub fn remember_presented_frame(&mut self, frame: ComposedFrame) {
    self.last_presented_frame = Some(frame);
  }

  /// Capture the most recently presented frame using the requested scope or selection.
  pub fn capture_last_frame(&self) -> Option<ComposedFrame> {
    self.last_presented_frame.clone()
  }

  /// Return the rectangle covering the retained physical terminal frame.
  pub fn whole_frame_rect(frame: &ComposedFrame) -> Option<ScreenshotRect> {
    (frame.width() > 0 && frame.height() > 0).then_some(ScreenshotRect {
      x: 0,
      y: 0,
      width: frame.width(),
      height: frame.height(),
    })
  }

  /// Clamp a capture selection to the retained frame bounds.
  pub fn normalize_selection(
    frame: &ComposedFrame,
    rect: ScreenshotRect,
  ) -> Option<ScreenshotRect> {
    if rect.width == 0 || rect.height == 0 || frame.width() == 0 || frame.height() == 0 {
      return None;
    }
    let mut left = rect.x.min(frame.width().saturating_sub(1));
    let mut top = rect.y.min(frame.height().saturating_sub(1));
    let mut right = rect
      .x
      .saturating_add(rect.width.saturating_sub(1))
      .min(frame.width().saturating_sub(1));
    let mut bottom = rect
      .y
      .saturating_add(rect.height.saturating_sub(1))
      .min(frame.height().saturating_sub(1));

    if left > right {
      std::mem::swap(&mut left, &mut right);
    }
    if top > bottom {
      std::mem::swap(&mut top, &mut bottom);
    }

    for y in top..=bottom {
      if is_continuation(frame, left, y) {
        while left > 0 && is_continuation(frame, left, y) {
          left -= 1;
        }
      }
      let mut x = left;
      while x <= right {
        if let Some(ComposedCell::Text(cell)) = frame.get(x, y)
          && !cell.is_continuation()
        {
          let w = cell.text.width().max(1) as u16;
          right = right.max(x.saturating_add(w.saturating_sub(1)).min(frame.width() - 1));
        }
        x = x.saturating_add(1);
      }
    }

    Some(ScreenshotRect {
      x: left,
      y: top,
      width: right.saturating_sub(left).saturating_add(1),
      height: bottom.saturating_sub(top).saturating_add(1),
    })
  }

  /// Convert captured cells to plain text while skipping wide-cell continuation markers.
  pub fn plain_text(frame: &ComposedFrame, rect: ScreenshotRect) -> String {
    let mut lines = Vec::new();
    for y in rect.y..rect.y.saturating_add(rect.height) {
      let mut line = String::new();
      for x in rect.x..rect.x.saturating_add(rect.width) {
        match frame.get(x, y) {
          Some(ComposedCell::Text(cell)) if cell.is_continuation() => {}
          Some(ComposedCell::Text(cell)) => line.push_str(&cell.text),
          _ => line.push(' '),
        }
      }
      lines.push(line.trim_end().to_string());
    }
    lines.join("\n")
  }

  /// Convert captured styled cells to tagged text while preserving their colors and styles.
  pub fn rich_text(frame: &ComposedFrame, rect: ScreenshotRect) -> String {
    let mut output = String::from("f%");
    for y in rect.y..rect.y.saturating_add(rect.height) {
      if y != rect.y {
        output.push('\n');
      }
      for x in rect.x..rect.x.saturating_add(rect.width) {
        match frame.get(x, y) {
          Some(ComposedCell::Text(cell)) if cell.is_continuation() => {}
          Some(ComposedCell::Text(cell)) => push_rich_cell(&mut output, cell),
          _ => output.push(' '),
        }
      }
    }
    output
  }

  /// Persist the captured structured frame in the screenshot data format.
  ///
  /// # Arguments
  ///
  /// * `storage` - The deployment-relative storage service.
  /// * `frame` - The composed terminal-cell frame.
  /// * `rect` - The rectangular region in terminal cells.
  /// * `png_path` - The filesystem path for png.
  /// * `log` - The service receiving diagnostic records.
  pub fn write_json(
    &self,
    storage: &StorageService,
    frame: &ComposedFrame,
    rect: ScreenshotRect,
    png_path: Option<&PathBuf>,
    log: &mut LogService,
  ) -> Option<PathBuf> {
    let timestamp = timestamp();
    let path = storage
      .screenshot_cache_dir_path()
      .join(format!("{timestamp}.json"));
    let document = json!({
      "schema_version": MEDIA_MANIFEST_VERSION,
      "timestamp": timestamp,
      "frame": { "width": frame.width(), "height": frame.height() },
      "selection": rect,
      "plain_text": Self::plain_text(frame, rect),
      "png_path": png_path.map(|p| p.to_string_lossy().to_string()),
      "rich_text": rich_text_json(frame, rect),
    });
    if let Err(error) = fs::create_dir_all(storage.screenshot_cache_dir_path()).and_then(|_| {
      atomic_write(
        &path,
        &serde_json::to_vec_pretty(&document).unwrap_or_default(),
        true,
      )
    }) {
      log.warn_operation_failed(
        LogSource::Storage,
        "write_screenshot_record",
        path.display().to_string(),
        error.to_string(),
      );
      return None;
    }
    Some(path)
  }

  /// Read a structured screenshot document with the supported format version.
  ///
  /// Return `None` if the file cannot be read or parsed, or if its version is missing or
  /// unsupported. The caller can then validate the fields it needs for preview or export.
  pub fn read_json(path: &Path) -> Option<serde_json::Value> {
    use std::io::Read;
    let file = fs::File::open(path).ok()?;
    const LIMIT: u64 = 32 << 20;
    if file.metadata().ok()?.len() > LIMIT {
      return None;
    }
    let document: serde_json::Value =
      serde_json::from_reader(std::io::BufReader::new(file.take(LIMIT))).ok()?;
    if let Some(selection) = document.get("selection") {
      let cells = selection
        .get("width")?
        .as_u64()?
        .checked_mul(selection.get("height")?.as_u64()?)?;
      if cells == 0 || cells > 1_048_576 {
        return None;
      }
    }
    (document.get("schema_version")?.as_u64()? == u64::from(MEDIA_MANIFEST_VERSION))
      .then_some(document)
  }

  /// Choose the next available PNG output path under the screenshot directory.
  pub fn next_png_path(storage: &StorageService) -> PathBuf {
    storage
      .screenshot_dir_path()
      .join(format!("{}.png", timestamp()))
  }
}

fn font_preview_lines() -> &'static [&'static str] {
  &[
    "ASCII: !\"#$%&'()*+,-./ 0123456789 :;<=>?@ ABC xyz [\\]^_` {|}~",
    "Latin: ÀÁÂÃÄÅ Æ Ç ÈÉÊË ÌÍÎÏ Ñ ÒÓÔÕÖ Ø Œ ÙÚÛÜ Ý ß ẞ",
    "Combining: e\u{301} a\u{308} n\u{303} A\u{30a}  ZWJ: 👩‍💻 👨‍👩‍👧‍👦",
    "Zero width: AB A\u{200c}B A\u{200d}B AB  VS: ✈︎ ✈️",
    "RTL: עברית العربية فارسی اردو  | controls: ABC العربية\u{202c}",
    "",
    "CJK: 中文繁體 日本語かなカナ 한글 漢字 〇々〆〄〓〈〉《》「」『』【】",
    "Kana/Bopomofo: あいうえお アイウエオ ｱｲｳｴｵ ㄅㄆㄇㄈ ㆠㆡㆢ",
    "Indic/SEA: हिन्दी বাংলা ਪੰਜਾਬੀ ગુજરાતી தமிழ் తెలుగు ಕನ್ನಡ മലയാളം ไทย ລາວ မြန်မာ",
    "Greek/Cyrillic: ΑΒΓΔ αβγδ  Ελληνικά  АБВГ абвг Русский Українська",
    "Semitic/African: אבגדה العربية ሀሁሂ ትግርኛ ꦗꦮ ꧋ ߒߞߏ",
    "",
    "Symbols: ←↑→↓ ↔↕ ⇐⇒ ∀∂∃∅∇∈∉∑√∞∧∨∩∪≈≠≤≥ ⌘⌥⌫⏎",
    "Box: ─│┌┐└┘├┤┬┴┼ ═║╔╗╚╝╠╣╦╩╬ ╭╮╰╯ ┏┓┗┛┣┫┳┻╋",
    "Blocks: ▀▁▂▃▄▅▆▇█ ▏▎▍▌▋▊▉ ░▒▓ ■□▪▫●○◆◇◢◣◤◥",
    "Braille: ⠀⠁⠃⠇⠏⠟⠿⡿⣿  Music: ♩♪♫♬♭♮♯  Cards: ♠♥♦♣",
    "Emoji: 😀🥹🫠🚀🌍🔥✨⚙️🧪🏳️‍🌈🇨🇳👍🏽  Keycap: 1️⃣ #️⃣ *️⃣",
    "Historic/rare: 𓀀𓂀 𐀀 𐎀 𐤀 ᚠᚢᚦᚨᚱᚲ ⰀⰁ ⸘ ※ ⁂ ‽",
    "",
    "Full/Half width: ＡＢＣ１２３！ ａｂｃ ﾊﾝｶｸ ｡｢｣､･  Tab→\t←Tab",
    "Space widths: [ ] [\u{a0}] [\u{2002}] [\u{2003}] [\u{2009}] [　] end",
  ]
}

fn preview_line_width(line: &str) -> usize {
  let mut column = 0;
  for grapheme in line.graphemes(true) {
    column += if grapheme == "\t" {
      4 - column % 4
    } else {
      UnicodeWidthStr::width(grapheme)
    };
  }
  column
}

fn write_preview_line(frame: &mut ComposedFrame, start_x: u16, y: u16, line: &str) {
  let mut x = start_x as usize;
  for grapheme in line.graphemes(true) {
    if grapheme == "\t" {
      x += 4 - (x - start_x as usize) % 4;
      continue;
    }
    let width = UnicodeWidthStr::width(grapheme);
    if width == 0 || x >= frame.width() as usize {
      continue;
    }
    frame.set(x as u16, y, ComposedCell::Text(CanvasCell::new(grapheme)));
    for offset in 1..width {
      if x + offset < frame.width() as usize {
        frame.set(
          (x + offset) as u16,
          y,
          ComposedCell::Text(CanvasCell::continuation()),
        );
      }
    }
    x += width;
  }
}

fn write_preview_references(frame: &mut ComposedFrame, y: u16) {
  write_preview_line(frame, 2, y, "Style: ");
  let mut x = 9;
  for (label, style) in [
    ("Plain", TextStyle::default()),
    (
      "Bold",
      TextStyle {
        bold: true,
        foreground: Some(TextColor::Terminal(TerminalColor::Blue)),
        ..Default::default()
      },
    ),
    (
      "Italic",
      TextStyle {
        italic: true,
        ..Default::default()
      },
    ),
    (
      "Under",
      TextStyle {
        underline: true,
        ..Default::default()
      },
    ),
    (
      "Strike",
      TextStyle {
        strike: true,
        ..Default::default()
      },
    ),
    (
      "Dim",
      TextStyle {
        dim: true,
        ..Default::default()
      },
    ),
    (
      "Reverse",
      TextStyle {
        reverse: true,
        ..Default::default()
      },
    ),
    (
      "Blink",
      TextStyle {
        blink: true,
        ..Default::default()
      },
    ),
    (
      "[Hide]",
      TextStyle {
        hidden: true,
        ..Default::default()
      },
    ),
  ] {
    for character in label.chars() {
      frame.set(
        x,
        y,
        ComposedCell::Text(CanvasCell::styled(character.to_string(), style.clone())),
      );
      x += 1;
    }
    x += 1;
  }
  use TerminalColor::*;
  let colors = [
    Black,
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    White,
    BrightBlack,
    BrightRed,
    BrightGreen,
    BrightYellow,
    BrightBlue,
    BrightMagenta,
    BrightCyan,
    BrightWhite,
  ];
  write_preview_line(frame, 2, y + 1, "16 ANSI:");
  write_preview_line(frame, 2, y + 2, "RGB:    ");
  let start = 11;
  let width = frame.width() - start - 2;
  for offset in 0..width {
    let color = colors[usize::from(offset) * colors.len() / usize::from(width)].clone();
    frame.set(
      start + offset,
      y + 1,
      ComposedCell::Text(CanvasCell::styled(
        " ",
        TextStyle {
          background: Some(TextColor::Terminal(color)),
          ..Default::default()
        },
      )),
    );
    // Interpolate six RGB edges to form a continuous red-yellow-green-cyan-blue-magenta-red
    // spectrum.

    let phase = u32::from(offset) * 6 * 255 / u32::from(width - 1);
    let step = (phase % 255) as u8;
    let (r, g, b) = match phase / 255 {
      0 => (255, step, 0),
      1 => (255 - step, 255, 0),
      2 => (0, 255, step),
      3 => (0, 255 - step, 255),
      4 => (step, 0, 255),
      _ => (255, 0, 255 - step),
    };
    let (r, g, b) = if offset == width - 1 {
      (255, 0, 0)
    } else {
      (r, g, b)
    };
    frame.set(
      start + offset,
      y + 2,
      ComposedCell::Text(CanvasCell::styled(
        " ",
        TextStyle {
          background: Some(TextColor::ForceRgb { r, g, b }),
          ..Default::default()
        },
      )),
    );
  }
}

fn timestamp() -> String {
  Local::now().format("%Y%m%d_%H%M%S_%3f").to_string()
}

fn is_continuation(frame: &ComposedFrame, x: u16, y: u16) -> bool {
  matches!(frame.get(x, y), Some(ComposedCell::Text(cell)) if cell.is_continuation())
}

fn rich_text_json(frame: &ComposedFrame, rect: ScreenshotRect) -> Vec<Vec<serde_json::Value>> {
  (rect.y..rect.y.saturating_add(rect.height))
    .map(|y| {
      (rect.x..rect.x.saturating_add(rect.width))
        .filter_map(|x| match frame.get(x, y) {
          Some(ComposedCell::Text(cell)) if !cell.is_continuation() => Some(json!({
            "x": x - rect.x,
            "text": cell.text.as_str(),
            "style": style_json(&cell.style),
          })),
          _ => None,
        })
        .collect()
    })
    .collect()
}

fn push_rich_cell(output: &mut String, cell: &CanvasCell) {
  let tags = style_open_tags(&cell.style);
  if tags.is_empty() {
    output.push_str(&escape_rich_text(&cell.text));
    return;
  }
  for tag in &tags {
    output.push_str(tag);
  }
  output.push_str(&escape_rich_text(&cell.text));
  output.push_str("<reset>");
}

fn style_open_tags(style: &TextStyle) -> Vec<String> {
  let mut tags = Vec::new();
  if let Some(color) = &style.foreground {
    tags.push(format!("<fg:{}>", rich_color_name(color)));
  }
  if let Some(color) = &style.background
    && !matches!(color, TextColor::Transparent)
  {
    tags.push(format!("<bg:{}>", rich_color_name(color)));
  }
  for (enabled, tag) in [
    (style.bold, "b"),
    (style.italic, "i"),
    (style.underline, "u"),
    (style.strike, "s"),
    (style.blink, "l"),
    (style.reverse, "r"),
    (style.hidden, "h"),
    (style.dim, "d"),
  ] {
    if enabled {
      tags.push(format!("<{tag}>"));
    }
  }
  tags
}

fn escape_rich_text(text: &str) -> String {
  let mut output = String::new();
  for ch in text.chars() {
    if matches!(ch, '\\' | '<' | '{') {
      output.push('\\');
    }
    output.push(ch);
  }
  output
}

fn rich_color_name(color: &TextColor) -> String {
  match color {
    TextColor::Terminal(color) => terminal_color_name(color).to_string(),
    TextColor::Rgb { r, g, b } | TextColor::ForceRgb { r, g, b } => {
      format!("#{r:02X}{g:02X}{b:02X}")
    }
    TextColor::Transparent => "transparent".to_string(),
  }
}

fn terminal_color_name(color: &TerminalColor) -> &'static str {
  match color {
    TerminalColor::Black => "black",
    TerminalColor::Red => "red",
    TerminalColor::Green => "green",
    TerminalColor::Yellow => "yellow",
    TerminalColor::Blue => "blue",
    TerminalColor::Magenta => "magenta",
    TerminalColor::Cyan => "cyan",
    TerminalColor::White => "white",
    TerminalColor::BrightBlack => "bright_black",
    TerminalColor::BrightRed => "bright_red",
    TerminalColor::BrightGreen => "bright_green",
    TerminalColor::BrightYellow => "bright_yellow",
    TerminalColor::BrightBlue => "bright_blue",
    TerminalColor::BrightMagenta => "bright_magenta",
    TerminalColor::BrightCyan => "bright_cyan",
    TerminalColor::BrightWhite => "bright_white",
  }
}

fn style_json(style: &TextStyle) -> serde_json::Value {
  json!({
    "fg": style.foreground.as_ref().map(color_name),
    "bg": style.background.as_ref().map(color_name),
    "bold": style.bold,
    "italic": style.italic,
    "underline": style.underline,
    "strike": style.strike,
    "blink": style.blink,
    "hidden": style.hidden,
    "reverse": style.reverse,
    "dim": style.dim,
  })
}

fn color_name(color: &TextColor) -> String {
  match color {
    TextColor::Terminal(color) => format!("{color:?}").to_lowercase(),
    TextColor::Rgb { r, g, b } | TextColor::ForceRgb { r, g, b } => {
      format!("#{r:02X}{g:02X}{b:02X}")
    }
    TextColor::Transparent => "transparent".to_string(),
  }
}

/// Render and write the captured structured frame as a PNG using the shared rasterizer.
///
/// # Arguments
///
/// * `task_id` - The identifier of the asynchronous task.
/// * `task` - The task.
/// * `event_tx` - The event tx.
/// * `cancellation` - The cancellation token for the operation.
///
/// # Errors
///
/// Return an error for cancellation, invalid capture or raster dimensions, font loading failures,
/// or PNG output failures.
pub fn run_screenshot_task<E: From<ScreenshotAsyncEvent>>(
  task_id: TaskId,
  task: ScreenshotTask,
  event_tx: &Sender<E>,
  cancellation: &TaskCancellation,
) -> Result<(), String> {
  if cancellation.is_cancelled() {
    return Err("screenshot export cancelled".to_string());
  }
  match save_png(task_id, &task, event_tx, cancellation) {
    Ok(()) => {
      let _ = event_tx.send(E::from(ScreenshotAsyncEvent::Saved {
        task_id,
        png_path: task.png_path,
      }));
      Ok(())
    }
    Err(error) => {
      let _ = event_tx.send(E::from(ScreenshotAsyncEvent::Failed {
        task_id,
        error: error.clone(),
      }));
      Err(error)
    }
  }
}

fn save_png<E: From<ScreenshotAsyncEvent>>(
  task_id: TaskId,
  task: &ScreenshotTask,
  event_tx: &Sender<E>,
  cancellation: &TaskCancellation,
) -> Result<(), String> {
  fs::create_dir_all(
    task
      .png_path
      .parent()
      .ok_or("PNG path has no parent directory")?,
  )
  .map_err(|error| error.to_string())?;
  let rasterizer = TerminalFrameRasterizer::load(&task.fonts, &task.deployment_root)?;
  let image = rasterizer.render(
    &task.frame,
    task.selection,
    RecordingPixelScale::Original,
    |completed, total| {
      send_progress(event_tx, task_id, completed, total);
      !cancellation.is_cancelled()
    },
  )?;
  if cancellation.is_cancelled() {
    return Err("screenshot export cancelled".to_string());
  }

  atomic_replace_with(&task.png_path, true, |temporary| {
    image
      .save_with_format(temporary, image::ImageFormat::Png)
      .map_err(std::io::Error::other)
  })
  .map_err(|error| error.to_string())
}

fn send_progress<E: From<ScreenshotAsyncEvent>>(
  event_tx: &Sender<E>,
  task_id: TaskId,
  completed_rows: u16,
  total_rows: u16,
) {
  let _ = event_tx.send(E::from(ScreenshotAsyncEvent::Progress {
    task_id,
    completed_rows,
    total_rows,
  }));
}

/// A reusable font set, metrics, and glyph cache shared by PNG and video rendering.
pub struct TerminalFrameRasterizer {
  fonts: std::sync::Arc<FontSet>,
  metrics: RasterMetrics,
}

impl TerminalFrameRasterizer {
  /// Load ordered preferred, extra, bundled, and system font sources for capture rendering.
  ///
  /// # Errors
  ///
  /// Return an error when no usable primary font is available or its line metrics and monospace
  /// advance are invalid.
  pub fn load(preferred: &[String], deployment_root: &Path) -> Result<Self, String> {
    // Serialize cold starts and retain only the latest shared screenshot/video configuration.
    type Key = (
      PathBuf,
      Vec<String>,
      Option<std::ffi::OsString>,
      Vec<Option<(u64, std::time::SystemTime)>>,
    );
    static CACHE: std::sync::Mutex<Option<(Key, std::sync::Arc<FontSet>)>> =
      std::sync::Mutex::new(None);
    let extra = env::var_os("TUI_CAPTURE_FONTS");
    let versions = preferred
      .iter()
      .map(|s| resolve_font_path(Path::new(s), deployment_root))
      .chain(
        extra
          .iter()
          .flat_map(env::split_paths)
          .map(|p| resolve_font_path(&p, deployment_root)),
      )
      .chain([bundled_font_path(deployment_root)])
      .map(|p| {
        let m = fs::metadata(p).ok()?;
        Some((m.len(), m.modified().ok()?))
      })
      .collect();
    let key = (
      deployment_root.to_path_buf(),
      preferred.to_vec(),
      extra,
      versions,
    );
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let fonts = if let Some((_, fonts)) = cache.as_ref().filter(|(old, _)| old == &key) {
      fonts.clone()
    } else {
      let fonts = std::sync::Arc::new(FontSet::load(preferred, deployment_root)?);
      *cache = Some((key, fonts.clone()));
      fonts
    };
    let metrics = RasterMetrics::for_font(fonts.primary_font()?)?;
    Ok(Self { fonts, metrics })
  }

  /// Return the rasterized pixel dimensions for the frame and export settings.
  ///
  /// # Arguments
  ///
  /// * `width` - The width in terminal columns.
  /// * `height` - The height in terminal rows.
  /// * `scale` - The scale.
  pub fn dimensions(&self, width: u16, height: u16, scale: RecordingPixelScale) -> (u32, u32) {
    let metrics = self.metrics.for_scale(scale);
    (
      metrics.image_width(width).max(1),
      metrics.image_height(height).max(1),
    )
  }

  /// Rasterize a structured frame selection directly into final-size opaque RGBA pixels.
  ///
  /// # Arguments
  ///
  /// * `frame` - The composed terminal-cell frame.
  /// * `rect` - The rectangular region in terminal cells.
  /// * `scale` - The scale.
  /// * `progress` - The callback used to progress.
  ///
  /// # Errors
  ///
  /// Return an error for an empty or overflowing selection, output exceeding 256 MiB of RGBA
  /// pixels, allocation failures, invalid image dimensions, or cancellation requested by the
  /// progress callback.
  pub fn render(
    &self,
    frame: &ComposedFrame,
    rect: ScreenshotRect,
    scale: RecordingPixelScale,
    mut progress: impl FnMut(u16, u16) -> bool,
  ) -> Result<RgbaImage, String> {
    // Keep text, color, and style structured until output dimensions are resolved; rasterize at
    // the final cell size instead of scaling a low-resolution bitmap.

    let metrics = self.metrics.for_scale(scale);
    let width = metrics.image_width(rect.width);
    let height = metrics.image_height(rect.height);
    if rect.width == 0
      || rect.height == 0
      || u32::from(rect.x) + u32::from(rect.width) > u32::from(u16::MAX)
      || u32::from(rect.y) + u32::from(rect.height) > u32::from(u16::MAX)
    {
      return Err("invalid screenshot rectangle".into());
    }
    let bytes = u64::from(width) * u64::from(height) * 4;
    if bytes > 256 * 1024 * 1024 {
      return Err("export image exceeds 256 MiB pixel limit".into());
    }
    if !progress(0, rect.height) {
      return Err("frame rasterization cancelled".into());
    }
    let mut pixels = Vec::new();
    pixels
      .try_reserve_exact(bytes as usize)
      .map_err(|error| format!("cannot allocate export image: {error}"))?;
    pixels.resize(bytes as usize, 0);
    for pixel in pixels.chunks_exact_mut(4) {
      pixel[3] = 255;
    }
    let mut image =
      ImageBuffer::from_raw(width, height, pixels).ok_or("invalid export image dimensions")?;

    for y in 0..rect.height {
      let spans = shape_row(frame, rect, y, &self.fonts);
      let mut cell_x = 0u32;
      for span in &spans {
        let span_width = metrics.cell_span_width(cell_x, span.cell_width);
        let (fg, bg) = resolved_colors(&span.style);
        fill_rect(
          &mut image,
          metrics.cell_x(cell_x),
          u32::from(y) * metrics.cell_height,
          span_width,
          metrics.cell_height,
          bg,
        );
        if span.style.underline && !span.style.hidden {
          draw_underline_span(&mut image, metrics, cell_x, y, span.cell_width, fg);
        }
        if span.style.strike && !span.style.hidden {
          fill_rect(
            &mut image,
            metrics.cell_x(cell_x),
            u32::from(y) * metrics.cell_height + (metrics.baseline * 0.65).round() as u32,
            span_width,
            metrics.scale.round().max(1.0) as u32,
            fg,
          );
        }
        cell_x = cell_x.saturating_add(span.cell_width);
      }

      let mut cell_x = 0u32;
      for span in &spans {
        draw_shaped_span(&mut image, &self.fonts, metrics, cell_x, y, span);
        cell_x = cell_x.saturating_add(span.cell_width);
      }
      if !progress(y + 1, rect.height) {
        return Err("frame rasterization cancelled".into());
      }
    }
    Ok(image)
  }
}

fn even_dimension(value: u32) -> u32 {
  value.saturating_add(value % 2)
}

struct CachedGlyph {
  metrics: fontdue::Metrics,
  bitmap: Vec<u8>,
}

struct LoadedFont {
  raster: std::sync::OnceLock<Option<fontdue::Font>>,
  source: FontSource,
  face_index: u32,
  shaper_data: std::sync::Mutex<Option<ShaperData>>,
}

enum FontSource {
  Owned(Vec<u8>),
  Database(fontdb::ID),
}

#[derive(Debug)]
struct ShapedGlyph {
  glyph_id: u16,
  cluster: u32,
  x_advance: f32,
  x_offset: f32,
  y_offset: f32,
}

struct FontSet {
  fonts: Vec<LoadedFont>,
  database: fontdb::Database,
  selection_cache: std::sync::Mutex<HashMap<String, usize>>,
  glyph_cache:
    std::sync::Mutex<std::collections::HashMap<(usize, u16, u32), std::sync::Arc<CachedGlyph>>>,
}

const SYSTEM_FONT_FALLBACK_FAMILIES: &[&str] = &[
  "Cascadia Mono",
  "Cascadia Code",
  "Consolas",
  "JetBrains Mono",
  "DejaVu Sans Mono",
  "Sarasa Mono SC",
  "Noto Sans Mono CJK SC",
  "Noto Sans CJK SC",
  "Microsoft YaHei",
  "Microsoft YaHei UI",
  "Yu Gothic",
  "PingFang SC",
  "Nirmala UI",
  "Noto Sans Devanagari",
  "Noto Sans Arabic",
  "Noto Sans Hebrew",
  "Noto Sans Thai",
  "Segoe UI",
  "Segoe UI Emoji",
  "Segoe UI Symbol",
  "Symbola",
];

impl FontSet {
  /// Load ordered preferred, extra, bundled, and system font sources for capture rendering.
  ///
  /// # Errors
  ///
  /// Return an error listing attempted sources when no usable font can be loaded.
  fn load(preferred: &[String], deployment_root: &Path) -> Result<Self, String> {
    let mut database = fontdb::Database::new();
    database.load_system_fonts();
    let extra_font_paths = env::var_os("TUI_CAPTURE_FONTS")
      .map(|paths| env::split_paths(&paths).collect::<Vec<_>>())
      .unwrap_or_default();
    Self::load_with_sources(preferred, deployment_root, &extra_font_paths, database)
  }

  /// Assemble the ordered fallback set, retaining all usable system faces for missing-character
  /// coverage.
  ///
  /// # Arguments
  ///
  /// * `preferred` - User font paths or family names in preference order.
  /// * `deployment_root` - The root used to resolve relative font paths and bundled assets.
  /// * `extra_font_paths` - Additional font files searched before the bundled default.
  /// * `database` - Discovered system faces used after explicit and bundled font sources.
  ///
  /// # Errors
  ///
  /// Return an error listing attempted sources when no usable font can be loaded.
  fn load_with_sources(
    preferred: &[String],
    deployment_root: &Path,
    extra_font_paths: &[PathBuf],
    database: fontdb::Database,
  ) -> Result<Self, String> {
    let mut fonts = Vec::new();
    let mut attempted = Vec::new();
    let mut loaded_font_files = HashSet::new();
    for value in preferred {
      let path = resolve_font_path(Path::new(value), deployment_root);
      if path.is_file() {
        attempted.push(path.display().to_string());
        if loaded_font_files.insert(path.clone())
          && let Err(error) = load_font_file(&path, &mut fonts)
        {
          attempted.push(error);
        }
      } else if let Some(id) = database.query(&fontdb::Query {
        families: &[fontdb::Family::Name(value)],
        ..fontdb::Query::default()
      }) {
        load_database_font(&database, id, &mut fonts);
      } else {
        attempted.push(format!("font family '{value}' was not found"));
      }
    }

    for path in extra_font_paths {
      let path = resolve_font_path(path, deployment_root);
      if !loaded_font_files.insert(path.clone()) {
        continue;
      }
      attempted.push(path.display().to_string());
      if let Err(error) = load_font_file(&path, &mut fonts) {
        attempted.push(error);
      }
    }

    let bundled_path = bundled_font_path(deployment_root);
    if bundled_path.is_file() {
      if loaded_font_files.insert(bundled_path.clone())
        && let Err(error) = load_font_file(&bundled_path, &mut fonts)
      {
        attempted.push(error);
      }
    } else {
      attempted.push(format!(
        "bundled font is missing: {}",
        bundled_path.display()
      ));
    }

    let mut ids = Vec::new();
    if let Some(id) = database.query(&fontdb::Query {
      families: &[fontdb::Family::Monospace],
      ..fontdb::Query::default()
    }) && !ids.contains(&id)
    {
      ids.push(id);
    }
    for family_name in SYSTEM_FONT_FALLBACK_FAMILIES {
      if let Some(id) = database.query(&fontdb::Query {
        families: &[fontdb::Family::Name(family_name)],
        ..fontdb::Query::default()
      }) && !ids.contains(&id)
      {
        ids.push(id);
      }
    }
    if let Some(id) = database.query(&fontdb::Query {
      families: &[fontdb::Family::SansSerif],
      ..fontdb::Query::default()
    }) && !ids.contains(&id)
    {
      ids.push(id);
    }

    // Preferred system families affect search order only; other faces remain eligible for missing
    // glyphs.

    let mut remaining = database.faces().collect::<Vec<_>>();
    remaining.sort_by_key(|face| {
      (
        face.style != fontdb::Style::Normal,
        face.weight.0.abs_diff(400),
      )
    });
    for face in remaining {
      if !ids.contains(&face.id) {
        ids.push(face.id);
      }
    }
    for id in ids {
      load_database_font(&database, id, &mut fonts);
    }

    if fonts.is_empty() {
      let attempts = if attempted.is_empty() {
        "no preferred, bundled, or system fonts were available".to_string()
      } else {
        attempted.join("; ")
      };
      return Err(format!(
        "No usable screenshot font found after preferred, bundled, and system fallbacks; attempted: {attempts}"
      ));
    }

    Ok(Self {
      fonts,
      database,
      selection_cache: std::sync::Mutex::new(HashMap::new()),
      glyph_cache: std::sync::Mutex::new(std::collections::HashMap::new()),
    })
  }

  /// Return the first loaded face usable by the rasterizer.
  ///
  /// # Errors
  ///
  /// Return an error if the first retained face cannot be rasterized.
  fn primary_font(&self) -> Result<&fontdue::Font, String> {
    self
      .fonts
      .first()
      .and_then(|font| font.raster(&self.database))
      .ok_or_else(|| "No usable primary screenshot font was loaded".to_string())
  }

  fn glyph_by_index(
    &self,
    font_index: usize,
    glyph_id: u16,
    font_size: f32,
  ) -> Option<std::sync::Arc<CachedGlyph>> {
    let key = (font_index, glyph_id, font_size.to_bits());
    if let Some(cached) = self
      .glyph_cache
      .lock()
      .unwrap_or_else(|e| e.into_inner())
      .get(&key)
    {
      return Some(std::sync::Arc::clone(cached));
    }
    let (metrics, bitmap) = self
      .fonts
      .get(font_index)?
      .raster(&self.database)?
      .rasterize_indexed(glyph_id, font_size);
    let cached = std::sync::Arc::new(CachedGlyph { metrics, bitmap });
    let mut cache = self.glyph_cache.lock().unwrap_or_else(|e| e.into_inner());
    if cache.len() >= 4096 {
      cache.clear();
    }
    cache.insert(key, cached.clone());
    Some(cached)
  }

  /// Choose one face for a whole grapheme, preferring full coverage and otherwise the best
  /// partial face before notdef.
  fn font_index_for_grapheme(&self, grapheme: &str) -> Option<usize> {
    let characters = grapheme
      .chars()
      .filter(|character| !is_shaping_ignorable(*character))
      .collect::<Vec<_>>();
    if characters.is_empty() {
      return (!self.fonts.is_empty()).then_some(0);
    }

    {
      let mut cache = self
        .selection_cache
        .lock()
        .unwrap_or_else(|e| e.into_inner());
      if let Some(index) = cache.get(grapheme) {
        return Some(*index);
      }
      if cache.len() >= 8192 {
        cache.clear();
      }
    }
    let mut best = None;
    let mut best_count = 0;
    for (index, font) in self.fonts.iter().enumerate() {
      let count = font.coverage(&self.database, &characters);
      if count == characters.len() && font.raster(&self.database).is_some() {
        self
          .selection_cache
          .lock()
          .unwrap_or_else(|e| e.into_inner())
          .insert(grapheme.to_string(), index);
        return Some(index);
      }
      if count > best_count {
        best = Some(index);
        best_count = count;
      }
    }
    // When no face covers the complete cluster, prefer partial coverage before using the primary
    // missing-glyph box.

    let index = best
      .filter(|index| self.fonts[*index].raster(&self.database).is_some())
      .unwrap_or(0);
    self
      .selection_cache
      .lock()
      .unwrap_or_else(|e| e.into_inner())
      .insert(grapheme.to_string(), index);
    Some(index)
  }

  /// Shape a directional text span into glyphs, cluster byte offsets, advances, and mark
  /// positions.
  ///
  /// # Arguments
  ///
  /// * `font_index` - The font index.
  /// * `text` - The text to process or display.
  /// * `direction` - The direction.
  /// * `font_size` - The font size.
  fn shape_text(
    &self,
    font_index: usize,
    text: &str,
    direction: ShapeDirection,
    font_size: f32,
  ) -> Option<Vec<ShapedGlyph>> {
    let font = self.fonts.get(font_index)?;
    let shape = |data: &[u8], face_index: u32| {
      let shaping_font = ShapingFontRef::from_index(data, face_index).ok()?;
      let mut cache = font.shaper_data.lock().unwrap_or_else(|e| e.into_inner());
      let shaper_data = cache.get_or_insert_with(|| ShaperData::new(&shaping_font));
      let shaper = shaper_data.shaper(&shaping_font).build();
      let mut buffer = UnicodeBuffer::new();
      buffer.push_str(text);
      buffer.set_direction(direction);
      buffer.set_flags(BufferFlags::BEGINNING_OF_TEXT | BufferFlags::END_OF_TEXT);
      buffer.guess_segment_properties();
      let scale = (font_size * 64.0).round() as i32;
      let glyph_buffer = shaper.shape(buffer, ShapeOptions::new().scale(Some(scale)));
      glyph_buffer
        .glyph_infos()
        .iter()
        .zip(glyph_buffer.glyph_positions())
        .map(|(info, position)| {
          Some(ShapedGlyph {
            glyph_id: u16::try_from(info.glyph_id).ok()?,
            cluster: info.cluster,
            x_advance: position.x_advance as f32 / 64.0,
            x_offset: position.x_offset as f32 / 64.0,
            y_offset: position.y_offset as f32 / 64.0,
          })
        })
        .collect()
    };

    match &font.source {
      FontSource::Owned(data) => shape(data, font.face_index),
      FontSource::Database(id) => self
        .database
        .with_face_data(*id, |data, face_index| shape(data, face_index))?,
    }
  }
}

#[cfg(test)]
fn font_has_character(font: &fontdue::Font, character: char) -> bool {
  font.lookup_glyph_index(character) != 0
}

fn resolve_font_path(path: &Path, deployment_root: &Path) -> PathBuf {
  if path.is_absolute() {
    path.to_path_buf()
  } else {
    deployment_root.join(path)
  }
}

fn bundled_font_path(deployment_root: &Path) -> PathBuf {
  deployment_root.join("assets/fonts/mmo.ttf")
}

impl LoadedFont {
  fn raster(&self, database: &fontdb::Database) -> Option<&fontdue::Font> {
    self
      .raster
      .get_or_init(|| match &self.source {
        FontSource::Owned(bytes) => fontdue::Font::from_bytes(
          bytes.as_slice(),
          fontdue::FontSettings {
            collection_index: self.face_index,
            ..Default::default()
          },
        )
        .ok(),
        FontSource::Database(id) => database
          .with_face_data(*id, |bytes, face_index| {
            fontdue::Font::from_bytes(
              bytes,
              fontdue::FontSettings {
                collection_index: face_index,
                ..Default::default()
              },
            )
            .ok()
          })
          .flatten(),
      })
      .as_ref()
  }

  fn coverage(&self, database: &fontdb::Database, characters: &[char]) -> usize {
    let count = |bytes: &[u8], index| {
      ttf_parser::Face::parse(bytes, index)
        .map(|face| {
          characters
            .iter()
            .filter(|character| {
              face
                .glyph_index(**character)
                .is_some_and(|glyph| glyph.0 != 0)
            })
            .count()
        })
        .unwrap_or(0)
    };
    match &self.source {
      FontSource::Owned(bytes) => count(bytes, self.face_index),
      FontSource::Database(id) => database.with_face_data(*id, count).unwrap_or(0),
    }
  }
}

fn load_database_font(database: &fontdb::Database, id: fontdb::ID, fonts: &mut Vec<LoadedFont>) {
  if fonts
    .iter()
    .any(|font| matches!(font.source, FontSource::Database(existing) if existing == id))
  {
    return;
  }
  if let Some(face) = database.face(id) {
    fonts.push(LoadedFont {
      raster: std::sync::OnceLock::new(),
      source: FontSource::Database(id),
      face_index: face.index,
      shaper_data: std::sync::Mutex::new(None),
    });
  }
}

fn load_font_file(path: &Path, fonts: &mut Vec<LoadedFont>) -> Result<(), String> {
  let bytes =
    fs::read(path).map_err(|error| format!("Failed to read font {}: {error}", path.display()))?;
  let font = load_font_bytes(bytes, 0)
    .map_err(|error| format!("Failed to parse font {}: {error}", path.display()))?;
  fonts.push(font);
  Ok(())
}

fn load_font_bytes(bytes: Vec<u8>, face_index: u32) -> Result<LoadedFont, String> {
  let raster = fontdue::Font::from_bytes(
    bytes.clone(),
    fontdue::FontSettings {
      collection_index: face_index,
      ..fontdue::FontSettings::default()
    },
  )
  .map_err(|error| error.to_string())?;
  Ok(LoadedFont {
    raster: std::sync::OnceLock::from(Some(raster)),
    source: FontSource::Owned(bytes),
    face_index,
    shaper_data: std::sync::Mutex::new(None),
  })
}

struct RowTextCell {
  text: String,
  style: TextStyle,
  cell_width: u32,
  byte_start: usize,
  font_index: Option<usize>,
  script: Script,
  level: Level,
  emoji: bool,
}

struct ShapedTextSpan {
  text: String,
  visual_cells: Vec<RowTextCell>,
  style: TextStyle,
  cell_width: u32,
  font_index: Option<usize>,
  direction: ShapeDirection,
  emoji: bool,
}

/// Resolve frame cells into styled, directional shaping spans while preserving wide-cell crop
/// occupancy.
///
/// # Arguments
///
/// * `frame` - The composed terminal-cell frame.
/// * `rect` - The rectangular region in terminal cells.
/// * `y` - The vertical coordinate in terminal cells.
/// * `fonts` - The fonts.
fn shape_row(
  frame: &ComposedFrame,
  rect: ScreenshotRect,
  y: u16,
  fonts: &FontSet,
) -> Vec<ShapedTextSpan> {
  let mut cells = Vec::new();
  let mut source = String::new();
  for x in 0..rect.width {
    let Some(composed) = frame.get(rect.x + x, rect.y + y) else {
      continue;
    };
    let (text, style) = match composed {
      ComposedCell::Empty => (" ".to_string(), TextStyle::default()),
      ComposedCell::Text(cell) if cell.is_continuation() => {
        if x > 0 {
          continue;
        }
        // Preserve the first occupied crop column even when its source is a wide-cell
        // continuation.

        let mut start = rect.x;
        while start > 0 && is_continuation(frame, start, rect.y + y) {
          start -= 1;
        }
        let style = match frame.get(start, rect.y + y) {
          Some(ComposedCell::Text(lead)) => lead.style.clone(),
          _ => TextStyle::default(),
        };
        (" ".to_string(), style)
      }
      ComposedCell::Text(cell) => {
        let text = if cell.text.is_empty() {
          " ".to_string()
        } else {
          cell.text.to_string()
        };
        (text, cell.style.clone())
      }
    };
    let byte_start = source.len();
    source.push_str(&text);
    let cell_width = UnicodeWidthStr::width(text.as_str())
      .max(1)
      .min(usize::from(rect.width - x)) as u32;
    let script = text
      .chars()
      .map(|character| character.script())
      .find(|script| !matches!(script, Script::Common | Script::Inherited | Script::Unknown))
      .unwrap_or(Script::Common);
    cells.push(RowTextCell {
      font_index: fonts.font_index_for_grapheme(&text),
      emoji: text.chars().any(is_probably_emoji),
      text,
      style,
      cell_width,
      byte_start,
      script,
      level: Level::ltr(),
    });
  }

  if cells.is_empty() {
    return Vec::new();
  }
  let bidi = BidiInfo::new(&source, None);
  let Some(paragraph) = bidi.paragraphs.first() else {
    return Vec::new();
  };
  let levels = bidi.reordered_levels(paragraph, paragraph.range.clone());
  let mut inherited_script = Script::Common;
  for cell in &mut cells {
    cell.level = levels[cell.byte_start];
    if matches!(
      cell.script,
      Script::Common | Script::Inherited | Script::Unknown
    ) {
      cell.script = inherited_script;
    } else {
      inherited_script = cell.script;
    }
  }

  let visual_order =
    BidiInfo::reorder_visual(&cells.iter().map(|cell| cell.level).collect::<Vec<_>>());
  let mut spans = Vec::new();
  let mut cursor = 0;
  while cursor < visual_order.len() {
    let first = &cells[visual_order[cursor]];
    let key_level = first.level;
    let key_script = first.script;
    let key_font = first.font_index;
    let key_emoji = first.emoji;
    let key_style = first.style.clone();
    let key_geometry = is_geometry(&first.text);
    let mut end = cursor + 1;
    while end < visual_order.len() {
      let cell = &cells[visual_order[end]];
      if cell.level != key_level
        || cell.script != key_script
        || cell.font_index != key_font
        || cell.emoji != key_emoji
        || cell.style != key_style
        || is_geometry(&cell.text) != key_geometry
      {
        break;
      }
      end += 1;
    }

    let mut visual_cells = visual_order[cursor..end]
      .iter()
      .map(|index| cells[*index].clone_for_span())
      .collect::<Vec<_>>();
    let direction = if key_level.is_rtl() {
      ShapeDirection::RightToLeft
    } else {
      ShapeDirection::LeftToRight
    };
    let mut logical_cells = visual_cells.iter().collect::<Vec<_>>();
    if key_level.is_rtl() {
      logical_cells.reverse();
    }
    let text = logical_cells
      .into_iter()
      .map(|cell| cell.text.as_str())
      .collect::<String>();
    let cell_width = visual_cells
      .iter()
      .fold(0u32, |width, cell| width.saturating_add(cell.cell_width));
    spans.push(ShapedTextSpan {
      text,
      visual_cells: std::mem::take(&mut visual_cells),
      style: key_style,
      cell_width,
      font_index: key_font,
      direction,
      emoji: key_emoji,
    });
    cursor = end;
  }
  spans
}

impl RowTextCell {
  fn clone_for_span(&self) -> Self {
    Self {
      text: self.text.clone(),
      style: self.style.clone(),
      cell_width: self.cell_width,
      byte_start: self.byte_start,
      font_index: self.font_index,
      script: self.script,
      level: self.level,
      emoji: self.emoji,
    }
  }
}

fn is_geometry(text: &str) -> bool {
  !text.is_empty() && text.chars().all(|c| matches!(c, '\u{2500}'..='\u{259f}'))
}

// Shaping clusters are UTF-8 byte offsets ordered visually, reversed for RTL. Assign terminal
// columns per cluster without scaling every glyph or separating combining marks.

/// Center each cluster or connected word inside its allocated terminal columns without stretching
/// individual glyph advances.
///
/// # Arguments
///
/// * `glyphs` - The glyphs.
/// * `span` - The span.
/// * `metrics` - The metrics.
/// * `origin` - The origin.
///
/// # Panics
///
/// Panic if an internal invariant is violated: `known shaping cluster`.
fn cluster_positions(
  glyphs: &[ShapedGlyph],
  span: &ShapedTextSpan,
  metrics: RasterMetrics,
  origin: u32,
) -> Vec<f32> {
  let mut clusters: Vec<u32> = glyphs.iter().map(|glyph| glyph.cluster).collect();
  clusters.sort_unstable();
  clusters.dedup();
  let mut widths = vec![0u32; clusters.len()];
  let mut cells: Vec<_> = span.visual_cells.iter().collect();
  if span.direction == ShapeDirection::RightToLeft {
    cells.reverse();
  }
  let mut byte_offset = 0;
  for cell in cells {
    let index = clusters
      .partition_point(|offset| *offset as usize <= byte_offset)
      .saturating_sub(1);
    widths[index] += cell.cell_width;
    byte_offset += cell.text.len();
  }
  let mut positions = Vec::with_capacity(glyphs.len());
  let mut start = 0;
  let mut column = origin;
  while start < glyphs.len() {
    let cluster = glyphs[start].cluster;
    let mut end = start + 1;
    // Place spare column space outside connected words so joining-script advances stay
    // continuous.

    let joining = joining_cluster(&span.text, cluster);
    while end < glyphs.len()
      && (glyphs[end].cluster == cluster
        || (joining && joining_cluster(&span.text, glyphs[end].cluster)))
    {
      end += 1;
    }
    let mut width = 0;
    let mut previous = None;
    for glyph in &glyphs[start..end] {
      if previous != Some(glyph.cluster) {
        width += widths[clusters
          .binary_search(&glyph.cluster)
          .expect("known shaping cluster")];
        previous = Some(glyph.cluster);
      }
    }
    let natural: f32 = glyphs[start..end].iter().map(|glyph| glyph.x_advance).sum();
    let allocated = metrics.cell_span_width(column, width) as f32;
    let mut pen = metrics.cell_x(column) as f32 + (allocated - natural).max(0.0) / 2.0;
    for glyph in &glyphs[start..end] {
      positions.push(pen);
      pen += glyph.x_advance;
    }
    column += width;
    start = end;
  }
  positions
}

fn joining_cluster(text: &str, offset: u32) -> bool {
  text
    .get(offset as usize..)
    .and_then(|text| text.chars().next())
    .is_some_and(|character| {
      matches!(
        character.script(),
        Script::Arabic | Script::Syriac | Script::Mongolian
      )
    })
}

/// Rasterize shaped glyphs within the span and row bounds, using cell fallback for geometric or
/// unavailable text.
///
/// # Arguments
///
/// * `image` - The image.
/// * `fonts` - The fonts.
/// * `metrics` - The metrics.
/// * `origin_cell_x` - The origin cell x.
/// * `y` - The vertical coordinate in terminal cells.
/// * `span` - The span.
fn draw_shaped_span(
  image: &mut RgbaImage,
  fonts: &FontSet,
  metrics: RasterMetrics,
  origin_cell_x: u32,
  y: u16,
  span: &ShapedTextSpan,
) {
  if span.style.hidden {
    return;
  }
  if is_geometry(&span.text) {
    draw_fallback_span(image, fonts, metrics, origin_cell_x, y, span);
    return;
  }
  let Some(font_index) = span.font_index else {
    draw_fallback_span(image, fonts, metrics, origin_cell_x, y, span);
    return;
  };
  let font_size = metrics.font_size * if span.emoji { 0.86 } else { 1.0 };
  let Some(glyphs) = fonts.shape_text(font_index, &span.text, span.direction, font_size) else {
    draw_fallback_span(image, fonts, metrics, origin_cell_x, y, span);
    return;
  };
  if glyphs.is_empty() {
    return;
  }

  let origin_x = metrics.cell_x(origin_cell_x);
  let span_width = metrics.cell_span_width(origin_cell_x, span.cell_width);
  let clip_right = origin_x.saturating_add(span_width).min(image.width());
  let baseline = u32::from(y) * metrics.cell_height + metrics.baseline.round() as u32;
  let (fg, _) = resolved_colors(&span.style);
  let positions = cluster_positions(&glyphs, span, metrics, origin_cell_x);
  let clip_top = u32::from(y) * metrics.cell_height;
  let clip_bottom = clip_top
    .saturating_add(metrics.cell_height)
    .min(image.height());
  for (glyph, pen_x) in glyphs.iter().zip(positions) {
    let Some(rasterized) = fonts.glyph_by_index(font_index, glyph.glyph_id, font_size) else {
      continue;
    };
    let destination_x = (pen_x + glyph.x_offset).round() as i32 + rasterized.metrics.xmin;
    let glyph_baseline = baseline as f32 - glyph.y_offset;
    let destination_y =
      glyph_baseline.round() as i32 - rasterized.metrics.height as i32 - rasterized.metrics.ymin;
    draw_glyph_bitmap(
      image,
      &rasterized.bitmap,
      rasterized.metrics.width,
      rasterized.metrics.height,
      destination_x,
      destination_y,
      origin_x,
      clip_top,
      clip_right,
      clip_bottom,
      fg,
      span.style.italic,
    );
  }
}

/// Draw individual visual cells when a span has no usable shaped glyph sequence.
///
/// # Arguments
///
/// * `image` - The image.
/// * `fonts` - The fonts.
/// * `metrics` - The metrics.
/// * `origin_cell_x` - The origin cell x.
/// * `y` - The vertical coordinate in terminal cells.
/// * `span` - The span.
fn draw_fallback_span(
  image: &mut RgbaImage,
  fonts: &FontSet,
  metrics: RasterMetrics,
  origin_cell_x: u32,
  y: u16,
  span: &ShapedTextSpan,
) {
  let (fg, _) = resolved_colors(&span.style);
  let mut cell_x = origin_cell_x;
  for cell in &span.visual_cells {
    draw_grapheme(
      image,
      fonts,
      metrics,
      &cell.text,
      cell_x,
      u32::from(y) * metrics.cell_height,
      cell.cell_width,
      &span.style,
      fg,
    );
    cell_x = cell_x.saturating_add(cell.cell_width);
  }
}

fn draw_underline_span(
  image: &mut RgbaImage,
  metrics: RasterMetrics,
  x: u32,
  y: u16,
  width_cells: u32,
  color: (u8, u8, u8),
) {
  let px = metrics.cell_x(x);
  let py = u32::from(y) * metrics.cell_height;
  let width = metrics.cell_span_width(x, width_cells);
  let thickness = metrics.scale.round().max(1.0) as u32;
  let offset = (4.0 * metrics.scale).round() as u32;
  let underline_y = py + metrics.cell_height.saturating_sub(offset);
  for yy in underline_y..underline_y.saturating_add(thickness) {
    for xx in px..px.saturating_add(width).min(image.width()) {
      composite_pixel(
        image,
        xx,
        yy.min(image.height().saturating_sub(1)),
        color,
        255,
      );
    }
  }
}

#[allow(clippy::too_many_arguments)]
fn draw_grapheme(
  image: &mut RgbaImage,
  fonts: &FontSet,
  metrics: RasterMetrics,
  grapheme: &str,
  origin_cell_x: u32,
  origin_y: u32,
  span_cells: u32,
  style: &TextStyle,
  fg: (u8, u8, u8),
) {
  let origin_x = metrics.cell_x(origin_cell_x);
  let span_width = metrics.cell_span_width(origin_cell_x, span_cells);
  if let Some(character) = grapheme.chars().next()
    && grapheme.chars().count() == 1
    && draw_block_element(
      image,
      character,
      origin_x,
      origin_y,
      span_width,
      metrics.cell_height,
      fg,
    )
  {
    return;
  }
  if grapheme.chars().count() == 1
    && let Some(connections) = grapheme.chars().next().and_then(box_connections)
  {
    draw_box_connections(
      image,
      metrics,
      origin_x,
      origin_y,
      span_width,
      fg,
      connections,
    );
    return;
  }
  let visible_width_sum: usize = grapheme
    .chars()
    .map(|character| UnicodeWidthChar::width(character).unwrap_or(0))
    .sum();
  let complex_cluster = visible_width_sum > UnicodeWidthStr::width(grapheme);
  let complex_base_count = if complex_cluster {
    grapheme
      .chars()
      .filter(|character| UnicodeWidthChar::width(*character).unwrap_or(0) > 0)
      .count()
      .max(1)
  } else {
    0
  };
  let font_index = fonts.font_index_for_grapheme(grapheme);
  let mut pen_cell_x = origin_cell_x;
  let mut pen_x = origin_x;
  let mut last_base_origin_x = origin_x as i32;
  let mut complex_base_index = 0usize;
  let clip_left = origin_x;
  let clip_right = (origin_x + span_width).min(image.width());
  let clip_top = origin_y;
  let clip_bottom = (origin_y + metrics.cell_height).min(image.height());

  for character in grapheme.chars() {
    if character == '\u{200d}' || character == '\u{fe0f}' {
      continue;
    }
    let char_width = UnicodeWidthChar::width(character).unwrap_or(0).min(2);

    let font_size = if is_probably_emoji(character) {
      metrics.font_size * 0.86
    } else {
      metrics.font_size
    };
    let Some(font_index) = font_index else {
      continue;
    };
    let glyph_id = fonts.fonts[font_index]
      .raster(&fonts.database)
      .map(|font| font.lookup_glyph_index(character))
      .unwrap_or(0);
    let Some(glyph) = fonts.glyph_by_index(font_index, glyph_id, font_size) else {
      continue;
    };
    let glyph_metrics = &glyph.metrics;
    let bitmap = &glyph.bitmap;
    let allocated_width = if complex_cluster && char_width > 0 {
      let component_left = span_width as usize * complex_base_index / complex_base_count;
      let component_right = span_width as usize * (complex_base_index + 1) / complex_base_count;
      complex_base_index += 1;
      (component_right - component_left) as u32
    } else if char_width == 0 {
      span_width
    } else {
      metrics
        .cell_span_width(pen_cell_x, char_width as u32)
        .min(span_width)
    };
    let glyph_origin_x = if complex_cluster && char_width > 0 {
      let component_left =
        (span_width as usize * (complex_base_index - 1) / complex_base_count) as i32;
      origin_x as i32
        + component_left
        + ((allocated_width as f32 - glyph_metrics.advance_width) / 2.0).round() as i32
    } else if char_width == 0 {
      last_base_origin_x
    } else {
      let origin = pen_x as i32
        + ((allocated_width as f32 - glyph_metrics.advance_width) / 2.0).round() as i32;
      last_base_origin_x = origin;
      origin
    };

    let destination_x = glyph_origin_x + glyph_metrics.xmin;
    let baseline = origin_y as i32 + metrics.baseline.round() as i32;
    let top = baseline - glyph_metrics.height as i32 - glyph_metrics.ymin;
    draw_glyph_bitmap(
      image,
      bitmap,
      glyph_metrics.width,
      glyph_metrics.height,
      destination_x,
      top,
      clip_left,
      clip_top,
      clip_right,
      clip_bottom,
      fg,
      style.italic,
    );

    if char_width > 0 && !complex_cluster {
      pen_cell_x = pen_cell_x.saturating_add(char_width as u32);
      pen_x = metrics.cell_x(pen_cell_x);
    }
  }
}

/// Draw supported block characters as pixel geometry, returning false for unsupported characters.
///
/// # Arguments
///
/// * `image` - The image.
/// * `character` - The character.
/// * `x` - The x measured in output-image pixels.
/// * `y` - The y measured in output-image pixels.
/// * `width` - The width measured in output-image pixels.
/// * `height` - The height measured in output-image pixels.
/// * `color` - The color assigned to the target property.
fn draw_block_element(
  image: &mut RgbaImage,
  character: char,
  x: u32,
  y: u32,
  width: u32,
  height: u32,
  color: (u8, u8, u8),
) -> bool {
  let rects: &[(u32, u32, u32, u32)] = match character {
    '█' => &[(0, 0, 8, 8)],
    '▀' => &[(0, 0, 8, 4)],
    '▄' => &[(0, 4, 8, 4)],
    '▌' => &[(0, 0, 4, 8)],
    '▐' => &[(4, 0, 4, 8)],
    '▁' => &[(0, 7, 8, 1)],
    '▂' => &[(0, 6, 8, 2)],
    '▃' => &[(0, 5, 8, 3)],
    '▅' => &[(0, 3, 8, 5)],
    '▆' => &[(0, 2, 8, 6)],
    '▇' => &[(0, 1, 8, 7)],
    '▉' => &[(0, 0, 7, 8)],
    '▊' => &[(0, 0, 6, 8)],
    '▋' => &[(0, 0, 5, 8)],
    '▍' => &[(0, 0, 3, 8)],
    '▎' => &[(0, 0, 2, 8)],
    '▏' => &[(0, 0, 1, 8)],
    '▔' => &[(0, 0, 8, 1)],
    '▕' => &[(7, 0, 1, 8)],
    '▖' => &[(0, 4, 4, 4)],
    '▗' => &[(4, 4, 4, 4)],
    '▘' => &[(0, 0, 4, 4)],
    '▙' => &[(0, 0, 4, 8), (4, 4, 4, 4)],
    '▚' => &[(0, 0, 4, 4), (4, 4, 4, 4)],
    '▛' => &[(0, 0, 4, 8), (4, 0, 4, 4)],
    '▜' => &[(0, 0, 8, 4), (4, 4, 4, 4)],
    '▝' => &[(4, 0, 4, 4)],
    '▞' => &[(4, 0, 4, 4), (0, 4, 4, 4)],
    '▟' => &[(4, 0, 4, 8), (0, 4, 4, 4)],
    _ => return false,
  };
  for &(rx, ry, rw, rh) in rects {
    let left = x.saturating_add(rx * width / 8).min(x + width);
    let top = y.saturating_add(ry * height / 8).min(y + height);
    let right = if rx + rw == 8 {
      x + width
    } else {
      x.saturating_add((rx + rw) * width / 8).min(x + width)
    };
    let bottom = if ry + rh == 8 {
      y + height
    } else {
      y.saturating_add((ry + rh) * height / 8).min(y + height)
    };
    fill_rect(
      image,
      left,
      top,
      right.saturating_sub(left),
      bottom.saturating_sub(top),
      color,
    );
  }
  true
}

#[derive(Clone, Copy)]
struct BoxConnections {
  left: bool,
  right: bool,
  up: bool,
  down: bool,
}

fn box_connections(character: char) -> Option<BoxConnections> {
  let code = character as u32;
  let directions = match code {
    0x2500..=0x2501 | 0x2504..=0x2505 | 0x2508..=0x2509 | 0x254c..=0x254d | 0x257c | 0x257e => {
      (true, true, false, false)
    }
    0x2502..=0x2503 | 0x2506..=0x2507 | 0x250a..=0x250b | 0x254e..=0x254f | 0x257d | 0x257f => {
      (false, false, true, true)
    }
    0x250c..=0x250f | 0x256d => (false, true, false, true),
    0x2510..=0x2513 | 0x256e => (true, false, false, true),
    0x2514..=0x2517 | 0x2570 => (false, true, true, false),
    0x2518..=0x251b | 0x256f => (true, false, true, false),
    0x251c..=0x2523 => (false, true, true, true),
    0x2524..=0x252b => (true, false, true, true),
    0x252c..=0x2533 => (true, true, false, true),
    0x2534..=0x253b => (true, true, true, false),
    0x253c..=0x254b => (true, true, true, true),
    0x2574 | 0x2578 => (true, false, false, false),
    0x2575 | 0x2579 => (false, false, true, false),
    0x2576 | 0x257a => (false, true, false, false),
    0x2577 | 0x257b => (false, false, false, true),
    _ => return None,
  };
  Some(BoxConnections {
    left: directions.0,
    right: directions.1,
    up: directions.2,
    down: directions.3,
  })
}

/// Draw connected box edges using the current cell geometry so neighboring cells meet at their
/// boundaries.
///
/// # Arguments
///
/// * `image` - The image.
/// * `metrics` - The metrics.
/// * `x` - The x measured in output-image pixels.
/// * `y` - The y measured in output-image pixels.
/// * `width` - The width measured in output-image pixels.
/// * `color` - The color assigned to the target property.
/// * `connections` - The connections.
fn draw_box_connections(
  image: &mut RgbaImage,
  metrics: RasterMetrics,
  x: u32,
  y: u32,
  width: u32,
  color: (u8, u8, u8),
  connections: BoxConnections,
) {
  let center_x = x.saturating_add(width / 2);
  let center_y = y.saturating_add(metrics.cell_height / 2);
  let thickness = (metrics.cell_width / 9.0).round().max(1.0) as u32;
  if connections.left {
    fill_rect(image, x, center_y, width / 2 + 1, thickness, color);
  }
  if connections.right {
    fill_rect(
      image,
      center_x,
      center_y,
      x.saturating_add(width).saturating_sub(center_x),
      thickness,
      color,
    );
  }
  if connections.up {
    fill_rect(
      image,
      center_x,
      y,
      thickness,
      metrics.cell_height / 2 + 1,
      color,
    );
  }
  if connections.down {
    fill_rect(
      image,
      center_x,
      center_y,
      thickness,
      y.saturating_add(metrics.cell_height)
        .saturating_sub(center_y),
      color,
    );
  }
}

/// Blend grayscale glyph coverage into the image within explicit clipping bounds, applying the
/// optional italic shear.
///
/// # Arguments
///
/// * `image` - The image.
/// * `bitmap` - The bitmap.
/// * `bitmap_width` - The bitmap width measured in output-image pixels.
/// * `bitmap_height` - The bitmap height measured in output-image pixels.
/// * `destination_x` - The destination x measured in output-image pixels.
/// * `destination_y` - The destination y measured in output-image pixels.
/// * `clip_left` - The clip left measured in output-image pixels.
/// * `clip_top` - The clip top measured in output-image pixels.
/// * `clip_right` - The clip right measured in output-image pixels.
/// * `clip_bottom` - The clip bottom measured in output-image pixels.
/// * `color` - The color assigned to the target property.
/// * `italic` - The italic.
#[allow(clippy::too_many_arguments)]
fn draw_glyph_bitmap(
  image: &mut RgbaImage,
  bitmap: &[u8],
  bitmap_width: usize,
  bitmap_height: usize,
  destination_x: i32,
  destination_y: i32,
  clip_left: u32,
  clip_top: u32,
  clip_right: u32,
  clip_bottom: u32,
  color: (u8, u8, u8),
  italic: bool,
) {
  for source_y in 0..bitmap_height {
    for source_x in 0..bitmap_width {
      let coverage = bitmap[source_y * bitmap_width + source_x];
      if coverage == 0 {
        continue;
      }
      let slant = if italic {
        ((bitmap_height - 1 - source_y) as f32 * 0.2).round() as i32
      } else {
        0
      };
      let x = destination_x + source_x as i32 + slant;
      let y = destination_y + source_y as i32;
      if x < 0 || y < 0 {
        continue;
      }
      let x = x as u32;
      let y = y as u32;
      if x < clip_left
        || x >= clip_right
        || y < clip_top
        || y >= clip_bottom
        || x >= image.width()
        || y >= image.height()
      {
        continue;
      }
      composite_pixel(image, x, y, color, coverage);
    }
  }
}

fn composite_pixel(image: &mut RgbaImage, x: u32, y: u32, color: (u8, u8, u8), coverage: u8) {
  let destination = image.get_pixel(x, y).0;
  let source_alpha = f32::from(coverage) / 255.0;
  let destination_alpha = f32::from(destination[3]) / 255.0;
  let output_alpha = source_alpha + destination_alpha * (1.0 - source_alpha);
  if output_alpha <= f32::EPSILON {
    image.put_pixel(x, y, Rgba([0, 0, 0, 0]));
    return;
  }

  let blend_channel = |source: u8, destination: u8| -> u8 {
    let source = f32::from(source) / 255.0;
    let destination = f32::from(destination) / 255.0;
    let output = (source * source_alpha + destination * destination_alpha * (1.0 - source_alpha))
      / output_alpha;
    (output.clamp(0.0, 1.0) * 255.0).round() as u8
  };
  image.put_pixel(
    x,
    y,
    Rgba([
      blend_channel(color.0, destination[0]),
      blend_channel(color.1, destination[1]),
      blend_channel(color.2, destination[2]),
      (output_alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    ]),
  );
}

fn is_probably_emoji(character: char) -> bool {
  matches!(
    character as u32,
    0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2300..=0x23FF
  )
}

fn is_shaping_ignorable(character: char) -> bool {
  matches!(
    character as u32,
    0x200C..=0x200D | 0xFE00..=0xFE0F | 0xE0020..=0xE007F | 0xE0100..=0xE01EF
  )
}

fn fill_rect(
  image: &mut ImageBuffer<Rgba<u8>, Vec<u8>>,
  x: u32,
  y: u32,
  width: u32,
  height: u32,
  color: (u8, u8, u8),
) {
  let image_width = image.width();
  let image_height = image.height();
  let right = x.saturating_add(width).min(image_width);
  let bottom = y.saturating_add(height).min(image_height);
  if right <= x || bottom <= y {
    return;
  }
  let pixel = [color.0, color.1, color.2, 255u8];
  let mut samples = image.as_flat_samples_mut();
  let raw = samples.as_mut_slice::<u8>();
  for yy in y..bottom {
    let row_start = (yy * image_width + x) as usize;
    let row_end = (yy * image_width + right) as usize;
    for chunk in raw[row_start * 4..row_end * 4].chunks_exact_mut(4) {
      chunk.copy_from_slice(&pixel);
    }
  }
}

// Use the stable Tango Dark export palette; transparent cells resolve to terminal defaults, not
// PNG alpha.

/// Resolve default, reverse, dim, and bright-text styling into opaque export
/// foreground/background colors.
fn resolved_colors(style: &TextStyle) -> ((u8, u8, u8), (u8, u8, u8)) {
  let mut fg = match style.foreground.as_ref() {
    None | Some(TextColor::Transparent) => (211, 215, 207),
    Some(TextColor::Terminal(color)) if style.bold => terminal_rgb_bright(color),
    Some(color) => color_rgb(color),
  };
  let mut bg = style
    .background
    .as_ref()
    .map(color_rgb)
    .unwrap_or((0, 0, 0));
  if style.dim {
    fg = (fg.0 / 2, fg.1 / 2, fg.2 / 2);
  }
  if style.reverse {
    std::mem::swap(&mut fg, &mut bg);
  }
  (fg, bg)
}

/// Resolve a terminal palette or explicit RGB color to its export RGB value.
fn color_rgb(color: &TextColor) -> (u8, u8, u8) {
  match color {
    TextColor::Rgb { r, g, b } | TextColor::ForceRgb { r, g, b } => (*r, *g, *b),
    TextColor::Transparent => (0, 0, 0),
    TextColor::Terminal(color) => terminal_rgb(color),
  }
}

fn terminal_rgb_bright(color: &TerminalColor) -> (u8, u8, u8) {
  use TerminalColor::*;
  terminal_rgb(&match color {
    Black => BrightBlack,
    Red => BrightRed,
    Green => BrightGreen,
    Yellow => BrightYellow,
    Blue => BrightBlue,
    Magenta => BrightMagenta,
    Cyan => BrightCyan,
    White => BrightWhite,
    color => color.clone(),
  })
}

fn terminal_rgb(color: &TerminalColor) -> (u8, u8, u8) {
  match color {
    TerminalColor::Black => (0, 0, 0),
    TerminalColor::Red => (204, 0, 0),
    TerminalColor::Green => (78, 154, 6),
    TerminalColor::Yellow => (196, 160, 0),
    TerminalColor::Blue => (52, 101, 164),
    TerminalColor::Magenta => (117, 80, 123),
    TerminalColor::Cyan => (6, 152, 154),
    TerminalColor::White => (211, 215, 207),
    TerminalColor::BrightBlack => (85, 87, 83),
    TerminalColor::BrightRed => (239, 41, 41),
    TerminalColor::BrightGreen => (138, 226, 52),
    TerminalColor::BrightYellow => (252, 233, 79),
    TerminalColor::BrightBlue => (114, 159, 207),
    TerminalColor::BrightMagenta => (173, 127, 168),
    TerminalColor::BrightCyan => (52, 226, 226),
    TerminalColor::BrightWhite => (238, 238, 236),
  }
}

impl<E: From<ScreenshotAsyncEvent> + Send + 'static> tg_service_async::AsyncJob<E>
  for ScreenshotTask
{
  fn run(
    self: Box<Self>,
    id: tg_service_async::TaskId,
    events: &crossbeam_channel::Sender<E>,
    cancellation: &tg_service_async::TaskCancellation,
  ) -> Result<(), String> {
    run_screenshot_task(id, *self, events, cancellation)
  }

  fn write_target(&self, _id: tg_service_async::TaskId) -> Option<(PathBuf, PathBuf)> {
    let temporary = tg_core_atomic_fs::temporary_path(&self.png_path);
    Some((self.png_path.clone(), temporary))
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use tg_service_async::TaskId;

  #[test]
  fn font_preview_contains_representative_unicode_groups() {
    let frame = ScreenshotService::font_preview_frame();
    let rect = ScreenshotService::whole_frame_rect(&frame).unwrap();
    let text = ScreenshotService::plain_text(&frame, rect);
    assert!(text.contains("中文繁體"));
    assert!(text.contains("👩‍💻"));
    assert!(text.contains("עברית"));
    assert!(text.contains("▀▁▂▃▄"));
    assert!(frame.width() > 60);
    assert!(frame.height() > 20);
  }

  #[test]
  fn no_preferred_font_uses_bundled_maple_under_the_deployment_root() {
    let root = std::env::temp_dir().join(format!(
      "tui-font-default-{}-{}",
      std::process::id(),
      timestamp()
    ));
    let fonts_dir = root.join("assets/fonts");
    std::fs::create_dir_all(&fonts_dir).unwrap();
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts/mmo.ttf");
    std::fs::copy(&fixture, fonts_dir.join("mmo.ttf")).unwrap();

    let fonts = FontSet::load_with_sources(&[], &root, &[], fontdb::Database::new()).unwrap();

    assert!(
      fonts
        .primary_font()
        .unwrap()
        .name()
        .unwrap()
        .starts_with("Maple Mono NF CN")
    );
    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn invalid_preferred_font_falls_back_to_a_bundled_font_under_the_deployment_root() {
    let root = std::env::temp_dir().join(format!(
      "tui-font-root-{}-{}",
      std::process::id(),
      timestamp()
    ));
    let fonts_dir = root.join("assets/fonts");
    std::fs::create_dir_all(&fonts_dir).unwrap();
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts/mmo.ttf");
    std::fs::copy(&fixture, fonts_dir.join("mmo.ttf")).unwrap();
    let invalid_font = root.join("custom-invalid.ttf");
    std::fs::write(&invalid_font, b"not a font").unwrap();
    let preferred = vec![invalid_font.to_string_lossy().into_owned()];

    let fonts =
      FontSet::load_with_sources(&preferred, &root, &[], fontdb::Database::new()).unwrap();

    assert!(
      fonts
        .primary_font()
        .unwrap()
        .name()
        .unwrap()
        .starts_with("Maple Mono NF CN")
    );
    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn relative_preferred_font_path_is_resolved_from_the_deployment_root() {
    let root = std::env::temp_dir().join(format!(
      "tui-font-relative-{}-{}",
      std::process::id(),
      timestamp()
    ));
    let fonts_dir = root.join("assets/fonts");
    std::fs::create_dir_all(&fonts_dir).unwrap();
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts/mmo.ttf");
    std::fs::copy(&fixture, fonts_dir.join("custom.ttf")).unwrap();
    let preferred = vec!["assets/fonts/custom.ttf".to_string()];

    let fonts =
      FontSet::load_with_sources(&preferred, &root, &[], fontdb::Database::new()).unwrap();

    assert!(!fonts.fonts.is_empty());
    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn font_failure_reports_attempted_deployment_font_paths() {
    let root = std::env::temp_dir().join(format!(
      "tui-font-missing-{}-{}",
      std::process::id(),
      timestamp()
    ));
    std::fs::create_dir_all(root.join("assets/fonts")).unwrap();

    let error = match FontSet::load_with_sources(&[], &root, &[], fontdb::Database::new()) {
      Ok(_) => panic!("font loading succeeded without any available source"),
      Err(error) => error,
    };

    assert!(error.contains(&root.join("assets/fonts/mmo.ttf").display().to_string()));
    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn font_preview_request_is_consumed_once() {
    let mut service = ScreenshotService::new();
    service.request_font_preview(vec!["test.ttf".to_string()]);
    assert_eq!(
      service.take_font_preview_request(),
      Some(vec!["test.ttf".to_string()])
    );
    assert_eq!(service.take_font_preview_request(), None);
  }

  #[test]
  fn operation_feedback_is_consumed_once() {
    let mut service = ScreenshotService::new();
    service.report_operation(Some(true), Some(TaskId(7)));

    let feedback = service.take_operation_feedback().unwrap();
    assert_eq!(feedback.copy_succeeded, Some(true));
    assert_eq!(feedback.save_task, Some(TaskId(7)));
    assert_eq!(service.take_operation_feedback(), None);
  }

  #[test]
  fn source_export_lock_is_removed_on_terminal_event() {
    let mut service = ScreenshotService::new();
    let path = PathBuf::from("data/screenshot/cache/example.json");
    service.register_source_export(TaskId(8), path.clone());
    assert!(service.is_source_exporting(&path));
    service.handle_engine_event(&ScreenshotAsyncEvent::Failed {
      task_id: TaskId(8),
      error: "test".to_string(),
    });
    assert!(!service.is_source_exporting(&path));
  }

  #[test]
  fn full_block_fills_the_entire_export_cell_without_font_margins() {
    let rasterizer = maple_rasterizer();
    let metrics = rasterizer.metrics;
    let cell_width = metrics.cell_span_width(0, 1);
    let mut image = RgbaImage::new(cell_width, metrics.cell_height);
    assert!(draw_block_element(
      &mut image,
      '█',
      0,
      0,
      cell_width,
      metrics.cell_height,
      (1, 2, 3)
    ));
    assert!(image.pixels().all(|pixel| pixel.0 == [1, 2, 3, 255]));
  }

  #[test]
  fn raster_metrics_use_fixed_terminal_columns_and_font_baseline() {
    let rasterizer = maple_rasterizer();
    assert!((rasterizer.metrics.cell_width - 15.0).abs() < 0.01);
    assert_eq!(rasterizer.metrics.cell_height, 36);
    assert!((rasterizer.metrics.font_size - 24.0).abs() < 0.01);
    assert!((rasterizer.metrics.baseline - 26.64).abs() < 0.01);
    assert_eq!(
      rasterizer.dimensions(73, 25, RecordingPixelScale::Original),
      (1096, 900)
    );
  }

  #[test]
  fn rendered_glyph_uses_the_derived_cell_center_and_baseline() {
    let rasterizer = maple_rasterizer();
    let metrics = rasterizer.metrics;
    let mut frame = ComposedFrame::new(1, 1);
    frame.set(0, 0, ComposedCell::Text(CanvasCell::new("M")));
    let image = rasterizer
      .render(
        &frame,
        ScreenshotRect {
          x: 0,
          y: 0,
          width: 1,
          height: 1,
        },
        RecordingPixelScale::Original,
        |_, _| true,
      )
      .unwrap();
    let font_index = rasterizer.fonts.font_index_for_grapheme("M").unwrap();
    let glyph_id = rasterizer.fonts.fonts[font_index]
      .raster(&rasterizer.fonts.database)
      .unwrap()
      .lookup_glyph_index('M');
    let glyph = rasterizer
      .fonts
      .glyph_by_index(font_index, glyph_id, metrics.font_size)
      .unwrap();
    let expected_left = ((metrics.cell_span_width(0, 1) as f32 - glyph.metrics.advance_width) / 2.0)
      .round() as i32
      + glyph.metrics.xmin;
    let expected_top =
      metrics.baseline.round() as i32 - glyph.metrics.height as i32 - glyph.metrics.ymin;
    let ink_bounds: Option<(u32, u32, u32, u32)> = image
      .enumerate_pixels()
      .filter(|(_, _, pixel)| pixel.0[..3] != [0, 0, 0])
      .fold(None, |bounds, (x, y, _)| {
        Some(match bounds {
          Some((left, top, right, bottom)) => {
            (left.min(x), top.min(y), right.max(x), bottom.max(y))
          }
          None => (x, y, x, y),
        })
      });
    assert_eq!(
      ink_bounds,
      Some((
        expected_left as u32,
        expected_top as u32,
        (expected_left + glyph.metrics.width as i32 - 1) as u32,
        (expected_top + glyph.metrics.height as i32 - 1) as u32,
      ))
    );
  }

  #[test]
  fn arabic_shaping_uses_contextual_forms_and_rtl_direction() {
    let word = "سلام";
    let Some(fonts) = system_font_set_for_text(word) else {
      eprintln!("Skipping Arabic shaping assertion: no installed font covers the sample");
      return;
    };
    let font_index = fonts.font_index_for_grapheme(word).unwrap();
    let font = fonts.fonts[font_index].raster(&fonts.database).unwrap();
    let nominal_rtl = word
      .chars()
      .rev()
      .map(|character| font.lookup_glyph_index(character))
      .collect::<Vec<_>>();
    let shaped = fonts
      .shape_text(
        font_index,
        word,
        ShapeDirection::RightToLeft,
        REFERENCE_FONT_SIZE,
      )
      .expect("the bundled reference font should be readable by HarfRust");
    let shaped_ids = shaped
      .iter()
      .map(|glyph| glyph.glyph_id)
      .collect::<Vec<_>>();

    assert_ne!(shaped_ids, nominal_rtl);
    assert!(shaped.iter().all(|glyph| glyph.x_advance >= 0.0));
    let mut frame = ComposedFrame::new(4, 1);
    write_preview_line(&mut frame, 0, 0, word);
    let spans = shape_row(
      &frame,
      ScreenshotService::whole_frame_rect(&frame).unwrap(),
      0,
      &fonts,
    );
    let metrics = RasterMetrics::for_font(fonts.primary_font().unwrap()).unwrap();
    assert_eq!(spans.len(), 1);
    let positions = cluster_positions(&shaped, &spans[0], metrics, 0);
    for index in 1..positions.len() {
      assert!(
        (positions[index] - positions[index - 1] - shaped[index - 1].x_advance).abs() < 0.001,
        "column padding must not separate joined Arabic letters"
      );
    }
  }

  #[test]
  fn combining_sequence_is_shaped_with_mark_positioning() {
    let rasterizer = maple_rasterizer();
    let sequence = "e\u{301}";
    let font_index = rasterizer.fonts.font_index_for_grapheme(sequence).unwrap();
    let shaped = rasterizer
      .fonts
      .shape_text(
        font_index,
        sequence,
        ShapeDirection::LeftToRight,
        rasterizer.metrics.font_size,
      )
      .expect("the bundled reference font should be readable by HarfRust");
    assert_eq!(shaped.len(), 1);
    assert_ne!(
      shaped[0].glyph_id,
      rasterizer.fonts.fonts[font_index]
        .raster(&rasterizer.fonts.database)
        .unwrap()
        .lookup_glyph_index('e')
    );
  }

  #[test]
  fn zwj_emoji_shaping_retains_both_components_in_its_grapheme() {
    let sequence = "👩‍💻";
    let Some(fonts) = system_font_set_for_text(sequence) else {
      eprintln!("Skipping ZWJ shaping assertion: no installed font covers both emoji components");
      return;
    };
    let font_index = fonts.font_index_for_grapheme(sequence).unwrap();
    let shaped = fonts
      .shape_text(
        font_index,
        sequence,
        ShapeDirection::LeftToRight,
        REFERENCE_FONT_SIZE,
      )
      .expect("the selected emoji font should be readable by HarfRust");
    let woman = fonts
      .shape_text(
        font_index,
        "👩",
        ShapeDirection::LeftToRight,
        REFERENCE_FONT_SIZE,
      )
      .expect("the selected emoji font should be readable by HarfRust");
    let laptop = fonts
      .shape_text(
        font_index,
        "💻",
        ShapeDirection::LeftToRight,
        REFERENCE_FONT_SIZE,
      )
      .expect("the selected emoji font should be readable by HarfRust");

    assert!(!shaped.is_empty());
    assert!(shaped.len() <= woman.len() + laptop.len());
    assert!(shaped.iter().all(|glyph| glyph.glyph_id != 0));
    assert!(shaped.iter().all(|glyph| {
      fonts
        .glyph_by_index(font_index, glyph.glyph_id, REFERENCE_FONT_SIZE * 0.86)
        .is_some_and(|rasterized| rasterized.metrics.width > 0 && rasterized.metrics.height > 0)
    }));
  }

  #[test]
  fn font_coverage_does_not_treat_notdef_as_a_supported_character() {
    let rasterizer = maple_rasterizer();
    let font = rasterizer.fonts.fonts[0]
      .raster(&rasterizer.fonts.database)
      .unwrap();
    assert!(font_has_character(font, 'M'));
    assert!(!font_has_character(font, '😀'));
  }

  #[test]
  fn indic_shaping_reorders_prebase_vowel_marks() {
    let sequence = "कि";
    let Some(fonts) = system_font_set_for_text(sequence) else {
      eprintln!("Skipping Devanagari shaping assertion: no installed font covers the sample");
      return;
    };
    let font_index = fonts.font_index_for_grapheme(sequence).unwrap();
    let font = fonts.fonts[font_index].raster(&fonts.database).unwrap();
    let nominal = sequence
      .chars()
      .map(|character| font.lookup_glyph_index(character))
      .collect::<Vec<_>>();
    let shaped = fonts
      .shape_text(
        font_index,
        sequence,
        ShapeDirection::LeftToRight,
        REFERENCE_FONT_SIZE,
      )
      .expect("Nirmala UI should be readable by HarfRust");

    assert_ne!(
      shaped
        .iter()
        .map(|glyph| glyph.glyph_id)
        .collect::<Vec<_>>(),
      nominal
    );
  }

  fn system_font_set_for_text(text: &str) -> Option<FontSet> {
    let mut database = fontdb::Database::new();
    database.load_system_fonts();
    for family in SYSTEM_FONT_FALLBACK_FAMILIES {
      let Some(id) = database.query(&fontdb::Query {
        families: &[fontdb::Family::Name(family)],
        ..fontdb::Query::default()
      }) else {
        continue;
      };
      let mut fonts = Vec::new();
      load_database_font(&database, id, &mut fonts);
      if fonts.first().is_some_and(|font| {
        text
          .chars()
          .filter(|character| !is_shaping_ignorable(*character))
          .all(|character| font_has_character(font.raster(&database).unwrap(), character))
      }) {
        return Some(FontSet {
          fonts,
          database,
          selection_cache: std::sync::Mutex::new(HashMap::new()),
          glyph_cache: std::sync::Mutex::new(std::collections::HashMap::new()),
        });
      }
    }
    None
  }

  #[test]
  fn bidi_keeps_latin_segments_left_to_right_around_hebrew() {
    let text = "ABC אבג 123";
    let bidi = BidiInfo::new(text, None);
    let paragraph = &bidi.paragraphs[0];
    assert_eq!(
      bidi.reorder_line(paragraph, paragraph.range.clone()),
      "ABC 123 גבא"
    );

    let mut frame = ComposedFrame::new(text.chars().count() as u16, 1);
    for (x, grapheme) in text.graphemes(true).enumerate() {
      frame.set(x as u16, 0, ComposedCell::Text(CanvasCell::new(grapheme)));
    }
    let spans = shape_row(
      &frame,
      ScreenshotRect {
        x: 0,
        y: 0,
        width: frame.width(),
        height: 1,
      },
      0,
      &maple_rasterizer().fonts,
    );
    assert!(
      spans
        .iter()
        .any(|span| span.direction == ShapeDirection::RightToLeft)
    );
    assert!(
      spans
        .iter()
        .any(|span| span.direction == ShapeDirection::LeftToRight)
    );
  }

  #[test]
  fn fractional_cell_advance_uses_stable_rounded_boundaries() {
    let metrics = maple_rasterizer().metrics;
    assert_eq!(metrics.cell_x(0), 0);
    assert_eq!(metrics.cell_x(1), 15);
    assert_eq!(metrics.cell_x(2), 30);
    assert_eq!(metrics.cell_x(3), 45);
    assert_eq!(metrics.cell_x(5), 75);
  }

  #[test]
  fn default_fallback_font_starts_with_the_reference_terminal_face() {
    let rasterizer = bundled_rasterizer(&[]);
    assert!(
      rasterizer
        .fonts
        .primary_font()
        .unwrap()
        .name()
        .unwrap()
        .starts_with("Maple Mono NF CN")
    );
  }

  #[test]
  fn export_scale_dimensions_follow_font_metrics() {
    let rasterizer = maple_rasterizer();
    assert_eq!(
      rasterizer.dimensions(3, 5, RecordingPixelScale::Half),
      (24, 90)
    );
    assert_eq!(
      rasterizer.dimensions(3, 5, RecordingPixelScale::Original),
      (46, 180)
    );
    assert_eq!(
      rasterizer.dimensions(3, 5, RecordingPixelScale::Double),
      (90, 360)
    );
  }

  fn maple_rasterizer() -> TerminalFrameRasterizer {
    bundled_rasterizer(&["assets/fonts/mmo.ttf".to_string()])
  }

  #[test]
  fn system_fallback_searches_all_faces_before_returning_notdef() {
    let fonts = FontSet::load(&[], &test_deployment_root()).unwrap();
    assert!(
      fonts
        .fonts
        .iter()
        .skip(1)
        .all(|font| font.raster.get().is_none()),
      "system fallback faces should only rasterize on demand"
    );
    for sample in [
      "한", "글", "ไ", "ท", "ย", "မြ", "ሀ", "ꦗ", "ߒ", "𓀀", "𐀀", "𐎀", "ᚠ", "Ⰰ",
    ] {
      let characters = sample
        .chars()
        .filter(|c| !is_shaping_ignorable(*c))
        .collect::<Vec<_>>();
      let available = fonts.fonts.iter().any(|font| {
        font.coverage(&fonts.database, &characters) == characters.len()
          && font.raster(&fonts.database).is_some()
      });
      let index = fonts.font_index_for_grapheme(sample).unwrap();
      if available {
        assert_eq!(
          fonts.fonts[index].coverage(&fonts.database, &characters),
          characters.len(),
          "missed installed fallback for {sample}"
        );
        assert!(
          fonts
            .shape_text(index, sample, ShapeDirection::LeftToRight, 24.0)
            .unwrap()
            .iter()
            .all(|glyph| glyph.glyph_id != 0),
          "fallback shapes .notdef for {sample}"
        );
      } else {
        eprintln!("No installed face covers {sample:?}");
      }
      assert_eq!(fonts.font_index_for_grapheme(sample), Some(index));
    }
    assert_eq!(fonts.font_index_for_grapheme("\u{10ffff}"), Some(0));
  }

  #[test]
  fn clusters_keep_marks_and_ligatures_without_long_row_drift() {
    let rasterizer = maple_rasterizer();
    let mut frame = ComposedFrame::new(160, 1);
    write_preview_line(&mut frame, 0, 0, &"a\u{301}->中".repeat(30));
    let rect = ScreenshotService::whole_frame_rect(&frame).unwrap();
    let spans = shape_row(&frame, rect, 0, &rasterizer.fonts);
    let mut column = 0;
    for span in spans {
      let glyphs = rasterizer
        .fonts
        .shape_text(span.font_index.unwrap(), &span.text, span.direction, 24.0)
        .unwrap();
      let positions = cluster_positions(&glyphs, &span, rasterizer.metrics, column);
      assert_eq!(positions.len(), glyphs.len());
      for (glyph, position) in glyphs.iter().zip(&positions) {
        assert!(*position >= rasterizer.metrics.cell_x(column) as f32);
        assert!(glyph.cluster < span.text.len() as u32);
      }
      column += span.cell_width;
    }
    assert_eq!(column, 160);
    assert_eq!(rasterizer.metrics.cell_x(column), 2400);
    // Unequal natural glyph advances must retain per-cluster terminal positioning.

    let mut frame = ComposedFrame::new(3, 1);
    write_preview_line(&mut frame, 0, 0, "abc");
    let span = shape_row(
      &frame,
      ScreenshotService::whole_frame_rect(&frame).unwrap(),
      0,
      &rasterizer.fonts,
    )
    .remove(0);
    let glyphs = [5.0, 25.0, 10.0]
      .into_iter()
      .enumerate()
      .map(|(cluster, x_advance)| ShapedGlyph {
        glyph_id: 1,
        cluster: cluster as u32,
        x_advance,
        x_offset: 0.0,
        y_offset: 0.0,
      })
      .collect::<Vec<_>>();
    assert_eq!(
      cluster_positions(&glyphs, &span, rasterizer.metrics, 0),
      [5.0, 15.0, 32.5]
    );
  }

  #[test]
  fn cropped_wide_continuation_does_not_shift_following_cells() {
    let rasterizer = maple_rasterizer();
    let mut frame = ComposedFrame::new(4, 1);
    write_preview_line(&mut frame, 0, 0, "中AB");
    let spans = shape_row(
      &frame,
      ScreenshotRect {
        x: 1,
        y: 0,
        width: 3,
        height: 1,
      },
      0,
      &rasterizer.fonts,
    );
    assert_eq!(
      spans
        .iter()
        .map(|span| span.text.as_str())
        .collect::<String>(),
      " AB"
    );
    assert_eq!(spans.iter().map(|span| span.cell_width).sum::<u32>(), 3);
  }

  #[test]
  fn export_colors_reset_brighten_and_preserve_truecolor() {
    let mut style = TextStyle {
      foreground: Some(TextColor::Transparent),
      ..TextStyle::default()
    };
    assert_eq!(resolved_colors(&style), ((211, 215, 207), (0, 0, 0)));
    style.foreground = Some(TextColor::Terminal(TerminalColor::Red));
    style.bold = true;
    assert_eq!(resolved_colors(&style).0, (239, 41, 41));
    style.foreground = Some(TextColor::Rgb {
      r: 10,
      g: 20,
      b: 30,
    });
    assert_eq!(resolved_colors(&style).0, (10, 20, 30));
    style.dim = true;
    style.reverse = true;
    assert_eq!(resolved_colors(&style), ((0, 0, 0), (5, 10, 15)));
  }

  #[test]
  fn actual_frame_geometry_and_png_round_trip_share_pixels() {
    let rasterizer = maple_rasterizer();
    let mut frame = ComposedFrame::new(2, 1);
    frame.set(
      0,
      0,
      ComposedCell::Text(CanvasCell::styled(
        "█",
        TextStyle {
          foreground: Some(TextColor::Rgb { r: 7, g: 19, b: 31 }),
          ..TextStyle::default()
        },
      )),
    );
    frame.set(1, 0, ComposedCell::Text(CanvasCell::new("▐")));
    let image = rasterizer
      .render(
        &frame,
        ScreenshotService::whole_frame_rect(&frame).unwrap(),
        RecordingPixelScale::Original,
        |_, _| true,
      )
      .unwrap();
    for y in 0..36 {
      for x in 0..15 {
        assert_eq!(image.get_pixel(x, y).0, [7, 19, 31, 255]);
      }
    }
    // For odd cell widths, split the right half at floor(width / 2) so the geometric fill stays
    // contiguous.

    assert_eq!(image.get_pixel(21, 10).0, [0, 0, 0, 255]);
    assert_eq!(image.get_pixel(22, 10).0, [211, 215, 207, 255]);
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    assert_eq!(
      image::load_from_memory(png.get_ref()).unwrap().to_rgba8(),
      image
    );
  }

  #[test]
  fn rendering_rejects_empty_oversized_and_cancelled_work() {
    let rasterizer = maple_rasterizer();
    let frame = ComposedFrame::new(2, 2);
    for (width, height) in [(0, 1), (u16::MAX, u16::MAX)] {
      assert!(
        rasterizer
          .render(
            &frame,
            ScreenshotRect {
              x: 0,
              y: 0,
              width,
              height
            },
            RecordingPixelScale::Double,
            |_, _| true
          )
          .is_err()
      );
    }
    let mut rows = Vec::new();
    let result = rasterizer.render(
      &frame,
      ScreenshotService::whole_frame_rect(&frame).unwrap(),
      RecordingPixelScale::Original,
      |row, _| {
        rows.push(row);
        row == 0
      },
    );
    assert!(result.unwrap_err().contains("cancelled"));
    assert_eq!(rows, [0, 1]);
  }

  #[test]
  fn styles_and_repeated_frames_keep_pixels_and_glyph_cache_stable() {
    let rasterizer = maple_rasterizer();
    let mut frame = ComposedFrame::new(3, 1);
    let rect = ScreenshotService::whole_frame_rect(&frame).unwrap();
    frame.set(0, 0, ComposedCell::Text(CanvasCell::new("M")));
    let plain = rasterizer
      .render(&frame, rect, RecordingPixelScale::Original, |_, _| true)
      .unwrap();
    for style in [
      TextStyle {
        italic: true,
        ..TextStyle::default()
      },
      TextStyle {
        strike: true,
        ..TextStyle::default()
      },
      TextStyle {
        dim: true,
        ..TextStyle::default()
      },
    ] {
      frame.set(0, 0, ComposedCell::Text(CanvasCell::styled("M", style)));
      assert_ne!(
        rasterizer
          .render(&frame, rect, RecordingPixelScale::Original, |_, _| true)
          .unwrap(),
        plain
      );
    }
    frame.set(
      0,
      0,
      ComposedCell::Text(CanvasCell::styled(
        "M",
        TextStyle {
          hidden: true,
          underline: true,
          strike: true,
          ..TextStyle::default()
        },
      )),
    );
    assert!(
      rasterizer
        .render(&frame, rect, RecordingPixelScale::Original, |_, _| true)
        .unwrap()
        .pixels()
        .all(|pixel| pixel.0 == [0, 0, 0, 255])
    );
    frame.set(
      0,
      0,
      ComposedCell::Text(CanvasCell::styled(
        "M",
        TextStyle {
          blink: true,
          ..TextStyle::default()
        },
      )),
    );
    let entries = rasterizer
      .fonts
      .glyph_cache
      .lock()
      .unwrap_or_else(|e| e.into_inner())
      .len();
    for _ in 0..120 {
      assert_eq!(
        rasterizer
          .render(&frame, rect, RecordingPixelScale::Original, |_, _| true)
          .unwrap(),
        plain
      );
    }
    assert_eq!(
      rasterizer
        .fonts
        .glyph_cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .len(),
      entries
    );
  }

  #[test]
  fn screenshot_job_saves_pixels_and_reports_bad_output_without_partial_files() {
    let nonce = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .unwrap()
      .as_nanos();
    let directory = std::env::temp_dir().join(format!("tg-png-{}-{nonce}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let mut frame = ComposedFrame::new(2, 1);
    frame.set(
      0,
      0,
      ComposedCell::Text(CanvasCell::styled(
        "█",
        TextStyle {
          foreground: Some(TextColor::Rgb {
            r: 11,
            g: 22,
            b: 33,
          }),
          ..TextStyle::default()
        },
      )),
    );
    let mut task = ScreenshotTask {
      selection: ScreenshotService::whole_frame_rect(&frame).unwrap(),
      frame,
      png_path: directory.join("frame.png"),
      fonts: Vec::new(),
      deployment_root: test_deployment_root(),
    };
    let (tx, rx) = crossbeam_channel::unbounded::<ScreenshotAsyncEvent>();
    run_screenshot_task(
      TaskId(1),
      task.clone(),
      &tx,
      &TaskCancellation::new(TaskId(1)),
    )
    .unwrap();
    let image = image::open(&task.png_path).unwrap().to_rgba8();
    assert_eq!(image.dimensions(), (30, 36));
    assert_eq!(image.get_pixel(0, 0).0, [11, 22, 33, 255]);
    assert!(
      rx.try_iter()
        .any(|event| matches!(event, ScreenshotAsyncEvent::Saved { .. }))
    );
    let blocker = directory.join("blocked");
    fs::write(&blocker, "keep").unwrap();
    task.png_path = blocker.join("frame.png");
    assert!(
      run_screenshot_task(
        TaskId(2),
        task.clone(),
        &tx,
        &TaskCancellation::new(TaskId(2))
      )
      .is_err()
    );
    assert!(
      rx.try_iter()
        .any(|event| matches!(event, ScreenshotAsyncEvent::Failed { .. }))
    );
    assert_eq!(fs::read_to_string(blocker).unwrap(), "keep");
    let cancellation = TaskCancellation::new(TaskId(3));
    cancellation.cancel();
    task.png_path = directory.join("cancelled.png");
    assert!(run_screenshot_task(TaskId(3), task.clone(), &tx, &cancellation).is_err());
    assert!(!task.png_path.exists());
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 2);
    fs::remove_dir_all(directory).unwrap();
  }

  fn bundled_rasterizer(preferred: &[String]) -> TerminalFrameRasterizer {
    let deployment_root = test_deployment_root();
    let font_path = preferred
      .first()
      .map(PathBuf::from)
      .unwrap_or_else(|| bundled_font_path(&deployment_root));
    let mut loaded_fonts = Vec::new();
    load_font_file(
      &resolve_font_path(&font_path, &deployment_root),
      &mut loaded_fonts,
    )
    .unwrap();
    let fonts = FontSet {
      fonts: loaded_fonts,
      database: fontdb::Database::new(),
      selection_cache: std::sync::Mutex::new(HashMap::new()),
      glyph_cache: std::sync::Mutex::new(std::collections::HashMap::new()),
    };
    let metrics = RasterMetrics::for_font(fonts.primary_font().unwrap()).unwrap();
    TerminalFrameRasterizer {
      fonts: fonts.into(),
      metrics,
    }
  }

  fn test_deployment_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
  }

  #[test]
  fn screenshot_record_checks_the_shared_schema_version_on_read() {
    let root = std::env::temp_dir().join(format!(
      "tg_screenshot_manifest_{}_{}",
      std::process::id(),
      timestamp()
    ));
    let storage = StorageService::from_root_for_test(root.clone());
    let mut log = LogService::new();
    let mut frame = ComposedFrame::new(1, 1);
    frame.set(0, 0, ComposedCell::Text(CanvasCell::new("x")));
    let path = ScreenshotService::new()
      .write_json(
        &storage,
        &frame,
        ScreenshotRect {
          x: 0,
          y: 0,
          width: 1,
          height: 1,
        },
        None,
        &mut log,
      )
      .unwrap();

    let mut document = ScreenshotService::read_json(&path).unwrap();
    assert_eq!(document["schema_version"], MEDIA_MANIFEST_VERSION);
    assert_eq!(document["plain_text"], "x");

    document["schema_version"] = json!(MEDIA_MANIFEST_VERSION + 1);
    fs::write(&path, serde_json::to_vec(&document).unwrap()).unwrap();
    assert!(ScreenshotService::read_json(&path).is_none());
    document.as_object_mut().unwrap().remove("schema_version");
    fs::write(&path, serde_json::to_vec(&document).unwrap()).unwrap();
    assert!(ScreenshotService::read_json(&path).is_none());
    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn real_screenshot_round_trip_covers_crop_text_transparency_styles_and_bad_formats() {
    let root = std::env::temp_dir().join(format!(
      "tg-screenshot-round-trip-{}-{}",
      std::process::id(),
      timestamp()
    ));
    let mut log = LogService::new();
    let storage = StorageService::new(root.clone(), &mut log).expect("isolated deployment root");
    let font_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
      .join("../../../assets/fonts/mmo.ttf")
      .canonicalize()
      .expect("bundled reference font");
    let font_argument = font_path.to_string_lossy().into_owned();

    let a_style = TextStyle {
      foreground: Some(TextColor::Terminal(TerminalColor::Red)),
      bold: true,
      underline: true,
      ..TextStyle::default()
    };
    let wide_style = TextStyle {
      foreground: Some(TextColor::ForceRgb {
        r: 12,
        g: 200,
        b: 90,
      }),
      background: Some(TextColor::Transparent),
      bold: true,
      ..TextStyle::default()
    };
    let b_style = TextStyle {
      foreground: Some(TextColor::Rgb {
        r: 10,
        g: 20,
        b: 30,
      }),
      background: Some(TextColor::Rgb {
        r: 40,
        g: 50,
        b: 60,
      }),
      italic: true,
      strike: true,
      dim: true,
      ..TextStyle::default()
    };
    let edge_style = TextStyle {
      foreground: Some(TextColor::Terminal(TerminalColor::Cyan)),
      background: Some(TextColor::Rgb { r: 5, g: 6, b: 7 }),
      ..TextStyle::default()
    };

    let mut frame = ComposedFrame::new(8, 3);
    frame.set(0, 1, ComposedCell::Text(CanvasCell::new("Z")));
    frame.set(1, 1, ComposedCell::Text(CanvasCell::new("Q")));
    frame.set(2, 1, ComposedCell::Text(CanvasCell::styled("A", a_style)));
    frame.set(3, 1, ComposedCell::Text(CanvasCell::new(" ")));
    frame.set(
      4,
      1,
      ComposedCell::Text(CanvasCell::styled("中", wide_style)),
    );
    frame.set(5, 1, ComposedCell::Text(CanvasCell::continuation()));
    frame.set(6, 1, ComposedCell::Text(CanvasCell::styled("B", b_style)));
    frame.set(
      7,
      1,
      ComposedCell::Text(CanvasCell::styled("文", edge_style)),
    );
    for x in 0..2 {
      frame.set(x, 2, ComposedCell::Text(CanvasCell::new("Y")));
    }
    frame.set(
      2,
      2,
      ComposedCell::Text(CanvasCell::styled(
        "█",
        TextStyle {
          foreground: Some(TextColor::Transparent),
          background: Some(TextColor::Rgb { r: 1, g: 2, b: 3 }),
          ..TextStyle::default()
        },
      )),
    );
    frame.set(
      3,
      2,
      ComposedCell::Text(CanvasCell::styled(
        "█",
        TextStyle {
          foreground: Some(TextColor::Rgb {
            r: 200,
            g: 100,
            b: 50,
          }),
          background: Some(TextColor::Rgb { r: 9, g: 8, b: 7 }),
          hidden: true,
          underline: true,
          strike: true,
          ..TextStyle::default()
        },
      )),
    );
    frame.set(
      4,
      2,
      ComposedCell::Text(CanvasCell::styled(
        "█",
        TextStyle {
          foreground: Some(TextColor::Terminal(TerminalColor::Red)),
          background: Some(TextColor::Terminal(TerminalColor::Blue)),
          reverse: true,
          ..TextStyle::default()
        },
      )),
    );
    frame.set(
      5,
      2,
      ComposedCell::Text(CanvasCell::styled(
        " ",
        TextStyle {
          foreground: Some(TextColor::Transparent),
          background: Some(TextColor::Rgb {
            r: 12,
            g: 34,
            b: 56,
          }),
          ..TextStyle::default()
        },
      )),
    );
    frame.set(6, 2, ComposedCell::Empty);
    frame.set(
      7,
      2,
      ComposedCell::Text(CanvasCell::styled(
        "█",
        TextStyle {
          foreground: Some(TextColor::Terminal(TerminalColor::Blue)),
          bold: true,
          blink: true,
          ..TextStyle::default()
        },
      )),
    );

    let selection = ScreenshotRect {
      x: 2,
      y: 1,
      width: 6,
      height: 2,
    };
    assert_eq!(
      ScreenshotService::normalize_selection(&frame, selection),
      Some(selection)
    );
    assert_eq!(
      ScreenshotService::plain_text(&frame, selection),
      "A 中B文\n███  █"
    );

    let png_path = storage.screenshot_dir_path().join("round-trip.png");
    let json_path = ScreenshotService::new()
      .write_json(&storage, &frame, selection, Some(&png_path), &mut log)
      .expect("write screenshot record");
    assert!(json_path.starts_with(storage.screenshot_cache_dir_path()));

    let document = ScreenshotService::read_json(&json_path).expect("read screenshot record");
    assert_eq!(document["selection"], json!(selection));
    assert_eq!(document["frame"], json!({"width": 8, "height": 3}));
    assert_eq!(document["plain_text"], "A 中B文\n███  █");
    assert_eq!(document["png_path"], png_path.to_string_lossy().as_ref());
    let timestamp = document["timestamp"]
      .as_str()
      .expect("screenshot timestamp");
    assert!(!timestamp.is_empty());
    assert_eq!(
      json_path.file_name().unwrap().to_string_lossy(),
      format!("{timestamp}.json")
    );

    let rows = document["rich_text"].as_array().expect("rich text rows");
    assert_eq!(rows.len(), 2);
    let row0 = rows[0].as_array().expect("first rich text row");
    assert_eq!(
      row0
        .iter()
        .map(|cell| cell["x"].as_u64().unwrap())
        .collect::<Vec<_>>(),
      vec![0, 1, 2, 4, 5]
    );
    assert_eq!(
      row0
        .iter()
        .map(|cell| cell["text"].as_str().unwrap())
        .collect::<Vec<_>>(),
      vec!["A", " ", "中", "B", "文"]
    );
    assert_eq!(row0[0]["style"]["fg"], "red");
    assert!(row0[0]["style"]["bg"].is_null());
    assert_eq!(row0[0]["style"]["bold"], true);
    assert_eq!(row0[0]["style"]["underline"], true);
    assert_eq!(row0[2]["style"]["fg"], "#0CC85A");
    assert_eq!(row0[2]["style"]["bg"], "transparent");
    assert_eq!(row0[3]["style"]["fg"], "#0A141E");
    assert_eq!(row0[3]["style"]["bg"], "#28323C");
    assert_eq!(row0[3]["style"]["italic"], true);
    assert_eq!(row0[3]["style"]["strike"], true);
    assert_eq!(row0[3]["style"]["dim"], true);
    assert_eq!(row0[4]["style"]["fg"], "cyan");
    assert_eq!(row0[4]["style"]["bg"], "#050607");

    let row1 = rows[1].as_array().expect("second rich text row");
    assert_eq!(
      row1
        .iter()
        .map(|cell| cell["x"].as_u64().unwrap())
        .collect::<Vec<_>>(),
      vec![0, 1, 2, 3, 5]
    );
    assert_eq!(
      row1
        .iter()
        .map(|cell| cell["text"].as_str().unwrap())
        .collect::<Vec<_>>(),
      vec!["█", "█", "█", " ", "█"]
    );
    assert_eq!(row1[0]["style"]["fg"], "transparent");
    assert_eq!(row1[0]["style"]["bg"], "#010203");
    assert_eq!(row1[1]["style"]["fg"], "#C86432");
    assert_eq!(row1[1]["style"]["bg"], "#090807");
    assert_eq!(row1[1]["style"]["hidden"], true);
    assert_eq!(row1[1]["style"]["underline"], true);
    assert_eq!(row1[1]["style"]["strike"], true);
    assert_eq!(row1[2]["style"]["fg"], "red");
    assert_eq!(row1[2]["style"]["bg"], "blue");
    assert_eq!(row1[2]["style"]["reverse"], true);
    assert_eq!(row1[3]["style"]["fg"], "transparent");
    assert_eq!(row1[3]["style"]["bg"], "#0C2238");
    assert_eq!(row1[4]["style"]["fg"], "blue");
    assert!(row1[4]["style"]["bg"].is_null());
    assert_eq!(row1[4]["style"]["bold"], true);
    assert_eq!(row1[4]["style"]["blink"], true);

    let renderer = TerminalFrameRasterizer::load(std::slice::from_ref(&font_argument), &root)
      .expect("isolated rasterizer");
    let expected = renderer
      .render(&frame, selection, RecordingPixelScale::Original, |_, _| {
        true
      })
      .expect("render cropped selection");
    assert_eq!(expected.dimensions(), (90, 72));
    let full = renderer
      .render(
        &frame,
        ScreenshotService::whole_frame_rect(&frame).unwrap(),
        RecordingPixelScale::Original,
        |_, _| true,
      )
      .expect("render whole frame");
    assert_eq!(full.dimensions(), (120, 108));
    let origin_x = renderer.metrics.cell_x(u32::from(selection.x));
    let origin_y = u32::from(selection.y) * renderer.metrics.cell_height;
    let cropped = image::imageops::crop_imm(&full, origin_x, origin_y, 90, 72).to_image();
    assert_eq!(expected, cropped);

    let pixel = |x: u32, y: u32| expected.get_pixel(x, y).0;
    assert!(
      expected.pixels().all(|pixel| pixel.0[3] == 255),
      "transparent and default styles keep the PNG opaque"
    );
    for x in 0..15 {
      assert_eq!(pixel(x, 32), [239, 41, 41, 255], "bold red underline");
    }
    for y in 36..72 {
      for x in 0..15 {
        assert_eq!(pixel(x, y), [211, 215, 207, 255], "transparent fg block");
      }
      for x in 15..30 {
        assert_eq!(pixel(x, y), [9, 8, 7, 255], "hidden block keeps background");
      }
      for x in 30..45 {
        assert_eq!(pixel(x, y), [52, 101, 164, 255], "reverse block");
      }
      for x in 45..60 {
        assert_eq!(pixel(x, y), [12, 34, 56, 255], "styled space background");
      }
      for x in 60..75 {
        assert_eq!(pixel(x, y), [0, 0, 0, 255], "empty cell stays black");
      }
      for x in 75..90 {
        assert_eq!(pixel(x, y), [114, 159, 207, 255], "bold blink block");
      }
    }
    assert!(
      (75..90).any(|x| (0..36).any(|y| pixel(x, y)[1] > 100)),
      "right-edge wide glyph ink stays inside the final cropped column"
    );

    let (event_tx, event_rx) = crossbeam_channel::unbounded::<ScreenshotAsyncEvent>();
    run_screenshot_task(
      TaskId(42),
      ScreenshotTask {
        frame: frame.clone(),
        selection,
        png_path: png_path.clone(),
        fonts: vec![font_argument],
        deployment_root: root.clone(),
      },
      &event_tx,
      &TaskCancellation::new(TaskId(42)),
    )
    .expect("write real screenshot PNG");
    let events = event_rx.try_iter().collect::<Vec<_>>();
    assert!(events.iter().any(|event| matches!(
      event,
      ScreenshotAsyncEvent::Saved { task_id, png_path: saved }
        if *task_id == TaskId(42) && saved == &png_path
    )));
    assert!(
      !events
        .iter()
        .any(|event| matches!(event, ScreenshotAsyncEvent::Failed { .. }))
    );
    let decoded = image::open(&png_path)
      .expect("decode written PNG")
      .to_rgba8();
    assert_eq!(decoded, expected);

    let valid = serde_json::to_vec(&document).unwrap();
    let bad_dir = root.join("bad");
    fs::create_dir_all(&bad_dir).unwrap();
    assert!(ScreenshotService::read_json(&bad_dir.join("missing.json")).is_none());
    let must_reject = |name: &str, bytes: &[u8]| {
      let path = bad_dir.join(name);
      fs::write(&path, bytes).unwrap();
      assert!(
        ScreenshotService::read_json(&path).is_none(),
        "bad format must be rejected: {name}"
      );
    };
    must_reject("garbage.json", b"not a screenshot record");
    must_reject("truncated.json", &valid[..valid.len() - 5]);
    assert_rejected_after_mutation(&bad_dir, "wrong-version.json", &document, |value| {
      value["schema_version"] = json!(MEDIA_MANIFEST_VERSION + 1);
    });
    assert_rejected_after_mutation(&bad_dir, "missing-version.json", &document, |value| {
      value.as_object_mut().unwrap().remove("schema_version");
    });
    assert_rejected_after_mutation(&bad_dir, "string-version.json", &document, |value| {
      value["schema_version"] = json!("2");
    });
    assert_rejected_after_mutation(
      &bad_dir,
      "missing-selection-width.json",
      &document,
      |value| {
        value["selection"].as_object_mut().unwrap().remove("width");
      },
    );
    assert_rejected_after_mutation(
      &bad_dir,
      "missing-selection-height.json",
      &document,
      |value| {
        value["selection"].as_object_mut().unwrap().remove("height");
      },
    );
    assert_rejected_after_mutation(&bad_dir, "zero-selection.json", &document, |value| {
      value["selection"]["width"] = json!(0);
    });
    assert_rejected_after_mutation(&bad_dir, "oversized-selection.json", &document, |value| {
      value["selection"]["width"] = json!(1025);
      value["selection"]["height"] = json!(1024);
    });
    assert_rejected_after_mutation(&bad_dir, "overflow-selection.json", &document, |value| {
      value["selection"]["width"] = json!(u64::MAX);
      value["selection"]["height"] = json!(2);
    });
    assert_rejected_after_mutation(&bad_dir, "non-object-selection.json", &document, |value| {
      value["selection"] = json!("bad");
    });
    let oversized = bad_dir.join("oversized.json");
    let oversized_file = fs::File::create(&oversized).unwrap();
    oversized_file.set_len((32 << 20) + 1).unwrap();
    assert!(ScreenshotService::read_json(&oversized).is_none());
    assert!(ScreenshotService::read_json(&json_path).is_some());
    fs::remove_dir_all(root).unwrap();
  }

  fn assert_rejected_after_mutation(
    directory: &Path,
    name: &str,
    document: &serde_json::Value,
    mutate: impl FnOnce(&mut serde_json::Value),
  ) {
    let mut value = document.clone();
    mutate(&mut value);
    let path = directory.join(name);
    fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
    assert!(
      ScreenshotService::read_json(&path).is_none(),
      "bad format must be rejected: {name}"
    );
  }
}
