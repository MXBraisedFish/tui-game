//! Independent text layout smoke entry exercising the public API and checking its results.

use tg_service_text_layout::{
  DrawTextParams, TextAlign, TextDirection, TextWrapMode, layout_text_lines, measure_draw_text,
};

fn main() {
  let params = DrawTextParams {
    text: "Hello 世界 wrap".to_string(),
    max_width: Some(6),
    wrap_mode: TextWrapMode::Auto,
    ..DrawTextParams::default()
  };
  let lines = layout_text_lines(&params);
  assert!(lines.len() > 1, "text wraps at width 6");
  assert!(lines.iter().all(|line| line.width <= 6));
  let (width, height) = measure_draw_text(&params);
  assert_eq!(height as usize, lines.len());

  assert_eq!(
    TextAlign::Start.resolve(TextDirection::Ltr),
    TextAlign::Left
  );
  assert_eq!(
    TextAlign::Start.resolve(TextDirection::Rtl),
    TextAlign::Right
  );
  assert_eq!(TextAlign::End.resolve(TextDirection::Rtl), TextAlign::Left);

  let rtl_lines = layout_text_lines(&DrawTextParams {
    text: "(مرحبا) 123".to_string(),
    text_direction: TextDirection::Rtl,
    ..DrawTextParams::default()
  });
  let rtl_visual: String = rtl_lines[0]
    .items
    .iter()
    .map(|item| item.text.as_str())
    .collect();
  assert_eq!(rtl_visual, "123 (ابحرم)");

  println!("text_layout ok: {width}x{height}, rtl={rtl_visual}");
}
