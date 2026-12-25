//! Browse installed languages with a private preview and a deferred selection.

use super::page::{host_render_context, register_action_map, t};
use crate::host_engine::app::host::{
  DomainMask, HostCommand, HostContext, HostEnv, HostEvent, on_demand,
};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, OcclusionScope, RenderSurface, UnitEvent, UnitSpec,
};
use crate::host_engine::services::ui::{
  GridSelection, HitAreaEvent, HitAreaId, PageScaffold, PageScaffoldSpec, PageWindow,
  PaginationBar, PaginationBarEvent, TextWrapMode, UiHost,
};
use crate::host_engine::services::{
  ActionMapEntry, BorderStyle, DrawTextParams, EventEnvelope, EventSeq, KeyState,
  LanguageRegistryEntry, LayerBand, MouseButton, MouseEventKind, Rect, RichTextParams,
  TerminalColor, TextColor, TextDirection, TextMode, ViewportId, WindowEvent,
  measure_draw_text_width, next_event_seq,
};
use std::collections::HashMap;

const CELL_HEIGHT: u16 = 3;
const MAX_NAME_WIDTH: u16 = 20;
fn action_map() -> [ActionMapEntry; 8] {
  [
    ("language.focus_up", &["up"][..]),
    ("language.focus_down", &["down"]),
    ("language.focus_left", &["left"]),
    ("language.focus_right", &["right"]),
    ("language.flip_forward", &["q", "pageup"]),
    ("language.flip_backward", &["e", "pagedown"]),
    ("language.confirm", &["enter", "space"]),
    ("language.back", &["esc"]),
  ]
  .map(|(action, keys)| ActionMapEntry {
    action: action.into(),
    description: action.into(),
    keys: keys.iter().map(|k| vec![(*k).into()]).collect(),
    priority: 0,
  })
}

/// A paged language picker that previews labels without publishing a language change.
///
/// # Fields
///
/// * `first_selection` - Require a second activation during initial setup.
/// * `entries`, `areas` - Sorted registry and stable hit targets by entry index.
/// * `pending_code` - Explicit choice, independent of the hovered language.
/// * `previews` - Namespaces loaded during this visit, keyed by language code.
/// * `keys` - Page bindings for the localized hints.
/// * `host`, `page`, `bar` - Controls and local hit testing.
/// * `grid`, `pages` - Global focus and its visible window.
pub(crate) struct LanguageSelectUnit {
  first_selection: bool,
  entries: Vec<LanguageRegistryEntry>,
  areas: Vec<HitAreaId>,
  pending_code: Option<String>,
  previews: HashMap<String, HashMap<String, String>>,
  keys: RichTextParams,
  host: UiHost,
  page: PageScaffold,
  bar: PaginationBar,
  grid: GridSelection,
  pages: PageWindow,
}
impl LanguageSelectUnit {
  /// Create the initial or settings picker.
  pub(crate) fn new(first_selection: bool) -> Self {
    let mut host = UiHost::new();
    Self {
      first_selection,
      entries: vec![],
      areas: vec![],
      pending_code: None,
      previews: HashMap::new(),
      keys: RichTextParams::default(),
      page: PageScaffold::new(&mut host),
      bar: PaginationBar::new(&mut host, Default::default()),
      host,
      grid: GridSelection::new(1, 0),
      pages: PageWindow::default(),
    }
  }
  /// Configure an on-demand page with physical navigation keys.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("language-select", region, LayerBand::Session, 100)
      .with_occlusion_scope(OcclusionScope::Region(region))
      .with_timing(on_demand())
      .with_ime_lock(true)
  }
}
impl AppUnit<HostEnv, HostEvent, HostCommand> for LanguageSelectUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    self
      .host
      .hit_areas_mut()
      .set_blocker_group(Some(ctx.layer_group()));
    let map = action_map();
    register_action_map(ctx, &map);
    self
      .keys
      .key_actions
      .extend(map.into_iter().map(|entry| (entry.action, entry.keys)));
    self.reload(ctx.env());
    ctx.request_render();
  }
  fn handle_event(
    &mut self,
    ctx: &mut HostContext<'_>,
    event: &EventEnvelope<UnitEvent<HostEvent>>,
  ) {
    match &event.payload {
      UnitEvent::Action(action) if action.state == KeyState::Pressed => {
        match action.action.as_str() {
          "language.focus_up" => {
            self.grid.move_up(false);
          }
          "language.focus_down" => {
            self.grid.move_down(false);
          }
          "language.focus_left" | "language.focus_right" => {
            let rtl = ctx.env().i18n.text_direction() == TextDirection::Rtl;
            let forward = (action.action == "language.focus_right") != rtl;
            self.shift(1, forward);
          }
          "language.flip_forward" => self.flip(false),
          "language.flip_backward" => self.flip(true),
          "language.confirm" => self.confirm(ctx),
          "language.back" => self.back(ctx),
          _ => return,
        }
        ctx.request_render();
      }
      UnitEvent::Pointer(p) => {
        let hits =
          self
            .host
            .handle_pointer(&EventEnvelope::new(event.sequence, event.frame, p.event));
        if p.inside_viewport
          && p.event.kind == MouseEventKind::Press
          && p.event.button == Some(MouseButton::Right)
          && !hits
            .iter()
            .any(|e| matches!(e.payload, HitAreaEvent::Press { .. }))
        {
          self.back(ctx);
          return;
        }
        for result in self.bar.handle_hit_events(&hits) {
          self.flip(matches!(result, PaginationBarEvent::NextPage));
          ctx.request_render();
        }
        for hit in hits {
          let (id, activate) = match hit.payload {
            HitAreaEvent::HoverEnter { id, .. } => (id, false),
            HitAreaEvent::Click {
              id,
              button: MouseButton::Left,
              ..
            } => (id, true),
            _ => continue,
          };
          if let Some(index) = self.areas.iter().position(|&area| area == id) {
            self.grid.select(index);
            if activate {
              self.confirm(ctx);
            }
            ctx.request_render();
          }
        }
      }
      UnitEvent::OcclusionChanged { current, .. } if current.input_blocked => {
        self.host.cancel_interactions(event.sequence, event.frame);
      }
      UnitEvent::FocusChanged { focused: false }
      | UnitEvent::RouteActiveChanged { active: false }
      | UnitEvent::Window(WindowEvent::FocusChanged { focused: false }) => {
        self.host.cancel_interactions(event.sequence, event.frame);
      }
      UnitEvent::Custom(HostEvent::DomainChanged(mask)) if mask.contains(DomainMask::I18N) => {
        self.reload(ctx.env());
        ctx.request_render();
      }
      UnitEvent::RouteActiveChanged { active: true } => {
        self.reload(ctx.env());
        ctx.request_render();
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
    let current = env.i18n.current_language_code();
    let chosen = self.pending_code.clone().unwrap_or_else(|| current.into());
    let focus = self.grid.selected().and_then(|i| self.entries.get(i));
    let code = focus.map_or(current, |entry| entry.code.as_str());
    let preview = self
      .previews
      .entry(code.to_owned())
      .or_insert_with(|| env.i18n.preview_namespace(&env.storage, code, "language"));
    let label = |key: &str| {
      preview
        .get(key)
        .cloned()
        .unwrap_or_else(|| t(env, "language", key))
    };
    let again = self.first_selection && self.pending_code.as_deref() == Some(code);
    let page = PageScaffoldSpec::new(label("language.title"))
      .with_right_click_back(false)
      .with_footer_params(Some(self.keys.clone()))
      .with_footer_hints(vec![
        label("language.action.select"),
        label("language.action.flip"),
        label(if again {
          "language.action.confirm.two"
        } else {
          "language.action.confirm"
        }),
        label(if self.first_selection {
          "language.action.exit"
        } else {
          "language.action.back"
        }),
      ]);
    let hints = [
      label("language.flip.forward"),
      label("language.flip.backward"),
    ];
    let mut render = host_render_context(ctx, surface);
    let layer = render.ensure_primary_layer(0, true, None);
    render.clear_primary_layer();
    self.host.begin_render();
    // Preview text follows its language, while the grid stays put under a hovering pointer.
    let direction = render.text_direction;
    if let Some(entry) = focus {
      render.text_direction = entry.text_direction();
    }
    let body = self
      .page
      .render(&mut self.host, &mut render, layer, &page)
      .body_rect;
    render.text_direction = direction;
    let rtl = direction == TextDirection::Rtl;
    if body.width > 0 && body.height > 0 {
      let widest = self
        .entries
        .iter()
        .map(|entry| tg_core_unicode::display_width(&entry.name))
        .max()
        .unwrap_or(0)
        .min(usize::from(MAX_NAME_WIDTH)) as u16;
      let cell_width = (widest + 2).max(14).min(body.width);
      let cols = body.width / cell_width;
      let rows = (body.height - 1) / CELL_HEIGHT;
      self
        .grid
        .set_dimensions(usize::from(cols), self.entries.len());
      self
        .pages
        .set_page_size(usize::from(cols) * usize::from(rows.max(1)));
      self.pages.jump_to_item(self.grid.selected().unwrap_or(0));
      let start = body.x + (body.width - cols * cell_width) / 2;
      for (position, index) in self
        .pages
        .current_range()
        .take(usize::from(rows) * usize::from(cols))
        .enumerate()
      {
        let entry = &self.entries[index];
        let column = (position % usize::from(cols)) as u16;
        let column = if rtl { cols - 1 - column } else { column };
        let x = start + column * cell_width;
        let y = body.y + (position / usize::from(cols)) as u16 * CELL_HEIGHT;
        self.host.hit_areas_mut().register_rect(
          self.areas[index],
          layer,
          Rect {
            x,
            y,
            width: cell_width,
            height: CELL_HEIGHT,
          },
          render.layers,
        );
        if self.grid.selected() == Some(index) && cell_width >= 2 {
          render.render.draw_border_rect(
            render.layers,
            layer,
            x,
            y,
            cell_width,
            CELL_HEIGHT,
            &BorderStyle::Line,
            Some(TextColor::Terminal(TerminalColor::BrightCyan)),
            None,
            None,
            None,
          );
        }
        if cell_width > 2 {
          let mut name = DrawTextParams::new(x, y + 1, &entry.name);
          name.text_direction = entry.text_direction();
          name.text_mode = TextMode::Plain;
          name.wrap_mode = TextWrapMode::None;
          name.max_width = Some((cell_width - 2).min(MAX_NAME_WIDTH));
          name.max_height = Some(1);
          name.overflow_marker = Some("…".into());
          name.x += cell_width.saturating_sub(measure_draw_text_width(&name)) / 2;
          if entry.code == chosen {
            name.fg = Some(TextColor::Terminal(TerminalColor::BrightGreen));
          }
          render.render.draw_text(render.layers, layer, &name);
        }
      }
      let bar = Rect {
        y: body.y + body.height - 1,
        height: 1,
        ..body
      };
      self
        .bar
        .render(&mut self.host, &mut render, layer, bar, &self.pages);
      for (i, hint) in hints.into_iter().enumerate() {
        let mut draw = DrawTextParams::new(bar.x, bar.y, hint);
        draw.params = Some(self.keys.clone());
        draw.text_mode = TextMode::Auto;
        draw.text_direction = direction;
        let w = measure_draw_text_width(&draw);
        if w <= bar.width.saturating_sub(18) / 2 {
          if (i == 1) != rtl {
            draw.x += bar.width - w;
          }
          render.render.draw_text(render.layers, layer, &draw);
        }
      }
    }
    self
      .host
      .end_render(EventSeq(next_event_seq()), render.frame_number);
    None
  }
  fn exit(&mut self, _ctx: &mut HostContext<'_>) {
    self.clear_cells();
    self.bar.dispose(&mut self.host);
    self.page.dispose(&mut self.host);
    debug_assert!(self.host.hit_areas().is_empty());
  }
}
impl LanguageSelectUnit {
  fn clear_cells(&mut self) {
    for area in self.areas.drain(..) {
      self.host.hit_areas_mut().remove(area);
    }
  }
  fn reload(&mut self, env: &HostEnv) {
    self.clear_cells();
    self.previews.clear();
    self.entries = env.i18n.language_registry().to_vec();
    self.entries.sort_by(|a, b| a.name.cmp(&b.name));
    let index = |code: &str| self.entries.iter().position(|entry| entry.code == code);
    self.pending_code = self
      .pending_code
      .take()
      .filter(|code| index(code).is_some());
    let initial = self
      .pending_code
      .as_deref()
      .and_then(index)
      .or_else(|| index(env.i18n.current_language_code()))
      .or_else(|| index(env.storage.default_language_code()))
      .unwrap_or(0);
    self.areas = (0..self.entries.len())
      .map(|_| self.host.hit_areas_mut().create(Default::default()))
      .collect();
    self.grid.set_dimensions(1, self.entries.len());
    self.grid.select(initial);
    self.pages.set_total_items(self.entries.len());
  }
  fn flip(&mut self, forward: bool) {
    let old = self.pages.page_index();
    let page = if forward {
      self.pages.next_page()
    } else {
      self.pages.prev_page()
    };
    if old != page {
      self.shift(self.pages.page_size(), forward);
    }
  }
  fn shift(&mut self, by: usize, forward: bool) {
    if let Some(index) = self.grid.selected() {
      let target = if forward {
        index.saturating_add(by).min(self.entries.len() - 1)
      } else {
        index.saturating_sub(by)
      };
      self.grid.select(target);
    }
  }
  fn confirm(&mut self, ctx: &mut HostContext<'_>) {
    let Some(entry) = self.grid.selected().and_then(|i| self.entries.get(i)) else {
      return;
    };
    if self.first_selection && self.pending_code.as_ref() == Some(&entry.code) {
      // TODO(biz-i18n-apply-reload): reload language resources in the host before advancing setup.
      let env = ctx.env_mut();
      let enter_terminal_check = !env.storage.is_terminal_profile_complete(&mut env.log);
      ctx.emit_command(HostCommand::ApplyLanguage {
        code: entry.code.clone(),
        enter_terminal_check,
      });
    } else {
      self.pending_code = Some(entry.code.clone());
    }
  }
  fn back(&self, ctx: &mut HostContext<'_>) {
    let command = if self.first_selection {
      HostCommand::Quit
    } else if let Some(code) = self
      .pending_code
      .as_ref()
      .filter(|code| code.as_str() != ctx.env().i18n.current_language_code())
    {
      HostCommand::ApplyLanguage {
        code: code.clone(),
        enter_terminal_check: false,
      }
    } else {
      HostCommand::PopRoute
    };
    ctx.emit_command(command);
  }
}

#[cfg(test)]
mod tests {
  use super::super::confirm::test_support::Scene;
  use super::*;
  use crate::host_engine::services::Key;
  fn picker(first: bool) -> Scene {
    let mut s = Scene::new();
    let env = &mut s.services.env;
    let path = env
      .storage
      .language_runtime_namespace_path("fr_fr", "language");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
      path,
      r#"{"language.title":"f%Langue","language.action.confirm":"f%Choisir"}"#,
    )
    .unwrap();
    env.i18n.set_language_registry(
      [("fr_fr", "French"), ("en_us", "English")]
        .map(|(code, name)| LanguageRegistryEntry {
          code: code.into(),
          name: name.into(),
          direction: "ltr".into(),
        })
        .into(),
    );
    s.mount(LanguageSelectUnit::spec, LanguageSelectUnit::new(first));
    s
  }
  #[test]
  fn first_pick_previews_on_hover_and_requires_explicit_reconfirmation() {
    let mut s = picker(true);
    assert!(s.text().contains("Language"));
    assert!(s.locate("English").0 < s.locate("French").0);
    let point = s.locate("French");
    s.pointer(point, MouseEventKind::Move, None);
    let text = s.text();
    assert!(
      text.contains("Langue") && text.contains("Choisir"),
      "{text}"
    );
    assert_eq!(s.services.env.i18n.current_language_code(), "en_us");
    assert!(s.click(point).commands.is_empty());
    assert!(s.text().contains("Confirm Again"));
    assert!(
      matches!(s.key(Key::Space).commands.as_slice(),[(_,HostCommand::ApplyLanguage{code,enter_terminal_check:true})] if code=="fr_fr")
    );
    assert!(matches!(
      picker(true).key(Key::Esc).commands.as_slice(),
      [(_, HostCommand::Quit)]
    ));
    s.tiny();
  }
  #[test]
  fn settings_apply_on_leave_only_when_the_selection_changed() {
    let mut s = picker(false);
    s.key(Key::Right);
    s.key(Key::Enter);
    s.key(Key::Left);
    assert!(
      matches!(s.key(Key::Esc).commands.as_slice(),[(_,HostCommand::ApplyLanguage{code,enter_terminal_check:false})] if code=="fr_fr")
    );
    let mut s = picker(false);
    s.key(Key::Right);
    s.key(Key::Enter);
    s.key(Key::Left);
    s.key(Key::Enter);
    assert!(matches!(
      s.pointer((0, 0), MouseEventKind::Press, Some(MouseButton::Right))
        .commands
        .as_slice(),
      [(_, HostCommand::PopRoute)]
    ));
  }
  #[test]
  fn mirrored_grid_keeps_logical_columns_and_pages_in_sync() {
    let mut s = Scene::new();
    s.services.layout.resize_physical(36, 18);
    let env = &mut s.services.env;
    env.i18n.set_language_registry(
      (0..15)
        .map(|i| LanguageRegistryEntry {
          code: format!("lang{i}"),
          name: format!("Name {i:02}"),
          direction: "rtl".into(),
        })
        .collect(),
    );
    env.i18n.set_current_language("lang0");
    s.mount(LanguageSelectUnit::spec, LanguageSelectUnit::new(false));
    assert!(s.locate("Name 00").0 > s.locate("Name 01").0);
    s.key(Key::Left);
    s.key(Key::Down);
    s.key(Key::Up);
    s.key(Key::PageDown);
    assert!(!s.text().contains("Name 00"));
    s.key(Key::Q);
    s.key(Key::Enter);
    assert!(
      matches!(s.key(Key::Esc).commands.as_slice(),[(_,HostCommand::ApplyLanguage{code,..})] if code=="lang1")
    );
  }
}
