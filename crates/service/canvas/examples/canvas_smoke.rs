//! Exercise the standalone two-dimensional canvas buffer.

use tg_core_style::CanvasCell;
use tg_service_canvas::{CanvasBuffer, CellEffectCell, CellEffectRegion, CellSource, CellSurface};

fn main() {
  let mut buffer = CanvasBuffer::new(6, 2);
  buffer.set(0, 0, CanvasCell::new("A"));
  assert_eq!(buffer.get(0, 0).map(|cell| cell.text.as_str()), Some("A"));
  assert!(buffer.is_written(0, 0));
  assert!(buffer.any_dirty_row());
  assert_ne!(buffer.dirty_row_mask()[0] & 1, 0);
  buffer.clear_dirty_rows();
  assert!(!buffer.any_dirty_row());

  buffer.track_surface(CellSurface(7), (10, 20));
  buffer.set(1, 0, CanvasCell::new("界"));
  buffer.set(2, 0, CanvasCell::continuation());
  assert_eq!(
    buffer.cell_source(1, 0),
    Some(CellSource {
      surface: CellSurface(7),
      x: 11,
      y: 20,
    })
  );
  assert!(buffer.owned_cells().is_some());

  let region = CellEffectRegion {
    x: 2,
    y: 0,
    width: 1,
    height: 1,
    include_continuation: false,
  };
  assert!(buffer.select_region(region).is_empty());
  let region_with_head = CellEffectRegion {
    include_continuation: true,
    ..region
  };
  assert_eq!(buffer.select_region(region_with_head)[0].x, 1);
  buffer
    .transform_region(region_with_head, |mut cell| {
      cell.x = 3;
      Ok::<_, ()>(cell)
    })
    .expect("wide-cell move should succeed");
  assert_eq!(buffer.get(3, 0).map(|cell| cell.text.as_str()), Some("界"));
  assert!(buffer.get(4, 0).is_some_and(CanvasCell::is_continuation));
  assert!(!buffer.is_written(1, 0));

  buffer.write_effect_cell(CellEffectCell {
    x: 4,
    y: 0,
    cell: CanvasCell::new("界"),
    written: true,
    source: None,
  });
  assert!(!buffer.is_written(3, 0));
  assert_eq!(buffer.get(4, 0).map(|cell| cell.text.as_str()), Some("界"));
  assert!(buffer.get(5, 0).is_some_and(CanvasCell::is_continuation));
  buffer.write_effect_cell(CellEffectCell {
    x: 5,
    y: 0,
    cell: CanvasCell::new("X"),
    written: true,
    source: None,
  });
  assert!(!buffer.is_written(4, 0));
  assert_eq!(buffer.get(5, 0).map(|cell| cell.text.as_str()), Some("X"));

  buffer
    .transform_region(
      CellEffectRegion {
        x: 5,
        y: 0,
        width: 1,
        height: 1,
        include_continuation: false,
      },
      |mut cell| {
        cell.x = 0;
        cell.cell = CanvasCell::new("Z");
        Ok::<_, ()>(cell)
      },
    )
    .expect("single-cell effect should succeed");
  assert_eq!(buffer.get(0, 0).map(|cell| cell.text.as_str()), Some("Z"));
  assert!(buffer.any_dirty_row());

  println!(
    "canvas ok: {}x{}, dirty_words={}",
    buffer.width(),
    buffer.height(),
    buffer.dirty_row_mask().len()
  );
}
