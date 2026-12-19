//! Run with `cargo run -p tg-service-copy-mode --example copy_mode_smoke --locked`.
//! This example needs no terminal or resources.

use tg_core_style::{CanvasCell, ComposedCell, ComposedFrame, TerminalColor, TextColor, TextStyle};
use tg_service_copy_mode::{CopyModeService, CopyRect};

fn main() {
  let mut copy_mode = CopyModeService::new();
  assert!(copy_mode.freeze_frame().is_none());
  let mut frame = ComposedFrame::new(3, 1);
  let style = TextStyle {
    foreground: Some(TextColor::Terminal(TerminalColor::Red)),
    ..Default::default()
  };
  frame.set(1, 0, ComposedCell::Text(CanvasCell::styled("<", style)));
  copy_mode.remember_presented_frame(frame);
  let frozen = copy_mode.freeze_frame().unwrap();
  copy_mode.remember_presented_frame(ComposedFrame::new(2, 2));
  let whole = CopyModeService::whole_frame_rect(&frozen).unwrap();
  assert_eq!(CopyModeService::plain_text(&frozen, whole), " <");
  let selected = CopyModeService::normalize_selection(
    &frozen,
    CopyRect {
      x: 1,
      y: 0,
      width: 8,
      height: 5,
    },
  )
  .unwrap();
  assert_eq!((selected.width, selected.height), (2, 1));
  assert_eq!(
    CopyModeService::rich_text(&frozen, selected),
    "f%<fg:red>\\<<reset> "
  );
  println!("copy mode ok");
}
