//! Recording export through the shared rasterizer with encoder fallback and cancellation.
//!
//! # Examples
//!
//! ```rust
//! use tg_service_async::TaskId;
//! use tg_service_video::VideoService;
//!
//! let video = VideoService::new();
//! assert_eq!(video.active_export_count(), 0);
//! assert!(video.status(TaskId(1)).is_none());
//! ```

use std::{
  collections::HashMap,
  fmt, fs,
  fs::File,
  io::{BufWriter, Write},
  path::{Path, PathBuf},
  process::{Command, Stdio},
};
use tg_service_async::AsyncRuntime;

use crossbeam_channel::Sender;
use mp4::{AvcConfig, MediaConfig, Mp4Config, Mp4Sample, Mp4Writer, TrackConfig, TrackType};
use openh264::{
  OpenH264API,
  encoder::{
    Complexity, Encoder, EncoderConfig, FrameRate, FrameType, IntraFramePeriod, QpRange,
    RateControlMode, UsageType, VuiConfig,
  },
  formats::{RgbSliceU8, YUVBuffer},
};

use tg_service_async::TaskCancellation;
use tg_service_async::TaskId;
use tg_service_ffmpeg::{FfmpegInstallation, FfmpegService};
use tg_service_recording::{RecordingPlayback, load_recording_playback};
use tg_service_screenshot::{ScreenshotRect, TerminalFrameRasterizer};
use tg_service_storage::{
  RecordingExportQuality, RecordingGpuAcceleration, RecordingProfile, StorageService,
};

/// The inputs of an asynchronous video export operation.
///
/// # Fields
///
/// * `source_path` - The filesystem path for source.
/// * `output_path` - The filesystem path for output.
/// * `ffmpeg` - The FFmpeg.
/// * `fonts` - The ordered fonts retained by this owner.
/// * `deployment_root` - The deployment root.
/// * `profile` - The recording profile carried by this video export task.
#[derive(Clone, Debug)]
pub struct VideoExportTask {
  /// The filesystem path for source.
  pub source_path: PathBuf,
  /// The filesystem path for output.
  pub output_path: PathBuf,
  /// The FFmpeg.
  pub ffmpeg: Option<FfmpegInstallation>,
  /// The ordered fonts retained by this owner.
  pub fonts: Vec<String>,
  /// The deployment root.
  pub deployment_root: PathBuf,
  /// The recording profile carried by this video export task.
  pub profile: RecordingProfile,
}

/// The video export progress representation used by this module.
///
/// # Fields
///
/// * `completed_frames` - The completed frames.
/// * `total_frames` - The total frames.
/// * `ratio` - The ratio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoExportProgress {
  /// The completed frames.
  pub completed_frames: u64,
  /// The total frames.
  pub total_frames: u64,
  /// The ratio.
  pub ratio: f32,
}

/// The pending, active, completed, cancelled, or failed state of a video export.
#[derive(Clone, Debug, PartialEq)]
pub enum VideoExportStatus {
  /// The operation is queued.
  Queued,
  /// The operation is preparing.
  Preparing,
  /// The operation is encoding.
  Encoding(VideoExportProgress),
  /// The operation is finalizing.
  Finalizing,
  /// The operation is failed.
  Failed(String),
}

/// A video async event payload queued for its owning consumer.
#[derive(Clone, Debug)]
pub enum VideoAsyncEvent {
  /// A preparing notification delivered to the owning consumer.
  Preparing {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
  },
  /// A encoder notification delivered to the owning consumer.
  Encoder {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The encoder.
    encoder: String,
  },
  /// A progress notification delivered to the owning consumer.
  Progress {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The completed frames.
    completed_frames: u64,
    /// The total frames.
    total_frames: u64,
  },
  /// A finalizing notification delivered to the owning consumer.
  Finalizing {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
  },
  /// A saved notification delivered to the owning consumer.
  Saved {
    /// Audio was omitted by the fallback encoder.
    audio_omitted: bool,
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The filesystem path for source.
    source_path: PathBuf,
    /// The filesystem path for mp4.
    mp4_path: PathBuf,
  },
  /// A failed notification delivered to the owning consumer.
  Failed {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The filesystem path for source.
    source_path: PathBuf,
    /// The filesystem path for output.
    output_path: PathBuf,
    /// The video export stage carried by this video async event.
    stage: VideoExportStage,
    /// The error.
    error: String,
  },
}

/// The currently active preparation, rendering, encoding, or finalization stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoExportStage {
  /// The parse stage of the operation.
  Parse,
  /// The audio stage of the operation.
  Audio,
  /// The font stage of the operation.
  Font,
  /// The rasterize stage of the operation.
  Rasterize,
  /// The encode stage of the operation.
  Encode,
  /// The mux stage of the operation.
  Mux,
  /// The disk stage of the operation.
  Disk,
}

impl fmt::Display for VideoExportStage {
  fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    formatter.write_str(match self {
      Self::Parse => "parse",
      Self::Audio => "audio",
      Self::Font => "font",
      Self::Rasterize => "rasterize",
      Self::Encode => "encode",
      Self::Mux => "mux",
      Self::Disk => "disk",
    })
  }
}

/// Failures reported by video export operations.
///
/// # Fields
///
/// * `stage` - The video export stage carried by this video export error.
/// * `message` - The diagnostic or display message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoExportError {
  /// The video export stage carried by this video export error.
  pub stage: VideoExportStage,
  /// The diagnostic or display message.
  pub message: String,
}

impl VideoExportError {
  fn new(stage: VideoExportStage, message: impl Into<String>) -> Self {
    Self {
      stage,
      message: message.into(),
    }
  }
}

impl fmt::Display for VideoExportError {
  fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(formatter, "{}: {}", self.stage, self.message)
  }
}

impl std::error::Error for VideoExportError {}

/// The public entry point for video operations.
pub struct VideoService {
  active_exports: HashMap<TaskId, VideoExportStatus>,
  output_paths: HashMap<TaskId, PathBuf>,
  source_paths: HashMap<TaskId, PathBuf>,
  export_order: Vec<TaskId>,
  pending_submission_feedback: Option<bool>,
  last_failure: Option<(TaskId, VideoExportStatus)>,
}

impl VideoService {
  /// Create a video service with its initial state.
  pub fn new() -> Self {
    Self {
      active_exports: HashMap::new(),
      output_paths: HashMap::new(),
      source_paths: HashMap::new(),
      export_order: Vec::new(),
      pending_submission_feedback: None,
      last_failure: None,
    }
  }

  /// Validate and queue a recording-to-video export, returning its task identifier.
  ///
  /// # Arguments
  ///
  /// * `async_runtime` - The shared background-task executor.
  /// * `storage` - The deployment-relative storage service.
  /// * `ffmpeg` - The FFmpeg.
  /// * `source_path` - The filesystem path for source.
  /// * `fonts` - The fonts.
  /// * `profile` - The user profile being read or updated.
  ///
  /// # Errors
  ///
  /// Return a parse-stage error when the source is not a file or a disk-stage error when the
  /// recording output directory cannot be created.
  pub fn submit_recording_export<
    E: From<VideoAsyncEvent> + From<tg_service_async::TaskStatusEvent> + Send + 'static,
  >(
    &mut self,
    async_runtime: &AsyncRuntime<E>,
    storage: &StorageService,
    ffmpeg: &FfmpegService,
    source_path: PathBuf,
    fonts: Vec<String>,
    profile: RecordingProfile,
  ) -> Result<TaskId, VideoExportError> {
    let result = (|| {
      if !source_path.is_file() {
        return Err(VideoExportError::new(
          VideoExportStage::Parse,
          format!("recording does not exist: {}", source_path.display()),
        ));
      }
      fs::create_dir_all(storage.recording_dir_path())
        .map_err(|error| VideoExportError::new(VideoExportStage::Disk, error.to_string()))?;
      let output_path = next_available_output_path(
        &storage.recording_dir_path(),
        &source_path,
        self.output_paths.values(),
      );
      let task_id = async_runtime
        .try_submit(VideoExportTask {
          source_path: source_path.clone(),
          output_path: output_path.clone(),
          ffmpeg: ffmpeg.installation().cloned(),
          fonts,
          deployment_root: storage.root_dir().to_path_buf(),
          profile,
        })
        .map_err(|e| {
          VideoExportError::new(
            VideoExportStage::Encode,
            format!("scheduler rejected export: {e:?}"),
          )
        })?;
      self
        .active_exports
        .insert(task_id, VideoExportStatus::Queued);
      self.output_paths.insert(task_id, output_path);
      self.source_paths.insert(task_id, source_path);
      self.export_order.push(task_id);
      Ok(task_id)
    })();
    self.pending_submission_feedback = Some(result.is_ok());
    result
  }

  /// Drain feedback about video export submission failures or accepted requests.
  pub fn take_submission_feedback(&mut self) -> Option<bool> {
    self.pending_submission_feedback.take()
  }

  /// Apply a matching asynchronous completion event to video state.
  pub fn handle_engine_event(&mut self, event: &VideoAsyncEvent) {
    match event {
      VideoAsyncEvent::Preparing { task_id } => {
        self
          .active_exports
          .insert(*task_id, VideoExportStatus::Preparing);
      }
      VideoAsyncEvent::Progress {
        task_id,
        completed_frames,
        total_frames,
      } => {
        let completed_frames = match self.active_exports.get(task_id) {
          Some(VideoExportStatus::Encoding(previous)) => {
            (*completed_frames).max(previous.completed_frames)
          }
          _ => *completed_frames,
        };
        let progress = export_progress(completed_frames, *total_frames);
        self
          .active_exports
          .insert(*task_id, VideoExportStatus::Encoding(progress));
      }
      VideoAsyncEvent::Finalizing { task_id } => {
        self
          .active_exports
          .insert(*task_id, VideoExportStatus::Finalizing);
      }
      VideoAsyncEvent::Encoder { .. } => {}
      VideoAsyncEvent::Saved { task_id, .. } => {
        self.active_exports.remove(task_id);
        self.output_paths.remove(task_id);
        self.source_paths.remove(task_id);
        self.export_order.retain(|id| id != task_id);
      }
      VideoAsyncEvent::Failed { task_id, error, .. } => {
        self.last_failure = Some((*task_id, VideoExportStatus::Failed(error.clone())));
        self.active_exports.remove(task_id);
        self.output_paths.remove(task_id);
        self.source_paths.remove(task_id);
        self.export_order.retain(|id| id != task_id);
      }
    }
  }

  /// Settle an export that could not emit a service-specific terminal event.
  pub fn scheduler_failed(&mut self, id: TaskId, reason: &str) -> Option<VideoAsyncEvent> {
    let event = VideoAsyncEvent::Failed {
      task_id: id,
      source_path: self.source_paths.get(&id)?.clone(),
      output_path: self.output_paths.get(&id)?.clone(),
      stage: VideoExportStage::Encode,
      error: reason.to_owned(),
    };
    self.handle_engine_event(&event);
    Some(event)
  }
  /// Return the status for the addressed object when it is available.
  pub fn status(&self, task_id: TaskId) -> Option<&VideoExportStatus> {
    self.active_exports.get(&task_id).or_else(|| {
      self
        .last_failure
        .as_ref()
        .filter(|(id, _)| *id == task_id)
        .map(|(_, status)| status)
    })
  }

  /// Return the progress for the addressed object when it is available.
  pub fn progress(&self, task_id: TaskId) -> Option<VideoExportProgress> {
    match self.status(task_id) {
      Some(VideoExportStatus::Encoding(progress)) => Some(*progress),
      Some(VideoExportStatus::Finalizing) => Some(VideoExportProgress {
        completed_frames: 0,
        total_frames: 0,
        ratio: 0.99,
      }),
      _ => None,
    }
  }

  /// Return the number of video exports that have not reached a terminal state.
  pub fn active_export_count(&self) -> usize {
    self.active_exports.len()
  }

  /// Return the task identifiers of active video exports.
  pub fn active_task_ids(&self) -> Vec<TaskId> {
    self.export_order.clone()
  }

  /// Report whether the source is currently used by an active export.
  pub fn is_source_exporting(&self, path: &Path) -> bool {
    self.source_paths.values().any(|source| source == path)
  }

  /// Return the progress of the first active video export for host status display.
  pub fn first_active_progress(&self) -> Option<VideoExportProgress> {
    self
      .export_order
      .iter()
      .find_map(|task_id| self.progress(*task_id))
  }
}

impl Default for VideoService {
  fn default() -> Self {
    Self::new()
  }
}

/// Replay a recording through the shared rasterizer and encode it with cancellation-aware backend
/// fallback.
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
/// Return an error for cancellation, invalid recording data or dimensions, rasterization
/// failures, unavailable encoders, or failed video/audio output.
pub(crate) fn run_video_task<E: From<VideoAsyncEvent>>(
  task_id: TaskId,
  task: VideoExportTask,
  event_tx: &Sender<E>,
  cancellation: &TaskCancellation,
) -> Result<(), String> {
  let _ = event_tx.send(E::from(VideoAsyncEvent::Preparing { task_id }));
  let temporary_path = temporary_path(&task.output_path, task_id);
  struct Temporary(PathBuf);
  impl Drop for Temporary {
    fn drop(&mut self) {
      cleanup_temporary_file(&self.0)
    }
  }
  let _cleanup = Temporary(temporary_path.clone());
  let result = export_recording(task_id, &task, &temporary_path, event_tx, cancellation);
  match result {
    Ok(audio_omitted) => {
      if cancellation.is_cancelled() {
        cleanup_temporary_file(&temporary_path);
        return Err("video export cancelled".to_string());
      }
      if let Err(error) = File::options()
        .read(true)
        .write(true)
        .open(&temporary_path)
        .and_then(|file| file.sync_all())
      {
        let export_error = VideoExportError::new(VideoExportStage::Disk, error.to_string());
        cleanup_temporary_file(&temporary_path);
        send_failed(task_id, &task, export_error.clone(), event_tx);
        return Err(export_error.to_string());
      }
      if let Err(error) = fs::rename(&temporary_path, &task.output_path) {
        let export_error = VideoExportError::new(VideoExportStage::Disk, error.to_string());
        cleanup_temporary_file(&temporary_path);
        send_failed(task_id, &task, export_error.clone(), event_tx);
        return Err(export_error.to_string());
      }
      let _ = event_tx.send(E::from(VideoAsyncEvent::Saved {
        audio_omitted,
        task_id,
        source_path: task.source_path,
        mp4_path: task.output_path,
      }));
      Ok(())
    }
    Err(error) => {
      cleanup_temporary_file(&temporary_path);
      send_failed(task_id, &task, error.clone(), event_tx);
      Err(error.to_string())
    }
  }
}

fn export_recording<E: From<VideoAsyncEvent>>(
  task_id: TaskId,
  task: &VideoExportTask,
  temporary_path: &Path,
  event_tx: &Sender<E>,
  cancellation: &TaskCancellation,
) -> Result<bool, VideoExportError> {
  let playback = load_recording_playback(&task.source_path)
    .ok_or_else(|| VideoExportError::new(VideoExportStage::Parse, "recording JSON is invalid"))?;
  let metadata = playback.metadata();
  let audio = metadata.audio.as_ref();
  if let Some(audio) = audio
    && !audio.path.is_file()
  {
    return Err(VideoExportError::new(
      VideoExportStage::Audio,
      "recording audio sidecar is missing",
    ));
  }
  let rasterizer = TerminalFrameRasterizer::load(&task.fonts, &task.deployment_root)
    .map_err(|error| VideoExportError::new(VideoExportStage::Font, error))?;
  let (width, height) = rasterizer.dimensions(
    metadata.max_width,
    metadata.max_height,
    task.profile.pixel_scale,
  );

  if let Some(ffmpeg) = task.ffmpeg.as_ref() {
    for encoder in usable_encoders(
      ffmpeg,
      ffmpeg_encoders(task.profile.gpu_acceleration, audio.is_some(), ffmpeg),
      width,
      height,
      cancellation,
    ) {
      if cancellation.is_cancelled() {
        return Err(VideoExportError::new(
          VideoExportStage::Encode,
          "video export cancelled",
        ));
      }
      let _ = event_tx.send(E::from(VideoAsyncEvent::Encoder {
        task_id,
        encoder: encoder.to_string(),
      }));
      match export_recording_ffmpeg(
        task_id,
        task,
        temporary_path,
        event_tx,
        ffmpeg.executable(),
        encoder,
        &playback,
        &rasterizer,
        cancellation,
      ) {
        Ok(()) => return Ok(false),
        Err(_) => cleanup_temporary_file(temporary_path),
      }
    }
  }
  if cancellation.is_cancelled() {
    return Err(VideoExportError::new(
      VideoExportStage::Encode,
      "video export cancelled",
    ));
  }
  let _ = event_tx.send(E::from(VideoAsyncEvent::Encoder {
    task_id,
    encoder: "openh264".to_string(),
  }));
  export_recording_openh264(
    task_id,
    task,
    temporary_path,
    event_tx,
    &playback,
    &rasterizer,
    cancellation,
  )
  .map(|_| audio.is_some())
}

fn export_recording_openh264<E: From<VideoAsyncEvent>>(
  task_id: TaskId,
  task: &VideoExportTask,
  temporary_path: &Path,
  event_tx: &Sender<E>,
  playback: &RecordingPlayback,
  rasterizer: &TerminalFrameRasterizer,
  cancellation: &TaskCancellation,
) -> Result<(), VideoExportError> {
  let metadata = playback.metadata();
  let frame_rate = task.profile.export_frame_rate.resolve(metadata.frame_rate);
  let total_frames = sampled_frame_count(metadata.duration_us, frame_rate);
  let (pixel_width, pixel_height) = rasterizer.dimensions(
    metadata.max_width,
    metadata.max_height,
    task.profile.pixel_scale,
  );
  let width = u16::try_from(pixel_width).map_err(|_| {
    VideoExportError::new(VideoExportStage::Rasterize, "video width exceeds MP4 limit")
  })?;
  let height = u16::try_from(pixel_height).map_err(|_| {
    VideoExportError::new(
      VideoExportStage::Rasterize,
      "video height exceeds MP4 limit",
    )
  })?;

  let config = encoder_config(&task.profile, frame_rate);
  let mut encoder = Encoder::with_api_config(OpenH264API::from_source(), config)
    .map_err(|error| VideoExportError::new(VideoExportStage::Encode, error.to_string()))?;

  let mut frame = playback.initial_frame();
  let mut previous_frame = None;
  let mut previous_rgb = None;
  let mut cursor = 0;
  let mut writer = None;
  let mut last_progress_percent = u64::MAX;

  for frame_index in 0..total_frames {
    if cancellation.is_cancelled() {
      return Err(VideoExportError::new(
        VideoExportStage::Encode,
        "video export cancelled",
      ));
    }
    let time_us = frame_index
      .saturating_mul(1_000_000)
      .checked_div(u64::from(frame_rate))
      .unwrap_or(0);
    playback.apply_until(&mut frame, &mut cursor, time_us);
    if previous_frame.as_ref() != Some(&frame) {
      let image = rasterizer.render(
        &frame,
        ScreenshotRect {
          x: 0,
          y: 0,
          width: metadata.max_width,
          height: metadata.max_height,
        },
        task.profile.pixel_scale,
        |_, _| !cancellation.is_cancelled(),
      );
      let image =
        image.map_err(|error| VideoExportError::new(VideoExportStage::Rasterize, error))?;
      let rgb = rgba_to_rgb(image.into_raw());
      previous_frame = Some(frame.clone());
      previous_rgb = Some(rgb);
    }
    let rgb = previous_rgb
      .as_ref()
      .expect("the first timeline frame is always rasterized");
    let yuv = YUVBuffer::from_rgb_source(RgbSliceU8::new(
      rgb,
      (usize::from(width), usize::from(height)),
    ));
    let bitstream = encoder
      .encode(&yuv)
      .map_err(|error| VideoExportError::new(VideoExportStage::Encode, error.to_string()))?;
    let encoded = mp4_frame(&bitstream)?;

    if writer.is_none() {
      let sequence_parameter_set = encoded
        .sequence_parameter_set
        .clone()
        .ok_or_else(|| VideoExportError::new(VideoExportStage::Encode, "first frame has no SPS"))?;
      let picture_parameter_set = encoded
        .picture_parameter_set
        .clone()
        .ok_or_else(|| VideoExportError::new(VideoExportStage::Encode, "first frame has no PPS"))?;
      writer = Some(start_mp4(
        temporary_path,
        width,
        height,
        frame_rate,
        sequence_parameter_set,
        picture_parameter_set,
      )?);
    }
    let sample = Mp4Sample {
      start_time: frame_index,
      duration: 1,
      rendering_offset: 0,
      is_sync: encoded.is_sync,
      bytes: encoded.sample.into(),
    };
    writer
      .as_mut()
      .expect("writer starts with first frame")
      .write_sample(1, &sample)
      .map_err(|error| VideoExportError::new(VideoExportStage::Mux, error.to_string()))?;

    let completed_frames = frame_index + 1;
    let percent = completed_frames.saturating_mul(100) / total_frames;
    if percent != last_progress_percent {
      last_progress_percent = percent;
      let _ = event_tx.send(E::from(VideoAsyncEvent::Progress {
        task_id,
        completed_frames,
        total_frames,
      }));
    }
  }

  let _ = event_tx.send(E::from(VideoAsyncEvent::Finalizing { task_id }));
  writer
    .as_mut()
    .expect("at least one frame is always encoded")
    .write_end()
    .map_err(|error| VideoExportError::new(VideoExportStage::Mux, error.to_string()))?;
  Ok(())
}

#[allow(clippy::too_many_arguments)]
fn export_recording_ffmpeg<E: From<VideoAsyncEvent>>(
  task_id: TaskId,
  task: &VideoExportTask,
  temporary_path: &Path,
  event_tx: &Sender<E>,
  ffmpeg: &Path,
  encoder: &'static str,
  playback: &RecordingPlayback,
  rasterizer: &TerminalFrameRasterizer,
  cancellation: &TaskCancellation,
) -> Result<(), VideoExportError> {
  let metadata = playback.metadata();
  let frame_rate = task.profile.export_frame_rate.resolve(metadata.frame_rate);
  let total_frames = sampled_frame_count(metadata.duration_us, frame_rate);
  let (width, height) = rasterizer.dimensions(
    metadata.max_width,
    metadata.max_height,
    task.profile.pixel_scale,
  );
  let bitrate = ffmpeg_bitrate(width, height, frame_rate, task.profile.quality);
  let size = format!("{width}x{height}");
  let frame_rate_text = frame_rate.to_string();
  let bitrate_text = bitrate.to_string();
  let keyframe_interval =
    (u32::from(frame_rate) * u32::from(task.profile.keyframe_interval_seconds)).to_string();
  let audio = metadata.audio.as_ref();
  let duration_seconds = format!("{:.6}", metadata.duration_us as f64 / 1_000_000.0);

  let mut command = Command::new(ffmpeg);
  command.args([
    "-hide_banner",
    "-loglevel",
    "error",
    "-nostats",
    "-y",
    "-f",
    "rawvideo",
    "-pixel_format",
    "rgb24",
    "-video_size",
    &size,
    "-framerate",
    &frame_rate_text,
    "-i",
    "pipe:0",
  ]);
  if let Some(audio) = audio {
    command.arg("-i").arg(&audio.path);
  }
  command.args(["-map", "0:v:0"]);
  if audio.is_some() {
    command.args(["-map", "1:a:0"]);
  } else {
    command.arg("-an");
  }
  command.args([
    "-c:v",
    encoder,
    "-b:v",
    &bitrate_text,
    "-g",
    &keyframe_interval,
    "-pix_fmt",
    "yuv420p",
  ]);
  if audio.is_some() {
    command.args([
      "-c:a",
      "aac",
      "-b:a",
      "192k",
      "-af",
      "apad",
      "-t",
      &duration_seconds,
    ]);
  }
  command.args(["-f", "mp4"]);
  command
    .arg(temporary_path)
    .stdin(Stdio::piped())
    .stdout(Stdio::null())
    .stderr(Stdio::piped());
  suppress_command_window(&mut command);
  let mut child = command
    .spawn()
    .map_err(|error| VideoExportError::new(VideoExportStage::Encode, error.to_string()))?;
  let mut stdin = child
    .stdin
    .take()
    .ok_or_else(|| VideoExportError::new(VideoExportStage::Encode, "FFmpeg stdin unavailable"))?;

  let process = EncoderProcess::start(child, cancellation, 600);
  let mut frame = playback.initial_frame();
  let mut previous_frame = None;
  let mut previous_rgb = None;
  let mut cursor = 0;
  let mut last_progress_percent = u64::MAX;
  for frame_index in 0..total_frames {
    if cancellation.is_cancelled() {
      drop(stdin);
      drop(process);
      return Err(VideoExportError::new(
        VideoExportStage::Encode,
        "video export cancelled",
      ));
    }
    let time_us = frame_index
      .saturating_mul(1_000_000)
      .checked_div(u64::from(frame_rate))
      .unwrap_or(0);
    playback.apply_until(&mut frame, &mut cursor, time_us);
    if previous_frame.as_ref() != Some(&frame) {
      let image = rasterizer.render(
        &frame,
        ScreenshotRect {
          x: 0,
          y: 0,
          width: metadata.max_width,
          height: metadata.max_height,
        },
        task.profile.pixel_scale,
        |_, _| !cancellation.is_cancelled(),
      );
      let image = match image {
        Ok(image) => image,
        Err(error) => {
          drop(stdin);
          drop(process);
          return Err(VideoExportError::new(VideoExportStage::Rasterize, error));
        }
      };
      previous_frame = Some(frame.clone());
      previous_rgb = Some(rgba_to_rgb(image.into_raw()));
    }
    if let Err(error) = stdin.write_all(
      previous_rgb
        .as_deref()
        .expect("the first timeline frame is always rasterized"),
    ) {
      drop(stdin);
      drop(process);
      return Err(VideoExportError::new(
        VideoExportStage::Encode,
        error.to_string(),
      ));
    }
    send_progress(
      task_id,
      frame_index + 1,
      total_frames,
      &mut last_progress_percent,
      event_tx,
    );
  }
  drop(stdin);
  let (status, stderr) = process
    .finish()
    .map_err(|error| VideoExportError::new(VideoExportStage::Encode, error.to_string()))?;
  if !status.success() {
    let detail = String::from_utf8_lossy(&stderr);
    let detail = detail.trim();
    let detail = if detail.is_empty() {
      "no FFmpeg error detail was reported"
    } else {
      detail
    };
    return Err(VideoExportError::new(
      VideoExportStage::Encode,
      format!("FFmpeg {encoder} encoder failed with {}: {detail}", status),
    ));
  }
  let _ = event_tx.send(E::from(VideoAsyncEvent::Finalizing { task_id }));
  Ok(())
}

// A separate owner can kill a stalled encoder even while stdin.write_all is blocked.
type EncoderResult = std::io::Result<(std::process::ExitStatus, Vec<u8>)>;
struct EncoderProcess {
  stop: std::sync::mpsc::Sender<()>,
  handle: Option<std::thread::JoinHandle<EncoderResult>>,
}
impl EncoderProcess {
  fn start(mut child: std::process::Child, cancellation: &TaskCancellation, seconds: u64) -> Self {
    use std::{
      io::Read,
      thread,
      time::{Duration, Instant},
    };
    let stderr = child.stderr.take().map(|mut pipe| {
      thread::spawn(move || {
        let mut data = Vec::new();
        let _ = pipe.by_ref().take(64 * 1024).read_to_end(&mut data);
        let _ = std::io::copy(&mut pipe, &mut std::io::sink());
        data
      })
    });
    let (stop, rx) = std::sync::mpsc::channel();
    let token = cancellation.clone();
    let handle = thread::spawn(move || {
      let deadline = Instant::now() + Duration::from_secs(seconds);
      loop {
        match child.try_wait() {
          Ok(Some(status)) => {
            let until = Instant::now() + Duration::from_millis(200);
            while stderr.as_ref().is_some_and(|h| !h.is_finished()) && Instant::now() < until {
              thread::sleep(Duration::from_millis(2))
            }
            let data = stderr
              .filter(|h| h.is_finished())
              .and_then(|h| h.join().ok())
              .unwrap_or_default();
            return Ok((status, data));
          }
          Ok(None)
            if !token.is_cancelled() && Instant::now() < deadline && rx.try_recv().is_err() =>
          {
            thread::sleep(Duration::from_millis(10))
          }
          _ => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::other("encoder cancelled or timed out"));
          }
        }
      }
    });
    Self {
      stop,
      handle: Some(handle),
    }
  }
  fn finish(mut self) -> EncoderResult {
    self
      .handle
      .take()
      .unwrap()
      .join()
      .map_err(|_| std::io::Error::other("encoder monitor failed"))?
  }
}
impl Drop for EncoderProcess {
  fn drop(&mut self) {
    if let Some(handle) = self.handle.take() {
      let _ = self.stop.send(());
      let _ = handle.join();
    }
  }
}
fn ffmpeg_encoders(
  mode: RecordingGpuAcceleration,
  require_audio: bool,
  ffmpeg: &FfmpegInstallation,
) -> Vec<&'static str> {
  if require_audio && !ffmpeg.supports_encoder("aac") {
    return Vec::new();
  }
  let mut requested: Vec<&'static str> = match mode {
    RecordingGpuAcceleration::Off => Vec::new(),
    RecordingGpuAcceleration::Auto => auto_encoder_order().to_vec(),
    RecordingGpuAcceleration::Nvidia => vec!["h264_nvenc"],
    RecordingGpuAcceleration::Amd => vec!["h264_amf"],
    RecordingGpuAcceleration::Intel => vec!["h264_qsv"],
    RecordingGpuAcceleration::Apple => vec!["h264_videotoolbox"],
  };
  if ffmpeg.supports_encoder("libx264") && !requested.contains(&"libx264") {
    requested.push("libx264");
  }
  requested
    .into_iter()
    .filter(|encoder| ffmpeg.supports_encoder(encoder))
    .collect()
}

/// Probe candidate FFmpeg encoders with a minimal frame before selecting an export backend.
///
/// # Arguments
///
/// * `ffmpeg` - The FFmpeg.
/// * `candidates` - The candidates.
/// * `width` - The width in terminal columns.
/// * `height` - The height in terminal rows.
fn usable_encoders(
  ffmpeg: &FfmpegInstallation,
  candidates: Vec<&'static str>,
  width: u32,
  height: u32,
  cancellation: &TaskCancellation,
) -> Vec<&'static str> {
  candidates
    .into_iter()
    .take_while(|_| !cancellation.is_cancelled())
    .filter(|encoder| {
      ffmpeg_encoder_works(ffmpeg.executable(), encoder, width, height, cancellation)
    })
    .collect()
}

fn ffmpeg_encoder_works(
  ffmpeg: &Path,
  encoder: &str,
  width: u32,
  height: u32,
  cancellation: &TaskCancellation,
) -> bool {
  let size = format!("{width}x{height}");
  let mut command = Command::new(ffmpeg);
  command.args([
    "-hide_banner",
    "-loglevel",
    "error",
    "-nostats",
    "-y",
    "-f",
    "rawvideo",
    "-pixel_format",
    "rgb24",
    "-video_size",
    &size,
    "-framerate",
    "1",
    "-i",
    "pipe:0",
    "-frames:v",
    "1",
    "-an",
    "-c:v",
    encoder,
    "-pix_fmt",
    "yuv420p",
    "-f",
    "null",
    "-",
  ]);
  command
    .stdin(Stdio::piped())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
  suppress_command_window(&mut command);
  let mut child = match command.spawn() {
    Ok(child) => child,
    Err(_) => return false,
  };
  let stdin = child.stdin.take();
  let process = EncoderProcess::start(child, cancellation, 3);
  if let Some(mut stdin) = stdin {
    let frame = vec![0u8; width.saturating_mul(height).saturating_mul(3) as usize];
    let _ = stdin.write_all(&frame);
  }
  process.finish().is_ok_and(|(status, _)| status.success())
}

#[cfg(target_os = "windows")]
fn auto_encoder_order() -> &'static [&'static str] {
  &[
    "h264_nvenc",
    "h264_qsv",
    "h264_amf",
    "h264_mf",
    "h264_videotoolbox",
  ]
}

#[cfg(target_os = "macos")]
fn auto_encoder_order() -> &'static [&'static str] {
  &["h264_videotoolbox", "h264_nvenc", "h264_qsv", "h264_amf"]
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn auto_encoder_order() -> &'static [&'static str] {
  &["h264_nvenc", "h264_qsv", "h264_amf", "h264_videotoolbox"]
}

fn ffmpeg_bitrate(
  width: u32,
  height: u32,
  frame_rate: u16,
  quality: RecordingExportQuality,
) -> u64 {
  let bits_per_pixel = match quality {
    RecordingExportQuality::Compact => 6u64,
    RecordingExportQuality::Balanced => 10,
    RecordingExportQuality::High => 16,
  };
  u64::from(width)
    .saturating_mul(u64::from(height))
    .saturating_mul(u64::from(frame_rate))
    .saturating_mul(bits_per_pixel)
    .checked_div(100)
    .unwrap_or(0)
    .clamp(250_000, 80_000_000)
}

fn send_progress<E: From<VideoAsyncEvent>>(
  task_id: TaskId,
  completed_frames: u64,
  total_frames: u64,
  last_progress_percent: &mut u64,
  event_tx: &Sender<E>,
) {
  let percent = completed_frames.saturating_mul(100) / total_frames;
  if percent == *last_progress_percent {
    return;
  }
  *last_progress_percent = percent;
  let _ = event_tx.send(E::from(VideoAsyncEvent::Progress {
    task_id,
    completed_frames,
    total_frames,
  }));
}

#[cfg(windows)]
fn suppress_command_window(command: &mut Command) {
  use std::os::windows::process::CommandExt;
  const CREATE_NO_WINDOW: u32 = 0x0800_0000;
  command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn suppress_command_window(_command: &mut Command) {}

struct EncodedMp4Frame {
  sequence_parameter_set: Option<Vec<u8>>,
  picture_parameter_set: Option<Vec<u8>>,
  sample: Vec<u8>,
  is_sync: bool,
}

fn mp4_frame(
  bitstream: &openh264::encoder::EncodedBitStream<'_>,
) -> Result<EncodedMp4Frame, VideoExportError> {
  let mut sequence_parameter_set = None;
  let mut picture_parameter_set = None;
  let mut sample = Vec::new();
  let mut is_sync = bitstream.frame_type() == FrameType::IDR;
  for layer_index in 0..bitstream.num_layers() {
    let layer = bitstream
      .layer(layer_index)
      .ok_or_else(|| VideoExportError::new(VideoExportStage::Encode, "invalid encoded layer"))?;
    for nal_index in 0..layer.nal_count() {
      let raw_nal = layer.nal_unit(nal_index).ok_or_else(|| {
        VideoExportError::new(VideoExportStage::Encode, "invalid encoded NAL unit")
      })?;
      let nal = strip_annex_b_prefix(raw_nal).ok_or_else(|| {
        VideoExportError::new(VideoExportStage::Encode, "NAL unit has no Annex-B prefix")
      })?;
      let nal_type = nal[0] & 0x1f;
      match nal_type {
        7 => sequence_parameter_set = Some(nal.to_vec()),
        8 => picture_parameter_set = Some(nal.to_vec()),
        _ => {
          is_sync |= nal_type == 5;
          let length = u32::try_from(nal.len()).map_err(|_| {
            VideoExportError::new(VideoExportStage::Encode, "NAL unit is too large")
          })?;
          sample.extend_from_slice(&length.to_be_bytes());
          sample.extend_from_slice(nal);
        }
      }
    }
  }
  if sample.is_empty() {
    return Err(VideoExportError::new(
      VideoExportStage::Encode,
      "encoded frame has no video NAL units",
    ));
  }
  Ok(EncodedMp4Frame {
    sequence_parameter_set,
    picture_parameter_set,
    sample,
    is_sync,
  })
}

fn start_mp4(
  path: &Path,
  width: u16,
  height: u16,
  frame_rate: u16,
  sequence_parameter_set: Vec<u8>,
  picture_parameter_set: Vec<u8>,
) -> Result<Mp4Writer<BufWriter<File>>, VideoExportError> {
  let file = File::create(path)
    .map_err(|error| VideoExportError::new(VideoExportStage::Disk, error.to_string()))?;
  let config = Mp4Config {
    major_brand: "isom".parse().expect("valid MP4 brand"),
    minor_version: 512,
    compatible_brands: vec![
      "isom".parse().expect("valid MP4 brand"),
      "iso2".parse().expect("valid MP4 brand"),
      "avc1".parse().expect("valid MP4 brand"),
      "mp41".parse().expect("valid MP4 brand"),
    ],
    timescale: u32::from(frame_rate),
  };
  let mut writer = Mp4Writer::write_start(BufWriter::new(file), &config)
    .map_err(|error| VideoExportError::new(VideoExportStage::Mux, error.to_string()))?;
  writer
    .add_track(&TrackConfig {
      track_type: TrackType::Video,
      timescale: u32::from(frame_rate),
      language: "und".to_string(),
      media_conf: MediaConfig::AvcConfig(AvcConfig {
        width,
        height,
        seq_param_set: sequence_parameter_set,
        pic_param_set: picture_parameter_set,
      }),
    })
    .map_err(|error| VideoExportError::new(VideoExportStage::Mux, error.to_string()))?;
  Ok(writer)
}

fn encoder_config(profile: &RecordingProfile, frame_rate: u16) -> EncoderConfig {
  let (complexity, qp) = match profile.quality {
    RecordingExportQuality::Compact => (Complexity::Low, QpRange::new(28, 40)),
    RecordingExportQuality::Balanced => (Complexity::Medium, QpRange::new(20, 34)),
    RecordingExportQuality::High => (Complexity::High, QpRange::new(12, 28)),
  };
  EncoderConfig::new()
    // Use the screen-content mode accepted by OpenH264 validation, even though its enum also
    // names a non-real-time mode.
    .usage_type(UsageType::ScreenContentRealTime)
    // Disable rate control to retain every timeline frame; the configured QP interval controls
    // quality.
    .rate_control_mode(RateControlMode::Off)
    .max_frame_rate(FrameRate::from_hz(f32::from(frame_rate)))
    .complexity(complexity)
    .qp(qp)
    .intra_frame_period(IntraFramePeriod::from_num_frames(
      u32::from(frame_rate) * u32::from(profile.keyframe_interval_seconds),
    ))
    .skip_frames(false)
    .adaptive_quantization(false)
    .background_detection(false)
    .num_threads(1)
    .vui(VuiConfig::srgb())
}

fn sampled_frame_count(duration_us: u64, frame_rate: u16) -> u64 {
  duration_us
    .saturating_mul(u64::from(frame_rate))
    .saturating_add(999_999)
    .checked_div(1_000_000)
    .unwrap_or(0)
    .max(1)
}

fn export_progress(completed_frames: u64, total_frames: u64) -> VideoExportProgress {
  let ratio = if total_frames == 0 {
    0.0
  } else {
    (completed_frames as f32 / total_frames as f32).clamp(0.0, 1.0) * 0.99
  };
  VideoExportProgress {
    completed_frames,
    total_frames,
    ratio,
  }
}

fn strip_annex_b_prefix(bytes: &[u8]) -> Option<&[u8]> {
  if bytes.starts_with(&[0, 0, 0, 1]) {
    bytes.get(4..).filter(|bytes| !bytes.is_empty())
  } else if bytes.starts_with(&[0, 0, 1]) {
    bytes.get(3..).filter(|bytes| !bytes.is_empty())
  } else {
    None
  }
}

fn rgba_to_rgb(rgba: Vec<u8>) -> Vec<u8> {
  let mut rgb = Vec::with_capacity(rgba.len() / 4 * 3);
  for pixel in rgba.chunks_exact(4) {
    rgb.extend_from_slice(&pixel[..3]);
  }
  rgb
}

fn next_available_output_path<'a>(
  directory: &Path,
  source_path: &Path,
  reserved: impl IntoIterator<Item = &'a PathBuf>,
) -> PathBuf {
  let reserved = reserved.into_iter().collect::<Vec<_>>();
  let stem = source_path
    .file_stem()
    .and_then(|stem| stem.to_str())
    .filter(|stem| !stem.is_empty())
    .unwrap_or("recording");
  let direct = directory.join(format!("{stem}.mp4"));
  if !direct.exists() && !reserved.iter().any(|path| path.as_path() == direct) {
    return direct;
  }
  for suffix in 1u64.. {
    let candidate = directory.join(format!("{stem}_{suffix}.mp4"));
    if !candidate.exists() && !reserved.iter().any(|path| path.as_path() == candidate) {
      return candidate;
    }
  }
  unreachable!()
}

fn temporary_path(output_path: &Path, task_id: TaskId) -> PathBuf {
  output_path.with_extension(format!("mp4.task-{}.part", task_id.0))
}

fn cleanup_temporary_file(path: &Path) {
  if path.exists() {
    let _ = fs::remove_file(path);
  }
}

fn send_failed<E: From<VideoAsyncEvent>>(
  task_id: TaskId,
  task: &VideoExportTask,
  error: VideoExportError,
  event_tx: &Sender<E>,
) {
  let _ = event_tx.send(E::from(VideoAsyncEvent::Failed {
    task_id,
    source_path: task.source_path.clone(),
    output_path: task.output_path.clone(),
    stage: error.stage,
    error: error.message,
  }));
}

impl<E: From<VideoAsyncEvent> + Send + 'static> tg_service_async::AsyncJob<E> for VideoExportTask {
  fn run(
    self: Box<Self>,
    id: tg_service_async::TaskId,
    events: &crossbeam_channel::Sender<E>,
    cancellation: &tg_service_async::TaskCancellation,
  ) -> Result<(), String> {
    run_video_task(id, *self, events, cancellation)
  }

  fn write_target(&self, id: tg_service_async::TaskId) -> Option<(PathBuf, PathBuf)> {
    let temporary = self
      .output_path
      .with_extension(format!("mp4.task-{}.part", id.0));
    Some((self.output_path.clone(), temporary))
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use openh264::formats::YUVSource;
  use std::{
    io::BufReader,
    time::{Duration, SystemTime, UNIX_EPOCH},
  };
  use tg_service_storage::{RecordingGpuAcceleration, RecordingPixelScale};

  fn test_directory(name: &str) -> PathBuf {
    let nonce = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos();
    let path = std::env::temp_dir().join(format!(
      "tui-game-video-{name}-{}-{nonce}",
      std::process::id()
    ));
    fs::create_dir_all(&path).unwrap();
    path
  }

  #[test]
  fn sampled_frames_follow_the_timeline() {
    assert_eq!(sampled_frame_count(0, 30), 1);
    assert_eq!(sampled_frame_count(1_000_000, 30), 30);
    assert_eq!(sampled_frame_count(1_000_001, 30), 31);
  }

  #[test]
  fn progress_is_capped_before_finalization() {
    assert_eq!(export_progress(1, 2).ratio, 0.495);
    assert_eq!(export_progress(2, 2).ratio, 0.99);
    assert_eq!(export_progress(3, 2).ratio, 0.99);
  }

  #[test]
  fn hardware_bitrate_scales_with_quality() {
    let compact = ffmpeg_bitrate(1920, 1080, 60, RecordingExportQuality::Compact);
    let balanced = ffmpeg_bitrate(1920, 1080, 60, RecordingExportQuality::Balanced);
    let high = ffmpeg_bitrate(1920, 1080, 60, RecordingExportQuality::High);
    assert!(compact < balanced && balanced < high);
  }

  #[test]
  fn service_progress_is_monotonic_and_terminal_events_leave_the_active_queue() {
    let mut service = VideoService::new();
    let first = TaskId(10);
    let second = TaskId(11);
    service
      .active_exports
      .insert(first, VideoExportStatus::Queued);
    service
      .active_exports
      .insert(second, VideoExportStatus::Queued);
    service
      .source_paths
      .insert(first, PathBuf::from("source.json"));
    service.export_order.extend([first, second]);
    service.handle_engine_event(&VideoAsyncEvent::Progress {
      task_id: first,
      completed_frames: 25,
      total_frames: 100,
    });
    assert_eq!(service.active_export_count(), 2);
    assert_eq!(service.progress(first).unwrap().ratio, 0.2475);
    service.handle_engine_event(&VideoAsyncEvent::Finalizing { task_id: first });
    assert_eq!(service.progress(first).unwrap().ratio, 0.99);
    service.handle_engine_event(&VideoAsyncEvent::Saved {
      audio_omitted: false,
      task_id: first,
      source_path: PathBuf::from("source.json"),
      mp4_path: PathBuf::from("output.mp4"),
    });
    assert_eq!(service.active_export_count(), 1);
    assert!(service.status(first).is_none());
    assert!(!service.is_source_exporting(Path::new("source.json")));
  }

  #[test]
  fn annex_b_prefix_is_removed() {
    assert_eq!(strip_annex_b_prefix(&[0, 0, 0, 1, 0x67]), Some(&[0x67][..]));
    assert_eq!(strip_annex_b_prefix(&[0, 0, 1, 0x68]), Some(&[0x68][..]));
    assert_eq!(strip_annex_b_prefix(&[0x65]), None);
  }

  #[test]
  fn output_name_does_not_overwrite_existing_file() {
    let directory = test_directory("output-name");
    fs::write(directory.join("demo.mp4"), b"old").unwrap();
    fs::write(directory.join("demo_1.mp4"), b"old").unwrap();
    assert_eq!(
      next_available_output_path(
        &directory,
        Path::new("demo.json"),
        std::iter::empty::<&PathBuf>(),
      ),
      directory.join("demo_2.mp4")
    );
    fs::remove_dir_all(directory).unwrap();
  }

  #[test]
  fn pixel_scale_dimensions_are_even() {
    let deployment_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let rasterizer = TerminalFrameRasterizer::load(&[], &deployment_root).unwrap();
    for scale in [
      RecordingPixelScale::Half,
      RecordingPixelScale::Original,
      RecordingPixelScale::Double,
    ] {
      let (width, height) = rasterizer.dimensions(3, 5, scale);
      assert_eq!(width % 2, 0);
      assert_eq!(height % 2, 0);
    }
  }

  #[test]
  fn short_recording_exports_as_decodable_h264_mp4() {
    let directory = test_directory("encode");
    let source_path = directory.join("recording.json");
    let output_path = directory.join("recording.mp4.tmp");
    let document = serde_json::json!({
      "schema_version": tg_core_version::MEDIA_MANIFEST_VERSION,
      "started_at": "2026-07-21T20:20:32.895Z",
      "finished_at": "2026-07-21T20:20:32.929Z",
      "frame_rate": 30,
      "canvas": { "max_width": 2, "max_height": 1 },
      "duration_us": { "active": 33_334, "paused": 0, "wall": 33_334 },
      "palette": [
        { "text": "x", "foreground": { "type": "rgb", "value": [95, 215, 105] }, "background": null, "flags": 0, "continuation": false },
        { "text": "y", "foreground": { "type": "rgb", "value": [238, 205, 90] }, "background": null, "flags": 0, "continuation": false }
      ],
      "initial": { "width": 2, "height": 1, "rows": [[[2, 0]]] },
      "events": [{ "time_us": 33_333, "size": [2, 1], "changes": [[0, 1, [1]]] }]
    });
    fs::write(&source_path, serde_json::to_vec(&document).unwrap()).unwrap();
    let deployment_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let task = VideoExportTask {
      source_path,
      output_path: directory.join("recording.mp4"),
      ffmpeg: None,
      fonts: vec!["assets/fonts/mmo.ttf".to_string()],
      deployment_root,
      profile: RecordingProfile {
        gpu_acceleration: RecordingGpuAcceleration::Off,
        ..Default::default()
      },
    };
    let (event_tx, _event_rx) = crossbeam_channel::unbounded::<VideoAsyncEvent>();

    export_recording(
      TaskId(1),
      &task,
      &output_path,
      &event_tx,
      &TaskCancellation::new(TaskId(1)),
    )
    .unwrap();

    let size = fs::metadata(&output_path).unwrap().len();
    let mut reader =
      mp4::Mp4Reader::read_header(BufReader::new(File::open(&output_path).unwrap()), size).unwrap();
    let track = reader.tracks().get(&1).unwrap();
    assert_eq!(track.media_type().unwrap(), mp4::MediaType::H264);
    assert_eq!((track.width(), track.height()), (30, 36));
    assert_eq!(track.timescale(), 30);
    assert_eq!(track.sample_count(), 2);
    assert_eq!(track.duration(), Duration::from_micros(66_666));
    let avcc = &track.trak.mdia.minf.stbl.stsd.avc1.as_ref().unwrap().avcc;
    assert!(!avcc.sequence_parameter_sets.is_empty());
    assert!(!avcc.picture_parameter_sets.is_empty());
    let sps = avcc.sequence_parameter_sets[0].bytes.clone();
    let pps = avcc.picture_parameter_sets[0].bytes.clone();

    let mut decoder = openh264::decoder::Decoder::new().unwrap();
    let mut decoded = 0;
    for sample_id in 1..=track.sample_count() {
      let sample = reader.read_sample(1, sample_id).unwrap().unwrap();
      let mut annex_b = Vec::new();
      if sample_id == 1 {
        for parameter_set in [&sps, &pps] {
          annex_b.extend_from_slice(&[0, 0, 0, 1]);
          annex_b.extend_from_slice(parameter_set);
        }
      }
      let mut offset = 0;
      while offset < sample.bytes.len() {
        let length =
          u32::from_be_bytes(sample.bytes[offset..offset + 4].try_into().unwrap()) as usize;
        offset += 4;
        annex_b.extend_from_slice(&[0, 0, 0, 1]);
        annex_b.extend_from_slice(&sample.bytes[offset..offset + length]);
        offset += length;
      }
      if let Some(frame) = decoder.decode(&annex_b).unwrap() {
        assert_eq!(frame.dimensions(), (30, 36));
        decoded += 1;
      }
    }
    assert_eq!(decoded, 2);
    drop(reader);
    fs::remove_dir_all(directory).unwrap();
  }

  #[test]
  fn preview_styles_and_colors_survive_video_export() {
    use tg_core_style::{ComposedCell, TextColor};
    use tg_service_screenshot::ScreenshotService;
    let directory = test_directory("preview");
    let source_path = directory.join("preview.json");
    let frame = ScreenshotService::font_preview_frame();
    let color = |value: &TextColor| match value {
      TextColor::Rgb { r, g, b } | TextColor::ForceRgb { r, g, b } => {
        serde_json::json!({"type":"rgb","value":[r,g,b]})
      }
      TextColor::Terminal(color) => {
        serde_json::json!({"type":"terminal","value":format!("{color:?}").replace("Bright", "bright_").to_lowercase()})
      }
      TextColor::Transparent => serde_json::json!({"type":"transparent"}),
    };
    let mut palette = vec![
      serde_json::json!({"text":" ","foreground":null,"background":null,"flags":0,"continuation":false}),
    ];
    let mut rows = Vec::new();
    for y in 0..frame.height() {
      let mut row = Vec::new();
      for x in 0..frame.width() {
        let index = match frame.get(x, y).unwrap() {
          ComposedCell::Empty => 0,
          ComposedCell::Text(cell) => {
            let style = &cell.style;
            let flags = u16::from(style.bold)
              | u16::from(style.italic) << 1
              | u16::from(style.underline) << 2
              | u16::from(style.strike) << 3
              | u16::from(style.blink) << 4
              | u16::from(style.reverse) << 5
              | u16::from(style.hidden) << 6
              | u16::from(style.dim) << 7;
            palette.push(serde_json::json!({"text":cell.text,"foreground":style.foreground.as_ref().map(color),
              "background":style.background.as_ref().map(color),"flags":flags,"continuation":cell.is_continuation()}));
            palette.len() - 1
          }
        };
        row.push((1, index));
      }
      rows.push(row);
    }
    fs::write(
      &source_path,
      serde_json::to_vec(&serde_json::json!({
        "schema_version": tg_core_version::MEDIA_MANIFEST_VERSION,
        "started_at":"2026-09-29T00:00:00Z","finished_at":"2026-09-29T00:00:01Z",
        "frame_rate":30,"canvas":{"max_width":frame.width(),"max_height":frame.height()},
        "duration_us":{"active":1_000_000,"paused":0,"wall":1_000_000},"palette":palette,
        "initial":{"width":frame.width(),"height":frame.height(),"rows":rows},"events":[]
      }))
      .unwrap(),
    )
    .unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let rasterizer = TerminalFrameRasterizer::load(&[], &root).unwrap();
    let rect = ScreenshotService::whole_frame_rect(&frame).unwrap();
    let expected = rasterizer
      .render(&frame, rect, RecordingPixelScale::Original, |_, _| true)
      .unwrap();
    let playback = load_recording_playback(&source_path).unwrap();
    let restored = rasterizer
      .render(
        &playback.initial_frame(),
        rect,
        RecordingPixelScale::Original,
        |_, _| true,
      )
      .unwrap();
    assert_eq!(
      expected, restored,
      "video input must retain preview styles and colors"
    );
    let task = VideoExportTask {
      source_path,
      output_path: directory.join("preview.mp4"),
      ffmpeg: None,
      fonts: Vec::new(),
      deployment_root: root,
      profile: RecordingProfile {
        gpu_acceleration: RecordingGpuAcceleration::Off,
        ..Default::default()
      },
    };
    let (tx, _) = crossbeam_channel::unbounded::<VideoAsyncEvent>();
    export_recording(
      TaskId(9),
      &task,
      &task.output_path,
      &tx,
      &TaskCancellation::new(TaskId(9)),
    )
    .unwrap();
    let size = fs::metadata(&task.output_path).unwrap().len();
    let mut reader =
      mp4::Mp4Reader::read_header(BufReader::new(File::open(&task.output_path).unwrap()), size)
        .unwrap();
    let track = reader.tracks().get(&1).unwrap();
    assert_eq!(
      (u32::from(track.width()), u32::from(track.height())),
      expected.dimensions()
    );
    assert_eq!(track.sample_count(), 30);
    let avcc = &track.trak.mdia.minf.stbl.stsd.avc1.as_ref().unwrap().avcc;
    let mut header = Vec::new();
    for entry in [
      &avcc.sequence_parameter_sets[0].bytes,
      &avcc.picture_parameter_sets[0].bytes,
    ] {
      header.extend_from_slice(&[0, 0, 0, 1]);
      header.extend_from_slice(entry);
    }
    let mut decoder = openh264::decoder::Decoder::new().unwrap();
    let mut decoded = 0;
    for id in 1..=30 {
      let sample = reader.read_sample(1, id).unwrap().unwrap();
      let mut bytes = if id == 1 { header.clone() } else { Vec::new() };
      let mut offset = 0;
      while offset < sample.bytes.len() {
        let count =
          u32::from_be_bytes(sample.bytes[offset..offset + 4].try_into().unwrap()) as usize;
        offset += 4;
        bytes.extend_from_slice(&[0, 0, 0, 1]);
        bytes.extend_from_slice(&sample.bytes[offset..offset + count]);
        offset += count;
      }
      if let Some(image) = decoder.decode(&bytes).unwrap() {
        assert_eq!(
          image.dimensions(),
          (expected.width() as usize, expected.height() as usize)
        );
        decoded += 1;
      }
    }
    assert_eq!(decoded, 30);
    drop(reader);
    fs::remove_dir_all(directory).unwrap();
  }

  fn write_recording_with_audio(directory: &Path) -> PathBuf {
    let source_path = directory.join("recording.json");
    let audio_path = directory.join("recording.audio.wav");
    let mut wav = hound::WavWriter::create(
      &audio_path,
      hound::WavSpec {
        channels: 2,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
      },
    )
    .unwrap();
    for _ in 0..4_800 {
      wav.write_sample(0i16).unwrap();
      wav.write_sample(0i16).unwrap();
    }
    wav.finalize().unwrap();
    let document = serde_json::json!({
      "schema_version": tg_core_version::MEDIA_MANIFEST_VERSION,
      "started_at": "2026-07-21T20:20:32.895Z",
      "finished_at": "2026-07-21T20:20:32.995Z",
      "frame_rate": 30,
      "canvas": { "max_width": 2, "max_height": 1 },
      "duration_us": { "active": 100_000, "paused": 0, "wall": 100_000 },
      "audio": {
        "file": "recording.audio.wav",
        "codec": "pcm_s16le",
        "sample_rate": 48_000,
        "channels": 2,
        "duration_us": 100_000
      },
      "palette": [
        { "text": "x", "foreground": { "type": "rgb", "value": [95, 215, 105] }, "background": null, "flags": 0, "continuation": false }
      ],
      "initial": { "width": 2, "height": 1, "rows": [[[2, 0]]] },
      "events": []
    });
    fs::write(&source_path, serde_json::to_vec(&document).unwrap()).unwrap();
    source_path
  }

  #[test]
  fn recording_audio_is_omitted_when_ffmpeg_is_unavailable() {
    let directory = test_directory("audio-fallback");
    let source_path = write_recording_with_audio(&directory);
    let output_path = directory.join("recording.mp4.tmp");
    let task = VideoExportTask {
      source_path,
      output_path: directory.join("recording.mp4"),
      ffmpeg: None,
      fonts: Vec::new(),
      deployment_root: directory.clone(),
      profile: RecordingProfile {
        gpu_acceleration: RecordingGpuAcceleration::Auto,
        ..Default::default()
      },
    };
    let (event_tx, _event_rx) = crossbeam_channel::unbounded::<VideoAsyncEvent>();

    export_recording(
      TaskId(2),
      &task,
      &output_path,
      &event_tx,
      &TaskCancellation::new(TaskId(2)),
    )
    .unwrap();

    let size = fs::metadata(&output_path).unwrap().len();
    let reader =
      mp4::Mp4Reader::read_header(BufReader::new(File::open(&output_path).unwrap()), size).unwrap();
    assert_eq!(reader.tracks().len(), 1);
    assert_eq!(
      reader.tracks().get(&1).unwrap().media_type().unwrap(),
      mp4::MediaType::H264
    );
    drop(reader);
    fs::remove_dir_all(directory).unwrap();
  }

  #[test]
  #[ignore = "requires an external FFmpeg sidecar with H.264/AAC support"]
  fn cancel_running_ffmpeg_reaps_the_encoder() {
    let directory = test_directory("cancel-encoder");
    let ffmpeg = FfmpegService::new(&directory, directory.join("system"));
    let mut cmd =
      std::process::Command::new(ffmpeg.installation().expect("FFmpeg required").executable());
    let child = cmd
      .args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-re",
        "-f",
        "lavfi",
        "-i",
        "color=size=16x16:rate=1",
        "-f",
        "null",
        "-",
      ])
      .stdin(std::process::Stdio::null())
      .stderr(std::process::Stdio::piped())
      .spawn()
      .unwrap();
    let token = TaskCancellation::new(TaskId(77));
    let process = EncoderProcess::start(child, &token, 30);
    std::thread::sleep(Duration::from_millis(350));
    assert!(!process.handle.as_ref().unwrap().is_finished());
    let start = std::time::Instant::now();
    token.cancel();
    assert!(process.finish().is_err());
    assert!(start.elapsed() < Duration::from_secs(2));
    fs::remove_dir_all(directory).unwrap();
  }

  #[test]
  #[ignore = "requires an external FFmpeg sidecar with H.264/AAC support"]
  fn recording_with_audio_exports_as_h264_aac_mp4() {
    let directory = test_directory("audio-encode");
    let source_path = write_recording_with_audio(&directory);
    let output_path = directory.join("recording.mp4.tmp");
    let ffmpeg = FfmpegService::new(&directory, directory.join("system"));
    let task = VideoExportTask {
      source_path,
      output_path: directory.join("recording.mp4"),
      ffmpeg: ffmpeg.installation().cloned(),
      fonts: Vec::new(),
      deployment_root: directory.clone(),
      profile: RecordingProfile {
        gpu_acceleration: RecordingGpuAcceleration::Off,
        ..Default::default()
      },
    };
    let (event_tx, _event_rx) = crossbeam_channel::unbounded::<VideoAsyncEvent>();

    export_recording(
      TaskId(2),
      &task,
      &output_path,
      &event_tx,
      &TaskCancellation::new(TaskId(2)),
    )
    .unwrap();

    let size = fs::metadata(&output_path).unwrap().len();
    let reader =
      mp4::Mp4Reader::read_header(BufReader::new(File::open(&output_path).unwrap()), size).unwrap();
    assert_eq!(reader.tracks().len(), 2);
    assert!(
      reader
        .tracks()
        .values()
        .any(|track| track.media_type().unwrap() == mp4::MediaType::H264)
    );
    assert!(
      reader
        .tracks()
        .values()
        .any(|track| track.media_type().unwrap() == mp4::MediaType::AAC)
    );
    drop(reader);
    fs::remove_dir_all(directory).unwrap();
  }

  #[test]
  fn failed_export_removes_its_temporary_file() {
    let directory = test_directory("failure-cleanup");
    let source_path = directory.join("broken.json");
    let output_path = directory.join("broken.mp4");
    fs::write(&source_path, "{").unwrap();
    let task_id = TaskId(42);
    let task = VideoExportTask {
      source_path,
      output_path: output_path.clone(),
      ffmpeg: None,
      fonts: Vec::new(),
      deployment_root: directory.clone(),
      profile: RecordingProfile {
        gpu_acceleration: RecordingGpuAcceleration::Off,
        ..Default::default()
      },
    };
    let temporary = temporary_path(&output_path, task_id);
    fs::write(&temporary, b"stale").unwrap();
    let (event_tx, event_rx) = crossbeam_channel::unbounded::<VideoAsyncEvent>();

    assert!(run_video_task(task_id, task, &event_tx, &TaskCancellation::new(task_id)).is_err());
    assert!(!temporary.exists());
    assert!(event_rx.try_iter().any(|event| matches!(
      event,
      VideoAsyncEvent::Failed {
        task_id: TaskId(42),
        stage: VideoExportStage::Parse,
        ..
      }
    )));
    fs::remove_dir_all(directory).unwrap();
  }
}
