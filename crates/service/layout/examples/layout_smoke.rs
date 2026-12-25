//! Independent layout smoke entry exercising the public API and checking its results.

use tg_core_geometry::{Rect, Size};
use tg_service_layout::{
  ALIGN_END, ALIGN_START, DockNode, FloatingBase, FloatingPlacement, FloatingRegionSpec,
  LayoutService, RegionSize, SplitAxis, TextDirection, resolve_x_for_direction,
};

fn main() {
  assert_eq!(
    LayoutService::new().physical_size(),
    Size {
      width: 95,
      height: 24
    }
  );
  let mut layout = LayoutService::with_physical_size(Size {
    width: 100,
    height: 40,
  });
  layout.set_developer_viewport(Rect {
    x: 10,
    y: 5,
    width: 200,
    height: 20,
  });
  assert_eq!(
    layout.developer_width(),
    90,
    "viewport is clipped to the physical width"
  );
  let x = layout.resolve_x(LayoutService::ALIGN_CENTER, 10, 0);
  assert_eq!(x, 40);
  let grouped = LayoutService::resolve_rect_in(
    Size {
      width: 20,
      height: 10,
    },
    LayoutService::ALIGN_RIGHT,
    LayoutService::ALIGN_BOTTOM,
    4,
    2,
    1,
    1,
  );
  assert_eq!((grouped.x, grouped.y), (15, 7));
  let bounds = Size {
    width: 20,
    height: 10,
  };
  assert_eq!(
    resolve_x_for_direction(bounds, ALIGN_START, 4, 1, TextDirection::Ltr),
    1
  );
  assert_eq!(
    LayoutService::resolve_x_in_direction(bounds, ALIGN_START, 4, 1, TextDirection::Rtl),
    15
  );
  assert_eq!(
    LayoutService::resolve_x_in_direction(bounds, ALIGN_END, 4, 1, TextDirection::Rtl),
    1
  );
  assert_eq!(
    layout.resolve_x_with_direction(LayoutService::ALIGN_START, 10, 2, TextDirection::Rtl),
    78
  );
  let (body, bar, sidebar, popup) = (
    layout.allocate_viewport(),
    layout.allocate_viewport(),
    layout.allocate_viewport(),
    layout.allocate_viewport(),
  );
  layout.set_dock_tree(Some(DockNode::Slot {
    id: body,
    size: RegionSize::Fill(1),
    visible: true,
  }));
  layout
    .split_region(body, SplitAxis::Vertical, bar, RegionSize::Fixed(3), true)
    .unwrap();
  layout
    .split_region(
      body,
      SplitAxis::Horizontal,
      sidebar,
      RegionSize::Fixed(25),
      false,
    )
    .unwrap();
  layout.upsert_floating_region(
    popup,
    FloatingRegionSpec {
      base: FloatingBase::Region(sidebar),
      placement: FloatingPlacement::Inset {
        top: 1,
        right: 1,
        bottom: 1,
        left: 1,
      },
      visible: true,
    },
  );
  assert_eq!(
    layout.group_viewport_rect(body),
    Rect {
      x: 0,
      y: 3,
      width: 75,
      height: 37
    }
  );
  assert_eq!(
    layout.group_viewport_rect(popup),
    Rect {
      x: 76,
      y: 4,
      width: 23,
      height: 35
    }
  );
  assert!(
    layout
      .set_region_visible(bar, false)
      .iter()
      .any(|change| change.id == bar && !change.visible)
  );
  assert_eq!(
    layout.group_viewport_rect(body),
    Rect {
      x: 0,
      y: 0,
      width: 75,
      height: 40
    }
  );
  assert_eq!(
    layout.group_viewport_rect(popup),
    Rect {
      x: 76,
      y: 1,
      width: 23,
      height: 38
    }
  );
  let _ = layout.take_region_changes();
  layout.resize_physical(80, 30);
  assert!(
    layout
      .take_region_changes()
      .iter()
      .any(|change| change.id == popup && change.current.x == 56)
  );
  assert!(layout.is_region_visible(popup));
  layout.remove_dock_region(sidebar);
  assert!(!layout.is_region_visible(popup));
  assert_eq!(layout.group_viewport_rect(body).width, 80);
  assert_eq!(
    layout.developer_viewport_rect(),
    Rect {
      x: 10,
      y: 5,
      width: 70,
      height: 20
    }
  );
  println!("dynamic layout ok, nested docking, hidden bar, resize and floating base verified");

  println!(
    "layout ok: viewport {:?}, centered x {x}",
    layout.developer_viewport_rect()
  );
}
