//! Edit the session screensaver rotation.

use std::cmp::Ordering;

use crate::host_engine::app::host::{
  DomainMask, HostCommand, HostContext, HostEnv, HostEvent, on_demand,
};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, OcclusionScope, RenderSurface, UnitEvent, UnitSpec,
};
use crate::host_engine::services::ui::{
  ActionButton, ActionButtonTone, ButtonRow, ButtonRowEvent, HitAreaEvent, HitAreaId, PageScaffold,
  PageScaffoldEvent, PageScaffoldSpec, ScrollView, ScrollViewEvent, ScrollViewOptions,
  ScrollViewStyle, TextInput, TextInputAction, TextInputMode, TextInputOptions, TextInputStyle,
  TextWrapMode, UiHost, UiRenderContext,
};
use crate::host_engine::services::{
  ActionMapEntry, DrawTextParams, EventEnvelope, EventSeq, KeyState, LayerBand, LayerId, PackageId,
  PackageListEntry, PackageSource, Rect, RichTextParams, Size, TerminalColor, TextColor,
  TextDirection, TextMode, ViewportId, WindowEvent, measure_draw_text_size, next_event_seq,
};

use super::page::{host_render_context, register_action_map, t};

const UP: &str = "screensaver_list.focus_up.move_up";
const DOWN: &str = "screensaver_list.focus_down.move_down";
const SCROLL_UP: &str = "screensaver_list.scroll_up";
const SCROLL_DOWN: &str = "screensaver_list.scroll_down";
const CONFIRM: &str = "screensaver_list.confirm";
const CANCEL: &str = "screensaver_list.back";
const LOCK: &str = "screensaver_list.lock_unlock";
const ORDER: &str = "screensaver_list.order";
const SORT: &str = "screensaver_list.sort";
const SEARCH: &str = "screensaver_list.search";
const SWITCH: &str = "screensaver_list.switch";
const SWITCH_PREVIOUS: &str = "screensaver_list.switch_previous";
const ADD_REMOVE: usize = 0;
const MOVE_UP: usize = 1;
const MOVE_DOWN: usize = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ActiveList {
  #[default]
  Available,
  Rotation,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SortField {
  #[default]
  Name,
  Source,
}

struct ListPane<'a> {
  bounds: Rect,
  side: ActiveList,
  active: ActiveList,
  locked: bool,
  selected: usize,
  official_badge: &'a str,
  mod_badge: &'a str,
  empty_label: &'a str,
}

/// Choose available screensavers and arrange the session playback queue.
pub(crate) struct ScreensaverListUnit {
  host: UiHost,
  page: PageScaffold,
  search: TextInput,
  buttons: ButtonRow,
  available_scroll: ScrollView,
  rotation_scroll: ScrollView,
  available_header: HitAreaId,
  rotation_header: HitAreaId,
  order_area: HitAreaId,
  sort_area: HitAreaId,
  available_areas: Vec<HitAreaId>,
  rotation_areas: Vec<HitAreaId>,
  entries: Vec<PackageListEntry>,
  enabled_order: Vec<PackageId>,
  search_text: String,
  search_snapshot: String,
  available_selected: usize,
  rotation_selected: usize,
  active: ActiveList,
  locked: bool,
  ascending: bool,
  sort_field: SortField,
  initialized: bool,
}

impl ScreensaverListUnit {
  /// Create the screensaver list unit.
  pub(crate) fn new() -> Self {
    let mut host = UiHost::new();
    let page = PageScaffold::new(&mut host);
    let search = TextInput::new(
      &mut host,
      TextInputOptions::default(),
      TextInputStyle::default(),
    );
    let buttons = ButtonRow::new(&mut host, Vec::new(), Default::default());
    let available_scroll = ScrollView::new(
      &mut host,
      ScrollViewOptions::default(),
      ScrollViewStyle::default(),
    );
    let rotation_scroll = ScrollView::new(
      &mut host,
      ScrollViewOptions::default(),
      ScrollViewStyle::default(),
    );
    let available_header = host.hit_areas_mut().create(Default::default());
    let rotation_header = host.hit_areas_mut().create(Default::default());
    let order_area = host.hit_areas_mut().create(Default::default());
    let sort_area = host.hit_areas_mut().create(Default::default());
    Self {
      host,
      page,
      search,
      buttons,
      available_scroll,
      rotation_scroll,
      available_header,
      rotation_header,
      order_area,
      sort_area,
      available_areas: Vec::new(),
      rotation_areas: Vec::new(),
      entries: Vec::new(),
      enabled_order: Vec::new(),
      search_text: String::new(),
      search_snapshot: String::new(),
      available_selected: 0,
      rotation_selected: 0,
      active: ActiveList::Available,
      locked: false,
      ascending: true,
      sort_field: SortField::Name,
      initialized: false,
    }
  }

  /// Configure the main-slot route.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("screensaver-list", region, LayerBand::Session, 100)
      .with_occlusion_scope(OcclusionScope::Region(region))
      .with_timing(on_demand())
      .with_ime_lock(true)
  }

  fn action_map() -> [ActionMapEntry; 12] {
    [
      (UP, "Select or move the previous screensaver", &["up"][..]),
      (DOWN, "Select or move the next screensaver", &["down"][..]),
      (SCROLL_UP, "Scroll the active list up", &["w"][..]),
      (SCROLL_DOWN, "Scroll the active list down", &["s"][..]),
      (
        CONFIRM,
        "Add or remove the selected screensaver",
        &["enter", "space"][..],
      ),
      (CANCEL, "Return to settings", &["esc"][..]),
      (LOCK, "Lock or unlock queue ordering", &["b"][..]),
      (ORDER, "Reverse available list order", &["z"][..]),
      (SORT, "Change available list sorting", &["x"][..]),
      (SEARCH, "Focus screensaver search", &["c"][..]),
      (SWITCH, "Switch to the next list", &["tab"][..]),
      (
        SWITCH_PREVIOUS,
        "Switch to the previous list",
        &["shift", "tab"][..],
      ),
    ]
    .map(|(action, description, keys)| ActionMapEntry {
      action: action.into(),
      description: description.into(),
      keys: vec![keys.iter().map(|key| (*key).to_owned()).collect()],
      priority: 0,
    })
  }

  fn refresh_search(&mut self, env: &HostEnv, focused: bool) {
    self.search.dispose(&mut self.host);
    self.search = TextInput::new(
      &mut self.host,
      TextInputOptions {
        mode: TextInputMode::SingleLine,
        initial_text: self.search_text.clone(),
        max_chars: Some(64),
        placeholder: t(
          env,
          "screensaver_list",
          "screensaver_list.search.placeholder",
        ),
        enabled: true,
      },
      TextInputStyle::default(),
    );
    if focused {
      self.search.set_focused(true);
    }
  }

  fn refresh_data(&mut self, env: &mut HostEnv) {
    self.entries = env.package.screensaver_list();
    let profile = env.storage.read_package_state_or_default(&mut env.log);
    let available_ids = self
      .entries
      .iter()
      .filter(|entry| profile.screensaver_enabled(&entry.id))
      .map(|entry| entry.id.clone())
      .collect::<Vec<_>>();
    if !self.initialized {
      self.enabled_order = available_ids
        .iter()
        .filter(|id| profile.in_rotation(id))
        .cloned()
        .collect();
      self
        .enabled_order
        .sort_by(|a, b| profile.compare_rotation(a, b));
      self.initialized = true;
    } else {
      self.enabled_order.retain(|id| available_ids.contains(id));
      let mut additions = available_ids
        .into_iter()
        .filter(|id| profile.in_rotation(id) && !self.enabled_order.contains(id))
        .collect::<Vec<_>>();
      additions.sort_by(|a, b| profile.compare_rotation(a, b));
      self.enabled_order.extend(additions);
    }
    self.clamp_selection();
  }

  fn refresh_buttons(&mut self, env: &HostEnv) {
    let (row_count, selected, can_move) = match self.active {
      ActiveList::Available => (self.available_rows().len(), self.available_selected, false),
      ActiveList::Rotation => (self.rotation_rows().len(), self.rotation_selected, true),
    };
    let add_label = t(
      env,
      "screensaver_list",
      if self.active == ActiveList::Available {
        "screensaver_list.action.confirm.enable"
      } else {
        "screensaver_list.action.confirm.disable"
      },
    );
    self.buttons.set_buttons(
      &mut self.host,
      vec![
        ActionButton::new(add_label)
          .with_tone(ActionButtonTone::Primary)
          .with_enabled(selected < row_count),
        ActionButton::new("↑")
          .with_tone(ActionButtonTone::Neutral)
          .with_enabled(can_move && self.locked && selected > 0),
        ActionButton::new("↓")
          .with_tone(ActionButtonTone::Neutral)
          .with_enabled(can_move && self.locked && selected.saturating_add(1) < row_count),
      ],
    );
  }

  fn available_rows(&self) -> Vec<PackageListEntry> {
    let query = self.search_text.to_lowercase();
    let mut rows = self
      .entries
      .iter()
      .filter(|entry| !self.enabled_order.contains(&entry.id))
      .filter(|entry| Self::visible_name(entry).to_lowercase().contains(&query))
      .cloned()
      .collect::<Vec<_>>();
    rows.sort_by(|a, b| self.compare_available(a, b));
    rows
  }

  fn rotation_rows(&self) -> Vec<PackageListEntry> {
    self
      .enabled_order
      .iter()
      .filter_map(|id| self.entries.iter().find(|entry| &entry.id == id).cloned())
      .collect()
  }

  fn compare_available(&self, a: &PackageListEntry, b: &PackageListEntry) -> Ordering {
    let name_a = Self::visible_name(a);
    let name_b = Self::visible_name(b);
    let order = match self.sort_field {
      SortField::Name => name_a.cmp(&name_b),
      SortField::Source => source_rank(a.source)
        .cmp(&source_rank(b.source))
        .then_with(|| name_a.cmp(&name_b)),
    };
    if self.ascending {
      order
    } else {
      order.reverse()
    }
  }

  fn visible_name(entry: &PackageListEntry) -> String {
    crate::host_engine::services::RichTextService::new().visible_text(
      &entry.screensaver_name,
      if entry.screensaver_name.starts_with("f%") || entry.screensaver_name.starts_with(r"\f") {
        TextMode::Auto
      } else {
        TextMode::Rich
      },
      Some(&Self::package_params(entry)),
    )
  }

  fn package_params(entry: &PackageListEntry) -> RichTextParams {
    RichTextParams::from_key_action_maps(&entry.key_actions, &entry.key_default_actions)
  }

  fn clamp_selection(&mut self) {
    self.available_selected = self
      .available_selected
      .min(self.available_rows().len().saturating_sub(1));
    self.rotation_selected = self
      .rotation_selected
      .min(self.rotation_rows().len().saturating_sub(1));
  }

  fn select_delta(&mut self, delta: i32) {
    match self.active {
      ActiveList::Available => {
        let len = self.available_rows().len();
        self.available_selected = move_index(self.available_selected, len, delta);
      }
      ActiveList::Rotation => {
        let len = self.rotation_rows().len();
        self.rotation_selected = move_index(self.rotation_selected, len, delta);
      }
    }
  }

  fn move_enabled(&mut self, delta: i32) -> bool {
    if !self.locked || self.active != ActiveList::Rotation || self.enabled_order.is_empty() {
      return false;
    }
    let next = self.rotation_selected.saturating_add_signed(delta as isize);
    if next >= self.enabled_order.len() {
      return false;
    }
    self.enabled_order.swap(self.rotation_selected, next);
    self.rotation_selected = next;
    true
  }

  fn toggle_selected(&mut self) -> bool {
    match self.active {
      ActiveList::Available => {
        let Some(entry) = self.available_rows().get(self.available_selected).cloned() else {
          return false;
        };
        self.enabled_order.push(entry.id);
        self.active = ActiveList::Rotation;
        self.rotation_selected = self.enabled_order.len().saturating_sub(1);
        true
      }
      ActiveList::Rotation => {
        let Some(id) = self.enabled_order.get(self.rotation_selected).cloned() else {
          return false;
        };
        self.enabled_order.remove(self.rotation_selected);
        self.locked = false;
        self.available_selected = self
          .available_rows()
          .iter()
          .position(|entry| entry.id == id)
          .unwrap_or(self.available_selected);
        self.active = ActiveList::Available;
        self.clamp_selection();
        true
      }
    }
  }

  fn changed(&mut self, ctx: &mut HostContext<'_>, detail: &'static str) {
    self.clamp_selection();
    self.refresh_buttons(ctx.env());
    // TODO(biz-screensaver-rotation-persist): Persist the edited queue through a storage command.
    ctx.emit_command(HostCommand::ShowStubToast {
      todo_tag: "screensaver-rotation-persist",
      detail: detail.into(),
    });
    ctx.request_render();
  }

  fn activate_button(&mut self, ctx: &mut HostContext<'_>, index: usize) {
    let changed = match index {
      ADD_REMOVE => self.toggle_selected(),
      MOVE_UP => self.move_enabled(-1),
      MOVE_DOWN => self.move_enabled(1),
      _ => false,
    };
    if changed {
      self.changed(ctx, "Screensaver rotation changed for this session");
    }
  }

  fn focus_search(&mut self, ctx: &mut HostContext<'_>) {
    self.active = ActiveList::Available;
    self.locked = false;
    self.search_snapshot.clone_from(&self.search_text);
    if self.search.set_focused(true).handled {
      ctx.set_text_input_focus(true);
    }
    ctx.request_render();
  }

  fn cancel(&mut self, ctx: &mut HostContext<'_>) {
    if self.search.is_focused() {
      self.search.cancel_edit();
      self.search_text.clone_from(&self.search_snapshot);
      self.search.set_focused(false);
      ctx.set_text_input_focus(false);
    } else if self.locked {
      self.locked = false;
    } else {
      ctx.emit_command(HostCommand::PopRoute);
    }
    self.clamp_selection();
    ctx.request_render();
  }

  fn cancel_interactions(&mut self, ctx: &mut HostContext<'_>, sequence: EventSeq, frame: u64) {
    self.host.cancel_interactions(sequence, frame);
    self.search.set_focused(false);
    self.locked = false;
    ctx.set_text_input_focus(false);
  }

  fn handle_text_actions(&mut self, ctx: &mut HostContext<'_>, actions: Vec<TextInputAction>) {
    for action in actions {
      match action {
        TextInputAction::Changed(text) | TextInputAction::Submitted(text) => {
          self.search_text = text;
          self.clamp_selection();
          ctx.request_render();
        }
        TextInputAction::Cancelled(text) => {
          self.search_text = text;
          self.search.set_focused(false);
          ctx.set_text_input_focus(false);
          self.clamp_selection();
          ctx.request_render();
        }
        TextInputAction::Copy(text) | TextInputAction::Cut(text) => {
          ctx.emit_command(HostCommand::CopyToClipboard {
            text,
            feedback: None,
          });
        }
        TextInputAction::RequestPaste => ctx.emit_command(HostCommand::RequestClipboardPaste),
        TextInputAction::Focused => ctx.set_text_input_focus(true),
        TextInputAction::Blurred => ctx.set_text_input_focus(false),
      }
    }
  }

  fn sync_areas(host: &mut UiHost, areas: &mut Vec<HitAreaId>, count: usize) {
    while areas.len() < count {
      areas.push(host.hit_areas_mut().create(Default::default()));
    }
    while areas.len() > count {
      if let Some(id) = areas.pop() {
        host.hit_areas_mut().remove(id);
      }
    }
  }

  fn draw_rows(
    host: &mut UiHost,
    render: &mut UiRenderContext<'_>,
    layer: LayerId,
    rows: &[PackageListEntry],
    areas: &mut Vec<HitAreaId>,
    scroll: &mut ScrollView,
    pane: ListPane<'_>,
  ) {
    if pane.bounds.width == 0 || pane.bounds.height == 0 {
      scroll.release_layer(render.layers);
      Self::sync_areas(host, areas, 0);
      return;
    }
    let height = u16::try_from(rows.len().max(1)).unwrap_or(u16::MAX);
    let frame = scroll.begin_frame(
      host,
      render,
      layer,
      pane.bounds,
      Size {
        width: pane.bounds.width,
        height,
      },
      1,
    );
    Self::sync_areas(host, areas, rows.len());
    if rows.is_empty() {
      let mut draw = DrawTextParams::new(0, 0, pane.empty_label);
      draw.text_mode = TextMode::Auto;
      draw.text_direction = render.text_direction;
      draw.wrap_mode = TextWrapMode::Auto;
      draw.max_width = Some(frame.content_size.width);
      draw.max_height = Some(frame.content_size.height);
      render
        .render
        .draw_text(render.layers, frame.content_layer, &draw);
      return;
    }
    for (index, entry) in rows.iter().enumerate() {
      let row_y = u16::try_from(index).unwrap_or(u16::MAX);
      let marker = if pane.selected == index && pane.active == pane.side {
        if pane.side == ActiveList::Rotation && pane.locked {
          "◆ "
        } else {
          "❯ "
        }
      } else {
        "  "
      };
      let mut marker_draw = DrawTextParams::new(0, row_y, marker);
      marker_draw.text_mode = TextMode::Plain;
      marker_draw.text_direction = render.text_direction;
      marker_draw.wrap_mode = TextWrapMode::None;
      marker_draw.max_width = Some(frame.content_size.width);
      marker_draw.max_height = Some(1);
      marker_draw.fg =
        (pane.selected == index && pane.active == pane.side).then_some(if pane.locked {
          TextColor::Terminal(TerminalColor::BrightRed)
        } else {
          TextColor::Terminal(TerminalColor::BrightCyan)
        });
      render
        .render
        .draw_text(render.layers, frame.content_layer, &marker_draw);

      let badge = match entry.source {
        PackageSource::Official => pane.official_badge,
        PackageSource::Mod => pane.mod_badge,
      };
      let mut badge_draw = DrawTextParams::new(2, row_y, badge);
      badge_draw.text_mode = TextMode::Auto;
      badge_draw.text_direction = render.text_direction;
      badge_draw.wrap_mode = TextWrapMode::None;
      badge_draw.max_width = Some(frame.content_size.width.saturating_sub(2));
      badge_draw.max_height = Some(1);
      badge_draw.fg = Some(match entry.source {
        PackageSource::Official => TextColor::Terminal(TerminalColor::BrightGreen),
        PackageSource::Mod => TextColor::Terminal(TerminalColor::BrightYellow),
      });
      let badge_width = measure_draw_text_size(&badge_draw).width;
      render
        .render
        .draw_text(render.layers, frame.content_layer, &badge_draw);

      let mut name_draw = DrawTextParams::new(
        2u16.saturating_add(badge_width),
        row_y,
        entry.screensaver_name.clone(),
      );
      name_draw.params = Some(Self::package_params(entry));
      name_draw.text_mode =
        if entry.screensaver_name.starts_with("f%") || entry.screensaver_name.starts_with(r"\f") {
          TextMode::Auto
        } else {
          TextMode::Rich
        };
      name_draw.text_direction = render.text_direction;
      name_draw.wrap_mode = TextWrapMode::None;
      name_draw.max_width = Some(
        frame
          .content_size
          .width
          .saturating_sub(2u16.saturating_add(badge_width)),
      );
      name_draw.max_height = Some(1);
      render
        .render
        .draw_text(render.layers, frame.content_layer, &name_draw);
      if let Some(area) = areas.get(index) {
        let _ = host.hit_areas_mut().register_rect(
          *area,
          frame.content_layer,
          Rect {
            x: 0,
            y: row_y,
            width: frame.content_size.width,
            height: 1,
          },
          render.layers,
        );
      }
    }
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for ScreensaverListUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    self
      .host
      .hit_areas_mut()
      .set_blocker_group(Some(ctx.layer_group()));
    register_action_map(ctx, &Self::action_map());
    self.refresh_data(ctx.env_mut());
    self.refresh_search(ctx.env(), false);
    self.refresh_buttons(ctx.env());
    ctx.request_render();
  }

  fn handle_event(
    &mut self,
    ctx: &mut HostContext<'_>,
    event: &EventEnvelope<UnitEvent<HostEvent>>,
  ) {
    match &event.payload {
      UnitEvent::Action(action) if action.state == KeyState::Pressed => {
        if action.action == CANCEL {
          self.cancel(ctx);
          return;
        }
        if self.search.is_focused() {
          return;
        }
        let changed = match action.action.as_str() {
          UP => {
            if self.active == ActiveList::Rotation && self.locked {
              self.move_enabled(-1);
            } else {
              self.select_delta(-1);
            }
            true
          }
          DOWN => {
            if self.active == ActiveList::Rotation && self.locked {
              self.move_enabled(1);
            } else {
              self.select_delta(1);
            }
            true
          }
          SCROLL_UP => match self.active {
            ActiveList::Available => self.available_scroll.scroll_by(0, -3),
            ActiveList::Rotation => self.rotation_scroll.scroll_by(0, -3),
          },
          SCROLL_DOWN => match self.active {
            ActiveList::Available => self.available_scroll.scroll_by(0, 3),
            ActiveList::Rotation => self.rotation_scroll.scroll_by(0, 3),
          },
          CONFIRM => {
            if self.toggle_selected() {
              self.changed(ctx, "Screensaver rotation changed for this session");
            }
            return;
          }
          LOCK if self.active == ActiveList::Rotation => {
            self.locked = !self.locked;
            true
          }
          ORDER if self.active == ActiveList::Available => {
            self.ascending = !self.ascending;
            true
          }
          SORT if self.active == ActiveList::Available => {
            self.sort_field = match self.sort_field {
              SortField::Name => SortField::Source,
              SortField::Source => SortField::Name,
            };
            true
          }
          SEARCH => {
            self.focus_search(ctx);
            return;
          }
          SWITCH | SWITCH_PREVIOUS => {
            self.active = match self.active {
              ActiveList::Available => ActiveList::Rotation,
              ActiveList::Rotation => ActiveList::Available,
            };
            self.locked = false;
            true
          }
          _ => false,
        };
        if changed {
          self.clamp_selection();
          self.refresh_buttons(ctx.env());
          ctx.request_render();
        }
      }
      UnitEvent::Text(text_event) => {
        let outcome = self.search.handle_text_event(text_event);
        self.handle_text_actions(ctx, outcome.actions);
        if outcome.redraw {
          ctx.request_render();
        }
      }
      UnitEvent::Pointer(pointer) => {
        let envelope = EventEnvelope::new(event.sequence, event.frame, pointer.event);
        let hits = self.host.handle_pointer(&envelope);
        let outcome = self.search.handle_hit_events(&hits);
        self.handle_text_actions(ctx, outcome.actions);
        let mut request_render = outcome.redraw;
        for event in self.available_scroll.handle_hit_events(&hits) {
          request_render |= matches!(event, ScrollViewEvent::Scrolled { .. });
        }
        for event in self.rotation_scroll.handle_hit_events(&hits) {
          request_render |= matches!(event, ScrollViewEvent::Scrolled { .. });
        }
        for hit in &hits {
          match hit.payload {
            HitAreaEvent::HoverEnter { id, .. } | HitAreaEvent::Click { id, .. }
              if id == self.available_header =>
            {
              self.active = ActiveList::Available;
              self.locked = false;
              request_render = true;
            }
            HitAreaEvent::HoverEnter { id, .. } | HitAreaEvent::Click { id, .. }
              if id == self.rotation_header =>
            {
              self.active = ActiveList::Rotation;
              self.locked = false;
              request_render = true;
            }
            HitAreaEvent::Click {
              id,
              button: crate::host_engine::services::MouseButton::Left,
              ..
            } if id == self.order_area => {
              self.active = ActiveList::Available;
              self.ascending = !self.ascending;
              request_render = true;
            }
            HitAreaEvent::Click {
              id,
              button: crate::host_engine::services::MouseButton::Left,
              ..
            } if id == self.sort_area => {
              self.active = ActiveList::Available;
              self.sort_field = match self.sort_field {
                SortField::Name => SortField::Source,
                SortField::Source => SortField::Name,
              };
              request_render = true;
            }
            HitAreaEvent::Click {
              id,
              button: crate::host_engine::services::MouseButton::Left,
              ..
            } => {
              if let Some(index) = self.available_areas.iter().position(|area| *area == id) {
                self.active = ActiveList::Available;
                self.available_selected = index;
                self.locked = false;
                request_render = true;
              } else if let Some(index) = self.rotation_areas.iter().position(|area| *area == id) {
                self.active = ActiveList::Rotation;
                self.rotation_selected = index;
                request_render = true;
              }
            }
            _ => {}
          }
        }
        for result in self.buttons.handle_hit_events(&hits) {
          match result {
            ButtonRowEvent::Hovered(_) => request_render = true,
            ButtonRowEvent::Activated(index) => self.activate_button(ctx, index),
          }
        }
        if matches!(
          self.page.handle_hit_events(&hits).as_slice(),
          [PageScaffoldEvent::Back]
        ) {
          self.cancel(ctx);
        } else if request_render {
          self.refresh_buttons(ctx.env());
          ctx.request_render();
        }
      }
      UnitEvent::Custom(HostEvent::ClipboardPasted(text)) => {
        let outcome = self.search.paste(text);
        self.handle_text_actions(ctx, outcome.actions);
        if outcome.redraw {
          ctx.request_render();
        }
      }
      UnitEvent::Custom(HostEvent::DomainChanged(mask))
        if mask.contains(
          DomainMask::I18N
            .union(DomainMask::DISPLAY)
            .union(DomainMask::PACKAGES)
            .union(DomainMask::PACKAGE_STATE),
        ) =>
      {
        if mask.contains(DomainMask::PACKAGES) || mask.contains(DomainMask::PACKAGE_STATE) {
          self.refresh_data(ctx.env_mut());
        }
        if mask.contains(DomainMask::I18N) {
          let focused = self.search.is_focused();
          self.refresh_search(ctx.env(), focused);
        }
        self.refresh_buttons(ctx.env());
        ctx.request_render();
      }
      UnitEvent::OcclusionChanged { current, .. } if current.input_blocked => {
        self.cancel_interactions(ctx, event.sequence, event.frame);
      }
      UnitEvent::FocusChanged { focused: false }
      | UnitEvent::RouteActiveChanged { active: false }
      | UnitEvent::Window(WindowEvent::FocusChanged { focused: false }) => {
        self.cancel_interactions(ctx, event.sequence, event.frame);
      }
      UnitEvent::RouteActiveChanged { active: true } | UnitEvent::ViewportChanged { .. } => {
        self.refresh_buttons(ctx.env());
        ctx.request_render();
      }
      _ => {}
    }
  }

  fn render(
    &mut self,
    ctx: &mut HostContext<'_>,
    surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    self.refresh_buttons(ctx.env());
    let env = ctx.env();
    let title = t(env, "screensaver_list", "screensaver_list.title");
    let source_official = t(env, "screensaver_list", "screensaver_list.source.official");
    let source_mod = t(env, "screensaver_list", "screensaver_list.source.mod");
    let mut hints = vec![
      t(env, "screensaver_list", "screensaver_list.action.select"),
      t(env, "screensaver_list", "screensaver_list.action.switch"),
    ];
    if self.search.is_focused() {
      hints = vec![t(
        env,
        "screensaver_list",
        "screensaver_list.action.search.back",
      )];
    } else {
      hints.extend([
        t(
          env,
          "screensaver_list",
          "screensaver_list.action.list.search",
        ),
        t(
          env,
          "screensaver_list",
          "screensaver_list.action.list.order",
        ),
        t(env, "screensaver_list", "screensaver_list.action.list.sort"),
        t(
          env,
          "screensaver_list",
          if self.locked {
            "screensaver_list.action.unlock"
          } else {
            "screensaver_list.action.lock"
          },
        ),
        t(env, "screensaver_list", "screensaver_list.action.back"),
      ]);
    }
    let available_title = t(env, "screensaver_list", "screensaver_list.left.title");
    let rotation_title = t(env, "screensaver_list", "screensaver_list.right.title");
    let order_label = t(
      env,
      "screensaver_list",
      if self.ascending {
        "screensaver_list.order.ascending"
      } else {
        "screensaver_list.order.descending"
      },
    );
    let sort_label = t(
      env,
      "screensaver_list",
      if self.sort_field == SortField::Name {
        "screensaver_list.sort.title"
      } else {
        "screensaver_list.sort.source"
      },
    );
    let available_empty = t(env, "screensaver_list", "screensaver_list.left.no");
    let rotation_empty = t(env, "screensaver_list", "screensaver_list.right.no");
    let mut render = host_render_context(ctx, surface);
    let layer = render.ensure_primary_layer(0, true, None);
    render.clear_primary_layer();
    self.host.begin_render();
    let body = self
      .page
      .render(
        &mut self.host,
        &mut render,
        layer,
        &PageScaffoldSpec::new(title).with_footer_hints(hints),
      )
      .body_rect;
    let gap = u16::from(body.width >= 3);
    let column_width = body.width.saturating_sub(gap) / 2;
    let left_x = if render.text_direction == TextDirection::Rtl {
      body.x.saturating_add(column_width).saturating_add(gap)
    } else {
      body.x
    };
    let right_x = if render.text_direction == TextDirection::Rtl {
      body.x
    } else {
      body.x.saturating_add(column_width).saturating_add(gap)
    };
    let header_y = body.y;
    let search_y = header_y.saturating_add(1);
    let sort_y = search_y.saturating_add(1);
    let list_y = sort_y.saturating_add(1);
    let button_y = body.y.saturating_add(body.height.saturating_sub(1));
    let list_height = button_y.saturating_sub(list_y);
    let list_x = left_x.saturating_add(1);
    let list_width = column_width.saturating_sub(2);
    let left_rect = Rect {
      x: list_x,
      y: list_y,
      width: list_width,
      height: list_height,
    };
    let right_rect = Rect {
      x: right_x,
      ..left_rect
    };
    let draw_label =
      |render: &mut UiRenderContext<'_>, target: LayerId, x, y, text: String, width, fg| {
        let mut draw = DrawTextParams::new(x, y, text);
        draw.text_mode = TextMode::Auto;
        draw.text_direction = render.text_direction;
        draw.wrap_mode = TextWrapMode::None;
        draw.max_width = Some(width);
        draw.max_height = Some(1);
        draw.fg = fg;
        let size = measure_draw_text_size(&draw).width;
        render.render.draw_text(render.layers, target, &draw);
        size
      };
    self.draw_border(
      &mut render,
      layer,
      Rect {
        x: left_x,
        y: header_y,
        width: column_width,
        height: button_y.saturating_sub(header_y),
      },
      self.active == ActiveList::Available,
    );
    self.draw_border(
      &mut render,
      layer,
      Rect {
        x: right_x,
        y: header_y,
        width: column_width,
        height: button_y.saturating_sub(header_y),
      },
      self.active == ActiveList::Rotation,
    );
    draw_label(
      &mut render,
      layer,
      left_x.saturating_add(1),
      header_y,
      available_title,
      list_width,
      Some(TextColor::Terminal(
        if self.active == ActiveList::Available {
          TerminalColor::BrightCyan
        } else {
          TerminalColor::White
        },
      )),
    );
    draw_label(
      &mut render,
      layer,
      right_x.saturating_add(1),
      header_y,
      rotation_title,
      list_width,
      Some(TextColor::Terminal(
        if self.active == ActiveList::Rotation {
          TerminalColor::BrightCyan
        } else {
          TerminalColor::White
        },
      )),
    );
    for (id, x) in [
      (self.available_header, left_x),
      (self.rotation_header, right_x),
    ] {
      let _ = self.host.hit_areas_mut().register_rect(
        id,
        layer,
        Rect {
          x,
          y: header_y,
          width: column_width,
          height: u16::from(column_width > 0 && body.height > 0),
        },
        render.layers,
      );
    }
    let search_rect = Rect {
      x: list_x,
      y: search_y,
      width: list_width,
      height: u16::from(list_width > 0 && search_y < button_y),
    };
    let cursor = self
      .search
      .render(&mut self.host, &mut render, layer, search_rect);
    let order_width = draw_label(
      &mut render,
      layer,
      list_x,
      sort_y,
      order_label,
      list_width,
      Some(TextColor::Terminal(TerminalColor::BrightYellow)),
    );
    let sort_x = left_x
      .saturating_add(1)
      .saturating_add(order_width)
      .saturating_add(1);
    let sort_width = left_x
      .saturating_add(column_width)
      .saturating_sub(1)
      .saturating_sub(sort_x);
    draw_label(
      &mut render,
      layer,
      sort_x,
      sort_y,
      sort_label,
      sort_width,
      Some(TextColor::Terminal(TerminalColor::BrightGreen)),
    );
    for (id, x, width) in [
      (self.order_area, left_x.saturating_add(1), order_width),
      (self.sort_area, sort_x, sort_width),
    ] {
      let _ = self.host.hit_areas_mut().register_rect(
        id,
        layer,
        Rect {
          x,
          y: sort_y,
          width,
          height: u16::from(width > 0 && sort_y < button_y),
        },
        render.layers,
      );
    }
    let available_rows = self.available_rows();
    let rotation_rows = self.rotation_rows();
    let active = self.active;
    let locked = self.locked;
    let available_selected = self.available_selected;
    let rotation_selected = self.rotation_selected;
    Self::draw_rows(
      &mut self.host,
      &mut render,
      layer,
      &available_rows,
      &mut self.available_areas,
      &mut self.available_scroll,
      ListPane {
        bounds: left_rect,
        side: ActiveList::Available,
        active,
        locked,
        selected: available_selected,
        official_badge: &source_official,
        mod_badge: &source_mod,
        empty_label: &available_empty,
      },
    );
    Self::draw_rows(
      &mut self.host,
      &mut render,
      layer,
      &rotation_rows,
      &mut self.rotation_areas,
      &mut self.rotation_scroll,
      ListPane {
        bounds: right_rect,
        side: ActiveList::Rotation,
        active,
        locked,
        selected: rotation_selected,
        official_badge: &source_official,
        mod_badge: &source_mod,
        empty_label: &rotation_empty,
      },
    );
    self.buttons.render(
      &mut self.host,
      &mut render,
      layer,
      Rect {
        x: body.x,
        y: button_y,
        width: body.width,
        height: u16::from(body.height > 0),
      },
      1,
    );
    self
      .host
      .end_render(EventSeq(next_event_seq()), render.frame_number);
    cursor.map(|(x, y)| CursorAnchor::Local { x, y })
  }

  fn exit(&mut self, ctx: &mut HostContext<'_>) {
    self.search.dispose(&mut self.host);
    self.buttons.dispose(&mut self.host);
    self.available_scroll.dispose(&mut self.host);
    self.rotation_scroll.dispose(&mut self.host);
    self.page.dispose(&mut self.host);
    Self::sync_areas(&mut self.host, &mut self.available_areas, 0);
    Self::sync_areas(&mut self.host, &mut self.rotation_areas, 0);
    for area in [
      self.available_header,
      self.rotation_header,
      self.order_area,
      self.sort_area,
    ] {
      self.host.hit_areas_mut().remove(area);
    }
    ctx.set_text_input_focus(false);
    debug_assert!(self.host.hit_areas().is_empty());
  }
}

impl ScreensaverListUnit {
  fn draw_border(
    &self,
    render: &mut UiRenderContext<'_>,
    layer: LayerId,
    rect: Rect,
    active: bool,
  ) {
    if rect.width < 2 || rect.height < 2 {
      return;
    }
    let fg = Some(TextColor::Terminal(if active {
      TerminalColor::BrightCyan
    } else {
      TerminalColor::White
    }));
    let mut horizontal = DrawTextParams::new(rect.x, rect.y, "─".repeat(usize::from(rect.width)));
    horizontal.text_mode = TextMode::Plain;
    horizontal.text_direction = render.text_direction;
    horizontal.wrap_mode = TextWrapMode::None;
    horizontal.max_width = Some(rect.width);
    horizontal.max_height = Some(1);
    horizontal.fg = fg;
    render.render.draw_text(render.layers, layer, &horizontal);
    horizontal.y = rect.y.saturating_add(rect.height.saturating_sub(1));
    render.render.draw_text(render.layers, layer, &horizontal);
    for y in rect.y.saturating_add(1)..rect.y.saturating_add(rect.height.saturating_sub(1)) {
      for x in [rect.x, rect.x.saturating_add(rect.width.saturating_sub(1))] {
        let mut edge = DrawTextParams::new(x, y, "│");
        edge.text_mode = TextMode::Plain;
        edge.text_direction = render.text_direction;
        edge.wrap_mode = TextWrapMode::None;
        edge.max_width = Some(1);
        edge.max_height = Some(1);
        edge.fg = fg;
        render.render.draw_text(render.layers, layer, &edge);
      }
    }
  }
}

fn source_rank(source: PackageSource) -> u8 {
  match source {
    PackageSource::Official => 0,
    PackageSource::Mod => 1,
  }
}

fn move_index(index: usize, len: usize, delta: i32) -> usize {
  if len == 0 {
    return 0;
  }
  index
    .saturating_add_signed(delta as isize)
    .min(len.saturating_sub(1))
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::host_engine::core::package_id::PackageType;
  use crate::host_engine::services::Key;

  fn id(name: &str) -> PackageId {
    PackageId::new(PackageSource::Official, PackageType::Screensaver, name).unwrap()
  }

  #[test]
  fn rotation_queue_adds_removes_and_reorders_entries() {
    let mut unit = ScreensaverListUnit::new();
    unit.enabled_order = vec![id("alpha"), id("beta"), id("gamma")];
    unit.active = ActiveList::Rotation;
    unit.locked = true;
    unit.rotation_selected = 1;
    assert!(unit.move_enabled(-1));
    assert_eq!(
      unit.enabled_order,
      vec![id("beta"), id("alpha"), id("gamma")]
    );
    assert_eq!(unit.rotation_selected, 0);
    assert!(unit.move_enabled(1));
    assert_eq!(
      unit.enabled_order,
      vec![id("alpha"), id("beta"), id("gamma")]
    );
    unit.rotation_selected = 2;
    assert!(unit.toggle_selected());
    assert_eq!(unit.enabled_order, vec![id("alpha"), id("beta")]);
  }

  #[test]
  fn route_supports_search_cancel_and_small_viewports() {
    let mut scene = super::super::confirm::test_support::Scene::new();
    scene.mount(ScreensaverListUnit::spec, ScreensaverListUnit::new());
    scene.key(Key::C);
    assert!(scene.services.input.is_text_input_active());
    assert!(scene.key(Key::Esc).commands.is_empty());
    assert!(!scene.services.input.is_text_input_active());
    assert!(matches!(
      scene.key(Key::Esc).commands.as_slice(),
      [(_, HostCommand::PopRoute)]
    ));
    scene.tiny();
  }
}
