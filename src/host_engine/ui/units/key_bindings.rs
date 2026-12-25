//! Three-in-one key bindings hub for global shortcuts and per-game actions.

use std::collections::{HashMap, HashSet};

use super::page::{host_render_context, register_action_map, t};
use crate::host_engine::app::host::{
  DomainMask, HostCommand, HostContext, HostEnv, HostEvent, on_demand,
};
use crate::host_engine::core::{HostFaultDomain, with_fault_domain};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, OcclusionScope, RenderSurface, UnitEvent, UnitSpec,
};
use crate::host_engine::services::ui::{
  ActionButton, ActionButtonStyle, BorderStyle, ButtonRow, ButtonRowEvent, ChildSliceSpec,
  ColumnWidth, DataTable, DataTableColumn, DataTableEvent, DataTableRow, DataTableStyle,
  HitAreaEvent, HitAreaId, HitAreaOptions, PageScaffold, PageScaffoldSpec, ScrollView,
  ScrollViewOptions, ScrollViewStyle, ScrollbarPolicy, ScrollbarVisibility, TableSelectionMode,
  TextInput, TextInputAction, TextInputOptions, TextInputOutcome, TextInputStyle, TextWrapMode,
  UiHost,
};
use crate::host_engine::services::{
  ActionMapEntry, DrawTextParams, EventEnvelope, EventSeq, KeyBindingsProfile, KeyState, LayerBand,
  LayerId, MouseButton, MouseEventKind, PackageId, PackageInfo, Rect, RichTextParams,
  RichTextService, Size, TerminalColor, TextColor, TextMode, TextStyle, ViewportId, WindowEvent,
  measure_text_width, next_event_seq,
};
use tg_core_input::format_trigger_display;

const GLOBAL_DEFAULTS: [(&str, &[&str]); 5] = [
  ("host_key.copy_mode", &["f1"]),
  ("host_key.screensaver", &["f3"]),
  ("host_key.force_stop", &["f4"]),
  ("host_key.top_toolbar", &["f5"]),
  ("host_key.top_toolbar.switch", &["f5", "q"]),
];
const BUTTON_RECORD: usize = 0;
const BUTTON_CLEAR: usize = 1;
const BUTTON_RESET_ROW: usize = 2;
const BUTTON_RESET_SCOPE: usize = 3;
const BUTTON_COLOR_DOC: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
enum ScopeSelection {
  Global,
  Game(PackageId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pane {
  Left,
  Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScopeSort {
  Title,
  Conflict,
}

impl ScopeSort {
  fn toggle(self) -> Self {
    match self {
      Self::Title => Self::Conflict,
      Self::Conflict => Self::Title,
    }
  }
}

#[derive(Clone)]
struct ScopeRow {
  selection: ScopeSelection,
  title: String,
  conflict: usize,
}

#[derive(Clone)]
struct BindingRow {
  action: String,
  label: String,
  keys: Vec<Vec<String>>,
  enabled: bool,
}

#[derive(Clone, Default)]
struct KeyBindingsLayout {
  search: Rect,
  list: Rect,
  table: Rect,
}

struct ColorDocView {
  rect: Rect,
  lines: Vec<String>,
}

/// Key bindings page with a pinned global scope, game scopes, cell table, and color legend.
pub(crate) struct KeyBindingsUnit {
  host: UiHost,
  scaffold: PageScaffold,
  search: TextInput,
  table: DataTable,
  buttons: ButtonRow,
  list_scroll: ScrollView,
  color_doc_slice: Option<LayerId>,
  color_doc_rect: Option<Rect>,
  profile: KeyBindingsProfile,
  games: Vec<PackageInfo>,
  scope_rows: Vec<ScopeRow>,
  selected_scope: ScopeSelection,
  binding_rows: Vec<BindingRow>,
  pane: Pane,
  sort: ScopeSort,
  ascending: bool,
  show_color_doc: bool,
  list_areas: Vec<HitAreaId>,
  last_layout: Option<KeyBindingsLayout>,
  table_dirty: bool,
}

impl KeyBindingsUnit {
  /// Create the key bindings unit.
  pub(crate) fn new() -> Self {
    let mut host = UiHost::new();
    let scaffold = PageScaffold::new(&mut host);
    let search = TextInput::new(
      &mut host,
      TextInputOptions {
        max_chars: Some(64),
        ..TextInputOptions::default()
      },
      TextInputStyle::default(),
    );
    let table = DataTable::new(
      Vec::new(),
      Vec::new(),
      TableSelectionMode::Cell,
      DataTableStyle::default(),
    );
    let buttons = ButtonRow::new(&mut host, Vec::new(), ActionButtonStyle::default());
    let list_scroll = ScrollView::new(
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
      search,
      table,
      buttons,
      list_scroll,
      color_doc_slice: None,
      color_doc_rect: None,
      profile: KeyBindingsProfile::default(),
      games: Vec::new(),
      scope_rows: Vec::new(),
      selected_scope: ScopeSelection::Global,
      binding_rows: Vec::new(),
      pane: Pane::Right,
      sort: ScopeSort::Title,
      ascending: true,
      show_color_doc: false,
      list_areas: Vec::new(),
      last_layout: None,
      table_dirty: true,
    }
  }

  /// Configure the main-slot route.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("key-bindings", region, LayerBand::Session, 100)
      .with_occlusion_scope(OcclusionScope::Region(region))
      .with_timing(on_demand())
      .with_ime_lock(true)
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for KeyBindingsUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    let placeholder = t(
      ctx.env(),
      "key_bindings_game",
      "key_bindings_game.list.search.placeholder",
    );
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
    self.sync_data(ctx.env_mut());
    ctx.request_render();
  }

  fn handle_event(
    &mut self,
    ctx: &mut HostContext<'_>,
    event: &EventEnvelope<UnitEvent<HostEvent>>,
  ) {
    if self.show_color_doc {
      match &event.payload {
        UnitEvent::Action(action)
          if action.state == KeyState::Pressed
            && matches!(
              action.action.as_str(),
              "key_bindings.color_doc" | "key_bindings.list.back"
            ) =>
        {
          self.show_color_doc = false;
          ctx.request_render();
        }
        UnitEvent::Pointer(pointer) => {
          let inside = pointer
            .local
            .zip(self.color_doc_rect)
            .is_some_and(|(local, rect)| rect_contains(rect, local));
          if pointer.event.kind == MouseEventKind::Press && !inside {
            self.show_color_doc = false;
            ctx.request_render();
          }
          ctx.consume_pointer();
        }
        UnitEvent::FocusChanged { focused: false }
        | UnitEvent::RouteActiveChanged { active: false }
        | UnitEvent::Window(WindowEvent::FocusChanged { focused: false }) => {
          self.host.cancel_interactions(event.sequence, event.frame);
          self.clear_search_focus();
          ctx.request_render();
        }
        UnitEvent::OcclusionChanged { current, .. } if current.input_blocked => {
          self.host.cancel_interactions(event.sequence, event.frame);
          self.clear_search_focus();
          ctx.request_render();
        }
        UnitEvent::RouteActiveChanged { active: true } | UnitEvent::ViewportChanged { .. } => {
          ctx.request_render();
        }
        _ => {}
      }
      ctx.set_text_input_focus(false);
      return;
    }
    match &event.payload {
      UnitEvent::Action(action) if action.state == KeyState::Pressed => {
        if self.search.is_focused() {
          match action.action.as_str() {
            "key_bindings.switch_pane" => {
              self.clear_search_focus();
              self.pane = match self.pane {
                Pane::Left => Pane::Right,
                Pane::Right => Pane::Left,
              };
              ctx.request_render();
            }
            "key_bindings.list.back" => {
              self.clear_search_focus();
              ctx.request_render();
            }
            _ => {}
          }
          ctx.set_text_input_focus(self.search.is_focused());
          return;
        }
        match action.action.as_str() {
          "key_bindings.focus_up" | "key_bindings.focus_down" => {
            let delta = if action.action == "key_bindings.focus_up" {
              -1
            } else {
              1
            };
            match self.pane {
              Pane::Left => self.move_scope(delta),
              Pane::Right => {
                if delta < 0 {
                  self.table.move_up();
                } else {
                  self.table.move_down();
                }
              }
            }
            ctx.request_render();
          }
          "key_bindings.focus_left" | "key_bindings.focus_right" => {
            if self.pane == Pane::Right {
              if action.action == "key_bindings.focus_left" {
                self.table.move_left();
              } else {
                self.table.move_right();
              }
              ctx.request_render();
            }
          }
          "key_bindings.confirm" => {
            self.emit_record_stub(ctx, self.table.selected_cell());
            ctx.request_render();
          }
          "key_bindings.edit" => {
            // TODO(biz-keybindings-edit): Delete the selected key binding slot.
            let detail = self.edit_detail("delete");
            self.emit_edit_stub(ctx, detail);
            ctx.request_render();
          }
          "key_bindings.list.back" => self.handle_back(ctx),
          "key_bindings.switch_pane" => {
            self.pane = match self.pane {
              Pane::Left => Pane::Right,
              Pane::Right => Pane::Left,
            };
            ctx.request_render();
          }
          "key_bindings.search" if !action.modifiers.ctrl => self.focus_search(ctx),
          "key_bindings.order" => {
            self.ascending = !self.ascending;
            self.sync_scope_list(ctx.env());
            let index = self.scope_index();
            let _ = self.list_scroll.ensure_visible_y(index as u16, 1);
            ctx.request_render();
          }
          "key_bindings.sort" => {
            self.sort = self.sort.toggle();
            self.sync_scope_list(ctx.env());
            let index = self.scope_index();
            let _ = self.list_scroll.ensure_visible_y(index as u16, 1);
            ctx.request_render();
          }
          "key_bindings.color_doc" => {
            self.toggle_color_doc(ctx, event.sequence, event.frame);
          }
          _ => {}
        }
      }
      UnitEvent::Text(text_event) => {
        if self.search.is_focused() {
          let outcome = self.search.handle_text_event(text_event);
          self.handle_search_outcome(ctx, outcome);
        }
      }
      UnitEvent::Custom(HostEvent::ClipboardPasted(text)) => {
        if self.search.is_focused() {
          let outcome = self.search.paste(text);
          self.handle_search_outcome(ctx, outcome);
        }
      }
      UnitEvent::Pointer(pointer) => {
        let envelope = EventEnvelope::new(event.sequence, event.frame, pointer.event);
        let hits = self.host.handle_pointer(&envelope);
        let mut redraw = false;

        if pointer.event.kind == MouseEventKind::Press
          && pointer.event.button == Some(MouseButton::Left)
          && let Some(local) = pointer.local
          && let Some(layout) = self.last_layout.clone()
        {
          if rect_contains(layout.search, local) {
            // TextInput focuses itself from the hit event.
            self.pane = Pane::Left;
          } else if self.search.is_focused() {
            self.clear_search_focus();
            redraw = true;
          }
          if rect_contains(layout.table, local) {
            self.pane = Pane::Right;
          } else if rect_contains(layout.list, local) {
            self.pane = Pane::Left;
          }
        }
        if !self.scaffold.handle_hit_events(&hits).is_empty() {
          self.handle_back(ctx);
        }
        let search_outcome = self.search.handle_hit_events(&hits);
        if !search_outcome.actions.is_empty() || search_outcome.redraw {
          self.handle_search_outcome(ctx, search_outcome);
        }
        if !self.list_scroll.handle_hit_events(&hits).is_empty() {
          redraw = true;
        }
        for hit in &hits {
          if let HitAreaEvent::Click {
            id,
            button: MouseButton::Left,
            ..
          } = hit.payload
            && let Some(position) = self.list_areas.iter().position(|area| *area == id)
            && position < self.scope_rows.len()
          {
            self.select_scope_at(position);
            self.pane = Pane::Left;
            redraw = true;
          }
        }
        for table_event in self.table.handle_hit_events(&hits) {
          match table_event {
            DataTableEvent::Hovered { .. } | DataTableEvent::Scrolled(_) => redraw = true,
            DataTableEvent::Selected { .. } => {
              self.pane = Pane::Right;
              redraw = true;
            }
            DataTableEvent::Activated { row, col } => {
              self.pane = Pane::Right;
              if let Some(slot) = col
                && slot > 0
              {
                self.emit_record_stub(ctx, Some((row, slot)));
              }
              redraw = true;
            }
            DataTableEvent::SecondaryClicked { row, col } => {
              self.pane = Pane::Right;
              // TODO(biz-keybindings-edit): Open the key editing flow for this cell.
              let slot = col.unwrap_or(0);
              let detail = match self.binding_rows.get(row) {
                Some(binding) => format!("{} slot {}", binding.action, slot + 1),
                None => "binding".into(),
              };
              self.emit_edit_stub(ctx, detail);
              redraw = true;
            }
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
          self.sync_scope_list(ctx.env());
          self.table_dirty = true;
          changed = true;
        }
        if mask.contains(DomainMask::PACKAGES) || mask.contains(DomainMask::KEY_BINDINGS) {
          self.sync_data(ctx.env_mut());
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
        self.list_scroll.handle_hit_events(&releases);
        self.clear_search_focus();
        ctx.request_render();
      }
      UnitEvent::OcclusionChanged { current, .. } if current.input_blocked => {
        let releases = self.host.cancel_interactions(event.sequence, event.frame);
        self.list_scroll.handle_hit_events(&releases);
        self.clear_search_focus();
        ctx.request_render();
      }
      UnitEvent::Window(_) => ctx.request_render(),
      _ => {}
    }
    ctx.set_text_input_focus(self.search.is_focused());
  }

  fn render(
    &mut self,
    ctx: &mut HostContext<'_>,
    surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    let viewport = surface.viewport;
    if viewport.width == 0 || viewport.height == 0 {
      return None;
    }
    if self.table_dirty {
      self.sync_table(ctx.env());
      self.table_dirty = false;
    }
    let env = ctx.env();
    let scaffold_spec = PageScaffoldSpec::new(t(env, "key_bindings", "key_bindings.title"))
      .with_footer_hints(
        [
          "key_bindings.action.select",
          "key_bindings.action.confirm",
          "key_bindings.action.list.back",
          "key_bindings.action.switch_panel",
          "key_bindings.action.search_back",
        ]
        .into_iter()
        .map(|key| t(env, "key_bindings", key))
        .collect(),
      )
      .with_footer_params(Some(RichTextParams::from_action_map(
        &Self::action_map(),
        "key_bindings.",
      )))
      .with_body_padding(2, 1);
    let sort_title = t(
      env,
      "key_bindings_game",
      "key_bindings_game.list.sort.title",
    );
    let sort_conflict = t(
      env,
      "key_bindings_game",
      "key_bindings_game.list.sort.conflict",
    );
    let order_label = t(
      env,
      "key_bindings_game",
      if self.ascending {
        "key_bindings_game.list.order.ascending"
      } else {
        "key_bindings_game.list.order.descending"
      },
    );
    let sort_label = RichTextService::new().visible_text(
      if self.sort == ScopeSort::Title {
        &sort_title
      } else {
        &sort_conflict
      },
      TextMode::Auto,
      None,
    );
    let order_label = RichTextService::new().visible_text(&order_label, TextMode::Auto, None);
    let sort_bar = format!("{sort_label}  {order_label}");
    let color_doc = self.color_doc_view(
      env,
      Size {
        width: viewport.width,
        height: viewport.height,
      },
    );
    self.color_doc_rect = color_doc.as_ref().map(|view| view.rect);
    let selected_scope_index = self.scope_index();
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
      let content_height = body.height.saturating_sub(button_height);
      if body.width > 0 && body.height > 0 {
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
          y: body.y,
          width: body.width,
          height: content_height,
        };
        let (left, right) = split_columns(content_rect, rtl);
        let search_height = u16::from(left.height > 0);
        let sort_height = u16::from(left.height > search_height);
        let list_height = left
          .height
          .saturating_sub(search_height)
          .saturating_sub(sort_height);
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
        if search_height > 0 {
          cursor = self
            .search
            .render(&mut self.host, &mut render, layer, search_rect);
        }
        if sort_height > 0 {
          let mut draw = DrawTextParams::new(sort_rect.x, sort_rect.y, sort_bar.clone());
          draw.text_mode = TextMode::Plain;
          draw.text_direction = render.text_direction;
          draw.wrap_mode = TextWrapMode::None;
          draw.max_width = Some(sort_rect.width);
          draw.max_height = Some(1);
          render.render.draw_text(render.layers, layer, &draw);
        }
        if list_rect.width > 0 && list_rect.height > 0 && !self.scope_rows.is_empty() {
          let content_size = Size {
            width: list_rect.width,
            height: u16::try_from(self.scope_rows.len()).unwrap_or(u16::MAX),
          };
          let frame = self.list_scroll.begin_frame(
            &mut self.host,
            &mut render,
            layer,
            list_rect,
            content_size,
            1,
          );
          let row_count = self.scope_rows.len();
          if self.list_areas.len() < row_count {
            while self.list_areas.len() < row_count {
              self
                .list_areas
                .push(self.host.hit_areas_mut().create(HitAreaOptions::default()));
            }
          } else {
            while self.list_areas.len() > row_count {
              if let Some(id) = self.list_areas.pop() {
                self.host.hit_areas_mut().remove(id);
              }
            }
          }
          for (index, row) in self
            .scope_rows
            .iter()
            .take(usize::from(content_size.height))
            .enumerate()
          {
            // TODO(biz-keybindings-record): Highlight shared or conflicting scopes in a later pass.
            let selected = index == selected_scope_index;
            let marker = if selected { "❯ " } else { "  " };
            let mut draw = DrawTextParams::new(0, index as u16, format!("{marker}{}", row.title));
            draw.text_mode = TextMode::Plain;
            draw.text_direction = render.text_direction;
            draw.wrap_mode = TextWrapMode::None;
            draw.max_width = Some(content_size.width);
            draw.max_height = Some(1);
            draw.fg = selected.then_some(TextColor::Terminal(TerminalColor::BrightCyan));
            render
              .render
              .draw_text(render.layers, frame.content_layer, &draw);
            if let Some(id) = self.list_areas.get(index) {
              let _ = self.host.hit_areas_mut().register_rect(
                *id,
                frame.content_layer,
                Rect {
                  x: 0,
                  y: index as u16,
                  width: list_rect.width,
                  height: 1,
                },
                render.layers,
              );
            }
          }
          self
            .list_scroll
            .register_wheel_area(&mut self.host, render.layers);
        } else {
          self.list_scroll.release_layer(render.layers);
        }
        if right.width > 0 && right.height > 0 {
          self.table.render(&mut self.host, &mut render, layer, right);
        }
        if let Some(view) = &color_doc {
          let mut spec = ChildSliceSpec::new(layer, view.rect);
          spec.order = 30;
          spec.opaque = true;
          spec.background = Some(TextColor::Terminal(TerminalColor::Black));
          let overlay = render.ensure_child_slice(self.color_doc_slice, spec);
          self.color_doc_slice = Some(overlay);
          render.layers.clear_layer(overlay);
          let fill = TextStyle {
            foreground: Some(TextColor::Terminal(TerminalColor::White)),
            background: Some(TextColor::Terminal(TerminalColor::Black)),
            ..Default::default()
          };
          render.render.draw_filled_rect_styled(
            render.layers,
            overlay,
            0,
            0,
            view.rect.width,
            view.rect.height,
            ' ',
            fill,
          );
          if view.rect.width >= 4 && view.rect.height >= 2 {
            render.render.draw_border_rect(
              render.layers,
              overlay,
              0,
              0,
              view.rect.width,
              view.rect.height,
              &BorderStyle::Line,
              Some(TextColor::Terminal(TerminalColor::White)),
              None,
              Some(TextColor::Terminal(TerminalColor::Black)),
              None,
            );
            for (index, line) in view.lines.iter().enumerate() {
              let row_y = 1u16.saturating_add(index as u16);
              if row_y >= view.rect.height.saturating_sub(1) {
                break;
              }
              let mut draw = DrawTextParams::new(2, row_y, line.clone());
              draw.text_mode = TextMode::Auto;
              draw.text_direction = render.text_direction;
              draw.wrap_mode = TextWrapMode::None;
              draw.max_width = Some(view.rect.width.saturating_sub(4));
              draw.max_height = Some(1);
              render.render.draw_text(render.layers, overlay, &draw);
            }
          }
        } else if let Some(slice) = self.color_doc_slice.take() {
          render.layers.remove_layer(slice);
        }
        self.last_layout = Some(KeyBindingsLayout {
          search: search_rect,
          list: list_rect,
          table: right,
        });
      }
      let _ = self
        .host
        .end_render(EventSeq(next_event_seq()), render.frame_number);
    });
    cursor.map(|(x, y)| CursorAnchor::Local { x, y })
  }

  fn exit(&mut self, _ctx: &mut HostContext<'_>) {
    self.scaffold.dispose(&mut self.host);
    self.search.dispose(&mut self.host);
    self.table.dispose(&mut self.host);
    self.buttons.dispose(&mut self.host);
    self.list_scroll.dispose(&mut self.host);
    // AppShell removes the unit's layer group, including the retained list slice.
    for id in self.list_areas.drain(..) {
      self.host.hit_areas_mut().remove(id);
    }
  }
}

impl KeyBindingsUnit {
  fn action_map() -> [ActionMapEntry; 12] {
    [
      (
        "key_bindings.focus_up",
        "up",
        "Select previous scope or row",
      ),
      (
        "key_bindings.focus_down",
        "down",
        "Select next scope or row",
      ),
      (
        "key_bindings.focus_left",
        "left",
        "Select previous key slot",
      ),
      ("key_bindings.focus_right", "right", "Select next key slot"),
      ("key_bindings.confirm", "enter", "Record selected binding"),
      ("key_bindings.list.back", "esc", "Back"),
      ("key_bindings.switch_pane", "tab", "Switch pane"),
      ("key_bindings.search", "c", "Focus search"),
      ("key_bindings.order", "z", "Toggle sort order"),
      ("key_bindings.sort", "x", "Cycle scope sort"),
      ("key_bindings.color_doc", "f", "Toggle color legend"),
      ("key_bindings.edit", "del", "Edit selected binding"),
    ]
    .map(|(action, key, description)| ActionMapEntry {
      action: action.into(),
      description: description.into(),
      keys: if action == "key_bindings.edit" {
        vec![vec!["del".into()], vec!["backspace".into()]]
      } else {
        vec![vec![key.into()]]
      },
      priority: 0,
    })
  }

  fn default_global_patterns(action: &str) -> Vec<Vec<String>> {
    GLOBAL_DEFAULTS
      .iter()
      .find(|(name, _)| *name == action)
      .map(|(_, keys)| {
        vec![
          keys
            .iter()
            .map(|key| (*key).to_string())
            .collect::<Vec<_>>(),
        ]
      })
      .unwrap_or_default()
  }

  fn resolved_global_keys(&self, env: &HostEnv, action: &str) -> Vec<Vec<String>> {
    if let Some(keys) = env.host_keys.key_actions.get(action) {
      return keys.clone();
    }
    self
      .profile
      .user
      .global
      .get(action)
      .cloned()
      .or_else(|| {
        self
          .profile
          .default
          .global
          .get(action)
          .filter(|keys| !keys.is_empty())
          .cloned()
      })
      .unwrap_or_else(|| Self::default_global_patterns(action))
  }

  fn resolved_game_keys(
    &self,
    game: &PackageInfo,
    action: &str,
    fallback: &[Vec<String>],
    locked: bool,
  ) -> Vec<Vec<String>> {
    if locked {
      return fallback.to_vec();
    }
    self
      .profile
      .user
      .games
      .get(&game.id.storage_key())
      .and_then(|actions| actions.get(action))
      .cloned()
      .unwrap_or_else(|| fallback.to_vec())
  }

  fn package_visible_text(text: &str) -> String {
    RichTextService::new().visible_text(text, TextMode::Auto, None)
  }

  fn binding_keys(keys: &[Vec<String>], slot: usize) -> String {
    keys
      .get(slot)
      .map(|pattern| format_trigger_display(std::slice::from_ref(pattern)))
      .unwrap_or_default()
  }

  fn normalize_pattern(pattern: &[String]) -> Vec<String> {
    let mut normalized = pattern
      .iter()
      .map(|token| token.trim().to_ascii_lowercase())
      .collect::<Vec<_>>();
    normalized.sort();
    normalized
  }

  fn game_conflict_count(&self, env: &HostEnv, game: &PackageInfo) -> usize {
    let Some(config) = &game.game else {
      return 0;
    };
    let mut counts: HashMap<Vec<String>, usize> = HashMap::new();
    let mut global_patterns: HashSet<Vec<String>> = HashSet::new();
    for (action, _) in GLOBAL_DEFAULTS {
      for pattern in self.resolved_global_keys(env, action) {
        let normalized = Self::normalize_pattern(&pattern);
        global_patterns.insert(normalized.clone());
        *counts.entry(normalized).or_default() += 1;
      }
    }
    let mut action_patterns = Vec::new();
    for (action, config) in &config.actions {
      let keys = self.resolved_game_keys(game, action, &config.keys, config.lock);
      let patterns = keys
        .iter()
        .map(|pattern| Self::normalize_pattern(pattern))
        .collect::<Vec<_>>();
      for pattern in &patterns {
        *counts.entry(pattern.clone()).or_default() += 1;
      }
      action_patterns.push(patterns);
    }
    action_patterns
      .into_iter()
      .filter(|patterns| {
        patterns.iter().any(|pattern| {
          counts.get(pattern).copied().unwrap_or(0) > 1 || global_patterns.contains(pattern)
        })
      })
      .count()
  }

  fn sync_scope_list(&mut self, env: &HostEnv) {
    let global_raw = t(env, "key_bindings", "key_bindings.global_entry");
    let global_title = RichTextService::new().visible_text(&global_raw, TextMode::Auto, None);
    let query = self.search.text().trim().to_lowercase();
    let mut games = self
      .games
      .iter()
      .filter_map(|info| {
        let game = info.game.as_ref()?;
        let raw_title = if game.name.is_empty() {
          info.display.title.as_str()
        } else {
          game.name.as_str()
        };
        let title = Self::package_visible_text(raw_title);
        if !query.is_empty()
          && !title.to_lowercase().contains(&query)
          && !info.mod_id.to_lowercase().contains(&query)
        {
          return None;
        }
        Some(ScopeRow {
          selection: ScopeSelection::Game(info.id.clone()),
          title,
          conflict: self.game_conflict_count(env, info),
        })
      })
      .collect::<Vec<_>>();
    let ascending = self.ascending;
    let sort = self.sort;
    games.sort_by(|a, b| {
      let ordering = match sort {
        ScopeSort::Title => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
        ScopeSort::Conflict => a.conflict.cmp(&b.conflict),
      };
      let ordering = if ascending {
        ordering
      } else {
        ordering.reverse()
      };
      ordering.then_with(|| a.title.cmp(&b.title))
    });
    let mut rows = Vec::with_capacity(games.len() + 1);
    rows.push(ScopeRow {
      selection: ScopeSelection::Global,
      title: global_title,
      conflict: 0,
    });
    rows.extend(games);
    self.scope_rows = rows;
    if !self
      .scope_rows
      .iter()
      .any(|row| row.selection == self.selected_scope)
    {
      self.selected_scope = ScopeSelection::Global;
      self.table_dirty = true;
    }
  }

  fn sync_data(&mut self, env: &mut HostEnv) {
    let profile = env.storage.read_key_bindings_profile(&mut env.log);
    self.profile = profile;
    self.games = env.package.games();
    self.sync_scope_list(env);
    self.table_dirty = true;
  }

  fn global_binding_rows(&self, env: &HostEnv) -> Vec<BindingRow> {
    GLOBAL_DEFAULTS
      .iter()
      .map(|(action, _)| {
        let label = t(env, "host_key", action);
        BindingRow {
          action: (*action).to_string(),
          label: RichTextService::new().visible_text(&label, TextMode::Auto, None),
          keys: self.resolved_global_keys(env, action),
          enabled: true,
        }
      })
      .collect()
  }

  fn game_binding_rows(&self, id: &PackageId) -> Vec<BindingRow> {
    let Some(game) = self.games.iter().find(|info| &info.id == id) else {
      return Vec::new();
    };
    let Some(config) = &game.game else {
      return Vec::new();
    };
    let mut order = config.action_order.clone();
    let mut remaining = config
      .actions
      .keys()
      .filter(|action| !order.contains(action))
      .cloned()
      .collect::<Vec<_>>();
    remaining.sort();
    order.extend(remaining);
    order
      .into_iter()
      .filter_map(|action| {
        let config = config.actions.get(&action)?;
        let label = if config.description.trim().is_empty() {
          action.clone()
        } else {
          RichTextService::new().visible_text(&config.description, TextMode::Auto, None)
        };
        Some(BindingRow {
          action: action.clone(),
          label,
          keys: self.resolved_game_keys(game, &action, &config.keys, config.lock),
          enabled: !config.lock,
        })
      })
      .collect()
  }

  fn sync_table(&mut self, env: &HostEnv) {
    let selected = self.selected_scope.clone();
    let namespace = match selected {
      ScopeSelection::Global => "key_bindings_global",
      ScopeSelection::Game(_) => "key_bindings_game",
    };
    let columns = vec![
      DataTableColumn::new(
        t(env, namespace, &format!("{namespace}.action")),
        ColumnWidth::Weight(40),
      ),
      DataTableColumn::new(
        t(env, namespace, &format!("{namespace}.key1")),
        ColumnWidth::Weight(30),
      ),
      DataTableColumn::new(
        t(env, namespace, &format!("{namespace}.key2")),
        ColumnWidth::Weight(30),
      ),
    ];
    let binding_rows = match &selected {
      ScopeSelection::Global => self.global_binding_rows(env),
      ScopeSelection::Game(id) => self.game_binding_rows(id),
    };
    let rows = binding_rows
      .iter()
      .map(|row| {
        let mut table_row = DataTableRow::new([
          row.label.clone(),
          Self::binding_keys(&row.keys, 0),
          Self::binding_keys(&row.keys, 1),
        ]);
        table_row.enabled = row.enabled;
        table_row
      })
      .collect::<Vec<_>>();
    self.table.set_columns(&mut self.host, columns);
    self.table.set_rows(&mut self.host, rows);
    self.binding_rows = binding_rows;
  }

  fn sync_static_labels(&mut self, env: &HostEnv) {
    let label = |key| t(env, "key_bindings", key);
    self.buttons.set_buttons(
      &mut self.host,
      vec![
        ActionButton::new(label("key_bindings.button.record")),
        ActionButton::new(label("key_bindings.button.clear")),
        ActionButton::new(label("key_bindings.button.reset_row")),
        ActionButton::new(label("key_bindings.button.reset_scope")),
        ActionButton::new(label("key_bindings.button.color_doc")),
      ],
    );
  }

  fn scope_index(&self) -> usize {
    self
      .scope_rows
      .iter()
      .position(|row| row.selection == self.selected_scope)
      .unwrap_or(0)
  }

  fn select_scope_at(&mut self, index: usize) {
    let Some(row) = self.scope_rows.get(index) else {
      return;
    };
    if self.selected_scope != row.selection {
      self.selected_scope = row.selection.clone();
      self.table_dirty = true;
      self.binding_rows.clear();
    }
    let _ = self.list_scroll.ensure_visible_y(index as u16, 1);
  }

  fn move_scope(&mut self, delta: isize) {
    if self.scope_rows.is_empty() {
      return;
    }
    let current = self.scope_index();
    let next = if delta < 0 {
      if current == 0 {
        self.scope_rows.len() - 1
      } else {
        current - 1
      }
    } else {
      (current + 1) % self.scope_rows.len()
    };
    self.select_scope_at(next);
  }

  fn clear_search_focus(&mut self) {
    let _ = self.search.set_focused(false);
  }

  fn focus_search(&mut self, ctx: &mut HostContext<'_>) {
    let _ = self.search.set_focused(true);
    self.pane = Pane::Left;
    ctx.suppress_text_this_frame();
    ctx.request_render();
  }

  fn emit_record_stub(&self, ctx: &mut HostContext<'_>, cell: Option<(usize, usize)>) {
    let detail = match cell {
      Some((row, slot)) => {
        let action = self
          .binding_rows
          .get(row)
          .map(|row| row.action.as_str())
          .unwrap_or("binding");
        format!("{action}: slot {}", slot + 1)
      }
      None => "no binding selected".to_string(),
    };
    ctx.emit_command(HostCommand::ShowStubToast {
      todo_tag: "TODO(biz-keybindings-record)",
      detail,
    });
  }

  fn emit_edit_stub(&self, ctx: &mut HostContext<'_>, detail: String) {
    ctx.emit_command(HostCommand::ShowStubToast {
      todo_tag: "TODO(biz-keybindings-edit)",
      detail,
    });
  }

  fn edit_detail(&self, prefix: &str) -> String {
    match self.table.selected_cell() {
      Some((row, slot)) => {
        let action = self
          .binding_rows
          .get(row)
          .map(|row| row.action.as_str())
          .unwrap_or("binding");
        format!("{prefix} {action} slot {}", slot + 1)
      }
      None => prefix.to_string(),
    }
  }

  fn toggle_color_doc(&mut self, ctx: &mut HostContext<'_>, seq: EventSeq, frame: u64) {
    self.show_color_doc = !self.show_color_doc;
    if self.show_color_doc {
      self.host.cancel_interactions(seq, frame);
    }
    ctx.request_render();
  }

  fn activate_button(&mut self, ctx: &mut HostContext<'_>, index: usize) {
    let cell = self.table.selected_cell();
    match index {
      BUTTON_RECORD => {
        // TODO(biz-keybindings-record): Start key capture and validate the recorded binding.
        self.emit_record_stub(ctx, cell);
      }
      BUTTON_CLEAR => {
        // TODO(biz-keybindings-edit): Clear the selected key binding slot.
        let detail = self.edit_detail("clear");
        self.emit_edit_stub(ctx, detail);
      }
      BUTTON_RESET_ROW => {
        // TODO(biz-keybindings-edit): Reset the selected action row to defaults.
        let detail = self.edit_detail("reset row");
        self.emit_edit_stub(ctx, detail);
      }
      BUTTON_RESET_SCOPE => {
        // TODO(biz-keybindings-edit): Reset every binding in the current scope.
        let detail = self.edit_detail("reset scope");
        self.emit_edit_stub(ctx, detail);
      }
      BUTTON_COLOR_DOC => {
        self.show_color_doc = !self.show_color_doc;
        if self.show_color_doc {
          self.host.cancel_interactions(EventSeq(0), 0);
        }
      }
      _ => {}
    }
    ctx.request_render();
  }

  fn handle_back(&mut self, ctx: &mut HostContext<'_>) {
    if self.show_color_doc {
      self.show_color_doc = false;
      ctx.request_render();
    } else if self.search.is_focused() {
      self.clear_search_focus();
      ctx.request_render();
    } else {
      // TODO(biz-keybindings-save): Validate edited bindings before saving.
      // TODO(biz-keybindings-persist-reload): Reload persisted key bindings when returning.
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
          self.clear_search_focus();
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
        TextInputAction::Focused | TextInputAction::Blurred => redraw = true,
      }
    }
    if filter_changed {
      self.sync_scope_list(ctx.env());
      let index = self.scope_index();
      let _ = self.list_scroll.ensure_visible_y(index as u16, 1);
    }
    if redraw {
      ctx.request_render();
    }
  }

  fn color_doc_view(&self, env: &HostEnv, viewport: Size) -> Option<ColorDocView> {
    if !self.show_color_doc || viewport.width == 0 || viewport.height == 0 {
      return None;
    }
    let namespace = match self.selected_scope {
      ScopeSelection::Global => "key_bindings_global",
      ScopeSelection::Game(_) => "key_bindings_game",
    };
    let lines = ["yellow", "gray", "composite", "priority", "shared"]
      .into_iter()
      .map(|suffix| t(env, namespace, &format!("{namespace}.color_doc.{suffix}")))
      .collect::<Vec<_>>();
    let max_width = lines
      .iter()
      .map(|line| measure_text_width(line, None))
      .max()
      .unwrap_or(0);
    let width = max_width.saturating_add(4).min(viewport.width);
    let height = (lines.len() as u16).saturating_add(2).min(viewport.height);
    if width == 0 || height == 0 {
      return None;
    }
    let x = viewport.width.saturating_sub(width) / 2;
    let y = viewport.height.saturating_sub(height) / 2;
    Some(ColorDocView {
      rect: Rect {
        x,
        y,
        width,
        height,
      },
      lines,
    })
  }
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

#[cfg(test)]
mod tests {
  use std::collections::BTreeMap;
  use std::path::Path;
  use std::time::{Duration, Instant};

  use super::*;
  use crate::host_engine::app::EngineServices;
  use crate::host_engine::app::host::{HostRegions, HostShell, close_scene, spawn};
  use crate::host_engine::services::app_shell::{ShellServices, UnitId};
  use crate::host_engine::services::ui::TextInputEvent;
  use crate::host_engine::services::{
    FrameService, FunnelInputEvent, InputBackendKind, InputFrameEvent, Key, KeyTransition,
    KeyTransitionKind, ModifiersState, PackageSource, PackageType, Sequenced, next_event_seq,
  };

  fn install_game(root: &Path, source: &str, id: &str, title: &str, actions: &str) {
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
      format!(r#"{{"title":"{title}","description":"Description","author":"Tester"}}"#),
    )
    .unwrap();
    std::fs::write(
      dir.join("game.json"),
      format!(
        r#"{{"name":"{title}","detail":"Detail","command":"{id}","entry":"main","target_fps":60,"language":["en_us"]}}"#
      ),
    )
    .unwrap();
    std::fs::write(dir.join("actions.json"), actions).unwrap();
  }

  fn with_key_bindings(
    setup: impl FnOnce(&mut EngineServices, &Path),
    test: impl FnOnce(&mut EngineServices, &mut HostShell, UnitId, Instant),
  ) {
    let root = std::env::temp_dir().join(format!(
      "tg-key-bindings-unit-{}-{}",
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
      KeyBindingsUnit::spec(regions.main_slot),
      KeyBindingsUnit::new(),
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
    events: &[Sequenced<InputFrameEvent>],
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

  fn text_frame(event: TextInputEvent) -> Sequenced<InputFrameEvent> {
    Sequenced {
      seq: EventSeq(next_event_seq()),
      event: InputFrameEvent::Text(event),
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

  fn group_text(services: &EngineServices, shell: &HostShell, id: UnitId) -> String {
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

  #[test]
  fn global_scope_is_pinned_with_host_defaults_and_color_legend() {
    with_key_bindings(
      |_, _| {},
      |services, shell, id, now| {
        step(services, shell, now);
        let text = group_text(services, shell, id);
        let global_entry = RichTextService::new().visible_text(
          &t(&services.env, "key_bindings", "key_bindings.global_entry"),
          TextMode::Auto,
          None,
        );
        assert!(text.contains(&global_entry));
        for action in [
          "host_key.copy_mode",
          "host_key.screensaver",
          "host_key.force_stop",
          "host_key.top_toolbar",
          "host_key.top_toolbar.switch",
        ] {
          let label = RichTextService::new().visible_text(
            &t(&services.env, "host_key", action),
            TextMode::Auto,
            None,
          );
          assert!(text.contains(&label), "missing global action {label:?}");
        }
        let expected_key = format_trigger_display(&[vec!["f1".to_string()]]);
        assert!(text.contains(&expected_key));
        assert_eq!(
          KeyBindingsUnit::binding_keys(&[vec!["f5".into(), "q".into()]], 0),
          format_trigger_display(&[vec!["f5".into(), "q".into()]])
        );

        let outcome = tap_key(
          services,
          shell,
          now + Duration::from_millis(10),
          Key::F,
          ModifiersState::default(),
        );
        assert!(outcome.commands.is_empty());
        let text = group_text(services, shell, id);
        let legend = RichTextService::new().visible_text(
          &t(
            &services.env,
            "key_bindings_global",
            "key_bindings_global.color_doc.yellow",
          ),
          TextMode::Auto,
          None,
        );
        assert!(text.contains(&legend));

        let outcome = tap_key(
          services,
          shell,
          now + Duration::from_millis(20),
          Key::Esc,
          ModifiersState::default(),
        );
        assert!(outcome.commands.is_empty());
        assert!(!group_text(services, shell, id).contains(&legend));
        assert!(shell.contains(id));

        let outcome = tap_key(
          services,
          shell,
          now + Duration::from_millis(30),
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
  fn game_scope_skips_locked_rows_and_records_or_edits_selected_cells() {
    with_key_bindings(
      |_, root| {
        install_game(
          root,
          "data/mod/game",
          "alpha",
          "Alpha Game",
          r#"{"move_up":{"description":"Move up","keys":[["w"],["up"]]},"quit":{"description":"Quit","keys":[["q"]],"lock":true}}"#,
        );
      },
      |services, shell, id, now| {
        step(services, shell, now);
        tap_key(
          services,
          shell,
          now + Duration::from_millis(10),
          Key::Tab,
          ModifiersState::default(),
        );
        let outcome = tap_key(
          services,
          shell,
          now + Duration::from_millis(20),
          Key::Down,
          ModifiersState::default(),
        );
        assert!(outcome.commands.is_empty());
        tap_key(
          services,
          shell,
          now + Duration::from_millis(30),
          Key::Tab,
          ModifiersState::default(),
        );
        let text = group_text(services, shell, id);
        assert!(text.contains("Alpha Game"));
        assert!(text.contains("Move up"));
        assert!(text.contains("Quit"));

        let outcome = tap_key(
          services,
          shell,
          now + Duration::from_millis(40),
          Key::Enter,
          ModifiersState::default(),
        );
        let record = outcome
          .commands
          .iter()
          .find_map(|(_, command)| match command {
            HostCommand::ShowStubToast { todo_tag, detail } => Some((*todo_tag, detail.clone())),
            _ => None,
          })
          .expect("record stub toast");
        assert_eq!(record.0, "TODO(biz-keybindings-record)");
        assert!(record.1.contains("move_up"));

        let outcome = tap_key(
          services,
          shell,
          now + Duration::from_millis(50),
          Key::Right,
          ModifiersState::default(),
        );
        assert!(outcome.commands.is_empty());
        let outcome = tap_key(
          services,
          shell,
          now + Duration::from_millis(60),
          Key::Enter,
          ModifiersState::default(),
        );
        let record = outcome
          .commands
          .iter()
          .find_map(|(_, command)| match command {
            HostCommand::ShowStubToast { todo_tag, detail } => Some((*todo_tag, detail.clone())),
            _ => None,
          })
          .expect("slot record stub toast");
        assert_eq!(record.0, "TODO(biz-keybindings-record)");
        assert!(record.1.contains("slot 2"));

        let outcome = tap_key(
          services,
          shell,
          now + Duration::from_millis(70),
          Key::Down,
          ModifiersState::default(),
        );
        assert!(outcome.commands.is_empty());
        let outcome = tap_key(
          services,
          shell,
          now + Duration::from_millis(80),
          Key::Delete,
          ModifiersState::default(),
        );
        let edit = outcome
          .commands
          .iter()
          .find_map(|(_, command)| match command {
            HostCommand::ShowStubToast { todo_tag, detail } => Some((*todo_tag, detail.clone())),
            _ => None,
          })
          .expect("edit stub toast");
        assert_eq!(edit.0, "TODO(biz-keybindings-edit)");
        assert!(edit.1.contains("move_up"));

        let outcome = tap_key(
          services,
          shell,
          now + Duration::from_millis(90),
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
  fn profile_bindings_search_sort_and_game_color_legend_follow_selection() {
    with_key_bindings(
      |services, root| {
        install_game(
          root,
          "data/mod/game",
          "alpha",
          "Alpha Game",
          r#"{"move_up":{"description":"Move up","keys":[["w"],["up"]]}}"#,
        );
        install_game(
          root,
          "data/mod/game",
          "beta",
          "Beta Game",
          r#"{"move_up":{"description":"Move up","keys":[["w"],["up"]]}}"#,
        );
        services
          .env
          .package
          .scan_all(root, &mut services.env.log, "en_us", "missing: {key}");
        let mut profile = KeyBindingsProfile::default();
        profile
          .user
          .global
          .insert("host_key.force_stop".into(), vec![vec!["f9".into()]]);
        let alpha_id = PackageId::new(PackageSource::Mod, PackageType::Game, "alpha").unwrap();
        profile.user.games.insert(
          alpha_id.storage_key(),
          BTreeMap::from([("move_up".to_string(), vec![vec!["x".to_string()]])]),
        );
        services
          .env
          .storage
          .write_key_bindings_profile(&profile, &mut services.env.log)
          .unwrap();
      },
      |services, shell, id, now| {
        step(services, shell, now);
        let text = group_text(services, shell, id);
        let f9 = format_trigger_display(&[vec!["f9".to_string()]]);
        assert!(text.contains(&f9));
        assert!(text.contains("Alpha Game"));
        assert!(text.contains("Beta Game"));

        let outcome = tap_key(
          services,
          shell,
          now + Duration::from_millis(10),
          Key::C,
          ModifiersState::default(),
        );
        assert!(outcome.commands.is_empty());
        assert!(outcome.text_input_active && !outcome.ime_locked);
        step_with_events(
          services,
          shell,
          now + Duration::from_millis(20),
          &[text_frame(TextInputEvent::Commit {
            text: "alpha".into(),
            is_paste: false,
          })],
        );
        let text = group_text(services, shell, id);
        assert!(text.contains("Alpha Game"));
        assert!(!text.contains("Beta Game"));

        let outcome = tap_key(
          services,
          shell,
          now + Duration::from_millis(30),
          Key::Esc,
          ModifiersState::default(),
        );
        assert!(!outcome.text_input_active && outcome.ime_locked);
        tap_key(
          services,
          shell,
          now + Duration::from_millis(40),
          Key::Down,
          ModifiersState::default(),
        );
        let text = group_text(services, shell, id);
        assert!(text.contains("Move up"));
        let x = format_trigger_display(&[vec!["x".to_string()]]);
        assert!(text.contains(&x));

        tap_key(
          services,
          shell,
          now + Duration::from_millis(50),
          Key::F,
          ModifiersState::default(),
        );
        let legend = RichTextService::new().visible_text(
          &t(
            &services.env,
            "key_bindings_game",
            "key_bindings_game.color_doc.yellow",
          ),
          TextMode::Auto,
          None,
        );
        assert!(group_text(services, shell, id).contains(&legend));
        tap_key(
          services,
          shell,
          now + Duration::from_millis(60),
          Key::Esc,
          ModifiersState::default(),
        );
        assert!(!group_text(services, shell, id).contains(&legend));
      },
    );
  }

  #[test]
  fn small_viewport_renders_color_legend_without_panicking() {
    with_key_bindings(
      |_, _| {},
      |services, shell, _id, now| {
        for (width, height) in [(10, 4), (4, 2), (1, 1)] {
          services.layout.resize_physical(width, height);
          let outcome = step(services, shell, now);
          assert!(outcome.commands.is_empty());
        }
        tap_key(
          services,
          shell,
          now + Duration::from_millis(10),
          Key::F,
          ModifiersState::default(),
        );
        let outcome = step(services, shell, now + Duration::from_millis(20));
        assert!(outcome.commands.is_empty());
      },
    );
  }
}
