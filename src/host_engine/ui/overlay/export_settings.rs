//! Export settings overlay state, owned interactions, and clipped terminal presentation.

use std::path::Path;

use crate::host_engine::services::text_layout::TextWrapMode;
use crate::host_engine::services::{
  ActionMapEntry, BorderStyle, DrawTextParams, HitAreaEvent, HitAreaId, HitAreaOptions,
  HitAreaService, I18nService, KeyState, LayerId, LayerService, LayoutService, MouseButton, Rect,
  RenderService, RichTextParams, RuntimeObjectPool, RuntimeObjectPoolOwner, TextInputCursorShape,
  TextInputEvent, TextInputId, TextInputMode, TextInputOptions, TextInputRenderParams, UiEvent,
  UiObjectPool, UiObjectPoolOwner,
};

const NS: &str = "export_settings";

const HINT_GRAY: &str = "rgb(85,87,83)";

/// The archive format used for a directory export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
  /// The zip setting for export format.
  Zip,
  /// The tar setting for export format.
  Tar,
  /// The tar gz setting for export format.
  TarGz,
}

impl ExportFormat {
  fn i18n_key(self) -> &'static str {
    match self {
      Self::Zip => "export_settings.set.type.zip",
      Self::Tar => "export_settings.set.type.tar",
      Self::TarGz => "export_settings.set.type.tar.gz",
    }
  }

  fn next(self) -> Self {
    match self {
      Self::Zip => Self::Tar,
      Self::Tar => Self::TarGz,
      Self::TarGz => Self::Zip,
    }
  }
}

/// The selected content category in the archive export settings view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportType {
  /// The cache setting for export type.
  Cache,
  /// The log setting for export type.
  Log,
  /// The mod setting for export type.
  Mod,
  /// The profile setting for export type.
  Profile,
  /// The data setting for export type.
  Data,
}

impl ExportType {
  fn dynamic_type_str(self) -> &'static str {
    match self {
      Self::Cache => "cache",
      Self::Log => "log",
      Self::Mod => "mod",
      Self::Profile => "profile",
      Self::Data => "data",
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExportSettingsFocus {
  Name,
  Path,
  Type,
}

impl ExportSettingsFocus {
  fn next(self) -> Self {
    match self {
      Self::Name => Self::Path,
      Self::Path => Self::Type,
      Self::Type => Self::Name,
    }
  }

  fn prev(self) -> Self {
    match self {
      Self::Name => Self::Type,
      Self::Path => Self::Name,
      Self::Type => Self::Path,
    }
  }
}

/// The state and owned widgets of the export settings view.
pub struct ExportSettingsUi {
  objects: UiObjectPool,
  #[allow(dead_code)]
  runtime_objects: RuntimeObjectPool,
  focus: ExportSettingsFocus,
  name_input_id: TextInputId,
  path_input_id: TextInputId,
  back_area: HitAreaId,
  name_area: HitAreaId,
  path_area: HitAreaId,
  type_area: HitAreaId,
  format: ExportFormat,
  export_type: Option<ExportType>,

  input_active: bool,

  name_text: String,
  path_text: String,
  saved_name_text: String,
  saved_path_text: String,

  root_dir: std::path::PathBuf,

  name_valid: bool,
  path_valid: bool,
}

impl ExportSettingsUi {
  /// Create the export settings view and allocate its owned UI objects.
  pub fn init(
    hit_area: &HitAreaService,
    text_input: &crate::host_engine::services::TextInputService,
  ) -> Self {
    let mut objects = UiObjectPool::new();
    let name_input_id = text_input.create(
      &mut objects,
      TextInputOptions {
        event_passthrough: false,
        initial_text: String::new(),
        max_chars: Some(128),
        mode: TextInputMode::SingleLine,
        mouse: true,
      },
    );
    let path_input_id = text_input.create(
      &mut objects,
      TextInputOptions {
        event_passthrough: false,
        initial_text: String::new(),
        max_chars: None,
        mode: TextInputMode::SingleLine,
        mouse: true,
      },
    );
    Self {
      back_area: hit_area.create(&mut objects, HitAreaOptions::default()),
      name_area: hit_area.create(&mut objects, HitAreaOptions::default()),
      path_area: hit_area.create(&mut objects, HitAreaOptions::default()),
      type_area: hit_area.create(&mut objects, HitAreaOptions::default()),
      objects,
      runtime_objects: RuntimeObjectPool::new(),
      focus: ExportSettingsFocus::Name,
      name_input_id,
      path_input_id,
      format: ExportFormat::Zip,
      export_type: None,
      input_active: false,
      name_text: String::new(),
      path_text: String::new(),
      saved_name_text: String::new(),
      saved_path_text: String::new(),
      root_dir: std::path::PathBuf::new(),
      name_valid: false,
      path_valid: false,
    }
  }

  /// Return the shortcuts currently enabled by the export settings view.
  pub fn action_map() -> Vec<ActionMapEntry> {
    vec![
      ActionMapEntry {
        action: "export_settings.focus_up".to_string(),
        description: "Focus previous setting".to_string(),
        keys: vec![vec!["up".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "export_settings.focus_down".to_string(),
        description: "Focus next setting".to_string(),
        keys: vec![vec!["down".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "export_settings.focus_name".to_string(),
        description: "Focus name input".to_string(),
        keys: vec![vec!["1".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "export_settings.focus_path".to_string(),
        description: "Focus path input".to_string(),
        keys: vec![vec!["2".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "export_settings.focus_type".to_string(),
        description: "Focus format selector".to_string(),
        keys: vec![vec!["3".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "export_settings.confirm".to_string(),
        description: "Confirm / enter input / submit".to_string(),
        keys: vec![vec!["enter".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "export_settings.back".to_string(),
        description: "Back / exit input".to_string(),
        keys: vec![vec!["esc".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "export_settings.confirm_export".to_string(),
        description: "Confirm export".to_string(),
        keys: vec![vec!["ctrl".to_string(), "s".to_string()]],
        priority: 0,
      },
    ]
  }

  /// Open a fresh export settings form with an empty name and destination override.
  ///
  /// # Arguments
  ///
  /// * `export_type` - The data selected for export.
  /// * `root_dir` - The deployment root used to resolve the default destination.
  /// * `text_input` - The service owning the form's editable fields.
  pub fn start(
    &mut self,
    export_type: ExportType,
    root_dir: std::path::PathBuf,
    text_input: &crate::host_engine::services::TextInputService,
  ) {
    self.export_type = Some(export_type);
    self.focus = ExportSettingsFocus::Name;
    self.format = ExportFormat::Zip;
    self.input_active = false;
    self.root_dir = root_dir;
    let _ = text_input.set_text(&mut self.objects, self.name_input_id, "");
    let _ = text_input.set_text(&mut self.objects, self.path_input_id, "");
    self.name_text.clear();
    self.path_text.clear();
    self.saved_name_text.clear();
    self.saved_path_text.clear();
    self.refresh_validation();
  }

  /// Interpret a export settings UI event and return the requested application command.
  pub fn handle_event(&mut self, event: &UiEvent) -> Option<ExportSettingsCommand> {
    let name_id = self.name_input_id;
    let path_id = self.path_input_id;

    match event {
      UiEvent::TextInput(TextInputEvent::Pressed { id, .. }) if *id == name_id => {
        self.focus = ExportSettingsFocus::Name;
        Some(ExportSettingsCommand::FocusInput)
      }
      UiEvent::TextInput(TextInputEvent::Pressed { id, .. }) if *id == path_id => {
        self.focus = ExportSettingsFocus::Path;
        Some(ExportSettingsCommand::FocusInput)
      }
      UiEvent::TextInput(TextInputEvent::PressedOutside { id, .. })
        if *id == name_id || *id == path_id =>
      {
        Some(ExportSettingsCommand::BlurInput)
      }
      UiEvent::TextInput(TextInputEvent::Cancel { id, .. }) if *id == name_id || *id == path_id => {
        Some(ExportSettingsCommand::CancelInput)
      }
      UiEvent::TextInput(TextInputEvent::Submit { id, .. }) if *id == name_id || *id == path_id => {
        Some(ExportSettingsCommand::BlurInput)
      }
      UiEvent::TextInput(TextInputEvent::Changed { id, value }) if *id == name_id => {
        self.name_text = value.clone();
        self.refresh_validation();
        None
      }
      UiEvent::TextInput(TextInputEvent::Changed { id, value }) if *id == path_id => {
        self.path_text = value.clone();
        self.refresh_validation();
        None
      }

      UiEvent::HitArea(HitAreaEvent::HoverEnter { id, .. }) if !self.input_active => {
        if *id == self.name_area {
          self.focus = ExportSettingsFocus::Name;
        } else if *id == self.path_area {
          self.focus = ExportSettingsFocus::Path;
        } else if *id == self.type_area {
          self.focus = ExportSettingsFocus::Type;
        }
        None
      }
      UiEvent::HitArea(HitAreaEvent::Click {
        id,
        button: MouseButton::Left,
        ..
      }) if !self.input_active => {
        if *id == self.name_area || *id == self.path_area {
          self.focus = if *id == self.name_area {
            ExportSettingsFocus::Name
          } else {
            ExportSettingsFocus::Path
          };
          return Some(ExportSettingsCommand::FocusInput);
        } else if *id == self.type_area {
          self.focus = ExportSettingsFocus::Type;
          self.format = self.format.next();
        }
        None
      }
      UiEvent::HitArea(HitAreaEvent::Press {
        id,
        button: MouseButton::Right,
        ..
      }) if *id == self.back_area
        || *id == self.name_area
        || *id == self.path_area
        || *id == self.type_area =>
      {
        if self.input_active {
          Some(ExportSettingsCommand::CancelInput)
        } else {
          Some(ExportSettingsCommand::Cancel)
        }
      }

      UiEvent::Action(event) if event.state == KeyState::Pressed && !self.input_active => {
        match event.action.as_str() {
          "export_settings.focus_up" => {
            self.focus = self.focus.prev();
            None
          }
          "export_settings.focus_down" => {
            self.focus = self.focus.next();
            None
          }
          "export_settings.focus_name" => {
            self.focus = ExportSettingsFocus::Name;
            None
          }
          "export_settings.focus_path" => {
            self.focus = ExportSettingsFocus::Path;
            None
          }
          "export_settings.focus_type" => {
            self.focus = ExportSettingsFocus::Type;
            None
          }
          "export_settings.confirm" => {
            if self.focus == ExportSettingsFocus::Type {
              self.format = self.format.next();
              None
            } else {
              Some(ExportSettingsCommand::FocusInput)
            }
          }
          "export_settings.back" => Some(ExportSettingsCommand::Cancel),
          "export_settings.confirm_export" => {
            if self.name_valid && self.path_valid {
              Some(ExportSettingsCommand::ConfirmExport)
            } else {
              None
            }
          }
          _ => None,
        }
      }
      _ => None,
    }
  }

  /// Cache existing export fields and focus the field selected for editing.
  pub fn focus_input(&mut self, text_input: &mut crate::host_engine::services::TextInputService) {
    if self.focus == ExportSettingsFocus::Type {
      return;
    }
    // Snapshot the pre-edit editor values so cancel_input can restore them even after Changed
    // events update live preview state.
    let current_name = text_input
      .get_text(&self.objects, self.name_input_id)
      .unwrap_or("")
      .to_string();
    let current_path = text_input
      .get_text(&self.objects, self.path_input_id)
      .unwrap_or("")
      .to_string();
    self.name_text = current_name.clone();
    self.path_text = current_path.clone();
    self.saved_name_text = current_name;
    self.saved_path_text = current_path;
    self.refresh_validation();
    self.input_active = true;
    match self.focus {
      ExportSettingsFocus::Name => {
        let _ = text_input.focus(&mut self.objects, self.name_input_id);
      }
      ExportSettingsFocus::Path => {
        let _ = text_input.focus(&mut self.objects, self.path_input_id);
      }
      ExportSettingsFocus::Type => {}
    }
  }

  /// End export-field editing and release text-input focus.
  pub fn blur_input(&mut self, text_input: &mut crate::host_engine::services::TextInputService) {
    self.input_active = false;
    let _ = text_input.blur(&mut self.objects);
    self.refresh_validation();
  }

  /// Restore cached export fields and release text-input focus.
  pub fn cancel_input(&mut self, text_input: &mut crate::host_engine::services::TextInputService) {
    let restore_name = self.saved_name_text.clone();
    let restore_path = self.saved_path_text.clone();
    self.input_active = false;
    let _ = text_input.blur(&mut self.objects);
    let _ = text_input.set_text(&mut self.objects, self.name_input_id, &restore_name);
    let _ = text_input.set_text(&mut self.objects, self.path_input_id, &restore_path);
    self.name_text = restore_name;
    self.path_text = restore_path;
    self.refresh_validation();
  }

  fn refresh_validation(&mut self) {
    let name_candidate = if self.name_text().trim().is_empty() {
      self.resolved_name()
    } else {
      self.name_text().to_string()
    };
    let path_candidate = if self.path_text().trim().is_empty() {
      self.resolved_path()
    } else {
      self.path_text().to_string()
    };
    self.name_valid = Self::validate_name(&name_candidate);
    self.path_valid = Self::validate_path(&path_candidate);
  }

  /// Return the current name text.
  pub fn name_text(&self) -> &str {
    &self.name_text
  }

  /// Return the current path text.
  pub fn path_text(&self) -> &str {
    &self.path_text
  }

  /// Return the current resolved name.
  pub fn resolved_name(&self) -> String {
    let trimmed = self.name_text.trim();
    if trimmed.is_empty() {
      let _export_type = self.export_type.unwrap_or(ExportType::Data);
      let type_str = _export_type.dynamic_type_str();
      let now = chrono::Local::now();
      let time_str = now.format("%Y-%m-%d %H-%M-%S").to_string();
      format!("TUI GAME {}_{}", type_str, time_str)
    } else {
      trimmed.to_string()
    }
  }

  /// Return the current resolved path.
  pub fn resolved_path(&self) -> String {
    let trimmed = self.path_text.trim();
    if trimmed.is_empty() {
      self.root_dir.to_string_lossy().replace('\\', "/")
    } else {
      trimmed.replace('\\', "/")
    }
  }

  /// Return the current format.
  #[allow(dead_code)]
  pub fn format(&self) -> ExportFormat {
    self.format
  }

  /// Return the current export scope.
  pub fn export_scope(&self) -> Option<ExportType> {
    self.export_type
  }

  fn validate_name(name: &str) -> bool {
    crate::host_engine::services::ExportService::valid_file_stem(name)
  }

  fn validate_path(path_str: &str) -> bool {
    let trimmed = path_str.trim();
    if trimmed.is_empty() {
      return false;
    }
    let normalized = trimmed.replace('\\', "/");
    let path = Path::new(&normalized);
    path.exists() && path.is_dir()
  }

  /// Draw the export settings view and register interaction regions in its assigned surfaces.
  ///
  /// # Arguments
  ///
  /// * `render` - The drawing service used to render terminal cells.
  /// * `canvas` - The clipped canvas used for drawing.
  /// * `layer` - The destination overlay layer slice.
  /// * `layout` - The service resolving terminal sizes and positions.
  /// * `i18n` - The service resolving localized text.
  /// * `hit_area` - The hit area.
  /// * `text_input` - The text input.
  #[allow(clippy::too_many_arguments)]
  pub fn render(
    &mut self,
    render: &mut RenderService,
    canvas: &mut LayerService,
    layer: LayerId,
    layout: &LayoutService,
    i18n: &I18nService,
    hit_area: &HitAreaService,
    text_input: &crate::host_engine::services::TextInputService,
  ) -> Option<(u16, u16)> {
    self.export_type?;

    let size = layout.physical_size();
    let params = Self::key_params();

    let title = i18n.get_runtime_text(NS, "export_settings.title");
    let title_w = crate::host_engine::services::measure_text_width(&title, None).min(size.width);
    if size.width > 0 && size.height > 1 {
      render.draw_text(
        canvas,
        layer,
        &DrawTextParams {
          x: layout.resolve_host_x(LayoutService::ALIGN_CENTER, title_w, 0),
          y: 1,
          text: format!("f%<fg:bright_magenta><b>{}</b></fg>", title),
          max_width: Some(size.width),
          max_height: Some(1),
          ..Default::default()
        },
      );
    }

    let name_label = i18n.get_runtime_text(NS, "export_settings.set.name");
    let path_label = i18n.get_runtime_text(NS, "export_settings.set.path");
    let type_label = i18n.get_runtime_text(NS, "export_settings.set.type");
    let format_label = i18n.get_runtime_text(NS, self.format.i18n_key());

    let name_hint_raw = i18n.get_runtime_text(NS, "export_settings.set.name.tip");
    let path_hint_raw = i18n.get_runtime_text(NS, "export_settings.set.path.tip");

    self.refresh_validation();
    let valid_name = self.name_valid;
    let valid_path = self.path_valid;
    let name_valid_label = if valid_name {
      i18n.get_runtime_text(NS, "export_settings.set.name.right")
    } else {
      i18n.get_runtime_text(NS, "export_settings.set.name.error")
    };
    let path_valid_label = if valid_path {
      i18n.get_runtime_text(NS, "export_settings.set.path.right")
    } else {
      i18n.get_runtime_text(NS, "export_settings.set.path.error")
    };
    let name_valid_color = if valid_name {
      "bright_green"
    } else {
      "bright_red"
    };
    let path_valid_color = if valid_path {
      "bright_green"
    } else {
      "bright_red"
    };

    let ind_on = "<fg:bright_cyan>❯</fg>";
    let ind_off = " ";
    let name_ind = if self.focus == ExportSettingsFocus::Name {
      ind_on
    } else {
      ind_off
    };
    let path_ind = if self.focus == ExportSettingsFocus::Path {
      ind_on
    } else {
      ind_off
    };
    let type_ind = if self.focus == ExportSettingsFocus::Type {
      ind_on
    } else {
      ind_off
    };

    let name_border_fg: Option<crate::host_engine::services::TextColor> =
      if self.focus == ExportSettingsFocus::Name && self.input_active {
        Some(crate::host_engine::services::TextColor::Terminal(
          crate::host_engine::services::TerminalColor::BrightCyan,
        ))
      } else {
        None
      };
    let path_border_fg: Option<crate::host_engine::services::TextColor> =
      if self.focus == ExportSettingsFocus::Path && self.input_active {
        Some(crate::host_engine::services::TextColor::Terminal(
          crate::host_engine::services::TerminalColor::BrightCyan,
        ))
      } else {
        None
      };

    let name_placeholder = i18n.get_runtime_text(NS, "export_settings.set.name.default");
    let path_placeholder = i18n.get_runtime_text(NS, "export_settings.set.path.default");

    let name_label_w = crate::host_engine::services::measure_text_width(&name_label, None);
    let name_valid_w =
      crate::host_engine::services::measure_text_width(&name_valid_label, Some(&params));
    let name_line_w = name_label_w + 1 + name_valid_w;

    let path_label_w = crate::host_engine::services::measure_text_width(&path_label, None);
    let path_valid_w =
      crate::host_engine::services::measure_text_width(&path_valid_label, Some(&params));
    let path_line_w = path_label_w + 1 + path_valid_w;

    let name_hint_w =
      crate::host_engine::services::measure_text_width(&name_hint_raw, Some(&params));
    let path_hint_w =
      crate::host_engine::services::measure_text_width(&path_hint_raw, Some(&params));

    let type_line_plain = format!("❯ {} [{}]", type_label, format_label);
    let type_line_w =
      crate::host_engine::services::measure_text_width(&type_line_plain, Some(&params));

    let margin = if size.width >= 64 {
      32
    } else {
      (size.width / 8) * 2
    };
    let max_avail = size.width.saturating_sub(margin).max(1);
    let border_w = 52u16
      .min(max_avail.saturating_sub(2))
      .min(size.width.saturating_sub(2));
    let inner_w = border_w.saturating_sub(2);
    const BORDER_H: u16 = 3;
    let indented_border_w = 2u16.saturating_add(border_w);

    let name_section_w = [name_line_w, indented_border_w, 2 + name_hint_w]
      .into_iter()
      .max()
      .unwrap_or(1);
    let path_section_w = [path_line_w, indented_border_w, 2 + path_hint_w]
      .into_iter()
      .max()
      .unwrap_or(1);
    let type_section_w = type_line_w + 2;
    let block_w = [name_section_w, path_section_w, type_section_w]
      .into_iter()
      .max()
      .unwrap_or(1)
      .min(max_avail)
      .max(1);
    let content_x = size.width.saturating_sub(block_w) / 2;
    let border_x = content_x
      .saturating_add(2)
      .min(size.width.saturating_sub(border_w));

    const SECTION_H: u16 = 5;
    let total_rows = SECTION_H + 1 + SECTION_H + 1 + 1u16;
    let start_y = (size.height.saturating_sub(1 + 1).saturating_sub(total_rows) / 2).max(3u16);
    let name_y = start_y;
    let path_y = name_y + SECTION_H + 1;
    let type_y = path_y + SECTION_H + 1;

    let name_input_rect = Rect {
      x: border_x + 1,
      y: name_y + 2,
      width: inner_w,
      height: 1,
    };
    let path_input_rect = Rect {
      x: border_x + 1,
      y: path_y + 2,
      width: inner_w,
      height: 1,
    };

    let name_focused = text_input.is_focused(&self.objects, self.name_input_id);
    let path_focused = text_input.is_focused(&self.objects, self.path_input_id);

    render.draw_text(
      canvas,
      layer,
      &DrawTextParams {
        x: content_x,
        y: name_y,
        text: format!(
          "f%{} <fg:{}>{}</fg>",
          name_label, name_valid_color, name_valid_label
        ),
        params: Some(params.clone()),
        max_width: Some(block_w),
        ..Default::default()
      },
    );

    render.draw_border_rect(
      canvas,
      layer,
      i32::from(border_x),
      i32::from(name_y + 1),
      border_w,
      BORDER_H,
      &BorderStyle::Line,
      name_border_fg,
      None,
      None,
      None,
    );

    render.draw_text(
      canvas,
      layer,
      &DrawTextParams {
        x: content_x,
        y: name_y + 2,
        text: format!("f%{}", name_ind),
        ..Default::default()
      },
    );

    let name_cursor = text_input.render(
      &mut self.objects,
      self.name_input_id,
      layer,
      &TextInputRenderParams {
        rect: name_input_rect,
        placeholder: name_placeholder,
        cursor_shape: if name_focused {
          None
        } else {
          Some(TextInputCursorShape::None)
        },
        ..Default::default()
      },
      canvas,
    );

    render.draw_text(
      canvas,
      layer,
      &DrawTextParams {
        x: content_x + 2,
        y: name_y + 4,
        text: format!("f%<fg:{}>{}</fg>", HINT_GRAY, name_hint_raw),
        params: Some(params.clone()),
        wrap_mode: TextWrapMode::Auto,
        max_width: Some(block_w.saturating_sub(2)),
        ..Default::default()
      },
    );

    render.draw_text(
      canvas,
      layer,
      &DrawTextParams {
        x: content_x,
        y: path_y,
        text: format!(
          "f%{} <fg:{}>{}</fg>",
          path_label, path_valid_color, path_valid_label
        ),
        params: Some(params.clone()),
        max_width: Some(block_w),
        ..Default::default()
      },
    );

    render.draw_border_rect(
      canvas,
      layer,
      i32::from(border_x),
      i32::from(path_y + 1),
      border_w,
      BORDER_H,
      &BorderStyle::Line,
      path_border_fg,
      None,
      None,
      None,
    );

    render.draw_text(
      canvas,
      layer,
      &DrawTextParams {
        x: content_x,
        y: path_y + 2,
        text: format!("f%{}", path_ind),
        ..Default::default()
      },
    );

    let path_cursor = text_input.render(
      &mut self.objects,
      self.path_input_id,
      layer,
      &TextInputRenderParams {
        rect: path_input_rect,
        placeholder: path_placeholder,
        cursor_shape: if path_focused {
          None
        } else {
          Some(TextInputCursorShape::None)
        },
        ..Default::default()
      },
      canvas,
    );

    render.draw_text(
      canvas,
      layer,
      &DrawTextParams {
        x: content_x + 2,
        y: path_y + 4,
        text: format!("f%<fg:{}>{}</fg>", HINT_GRAY, path_hint_raw),
        params: Some(params.clone()),
        wrap_mode: TextWrapMode::Auto,
        max_width: Some(block_w.saturating_sub(2)),
        ..Default::default()
      },
    );

    let type_color = if self.focus == ExportSettingsFocus::Type {
      "bright_cyan"
    } else {
      "white"
    };
    render.draw_text(
      canvas,
      layer,
      &DrawTextParams {
        x: content_x,
        y: type_y,
        text: format!(
          "f%{} {} <fg:{}>[{}]</fg>",
          type_ind, type_label, type_color, format_label
        ),
        params: Some(params.clone()),
        max_width: Some(block_w),
        ..Default::default()
      },
    );

    if !self.input_active {
      hit_area.render(
        &mut self.objects,
        self.back_area,
        layer,
        Rect {
          x: 0,
          y: 0,
          width: size.width,
          height: size.height,
        },
        canvas,
      );
      hit_area.render(
        &mut self.objects,
        self.name_area,
        layer,
        Rect {
          x: content_x,
          y: name_y,
          width: name_section_w.min(block_w),
          height: SECTION_H,
        },
        canvas,
      );
      hit_area.render(
        &mut self.objects,
        self.path_area,
        layer,
        Rect {
          x: content_x,
          y: path_y,
          width: path_section_w.min(block_w),
          height: SECTION_H,
        },
        canvas,
      );
      hit_area.render(
        &mut self.objects,
        self.type_area,
        layer,
        Rect {
          x: content_x,
          y: type_y,
          width: type_section_w.min(block_w),
          height: 1,
        },
        canvas,
      );
    }

    let hint = self.bottom_hint(i18n);
    let hint_w =
      crate::host_engine::services::measure_text_width(&hint, Some(&params)).min(size.width);
    let hint_x = size.width.saturating_sub(hint_w) / 2;
    let hint_y = size.height.saturating_sub(1);
    if size.width > 0 && size.height > 0 {
      render.draw_text(
        canvas,
        layer,
        &DrawTextParams {
          x: hint_x,
          y: hint_y,
          text: hint,
          params: Some(params),
          max_width: Some(size.width),
          max_height: Some(1),
          ..Default::default()
        },
      );
    }
    name_cursor.or(path_cursor)
  }

  fn bottom_hint(&self, i18n: &I18nService) -> String {
    if self.input_active {
      format!(
        "f%<fg:{}>{}  {}</fg>",
        HINT_GRAY,
        i18n.get_runtime_text(NS, "export_settings.action.input.back"),
        i18n.get_runtime_text(NS, "export_settings.action.input.confirm"),
      )
    } else if self.focus == ExportSettingsFocus::Type {
      format!(
        "f%<fg:{}>{}  {}  {}  {}  {}</fg>",
        HINT_GRAY,
        i18n.get_runtime_text(NS, "export_settings.action.select"),
        i18n.get_runtime_text(NS, "export_settings.action.focus"),
        i18n.get_runtime_text(NS, "export_settings.action.type.select"),
        i18n.get_runtime_text(NS, "export_settings.action.back"),
        i18n.get_runtime_text(NS, "export_settings.action.confirm_export"),
      )
    } else {
      format!(
        "f%<fg:{}>{}  {}  {}  {}  {}</fg>",
        HINT_GRAY,
        i18n.get_runtime_text(NS, "export_settings.action.select"),
        i18n.get_runtime_text(NS, "export_settings.action.focus"),
        i18n.get_runtime_text(NS, "export_settings.action.confirm"),
        i18n.get_runtime_text(NS, "export_settings.action.back"),
        i18n.get_runtime_text(NS, "export_settings.action.confirm_export"),
      )
    }
  }

  fn key_params() -> RichTextParams {
    RichTextParams::from_action_map(&Self::action_map(), "export_settings.")
  }
}

impl UiObjectPoolOwner for ExportSettingsUi {
  fn objects(&self) -> &UiObjectPool {
    &self.objects
  }

  fn objects_mut(&mut self) -> &mut UiObjectPool {
    &mut self.objects
  }
}

impl RuntimeObjectPoolOwner for ExportSettingsUi {
  fn runtime_objects(&self) -> &RuntimeObjectPool {
    &self.runtime_objects
  }

  fn runtime_objects_mut(&mut self) -> &mut RuntimeObjectPool {
    &mut self.runtime_objects
  }
}

/// An application request produced by export settings interactions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportSettingsCommand {
  /// A request to cancel.
  Cancel,
  /// A request to focus input.
  FocusInput,
  /// A request to blur input.
  BlurInput,
  /// A request to cancel input.
  CancelInput,
  /// A request to confirm export.
  ConfirmExport,
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::host_engine::services::{InputActionEvent, InputEventType, TextInputService};

  fn press(action: &str) -> UiEvent {
    UiEvent::Action(InputActionEvent {
      event_type: InputEventType::Keyboard,
      action: action.to_string(),
      state: KeyState::Pressed,
    })
  }

  #[test]
  fn cancel_input_restores_pre_edit_text_and_validation_stays_live() {
    let dir = std::env::temp_dir().join(format!("tg-export-settings-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    let hit_area = HitAreaService::new();
    let mut text_input = TextInputService::new();
    let mut ui = ExportSettingsUi::init(&hit_area, &text_input);
    ui.start(ExportType::Cache, dir.clone(), &text_input);

    // Immediately after start() with an existing root_dir, confirm_export is valid even before render().
    assert_eq!(
      ui.handle_event(&press("export_settings.confirm_export")),
      Some(ExportSettingsCommand::ConfirmExport)
    );

    // Focus Name, type an invalid stem, then cancel_input: must restore "" and valid state.
    assert_eq!(
      ui.handle_event(&press("export_settings.confirm")),
      Some(ExportSettingsCommand::FocusInput)
    );
    ui.focus_input(&mut text_input);
    assert!(ui.input_active);
    let name_id = ui.name_input_id;
    let _ = text_input.set_text(ui.objects_mut(), name_id, "bad/name");
    assert_eq!(
      ui.handle_event(&UiEvent::TextInput(TextInputEvent::Changed {
        id: ui.name_input_id,
        value: "bad/name".to_string(),
      })),
      None
    );
    assert!(!ui.name_valid);
    assert_eq!(
      ui.handle_event(&UiEvent::TextInput(TextInputEvent::Cancel {
        id: ui.name_input_id,
        value: "bad/name".to_string(),
      })),
      Some(ExportSettingsCommand::CancelInput)
    );
    ui.cancel_input(&mut text_input);
    assert!(!ui.input_active);
    assert_eq!(ui.name_text(), "");
    assert_eq!(
      text_input.get_text(ui.objects(), ui.name_input_id),
      Some("")
    );
    assert!(ui.name_valid);

    // Submitting an invalid path turns confirm_export into a grey no-op.
    assert_eq!(ui.handle_event(&press("export_settings.focus_path")), None);
    ui.focus_input(&mut text_input);
    let bad_path = dir
      .join("definitely-missing-subdir")
      .to_string_lossy()
      .into_owned();
    let path_id = ui.path_input_id;
    let _ = text_input.set_text(ui.objects_mut(), path_id, &bad_path);
    assert_eq!(
      ui.handle_event(&UiEvent::TextInput(TextInputEvent::Changed {
        id: ui.path_input_id,
        value: bad_path,
      })),
      None
    );
    assert_eq!(
      ui.handle_event(&UiEvent::TextInput(TextInputEvent::Submit {
        id: ui.path_input_id,
        value: ui.path_text().to_string(),
      })),
      Some(ExportSettingsCommand::BlurInput)
    );
    ui.blur_input(&mut text_input);
    assert!(!ui.path_valid);
    assert_eq!(
      ui.handle_event(&press("export_settings.confirm_export")),
      None
    );

    // Focusing Type and calling focus_input must NOT trap input_active = true.
    assert_eq!(ui.handle_event(&press("export_settings.focus_type")), None);
    ui.focus_input(&mut text_input);
    assert!(!ui.input_active);
    assert_eq!(ui.handle_event(&press("export_settings.confirm")), None);
    assert_eq!(ui.format(), ExportFormat::Tar);
    assert_eq!(
      ui.handle_event(&press("export_settings.back")),
      Some(ExportSettingsCommand::Cancel)
    );

    std::fs::remove_dir_all(dir).unwrap();
  }

  #[test]
  fn narrow_render_and_pointer_events_stay_safe() {
    let dir = std::env::temp_dir().join(format!("tg-export-narrow-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    let hit_area = HitAreaService::new();
    let text_input = TextInputService::new();
    let mut ui = ExportSettingsUi::init(&hit_area, &text_input);
    ui.start(ExportType::Data, dir.clone(), &text_input);

    let mut render = RenderService::new();
    let mut canvas = LayerService::new();
    let mut layout = LayoutService::new();
    let i18n = I18nService::new();
    for (w, h) in [(80u16, 24u16), (36, 16), (14, 12), (6, 6)] {
      layout.resize_physical(w, h);
      canvas.begin_frame(&layout);
      ui.objects_mut().begin_render();
      let layer = ui.objects().prepare_canvas(&mut canvas, &layout);
      let _ = ui.render(
        &mut render,
        &mut canvas,
        layer,
        &layout,
        &i18n,
        &hit_area,
        &text_input,
      );
    }

    assert_eq!(
      ui.handle_event(&UiEvent::HitArea(HitAreaEvent::Click {
        id: ui.type_area,
        button: MouseButton::Left,
        x: 0,
        y: 0,
      })),
      None
    );
    assert_eq!(ui.format(), ExportFormat::Tar);
    assert_eq!(
      ui.handle_event(&UiEvent::HitArea(HitAreaEvent::Press {
        id: ui.back_area,
        button: MouseButton::Right,
        x: 0,
        y: 0,
      })),
      Some(ExportSettingsCommand::Cancel)
    );

    std::fs::remove_dir_all(dir).unwrap();
  }
}
