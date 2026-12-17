//! Exercise a writer-produced recording through the video service.

use std::{
  fs,
  path::PathBuf,
  time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tg_service_async::{AsyncRuntime, TaskStatusEvent};
use tg_service_canvas::CanvasCell;
use tg_service_ffmpeg::FfmpegService;
use tg_service_recording::{
  RecordingAsyncEvent, RecordingService, load_recording_playback_metadata, read_recording_playback,
};
use tg_service_render_pipeline::{ComposedCell, ComposedFrame};
use tg_service_rich_text::TextStyle;
use tg_service_storage::{RecordingGpuAcceleration, RecordingProfile, StorageService};
use tg_service_video::{VideoAsyncEvent, VideoService};

enum Event {
  Recording(RecordingAsyncEvent),
  Video(VideoAsyncEvent),
  Task,
}

impl From<RecordingAsyncEvent> for Event {
  fn from(event: RecordingAsyncEvent) -> Self {
    Self::Recording(event)
  }
}

impl From<VideoAsyncEvent> for Event {
  fn from(event: VideoAsyncEvent) -> Self {
    Self::Video(event)
  }
}

impl From<TaskStatusEvent> for Event {
  fn from(_: TaskStatusEvent) -> Self {
    Self::Task
  }
}

struct Deployment(PathBuf);

impl Drop for Deployment {
  fn drop(&mut self) {
    let _ = fs::remove_dir_all(&self.0);
  }
}

#[test]
fn writer_output_reopens_and_exports_with_built_in_encoder() {
  let nonce = SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .unwrap()
    .as_nanos();
  let root = Deployment(std::env::temp_dir().join(format!("tg-record-video-{nonce}")));
  let fonts = root.0.join("assets/fonts");
  fs::create_dir_all(&fonts).unwrap();
  fs::copy(
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/fonts/mmo.ttf"),
    fonts.join("mmo.ttf"),
  )
  .unwrap();
  let system = root.0.join("system");
  fs::create_dir_all(&system).unwrap();
  fs::write(
    system.join("dependencies.json"),
    r#"{"ffmpeg":{"enabled":false}}"#,
  )
  .unwrap();
  let storage = StorageService::from_root_for_test(root.0.clone());
  let runtime = AsyncRuntime::<Event>::with_worker_count(1);
  let mut recording = RecordingService::new();
  let mut frame = ComposedFrame::new(4, 2);
  frame.set(
    0,
    0,
    ComposedCell::Text(CanvasCell::styled("X", TextStyle::default())),
  );
  assert!(recording.start(frame.clone(), Some(60), &storage));
  frame.set(
    0,
    0,
    ComposedCell::Text(CanvasCell::styled("B", TextStyle::default())),
  );
  recording.capture_presented_frame(&frame);
  assert!(recording.stop(&runtime));
  let deadline = Instant::now() + Duration::from_secs(30);
  let source = 'recording: loop {
    for event in runtime.poll_events() {
      match event {
        Event::Recording(RecordingAsyncEvent::Saved { path, .. }) => break 'recording path,
        Event::Recording(RecordingAsyncEvent::Failed { error, .. }) => {
          panic!("write failed: {error}")
        }
        _ => {}
      }
    }
    assert!(Instant::now() < deadline, "recording write timed out");
    std::thread::sleep(Duration::from_millis(5));
  };
  let header = load_recording_playback_metadata(&source).expect("read header");
  let playback = read_recording_playback(&source).expect("read full timeline");
  let mut replay = playback.initial_frame();
  playback.apply_until(&mut replay, &mut 0, header.duration_us);
  assert_eq!(replay.get(0, 0), frame.get(0, 0));

  let mut video = VideoService::new();
  let task = video
    .submit_recording_export(
      &runtime,
      &storage,
      &FfmpegService::new(root.0.clone(), system),
      source.clone(),
      vec!["assets/fonts/mmo.ttf".to_string()],
      RecordingProfile {
        gpu_acceleration: RecordingGpuAcceleration::Off,
        ..Default::default()
      },
    )
    .unwrap();
  let output = 'video: loop {
    for event in runtime.poll_events() {
      match event {
        Event::Video(VideoAsyncEvent::Saved {
          task_id,
          source_path,
          mp4_path,
          ..
        }) => {
          assert_eq!(task_id, task);
          assert_eq!(source_path, source);
          break 'video mp4_path;
        }
        Event::Video(VideoAsyncEvent::Failed { stage, error, .. }) => panic!("{stage}: {error}"),
        _ => {}
      }
    }
    assert!(Instant::now() < deadline, "video export timed out");
    std::thread::sleep(Duration::from_millis(5));
  };
  let bytes = fs::read(output).unwrap();
  assert_eq!(&bytes[4..8], b"ftyp");
  assert!(bytes.windows(4).any(|bytes| bytes == b"avc1"));
  assert!(read_recording_playback(&source).is_ok());
}
