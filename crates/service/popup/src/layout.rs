//! Pure multi-line, multi-anchor, non-overlapping popup layout built on `tg-service-text-layout`.

use tg_core_geometry::{Rect, Size};
use tg_service_rich_text::{RichTextService, TextMode};
use tg_service_text_layout::{
  DrawTextParams, LayoutLine, TextAlign, TextDirection, TextWrapMode, layout_text_lines,
  measure_lines,
};

use crate::types::{
  PopupAnchor, PopupFrameLayout, PopupId, PopupLayout, PopupPlacedLine, PopupPriority, PopupSpec,
};

/// Active popup snapshot passed from [`crate::PopupService`] into the pure layout engine.
pub(crate) struct LayoutCandidate<'a> {
  pub id: PopupId,
  pub spec: &'a PopupSpec,
  pub page_index: usize,
  pub merged_count: usize,
}

/// Compute non-overlapping popup frame layouts for the given viewport dimensions.
///
/// # Arguments
///
/// * `candidates` - Active popups in placement order.
/// * `viewport` - Available terminal cells.
/// * `default_direction` - Writing direction for popups without an override.
pub(crate) fn layout_candidates(
  candidates: &[LayoutCandidate<'_>],
  viewport: Size,
  default_direction: TextDirection,
) -> PopupFrameLayout {
  let mut frame = PopupFrameLayout {
    viewport,
    items: Vec::new(),
    deferred_ids: Vec::new(),
  };
  if viewport.width == 0 || viewport.height == 0 {
    frame
      .deferred_ids
      .extend(candidates.iter().map(|candidate| candidate.id));
    return frame;
  }

  let mut placed_rects: Vec<Rect> = Vec::new();
  for candidate in candidates {
    match layout_single(candidate, viewport, &placed_rects, default_direction) {
      Some(layout) => {
        placed_rects.push(layout.frame_rect);
        frame.items.push(layout);
      }
      None => frame.deferred_ids.push(candidate.id),
    }
  }
  frame
}

/// Return the number of pages a popup requires at the given viewport size.
///
/// # Arguments
///
/// * `spec` - The popup to measure.
/// * `viewport` - Available terminal cells.
/// * `default_direction` - Writing direction when the popup has no override.
pub(crate) fn page_count_for_viewport(
  spec: &PopupSpec,
  viewport: Size,
  default_direction: TextDirection,
) -> usize {
  if viewport.width == 0 || viewport.height == 0 {
    return 1;
  }
  let geometry = BoxGeometry::resolve(spec, viewport);
  let full_params = build_measure_params(spec, geometry.content_w_limit, default_direction);
  let all_lines = layout_text_lines(&full_params);
  let page_h = usize::from(geometry.content_h_limit).max(1);
  all_lines.len().max(1).div_ceil(page_h)
}

#[derive(Clone, Copy)]
struct BoxGeometry {
  eff_bordered: bool,
  border: u16,
  eff_pad_h: u16,
  eff_pad_v: u16,
  eff_margin_h: u16,
  eff_margin_v: u16,
  avail_box_w: u16,
  avail_box_h: u16,
  content_w_limit: u16,
  content_h_limit: u16,
}

impl BoxGeometry {
  fn resolve(spec: &PopupSpec, viewport: Size) -> Self {
    let base_border = if spec.bordered { 1u16 } else { 0u16 };
    let min_frame = base_border * 2 + 1;
    let eff_margin_h = if viewport.width
      > spec
        .margin
        .horizontal
        .saturating_mul(2)
        .saturating_add(min_frame)
    {
      spec.margin.horizontal
    } else {
      0
    };
    let eff_margin_v = if viewport.height
      > spec
        .margin
        .vertical
        .saturating_mul(2)
        .saturating_add(min_frame)
    {
      spec.margin.vertical
    } else {
      0
    };
    let avail_box_w = viewport
      .width
      .saturating_sub(eff_margin_h.saturating_mul(2))
      .max(1);
    let avail_box_h = viewport
      .height
      .saturating_sub(eff_margin_v.saturating_mul(2))
      .max(1);
    let eff_bordered = spec.bordered && avail_box_w >= 3 && avail_box_h >= 3;
    let border = if eff_bordered { 1u16 } else { 0u16 };
    let max_pad_h = avail_box_w.saturating_sub(border * 2).saturating_sub(1) / 2;
    let max_pad_v = avail_box_h.saturating_sub(border * 2).saturating_sub(1) / 2;
    let eff_pad_h = spec.padding.horizontal.min(max_pad_h);
    let eff_pad_v = spec.padding.vertical.min(max_pad_v);
    let max_content_w = avail_box_w
      .saturating_sub(border * 2 + eff_pad_h * 2)
      .max(1);
    let max_content_h = avail_box_h
      .saturating_sub(border * 2 + eff_pad_v * 2)
      .max(1);
    let content_w_limit = spec
      .max_width
      .map_or(max_content_w, |limit| limit.min(max_content_w))
      .max(1);
    let content_h_limit = spec
      .max_height
      .map_or(max_content_h, |limit| limit.min(max_content_h))
      .max(1);
    Self {
      eff_bordered,
      border,
      eff_pad_h,
      eff_pad_v,
      eff_margin_h,
      eff_margin_v,
      avail_box_w,
      avail_box_h,
      content_w_limit,
      content_h_limit,
    }
  }
}

/// Build the unbounded-height layout shared by pagination and placement.
///
/// # Arguments
///
/// * `spec` - Text, styles, and wrapping policy.
/// * `max_width` - Available content columns after padding and borders.
/// * `default_direction` - Writing direction when the popup has no override.
fn build_measure_params(
  spec: &PopupSpec,
  max_width: u16,
  default_direction: TextDirection,
) -> DrawTextParams {
  let effective_direction = spec.text_direction.unwrap_or(default_direction);
  DrawTextParams {
    text: spec.text.clone(),
    text_mode: spec.text_mode,
    text_direction: effective_direction,
    params: spec.rich_text_params.clone(),
    fg: Some(spec.color),
    bg: spec.background,
    line_align: spec.line_align,
    wrap_mode: spec.wrap_mode,
    non_truncate_word_wrap: spec.non_truncate_word_wrap,
    max_width: Some(max_width),
    ..Default::default()
  }
}

/// Place one popup using the same direction for measurement, alignment, and drawing.
///
/// # Arguments
///
/// * `candidate` - The active popup and its current page.
/// * `viewport` - Available terminal cells.
/// * `placed_rects` - Rectangles reserved by higher-priority popups.
/// * `default_direction` - Writing direction when the popup has no override.
fn layout_single(
  candidate: &LayoutCandidate<'_>,
  viewport: Size,
  placed_rects: &[Rect],
  default_direction: TextDirection,
) -> Option<PopupLayout> {
  let spec = candidate.spec;
  let geom = BoxGeometry::resolve(spec, viewport);
  let mut text_params = build_measure_params(spec, geom.content_w_limit, default_direction);
  let effective_direction = text_params.text_direction;
  let all_lines = layout_text_lines(&text_params);
  let page_h = usize::from(geom.content_h_limit).max(1);
  let total_pages = all_lines.len().max(1).div_ceil(page_h);

  let (visible_lines, page_index, truncated) = if spec.paginated {
    let page_index = candidate.page_index.min(total_pages.saturating_sub(1));
    let start = page_index * page_h;
    let end = (start + page_h).min(all_lines.len());
    let slice = if start < all_lines.len() {
      all_lines[start..end].to_vec()
    } else {
      vec![LayoutLine::default()]
    };
    if total_pages > 1 {
      text_params.text = logical_page_text(spec, &slice);
      text_params.text_mode = TextMode::Plain;
      text_params.params = None;
      text_params.wrap_mode = TextWrapMode::Normal;
      text_params.non_truncate_word_wrap = false;
    }
    (slice, page_index, total_pages > 1)
  } else {
    let clipped_by_height = all_lines.len() > page_h;
    text_params.overflow_marker =
      choose_safe_overflow_marker(spec, geom.content_w_limit, geom.content_h_limit, &all_lines);
    text_params.max_height = Some(geom.content_h_limit);
    let bounded_lines = layout_text_lines(&text_params);
    let clipped_by_width = !clipped_by_height
      && lines_lost_content(
        &all_lines,
        &bounded_lines,
        text_params.overflow_marker.as_deref(),
      );
    (bounded_lines, 0, clipped_by_height || clipped_by_width)
  };

  let (measured_w, measured_h) = measure_lines(&visible_lines);
  let content_w = measured_w.max(1).min(geom.content_w_limit);
  let content_h = measured_h
    .max(visible_lines.len().min(u16::MAX as usize) as u16)
    .max(1)
    .min(geom.content_h_limit);

  let box_w = content_w
    .saturating_add(geom.border * 2)
    .saturating_add(geom.eff_pad_h * 2)
    .min(geom.avail_box_w)
    .max(1);
  let box_h = content_h
    .saturating_add(geom.border * 2)
    .saturating_add(geom.eff_pad_v * 2)
    .min(geom.avail_box_h)
    .max(1);

  let initial_rect = anchored_rect(
    spec.anchor,
    viewport,
    box_w,
    box_h,
    geom.eff_margin_h,
    geom.eff_margin_v,
  );
  let frame_rect = resolve_non_overlapping_rect(initial_rect, spec.anchor, viewport, placed_rects)?;

  let inner_w = frame_rect
    .width
    .saturating_sub(geom.border * 2 + geom.eff_pad_h * 2)
    .max(1);
  let inner_h = frame_rect
    .height
    .saturating_sub(geom.border * 2 + geom.eff_pad_v * 2)
    .max(1);
  let content_rect = Rect {
    x: frame_rect.x.saturating_add(geom.border + geom.eff_pad_h),
    y: frame_rect.y.saturating_add(geom.border + geom.eff_pad_v),
    width: content_w.min(inner_w),
    height: content_h.min(inner_h),
  };

  let block_w = usize::from(content_rect.width);
  let placed_lines = visible_lines
    .into_iter()
    .take(usize::from(content_rect.height))
    .enumerate()
    .map(|(row_idx, line)| {
      let line_w = line.width.min(block_w);
      let align_offset = match spec.line_align.resolve(effective_direction) {
        TextAlign::Left | TextAlign::Start => 0,
        TextAlign::Center => block_w.saturating_sub(line_w) / 2,
        TextAlign::Right | TextAlign::End => block_w.saturating_sub(line_w),
      } as u16;
      PopupPlacedLine {
        x: content_rect.x.saturating_add(align_offset),
        y: content_rect.y.saturating_add(row_idx as u16),
        line,
      }
    })
    .collect();

  text_params.x = content_rect.x;
  text_params.y = content_rect.y;
  text_params.max_width = Some(content_rect.width);
  text_params.max_height = Some(content_rect.height);

  Some(PopupLayout {
    id: candidate.id,
    anchor: spec.anchor,
    priority: spec.priority,
    source: spec.source.clone(),
    dedup_key: spec.dedup_key.clone(),
    frame_rect,
    content_rect,
    bordered: geom.eff_bordered,
    click_passthrough: spec.click_passthrough,
    color: spec.color,
    background: spec.background,
    border_color: if geom.eff_bordered {
      spec.border_color.or(Some(spec.color))
    } else {
      None
    },
    line_align: spec.line_align,
    lines: placed_lines,
    text_params,
    page_index,
    total_pages,
    truncated,
    merged_count: candidate.merged_count,
  })
}

/// Prevent critical errors (and tight single-line boxes) from collapsing to only an ellipsis marker.
fn choose_safe_overflow_marker(
  spec: &PopupSpec,
  content_w_limit: u16,
  content_h_limit: u16,
  all_lines: &[LayoutLine],
) -> Option<String> {
  let requested = spec.overflow_marker.as_deref()?;
  let marker_width = measure_plain_width(requested);
  let has_any_content = all_lines.iter().any(|line| !line.items.is_empty());
  if !has_any_content {
    return Some(requested.to_string());
  }

  let limit = usize::from(content_w_limit);
  let is_critical_or_single_line =
    content_h_limit == 1 || matches!(spec.priority, PopupPriority::High | PopupPriority::Critical);

  // If the requested marker alone fills the entire width (leaving no real text on the last line),
  // shrink to a 1-column ellipsis when room remains, or omit the marker so real characters survive.
  let min_content_cols = if is_critical_or_single_line { 2 } else { 1 };
  if marker_width + min_content_cols <= limit {
    return Some(requested.to_string());
  }
  if limit >= 2 && requested != "\u{2026}" {
    return Some("\u{2026}".to_string());
  }
  None
}

fn measure_plain_width(text: &str) -> usize {
  let params = DrawTextParams {
    text: text.to_string(),
    text_mode: tg_service_rich_text::TextMode::Plain,
    wrap_mode: tg_service_text_layout::TextWrapMode::None,
    ..Default::default()
  };
  usize::from(tg_service_text_layout::measure_draw_text(&params).0)
}

fn lines_lost_content(
  full_lines: &[LayoutLine],
  bounded_lines: &[LayoutLine],
  marker: Option<&str>,
) -> bool {
  if bounded_lines.len() < full_lines.len() {
    return true;
  }
  if let Some(marker) = marker
    && !marker.is_empty()
    && let Some(last) = bounded_lines.last()
  {
    let text: String = last.items.iter().map(|item| item.text.as_str()).collect();
    if text.ends_with(marker) {
      return true;
    }
  }
  false
}

// A second layout pass must receive logical text, never the already reordered visual runs.
fn logical_page_text(spec: &PopupSpec, lines: &[LayoutLine]) -> String {
  let parsed;
  let source = if spec.text_mode == TextMode::Plain {
    &spec.text
  } else {
    parsed = RichTextService::new().visible_text(
      &spec.text,
      spec.text_mode,
      spec.rich_text_params.as_ref(),
    );
    &parsed
  };
  let mut page = String::new();
  for (row, line) in lines.iter().enumerate() {
    if row > 0 {
      page.push('\n');
    }
    // Wrapping takes contiguous runs. Mirroring preserves byte lengths, while a generated
    // hyphen shares the last source offset and adds one extra byte to the visual line.
    let mut start = usize::MAX;
    let mut end = 0;
    let mut bytes = 0;
    for item in &line.items {
      if let Some(offset) = item.source_offset {
        start = start.min(offset);
        end = end.max(offset + item.text.len());
        bytes += item.text.len();
      }
    }
    if let Some(text) = source.get(start..end) {
      page.push_str(text);
      if bytes > text.len() {
        page.push('-');
      }
    }
  }
  page
}

fn anchored_rect(
  anchor: PopupAnchor,
  viewport: Size,
  width: u16,
  height: u16,
  margin_h: u16,
  margin_v: u16,
) -> Rect {
  let max_x = viewport.width.saturating_sub(width);
  let max_y = viewport.height.saturating_sub(height);
  let x = match anchor {
    PopupAnchor::TopCenter | PopupAnchor::BottomCenter => max_x / 2,
    PopupAnchor::TopLeft | PopupAnchor::BottomLeft => margin_h.min(max_x),
    PopupAnchor::TopRight | PopupAnchor::BottomRight => max_x.saturating_sub(margin_h),
  };
  let y = if anchor.is_top() {
    margin_v.min(max_y)
  } else {
    max_y.saturating_sub(margin_v)
  };
  Rect {
    x,
    y,
    width,
    height,
  }
}

fn resolve_non_overlapping_rect(
  initial: Rect,
  anchor: PopupAnchor,
  viewport: Size,
  placed: &[Rect],
) -> Option<Rect> {
  let mut candidate = initial;
  for _ in 0..=placed.len() {
    let colliding: Vec<&Rect> = placed
      .iter()
      .filter(|existing| rects_overlap(candidate, **existing))
      .collect();
    if colliding.is_empty() {
      return (candidate.x.saturating_add(candidate.width) <= viewport.width
        && candidate.y.saturating_add(candidate.height) <= viewport.height)
        .then_some(candidate);
    }
    if anchor.is_top() {
      let next_y = colliding
        .iter()
        .map(|rect| rect.y.saturating_add(rect.height))
        .max()
        .unwrap_or(candidate.y);
      if next_y <= candidate.y || next_y.saturating_add(candidate.height) > viewport.height {
        return None;
      }
      candidate.y = next_y;
    } else {
      let min_top = colliding
        .iter()
        .map(|rect| rect.y)
        .min()
        .unwrap_or(candidate.y);
      let next_y = min_top.checked_sub(candidate.height)?;
      if next_y >= candidate.y {
        return None;
      }
      candidate.y = next_y;
    }
  }
  None
}

/// Report whether two half-open terminal-cell rectangles share at least one cell.
pub(crate) fn rects_overlap(a: Rect, b: Rect) -> bool {
  if a.width == 0 || a.height == 0 || b.width == 0 || b.height == 0 {
    return false;
  }
  let a_right = a.x.saturating_add(a.width);
  let a_bottom = a.y.saturating_add(a.height);
  let b_right = b.x.saturating_add(b.width);
  let b_bottom = b.y.saturating_add(b.height);
  a.x < b_right && b.x < a_right && a.y < b_bottom && b.y < a_bottom
}
