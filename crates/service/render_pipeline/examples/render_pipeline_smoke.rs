//! Independent render pipeline smoke entry exercising multi-band composition and source tracking.

use tg_core_geometry::Rect;
use tg_core_style::{ComposedCell, TerminalColor, TextColor, TextStyle};
use tg_service_canvas::{
  CanvasService, CellEffectRegion, CellSurface, LayerBand, LayerGroupId, LayerSpec,
};
use tg_service_render_pipeline::FrameCompositor;

pub(crate) fn main() {
  let mut canvas = CanvasService::new();
  canvas.resize_physical(10, 4);
  let primary = canvas.ensure_primary_layer(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    0,
    true,
    None,
  );
  canvas.draw_styled_text(primary, 1, 2, "a", TextStyle::default());

  let compositor = FrameCompositor::new();
  let frame = compositor.compose(&canvas);
  assert!(matches!(
    frame.get(1, 2),
    Some(ComposedCell::Text(cell)) if cell.text == "a"
  ));

  let mut processed = compositor.compose_group(&canvas, LayerGroupId::DEFAULT_SESSION);
  processed.set(1, 2, tg_core_style::CanvasCell::new("b"));
  assert!(canvas.set_group_composed_override(LayerGroupId::DEFAULT_SESSION, processed));
  let frame = compositor.compose(&canvas);
  assert!(matches!(
    frame.get(1, 2),
    Some(ComposedCell::Text(cell)) if cell.text == "b"
  ));
  assert_eq!(canvas.layer_cell(primary, 1, 2).unwrap().text, "a");

  source_views_preserve_occlusion_and_project_canvas_changes();
  embedded_sources_survive_later_parent_drawing();
  println!("render_pipeline ok: composed cell (1, 2) = \"a\"");
}

fn region(x: i32, width: u16) -> CellEffectRegion {
  CellEffectRegion {
    x,
    y: 0,
    width,
    height: 1,
    include_continuation: false,
  }
}

fn white() -> TextStyle {
  TextStyle {
    foreground: Some(TextColor::Terminal(TerminalColor::BrightWhite)),
    ..Default::default()
  }
}

fn green() -> TextColor {
  TextColor::Terminal(TerminalColor::Green)
}

fn source_views_preserve_occlusion_and_project_canvas_changes() {
  let mut canvas = CanvasService::new();
  canvas.resize_physical(8, 2);
  let primary = canvas.ensure_primary_layer(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    0,
    true,
    None,
  );
  let mut s1 = LayerSpec::new(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    Rect {
      x: 1,
      y: 0,
      width: 3,
      height: 1,
    },
  );
  s1.layer_order = 1;
  let slice1 = canvas.create_layer(s1);
  let mut s2 = LayerSpec::new(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    Rect {
      x: 3,
      y: 0,
      width: 3,
      height: 1,
    },
  );
  s2.layer_order = 2;
  let slice2 = canvas.create_layer(s2);

  canvas.begin_cell_source_tracking(LayerGroupId::DEFAULT_SESSION);
  canvas.draw_styled_text(primary, 0, 0, "888", white());
  canvas.draw_styled_text(slice1, 0, 0, "aaa", white());
  canvas.draw_styled_text(slice2, 0, 0, "bbb", white());

  let mut composed = FrameCompositor::new().compose_group(&canvas, LayerGroupId::DEFAULT_SESSION);
  let changes = composed
    .transform_region_with_sources(region(0, 6), |mut cell| {
      cell.cell.style.foreground = Some(green());
      Ok::<_, ()>(cell)
    })
    .unwrap();
  canvas.project_cell_changes(&changes, true);
  let snapshot = canvas.snapshot_cells(LayerGroupId::DEFAULT_SESSION, &composed);
  assert_eq!(
    snapshot
      .cells(None, region(0, 6))
      .iter()
      .map(|cell| cell.cell.text.as_str())
      .collect::<String>(),
    "8aabbb"
  );
  for (surface, chars, green_indices) in [
    (CellSurface(primary), "888", vec![0]),
    (CellSurface(slice1), "aaa", vec![0, 1]),
    (CellSurface(slice2), "bbb", vec![0, 1, 2]),
  ] {
    let cells = snapshot.cells(Some(surface), region(0, 3));
    assert_eq!(
      cells
        .iter()
        .map(|cell| cell.cell.text.as_str())
        .collect::<String>(),
      chars
    );
    for (index, cell) in cells.iter().enumerate() {
      assert_eq!(
        cell.cell.style.foreground == Some(green()),
        green_indices.contains(&index)
      );
    }
  }
}

fn embedded_sources_survive_later_parent_drawing() {
  let mut canvas = CanvasService::new();
  canvas.resize_physical(6, 2);
  let primary = canvas.ensure_primary_layer(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    0,
    true,
    None,
  );
  let mut child_spec = LayerSpec::new(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    Rect {
      x: 0,
      y: 0,
      width: 3,
      height: 1,
    },
  );
  child_spec.parent = Some(primary);
  child_spec.layer_order = 1;
  let child = canvas.create_layer(child_spec);

  canvas.begin_cell_source_tracking(LayerGroupId::DEFAULT_SESSION);
  canvas.draw_styled_text(primary, 0, 0, "PPP", white());
  canvas.draw_styled_text(child, 0, 0, "aaa", white());
  assert!(canvas.flatten_layer_into(child, primary));
  canvas.layer_mut(child).unwrap().spec.visible = false;
  canvas.draw_styled_text(primary, 1, 0, "X", white());

  let mut composed = FrameCompositor::new().compose_group(&canvas, LayerGroupId::DEFAULT_SESSION);
  let changes = composed
    .transform_region_with_sources(region(0, 3), |mut cell| {
      cell.cell.style.foreground = Some(green());
      Ok::<_, ()>(cell)
    })
    .unwrap();
  canvas.project_cell_changes(&changes, true);
  let snapshot = canvas.snapshot_cells(LayerGroupId::DEFAULT_SESSION, &composed);
  let base = snapshot.cells(Some(CellSurface(primary)), region(0, 3));
  assert_eq!(
    base
      .iter()
      .map(|cell| cell.cell.text.as_str())
      .collect::<String>(),
    "PXP"
  );
  assert_ne!(base[0].cell.style.foreground, Some(green()));
  assert_eq!(base[1].cell.style.foreground, Some(green()));
  let child_cells = snapshot.cells(Some(CellSurface(child)), region(0, 3));
  assert_eq!(
    child_cells
      .iter()
      .map(|cell| cell.cell.text.as_str())
      .collect::<String>(),
    "aaa"
  );
  assert_eq!(child_cells[0].cell.style.foreground, Some(green()));
  assert_ne!(child_cells[1].cell.style.foreground, Some(green()));
  assert_eq!(child_cells[2].cell.style.foreground, Some(green()));
}
