//! Exercise spatial layer ownership, ordering, clipping, and source projection.

use tg_core_geometry::{Rect, Size};
use tg_core_style::CanvasCell;
use tg_service_canvas::{CanvasBuffer, CellSurface};
use tg_service_layer::{LayerBand, LayerGroupId, LayerPointerPolicy, LayerService, LayerSpec};
use tg_service_layout::{DockNode, LayoutService, RegionSize, SplitAxis};

fn main() {
  let mut layout = LayoutService::new();
  layout.resize_physical(20, 10);
  let mut layers = LayerService::new();
  layers.begin_frame(&layout);

  let primary = layers.ensure_primary_layer(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    0,
    true,
    None,
  );
  let mut root_spec = LayerSpec::new(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    Rect {
      x: 2,
      y: 2,
      width: 8,
      height: 5,
    },
  );
  root_spec.content_size = Size {
    width: 8,
    height: 5,
  };
  let root = layers.create_layer(root_spec);
  let mut child_spec = LayerSpec::new(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    Rect {
      x: 4,
      y: 3,
      width: 8,
      height: 4,
    },
  );
  child_spec.parent = Some(root);
  child_spec.content_size = Size {
    width: 8,
    height: 4,
  };
  let child = layers.create_layer(child_spec);
  let clip = layers
    .resolved_layer_clip(child)
    .expect("child should be visible");
  assert_eq!(
    clip,
    Rect {
      x: 4,
      y: 3,
      width: 6,
      height: 4
    }
  );

  let host = layers.create_layer(LayerSpec::new(
    LayerGroupId::HOST_CHROME,
    LayerBand::HostChrome,
    Rect {
      x: 0,
      y: 0,
      width: 20,
      height: 1,
    },
  ));
  let mut overlay_spec = LayerSpec::new(
    LayerGroupId::OVERLAY,
    LayerBand::Overlay,
    Rect {
      x: 1,
      y: 1,
      width: 3,
      height: 2,
    },
  );
  assert_eq!(overlay_spec.pointer_policy, LayerPointerPolicy::Auto);
  assert!(!overlay_spec.blocks_pointer());
  overlay_spec.opaque = true;
  assert!(overlay_spec.blocks_pointer());
  overlay_spec.pointer_policy = LayerPointerPolicy::Passthrough;
  assert!(!overlay_spec.blocks_pointer());
  overlay_spec.opaque = false;
  overlay_spec.pointer_policy = LayerPointerPolicy::Block;
  assert!(overlay_spec.blocks_pointer());
  overlay_spec.pointer_policy = LayerPointerPolicy::Auto;
  let overlay = layers.create_layer(overlay_spec);
  let ordered = layers.ordered_layers();
  assert!(
    ordered
      .iter()
      .position(|layer| layer.id == primary)
      .unwrap()
      < ordered.iter().position(|layer| layer.id == host).unwrap()
  );
  assert!(
    ordered.iter().position(|layer| layer.id == host).unwrap()
      < ordered
        .iter()
        .position(|layer| layer.id == overlay)
        .unwrap()
  );

  let group = layers.create_group(
    Rect {
      x: 5,
      y: 1,
      width: 4,
      height: 3,
    },
    7,
  );
  assert_eq!(
    layers.group_viewport(group),
    Rect {
      x: 5,
      y: 1,
      width: 4,
      height: 3,
    }
  );
  layers.set_group_viewport(
    group,
    Rect {
      x: 6,
      y: 2,
      width: 5,
      height: 2,
    },
    8,
  );
  assert_eq!(layers.group_viewport(group).x, 6);

  let mut scrolled = LayerSpec::new(
    group,
    LayerBand::Session,
    Rect {
      x: 1,
      y: 1,
      width: 4,
      height: 3,
    },
  );
  scrolled.source_x = 2;
  scrolled.source_y = 1;
  scrolled.scroll_x = 3;
  scrolled.scroll_y = 2;
  let scrolled_id = layers.create_layer(scrolled);
  let geometry = layers
    .layer_geometry(scrolled_id)
    .expect("geometry should resolve");
  assert_eq!(geometry.content_origin, (2, 0));
  assert_eq!(geometry.scroll_x, 3);
  assert_eq!(geometry.source_y, 1);

  layers.set_cell(root, 0, 0, CanvasCell::new("A"));
  assert_eq!(layers.layer_cell(root, 0, 0).unwrap().text, "A");
  layers.begin_cell_source_tracking(LayerGroupId::DEFAULT_SESSION);
  let mut before = CanvasBuffer::new(8, 5);
  before.track_surface(CellSurface(root.0), (0, 0));
  before.set(0, 0, CanvasCell::new("A"));
  let mut after = before.clone();
  after.set(0, 0, CanvasCell::new("B"));
  layers.apply_subtree_buffer_diff(root, &before, &after);
  assert_eq!(layers.layer_cell(root, 0, 0).unwrap().text, "B");
  assert!(layers.layer(root).unwrap().buffer.any_dirty_row());
  layers.clear_dirty_tracking();
  assert!(!layers.layer(root).unwrap().buffer.any_dirty_row());

  let (body, rail) = (layout.allocate_viewport(), layout.allocate_viewport());
  layout.set_dock_tree(Some(DockNode::Slot {
    id: body,
    size: RegionSize::Fill(1),
    visible: true,
  }));
  layout
    .split_region(
      body,
      SplitAxis::Horizontal,
      rail,
      RegionSize::Fixed(4),
      false,
    )
    .unwrap();
  let second = layers.create_group(Rect::default(), 2);
  assert!(layers.bind_group_viewport(group, Some(rail)));
  assert!(layers.bind_group_viewport(second, Some(body)));
  layers.begin_frame(&layout);
  assert_eq!(layers.group_viewport(group).x, 16);
  assert_eq!(layers.group_order_of(group), Some(8));
  let other = layers.create_layer(LayerSpec::new(
    second,
    LayerBand::Session,
    Rect {
      x: 0,
      y: 0,
      width: 4,
      height: 3,
    },
  ));
  let order = |service: &LayerService| {
    service
      .ordered_layers()
      .iter()
      .filter_map(|layer| [other, scrolled_id].contains(&layer.id).then_some(layer.id))
      .collect::<Vec<_>>()
  };
  assert_eq!(order(&layers), [other, scrolled_id]);
  layers.clear_dirty_tracking();
  assert!(layers.set_group_order(group, 1));
  assert!(layers.topology_dirty());
  assert_eq!(order(&layers), [scrolled_id, other]);
  layout.set_region_visible(rail, false);
  layers.begin_frame(&layout);
  assert_eq!(layers.group_viewport(group), Rect::default());
  assert_eq!(layers.group_viewport(second).width, 20);
  assert_eq!(layers.group_order_of(group), Some(1));
  println!("dynamic layers ok, bound viewports and in-place ordering verified");

  println!(
    "layer ok: layers={}, root={:?}, child={:?}",
    layers.ordered_layers().len(),
    root,
    child
  );
}
