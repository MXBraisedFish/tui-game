//! Browse enabled games and preview the selected package in an independent scroll slice.

use super::page::{host_render_context, join_rich_fragments, register_action_map, t};
use crate::host_engine::app::host::{
  ConfirmAction, ConfirmSpec, DomainMask, HostCommand, HostContext, HostEnv, HostEvent, HostRoute,
  on_demand,
};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, OcclusionScope, RenderSurface, UnitEvent, UnitSpec,
};
use crate::host_engine::services::ui::{
  HitAreaEvent, HitAreaId, PageScaffold, PageScaffoldSpec, PageWindow, PaginationBar,
  PaginationBarEvent, ScrollView, ScrollViewOptions, ScrollbarPolicy, ScrollbarVisibility,
  TextInput, TextInputAction, TextInputOptions, TextInputOutcome, TextWrapMode, UiHost,
  UiRenderContext,
};
use crate::host_engine::services::{
  ActionMapEntry, BorderStyle, DisplaySourceMode, DrawTextParams, EditCommand, EventEnvelope,
  EventSeq, FunnelTextInputEvent, KeyState, LayerBand, LayerId, MouseButton, MouseEventKind,
  PackageId, PackageListEntry, PackageSource, Rect, RichTextParams, RichTextService, Size,
  TerminalColor, TextColor, TextDirection, TextMode, ViewportId, WindowEvent,
  measure_draw_text_size, measure_draw_text_width, next_event_seq,
};

const CYAN: TextColor = TextColor::Terminal(TerminalColor::BrightCyan);
const WARNING: TextColor = TextColor::Terminal(TerminalColor::BrightYellow);
const JUMP_WIDTH: u16 = 5;
fn action_map() -> [ActionMapEntry; 12] {
  [
    ("game_list.focus_up", &["up"][..]),
    ("game_list.focus_down", &["down"]),
    ("game_list.flip_forward", &["q", "pageup"]),
    ("game_list.flip_backward", &["e", "pagedown"]),
    ("game_list.scroll_up", &["w"]),
    ("game_list.scroll_down", &["s"]),
    ("game_list.search", &["c"]),
    ("game_list.jump", &["j"]),
    ("game_list.order", &["z"]),
    ("game_list.sort", &["x"]),
    ("game_list.confirm", &["enter"]),
    ("game_list.list.back", &["esc"]),
  ]
  .map(|(action, tokens)| ActionMapEntry {
    action: action.into(),
    description: action.into(),
    keys: tokens.iter().map(|k| vec![(*k).into()]).collect(),
    priority: 0,
  })
}

#[derive(Clone, Copy)]
enum Sort {
  Title,
  Author,
  Source,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
  Search,
  Jump,
}

struct Game {
  entry: PackageListEntry,
  name: String,
  author: String,
  area: HitAreaId,
}

/// A two-pane game picker with independent text and package selection.
///
/// # Fields
///
/// * `host`, `page`, `bar` - Page-owned interaction state and navigation controls.
/// * `search`, `jump` - Single-line filters and page number drafts.
/// * `scroll` - Clipped, independently scrollable information panel.
/// * `order_area`, `sort_area` - Separate targets for direction and sort key.
/// * `games`, `visible` - Enabled packages and their ordered, filtered indices.
/// * `selected`, `preferred` - Visible position and the last explicit choice across filtering.
/// * `pages` - Current page boundaries computed from the rendered list height.
/// * `sort`, `descending` - User-selected ordering for the current visit.
/// * `keys` - Action labels for the localized footer.
pub(crate) struct GameListUnit {
  host: UiHost,
  page: PageScaffold,
  bar: PaginationBar,
  search: TextInput,
  jump: TextInput,
  scroll: ScrollView,
  order_area: HitAreaId,
  sort_area: HitAreaId,
  games: Vec<Game>,
  visible: Vec<usize>,
  selected: usize,
  preferred: Option<PackageId>,
  pages: PageWindow,
  sort: Sort,
  descending: bool,
  keys: RichTextParams,
}
impl GameListUnit {
  /// Construct an empty picker before the package snapshot is available.
  pub(crate) fn new() -> Self {
    let mut host = UiHost::new();
    Self {
      page: PageScaffold::new(&mut host),
      bar: PaginationBar::new(&mut host, Default::default()),
      search: TextInput::new(
        &mut host,
        TextInputOptions {
          max_chars: Some(64),
          ..Default::default()
        },
        Default::default(),
      ),
      jump: TextInput::new(
        &mut host,
        TextInputOptions {
          max_chars: Some(4),
          placeholder: "#".into(),
          ..Default::default()
        },
        Default::default(),
      ),
      scroll: ScrollView::new(
        &mut host,
        ScrollViewOptions {
          scrollbar: ScrollbarPolicy {
            horizontal: ScrollbarVisibility::Never,
            ..Default::default()
          },
          ..Default::default()
        },
        Default::default(),
      ),
      order_area: host.hit_areas_mut().create(Default::default()),
      sort_area: host.hit_areas_mut().create(Default::default()),
      host,
      games: vec![],
      visible: vec![],
      selected: 0,
      preferred: None,
      pages: PageWindow::new(0, 1),
      sort: Sort::Title,
      descending: false,
      keys: RichTextParams::default(),
    }
  }
  /// Receive text only while an editor has focus.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("game-list", region, LayerBand::Session, 100)
      .with_occlusion_scope(OcclusionScope::Region(region))
      .with_timing(on_demand())
      .with_mouse_enabled(true)
      .with_ime_lock(true)
  }
}
impl AppUnit<HostEnv, HostEvent, HostCommand> for GameListUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    self
      .host
      .hit_areas_mut()
      .set_blocker_group(Some(ctx.layer_group()));
    let actions = action_map();
    register_action_map(ctx, &actions);
    self.keys = RichTextParams::from_action_map(&actions, "");
    self.reload(ctx.env_mut());
    ctx.request_render();
  }
  fn handle_event(
    &mut self,
    ctx: &mut HostContext<'_>,
    event: &EventEnvelope<UnitEvent<HostEvent>>,
  ) {
    match &event.payload {
      UnitEvent::Action(action) if action.state == KeyState::Pressed => {
        self.action(ctx, &action.action)
      }
      UnitEvent::Text(text) => {
        if let Some(field) = self.field() {
          let outcome = self.editor(field).handle_text_event(text);
          self.edited(ctx, outcome);
        }
      }
      UnitEvent::Custom(HostEvent::ClipboardPasted(text)) => {
        if let Some(field) = self.field() {
          let outcome = self.editor(field).paste(text);
          self.edited(ctx, outcome);
        }
      }
      UnitEvent::Pointer(p) => {
        let hits =
          self
            .host
            .handle_pointer(&EventEnvelope::new(event.sequence, event.frame, p.event));
        if p.inside_viewport
          && p.event.button == Some(MouseButton::Right)
          && p.event.kind == MouseEventKind::Press
          && !hits
            .iter()
            .any(|h| matches!(h.payload, HitAreaEvent::Press { .. }))
        {
          self.action(ctx, "game_list.list.back");
          return;
        }
        let search = self.search.handle_hit_events(&hits);
        let jump = self.jump.handle_hit_events(&hits);
        if search.handled || jump.handled {
          let field = if search.handled {
            Field::Search
          } else {
            Field::Jump
          };
          self.focus(ctx, Some(field));
          return;
        }
        if p.event.kind == MouseEventKind::Press && p.event.button == Some(MouseButton::Left) {
          self.focus(ctx, None);
        }
        if !self.scroll.handle_hit_events(&hits).is_empty() {
          ctx.request_render();
        }
        for result in self.bar.handle_hit_events(&hits) {
          self.flip(matches!(result, PaginationBarEvent::NextPage));
          ctx.request_render();
        }
        for hit in hits {
          let (id, click) = match hit.payload {
            HitAreaEvent::HoverEnter { id, .. }
              if self.field().is_none() && p.event.kind == MouseEventKind::Move =>
            {
              (id, false)
            }
            HitAreaEvent::Click {
              id,
              button: MouseButton::Left,
              ..
            } => (id, true),
            _ => continue,
          };
          if id == self.order_area && click {
            self.action(ctx, "game_list.order");
          } else if id == self.sort_area && click {
            self.action(ctx, "game_list.sort");
          } else if let Some(index) = self
            .pages
            .current_range()
            .find(|&i| self.games[self.visible[i]].area == id)
          {
            self.select(index);
            ctx.request_render();
            if click {
              self.launch(ctx);
            }
          }
        }
      }
      UnitEvent::FocusChanged { focused: false }
      | UnitEvent::RouteActiveChanged { active: false }
      | UnitEvent::Window(WindowEvent::FocusChanged { focused: false }) => self.reset(ctx, event),
      UnitEvent::OcclusionChanged { current, .. } if current.input_blocked => {
        self.reset(ctx, event)
      }
      UnitEvent::RouteActiveChanged { active: true } => {
        self.reload(ctx.env_mut());
        ctx.request_render();
      }
      UnitEvent::Custom(HostEvent::DomainChanged(mask)) => {
        if [
          DomainMask::I18N,
          DomainMask::PACKAGES,
          DomainMask::PACKAGE_STATE,
          DomainMask::SAVES,
          DomainMask::KEY_BINDINGS,
        ]
        .iter()
        .any(|&bit| mask.contains(bit))
        {
          self.reload(ctx.env_mut());
          ctx.request_render();
        } else if mask.contains(DomainMask::TERMINAL) || mask.contains(DomainMask::DISPLAY) {
          ctx.request_render();
        }
      }
      UnitEvent::ViewportChanged { .. } => ctx.request_render(),
      _ => {}
    }
  }
  fn render(
    &mut self,
    ctx: &mut HostContext<'_>,
    surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    let env = ctx.env();
    let labels = Labels::new(env, self);
    let settings = env.effective_display_settings();
    let detail = self.detail(
      env,
      ctx.layout().physical_size(),
      settings.game_list_warnings,
    );
    let mut render = host_render_context(ctx, surface);
    let layer = render.ensure_primary_layer(0, true, None);
    render.clear_primary_layer();
    self.host.begin_render();
    let body = self
      .page
      .render(&mut self.host, &mut render, layer, &labels.page)
      .body_rect;
    let mut cursor = None;
    if body.width >= 12 && body.height >= 6 {
      let (list, info) = panes(body, render.text_direction);
      let left = panel(&mut render, layer, list, &labels.list);
      let right = panel(&mut render, layer, info, &labels.info);
      cursor = self.render_list(&mut render, layer, left, &labels, settings.game_list_source);
      self.render_detail(&mut render, layer, right, detail);
    } else {
      self.scroll.release_layer(render.layers);
    }
    self
      .host
      .end_render(EventSeq(next_event_seq()), render.frame_number);
    cursor.map(|(x, y)| CursorAnchor::Local { x, y })
  }
  fn exit(&mut self, _ctx: &mut HostContext<'_>) {
    self.clear_games();
    self.host.hit_areas_mut().remove(self.order_area);
    self.host.hit_areas_mut().remove(self.sort_area);
    self.search.dispose(&mut self.host);
    self.jump.dispose(&mut self.host);
    self.scroll.dispose(&mut self.host);
    self.bar.dispose(&mut self.host);
    self.page.dispose(&mut self.host);
    debug_assert!(self.host.hit_areas().is_empty());
  }
}
impl GameListUnit {
  fn clear_games(&mut self) {
    for game in self.games.drain(..) {
      self.host.hit_areas_mut().remove(game.area);
    }
  }
  fn reload(&mut self, env: &mut HostEnv) {
    self.clear_games();
    let state = env.storage.read_package_state_or_default(&mut env.log);
    for mut entry in env.package.game_list() {
      if !state.game_enabled(&entry.id) {
        continue;
      }
      if entry.score_enabled
        && let Some(save) = env.storage.best_game_save(&entry.id)
        && let Ok((text, values)) = env.package.resolve_best_save(&entry.path, &save.data)
      {
        entry.best_string = Some(text);
        entry.best_values = values;
      }
      let params = game_params(&entry);
      let rich = RichTextService::new();
      self.games.push(Game {
        name: rich.visible_text(&entry.game_name, TextMode::Auto, Some(&params)),
        author: rich.visible_text(&entry.author, TextMode::Auto, Some(&params)),
        area: self.host.hit_areas_mut().create(Default::default()),
        entry,
      });
    }
    self.filter();
  }
  fn filter(&mut self) {
    let query = self.search.text().trim().to_lowercase();
    self.visible = self
      .games
      .iter()
      .enumerate()
      .filter(|(_, game)| {
        query.is_empty()
          || [&game.name, &game.author, &game.entry.mod_id]
            .iter()
            .any(|s| s.to_lowercase().contains(&query))
      })
      .map(|(index, _)| index)
      .collect();
    self.visible.sort_by(|&i, &j| {
      let a = &self.games[i];
      let b = &self.games[j];
      let order = match self.sort {
        Sort::Title => a.name.cmp(&b.name),
        Sort::Author => a.author.cmp(&b.author),
        Sort::Source => a.entry.source.cmp(&b.entry.source),
      }
      .then_with(|| a.name.cmp(&b.name))
      .then_with(|| a.entry.id.cmp(&b.entry.id));
      if self.descending {
        order.reverse()
      } else {
        order
      }
    });
    self.pages.set_total_items(self.visible.len());
    self.selected = self
      .visible
      .iter()
      .position(|&i| Some(&self.games[i].entry.id) == self.preferred.as_ref())
      .unwrap_or(0);
    self.pages.jump_to_item(self.selected);
    if self.preferred.is_none() || query.is_empty() {
      self.preferred = self.current().map(|game| game.entry.id.clone());
    }
    self.scroll.scroll_to(0, 0);
  }
  fn current(&self) -> Option<&Game> {
    self.visible.get(self.selected).map(|&i| &self.games[i])
  }
  fn select(&mut self, index: usize) {
    let next = index.min(self.visible.len().saturating_sub(1));
    if self.selected != next {
      self.scroll.scroll_to(0, 0);
    }
    self.selected = next;
    self.preferred = self.current().map(|game| game.entry.id.clone());
    self.pages.jump_to_item(next);
  }
  fn flip(&mut self, next: bool) {
    let old = self.pages.page_index();
    let page = if next {
      self.pages.next_page()
    } else {
      self.pages.prev_page()
    };
    if page != old {
      self.select(self.pages.current_range().start);
    }
  }
  fn field(&self) -> Option<Field> {
    if self.search.is_focused() {
      Some(Field::Search)
    } else if self.jump.is_focused() {
      Some(Field::Jump)
    } else {
      None
    }
  }
  fn editor(&mut self, field: Field) -> &mut TextInput {
    match field {
      Field::Search => &mut self.search,
      Field::Jump => &mut self.jump,
    }
  }
  fn focus(&mut self, ctx: &mut HostContext<'_>, next: Option<Field>) {
    self.search.set_focused(next == Some(Field::Search));
    self.jump.set_focused(next == Some(Field::Jump));
    ctx.set_text_input_focus(next.is_some());
    ctx.set_ime_lock(next.is_none());
    ctx.request_render();
  }
  fn reset(&mut self, ctx: &mut HostContext<'_>, event: &EventEnvelope<UnitEvent<HostEvent>>) {
    self.host.cancel_interactions(event.sequence, event.frame);
    self.focus(ctx, None);
  }
  fn edited(&mut self, ctx: &mut HostContext<'_>, outcome: TextInputOutcome) {
    for action in outcome.actions {
      match action {
        TextInputAction::Changed(_) if self.search.is_focused() => self.filter(),
        TextInputAction::Submitted(_) => self.submit(ctx),
        TextInputAction::Cancelled(_) => {
          if self.search.is_focused() {
            self.filter();
          }
          self.focus(ctx, None);
        }
        TextInputAction::RequestPaste => ctx.emit_command(HostCommand::RequestClipboardPaste),
        TextInputAction::Copy(text) | TextInputAction::Cut(text) => {
          ctx.emit_command(HostCommand::CopyToClipboard {
            text,
            feedback: None,
          })
        }
        _ => {}
      }
    }
    if outcome.redraw {
      ctx.request_render();
    }
  }
  fn submit(&mut self, ctx: &mut HostContext<'_>) {
    if self.jump.is_focused()
      && let Ok(number) = self.jump.text().trim().parse::<usize>()
      && number > 0
    {
      self.pages.jump_to_page(number - 1);
      self.select(self.pages.current_range().start);
    }
    self.focus(ctx, None);
  }
  fn action(&mut self, ctx: &mut HostContext<'_>, action: &str) {
    if let Some(field) = self.field() {
      match action {
        "game_list.list.back" => {
          if field == Field::Jump {
            self.jump.cancel_edit();
          }
          self.focus(ctx, None);
        }
        "game_list.confirm" => self.submit(ctx),
        _ => {}
      }
      return;
    }
    match action {
      "game_list.list.back" => ctx.emit_command(HostCommand::PopRoute),
      "game_list.confirm" => self.launch(ctx),
      "game_list.search" => self.focus(ctx, Some(Field::Search)),
      "game_list.jump" => {
        self.focus(ctx, Some(Field::Jump));
        self
          .jump
          .handle_text_event(&FunnelTextInputEvent::Edit(EditCommand::SelectAll));
      }
      "game_list.focus_up" => self.select(self.selected.saturating_sub(1)),
      "game_list.focus_down" => self.select(self.selected.saturating_add(1)),
      "game_list.flip_forward" => self.flip(false),
      "game_list.flip_backward" => self.flip(true),
      "game_list.scroll_up" => {
        self.scroll.scroll_by(0, -3);
      }
      "game_list.scroll_down" => {
        self.scroll.scroll_by(0, 3);
      }
      "game_list.order" => {
        self.descending = !self.descending;
        self.filter();
      }
      "game_list.sort" => {
        self.sort = match self.sort {
          Sort::Title => Sort::Author,
          Sort::Author => Sort::Source,
          Sort::Source => Sort::Title,
        };
        self.filter();
      }
      _ => return,
    }
    ctx.request_render();
  }
  fn launch(&self, ctx: &mut HostContext<'_>) {
    let Some(game) = self.current() else { return };
    let package_id = game.entry.id.clone();
    let env = ctx.env();
    if let Some(id) = env.storage.continue_package_id() {
      let name = env
        .package
        .entry_by_id(&id)
        .map(|entry| {
          RichTextService::new().visible_text(
            &entry.game_name,
            TextMode::Auto,
            Some(&game_params(&entry)),
          )
        })
        .unwrap_or(id.mod_id);
      let mut params = RichTextParams::default();
      params.values.insert("continue_game".into(), name);
      ctx.emit_command(HostCommand::PushRoute(HostRoute::Confirm(ConfirmSpec {
        namespace: "cover_continue",
        title_key: "cover_continue.title",
        description_key: "cover_continue.tip",
        description_params: Some(params),
        path_line: None,
        confirm_key: "cover_continue.start",
        cancel_key: "cover_continue.back",
        cooldown_secs: 0,
        action: ConfirmAction::CoverContinue { package_id },
      })));
    } else {
      // TODO(biz-game-launch): delegate package startup to the host when gameplay is mounted.
      ctx.emit_command(HostCommand::LaunchGame {
        package_id,
        override_continue: false,
      });
    }
  }
  /// Resolve localized metadata before borrowing the host's rendering services.
  ///
  /// # Arguments
  ///
  /// * `env` - Current package and terminal snapshots.
  /// * `size` - Physical size including visible chrome.
  /// * `warnings` - Whether to include compatibility warnings.
  fn detail(&self, env: &HostEnv, size: Size, warnings: bool) -> Vec<DrawTextParams> {
    let Some(game) = self.current() else {
      return vec![line(label(env, "game_list.no.info"))];
    };
    let entry = &game.entry;
    let params = game_params(entry);
    let mut name = line(&entry.game_name);
    name.fg = Some(CYAN);
    name.params = Some(params.clone());
    let mut rows = vec![name];
    for (key, value) in [
      ("game_list.info.author", &entry.author),
      ("game_list.info.version", &entry.version),
      ("game_list.info.pack_title", &entry.title),
    ] {
      let mut draw = line(format!(
        "f%{}",
        join_rich_fragments([label(env, key).as_str(), "{value:field}"], " ")
      ));
      let mut field = RichTextParams::default();
      field.values.insert(
        "field".into(),
        RichTextService::new().visible_text(value, TextMode::Auto, Some(&params)),
      );
      draw.params = Some(field);
      rows.push(draw);
    }
    if warnings {
      let width = entry.min_width;
      let height = entry
        .min_height
        .saturating_add(2 * u32::from(env.top_toolbar_visible));
      for (show, key) in [
        (
          entry.mouse_required && !env.terminal_capabilities.mouse,
          "game_list.info.mouse.error",
        ),
        (
          entry.truecolor_required && !env.terminal_capabilities.truecolor,
          "game_list.info.true_color.error",
        ),
        (
          !entry.supported_languages.is_empty()
            && !entry
              .supported_languages
              .iter()
              .any(|s| s == env.i18n.current_language_code()),
          "game_list.info.language.error",
        ),
        (
          u32::from(size.width) < width || u32::from(size.height) < height,
          "game_list.info.size.error",
        ),
      ] {
        if show {
          let mut warning = line(label(env, key));
          warning.fg = Some(WARNING);
          if key == "game_list.info.size.error" {
            let mut values = RichTextParams::default();
            values.values.insert("w".into(), width.to_string());
            values.values.insert("h".into(), height.to_string());
            warning.params = Some(values);
          }
          rows.push(warning);
        }
      }
    }
    if entry.score_enabled {
      let mut score = line(entry.best_string.clone().unwrap_or_else(|| {
        if entry.score_empty_text.is_empty() {
          label(env, "game_list.info.high_score.no")
        } else {
          entry.score_empty_text.clone()
        }
      }));
      let mut score_params = params.clone();
      score_params.values.clone_from(&entry.best_values);
      score.params = Some(score_params);
      score.fg = Some(TextColor::Terminal(TerminalColor::BrightGreen));
      rows.push(score);
    }
    rows.push(line(label(env, "game_list.info.description")));
    let mut description = line(if entry.game_detail.is_empty() {
      &entry.description
    } else {
      &entry.game_detail
    });
    description.params = Some(params);
    rows.push(description);
    rows
  }
  /// Draw the list and return the focused editor's local cursor.
  ///
  /// # Arguments
  ///
  /// * `render` - Current frame and drawing services.
  /// * `layer` - Main page layer.
  /// * `bounds` - Interior of the list border.
  /// * `labels` - Translated controls.
  /// * `source` - Which package origins should be shown.
  fn render_list(
    &mut self,
    render: &mut UiRenderContext<'_>,
    layer: LayerId,
    bounds: Rect,
    labels: &Labels,
    source: DisplaySourceMode,
  ) -> Option<(u16, u16)> {
    let rtl = render.text_direction == TextDirection::Rtl;
    let row = Rect {
      height: 1,
      ..bounds
    };
    let search = self.search.render(&mut self.host, render, layer, row);
    if self.search.text().is_empty() && !self.search.is_focused() {
      let mut placeholder = line(&labels.placeholder);
      placeholder.fg = Some(TextColor::Terminal(TerminalColor::BrightBlack));
      draw_row(render, layer, row, placeholder);
    }
    let mut sort_row = Rect {
      y: row.y + 1,
      ..row
    };
    for (id, text, width) in [
      (self.order_area, &labels.order, bounds.width / 3),
      (
        self.sort_area,
        &labels.sort,
        bounds.width - bounds.width / 3,
      ),
    ] {
      let rect = Rect {
        x: if rtl {
          sort_row.x + sort_row.width - width
        } else {
          sort_row.x
        },
        width,
        ..sort_row
      };
      self
        .host
        .hit_areas_mut()
        .register_rect(id, layer, rect, render.layers);
      let mut draw = line(text);
      draw.fg = Some(CYAN);
      draw_row(render, layer, rect, draw);
      if !rtl {
        sort_row.x += width;
      }
      sort_row.width -= width;
    }
    self.pages.set_page_size(usize::from(bounds.height - 3));
    self.pages.jump_to_item(self.selected);
    if self.visible.is_empty() {
      draw_row(
        render,
        layer,
        Rect {
          y: row.y + 2,
          ..row
        },
        line(&labels.empty),
      );
    }
    for (offset, i) in self.pages.current_range().enumerate() {
      let game = &self.games[self.visible[i]];
      let entry = &game.entry;
      let cell = Rect {
        y: row.y + 2 + offset as u16,
        ..row
      };
      self
        .host
        .hit_areas_mut()
        .register_rect(game.area, layer, cell, render.layers);
      let tag = match (source, entry.source) {
        (DisplaySourceMode::Official | DisplaySourceMode::All, PackageSource::Official) => {
          Some(&labels.official)
        }
        (DisplaySourceMode::Mod | DisplaySourceMode::All, PackageSource::Mod) => Some(&labels.mods),
        _ => None,
      };
      let mut draw = line(if tag.is_some() {
        "f%[{value:source}] {value:name}"
      } else {
        "f%{value:name}"
      });
      let mut params = RichTextParams::default();
      params.values.insert("name".into(), game.name.clone());
      if let Some(tag) = tag {
        params.values.insert("source".into(), tag.clone());
      }
      draw.params = Some(params);
      if self.selected == i {
        draw.fg = Some(CYAN);
        draw.reverse = true;
      }
      draw_row(render, layer, cell, draw);
    }
    let y = bounds.y + bounds.height - 1;
    let width = bounds.width.min(JUMP_WIDTH);
    let space = bounds.width - width;
    self.bar.render(
      &mut self.host,
      render,
      layer,
      Rect {
        x: bounds.x + if rtl { width } else { 0 },
        y,
        width: space,
        height: 1,
      },
      &self.pages,
    );
    let jump = self.jump.render(
      &mut self.host,
      render,
      layer,
      Rect {
        x: bounds.x + if rtl { 0 } else { space },
        y,
        width,
        height: 1,
      },
    );
    search.or(jump)
  }
  /// Measure and draw the same text runs in the child slice's content coordinates.
  ///
  /// # Arguments
  ///
  /// * `render` - Current frame and drawing services.
  /// * `layer` - Parent page layer.
  /// * `bounds` - Clipped detail viewport including scrollbar space.
  /// * `rows` - Rich content with all package substitutions attached.
  fn render_detail(
    &mut self,
    render: &mut UiRenderContext<'_>,
    layer: LayerId,
    bounds: Rect,
    mut rows: Vec<DrawTextParams>,
  ) {
    let mut width = bounds.width;
    let mut height;
    loop {
      height = 0u16;
      for draw in &mut rows {
        draw.max_width = Some(width);
        draw.text_direction = render.text_direction;
        draw.wrap_mode = TextWrapMode::Auto;
        draw.y = height;
        let size = measure_draw_text_size(draw);
        draw.x = if render.text_direction == TextDirection::Rtl {
          width.saturating_sub(size.width)
        } else {
          0
        };
        height = height.saturating_add(size.height.max(1));
      }
      if height <= bounds.height || width < bounds.width {
        break;
      }
      width -= 1;
    }
    let frame = self.scroll.begin_frame(
      &mut self.host,
      render,
      layer,
      bounds,
      Size { width, height },
      1,
    );
    for draw in rows {
      render
        .render
        .draw_text(render.layers, frame.content_layer, &draw);
    }
  }
}

fn game_params(entry: &PackageListEntry) -> RichTextParams {
  RichTextParams::from_key_action_maps(&entry.key_actions, &entry.key_default_actions)
}
fn label(env: &HostEnv, key: &str) -> String {
  t(env, "game_list", key)
}
fn line(text: impl Into<String>) -> DrawTextParams {
  DrawTextParams {
    text_mode: TextMode::Auto,
    ..DrawTextParams::new(0, 0, text.into())
  }
}
struct Labels {
  page: PageScaffoldSpec,
  list: String,
  info: String,
  order: String,
  sort: String,
  official: String,
  mods: String,
  empty: String,
  placeholder: String,
}
impl Labels {
  fn new(env: &HostEnv, unit: &GameListUnit) -> Self {
    let hints: &[&str] = match unit.field() {
      Some(Field::Search) => &["game_list.action.search.back"],
      Some(Field::Jump) => &[
        "game_list.action.jump.confirm",
        "game_list.action.jump.back",
      ],
      None => &[
        "game_list.action.select",
        "game_list.action.confirm",
        "game_list.action.flip",
        "game_list.action.scroll",
        "game_list.action.list.search",
        "game_list.action.list.jump",
        "game_list.action.list.order",
        "game_list.action.list.sort",
        "game_list.action.list.back",
      ],
    };
    let page = PageScaffoldSpec::new("")
      .with_footer_hints(hints.iter().map(|key| label(env, key)).collect())
      .with_footer_params(Some(unit.keys.clone()))
      .with_right_click_back(false);
    let source = |key| RichTextService::new().visible_text(&label(env, key), TextMode::Auto, None);
    Self {
      page,
      list: label(env, "game_list.list"),
      info: label(env, "game_list.info"),
      order: label(
        env,
        if unit.descending {
          "game_list.list.order.descending"
        } else {
          "game_list.list.order.ascending"
        },
      ),
      sort: label(
        env,
        match unit.sort {
          Sort::Title => "game_list.list.sort.title",
          Sort::Author => "game_list.list.sort.author",
          Sort::Source => "game_list.list.sort.source",
        },
      ),
      official: source("game_list.list.source.official"),
      mods: source("game_list.list.source.mod"),
      empty: label(env, "game_list.no.pack"),
      placeholder: label(env, "game_list.list.search.placeholder"),
    }
  }
}

// Below forty columns both panes shrink together instead of underflowing a minimum.
fn panes(body: Rect, direction: TextDirection) -> (Rect, Rect) {
  let width = if body.width < 40 {
    body.width / 2
  } else {
    (body.width / 3).max(20)
  };
  let remaining = body.width - width;
  let rtl = direction == TextDirection::Rtl;
  (
    Rect {
      x: body.x + if rtl { remaining } else { 0 },
      width,
      ..body
    },
    Rect {
      x: body.x + if rtl { 0 } else { width },
      width: remaining,
      ..body
    },
  )
}
/// Draw a column heading on its border and return the inset content bounds.
///
/// # Arguments
///
/// * `render` - Drawing context.
/// * `layer` - Main page layer.
/// * `rect` - Outer column bounds, at least six by six.
/// * `heading` - Localized column name.
fn panel(render: &mut UiRenderContext<'_>, layer: LayerId, rect: Rect, heading: &str) -> Rect {
  render.render.draw_border_rect(
    render.layers,
    layer,
    rect.x,
    rect.y,
    rect.width,
    rect.height,
    &BorderStyle::Double,
    None,
    None,
    None,
    None,
  );
  let inside = Rect {
    x: rect.x + 1,
    y: rect.y + 1,
    width: rect.width - 2,
    height: rect.height - 2,
  };
  let mut draw = line(heading);
  draw.fg = Some(CYAN);
  let width = measure_draw_text_width(&draw).min(inside.width);
  draw_row(
    render,
    layer,
    Rect {
      x: inside.x + (inside.width - width) / 2,
      y: rect.y,
      width,
      height: 1,
    },
    draw,
  );
  inside
}
/// Truncate one row at a column boundary and align it at the logical start.
///
/// # Arguments
///
/// * `render` - Drawing context.
/// * `layer` - Main page layer.
/// * `row` - Single-row bounds.
/// * `draw` - Localized text and optional substitutions.
fn draw_row(render: &mut UiRenderContext<'_>, layer: LayerId, row: Rect, mut draw: DrawTextParams) {
  if row.width == 0 {
    return;
  }
  draw.x = row.x;
  draw.y = row.y;
  draw.max_width = Some(row.width);
  draw.max_height = Some(1);
  draw.wrap_mode = TextWrapMode::None;
  draw.overflow_marker = Some("…".into());
  draw.text_direction = render.text_direction;
  if render.text_direction == TextDirection::Rtl {
    draw.x += row.width.saturating_sub(measure_draw_text_width(&draw));
  }
  render.render.draw_text(render.layers, layer, &draw);
}

#[cfg(test)]
mod tests {
  use super::super::confirm::test_support::Scene;
  use super::*;
  use crate::host_engine::{
    app::host::tests::input,
    services::{
      BestGameSave, FunnelInputEvent, Key, PackageType, PointerEvent, ui::ScrollDirection,
    },
  };
  use std::fs;

  fn install(s: &Scene, source: PackageSource, name: &str) -> PackageId {
    let code = name.to_lowercase();
    let id = PackageId::new(source, PackageType::Game, &code).unwrap();
    let dir = s
      .root
      .join(if source == PackageSource::Official {
        "scripts/game"
      } else {
        "data/mod/game"
      })
      .join(&code);
    fs::create_dir_all(dir.join("scripts")).unwrap();
    let metadata = serde_json::json!({"mod_id":code,"manifest_version":[1],"type":"game","version":"1.0","version_code":1,"api_version":"1.0"});
    fs::write(dir.join("package.json"), metadata.to_string()).unwrap();
    fs::write(dir.join("display.json"),serde_json::json!({"title":format!("Pack {name}"),"author":if name=="Alpha"{"Zed"}else{"Ana"},"description":"Description"}).to_string()).unwrap();
    let game = serde_json::json!({"name":name,"detail":"f%Jump {key:jump}\n".repeat(50),"command":code,"entry":"main","save_game":true,"language":["zh_cn"],"mouse":true,"truecolor":true,"min_width":100,"min_height":40,"best_score":{"enable":true,"empty_text":"No points"}});
    fs::write(dir.join("game.json"), game.to_string()).unwrap();
    fs::write(
      dir.join("actions.json"),
      r#"{"jump":{"description":"Jump","keys":[["space"]]}}"#,
    )
    .unwrap();
    fs::write(dir.join("scripts/main.lua"), "return {}").unwrap();
    id
  }
  fn games() -> Scene {
    let mut s = Scene::new();
    let alpha = install(&s, PackageSource::Official, "Alpha");
    let beta = install(&s, PackageSource::Mod, "Beta");
    let env = &mut s.services.env;
    env
      .storage
      .set_game_package_enabled(&beta, true, &mut env.log)
      .unwrap();
    env
      .package
      .scan_all(&s.root, &mut env.log, "en_us", "missing: {key}");
    let score = BestGameSave::try_from(
      serde_json::json!({"best_string":"f%Best: {value:points}","value":{"points":"42"}}),
    )
    .unwrap();
    env
      .storage
      .write_best_game_save(&alpha, score, &mut env.log)
      .unwrap();
    env.terminal_capabilities.mouse = false;
    env.terminal_capabilities.truecolor = false;
    env.top_toolbar_visible = true;
    s.mount(GameListUnit::spec, GameListUnit::new());
    s
  }
  fn info(s: &Scene) -> (String, u16, Rect) {
    let layer = s
      .services
      .layers
      .ordered_layers()
      .into_iter()
      .find(|l| l.spec.parent == Some(s.primary()))
      .unwrap();
    let text = layer
      .buffer
      .cells_slice()
      .iter()
      .map(|c| c.text.as_str())
      .collect();
    (text, layer.spec.scroll_y, layer.spec.rect)
  }
  fn edit(s: &mut Scene, command: EditCommand) -> Vec<HostCommand> {
    input(
      &mut s.services,
      FunnelInputEvent::Text(FunnelTextInputEvent::Edit(command)),
    );
    s.tick(20)
      .commands
      .into_iter()
      .map(|(_, cmd)| cmd)
      .collect()
  }
  #[test]
  fn search_clipboard_sort_and_refresh_preserve_package_identity() {
    let mut s = games();
    let text = s.text();
    assert!(
      text.contains("[Official] Alpha") && text.contains("[Mod] Beta"),
      "{text}"
    );
    assert!(!text.contains("{key:"));
    let focus = s.key(Key::C);
    assert!(focus.text_input_active && !focus.ime_locked && focus.suppress_text_in_frame);
    assert!(matches!(
      edit(&mut s, EditCommand::Paste).as_slice(),
      [HostCommand::RequestClipboardPaste]
    ));
    s.send(HostEvent::ClipboardPasted("beTA".into()));
    assert!(!s.text().contains("Alpha") && s.text().contains("[Mod] Beta"));
    edit(&mut s, EditCommand::SelectAll);
    assert!(
      matches!(edit(&mut s,EditCommand::Cut).as_slice(),[HostCommand::CopyToClipboard{text,..}] if text=="beTA")
    );
    assert!(!s.key(Key::Enter).text_input_active);
    s.key(Key::Down);
    s.key(Key::Z);
    assert!(s.locate("[Mod]").1 < s.locate("[Official]").1);
    s.key(Key::X);
    assert!(s.text().contains("Author"));
    s.send(HostEvent::DomainChanged(DomainMask::PACKAGES));
    assert!(
      matches!(s.key(Key::Enter).commands.as_slice(),[(_,HostCommand::LaunchGame{package_id,override_continue:false})] if package_id.mod_id=="beta")
    );
    let env = &mut s.services.env;
    env
      .storage
      .set_game_package_enabled(
        &PackageId::new(PackageSource::Mod, PackageType::Game, "beta").unwrap(),
        false,
        &mut env.log,
      )
      .unwrap();
    s.send(HostEvent::DomainChanged(DomainMask::PACKAGE_STATE));
    assert!(!s.text().contains("Beta"));
    let point = s.locate("Search");
    s.click(point);
    assert!(s.tick(20).text_input_active);
    assert!(s.key(Key::Esc).commands.is_empty());
    assert!(matches!(
      s.key(Key::Esc).commands.as_slice(),
      [(_, HostCommand::PopRoute)]
    ));
    s.tiny();
  }
  #[test]
  fn detail_resolves_scores_controls_four_warnings_and_scrolls_independently() {
    let mut s = games();
    let (text, y, bounds) = info(&s);
    assert_eq!(y, 0);
    for hint in [
      "Alpha",
      "Author: Zed",
      "Title: Pack Alpha",
      "mouse support",
      "truecolor support",
      "selected language",
      "100x42",
      "Best: 42",
      "Jump",
    ] {
      assert!(text.contains(hint), "{hint}: {text}");
    }
    assert!(!text.contains("{key:") && !text.contains("{value:"));
    s.key(Key::S);
    assert_eq!(info(&s).1, 3);
    input(
      &mut s.services,
      FunnelInputEvent::Pointer(PointerEvent {
        kind: MouseEventKind::Scroll,
        position: Some((bounds.x + 1, bounds.y + 1)),
        scroll: Some(ScrollDirection::Down),
        button: None,
        modifiers: Default::default(),
      }),
    );
    s.tick(20);
    assert_eq!(info(&s).1, 6);
    s.key(Key::W);
    assert_eq!(info(&s).1, 3);
    let env = &mut s.services.env;
    env.top_toolbar_visible = false;
    s.send(HostEvent::DomainChanged(DomainMask::DISPLAY));
    assert!(!info(&s).0.contains("100x42"));
    let env = &mut s.services.env;
    let mut settings = env.effective_display_settings();
    settings.game_list_warnings = false;
    settings.game_list_source = DisplaySourceMode::No;
    env.session_display_override = Some(settings);
    s.send(HostEvent::DomainChanged(DomainMask::DISPLAY));
    assert!(!info(&s).0.contains("may require"));
    assert!(!s.text().contains("[Official]"));
  }
  #[test]
  fn clicking_a_game_requires_confirmation_before_replacing_a_continue_save() {
    let mut s = games();
    let env = &mut s.services.env;
    let id = PackageId::new(PackageSource::Official, PackageType::Game, "alpha").unwrap();
    env
      .storage
      .write_continue_game_save(&id, serde_json::json!({"level":3}), &mut env.log)
      .unwrap();
    s.send(HostEvent::DomainChanged(DomainMask::SAVES));
    let beta = s.locate("Beta");
    let commands = s.click(beta).commands;
    let [(_, HostCommand::PushRoute(HostRoute::Confirm(spec)))] = commands.as_slice() else {
      panic!("expected a cover confirmation")
    };
    assert_eq!(spec.namespace, "cover_continue");
    assert_eq!(spec.cooldown_secs, 0);
    assert_eq!(
      spec.description_params.as_ref().unwrap().values["continue_game"],
      "Alpha"
    );
    assert!(
      matches!(&spec.action,ConfirmAction::CoverContinue{package_id} if package_id.mod_id=="beta")
    );
    assert_eq!(s.services.env.storage.continue_package_id(), Some(id));
  }
  #[test]
  fn page_jump_cancel_and_focus_loss_do_not_escape_the_picker() {
    let mut s = Scene::new();
    for i in 0..14 {
      install(&s, PackageSource::Official, &format!("Game{i:02}"));
    }
    let env = &mut s.services.env;
    env
      .package
      .scan_all(&s.root, &mut env.log, "en_us", "missing: {key}");
    s.services.layout.resize_physical(95, 14);
    s.mount(GameListUnit::spec, GameListUnit::new());
    assert!(s.text().contains("Game00"));
    s.key(Key::J);
    s.send(HostEvent::ClipboardPasted("2".into()));
    s.key(Key::Enter);
    assert!(!s.text().contains("Game00"));
    s.key(Key::J);
    s.send(HostEvent::ClipboardPasted("1".into()));
    assert!(s.key(Key::Esc).commands.is_empty());
    assert!(!s.text().contains("Game00"));
    s.key(Key::Q);
    assert!(s.text().contains("Game00"));
    s.key(Key::C);
    input(
      &mut s.services,
      FunnelInputEvent::Window(WindowEvent::FocusChanged { focused: false }),
    );
    assert!(!s.tick(20).text_input_active);
    let bounds = Rect {
      x: 2,
      y: 1,
      width: 90,
      height: 20,
    };
    let (list, detail) = panes(bounds, TextDirection::Rtl);
    assert_eq!((list.width, detail.width), (30, 60));
    assert!(list.x > detail.x);
  }
}
