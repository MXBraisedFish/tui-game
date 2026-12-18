//! Presented-frame recording, synchronized audio capture, and timeline playback.
//!
//! # Examples
//!
//! ```rust
//! use tg_service_recording::{RecordingService, RecordingState};
//!
//! let mut recording = RecordingService::new();
//! assert_eq!(recording.state(), RecordingState::Stopped);
//! assert!(!recording.pause());
//! ```

pub mod media;

use std::{
  fs,
  io::Read,
  path::{Path, PathBuf},
  time::{Duration, Instant},
};
use tg_service_async::AsyncRuntime;

use chrono::{Local, SecondsFormat};
use crossbeam_channel::Sender;
use serde::{Deserialize, Serialize};

use std::{io::Write, sync::Arc};
use tg_core_atomic_fs::atomic_replace_with;

const MAX_CELLS: usize = 1_048_576;
const MAX_BYTES: u64 = 128 << 20;
const MAX_EVENTS: usize = 500_000;
const MAX_PALETTE: usize = 262_144;

#[derive(Default)]
struct Palette {
  cells: Vec<RecordedCell>,
  index: std::collections::HashMap<RecordedCell, u32>,
  bytes: usize,
  overflow: bool,
}
impl Palette {
  fn new() -> Self {
    Self {
      cells: vec![RecordedCell::empty()],
      ..Self::default()
    }
  }
}

use tg_core_audio::{AudioAsyncEvent, AudioCaptureId};
use tg_core_style::{CanvasCell, ComposedCell, ComposedFrame, TerminalColor, TextColor};
use tg_core_version::MEDIA_MANIFEST_VERSION;
use tg_service_async::TaskId;
use tg_service_storage::StorageService;

/// The idle, recording, paused, or finalizing recording lifecycle state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RecordingState {
  /// The operation is stopped.
  #[default]
  Stopped,
  /// The operation is recording.
  Recording,
  /// The operation is paused.
  Paused,
  /// The operation is finalizing.
  Finalizing,
}

/// A retained copy of recording data for later inspection or replay.
///
/// # Fields
///
/// * `state` - The recording state carried by this recording snapshot.
/// * `active_duration` - The active duration represented as a duration.
/// * `wall_duration` - The wall duration represented as a duration.
/// * `paused_duration` - The paused duration represented as a duration.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RecordingSnapshot {
  /// The recording state carried by this recording snapshot.
  pub state: RecordingState,
  /// The active duration represented as a duration.
  pub active_duration: Duration,
  /// The wall duration represented as a duration.
  pub wall_duration: Duration,
  /// The paused duration represented as a duration.
  pub paused_duration: Duration,
}

/// The persisted recording playback description needed before its content is loaded.
///
/// # Fields
///
/// * `started_at` - The started at.
/// * `frame_rate` - The frame rate.
/// * `max_width` - The max width in terminal columns.
/// * `max_height` - The max height in terminal rows.
/// * `duration_us` - The duration in microseconds.
/// * `audio` - The audio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordingPlaybackMetadata {
  /// The started at.
  pub started_at: String,
  /// The frame rate.
  pub frame_rate: u16,
  /// The max width in terminal columns.
  pub max_width: u16,
  /// The max height in terminal rows.
  pub max_height: u16,
  /// The duration in microseconds.
  pub duration_us: u64,
  /// The audio.
  pub audio: Option<RecordingAudioMetadata>,
}

/// The persisted recording audio description needed before its content is loaded.
///
/// # Fields
///
/// * `path` - The filesystem path to read, write, or resolve.
/// * `sample_rate` - The sample rate.
/// * `channels` - The channels.
/// * `duration_us` - The duration in microseconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordingAudioMetadata {
  /// The filesystem path to read, write, or resolve.
  pub path: PathBuf,
  /// The sample rate.
  pub sample_rate: u32,
  /// The channels.
  pub channels: u16,
  /// The duration in microseconds.
  pub duration_us: u64,
}

/// The recording playback representation used by this module.
#[derive(Clone, Debug)]
pub struct RecordingPlayback {
  metadata: RecordingPlaybackMetadata,
  palette: Vec<ComposedCell>,
  initial: PlaybackInitialFrame,
  events: Vec<PlaybackFrameEvent>,
}

#[derive(Clone, Debug, Deserialize)]
struct PlaybackDocument {
  schema_version: u32,
  started_at: String,
  frame_rate: u16,
  canvas: PlaybackCanvas,
  duration_us: PlaybackDurations,
  #[serde(default)]
  audio: Option<PlaybackAudio>,
  palette: Vec<PlaybackCell>,
  initial: PlaybackInitialFrame,
  events: Vec<PlaybackFrameEvent>,
}

#[derive(Clone, Debug, Deserialize)]
struct PlaybackHeader {
  schema_version: u32,
  started_at: String,
  frame_rate: u16,
  canvas: PlaybackCanvas,
  duration_us: PlaybackDurations,
  #[serde(default)]
  audio: Option<PlaybackAudio>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
struct PlaybackCanvas {
  max_width: u16,
  max_height: u16,
}

#[derive(Clone, Copy, Debug, Deserialize)]
struct PlaybackDurations {
  active: u64,
}

#[derive(Clone, Debug, Deserialize)]
struct PlaybackAudio {
  file: String,
  codec: String,
  sample_rate: u32,
  channels: u16,
  duration_us: u64,
}

#[derive(Clone, Debug, Deserialize)]
struct PlaybackInitialFrame {
  width: u16,
  height: u16,
  rows: Vec<Vec<(u32, u32)>>,
}

#[derive(Clone, Debug, Deserialize)]
struct PlaybackFrameEvent {
  time_us: u64,
  size: [u16; 2],
  changes: Vec<(u16, u16, Vec<u32>)>,
}

#[derive(Clone, Debug, Deserialize)]
struct PlaybackCell {
  text: String,
  foreground: Option<PlaybackColor>,
  background: Option<PlaybackColor>,
  #[serde(default)]
  flags: u16,
  #[serde(default)]
  continuation: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
enum PlaybackColor {
  Terminal(String),
  Rgb([u8; 3]),
  ForceRgb([u8; 3]),
  Transparent,
}

/// The inputs of an asynchronous recording operation.
#[derive(Clone, Debug)]
pub struct RecordingTask {
  document: RecordingDocument,
  path: PathBuf,
}

impl RecordingTask {
  /// Return the current path.
  pub(crate) fn path(&self) -> &Path {
    &self.path
  }
}

/// A recording async event payload queued for its owning consumer.
#[derive(Clone, Debug)]
pub enum RecordingAsyncEvent {
  /// A saved notification delivered to the owning consumer.
  Saved {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
  },
  /// A failed notification delivered to the owning consumer.
  Failed {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The error.
    error: String,
  },
}

/// The public entry point for recording operations.
pub struct RecordingService {
  state: RecordingState,
  session: Option<RecordingSession>,
  finalizing_task: Option<TaskId>,
  finalizing_audio_path: Option<PathBuf>,
  pending_document: Option<PendingRecordingDocument>,
  last_snapshot: RecordingSnapshot,
  last_presented_frame: Option<Arc<ComposedFrame>>,
}

struct RecordingSession {
  started_at: String,
  frame_rate: Option<u16>,
  started_instant: Instant,
  active_before_run: Duration,
  run_started: Instant,
  paused_duration: Duration,
  pause_started: Option<Instant>,
  path: PathBuf,
  last_frame: Arc<ComposedFrame>,
  next_sample: Duration,
  pending: bool,
  event_bytes: usize,
  full: bool,
  max_width: u16,
  max_height: u16,
  palette: Palette,
  initial: RecordedInitialFrame,
  events: Vec<RecordedFrameEvent>,
  audio_capture: Option<AudioCaptureId>,
  audio_path: PathBuf,
}

struct PendingRecordingDocument {
  capture_id: AudioCaptureId,
  document: RecordingDocument,
  path: PathBuf,
}

#[derive(Clone, Debug, Serialize)]
struct RecordingDocument {
  schema_version: u32,
  started_at: String,
  finished_at: String,
  #[serde(skip_serializing_if = "Option::is_none")]
  frame_rate: Option<u16>,
  canvas: RecordedCanvas,
  duration_us: RecordedDurations,
  #[serde(skip_serializing_if = "Option::is_none")]
  audio: Option<RecordedAudio>,
  palette: Vec<RecordedCell>,
  initial: RecordedInitialFrame,
  events: Vec<RecordedFrameEvent>,
}

#[derive(Clone, Debug, Serialize)]
struct RecordedCanvas {
  max_width: u16,
  max_height: u16,
}

#[derive(Clone, Debug, Serialize)]
struct RecordedDurations {
  active: u64,
  paused: u64,
  wall: u64,
}

#[derive(Clone, Debug, Serialize)]
struct RecordedAudio {
  file: String,
  codec: &'static str,
  sample_rate: u32,
  channels: u16,
  duration_us: u64,
}

#[derive(Clone, Debug, Serialize)]
struct RecordedInitialFrame {
  width: u16,
  height: u16,
  rows: Vec<Vec<(u32, u32)>>,
}

#[derive(Clone, Debug, Serialize)]
struct RecordedFrameEvent {
  time_us: u64,
  size: [u16; 2],
  changes: Vec<(u16, u16, Vec<u32>)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
struct RecordedCell {
  text: String,
  #[serde(skip_serializing_if = "Option::is_none")]
  foreground: Option<RecordedColor>,
  #[serde(skip_serializing_if = "Option::is_none")]
  background: Option<RecordedColor>,
  #[serde(skip_serializing_if = "is_zero")]
  flags: u16,
  #[serde(skip_serializing_if = "is_false")]
  continuation: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
enum RecordedColor {
  Terminal(&'static str),
  Rgb([u8; 3]),
  ForceRgb([u8; 3]),
  Transparent,
}

fn is_zero(value: &u16) -> bool {
  *value == 0
}

fn is_false(value: &bool) -> bool {
  !*value
}

impl RecordingService {
  /// Create a recording service with its initial state.
  pub fn new() -> Self {
    Self {
      state: RecordingState::Stopped,
      session: None,
      finalizing_task: None,
      finalizing_audio_path: None,
      pending_document: None,
      last_snapshot: RecordingSnapshot::default(),
      last_presented_frame: None,
    }
  }

  /// Return the state for the addressed object.
  pub fn state(&self) -> RecordingState {
    self.state
  }

  /// Return the snapshot for the addressed object.
  pub fn snapshot(&self) -> RecordingSnapshot {
    let Some(session) = &self.session else {
      return RecordingSnapshot {
        state: self.state,
        ..self.last_snapshot
      };
    };
    let now = Instant::now();
    let active = session.active_duration(now, self.state);
    let paused = session.paused_duration(now, self.state);
    RecordingSnapshot {
      state: self.state,
      active_duration: active,
      wall_duration: now.saturating_duration_since(session.started_instant),
      paused_duration: paused,
    }
  }

  /// Report whether this recording service is recording.
  pub fn is_recording(&self) -> bool {
    self.state == RecordingState::Recording
  }

  /// Report whether this recording service is paused.
  pub fn is_paused(&self) -> bool {
    self.state == RecordingState::Paused
  }

  /// Start the recording state addressed by this operation.
  ///
  /// # Arguments
  ///
  /// * `initial` - The initial.
  /// * `frame_rate` - The frame rate.
  /// * `storage` - The deployment-relative storage service.
  pub fn start(
    &mut self,
    initial: ComposedFrame,
    frame_rate: Option<u16>,
    storage: &StorageService,
  ) -> bool {
    if self.state != RecordingState::Stopped
      || initial.width() == 0
      || initial.height() == 0
      || usize::from(initial.width()) * usize::from(initial.height()) > MAX_CELLS
    {
      return false;
    }
    let now = Instant::now();
    let timestamp = Local::now();
    let started_at = timestamp.to_rfc3339_opts(SecondsFormat::Millis, true);
    let filename = timestamp.format("%Y%m%d_%H%M%S_%3f.json").to_string();
    let path = storage.recording_cache_dir_path().join(filename);
    let audio_path = path.with_extension("audio.wav");
    let mut palette = Palette::new();
    let recorded_initial = encode_initial(&initial, &mut palette);
    if palette.overflow || palette.cells.len() > MAX_PALETTE || palette.bytes > 32 << 20 {
      return false;
    }
    self.session = Some(RecordingSession {
      started_at,
      frame_rate,
      started_instant: now,
      active_before_run: Duration::ZERO,
      run_started: now,
      paused_duration: Duration::ZERO,
      pause_started: None,
      path,
      max_width: initial.width(),
      max_height: initial.height(),
      last_frame: Arc::new(initial),
      next_sample: sample_period(frame_rate),
      pending: false,
      event_bytes: 0,
      full: false,
      palette,
      initial: recorded_initial,
      events: Vec::new(),
      audio_capture: None,
      audio_path,
    });
    self.state = RecordingState::Recording;
    true
  }

  /// Return the audio output path reserved for the active recording.
  pub fn pending_audio_path(&self) -> Option<PathBuf> {
    self
      .session
      .as_ref()
      .filter(|_| self.state == RecordingState::Recording)
      .map(|session| session.audio_path.clone())
  }

  /// Associate an audio capture with the active recording.
  pub fn attach_audio_capture(&mut self, capture_id: AudioCaptureId) -> bool {
    let Some(session) = self.session.as_mut() else {
      return false;
    };
    if self.state != RecordingState::Recording || session.audio_capture.is_some() {
      return false;
    }
    session.audio_capture = Some(capture_id);
    true
  }

  /// Return the current audio capture.
  pub fn audio_capture(&self) -> Option<AudioCaptureId> {
    self
      .session
      .as_ref()
      .and_then(|session| session.audio_capture)
  }

  /// Remove and return the audio capture associated with the recording.
  pub fn detach_audio_capture(&mut self, capture_id: AudioCaptureId) -> bool {
    let Some(session) = self.session.as_mut() else {
      return false;
    };
    if session.audio_capture != Some(capture_id) {
      return false;
    }
    session.audio_capture = None;
    true
  }

  /// Pause the recording state addressed by this operation.
  pub fn pause(&mut self) -> bool {
    if self.state != RecordingState::Recording {
      return false;
    }
    let now = Instant::now();
    self.flush_pending(now);
    if let Some(session) = &mut self.session {
      session.active_before_run = session
        .active_before_run
        .saturating_add(now.saturating_duration_since(session.run_started));
      session.pause_started = Some(now);
    }
    self.state = RecordingState::Paused;
    true
  }

  /// Resume the recording state addressed by this operation.
  pub fn resume(&mut self) -> bool {
    if self.state != RecordingState::Paused {
      return false;
    }
    let now = Instant::now();
    if let Some(session) = &mut self.session {
      if let Some(paused_at) = session.pause_started.take() {
        session.paused_duration = session
          .paused_duration
          .saturating_add(now.saturating_duration_since(paused_at));
      }
      session.run_started = now;
      session.next_sample = session.active_before_run;
    }
    self.state = RecordingState::Recording;
    true
  }

  /// Stop the recording state addressed by this operation.
  pub fn stop<
    E: From<RecordingAsyncEvent> + From<tg_service_async::TaskStatusEvent> + Send + 'static,
  >(
    &mut self,
    async_runtime: &AsyncRuntime<E>,
  ) -> bool {
    if !matches!(
      self.state,
      RecordingState::Recording | RecordingState::Paused
    ) {
      return false;
    }
    let now = Instant::now();
    self.flush_pending(now);
    let previous_state = self.state;
    let Some(session) = self.session.take() else {
      self.state = RecordingState::Stopped;
      return false;
    };
    let active = session.active_duration(now, previous_state);
    let paused = session.paused_duration(now, previous_state);
    let wall = now.saturating_duration_since(session.started_instant);
    self.last_snapshot = RecordingSnapshot {
      state: RecordingState::Finalizing,
      active_duration: active,
      wall_duration: wall,
      paused_duration: paused,
    };
    let document = RecordingDocument {
      schema_version: MEDIA_MANIFEST_VERSION,
      started_at: session.started_at,
      finished_at: Local::now().to_rfc3339_opts(SecondsFormat::Millis, true),
      frame_rate: session.frame_rate,
      canvas: RecordedCanvas {
        max_width: session.max_width,
        max_height: session.max_height,
      },
      duration_us: RecordedDurations {
        active: duration_us(active),
        paused: duration_us(paused),
        wall: duration_us(wall),
      },
      audio: None,
      palette: session.palette.cells,
      initial: session.initial,
      events: session.events,
    };
    if let Some(capture_id) = session.audio_capture {
      self.pending_document = Some(PendingRecordingDocument {
        capture_id,
        document,
        path: session.path,
      });
    } else {
      self.submit_document(document, session.path, async_runtime);
    }
    self.state = RecordingState::Finalizing;
    true
  }

  /// Apply audio-capture completion or failure to the owning recording.
  pub fn handle_audio_event<
    E: From<RecordingAsyncEvent> + From<tg_service_async::TaskStatusEvent> + Send + 'static,
  >(
    &mut self,
    event: &AudioAsyncEvent,
    async_runtime: &AsyncRuntime<E>,
  ) {
    let capture_id = match event {
      AudioAsyncEvent::CaptureSaved { capture_id, .. }
      | AudioAsyncEvent::CaptureFailed { capture_id, .. } => *capture_id,
      _ => return,
    };
    if self
      .session
      .as_ref()
      .is_some_and(|session| session.audio_capture == Some(capture_id))
    {
      let _ = self.detach_audio_capture(capture_id);
      return;
    }
    let Some(pending) = self.pending_document.take() else {
      return;
    };
    if pending.capture_id != capture_id {
      self.pending_document = Some(pending);
      return;
    }
    let mut pending = pending;
    if let AudioAsyncEvent::CaptureSaved {
      path,
      sample_rate,
      channels,
      duration,
      ..
    } = event
      && path == &pending.path.with_extension("audio.wav")
      && let Some(file) = path.file_name().and_then(|file| file.to_str())
    {
      pending.document.audio = Some(RecordedAudio {
        file: file.to_string(),
        codec: "pcm_s16le",
        sample_rate: *sample_rate,
        channels: *channels,
        duration_us: duration_us(*duration),
      });
    }
    self.submit_document(pending.document, pending.path, async_runtime);
  }

  fn submit_document<
    E: From<RecordingAsyncEvent> + From<tg_service_async::TaskStatusEvent> + Send + 'static,
  >(
    &mut self,
    document: RecordingDocument,
    path: PathBuf,
    async_runtime: &AsyncRuntime<E>,
  ) {
    self.finalizing_audio_path = document
      .audio
      .as_ref()
      .map(|audio| path.with_file_name(&audio.file));
    let task_id = async_runtime.submit(RecordingTask { document, path });
    self.finalizing_task = Some(task_id);
  }

  /// Append the presented composed frame to the recording timeline when capture is active.
  pub fn capture_presented_frame(&mut self, frame: &ComposedFrame) {
    let frame = Arc::new(frame.clone());
    if self.state == RecordingState::Recording
      && let Some(session) = &mut self.session
    {
      let active = session.active_duration(Instant::now(), self.state);
      session.sample(&frame, active, false);
    }
    self.last_presented_frame = Some(frame);
  }

  fn flush_pending(&mut self, now: Instant) {
    if let Some(session) = &mut self.session
      && session.pending
      && let Some(frame) = self.last_presented_frame.as_ref()
    {
      session.sample(frame, session.active_duration(now, self.state), true);
    }
  }

  /// Report when the current segment needs finalization before accepting more frames.
  pub fn segment_full(&self) -> bool {
    self.session.as_ref().is_some_and(|session| session.full)
  }

  /// Capture the most recently presented frame using the requested scope or selection.
  pub fn capture_last_frame(&self) -> Option<ComposedFrame> {
    self.last_presented_frame.as_deref().cloned()
  }

  /// Apply a matching asynchronous completion event to recording state.
  pub fn handle_engine_event(&mut self, event: &RecordingAsyncEvent) {
    let task_id = match event {
      RecordingAsyncEvent::Saved { task_id, .. } | RecordingAsyncEvent::Failed { task_id, .. } => {
        *task_id
      }
    };
    if self.finalizing_task == Some(task_id) {
      if matches!(event, RecordingAsyncEvent::Failed { .. })
        && let Some(audio_path) = self.finalizing_audio_path.take()
      {
        let _ = fs::remove_file(audio_path);
      }
      self.finalizing_audio_path = None;
      self.finalizing_task = None;
      self.state = RecordingState::Stopped;
    }
  }
}

impl Default for RecordingService {
  fn default() -> Self {
    Self::new()
  }
}

/// Read and validate recording metadata without decoding its entire frame timeline.
pub fn load_recording_playback_metadata(path: &Path) -> Option<RecordingPlaybackMetadata> {
  const PALETTE_FIELD: &[u8] = b"\"palette\"";

  let mut file = fs::File::open(path).ok()?;
  let mut bytes = Vec::new();
  let mut chunk = [0u8; 4096];
  let palette_index = loop {
    let read = file.read(&mut chunk).ok()?;
    if read == 0 {
      return None;
    }
    if bytes.len() + read > 64 * 1024 {
      return None;
    }
    let start = bytes.len().saturating_sub(PALETTE_FIELD.len() - 1);
    bytes.extend_from_slice(&chunk[..read]);
    if let Some(index) = bytes[start..]
      .windows(PALETTE_FIELD.len())
      .position(|window| window == PALETTE_FIELD)
    {
      break start + index;
    }
  };
  bytes.truncate(palette_index);
  while bytes.last().is_some_and(|byte| byte.is_ascii_whitespace()) {
    bytes.pop();
  }
  if bytes.last() == Some(&b',') {
    bytes.pop();
  }
  bytes.push(b'}');

  let header: PlaybackHeader = serde_json::from_slice(&bytes).ok()?;
  playback_metadata(
    path,
    header.schema_version,
    header.started_at,
    header.frame_rate,
    header.canvas,
    header.duration_us,
    header.audio,
  )
  .ok()
}

/// Load a recording's initial frame and validated timeline for playback.
pub fn load_recording_playback(path: &Path) -> Option<RecordingPlayback> {
  read_recording_playback(path).ok()
}

/// A playback read failure that can be reported without exposing the recording contents.
#[derive(Debug, PartialEq, Eq)]
pub enum PlaybackReadError {
  /// A file operation failed.
  Io(std::io::ErrorKind),
  /// The document did not conform to the JSON schema at this line and column.
  Json { line: usize, column: usize },
  /// The media version is unsupported.
  Version(u32),
  /// A recording field contains an invalid value.
  Field(String),
  /// A palette index is out of bounds.
  Index(String),
  /// A timeline event is out of time order or beyond the recording duration.
  Timing(usize),
  /// The named recording field exceeds a resource limit.
  Limit(&'static str),
}

impl std::fmt::Display for PlaybackReadError {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      Self::Io(kind) => write!(f, "recording I/O: {kind}"),
      Self::Json { line, column } => write!(f, "recording JSON: line {line}, column {column}"),
      Self::Version(version) => write!(f, "recording schema_version {version} is unsupported"),
      Self::Field(field) => write!(f, "invalid recording field {field}"),
      Self::Index(field) => write!(f, "recording palette index out of bounds at {field}"),
      Self::Timing(event) => write!(f, "invalid recording time at events[{event}].time_us"),
      Self::Limit(field) => write!(f, "recording limit exceeded at {field}"),
    }
  }
}

impl std::error::Error for PlaybackReadError {}

/// Read a recording and distinguish I/O, format, and timeline failures.
///
/// # Errors
///
/// Return a classified error if the file cannot be read or its metadata, palette,
/// or timeline fails validation.
pub fn read_recording_playback(path: &Path) -> Result<RecordingPlayback, PlaybackReadError> {
  let io_error = |error: std::io::Error| PlaybackReadError::Io(error.kind());
  let file = fs::File::open(path).map_err(io_error)?;
  if file.metadata().map_err(io_error)?.len() > MAX_BYTES {
    return Err(PlaybackReadError::Limit("file size"));
  }
  let document: PlaybackDocument =
    serde_json::from_reader(std::io::BufReader::new(file.take(MAX_BYTES))).map_err(|error| {
      match error.io_error_kind() {
        Some(kind) => PlaybackReadError::Io(kind),
        None => PlaybackReadError::Json {
          line: error.line(),
          column: error.column(),
        },
      }
    })?;
  if document.events.len() > MAX_EVENTS {
    return Err(PlaybackReadError::Limit("events"));
  }
  if document.palette.len() > MAX_PALETTE {
    return Err(PlaybackReadError::Limit("palette"));
  }
  let metadata = playback_metadata(
    path,
    document.schema_version,
    document.started_at.clone(),
    document.frame_rate,
    document.canvas,
    document.duration_us,
    document.audio.clone(),
  )?;
  validate_playback_document(&document, &metadata)?;
  let palette = document
    .palette
    .into_iter()
    .enumerate()
    .map(|(index, cell)| {
      playback_cell(cell).ok_or_else(|| PlaybackReadError::Field(format!("palette[{index}].color")))
    })
    .collect::<Result<Vec<_>, _>>()?;
  Ok(RecordingPlayback {
    metadata,
    palette,
    initial: document.initial,
    events: document.events,
  })
}

impl RecordingPlayback {
  /// Return the current metadata.
  pub fn metadata(&self) -> &RecordingPlaybackMetadata {
    &self.metadata
  }

  /// Return the frame used to initialize recording playback.
  pub fn initial_frame(&self) -> ComposedFrame {
    let mut frame = ComposedFrame::new(self.metadata.max_width, self.metadata.max_height);
    for (y, row) in self.initial.rows.iter().enumerate() {
      let mut x = 0u16;
      for &(count, palette_id) in row {
        for _ in 0..count {
          frame.set(x, y as u16, self.palette[palette_id as usize].clone());
          x = x.saturating_add(1);
        }
      }
    }
    frame
  }

  /// Apply timeline changes through the requested playback timestamp.
  ///
  /// # Arguments
  ///
  /// * `frame` - The composed terminal-cell frame.
  /// * `cursor` - The cursor.
  /// * `time_us` - The time us.
  pub fn apply_until(&self, frame: &mut ComposedFrame, cursor: &mut usize, time_us: u64) {
    while let Some(event) = self
      .events
      .get(*cursor)
      .filter(|event| event.time_us <= time_us)
    {
      for (y, x, palette_ids) in &event.changes {
        for (offset, palette_id) in palette_ids.iter().enumerate() {
          frame.set(
            x.saturating_add(offset as u16),
            *y,
            self.palette[*palette_id as usize].clone(),
          );
        }
      }
      *cursor += 1;
    }
  }
}

fn playback_metadata(
  document_path: &Path,
  schema_version: u32,
  started_at: String,
  frame_rate: u16,
  canvas: PlaybackCanvas,
  duration_us: PlaybackDurations,
  audio: Option<PlaybackAudio>,
) -> Result<RecordingPlaybackMetadata, PlaybackReadError> {
  if schema_version != MEDIA_MANIFEST_VERSION {
    return Err(PlaybackReadError::Version(schema_version));
  }
  if usize::from(canvas.max_width) * usize::from(canvas.max_height) > MAX_CELLS {
    return Err(PlaybackReadError::Limit("canvas"));
  }
  for (valid, field) in [
    (!started_at.is_empty(), "started_at"),
    (frame_rate > 0, "frame_rate"),
    (canvas.max_width > 0 && canvas.max_height > 0, "canvas"),
  ] {
    if !valid {
      return Err(PlaybackReadError::Field(field.into()));
    }
  }
  let audio = audio
    .map(|audio| {
      playback_audio_metadata(document_path, audio)
        .ok_or_else(|| PlaybackReadError::Field("audio".into()))
    })
    .transpose()?;
  Ok(RecordingPlaybackMetadata {
    started_at,
    frame_rate,
    max_width: canvas.max_width,
    max_height: canvas.max_height,
    duration_us: duration_us.active,
    audio,
  })
}

fn playback_audio_metadata(
  document_path: &Path,
  audio: PlaybackAudio,
) -> Option<RecordingAudioMetadata> {
  let relative = Path::new(&audio.file);
  if audio.codec != "pcm_s16le"
    || audio.sample_rate == 0
    || audio.channels == 0
    || audio.duration_us == 0
    || relative.is_absolute()
    || relative.components().count() != 1
    || relative.file_name().and_then(|name| name.to_str()) != Some(audio.file.as_str())
  {
    return None;
  }
  Some(RecordingAudioMetadata {
    path: document_path.parent()?.join(relative),
    sample_rate: audio.sample_rate,
    channels: audio.channels,
    duration_us: audio.duration_us,
  })
}

fn validate_playback_document(
  document: &PlaybackDocument,
  metadata: &RecordingPlaybackMetadata,
) -> Result<(), PlaybackReadError> {
  let initial = &document.initial;
  if initial.width == 0
    || initial.height == 0
    || initial.width > metadata.max_width
    || initial.height > metadata.max_height
    || initial.rows.len() != initial.height as usize
  {
    return Err(PlaybackReadError::Field("initial".into()));
  }
  for (y, row) in initial.rows.iter().enumerate() {
    let mut width = 0u32;
    for (run, &(count, palette_id)) in row.iter().enumerate() {
      if palette_id as usize >= document.palette.len() {
        return Err(PlaybackReadError::Index(format!(
          "initial.rows[{y}][{run}]"
        )));
      }
      if count == 0 || count > u32::from(initial.width) - width {
        return Err(PlaybackReadError::Field(format!(
          "initial.rows[{y}][{run}]"
        )));
      }
      width += count;
    }
    if width != initial.width as u32 {
      return Err(PlaybackReadError::Field(format!("initial.rows[{y}]")));
    }
  }

  let mut previous_time = 0;
  for (index, event) in document.events.iter().enumerate() {
    if event.time_us < previous_time || event.time_us > metadata.duration_us {
      return Err(PlaybackReadError::Timing(index));
    }
    if event.size[0] == 0
      || event.size[1] == 0
      || event.size[0] > metadata.max_width
      || event.size[1] > metadata.max_height
    {
      return Err(PlaybackReadError::Field(format!("events[{index}].size")));
    }
    previous_time = event.time_us;
    for (change, (y, x, palette_ids)) in event.changes.iter().enumerate() {
      if *y >= metadata.max_height
        || usize::from(*x).saturating_add(palette_ids.len()) > metadata.max_width as usize
      {
        return Err(PlaybackReadError::Field(format!(
          "events[{index}].changes[{change}]"
        )));
      }
      if palette_ids
        .iter()
        .any(|palette_id| *palette_id as usize >= document.palette.len())
      {
        return Err(PlaybackReadError::Index(format!(
          "events[{index}].changes[{change}]"
        )));
      }
    }
  }
  Ok(())
}

fn playback_cell(cell: PlaybackCell) -> Option<ComposedCell> {
  if cell.continuation {
    return Some(ComposedCell::Text(CanvasCell::continuation()));
  }
  let foreground = match cell.foreground {
    Some(color) => Some(playback_color(color)?),
    None => None,
  };
  let background = match cell.background {
    Some(color) => Some(playback_color(color)?),
    None => None,
  };
  Some(ComposedCell::Text(CanvasCell::styled(
    cell.text,
    tg_core_style::TextStyle {
      foreground,
      background,
      bold: cell.flags & 1 != 0,
      italic: cell.flags & (1 << 1) != 0,
      underline: cell.flags & (1 << 2) != 0,
      strike: cell.flags & (1 << 3) != 0,
      blink: cell.flags & (1 << 4) != 0,
      reverse: cell.flags & (1 << 5) != 0,
      hidden: cell.flags & (1 << 6) != 0,
      dim: cell.flags & (1 << 7) != 0,
    },
  )))
}

fn playback_color(color: PlaybackColor) -> Option<TextColor> {
  Some(match color {
    PlaybackColor::Terminal(value) => TextColor::Terminal(match value.as_str() {
      "black" => TerminalColor::Black,
      "red" => TerminalColor::Red,
      "green" => TerminalColor::Green,
      "yellow" => TerminalColor::Yellow,
      "blue" => TerminalColor::Blue,
      "magenta" => TerminalColor::Magenta,
      "cyan" => TerminalColor::Cyan,
      "white" => TerminalColor::White,
      "bright_black" => TerminalColor::BrightBlack,
      "bright_red" => TerminalColor::BrightRed,
      "bright_green" => TerminalColor::BrightGreen,
      "bright_yellow" => TerminalColor::BrightYellow,
      "bright_blue" => TerminalColor::BrightBlue,
      "bright_magenta" => TerminalColor::BrightMagenta,
      "bright_cyan" => TerminalColor::BrightCyan,
      "bright_white" => TerminalColor::BrightWhite,
      _ => return None,
    }),
    PlaybackColor::Rgb([r, g, b]) => TextColor::Rgb { r, g, b },
    PlaybackColor::ForceRgb([r, g, b]) => TextColor::ForceRgb { r, g, b },
    PlaybackColor::Transparent => TextColor::Transparent,
  })
}

fn sample_period(rate: Option<u16>) -> Duration {
  rate
    .filter(|n| *n > 0)
    .map(|n| Duration::from_secs_f64(1.0 / f64::from(n)))
    .unwrap_or_default()
}

impl RecordingSession {
  fn sample(&mut self, frame: &Arc<ComposedFrame>, active: Duration, boundary: bool) {
    if self.full {
      return;
    }
    let resized =
      frame.width() != self.last_frame.width() || frame.height() != self.last_frame.height();
    self.pending = !boundary && !resized && active < self.next_sample;
    if self.pending {
      return;
    }
    let period = sample_period(self.frame_rate);
    self.next_sample = if resized || boundary || self.next_sample + period <= active {
      active + period
    } else {
      self.next_sample + period
    };
    let width = self.last_frame.width().max(frame.width());
    let height = self.last_frame.height().max(frame.height());
    if frame.width() == 0
      || frame.height() == 0
      || usize::from(self.max_width.max(width)) * usize::from(self.max_height.max(height))
        > MAX_CELLS
    {
      self.full = true;
      return;
    }
    let changes = encode_changes(&self.last_frame, frame, width, height, &mut self.palette);
    if self.palette.overflow {
      self.full = true;
      return;
    }
    if resized || !changes.is_empty() {
      self.max_width = self.max_width.max(width);
      self.max_height = self.max_height.max(height);
      self.event_bytes += 96
        + changes
          .iter()
          .map(|(_, _, ids)| 48 + ids.len() * 8)
          .sum::<usize>();
      self.events.push(RecordedFrameEvent {
        time_us: duration_us(active),
        size: [frame.width(), frame.height()],
        changes,
      });
      self.last_frame = Arc::clone(frame);
      self.full = self.event_bytes + self.palette.bytes >= 48 << 20
        || self.events.len() >= MAX_EVENTS
        || self.palette.cells.len() >= MAX_PALETTE;
    }
  }

  fn active_duration(&self, now: Instant, state: RecordingState) -> Duration {
    if state == RecordingState::Recording {
      self
        .active_before_run
        .saturating_add(now.saturating_duration_since(self.run_started))
    } else {
      self.active_before_run
    }
  }

  fn paused_duration(&self, now: Instant, state: RecordingState) -> Duration {
    if state == RecordingState::Paused {
      self.paused_duration.saturating_add(
        self
          .pause_started
          .map(|started| now.saturating_duration_since(started))
          .unwrap_or_default(),
      )
    } else {
      self.paused_duration
    }
  }
}

impl RecordedCell {
  fn empty() -> Self {
    Self {
      text: " ".to_string(),
      foreground: None,
      background: None,
      flags: 0,
      continuation: false,
    }
  }
}

fn duration_us(duration: Duration) -> u64 {
  duration.as_micros().min(u64::MAX as u128) as u64
}

fn encode_initial(frame: &ComposedFrame, palette: &mut Palette) -> RecordedInitialFrame {
  let rows = (0..frame.height())
    .map(|y| {
      let ids = (0..frame.width())
        .map(|x| palette_id(palette, frame.get(x, y)))
        .collect::<Vec<_>>();
      rle(&ids)
    })
    .collect();
  RecordedInitialFrame {
    width: frame.width(),
    height: frame.height(),
    rows,
  }
}

fn rle(ids: &[u32]) -> Vec<(u32, u32)> {
  let mut runs = Vec::new();
  for &id in ids {
    match runs.last_mut() {
      Some((count, previous)) if *previous == id => *count += 1,
      _ => runs.push((1, id)),
    }
  }
  runs
}

fn encode_changes(
  previous: &ComposedFrame,
  current: &ComposedFrame,
  width: u16,
  height: u16,
  palette: &mut Palette,
) -> Vec<(u16, u16, Vec<u32>)> {
  let mut changes = Vec::new();
  for y in 0..height {
    let mut x = 0;
    while x < width {
      if frame_cell(previous, x, y) == frame_cell(current, x, y) {
        x += 1;
        continue;
      }
      let start = x;
      let mut ids = Vec::new();
      while x < width && frame_cell(previous, x, y) != frame_cell(current, x, y) {
        ids.push(palette_id(palette, current.get(x, y)));
        x += 1;
      }
      changes.push((y, start, ids));
    }
  }
  changes
}

fn frame_cell(frame: &ComposedFrame, x: u16, y: u16) -> Option<&ComposedCell> {
  frame
    .get(x, y)
    .filter(|cell| !matches!(cell, ComposedCell::Empty))
}

fn palette_id(palette: &mut Palette, cell: Option<&ComposedCell>) -> u32 {
  let Some(ComposedCell::Text(cell)) = cell else {
    return 0;
  };
  if cell == &CanvasCell::blank() {
    return 0;
  }
  let recorded = recorded_cell(cell);
  if let Some(index) = palette.index.get(&recorded) {
    return *index;
  }
  if palette.cells.len() >= MAX_PALETTE || palette.bytes >= 48 << 20 {
    palette.overflow = true;
    return 0;
  }
  let id = palette.cells.len() as u32;
  palette.bytes += 192 + 6 * recorded.text.len();
  palette.index.insert(recorded.clone(), id);
  palette.cells.push(recorded);
  id
}

fn recorded_cell(cell: &CanvasCell) -> RecordedCell {
  let style = &cell.style;
  let flags = (style.bold as u16)
    | (style.italic as u16) << 1
    | (style.underline as u16) << 2
    | (style.strike as u16) << 3
    | (style.blink as u16) << 4
    | (style.reverse as u16) << 5
    | (style.hidden as u16) << 6
    | (style.dim as u16) << 7;
  RecordedCell {
    text: cell.text.to_string(),
    foreground: style.foreground.as_ref().map(recorded_color),
    background: style.background.as_ref().map(recorded_color),
    flags,
    continuation: cell.is_continuation(),
  }
}

fn recorded_color(color: &TextColor) -> RecordedColor {
  match color {
    TextColor::Terminal(color) => RecordedColor::Terminal(terminal_color_name(color)),
    TextColor::Rgb { r, g, b } => RecordedColor::Rgb([*r, *g, *b]),
    TextColor::ForceRgb { r, g, b } => RecordedColor::ForceRgb([*r, *g, *b]),
    TextColor::Transparent => RecordedColor::Transparent,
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

/// Persist recording data and report finalization progress or failure through the event sink.
///
/// # Arguments
///
/// * `task_id` - The identifier of the asynchronous task.
/// * `task` - The task.
/// * `event_tx` - The event tx.
///
/// # Errors
///
/// Return an error for cancellation, invalid recording data, or failures while writing and
/// finalizing recording files.
pub fn run_recording_task<E: From<RecordingAsyncEvent>>(
  task_id: TaskId,
  task: RecordingTask,
  event_tx: &Sender<E>,
) -> Result<(), String> {
  let result = (|| {
    let parent = task.path.parent().ok_or("recording path has no parent")?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    atomic_replace_with(&task.path, true, |tmp| {
      let mut writer = std::io::BufWriter::new(fs::File::create_new(tmp)?);
      serde_json::to_writer(&mut writer, &task.document)?;
      writer.flush()
    })
    .map_err(|error| error.to_string())
  })();
  match result {
    Ok(()) => {
      let _ = event_tx.send(E::from(RecordingAsyncEvent::Saved {
        task_id,
        path: task.path,
      }));
      Ok(())
    }
    Err(error) => {
      let _ = event_tx.send(E::from(RecordingAsyncEvent::Failed {
        task_id,
        error: error.clone(),
      }));
      Err(error)
    }
  }
}

impl<E: From<RecordingAsyncEvent> + Send + 'static> tg_service_async::AsyncJob<E>
  for RecordingTask
{
  fn run(
    self: Box<Self>,
    id: tg_service_async::TaskId,
    events: &crossbeam_channel::Sender<E>,
    cancellation: &tg_service_async::TaskCancellation,
  ) -> Result<(), String> {
    let _ = cancellation;
    run_recording_task(id, *self, events)
  }

  fn write_target(&self, _id: tg_service_async::TaskId) -> Option<(PathBuf, PathBuf)> {
    let target = self.path().to_path_buf();
    let temporary = tg_core_atomic_fs::temporary_path(&target);
    Some((target, temporary))
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::time::{SystemTime, UNIX_EPOCH};
  use tg_core_style::{TextColor, TextStyle};

  fn frame(width: u16, height: u16, values: &[(u16, u16, &str)]) -> ComposedFrame {
    let mut frame = ComposedFrame::new(width, height);
    for &(x, y, text) in values {
      frame.set(
        x,
        y,
        ComposedCell::Text(CanvasCell::styled(text, TextStyle::default())),
      );
    }
    frame
  }

  fn playback_file(value: serde_json::Value) -> PathBuf {
    static NEXT_FILE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nonce = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos();
    let sequence = NEXT_FILE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
      "tui-game-recording-playback-{}-{nonce}-{sequence}.json",
      std::process::id()
    ));
    fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
    path
  }

  fn playback_document(frame_rate: Option<u16>) -> serde_json::Value {
    serde_json::json!({
      "schema_version": MEDIA_MANIFEST_VERSION,
      "started_at": "2026-07-21T20:20:32.895Z",
      "finished_at": "2026-07-21T20:20:34.895Z",
      "frame_rate": frame_rate,
      "canvas": { "max_width": 2, "max_height": 1 },
      "duration_us": { "active": 2_000_000, "paused": 0, "wall": 2_000_000 },
      "palette": [
        { "text": " ", "foreground": null, "background": null, "flags": 0, "continuation": false },
        { "text": "x", "foreground": { "type": "rgb", "value": [1, 2, 3] }, "background": null, "flags": 0, "continuation": false },
        { "text": "y", "foreground": null, "background": null, "flags": 0, "continuation": false }
      ],
      "initial": { "width": 2, "height": 1, "rows": [[[2, 1]]] },
      "events": [{ "time_us": 1_000_000, "size": [2, 1], "changes": [[0, 1, [2]]] }]
    })
  }

  #[test]
  fn sampling_bounds_changes_and_flushes_boundaries() {
    let root = std::env::temp_dir().join(format!("tg-rate-{}", std::process::id()));
    let storage = StorageService::from_root_for_test(root);
    for fps in [30, 60, 120] {
      let mut recorder = RecordingService::new();
      assert!(recorder.start(frame(2, 1, &[]), Some(fps), &storage));
      let session = recorder.session.as_mut().unwrap();
      for tick in 1..=240 {
        let image = Arc::new(frame(2, 1, &[(0, 0, &tick.to_string())]));
        session.sample(&image, Duration::from_secs_f64(tick as f64 / 240.0), false);
      }
      assert!(session.events.len().abs_diff(fps as usize) <= 1);
      let last = Arc::new(frame(2, 1, &[(0, 0, "end")]));
      session.sample(&last, Duration::from_secs(1), true);
      let n = session.events.len();
      assert_eq!(session.events.last().unwrap().time_us, 1_000_000);
      session.sample(&last, Duration::from_secs(10), false);
      assert_eq!(session.events.len(), n);
      session.sample(&Arc::new(frame(1, 1, &[])), Duration::from_secs(10), false);
      assert_eq!(session.events.len(), n + 1);
      assert_eq!(session.events.last().unwrap().size, [1, 1]);
      assert!(recorder.pause());
      assert!(recorder.resume());
    }
  }

  #[test]
  fn oversized_recording_header_is_rejected() {
    let mut document = playback_document(Some(30));
    document["canvas"]["max_width"] = 65535.into();
    document["canvas"]["max_height"] = 65535.into();
    let path = playback_file(document);
    assert!(load_recording_playback_metadata(&path).is_none());
    assert!(load_recording_playback(&path).is_none());
    fs::remove_file(path).unwrap();
  }

  #[test]
  fn initial_frame_uses_rle_and_palette() {
    let mut frame = frame(3, 1, &[(0, 0, "a"), (1, 0, "a")]);
    frame.set(2, 0, ComposedCell::Text(CanvasCell::blank()));
    let mut palette = Palette::new();
    let initial = encode_initial(&frame, &mut palette);
    assert_eq!(palette.cells.len(), 2);
    assert_eq!(palette.cells[0], RecordedCell::empty());
    assert_eq!(initial.rows[0], vec![(2, 1), (1, 0)]);
  }

  #[test]
  fn changes_are_grouped_by_adjacent_cells() {
    let previous = frame(4, 1, &[]);
    let current = frame(4, 1, &[(1, 0, "我"), (2, 0, "")]);
    let mut palette = Palette::new();
    let changes = encode_changes(&previous, &current, 4, 1, &mut palette);
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].0, 0);
    assert_eq!(changes[0].1, 1);
    assert_eq!(changes[0].2.len(), 2);
  }

  #[test]
  fn resize_compares_against_historical_max_canvas() {
    let previous = frame(3, 2, &[(2, 1, "x")]);
    let current = frame(2, 1, &[]);
    let mut palette = Palette::new();
    let changes = encode_changes(&previous, &current, 3, 2, &mut palette);
    assert_eq!(changes, vec![(1, 2, vec![0])]);
  }

  #[test]
  fn palette_preserves_unicode_styles_and_continuations() {
    let mut palette = Palette::new();
    let styled = CanvasCell::styled(
      "👨‍👩‍👧‍👦",
      TextStyle {
        foreground: Some(TextColor::Rgb { r: 1, g: 2, b: 3 }),
        bold: true,
        ..Default::default()
      },
    );
    assert_eq!(
      palette_id(&mut palette, Some(&ComposedCell::Text(styled))),
      1
    );
    assert_eq!(palette.cells[1].text, "👨‍👩‍👧‍👦");
    assert_eq!(palette.cells[1].flags & 1, 1);
    assert_eq!(
      palette_id(
        &mut palette,
        Some(&ComposedCell::Text(CanvasCell::continuation()))
      ),
      2
    );
    assert!(palette.cells[2].continuation);
  }

  #[test]
  fn document_keeps_frame_rate_and_event_timing() {
    let document = RecordingDocument {
      schema_version: MEDIA_MANIFEST_VERSION,
      started_at: "2026-07-21T20:20:32.895Z".to_string(),
      finished_at: "2026-07-21T20:20:34.895Z".to_string(),
      frame_rate: Some(60),
      canvas: RecordedCanvas {
        max_width: 120,
        max_height: 30,
      },
      duration_us: RecordedDurations {
        active: 2_000_000,
        paused: 0,
        wall: 2_000_000,
      },
      palette: vec![RecordedCell::empty()],
      initial: RecordedInitialFrame {
        width: 120,
        height: 30,
        rows: Vec::new(),
      },
      events: vec![RecordedFrameEvent {
        time_us: 16_667,
        size: [120, 30],
        changes: Vec::new(),
      }],
      audio: None,
    };

    let value = serde_json::to_value(document).unwrap();
    assert_eq!(value["schema_version"], MEDIA_MANIFEST_VERSION);
    assert_eq!(value["frame_rate"], 60);
    assert_eq!(value["duration_us"]["active"], 2_000_000);
    assert_eq!(value["events"][0]["time_us"], 16_667);
  }

  #[test]
  fn playback_loads_header_first_and_applies_events_by_recorded_time() {
    let path = playback_file(playback_document(Some(60)));

    let metadata = load_recording_playback_metadata(&path).unwrap();
    assert_eq!(metadata.frame_rate, 60);
    assert_eq!(metadata.duration_us, 2_000_000);

    let playback = load_recording_playback(&path).unwrap();
    let mut frame = playback.initial_frame();
    let mut cursor = 0;
    playback.apply_until(&mut frame, &mut cursor, 999_999);
    assert_eq!(frame.get(1, 0), frame.get(0, 0));
    playback.apply_until(&mut frame, &mut cursor, 1_000_000);
    let Some(ComposedCell::Text(cell)) = frame.get(1, 0) else {
      panic!("event should produce a text cell");
    };
    assert_eq!(cell.text, "y");
    fs::remove_file(path).unwrap();
  }

  #[test]
  fn playback_accepts_all_zero_field_encodings_and_preserves_nonzero_values() {
    for omit_flags in [false, true] {
      for omit_continuation in [false, true] {
        let mut document = playback_document(Some(60));
        let cell = document["palette"][1].as_object_mut().unwrap();
        if omit_flags {
          cell.remove("flags");
        }
        if omit_continuation {
          cell.remove("continuation");
        }
        document["palette"][2]["flags"] = serde_json::json!(129);
        document["palette"]
          .as_array_mut()
          .unwrap()
          .push(serde_json::json!({
            "text": "", "continuation": true
          }));
        document["events"][0]["changes"] = serde_json::json!([[0, 0, [2, 3]]]);
        let path = playback_file(document);
        let playback = read_recording_playback(&path).unwrap();
        let mut frame = playback.initial_frame();
        let Some(ComposedCell::Text(initial)) = frame.get(0, 0) else {
          panic!("missing initial text cell");
        };
        assert!(!initial.style.bold && !initial.is_continuation());
        playback.apply_until(&mut frame, &mut 0, 1_000_000);
        let Some(ComposedCell::Text(styled)) = frame.get(0, 0) else {
          panic!("missing updated text cell");
        };
        assert!(styled.style.bold && styled.style.dim);
        assert_eq!(
          frame.get(1, 0),
          Some(&ComposedCell::Text(CanvasCell::continuation()))
        );
        fs::remove_file(path).unwrap();
      }
    }
  }

  #[test]
  fn playback_rejects_missing_and_unsupported_schema_versions() {
    let mut document = playback_document(Some(60));
    document["schema_version"] = serde_json::json!(MEDIA_MANIFEST_VERSION + 1);
    let unsupported = playback_file(document.clone());
    document.as_object_mut().unwrap().remove("schema_version");
    let missing = playback_file(document);
    for path in [unsupported, missing] {
      assert!(load_recording_playback_metadata(&path).is_none());
      assert!(load_recording_playback(&path).is_none());
      fs::remove_file(path).unwrap();
    }
  }

  #[test]
  fn old_playback_without_frame_rate_is_rejected() {
    let path = playback_file(playback_document(None));

    assert!(load_recording_playback_metadata(&path).is_none());
    assert!(load_recording_playback(&path).is_none());
    fs::remove_file(path).unwrap();
  }

  #[test]
  fn playback_resolves_only_safe_sibling_audio_metadata() {
    let path = playback_file(playback_document(Some(60)));
    let document = fs::read_to_string(&path).unwrap().replacen(
      ",\"palette\"",
      ",\"audio\":{\"file\":\"recording.audio.wav\",\"codec\":\"pcm_s16le\",\"sample_rate\":48000,\"channels\":2,\"duration_us\":2000000},\"palette\"",
      1,
    );
    fs::write(&path, document).unwrap();
    let metadata = load_recording_playback_metadata(&path).unwrap();
    let audio = metadata.audio.unwrap();
    assert_eq!(audio.path, path.with_file_name("recording.audio.wav"));
    assert_eq!(audio.sample_rate, 48_000);
    assert_eq!(audio.channels, 2);

    let invalid_path = playback_file(playback_document(Some(60)));
    let invalid = fs::read_to_string(&invalid_path).unwrap().replacen(
      ",\"palette\"",
      ",\"audio\":{\"file\":\"../outside.wav\",\"codec\":\"pcm_s16le\",\"sample_rate\":48000,\"channels\":2,\"duration_us\":2000000},\"palette\"",
      1,
    );
    fs::write(&invalid_path, invalid).unwrap();
    assert!(load_recording_playback_metadata(&invalid_path).is_none());

    fs::remove_file(path).unwrap();
    fs::remove_file(invalid_path).unwrap();
  }

  #[test]
  fn structurally_invalid_recording_keeps_header_but_rejects_playback() {
    let mut document = playback_document(Some(60));
    document["events"][0]["changes"] = serde_json::json!([[0, 2, [2]]]);
    let path = playback_file(document);

    assert!(load_recording_playback_metadata(&path).is_some());
    assert!(load_recording_playback(&path).is_none());
    fs::remove_file(path).unwrap();
  }

  #[test]
  fn playback_errors_include_stage_and_location_without_recording_content() {
    let missing = playback_file(playback_document(Some(60)));
    fs::remove_file(&missing).unwrap();
    assert_eq!(
      read_recording_playback(&missing).err(),
      Some(PlaybackReadError::Io(std::io::ErrorKind::NotFound))
    );
    let mut document = playback_document(Some(60));
    document["events"][0]["changes"][0][2][0] = serde_json::json!(100);
    let invalid_index = playback_file(document);
    assert_eq!(
      read_recording_playback(&invalid_index).err(),
      Some(PlaybackReadError::Index("events[0].changes[0]".into()))
    );
    let mut document = playback_document(Some(60));
    document["events"][0]["time_us"] = serde_json::json!(3_000_000);
    let invalid_time = playback_file(document);
    assert_eq!(
      read_recording_playback(&invalid_time).err(),
      Some(PlaybackReadError::Timing(0))
    );
    for path in [invalid_index, invalid_time] {
      fs::remove_file(path).unwrap();
    }
  }
}
