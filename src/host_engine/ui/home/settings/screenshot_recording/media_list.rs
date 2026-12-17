//! Media list page state, user commands, and terminal-cell presentation.

use std::{
  fs, io,
  marker::PhantomData,
  path::{Path, PathBuf},
  sync::{
    Arc,
    mpsc::{self, Receiver, TryRecvError},
  },
  time::{Duration, SystemTime},
};

use crate::host_engine::app::AsyncRuntime;
use serde_json::Value;
use tg_core_unicode::{display_width, grapheme_columns};
use tg_service_recording::{PlaybackReadError, read_recording_playback};
use tg_service_rich_text::TextMode;
use unicode_width::UnicodeWidthStr;

use crate::host_engine::services::{
  ActionMapEntry, AudioId, AudioService, AudioSource, AudioState, BorderStyle, CanvasCell,
  CanvasService, ComposedCell, ComposedFrame, DrawTextParams, HitAreaEvent, HitAreaId,
  HitAreaOptions, HitAreaService, I18nService, KeyState, LayoutService, LogService, LogSource,
  MouseButton, Overflow, ProgressBarFillOrigin, ProgressBarId, ProgressBarOptions,
  ProgressBarSegmentStyle, ProgressBarService, RecordingPlayback, Rect, RenderService,
  RichTextParams, RichTextService, RuntimeObjectPool, RuntimeObjectPoolOwner, ScreenshotRect,
  ScreenshotService, ScrollBoxId, ScrollBoxOptions, ScrollBoxService, ScrollbarLayout,
  ScrollbarPolicy, ScrollbarVisibility, Size, StorageService, TerminalColor, TextColor,
  TextInputEvent, TextInputId, TextInputMode, TextInputOptions, TextInputRenderParams,
  TextInputService, TextStyle, UiEvent, UiObjectPool, UiObjectPoolOwner,
  load_recording_playback_metadata,
};

const HINT_COLOR: TextColor = TextColor::Rgb {
  r: 85,
  g: 87,
  b: 83,
};

const ACTIVE_BORDER: TextColor = TextColor::Rgb {
  r: 95,
  g: 215,
  b: 105,
};

const PLAYBACK_SEEK_US: u64 = 5_000_000;

const PLAYBACK_GREEN: TextColor = TextColor::Rgb {
  r: 95,
  g: 215,
  b: 105,
};

const PLAYBACK_YELLOW: TextColor = TextColor::Rgb {
  r: 238,
  g: 205,
  b: 90,
};

const PLAYBACK_GRAY: TextColor = TextColor::Rgb {
  r: 85,
  g: 87,
  b: 83,
};

fn playback_progress_options() -> ProgressBarOptions {
  let segment = |color| ProgressBarSegmentStyle {
    ch: '─',
    style: TextStyle {
      foreground: Some(color),
      background: Some(TextColor::Transparent),
      ..Default::default()
    },
  };
  ProgressBarOptions {
    completed: segment(PLAYBACK_GREEN),
    preview: segment(PLAYBACK_GREEN),
    remaining: segment(PLAYBACK_GRAY),
    origin: ProgressBarFillOrigin::Left,
  }
}

fn playback_time_text(time_us: u64) -> String {
  let seconds = time_us / 1_000_000;
  format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// An application request produced by media list interactions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MediaListCommand {
  /// A request to back.
  Back,
  /// A request to focus search.
  FocusSearch,
  /// A request to blur search.
  BlurSearch,
  /// A request to select list.
  SelectList(i32),
  /// The scroll list setting for media list command.
  ScrollList(i32),
  /// The scroll info setting for media list command.
  ScrollInfo {
    /// The dx.
    dx: i32,
    /// The dy.
    dy: i32,
  },
  /// The begin rename setting for media list command.
  BeginRename,
  /// A request to cancel rename.
  CancelRename,
  /// The commit rename setting for media list command.
  CommitRename {
    /// The old name.
    old_name: String,
    /// The new name.
    new_name: String,
  },
  /// A request to copy screenshot.
  CopyScreenshot {
    /// The composed terminal-cell frame.
    frame: ComposedFrame,
    /// The rectangular region in terminal cells.
    rect: ScreenshotRect,
    /// The rich.
    rich: bool,
  },
  /// A request to save screenshot.
  SaveScreenshot {
    /// The filesystem path for source.
    source_path: PathBuf,
    /// The composed terminal-cell frame.
    frame: ComposedFrame,
    /// The rectangular region in terminal cells.
    rect: ScreenshotRect,
    /// The copy.
    copy: bool,
  },
  /// A request to export recording.
  ExportRecording {
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
  },
  /// The request delete setting for media list command.
  RequestDelete {
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
  },
  /// A request to confirm delete.
  ConfirmDelete {
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
  },
}

fn display_timestamp(timestamp: &str) -> String {
  let bytes = timestamp.as_bytes();
  if bytes.len() >= 15 && bytes.get(8) == Some(&b'_') {
    return format!(
      "{}.{}.{} {}:{}:{}",
      &timestamp[0..4],
      &timestamp[4..6],
      &timestamp[6..8],
      &timestamp[9..11],
      &timestamp[11..13],
      &timestamp[13..15]
    );
  }
  if bytes.len() >= 19
    && bytes.get(4) == Some(&b'-')
    && bytes.get(7) == Some(&b'-')
    && bytes.get(10) == Some(&b'T')
  {
    return format!(
      "{}.{}.{} {}:{}:{}",
      &timestamp[0..4],
      &timestamp[5..7],
      &timestamp[8..10],
      &timestamp[11..13],
      &timestamp[14..16],
      &timestamp[17..19]
    );
  }
  timestamp.to_string()
}

fn screenshot_size_text(width: u16, height: u16) -> String {
  format!("w-{width} x h-{height}")
}

fn frame_rate_text(frame_rate: Option<u16>) -> String {
  frame_rate
    .map(|value| format!("FPS {value}"))
    .unwrap_or_else(|| "FPS --".to_string())
}

fn truncate_text(text: &str, width: u16) -> String {
  let width = width as usize;
  if text.width() <= width {
    return text.to_string();
  }
  if width <= 3 {
    return ".".repeat(width);
  }
  let mut output = String::new();
  let mut used = 0;
  for (grapheme, columns) in grapheme_columns(text) {
    if used + columns > width - 3 {
      break;
    }
    output.push_str(grapheme);
    used += columns;
  }
  output.push_str("...");
  output
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActivePanel {
  List,
  Info,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SortField {
  Name,
  Time,
  Duration,
}

#[derive(Clone, Debug)]
struct MediaEntry {
  name: String,
  path: PathBuf,
  modified: SystemTime,
  version: (u64, Option<SystemTime>),
  duration_us: u64,
  info: Option<MediaInfo>,
  preview: Option<ScreenshotPreview>,
  recording: Option<Arc<RecordingPlayback>>,
  valid: Option<bool>,
}

type MediaSignature = (u64, Option<SystemTime>, SystemTime);

/// Services required to advance media scans and playback.
pub(crate) struct MediaListUpdateContext<'a> {
  pub(crate) scroll_box: &'a ScrollBoxService,
  pub(crate) layout: &'a LayoutService,
  pub(crate) audio: &'a mut AudioService,
  pub(crate) storage: &'a StorageService,
  pub(crate) runtime: &'a AsyncRuntime,
  pub(crate) log: &'a mut LogService,
}

enum MediaLoadResult {
  Header {
    path: PathBuf,
    signature: MediaSignature,
    duration_us: u64,
    info: MediaInfo,
  },
  Complete {
    path: PathBuf,
    signature: MediaSignature,
    duration_us: u64,
    info: Option<MediaInfo>,
    preview: Option<ScreenshotPreview>,
    recording: Option<Arc<RecordingPlayback>>,
    recording_error: Option<PlaybackReadError>,
    valid: bool,
  },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MediaInfo {
  width: u16,
  height: u16,
  timestamp: String,
  frame_rate: Option<u16>,
}

struct RecordingPlayer {
  path: PathBuf,
  recording: Arc<RecordingPlayback>,
  frame: ComposedFrame,
  elapsed_us: u64,
  next_event: usize,
  playing: bool,
  volume: f32,
  audio_id: Option<AudioId>,
  audio_playing: bool,
  audio_seek_pending: bool,
  audio_volume_pending: bool,
}

impl RecordingPlayer {
  fn new(path: PathBuf, recording: Arc<RecordingPlayback>) -> Self {
    let frame = recording.initial_frame();
    Self {
      path,
      recording,
      frame,
      elapsed_us: 0,
      next_event: 0,
      playing: false,
      volume: 1.0,
      audio_id: None,
      audio_playing: false,
      audio_seek_pending: false,
      audio_volume_pending: false,
    }
  }

  fn update(&mut self, dt: Duration) {
    if !self.playing {
      return;
    }
    let delta_us = dt.as_micros().min(u64::MAX as u128) as u64;
    let target = self.elapsed_us.saturating_add(delta_us);
    self.seek_to(target);
  }

  fn seek_by(&mut self, delta_us: i64) {
    let target = if delta_us < 0 {
      self.elapsed_us.saturating_sub(delta_us.unsigned_abs())
    } else {
      self.elapsed_us.saturating_add(delta_us as u64)
    };
    self.seek_to(target);
    self.audio_seek_pending = true;
  }

  fn seek_to(&mut self, target_us: u64) {
    let duration_us = self.recording.metadata().duration_us;
    let target_us = target_us.min(duration_us);
    if target_us < self.elapsed_us {
      self.frame = self.recording.initial_frame();
      self.next_event = 0;
    }
    self
      .recording
      .apply_until(&mut self.frame, &mut self.next_event, target_us);
    self.elapsed_us = target_us;
    if self.elapsed_us >= duration_us {
      self.playing = false;
    }
  }

  fn reset(&mut self) {
    self.frame = self.recording.initial_frame();
    self.elapsed_us = 0;
    self.next_event = 0;
    self.playing = false;
    self.audio_seek_pending = true;
  }

  fn adjust_volume(&mut self, delta: f32) {
    self.volume = (self.volume + delta).clamp(0.0, 1.0);
    self.audio_volume_pending = true;
  }
}

fn media_signature(path: &Path) -> io::Result<MediaSignature> {
  let metadata = fs::symlink_metadata(path)?;
  if !metadata.file_type().is_file() {
    return Err(io::Error::other("media source is not a regular file"));
  }
  Ok((
    metadata.len(),
    metadata.created().ok(),
    metadata.modified()?,
  ))
}

fn media_entry_matches_signature(
  entry: &MediaEntry,
  path: &Path,
  signature: MediaSignature,
) -> bool {
  entry.path == path
    && entry.version == (signature.0, signature.1)
    && entry.modified == signature.2
    && media_signature(path).ok() == Some(signature)
}

/// Selected screenshot cells and metadata prepared for the media-list preview.
#[derive(Clone, Debug)]
pub(crate) struct ScreenshotPreview {
  width: u16,
  height: u16,
  timestamp: String,
  cells: Vec<PreviewCell>,
}

impl ScreenshotPreview {
  fn frame_and_rect(&self) -> (ComposedFrame, ScreenshotRect) {
    let mut frame = ComposedFrame::new(self.width, self.height);
    for cell in &self.cells {
      frame.set(
        cell.x,
        cell.y,
        ComposedCell::Text(CanvasCell::styled(cell.text.clone(), cell.style.clone())),
      );
    }
    // The screenshot format stores leading cells with local x coordinates.
    for cell in &self.cells {
      let end = usize::from(cell.x)
        .saturating_add(display_width(&cell.text))
        .min(usize::from(self.width));
      for column in (usize::from(cell.x) + 1)..end {
        let x = column as u16;
        if matches!(frame.get(x, cell.y), Some(ComposedCell::Empty)) {
          frame.set(x, cell.y, ComposedCell::Text(CanvasCell::continuation()));
        }
      }
    }
    (
      frame,
      ScreenshotRect {
        x: 0,
        y: 0,
        width: self.width,
        height: self.height,
      },
    )
  }
}

/// Read supported structured screenshot metadata and reconstruct its selected terminal cells.
pub(super) fn load_screenshot_preview(path: &Path) -> Option<ScreenshotPreview> {
  let document = ScreenshotService::read_json(path)?;
  let selection = document.get("selection")?;
  let width = json_u16(selection.get("width")?)?;
  let height = json_u16(selection.get("height")?)?;
  let timestamp = document.get("timestamp")?.as_str()?.to_string();
  let rows = document.get("rich_text")?.as_array()?;
  if rows.len() != usize::from(height) {
    return None;
  }
  let mut cells = Vec::new();
  for (row_index, row) in rows.iter().enumerate() {
    let y = u16::try_from(row_index).ok()?;
    let row = row.as_array()?;
    if row.len() > usize::from(width) {
      return None;
    }
    let mut next_x = 0usize;
    for value in row {
      let x = json_u16(value.get("x")?).filter(|x| *x < width)?;
      if usize::from(x) < next_x {
        return None;
      }
      let text = value.get("text")?.as_str()?;
      next_x = usize::from(x).saturating_add(display_width(text).max(1));
      cells.push(PreviewCell {
        x,
        y,
        text: text.to_string(),
        style: parse_style(value.get("style")?),
      });
    }
  }
  Some(ScreenshotPreview {
    width,
    height,
    timestamp,
    cells,
  })
}

fn json_u16(value: &Value) -> Option<u16> {
  u16::try_from(value.as_u64()?).ok()
}

fn recording_info(recording: &RecordingPlayback) -> MediaInfo {
  let metadata = recording.metadata();
  MediaInfo {
    width: metadata.max_width,
    height: metadata.max_height,
    timestamp: metadata.started_at.clone(),
    frame_rate: Some(metadata.frame_rate),
  }
}

fn parse_style(value: &Value) -> TextStyle {
  TextStyle {
    foreground: value
      .get("fg")
      .and_then(Value::as_str)
      .and_then(parse_color),
    background: value
      .get("bg")
      .and_then(Value::as_str)
      .and_then(parse_color),
    bold: value.get("bold").and_then(Value::as_bool).unwrap_or(false),
    italic: value
      .get("italic")
      .and_then(Value::as_bool)
      .unwrap_or(false),
    underline: value
      .get("underline")
      .and_then(Value::as_bool)
      .unwrap_or(false),
    strike: value
      .get("strike")
      .and_then(Value::as_bool)
      .unwrap_or(false),
    blink: value.get("blink").and_then(Value::as_bool).unwrap_or(false),
    hidden: value
      .get("hidden")
      .and_then(Value::as_bool)
      .unwrap_or(false),
    reverse: value
      .get("reverse")
      .and_then(Value::as_bool)
      .unwrap_or(false),
    dim: value.get("dim").and_then(Value::as_bool).unwrap_or(false),
  }
}

fn parse_color(value: &str) -> Option<TextColor> {
  if value == "transparent" {
    return Some(TextColor::Transparent);
  }
  if let Some(hex) = value.strip_prefix('#')
    && hex.len() == 6
  {
    return Some(TextColor::Rgb {
      r: u8::from_str_radix(&hex[0..2], 16).ok()?,
      g: u8::from_str_radix(&hex[2..4], 16).ok()?,
      b: u8::from_str_radix(&hex[4..6], 16).ok()?,
    });
  }
  let color = match value {
    "black" => TerminalColor::Black,
    "red" => TerminalColor::Red,
    "green" => TerminalColor::Green,
    "yellow" => TerminalColor::Yellow,
    "blue" => TerminalColor::Blue,
    "magenta" => TerminalColor::Magenta,
    "cyan" => TerminalColor::Cyan,
    "white" => TerminalColor::White,
    "brightblack" | "bright_black" => TerminalColor::BrightBlack,
    "brightred" | "bright_red" => TerminalColor::BrightRed,
    "brightgreen" | "bright_green" => TerminalColor::BrightGreen,
    "brightyellow" | "bright_yellow" => TerminalColor::BrightYellow,
    "brightblue" | "bright_blue" => TerminalColor::BrightBlue,
    "brightmagenta" | "bright_magenta" => TerminalColor::BrightMagenta,
    "brightcyan" | "bright_cyan" => TerminalColor::BrightCyan,
    "brightwhite" | "bright_white" => TerminalColor::BrightWhite,
    _ => return None,
  };
  Some(TextColor::Terminal(color))
}

#[derive(Clone, Debug)]
struct PreviewCell {
  x: u16,
  y: u16,
  text: String,
  style: TextStyle,
}

/// Failures reported by media rename operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaRenameError {
  /// The invalid failure condition.
  Invalid,
  /// The duplicate failure condition.
  Duplicate,
}

/// The media list notice representation used by this module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaListNotice {
  /// The rename error setting for media list notice.
  RenameError {
    /// The namespace.
    namespace: &'static str,
    /// The error.
    error: MediaRenameError,
  },
  /// The clear rename error setting for media list notice.
  ClearRenameError,
}

#[derive(Clone, Debug)]
struct MediaListLayout {
  left: Rect,
  right: Rect,
  search: Rect,
  sort_y: u16,
  list: Rect,
  hint_y: u16,
  hint_lines: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MediaInfoHeaderLayout {
  name_x: u16,
  name_width: u16,
  frame_rate_x: Option<u16>,
  size_x: u16,
  time_x: u16,
}

fn media_info_header_layout(
  panel: Rect,
  frame_rate_width: Option<u16>,
  size_width: u16,
  timestamp_width: u16,
) -> MediaInfoHeaderLayout {
  let name_x = panel.x.saturating_add(1);
  let time_x = panel
    .x
    .saturating_add(panel.width.saturating_sub(1 + timestamp_width));
  let size_x = time_x.saturating_sub(2 + size_width);
  let frame_rate_x = frame_rate_width.map(|width| size_x.saturating_sub(2 + width));
  let metadata_x = frame_rate_x.unwrap_or(size_x);
  let name_width = metadata_x.saturating_sub(name_x.saturating_add(2));
  MediaInfoHeaderLayout {
    name_x,
    name_width,
    frame_rate_x,
    size_x,
    time_x,
  }
}

/// The contract for accessing or implementing media list spec.
pub trait MediaListSpec: Send + Sync + 'static {
  const NS: &'static str;
  const SUPPORTS_DURATION: bool;
  /// Return the shortcuts currently enabled by the media list view.
  fn action_map() -> Vec<ActionMapEntry>;
  /// Return the current left hint keys.
  fn left_hint_keys() -> &'static [&'static str];
  /// Return the current right hint keys.
  fn right_hint_keys() -> &'static [&'static str];
  /// Load an optional structured screenshot preview; recording list specifications return `None`.
  fn load_preview(_path: &Path) -> Option<ScreenshotPreview> {
    None
  }
}

/// The state and owned widgets of the media list view.
pub struct MediaListUi<S: MediaListSpec> {
  objects: UiObjectPool,
  runtime_objects: RuntimeObjectPool,
  search_input: TextInputId,
  rename_input: TextInputId,
  list_scroll: ScrollBoxId,
  info_scroll: ScrollBoxId,
  playback_progress: ProgressBarId,
  list_panel_area: HitAreaId,
  info_panel_area: HitAreaId,
  order_area: HitAreaId,
  sort_area: HitAreaId,
  item_areas: Vec<HitAreaId>,
  entries: Vec<MediaEntry>,
  search: String,
  selected: usize,
  active: ActivePanel,
  ascending: bool,
  sort_field: SortField,
  renaming: Option<String>,
  pending_delete: Option<PathBuf>,
  pending_notice: Option<MediaListNotice>,
  last_list_scroll_y: u16,
  zoomed: bool,
  directory: Option<PathBuf>,
  scan_rx: Option<Receiver<io::Result<Vec<MediaEntry>>>>,
  load_rx: Option<Receiver<MediaLoadResult>>,
  loading_path: Option<PathBuf>,
  cached_path: Option<PathBuf>,
  player: Option<RecordingPlayer>,
  stale_audio_ids: Vec<AudioId>,
  media_offset: (u16, u16),
  reload_elapsed: Duration,
  marker: PhantomData<S>,
}

impl<S: MediaListSpec> UiObjectPoolOwner for MediaListUi<S> {
  fn objects(&self) -> &UiObjectPool {
    &self.objects
  }

  fn objects_mut(&mut self) -> &mut UiObjectPool {
    &mut self.objects
  }
}

impl<S: MediaListSpec> RuntimeObjectPoolOwner for MediaListUi<S> {
  fn runtime_objects(&self) -> &RuntimeObjectPool {
    &self.runtime_objects
  }

  fn runtime_objects_mut(&mut self) -> &mut RuntimeObjectPool {
    &mut self.runtime_objects
  }
}

// A preview can outlive its page. Reserve before spawning to cover queued readers too.
static MEDIA_READERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
struct MediaRead;
impl MediaRead {
  fn begin() -> Self {
    MEDIA_READERS.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    Self
  }
}
impl Drop for MediaRead {
  fn drop(&mut self) {
    MEDIA_READERS.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
  }
}
impl<S: MediaListSpec> MediaListUi<S> {
  pub(crate) fn has_background_readers() -> bool {
    MEDIA_READERS.load(std::sync::atomic::Ordering::Acquire) > 0
  }
  /// Create the media list view and allocate its owned UI objects.
  ///
  /// # Arguments
  ///
  /// * `hit_area` - The hit area.
  /// * `text_input` - The text input.
  /// * `scroll_box` - The scroll box.
  ///
  /// # Panics
  ///
  /// Panic if an internal invariant is violated: `failed to create media list scroll box`;
  /// `failed to create media info scroll box`; `failed to create recording playback progress
  /// bar`.
  pub fn init(
    hit_area: &HitAreaService,
    text_input: &TextInputService,
    scroll_box: &ScrollBoxService,
  ) -> Self {
    let mut objects = UiObjectPool::new();
    let search_input = text_input.create(
      &mut objects,
      TextInputOptions {
        max_chars: Some(128),
        mode: TextInputMode::SingleLine,
        mouse: true,
        ..Default::default()
      },
    );
    let rename_input = text_input.create(
      &mut objects,
      TextInputOptions {
        max_chars: Some(128),
        mode: TextInputMode::SingleLine,
        mouse: true,
        ..Default::default()
      },
    );
    let list_scroll = scroll_box
      .create(
        &mut objects,
        ScrollBoxOptions {
          rect: Rect::default(),
          content_width: 1,
          content_height: 1,
          overflow_x: Overflow::Hidden,
          overflow_y: Overflow::Auto,
          scrollbar: ScrollbarPolicy {
            vertical: ScrollbarVisibility::Auto,
            horizontal: ScrollbarVisibility::Never,
          },
          scrollbar_layout: ScrollbarLayout::Inside,
          emit_scroll_events: true,
          ..Default::default()
        },
      )
      .expect("failed to create media list scroll box");
    let info_scroll = scroll_box
      .create(
        &mut objects,
        ScrollBoxOptions {
          rect: Rect::default(),
          content_width: 1,
          content_height: 1,
          overflow_x: Overflow::Auto,
          overflow_y: Overflow::Auto,
          scrollbar: ScrollbarPolicy {
            vertical: ScrollbarVisibility::Auto,
            horizontal: ScrollbarVisibility::Auto,
          },
          scrollbar_layout: ScrollbarLayout::Inside,
          ..Default::default()
        },
      )
      .expect("failed to create media info scroll box");
    let playback_progress = ProgressBarService::new()
      .create(&mut objects, playback_progress_options())
      .expect("failed to create recording playback progress bar");
    Self {
      search_input,
      rename_input,
      list_scroll,
      info_scroll,
      playback_progress,
      list_panel_area: hit_area.create(&mut objects, HitAreaOptions::default()),
      info_panel_area: hit_area.create(&mut objects, HitAreaOptions::default()),
      order_area: hit_area.create(&mut objects, HitAreaOptions::default()),
      sort_area: hit_area.create(&mut objects, HitAreaOptions::default()),
      item_areas: Vec::new(),
      entries: Vec::new(),
      search: String::new(),
      selected: 0,
      active: ActivePanel::List,
      ascending: true,
      sort_field: SortField::Name,
      renaming: None,
      pending_delete: None,
      pending_notice: None,
      last_list_scroll_y: 0,
      zoomed: false,
      directory: None,
      scan_rx: None,
      load_rx: None,
      loading_path: None,
      cached_path: None,
      player: None,
      stale_audio_ids: Vec::new(),
      media_offset: (0, 0),
      reload_elapsed: Duration::ZERO,
      objects,
      runtime_objects: RuntimeObjectPool::new(),
      marker: PhantomData,
    }
  }

  /// Start an asynchronous scan of the requested media directory.
  ///
  /// # Errors
  ///
  /// This entry point currently returns `Ok(())`; asynchronous scan failures are handled by the
  /// media-list completion path.
  pub fn reload(&mut self, directory: &Path) -> io::Result<()> {
    self.directory = Some(directory.to_path_buf());
    self.reload_elapsed = Duration::from_millis(500);
    Ok(())
  }

  fn merge_entries(&mut self, mut scanned: Vec<MediaEntry>) {
    let selected = self
      .filtered_entries()
      .get(self.selected)
      .map(|e| e.path.clone());
    let mut old = self
      .entries
      .drain(..)
      .map(|entry| (entry.path.clone(), entry))
      .collect::<std::collections::HashMap<_, _>>();
    let mut loading_current = false;
    for entry in &mut scanned {
      if let Some(previous) = old.remove(&entry.path)
        && previous.modified == entry.modified
        && previous.version == entry.version
      {
        loading_current |= self.loading_path.as_ref() == Some(&entry.path);
        *entry = previous;
      }
    }
    if !loading_current {
      self.loading_path = None;
      self.load_rx = None;
    }
    self.entries = scanned;
    let filtered = self.filtered_entries();
    self.selected = filtered
      .iter()
      .position(|v| Some(&v.path) == selected.as_ref())
      .unwrap_or_else(|| self.selected.min(filtered.len().saturating_sub(1)));
    self.sync_player_to_selection();
  }

  pub(crate) fn leave(&mut self, audio: &mut AudioService) {
    self.scan_rx = None;
    self.load_rx = None;
    self.loading_path = None;
    self.cached_path = None;
    self.directory = None;
    self.entries.clear();
    self.discard_player();
    for id in self.stale_audio_ids.drain(..) {
      let _ = audio.remove(self.objects.audio_mut(), id);
    }
  }

  fn check_source(&self, path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if self.entries.iter().any(|entry| {
      entry.path == path
        && entry.version == (meta.len(), meta.created().ok())
        && meta.modified().ok() == Some(entry.modified)
    }) && !self
      .player
      .as_ref()
      .is_some_and(|p| p.path == path && (p.playing || p.audio_playing))
    {
      return Ok(());
    }
    Err(io::Error::other("media source changed or in use"))
  }

  fn start_scan(&mut self, runtime: &AsyncRuntime) {
    let Some(directory) = self.directory.clone() else {
      return;
    };
    if self.scan_rx.is_some() {
      return;
    }
    let (tx, rx) = mpsc::channel();
    let reader = MediaRead::begin();
    if runtime
      .try_submit_read(move |cancel| {
        let _reader = reader;
        let result =
          tg_service_recording::media::scan(&directory, || cancel.is_cancelled()).map(|files| {
            files
              .into_iter()
              .map(|file| MediaEntry {
                name: file
                  .path
                  .file_stem()
                  .and_then(|value| value.to_str())
                  .unwrap_or_default()
                  .to_owned(),
                path: file.path,
                version: file.version,
                modified: file.modified,
                duration_us: 0,
                info: None,
                preview: None,
                recording: None,
                valid: None,
              })
              .collect()
          });
        let _ = tx.send(result);
      })
      .is_ok()
    {
      self.scan_rx = Some(rx);
    }
  }

  fn request_selected_load(&mut self, runtime: &AsyncRuntime) {
    if self.load_rx.is_some() {
      return;
    }
    let Some(entry) = self.filtered_entries().get(self.selected).copied() else {
      return;
    };
    if entry.valid.is_some() {
      return;
    }
    let path = entry.path.clone();
    let signature = (entry.version.0, entry.version.1, entry.modified);
    let worker_path = path.clone();
    let (tx, rx) = mpsc::channel();
    let reader = MediaRead::begin();
    if runtime
      .try_submit_read(move |cancel| {
        let _reader = reader;
        if cancel.is_cancelled() || media_signature(&worker_path).ok() != Some(signature) {
          return;
        }
        if S::SUPPORTS_DURATION {
          if let Some(metadata) = load_recording_playback_metadata(&worker_path) {
            if media_signature(&worker_path).ok() != Some(signature) {
              return;
            }
            let _ = tx.send(MediaLoadResult::Header {
              path: worker_path.clone(),
              signature,
              duration_us: metadata.duration_us,
              info: MediaInfo {
                width: metadata.max_width,
                height: metadata.max_height,
                timestamp: metadata.started_at,
                frame_rate: Some(metadata.frame_rate),
              },
            });
          }
          let (recording, recording_error) = match read_recording_playback(&worker_path) {
            Ok(recording) => (Some(Arc::new(recording)), None),
            Err(error) => (None, Some(error)),
          };
          let duration_us = recording
            .as_ref()
            .map(|recording| recording.metadata().duration_us)
            .unwrap_or(0);
          let info = recording
            .as_ref()
            .map(|recording| recording_info(recording));
          let valid = recording.is_some();
          if media_signature(&worker_path).ok() != Some(signature) {
            return;
          }
          let _ = tx.send(MediaLoadResult::Complete {
            path: worker_path,
            signature,
            duration_us,
            info,
            preview: None,
            recording,
            recording_error,
            valid,
          });
          return;
        }

        let preview = S::load_preview(&worker_path);
        let info = preview.as_ref().map(|preview| MediaInfo {
          width: preview.width,
          height: preview.height,
          timestamp: preview.timestamp.clone(),
          frame_rate: None,
        });
        let valid = preview.is_some();
        if media_signature(&worker_path).ok() != Some(signature) {
          return;
        }
        let _ = tx.send(MediaLoadResult::Complete {
          path: worker_path,
          signature,
          duration_us: 0,
          info,
          preview,
          recording: None,
          recording_error: None,
          valid,
        });
      })
      .is_ok()
    {
      self.loading_path = Some(path);
      self.load_rx = Some(rx);
    }
  }

  /// Reset media search, selection, editing, playback, and scrolling when the page is entered.
  ///
  /// # Arguments
  ///
  /// * `text_input` - The text input.
  /// * `scroll_box` - The scroll box.
  /// * `layout` - The service resolving terminal sizes and positions.
  pub fn reset_for_entry(
    &mut self,
    text_input: &mut TextInputService,
    scroll_box: &ScrollBoxService,
    layout: &LayoutService,
  ) {
    self.search.clear();
    self.renaming = None;
    self.pending_delete = None;
    self.selected = 0;
    self.active = ActivePanel::List;
    self.ascending = true;
    self.sort_field = SortField::Name;
    self.last_list_scroll_y = 0;
    self.zoomed = false;
    self.discard_player();
    self.stale_audio_ids.clear();
    self.media_offset = (0, 0);
    self.pending_notice = None;
    let _ = text_input.clear(&mut self.objects, self.search_input);
    let _ = text_input.clear(&mut self.objects, self.rename_input);
    let _ = text_input.blur(&mut self.objects);
    let _ = scroll_box.scroll_to(&mut self.objects, self.list_scroll, 0, 0, layout);
    let _ = scroll_box.scroll_to(&mut self.objects, self.info_scroll, 0, 0, layout);
  }

  /// Return the shortcuts currently enabled by the media list view.
  pub fn action_map() -> Vec<ActionMapEntry> {
    S::action_map()
  }

  /// Focus the list's search input and switch interaction to text editing.
  pub fn focus_search(&mut self, text_input: &mut TextInputService) {
    self.active = ActivePanel::List;
    self.pause_player();
    let _ = text_input.focus(&mut self.objects, self.search_input);
  }

  /// Release search-input focus and return interaction to list navigation.
  pub fn blur_search(&mut self, text_input: &mut TextInputService) {
    let _ = text_input.blur(&mut self.objects);
  }

  /// Populate and focus the rename input for the selected media item.
  pub fn begin_rename(&mut self, text_input: &mut TextInputService) {
    let Some(name) = self
      .filtered_entries()
      .get(self.selected)
      .map(|entry| entry.name.clone())
    else {
      return;
    };
    self.pause_player();
    self.renaming = Some(name.clone());
    self.pending_notice = Some(MediaListNotice::ClearRenameError);
    let _ = text_input.set_text(&mut self.objects, self.rename_input, name);
    let _ = text_input.focus(&mut self.objects, self.rename_input);
  }

  /// Discard the rename interaction and clear its pending error notice.
  pub fn cancel_rename(&mut self, text_input: &mut TextInputService) {
    self.renaming = None;
    self.pending_notice = Some(MediaListNotice::ClearRenameError);
    let _ = text_input.blur(&mut self.objects);
  }

  /// Rename the structured media file and update the visible entry after successful filesystem
  /// replacement.
  ///
  /// # Arguments
  ///
  /// * `directory` - The directory.
  /// * `old_name` - The old name.
  /// * `new_name` - The new name.
  /// * `text_input` - The text input.
  ///
  /// # Errors
  ///
  /// Return `AlreadyExists` if the new name belongs to an existing file; propagate filesystem
  /// rename failures.
  pub fn commit_rename(
    &mut self,
    directory: &Path,
    old_name: &str,
    new_name: &str,
    text_input: &mut TextInputService,
  ) -> io::Result<()> {
    let old_path = media_json_path(directory, old_name);
    let new_path = media_json_path(directory, new_name);
    if old_name != new_name {
      if new_path.exists() {
        return Err(io::Error::new(
          io::ErrorKind::AlreadyExists,
          "target media name already exists",
        ));
      }
      self.check_source(&old_path)?;
      tg_service_recording::media::rename(directory, &old_path, &new_path)?;
      self.scan_rx = None;
      self.load_rx = None;
      self.loading_path = None;
      self.discard_player();
    }
    if let Some(entry) = self.entries.iter_mut().find(|entry| entry.name == old_name) {
      entry.name = new_name.to_string();
      entry.path = new_path.clone();
      entry.modified = fs::metadata(&new_path)
        .and_then(|metadata| metadata.modified())
        .unwrap_or(entry.modified);
    }
    self.selected = self
      .filtered_entries()
      .iter()
      .position(|entry| entry.name == new_name)
      .unwrap_or(0);
    self.cancel_rename(text_input);
    Ok(())
  }

  /// Queue an invalid-name notice after the rename operation fails.
  pub fn rename_io_failed(&mut self) {
    self.pending_notice = Some(MediaListNotice::RenameError {
      namespace: S::NS,
      error: MediaRenameError::Invalid,
    });
  }

  /// Drain and return the queued notice.
  pub fn take_notice(&mut self) -> Option<MediaListNotice> {
    self.pending_notice.take()
  }

  /// Retain the deletion target and pause playback until confirmation.
  pub fn begin_delete(&mut self, path: PathBuf) {
    self.pending_delete = Some(path);
    self.pause_player();
  }

  /// Discard the pending media deletion target.
  pub fn cancel_delete(&mut self) {
    self.pending_delete = None;
  }

  /// Remove the media source, attempt companion audio cleanup, and update the retained list.
  ///
  /// # Errors
  ///
  /// Propagate failure to remove the primary media file; companion audio cleanup is best effort.
  pub fn finish_delete(&mut self, path: &Path) -> io::Result<bool> {
    self.check_source(path)?;
    let directory = self
      .directory
      .as_deref()
      .ok_or_else(|| io::Error::other("inactive media page"))?;
    let retained = tg_service_recording::media::delete(directory, path, S::SUPPORTS_DURATION)?;
    self.scan_rx = None;
    self.load_rx = None;
    self.entries.retain(|entry| entry.path != path);
    self.selected = self
      .selected
      .min(self.filtered_entries().len().saturating_sub(1));
    self.pending_delete = None;
    self.discard_player();
    self.loading_path = None;
    Ok(retained)
  }

  /// Scroll the media list and clamp selection to its visible rows.
  ///
  /// # Arguments
  ///
  /// * `service` - The service.
  /// * `layout` - The service resolving terminal sizes and positions.
  /// * `dy` - The dy.
  pub fn scroll_list(&mut self, service: &ScrollBoxService, layout: &LayoutService, dy: i32) {
    if dy == 0 || self.filtered_entries().is_empty() {
      return;
    }
    let _ = service.scroll_by(&mut self.objects, self.list_scroll, 0, dy, layout);
    self.clamp_selection_to_list_view(service, layout);
    self.last_list_scroll_y = service
      .scroll_y(&self.objects, self.list_scroll)
      .unwrap_or(self.last_list_scroll_y);
  }

  /// Move media selection, discard stale playback, and reveal the new selection.
  ///
  /// # Arguments
  ///
  /// * `service` - The service.
  /// * `layout` - The service resolving terminal sizes and positions.
  /// * `dy` - The dy.
  pub fn select_list(&mut self, service: &ScrollBoxService, layout: &LayoutService, dy: i32) {
    let previous = self.selected;
    self.move_selection(dy as isize);
    if self.selected != previous {
      self.discard_player();
      let _ = service.scroll_to(&mut self.objects, self.info_scroll, 0, 0, layout);
    }
    self.ensure_selection_visible(service, layout);
    self.last_list_scroll_y = service
      .scroll_y(&self.objects, self.list_scroll)
      .unwrap_or(self.last_list_scroll_y);
  }

  /// Scroll the selected entry's detail viewport by the requested row delta.
  ///
  /// # Arguments
  ///
  /// * `service` - The service.
  /// * `layout` - The service resolving terminal sizes and positions.
  /// * `dx` - The dx.
  /// * `dy` - The dy.
  pub fn scroll_info(
    &mut self,
    service: &ScrollBoxService,
    layout: &LayoutService,
    dx: i32,
    dy: i32,
  ) {
    let _ = service.scroll_by(&mut self.objects, self.info_scroll, dx, dy, layout);
  }

  /// Advance the media list view's transient state for this host frame.
  ///
  /// # Arguments
  ///
  /// * `dt` - The elapsed duration applied to this update.
  /// * `context` - The services used by the current media view.
  pub(crate) fn update(&mut self, dt: Duration, context: MediaListUpdateContext<'_>) {
    let MediaListUpdateContext {
      scroll_box: service,
      layout,
      audio,
      storage,
      runtime,
      log,
    } = context;
    for audio_id in self.stale_audio_ids.drain(..) {
      let _ = audio.remove(self.objects.audio_mut(), audio_id);
    }
    self.reload_elapsed += dt;
    if self.reload_elapsed >= Duration::from_millis(500) {
      self.reload_elapsed = Duration::ZERO;
      self.start_scan(runtime);
    }
    match self.scan_rx.as_ref().map(|rx| rx.try_recv()) {
      Some(Ok(result)) => {
        self.scan_rx = None;
        if let Ok(entries) = result {
          self.merge_entries(entries);
        }
      }
      Some(Err(TryRecvError::Disconnected)) => self.scan_rx = None,
      _ => {}
    }
    let mut load_results = Vec::new();
    let mut load_disconnected = false;
    if let Some(rx) = self.load_rx.as_ref() {
      loop {
        match rx.try_recv() {
          Ok(result) => load_results.push(result),
          Err(TryRecvError::Empty) => break,
          Err(TryRecvError::Disconnected) => {
            load_disconnected = true;
            break;
          }
        }
      }
    }
    let selected = self
      .filtered_entries()
      .get(self.selected)
      .map(|e| e.path.clone());
    if selected != self.loading_path {
      load_results.clear();
      self.load_rx = None;
      self.loading_path = None;
    }
    for result in load_results {
      match result {
        MediaLoadResult::Header {
          path,
          signature,
          duration_us,
          info,
        } => {
          if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| media_entry_matches_signature(entry, &path, signature))
          {
            entry.duration_us = duration_us;
            entry.info = Some(info);
          } else {
            self.reload_elapsed = Duration::from_millis(500);
          }
        }
        MediaLoadResult::Complete {
          path,
          signature,
          duration_us,
          info,
          preview,
          recording,
          recording_error,
          valid,
        } => {
          if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| media_entry_matches_signature(entry, &path, signature))
          {
            if let Some(error) = recording_error {
              let name = path.file_name().unwrap_or_default().to_string_lossy();
              log.warn_operation_failed(
                LogSource::Runtime,
                "read_recording",
                name,
                error.to_string(),
              );
            }
            if info.is_some() {
              entry.duration_us = duration_us;
              entry.info = info;
            }
            entry.preview = preview;
            entry.recording = recording;
            entry.valid = Some(valid);
          } else {
            self.reload_elapsed = Duration::from_millis(500);
          }
          self.loading_path = None;
          self.load_rx = None;
        }
      }
    }
    if load_disconnected {
      self.load_rx = None;
      self.loading_path = None;
      self.reload_elapsed = Duration::from_millis(500);
    }
    if self.cached_path != selected {
      if let Some(entry) = self
        .entries
        .iter_mut()
        .find(|e| Some(&e.path) == self.cached_path.as_ref())
      {
        entry.preview = None;
        entry.recording = None;
        if entry.valid == Some(true) {
          entry.valid = None;
        }
      }
      self.cached_path = selected;
    }
    self.request_selected_load(runtime);
    self.sync_player_to_selection();
    if let Some(mut player) = self.player.take() {
      if player.recording.metadata().audio.is_some() {
        if self.active == ActivePanel::Info || player.audio_id.is_some() {
          Self::sync_player_audio(&mut player, audio, self.objects.audio_mut(), storage);
        }
      } else if self.active == ActivePanel::Info {
        player.update(dt);
      }
      self.player = Some(player);
    }
    for event in service.drain_scroll_events(&mut self.objects) {
      let crate::host_engine::services::ScrollBoxEvent::Scrolled { id, y, .. } = event;
      if id != self.list_scroll || y == self.last_list_scroll_y {
        continue;
      }
      let delta = i32::from(y) - i32::from(self.last_list_scroll_y);
      self.last_list_scroll_y = y;
      if delta != 0 {
        self.clamp_selection_to_list_view(service, layout);
      }
    }
  }

  fn sync_player_audio(
    player: &mut RecordingPlayer,
    audio: &mut AudioService,
    pool: &mut crate::host_engine::services::AudioObjectPool,
    storage: &StorageService,
  ) {
    let Some(metadata) = player.recording.metadata().audio.as_ref() else {
      return;
    };
    if player.audio_id.is_none() {
      let Ok(source) = storage.resolve_recording_audio(&metadata.path) else {
        player.playing = false;
        return;
      };
      let Ok(audio_id) = audio.create(pool, AudioSource::File(source), None) else {
        player.playing = false;
        return;
      };
      let _ = audio.set_volume(pool, audio_id, player.volume);
      player.audio_id = Some(audio_id);
      player.audio_seek_pending = true;
      player.audio_volume_pending = false;
    }
    let Some(audio_id) = player.audio_id else {
      return;
    };
    if player.audio_volume_pending {
      let _ = audio.set_volume(pool, audio_id, player.volume);
      player.audio_volume_pending = false;
    }
    let audio_state = audio.state(pool, audio_id);
    if player.audio_seek_pending
      && !matches!(audio_state, Some(AudioState::Created | AudioState::Loading))
    {
      let _ = audio.seek(pool, audio_id, Duration::from_micros(player.elapsed_us));
      player.audio_seek_pending = false;
    }
    if player.playing != player.audio_playing {
      if player.playing {
        let _ = audio.play(pool, audio_id);
      } else {
        let _ = audio.pause(pool, audio_id);
      }
      player.audio_playing = player.playing;
    }
    if player.playing
      && let Some(position) = audio.position(pool, audio_id)
    {
      player.seek_to(position.as_micros().min(u64::MAX as u128) as u64);
    }
    if audio.is_finished(pool, audio_id) {
      player.playing = false;
      player.audio_playing = false;
      player.seek_to(player.recording.metadata().duration_us);
    }
  }

  /// Resolve and submit the media list view's drawing surfaces for this frame.
  ///
  /// # Arguments
  ///
  /// * `layout` - The service resolving terminal sizes and positions.
  /// * `i18n` - The service resolving localized text.
  /// * `text_input` - The text input.
  /// * `scroll_box` - The scroll box.
  pub fn prepare_surfaces(
    &mut self,
    layout: &LayoutService,
    i18n: &I18nService,
    text_input: &TextInputService,
    scroll_box: &ScrollBoxService,
  ) {
    let pos = self.compute_layout(layout, i18n, text_input);
    self.prepare_scroll_box(scroll_box, layout, &pos);
  }

  /// Interpret a media list UI event and return the requested application command.
  pub fn handle_event(&mut self, event: &UiEvent) -> Option<MediaListCommand> {
    if let Some(path) = self.pending_delete.clone() {
      let UiEvent::Action(event) = event else {
        return None;
      };
      if event.state != KeyState::Pressed {
        return None;
      }
      return match event.action.as_str() {
        action if action == format!("{}.warning_yes", S::NS) => {
          Some(MediaListCommand::ConfirmDelete { path })
        }
        action
          if action == format!("{}.warning_no", S::NS) || action == format!("{}.back", S::NS) =>
        {
          self.pending_delete = None;
          None
        }
        _ => None,
      };
    }
    if let Some(original) = self.renaming.clone() {
      return match event {
        UiEvent::TextInput(TextInputEvent::Submit { id, value }) if *id == self.rename_input => {
          let value = value.to_string();
          match self.rename_error_for(&value, &original) {
            Some(error) => {
              self.pending_notice = Some(MediaListNotice::RenameError {
                namespace: S::NS,
                error,
              });
              None
            }
            None => Some(MediaListCommand::CommitRename {
              old_name: original,
              new_name: value,
            }),
          }
        }
        UiEvent::TextInput(TextInputEvent::Cancel { id, .. }) if *id == self.rename_input => {
          Some(MediaListCommand::CancelRename)
        }
        _ => None,
      };
    }
    match event {
      UiEvent::TextInput(TextInputEvent::Pressed { id, .. }) if *id == self.search_input => {
        self.active = ActivePanel::List;
        self.pause_player();
        return Some(MediaListCommand::FocusSearch);
      }
      UiEvent::TextInput(TextInputEvent::PressedOutside { id, .. }) if *id == self.search_input => {
        return Some(MediaListCommand::BlurSearch);
      }
      UiEvent::TextInput(TextInputEvent::Submit { id, .. }) if *id == self.search_input => {
        return Some(MediaListCommand::BlurSearch);
      }
      UiEvent::TextInput(TextInputEvent::Cancel { id, .. }) if *id == self.search_input => {
        return Some(MediaListCommand::BlurSearch);
      }
      UiEvent::TextInput(TextInputEvent::Changed { id, value }) if *id == self.search_input => {
        self.search = value.clone();
        self.selected = 0;
        self.discard_player();
        return None;
      }
      UiEvent::HitArea(HitAreaEvent::HoverEnter { id, .. }) => {
        self.handle_pointer_target(*id, false);
        return None;
      }
      UiEvent::HitArea(HitAreaEvent::Click {
        id,
        button: MouseButton::Left,
        ..
      }) => {
        self.handle_pointer_target(*id, true);
        return None;
      }
      UiEvent::HitArea(HitAreaEvent::Press {
        button: MouseButton::Right,
        ..
      }) => {
        if self.zoomed {
          self.zoomed = false;
          return None;
        }
        return Some(MediaListCommand::Back);
      }
      _ => {}
    }
    let UiEvent::Action(event) = event else {
      return None;
    };
    if event.state != KeyState::Pressed {
      return None;
    }
    let prefix = S::NS;
    match event.action.strip_prefix(prefix).unwrap_or_default() {
      ".back" if !self.zoomed => Some(MediaListCommand::Back),
      ".switch" if !self.zoomed => {
        self.active = match self.active {
          ActivePanel::List => {
            self.reset_selected_player();
            ActivePanel::Info
          }
          ActivePanel::Info => {
            self.pause_player();
            ActivePanel::List
          }
        };
        None
      }
      ".search" if self.active == ActivePanel::List => Some(MediaListCommand::FocusSearch),
      ".focus_up" if self.active == ActivePanel::List => Some(MediaListCommand::SelectList(-1)),
      ".focus_down" if self.active == ActivePanel::List => Some(MediaListCommand::SelectList(1)),
      ".scroll_up" if self.active == ActivePanel::List => Some(MediaListCommand::ScrollList(-3)),
      ".scroll_down" if self.active == ActivePanel::List => Some(MediaListCommand::ScrollList(3)),
      ".scroll_up" if self.active == ActivePanel::Info => {
        Some(MediaListCommand::ScrollInfo { dx: 0, dy: -3 })
      }
      ".scroll_down" if self.active == ActivePanel::Info => {
        Some(MediaListCommand::ScrollInfo { dx: 0, dy: 3 })
      }
      ".scroll_left" if self.active == ActivePanel::Info => {
        Some(MediaListCommand::ScrollInfo { dx: -3, dy: 0 })
      }
      ".scroll_right" if self.active == ActivePanel::Info => {
        Some(MediaListCommand::ScrollInfo { dx: 3, dy: 0 })
      }
      ".order" if self.active == ActivePanel::List => {
        self.ascending = !self.ascending;
        self.discard_player();
        None
      }
      ".sort" if self.active == ActivePanel::List => {
        self.sort_field = match self.sort_field {
          SortField::Name => SortField::Time,
          SortField::Time if S::SUPPORTS_DURATION => SortField::Duration,
          _ => SortField::Name,
        };
        self.discard_player();
        None
      }
      ".modify" if self.active == ActivePanel::List && !self.filtered_entries().is_empty() => {
        Some(MediaListCommand::BeginRename)
      }
      ".del" if self.active == ActivePanel::List => {
        self
          .filtered_entries()
          .get(self.selected)
          .map(|entry| MediaListCommand::RequestDelete {
            path: entry.path.clone(),
          })
      }
      ".copy" if self.active == ActivePanel::Info => self.screenshot_command(false, false),
      ".copy_rich_text" if self.active == ActivePanel::Info => self.screenshot_command(true, false),
      ".save_image" if self.active == ActivePanel::Info => self.screenshot_command(false, true),
      ".all" if self.active == ActivePanel::Info => self.screenshot_command(true, true),
      ".export" if self.active == ActivePanel::Info && S::SUPPORTS_DURATION => self
        .filtered_entries()
        .get(self.selected)
        .filter(|entry| entry.valid != Some(false))
        .map(|entry| MediaListCommand::ExportRecording {
          path: entry.path.clone(),
        }),
      ".play_pause" if self.active == ActivePanel::Info && S::SUPPORTS_DURATION => {
        self.sync_player_to_selection();
        if let Some(player) = self.player.as_mut() {
          if !player.playing && player.elapsed_us >= player.recording.metadata().duration_us {
            player.reset();
          }
          player.playing = !player.playing;
        }
        None
      }
      ".skip_forward" if self.active == ActivePanel::Info && S::SUPPORTS_DURATION => {
        self.sync_player_to_selection();
        if let Some(player) = self.player.as_mut() {
          player.seek_by(PLAYBACK_SEEK_US as i64);
        }
        None
      }
      ".rewind" if self.active == ActivePanel::Info && S::SUPPORTS_DURATION => {
        self.sync_player_to_selection();
        if let Some(player) = self.player.as_mut() {
          player.seek_by(-(PLAYBACK_SEEK_US as i64));
        }
        None
      }
      ".volume_down" if self.active == ActivePanel::Info && S::SUPPORTS_DURATION => {
        self.sync_player_to_selection();
        if let Some(player) = self.player.as_mut() {
          player.adjust_volume(-0.1);
        }
        None
      }
      ".volume_up" if self.active == ActivePanel::Info && S::SUPPORTS_DURATION => {
        self.sync_player_to_selection();
        if let Some(player) = self.player.as_mut() {
          player.adjust_volume(0.1);
        }
        None
      }
      ".zoom"
        if self.active == ActivePanel::Info
          && (self.selected_preview().is_some()
            || S::SUPPORTS_DURATION && self.player.is_some()) =>
      {
        self.zoomed = !self.zoomed;
        None
      }
      _ => None,
    }
  }

  fn screenshot_command(&self, flag: bool, save: bool) -> Option<MediaListCommand> {
    let entries = self.filtered_entries();
    let entry = entries.get(self.selected)?;
    let (frame, rect) = entry.preview.as_ref()?.frame_and_rect();
    Some(if save {
      MediaListCommand::SaveScreenshot {
        source_path: entry.path.clone(),
        frame,
        rect,
        copy: flag,
      }
    } else {
      MediaListCommand::CopyScreenshot {
        frame,
        rect,
        rich: flag,
      }
    })
  }

  /// Draw the media list view and register interaction regions in its assigned surfaces.
  ///
  /// # Arguments
  ///
  /// * `render` - The drawing service used to render terminal cells.
  /// * `canvas` - The clipped canvas used for drawing.
  /// * `layout` - The service resolving terminal sizes and positions.
  /// * `i18n` - The service resolving localized text.
  /// * `hit_area` - The hit area.
  /// * `text_input` - The text input.
  /// * `scroll_box` - The scroll box.
  #[allow(clippy::too_many_arguments)]
  pub fn render(
    &mut self,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    layout: &LayoutService,
    i18n: &I18nService,
    hit_area: &HitAreaService,
    text_input: &TextInputService,
    scroll_box: &ScrollBoxService,
  ) -> Option<(u16, u16)> {
    let pos = self.compute_layout(layout, i18n, text_input);
    self.draw_frames(render, canvas, i18n, &pos);

    if self.zoomed {
      hit_area.render_host(&mut self.objects, self.info_panel_area, pos.right, canvas);
      self.draw_info(render, canvas, i18n, &pos);
      self.draw_hints(render, canvas, layout, i18n, text_input, &pos);
      return None;
    }

    hit_area.render_host(&mut self.objects, self.list_panel_area, pos.left, canvas);
    hit_area.render_host(&mut self.objects, self.info_panel_area, pos.right, canvas);

    let cursor = text_input.render_host(
      &mut self.objects,
      self.search_input,
      &TextInputRenderParams {
        rect: pos.search,
        placeholder: i18n.get_runtime_text(S::NS, &format!("{}.list.search.placeholder", S::NS)),
        placeholder_fg: Some(HINT_COLOR.clone()),
        ..Default::default()
      },
      canvas,
    );
    self.draw_sort_bar(render, canvas, i18n, hit_area, &pos);
    self.draw_entries(render, canvas, layout, i18n, hit_area, &pos);
    self.register_entry_areas(canvas, layout, hit_area, scroll_box, &pos);
    self.draw_info(render, canvas, i18n, &pos);
    self.draw_hints(render, canvas, layout, i18n, text_input, &pos);
    if self.renaming.is_some() {
      self.draw_rename_dialog(render, canvas, layout, i18n, text_input)
    } else if self.pending_delete.is_some() {
      self.draw_delete_dialog(render, canvas, layout, i18n);
      None
    } else {
      cursor
    }
  }

  fn compute_layout(
    &self,
    layout: &LayoutService,
    i18n: &I18nService,
    text_input: &TextInputService,
  ) -> MediaListLayout {
    let viewport = layout.developer_viewport_rect();
    let hint_lines = self.hint_lines(i18n, text_input, viewport.width);
    let hint_h = hint_lines.len().max(1) as u16;
    let content_h = viewport.height.saturating_sub(hint_h);
    if self.zoomed {
      return MediaListLayout {
        left: Rect {
          x: viewport.x,
          y: viewport.y,
          width: 0,
          height: 0,
        },
        right: Rect {
          x: viewport.x,
          y: viewport.y,
          width: viewport.width,
          height: content_h,
        },
        search: Rect {
          x: 0,
          y: 0,
          width: 0,
          height: 0,
        },
        sort_y: 0,
        list: Rect {
          x: 0,
          y: 0,
          width: 0,
          height: 0,
        },
        hint_y: viewport.y.saturating_add(content_h),
        hint_lines,
      };
    }
    let left_w = viewport.width / 3;
    let left = Rect {
      x: viewport.x,
      y: viewport.y,
      width: left_w,
      height: content_h,
    };
    let right = Rect {
      x: viewport.x.saturating_add(left_w),
      y: viewport.y,
      width: viewport.width.saturating_sub(left_w),
      height: content_h,
    };
    MediaListLayout {
      search: Rect {
        x: left.x.saturating_add(1),
        y: left.y.saturating_add(1),
        width: left.width.saturating_sub(2),
        height: 1,
      },
      sort_y: left.y.saturating_add(2),
      list: Rect {
        x: left.x.saturating_add(1),
        y: left.y.saturating_add(3),
        width: left.width.saturating_sub(2),
        height: left.height.saturating_sub(4),
      },
      left,
      right,
      hint_y: viewport.y.saturating_add(content_h),
      hint_lines,
    }
  }

  fn prepare_scroll_box(
    &mut self,
    service: &ScrollBoxService,
    layout: &LayoutService,
    pos: &MediaListLayout,
  ) {
    let viewport = layout.developer_viewport_rect();
    let rect = Rect {
      x: pos.list.x.saturating_sub(viewport.x),
      y: pos.list.y.saturating_sub(viewport.y),
      width: pos.list.width,
      height: pos.list.height,
    };
    let len = self.filtered_entries().len() as u16;
    let _ = service.set_rect(&mut self.objects, self.list_scroll, rect, layout);
    let _ = service.set_content_size(
      &mut self.objects,
      self.list_scroll,
      rect.width.saturating_sub(1).max(1),
      len.max(rect.height).max(1),
      layout,
    );
    if self.active == ActivePanel::List {
      self.ensure_selection_visible(service, layout);
    }

    let media_rect = self.media_view_rect(pos);
    let info_rect = Rect {
      x: media_rect.x.saturating_sub(viewport.x),
      y: media_rect.y.saturating_sub(viewport.y),
      width: media_rect.width,
      height: media_rect.height,
    };
    let (media_width, media_height) = self.selected_media_size().unwrap_or((1, 1));
    let _ = service.set_rect(&mut self.objects, self.info_scroll, info_rect, layout);
    let _ = service.set_content_size(
      &mut self.objects,
      self.info_scroll,
      media_width.max(1),
      media_height.max(1),
      layout,
    );
    let effective_viewport = service
      .effective_viewport_size(&self.objects, self.info_scroll, layout)
      .unwrap_or(Size {
        width: info_rect.width,
        height: info_rect.height,
      });
    let visible_width = effective_viewport.width;
    let visible_height = effective_viewport.height;
    self.media_offset = (
      if media_width <= visible_width {
        visible_width.saturating_sub(media_width) / 2
      } else {
        0
      },
      if media_height <= visible_height {
        visible_height.saturating_sub(media_height) / 2
      } else {
        0
      },
    );
    let _ = service.set_content_size(
      &mut self.objects,
      self.info_scroll,
      media_width.max(visible_width).max(1),
      media_height.max(visible_height).max(1),
      layout,
    );
  }

  fn media_view_rect(&self, pos: &MediaListLayout) -> Rect {
    if self.zoomed {
      return Rect {
        height: pos
          .right
          .height
          .saturating_sub(u16::from(S::SUPPORTS_DURATION)),
        ..pos.right
      };
    }
    Rect {
      x: pos.right.x.saturating_add(1),
      y: pos.right.y.saturating_add(3),
      width: pos.right.width.saturating_sub(2),
      height: pos
        .right
        .height
        .saturating_sub(if S::SUPPORTS_DURATION { 5 } else { 4 }),
    }
  }

  fn selected_media_size(&self) -> Option<(u16, u16)> {
    if S::SUPPORTS_DURATION {
      return self
        .player
        .as_ref()
        .map(|player| (player.frame.width(), player.frame.height()));
    }
    self
      .selected_preview()
      .map(|preview| (preview.width, preview.height))
  }

  fn playback_row_y(&self, rect: Rect) -> u16 {
    rect
      .y
      .saturating_add(rect.height.saturating_sub(if self.zoomed { 1 } else { 2 }))
  }

  fn ensure_selection_visible(&mut self, service: &ScrollBoxService, layout: &LayoutService) {
    let height = service
      .visible_content_height(&self.objects, self.list_scroll, layout)
      .unwrap_or(0) as usize;
    if height == 0 {
      return;
    }
    let top = service
      .scroll_y(&self.objects, self.list_scroll)
      .unwrap_or(0) as usize;
    let target = if self.selected < top {
      Some(self.selected)
    } else if self.selected >= top.saturating_add(height) {
      Some(self.selected + 1 - height)
    } else {
      None
    };
    if let Some(y) = target {
      let _ = service.scroll_to(&mut self.objects, self.list_scroll, 0, y as u16, layout);
    }
  }

  fn clamp_selection_to_list_view(&mut self, service: &ScrollBoxService, layout: &LayoutService) {
    let len = self.filtered_entries().len();
    let height = service
      .visible_content_height(&self.objects, self.list_scroll, layout)
      .unwrap_or(0) as usize;
    if len == 0 || height == 0 {
      return;
    }
    let top = service
      .scroll_y(&self.objects, self.list_scroll)
      .unwrap_or(0) as usize;
    self.selected = self.selected.clamp(
      top.min(len - 1),
      top.saturating_add(height - 1).min(len - 1),
    );
  }

  fn draw_frames(
    &self,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    i18n: &I18nService,
    pos: &MediaListLayout,
  ) {
    if self.zoomed {
      return;
    }
    for (rect, active) in [
      (pos.left, self.active == ActivePanel::List),
      (pos.right, self.active == ActivePanel::Info),
    ] {
      render.draw_host_border_rect(
        canvas,
        rect.x,
        rect.y,
        rect.width,
        rect.height,
        &BorderStyle::Line,
        Some(if active {
          ACTIVE_BORDER.clone()
        } else {
          TextColor::Terminal(TerminalColor::BrightWhite)
        }),
        None,
        None,
        None,
      );
    }
    for (rect, key) in [
      (pos.left, format!("{}.list", S::NS)),
      (pos.right, format!("{}.info", S::NS)),
    ] {
      render.draw_host_text(
        canvas,
        &DrawTextParams {
          x: rect.x.saturating_add(1),
          y: rect.y,
          text: format!(
            "f%<fg:bright_magenta><b>{}</b></fg>",
            i18n.get_runtime_text(S::NS, &key)
          ),
          max_width: Some(rect.width.saturating_sub(2)),
          ..Default::default()
        },
      );
    }
    if pos.right.width >= 2 && pos.right.height >= 4 {
      let edge = if self.active == ActivePanel::Info {
        "rgb(95,215,105)"
      } else {
        "bright_white"
      };
      render.draw_host_text(
        canvas,
        &DrawTextParams {
          x: pos.right.x,
          y: pos.right.y.saturating_add(2),
          text: format!(
            "f%<fg:{edge}>├{}┤</fg>",
            "─".repeat(pos.right.width.saturating_sub(2) as usize)
          ),
          max_width: Some(pos.right.width),
          max_height: Some(1),
          ..Default::default()
        },
      );
    }
  }

  fn draw_sort_bar(
    &mut self,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    i18n: &I18nService,
    hit_area: &HitAreaService,
    pos: &MediaListLayout,
  ) {
    if pos.left.width < 2 {
      return;
    }
    let order = i18n.get_runtime_text(
      S::NS,
      &format!(
        "{}.list.order.{}",
        S::NS,
        if self.ascending {
          "ascending"
        } else {
          "descending"
        }
      ),
    );
    let sort = i18n.get_runtime_text(
      S::NS,
      &format!(
        "{}.list.sort.{}",
        S::NS,
        match self.sort_field {
          SortField::Name => "name",
          SortField::Time => "time",
          SortField::Duration => "duration",
        }
      ),
    );
    let label_width = format!("[{order}]{sort}")
      .width()
      .min(pos.left.width.saturating_sub(2) as usize);
    let line = "─".repeat(pos.left.width.saturating_sub(2 + label_width as u16) as usize);
    let edge = if self.active == ActivePanel::List {
      "rgb(95,215,105)"
    } else {
      "bright_black"
    };
    render.draw_host_text(
      canvas,
      &DrawTextParams {
        x: pos.left.x,
        y: pos.sort_y,
        text: format!(
          "f%<fg:{edge}>├[</fg><fg:bright_yellow>{order}</fg><fg:{edge}>]</fg><fg:bright_green>{sort}</fg><fg:{edge}>{line}┤</fg>"
        ),
        max_width: Some(pos.left.width),
        max_height: Some(1),
        ..Default::default()
      },
    );
    let order_width = format!("[{order}]").width() as u16;
    hit_area.render_host(
      &mut self.objects,
      self.order_area,
      Rect {
        x: pos.left.x.saturating_add(1),
        y: pos.sort_y,
        width: order_width.min(pos.left.width.saturating_sub(2)),
        height: 1,
      },
      canvas,
    );
    hit_area.render_host(
      &mut self.objects,
      self.sort_area,
      Rect {
        x: pos.left.x.saturating_add(1).saturating_add(order_width),
        y: pos.sort_y,
        width: sort.width().min(u16::MAX as usize) as u16,
        height: 1,
      },
      canvas,
    );
  }

  fn draw_entries(
    &mut self,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    layout: &LayoutService,
    i18n: &I18nService,
    hit_area: &HitAreaService,
    pos: &MediaListLayout,
  ) {
    let entries: Vec<_> = self.filtered_entries().into_iter().cloned().collect();
    self.resize_item_areas(hit_area, entries.len());
    if entries.is_empty() {
      let text = i18n.get_runtime_text(S::NS, &format!("{}.no.image", S::NS));
      render.draw_host_text(
        canvas,
        &DrawTextParams {
          x: pos.list.x
            + pos
              .list
              .width
              .saturating_sub(layout.get_text_width(&text, None))
              / 2,
          y: pos.list.y + pos.list.height / 2,
          text: format!("f%<fg:rgb(85,87,83)>{text}</fg>"),
          ..Default::default()
        },
      );
      return;
    }
    for (index, entry) in entries.iter().enumerate() {
      if index == self.selected {
        render.draw_text_in_scroll_box(
          canvas,
          self.list_scroll,
          &DrawTextParams {
            x: 0,
            y: index as u16,
            text: "f%<fg:bright_cyan>▌</fg>".to_string(),
            ..Default::default()
          },
        );
      }
      render.draw_text_in_scroll_box(
        canvas,
        self.list_scroll,
        &DrawTextParams {
          x: 2,
          y: index as u16,
          text: entry.name.clone(),
          text_mode: TextMode::Plain,
          max_width: Some(pos.list.width.saturating_sub(4)),
          max_height: Some(1),
          overflow_marker: Some("...".to_string()),
          ..Default::default()
        },
      );
    }
  }

  fn register_entry_areas(
    &mut self,
    canvas: &mut CanvasService,
    layout: &LayoutService,
    hit_area: &HitAreaService,
    scroll_box: &ScrollBoxService,
    pos: &MediaListLayout,
  ) {
    let top = scroll_box
      .scroll_y(&self.objects, self.list_scroll)
      .unwrap_or(0) as usize;
    let height = scroll_box
      .visible_content_height(&self.objects, self.list_scroll, layout)
      .unwrap_or(0) as usize;
    for index in top..self.item_areas.len().min(top.saturating_add(height)) {
      hit_area.render_host(
        &mut self.objects,
        self.item_areas[index],
        Rect {
          x: pos.list.x,
          y: pos.list.y.saturating_add((index - top) as u16),
          width: pos.list.width.saturating_sub(1),
          height: 1,
        },
        canvas,
      );
    }
  }

  fn selected_preview(&self) -> Option<&ScreenshotPreview> {
    self
      .filtered_entries()
      .get(self.selected)
      .and_then(|entry| entry.preview.as_ref())
  }

  fn sync_player_to_selection(&mut self) {
    if !S::SUPPORTS_DURATION {
      self.discard_player();
      return;
    }
    let selected = self
      .filtered_entries()
      .get(self.selected)
      .and_then(|entry| {
        entry
          .recording
          .as_ref()
          .map(|recording| (entry.path.clone(), Arc::clone(recording)))
      });
    let Some((path, recording)) = selected else {
      self.discard_player();
      return;
    };
    if self
      .player
      .as_ref()
      .is_some_and(|player| player.path == path && Arc::ptr_eq(&player.recording, &recording))
    {
      return;
    }
    self.discard_player();
    self.player = Some(RecordingPlayer::new(path, recording));
  }

  fn discard_player(&mut self) {
    if let Some(audio_id) = self.player.take().and_then(|player| player.audio_id) {
      self.stale_audio_ids.push(audio_id);
    }
  }

  fn reset_selected_player(&mut self) {
    self.sync_player_to_selection();
    if let Some(player) = self.player.as_mut() {
      player.reset();
    }
  }

  fn pause_player(&mut self) {
    if let Some(player) = self.player.as_mut() {
      player.playing = false;
    }
  }

  fn draw_info(
    &mut self,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    i18n: &I18nService,
    pos: &MediaListLayout,
  ) {
    let selected = self
      .filtered_entries()
      .get(self.selected)
      .map(|entry| (*entry).clone());
    let Some(selected) = selected else {
      let text = i18n.get_runtime_text(S::NS, &format!("{}.no.info", S::NS));
      self.draw_media_status(render, canvas, pos.right, &text);
      return;
    };
    if self.zoomed && !S::SUPPORTS_DURATION {
      let Some(preview) = selected.preview.as_ref() else {
        return;
      };
      for cell in &preview.cells {
        canvas.styled_text_in_scroll_box(
          self.info_scroll,
          cell.x.saturating_add(self.media_offset.0),
          cell.y.saturating_add(self.media_offset.1),
          &cell.text,
          cell.style.clone(),
        );
      }
      return;
    }
    if !self.zoomed
      && let Some(info) = selected.info.as_ref()
    {
      self.draw_info_header(render, canvas, pos.right, &selected.name, info);
    }

    let media_rect = self.media_view_rect(pos);
    if selected.valid == Some(false) {
      let text = i18n.get_runtime_text(S::NS, &format!("{}.nope", S::NS));
      self.draw_media_status(render, canvas, media_rect, &text);
      return;
    }

    if S::SUPPORTS_DURATION {
      if let Some(player) = self.player.as_ref() {
        for y in 0..player.frame.height() {
          for x in 0..player.frame.width() {
            let Some(ComposedCell::Text(cell)) = player.frame.get(x, y) else {
              continue;
            };
            canvas.styled_text_in_scroll_box(
              self.info_scroll,
              x.saturating_add(self.media_offset.0),
              y.saturating_add(self.media_offset.1),
              &cell.text,
              cell.style.clone(),
            );
          }
        }
      } else {
        let text = i18n.get_runtime_text(S::NS, &format!("{}.loading", S::NS));
        self.draw_media_status(render, canvas, media_rect, &text);
      }
      self.draw_playback_panel(render, canvas, pos.right, selected.duration_us);
    } else if let Some(preview) = selected.preview.as_ref() {
      for cell in &preview.cells {
        canvas.styled_text_in_scroll_box(
          self.info_scroll,
          cell.x.saturating_add(self.media_offset.0),
          cell.y.saturating_add(self.media_offset.1),
          &cell.text,
          cell.style.clone(),
        );
      }
    }
  }

  fn draw_info_header(
    &self,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    rect: Rect,
    selected_name: &str,
    info: &MediaInfo,
  ) {
    let inner_width = rect.width.saturating_sub(2);
    if inner_width == 0 {
      return;
    }
    let timestamp = display_timestamp(&info.timestamp);
    let size = screenshot_size_text(info.width, info.height);
    let frame_rate = S::SUPPORTS_DURATION.then(|| frame_rate_text(info.frame_rate));
    let timestamp_width = timestamp.width().min(inner_width as usize) as u16;
    let size_width = size.width().min(inner_width as usize) as u16;
    let frame_rate_width = frame_rate
      .as_ref()
      .map(|text| text.width().min(inner_width as usize) as u16);
    let header = media_info_header_layout(rect, frame_rate_width, size_width, timestamp_width);
    let name = truncate_text(selected_name, header.name_width);
    let mut fields = vec![(header.name_x, name.as_str(), header.name_width)];
    if let (Some(x), Some(text), Some(width)) =
      (header.frame_rate_x, frame_rate.as_deref(), frame_rate_width)
    {
      fields.push((x, text, width));
    }
    fields.extend([
      (header.size_x, size.as_str(), size_width),
      (header.time_x, timestamp.as_str(), timestamp_width),
    ]);
    for (x, text, width) in fields {
      render.draw_host_text(
        canvas,
        &DrawTextParams {
          x,
          y: rect.y.saturating_add(1),
          text: text.to_string(),
          text_mode: TextMode::Plain,
          max_width: Some(width),
          max_height: Some(1),
          ..Default::default()
        },
      );
    }
  }

  fn draw_media_status(
    &self,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    rect: Rect,
    text: &str,
  ) {
    render.draw_host_text(
      canvas,
      &DrawTextParams {
        x: rect
          .x
          .saturating_add(rect.width.saturating_sub(text.width() as u16) / 2),
        y: rect.y.saturating_add(rect.height / 2),
        text: format!("f%<fg:rgb(85,87,83)>{text}</fg>"),
        max_width: Some(rect.width),
        max_height: Some(1),
        ..Default::default()
      },
    );
  }

  fn draw_playback_panel(
    &mut self,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    rect: Rect,
    fallback_duration_us: u64,
  ) {
    let (elapsed_us, duration_us, playing) = self
      .player
      .as_ref()
      .map(|player| {
        (
          player.elapsed_us,
          player.recording.metadata().duration_us,
          player.playing,
        )
      })
      .unwrap_or((0, fallback_duration_us, false));
    let symbol = if playing { "◉" } else { "▶" };
    let symbol_color = if playing {
      PLAYBACK_GREEN
    } else {
      PLAYBACK_YELLOW
    };
    let time = format!(
      "{}/{}",
      playback_time_text(elapsed_us),
      playback_time_text(duration_us)
    );
    let y = self.playback_row_y(rect);
    let symbol_x = rect.x.saturating_add(1);
    let inner_right = rect.x.saturating_add(rect.width.saturating_sub(1));
    let time_width = time.width() as u16;
    let time_x = inner_right.saturating_sub(time_width);
    let progress_x = symbol_x.saturating_add(3);
    let progress_width = time_x.saturating_sub(2).saturating_sub(progress_x);

    render.draw_host_text(
      canvas,
      &DrawTextParams {
        x: symbol_x,
        y,
        text: symbol.to_string(),
        fg: Some(symbol_color),
        max_width: Some(1),
        max_height: Some(1),
        ..Default::default()
      },
    );
    if progress_width > 0 {
      let completed = if duration_us == 0 {
        0.0
      } else {
        elapsed_us as f32 / duration_us as f32
      };
      let progress = ProgressBarService::new();
      progress.set_completed(&mut self.objects, self.playback_progress, completed);
      progress.render_host(
        &self.objects,
        self.playback_progress,
        Rect {
          x: progress_x,
          y,
          width: progress_width,
          height: 1,
        },
        canvas,
      );
    }
    render.draw_host_text(
      canvas,
      &DrawTextParams {
        x: time_x,
        y,
        text: time,
        max_width: Some(time_width.min(rect.width)),
        max_height: Some(1),
        ..Default::default()
      },
    );
  }

  fn draw_hints(
    &self,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    layout: &LayoutService,
    _i18n: &I18nService,
    _text_input: &TextInputService,
    pos: &MediaListLayout,
  ) {
    let params = RichTextParams::from_action_map(&S::action_map(), &format!("{}.", S::NS));
    for (index, line) in pos.hint_lines.iter().enumerate() {
      let width = layout.get_text_width(line, Some(&params));
      render.draw_host_text(
        canvas,
        &DrawTextParams {
          x: pos.left.x + (pos.left.width + pos.right.width).saturating_sub(width) / 2,
          y: pos.hint_y.saturating_add(index as u16),
          text: format!("f%<fg:rgb(85,87,83)>{line}</fg>"),
          params: Some(params.clone()),
          ..Default::default()
        },
      );
    }
  }

  fn hint_lines(
    &self,
    i18n: &I18nService,
    text_input: &TextInputService,
    width: u16,
  ) -> Vec<String> {
    let screenshot_zoom_keys = [
      "action.scroll.info",
      "action.copy",
      "action.copy_rich_text",
      "action.save_image",
      "action.all",
      "action.zoom.out",
    ];
    let right_keys = S::right_hint_keys()
      .iter()
      .map(|key| {
        if S::SUPPORTS_DURATION
          && *key == "action.play"
          && self.player.as_ref().is_some_and(|player| player.playing)
        {
          "action.pause"
        } else {
          *key
        }
      })
      .collect::<Vec<_>>();
    let recording_zoom_keys = [
      "action.scroll.info",
      if self.player.as_ref().is_some_and(|player| player.playing) {
        "action.pause"
      } else {
        "action.play"
      },
      "action.skip",
      "warning.sound",
      "action.zoom.out",
      "action.export",
    ];
    let keys = if self.zoomed && S::SUPPORTS_DURATION {
      &recording_zoom_keys[..]
    } else if self.zoomed {
      &screenshot_zoom_keys[..]
    } else if self.renaming.is_some() {
      return vec![String::new()];
    } else if text_input.is_focused(&self.objects, self.search_input) {
      &["action.cancel", "action.confirm"][..]
    } else if self.active == ActivePanel::List {
      S::left_hint_keys()
    } else {
      &right_keys
    };
    let params = RichTextParams::from_action_map(&S::action_map(), &format!("{}.", S::NS));
    let rich = RichTextService::new();
    let mut lines = vec![String::new()];
    let mut current_width = 0usize;
    for suffix in keys {
      let key = format!("{}.{}", S::NS, suffix);
      let item = i18n.get_runtime_text(S::NS, &key);
      let item_width = rich.visible_text(&item, Some(&params)).width();
      let gap = usize::from(current_width > 0) * 2;
      if current_width > 0 && current_width + gap + item_width > width as usize {
        lines.push(String::new());
        current_width = 0;
      }
      if current_width > 0 {
        lines.last_mut().unwrap().push_str("  ");
        current_width += 2;
      }
      lines.last_mut().unwrap().push_str(&item);
      current_width += item_width;
    }
    lines
  }

  fn filtered_entries(&self) -> Vec<&MediaEntry> {
    let query = self.search.to_lowercase();
    let mut entries: Vec<_> = self
      .entries
      .iter()
      .filter(|entry| query.is_empty() || entry.name.to_lowercase().contains(&query))
      .collect();
    entries.sort_by(|a, b| {
      let order = match self.sort_field {
        SortField::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        SortField::Time => a.modified.cmp(&b.modified),
        SortField::Duration => a.duration_us.cmp(&b.duration_us),
      };
      if self.ascending {
        order
      } else {
        order.reverse()
      }
    });
    entries
  }

  fn move_selection(&mut self, delta: isize) {
    let len = self.filtered_entries().len();
    if len == 0 {
      self.selected = 0;
      return;
    }
    self.selected = (self.selected as isize + delta).clamp(0, len as isize - 1) as usize;
  }

  fn handle_pointer_target(&mut self, id: HitAreaId, clicked: bool) {
    let previous_active = self.active;
    let previous_selected = self.selected;
    if id == self.list_panel_area {
      self.active = ActivePanel::List;
      self.pause_player();
    } else if id == self.info_panel_area {
      self.active = ActivePanel::Info;
    } else if id == self.order_area && clicked {
      self.ascending = !self.ascending;
      self.discard_player();
    } else if id == self.sort_area && clicked {
      self.sort_field = match self.sort_field {
        SortField::Name => SortField::Time,
        SortField::Time if S::SUPPORTS_DURATION => SortField::Duration,
        _ => SortField::Name,
      };
      self.discard_player();
    } else if let Some(index) = self.item_areas.iter().position(|area| *area == id) {
      self.active = ActivePanel::List;
      self.pause_player();
      self.selected = index;
    }
    if self.selected != previous_selected {
      self.discard_player();
    } else if previous_active != ActivePanel::Info && self.active == ActivePanel::Info {
      self.reset_selected_player();
    }
  }

  fn resize_item_areas(&mut self, service: &HitAreaService, len: usize) {
    while self.item_areas.len() < len {
      self
        .item_areas
        .push(service.create(&mut self.objects, HitAreaOptions::default()));
    }
    while self.item_areas.len() > len {
      if let Some(id) = self.item_areas.pop() {
        let _ = service.remove(&mut self.objects, id);
      }
    }
  }

  fn rename_error_for(&self, value: &str, original: &str) -> Option<MediaRenameError> {
    if !valid_media_name(value) {
      return Some(MediaRenameError::Invalid);
    }
    if value != original
      && self
        .entries
        .iter()
        .any(|entry| entry.name.eq_ignore_ascii_case(value))
    {
      return Some(MediaRenameError::Duplicate);
    }
    None
  }

  fn draw_rename_dialog(
    &mut self,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    layout: &LayoutService,
    i18n: &I18nService,
    text_input: &TextInputService,
  ) -> Option<(u16, u16)> {
    let viewport = layout.developer_viewport_rect();
    let original = self.renaming.clone()?;
    let value = text_input
      .get_text(&self.objects, self.rename_input)
      .unwrap_or_default()
      .to_string();
    let invalid = self.rename_error_for(&value, &original).is_some();
    let border = if invalid {
      TextColor::Terminal(TerminalColor::BrightRed)
    } else {
      TextColor::Terminal(TerminalColor::BrightBlue)
    };
    let params = RichTextParams::from_action_map(&S::action_map(), &format!("{}.", S::NS));
    let actions = format!(
      "{}  {}",
      i18n.get_runtime_text(S::NS, &format!("{}.action.cancel", S::NS)),
      i18n.get_runtime_text(S::NS, &format!("{}.action.confirm", S::NS))
    );
    let placeholder = i18n.get_runtime_text(S::NS, &format!("{}.list.modify.placeholder", S::NS));
    let desired = layout
      .get_text_width(&actions, Some(&params))
      .max(layout.get_text_width(&placeholder, None))
      .max(layout.get_text_width(&value, None))
      .saturating_add(4)
      .max(32);
    let width = desired.min(viewport.width.saturating_sub(4)).max(8);
    let height = 5.min(viewport.height);
    let rect = Rect {
      x: viewport.x + viewport.width.saturating_sub(width) / 2,
      y: viewport.y + viewport.height.saturating_sub(height) / 2,
      width,
      height,
    };
    render.draw_host_filled_rect(
      canvas,
      rect.x,
      rect.y,
      rect.width,
      rect.height,
      Some(" ".to_string()),
      None,
      Some(TextColor::Terminal(TerminalColor::Black)),
    );
    render.draw_host_border_rect(
      canvas,
      rect.x,
      rect.y,
      rect.width,
      rect.height,
      &BorderStyle::Line,
      Some(border.clone()),
      None,
      None,
      None,
    );
    let separator = format!("├{}┤", "─".repeat(rect.width.saturating_sub(2) as usize));
    render.draw_host_text(
      canvas,
      &DrawTextParams {
        x: rect.x,
        y: rect.y.saturating_add(2),
        text: separator,
        fg: Some(border),
        max_width: Some(rect.width),
        max_height: Some(1),
        ..Default::default()
      },
    );
    let cursor = text_input.render_host(
      &mut self.objects,
      self.rename_input,
      &TextInputRenderParams {
        rect: Rect {
          x: rect.x.saturating_add(1),
          y: rect.y.saturating_add(1),
          width: rect.width.saturating_sub(2),
          height: 1,
        },
        placeholder,
        placeholder_fg: Some(HINT_COLOR.clone()),
        ..Default::default()
      },
      canvas,
    );
    render.draw_host_text(
      canvas,
      &DrawTextParams {
        x: rect.x
          + rect
            .width
            .saturating_sub(layout.get_text_width(&actions, Some(&params)))
            / 2,
        y: rect.y.saturating_add(3),
        text: format!("f%<fg:rgb(85,87,83)>{actions}</fg>"),
        params: Some(params),
        max_width: Some(rect.width.saturating_sub(2)),
        max_height: Some(1),
        ..Default::default()
      },
    );
    cursor
  }

  fn draw_delete_dialog(
    &self,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    layout: &LayoutService,
    i18n: &I18nService,
  ) {
    let viewport = layout.developer_viewport_rect();
    let params = RichTextParams::from_action_map(&S::action_map(), &format!("{}.", S::NS));
    let warning = i18n.get_runtime_text(S::NS, &format!("{}.warning", S::NS));
    let warning = warning.replace("<fg:red>", "").replace("</fg>", "");
    let choices = format!(
      "{}  {}",
      i18n.get_runtime_text(S::NS, &format!("{}.warning.no", S::NS)),
      i18n.get_runtime_text(S::NS, &format!("{}.warning.yes", S::NS))
    );
    let warning_lines = warning.lines().collect::<Vec<_>>();
    let content_width = warning_lines
      .iter()
      .map(|line| layout.get_text_width(line, Some(&params)))
      .chain(std::iter::once(
        layout.get_text_width(&choices, Some(&params)),
      ))
      .max()
      .unwrap_or(1);
    let width = content_width
      .saturating_add(4)
      .min(viewport.width.saturating_sub(2))
      .max(8);
    let height = (warning_lines.len() as u16)
      .saturating_add(4)
      .min(viewport.height);
    let rect = Rect {
      x: viewport.x + viewport.width.saturating_sub(width) / 2,
      y: viewport.y + viewport.height.saturating_sub(height) / 2,
      width,
      height,
    };
    let red = TextColor::Terminal(TerminalColor::BrightRed);
    render.draw_host_filled_rect(
      canvas,
      rect.x,
      rect.y,
      rect.width,
      rect.height,
      Some(" ".to_string()),
      None,
      Some(TextColor::Terminal(TerminalColor::Black)),
    );
    render.draw_host_border_rect(
      canvas,
      rect.x,
      rect.y,
      rect.width,
      rect.height,
      &BorderStyle::Line,
      Some(red),
      None,
      None,
      None,
    );
    for (index, line) in warning_lines.iter().enumerate() {
      let line_width = layout.get_text_width(line, Some(&params));
      render.draw_host_text(
        canvas,
        &DrawTextParams {
          x: rect
            .x
            .saturating_add(rect.width.saturating_sub(line_width) / 2),
          y: rect.y.saturating_add(1 + index as u16),
          text: format!("f%<fg:red>{line}</fg>"),
          params: Some(params.clone()),
          max_width: Some(rect.width.saturating_sub(2)),
          max_height: Some(1),
          ..Default::default()
        },
      );
    }
    let choices_width = layout.get_text_width(&choices, Some(&params));
    render.draw_host_text(
      canvas,
      &DrawTextParams {
        x: rect
          .x
          .saturating_add(rect.width.saturating_sub(choices_width) / 2),
        y: rect.y.saturating_add(height.saturating_sub(2)),
        text: format!("f%<fg:rgb(85,87,83)>{choices}</fg>"),
        params: Some(params),
        max_width: Some(rect.width.saturating_sub(2)),
        max_height: Some(1),
        ..Default::default()
      },
    );
  }
}

fn media_json_path(directory: &Path, name: &str) -> PathBuf {
  directory.join(format!("{name}.json"))
}

fn valid_media_name(name: &str) -> bool {
  if name.is_empty()
    || name != name.trim()
    || matches!(name, "." | "..")
    || name.ends_with('.')
    || name.chars().any(|ch| {
      ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
    })
  {
    return false;
  }
  let stem = name
    .split('.')
    .next()
    .unwrap_or_default()
    .to_ascii_uppercase();
  !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
    && !(stem.len() == 4
      && (stem.starts_with("COM") || stem.starts_with("LPT"))
      && matches!(stem.as_bytes()[3], b'1'..=b'9'))
}

fn action(name: &str, key: &str) -> ActionMapEntry {
  ActionMapEntry {
    action: name.to_string(),
    description: name.to_string(),
    keys: vec![vec![key.to_string()]],
    priority: 0,
  }
}

/// Build action declarations from shortcut name/key pairs.
pub fn actions(entries: &[(&str, &str)]) -> Vec<ActionMapEntry> {
  entries
    .iter()
    .map(|(name, key)| action(name, key))
    .collect()
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::host_engine::services::{
    InputActionEvent, InputEventType, MouseEvent, MouseEventKind,
  };

  struct TestSpec;

  struct TestRecordingSpec;

  impl MediaListSpec for TestSpec {
    const NS: &'static str = "test";
    const SUPPORTS_DURATION: bool = false;

    fn action_map() -> Vec<ActionMapEntry> {
      actions(&[
        ("test.order", "z"),
        ("test.zoom", "z"),
        ("test.back", "esc"),
        ("test.switch", "tab"),
        ("test.copy", "1"),
      ])
    }

    fn left_hint_keys() -> &'static [&'static str] {
      &[]
    }

    fn right_hint_keys() -> &'static [&'static str] {
      &[]
    }
  }

  impl MediaListSpec for TestRecordingSpec {
    const NS: &'static str = "test_recording";
    const SUPPORTS_DURATION: bool = true;

    fn action_map() -> Vec<ActionMapEntry> {
      actions(&[
        ("test_recording.switch", "tab"),
        ("test_recording.play_pause", "space"),
        ("test_recording.skip_forward", "right"),
        ("test_recording.rewind", "left"),
        ("test_recording.export", "1"),
      ])
    }

    fn left_hint_keys() -> &'static [&'static str] {
      &[]
    }

    fn right_hint_keys() -> &'static [&'static str] {
      &["action.play"]
    }
  }

  fn action_event(action: &str) -> UiEvent {
    UiEvent::Action(InputActionEvent {
      event_type: InputEventType::Keyboard,
      action: action.to_string(),
      state: KeyState::Pressed,
    })
  }

  fn ui_with_preview() -> MediaListUi<TestSpec> {
    let hit_area = HitAreaService::new();
    let text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();
    let mut ui = MediaListUi::init(&hit_area, &text_input, &scroll_box);
    ui.entries.push(MediaEntry {
      name: "capture".to_string(),
      path: PathBuf::from("capture.json"),
      modified: SystemTime::UNIX_EPOCH,
      version: (0, None),
      duration_us: 0,
      info: Some(MediaInfo {
        width: 8,
        height: 1,
        timestamp: "2026-07-14T22:23:57.641".to_string(),
        frame_rate: None,
      }),
      preview: Some(ScreenshotPreview {
        width: 8,
        height: 1,
        timestamp: "2026-07-14T22:23:57.641".to_string(),
        cells: Vec::new(),
      }),
      recording: None,
      valid: Some(true),
    });
    ui.active = ActivePanel::Info;
    ui
  }

  #[test]
  fn media_load_signature_rejects_same_path_replacement() {
    let nonce = SystemTime::now()
      .duration_since(SystemTime::UNIX_EPOCH)
      .unwrap()
      .as_nanos();
    let path = std::env::temp_dir().join(format!(
      "tui-game-media-signature-{}-{nonce}.json",
      std::process::id()
    ));
    fs::write(&path, b"first").unwrap();
    let signature = media_signature(&path).unwrap();
    let entry = MediaEntry {
      name: "capture".to_string(),
      path: path.clone(),
      modified: signature.2,
      version: (signature.0, signature.1),
      duration_us: 0,
      info: None,
      preview: None,
      recording: None,
      valid: None,
    };

    assert!(media_entry_matches_signature(&entry, &path, signature));
    fs::write(&path, b"replacement contents").unwrap();
    assert!(!media_entry_matches_signature(&entry, &path, signature));
    fs::remove_file(path).unwrap();
  }

  #[test]
  fn filtered_rows_keep_visible_hit_areas_after_count_and_scroll_changes() {
    let hit_area = HitAreaService::new();
    let mut text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();
    let mut ui = MediaListUi::<TestSpec>::init(&hit_area, &text_input, &scroll_box);
    for name in [
      "match-d", "other", "match-b", "match-a", "match-c", "unused",
    ] {
      ui.entries.push(MediaEntry {
        name: name.to_string(),
        path: PathBuf::from(name),
        modified: SystemTime::UNIX_EPOCH,
        version: (0, None),
        duration_us: 0,
        info: None,
        preview: None,
        recording: None,
        valid: Some(true),
      });
    }

    let mut layout = LayoutService::new();
    layout.resize_physical(40, 10);
    let pos = MediaListLayout {
      left: Rect {
        x: 1,
        y: 1,
        width: 16,
        height: 5,
      },
      right: Rect::default(),
      search: Rect::default(),
      sort_y: 2,
      list: Rect {
        x: 2,
        y: 4,
        width: 14,
        height: 2,
      },
      hint_y: 9,
      hint_lines: Vec::new(),
    };
    let mut canvas = CanvasService::new();
    let mut render = RenderService::new();
    let i18n = I18nService::new();

    ui.prepare_scroll_box(&scroll_box, &layout, &pos);
    canvas.begin_frame(&layout);
    ui.objects.prepare_canvas(&mut canvas, &layout);
    ui.draw_entries(&mut render, &mut canvas, &layout, &i18n, &hit_area, &pos);
    assert_eq!(ui.item_areas.len(), 6);
    let removed_area = ui.item_areas[5];

    ui.search = "match".to_string();
    ui.prepare_scroll_box(&scroll_box, &layout, &pos);
    ui.objects.begin_render();
    canvas.begin_frame(&layout);
    ui.objects.prepare_canvas(&mut canvas, &layout);
    ui.draw_entries(&mut render, &mut canvas, &layout, &i18n, &hit_area, &pos);
    assert_eq!(ui.item_areas.len(), 4);
    assert!(!hit_area.exists(&ui.objects, removed_area));

    assert!(scroll_box.scroll_to_bottom(&mut ui.objects, ui.list_scroll, &layout));
    assert_eq!(scroll_box.scroll_y(&ui.objects, ui.list_scroll), Some(2));
    ui.objects.begin_render();
    ui.register_entry_areas(&mut canvas, &layout, &hit_area, &scroll_box, &pos);

    let click = |kind, y| MouseEvent {
      kind,
      button: Some(MouseButton::Left),
      scroll: None,
      x: pos.list.x + 1,
      y,
    };
    assert!(hit_area.route_mouse_event(
      &mut ui.objects,
      &mut text_input,
      &canvas,
      click(MouseEventKind::Press, pos.list.y + 1),
    ));
    assert!(hit_area.route_mouse_event(
      &mut ui.objects,
      &mut text_input,
      &canvas,
      click(MouseEventKind::Release, pos.list.y + 1),
    ));
    while let Some(event) = ui.objects.pop_event() {
      ui.handle_event(&event);
    }

    assert_eq!(ui.selected, 3);
  }

  fn test_recording_playback() -> (PathBuf, Arc<RecordingPlayback>) {
    let nonce = SystemTime::now()
      .duration_since(SystemTime::UNIX_EPOCH)
      .unwrap()
      .as_nanos();
    let path = std::env::temp_dir().join(format!(
      "tui-game-media-player-{}-{nonce}.json",
      std::process::id()
    ));
    let document = serde_json::json!({
      "schema_version": tg_core_version::MEDIA_MANIFEST_VERSION,
      "started_at": "2026-07-21T20:20:32.895Z",
      "finished_at": "2026-07-21T20:20:34.895Z",
      "frame_rate": 60,
      "canvas": { "max_width": 1, "max_height": 1 },
      "duration_us": { "active": 2_000_000, "paused": 0, "wall": 2_000_000 },
      "palette": [
        { "text": "x", "foreground": null, "background": null, "flags": 0, "continuation": false },
        { "text": "y", "foreground": null, "background": null, "flags": 0, "continuation": false }
      ],
      "initial": { "width": 1, "height": 1, "rows": [[[1, 0]]] },
      "events": [{ "time_us": 1_000_000, "size": [1, 1], "changes": [[0, 0, [1]]] }]
    });
    fs::write(&path, serde_json::to_vec(&document).unwrap()).unwrap();
    let playback = Arc::new(read_recording_playback(&path).unwrap());
    (path, playback)
  }

  #[test]
  fn media_names_follow_cross_platform_file_rules() {
    for name in ["capture", "截图 01", "capture.final"] {
      assert!(valid_media_name(name), "expected valid name: {name}");
    }
    for name in [
      "", " capture", "capture ", "a/b", "a:b", "CON", "com1.txt", ".", "..",
    ] {
      assert!(!valid_media_name(name), "expected invalid name: {name}");
    }
  }

  #[test]
  fn media_names_keep_complete_graphemes_before_the_marker() {
    let combined = "e\u{301}";
    let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
    assert_eq!(truncate_text(combined, 1), combined);
    assert_eq!(truncate_text("abc", 0), "");
    assert_eq!(truncate_text("abcdef", 3), "...");
    assert_eq!(
      truncate_text(&format!("{combined}{family}xyz"), 4),
      format!("{combined}...")
    );
    assert_eq!(
      truncate_text(&format!("{family}abcd"), 5),
      format!("{family}...")
    );
  }

  #[test]
  fn screenshot_size_uses_explicit_width_and_height_labels() {
    assert_eq!(screenshot_size_text(8, 1), "w-8 x h-1");
  }

  #[test]
  fn screenshot_size_has_two_cells_of_spacing_on_both_sides() {
    let size_width = screenshot_size_text(8, 1).width() as u16;
    let timestamp_width = "2026.07.14 22:23:57".width() as u16;
    let header = media_info_header_layout(
      Rect {
        x: 10,
        y: 0,
        width: 80,
        height: 3,
      },
      None,
      size_width,
      timestamp_width,
    );

    assert_eq!(header.size_x - (header.name_x + header.name_width), 2);
    assert_eq!(header.time_x - (header.size_x + size_width), 2);
  }

  #[test]
  fn recording_header_separates_each_field_by_two_cells() {
    let frame_rate_width = "FPS 60".width() as u16;
    let size_width = screenshot_size_text(120, 30).width() as u16;
    let timestamp_width = "2026.07.21 20:20:32".width() as u16;
    let header = media_info_header_layout(
      Rect {
        x: 10,
        y: 0,
        width: 100,
        height: 3,
      },
      Some(frame_rate_width),
      size_width,
      timestamp_width,
    );

    let frame_rate_x = header.frame_rate_x.expect("recording has an FPS field");
    assert_eq!(frame_rate_x - (header.name_x + header.name_width), 2);
    assert_eq!(header.size_x - (frame_rate_x + frame_rate_width), 2);
    assert_eq!(header.time_x - (header.size_x + size_width), 2);
  }

  #[test]
  fn recording_frame_rate_uses_the_requested_display_format() {
    assert_eq!(frame_rate_text(Some(60)), "FPS 60");
    assert_eq!(frame_rate_text(None), "FPS --");
  }

  #[test]
  fn playback_time_uses_minutes_and_zero_padded_seconds() {
    assert_eq!(playback_time_text(0), "0:00");
    assert_eq!(playback_time_text(65_900_000), "1:05");
  }

  #[test]
  fn playback_progress_uses_line_segments_and_custom_rgb_colors() {
    let options = playback_progress_options();
    assert_eq!(options.completed.ch, '─');
    assert_eq!(options.remaining.ch, '─');
    assert_eq!(options.completed.style.foreground, Some(PLAYBACK_GREEN));
    assert_eq!(options.remaining.style.foreground, Some(PLAYBACK_GRAY));
  }

  #[test]
  fn player_advances_by_elapsed_time_instead_of_rendered_frame_count() {
    let (path, playback) = test_recording_playback();
    let mut player = RecordingPlayer::new(path.clone(), playback);
    player.playing = true;

    player.update(Duration::from_millis(400));
    let Some(ComposedCell::Text(cell)) = player.frame.get(0, 0) else {
      panic!("initial frame should contain text");
    };
    assert_eq!(cell.text, "x");
    player.update(Duration::from_millis(600));
    let Some(ComposedCell::Text(cell)) = player.frame.get(0, 0) else {
      panic!("recorded event should contain text");
    };
    assert_eq!(cell.text, "y");
    assert_eq!(player.elapsed_us, 1_000_000);
    fs::remove_file(path).unwrap();
  }

  #[test]
  fn media_that_fits_is_centered_on_both_axes() {
    let text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();
    let i18n = I18nService::new();
    let mut layout = LayoutService::new();
    layout.resize_physical(120, 50);
    layout.set_developer_viewport(Rect {
      x: 0,
      y: 0,
      width: 120,
      height: 40,
    });
    let mut ui = ui_with_preview();

    let pos = ui.compute_layout(&layout, &i18n, &text_input);
    ui.prepare_scroll_box(&scroll_box, &layout, &pos);
    let visible_width = scroll_box
      .visible_content_width(&ui.objects, ui.info_scroll, &layout)
      .unwrap();
    let visible_height = scroll_box
      .visible_content_height(&ui.objects, ui.info_scroll, &layout)
      .unwrap();

    assert_eq!(ui.media_offset.0, (visible_width - 8) / 2);
    assert_eq!(ui.media_offset.1, (visible_height - 1) / 2);
  }

  #[test]
  fn screenshot_zoom_keeps_the_same_centering_rule() {
    let text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();
    let i18n = I18nService::new();
    let mut layout = LayoutService::new();
    layout.resize_physical(120, 50);
    layout.set_developer_viewport(Rect {
      x: 0,
      y: 0,
      width: 120,
      height: 50,
    });
    let mut ui = ui_with_preview();
    ui.zoomed = true;

    let pos = ui.compute_layout(&layout, &i18n, &text_input);
    ui.prepare_scroll_box(&scroll_box, &layout, &pos);
    let visible_width = scroll_box
      .visible_content_width(&ui.objects, ui.info_scroll, &layout)
      .unwrap();
    let visible_height = scroll_box
      .visible_content_height(&ui.objects, ui.info_scroll, &layout)
      .unwrap();

    assert_eq!(ui.media_offset.0, (visible_width - 8) / 2);
    assert_eq!(ui.media_offset.1, (visible_height - 1) / 2);
  }

  #[test]
  fn recording_view_reserves_one_row_for_playback_controls() {
    let hit_area = HitAreaService::new();
    let text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();
    let i18n = I18nService::new();
    let mut layout = LayoutService::new();
    layout.resize_physical(120, 50);
    let ui = MediaListUi::<TestRecordingSpec>::init(&hit_area, &text_input, &scroll_box);
    let pos = ui.compute_layout(&layout, &i18n, &text_input);

    assert_eq!(
      ui.media_view_rect(&pos).height,
      pos.right.height.saturating_sub(5)
    );
  }

  #[test]
  fn returning_focus_to_recording_starts_paused_at_zero() {
    let hit_area = HitAreaService::new();
    let text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();
    let (path, playback) = test_recording_playback();
    let mut ui = MediaListUi::<TestRecordingSpec>::init(&hit_area, &text_input, &scroll_box);
    ui.entries.push(MediaEntry {
      name: "recording".to_string(),
      path: path.clone(),
      modified: SystemTime::UNIX_EPOCH,
      version: (0, None),
      duration_us: playback.metadata().duration_us,
      info: Some(recording_info(&playback)),
      preview: None,
      recording: Some(playback),
      valid: Some(true),
    });

    ui.handle_event(&action_event("test_recording.switch"));
    let player = ui.player.as_mut().unwrap();
    player.playing = true;
    player.seek_to(1_000_000);
    ui.handle_event(&action_event("test_recording.switch"));
    let player = ui.player.as_ref().unwrap();
    assert!(!player.playing);
    assert_eq!(player.elapsed_us, 1_000_000);
    ui.handle_event(&action_event("test_recording.switch"));

    let player = ui.player.as_ref().unwrap();
    assert!(!player.playing);
    assert_eq!(player.elapsed_us, 0);
    fs::remove_file(path).unwrap();
  }

  #[test]
  fn recording_zoom_reserves_the_last_base_row_for_playback() {
    let hit_area = HitAreaService::new();
    let text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();
    let i18n = I18nService::new();
    let mut layout = LayoutService::new();
    layout.resize_physical(120, 50);
    layout.set_developer_viewport(Rect {
      x: 0,
      y: 0,
      width: 120,
      height: 50,
    });
    let (path, playback) = test_recording_playback();
    let mut ui = MediaListUi::<TestRecordingSpec>::init(&hit_area, &text_input, &scroll_box);
    ui.player = Some(RecordingPlayer::new(path.clone(), playback));
    ui.active = ActivePanel::Info;
    ui.zoomed = true;

    let pos = ui.compute_layout(&layout, &i18n, &text_input);
    let media = ui.media_view_rect(&pos);
    ui.prepare_scroll_box(&scroll_box, &layout, &pos);

    assert_eq!(media.height + 1, pos.right.height);
    assert_eq!(
      ui.playback_row_y(pos.right),
      pos.right.y + pos.right.height - 1
    );
    assert!(ui.media_offset.0 > 0);
    assert!(ui.media_offset.1 > 0);
    fs::remove_file(path).unwrap();
  }

  #[test]
  fn z_toggles_recording_zoom_after_playback_is_loaded() {
    let hit_area = HitAreaService::new();
    let text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();
    let (path, playback) = test_recording_playback();
    let mut ui = MediaListUi::<TestRecordingSpec>::init(&hit_area, &text_input, &scroll_box);
    ui.player = Some(RecordingPlayer::new(path.clone(), playback));
    ui.active = ActivePanel::Info;

    ui.handle_event(&action_event("test_recording.zoom"));
    assert!(ui.zoomed);
    ui.handle_event(&action_event("test_recording.zoom"));
    assert!(!ui.zoomed);
    fs::remove_file(path).unwrap();
  }

  #[test]
  fn focusing_the_list_pauses_recording_without_rewinding() {
    let hit_area = HitAreaService::new();
    let text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();
    let (path, playback) = test_recording_playback();
    let mut ui = MediaListUi::<TestRecordingSpec>::init(&hit_area, &text_input, &scroll_box);
    let mut player = RecordingPlayer::new(path.clone(), playback);
    player.seek_to(1_000_000);
    player.playing = true;
    ui.player = Some(player);
    ui.active = ActivePanel::Info;

    ui.handle_pointer_target(ui.list_panel_area, false);

    let player = ui.player.as_ref().unwrap();
    assert!(!player.playing);
    assert_eq!(player.elapsed_us, 1_000_000);
    fs::remove_file(path).unwrap();
  }

  #[test]
  fn right_click_shrinks_recording_zoom() {
    let hit_area = HitAreaService::new();
    let text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();
    let mut ui = MediaListUi::<TestRecordingSpec>::init(&hit_area, &text_input, &scroll_box);
    ui.zoomed = true;

    let command = ui.handle_event(&UiEvent::HitArea(HitAreaEvent::Press {
      id: ui.info_panel_area,
      button: MouseButton::Right,
      x: 0,
      y: 0,
    }));

    assert!(command.is_none());
    assert!(!ui.zoomed);
  }

  #[test]
  fn recording_export_action_contains_only_the_selected_source_path() {
    let hit_area = HitAreaService::new();
    let text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();
    let (path, playback) = test_recording_playback();
    let mut ui = MediaListUi::<TestRecordingSpec>::init(&hit_area, &text_input, &scroll_box);
    ui.entries.push(MediaEntry {
      name: "recording".to_string(),
      path: path.clone(),
      modified: SystemTime::UNIX_EPOCH,
      version: (0, None),
      duration_us: playback.metadata().duration_us,
      info: Some(recording_info(&playback)),
      preview: None,
      recording: Some(playback),
      valid: Some(true),
    });
    ui.active = ActivePanel::Info;

    assert_eq!(
      ui.handle_event(&action_event("test_recording.export")),
      Some(MediaListCommand::ExportRecording { path: path.clone() })
    );
    fs::remove_file(path).unwrap();
  }

  #[test]
  fn shared_z_binding_toggles_zoom_from_the_info_panel() {
    let mut ui = ui_with_preview();

    // The runtime delivers both same-key actions; only the active panel's owner acts.
    assert!(ui.handle_event(&action_event("test.order")).is_none());
    assert!(ui.handle_event(&action_event("test.zoom")).is_none());
    assert!(ui.zoomed);

    assert!(ui.handle_event(&action_event("test.order")).is_none());
    assert!(ui.handle_event(&action_event("test.zoom")).is_none());
    assert!(!ui.zoomed);

    ui.active = ActivePanel::List;
    let ascending = ui.ascending;
    assert!(ui.handle_event(&action_event("test.order")).is_none());
    assert!(ui.handle_event(&action_event("test.zoom")).is_none());
    assert_ne!(ui.ascending, ascending);
    assert!(!ui.zoomed);
  }

  #[test]
  fn shared_d_action_deletes_from_list_and_scrolls_from_info() {
    let mut ui = ui_with_preview();
    ui.active = ActivePanel::List;
    assert_eq!(
      ui.handle_event(&action_event("test.del")),
      Some(MediaListCommand::RequestDelete {
        path: PathBuf::from("capture.json"),
      })
    );
    assert_eq!(ui.handle_event(&action_event("test.scroll_right")), None);

    ui.active = ActivePanel::Info;
    assert_eq!(ui.handle_event(&action_event("test.del")), None);
    assert_eq!(
      ui.handle_event(&action_event("test.scroll_right")),
      Some(MediaListCommand::ScrollInfo { dx: 3, dy: 0 })
    );
  }

  #[test]
  fn search_submit_cancel_and_narrow_layout_keep_focus_and_bounds() {
    let hit_area = HitAreaService::new();
    let mut text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();
    let mut ui = MediaListUi::<TestSpec>::init(&hit_area, &text_input, &scroll_box);
    ui.focus_search(&mut text_input);
    assert!(text_input.is_active());
    assert_eq!(
      ui.handle_event(&UiEvent::TextInput(TextInputEvent::Submit {
        id: ui.search_input,
        value: "capture".to_string(),
      })),
      Some(MediaListCommand::BlurSearch)
    );
    ui.blur_search(&mut text_input);
    assert!(!text_input.is_active());
    ui.focus_search(&mut text_input);
    assert_eq!(
      ui.handle_event(&UiEvent::TextInput(TextInputEvent::Cancel {
        id: ui.search_input,
        value: "capture".to_string(),
      })),
      Some(MediaListCommand::BlurSearch)
    );

    let i18n = I18nService::new();
    let mut layout = LayoutService::new();
    layout.resize_physical(20, 8);
    layout.set_developer_viewport(Rect {
      x: 0,
      y: 0,
      width: 5,
      height: 8,
    });
    ui.entries.push(MediaEntry {
      name: "capture".to_string(),
      path: PathBuf::from("capture.json"),
      modified: SystemTime::UNIX_EPOCH,
      version: (0, None),
      duration_us: 0,
      info: None,
      preview: None,
      recording: None,
      valid: Some(true),
    });
    let pos = ui.compute_layout(&layout, &i18n, &text_input);
    assert!(pos.search.width <= pos.left.width);
    assert!(pos.list.width <= pos.left.width);
    assert!(pos.left.x + pos.left.width <= layout.developer_width());
    assert!(pos.right.x + pos.right.width <= layout.developer_width());
    assert!(pos.left.y + pos.left.height <= layout.developer_height());
    assert!(pos.right.y + pos.right.height <= layout.developer_height());
  }

  #[test]
  fn zoom_mode_ignores_back_and_panel_switch_actions() {
    let mut ui = ui_with_preview();
    ui.zoomed = true;

    assert!(ui.handle_event(&action_event("test.back")).is_none());
    assert!(ui.handle_event(&action_event("test.switch")).is_none());
    assert!(ui.zoomed);
    assert_eq!(ui.active, ActivePanel::Info);
  }

  #[test]
  fn entering_media_list_resets_child_view_state() {
    let mut ui = ui_with_preview();
    let mut text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();
    let layout = LayoutService::new();
    ui.focus_search(&mut text_input);
    ui.search = "query".to_string();
    ui.renaming = Some("capture".to_string());
    ui.pending_delete = Some(PathBuf::from("capture.json"));
    ui.pending_notice = Some(MediaListNotice::ClearRenameError);
    ui.zoomed = true;
    ui.ascending = false;
    ui.sort_field = SortField::Time;

    ui.reset_for_entry(&mut text_input, &scroll_box, &layout);

    assert_eq!(ui.active, ActivePanel::List);
    assert!(!ui.zoomed);
    assert!(ui.ascending);
    assert_eq!(ui.sort_field, SortField::Name);
    assert_eq!(ui.selected, 0);
    assert!(ui.search.is_empty());
    assert!(ui.renaming.is_none());
    assert!(ui.pending_delete.is_none());
    assert!(ui.pending_notice.is_none());
    assert!(!text_input.is_active());
    assert_eq!(
      scroll_box.scroll_position(&ui.objects, ui.list_scroll),
      Some((0, 0))
    );
    assert_eq!(
      scroll_box.scroll_position(&ui.objects, ui.info_scroll),
      Some((0, 0))
    );
  }

  fn test_entry(name: &str) -> MediaEntry {
    MediaEntry {
      name: name.to_string(),
      path: PathBuf::from(format!("{name}.json")),
      modified: SystemTime::UNIX_EPOCH,
      version: (0, None),
      duration_us: 0,
      info: None,
      preview: None,
      recording: None,
      valid: Some(true),
    }
  }

  #[test]
  fn hot_update_keeps_selection_by_path_and_clamps_removed_selection() {
    let hit_area = HitAreaService::new();
    let text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();
    let mut ui = MediaListUi::<TestSpec>::init(&hit_area, &text_input, &scroll_box);
    ui.entries = vec![test_entry("alpha"), test_entry("beta"), test_entry("gamma")];
    ui.selected = 1;

    ui.merge_entries(vec![test_entry("gamma"), test_entry("alpha")]);
    assert_eq!(ui.filtered_entries().len(), 2);
    assert_eq!(ui.selected, 1);
    assert_eq!(ui.filtered_entries()[ui.selected].name, "gamma");

    ui.selected = 0;
    ui.merge_entries(vec![test_entry("alpha"), test_entry("delta")]);
    assert_eq!(ui.selected, 0);
    assert_eq!(ui.filtered_entries()[ui.selected].name, "alpha");
  }

  #[test]
  fn focus_loss_releases_media_pointer_capture_without_stale_click() {
    let hit_area = HitAreaService::new();
    let mut text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();
    let mut ui = MediaListUi::<TestSpec>::init(&hit_area, &text_input, &scroll_box);
    ui.entries = vec![test_entry("capture-a"), test_entry("capture-b")];
    let mut layout = LayoutService::new();
    layout.resize_physical(40, 10);
    let pos = MediaListLayout {
      left: Rect {
        x: 1,
        y: 1,
        width: 16,
        height: 5,
      },
      right: Rect::default(),
      search: Rect::default(),
      sort_y: 2,
      list: Rect {
        x: 2,
        y: 4,
        width: 14,
        height: 2,
      },
      hint_y: 9,
      hint_lines: Vec::new(),
    };
    let mut canvas = CanvasService::new();
    let mut render = RenderService::new();
    let i18n = I18nService::new();
    ui.prepare_scroll_box(&scroll_box, &layout, &pos);
    canvas.begin_frame(&layout);
    ui.objects.prepare_canvas(&mut canvas, &layout);
    ui.draw_entries(&mut render, &mut canvas, &layout, &i18n, &hit_area, &pos);
    ui.register_entry_areas(&mut canvas, &layout, &hit_area, &scroll_box, &pos);
    let mouse = |kind| MouseEvent {
      kind,
      button: Some(MouseButton::Left),
      scroll: None,
      x: pos.list.x + 1,
      y: pos.list.y + 1,
    };

    assert!(hit_area.route_mouse_event(
      &mut ui.objects,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Press),
    ));
    while ui.objects.pop_event().is_some() {}
    hit_area.focus_lost(&mut ui.objects);
    assert!(hit_area.route_mouse_event(
      &mut ui.objects,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Release),
    ));
    let mut stale_click = false;
    while let Some(event) = ui.objects.pop_event() {
      stale_click |= matches!(event, UiEvent::HitArea(HitAreaEvent::Click { .. }));
      ui.handle_event(&event);
    }
    assert!(
      !stale_click,
      "focus loss must clear captured press before release"
    );

    assert!(hit_area.route_mouse_event(
      &mut ui.objects,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Press),
    ));
    assert!(hit_area.route_mouse_event(
      &mut ui.objects,
      &mut text_input,
      &canvas,
      mouse(MouseEventKind::Release),
    ));
    let mut fresh_click = false;
    while let Some(event) = ui.objects.pop_event() {
      fresh_click |= matches!(event, UiEvent::HitArea(HitAreaEvent::Click { .. }));
      ui.handle_event(&event);
    }
    assert!(fresh_click, "a fresh press after focus regain still clicks");
    assert_eq!(ui.selected, 1);
  }

  #[test]
  fn zoom_mode_uses_the_full_base_area_above_its_dynamic_hints() {
    let hit_area = HitAreaService::new();
    let text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();
    let i18n = I18nService::new();
    let mut layout = LayoutService::new();
    layout.resize_physical(120, 50);
    layout.set_developer_viewport(Rect {
      x: 4,
      y: 2,
      width: 100,
      height: 40,
    });
    let mut ui = MediaListUi::<TestSpec>::init(&hit_area, &text_input, &scroll_box);
    ui.entries.push(MediaEntry {
      name: "capture".to_string(),
      path: PathBuf::from("capture.json"),
      modified: SystemTime::UNIX_EPOCH,
      version: (0, None),
      duration_us: 0,
      info: Some(MediaInfo {
        width: 100,
        height: 50,
        timestamp: String::new(),
        frame_rate: None,
      }),
      preview: Some(ScreenshotPreview {
        width: 100,
        height: 50,
        timestamp: String::new(),
        cells: Vec::new(),
      }),
      recording: None,
      valid: Some(true),
    });
    ui.zoomed = true;

    let pos = ui.compute_layout(&layout, &i18n, &text_input);
    ui.prepare_scroll_box(&scroll_box, &layout, &pos);

    assert_eq!((pos.right.x, pos.right.y, pos.right.width), (4, 2, 100));
    assert_eq!(
      pos.right.height + pos.hint_lines.len() as u16,
      layout.developer_height()
    );
    assert_eq!(
      scroll_box.rect(&ui.objects, ui.info_scroll),
      Some(Rect {
        x: 0,
        y: 0,
        width: pos.right.width,
        height: pos.right.height,
      })
    );
    assert_eq!(
      scroll_box.max_scroll_x(&ui.objects, ui.info_scroll, &layout),
      Some(1)
    );
  }

  #[test]
  fn copy_action_rebuilds_the_cached_screenshot_frame() {
    let mut ui = ui_with_preview();

    let Some(MediaListCommand::CopyScreenshot { frame, rect, rich }) =
      ui.handle_event(&action_event("test.copy"))
    else {
      panic!("copy action should emit a screenshot copy command");
    };

    assert!(!rich);
    assert_eq!((frame.width(), frame.height()), (8, 1));
    assert_eq!((rect.width, rect.height), (8, 1));
  }

  #[test]
  fn persisted_crop_round_trips_through_list_preview_and_copy() {
    let root = std::env::temp_dir().join(format!(
      "tg-screenshot-preview-{}-{}",
      std::process::id(),
      SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos(),
    ));
    let mut log = LogService::new();
    let storage = StorageService::new(root.clone(), &mut log).unwrap();
    let mut original = ComposedFrame::new(6, 4);
    let style = TextStyle {
      foreground: Some(TextColor::Rgb {
        r: 40,
        g: 100,
        b: 230,
      }),
      background: Some(TextColor::Transparent),
      bold: true,
      ..TextStyle::default()
    };
    original.set(
      1,
      2,
      ComposedCell::Text(CanvasCell::styled("界", style.clone())),
    );
    original.set(2, 2, ComposedCell::Text(CanvasCell::continuation()));
    original.set(
      3,
      2,
      ComposedCell::Text(CanvasCell::styled("X", TextStyle::default())),
    );
    original.set(4, 2, ComposedCell::Text(CanvasCell::styled("界", style)));
    original.set(5, 2, ComposedCell::Text(CanvasCell::continuation()));
    let selection = ScreenshotRect {
      x: 1,
      y: 2,
      width: 4,
      height: 1,
    };
    let path = ScreenshotService::new()
      .write_json(&storage, &original, selection, None, &mut log)
      .expect("persist screenshot");
    let preview = load_screenshot_preview(&path).expect("read media list preview");
    let (frame, rect) = preview.frame_and_rect();
    assert_eq!(
      ScreenshotService::plain_text(&frame, rect),
      ScreenshotService::plain_text(&original, selection)
    );
    assert_eq!(
      ScreenshotService::rich_text(&frame, rect),
      ScreenshotService::rich_text(&original, selection)
    );
    assert_eq!((rect.width, rect.height), (4, 1));
    let fonts = root.join("assets/fonts");
    fs::create_dir_all(&fonts).unwrap();
    fs::copy(
      PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/fonts/mmo.ttf"),
      fonts.join("mmo.ttf"),
    )
    .unwrap();
    let rasterizer = tg_service_screenshot::TerminalFrameRasterizer::load(&[], &root).unwrap();
    let scale = tg_service_storage::RecordingPixelScale::default();
    let original_pixels = rasterizer
      .render(&original, selection, scale, |_, _| true)
      .unwrap();
    let preview_pixels = rasterizer.render(&frame, rect, scale, |_, _| true).unwrap();
    assert_eq!(preview_pixels, original_pixels);
    let mut invalid = ScreenshotService::read_json(&path).unwrap();
    invalid["rich_text"][0][1]["x"] = serde_json::json!(1);
    let invalid_path = path.with_file_name("overlapping_cells.json");
    fs::write(&invalid_path, serde_json::to_vec(&invalid).unwrap()).unwrap();
    assert!(load_screenshot_preview(&invalid_path).is_none());
    fs::remove_dir_all(root).unwrap();
  }
}
