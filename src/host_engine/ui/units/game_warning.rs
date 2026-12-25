//! Show a game failure and return to the list after five seconds or an explicit dismissal.

use super::page::{host_render_context, register_action_map, t};
use crate::host_engine::app::host::{
  DomainMask, GameWarningSpec, HostCommand, HostContext, HostEnv, HostEvent, on_demand,
};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, FixedRate, OcclusionScope, RenderSurface, UnitEvent, UnitSpec,
};
use crate::host_engine::services::ui::{PageScaffold, PageScaffoldSpec, TextWrapMode, UiHost};
use crate::host_engine::services::{
  ActionMapEntry, DrawTextParams, EventEnvelope, EventSeq, KeyState, LayerBand, MouseButton,
  MouseEventKind, RichTextParams, TerminalColor, TextAlign, TextColor, TextMode, ViewportId,
  WindowEvent, measure_draw_text_size, next_event_seq,
};
use std::time::Duration;

const COUNTDOWN: u64 = 5;
const BACK: &str = "game_warning.back";
const ALERT: TextColor = TextColor::Terminal(TerminalColor::BrightRed);

/// A timed failure page for one game session.
///
/// # Fields
///
/// * `spec` - Optional error and preservation details.
/// * `elapsed` - Active time on the page.
/// * `returned` - Guard against duplicate dismissals on the final tick.
/// * `host`, `page` - Local interaction and layout state.
pub(crate) struct GameWarningUnit {
  spec: GameWarningSpec,
  elapsed: Duration,
  returned: bool,
  host: UiHost,
  page: PageScaffold,
}

impl GameWarningUnit {
  /// Create a fresh countdown for this failure.
  pub(crate) fn new(spec: GameWarningSpec) -> Self {
    let mut host = UiHost::new();
    Self {
      spec,
      elapsed: Duration::ZERO,
      returned: false,
      page: PageScaffold::new(&mut host),
      host,
    }
  }
  /// Schedule fixed updates without continuous rendering.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("game-warning", region, LayerBand::Session, 100)
      .with_occlusion_scope(OcclusionScope::Region(region))
      .with_timing(
        on_demand().with_fixed_rate(Some(FixedRate::hz(10).expect("nonzero countdown rate"))),
      )
      .with_ime_lock(true)
  }
}
impl AppUnit<HostEnv, HostEvent, HostCommand> for GameWarningUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    self
      .host
      .hit_areas_mut()
      .set_blocker_group(Some(ctx.layer_group()));
    register_action_map(
      ctx,
      &[ActionMapEntry {
        action: BACK.into(),
        description: "Return to the game list".into(),
        keys: vec![vec!["esc".into()], vec!["enter".into()]],
        priority: 0,
      }],
    );
    ctx.request_render();
  }
  fn handle_event(
    &mut self,
    ctx: &mut HostContext<'_>,
    event: &EventEnvelope<UnitEvent<HostEvent>>,
  ) {
    match &event.payload {
      UnitEvent::Action(a) if a.action == BACK && a.state == KeyState::Pressed => self.dismiss(ctx),
      UnitEvent::Pointer(p)
        if p.inside_viewport
          && p.event.kind == MouseEventKind::Press
          && matches!(p.event.button, Some(MouseButton::Left | MouseButton::Right)) =>
      {
        self.dismiss(ctx)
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
        ctx.request_render()
      }
      UnitEvent::ViewportChanged { .. } | UnitEvent::RouteActiveChanged { active: true } => {
        ctx.request_render()
      }
      _ => {}
    }
  }
  fn update(&mut self, ctx: &mut HostContext<'_>, dt: Duration) {
    let old = self.seconds();
    self.elapsed = self.elapsed.saturating_add(dt);
    if self.seconds() == 0 {
      self.dismiss(ctx);
    } else if self.seconds() != old {
      ctx.request_render();
    }
  }
  fn render(
    &mut self,
    ctx: &mut HostContext<'_>,
    surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    let label = |key| t(ctx.env(), "game_warning", key);
    let page = PageScaffoldSpec::new(label("game_warning.title"))
      .with_title_fg(Some(ALERT))
      .with_right_click_back(false);
    let mut params = RichTextParams::default();
    params
      .values
      .insert("second".into(), self.seconds().to_string());
    params
      .key_actions
      .insert(BACK.into(), vec![vec!["esc".into()], vec!["enter".into()]]);
    let mut lines = [
      Some("game_warning.tip"),
      self.spec.reason_key,
      self
        .spec
        .save_preserved
        .then_some("game_warning.save_preserved"),
      Some("game_warning.countdown"),
      Some(BACK),
    ]
    .into_iter()
    .flatten()
    .map(|key| {
      let mut line = DrawTextParams::new(0, 0, label(key));
      line.text_mode = TextMode::Auto;
      line.line_align = TextAlign::Center;
      line.text_direction = ctx.env().i18n.text_direction();
      line.wrap_mode = TextWrapMode::Auto;
      if matches!(key, "game_warning.countdown" | BACK) {
        line.fg = Some(ALERT);
        line.params = Some(params.clone());
      }
      line
    })
    .collect::<Vec<_>>();
    let mut render = host_render_context(ctx, surface);
    let layer = render.ensure_primary_layer(0, true, None);
    render.clear_primary_layer();
    self.host.begin_render();
    let area = self
      .page
      .render(&mut self.host, &mut render, layer, &page)
      .body_rect;
    if area.width != 0 && area.height != 0 {
      let mut height = 0u16;
      for line in &mut lines {
        line.max_width = Some(area.width.min(76));
        line.max_height = Some(area.height);
        let size = measure_draw_text_size(line);
        line.x = render.center_x(size.width);
        line.y = height;
        height = height.saturating_add(size.height).saturating_add(1);
      }
      let start = area.y + area.height.saturating_sub(height.saturating_sub(1)) / 2;
      for mut line in lines {
        line.y = start.saturating_add(line.y);
        if line.y >= area.y + area.height {
          break;
        }
        line.max_height = Some(area.y + area.height - line.y);
        render.render.draw_text(render.layers, layer, &line);
      }
    }
    self
      .host
      .end_render(EventSeq(next_event_seq()), render.frame_number);
    None
  }
  fn exit(&mut self, _ctx: &mut HostContext<'_>) {
    self.page.dispose(&mut self.host);
    debug_assert!(self.host.hit_areas().is_empty());
  }
}
impl GameWarningUnit {
  fn seconds(&self) -> u64 {
    COUNTDOWN.saturating_sub(self.elapsed.as_secs())
  }
  fn dismiss(&mut self, ctx: &mut HostContext<'_>) {
    if !self.returned {
      self.returned = true;
      ctx.set_fixed_rate(None);
      // TODO(biz-lua-game-fault-trigger): enter this route from the Lua fault handler.
      ctx.emit_command(HostCommand::ReturnFromGameWarning);
    }
  }
}
#[cfg(test)]
mod tests {
  use super::super::confirm::test_support::Scene;
  use super::*;
  use crate::host_engine::services::Key;
  fn warning() -> Scene {
    let mut s = Scene::new();
    s.mount(
      GameWarningUnit::spec,
      GameWarningUnit::new(GameWarningSpec {
        reason_key: Some("game_warning.memory_exceeded"),
        save_preserved: true,
      }),
    );
    s
  }
  #[test]
  fn renders_reason_and_returns_once_at_five_seconds() {
    let mut s = warning();
    let text = s.text();
    for label in [
      "Game crashed",
      "memory limit",
      "save has been preserved",
      "in 5 seconds",
      "Return now",
    ] {
      assert!(text.contains(label), "{text}");
    }
    assert!(!text.contains("{key:"));
    for _ in 0..49 {
      assert!(s.tick(100).commands.is_empty());
    }
    assert!(s.text().contains("in 1 seconds"));
    assert!(matches!(
      s.tick(100).commands.as_slice(),
      [(_, HostCommand::ReturnFromGameWarning)]
    ));
    assert!(s.key(Key::Enter).commands.is_empty());
    s.tiny();
  }
  #[test]
  fn both_keys_and_both_buttons_dismiss_immediately() {
    for key in [Key::Esc, Key::Enter] {
      assert!(matches!(
        warning().key(key).commands.as_slice(),
        [(_, HostCommand::ReturnFromGameWarning)]
      ));
    }
    for button in [MouseButton::Left, MouseButton::Right] {
      assert!(matches!(
        warning()
          .pointer((1, 1), MouseEventKind::Press, Some(button))
          .commands
          .as_slice(),
        [(_, HostCommand::ReturnFromGameWarning)]
      ));
    }
  }
}
