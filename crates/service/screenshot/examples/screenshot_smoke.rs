//! Verify structured capture and PNG export from a temporary deployment.
//!
//! Run with `cargo run -p tg-service-screenshot --example screenshot_smoke --locked`.
//! Requires the bundled font and a writable temp directory. An optional path saves the font preview.

use std::path::{Path, PathBuf};

use crossbeam_channel::unbounded;
use tg_core_style::{CanvasCell, ComposedCell, ComposedFrame};
use tg_service_async::{TaskCancellation, TaskId};
use tg_service_log::LogService;
use tg_service_screenshot::{
  ScreenshotAsyncEvent, ScreenshotRect, ScreenshotService, ScreenshotTask, TerminalFrameRasterizer,
  run_screenshot_task,
};
use tg_service_storage::{RecordingPixelScale, StorageService};

fn main() {
  let frame = ScreenshotService::font_preview_frame();
  let rect = ScreenshotService::whole_frame_rect(&frame).expect("preview frame is not empty");
  let text = ScreenshotService::plain_text(&frame, rect);
  assert!(!text.trim().is_empty(), "preview frame has visible text");
  println!(
    "screenshot ok: {} lines of plain text",
    text.lines().count()
  );
  // An optional destination writes the same rasterized fixture used by production exports.

  if let Some(output) = std::env::args_os().nth(1) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let start = std::time::Instant::now();
    let renderer = TerminalFrameRasterizer::load(&[], &root).expect("load deployment fonts");
    let loaded = start.elapsed();
    let image = renderer
      .render(&frame, rect, RecordingPixelScale::Original, |_, _| true)
      .expect("render preview");
    let rendered = start.elapsed() - loaded;
    let warm = std::time::Instant::now();
    let second = TerminalFrameRasterizer::load(&[], &root).unwrap();
    let warm_load = warm.elapsed();
    let repeated = second
      .render(&frame, rect, RecordingPixelScale::Original, |_, _| true)
      .unwrap();
    println!(
      "warm load {warm_load:?}, render {:?}",
      warm.elapsed() - warm_load
    );
    assert!(image == repeated);
    image.save(output).expect("save preview PNG");
    println!(
      "{}x{}; font loading {loaded:?}; render {rendered:?}",
      image.width(),
      image.height()
    );
  }

  round_trip_smoke();
}

fn round_trip_smoke() {
  let root = std::env::temp_dir().join(format!(
    "tg-screenshot-smoke-{}-{}",
    std::process::id(),
    std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .unwrap()
      .as_nanos()
  ));
  let fonts = root.join("assets/fonts");
  std::fs::create_dir_all(&fonts).unwrap();
  std::fs::copy(
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts/mmo.ttf"),
    fonts.join("mmo.ttf"),
  )
  .unwrap();
  let mut log = LogService::new();
  let storage = StorageService::new(root.clone(), &mut log).expect("isolated deployment root");

  let mut frame = ComposedFrame::new(5, 2);
  frame.set(0, 1, ComposedCell::Text(CanvasCell::new("outside")));
  frame.set(2, 1, ComposedCell::Text(CanvasCell::new("中")));
  frame.set(3, 1, ComposedCell::Text(CanvasCell::continuation()));
  frame.set(4, 1, ComposedCell::Text(CanvasCell::new("B")));
  let selection = ScreenshotRect {
    x: 2,
    y: 1,
    width: 3,
    height: 1,
  };
  assert_eq!(ScreenshotService::plain_text(&frame, selection), "中B");

  let png_path = storage.screenshot_dir_path().join("smoke-round-trip.png");
  let json_path = ScreenshotService::new()
    .write_json(&storage, &frame, selection, Some(&png_path), &mut log)
    .expect("write screenshot record");
  let document = ScreenshotService::read_json(&json_path).expect("read screenshot record");
  assert_eq!(document["selection"]["x"], 2);
  assert_eq!(document["plain_text"], "中B");
  assert_eq!(document["rich_text"][0][1]["x"], 2);

  let expected = TerminalFrameRasterizer::load(&[], &root)
    .unwrap()
    .render(&frame, selection, RecordingPixelScale::Original, |_, _| {
      true
    })
    .expect("render screenshot crop");
  let (event_tx, event_rx) = unbounded::<ScreenshotAsyncEvent>();
  run_screenshot_task(
    TaskId(7),
    ScreenshotTask {
      frame,
      selection,
      png_path: png_path.clone(),
      fonts: Vec::new(),
      deployment_root: root.clone(),
    },
    &event_tx,
    &TaskCancellation::new(TaskId(7)),
  )
  .expect("export screenshot crop");
  assert!(event_rx.try_iter().any(|event| {
    matches!(event, ScreenshotAsyncEvent::Saved { task_id: TaskId(7), png_path: path } if path == png_path)
  }));
  let saved = image::open(png_path).unwrap().into_rgba8();
  assert_eq!(saved, expected);
  println!(
    "round trip ok: cropped JSON and {}x{} PNG",
    saved.width(),
    saved.height()
  );
  std::fs::remove_dir_all(root).unwrap();
}
