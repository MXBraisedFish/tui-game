//! Run with `cargo run --offline --locked -p tg-core-unicode --example unicode_smoke`.
//! Independent unicode smoke entry exercising widths, graphemes, direction, mirroring, and BiDi.

use tg_core_unicode::{
  TextDirection, char_width, contains_rtl_or_bidi_controls, display_width, grapheme_columns,
  graphemes, mirror_char, reorder_visual_graphemes,
};

fn main() {
  assert_eq!(display_width("Hello世界"), 9);
  assert_eq!(char_width('你'), 2);
  let parts = graphemes("e\u{0301}好");
  assert_eq!(parts.len(), 2);
  assert_eq!(parts[1].display_width, 2);

  assert_eq!(TextDirection::parse("rtl"), Some(TextDirection::Rtl));
  assert_eq!(TextDirection::Rtl.opposite(), TextDirection::Ltr);
  assert_eq!(mirror_char('('), ')');
  assert_eq!(mirror_char('❮'), '❯');
  assert!(!contains_rtl_or_bidi_controls("Hello 世界"));
  assert!(contains_rtl_or_bidi_controls("مرحبا"));

  let clusters: Vec<&str> = grapheme_columns("مرحبا abc 123").map(|(g, _)| g).collect();
  let order = reorder_visual_graphemes(&clusters, TextDirection::Rtl);
  let visual: String = order
    .iter()
    .map(|entry| clusters[entry.logical_index])
    .collect();
  assert_eq!(visual, "abc 123 ابحرم");

  println!("unicode ok: {parts:?}, visual={visual}");
}
