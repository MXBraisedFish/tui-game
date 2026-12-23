//! Exercise frame diffing, dirty-row output, writer recovery, and cached redraw.

use std::io::{self, Write};

use tg_core_style::{CanvasCell, ComposedCell, ComposedFrame, TextStyle};
use tg_service_presenter::FramePresenter;
use tg_service_terminal::TerminalService;

#[derive(Default)]
struct Sink(Vec<u8>);

impl Write for Sink {
  fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
    self.0.extend_from_slice(bytes);
    Ok(bytes.len())
  }

  fn flush(&mut self) -> io::Result<()> {
    Ok(())
  }
}

struct FailedSink;

impl Write for FailedSink {
  fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
    Err(io::Error::other("configured presenter smoke failure"))
  }

  fn flush(&mut self) -> io::Result<()> {
    Ok(())
  }
}

fn frame(rows: &[&str]) -> ComposedFrame {
  let width = rows
    .iter()
    .map(|row| row.chars().count())
    .max()
    .unwrap_or(0) as u16;
  let mut frame = ComposedFrame::new(width, rows.len() as u16);
  for (y, row) in rows.iter().enumerate() {
    for (x, character) in row.chars().enumerate() {
      frame.set(
        x as u16,
        y as u16,
        ComposedCell::Text(CanvasCell::styled(
          character.to_string(),
          TextStyle::default(),
        )),
      );
    }
  }
  frame
}

fn main() {
  let initial = frame(&["ROW0", "ROW1"]);
  let changed = frame(&["ROW0", "NEW1"]);
  let mut presenter = FramePresenter::new();
  let mut sink = Sink::default();
  presenter
    .present_to_writer(&initial, &mut sink, false, None, true, None)
    .expect("present initial frame");
  let first_output = String::from_utf8(sink.0.clone()).expect("ANSI output is UTF-8");
  assert!(first_output.contains("ROW0"));
  assert!(first_output.contains("ROW1"));

  sink.0.clear();
  presenter
    .present_to_writer(&changed, &mut sink, false, None, true, Some(&[1 << 1]))
    .expect("present changed row");
  let dirty_output = String::from_utf8(sink.0.clone()).expect("ANSI output is UTF-8");
  assert!(
    dirty_output.contains("NE"),
    "dirty output was {dirty_output:?}"
  );
  assert!(!dirty_output.contains("ROW0"));

  sink.0.clear();
  presenter
    .present_to_writer(&changed, &mut sink, false, None, true, Some(&[0]))
    .expect("skip clean rows");
  assert!(sink.0.is_empty());

  assert!(
    presenter
      .present_to_writer(&frame(&["FAIL"]), &mut FailedSink, false, None, true, None)
      .is_err()
  );
  let retry = frame(&["BACK"]);
  sink.0.clear();
  presenter
    .present_to_writer(&retry, &mut sink, false, None, true, None)
    .expect("full redraw after failed write");
  let retry_output = String::from_utf8(sink.0.clone()).expect("ANSI output is UTF-8");
  assert!(retry_output.contains("BACK"));
  assert!(retry_output.starts_with("\u{1b}[1;1H"));

  let mut writerless = FramePresenter::new();
  let mut terminal = TerminalService::new();
  writerless
    .present(&initial, &mut terminal, false, None)
    .expect("cache frame without attached writer");
  writerless
    .redraw_cached(&mut terminal, true, None)
    .expect("redraw cached frame while writerless");
  sink.0.clear();
  writerless
    .present_to_writer(&initial, &mut sink, false, None, true, None)
    .expect("present cached frame to an attached writer");
  assert!(
    String::from_utf8(sink.0.clone())
      .expect("ANSI output is UTF-8")
      .contains("ROW0")
  );

  println!("presenter ok: dirty rows, unchanged frames, failure recovery, cached redraw");
}
