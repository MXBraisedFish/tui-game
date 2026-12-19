//! Independent canvas smoke entry exercising the unified layer-slice API and checking its results.

use tg_core_geometry::Rect;
use tg_service_canvas::{CanvasService, CellEffectRegion, LayerBand, LayerGroupId, LayerSpec};
use tg_service_layout::LayoutService;
use tg_service_text_layout::{DrawTextParams, TextAlign, measure_draw_text};

fn main() {
  let mut layout = LayoutService::new();
  layout.resize_physical(20, 5);
  let mut canvas = CanvasService::new();
  canvas.begin_frame(&layout);

  let primary = canvas.ensure_primary_layer(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    0,
    true,
    None,
  );
  let slice = canvas.create_layer(LayerSpec::new(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    Rect {
      x: 2,
      y: 1,
      width: 4,
      height: 2,
    },
  ));
  let text = DrawTextParams::new(0, 0, "hello");
  assert!(canvas.draw_text_at(slice, 0, 0, &text));
  assert!(canvas.draw_text_at(primary, 0, 0, &text));
  assert_eq!(
    canvas
      .layer_cell(primary, 1, 0)
      .map(|cell| cell.text.as_str()),
    Some("e")
  );
  assert_eq!(canvas.layer(slice).map(|l| l.spec.rect.width), Some(4));

  let (buffer, origin) = canvas.cell_effect_buffer(slice).unwrap();
  assert_eq!(origin, (0, 0));
  buffer
    .transform_region(
      CellEffectRegion {
        x: 0,
        y: 0,
        width: 1,
        height: 1,
        include_continuation: false,
      },
      |mut cell| {
        cell.cell.text = "H".into();
        Ok::<_, ()>(cell)
      },
    )
    .unwrap();
  assert_eq!(
    canvas
      .cell_effect_buffer(slice)
      .unwrap()
      .0
      .get(0, 0)
      .unwrap()
      .text,
    "H"
  );

  let centered = canvas.ensure_primary_layer(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    0,
    true,
    None,
  );
  let text = DrawTextParams {
    text: "a\nabcdef".to_string(),
    line_align: TextAlign::Center,
    max_width: Some(20),
    ..Default::default()
  };
  let (width, height) = measure_draw_text(&text);
  assert_eq!((width, height), (6, 2));
  let x = layout.resolve_x(LayoutService::ALIGN_CENTER, width, 0);
  let y = layout.resolve_y(LayoutService::ALIGN_MIDDLE, height, 0);
  assert!(canvas.draw_text_at(centered, i32::from(x), i32::from(y), &text));
  assert_eq!(canvas.layer_cell(centered, x + 2, y).unwrap().text, "a");
  assert_eq!(canvas.layer_cell(centered, x, y + 1).unwrap().text, "a");
  assert_eq!(
    canvas
      .layer_cell(centered, x + width - 1, y + 1)
      .unwrap()
      .text,
    "f"
  );
  println!("canvas ok: layer {:?}", canvas.resolved_layer_clip(slice));
}
