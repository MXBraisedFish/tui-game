//! Verify popup direction inheritance, visual ordering, and pagination.

use super::*;
use tg_service_text_layout::layout_text_lines;

const VIEWPORT: Size = Size {
  width: 30,
  height: 10,
};

fn text(line: &LayoutLine) -> String {
  line.items.iter().map(|item| item.text.as_str()).collect()
}

#[test]
fn logical_edges_follow_the_caller_but_physical_edges_stay_fixed() {
  for (align, ltr_offset, rtl_offset) in [
    (TextAlign::Start, 0, 5),
    (TextAlign::End, 5, 0),
    (TextAlign::Left, 0, 0),
    (TextAlign::Right, 5, 5),
    (TextAlign::Center, 2, 2),
  ] {
    let mut popups = PopupService::new();
    let spec = PopupSpec::new("مرحبا !\nOK").with_line_align(align);
    assert_eq!(spec.text_direction, None);
    popups.enqueue(spec);
    let ltr = popups.layout(VIEWPORT);
    let rtl = popups.layout_with_direction(VIEWPORT, TextDirection::Rtl);
    assert_eq!(ltr.items[0].frame_rect, rtl.items[0].frame_rect);
    for (item, direction, offset, expected) in [
      (&ltr.items[0], TextDirection::Ltr, ltr_offset, "ابحرم !"),
      (&rtl.items[0], TextDirection::Rtl, rtl_offset, "! ابحرم"),
    ] {
      assert_eq!(item.text_params.text_direction, direction);
      assert_eq!(text(&item.lines[0].line), expected);
      assert_eq!(item.lines[1].x, item.content_rect.x + offset);
      assert_eq!(item.lines[0].line, layout_text_lines(&item.text_params)[0]);
    }
  }
}

#[test]
fn an_override_only_affects_its_own_popup() {
  let mut popups = PopupService::new();
  let spec = PopupSpec::new("مرحبا !\nOK").with_line_align(TextAlign::Start);
  popups.enqueue(spec.clone().with_anchor(PopupAnchor::TopLeft));
  popups.enqueue(
    spec
      .with_anchor(PopupAnchor::BottomRight)
      .with_text_direction(TextDirection::Ltr),
  );
  let frame = popups.layout_with_direction(VIEWPORT, TextDirection::Rtl);
  assert_eq!(frame.items.len(), 2);
  let inherited = &frame.items[0];
  let overridden = &frame.items[1];
  assert_eq!(inherited.lines[1].x, inherited.content_rect.x + 5);
  assert_eq!(overridden.lines[1].x, overridden.content_rect.x);
  assert_eq!(text(&inherited.lines[0].line), "! ابحرم");
  assert_eq!(text(&overridden.lines[0].line), "ابحرم !");
  assert_eq!(overridden.text_params.text_direction, TextDirection::Ltr);
}

#[test]
fn paginated_text_params_preserve_logical_source_for_a_second_layout() {
  let mut popups = PopupService::new();
  let mut params = RichTextParams::default();
  params.values.insert("name".into(), "مرحبا".into());
  popups.enqueue(
    PopupSpec::rich(
      "<b>({value:name})</b> 123\nOK\nשלום !\nA",
      Some(params),
      TextColor::Terminal(TerminalColor::White),
    )
    .with_text_direction(TextDirection::Rtl)
    .with_line_align(TextAlign::Start)
    .with_limits(None, Some(2))
    .with_paginated(true),
  );
  for (index, expected) in ["(مرحبا) 123\nOK", "שלום !\nA"].into_iter().enumerate() {
    let frame = popups.layout(VIEWPORT);
    let item = &frame.items[0];
    assert_eq!(item.page_index, index);
    assert_eq!(item.total_pages, 2);
    assert_eq!(item.text_params.text_direction, TextDirection::Rtl);
    assert_eq!(item.text_params.text, expected);
    let lines = layout_text_lines(&item.text_params);
    assert_eq!(lines.len(), item.lines.len());
    for (placed, replayed) in item.lines.iter().zip(&lines) {
      assert_eq!(text(&placed.line), text(replayed));
      assert_eq!(
        placed.x + placed.line.width as u16,
        item.content_rect.x + item.content_rect.width
      );
    }
    assert_eq!(
      popups.next_page(PopupAnchor::TopCenter, VIEWPORT),
      index == 0
    );
  }
  assert!(popups.prev_page(PopupAnchor::TopCenter, VIEWPORT));
  assert_eq!(popups.layout(VIEWPORT).items[0].page_index, 0);
}

#[test]
fn page_text_keeps_generated_hyphens_and_empty_rows() {
  let mut popups = PopupService::new();
  popups.enqueue(
    PopupSpec::new("abcdefghijklmnop\n\nlast")
      .with_limits(Some(6), Some(2))
      .with_paginated(true),
  );
  let mut saw_empty = false;
  let mut saw_hyphen = false;
  loop {
    let frame = popups.layout_with_direction(VIEWPORT, TextDirection::Rtl);
    let item = &frame.items[0];
    let lines = layout_text_lines(&item.text_params);
    assert_eq!(lines.len(), item.lines.len());
    for (placed, replayed) in item.lines.iter().zip(&lines) {
      assert_eq!(text(&placed.line), text(replayed));
      saw_empty |= replayed.items.is_empty();
      saw_hyphen |= text(replayed).contains('-');
    }
    if !popups.next_page(PopupAnchor::TopCenter, VIEWPORT) {
      break;
    }
  }
  assert!(saw_empty && saw_hyphen);
}
