//! Edit and preview the custom top toolbar text.

use crate::host_engine::app::host::{
  DomainMask, HostCommand, HostContext, HostEnv, HostEvent, on_demand,
};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, OcclusionScope, RenderSurface, UnitEvent, UnitSpec,
};
use crate::host_engine::services::ui::{
  ActionButton, ActionButtonTone, ButtonRow, ButtonRowEvent, PageScaffold, PageScaffoldSpec,
  TextInput, TextInputAction, TextInputMode, TextInputOptions, TextInputStyle, TextWrapMode,
  UiHost,
};
use crate::host_engine::services::{
  ActionMapEntry, DrawTextParams, EditCommand, EventEnvelope, EventSeq, KeyState, LayerBand,
  TextMode, ViewportId, WindowEvent, measure_draw_text_size, next_event_seq,
};

use super::page::{host_key_rich_params, host_render_context, register_action_map, t};

const CANCEL: usize = 0;
const SAVE: usize = 1;
const ACTION_CANCEL: &str = "toolbar_custom.cancel";
const ACTION_SAVE: &str = "toolbar_custom.save";
const ACTION_PREVIOUS: &str = "toolbar_custom.previous";
const ACTION_NEXT: &str = "toolbar_custom.next";

/// A live top-toolbar text editor with a preview that is cleared on exit.
pub(crate) struct ToolbarCustomUnit {
  host: UiHost,
  page: PageScaffold,
  input: Option<TextInput>,
  buttons: ButtonRow,
  draft: String,
  closed: bool,
}

impl ToolbarCustomUnit {
  /// Create the toolbar custom unit.
  pub(crate) fn new() -> Self {
    let mut host = UiHost::new();
    let page = PageScaffold::new(&mut host);
    let buttons = ButtonRow::new(&mut host, Vec::new(), Default::default());
    Self {
      host,
      page,
      input: None,
      buttons,
      draft: String::new(),
      closed: false,
    }
  }

  /// Configure the main-slot route.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("toolbar-custom", region, LayerBand::Session, 100)
      .with_occlusion_scope(OcclusionScope::Region(region))
      .with_timing(on_demand())
      .with_ime_lock(true)
  }

  fn action_map() -> [ActionMapEntry; 4] {
    [
      ActionMapEntry {
        action: ACTION_CANCEL.into(),
        description: "Cancel toolbar customization".into(),
        keys: vec![vec!["esc".into()]],
        priority: 0,
      },
      ActionMapEntry {
        action: ACTION_SAVE.into(),
        description: "Save toolbar customization".into(),
        keys: vec![vec!["ctrl".into(), "s".into()]],
        priority: 0,
      },
      ActionMapEntry {
        action: ACTION_PREVIOUS.into(),
        description: "Focus previous action".into(),
        keys: vec![vec!["left".into()], vec!["shift".into(), "tab".into()]],
        priority: 0,
      },
      ActionMapEntry {
        action: ACTION_NEXT.into(),
        description: "Focus next action".into(),
        keys: vec![vec!["right".into()], vec!["tab".into()]],
        priority: 0,
      },
    ]
  }

  fn refresh_buttons(&mut self, env: &HostEnv) {
    self.buttons.set_buttons(
      &mut self.host,
      vec![
        ActionButton::new(t(env, "toolbar_custom", "toolbar_custom.button.cancel"))
          .with_tone(ActionButtonTone::Neutral),
        ActionButton::new(t(env, "toolbar_custom", "toolbar_custom.button.save"))
          .with_tone(ActionButtonTone::Primary),
      ],
    );
  }

  fn ensure_input(&mut self, env: &HostEnv, focused: bool) {
    if let Some(input) = &mut self.input {
      input.dispose(&mut self.host);
    }
    let mut input = TextInput::new(
      &mut self.host,
      TextInputOptions {
        mode: TextInputMode::SingleLine,
        initial_text: self.draft.clone(),
        max_chars: None,
        placeholder: t(env, "toolbar_custom", "toolbar_custom.placeholder"),
        enabled: true,
      },
      TextInputStyle::default(),
    );
    if focused {
      input.set_focused(true);
    }
    self.input = Some(input);
  }

  fn process_input_actions(&mut self, ctx: &mut HostContext<'_>, actions: Vec<TextInputAction>) {
    for action in actions {
      match action {
        TextInputAction::Changed(text) => {
          self.draft = text.clone();
          ctx.emit_command(HostCommand::SetTopBarPreview(Some(text)));
          ctx.request_render();
        }
        TextInputAction::Submitted(text) => {
          self.draft = text;
          self.save(ctx);
        }
        TextInputAction::Copy(text) | TextInputAction::Cut(text) => {
          ctx.emit_command(HostCommand::CopyToClipboard {
            text,
            feedback: None,
          });
        }
        TextInputAction::RequestPaste => ctx.emit_command(HostCommand::RequestClipboardPaste),
        TextInputAction::Cancelled(text) => {
          self.draft = text;
          self.close(ctx);
        }
        TextInputAction::Focused => ctx.set_text_input_focus(true),
        TextInputAction::Blurred => ctx.set_text_input_focus(false),
      }
    }
  }

  fn save(&mut self, ctx: &mut HostContext<'_>) {
    if self.closed {
      return;
    }
    let mut profile = ctx.env().effective_display_settings();
    profile.top_toolbar_custom_text = self.draft.clone();
    self.closed = true;
    // TODO(biz-toolbar-custom-persist): Persist through the display settings command.
    ctx.emit_command(HostCommand::ApplySessionDisplaySettings(profile));
    ctx.emit_command(HostCommand::SetTopBarPreview(None));
    ctx.emit_command(HostCommand::PopRoute);
  }

  fn close(&mut self, ctx: &mut HostContext<'_>) {
    if self.closed {
      return;
    }
    self.closed = true;
    ctx.set_text_input_focus(false);
    ctx.emit_command(HostCommand::SetTopBarPreview(None));
    ctx.emit_command(HostCommand::PopRoute);
  }

  fn cancel_interactions(&mut self, ctx: &mut HostContext<'_>, sequence: EventSeq, frame: u64) {
    self.host.cancel_interactions(sequence, frame);
    if let Some(input) = &mut self.input {
      input.set_focused(false);
    }
    ctx.set_text_input_focus(false);
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for ToolbarCustomUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    self
      .host
      .hit_areas_mut()
      .set_blocker_group(Some(ctx.layer_group()));
    let actions = Self::action_map();
    register_action_map(ctx, &actions);
    self.draft = ctx
      .env()
      .effective_display_settings()
      .top_toolbar_custom_text;
    self.ensure_input(ctx.env(), true);
    self.refresh_buttons(ctx.env());
    ctx.set_text_input_focus(true);
    ctx.emit_command(HostCommand::SetTopBarPreview(Some(self.draft.clone())));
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
          ACTION_CANCEL => self.close(ctx),
          ACTION_SAVE => self.save(ctx),
          ACTION_PREVIOUS => {
            self.buttons.focus_prev();
            ctx.request_render();
          }
          ACTION_NEXT => {
            self.buttons.focus_next();
            ctx.request_render();
          }
          _ => {}
        }
      }
      UnitEvent::Text(text_event) => {
        if matches!(
          text_event,
          crate::host_engine::services::ui::TextInputEvent::Edit(EditCommand::Escape)
        ) {
          self.close(ctx);
          return;
        }
        if let Some(input) = &mut self.input {
          let outcome = input.handle_text_event(text_event);
          self.process_input_actions(ctx, outcome.actions);
          if outcome.redraw {
            ctx.request_render();
          }
        }
      }
      UnitEvent::Pointer(pointer) => {
        let envelope = EventEnvelope::new(event.sequence, event.frame, pointer.event);
        let hits = self.host.handle_pointer(&envelope);
        let input_outcome = self.input.as_mut().map(|input| {
          let outcome = input.handle_hit_events(&hits);
          (outcome, input.is_focused())
        });
        if let Some((outcome, focused)) = input_outcome {
          let handled = outcome.handled;
          self.process_input_actions(ctx, outcome.actions);
          if handled {
            ctx.set_text_input_focus(focused);
            ctx.request_render();
          }
        }
        for result in self.buttons.handle_hit_events(&hits) {
          match result {
            ButtonRowEvent::Hovered(_) => ctx.request_render(),
            ButtonRowEvent::Activated(index) => match index {
              CANCEL => self.close(ctx),
              SAVE => self.save(ctx),
              _ => {}
            },
          }
        }
        if !self.page.handle_hit_events(&hits).is_empty() {
          self.close(ctx);
        }
      }
      UnitEvent::Custom(HostEvent::ClipboardPasted(text)) => {
        if let Some(input) = &mut self.input {
          let outcome = input.paste(text);
          self.process_input_actions(ctx, outcome.actions);
        }
      }
      UnitEvent::OcclusionChanged { current, .. } if current.input_blocked => {
        self.cancel_interactions(ctx, event.sequence, event.frame);
      }
      UnitEvent::FocusChanged { focused: false }
      | UnitEvent::RouteActiveChanged { active: false }
      | UnitEvent::Window(WindowEvent::FocusChanged { focused: false }) => {
        self.cancel_interactions(ctx, event.sequence, event.frame);
      }
      UnitEvent::Custom(HostEvent::DomainChanged(mask)) if mask.contains(DomainMask::I18N) => {
        let focused = self.input.as_ref().is_some_and(TextInput::is_focused);
        self.ensure_input(ctx.env(), focused);
        self.refresh_buttons(ctx.env());
        ctx.set_text_input_focus(focused);
        ctx.request_render();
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
    let env = ctx.env();
    let title = t(env, "toolbar_custom", "toolbar_custom.title");
    let tip = t(env, "toolbar_custom", "toolbar_custom.tip");
    let key_params = host_key_rich_params(env);
    let hints = vec![
      t(env, "toolbar_custom", "toolbar_custom.action.back"),
      t(env, "toolbar_custom", "toolbar_custom.action.save"),
    ];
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
    let mut tip_draw = DrawTextParams::new(body.x, body.y, tip);
    tip_draw.params = Some(key_params);
    tip_draw.text_direction = render.text_direction;
    tip_draw.text_mode = TextMode::Auto;
    tip_draw.wrap_mode = TextWrapMode::Auto;
    tip_draw.max_width = Some(body.width);
    tip_draw.max_height = Some(body.height.min(3));
    let tip_height = measure_draw_text_size(&tip_draw).height.min(body.height);
    render.render.draw_text(render.layers, layer, &tip_draw);
    let button_y = body.y.saturating_add(body.height.saturating_sub(1));
    let field_y = body
      .y
      .saturating_add(tip_height.saturating_add(1))
      .min(button_y);
    let field_rect = crate::host_engine::services::Rect {
      x: body.x,
      y: field_y,
      width: body.width,
      height: u16::from(body.width > 0 && body.height > 1),
    };
    let caret = self
      .input
      .as_mut()
      .and_then(|input| input.render(&mut self.host, &mut render, layer, field_rect));
    let button_rect = crate::host_engine::services::Rect {
      x: body.x,
      y: button_y,
      width: body.width,
      height: u16::from(body.height > 0),
    };
    if button_rect.height > 0 {
      self
        .buttons
        .render(&mut self.host, &mut render, layer, button_rect, 2);
    }
    self
      .host
      .end_render(EventSeq(next_event_seq()), render.frame_number);
    caret.map(|(x, y)| CursorAnchor::Local { x, y })
  }

  fn exit(&mut self, ctx: &mut HostContext<'_>) {
    self.buttons.dispose(&mut self.host);
    if let Some(input) = &mut self.input {
      input.dispose(&mut self.host);
    }
    self.page.dispose(&mut self.host);
    ctx.set_text_input_focus(false);
    ctx.emit_command(HostCommand::SetTopBarPreview(None));
    debug_assert!(self.host.hit_areas().is_empty());
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn clipboard_paste_updates_preview_and_escape_clears_it() {
    let mut scene = super::super::confirm::test_support::Scene::new();
    scene.mount(ToolbarCustomUnit::spec, ToolbarCustomUnit::new());
    assert!(matches!(
      scene
        .send(HostEvent::ClipboardPasted("preview text".into()))
        .commands
        .as_slice(),
      [(_, HostCommand::SetTopBarPreview(Some(text)))] if text == "preview text"
    ));
    let result = scene.key(crate::host_engine::services::Key::Esc);
    assert!(matches!(
      result.commands.as_slice(),
      [
        (_, HostCommand::SetTopBarPreview(None)),
        (_, HostCommand::PopRoute)
      ]
    ));
    scene.tiny();
  }

  #[test]
  fn submitting_applies_the_draft_and_clears_the_preview() {
    let mut scene = super::super::confirm::test_support::Scene::new();
    scene.mount(ToolbarCustomUnit::spec, ToolbarCustomUnit::new());
    scene.send(HostEvent::ClipboardPasted("saved text".into()));
    let save = scene.locate("Save");
    let result = scene.click(save);
    assert!(matches!(
      result.commands.as_slice(),
      [(_, HostCommand::ApplySessionDisplaySettings(profile)), (_, HostCommand::SetTopBarPreview(None)), (_, HostCommand::PopRoute)]
        if profile.top_toolbar_custom_text == "saved text"
    ));
  }
}
