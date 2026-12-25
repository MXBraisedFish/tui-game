//! Configure an archive export before submitting it to the application.

use std::path::{Path, PathBuf};

use crate::host_engine::app::host::{
  DomainMask, HostCommand, HostContext, HostEnv, HostEvent, on_demand,
};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, OcclusionScope, RenderSurface, UnitEvent, UnitSpec,
};
use crate::host_engine::services::ui::{
  ActionButton, ActionButtonTone, ButtonRow, ButtonRowEvent, HitAreaEvent, MenuList, MenuListEvent,
  MenuListItem, PageScaffold, PageScaffoldSpec, TextInput, TextInputAction, TextInputMode,
  TextInputOptions, TextInputStyle, TextWrapMode, UiHost, UiRenderContext,
};
use crate::host_engine::services::{
  ActionMapEntry, DrawTextParams, EventEnvelope, EventSeq, ExportFormat, ExportScope,
  ExportService, KeyState, LayerBand, MouseButton, MouseEventKind, Rect, TerminalColor, TextColor,
  TextMode, ViewportId, WindowEvent, measure_draw_text_size, next_event_seq,
};

use super::page::{
  host_key_rich_params, host_render_context, join_rich_fragments, register_action_map, t,
};

const CANCEL_BUTTON: usize = 0;
const SUBMIT_BUTTON: usize = 1;
const ACTION_UP: &str = "export_settings.up";
const ACTION_DOWN: &str = "export_settings.down";
const ACTION_PREVIOUS: &str = "export_settings.previous";
const ACTION_NEXT: &str = "export_settings.next";
const ACTION_CONFIRM: &str = "export_settings.confirm";
const ACTION_CANCEL: &str = "export_settings.back";
const ACTION_SUBMIT: &str = "export_settings.submit";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EditField {
  Name,
  Path,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FocusTarget {
  Name,
  Path,
  Format,
  Cancel,
  Submit,
}

impl FocusTarget {
  fn next(self) -> Self {
    match self {
      Self::Name => Self::Path,
      Self::Path => Self::Format,
      Self::Format => Self::Cancel,
      Self::Cancel => Self::Submit,
      Self::Submit => Self::Name,
    }
  }

  fn previous(self) -> Self {
    match self {
      Self::Name => Self::Submit,
      Self::Path => Self::Name,
      Self::Format => Self::Path,
      Self::Cancel => Self::Format,
      Self::Submit => Self::Cancel,
    }
  }
}

/// An export form with validated paths, editable fields, and a format selector.
pub(crate) struct ExportSettingsUnit {
  scope: ExportScope,
  root_dir: PathBuf,
  host: UiHost,
  page: PageScaffold,
  name_input: Option<TextInput>,
  path_input: Option<TextInput>,
  format_menu: MenuList,
  buttons: ButtonRow,
  format: ExportFormat,
  focus: FocusTarget,
  editing: Option<EditField>,
  name_draft: String,
  path_draft: String,
  name_valid: bool,
  path_valid: bool,
}

impl ExportSettingsUnit {
  /// Create an export settings unit for one deployment data scope.
  pub(crate) fn new(scope: ExportScope) -> Self {
    let mut host = UiHost::new();
    let page = PageScaffold::new(&mut host);
    let format_menu = MenuList::new(&mut host, Vec::new(), Default::default());
    let buttons = ButtonRow::new(&mut host, Vec::new(), Default::default());
    Self {
      scope,
      root_dir: PathBuf::new(),
      host,
      page,
      name_input: None,
      path_input: None,
      format_menu,
      buttons,
      format: ExportFormat::Zip,
      focus: FocusTarget::Name,
      editing: None,
      name_draft: String::new(),
      path_draft: String::new(),
      name_valid: true,
      path_valid: false,
    }
  }

  /// Configure the main-slot export route.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("export-settings", region, LayerBand::Session, 100)
      .with_occlusion_scope(OcclusionScope::Region(region))
      .with_timing(on_demand())
      .with_ime_lock(true)
  }

  fn action_map() -> Vec<ActionMapEntry> {
    let mut entries = [
      (ACTION_UP, "Focus previous export setting", &["up"][..]),
      (ACTION_DOWN, "Focus next export setting", &["down"][..]),
      (ACTION_PREVIOUS, "Select the previous format", &["left"][..]),
      (ACTION_NEXT, "Select the next format", &["right"][..]),
      (
        ACTION_CONFIRM,
        "Edit, switch, or activate the selected setting",
        &["enter", "space"][..],
      ),
      (
        ACTION_CANCEL,
        "Cancel editing or return to storage settings",
        &["esc"][..],
      ),
    ]
    .map(|(action, description, keys)| ActionMapEntry {
      action: action.into(),
      description: description.into(),
      keys: keys.iter().map(|key| vec![(*key).into()]).collect(),
      priority: 0,
    })
    .to_vec();
    entries.push(ActionMapEntry {
      action: ACTION_SUBMIT.into(),
      description: "Submit the export".into(),
      keys: vec![vec!["ctrl".into(), "s".into()]],
      priority: 0,
    });
    entries
  }

  fn scope_key(&self) -> &'static str {
    match self.scope {
      ExportScope::Cache => "export_settings.scope.cache",
      ExportScope::Log => "export_settings.scope.log",
      ExportScope::Mod => "export_settings.scope.mod",
      ExportScope::Profile => "export_settings.scope.profile",
      ExportScope::Data => "export_settings.scope.data",
    }
  }

  fn format_key(format: ExportFormat) -> &'static str {
    match format {
      ExportFormat::Zip => "export_settings.set.type.zip",
      ExportFormat::Tar => "export_settings.set.type.tar",
      ExportFormat::TarGz => "export_settings.set.type.tar.gz",
    }
  }

  fn cycle_format(&mut self, forward: bool) {
    self.format = match (self.format, forward) {
      (ExportFormat::Zip, true) | (ExportFormat::TarGz, false) => ExportFormat::Tar,
      (ExportFormat::Tar, true) | (ExportFormat::Zip, false) => ExportFormat::TarGz,
      (ExportFormat::TarGz, true) | (ExportFormat::Tar, false) => ExportFormat::Zip,
    };
  }

  fn refresh_controls(&mut self, env: &HostEnv) {
    self.format_menu.set_items(
      &mut self.host,
      vec![
        MenuListItem::new(t(env, "export_settings", "export_settings.set.type")).with_value(t(
          env,
          "export_settings",
          Self::format_key(self.format),
        )),
      ],
    );
    let params = Some(host_key_rich_params(env));
    let can_submit = self.can_submit();
    self.buttons.set_buttons(
      &mut self.host,
      vec![
        ActionButton::new(t(env, "export_settings", "export_settings.action.back"))
          .with_tone(ActionButtonTone::Neutral)
          .with_rich_params(params.clone()),
        ActionButton::new(t(
          env,
          "export_settings",
          "export_settings.action.confirm_export",
        ))
        .with_tone(ActionButtonTone::Primary)
        .with_enabled(can_submit)
        .with_rich_params(params),
      ],
    );
    match self.focus {
      FocusTarget::Cancel => {
        self.buttons.focus_index(CANCEL_BUTTON);
      }
      FocusTarget::Submit if self.can_submit() => {
        self.buttons.focus_index(SUBMIT_BUTTON);
      }
      FocusTarget::Submit => {
        self.focus = FocusTarget::Cancel;
        self.buttons.focus_index(CANCEL_BUTTON);
      }
      _ => {}
    }
  }

  fn replace_inputs(&mut self, env: &HostEnv) {
    if let Some(mut input) = self.name_input.take() {
      input.dispose(&mut self.host);
    }
    if let Some(mut input) = self.path_input.take() {
      input.dispose(&mut self.host);
    }
    let scope = env
      .i18n
      .get_runtime_text("export_settings", self.scope_key());
    let name_placeholder = t(env, "export_settings", "export_settings.set.name.default")
      .replace("{type}", scope.trim_start_matches("f%"))
      .replace("{time}", "YYYY-MM-DD HH-MM-SS");
    let path_placeholder = t(env, "export_settings", "export_settings.set.path.default")
      .replace("{root}", &env.storage.root_dir().to_string_lossy());
    self.name_input = Some(TextInput::new(
      &mut self.host,
      TextInputOptions {
        mode: TextInputMode::SingleLine,
        initial_text: self.name_draft.clone(),
        max_chars: Some(128),
        placeholder: name_placeholder,
        enabled: true,
      },
      TextInputStyle::default(),
    ));
    self.path_input = Some(TextInput::new(
      &mut self.host,
      TextInputOptions {
        mode: TextInputMode::SingleLine,
        initial_text: self.path_draft.clone(),
        max_chars: None,
        placeholder: path_placeholder,
        enabled: true,
      },
      TextInputStyle::default(),
    ));
  }

  fn update_validation(&mut self) {
    self.name_valid = Self::valid_name(&self.name_draft);
    self.path_valid = Self::valid_path(&self.path_draft, &self.root_dir);
  }

  fn valid_name(name: &str) -> bool {
    name.trim().is_empty() || ExportService::valid_file_stem(name)
  }

  fn valid_path(path: &str, root_dir: &Path) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() {
      return root_dir.is_absolute() && root_dir.exists() && root_dir.is_dir();
    }
    let path = Path::new(trimmed);
    path.is_absolute() && path.exists() && path.is_dir()
  }

  fn can_submit(&self) -> bool {
    self.name_valid && self.path_valid
  }

  fn export_arguments(&self) -> Option<(String, String, ExportFormat)> {
    if !self.can_submit() {
      return None;
    }
    let output_dir = if self.path_draft.trim().is_empty() {
      self.root_dir.to_string_lossy().into_owned()
    } else {
      self.path_draft.trim().to_owned()
    };
    Some((self.name_draft.trim().to_owned(), output_dir, self.format))
  }

  fn set_focus(&mut self, focus: FocusTarget) {
    self.focus = focus;
    match focus {
      FocusTarget::Cancel => {
        self.buttons.focus_index(CANCEL_BUTTON);
      }
      FocusTarget::Submit => {
        self.buttons.focus_index(SUBMIT_BUTTON);
      }
      _ => {}
    }
  }

  fn move_focus(&mut self, forward: bool) {
    let focus = if forward {
      self.focus.next()
    } else {
      self.focus.previous()
    };
    if focus == FocusTarget::Submit && !self.can_submit() {
      self.set_focus(if forward {
        FocusTarget::Cancel
      } else {
        FocusTarget::Format
      });
      return;
    }
    self.set_focus(focus);
  }

  fn begin_edit(&mut self, ctx: &mut HostContext<'_>, field: EditField) {
    if self.editing != Some(field) {
      self.commit_editor(ctx);
    }
    self.set_focus(match field {
      EditField::Name => FocusTarget::Name,
      EditField::Path => FocusTarget::Path,
    });
    match field {
      EditField::Name => {
        if let Some(input) = &mut self.name_input {
          input.begin_edit();
        }
      }
      EditField::Path => {
        if let Some(input) = &mut self.path_input {
          input.begin_edit();
        }
      }
    }
    self.editing = Some(field);
    ctx.set_text_input_focus(true);
    ctx.request_render();
  }

  fn commit_editor(&mut self, ctx: &mut HostContext<'_>) {
    let Some(field) = self.editing.take() else {
      return;
    };
    match field {
      EditField::Name => {
        if let Some(input) = &mut self.name_input {
          input.commit_edit();
          self.name_draft = input.text().to_owned();
          input.set_focused(false);
        }
      }
      EditField::Path => {
        if let Some(input) = &mut self.path_input {
          input.commit_edit();
          self.path_draft = input.text().to_owned();
          input.set_focused(false);
        }
      }
    }
    self.update_validation();
    self.refresh_controls(ctx.env());
    ctx.set_text_input_focus(false);
    ctx.request_render();
  }

  fn cancel_editor(&mut self) -> bool {
    let Some(field) = self.editing.take() else {
      return false;
    };
    match field {
      EditField::Name => {
        if let Some(input) = &mut self.name_input {
          input.cancel_edit();
          self.name_draft = input.text().to_owned();
          input.set_focused(false);
        }
      }
      EditField::Path => {
        if let Some(input) = &mut self.path_input {
          input.cancel_edit();
          self.path_draft = input.text().to_owned();
          input.set_focused(false);
        }
      }
    }
    self.update_validation();
    true
  }

  fn handle_input_actions(
    &mut self,
    ctx: &mut HostContext<'_>,
    field: EditField,
    actions: Vec<TextInputAction>,
  ) {
    for action in actions {
      match action {
        TextInputAction::Changed(text) => {
          self.set_draft(field, text);
          self.update_validation();
          self.refresh_controls(ctx.env());
          ctx.request_render();
        }
        TextInputAction::Submitted(text) => {
          self.set_draft(field, text);
          self.commit_editor(ctx);
        }
        TextInputAction::Cancelled(text) => {
          self.set_draft(field, text);
          if self.editing == Some(field) {
            self.editing = None;
          }
          match field {
            EditField::Name => {
              if let Some(input) = &mut self.name_input {
                input.set_focused(false);
              }
            }
            EditField::Path => {
              if let Some(input) = &mut self.path_input {
                input.set_focused(false);
              }
            }
          }
          self.update_validation();
          self.refresh_controls(ctx.env());
          ctx.set_text_input_focus(false);
          ctx.request_render();
        }
        TextInputAction::Copy(text) | TextInputAction::Cut(text) => {
          ctx.emit_command(HostCommand::CopyToClipboard {
            text,
            feedback: None,
          });
        }
        TextInputAction::RequestPaste => {
          ctx.emit_command(HostCommand::RequestClipboardPaste);
        }
        TextInputAction::Focused => {
          if self.editing != Some(field) {
            self.commit_editor(ctx);
            self.editing = Some(field);
            self.set_focus(match field {
              EditField::Name => FocusTarget::Name,
              EditField::Path => FocusTarget::Path,
            });
            ctx.set_text_input_focus(true);
          }
        }
        TextInputAction::Blurred => {
          if self.editing == Some(field) {
            self.editing = None;
            ctx.set_text_input_focus(false);
          }
        }
      }
    }
  }

  fn set_draft(&mut self, field: EditField, text: String) {
    match field {
      EditField::Name => self.name_draft = text,
      EditField::Path => self.path_draft = text,
    }
  }

  fn submit(&self, ctx: &mut HostContext<'_>) {
    let Some((name, output_dir, format)) = self.export_arguments() else {
      return;
    };
    // TODO(biz-export-submit): Submit the archive job and relay actual progress.
    ctx.emit_command(HostCommand::SubmitExport {
      scope: self.scope,
      name,
      output_dir,
      format,
    });
  }

  fn activate_focus(&mut self, ctx: &mut HostContext<'_>) {
    match self.focus {
      FocusTarget::Name => self.begin_edit(ctx, EditField::Name),
      FocusTarget::Path => self.begin_edit(ctx, EditField::Path),
      FocusTarget::Format => {
        self.cycle_format(true);
        self.refresh_controls(ctx.env());
        ctx.request_render();
      }
      FocusTarget::Cancel => ctx.emit_command(HostCommand::PopRoute),
      FocusTarget::Submit => self.submit(ctx),
    }
  }

  fn cancel(&mut self, ctx: &mut HostContext<'_>) {
    if self.cancel_editor() {
      self.refresh_controls(ctx.env());
      ctx.set_text_input_focus(false);
      ctx.request_render();
    } else {
      ctx.emit_command(HostCommand::PopRoute);
    }
  }

  fn handle_format_events(
    &mut self,
    ctx: &mut HostContext<'_>,
    events: &[EventEnvelope<HitAreaEvent>],
  ) {
    for event in self.format_menu.handle_hit_events(events) {
      match event {
        MenuListEvent::Hovered(_) => ctx.request_render(),
        MenuListEvent::StepPrev(_) => {
          self.cycle_format(false);
          self.refresh_controls(ctx.env());
          ctx.request_render();
        }
        MenuListEvent::StepNext(_) | MenuListEvent::Activated(_) => {
          self.cycle_format(true);
          self.refresh_controls(ctx.env());
          ctx.request_render();
        }
      }
    }
  }

  fn label_draw(
    render: &mut UiRenderContext<'_>,
    layer: crate::host_engine::services::LayerId,
    rect: Rect,
    label: String,
    status: String,
    valid: bool,
  ) {
    if rect.width == 0 || rect.height == 0 {
      return;
    }
    let mut label_draw = DrawTextParams::new(rect.x, rect.y, label);
    label_draw.max_width = Some(rect.width);
    label_draw.max_height = Some(1);
    label_draw.text_direction = render.text_direction;
    label_draw.text_mode = TextMode::Auto;
    label_draw.wrap_mode = TextWrapMode::Auto;
    render.render.draw_text(render.layers, layer, &label_draw);

    if !status.is_empty() {
      let mut status_draw = DrawTextParams::new(rect.x, rect.y, status.clone());
      status_draw.max_width = Some(rect.width);
      status_draw.max_height = Some(1);
      status_draw.text_direction = render.text_direction;
      status_draw.text_mode = TextMode::Auto;
      status_draw.wrap_mode = TextWrapMode::Auto;
      let status_width = measure_draw_text_size(&status_draw).width.min(rect.width);
      status_draw.x = match render.text_direction {
        crate::host_engine::services::TextDirection::Ltr => rect
          .x
          .saturating_add(rect.width.saturating_sub(status_width)),
        crate::host_engine::services::TextDirection::Rtl => rect.x,
      };
      status_draw.fg = Some(TextColor::Terminal(if valid {
        TerminalColor::BrightGreen
      } else {
        TerminalColor::BrightRed
      }));
      render.render.draw_text(render.layers, layer, &status_draw);
    }
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for ExportSettingsUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    self
      .host
      .hit_areas_mut()
      .set_blocker_group(Some(ctx.layer_group()));
    let actions = Self::action_map();
    register_action_map(ctx, &actions);
    self.root_dir = ctx.env().storage.root_dir().to_path_buf();
    self.update_validation();
    self.replace_inputs(ctx.env());
    self.refresh_controls(ctx.env());
    ctx.set_text_input_focus(false);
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
          ACTION_UP => self.move_focus(false),
          ACTION_DOWN => self.move_focus(true),
          ACTION_PREVIOUS if self.focus == FocusTarget::Format => {
            self.cycle_format(false);
            self.refresh_controls(ctx.env());
            ctx.request_render();
          }
          ACTION_NEXT if self.focus == FocusTarget::Format => {
            self.cycle_format(true);
            self.refresh_controls(ctx.env());
            ctx.request_render();
          }
          ACTION_PREVIOUS => self.move_focus(false),
          ACTION_NEXT => self.move_focus(true),
          ACTION_CONFIRM => self.activate_focus(ctx),
          ACTION_CANCEL => self.cancel(ctx),
          ACTION_SUBMIT => self.submit(ctx),
          _ => {}
        }
      }
      UnitEvent::Text(text_event) => {
        let Some(field) = self.editing else {
          return;
        };
        let outcome = match field {
          EditField::Name => self
            .name_input
            .as_mut()
            .map(|input| input.handle_text_event(text_event)),
          EditField::Path => self
            .path_input
            .as_mut()
            .map(|input| input.handle_text_event(text_event)),
        };
        if let Some(outcome) = outcome {
          self.handle_input_actions(ctx, field, outcome.actions);
          if outcome.redraw {
            ctx.request_render();
          }
        }
      }
      UnitEvent::Pointer(pointer) => {
        let envelope = EventEnvelope::new(event.sequence, event.frame, pointer.event);
        let hits = self.host.handle_pointer(&envelope);
        let name_outcome = self
          .name_input
          .as_mut()
          .map(|input| input.handle_hit_events(&hits));
        let path_outcome = self
          .path_input
          .as_mut()
          .map(|input| input.handle_hit_events(&hits));
        if pointer.event.kind == MouseEventKind::Press
          && pointer.event.button == Some(MouseButton::Left)
          && self.editing.is_some()
          && !name_outcome.as_ref().is_some_and(|outcome| outcome.handled)
          && !path_outcome.as_ref().is_some_and(|outcome| outcome.handled)
        {
          self.commit_editor(ctx);
        }
        if let Some(outcome) = name_outcome {
          self.handle_input_actions(ctx, EditField::Name, outcome.actions);
          if outcome.redraw {
            ctx.request_render();
          }
        }
        if let Some(outcome) = path_outcome {
          self.handle_input_actions(ctx, EditField::Path, outcome.actions);
          if outcome.redraw {
            ctx.request_render();
          }
        }
        self.handle_format_events(ctx, &hits);
        for result in self.buttons.handle_hit_events(&hits) {
          match result {
            ButtonRowEvent::Hovered(_) => ctx.request_render(),
            ButtonRowEvent::Activated(CANCEL_BUTTON) => ctx.emit_command(HostCommand::PopRoute),
            ButtonRowEvent::Activated(SUBMIT_BUTTON) => self.submit(ctx),
            ButtonRowEvent::Activated(_) => {}
          }
        }
        if !self.page.handle_hit_events(&hits).is_empty() {
          ctx.emit_command(HostCommand::PopRoute);
        }
      }
      UnitEvent::Custom(HostEvent::ClipboardPasted(text)) => {
        let Some(field) = self.editing else {
          return;
        };
        let outcome = match field {
          EditField::Name => self.name_input.as_mut().map(|input| input.paste(text)),
          EditField::Path => self.path_input.as_mut().map(|input| input.paste(text)),
        };
        if let Some(outcome) = outcome {
          self.handle_input_actions(ctx, field, outcome.actions);
          if outcome.redraw {
            ctx.request_render();
          }
        }
      }
      UnitEvent::OcclusionChanged { current, .. } if current.input_blocked => {
        self.host.cancel_interactions(event.sequence, event.frame);
        self.commit_editor(ctx);
        ctx.set_text_input_focus(false);
      }
      UnitEvent::FocusChanged { focused: false }
      | UnitEvent::RouteActiveChanged { active: false }
      | UnitEvent::Window(WindowEvent::FocusChanged { focused: false }) => {
        self.host.cancel_interactions(event.sequence, event.frame);
        self.commit_editor(ctx);
        ctx.set_text_input_focus(false);
      }
      UnitEvent::Custom(HostEvent::DomainChanged(mask)) if mask.contains(DomainMask::I18N) => {
        self.commit_editor(ctx);
        self.replace_inputs(ctx.env());
        self.refresh_controls(ctx.env());
        ctx.set_text_input_focus(false);
        ctx.request_render();
      }
      UnitEvent::RouteActiveChanged { active: true } | UnitEvent::ViewportChanged { .. } => {
        self.refresh_controls(ctx.env());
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
    let title = join_rich_fragments(
      [
        t(env, "export_settings", "export_settings.title"),
        t(env, "export_settings", self.scope_key()),
      ]
      .iter()
      .map(String::as_str),
      " - ",
    );
    let hints = if self.editing.is_some() {
      vec![
        t(env, "export_settings", "export_settings.action.input.back"),
        t(
          env,
          "export_settings",
          "export_settings.action.input.confirm",
        ),
      ]
    } else {
      vec![
        t(env, "export_settings", "export_settings.action.select"),
        t(
          env,
          "export_settings",
          if self.focus == FocusTarget::Format {
            "export_settings.action.type.select"
          } else {
            "export_settings.action.confirm"
          },
        ),
        t(env, "export_settings", "export_settings.action.back"),
        t(
          env,
          "export_settings",
          "export_settings.action.confirm_export",
        ),
      ]
    };
    let name_label = t(env, "export_settings", "export_settings.set.name");
    let path_label = t(env, "export_settings", "export_settings.set.path");
    let name_status = t(
      env,
      "export_settings",
      if self.name_valid {
        "export_settings.set.name.right"
      } else {
        "export_settings.set.name.error"
      },
    );
    let path_status = t(
      env,
      "export_settings",
      if self.path_valid {
        "export_settings.set.path.right"
      } else {
        "export_settings.set.path.error"
      },
    );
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
    let mut cursor = None;
    if body.width > 0 && body.height > 0 {
      let last_y = body.y.saturating_add(body.height.saturating_sub(1));
      let row_y = |offset: u16| body.y.saturating_add(offset).min(last_y);
      let name_label_rect = Rect {
        y: row_y(0),
        height: 1,
        ..body
      };
      let name_input_rect = Rect {
        y: row_y(1),
        height: 1,
        ..body
      };
      let path_label_rect = Rect {
        y: row_y(2),
        height: 1,
        ..body
      };
      let path_input_rect = Rect {
        y: row_y(3),
        height: 1,
        ..body
      };
      let format_y = row_y(4);
      Self::label_draw(
        &mut render,
        layer,
        name_label_rect,
        name_label,
        name_status,
        self.name_valid,
      );
      Self::label_draw(
        &mut render,
        layer,
        path_label_rect,
        path_label,
        path_status,
        self.path_valid,
      );
      if let Some(input) = &mut self.name_input {
        cursor = input.render(&mut self.host, &mut render, layer, name_input_rect);
      }
      if let Some(input) = &mut self.path_input {
        cursor = input
          .render(&mut self.host, &mut render, layer, path_input_rect)
          .or(cursor);
      }
      self
        .format_menu
        .render(&mut self.host, &mut render, layer, body.x, format_y);
      self.buttons.render(
        &mut self.host,
        &mut render,
        layer,
        Rect {
          y: last_y,
          height: 1,
          ..body
        },
        2,
      );
    }
    self
      .host
      .end_render(EventSeq(next_event_seq()), render.frame_number);
    cursor.map(|(x, y)| CursorAnchor::Local { x, y })
  }

  fn exit(&mut self, ctx: &mut HostContext<'_>) {
    self.buttons.dispose(&mut self.host);
    self.format_menu.dispose(&mut self.host);
    if let Some(mut input) = self.name_input.take() {
      input.dispose(&mut self.host);
    }
    if let Some(mut input) = self.path_input.take() {
      input.dispose(&mut self.host);
    }
    self.page.dispose(&mut self.host);
    ctx.set_text_input_focus(false);
    debug_assert!(self.host.hit_areas().is_empty());
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn rejects_relative_paths_and_invalid_file_names() {
    let root = std::env::temp_dir();
    assert!(!ExportSettingsUnit::valid_path("data", &root));
    assert!(!ExportSettingsUnit::valid_name("bad/name"));
    assert!(!ExportSettingsUnit::valid_name("CON"));
    assert!(ExportSettingsUnit::valid_name(""));
    assert!(ExportSettingsUnit::valid_path("", &root));
  }

  #[test]
  fn ctrl_s_binding_submits_valid_export_arguments() {
    let save = ExportSettingsUnit::action_map()
      .into_iter()
      .find(|entry| entry.action == ACTION_SUBMIT)
      .unwrap();
    assert_eq!(save.keys, vec![vec!["ctrl".to_string(), "s".to_string()]]);

    let mut unit = ExportSettingsUnit::new(ExportScope::Cache);
    unit.root_dir = std::env::temp_dir();
    unit.name_draft = "cache-backup".into();
    unit.update_validation();
    assert_eq!(
      unit.export_arguments(),
      Some((
        "cache-backup".into(),
        unit.root_dir.to_string_lossy().into_owned(),
        ExportFormat::Zip,
      ))
    );
    unit.name_draft = "bad/name".into();
    unit.update_validation();
    assert!(unit.export_arguments().is_none());
  }

  #[test]
  fn escape_restores_the_active_field_snapshot() {
    let mut unit = ExportSettingsUnit::new(ExportScope::Data);
    let input = TextInput::new(
      &mut unit.host,
      TextInputOptions {
        initial_text: "saved name".into(),
        ..Default::default()
      },
      TextInputStyle::default(),
    );
    unit.name_draft = "saved name".into();
    unit.name_input = Some(input);
    let input = unit.name_input.as_mut().unwrap();
    input.begin_edit();
    input.paste("draft");
    unit.name_draft = input.text().to_owned();
    unit.editing = Some(EditField::Name);

    assert!(unit.cancel_editor());
    assert_eq!(unit.name_draft, "saved name");
    assert!(!unit.name_input.as_ref().unwrap().is_focused());
    assert!(!unit.cancel_editor());
  }

  #[test]
  fn format_cycles_in_both_directions() {
    let mut unit = ExportSettingsUnit::new(ExportScope::Profile);
    unit.cycle_format(false);
    assert_eq!(unit.format, ExportFormat::TarGz);
    unit.cycle_format(true);
    assert_eq!(unit.format, ExportFormat::Zip);
  }
}
