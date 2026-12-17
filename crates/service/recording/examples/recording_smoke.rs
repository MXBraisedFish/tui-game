//! Verify recording write, resize, pause, and replay in a temporary deployment.
//!
//! Run with `cargo run -p tg-service-recording --example recording_smoke --locked`.
//! The system temporary directory must be writable. This example uses no audio device.

use std::{
  path::PathBuf,
  time::{Duration, Instant},
};

use tg_core_style::{CanvasCell, ComposedCell, ComposedFrame, TextColor, TextStyle};
use tg_service_async::{AsyncRuntime, TaskStatusEvent};
use tg_service_recording::{
  RecordingAsyncEvent, RecordingService, RecordingState, load_recording_playback,
  load_recording_playback_metadata,
};
use tg_service_storage::StorageService;

enum Event {
  Recording(RecordingAsyncEvent),
  Task,
}

impl From<RecordingAsyncEvent> for Event {
  fn from(event: RecordingAsyncEvent) -> Self {
    Self::Recording(event)
  }
}

impl From<TaskStatusEvent> for Event {
  fn from(_: TaskStatusEvent) -> Self {
    Self::Task
  }
}

fn main() {
  let mut recording = RecordingService::new();
  assert_eq!(recording.state(), RecordingState::Stopped);
  assert!(!recording.pause(), "nothing to pause while stopped");
  assert!(!recording.is_recording());

  let root = create_temp_dir("tg_recording_smoke");
  let missing = root.join("missing.tgr");
  assert!(load_recording_playback(&missing).is_none());
  let storage = StorageService::from_root_for_test(root.clone());
  let runtime = AsyncRuntime::<Event>::with_worker_count(1);
  let mut initial = ComposedFrame::new(4, 2);
  for y in 0..initial.height() {
    for x in 0..initial.width() {
      initial.set(
        x,
        y,
        ComposedCell::Text(CanvasCell::styled(" ", TextStyle::default())),
      );
    }
  }
  initial.set(
    0,
    0,
    ComposedCell::Text(CanvasCell::styled("X", TextStyle::default())),
  );
  initial.set(
    1,
    0,
    ComposedCell::Text(CanvasCell::styled(
      "界",
      TextStyle {
        foreground: Some(TextColor::Rgb { r: 1, g: 2, b: 3 }),
        bold: true,
        ..TextStyle::default()
      },
    )),
  );
  initial.set(2, 0, ComposedCell::Text(CanvasCell::continuation()));
  initial.set(3, 1, ComposedCell::Text(CanvasCell::new("Z")));
  assert!(recording.start(initial.clone(), Some(60), &storage));

  let mut narrow = ComposedFrame::new(3, 2);
  for y in 0..narrow.height() {
    for x in 0..narrow.width() {
      narrow.set(x, y, initial.get(x, y).unwrap().clone());
    }
  }
  recording.capture_presented_frame(&narrow);
  assert!(recording.pause());
  assert!(recording.resume());
  std::thread::sleep(Duration::from_millis(2));

  let mut last = initial.clone();
  last.set(
    0,
    0,
    ComposedCell::Text(CanvasCell::styled("B", TextStyle::default())),
  );
  recording.capture_presented_frame(&last);
  assert!(recording.stop(&runtime));
  let deadline = Instant::now() + Duration::from_secs(5);
  let path = 'saved: loop {
    for event in runtime.poll_events() {
      if let Event::Recording(event) = event {
        recording.handle_engine_event(&event);
        match event {
          RecordingAsyncEvent::Saved { path, .. } => break 'saved path,
          RecordingAsyncEvent::Failed { error, .. } => panic!("recording write failed: {error}"),
        }
      }
    }
    assert!(Instant::now() < deadline, "recording write timed out");
    std::thread::sleep(Duration::from_millis(5));
  };
  assert_eq!(recording.state(), RecordingState::Stopped);
  let metadata = load_recording_playback_metadata(&path).expect("read writer-produced header");
  let playback = load_recording_playback(&path)
    .unwrap_or_else(|| panic!("header readable but full replay failed: {}", path.display()));
  let mut frame = playback.initial_frame();
  assert_eq!(frame, initial);
  let written: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
  let events = written["events"].as_array().unwrap();
  assert_eq!(events.len(), 2);
  assert_eq!(events[0]["size"], serde_json::json!([3, 2]));
  assert_eq!(events[1]["size"], serde_json::json!([4, 2]));
  let mut cursor = 0;
  playback.apply_until(
    &mut frame,
    &mut cursor,
    events[0]["time_us"].as_u64().unwrap(),
  );
  assert_eq!(cursor, 1);
  let mut padded_narrow = initial;
  padded_narrow.set(3, 1, ComposedCell::Text(CanvasCell::new(" ")));
  assert_eq!(frame, padded_narrow);
  playback.apply_until(&mut frame, &mut cursor, metadata.duration_us);
  assert_eq!(cursor, 2);
  assert_eq!(frame, last);
  assert!(
    load_recording_playback(&path).is_some(),
    "reopen saved recording"
  );
  drop(runtime);
  std::fs::remove_dir_all(&root).expect("clean up temporary directory");
  println!("recording ok: async write, header, full replay and reopen");
}

fn create_temp_dir(prefix: &str) -> PathBuf {
  let nonce = std::time::SystemTime::now()
    .duration_since(std::time::UNIX_EPOCH)
    .unwrap_or_default()
    .as_nanos();
  let root = std::env::temp_dir().join(format!("{prefix}_{}_{nonce}", std::process::id()));
  std::fs::create_dir(&root)
    .unwrap_or_else(|error| panic!("create temporary directory {}: {error}", root.display()));
  root
}
