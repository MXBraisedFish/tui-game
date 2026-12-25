//! Exercise retained-layer and standalone-buffer rendering primitives.

use tg_core_style::{CanvasCell, TerminalColor, TextColor, TextStyle};
use tg_service_canvas::CanvasBuffer;
use tg_service_layer::{LayerBand, LayerGroupId, LayerService};
use tg_service_render::{BorderStyle, RenderService};
use tg_service_text_layout::{
  DrawTextParams, TextAlign, TextDirection, TextMode, layout_text_lines,
};

fn main() {
  let mut layers = LayerService::new();
  layers.resize_physical(20, 8);
  let layer = layers.ensure_primary_layer(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    0,
    true,
    None,
  );
  let mut render = RenderService::new();

  assert!(render.draw_border_rect(
    &mut layers,
    layer,
    0,
    0,
    6,
    3,
    &BorderStyle::Line,
    None,
    None,
    None,
    None,
  ));
  assert!(render.draw_filled_rect_styled(
    &mut layers,
    layer,
    7,
    0,
    3,
    2,
    '#',
    TextStyle::default(),
  ));
  assert!(render.erase_rect(&mut layers, layer, 8, 0, 1, 1));

  let mut auto_rich = DrawTextParams::new(0, 4, "f%<bold>R");
  assert!(render.draw_text(&mut layers, layer, &auto_rich));
  auto_rich.text_mode = TextMode::Plain;
  auto_rich.y = 5;
  assert!(render.draw_text(&mut layers, layer, &auto_rich));
  let mut explicit_rich = DrawTextParams::new(0, 6, "<bold>X");
  explicit_rich.text_mode = TextMode::Rich;
  assert!(render.draw_text(&mut layers, layer, &explicit_rich));

  assert!(render.draw_styled_text(&mut layers, layer, 7, 3, "界Z", TextStyle::default(),));
  let red = TextColor::Terminal(TerminalColor::Red);
  assert!(layers.set_cell(
    layer,
    12,
    3,
    CanvasCell::styled(
      "x",
      TextStyle {
        background: Some(red),
        ..Default::default()
      }
    ),
  ));
  assert!(render.draw_styled_text(
    &mut layers,
    layer,
    12,
    3,
    "y",
    TextStyle {
      background: Some(TextColor::Transparent),
      ..Default::default()
    },
  ));

  let mut buffer = CanvasBuffer::new(8, 5);
  assert!(render.draw_text_to_buffer(&mut buffer, &DrawTextParams::new(0, 0, "T")));
  assert!(render.draw_styled_text_to_buffer(&mut buffer, 1, 0, "S", TextStyle::default()));
  let lines = layout_text_lines(&DrawTextParams::new(2, 0, "L"));
  assert!(render.draw_layout_lines_to_buffer(
    &mut buffer,
    2,
    0,
    tg_service_text_layout::TextAlign::Left,
    &lines,
  ));
  assert!(render.draw_filled_rect_to_buffer(&mut buffer, 0, 1, 8, 1, '.', TextStyle::default(),));
  assert!(render.draw_border_rect_to_buffer(
    &mut buffer,
    4,
    2,
    4,
    3,
    &BorderStyle::Line,
    None,
    None,
    None,
    None,
  ));
  assert!(render.erase_rect_to_buffer(&mut buffer, 1, 1, 1, 1));

  let cell = |x, y| layers.layer_cell(layer, x, y).expect("cell in layer");
  assert_eq!(cell(0, 0).text, "┌");
  assert_eq!(cell(5, 2).text, "┘");
  assert_eq!(cell(7, 0).text, "#");
  assert_eq!(cell(8, 0).text, " ");
  assert_eq!(cell(0, 4).text, "R");
  assert!(cell(0, 4).style.bold);
  for (offset, character) in "f%<bold>R".chars().enumerate() {
    assert_eq!(cell(offset as u16, 5).text, character.to_string());
  }
  assert_eq!(cell(0, 6).text, "X");
  assert!(cell(0, 6).style.bold);
  assert_eq!(cell(7, 3).text, "界");
  assert!(cell(8, 3).is_continuation());
  assert_eq!(cell(9, 3).text, "Z");
  assert_eq!(cell(12, 3).style.background, Some(red));
  assert_eq!(buffer.get(0, 0).unwrap().text, "T");
  assert_eq!(buffer.get(0, 1).unwrap().text, ".");
  assert_eq!(buffer.get(1, 0).unwrap().text, "S");
  assert_eq!(buffer.get(2, 0).unwrap().text, "L");
  assert_eq!(buffer.get(1, 1).unwrap().text, " ");
  assert_eq!(buffer.get(4, 2).unwrap().text, "┌");

  let mut dir_buffer = CanvasBuffer::new(12, 4);
  let block = layout_text_lines(&DrawTextParams::new(0, 0, "ABCD\nZ"));
  assert!(render.draw_layout_lines_to_buffer_with_direction(
    &mut dir_buffer,
    1,
    0,
    TextAlign::Start,
    TextDirection::Ltr,
    &block,
  ));
  assert!(render.draw_layout_lines_to_buffer_with_direction(
    &mut dir_buffer,
    1,
    2,
    TextAlign::Start,
    TextDirection::Rtl,
    &block,
  ));
  assert_eq!(dir_buffer.get(1, 1).unwrap().text, "Z");
  assert_eq!(dir_buffer.get(4, 3).unwrap().text, "Z");
  assert_eq!(dir_buffer.get(1, 3).unwrap().text, " ");

  println!(
    "render ok: text modes, wide cells, transparent backgrounds, shapes, buffer drawing, and directional alignment"
  );
}
