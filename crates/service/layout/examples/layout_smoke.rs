//! Independent layout smoke entry exercising the public API and checking its results.

use tg_core_geometry::{Rect, Size};
use tg_service_layout::LayoutService;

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
  println!(
    "layout ok: viewport {:?}, centered x {x}",
    layout.developer_viewport_rect()
  );
}
