//! Independent rich text smoke entry exercising the public API and checking its results.

use tg_service_rich_text::{RichTextService, TextMode};

fn main() {
  let service = RichTextService::new();
  let rich = service.parse_mode("plain <b>bold</b>", None, TextMode::Rich);
  let bold = rich
    .segments
    .iter()
    .find(|segment| segment.text == "bold")
    .expect("bold segment");
  assert!(bold.style.bold);
  let escaped = service.parse(r"\f%<b>literal</b>", None);
  assert_eq!(escaped.segments[0].text, "f%<b>literal</b>");
  println!("rich_text ok: {} segments", rich.segments.len());
}
