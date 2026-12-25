//! Storage management dashboard with fixed directory rows, copy, clear, and export actions.

use std::path::Path;

use super::page::{host_render_context, register_action_map, t};
use crate::host_engine::app::host::{
  ClipboardFeedback, ConfirmAction, ConfirmSpec, DomainMask, HostCommand, HostContext, HostEnv,
  HostEvent, HostRoute, on_demand,
};
use crate::host_engine::core::{HostFaultDomain, with_fault_domain};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, OcclusionScope, RenderSurface, UnitEvent, UnitSpec,
};
use crate::host_engine::services::ui::{
  ActionButton, ActionButtonStyle, ActionButtonTone, ButtonRow, ButtonRowEvent, ColumnWidth,
  DataTable, DataTableColumn, DataTableEvent, DataTableRow, DataTableStyle, PageScaffold,
  PageScaffoldSpec, TableSelectionMode, TextWrapMode, UiHost,
};
use crate::host_engine::services::{
  ActionMapEntry, DrawTextParams, EventEnvelope, EventSeq, ExportScope, KeyState, LayerBand, Rect,
  RichTextParams, RichTextService, TextMode, ViewportId, WindowEvent, next_event_seq,
};

const ROW_COUNT: usize = 6;
const ROOT_ROW: usize = 0;
const BUTTON_COPY: usize = 0;
const BUTTON_CLEAR: usize = 1;
const BUTTON_EXPORT: usize = 2;
const BUTTON_REFRESH: usize = 3;

#[derive(Clone, Default)]
struct StorageRow {
  name: String,
  display_path: String,
  native_path: String,
  normalized_full_path: String,
}

/// Storage management page showing six fixed deployment directories.
pub(crate) struct StorageManagementUnit {
  host: UiHost,
  scaffold: PageScaffold,
  table: DataTable,
  buttons: ButtonRow,
  rows: [StorageRow; ROW_COUNT],
  content_dirty: bool,
}

impl StorageManagementUnit {
  /// Create the storage management unit.
  pub(crate) fn new() -> Self {
    let mut host = UiHost::new();
    let scaffold = PageScaffold::new(&mut host);
    let table = DataTable::new(
      Vec::new(),
      Vec::new(),
      TableSelectionMode::Row,
      DataTableStyle::default(),
    );
    let buttons = ButtonRow::new(&mut host, Vec::new(), ActionButtonStyle::default());
    Self {
      host,
      scaffold,
      table,
      buttons,
      rows: std::array::from_fn(|_| StorageRow::default()),
      content_dirty: true,
    }
  }

  /// Configure the main-slot route.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("storage-management", region, LayerBand::Session, 100)
      .with_occlusion_scope(OcclusionScope::Region(region))
      .with_timing(on_demand())
      .with_ime_lock(true)
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for StorageManagementUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    register_action_map(ctx, &Self::action_map());
    self.sync_content(ctx.env());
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
        match action.action.as_str() {
          "storage_management.focus_up" => {
            let previous = self.table.selected_row();
            if self.table.move_up() != previous {
              self.sync_button_state();
              ctx.request_render();
            }
          }
          "storage_management.focus_down" => {
            let previous = self.table.selected_row();
            if self.table.move_down() != previous {
              self.sync_button_state();
              ctx.request_render();
            }
          }
          "storage_management.focus_left" => {
            if self.buttons.focus_prev().is_some() {
              ctx.request_render();
            }
          }
          "storage_management.focus_right" => {
            if self.buttons.focus_next().is_some() {
              ctx.request_render();
            }
          }
          "storage_management.confirm" => {
            if let Some(index) = self.buttons.activate_selected() {
              self.activate_button(ctx, index);
              ctx.request_render();
            }
          }
          "storage_management.copy_all" if action.modifiers.ctrl || action.pattern.is_combo() => {
            let feedback = Self::copy_feedback(ctx.env());
            ctx.emit_command(HostCommand::CopyToClipboard {
              text: self.copy_all_text(),
              feedback: Some(feedback),
            });
          }
          "storage_management.back" => self.back(ctx),
          _ => {}
        }
      }
      UnitEvent::Pointer(pointer) => {
        let envelope = EventEnvelope::new(event.sequence, event.frame, pointer.event);
        let hits = self.host.handle_pointer(&envelope);
        let mut redraw = false;
        if !self.scaffold.handle_hit_events(&hits).is_empty() {
          self.back(ctx);
        }
        for table_event in self.table.handle_hit_events(&hits) {
          match table_event {
            DataTableEvent::Selected { .. } | DataTableEvent::Activated { .. } => {
              self.sync_button_state();
              redraw = true;
            }
            DataTableEvent::Hovered { .. } | DataTableEvent::Scrolled(_) => redraw = true,
            DataTableEvent::SecondaryClicked { .. } => {}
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
      UnitEvent::Custom(HostEvent::DomainChanged(mask)) if mask.contains(DomainMask::I18N) => {
        self.content_dirty = true;
        ctx.request_render();
      }
      UnitEvent::RouteActiveChanged { active: true } | UnitEvent::ViewportChanged { .. } => {
        ctx.request_render();
      }
      UnitEvent::FocusChanged { focused: false }
      | UnitEvent::RouteActiveChanged { active: false }
      | UnitEvent::Window(WindowEvent::FocusChanged { focused: false }) => {
        self.host.cancel_interactions(event.sequence, event.frame);
        ctx.request_render();
      }
      UnitEvent::OcclusionChanged { current, .. } if current.input_blocked => {
        self.host.cancel_interactions(event.sequence, event.frame);
        ctx.request_render();
      }
      UnitEvent::Window(_) => ctx.request_render(),
      _ => {}
    }
  }

  fn render(
    &mut self,
    ctx: &mut HostContext<'_>,
    surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    if self.content_dirty {
      self.sync_content(ctx.env());
      self.content_dirty = false;
    }
    let viewport = surface.viewport;
    if viewport.width == 0 || viewport.height == 0 {
      return None;
    }
    let env = ctx.env();
    let hints = [
      "storage_management.action.select",
      "storage_management.action.confirm",
      "storage_management.action.back",
    ]
    .into_iter()
    .map(|key| t(env, "storage_management", key))
    .collect::<Vec<_>>();
    let scaffold_spec =
      PageScaffoldSpec::new(t(env, "storage_management", "storage_management.title"))
        .with_footer_hints(hints)
        .with_footer_params(Some(RichTextParams::from_action_map(
          &Self::action_map(),
          "storage_management.",
        )))
        .with_body_padding(2, 1);
    let selected = self.selected_row();
    let full_path_template = t(env, "storage_management", "storage_management.full_path");
    let mut path_params = RichTextParams::default();
    path_params
      .values
      .insert("path".into(), selected.normalized_full_path);
    with_fault_domain(HostFaultDomain::TerminalRender, || {
      let mut render = host_render_context(ctx, surface);
      let layer = render.ensure_primary_layer(0, true, None);
      render.clear_primary_layer();
      self.host.begin_render();
      let layout = self
        .scaffold
        .render(&mut self.host, &mut render, layer, &scaffold_spec);
      let body = layout.body_rect;
      if body.width > 0 && body.height > 0 {
        let button_height = u16::from(body.height > 0);
        let path_height = u16::from(body.height > 1);
        let table_height = body
          .height
          .saturating_sub(button_height)
          .saturating_sub(path_height);
        let table_rect = Rect {
          x: body.x,
          y: body.y,
          width: body.width,
          height: table_height,
        };
        let path_y = body.y.saturating_add(table_height);
        let button_y = path_y.saturating_add(path_height);
        if table_height > 0 {
          self
            .table
            .render(&mut self.host, &mut render, layer, table_rect);
        }
        if path_height > 0 {
          let mut draw = DrawTextParams::new(body.x, path_y, full_path_template);
          draw.params = Some(path_params);
          draw.text_mode = TextMode::Auto;
          draw.text_direction = render.text_direction;
          draw.wrap_mode = TextWrapMode::None;
          draw.max_width = Some(body.width);
          draw.max_height = Some(1);
          render.render.draw_text(render.layers, layer, &draw);
        }
        if button_height > 0 {
          self.buttons.render(
            &mut self.host,
            &mut render,
            layer,
            Rect {
              x: body.x,
              y: button_y,
              width: body.width,
              height: button_height,
            },
            1,
          );
        }
      }
      let _ = self
        .host
        .end_render(EventSeq(next_event_seq()), render.frame_number);
    });
    None
  }

  fn exit(&mut self, _ctx: &mut HostContext<'_>) {
    self.scaffold.dispose(&mut self.host);
    self.table.dispose(&mut self.host);
    self.buttons.dispose(&mut self.host);
  }
}

impl StorageManagementUnit {
  fn action_map() -> [ActionMapEntry; 7] {
    [
      (
        "storage_management.focus_up",
        "up",
        "Select previous directory",
      ),
      (
        "storage_management.focus_down",
        "down",
        "Select next directory",
      ),
      (
        "storage_management.focus_left",
        "left",
        "Focus previous action",
      ),
      (
        "storage_management.focus_right",
        "right",
        "Focus next action",
      ),
      (
        "storage_management.confirm",
        "enter",
        "Confirm selected action",
      ),
      ("storage_management.back", "esc", "Back"),
      (
        "storage_management.copy_all",
        "c",
        "Copy all directory paths",
      ),
    ]
    .map(|(action, key, description)| ActionMapEntry {
      action: action.into(),
      description: description.into(),
      keys: if action == "storage_management.copy_all" {
        vec![
          vec!["c".into()],
          vec!["left_ctrl".into(), "c".into()],
          vec!["right_ctrl".into(), "c".into()],
        ]
      } else {
        vec![vec![key.into()]]
      },
      priority: 0,
    })
  }

  fn sync_content(&mut self, env: &HostEnv) {
    let root = env.storage.root_dir().to_owned();
    let rows = [
      (
        "storage_management_view.name.root",
        root.clone(),
        None::<&str>,
      ),
      (
        "storage_management_view.name.data",
        env.storage.data_dir_path(),
        Some("data"),
      ),
      (
        "storage_management_view.name.cache",
        env.storage.cache_dir_path(),
        Some("data/cache"),
      ),
      (
        "storage_management_view.name.log",
        env.storage.log_dir_path(),
        Some("data/log"),
      ),
      (
        "storage_management_view.name.profile",
        env.storage.profiles_dir_path(),
        Some("data/profiles"),
      ),
      (
        "storage_management_view.name.mod",
        env.storage.mod_dir_path(),
        Some("data/mod"),
      ),
    ];
    for (row, (name_key, native_path, relative)) in self.rows.iter_mut().zip(rows) {
      let raw_name = t(env, "storage_management_view", name_key);
      row.name = RichTextService::new().visible_text(&raw_name, TextMode::Auto, None);
      row.display_path = match relative {
        Some(relative) => format!("[root]/{relative}"),
        None => normalize_display_path(&native_path),
      };
      row.normalized_full_path = normalize_display_path(&native_path);
      row.native_path = native_path_string(&native_path);
    }
    let columns = vec![
      DataTableColumn::new(
        t(env, "storage_management", "storage_management.col.name"),
        ColumnWidth::Weight(20),
      ),
      DataTableColumn::new(
        t(env, "storage_management", "storage_management.col.path"),
        ColumnWidth::Weight(60),
      ),
      DataTableColumn::new(
        t(env, "storage_management", "storage_management.col.size"),
        ColumnWidth::Weight(20),
      ),
    ];
    // TODO(biz-storage-usage-scan): Replace the size placeholders with scan results.
    let rows = self
      .rows
      .iter()
      .map(|row| DataTableRow::new([row.name.clone(), row.display_path.clone(), "...".into()]))
      .collect();
    let selected = self.table.selected_row().unwrap_or(0);
    self.table.set_columns(&mut self.host, columns);
    self.table.set_rows(&mut self.host, rows);
    self.table.select_row(selected.min(ROW_COUNT - 1));
    let label = |key| t(env, "storage_management", key);
    self.buttons.set_buttons(
      &mut self.host,
      vec![
        ActionButton::new(label("storage_management.button.copy"))
          .with_tone(ActionButtonTone::Neutral),
        ActionButton::new(label("storage_management.button.clear"))
          .with_tone(ActionButtonTone::Danger),
        ActionButton::new(label("storage_management.button.export"))
          .with_tone(ActionButtonTone::Primary),
        ActionButton::new(label("storage_management.button.refresh"))
          .with_tone(ActionButtonTone::Neutral),
      ],
    );
    self.sync_button_state();
  }

  fn sync_button_state(&mut self) {
    let enabled = self.table.selected_row().unwrap_or(ROOT_ROW) != ROOT_ROW;
    self.buttons.set_enabled(BUTTON_CLEAR, enabled);
    self.buttons.set_enabled(BUTTON_EXPORT, enabled);
  }

  fn selected_row(&self) -> StorageRow {
    let index = self.table.selected_row().unwrap_or(ROOT_ROW);
    self.rows[index].clone()
  }

  fn copy_feedback(env: &HostEnv) -> ClipboardFeedback {
    ClipboardFeedback {
      success: RichTextService::new().visible_text(
        &t(env, "copy_mode", "copy_mode.copied"),
        TextMode::Auto,
        None,
      ),
      failure: RichTextService::new().visible_text(
        &t(env, "copy_mode", "copy_mode.copy_failed"),
        TextMode::Auto,
        None,
      ),
    }
  }

  fn copy_all_text(&self) -> String {
    self
      .rows
      .iter()
      .map(|row| format!("{}: {}", row.name, row.native_path))
      .collect::<Vec<_>>()
      .join("\n")
  }

  fn activate_button(&mut self, ctx: &mut HostContext<'_>, index: usize) {
    let selected_index = self.table.selected_row().unwrap_or(ROOT_ROW);
    let row = self.rows[selected_index].clone();
    match index {
      BUTTON_COPY => {
        let feedback = Self::copy_feedback(ctx.env());
        ctx.emit_command(HostCommand::CopyToClipboard {
          text: row.native_path,
          feedback: Some(feedback),
        });
      }
      BUTTON_CLEAR if selected_index != ROOT_ROW => {
        let Some((scope, description)) = clear_target(selected_index) else {
          return;
        };
        let spec = ConfirmSpec {
          namespace: "clear_warning",
          title_key: "clear_warning.title",
          description_key: description,
          description_params: None,
          path_line: Some(row.normalized_full_path),
          confirm_key: "clear_warning.button.confirm",
          cancel_key: "clear_warning.button.cancel",
          cooldown_secs: 3,
          action: ConfirmAction::StorageClear(scope),
        };
        ctx.emit_command(HostCommand::PushRoute(HostRoute::Confirm(spec)));
      }
      BUTTON_EXPORT if selected_index != ROOT_ROW => {
        let Some((scope, _)) = clear_target(selected_index) else {
          return;
        };
        ctx.emit_command(HostCommand::PushRoute(HostRoute::ExportSettings { scope }));
      }
      BUTTON_REFRESH => {
        // TODO(biz-storage-usage-scan): Run a cancellable usage scan and display real sizes.
        let detail = RichTextService::new().visible_text(
          &t(
            ctx.env(),
            "storage_management",
            "storage_management.button.refresh",
          ),
          TextMode::Auto,
          None,
        );
        ctx.emit_command(HostCommand::ShowStubToast {
          todo_tag: "TODO(biz-storage-usage-scan)",
          detail,
        });
      }
      _ => {}
    }
  }

  fn back(&mut self, ctx: &mut HostContext<'_>) {
    ctx.emit_command(HostCommand::PopRoute);
  }
}

fn clear_target(row: usize) -> Option<(ExportScope, &'static str)> {
  Some(match row {
    1 => (ExportScope::Data, "clear_warning.description.data"),
    2 => (ExportScope::Cache, "clear_warning.description.cache"),
    3 => (ExportScope::Log, "clear_warning.description.log"),
    4 => (ExportScope::Profile, "clear_warning.description.profile"),
    5 => (ExportScope::Mod, "clear_warning.description.mod"),
    _ => return None,
  })
}

fn strip_windows_verbatim_prefix(path: &str) -> String {
  if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
    return format!(r"\\{rest}");
  }
  path.strip_prefix(r"\\?\").unwrap_or(path).to_string()
}

fn native_path_string(path: &Path) -> String {
  strip_windows_verbatim_prefix(&path.to_string_lossy())
}

fn normalize_display_path(path: &Path) -> String {
  native_path_string(path).replace('\\', "/")
}

#[cfg(test)]
mod tests {
  use std::time::{Duration, Instant};

  use super::*;
  use crate::host_engine::app::EngineServices;
  use crate::host_engine::app::host::{HostRegions, HostShell, close_scene, spawn};
  use crate::host_engine::services::app_shell::{ShellServices, UnitId};
  use crate::host_engine::services::{
    EventSeq as TestEventSeq, FrameService, FunnelInputEvent, InputBackendKind, InputFrameEvent,
    Key, KeyTransition, KeyTransitionKind, ModifiersState, MouseButton, MouseEventKind,
    PointerEvent, Sequenced, next_event_seq,
  };

  fn with_storage(test: impl FnOnce(&mut EngineServices, &mut HostShell, UnitId, Instant)) {
    let root = std::env::temp_dir().join(format!(
      "tg-storage-unit-{}-{}",
      std::process::id(),
      next_event_seq(),
    ));
    std::fs::create_dir_all(root.join("data/profiles")).unwrap();
    let mut services = EngineServices::for_test(root.clone());
    services.env.i18n.load_embedded_fallback();
    let now = Instant::now();
    services.frames = FrameService::new(now);
    services.layout.resize_physical(120, 40);
    let regions = HostRegions::initialize(&mut services.layout, false);
    let mut shell = HostShell::new();
    let id = spawn(
      &mut shell,
      &mut services,
      StorageManagementUnit::spec(regions.main_slot),
      StorageManagementUnit::new(),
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

  fn send_event(services: &mut EngineServices, shell: &mut HostShell, event: FunnelInputEvent) {
    services.input.begin_frame();
    services.input.push_funnel_event(Sequenced {
      seq: crate::host_engine::services::EventSeq(next_event_seq()),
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

  fn tap_pointer(
    services: &mut EngineServices,
    shell: &mut HostShell,
    at: Instant,
    kind: MouseEventKind,
    button: MouseButton,
    x: u16,
    y: u16,
  ) -> crate::host_engine::services::app_shell::StepOutcome<HostCommand> {
    step_with_events(
      services,
      shell,
      at,
      &[Sequenced {
        seq: TestEventSeq(next_event_seq()),
        event: InputFrameEvent::Pointer(PointerEvent {
          kind,
          button: Some(button),
          scroll: None,
          position: Some((x, y)),
          modifiers: ModifiersState::default(),
        }),
      }],
    )
  }

  fn rendered_text(services: &EngineServices, shell: &HostShell, id: UnitId) -> String {
    let group = shell.unit_layer_group(id).unwrap();
    let layer_id = services.layers.primary_layer(group).unwrap();
    let layer = services.layers.layer(layer_id).unwrap();
    layer
      .buffer
      .cells_slice()
      .iter()
      .map(|cell| cell.text.as_str())
      .collect()
  }

  #[test]
  fn renders_six_fixed_directories_full_path_and_selection_updates() {
    with_storage(|services, shell, id, now| {
      step(services, shell, now);
      let text = rendered_text(services, shell, id);
      for expected in [
        "Application Root",
        "Data Directory",
        "Cache Directory",
        "Log Directory",
        "Profile Directory",
        "Mods Directory",
        "[root]/data",
        "[root]/data/cache",
        "[root]/data/log",
        "[root]/data/profiles",
        "[root]/data/mod",
      ] {
        assert!(text.contains(expected), "missing {expected:?}");
      }
      assert_eq!(text.matches("...").count(), 6);
      let root = services.env.storage.root_dir();
      let normalized_root = normalize_display_path(root);
      assert!(text.contains(&normalized_root));
      assert!(text.contains("Full Path:"));
      let header = t(
        &services.env,
        "storage_management",
        "storage_management.col.name",
      );
      let header_visible = RichTextService::new().visible_text(&header, TextMode::Auto, None);
      assert!(text.contains(&header_visible));

      let outcome = tap_key(
        services,
        shell,
        now + Duration::from_millis(10),
        Key::Down,
        ModifiersState::default(),
      );
      assert!(outcome.commands.is_empty());
      let text = rendered_text(services, shell, id);
      let normalized_data = normalize_display_path(&services.env.storage.data_dir_path());
      assert!(text.contains(&normalized_data));

      let outcome = tap_key(
        services,
        shell,
        now + Duration::from_millis(20),
        Key::Esc,
        ModifiersState::default(),
      );
      assert!(
        outcome
          .commands
          .iter()
          .any(|(_, command)| matches!(command, HostCommand::PopRoute))
      );
      let down = tap_pointer(
        services,
        shell,
        now + Duration::from_millis(30),
        MouseEventKind::Press,
        MouseButton::Right,
        0,
        0,
      );
      assert!(down.commands.is_empty());
      let release = tap_pointer(
        services,
        shell,
        now + Duration::from_millis(40),
        MouseEventKind::Release,
        MouseButton::Right,
        0,
        0,
      );
      assert!(
        release
          .commands
          .iter()
          .any(|(_, command)| matches!(command, HostCommand::PopRoute))
      );
    });
  }

  #[test]
  fn root_disables_clear_and_export_and_data_actions_emit_routes() {
    with_storage(|services, shell, _id, now| {
      step(services, shell, now);
      let outcome = tap_key(
        services,
        shell,
        now + Duration::from_millis(10),
        Key::Enter,
        ModifiersState::default(),
      );
      let native_root = native_path_string(services.env.storage.root_dir());
      assert!(
        outcome.commands.iter().any(|(_, command)| matches!(
          command,
          HostCommand::CopyToClipboard { text, feedback: Some(_) } if *text == native_root
        )),
        "root copy should copy the native root path with feedback"
      );

      let outcome = tap_key(
        services,
        shell,
        now + Duration::from_millis(20),
        Key::Right,
        ModifiersState::default(),
      );
      assert!(outcome.commands.is_empty());
      let outcome = tap_key(
        services,
        shell,
        now + Duration::from_millis(30),
        Key::Enter,
        ModifiersState::default(),
      );
      assert!(
        outcome.commands.iter().any(|(_, command)| matches!(
          command,
          HostCommand::ShowStubToast { todo_tag, .. } if *todo_tag == "TODO(biz-storage-usage-scan)"
        )),
        "disabled clear/export must be skipped in favor of refresh"
      );

      tap_key(
        services,
        shell,
        now + Duration::from_millis(40),
        Key::Down,
        ModifiersState::default(),
      );
      tap_key(
        services,
        shell,
        now + Duration::from_millis(50),
        Key::Left,
        ModifiersState::default(),
      );
      let outcome = tap_key(
        services,
        shell,
        now + Duration::from_millis(60),
        Key::Enter,
        ModifiersState::default(),
      );
      assert!(
        outcome.commands.iter().any(|(_, command)| matches!(
          command,
          HostCommand::PushRoute(HostRoute::ExportSettings {
            scope: ExportScope::Data
          })
        )),
        "data row export should open ExportSettings with Data scope"
      );

      tap_key(
        services,
        shell,
        now + Duration::from_millis(70),
        Key::Left,
        ModifiersState::default(),
      );
      let outcome = tap_key(
        services,
        shell,
        now + Duration::from_millis(80),
        Key::Enter,
        ModifiersState::default(),
      );
      let spec = outcome
        .commands
        .iter()
        .find_map(|(_, command)| match command {
          HostCommand::PushRoute(HostRoute::Confirm(spec)) => Some(spec.clone()),
          _ => None,
        })
        .expect("clear should open a confirmation route");
      assert_eq!(spec.namespace, "clear_warning");
      assert_eq!(spec.title_key, "clear_warning.title");
      assert_eq!(spec.description_key, "clear_warning.description.data");
      let normalized = normalize_display_path(&services.env.storage.data_dir_path());
      assert_eq!(spec.path_line.as_deref(), Some(normalized.as_str()));
      assert_eq!(spec.confirm_key, "clear_warning.button.confirm");
      assert_eq!(spec.cancel_key, "clear_warning.button.cancel");
      assert_eq!(spec.cooldown_secs, 3);
      assert!(matches!(
        spec.action,
        ConfirmAction::StorageClear(ExportScope::Data)
      ));
    });
  }

  #[test]
  fn ctrl_c_copies_all_six_localized_rows() {
    with_storage(|services, shell, _id, now| {
      step(services, shell, now);
      let plain = tap_key(
        services,
        shell,
        now + Duration::from_millis(10),
        Key::C,
        ModifiersState::default(),
      );
      assert!(plain.commands.is_empty());
      let outcome = tap_key(
        services,
        shell,
        now + Duration::from_millis(20),
        Key::C,
        ModifiersState {
          ctrl: true,
          ..Default::default()
        },
      );
      let text = outcome
        .commands
        .iter()
        .find_map(|(_, command)| match command {
          HostCommand::CopyToClipboard {
            text,
            feedback: Some(_),
          } => Some(text.clone()),
          _ => None,
        })
        .expect("ctrl+c should emit a clipboard command");
      let lines: Vec<_> = text.lines().collect();
      assert_eq!(lines.len(), 6);
      assert!(lines[0].starts_with("Application Root: "));
      assert!(lines[1].starts_with("Data Directory: "));
      assert!(lines[2].starts_with("Cache Directory: "));
      assert!(lines[3].starts_with("Log Directory: "));
      assert!(lines[4].starts_with("Profile Directory: "));
      assert!(lines[5].starts_with("Mods Directory: "));
      assert!(lines[0].contains(&native_path_string(services.env.storage.root_dir())));
    });
  }

  #[test]
  fn small_viewport_renders_without_panicking() {
    with_storage(|services, shell, _id, now| {
      for (width, height) in [(8, 3), (4, 2), (1, 1)] {
        services.layout.resize_physical(width, height);
        let outcome = step(services, shell, now);
        assert!(outcome.commands.is_empty());
      }
    });
  }
}
