//! Two-tab mod manager for mod games and screensaver packages.

use std::collections::HashMap;

use super::page::{host_render_context, register_action_map, t};
use crate::host_engine::app::host::{
  DomainMask, HostCommand, HostContext, HostEnv, HostEvent, on_demand,
};
use crate::host_engine::core::{HostFaultDomain, with_fault_domain};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, OcclusionScope, RenderSurface, UnitEvent, UnitSpec,
};
use crate::host_engine::services::ui::{
  ActionButton, ActionButtonStyle, ButtonRow, ButtonRowEvent, EditCommand, HitAreaEvent, HitAreaId,
  HitAreaOptions, PageScaffold, PageScaffoldSpec, PageWindow, PaginationBar, PaginationBarEvent,
  PaginationBarStyle, ScrollView, ScrollViewOptions, ScrollViewStyle, ScrollbarPolicy,
  ScrollbarVisibility, TabBar, TabBarEvent, TabBarItem, TabBarStyle, TextInput, TextInputAction,
  TextInputEvent, TextInputOptions, TextInputOutcome, TextInputStyle, TextWrapMode, UiHost,
};
use crate::host_engine::services::{
  ActionMapEntry, BorderStyle, DrawTextParams, EventEnvelope, EventSeq, KeyState, LayerBand,
  LayerId, MouseButton, MouseEventKind, PackageId, PackageListEntry, Rect, RichTextParams,
  RichTextService, Size, TerminalColor, TextColor, TextDirection, TextMode, ViewportId,
  WindowEvent, measure_draw_text_size, measure_text_width, next_event_seq,
};

const DETAILED_CARD_HEIGHT: u16 = 4;
const BANNER_HEIGHT: u16 = 14;
const BANNER_WIDTH: u16 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModsTab {
  Game,
  Screensaver,
}

impl ModsTab {
  fn index(self) -> usize {
    match self {
      Self::Game => 0,
      Self::Screensaver => 1,
    }
  }

  fn from_index(index: usize) -> Self {
    if index == 1 {
      Self::Screensaver
    } else {
      Self::Game
    }
  }

  fn other(self) -> Self {
    match self {
      Self::Game => Self::Screensaver,
      Self::Screensaver => Self::Game,
    }
  }

  fn namespace(self) -> &'static str {
    match self {
      Self::Game => "game_pack",
      Self::Screensaver => "screensaver_pack",
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModsSort {
  Title,
  Author,
  Status,
  Debug,
}

impl ModsSort {
  fn next(self) -> Self {
    match self {
      Self::Title => Self::Author,
      Self::Author => Self::Status,
      Self::Status => Self::Debug,
      Self::Debug => Self::Title,
    }
  }

  fn suffix(self) -> &'static str {
    match self {
      Self::Title => "title",
      Self::Author => "author",
      Self::Status => "status",
      Self::Debug => "debug",
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModsView {
  Detailed,
  Simple,
}

impl ModsView {
  fn toggle(self) -> Self {
    match self {
      Self::Detailed => Self::Simple,
      Self::Simple => Self::Detailed,
    }
  }

  fn card_height(self) -> u16 {
    match self {
      Self::Detailed => DETAILED_CARD_HEIGHT,
      Self::Simple => 1,
    }
  }
}

#[derive(Clone, Default)]
struct ModsLayout {
  search: Rect,
  jump: Rect,
  visible_indices: Vec<usize>,
}

#[derive(Clone)]
struct ModsStrings {
  title: String,
  footer_hints: Vec<String>,
  footer_params: RichTextParams,
  empty: String,
  sort_bar: String,
  list_author: String,
  list_version: String,
  list_status: String,
  list_debug: String,
  list_status_on: String,
  list_status_off: String,
  info_base: String,
  info_pack_name: String,
  info_author: String,
  info_version: String,
  info_config: String,
  info_status: String,
  info_debug: String,
  info_truecolor: String,
  info_mouse: String,
  info_language: String,
  info_status_on: String,
  info_status_off: String,
  info_debug_on: String,
  info_debug_off: String,
  info_truecolor_off: String,
  info_truecolor_on_support: String,
  info_truecolor_on_unsupport: String,
  info_mouse_off: String,
  info_mouse_on_support: String,
  info_mouse_on_unsupport: String,
  info_language_support: String,
  info_language_not_support: String,
  info_description: String,
  mouse_supported: bool,
  truecolor_supported: bool,
  language_code: String,
}

/// Mods management page with tabbed game and screensaver package lists.
pub(crate) struct ModsUnit {
  host: UiHost,
  scaffold: PageScaffold,
  tabs: TabBar,
  search: TextInput,
  jump: TextInput,
  pagination: PaginationBar,
  buttons: ButtonRow,
  details_scroll: ScrollView,
  tab: ModsTab,
  view: ModsView,
  sort: ModsSort,
  ascending: bool,
  entries: Vec<PackageListEntry>,
  state_overrides: HashMap<PackageId, (bool, bool)>,
  page: usize,
  per_page: usize,
  selected_id: Option<PackageId>,
  list_areas: Vec<HitAreaId>,
  last_layout: Option<ModsLayout>,
  content_dirty: bool,
}

impl ModsUnit {
  /// Create the mods unit.
  pub(crate) fn new() -> Self {
    let mut host = UiHost::new();
    let scaffold = PageScaffold::new(&mut host);
    let tabs = TabBar::new(&mut host, Vec::new(), TabBarStyle::default());
    let search = TextInput::new(
      &mut host,
      TextInputOptions {
        max_chars: Some(64),
        ..TextInputOptions::default()
      },
      TextInputStyle::default(),
    );
    let jump = TextInput::new(
      &mut host,
      TextInputOptions {
        max_chars: Some(4),
        placeholder: "1".into(),
        ..TextInputOptions::default()
      },
      TextInputStyle::default(),
    );
    let pagination = PaginationBar::new(&mut host, PaginationBarStyle::default());
    let buttons = ButtonRow::new(&mut host, Vec::new(), ActionButtonStyle::default());
    let details_scroll = ScrollView::new(
      &mut host,
      ScrollViewOptions {
        wheel_step: 3,
        horizontal_wheel_step: 4,
        scrollbar: ScrollbarPolicy {
          vertical: ScrollbarVisibility::Auto,
          horizontal: ScrollbarVisibility::Never,
        },
        opaque: false,
        background: None,
      },
      ScrollViewStyle::default(),
    );
    Self {
      host,
      scaffold,
      tabs,
      search,
      jump,
      pagination,
      buttons,
      details_scroll,
      tab: ModsTab::Game,
      view: ModsView::Detailed,
      sort: ModsSort::Title,
      ascending: true,
      entries: Vec::new(),
      state_overrides: HashMap::new(),
      page: 0,
      per_page: 8,
      selected_id: None,
      list_areas: Vec::new(),
      last_layout: None,
      content_dirty: true,
    }
  }

  /// Configure the main-slot route.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("mods", region, LayerBand::Session, 100)
      .with_occlusion_scope(OcclusionScope::Region(region))
      .with_timing(on_demand())
      .with_ime_lock(true)
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for ModsUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    let placeholder = t(ctx.env(), "game_pack", "game_pack.list.search.placeholder");
    let replacement = TextInput::new(
      &mut self.host,
      TextInputOptions {
        max_chars: Some(64),
        placeholder,
        ..TextInputOptions::default()
      },
      TextInputStyle::default(),
    );
    let mut old = std::mem::replace(&mut self.search, replacement);
    old.dispose(&mut self.host);
    register_action_map(ctx, &Self::action_map());
    self.sync_static_labels(ctx.env());
    self.reload_entries(ctx.env_mut());
    if self.can_focus() {
      let _ = self.buttons.focus_index(0);
    }
    self.content_dirty = false;
    ctx.request_render();
  }

  fn handle_event(
    &mut self,
    ctx: &mut HostContext<'_>,
    event: &EventEnvelope<UnitEvent<HostEvent>>,
  ) {
    match &event.payload {
      UnitEvent::Action(action) if action.state == KeyState::Pressed => {
        if self.search.is_focused() || self.jump.is_focused() {
          match action.action.as_str() {
            "mods.switch_tab" => {
              self.switch_tab(ctx, self.tab.other());
            }
            "mods.back" => {
              self.blur_inputs();
              ctx.request_render();
            }
            _ => {}
          }
          ctx.set_text_input_focus(self.search.is_focused() || self.jump.is_focused());
          return;
        }
        match action.action.as_str() {
          "mods.focus_up" => {
            self.move_selection(-1);
            ctx.request_render();
          }
          "mods.focus_down" => {
            self.move_selection(1);
            ctx.request_render();
          }
          "mods.confirm" => {
            if let Some(index) = self.buttons.activate_selected() {
              self.activate_button(ctx, index);
            }
          }
          "mods.back" => self.handle_back(ctx),
          "mods.switch_tab" => {
            self.switch_tab(ctx, self.tab.other());
          }
          "mods.search" if !action.modifiers.ctrl => self.focus_search(ctx),
          "mods.order" => {
            self.ascending = !self.ascending;
            let preserved = self.selected_id.clone();
            self.selected_id = preserved;
            self.ensure_render_state();
            ctx.request_render();
          }
          "mods.sort" => {
            self.sort = self.sort.next();
            self.ensure_render_state();
            ctx.request_render();
          }
          "mods.toggle_view" => {
            self.view = self.view.toggle();
            self.ensure_render_state();
            ctx.request_render();
          }
          "mods.jump" => self.focus_jump(ctx),
          "mods.scroll_up" => self.scrolled_details(ctx, -3),
          "mods.scroll_down" => self.scrolled_details(ctx, 3),
          "mods.debug" => self.toggle_debug(ctx),
          "mods.focus_left" => {
            if self.buttons.focus_prev().is_some() {
              ctx.request_render();
            }
          }
          "mods.focus_right" => {
            if self.buttons.focus_next().is_some() {
              ctx.request_render();
            }
          }
          _ => {}
        }
      }
      UnitEvent::Text(text_event) => {
        if self.search.is_focused() {
          let outcome = self.search.handle_text_event(text_event);
          self.handle_search_outcome(ctx, outcome);
        } else if self.jump.is_focused() {
          let outcome = self.jump.handle_text_event(text_event);
          self.handle_jump_outcome(ctx, outcome);
        }
      }
      UnitEvent::Custom(HostEvent::ClipboardPasted(text)) => {
        if self.search.is_focused() {
          let outcome = self.search.paste(text);
          self.handle_search_outcome(ctx, outcome);
        } else if self.jump.is_focused() {
          let outcome = self.jump.paste(text);
          self.handle_jump_outcome(ctx, outcome);
        }
      }
      UnitEvent::Pointer(pointer) => {
        let envelope = EventEnvelope::new(event.sequence, event.frame, pointer.event);
        let hits = self.host.handle_pointer(&envelope);
        let mut redraw = false;

        if pointer.event.kind == MouseEventKind::Press
          && pointer.event.button == Some(MouseButton::Left)
          && let Some(local) = pointer.local
          && let Some(layout) = &self.last_layout
        {
          let in_search = rect_contains(layout.search, local);
          let in_jump = rect_contains(layout.jump, local);
          if !in_search && !in_jump && (self.search.is_focused() || self.jump.is_focused()) {
            self.blur_inputs();
            redraw = true;
          } else if in_search {
            self.blur_jump();
          } else if in_jump {
            self.blur_search();
          }
        }

        if !self.scaffold.handle_hit_events(&hits).is_empty() {
          self.handle_back(ctx);
        }
        for tab_event in self.tabs.handle_hit_events(&hits) {
          match tab_event {
            TabBarEvent::Selected(index) => {
              self.switch_tab(ctx, ModsTab::from_index(index));
              redraw = true;
            }
            TabBarEvent::Hovered(_) => redraw = true,
          }
        }
        let search_outcome = self.search.handle_hit_events(&hits);
        if !search_outcome.actions.is_empty() || search_outcome.redraw {
          self.handle_search_outcome(ctx, search_outcome);
        }
        let jump_outcome = self.jump.handle_hit_events(&hits);
        if !jump_outcome.actions.is_empty() || jump_outcome.redraw {
          self.handle_jump_outcome(ctx, jump_outcome);
        }
        for page_event in self.pagination.handle_hit_events(&hits) {
          match page_event {
            PaginationBarEvent::PrevPage => {
              self.set_page(self.page.saturating_sub(1));
              redraw = true;
            }
            PaginationBarEvent::NextPage => {
              self.set_page(self.page.saturating_add(1));
              redraw = true;
            }
          }
        }
        if !self.details_scroll.handle_hit_events(&hits).is_empty() {
          redraw = true;
        }
        for hit in &hits {
          if let HitAreaEvent::Click {
            id,
            button: MouseButton::Left,
            ..
          } = hit.payload
            && let Some(position) = self.list_areas.iter().position(|area| *area == id)
            && let Some(layout) = &self.last_layout
            && let Some(&entry_index) = layout.visible_indices.get(position)
            && let Some(entry) = self.entries.get(entry_index)
          {
            let selected_id = entry.id.clone();
            self.selected_id = Some(selected_id);
            self.details_scroll.scroll_to(0, 0);
            self.sync_button_state();
            redraw = true;
          }
        }
        for button_event in self.buttons.handle_hit_events(&hits) {
          match button_event {
            ButtonRowEvent::Hovered(_) => redraw = true,
            ButtonRowEvent::Activated(index) => {
              self.activate_button(ctx, index);
              redraw = true;
            }
          }
        }
        if redraw {
          ctx.request_render();
        }
      }
      UnitEvent::Custom(HostEvent::DomainChanged(mask)) => {
        let mut changed = false;
        if mask.contains(DomainMask::I18N) {
          self.sync_static_labels(ctx.env());
          changed = true;
        }
        if mask.contains(DomainMask::PACKAGES) || mask.contains(DomainMask::PACKAGE_STATE) {
          self.reload_entries(ctx.env_mut());
          changed = true;
        }
        if changed || mask.contains(DomainMask::SAVES) || mask.contains(DomainMask::TERMINAL) {
          ctx.request_render();
        }
      }
      UnitEvent::RouteActiveChanged { active: true } | UnitEvent::ViewportChanged { .. } => {
        ctx.request_render();
      }
      UnitEvent::FocusChanged { focused: false }
      | UnitEvent::RouteActiveChanged { active: false }
      | UnitEvent::Window(WindowEvent::FocusChanged { focused: false }) => {
        let releases = self.host.cancel_interactions(event.sequence, event.frame);
        self.details_scroll.handle_hit_events(&releases);
        self.blur_inputs();
        ctx.request_render();
      }
      UnitEvent::OcclusionChanged { current, .. } if current.input_blocked => {
        let releases = self.host.cancel_interactions(event.sequence, event.frame);
        self.details_scroll.handle_hit_events(&releases);
        self.blur_inputs();
        ctx.request_render();
      }
      UnitEvent::Window(_) => ctx.request_render(),
      _ => {}
    }
    ctx.set_text_input_focus(self.search.is_focused() || self.jump.is_focused());
  }

  fn render(
    &mut self,
    ctx: &mut HostContext<'_>,
    surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    if self.content_dirty {
      self.sync_static_labels(ctx.env());
      self.content_dirty = false;
    }
    let viewport = surface.viewport;
    if viewport.width == 0 || viewport.height == 0 {
      return None;
    }
    let strings = self.strings(ctx.env());
    let scaffold_spec = PageScaffoldSpec::new(strings.title.clone())
      .with_footer_hints(strings.footer_hints.clone())
      .with_footer_params(Some(strings.footer_params.clone()))
      .with_body_padding(2, 1);
    let displays = self
      .entries
      .iter()
      .map(|entry| {
        (
          Self::visible_package_text(entry, &entry.title),
          Self::visible_package_text(entry, &entry.author),
          Self::visible_package_text(entry, &entry.version),
        )
      })
      .collect::<Vec<_>>();
    let selected_entry = self.selected_entry().cloned();
    let mut cursor = None;
    with_fault_domain(HostFaultDomain::TerminalRender, || {
      let mut render = host_render_context(ctx, surface);
      let layer = render.ensure_primary_layer(0, true, None);
      render.clear_primary_layer();
      self.host.begin_render();
      let layout = self
        .scaffold
        .render(&mut self.host, &mut render, layer, &scaffold_spec);
      let body = layout.body_rect;
      let rtl = render.text_direction == crate::host_engine::services::TextDirection::Rtl;
      let button_height = u16::from(body.height > 0);
      let tab_height = 2.min(body.height.saturating_sub(button_height));
      let content_height = body
        .height
        .saturating_sub(button_height)
        .saturating_sub(tab_height);
      if body.width > 0 && body.height > 0 {
        let tab_rect = Rect {
          x: body.x,
          y: body.y,
          width: body.width,
          height: tab_height,
        };
        if tab_height > 0 {
          self
            .tabs
            .render(&mut self.host, &mut render, layer, tab_rect);
        }
        let button_rect = Rect {
          x: body.x,
          y: body
            .y
            .saturating_add(body.height)
            .saturating_sub(button_height),
          width: body.width,
          height: button_height,
        };
        if button_height > 0 {
          self
            .buttons
            .render(&mut self.host, &mut render, layer, button_rect, 1);
        }
        let content_rect = Rect {
          x: body.x,
          y: body.y.saturating_add(tab_height),
          width: body.width,
          height: content_height,
        };
        let (left, right) = split_columns(content_rect, rtl);
        let search_height = u16::from(left.height > 0);
        let sort_height = u16::from(left.height > search_height);
        let pagination_height = u16::from(left.height > search_height.saturating_add(sort_height));
        let list_height = left
          .height
          .saturating_sub(search_height)
          .saturating_sub(sort_height)
          .saturating_sub(pagination_height);
        let search_rect = Rect {
          x: left.x,
          y: left.y,
          width: left.width,
          height: search_height,
        };
        let sort_rect = Rect {
          x: left.x,
          y: left.y.saturating_add(search_height),
          width: left.width,
          height: sort_height,
        };
        let list_rect = Rect {
          x: left.x,
          y: sort_rect.y.saturating_add(sort_height),
          width: left.width,
          height: list_height,
        };
        let pagination_rect = Rect {
          x: left.x,
          y: left
            .y
            .saturating_add(left.height)
            .saturating_sub(pagination_height),
          width: left.width,
          height: pagination_height,
        };
        let card_height = self.view.card_height();
        self.per_page = if list_height == 0 {
          0
        } else {
          usize::from((list_height / card_height).max(1))
        };
        self.ensure_render_state();
        let page_indices = self.page_indices();
        if search_height > 0 {
          cursor = self
            .search
            .render(&mut self.host, &mut render, layer, search_rect);
        }
        if sort_height > 0 && !strings.sort_bar.is_empty() {
          let mut draw = DrawTextParams::new(sort_rect.x, sort_rect.y, strings.sort_bar.clone());
          draw.text_mode = TextMode::Plain;
          draw.text_direction = render.text_direction;
          draw.wrap_mode = TextWrapMode::None;
          draw.max_width = Some(sort_rect.width);
          draw.max_height = Some(1);
          render.render.draw_text(render.layers, layer, &draw);
        }
        let list_count = page_indices.len();
        if self.list_areas.len() < list_count {
          while self.list_areas.len() < list_count {
            self
              .list_areas
              .push(self.host.hit_areas_mut().create(HitAreaOptions::default()));
          }
        } else {
          while self.list_areas.len() > list_count {
            if let Some(id) = self.list_areas.pop() {
              self.host.hit_areas_mut().remove(id);
            }
          }
        }
        for (position, &entry_index) in page_indices.iter().enumerate() {
          let y = list_rect
            .y
            .saturating_add((position as u16).saturating_mul(card_height));
          if y >= list_rect.y.saturating_add(list_rect.height) {
            break;
          }
          let entry = &self.entries[entry_index];
          let display = &displays[entry_index];
          let selected = self.selected_id.as_ref() == Some(&entry.id);
          draw_left_entry(
            &mut render,
            layer,
            list_rect,
            y,
            card_height,
            entry,
            display,
            selected,
            &strings,
            self.view,
          );
          if let Some(id) = self.list_areas.get(position) {
            let row_rect = Rect {
              x: list_rect.x,
              y,
              width: list_rect.width,
              height: card_height.min(
                list_rect
                  .y
                  .saturating_add(list_rect.height)
                  .saturating_sub(y),
              ),
            };
            let _ = self
              .host
              .hit_areas_mut()
              .register_rect(*id, layer, row_rect, render.layers);
          }
        }
        if pagination_height > 0 {
          let jump_width = 4u16.min(pagination_rect.width);
          let jump_rect = if rtl {
            Rect {
              x: pagination_rect.x,
              y: pagination_rect.y,
              width: jump_width,
              height: 1,
            }
          } else {
            Rect {
              x: pagination_rect
                .x
                .saturating_add(pagination_rect.width)
                .saturating_sub(jump_width),
              y: pagination_rect.y,
              width: jump_width,
              height: 1,
            }
          };
          let bar_width = pagination_rect.width.saturating_sub(jump_width);
          let bar_rect = if rtl {
            Rect {
              x: pagination_rect.x.saturating_add(jump_width),
              y: pagination_rect.y,
              width: bar_width,
              height: 1,
            }
          } else {
            Rect {
              x: pagination_rect.x,
              y: pagination_rect.y,
              width: bar_width,
              height: 1,
            }
          };
          if bar_width > 0 {
            let pages = PageWindow::new(self.ordered_indices().len(), self.per_page.max(1));
            let mut pages = pages;
            let _ = pages.jump_to_page(self.page);
            self
              .pagination
              .render(&mut self.host, &mut render, layer, bar_rect, &pages);
          }
          if jump_width > 0 {
            let jump_cursor = self
              .jump
              .render(&mut self.host, &mut render, layer, jump_rect);
            if self.jump.is_focused() {
              cursor = jump_cursor;
            }
          }
          self.last_layout = Some(ModsLayout {
            search: search_rect,
            jump: jump_rect,
            visible_indices: page_indices.clone(),
          });
        } else {
          self.last_layout = Some(ModsLayout {
            search: search_rect,
            jump: Rect::default(),
            visible_indices: page_indices.clone(),
          });
        }
        if right.width > 0 && right.height > 0 {
          let content_height = details_height(
            selected_entry.as_ref(),
            right.width,
            self.tab,
            &strings,
            render.text_direction,
          );
          let frame = self.details_scroll.begin_frame(
            &mut self.host,
            &mut render,
            layer,
            right,
            Size {
              width: right.width,
              height: content_height,
            },
            1,
          );
          if let Some(entry) = &selected_entry {
            draw_details(
              &mut render,
              frame.content_layer,
              right.width,
              entry,
              self.tab,
              &strings,
            );
          } else {
            let mut draw = DrawTextParams::new(0, 0, strings.empty.clone());
            draw.text_mode = TextMode::Auto;
            draw.text_direction = render.text_direction;
            draw.wrap_mode = TextWrapMode::Auto;
            draw.max_width = Some(right.width);
            draw.max_height = Some(right.height);
            render
              .render
              .draw_text(render.layers, frame.content_layer, &draw);
          }
        } else {
          self.details_scroll.release_layer(render.layers);
        }
      }
      let _ = self
        .host
        .end_render(EventSeq(next_event_seq()), render.frame_number);
    });
    cursor.map(|(x, y)| CursorAnchor::Local { x, y })
  }

  fn exit(&mut self, _ctx: &mut HostContext<'_>) {
    self.scaffold.dispose(&mut self.host);
    self.tabs.dispose(&mut self.host);
    self.search.dispose(&mut self.host);
    self.jump.dispose(&mut self.host);
    self.pagination.dispose(&mut self.host);
    self.buttons.dispose(&mut self.host);
    self.details_scroll.dispose(&mut self.host);
    // AppShell removes the unit's layer group, including the retained details slice.
    for id in self.list_areas.drain(..) {
      self.host.hit_areas_mut().remove(id);
    }
  }
}

impl ModsUnit {
  fn action_map() -> [ActionMapEntry; 15] {
    [
      ("mods.focus_up", "up", "Select previous package"),
      ("mods.focus_down", "down", "Select next package"),
      ("mods.confirm", "enter", "Activate focused button"),
      ("mods.back", "esc", "Back"),
      ("mods.switch_tab", "tab", "Switch package category"),
      ("mods.search", "c", "Focus search"),
      ("mods.order", "z", "Toggle sort order"),
      ("mods.sort", "x", "Cycle sort field"),
      ("mods.toggle_view", "l", "Toggle list view"),
      ("mods.jump", "j", "Focus page jump input"),
      ("mods.scroll_up", "w", "Scroll details up"),
      ("mods.scroll_down", "s", "Scroll details down"),
      ("mods.debug", "n", "Toggle debug mode"),
      ("mods.focus_left", "left", "Focus previous button"),
      ("mods.focus_right", "right", "Focus next button"),
    ]
    .map(|(action, key, description)| ActionMapEntry {
      action: action.into(),
      description: description.into(),
      keys: vec![vec![key.into()]],
      priority: 0,
    })
  }

  fn package_params(entry: &PackageListEntry) -> RichTextParams {
    RichTextParams::from_key_action_maps(&entry.key_actions, &entry.key_default_actions)
  }

  fn visible_package_text(entry: &PackageListEntry, text: &str) -> String {
    RichTextService::new().visible_text(text, TextMode::Auto, Some(&Self::package_params(entry)))
  }

  fn sorted_display_entries(&self) -> Vec<(usize, String, String)> {
    let query = self.search.text().trim().to_lowercase();
    let mut rows = self
      .entries
      .iter()
      .enumerate()
      .filter(|(_, entry)| {
        if query.is_empty() {
          return true;
        }
        let title = Self::visible_package_text(entry, &entry.title).to_lowercase();
        let author = Self::visible_package_text(entry, &entry.author).to_lowercase();
        let mod_id = entry.mod_id.to_lowercase();
        title.contains(&query) || author.contains(&query) || mod_id.contains(&query)
      })
      .map(|(index, entry)| {
        let title = Self::visible_package_text(entry, &entry.title);
        let author = Self::visible_package_text(entry, &entry.author);
        (index, title, author)
      })
      .collect::<Vec<_>>();
    let ascending = self.ascending;
    rows.sort_by(|left, right| {
      let a = &self.entries[left.0];
      let b = &self.entries[right.0];
      let ordering = match self.sort {
        ModsSort::Title => left.1.to_lowercase().cmp(&right.1.to_lowercase()),
        ModsSort::Author => left.2.to_lowercase().cmp(&right.2.to_lowercase()),
        ModsSort::Status => a.enabled.cmp(&b.enabled),
        ModsSort::Debug => a.debug.cmp(&b.debug),
      };
      let ordering = if ascending {
        ordering
      } else {
        ordering.reverse()
      };
      ordering
        .then_with(|| left.1.cmp(&right.1))
        .then_with(|| a.mod_id.cmp(&b.mod_id))
    });
    rows
  }

  fn ordered_indices(&self) -> Vec<usize> {
    self
      .sorted_display_entries()
      .into_iter()
      .map(|(index, _, _)| index)
      .collect()
  }

  fn total_pages(&self) -> usize {
    let len = self.ordered_indices().len();
    if len == 0 {
      1
    } else {
      len.div_ceil(self.per_page.max(1)).max(1)
    }
  }

  fn page_indices(&self) -> Vec<usize> {
    let ordered = self.ordered_indices();
    if ordered.is_empty() || self.per_page == 0 {
      return Vec::new();
    }
    let start = self.page.saturating_mul(self.per_page).min(ordered.len());
    ordered
      .into_iter()
      .skip(start)
      .take(self.per_page)
      .collect()
  }

  fn selected_entry(&self) -> Option<&PackageListEntry> {
    let id = self.selected_id.as_ref()?;
    self.entries.iter().find(|entry| &entry.id == id)
  }

  fn sync_button_state(&mut self) {
    let has_selection = self.selected_entry().is_some();
    self.buttons.set_enabled(0, has_selection);
    self.buttons.set_enabled(1, has_selection);
    self.buttons.set_enabled(2, true);
  }

  fn reset_selection_to_first(&mut self) {
    let ordered = self.ordered_indices();
    self.page = 0;
    self.selected_id = ordered.first().map(|&index| self.entries[index].id.clone());
    self.details_scroll.scroll_to(0, 0);
    self.sync_button_state();
  }

  fn set_page(&mut self, page: usize) {
    self.page = page.min(self.total_pages().saturating_sub(1));
    self.selected_id = self
      .page_indices()
      .first()
      .map(|&index| self.entries[index].id.clone());
    self.details_scroll.scroll_to(0, 0);
    self.sync_button_state();
  }

  fn move_selection(&mut self, delta: isize) {
    let indices = self.page_indices();
    if indices.is_empty() {
      return;
    }
    let current = self
      .selected_id
      .as_ref()
      .and_then(|id| {
        indices
          .iter()
          .position(|&index| &self.entries[index].id == id)
      })
      .unwrap_or(0);
    let next = if delta < 0 {
      if current == 0 {
        indices.len() - 1
      } else {
        current - 1
      }
    } else {
      (current + 1) % indices.len()
    };
    self.selected_id = Some(self.entries[indices[next]].id.clone());
    self.details_scroll.scroll_to(0, 0);
    self.sync_button_state();
  }

  fn can_focus(&self) -> bool {
    self.selected_entry().is_some()
  }

  fn sync_static_labels(&mut self, env: &HostEnv) {
    self.tabs.set_tabs(
      &mut self.host,
      vec![
        TabBarItem::new(t(env, "mods", "mods.game")),
        TabBarItem::new(t(env, "mods", "mods.screensaver")),
      ],
    );
    let _ = self.tabs.select(self.tab.index());
    self.buttons.set_buttons(
      &mut self.host,
      vec![
        ActionButton::new(t(env, "mods", "mods.button.toggle_enabled")),
        ActionButton::new(t(env, "mods", "mods.button.toggle_debug")),
        ActionButton::new(t(env, "mods", "mods.button.toggle_view")),
      ],
    );
    self.sync_button_state();
  }

  fn reload_entries(&mut self, env: &mut HostEnv) {
    let tab = self.tab;
    let profile = env.storage.read_package_state_or_default(&mut env.log);
    let mut entries = match tab {
      ModsTab::Game => env.package.mod_games(),
      ModsTab::Screensaver => env.package.mod_screensavers(),
    };
    for entry in &mut entries {
      let state = match tab {
        ModsTab::Game => profile
          .game(&entry.id)
          .map(|state| (state.enabled, state.debug)),
        ModsTab::Screensaver => profile
          .screensaver(&entry.id)
          .map(|state| (state.enabled, state.debug)),
      };
      let (enabled, debug) = state.unwrap_or((profile.defaults.enabled, profile.defaults.debug));
      entry.enabled = enabled;
      entry.debug = debug;
      if let Some(&(override_enabled, override_debug)) = self.state_overrides.get(&entry.id) {
        entry.enabled = override_enabled;
        entry.debug = override_debug;
      }
    }
    self.entries = entries;
    self.page = 0;
    self.selected_id = None;
    self.reset_selection_to_first();
  }

  fn switch_tab(&mut self, ctx: &mut HostContext<'_>, tab: ModsTab) {
    if self.tab == tab {
      return;
    }
    self.tab = tab;
    self.blur_inputs();
    let _ = self.tabs.select(tab.index());
    self.reload_entries(ctx.env_mut());
    if self.can_focus() {
      let _ = self.buttons.focus_index(0);
    }
    ctx.request_render();
  }

  fn blur_search(&mut self) {
    let _ = self.search.set_focused(false);
  }

  fn blur_jump(&mut self) {
    if self.jump.is_focused() {
      clear_text_input(&mut self.jump);
    }
    let _ = self.jump.set_focused(false);
  }

  fn blur_inputs(&mut self) {
    self.blur_search();
    self.blur_jump();
  }

  fn focus_search(&mut self, ctx: &mut HostContext<'_>) {
    self.blur_jump();
    let _ = self.search.set_focused(true);
    ctx.suppress_text_this_frame();
    ctx.request_render();
  }

  fn focus_jump(&mut self, ctx: &mut HostContext<'_>) {
    if !self.can_focus() {
      return;
    }
    self.blur_search();
    let _ = self.jump.begin_edit();
    clear_text_input(&mut self.jump);
    ctx.suppress_text_this_frame();
    ctx.request_render();
  }

  fn toggle_enabled(&mut self, ctx: &mut HostContext<'_>) {
    let Some(id) = self.selected_id.clone() else {
      return;
    };
    let Some((mod_id, enabled, debug)) =
      self
        .entries
        .iter_mut()
        .find(|entry| entry.id == id)
        .map(|entry| {
          entry.enabled = !entry.enabled;
          (entry.mod_id.clone(), entry.enabled, entry.debug)
        })
    else {
      return;
    };
    self
      .state_overrides
      .entry(id)
      .and_modify(|state| state.0 = enabled)
      .or_insert((enabled, debug));
    // TODO(biz-mod-state-persist): Persist the modified package state profile.
    ctx.emit_command(HostCommand::ShowStubToast {
      todo_tag: "TODO(biz-mod-state-persist)",
      detail: format!("{mod_id}: enabled={enabled}"),
    });
    self.sync_button_state();
    ctx.request_render();
  }

  fn toggle_debug(&mut self, ctx: &mut HostContext<'_>) {
    let Some(id) = self.selected_id.clone() else {
      return;
    };
    let Some((mod_id, enabled, debug)) =
      self
        .entries
        .iter_mut()
        .find(|entry| entry.id == id)
        .map(|entry| {
          entry.debug = !entry.debug;
          (entry.mod_id.clone(), entry.enabled, entry.debug)
        })
    else {
      return;
    };
    self
      .state_overrides
      .entry(id)
      .and_modify(|state| state.1 = debug)
      .or_insert((enabled, debug));
    // TODO(biz-mod-state-persist): Persist the modified package state profile.
    ctx.emit_command(HostCommand::ShowStubToast {
      todo_tag: "TODO(biz-mod-state-persist)",
      detail: format!("{mod_id}: debug={debug}"),
    });
    ctx.request_render();
  }

  fn activate_button(&mut self, ctx: &mut HostContext<'_>, index: usize) {
    match index {
      0 => self.toggle_enabled(ctx),
      1 => self.toggle_debug(ctx),
      2 => {
        self.view = self.view.toggle();
        ctx.request_render();
      }
      _ => {}
    }
  }

  fn handle_back(&mut self, ctx: &mut HostContext<'_>) {
    if self.search.is_focused() || self.jump.is_focused() {
      self.blur_inputs();
      ctx.request_render();
    } else {
      ctx.emit_command(HostCommand::PopRoute);
    }
  }

  fn handle_search_outcome(&mut self, ctx: &mut HostContext<'_>, outcome: TextInputOutcome) {
    let mut filter_changed = false;
    let mut redraw = outcome.redraw;
    for action in outcome.actions {
      match action {
        TextInputAction::Changed(_) => {
          filter_changed = true;
          redraw = true;
        }
        TextInputAction::Submitted(_) | TextInputAction::Cancelled(_) => {
          let _ = self.search.set_focused(false);
          redraw = true;
        }
        TextInputAction::Copy(text) => {
          if !text.is_empty() {
            ctx.emit_command(HostCommand::CopyToClipboard {
              text,
              feedback: None,
            });
          }
        }
        TextInputAction::Cut(text) => {
          if !text.is_empty() {
            ctx.emit_command(HostCommand::CopyToClipboard {
              text,
              feedback: None,
            });
          }
          filter_changed = true;
        }
        TextInputAction::RequestPaste => {
          ctx.emit_command(HostCommand::RequestClipboardPaste);
        }
        TextInputAction::Focused | TextInputAction::Blurred => {
          redraw = true;
        }
      }
    }
    if filter_changed {
      self.reset_selection_to_first();
    }
    if redraw {
      ctx.request_render();
    }
  }

  fn submit_jump(&mut self, ctx: &mut HostContext<'_>, value: &str) {
    if let Ok(page) = value.trim().parse::<usize>() {
      self.set_page(page.saturating_sub(1));
    }
    clear_text_input(&mut self.jump);
    let _ = self.jump.set_focused(false);
    ctx.request_render();
  }

  fn handle_jump_outcome(&mut self, ctx: &mut HostContext<'_>, outcome: TextInputOutcome) {
    let mut redraw = outcome.redraw;
    for action in outcome.actions {
      match action {
        TextInputAction::Submitted(value) => {
          self.submit_jump(ctx, &value);
          redraw = true;
        }
        TextInputAction::Cancelled(_) => {
          clear_text_input(&mut self.jump);
          let _ = self.jump.set_focused(false);
          redraw = true;
        }
        TextInputAction::Copy(text) | TextInputAction::Cut(text) => {
          if !text.is_empty() {
            ctx.emit_command(HostCommand::CopyToClipboard {
              text,
              feedback: None,
            });
          }
        }
        TextInputAction::RequestPaste => {
          ctx.emit_command(HostCommand::RequestClipboardPaste);
        }
        TextInputAction::Changed(_) | TextInputAction::Focused | TextInputAction::Blurred => {
          redraw = true;
        }
      }
    }
    if redraw {
      ctx.request_render();
    }
  }

  fn strings(&self, env: &HostEnv) -> ModsStrings {
    let ns = self.tab.namespace();
    let key = |suffix: &str| t(env, ns, &format!("{ns}.{suffix}"));
    let plain = |suffix: &str| {
      let raw = key(suffix);
      RichTextService::new().visible_text(&raw, TextMode::Auto, None)
    };
    let sort_label = key(&format!("list.sort.{}", self.sort.suffix()));
    let order_label = key(if self.ascending {
      "list.order.ascending"
    } else {
      "list.order.descending"
    });
    let view_label = t(env, "mods", "mods.button.toggle_view");
    let sort_bar = [
      RichTextService::new().visible_text(&sort_label, TextMode::Auto, None),
      RichTextService::new().visible_text(&order_label, TextMode::Auto, None),
      RichTextService::new().visible_text(&view_label, TextMode::Auto, None),
    ]
    .join("  ");
    ModsStrings {
      title: t(env, "mods", "mods.title"),
      footer_hints: [
        "mods.action.select",
        "mods.action.confirm",
        "mods.action.back",
        "mods.action.switch_tab",
      ]
      .into_iter()
      .map(|key| t(env, "mods", key))
      .collect(),
      footer_params: RichTextParams::from_action_map(&Self::action_map(), "mods."),
      empty: plain("no.pack"),
      sort_bar,
      list_author: plain("list.author"),
      list_version: plain("list.version"),
      list_status: plain("list.status"),
      list_debug: plain("list.debug"),
      list_status_on: plain("list.status.on"),
      list_status_off: plain("list.status.off"),
      info_base: plain("info.subtitle.base"),
      info_pack_name: plain("info.pack_name"),
      info_author: plain("info.author"),
      info_version: plain("info.version"),
      info_config: plain("info.subtitle.config"),
      info_status: plain("info.status"),
      info_debug: plain("info.debug"),
      info_truecolor: plain("info.truecolor"),
      info_mouse: plain("info.mouse"),
      info_language: plain("info.language"),
      info_status_on: plain("info.status.on"),
      info_status_off: plain("info.status.off"),
      info_debug_on: plain("info.debug.on"),
      info_debug_off: plain("info.debug.off"),
      info_truecolor_off: plain("info.truecolor.off"),
      info_truecolor_on_support: plain("info.truecolor.on.support"),
      info_truecolor_on_unsupport: plain("info.truecolor.on.unsupport"),
      info_mouse_off: plain("info.mouse.off"),
      info_mouse_on_support: plain("info.mouse.on.support"),
      info_mouse_on_unsupport: plain("info.mouse.on.unsupport"),
      info_language_support: plain("info.language.support"),
      info_language_not_support: plain("info.language.not_support"),
      info_description: plain("info.subtitle.description"),
      mouse_supported: env.terminal_capabilities.mouse,
      truecolor_supported: env.terminal_capabilities.truecolor,
      language_code: env.i18n.current_language_code().to_string(),
    }
  }

  fn ensure_render_state(&mut self) {
    let ordered = self.ordered_indices();
    if ordered.is_empty() {
      self.page = 0;
      self.selected_id = None;
      return;
    }
    let per_page = self.per_page;
    let pages = if per_page == 0 {
      1
    } else {
      ordered.len().div_ceil(per_page).max(1)
    };
    self.page = self.page.min(pages.saturating_sub(1));
    if let Some(id) = &self.selected_id
      && let Some(position) = ordered
        .iter()
        .position(|&index| &self.entries[index].id == id)
      && per_page > 0
    {
      self.page = position / per_page;
    } else if self.selected_id.is_none() || self.selected_entry().is_none() {
      let start = if per_page == 0 {
        0
      } else {
        self.page.saturating_mul(per_page).min(ordered.len() - 1)
      };
      self.selected_id = Some(self.entries[ordered[start]].id.clone());
    }
  }

  fn scrolled_details(&mut self, ctx: &mut HostContext<'_>, dy: i32) {
    if self.details_scroll.scroll_by(0, dy) {
      ctx.request_render();
    }
  }
}

fn clear_text_input(input: &mut TextInput) {
  let _ = input.handle_text_event(&TextInputEvent::Edit(EditCommand::SelectAll));
  let _ = input.handle_text_event(&TextInputEvent::Edit(EditCommand::Backspace));
}

fn split_columns(area: Rect, rtl: bool) -> (Rect, Rect) {
  if area.width == 0 || area.height == 0 {
    return (Rect::default(), Rect::default());
  }
  let gap = u16::from(area.width > 1);
  let available = area.width.saturating_sub(gap);
  let left_width = if available >= 41 {
    let preferred = (u32::from(available) * 33 / 100) as u16;
    preferred.max(20).min(available - 20)
  } else if available >= 2 {
    (available / 2).max(1)
  } else {
    available
  };
  let right_width = available.saturating_sub(left_width);
  let make = |x: u16, width: u16| Rect {
    x,
    y: area.y,
    width,
    height: area.height,
  };
  if rtl {
    (
      make(
        area.x.saturating_add(right_width).saturating_add(gap),
        left_width,
      ),
      make(area.x, right_width),
    )
  } else {
    (
      make(area.x, left_width),
      make(
        area.x.saturating_add(left_width).saturating_add(gap),
        right_width,
      ),
    )
  }
}

fn rect_contains(rect: Rect, point: (u16, u16)) -> bool {
  point.0 >= rect.x
    && point.0 < rect.x.saturating_add(rect.width)
    && point.1 >= rect.y
    && point.1 < rect.y.saturating_add(rect.height)
}

#[allow(clippy::too_many_arguments)]
fn draw_left_entry(
  render: &mut crate::host_engine::services::ui::UiRenderContext<'_>,
  layer: LayerId,
  list_rect: Rect,
  y: u16,
  card_height: u16,
  entry: &PackageListEntry,
  display: &(String, String, String),
  selected: bool,
  strings: &ModsStrings,
  view: ModsView,
) {
  let marker = if selected { "❯ " } else { "  " };
  let fg = if selected {
    Some(TextColor::Terminal(TerminalColor::BrightCyan))
  } else {
    None
  };
  let max_width = Some(list_rect.width);
  let mut draw_row = |row: u16, text: String, fg: Option<TextColor>| {
    let row_y = y.saturating_add(row);
    if row_y >= list_rect.y.saturating_add(list_rect.height)
      || row_y >= y.saturating_add(card_height)
    {
      return;
    }
    let mut draw = DrawTextParams::new(list_rect.x, row_y, text);
    draw.text_mode = TextMode::Auto;
    draw.fg = fg;
    draw.text_direction = render.text_direction;
    draw.wrap_mode = TextWrapMode::None;
    draw.max_width = max_width;
    draw.max_height = Some(1);
    render.render.draw_text(render.layers, layer, &draw);
  };
  match view {
    ModsView::Detailed => {
      let title = if entry.debug {
        format!("[{}{}]{}", marker, strings.list_debug, display.0)
      } else {
        format!("{marker}{}", display.0)
      };
      draw_row(0, title, fg);
      draw_row(1, format!("  {}{}", strings.list_author, display.1), None);
      draw_row(2, format!("  {}{}", strings.list_version, display.2), None);
      let status = if entry.enabled {
        &strings.list_status_on
      } else {
        &strings.list_status_off
      };
      draw_row(
        3,
        format!(
          "  {}{}",
          strings.list_status,
          RichTextService::new().visible_text(status, TextMode::Auto, None)
        ),
        None,
      );
    }
    ModsView::Simple => {
      let title = if entry.debug {
        format!("[{}{}]{}", marker, strings.list_debug, display.0)
      } else {
        format!("{marker}{}", display.0)
      };
      draw_row(
        0,
        format!("{title}  {}{}", strings.list_author, display.1),
        fg,
      );
    }
  }
}

fn details_height(
  entry: Option<&PackageListEntry>,
  width: u16,
  tab: ModsTab,
  strings: &ModsStrings,
  direction: TextDirection,
) -> u16 {
  let Some(entry) = entry else {
    return 1;
  };
  let width = width.max(1);
  let params = ModsUnit::package_params(entry);
  let description_height = measure_draw_text_size(&DrawTextParams {
    text: entry.description.clone(),
    params: Some(params),
    text_mode: TextMode::Auto,
    text_direction: direction,
    wrap_mode: TextWrapMode::Auto,
    max_width: Some(width),
    ..Default::default()
  })
  .height
  .max(1);
  let config_rows = if tab == ModsTab::Game { 5 } else { 3 };
  let _ = strings;
  BANNER_HEIGHT
    .saturating_add(2)
    .saturating_add(1)
    .saturating_add(1)
    .saturating_add(1)
    .saturating_add(2)
    .saturating_add(1)
    .saturating_add(config_rows)
    .saturating_add(1)
    .saturating_add(1)
    .saturating_add(description_height)
}

fn draw_status_pair(
  render: &mut crate::host_engine::services::ui::UiRenderContext<'_>,
  layer: LayerId,
  x: u16,
  y: u16,
  width: u16,
  label: &str,
  value: &str,
) {
  let mut label_draw = DrawTextParams::new(x, y, label.to_string());
  label_draw.text_mode = TextMode::Auto;
  label_draw.text_direction = render.text_direction;
  label_draw.wrap_mode = TextWrapMode::None;
  label_draw.max_width = Some(width);
  label_draw.max_height = Some(1);
  render.render.draw_text(render.layers, layer, &label_draw);
  let label_width = measure_text_width(label, None);
  if label_width < width {
    let mut value_draw = DrawTextParams::new(x.saturating_add(label_width), y, value.to_string());
    value_draw.text_mode = TextMode::Auto;
    value_draw.text_direction = render.text_direction;
    value_draw.wrap_mode = TextWrapMode::None;
    value_draw.max_width = Some(width.saturating_sub(label_width));
    value_draw.max_height = Some(1);
    render.render.draw_text(render.layers, layer, &value_draw);
  }
}

#[allow(clippy::too_many_arguments)]
fn draw_details(
  render: &mut crate::host_engine::services::ui::UiRenderContext<'_>,
  layer: LayerId,
  width: u16,
  entry: &PackageListEntry,
  tab: ModsTab,
  strings: &ModsStrings,
) {
  let params = ModsUnit::package_params(entry);
  let mut y = 0u16;
  let banner_width = BANNER_WIDTH.min(width);
  if banner_width >= 2 && width > 0 {
    let x = width.saturating_sub(banner_width) / 2;
    render.render.draw_border_rect(
      render.layers,
      layer,
      x,
      y,
      banner_width,
      BANNER_HEIGHT,
      &BorderStyle::Line,
      Some(TextColor::Terminal(TerminalColor::White)),
      None,
      None,
      None,
    );
    let placeholder = "TODO(biz-mod-image-preview)";
    let text_width = measure_text_width(placeholder, None).min(banner_width.saturating_sub(2));
    if text_width > 0 && BANNER_HEIGHT > 2 {
      let mut draw = DrawTextParams::new(
        x.saturating_add(banner_width.saturating_sub(text_width) / 2),
        y.saturating_add(BANNER_HEIGHT / 2),
        placeholder.to_string(),
      );
      draw.text_mode = TextMode::Plain;
      draw.max_width = Some(banner_width.saturating_sub(2));
      draw.max_height = Some(1);
      draw.wrap_mode = TextWrapMode::None;
      render.render.draw_text(render.layers, layer, &draw);
    }
  }
  y = y.saturating_add(BANNER_HEIGHT);
  let mut title_draw = DrawTextParams::new(0, y, entry.title.clone());
  title_draw.params = Some(params.clone());
  title_draw.text_mode = TextMode::Auto;
  title_draw.text_direction = render.text_direction;
  title_draw.wrap_mode = TextWrapMode::None;
  title_draw.max_width = Some(width);
  title_draw.max_height = Some(1);
  render.render.draw_text(render.layers, layer, &title_draw);
  y = y.saturating_add(2);
  let mut subtitle = DrawTextParams::new(0, y, strings.info_base.clone());
  subtitle.text_mode = TextMode::Auto;
  subtitle.max_width = Some(width);
  subtitle.max_height = Some(1);
  render.render.draw_text(render.layers, layer, &subtitle);
  y = y.saturating_add(1);
  draw_status_pair(
    render,
    layer,
    0,
    y,
    width,
    &strings.info_pack_name,
    &entry.id.storage_key(),
  );
  y = y.saturating_add(1);
  draw_status_pair(
    render,
    layer,
    0,
    y,
    width,
    &strings.info_author,
    &entry.author,
  );
  y = y.saturating_add(1);
  draw_status_pair(
    render,
    layer,
    0,
    y,
    width,
    &strings.info_version,
    &entry.version,
  );
  y = y.saturating_add(2);
  let mut config = DrawTextParams::new(0, y, strings.info_config.clone());
  config.text_mode = TextMode::Auto;
  config.max_width = Some(width);
  config.max_height = Some(1);
  render.render.draw_text(render.layers, layer, &config);
  y = y.saturating_add(1);
  draw_status_pair(
    render,
    layer,
    0,
    y,
    width,
    &strings.info_status,
    &if entry.enabled {
      strings.info_status_on.clone()
    } else {
      strings.info_status_off.clone()
    },
  );
  y = y.saturating_add(1);
  draw_status_pair(
    render,
    layer,
    0,
    y,
    width,
    &strings.info_debug,
    &if entry.debug {
      strings.info_debug_on.clone()
    } else {
      strings.info_debug_off.clone()
    },
  );
  y = y.saturating_add(1);
  let truecolor_value = if !entry.truecolor_required {
    strings.info_truecolor_off.clone()
  } else if strings.truecolor_supported {
    strings.info_truecolor_on_support.clone()
  } else {
    strings.info_truecolor_on_unsupport.clone()
  };
  draw_status_pair(
    render,
    layer,
    0,
    y,
    width,
    &strings.info_truecolor,
    &truecolor_value,
  );
  y = y.saturating_add(1);
  if tab == ModsTab::Game {
    let mouse_value = if !entry.mouse_required {
      strings.info_mouse_off.clone()
    } else if strings.mouse_supported {
      strings.info_mouse_on_support.clone()
    } else {
      strings.info_mouse_on_unsupport.clone()
    };
    draw_status_pair(
      render,
      layer,
      0,
      y,
      width,
      &strings.info_mouse,
      &mouse_value,
    );
    y = y.saturating_add(1);
    let language_supported = entry
      .supported_languages
      .iter()
      .any(|language| language.eq_ignore_ascii_case(&strings.language_code));
    let language_value = if language_supported {
      strings.info_language_support.clone()
    } else {
      strings.info_language_not_support.clone()
    };
    draw_status_pair(
      render,
      layer,
      0,
      y,
      width,
      &strings.info_language,
      &language_value,
    );
    y = y.saturating_add(1);
  }
  y = y.saturating_add(1);
  let mut description_title = DrawTextParams::new(0, y, strings.info_description.clone());
  description_title.text_mode = TextMode::Auto;
  description_title.max_width = Some(width);
  description_title.max_height = Some(1);
  render
    .render
    .draw_text(render.layers, layer, &description_title);
  y = y.saturating_add(1);
  let mut description = DrawTextParams::new(0, y, entry.description.clone());
  description.params = Some(params);
  description.text_mode = TextMode::Auto;
  description.text_direction = render.text_direction;
  description.wrap_mode = TextWrapMode::Auto;
  description.max_width = Some(width);
  render.render.draw_text(render.layers, layer, &description);
}

#[cfg(test)]
mod tests {
  use std::path::Path;
  use std::time::{Duration, Instant};

  use super::*;
  use crate::host_engine::app::EngineServices;
  use crate::host_engine::app::host::{HostRegions, HostShell, close_scene, spawn};
  use crate::host_engine::services::app_shell::{ShellServices, UnitId};
  use crate::host_engine::services::{
    EventSeq, FrameService, FunnelInputEvent, InputBackendKind, Key, KeyTransition,
    KeyTransitionKind, ModifiersState, Sequenced, next_event_seq,
  };

  fn install_game(root: &Path, source: &str, id: &str, title: &str, description: &str) {
    let dir = root.join(source).join(id);
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(dir.join("scripts/main.lua"), "-- test").unwrap();
    std::fs::write(
      dir.join("package.json"),
      format!(
        r#"{{"mod_id":"{id}","manifest_version":[1],"type":"game","version":"1.0.0","version_code":1,"api_version":"1.0"}}"#
      ),
    )
    .unwrap();
    std::fs::write(
      dir.join("display.json"),
      format!(r#"{{"title":"{title}","description":"{description}","author":"Tester"}}"#),
    )
    .unwrap();
    std::fs::write(
      dir.join("game.json"),
      format!(
        r#"{{"name":"{title}","detail":"Detail","command":"{id}","entry":"main","target_fps":60,"language":["en_us"]}}"#
      ),
    )
    .unwrap();
    std::fs::write(dir.join("actions.json"), "{}").unwrap();
  }

  fn install_screensaver(root: &Path, id: &str, title: &str) {
    let dir = root.join("data/mod/screensaver").join(id);
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(dir.join("scripts/main.lua"), "-- test").unwrap();
    std::fs::write(
      dir.join("package.json"),
      format!(
        r#"{{"mod_id":"{id}","manifest_version":[1],"type":"screensaver","version":"1.0.0","version_code":1,"api_version":"1.0"}}"#
      ),
    )
    .unwrap();
    std::fs::write(
      dir.join("display.json"),
      format!(r#"{{"title":"{title}","description":"Saver description","author":"Tester"}}"#),
    )
    .unwrap();
    std::fs::write(
      dir.join("screensaver.json"),
      format!(r#"{{"name":"{title}","command":"{id}","entry":"main","target_fps":60}}"#),
    )
    .unwrap();
    std::fs::write(dir.join("scripts/main.lua"), "-- test").unwrap();
  }

  fn with_mods(
    setup: impl FnOnce(&mut EngineServices, &Path),
    test: impl FnOnce(&mut EngineServices, &mut HostShell, UnitId, Instant),
  ) {
    let root = std::env::temp_dir().join(format!(
      "tg-mods-unit-{}-{}",
      std::process::id(),
      next_event_seq(),
    ));
    std::fs::create_dir_all(root.join("data/profiles")).unwrap();
    let mut services = EngineServices::for_test(root.clone());
    services.env.i18n.load_embedded_fallback();
    setup(&mut services, &root);
    services
      .env
      .package
      .scan_all(&root, &mut services.env.log, "en_us", "missing: {key}");
    let now = Instant::now();
    services.frames = FrameService::new(now);
    services.layout.resize_physical(120, 40);
    let regions = HostRegions::initialize(&mut services.layout, false);
    let mut shell = HostShell::new();
    let id = spawn(
      &mut shell,
      &mut services,
      ModsUnit::spec(regions.main_slot),
      ModsUnit::new(),
    );
    test(&mut services, &mut shell, id, now);
    close_scene(&mut shell, &mut services);
    drop(services);
    let _ = std::fs::remove_dir_all(root);
  }

  fn step(
    services: &mut EngineServices,
    shell: &mut HostShell,
    at: Instant,
  ) -> crate::host_engine::services::app_shell::StepOutcome<HostCommand> {
    step_with_events(services, shell, at, &[])
  }

  fn step_with_events(
    services: &mut EngineServices,
    shell: &mut HostShell,
    at: Instant,
    events: &[Sequenced<crate::host_engine::services::InputFrameEvent>],
  ) -> crate::host_engine::services::app_shell::StepOutcome<HostCommand> {
    shell.step_tick(
      at,
      &mut ShellServices {
        layout: &mut services.layout,
        layers: &mut services.layers,
        actions: &mut services.actions,
        frames: &mut services.frames,
      },
      &mut services.env,
      events,
      vec![],
      &[],
    )
  }

  fn text_frame(event: TextInputEvent) -> Sequenced<crate::host_engine::services::InputFrameEvent> {
    Sequenced {
      seq: EventSeq(next_event_seq()),
      event: crate::host_engine::services::InputFrameEvent::Text(event),
    }
  }

  fn send_event(services: &mut EngineServices, shell: &mut HostShell, event: FunnelInputEvent) {
    services.input.begin_frame();
    services.input.push_funnel_event(Sequenced {
      seq: EventSeq(next_event_seq()),
      event,
    });
    services.input.poll();
    shell.sync_input_actions(
      &mut ShellServices {
        layout: &mut services.layout,
        layers: &mut services.layers,
        actions: &mut services.actions,
        frames: &mut services.frames,
      },
      &services.input,
    );
  }

  fn tap_key(
    services: &mut EngineServices,
    shell: &mut HostShell,
    at: Instant,
    key: Key,
    modifiers: ModifiersState,
  ) -> crate::host_engine::services::app_shell::StepOutcome<HostCommand> {
    send_event(
      services,
      shell,
      FunnelInputEvent::Key(KeyTransition {
        key,
        kind: KeyTransitionKind::Press,
        modifiers,
        source: InputBackendKind::Mock,
        synthetic: false,
      }),
    );
    let outcome = step(services, shell, at);
    send_event(
      services,
      shell,
      FunnelInputEvent::Key(KeyTransition {
        key,
        kind: KeyTransitionKind::Release,
        modifiers,
        source: InputBackendKind::Mock,
        synthetic: false,
      }),
    );
    step(services, shell, at);
    outcome
  }

  fn rendered_text(services: &EngineServices, shell: &HostShell, id: UnitId) -> String {
    let group = shell.unit_layer_group(id).unwrap();
    let mut text = String::new();
    for layer in services
      .layers
      .ordered_layers()
      .into_iter()
      .filter(|layer| layer.spec.group == group)
    {
      for cell in layer.buffer.cells_slice() {
        text.push_str(&cell.text);
      }
    }
    text
  }

  fn composed_text(services: &EngineServices) -> String {
    let frame = services.compositor.compose(&services.layers);
    let mut text = String::new();
    for y in 0..frame.height() {
      for x in 0..frame.width() {
        match frame.get(x, y) {
          Some(crate::host_engine::services::ComposedCell::Text(cell)) => {
            text.push_str(&cell.text);
          }
          _ => text.push(' '),
        }
      }
      text.push('\n');
    }
    text
  }

  #[test]
  fn tabs_show_only_mod_packages_and_tab_switches_categories() {
    with_mods(
      |_, root| {
        install_game(
          root,
          "scripts/game",
          "official",
          "Official Game",
          "Official",
        );
        install_game(root, "data/mod/game", "alpha", "Alpha Mod", "Alpha detail");
        install_screensaver(root, "calm", "Calm Saver");
      },
      |services, shell, id, now| {
        step(services, shell, now);
        let text = rendered_text(services, shell, id);
        assert!(text.contains("Alpha Mod"));
        assert!(text.contains("Game Pack"));
        assert!(text.contains("Screensaver Pack"));
        assert!(!text.contains("Official Game"));
        assert!(!text.contains("Calm Saver"));
        assert!(text.contains("TODO(biz-mod-image-preview)"));

        let outcome = tap_key(
          services,
          shell,
          now + Duration::from_millis(10),
          Key::Tab,
          ModifiersState::default(),
        );
        assert!(outcome.commands.is_empty());
        let text = rendered_text(services, shell, id);
        assert!(text.contains("Calm Saver"));
        assert!(text.contains("Saver description"));
        assert!(!text.contains("Alpha Mod"));

        tap_key(
          services,
          shell,
          now + Duration::from_millis(20),
          Key::Tab,
          ModifiersState {
            shift: true,
            ..Default::default()
          },
        );
        assert!(rendered_text(services, shell, id).contains("Alpha Mod"));
      },
    );
  }

  #[test]
  fn view_toggle_and_session_state_buttons_emit_persist_toast() {
    with_mods(
      |_, root| {
        install_game(root, "data/mod/game", "alpha", "Alpha Mod", "Alpha detail");
      },
      |services, shell, id, now| {
        step(services, shell, now);
        let text = rendered_text(services, shell, id);
        assert!(text.contains("Author:"));
        assert!(text.contains("Tester"));
        assert!(text.contains("Enabled"));
        let _ = id;

        let outcome = tap_key(
          services,
          shell,
          now + Duration::from_millis(10),
          Key::L,
          ModifiersState::default(),
        );
        assert!(outcome.commands.is_empty());
        let text = rendered_text(services, shell, id);
        assert!(text.contains("Alpha Mod"));
        let _ = text;

        let outcome = tap_key(
          services,
          shell,
          now + Duration::from_millis(20),
          Key::Enter,
          ModifiersState::default(),
        );
        assert!(outcome.commands.iter().any(|(_, command)| matches!(
          command,
          HostCommand::ShowStubToast { todo_tag, .. } if *todo_tag == "TODO(biz-mod-state-persist)"
        )));
        assert!(rendered_text(services, shell, id).contains("Disabled"));

        let outcome = tap_key(
          services,
          shell,
          now + Duration::from_millis(30),
          Key::Right,
          ModifiersState::default(),
        );
        assert!(outcome.commands.is_empty());
        let outcome = tap_key(
          services,
          shell,
          now + Duration::from_millis(40),
          Key::Enter,
          ModifiersState::default(),
        );
        assert!(outcome.commands.iter().any(|(_, command)| matches!(
          command,
          HostCommand::ShowStubToast { todo_tag, .. } if *todo_tag == "TODO(biz-mod-state-persist)"
        )));
        assert!(rendered_text(services, shell, id).contains("On"));
      },
    );
  }

  #[test]
  fn search_and_jump_filters_and_navigates_pages() {
    with_mods(
      |_, root| {
        for index in 0..10 {
          let id = format!("mod{index}");
          let title = format!("Pack {index:02}");
          install_game(root, "data/mod/game", &id, &title, "Detail");
        }
      },
      |services, shell, id, now| {
        step(services, shell, now);
        let text = rendered_text(services, shell, id);
        assert!(text.contains("Pack 00"));
        assert!(!text.contains("Pack 09"));
        assert!(text.contains("1 / "));

        let outcome = tap_key(
          services,
          shell,
          now + Duration::from_millis(10),
          Key::J,
          ModifiersState::default(),
        );
        assert!(outcome.commands.is_empty());
        assert!(outcome.text_input_active && !outcome.ime_locked);
        step_with_events(
          services,
          shell,
          now + Duration::from_millis(20),
          &[text_frame(TextInputEvent::Commit {
            text: "2".into(),
            is_paste: false,
          })],
        );
        let outcome = step_with_events(
          services,
          shell,
          now + Duration::from_millis(30),
          &[text_frame(TextInputEvent::Edit(EditCommand::Enter))],
        );
        assert!(outcome.commands.is_empty());
        assert!(!outcome.text_input_active && outcome.ime_locked);
        let text = rendered_text(services, shell, id);
        assert!(text.contains("2 / "));
        assert!(text.contains("Pack 09") || text.contains("Pack 08") || text.contains("Pack 07"));

        let outcome = tap_key(
          services,
          shell,
          now + Duration::from_millis(40),
          Key::C,
          ModifiersState::default(),
        );
        assert!(outcome.commands.is_empty());
        step_with_events(
          services,
          shell,
          now + Duration::from_millis(50),
          &[text_frame(TextInputEvent::Commit {
            text: "03".into(),
            is_paste: false,
          })],
        );
        let text = rendered_text(services, shell, id);
        assert!(text.contains("Pack 03"));
        assert!(!text.contains("Pack 00"));

        let outcome = tap_key(
          services,
          shell,
          now + Duration::from_millis(60),
          Key::Esc,
          ModifiersState::default(),
        );
        assert!(outcome.commands.is_empty());
        let outcome = tap_key(
          services,
          shell,
          now + Duration::from_millis(70),
          Key::Esc,
          ModifiersState::default(),
        );
        assert!(
          outcome
            .commands
            .iter()
            .any(|(_, command)| matches!(command, HostCommand::PopRoute))
        );
      },
    );
  }

  #[test]
  fn sort_order_and_scroll_details_are_live() {
    with_mods(
      |_, root| {
        let long = "Long description ".repeat(40);
        install_game(root, "data/mod/game", "beta", "Beta", &long);
        install_game(root, "data/mod/game", "alpha", "Alpha", "Short");
      },
      |services, shell, id, now| {
        step(services, shell, now);
        let text = rendered_text(services, shell, id);
        let alpha = text.find("Alpha").unwrap();
        let beta = text.find("Beta").unwrap();
        assert!(alpha < beta);

        tap_key(
          services,
          shell,
          now + Duration::from_millis(10),
          Key::Z,
          ModifiersState::default(),
        );
        let text = rendered_text(services, shell, id);
        assert!(text.find("Beta").unwrap() < text.find("Alpha").unwrap());

        tap_key(
          services,
          shell,
          now + Duration::from_millis(16),
          Key::Down,
          ModifiersState::default(),
        );
        let before_scroll = composed_text(services);
        tap_key(
          services,
          shell,
          now + Duration::from_millis(20),
          Key::S,
          ModifiersState::default(),
        );
        let after = composed_text(services);
        assert_ne!(before_scroll, after);
      },
    );
  }

  #[test]
  fn small_viewport_renders_without_panicking() {
    with_mods(
      |_, root| {
        install_game(root, "data/mod/game", "alpha", "Alpha Mod", "Detail");
      },
      |services, shell, _id, now| {
        for (width, height) in [(10, 4), (4, 2), (1, 1)] {
          services.layout.resize_physical(width, height);
          let outcome = step(services, shell, now);
          assert!(outcome.commands.is_empty());
        }
      },
    );
  }
}
