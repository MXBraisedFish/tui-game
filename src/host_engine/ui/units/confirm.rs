//! Present a localized operation with a safe default and an optional cooldown.

use super::page::{host_render_context, register_action_map, t};
use crate::host_engine::app::host::{
  ConfirmSpec, DomainMask, HostCommand, HostContext, HostEnv, HostEvent, on_demand,
};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, FixedRate, OcclusionScope, RenderSurface, UnitEvent, UnitSpec,
};
use crate::host_engine::services::ui::{
  ActionButton, ActionButtonTone, ButtonRow, ButtonRowEvent, PageScaffold, PageScaffoldSpec,
  TextWrapMode, UiHost,
};
use crate::host_engine::services::{
  ActionMapEntry, DrawTextParams, EventEnvelope, EventSeq, KeyState, LayerBand, MouseButton,
  MouseEventKind, Rect, RichTextParams, TerminalColor, TextAlign, TextColor, TextMode, ViewportId,
  WindowEvent, measure_draw_text_size, next_event_seq,
};
use std::time::Duration;

const BODY_WIDTH: u16 = 72;
const CANCEL: usize = 0;
const CONFIRM: usize = 1;

/// A two-button confirmation with a caller-owned continuation.
///
/// # Fields
///
/// * `spec` - Localized prompt and operation to return on acceptance.
/// * `remaining` - Fixed time before the affirmative action is eligible.
/// * `finished` - Prevent duplicate navigation in one input batch.
/// * `host`, `page`, `buttons` - Page-local controls and interaction state.
/// * `bounds` - Button rectangles excluded from background cancellation.
pub(crate) struct ConfirmUnit {
  spec: ConfirmSpec,
  remaining: Duration,
  finished: bool,
  host: UiHost,
  page: PageScaffold,
  buttons: ButtonRow,
  bounds: Vec<Rect>,
}

impl ConfirmUnit {
  /// Create a prompt with the cancel button selected.
  pub(crate) fn new(spec: ConfirmSpec) -> Self {
    let mut host = UiHost::new();
    Self {
      remaining: Duration::from_secs(u64::from(spec.cooldown_secs)),
      spec,
      finished: false,
      page: PageScaffold::new(&mut host),
      buttons: ButtonRow::new(&mut host, vec![], Default::default()),
      host,
      bounds: vec![],
    }
  }
  /// Configure the confirmation in the active route region.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("confirm", region, LayerBand::Session, 100)
      .with_occlusion_scope(OcclusionScope::Region(region))
      .with_timing(on_demand())
      .with_ime_lock(true)
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for ConfirmUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    self
      .host
      .hit_areas_mut()
      .set_blocker_group(Some(ctx.layer_group()));
    let actions = [
      ("cancel", &["esc"][..]),
      ("previous", &["left"]),
      ("next", &["right", "tab"]),
      ("activate", &["enter", "space"]),
    ]
    .map(|(action, keys)| ActionMapEntry {
      action: action.into(),
      description: action.into(),
      keys: keys.iter().map(|key| vec![(*key).into()]).collect(),
      priority: 0,
    });
    register_action_map(ctx, &actions);
    if !self.remaining.is_zero() {
      ctx.set_fixed_rate(Some(FixedRate::hz(10).expect("nonzero confirmation rate")));
    }
    self.refresh_buttons(ctx.env());
    ctx.request_render();
  }
  fn handle_event(
    &mut self,
    ctx: &mut HostContext<'_>,
    event: &EventEnvelope<UnitEvent<HostEvent>>,
  ) {
    match &event.payload {
      UnitEvent::Action(a) if a.state == KeyState::Pressed => match a.action.as_str() {
        "cancel" => self.activate(ctx, CANCEL),
        "activate" => {
          if let Some(index) = self.buttons.activate_selected() {
            self.activate(ctx, index);
          }
        }
        "previous" | "next" => {
          if a.action == "previous" {
            self.buttons.focus_prev();
          } else {
            self.buttons.focus_next();
          }
          ctx.request_render();
        }
        _ => {}
      },
      UnitEvent::Pointer(p) => {
        if p.event.kind == MouseEventKind::Press
          && p.event.button == Some(MouseButton::Right)
          && p
            .local
            .is_some_and(|(x, y)| !self.bounds.iter().any(|r| r.contains(x, y)))
        {
          self.activate(ctx, CANCEL);
          return;
        }
        let hits =
          self
            .host
            .handle_pointer(&EventEnvelope::new(event.sequence, event.frame, p.event));
        for result in self.buttons.handle_hit_events(&hits) {
          match result {
            ButtonRowEvent::Hovered(_) => ctx.request_render(),
            ButtonRowEvent::Activated(i) => self.activate(ctx, i),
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
        self.refresh_buttons(ctx.env());
        ctx.request_render();
      }
      UnitEvent::RouteActiveChanged { active: true } => {
        self.refresh_buttons(ctx.env());
        ctx.request_render();
      }
      UnitEvent::ViewportChanged { .. } => ctx.request_render(),
      _ => {}
    }
  }
  fn update(&mut self, ctx: &mut HostContext<'_>, fixed_dt: Duration) {
    let previous = self.seconds();
    self.remaining = self.remaining.saturating_sub(fixed_dt);
    if self.seconds() != previous {
      if self.remaining.is_zero() {
        ctx.set_fixed_rate(None);
      }
      self.refresh_buttons(ctx.env());
      ctx.request_render();
    }
  }
  fn render(
    &mut self,
    ctx: &mut HostContext<'_>,
    surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    let s = &self.spec;
    let page = PageScaffoldSpec::new(t(ctx.env(), s.namespace, s.title_key))
      .with_title_fg(Some(TextColor::Terminal(TerminalColor::BrightYellow)))
      .with_right_click_back(false);
    let mut body = DrawTextParams::new(0, 0, t(ctx.env(), s.namespace, s.description_key));
    body.params = s.description_params.clone();
    body.text_mode = TextMode::Auto;
    let mut lines = vec![body];
    if let Some(path) = &s.path_line {
      let mut line = DrawTextParams::new(0, 0, path);
      line.text_mode = TextMode::Plain;
      line.fg = Some(TextColor::Terminal(TerminalColor::BrightBlue));
      lines.push(line);
    }
    let mut render = host_render_context(ctx, surface);
    let layer = render.ensure_primary_layer(0, true, None);
    render.clear_primary_layer();
    self.host.begin_render();
    let area = self
      .page
      .render(&mut self.host, &mut render, layer, &page)
      .body_rect;
    self.bounds.clear();
    if area.width > 0 && area.height > 0 {
      let mut total = 0u16;
      for line in &mut lines {
        line.text_direction = render.text_direction;
        line.line_align = TextAlign::Center;
        line.wrap_mode = TextWrapMode::Auto;
        line.max_width = Some(area.width.min(BODY_WIDTH));
        line.max_height = Some(area.height);
        let size = measure_draw_text_size(line);
        line.x = render.center_x(size.width);
        line.y = total;
        total = total.saturating_add(size.height).saturating_add(1);
      }
      let start = area.y + area.height.saturating_sub(total.saturating_add(1)) / 2;
      let buttons_y = start.saturating_add(total).min(area.y + area.height - 1);
      for mut line in lines {
        line.y = start.saturating_add(line.y);
        if line.y < buttons_y {
          line.max_height = Some(buttons_y - line.y);
          render.render.draw_text(render.layers, layer, &line);
        }
      }
      self.bounds = self.buttons.render(
        &mut self.host,
        &mut render,
        layer,
        Rect {
          y: buttons_y,
          height: 1,
          ..area
        },
        3,
      );
    }
    self
      .host
      .end_render(EventSeq(next_event_seq()), render.frame_number);
    None
  }
  fn exit(&mut self, _ctx: &mut HostContext<'_>) {
    self.buttons.dispose(&mut self.host);
    self.page.dispose(&mut self.host);
    debug_assert!(self.host.hit_areas().is_empty());
  }
}

impl ConfirmUnit {
  fn seconds(&self) -> u128 {
    self.remaining.as_millis().div_ceil(1000)
  }
  fn refresh_buttons(&mut self, env: &HostEnv) {
    let s = &self.spec;
    let mut params = RichTextParams::default();
    for (key, token) in [(s.cancel_key, "esc"), (s.confirm_key, "enter")] {
      params
        .key_actions
        .insert(key.into(), vec![vec![token.into()]]);
    }
    let mut label = t(env, s.namespace, s.confirm_key);
    if !self.remaining.is_zero() {
      label.push_str(&format!(" ({}s)", self.seconds()));
    }
    self.buttons.set_buttons(
      &mut self.host,
      vec![
        ActionButton::new(t(env, s.namespace, s.cancel_key))
          .with_tone(ActionButtonTone::Neutral)
          .with_rich_params(Some(params.clone())),
        ActionButton::new(label)
          .with_tone(ActionButtonTone::Danger)
          .with_enabled(self.remaining.is_zero())
          .with_rich_params(Some(params)),
      ],
    );
  }
  fn activate(&mut self, ctx: &mut HostContext<'_>, index: usize) {
    if self.finished {
      return;
    }
    let command = match index {
      CANCEL => HostCommand::PopRoute,
      CONFIRM if self.remaining.is_zero() => HostCommand::ConfirmExecuted(self.spec.action.clone()),
      _ => return,
    };
    self.finished = true;
    ctx.emit_command(command);
  }
}

// Exercise each page through the production action, input and lifecycle paths.
#[cfg(test)]
pub(super) mod test_support {
  use super::*;
  use crate::host_engine::app::{
    EngineServices,
    host::{
      HostRegions, HostShell, close_scene, spawn,
      tests::{input, rendered_text},
    },
  };
  use crate::host_engine::services::{
    FrameService, FunnelInputEvent, InputBackendKind, Key, KeyTransition, KeyTransitionKind,
    PointerEvent,
    app_shell::{ShellServices, StepOutcome, UnitId, UnitTarget},
  };
  use std::{path::PathBuf, time::Instant};

  pub(crate) struct Scene {
    pub services: EngineServices,
    pub root: PathBuf,
    shell: HostShell,
    region: ViewportId,
    id: Option<UnitId>,
    now: Instant,
  }
  impl Scene {
    pub fn new() -> Self {
      let root = std::env::temp_dir().join(format!(
        "tg-core-page-{}-{}",
        std::process::id(),
        next_event_seq()
      ));
      std::fs::create_dir_all(root.join("data/profiles")).unwrap();
      let mut services = EngineServices::for_test(root.clone());
      services.env.i18n.load_embedded_fallback();
      let now = Instant::now();
      services.frames = FrameService::new(now);
      services.layout.resize_physical(120, 40);
      let region = HostRegions::initialize(&mut services.layout, false).main_slot;
      Self {
        services,
        root,
        shell: HostShell::new(),
        region,
        id: None,
        now,
      }
    }
    pub fn mount(
      &mut self,
      spec: fn(ViewportId) -> UnitSpec,
      unit: impl AppUnit<HostEnv, HostEvent, HostCommand> + 'static,
    ) {
      self.id = Some(spawn(
        &mut self.shell,
        &mut self.services,
        spec(self.region),
        unit,
      ));
      self.tick(0);
    }
    pub fn tick(&mut self, millis: u64) -> StepOutcome<HostCommand> {
      self.step(millis, vec![])
    }
    pub fn send(&mut self, event: HostEvent) -> StepOutcome<HostCommand> {
      self.step(20, vec![(UnitTarget::Unit(self.id.unwrap()), event)])
    }
    fn step(
      &mut self,
      millis: u64,
      events: Vec<(UnitTarget, HostEvent)>,
    ) -> StepOutcome<HostCommand> {
      self.now += Duration::from_millis(millis);
      let s = &mut self.services;
      s.env.tick_now = self.now;
      s.input.begin_frame();
      s.input.poll();
      let mut parts = ShellServices {
        layout: &mut s.layout,
        layers: &mut s.layers,
        actions: &mut s.actions,
        frames: &mut s.frames,
      };
      self.shell.sync_input_actions(&mut parts, &s.input);
      let result = self.shell.step_tick(
        self.now,
        &mut parts,
        &mut s.env,
        s.input.frame_events(),
        events,
        &[],
      );
      s.input.set_text_input_active(result.text_input_active);
      result
    }
    pub fn edge(&mut self, key: Key, kind: KeyTransitionKind) {
      input(
        &mut self.services,
        FunnelInputEvent::Key(KeyTransition {
          key,
          kind,
          modifiers: Default::default(),
          source: InputBackendKind::Mock,
          synthetic: false,
        }),
      );
    }
    pub fn key(&mut self, key: Key) -> StepOutcome<HostCommand> {
      self.edge(key, KeyTransitionKind::Press);
      self.edge(key, KeyTransitionKind::Release);
      self.tick(20)
    }
    pub fn pointer(
      &mut self,
      point: (u16, u16),
      kind: MouseEventKind,
      button: Option<MouseButton>,
    ) -> StepOutcome<HostCommand> {
      input(
        &mut self.services,
        FunnelInputEvent::Pointer(PointerEvent {
          position: Some(point),
          kind,
          button,
          scroll: None,
          modifiers: Default::default(),
        }),
      );
      self.tick(20)
    }
    pub fn click(&mut self, point: (u16, u16)) -> StepOutcome<HostCommand> {
      self.pointer(point, MouseEventKind::Press, Some(MouseButton::Left));
      self.pointer(point, MouseEventKind::Release, Some(MouseButton::Left))
    }
    pub fn text(&self) -> String {
      rendered_text(&self.services, &self.shell, self.id.unwrap())
    }
    pub fn locate(&self, label: &str) -> (u16, u16) {
      let layer = self.primary();
      let cells = &self.services.layers.layer(layer).unwrap().buffer;
      for (y, row) in cells
        .cells_slice()
        .chunks_exact(usize::from(cells.width()))
        .enumerate()
      {
        let line: String = row.iter().map(|c| c.text.as_str()).collect();
        if let Some(start) = line.find(label) {
          let mut bytes = 0;
          for (x, cell) in row.iter().enumerate() {
            if bytes == start && !cell.text.is_empty() {
              return (x as u16, y as u16);
            }
            bytes += cell.text.len();
          }
        }
      }
      panic!("Missing {label} in {}", self.text())
    }
    pub fn primary(&self) -> crate::host_engine::services::LayerId {
      self
        .services
        .layers
        .primary_layer(self.shell.unit_layer_group(self.id.unwrap()).unwrap())
        .unwrap()
    }
    pub fn tiny(&mut self) {
      self.services.layout.resize_physical(2, 2);
      self.tick(20);
    }
  }
  impl Drop for Scene {
    fn drop(&mut self) {
      close_scene(&mut self.shell, &mut self.services);
      assert_eq!(self.shell.unit_count(), 0);
      std::fs::remove_dir_all(&self.root).unwrap();
    }
  }
}

#[cfg(test)]
mod tests {
  use super::{test_support::Scene, *};
  use crate::host_engine::{app::host::ConfirmAction, services::Key};
  fn prompt(seconds: u8) -> Scene {
    let mut scene = Scene::new();
    let mut params = RichTextParams::default();
    params
      .values
      .insert("continue_game".into(), "First save".into());
    scene.mount(
      ConfirmUnit::spec,
      ConfirmUnit::new(ConfirmSpec {
        namespace: "cover_continue",
        title_key: "cover_continue.title",
        description_key: "cover_continue.tip",
        description_params: Some(params),
        path_line: Some("f%literal/path".into()),
        confirm_key: "cover_continue.start",
        cancel_key: "cover_continue.back",
        cooldown_secs: seconds,
        action: ConfirmAction::SecurityResetTerminal,
      }),
    );
    scene
  }
  #[test]
  fn cooldown_blocks_focus_and_click_then_releases_the_clock() {
    let mut scene = prompt(3);
    let text = scene.text();
    assert!(
      text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .contains("current game, First save.")
        && text.contains("f%literal/path")
        && text.contains("(3s)"),
      "{text}"
    );
    assert!(scene.key(Key::Right).commands.is_empty());
    let point = scene.locate("Start New Game");
    assert!(scene.click(point).commands.is_empty());
    for remaining in [2, 1, 0] {
      for _ in 0..10 {
        scene.tick(100);
      }
      scene.tick(20);
      if remaining != 0 {
        assert!(scene.text().contains(&format!("({remaining}s)")));
      }
    }
    assert!(!scene.text().contains("(1s)"));
    assert!(scene.tick(20).next_wakeup_deadline.is_none());
    scene.key(Key::Tab);
    assert!(matches!(
      scene.key(Key::Space).commands.as_slice(),
      [(
        _,
        HostCommand::ConfirmExecuted(ConfirmAction::SecurityResetTerminal)
      )]
    ));
    scene.tiny();
  }
  #[test]
  fn defaults_to_cancel_and_escape_is_always_available() {
    for (seconds, key) in [(0, Key::Enter), (3, Key::Esc), (3, Key::Enter)] {
      let mut scene = prompt(seconds);
      if seconds > 0 {
        scene.key(Key::Tab);
      }
      assert!(matches!(
        scene.key(key).commands.as_slice(),
        [(_, HostCommand::PopRoute)]
      ));
    }
    let mut scene = prompt(0);
    let point = scene.locate("Start New Game");
    assert!(matches!(
      scene.click(point).commands.as_slice(),
      [(_, HostCommand::ConfirmExecuted(_))]
    ));
  }
}
