//! Exercise menus and popup overlays with real layout, layers, drawing, effects, and animation.

use std::time::Duration;

use tg_service_animation::{AnimationOwner, AnimationValue};
use tg_service_effect::NativeEffectPass;
use tg_service_ui::{
  ActionButton, AnimationClock, AnimationService, BorderStyle, ButtonRow, ButtonRowEvent,
  ColumnWidth, DataTable, DataTableColumn, DataTableEvent, DataTableRow, EditCommand, EffectPass,
  EffectPipeline, EffectService, EventEnvelope, EventSeq, HitAreaEvent, LayerBand, LayerId,
  LayerService, LayoutService, MenuList, MenuListAlign, MenuListEvent, MenuListItem, MenuListStyle,
  ModifiersState, MouseButton, MouseEventKind, PageScaffold, PageScaffoldEvent, PageScaffoldSpec,
  PageWindow, PaginationBar, PaginationBarEvent, PointerEvent, PopupDismissEvent, PopupOverlay,
  PopupService, PopupSpec, PopupTone, ProgressBar, Rect, RenderService, RichTextParams,
  ScrollDirection, ScrollView, ScrollViewEvent, Size, TabBar, TabBarEvent, TabBarItem,
  TableSelectionMode, TerminalColor, TextAlign, TextColor, TextDirection, TextInput,
  TextInputAction, TextInputEvent, TextInputMode, TextInputOptions, TextInputStyle, UiHost,
  UiRenderContext,
};

fn pointer(
  seq: u64,
  kind: MouseEventKind,
  button: Option<MouseButton>,
  at: (u16, u16),
) -> EventEnvelope<PointerEvent> {
  EventEnvelope::new(
    EventSeq(seq),
    1,
    PointerEvent {
      kind,
      button,
      position: Some(at),
      scroll: None,
      modifiers: ModifiersState::default(),
    },
  )
}

fn main() {
  let mut layout = LayoutService::new();
  layout.resize_physical(44, 16);
  let mut layers = LayerService::new();
  layers.begin_frame(&layout);
  let viewport = Rect {
    x: 7,
    y: 3,
    width: 30,
    height: 10,
  };
  let group = layers.create_group(viewport, 0);
  let mut renderer = RenderService::new();
  let mut effects = EffectService::new();
  let animations = AnimationService::new();
  let mut host = UiHost::new();
  let mut menu = MenuList::new(
    &mut host,
    vec![
      MenuListItem::new("Play"),
      MenuListItem::new("Locked").with_enabled(false),
      MenuListItem::new("Settings 界"),
    ],
    MenuListStyle::default(),
  );
  assert_eq!(menu.selected(), Some(0));
  assert_eq!(menu.focus_next(), Some(2));
  assert_eq!(menu.focus_prev(), Some(0));

  let value = animations.create_value(host.animations_mut(), AnimationValue::Float(0.0));
  animations
    .play_scalar_tween(
      host.animations_mut(),
      AnimationOwner::Host,
      value,
      [0.0, 1.0],
      Duration::from_secs(1),
      Default::default(),
    )
    .unwrap();
  assert!(host.has_active_animations(&animations, AnimationClock::Ui));
  host.update_animations(&animations, AnimationClock::Ui, Duration::from_millis(500));
  assert_eq!(animations.value_f64(host.animations(), value), Some(0.5));

  let mut ctx = UiRenderContext {
    layout: &layout,
    layers: &mut layers,
    render: &mut renderer,
    effect: &mut effects,
    layer_group: group,
    band: LayerBand::Session,
    viewport,
    frame_number: 1,
    text_direction: TextDirection::Ltr,
  };
  let layer = ctx.ensure_primary_layer(-1, false, None);
  let y = ctx.middle_y(menu.height());
  host.begin_render();
  let rows = menu.render(&mut host, &mut ctx, layer, 0, y);
  assert!(host.end_render(EventSeq(1), 1).is_empty());
  assert_eq!(rows.len(), 3);
  assert_eq!(
    ctx.layers.layer_cell(layer, rows[0].x, y).unwrap().text,
    "❯"
  );
  assert_eq!(
    host
      .hit_areas()
      .registered_rect(menu.hit_area_id(1).unwrap()),
    None
  );
  let pipeline = EffectPipeline::new(vec![EffectPass::Native(NativeEffectPass {
    tint_fg: Some((25, 110, 170)),
    ..Default::default()
  })]);
  ctx
    .apply_effect_pipeline(layer, Some(rows[0]), &pipeline)
    .unwrap();
  assert_eq!(
    ctx
      .layers
      .layer_cell(layer, rows[0].x, y)
      .unwrap()
      .style
      .foreground,
    Some(TextColor::Rgb {
      r: 25,
      g: 110,
      b: 170
    })
  );

  let position = |row: Rect| (viewport.x + row.x, viewport.y + row.y);
  let locked = host.handle_pointer(&pointer(2, MouseEventKind::Move, None, position(rows[1])));
  assert!(locked.is_empty());
  let last = position(rows[2]);
  let hover = host.handle_pointer(&pointer(3, MouseEventKind::Move, None, last));
  assert_eq!(
    menu.handle_hit_events(&hover),
    vec![MenuListEvent::Hovered(2)]
  );
  host.handle_pointer(&pointer(
    4,
    MouseEventKind::Press,
    Some(MouseButton::Left),
    last,
  ));
  let click = host.handle_pointer(&pointer(
    5,
    MouseEventKind::Release,
    Some(MouseButton::Left),
    last,
  ));
  assert_eq!(
    menu.handle_hit_events(&click),
    vec![MenuListEvent::Activated(2)]
  );

  host.handle_pointer(&pointer(
    6,
    MouseEventKind::Press,
    Some(MouseButton::Left),
    last,
  ));
  let cancelled = host.cancel_interactions(EventSeq(7), 2);
  assert_eq!(cancelled.len(), 2);
  assert!(matches!(
    cancelled[0].payload,
    HitAreaEvent::HoverLeave { .. }
  ));
  assert!(matches!(
    cancelled[1].payload,
    HitAreaEvent::Release { inside: false, .. }
  ));
  assert!(menu.handle_hit_events(&cancelled).is_empty());
  let release = host.handle_pointer(&pointer(
    8,
    MouseEventKind::Release,
    Some(MouseButton::Left),
    last,
  ));
  assert!(menu.handle_hit_events(&release).is_empty());
  menu.dispose(&mut host);
  assert!(host.hit_areas().is_empty());
  smoke_rich_and_rtl_menu(&mut ctx);
  smoke_popup(&mut ctx);
  exercise_components();
  println!(
    "ui smoke passed: menu navigation, rich text, rtl mirroring, effect, animation, focus cancellation, popup rendering, click capture and outside passthrough"
  );
}

fn smoke_rich_and_rtl_menu(ctx: &mut UiRenderContext<'_>) {
  let mut host = UiHost::new();
  let layer = ctx.ensure_primary_layer(-1, true, None);
  ctx.clear_primary_layer();
  let mut menu = MenuList::new(
    &mut host,
    vec![
      MenuListItem::new("f%<fg:green><b>Play</b></fg>"),
      MenuListItem::new("<plain>"),
    ],
    MenuListStyle::default(),
  );
  host.begin_render();
  let rows = menu.render(&mut host, ctx, layer, 0, 1);
  assert!(host.end_render(EventSeq(20), ctx.frame_number).is_empty());
  let play_start = rows[0].x + 2;
  let play_cell = ctx.layers.layer_cell(layer, play_start, 1).unwrap();
  assert_eq!(play_cell.text, "P");
  assert!(play_cell.style.bold);
  assert_eq!(
    play_cell.style.foreground,
    Some(TextColor::Terminal(TerminalColor::Green))
  );
  let plain_row: String = (rows[1].x..rows[1].x + rows[1].width)
    .map(|x| ctx.layers.layer_cell(layer, x, 2).unwrap().text.as_str())
    .collect();
  assert_eq!(plain_row, "<plain>");

  ctx.text_direction = TextDirection::Rtl;
  ctx.clear_primary_layer();
  let mut rtl_menu = MenuList::new(
    &mut host,
    vec![MenuListItem::new("f%مرحبا")],
    MenuListStyle {
      selected_prefix: "> ".into(),
      selected_suffix: String::new(),
      align: MenuListAlign::Start,
      ..MenuListStyle::default()
    },
  );
  host.begin_render();
  let rtl_rows = rtl_menu.render(&mut host, ctx, layer, 1, 4);
  assert!(host.end_render(EventSeq(21), ctx.frame_number).is_empty());
  assert_eq!(rtl_rows[0].x, ctx.viewport.width - 7 - 1);
  let rtl_text: String = (rtl_rows[0].x..rtl_rows[0].x + rtl_rows[0].width)
    .map(|x| ctx.layers.layer_cell(layer, x, 4).unwrap().text.as_str())
    .collect();
  assert_eq!(rtl_text, "ابحرم <");
  ctx.text_direction = TextDirection::Ltr;
  menu.dispose(&mut host);
  rtl_menu.dispose(&mut host);
  assert!(host.hit_areas().is_empty());
}

fn smoke_popup(ctx: &mut UiRenderContext<'_>) {
  let page = ctx.ensure_primary_layer(-1, true, None);
  ctx.layer_group = ctx.layers.create_group(ctx.viewport, 1);
  ctx.band = LayerBand::SystemPopup;
  let mut host = UiHost::new();
  let mut overlay = PopupOverlay::new();
  let mut popups = PopupService::new();
  popups
    .enqueue(PopupSpec::warning("Done\nOK").with_dismiss_event(PopupDismissEvent::ClickOutside));
  host.begin_render();
  assert_eq!(overlay.render(&mut host, ctx, &popups), 1);
  assert!(host.end_render(EventSeq(9), ctx.frame_number).is_empty());
  let slice = ctx.layers.ordered_group_layers(ctx.layer_group)[0];
  let corner = ctx.layers.layer_cell(slice.id, 0, 0).unwrap();
  assert_eq!(corner.text, "╭");
  assert_eq!(
    corner.style.foreground,
    Some(PopupTone::Warning.border_color())
  );
  assert_eq!(ctx.layers.layer_cell(slice.id, 3, 2).unwrap().text, "O");
  let inside = (ctx.viewport.x + slice.spec.rect.x, ctx.viewport.y + 1);
  let outside = (ctx.viewport.x, ctx.viewport.y);
  assert!(host.point_is_absorbed(inside));
  assert!(!host.point_is_absorbed(outside));
  let button = Some(MouseButton::Left);
  for (seq, kind) in [(10, MouseEventKind::Press), (11, MouseEventKind::Release)] {
    let result =
      overlay.handle_pointer(&mut host, &pointer(seq, kind, button, inside), &mut popups);
    assert!(result.consumed && !result.changed);
  }
  let press = pointer(12, MouseEventKind::Press, button, outside);
  let result = overlay.handle_pointer(&mut host, &press, &mut popups);
  assert!(!result.consumed && result.changed);
  assert_eq!(popups.active_count(), 0);
  host.begin_render();
  assert_eq!(overlay.render(&mut host, ctx, &popups), 0);
  assert!(host.end_render(EventSeq(13), ctx.frame_number).is_empty());
  assert!(host.hit_areas().is_empty());
  assert!(ctx.layers.ordered_group_layers(ctx.layer_group).is_empty());
  assert!(ctx.layers.layer(page).unwrap().spec.blocks_pointer());
  overlay.dispose(&mut host);
}

fn exercise_components() {
  with_canvas(smoke_value_menu);
  with_canvas(smoke_directed_popups);
  with_canvas(smoke_page_scaffold);
  with_canvas(smoke_progress);
  with_canvas(smoke_button_and_tab);
  with_canvas(smoke_text_input);
  with_canvas(smoke_scroll_view);
  with_canvas(smoke_table_and_pager);
  println!(
    "ui component smoke passed: values, directed popups, scaffold, progress, buttons, tabs, input, scroll, table, pagination"
  );
}

fn with_canvas(test: impl FnOnce(&mut UiRenderContext<'_>, LayerId)) {
  let mut layout = LayoutService::new();
  layout.resize_physical(50, 18);
  let mut layers = LayerService::new();
  layers.begin_frame(&layout);
  let viewport = rect(4, 2, 34, 12);
  let group = layers.create_group(viewport, 0);
  let mut ctx = UiRenderContext {
    layout: &layout,
    layers: &mut layers,
    render: &mut RenderService::new(),
    effect: &mut EffectService::new(),
    layer_group: group,
    band: LayerBand::Session,
    viewport,
    frame_number: 1,
    text_direction: TextDirection::Ltr,
  };
  let layer = ctx.ensure_primary_layer(0, false, None);
  test(&mut ctx, layer);
}

fn rect(x: u16, y: u16, width: u16, height: u16) -> Rect {
  Rect {
    x,
    y,
    width,
    height,
  }
}

fn row(ctx: &UiRenderContext<'_>, layer: LayerId, rect: Rect) -> String {
  (rect.x..rect.x + rect.width)
    .map(|x| {
      ctx
        .layers
        .layer_cell(layer, x, rect.y)
        .map_or(" ", |cell| cell.text.as_str())
    })
    .collect()
}

fn local_click(
  host: &mut UiHost,
  ctx: &UiRenderContext<'_>,
  button: MouseButton,
  x: u16,
  y: u16,
) -> Vec<EventEnvelope<HitAreaEvent>> {
  let at = (ctx.viewport.x + x, ctx.viewport.y + y);
  host.handle_pointer(&pointer(1, MouseEventKind::Press, Some(button), at));
  host.handle_pointer(&pointer(2, MouseEventKind::Release, Some(button), at))
}

fn wheel(
  host: &mut UiHost,
  ctx: &UiRenderContext<'_>,
  x: u16,
  y: u16,
  direction: ScrollDirection,
) -> Vec<EventEnvelope<HitAreaEvent>> {
  let mut event = pointer(
    3,
    MouseEventKind::Scroll,
    None,
    (ctx.viewport.x + x, ctx.viewport.y + y),
  );
  event.payload.scroll = Some(direction);
  host.handle_pointer(&event)
}

fn smoke_value_menu(ctx: &mut UiRenderContext<'_>, layer: LayerId) {
  let mut host = UiHost::new();
  let mut values = RichTextParams::default();
  values.values.insert("count".into(), "42".into());
  let mut menu = MenuList::new(
    &mut host,
    vec![
      MenuListItem::new("f%<b>Mode {value:count}</b>")
        .with_rich_params(values)
        .with_value("Auto"),
    ],
    MenuListStyle {
      selected_prefix: String::new(),
      selected_suffix: String::new(),
      ..Default::default()
    },
  );
  assert_eq!(menu.step_prev(), Some(0));
  assert_eq!(menu.step_next(), Some(0));
  for direction in [TextDirection::Ltr, TextDirection::Rtl] {
    ctx.text_direction = direction;
    ctx.clear_primary_layer();
    host.begin_render();
    let drawn = menu.render(&mut host, ctx, layer, 1, 2)[0];
    let line = row(ctx, layer, drawn);
    assert!(line.contains("42") && line.contains("Auto") && !line.contains("{value:"));
    let glyph_x = |glyph| {
      (drawn.x..drawn.x + drawn.width)
        .find(|&x| {
          ctx
            .layers
            .layer_cell(layer, x, drawn.y)
            .unwrap()
            .text
            .as_str()
            == glyph
        })
        .unwrap()
    };
    let left = glyph_x("❮");
    let right = glyph_x("❯");
    let (prev, next) = if direction == TextDirection::Ltr {
      (left, right)
    } else {
      (right, left)
    };
    assert_eq!(
      menu.handle_hit_events(&local_click(
        &mut host,
        ctx,
        MouseButton::Left,
        prev,
        drawn.y
      )),
      vec![MenuListEvent::StepPrev(0)]
    );
    assert_eq!(
      menu.handle_hit_events(&local_click(
        &mut host,
        ctx,
        MouseButton::Left,
        next,
        drawn.y
      )),
      vec![MenuListEvent::StepNext(0)]
    );
  }
  menu.dispose(&mut host);
  assert!(host.hit_areas().is_empty());
}

fn smoke_directed_popups(ctx: &mut UiRenderContext<'_>, _layer: LayerId) {
  use tg_service_popup::PopupAnchor;

  let mut host = UiHost::new();
  let mut overlay = PopupOverlay::new();
  let mut popups = PopupService::new();
  ctx.layer_group = ctx.layers.create_group(ctx.viewport, 1);
  ctx.band = LayerBand::SystemPopup;
  ctx.text_direction = TextDirection::Rtl;
  popups.enqueue(PopupSpec::info("Wide\nX").with_line_align(TextAlign::Start));
  popups.enqueue(
    PopupSpec::warning("Wide\nY")
      .with_line_align(TextAlign::Start)
      .with_anchor(PopupAnchor::BottomCenter)
      .with_text_direction(TextDirection::Ltr),
  );
  host.begin_render();
  assert_eq!(overlay.render(&mut host, ctx, &popups), 2);
  let ids: Vec<_> = ctx
    .layers
    .ordered_group_layers(ctx.layer_group)
    .iter()
    .map(|layer| layer.id)
    .collect();
  let cells: Vec<_> = ids
    .iter()
    .map(|&id| row(ctx, id, rect(2, 2, 4, 1)))
    .collect();
  assert!(cells.iter().any(|line| line == "   X"), "{cells:?}");
  assert!(cells.iter().any(|line| line == "Y   "), "{cells:?}");
  popups.clear();
  host.begin_render();
  assert_eq!(overlay.render(&mut host, ctx, &popups), 0);
  overlay.dispose(&mut host);
  assert!(host.hit_areas().is_empty());
}

fn smoke_page_scaffold(ctx: &mut UiRenderContext<'_>, layer: LayerId) {
  let mut host = UiHost::new();
  let mut scaffold = PageScaffold::new(&mut host);
  host.begin_render();
  let spec = PageScaffoldSpec::new("f%<b>Page title</b>").with_footer_hints(vec![
    "f%<b>Enter</b> to open the selected detail".into(),
    "f%Escape to leave the current page".into(),
  ]);
  let view = scaffold.render(&mut host, ctx, layer, &spec);
  assert_eq!(row(ctx, layer, view.title_rect).trim(), "Page title");
  assert!(view.footer_rect.height > 1);
  assert_eq!(
    view.footer_rect.y + view.footer_rect.height,
    ctx.viewport.height
  );
  assert_eq!(view.body_rect.x, 2);
  assert!(
    view.body_rect.height > 0 && view.body_rect.y + view.body_rect.height < view.footer_rect.y
  );
  assert!(
    (view.footer_rect.y..ctx.viewport.height).all(|y| !row(
      ctx,
      layer,
      rect(0, y, ctx.viewport.width, 1)
    )
    .contains("f%"))
  );
  let hit = local_click(
    &mut host,
    ctx,
    MouseButton::Right,
    view.body_rect.x,
    view.body_rect.y,
  );
  assert_eq!(
    scaffold.handle_hit_events(&hit),
    vec![PageScaffoldEvent::Back]
  );
  scaffold.dispose(&mut host);
  assert!(host.hit_areas().is_empty());
}

fn smoke_progress(ctx: &mut UiRenderContext<'_>, layer: LayerId) {
  let host = UiHost::new();
  let track = rect(1, 1, 8, 1);
  let bar = ProgressBar::default();
  bar.render(ctx, layer, track, 0.25, Some(0.5));
  assert_eq!(row(ctx, layer, track), "██▒▒░░░░");
  ctx.text_direction = TextDirection::Rtl;
  bar.render(ctx, layer, track, 0.25, Some(0.5));
  assert_eq!(row(ctx, layer, track), "░░░░▒▒██");
  bar.render_indeterminate(ctx, layer, track, 0.5);
  assert_eq!(row(ctx, layer, track), "░███░░░░");
  assert!(host.hit_areas().is_empty());
}

fn smoke_button_and_tab(ctx: &mut UiRenderContext<'_>, layer: LayerId) {
  let mut host = UiHost::new();
  ctx.text_direction = TextDirection::Rtl;
  let mut buttons = ButtonRow::new(
    &mut host,
    vec![
      ActionButton::new("One"),
      ActionButton::new("Off").with_enabled(false),
      ActionButton::new("f%<b>Two</b>"),
    ],
    Default::default(),
  );
  let mut tabs = TabBar::new(
    &mut host,
    vec![TabBarItem::new("A"), TabBarItem::new("B")],
    Default::default(),
  );
  assert_eq!(buttons.focus_next(), Some(2));
  assert_eq!(buttons.activate_selected(), Some(2));
  assert_eq!(buttons.focus_prev(), Some(0));
  host.begin_render();
  let button_rects = buttons.render(&mut host, ctx, layer, rect(0, 1, 34, 1), 1);
  assert!(button_rects[0].x > button_rects[2].x);
  assert_eq!(row(ctx, layer, button_rects[2]), "[ Two ]");
  let two = button_rects[2];
  assert_eq!(
    buttons.handle_hit_events(&local_click(
      &mut host,
      ctx,
      MouseButton::Left,
      two.x,
      two.y
    )),
    vec![ButtonRowEvent::Activated(2)]
  );
  let bounds = rect(0, 4, 34, 2);
  let old = tabs.render(&mut host, ctx, layer, bounds);
  assert_eq!(row(ctx, layer, Rect { y: 5, ..old[0] }), "─");
  assert_eq!(
    tabs.handle_hit_events(&local_click(&mut host, ctx, MouseButton::Left, old[1].x, 4)),
    vec![TabBarEvent::Selected(1)]
  );
  host.begin_render();
  tabs.render(&mut host, ctx, layer, bounds);
  assert_eq!(row(ctx, layer, Rect { y: 5, ..old[0] }), " ");
  assert_eq!(row(ctx, layer, Rect { y: 5, ..old[1] }), "─");
  tabs.dispose(&mut host);
  buttons.dispose(&mut host);
  assert!(host.hit_areas().is_empty());
}

fn smoke_text_input(ctx: &mut UiRenderContext<'_>, layer: LayerId) {
  let mut host = UiHost::new();
  let mut single = TextInput::new(
    &mut host,
    TextInputOptions {
      initial_text: "原".into(),
      max_chars: Some(3),
      ..Default::default()
    },
    TextInputStyle {
      border: Some(BorderStyle::Circle),
      ..Default::default()
    },
  );
  let mut multi = TextInput::new(
    &mut host,
    TextInputOptions {
      mode: TextInputMode::MultiLine,
      initial_text: "中".into(),
      ..Default::default()
    },
    Default::default(),
  );
  let edit =
    |field: &mut TextInput, command| field.handle_text_event(&TextInputEvent::Edit(command));
  single.begin_edit();
  single.paste("é界extra");
  assert_eq!(single.text(), "原é界");
  edit(&mut single, EditCommand::SelectAll);
  assert_eq!(
    edit(&mut single, EditCommand::Copy).actions,
    vec![TextInputAction::Copy("原é界".into())]
  );
  assert!(
    edit(&mut single, EditCommand::Cut)
      .actions
      .contains(&TextInputAction::Cut("原é界".into()))
  );
  assert!(single.text().is_empty());
  assert_eq!(
    edit(&mut single, EditCommand::Paste).actions,
    vec![TextInputAction::RequestPaste]
  );
  single.paste("改");
  assert_eq!(
    edit(&mut single, EditCommand::Escape).actions,
    vec![TextInputAction::Cancelled("原".into())]
  );
  assert_eq!(
    single.render(&mut host, ctx, layer, rect(1, 1, 18, 3)),
    Some((4, 2))
  );
  multi.begin_edit();
  edit(&mut multi, EditCommand::Enter);
  multi.paste("Café");
  assert_eq!(multi.text(), "中\nCafé");
  assert_eq!(
    multi.render(&mut host, ctx, layer, rect(1, 5, 18, 3)),
    Some((5, 6))
  );
  single.dispose(&mut host);
  multi.dispose(&mut host);
  assert!(host.hit_areas().is_empty());
}

fn smoke_scroll_view(ctx: &mut UiRenderContext<'_>, layer: LayerId) {
  let mut host = UiHost::new();
  let mut view = ScrollView::new(&mut host, Default::default(), Default::default());
  let viewport = rect(2, 2, 12, 6);
  let size = Size {
    width: 40,
    height: 50,
  };
  host.begin_render();
  let first = view.begin_frame(&mut host, ctx, layer, viewport, size, 1);
  view.register_wheel_area(&mut host, ctx.layers);
  let events = wheel(&mut host, ctx, 3, 3, ScrollDirection::Down);
  assert_eq!(
    view.handle_hit_events(&events),
    vec![ScrollViewEvent::Scrolled { x: 0, y: 3 }]
  );
  let hits = local_click(&mut host, ctx, MouseButton::Left, 13, 6);
  assert!(!view.handle_hit_events(&hits).is_empty());
  assert!(view.scroll_offset().1 > 3);
  ctx.text_direction = TextDirection::Rtl;
  host.begin_render();
  let second = view.begin_frame(&mut host, ctx, layer, viewport, size, 1);
  assert_eq!(second.content_layer, first.content_layer);
  assert_eq!(second.content_viewport.x, viewport.x + 1);
  let actual = ctx.layers.layer(second.content_layer).unwrap();
  assert_eq!(actual.spec.scroll_y, second.scroll_y);
  assert_eq!(
    ctx
      .layers
      .resolved_layer_clip(second.content_layer)
      .unwrap()
      .width,
    second.content_viewport.width
  );
  view.dispose(&mut host);
  view.release_layer(ctx.layers);
  assert!(ctx.layers.layer(second.content_layer).is_none());
  assert!(host.hit_areas().is_empty());
}

fn smoke_table_and_pager(ctx: &mut UiRenderContext<'_>, layer: LayerId) {
  let mut host = UiHost::new();
  let cols = vec![
    DataTableColumn::new("A", ColumnWidth::Fixed(5)),
    DataTableColumn::new("B", ColumnWidth::Fixed(6)),
  ];
  let rows = vec![
    DataTableRow::new(["界界界界", "two"]),
    DataTableRow::new(["next", "row"]),
  ];
  let bounds = rect(1, 1, 12, 4);
  let mut table = DataTable::new(
    cols.clone(),
    rows.clone(),
    TableSelectionMode::Row,
    Default::default(),
  );
  host.begin_render();
  table.render(&mut host, ctx, layer, bounds);
  assert!(row(ctx, layer, rect(1, 2, 5, 1)).contains('…'));
  assert!(
    table
      .handle_hit_events(&local_click(&mut host, ctx, MouseButton::Right, 2, 2))
      .contains(&DataTableEvent::SecondaryClicked { row: 0, col: None })
  );
  assert_eq!(table.move_down(), Some(1));
  table.dispose(&mut host);
  let mut table = DataTable::new(cols, rows, TableSelectionMode::Cell, Default::default());
  host.begin_render();
  table.render(&mut host, ctx, layer, bounds);
  assert!(
    table
      .handle_hit_events(&local_click(&mut host, ctx, MouseButton::Right, 8, 2))
      .contains(&DataTableEvent::SecondaryClicked {
        row: 0,
        col: Some(1)
      })
  );
  assert!(table.select_cell(1, 1));
  assert_eq!(table.selected_cell(), Some((1, 1)));
  let mut pager = PaginationBar::new(&mut host, Default::default());
  let mut pages = PageWindow::new(24, 6);
  pages.next_page();
  ctx.text_direction = TextDirection::Rtl;
  let pager_bounds = rect(0, 8, 34, 1);
  pager.render(&mut host, ctx, layer, pager_bounds, &pages);
  let arrows: Vec<_> = (0..34)
    .filter(|&x| {
      ctx
        .layers
        .layer_cell(layer, x, 8)
        .is_some_and(|cell| matches!(cell.text.as_str(), "‹" | "›" | "❮" | "❯" | "<" | ">"))
    })
    .collect();
  assert_eq!(arrows.len(), 2, "{}", row(ctx, layer, pager_bounds));
  let events = pager.handle_hit_events(&local_click(
    &mut host,
    ctx,
    MouseButton::Left,
    arrows[0],
    8,
  ));
  assert_eq!(events, vec![PaginationBarEvent::NextPage]);
  pages.next_page();
  assert_eq!(pages.current_range(), 12..18);
  pager.dispose(&mut host);
  table.dispose(&mut host);
  assert!(host.hit_areas().is_empty());
}
