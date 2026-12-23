//! Independent compositor smoke test.

use tg_core_geometry::Rect;
use tg_core_style::{CanvasCell, TextStyle};
use tg_service_canvas::{CanvasBuffer, CellSurface};
use tg_service_compositor::FrameCompositor;
use tg_service_layer::{LayerBand, LayerGroupId, LayerService, LayerSpec};

fn main() {
  let mut layers = LayerService::new();
  layers.resize_physical(8, 2);
  let base = layers.ensure_primary_layer(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    0,
    true,
    None,
  );
  assert!(layers.set_cell(base, 0, 0, CanvasCell::styled("A", TextStyle::default())));
  let popup = layers.create_layer(LayerSpec::new(
    LayerGroupId::SYSTEM_POPUP,
    LayerBand::SystemPopup,
    Rect {
      x: 1,
      y: 0,
      width: 2,
      height: 1,
    },
  ));
  assert!(layers.set_cell(popup, 0, 0, CanvasCell::styled("P", TextStyle::default())));
  let compositor = FrameCompositor::new();
  let frame = compositor.compose(&layers);
  assert!(
    matches!(frame.get(0, 0), Some(tg_core_style::ComposedCell::Text(cell)) if cell.text == "A")
  );
  assert!(
    matches!(frame.get(1, 0), Some(tg_core_style::ComposedCell::Text(cell)) if cell.text == "P")
  );
  let group = compositor.compose_group(&layers, LayerGroupId::DEFAULT_SESSION);
  assert_eq!(group.width(), 8);
  let mut override_buffer = CanvasBuffer::new(8, 2);
  override_buffer.track_cell_sources(CellSurface(base.0));
  override_buffer.set(0, 0, CanvasCell::styled("O", TextStyle::default()));
  assert!(layers.set_group_composed_override(LayerGroupId::DEFAULT_SESSION, override_buffer));
  let overridden = compositor.compose(&layers);
  assert!(matches!(
    overridden.get(0, 0),
    Some(tg_core_style::ComposedCell::Text(cell)) if cell.text == "O"
  ));
  assert!(!compositor.dirty_rows(&layers).is_empty());

  let (presented, capture, dirty) = compositor.compose_with_popup_capture(&layers, true);
  assert!(!dirty.is_empty());
  let capture = capture.expect("popup-free capture");
  assert!(matches!(
    capture.get(0, 0),
    Some(tg_core_style::ComposedCell::Text(cell)) if cell.text == "O"
  ));
  assert!(matches!(
    presented.get(1, 0),
    Some(tg_core_style::ComposedCell::Text(cell)) if cell.text == "P"
  ));

  let mut band_layers = LayerService::new();
  band_layers.resize_physical(4, 1);
  let session = band_layers.create_layer(LayerSpec::new(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    Rect {
      x: 0,
      y: 0,
      width: 1,
      height: 1,
    },
  ));
  let chrome = band_layers.create_layer(LayerSpec::new(
    LayerGroupId::HOST_CHROME,
    LayerBand::HostChrome,
    Rect {
      x: 0,
      y: 0,
      width: 1,
      height: 1,
    },
  ));
  let overlay = band_layers.create_layer(LayerSpec::new(
    LayerGroupId::OVERLAY,
    LayerBand::Overlay,
    Rect {
      x: 0,
      y: 0,
      width: 1,
      height: 1,
    },
  ));
  let popup_band = band_layers.create_layer(LayerSpec::new(
    LayerGroupId::SYSTEM_POPUP,
    LayerBand::SystemPopup,
    Rect {
      x: 0,
      y: 0,
      width: 1,
      height: 1,
    },
  ));
  for (id, text) in [
    (session, "S"),
    (chrome, "C"),
    (overlay, "O"),
    (popup_band, "P"),
  ] {
    assert!(band_layers.set_cell(id, 0, 0, CanvasCell::styled(text, TextStyle::default())));
  }
  assert!(matches!(
    compositor.compose(&band_layers).get(0, 0),
    Some(tg_core_style::ComposedCell::Text(cell)) if cell.text == "P"
  ));

  let mut subtree_layers = LayerService::new();
  subtree_layers.resize_physical(8, 2);
  let parent = subtree_layers.create_layer(LayerSpec::new(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    Rect {
      x: 0,
      y: 0,
      width: 6,
      height: 1,
    },
  ));
  let child = subtree_layers
    .create_embedded_layer(
      parent,
      Rect {
        x: 2,
        y: 0,
        width: 2,
        height: 1,
      },
      (0, 0),
      None,
      true,
    )
    .expect("embedded child");
  assert!(subtree_layers.set_cell(child, 0, 0, CanvasCell::styled("X", TextStyle::default())));
  let subtree = compositor
    .compose_layer_subtree(&subtree_layers, parent)
    .expect("subtree");
  assert_eq!(subtree.get(2, 0).unwrap().text, "X");
  assert!(compositor.flatten_layer_into(&mut subtree_layers, child, parent));
  assert_eq!(subtree_layers.layer_cell(parent, 2, 0).unwrap().text, "X");
  println!("compositor ok");
}
