//! Composition of clipped base, host, widget, and top-layer cells.

use super::{ComposedCell, ComposedFrame};
use tg_core_style::{CanvasCell, TextColor};
use tg_core_unicode::graphemes;
use tg_service_canvas::CanvasService;
use tg_service_canvas::buffer::CanvasBuffer;
use tg_service_canvas::{CellSource, CellSurface, PreparedScrollBox, PreparedSurface};

trait CompositionTarget {
  fn background(&self, x: u16, y: u16) -> Option<Option<TextColor>>;
  fn write(&mut self, x: u16, y: u16, cell: CanvasCell, source: Option<CellSource>);
}

struct PresentationGrid<'a> {
  cells: &'a mut [ComposedCell],
  width: u16,
  height: u16,
}

impl PresentationGrid<'_> {
  fn index(&self, x: u16, y: u16) -> Option<usize> {
    (x < self.width && y < self.height)
      .then(|| usize::from(y) * usize::from(self.width) + usize::from(x))
  }
}

impl CompositionTarget for PresentationGrid<'_> {
  fn background(&self, x: u16, y: u16) -> Option<Option<TextColor>> {
    self.index(x, y).map(|index| match &self.cells[index] {
      ComposedCell::Text(cell) => cell.style.background.clone(),
      ComposedCell::Empty => None,
    })
  }
  fn write(&mut self, x: u16, y: u16, mut cell: CanvasCell, _source: Option<CellSource>) {
    // Presentation needs a physical space; completed-frame queries retain logical empty text.
    if cell.text.is_empty() && !cell.is_continuation() {
      cell.text.push(' ');
    }
    if let Some(index) = self.index(x, y) {
      self.cells[index] = ComposedCell::Text(cell);
    }
  }
}

impl CompositionTarget for CanvasBuffer {
  fn background(&self, x: u16, y: u16) -> Option<Option<TextColor>> {
    self.get(x, y).map(|cell| cell.style.background.clone())
  }
  fn write(&mut self, x: u16, y: u16, cell: CanvasCell, source: Option<CellSource>) {
    self.set_composited(x, y, cell, source);
  }
}

/// The frame compositor representation used by this module.
pub struct FrameCompositor;

impl Default for FrameCompositor {
  fn default() -> Self {
    Self::new()
  }
}

impl FrameCompositor {
  /// Create a frame compositor with its initial state.
  pub fn new() -> Self {
    Self
  }

  /// Combine prepared drawing surfaces into the frame presented to the physical terminal.
  pub fn compose(&self, canvas: &CanvasService) -> ComposedFrame {
    let host = canvas.host_buffer();
    let width = host.width();
    let height = host.height();
    let mut composed = ComposedFrame::new(width, height);
    let cells = composed.cells_mut();
    cells.fill(ComposedCell::Text(CanvasCell::blank()));
    let mut frame = PresentationGrid {
      cells,
      width,
      height,
    };

    let viewport = canvas.viewport();
    if let Some(buffer) = canvas.composed_canvas() {
      if viewport.x == 0 && viewport.y == 0 && buffer.width() == width && buffer.height() == height
      {
        blit_opaque_full(frame.cells, buffer);
      } else {
        overlay(&mut frame, buffer, viewport.x, viewport.y, true);
      }
    } else if viewport.x == 0
      && viewport.y == 0
      && canvas.base_buffer().width() == width
      && canvas.base_buffer().height() == height
    {
      blit_opaque_full(frame.cells, canvas.base_buffer());
      for surface in canvas.prepared_surfaces() {
        match surface {
          PreparedSurface::Slice(slice) if slice.visible => overlay_slice(
            &mut frame,
            slice,
            viewport.x.saturating_add(slice.rect.x),
            viewport.y.saturating_add(slice.rect.y),
          ),
          PreparedSurface::ScrollBox(scroll_box) if scroll_box.visible => {
            overlay_scroll_box(&mut frame, scroll_box, viewport.x, viewport.y)
          }
          _ => {}
        }
      }
    } else {
      overlay(
        &mut frame,
        canvas.base_buffer(),
        viewport.x,
        viewport.y,
        true,
      );
      for surface in canvas.prepared_surfaces() {
        match surface {
          PreparedSurface::Slice(slice) if slice.visible => overlay_slice(
            &mut frame,
            slice,
            viewport.x.saturating_add(slice.rect.x),
            viewport.y.saturating_add(slice.rect.y),
          ),
          PreparedSurface::ScrollBox(scroll_box) if scroll_box.visible => {
            overlay_scroll_box(&mut frame, scroll_box, viewport.x, viewport.y)
          }
          _ => {}
        }
      }
    }
    overlay(&mut frame, host, 0, 0, false);
    overlay(&mut frame, canvas.top_buffer(), 0, 0, false);

    composed
  }

  /// Compose developer surfaces in base coordinates before host and top-layer overlays.
  ///
  /// Preserve unwritten cells so character shaders can distinguish empty space from explicit
  /// spaces. Retain the original surfaces for pointer routing and subsequent frame preparation.
  pub fn compose_canvas(&self, canvas: &CanvasService) -> CanvasBuffer {
    let viewport = canvas.viewport();
    let mut frame = CanvasBuffer::new(viewport.width, viewport.height);
    frame.track_cell_sources(CellSurface::Base);
    overlay(&mut frame, canvas.base_buffer(), 0, 0, false);
    for surface in canvas.prepared_surfaces() {
      match surface {
        PreparedSurface::Slice(slice) if slice.visible => {
          overlay_slice(&mut frame, slice, slice.rect.x, slice.rect.y)
        }
        PreparedSurface::ScrollBox(scroll_box) if scroll_box.visible => {
          overlay_scroll_box(&mut frame, scroll_box, 0, 0)
        }
        _ => {}
      }
    }
    frame
  }
}

fn blit_opaque_full(dst: &mut [ComposedCell], buffer: &CanvasBuffer) {
  let src_cells = buffer.cells_slice();
  let src_written = buffer.written_slice();
  for ((slot, cell), &written) in dst.iter_mut().zip(src_cells).zip(src_written) {
    let mut out = cell.clone();
    if !written {
      out.text = tg_core_style::CellText::space();
    } else if out.text.is_empty() && !out.is_continuation() {
      out.text = tg_core_style::CellText::space();
    }
    if out.style.background == Some(TextColor::Transparent) {
      out.style.background = None;
    }
    *slot = ComposedCell::Text(out);
  }
}

fn overlay(
  frame: &mut impl CompositionTarget,
  buffer: &CanvasBuffer,
  ox: u16,
  oy: u16,
  opaque: bool,
) {
  let w = usize::from(buffer.width());
  let h = usize::from(buffer.height());
  let cells = buffer.cells_slice();
  let written = buffer.written_slice();
  if !opaque && !written.iter().any(|&flag| flag) {
    return;
  }
  for y in 0..h {
    let row_base = y * w;
    for x in 0..w {
      let idx = row_base + x;
      let is_written = written[idx];
      if !opaque && !is_written {
        continue;
      }
      let source = &cells[idx];
      let px = ox.saturating_add(x as u16);
      let py = oy.saturating_add(y as u16);
      if !is_written {
        let mut empty = source.clone();
        empty.text.clear();
        write_cell(
          frame,
          px,
          py,
          &empty,
          buffer.cell_source(x as u16, y as u16),
        );
      } else {
        write_cell(
          frame,
          px,
          py,
          source,
          buffer.cell_source(x as u16, y as u16),
        );
      }
    }
  }
}

fn overlay_slice(
  frame: &mut impl CompositionTarget,
  slice: &tg_service_canvas::PreparedSlice,
  ox: u16,
  oy: u16,
) {
  for y in 0..slice.rect.height {
    for x in 0..slice.rect.width {
      if !slice.opaque && !slice.buffer.is_written(x, y) {
        continue;
      }
      let Some(source) = slice.buffer.get(x, y) else {
        continue;
      };
      let mut source = source.clone();
      if !slice.buffer.is_written(x, y) {
        source.text.clear();
      }
      if source.style.background.is_none() {
        source.style.background = slice.background.clone();
      }
      write_cell(
        frame,
        ox.saturating_add(x),
        oy.saturating_add(y),
        &source,
        slice.buffer.cell_source(x, y),
      );
    }
  }
}

fn overlay_scroll_box(
  frame: &mut impl CompositionTarget,
  scroll_box: &PreparedScrollBox,
  ox: u16,
  oy: u16,
) {
  let content = scroll_box.layout.content_viewport_rect;
  let x0 = ox.saturating_add(content.x);
  let y0 = oy.saturating_add(content.y);
  let visible_width = content.width;
  let visible_height = content.height;
  for y in 0..visible_height {
    for x in 0..visible_width {
      let sx = scroll_box.scroll_x.saturating_add(x);
      let sy = scroll_box.scroll_y.saturating_add(y);
      let px = x0.saturating_add(x);
      let py = y0.saturating_add(y);
      if !scroll_box.opaque && !scroll_box.buffer.is_written(sx, sy) {
        continue;
      }
      let Some(source) = scroll_box.buffer.get(sx, sy) else {
        write_cell(frame, px, py, &CanvasCell::blank(), None);
        continue;
      };
      if source.is_continuation() {
        if x == 0 {
          if scroll_box.opaque {
            write_cell(frame, px, py, &CanvasCell::blank(), None);
          }
        } else {
          write_cell(frame, px, py, source, scroll_box.buffer.cell_source(sx, sy));
        }
        continue;
      }
      if is_clipped_wide_cell(source, sx, scroll_box.scroll_x, visible_width) {
        if scroll_box.opaque {
          write_cell(frame, px, py, &CanvasCell::blank(), None);
        }
        continue;
      }
      write_cell(frame, px, py, source, scroll_box.buffer.cell_source(sx, sy));
    }
  }
  draw_horizontal_scrollbar(frame, scroll_box, ox, oy);
  draw_vertical_scrollbar(frame, scroll_box, ox, oy);
}

fn draw_vertical_scrollbar(
  frame: &mut impl CompositionTarget,
  scroll_box: &PreparedScrollBox,
  ox: u16,
  oy: u16,
) {
  let Some(track) = scroll_box.layout.vertical_track_rect else {
    return;
  };
  let thumb = scroll_box.layout.vertical_thumb_rect;
  for y in 0..track.height {
    let cell_y = track.y.saturating_add(y);
    let is_thumb =
      thumb.is_some_and(|thumb| cell_y >= thumb.y && cell_y < thumb.y.saturating_add(thumb.height));
    let (ch, style) = if is_thumb {
      (
        scroll_box.scrollbar_style.thumb_char,
        scroll_box.scrollbar_style.thumb_style.clone(),
      )
    } else {
      (
        scroll_box.scrollbar_style.track_char,
        scroll_box.scrollbar_style.track_style.clone(),
      )
    };
    write_cell(
      frame,
      ox.saturating_add(track.x),
      oy.saturating_add(cell_y),
      &CanvasCell::styled(ch.to_string(), style),
      None,
    );
  }
}

fn draw_horizontal_scrollbar(
  frame: &mut impl CompositionTarget,
  scroll_box: &PreparedScrollBox,
  ox: u16,
  oy: u16,
) {
  let Some(track) = scroll_box.layout.horizontal_track_rect else {
    return;
  };
  let thumb = scroll_box.layout.horizontal_thumb_rect;
  for x in 0..track.width {
    let cell_x = track.x.saturating_add(x);
    let is_thumb =
      thumb.is_some_and(|thumb| cell_x >= thumb.x && cell_x < thumb.x.saturating_add(thumb.width));
    let (ch, style) = if is_thumb {
      (
        scroll_box.scrollbar_style.h_thumb_char,
        scroll_box.scrollbar_style.h_thumb_style.clone(),
      )
    } else {
      (
        scroll_box.scrollbar_style.h_track_char,
        scroll_box.scrollbar_style.h_track_style.clone(),
      )
    };
    write_cell(
      frame,
      ox.saturating_add(cell_x),
      oy.saturating_add(track.y),
      &CanvasCell::styled(ch.to_string(), style),
      None,
    );
  }
}

fn is_clipped_wide_cell(cell: &CanvasCell, sx: u16, scroll_x: u16, visible_width: u16) -> bool {
  let width = graphemes(&cell.text)
    .first()
    .map(|grapheme| grapheme.display_width)
    .unwrap_or(1);
  width > 1 && sx as usize + width > scroll_x as usize + visible_width as usize
}

fn write_cell(
  frame: &mut impl CompositionTarget,
  x: u16,
  y: u16,
  source: &CanvasCell,
  origin: Option<CellSource>,
) {
  let Some(background) = frame.background(x, y) else {
    return;
  };
  let mut cell = source.clone();
  if cell.style.background == Some(TextColor::Transparent) {
    cell.style.background = background;
  }
  frame.write(x, y, cell, origin);
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn processed_canvas_preserves_host_overlays_geometry_and_frame_reset() {
    use tg_service_layout::{LayoutService, Rect};
    let mut layout = LayoutService::new();
    layout.resize_physical(5, 4);
    layout.set_developer_viewport(Rect {
      x: 1,
      y: 1,
      width: 3,
      height: 2,
    });
    let mut canvas = CanvasService::new();
    canvas.begin_frame(&layout);
    canvas.prepare(1, vec![], &layout);
    canvas.styled_text(0, 0, "a", Default::default());
    canvas.host_cell(2, 1, CanvasCell::new("H"));
    let compositor = FrameCompositor::new();
    let ordinary = compositor.compose(&canvas);
    let mut processed = compositor.compose_canvas(&canvas);
    assert!(!processed.is_written(2, 1));
    assert!(canvas.set_composed_canvas(processed.clone()));
    assert_eq!(compositor.compose(&canvas), ordinary);
    processed.set(0, 0, CanvasCell::new("b"));
    processed.set(1, 0, CanvasCell::new("c"));
    assert!(canvas.set_composed_canvas(processed));
    let frame = compositor.compose(&canvas);
    assert!(matches!(frame.get(1, 1), Some(ComposedCell::Text(cell)) if cell.text == "b"));
    assert!(matches!(frame.get(2, 1), Some(ComposedCell::Text(cell)) if cell.text == "H"));
    assert_eq!(canvas.cell_at(0, 0).unwrap().text, "a");
    assert!(!canvas.set_composed_canvas(CanvasBuffer::new(1, 1)));
    canvas.begin_frame(&layout);
    assert!(canvas.composed_canvas().is_none());
  }
  use tg_core_style::TextStyle;
  use tg_service_canvas::{SliceFrame, SliceId, SurfaceFrame};
  use tg_service_layout::{LayoutService, Rect};

  #[test]
  fn compose_copies_text() {
    let mut canvas = CanvasService::new();
    canvas.styled_text(1, 2, "a", TextStyle::default());

    let frame = FrameCompositor::new().compose(&canvas);

    assert!(matches!(
      frame.get(1, 2),
      Some(ComposedCell::Text(cell)) if cell.text == "a"
    ));
  }

  #[test]
  fn compose_keeps_full_frame_and_applies_slice_source_crop() {
    let mut layout = LayoutService::new();
    layout.resize_physical(12, 6);
    let mut canvas = CanvasService::new();
    canvas.begin_frame(&layout);
    canvas.prepare(
      1,
      vec![SurfaceFrame::Slice(SliceFrame {
        event_passthrough: false,
        id: SliceId(1),
        rect: Rect {
          x: 0,
          y: 0,
          width: 6,
          height: 1,
        },
        source_x: 4,
        source_y: 0,
        visible: true,
        opaque: false,
        background: None,
      })],
      &layout,
    );
    assert!(canvas.styled_text_on(SliceId(1), 0, 0, "abcdefghij", TextStyle::default(),));

    let frame = FrameCompositor::new().compose(&canvas);

    assert_eq!((frame.width(), frame.height()), (12, 6));
    let row = (0..6)
      .map(|x| match frame.get(x, 0).unwrap() {
        ComposedCell::Text(cell) => cell.text.as_str(),
        ComposedCell::Empty => " ",
      })
      .collect::<String>();
    assert_eq!(row, "efghij");
    assert!(matches!(
      frame.get(6, 0),
      Some(ComposedCell::Text(cell)) if cell.text == " "
    ));
  }

  #[test]
  fn switching_object_pools_drops_previous_slice_content_even_when_ids_match() {
    let mut layout = LayoutService::new();
    layout.resize_physical(4, 2);
    let slice = SliceId(1);
    let frame = || {
      vec![SurfaceFrame::Slice(SliceFrame {
        event_passthrough: false,
        id: slice,
        rect: Rect {
          x: 0,
          y: 0,
          width: 4,
          height: 2,
        },
        source_x: 0,
        source_y: 0,
        visible: true,
        opaque: false,
        background: None,
      })]
    };
    let mut canvas = CanvasService::new();
    canvas.begin_frame(&layout);
    canvas.prepare(11, frame(), &layout);
    assert!(canvas.styled_text_on(slice, 0, 0, "OLD!", TextStyle::default()));
    assert!(matches!(
      FrameCompositor::new().compose(&canvas).get(0, 0),
      Some(ComposedCell::Text(cell)) if cell.text == "O"
    ));

    canvas.begin_frame(&layout);
    canvas.prepare(22, frame(), &layout);
    let composed = FrameCompositor::new().compose(&canvas);

    assert_eq!(composed.width(), 4);
    assert_eq!(composed.height(), 2);
    assert!((0..4).all(|x| matches!(
      composed.get(x, 0),
      Some(ComposedCell::Text(cell)) if cell.text == " "
    )));
  }
}
