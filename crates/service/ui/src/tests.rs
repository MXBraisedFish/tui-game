//! Exercise UI components through the shared service APIs.

mod popups;

use std::time::Duration;

use tg_service_animation::{AnimationOwner, AnimationValue};
use tg_service_effect::NativeEffectPass;

use super::*;

const VIEWPORT: Rect = Rect {
  x: 8,
  y: 3,
  width: 20,
  height: 8,
};

fn rect(x: u16, y: u16, width: u16, height: u16) -> Rect {
  Rect {
    x,
    y,
    width,
    height,
  }
}

fn with_context(test: impl FnOnce(&mut UiRenderContext<'_>)) {
  with_direction_context(TextDirection::Ltr, test);
}

fn with_direction_context(direction: TextDirection, test: impl FnOnce(&mut UiRenderContext<'_>)) {
  let mut layout = LayoutService::new();
  layout.resize_physical(40, 20);
  let mut layers = LayerService::new();
  layers.begin_frame(&layout);
  let group = layers.create_group(VIEWPORT, 0);
  test(&mut UiRenderContext {
    layout: &layout,
    layers: &mut layers,
    render: &mut RenderService::new(),
    effect: &mut EffectService::new(),
    layer_group: group,
    band: LayerBand::Session,
    viewport: VIEWPORT,
    frame_number: 7,
    text_direction: direction,
  });
}

fn pointer(
  kind: MouseEventKind,
  button: Option<MouseButton>,
  at: (u16, u16),
) -> EventEnvelope<PointerEvent> {
  EventEnvelope::new(
    EventSeq(10),
    7,
    PointerEvent {
      kind,
      button,
      position: Some(at),
      scroll: None,
      modifiers: ModifiersState::default(),
    },
  )
}

#[test]
fn menu_navigation_wraps_and_recovers_when_selection_becomes_disabled() {
  let mut host = UiHost::new();
  let mut menu = MenuList::new(
    &mut host,
    vec![
      MenuListItem::new("A").with_enabled(false),
      MenuListItem::new("B"),
      MenuListItem::new("C").with_enabled(false),
      MenuListItem::new("D"),
    ],
    MenuListStyle {
      row_gap: 2,
      ..MenuListStyle::default()
    },
  );
  assert_eq!(menu.height(), 10);
  assert_eq!(menu.selected(), Some(1));
  assert!(!menu.focus_index(0));
  assert!(!menu.focus_index(4));
  assert_eq!(menu.focus_prev(), Some(3));
  assert_eq!(menu.focus_prev(), Some(1));
  assert_eq!(menu.focus_next(), Some(3));
  assert!(menu.set_item_enabled(3, false));
  assert_eq!(menu.activate_selected(), Some(1));
  assert!(menu.set_item_enabled(1, false));
  assert_eq!(menu.selected(), None);
  assert_eq!(menu.focus_next(), None);
  assert_eq!(menu.focus_prev(), None);
  assert!(menu.set_item_enabled(2, true));
  assert_eq!(menu.selected(), Some(2));
  assert!(!menu.set_item_enabled(4, true));
}

#[test]
fn menu_reuses_slots_and_dispose_only_frees_its_own_areas() {
  let mut host = UiHost::new();
  let unrelated = host.hit_areas_mut().create(HitAreaOptions::default());
  let mut menu = MenuList::new(&mut host, Vec::new(), MenuListStyle::default());
  assert_eq!(menu.height(), 0);
  menu.set_items(&mut host, ["A", "B", "C"].map(MenuListItem::new).into());
  let first = menu.hit_area_id(0).unwrap();
  let second = menu.hit_area_id(1).unwrap();
  let third = menu.hit_area_id(2).unwrap();
  assert!(menu.focus_index(1));
  menu.set_items(
    &mut host,
    ["A", "B", "C", "D"].map(MenuListItem::new).into(),
  );
  assert_eq!(menu.selected(), Some(1));
  assert_eq!(menu.hit_area_id(0), Some(first));
  assert_eq!(menu.hit_area_id(2), Some(third));
  let fourth = menu.hit_area_id(3).unwrap();
  menu.set_items(
    &mut host,
    vec![
      MenuListItem::new("A"),
      MenuListItem::new("B").with_enabled(false),
    ],
  );
  assert_eq!(menu.selected(), Some(0));
  assert_eq!(menu.hit_area_id(1), Some(second));
  assert!(!host.hit_areas().exists(third));
  assert!(!host.hit_areas().exists(fourth));
  menu.dispose(&mut host);
  assert!(menu.items().is_empty());
  assert_eq!(menu.activate_selected(), None);
  assert_eq!(host.hit_areas().len(), 1);
  assert!(host.hit_areas().exists(unrelated));
}

#[test]
fn menu_preserves_a_reordered_label_and_prefers_the_existing_duplicate_slot() {
  let mut host = UiHost::new();
  let mut menu = MenuList::new(
    &mut host,
    ["A", "B", "C"].map(MenuListItem::new).into(),
    MenuListStyle::default(),
  );
  assert!(menu.focus_index(1));
  menu.set_items(&mut host, ["A", "C", "B"].map(MenuListItem::new).into());
  assert_eq!(menu.selected(), Some(2));
  menu.set_items(&mut host, ["B", "C", "B"].map(MenuListItem::new).into());
  assert_eq!(menu.selected(), Some(2));
}

#[test]
fn renders_auto_rich_and_literal_unicode_rows_and_registers_only_enabled_rows() {
  with_context(|ctx| {
    let mut host = UiHost::new();
    let override_color = TextColor::Terminal(TerminalColor::Magenta);
    let normal = TextColor::Terminal(TerminalColor::White);
    let menu = MenuList::new(
      &mut host,
      vec![
        MenuListItem::new("f%界").with_selected_fg(override_color),
        MenuListItem::new("f%Locked").with_enabled(false),
        MenuListItem::new("f%<fg:green><b>Z</b></fg>"),
        MenuListItem::new("<tag>"),
      ],
      MenuListStyle {
        row_gap: 1,
        normal_fg: Some(normal),
        ..MenuListStyle::default()
      },
    );
    let primary = ctx.ensure_primary_layer(0, true, None);
    host.begin_render();
    let rows = menu.render(&mut host, ctx, primary, 19, 1);
    assert!(host.end_render(EventSeq(1), 7).is_empty());
    assert_eq!(
      rows,
      vec![
        rect(7, 1, 6, 1),
        rect(7, 3, 6, 1),
        rect(9, 5, 1, 1),
        rect(7, 7, 5, 1),
      ]
    );
    assert_eq!(ctx.layers.layer_cell(primary, 7, 1).unwrap().text, "❯");
    assert_eq!(ctx.layers.layer_cell(primary, 9, 1).unwrap().text, "界");
    assert!(
      ctx
        .layers
        .layer_cell(primary, 10, 1)
        .unwrap()
        .is_continuation()
    );
    assert_eq!(
      ctx
        .layers
        .layer_cell(primary, 9, 1)
        .unwrap()
        .style
        .foreground,
      Some(override_color)
    );
    assert_eq!(
      ctx
        .layers
        .layer_cell(primary, 7, 3)
        .unwrap()
        .style
        .foreground,
      Some(TextColor::Rgb {
        r: 85,
        g: 87,
        b: 83
      })
    );
    let rich_cell = ctx.layers.layer_cell(primary, 9, 5).unwrap();
    assert_eq!(rich_cell.text, "Z");
    assert!(rich_cell.style.bold);
    assert_eq!(
      rich_cell.style.foreground,
      Some(TextColor::Terminal(TerminalColor::Green))
    );
    let plain_tag: String = (7..12)
      .map(|x| ctx.layers.layer_cell(primary, x, 7).unwrap().text.as_str())
      .collect();
    assert_eq!(plain_tag, "<tag>");
    assert_eq!(
      ctx
        .layers
        .layer_cell(primary, 7, 7)
        .unwrap()
        .style
        .foreground,
      Some(normal)
    );
    assert_eq!(
      host
        .hit_areas()
        .registered_rect(menu.hit_area_id(0).unwrap()),
      Some(rect(15, 4, 6, 1))
    );
    assert_eq!(
      host
        .hit_areas()
        .registered_rect(menu.hit_area_id(1).unwrap()),
      None
    );
    assert_eq!(
      host
        .hit_areas()
        .registered_rect(menu.hit_area_id(2).unwrap()),
      Some(rect(17, 8, 1, 1))
    );
  });
}

#[test]
fn rtl_menu_mirrors_affixes_reorders_label_and_resolves_logical_alignment() {
  with_direction_context(TextDirection::Rtl, |ctx| {
    let mut host = UiHost::new();
    let mut menu = MenuList::new(
      &mut host,
      vec![
        MenuListItem::new("f%<fg:yellow>مرحبا</fg>"),
        MenuListItem::new("f%<tag>"),
      ],
      MenuListStyle {
        selected_prefix: "[> ".into(),
        selected_suffix: " <]".into(),
        align: MenuListAlign::Start,
        ..MenuListStyle::default()
      },
    );
    let primary = ctx.ensure_primary_layer(0, true, None);
    host.begin_render();
    let rows = menu.render(&mut host, ctx, primary, 2, 1);
    assert!(host.end_render(EventSeq(1), 7).is_empty());
    // Selected row: "[> " (3) + "ابحرم" (5) + " <]" (3) = width 11, RTL Start inset 2 => x = 20 - 11 - 2 = 7.
    assert_eq!(rows[0], rect(7, 1, 11, 1));
    let rendered: String = (7..18)
      .map(|x| ctx.layers.layer_cell(primary, x, 1).unwrap().text.as_str())
      .collect();
    assert_eq!(rendered, "[> ابحرم <]");
    assert_eq!(
      ctx
        .layers
        .layer_cell(primary, 10, 1)
        .unwrap()
        .style
        .foreground,
      Some(TextColor::Terminal(TerminalColor::Yellow))
    );
    assert_eq!(
      ctx
        .layers
        .layer_cell(primary, 7, 1)
        .unwrap()
        .style
        .foreground,
      Some(TextColor::Terminal(TerminalColor::BrightCyan))
    );

    // Switch alignment to End in RTL -> aligns to physical left edge inset by origin_x = 2.
    menu = MenuList::new(
      &mut host,
      vec![MenuListItem::new("f%مرحبا")],
      MenuListStyle {
        selected_prefix: "> ".into(),
        selected_suffix: String::new(),
        align: MenuListAlign::End,
        ..MenuListStyle::default()
      },
    );
    ctx.clear_primary_layer();
    host.begin_render();
    let end_rows = menu.render(&mut host, ctx, primary, 2, 3);
    assert!(host.end_render(EventSeq(2), 7).is_empty());
    assert_eq!(end_rows[0], rect(2, 3, 7, 1));
    let end_rendered: String = (2..9)
      .map(|x| ctx.layers.layer_cell(primary, x, 3).unwrap().text.as_str())
      .collect();
    assert_eq!(end_rendered, "ابحرم <");
  });
}

#[test]
fn menu_substitutes_rich_labels_and_values_without_formatting_literal_rows() {
  with_context(|ctx| {
    let mut params = RichTextParams::default();
    params.values.insert("title".into(), "Rate".into());
    params.values.insert("hz".into(), "60".into());
    let mut host = UiHost::new();
    let value_color = TextColor::Terminal(TerminalColor::Yellow);
    let menu = MenuList::new(
      &mut host,
      vec![
        MenuListItem::new("f%<b>{value:title}</b>")
          .with_value("f%<u>{value:hz}</u>")
          .with_rich_params(params.clone()),
        MenuListItem::new("f%<fg:green>{value:title}</fg>").with_rich_params(params.clone()),
        MenuListItem::new("{value:title}").with_rich_params(params),
        MenuListItem::new("Mode").with_value("f%<fg:blue>on</fg>"),
      ],
      MenuListStyle {
        value_fg: Some(value_color),
        ..Default::default()
      },
    );
    let layer = ctx.ensure_primary_layer(0, false, None);
    host.begin_render();
    let rows = menu.render(&mut host, ctx, layer, 0, 0);
    host.end_render(EventSeq(1), 7);
    assert_eq!(
      rows,
      [
        rect(2, 0, 16, 1),
        rect(8, 1, 4, 1),
        rect(3, 2, 13, 1),
        rect(4, 3, 12, 1)
      ]
    );
    let cell = |x, y| ctx.layers.layer_cell(layer, x, y).unwrap();
    let contents = |row: Rect| -> String {
      (row.x..row.x + row.width)
        .map(|x| cell(x, row.y).text.as_str())
        .collect()
    };
    assert_eq!(contents(rows[0]), "❯ Rate: ❮ 60 ❯ ❮");
    assert!(cell(4, 0).style.bold);
    assert!(!cell(8, 0).style.bold);
    assert_eq!(
      cell(10, 0).style.foreground,
      Some(MenuListStyle::default().selected_fg)
    );
    assert!(cell(12, 0).style.underline);
    assert_eq!(cell(12, 0).style.foreground, Some(value_color));
    assert_eq!(contents(rows[1]), "Rate");
    assert_eq!(
      cell(8, 1).style.foreground,
      Some(TextColor::Terminal(TerminalColor::Green))
    );
    assert_eq!(contents(rows[2]), "{value:title}");
    assert_eq!(contents(rows[3]), "Mode: ❮ on ❯");
    assert_eq!(
      cell(12, 3).style.foreground,
      Some(TextColor::Terminal(TerminalColor::Blue))
    );
    assert_eq!(host.hit_areas().len(), 8);
  });
}

/// Press and release the primary button through the real hit area registry.
///
/// # Arguments
///
/// * `menu` - Menu receiving both batches of hit events.
/// * `host` - Owner of the registered row and arrow areas.
/// * `at` - Physical terminal position of the click.
fn click_menu(menu: &mut MenuList, host: &mut UiHost, at: (u16, u16)) -> Vec<MenuListEvent> {
  let mut events = Vec::new();
  for kind in [MouseEventKind::Press, MouseEventKind::Release] {
    let hits = host.handle_pointer(&pointer(kind, Some(MouseButton::Left), at));
    events.extend(menu.handle_hit_events(&hits));
  }
  events
}

#[test]
fn menu_value_substitutions_keep_controls_on_one_row_and_arrows_aligned() {
  with_context(|ctx| {
    let mut host = UiHost::new();
    let mut params = RichTextParams::default();
    params.values.insert("label".into(), "a\nb".into());
    params.values.insert("choice".into(), "c\td".into());
    let item = MenuListItem::new("f%{value:label}")
      .with_value("f%{value:choice}")
      .with_rich_params(params);
    let mut menu = MenuList::new(&mut host, vec![item], MenuListStyle::default());
    let layer = ctx.ensure_primary_layer(0, false, None);
    host.begin_render();
    let rows = menu.render(&mut host, ctx, layer, 0, 0);
    host.end_render(EventSeq(1), 7);
    assert_eq!(rows, [rect(2, 0, 16, 1)]);
    let text: String = (2..18)
      .map(|x| ctx.layers.layer_cell(layer, x, 0).unwrap().text.as_str())
      .collect();
    assert_eq!(text, "❯ a b: ❮ c d ❯ ❮");
    for (x, event) in [
      (9, MenuListEvent::StepPrev(0)),
      (15, MenuListEvent::StepNext(0)),
    ] {
      let at = (VIEWPORT.x + x, VIEWPORT.y);
      assert_eq!(click_menu(&mut menu, &mut host, at), [event]);
    }
  });
}

#[test]
fn menu_value_arrows_follow_logical_direction_and_never_activate_the_body() {
  for (direction, expected, left, right, value, label) in [
    (TextDirection::Ltr, "ابحرم !: ❮ 60 ❯", 9, 14, 11, 0),
    (TextDirection::Rtl, "❮ 60 ❯ :! ابحرم", 0, 5, 2, 8),
  ] {
    with_direction_context(direction, |ctx| {
      let mut host = UiHost::new();
      let mut params = RichTextParams::default();
      params.values.insert("label".into(), "مرحبا !".into());
      params.values.insert("rate".into(), "60".into());
      let mut menu = MenuList::new(
        &mut host,
        vec![
          MenuListItem::new("Back"),
          MenuListItem::new("f%{value:label}")
            .with_value("f%<b>{value:rate}</b>")
            .with_rich_params(params),
        ],
        MenuListStyle {
          selected_prefix: String::new(),
          selected_suffix: String::new(),
          align: MenuListAlign::Start,
          ..Default::default()
        },
      );
      assert_eq!(menu.step_prev(), None);
      assert_eq!(menu.step_next(), None);
      let layer = ctx.ensure_primary_layer(0, false, None);
      host.begin_render();
      let row = menu.render(&mut host, ctx, layer, 1, 1)[1];
      host.end_render(EventSeq(1), 7);
      assert_eq!(row, rect(if direction.is_rtl() { 4 } else { 1 }, 2, 15, 1));
      let rendered: String = (row.x..row.x + row.width)
        .map(|x| {
          ctx
            .layers
            .layer_cell(layer, x, row.y)
            .unwrap()
            .text
            .as_str()
        })
        .collect();
      assert_eq!(rendered, expected);
      assert!(
        ctx
          .layers
          .layer_cell(layer, row.x + value, row.y)
          .unwrap()
          .style
          .bold
      );

      let at = |dx| (VIEWPORT.x + row.x + dx, VIEWPORT.y + row.y);
      let hover = host.handle_pointer(&pointer(MouseEventKind::Move, None, at(left)));
      assert_eq!(menu.handle_hit_events(&hover), [MenuListEvent::Hovered(1)]);
      assert_eq!(menu.step_prev(), Some(1));
      assert_eq!(menu.step_next(), Some(1));
      let body = menu.hit_area_id(1).unwrap();
      let left_id = host.hit_areas().hovered_ids()[0];
      assert_ne!(left_id, body);
      let (prev, next) = if direction.is_rtl() {
        (right, left)
      } else {
        (left, right)
      };
      assert_eq!(
        click_menu(&mut menu, &mut host, at(prev)),
        [MenuListEvent::StepPrev(1)]
      );
      assert_eq!(
        click_menu(&mut menu, &mut host, at(next)),
        [MenuListEvent::StepNext(1)]
      );
      assert_eq!(
        click_menu(&mut menu, &mut host, at(value)),
        [MenuListEvent::Activated(1)]
      );
      assert_eq!(host.hit_areas().hovered_ids(), [body]);
      assert_eq!(
        click_menu(&mut menu, &mut host, at(label)),
        [MenuListEvent::Activated(1)]
      );
      assert!(menu.focus_index(0));
      let hover = host.handle_pointer(&pointer(MouseEventKind::Move, None, at(right)));
      assert_eq!(menu.handle_hit_events(&hover), [MenuListEvent::Hovered(1)]);
      let right_id = host.hit_areas().hovered_ids()[0];
      assert_ne!(right_id, body);
      assert_ne!(right_id, left_id);
      for kind in [MouseEventKind::Press, MouseEventKind::Release] {
        let hits = host.handle_pointer(&pointer(kind, Some(MouseButton::Right), at(right)));
        assert!(menu.handle_hit_events(&hits).is_empty());
      }
    });
  }
}

#[test]
fn menu_value_areas_reuse_capture_and_release_on_disable_replacement_and_disposal() {
  with_context(|ctx| {
    let mut host = UiHost::new();
    let item = MenuListItem::new("Rate").with_value("60");
    let mut menu = MenuList::new(
      &mut host,
      vec![item.clone().with_enabled(false)],
      MenuListStyle {
        align: MenuListAlign::Left,
        ..Default::default()
      },
    );
    let layer = ctx.ensure_primary_layer(0, false, None);
    let mut draw = |host: &mut UiHost, menu: &MenuList| {
      ctx.clear_primary_layer();
      host.begin_render();
      let row = menu.render(host, ctx, layer, 0, 0)[0];
      host.end_render(EventSeq(1), 7);
      (row.x..row.x + row.width)
        .map(|x| {
          ctx
            .layers
            .layer_cell(layer, x, row.y)
            .unwrap()
            .text
            .as_str()
        })
        .collect::<String>()
    };
    let body = menu.hit_area_id(0).unwrap();
    assert_eq!(draw(&mut host, &menu), "Rate: 60");
    assert_eq!(host.hit_areas().len(), 1);
    assert_eq!(host.hit_areas().registered_rect(body), None);
    assert_eq!(menu.step_prev(), None);
    assert_eq!(menu.step_next(), None);
    assert!(click_menu(&mut menu, &mut host, (VIEWPORT.x, VIEWPORT.y)).is_empty());

    assert!(menu.set_item_enabled(0, true));
    assert_eq!(draw(&mut host, &menu), "❯ Rate: ❮ 60 ❯ ❮");
    assert_eq!(host.hit_areas().len(), 3);
    let button = MouseButton::Left;
    let at = (VIEWPORT.x + 8, VIEWPORT.y);
    host.handle_pointer(&pointer(MouseEventKind::Press, Some(button), at));
    let captured = host.hit_areas().hovered_ids()[0];
    assert_ne!(captured, body);
    menu.set_items(&mut host, vec![item.clone().with_value("90")]);
    assert_eq!(draw(&mut host, &menu), "❯ Rate: ❮ 90 ❯ ❮");
    assert_eq!(host.hit_areas().len(), 3);
    assert!(host.hit_areas().is_pressed(captured, button));
    let hits = host.handle_pointer(&pointer(MouseEventKind::Release, Some(button), at));
    assert_eq!(menu.handle_hit_events(&hits), [MenuListEvent::StepPrev(0)]);

    assert!(menu.set_item_enabled(0, false));
    assert_eq!(menu.step_prev(), None);
    assert_eq!(menu.step_next(), None);
    assert!(menu.handle_hit_events(&hits).is_empty());
    assert_eq!(draw(&mut host, &menu), "Rate: 90");
    assert_eq!(host.hit_areas().len(), 1);
    assert!(!host.hit_areas().exists(captured));
    menu.set_items(&mut host, vec![item.clone(), item.clone()]);
    assert_eq!(host.hit_areas().len(), 6);
    draw(&mut host, &menu);
    host.handle_pointer(&pointer(MouseEventKind::Press, Some(button), at));
    let arrow = host.hit_areas().hovered_ids()[0];
    menu.set_items(&mut host, vec![MenuListItem::new("Rate")]);
    assert_eq!(menu.hit_area_id(0), Some(body));
    assert_eq!(host.hit_areas().len(), 1);
    assert!(!host.hit_areas().exists(arrow));
    assert!(!host.hit_areas().is_pressed(arrow, button));
    menu.set_items(&mut host, Vec::new());
    assert!(host.hit_areas().is_empty());
    menu.set_items(&mut host, vec![item]);
    assert_eq!(host.hit_areas().len(), 3);
    menu.dispose(&mut host);
    menu.dispose(&mut host);
    assert!(host.hit_areas().is_empty());
  });
}

#[test]
fn menu_value_hits_use_visible_cell_spans_in_a_clipped_child_slice() {
  with_context(|ctx| {
    let mut host = UiHost::new();
    let mut menu = MenuList::new(
      &mut host,
      vec![MenuListItem::new("界").with_value("界")],
      MenuListStyle {
        selected_prefix: String::new(),
        selected_suffix: String::new(),
        value_separator: "=".into(),
        value_left_arrow: "<".into(),
        value_right_arrow: ">>".into(),
        ..Default::default()
      },
    );
    let layer = ctx.create_slice(rect(7, 1, 6, 1), 0, false, None);
    host.begin_render();
    assert_eq!(menu.render(&mut host, ctx, layer, 0, 0), [rect(1, 0, 5, 1)]);
    host.end_render(EventSeq(1), 7);
    assert_eq!(ctx.layers.layer_cell(layer, 0, 0).unwrap().text, " ");
    assert_eq!(ctx.layers.layer_cell(layer, 2, 0).unwrap().text, "<");
    assert_eq!(ctx.layers.layer_cell(layer, 5, 0).unwrap().text, ">");
    let at = |x| (VIEWPORT.x + 7 + x, VIEWPORT.y + 1);
    assert!(click_menu(&mut menu, &mut host, at(0)).is_empty());
    assert_eq!(
      click_menu(&mut menu, &mut host, at(2)),
      [MenuListEvent::StepPrev(0)]
    );
    assert_eq!(
      click_menu(&mut menu, &mut host, at(4)),
      [MenuListEvent::Activated(0)]
    );
    assert_eq!(
      click_menu(&mut menu, &mut host, at(5)),
      [MenuListEvent::StepNext(0)]
    );
    assert!(click_menu(&mut menu, &mut host, at(6)).is_empty());
  });
}

#[test]
fn render_context_resolve_x_respects_writing_direction() {
  with_direction_context(TextDirection::Ltr, |ctx| {
    assert_eq!(ctx.resolve_x(LayoutService::ALIGN_START, 4, 2), 2);
    assert_eq!(ctx.resolve_x(LayoutService::ALIGN_END, 4, 2), 14);
  });
  with_direction_context(TextDirection::Rtl, |ctx| {
    assert_eq!(ctx.resolve_x(LayoutService::ALIGN_START, 4, 2), 14);
    assert_eq!(ctx.resolve_x(LayoutService::ALIGN_END, 4, 2), 2);
  });
}

#[test]
fn centered_child_slice_crops_partial_graphemes_and_matches_visible_hits() {
  with_context(|ctx| {
    let mut host = UiHost::new();
    let menu = MenuList::new(
      &mut host,
      vec![MenuListItem::new("界XYZ")],
      MenuListStyle {
        selected_prefix: String::new(),
        selected_suffix: String::new(),
        ..MenuListStyle::default()
      },
    );
    let layer = ctx.create_slice(rect(8, 1, 3, 2), -4, false, None);
    host.begin_render();
    assert_eq!(
      menu.render(&mut host, ctx, layer, 0, 0),
      vec![rect(1, 0, 2, 1)]
    );
    assert_eq!(ctx.layers.layer_cell(layer, 0, 0).unwrap().text, " ");
    assert_eq!(ctx.layers.layer_cell(layer, 1, 0).unwrap().text, "X");
    assert_eq!(ctx.layers.layer_cell(layer, 2, 0).unwrap().text, "Y");
    assert_eq!(
      host
        .hit_areas()
        .registered_rect(menu.hit_area_id(0).unwrap()),
      Some(rect(17, 4, 2, 1))
    );
    assert!(
      host
        .handle_pointer(&pointer(MouseEventKind::Move, None, (16, 4)))
        .is_empty()
    );
  });
}

#[test]
fn left_alignment_keeps_origin_and_clips_rows_and_wide_glyphs() {
  with_context(|ctx| {
    let mut host = UiHost::new();
    let menu = MenuList::new(
      &mut host,
      vec![MenuListItem::new("A界"), MenuListItem::new("Offscreen")],
      MenuListStyle {
        selected_prefix: String::new(),
        selected_suffix: String::new(),
        align: MenuListAlign::Left,
        ..MenuListStyle::default()
      },
    );
    let layer = ctx.ensure_primary_layer(0, false, None);
    host.begin_render();
    assert_eq!(
      menu.render(&mut host, ctx, layer, 18, 7),
      vec![rect(18, 7, 1, 1)]
    );
    assert_eq!(
      host
        .hit_areas()
        .registered_rect(menu.hit_area_id(0).unwrap()),
      Some(rect(26, 10, 1, 1))
    );
    assert_eq!(
      host
        .hit_areas()
        .registered_rect(menu.hit_area_id(1).unwrap()),
      None
    );
  });
}

#[test]
fn input_envelopes_click_hover_and_focus_loss_use_registry_state() {
  with_context(|ctx| {
    let mut host = UiHost::new();
    let mut menu = MenuList::new(
      &mut host,
      vec![
        MenuListItem::new("First"),
        MenuListItem::new("Disabled").with_enabled(false),
        MenuListItem::new("Last"),
      ],
      MenuListStyle {
        align: MenuListAlign::Left,
        ..MenuListStyle::default()
      },
    );
    let layer = ctx.ensure_primary_layer(0, false, None);
    host.begin_render();
    menu.render(&mut host, ctx, layer, 2, 1);
    host.end_render(EventSeq(3), 7);
    let first = (10, 4);
    let disabled = (10, 5);
    let last = (10, 6);
    assert!(
      menu
        .handle_hit_events(&host.handle_pointer(&pointer(MouseEventKind::Move, None, first)))
        .is_empty()
    );
    let entries = host.handle_pointer(&pointer(MouseEventKind::Move, None, last));
    assert!(
      entries
        .iter()
        .all(|event| event.sequence == EventSeq(10) && event.frame == 7)
    );
    assert_eq!(
      menu.handle_hit_events(&entries),
      vec![MenuListEvent::Hovered(2)]
    );
    assert!(menu.handle_hit_events(&entries).is_empty());
    assert!(
      menu
        .handle_hit_events(&host.handle_pointer(&pointer(MouseEventKind::Move, None, disabled)))
        .is_empty()
    );
    for button in [Some(MouseButton::Right), Some(MouseButton::Left)] {
      host.handle_pointer(&pointer(MouseEventKind::Press, button, last));
      let releases = host.handle_pointer(&pointer(MouseEventKind::Release, button, last));
      let emitted = menu.handle_hit_events(&releases);
      if button == Some(MouseButton::Left) {
        assert_eq!(emitted, vec![MenuListEvent::Activated(2)]);
      } else {
        assert!(emitted.is_empty());
      }
    }

    host.handle_pointer(&pointer(
      MouseEventKind::Press,
      Some(MouseButton::Left),
      last,
    ));
    let last_id = menu.hit_area_id(2).unwrap();
    let cancelled = host.cancel_interactions(EventSeq(23), 8);
    assert!(matches!(
      cancelled.as_slice(),
      [
        EventEnvelope {
          payload: HitAreaEvent::HoverLeave { .. },
          ..
        },
        EventEnvelope {
          sequence: EventSeq(23),
          frame: 8,
          payload: HitAreaEvent::Release { inside: false, .. }
        }
      ]
    ));
    assert!(!host.hit_areas().is_pressed(last_id, MouseButton::Left));
    assert!(!host.hit_areas().is_hovered(last_id));
    assert!(menu.handle_hit_events(&cancelled).is_empty());
    let release = host.handle_pointer(&pointer(
      MouseEventKind::Release,
      Some(MouseButton::Left),
      last,
    ));
    assert!(menu.handle_hit_events(&release).is_empty());

    assert!(menu.set_item_enabled(2, false));
    host.begin_render();
    menu.render(&mut host, ctx, layer, 2, 1);
    let vanished = host.end_render(EventSeq(24), 9);
    assert!(
      matches!(vanished.as_slice(), [EventEnvelope { sequence: EventSeq(24), frame: 9,
      payload: HitAreaEvent::HoverLeave { id, .. } }] if *id == last_id)
    );
    assert!(
      menu
        .handle_hit_events(&[EventEnvelope::new(
          EventSeq(25),
          9,
          HitAreaEvent::Click {
            id: last_id,
            button: MouseButton::Left,
            local: (0, 0),
            modifiers: ModifiersState::default(),
          }
        )])
        .is_empty()
    );
  });
}

#[test]
fn render_context_manages_primary_order_effects_and_retained_content() {
  with_context(|ctx| {
    assert_eq!(ctx.center_x(4), 8);
    assert_eq!(ctx.middle_y(2), 3);
    assert_eq!(ctx.center_x(100), 0);
    assert_eq!(ctx.middle_y(100), 0);
    let id = ctx.ensure_primary_layer(-9, true, None);
    let spec = &ctx.layers.layer(id).unwrap().spec;
    assert_eq!(spec.layer_order, -9);
    assert_eq!(spec.rect, rect(0, 0, 20, 8));
    assert!(spec.opaque);
    let params = DrawTextParams::new(0, 0, "A");
    assert!(ctx.render.draw_text(ctx.layers, id, &params));
    assert_eq!(ctx.ensure_primary_layer(-9, true, None), id);

    let warm = EffectPass::Native(NativeEffectPass {
      tint_fg: Some((1, 2, 3)),
      ..Default::default()
    });
    ctx
      .apply_effect_pass(id, Some(rect(0, 0, 1, 1)), &warm)
      .unwrap();
    assert_eq!(
      ctx.layers.layer_cell(id, 0, 0).unwrap().style.foreground,
      Some(TextColor::Rgb { r: 1, g: 2, b: 3 })
    );
    assert_eq!(
      ctx.layers.layer_cell(id, 1, 0).unwrap().style.foreground,
      None
    );
    ctx
      .apply_effect_pipeline(id, None, &EffectPipeline::new(vec![warm]))
      .unwrap();
    assert!(
      ctx
        .layers
        .layer_cell(id, 1, 0)
        .unwrap()
        .style
        .foreground
        .is_some()
    );
    assert_eq!(ctx.ensure_primary_layer(i32::MAX, false, None), id);
    assert_eq!(ctx.layers.layer(id).unwrap().spec.layer_order, i32::MAX);
    assert!(ctx.clear_primary_layer());
    assert_eq!(ctx.layers.layer_cell(id, 0, 0).unwrap().text, " ");
    assert!(ctx.layers.remove_layer(id));
    assert_eq!(
      ctx.apply_effect_pipeline(id, None, &EffectPipeline::default()),
      Err(EffectError::UnknownLayer(id))
    );
  });
}

#[test]
fn private_animation_objects_advance_only_on_the_requested_clock() {
  let service = AnimationService::new();
  let mut a = UiHost::new();
  let mut b = UiHost::new();
  let a_value = service.create_value(a.animations_mut(), AnimationValue::Float(0.0));
  let b_value = service.create_value(b.animations_mut(), AnimationValue::Float(7.0));
  service
    .play_scalar_tween(
      a.animations_mut(),
      AnimationOwner::Host,
      a_value,
      [0.0, 10.0],
      Duration::from_secs(1),
      Default::default(),
    )
    .unwrap();
  assert!(a.has_active_animations(&service, AnimationClock::Ui));
  assert!(!b.has_active_animations(&service, AnimationClock::Ui));
  assert!(
    a.update_animations(&service, AnimationClock::Game, Duration::from_millis(500))
      .writes
      .is_empty()
  );
  assert!(
    !a.update_animations(&service, AnimationClock::Ui, Duration::from_millis(500))
      .writes
      .is_empty()
  );
  assert_eq!(service.value_f64(a.animations(), a_value), Some(5.0));
  assert_eq!(service.value_f64(b.animations(), b_value), Some(7.0));
}
