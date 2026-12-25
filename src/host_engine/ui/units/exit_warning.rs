//! Run the exceptional exit message and fixed-step countdown.

use std::time::Duration;

use super::page::{join_rich_fragments, render_centered_panel};
use crate::host_engine::app::host::{HostCommand, HostContext, HostEnv, HostEvent, on_demand};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, FixedRate, OcclusionPolicy, RenderSurface, UnitEvent, UnitSpec,
};
use crate::host_engine::services::{DrawTextParams, EventEnvelope, RichTextParams, TextMode};
use crate::host_engine::services::{LayerBand, ViewportId};
use tg_core_input::{ActionBinding, InputTrigger, Key, KeyState, TriggerPattern};

const HOLD: Duration = Duration::from_secs(3);
const EXIT_ACTION: &str = "exit_warning.exit_now";

#[derive(Default)]
pub(crate) struct ExitWarningUnit {
  elapsed: Duration,
}

impl ExitWarningUnit {
  /// Configure a full-screen exceptional exit unit with a 10 Hz clock.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("exit-warning", region, LayerBand::Overlay, 900)
      .with_occlusion(OcclusionPolicy::Opaque)
      .with_ime_lock(true)
      .with_timing(
        on_demand().with_fixed_rate(Some(FixedRate::hz(10).expect("nonzero constant rate"))),
      )
  }

  fn remaining_seconds(&self) -> u128 {
    HOLD.saturating_sub(self.elapsed).as_millis().div_ceil(1000)
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for ExitWarningUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    ctx.set_actions(vec![ActionBinding {
      action: EXIT_ACTION.into(),
      priority: 0,
      pattern: TriggerPattern::single(InputTrigger::Key(Key::Esc)),
    }]);
  }

  fn handle_event(
    &mut self,
    ctx: &mut HostContext<'_>,
    event: &EventEnvelope<UnitEvent<HostEvent>>,
  ) {
    if let UnitEvent::Action(action) = &event.payload
      && action.action == EXIT_ACTION
      && action.state == KeyState::Pressed
    {
      ctx.emit_command(HostCommand::ExitExceptionNow);
    }
  }

  fn update(&mut self, ctx: &mut HostContext<'_>, fixed_dt: Duration) {
    let previous = self.remaining_seconds();
    let old = self.elapsed;
    self.elapsed = self.elapsed.saturating_add(fixed_dt);
    if self.remaining_seconds() != previous {
      ctx.request_render();
    }
    if old < HOLD && self.elapsed >= HOLD {
      ctx.emit_command(HostCommand::ExitExceptionNow);
    }
  }

  fn render(
    &mut self,
    ctx: &mut HostContext<'_>,
    surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    let i18n = &ctx.env().i18n;
    let lines = [
      ("exit_warning.title.exception", "Unexpected Exit"),
      (
        "exit_warning.exception.tip",
        "The application encountered an error. Check the log for details.",
      ),
      (
        "exit_warning.exception.countdown",
        "Closing in {value:second} s.",
      ),
      (
        "exit_warning.exception.exit",
        "{key:exit_warning.exit_now} Exit Now",
      ),
    ]
    .map(|(key, english)| {
      i18n
        .try_get_runtime_text("exit_warning", key)
        .unwrap_or(english)
    });
    let mut params = RichTextParams::default();
    params
      .values
      .insert("second".into(), self.remaining_seconds().to_string());
    params
      .key_actions
      .insert(EXIT_ACTION.into(), vec![vec!["esc".into()]]);
    let mut draw = DrawTextParams::new(0, 0, join_rich_fragments(lines, "\n\n"));
    draw.text_mode = TextMode::Rich;
    draw.params = Some(params);
    render_centered_panel(ctx, surface, draw);
    None
  }
}
