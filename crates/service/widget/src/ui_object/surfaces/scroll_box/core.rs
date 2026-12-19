//! Shared scrollbox geometry, wheel/drag math, and RenderService-backed scrollbar painting.

use tg_core_input::ScrollDirection;
use tg_core_style::TextColor;
use tg_core_unicode::char_width;
use tg_service_canvas::{CanvasService, LayerId};
use tg_service_layout::{Rect, Size};
use tg_service_render::RenderService;

use super::types::{ScrollbarAxis, ScrollbarStyle, ScrollbarVisibility};

/// Report whether every configured scrollbar glyph occupies exactly one terminal cell.
pub(crate) fn scrollbar_style_chars_valid(style: &ScrollbarStyle) -> bool {
  [
    style.track_char,
    style.thumb_char,
    style.h_track_char,
    style.h_thumb_char,
  ]
  .into_iter()
  .all(|ch| char_width(ch) == 1)
}

/// Replace any invalid-width scrollbar glyph with its default single-cell glyph.
pub(crate) fn sanitize_scrollbar_style(style: &mut ScrollbarStyle) {
  let default = ScrollbarStyle::default();
  if char_width(style.track_char) != 1 {
    style.track_char = default.track_char;
  }
  if char_width(style.thumb_char) != 1 {
    style.thumb_char = default.thumb_char;
  }
  if char_width(style.h_track_char) != 1 {
    style.h_track_char = default.h_track_char;
  }
  if char_width(style.h_thumb_char) != 1 {
    style.h_thumb_char = default.h_thumb_char;
  }
}

/// Solve coupled vertical/horizontal scrollbar visibility to a fixed point.
///
/// # Arguments
///
/// * `viewport` - Available container dimensions in terminal cells.
/// * `content` - Logical scrollable content dimensions in terminal cells.
/// * `vertical_policy` - Visibility rule for the vertical scrollbar.
/// * `horizontal_policy` - Visibility rule for the horizontal scrollbar.
/// * `deduct_vertical` - Whether a visible vertical bar reduces available content width.
/// * `deduct_horizontal` - Whether a visible horizontal bar reduces available content height.
pub(crate) fn resolve_scrollbar_visibility(
  viewport: Size,
  content: Size,
  vertical_policy: ScrollbarVisibility,
  horizontal_policy: ScrollbarVisibility,
  deduct_vertical: bool,
  deduct_horizontal: bool,
) -> (bool, bool) {
  let mut vertical = scrollbar_visible(
    vertical_policy,
    content.height,
    viewport.height,
    viewport.height,
  );
  let mut horizontal = scrollbar_visible(
    horizontal_policy,
    content.width,
    viewport.width,
    viewport.width,
  );

  for _ in 0..4 {
    let available_height = viewport
      .height
      .saturating_sub(u16::from(deduct_horizontal && horizontal));
    let available_width = viewport
      .width
      .saturating_sub(u16::from(deduct_vertical && vertical));
    let next_vertical = scrollbar_visible(
      vertical_policy,
      content.height,
      available_height,
      viewport.height,
    );
    let next_horizontal = scrollbar_visible(
      horizontal_policy,
      content.width,
      available_width,
      viewport.width,
    );
    if (next_vertical, next_horizontal) == (vertical, horizontal) {
      break;
    }
    vertical = next_vertical;
    horizontal = next_horizontal;
  }
  (vertical, horizontal)
}

fn scrollbar_visible(
  policy: ScrollbarVisibility,
  content: u16,
  available: u16,
  axis_extent: u16,
) -> bool {
  match policy {
    ScrollbarVisibility::Always => axis_extent > 0,
    ScrollbarVisibility::Auto => axis_extent > 0 && content > available,
    ScrollbarVisibility::Never => false,
  }
}

/// Compute the thumb rectangle along `track` for a scroll offset and content extent.
pub(crate) fn scrollbar_thumb_rect(
  track: Rect,
  axis: ScrollbarAxis,
  scroll: u16,
  max_scroll: u16,
  content_extent: u16,
  minimum_thumb_extent: u16,
) -> Rect {
  let track_extent = match axis {
    ScrollbarAxis::Vertical => track.height,
    ScrollbarAxis::Horizontal => track.width,
  };
  let thumb_extent = if max_scroll == 0 {
    track_extent
  } else {
    ((u32::from(track_extent) * u32::from(track_extent)) / u32::from(content_extent.max(1)))
      .max(u32::from(minimum_thumb_extent))
      .min(u32::from(track_extent)) as u16
  };
  let travel = track_extent.saturating_sub(thumb_extent);
  let thumb_offset = if max_scroll == 0 {
    0
  } else {
    (u32::from(scroll.min(max_scroll)) * u32::from(travel) / u32::from(max_scroll)) as u16
  };
  match axis {
    ScrollbarAxis::Vertical => Rect {
      x: track.x,
      y: track.y.saturating_add(thumb_offset),
      width: track.width,
      height: thumb_extent,
    },
    ScrollbarAxis::Horizontal => Rect {
      x: track.x.saturating_add(thumb_offset),
      y: track.y,
      width: thumb_extent,
      height: track.height,
    },
  }
}

/// Resolve a mouse-wheel direction into a signed `(dx, dy)` scroll step, when enabled.
pub(crate) fn wheel_scroll_delta(
  direction: Option<ScrollDirection>,
  vertical_step: u16,
  horizontal_step: u16,
  allow_vertical: bool,
  allow_horizontal: bool,
) -> Option<(i32, i32)> {
  match direction {
    Some(ScrollDirection::Up) if allow_vertical => Some((0, -i32::from(vertical_step))),
    Some(ScrollDirection::Down) if allow_vertical => Some((0, i32::from(vertical_step))),
    Some(ScrollDirection::Left) if allow_horizontal => Some((-i32::from(horizontal_step), 0)),
    Some(ScrollDirection::Right) if allow_horizontal => Some((i32::from(horizontal_step), 0)),
    _ => None,
  }
}

/// Convert a clamped thumb position along its track travel into a content scroll offset.
pub(crate) fn scroll_offset_from_thumb_position(
  thumb_offset: i64,
  travel: u16,
  max_scroll: u16,
  round_nearest: bool,
) -> u16 {
  if travel == 0 {
    return 0;
  }
  let travel = i64::from(travel);
  let clamped = thumb_offset.clamp(0, travel);
  let numerator = clamped * i64::from(max_scroll) + if round_nearest { travel / 2 } else { 0 };
  (numerator / travel) as u16
}

/// Intersect a signed logical rectangle with a physical ancestor clip.
///
/// # Arguments
///
/// * `origin` - The signed physical top-left position of the logical rectangle.
/// * `size` - The logical dimensions in terminal cells.
/// * `clip` - The physical ancestor rectangle.
pub fn clip_rect(origin: (i64, i64), size: Size, clip: Rect) -> Rect {
  let left = origin
    .0
    .max(i64::from(clip.x))
    .min(i64::from(clip.x) + i64::from(clip.width));
  let top = origin
    .1
    .max(i64::from(clip.y))
    .min(i64::from(clip.y) + i64::from(clip.height));
  let right = (origin.0 + i64::from(size.width))
    .min(i64::from(clip.x) + i64::from(clip.width))
    .max(left);
  let bottom = (origin.1 + i64::from(size.height))
    .min(i64::from(clip.y) + i64::from(clip.height))
    .max(top);
  Rect {
    x: left as u16,
    y: top as u16,
    width: (right - left) as u16,
    height: (bottom - top) as u16,
  }
}

/// Paint horizontal and vertical scrollbar tracks and thumbs through [`RenderService`].
///
/// # Arguments
///
/// * `canvas` - Destination layer canvas service.
/// * `layer` - Target layer slice receiving scrollbar cells.
/// * `frame_origin` - Reference origin for the track/thumb rectangles.
/// * `layer_origin` - Layer content origin subtracted to produce layer-local coordinates.
/// * `physical_clip` - Optional physical clip bounds applied to each track/thumb rect.
/// * `horizontal` - Optional `(track, thumb)` pair for the horizontal bar.
/// * `vertical` - Optional `(track, thumb)` pair for the vertical bar.
/// * `style` - Track and thumb glyphs and text styles.
/// * `fallback_bg` - Optional background color applied when a bar style leaves background unset.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_scrollbars(
  canvas: &mut CanvasService,
  layer: LayerId,
  frame_origin: (i32, i32),
  layer_origin: (i32, i32),
  physical_clip: Option<Rect>,
  horizontal: Option<(Rect, Rect)>,
  vertical: Option<(Rect, Rect)>,
  style: &ScrollbarStyle,
  fallback_bg: Option<TextColor>,
) {
  let mut render = RenderService::new();
  let bars = [
    horizontal.map(|(track, thumb)| {
      (
        track,
        thumb,
        style.h_track_char,
        style.h_track_style,
        style.h_thumb_char,
        style.h_thumb_style,
      )
    }),
    vertical.map(|(track, thumb)| {
      (
        track,
        thumb,
        style.track_char,
        style.track_style,
        style.thumb_char,
        style.thumb_style,
      )
    }),
  ];

  for (track, thumb, track_ch, track_style, thumb_ch, thumb_style) in bars.into_iter().flatten() {
    for (rect, ch, mut text_style) in [
      (track, track_ch, track_style),
      (thumb, thumb_ch, thumb_style),
    ] {
      if text_style.background.is_none() {
        text_style.background = fallback_bg;
      }
      let (draw_x, draw_y, width, height) = if let Some(clip) = physical_clip {
        let clipped = clip_rect(
          (
            i64::from(frame_origin.0) + i64::from(rect.x),
            i64::from(frame_origin.1) + i64::from(rect.y),
          ),
          Size {
            width: rect.width,
            height: rect.height,
          },
          clip,
        );
        (
          i32::from(clipped.x) - layer_origin.0,
          i32::from(clipped.y) - layer_origin.1,
          clipped.width,
          clipped.height,
        )
      } else {
        (
          frame_origin.0 + i32::from(rect.x) - layer_origin.0,
          frame_origin.1 + i32::from(rect.y) - layer_origin.1,
          rect.width,
          rect.height,
        )
      };
      if width > 0 && height > 0 {
        render
          .draw_filled_rect_styled(canvas, layer, draw_x, draw_y, width, height, ch, text_style);
      }
    }
  }
}
