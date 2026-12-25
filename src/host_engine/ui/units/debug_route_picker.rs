//! Temporary F9 debug screen switcher for inspecting every Phase 3 page and overlay.
//!
//! Keep all temporary debug picker UI, target definitions, and sample payloads inside
//! this module so the feature can be removed cleanly after UI review completes.

use super::page::{host_render_context, register_action_map};
use crate::host_engine::app::host::{
  ConfirmAction, ConfirmSpec, GameWarningSpec, HostCommand, HostContext, HostEnv, HostEvent,
  HostRoute, on_demand,
};
use crate::host_engine::core::package_id::PackageType;
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, OcclusionPolicy, OcclusionScope, RenderSurface, UnitEvent, UnitId,
  UnitSpec,
};
use crate::host_engine::services::ui::{
  ColumnWidth, DataTable, DataTableColumn, DataTableEvent, DataTableRow, DataTableStyle,
  PageScaffold, PageScaffoldSpec, TableSelectionMode, TextWrapMode, UiHost,
};
use crate::host_engine::services::{
  ActionMapEntry, BorderStyle, DrawTextParams, EventEnvelope, EventSeq, ExportScope, KeyState,
  LayerBand, PackageId, PackageSource, Rect, RichTextParams, TerminalColor, TextColor, TextMode,
  ViewportId, WindowEvent, next_event_seq,
};

const ACTION_UP: &str = "debug_picker.up";
const ACTION_DOWN: &str = "debug_picker.down";
const ACTION_PAGE_UP: &str = "debug_picker.page_up";
const ACTION_PAGE_DOWN: &str = "debug_picker.page_down";
const ACTION_HOME: &str = "debug_picker.home";
const ACTION_END: &str = "debug_picker.end";
const ACTION_CONFIRM: &str = "debug_picker.confirm";
const ACTION_CLOSE: &str = "debug_picker.close";

const TITLE_COLOR: TextColor = TextColor::Terminal(TerminalColor::BrightYellow);
const STATUS_COLOR: TextColor = TextColor::Terminal(TerminalColor::BrightCyan);

/// Temporary host-side state owned by [`HostDriver`](crate::host_engine::app::host::HostDriver).
///
/// # Fields
///
/// * `picker` - Mounted debug picker overlay unit, when open.
/// * `preview_overlay` - Mounted temporary preview overlay (`BootLoading`, `WindowSizeWarning`, or `ExitWarning`).
/// * `last_selected` - Last selected row index preserved across `F9` toggles.
#[derive(Default)]
pub(crate) struct DebugPickerState {
  /// Mounted debug picker overlay unit, when open.
  pub picker: Option<UnitId>,
  /// Mounted temporary preview overlay that should dismiss instead of exiting the host.
  pub preview_overlay: Option<UnitId>,
  /// Last selected row index preserved across `F9` toggles.
  pub last_selected: usize,
}

impl DebugPickerState {
  /// Return whether the debug picker overlay is currently open.
  pub(crate) fn is_open(&self) -> bool {
    self.picker.is_some()
  }
}

/// Every page, special route, overlay, and popup target reachable from the temporary `F9` switcher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DebugScreenTarget {
  /// Main landing page.
  Home,
  /// First-run language selection gate.
  LanguageSelectFirst,
  /// Language selection opened from settings.
  LanguageSelectSettings,
  /// First-run four-step terminal capability check.
  TerminalCheckFirst,
  /// Terminal capability check opened from settings.
  TerminalCheckSettings,
  /// Game package browser.
  GameList,
  /// Game launch/runtime failure screen.
  GameWarning,
  /// Confirmation screen with 3-second cooldown (cache clear).
  ConfirmStorageClear,
  /// Confirmation screen with 0-second cooldown (overwrite continue save).
  ConfirmCoverContinue,
  /// Settings hub menu.
  Settings,
  /// Display and interface preferences.
  DisplaySettings,
  /// Custom top toolbar editor with live preview.
  ToolbarCustom,
  /// Dual-pane screensaver queue editor.
  ScreensaverList,
  /// Key bindings matrix and legend modal.
  KeyBindings,
  /// Mod package manager.
  Mods,
  /// Storage path dashboard.
  StorageManagement,
  /// Archive export configuration (save scope).
  ExportSettings,
  /// Security and dangerous-reset settings.
  SecuritySettings,
  /// Boot loading checklist preview overlay.
  BootLoading,
  /// General loading progress overlay.
  LoadingOverlay,
  /// Active screensaver overlay.
  Screensaver,
  /// Freeze-frame copy mode overlay with guide popup.
  CopyMode,
  /// Minimum terminal size warning preview overlay.
  WindowSizeWarning,
  /// Unexpected exit countdown preview overlay.
  ExitWarning,
  /// Rich-text system popup toast preview.
  PopupDemo,
}

impl DebugScreenTarget {
  /// Ordered list of every selectable screen in the `F9` debug picker.
  pub(crate) const ALL: &'static [Self] = &[
    Self::Home,
    Self::LanguageSelectFirst,
    Self::LanguageSelectSettings,
    Self::TerminalCheckFirst,
    Self::TerminalCheckSettings,
    Self::GameList,
    Self::GameWarning,
    Self::ConfirmStorageClear,
    Self::ConfirmCoverContinue,
    Self::Settings,
    Self::DisplaySettings,
    Self::ToolbarCustom,
    Self::ScreensaverList,
    Self::KeyBindings,
    Self::Mods,
    Self::StorageManagement,
    Self::ExportSettings,
    Self::SecuritySettings,
    Self::BootLoading,
    Self::LoadingOverlay,
    Self::Screensaver,
    Self::CopyMode,
    Self::WindowSizeWarning,
    Self::ExitWarning,
    Self::PopupDemo,
  ];

  /// Return the zero-based row index of this target inside [`Self::ALL`].
  pub(crate) fn index(self) -> usize {
    Self::ALL.iter().position(|item| *item == self).unwrap_or(0)
  }

  /// Convert route-backed targets into a concrete [`HostRoute`] with sample payloads when needed.
  pub(crate) fn into_host_route(self) -> Option<HostRoute> {
    Some(match self {
      Self::Home => HostRoute::Home,
      Self::LanguageSelectFirst => HostRoute::LanguageSelect {
        first_selection: true,
      },
      Self::LanguageSelectSettings => HostRoute::LanguageSelect {
        first_selection: false,
      },
      Self::TerminalCheckFirst => HostRoute::TerminalCheck { first_setup: true },
      Self::TerminalCheckSettings => HostRoute::TerminalCheck { first_setup: false },
      Self::GameList => HostRoute::GameList,
      Self::GameWarning => HostRoute::GameWarning(GameWarningSpec {
        reason_key: None,
        save_preserved: true,
      }),
      Self::ConfirmStorageClear => HostRoute::Confirm(ConfirmSpec {
        namespace: "clear_warning",
        title_key: "clear_warning.title",
        description_key: "clear_warning.description.cache",
        description_params: None,
        path_line: Some("data/cache".into()),
        confirm_key: "clear_warning.button.confirm",
        cancel_key: "clear_warning.button.cancel",
        cooldown_secs: 3,
        action: ConfirmAction::StorageClear(ExportScope::Cache),
      }),
      Self::ConfirmCoverContinue => {
        let mut params = RichTextParams::default();
        params
          .values
          .insert("continue_game".into(), "Demo Game".into());
        let package_id = PackageId::new(PackageSource::Official, PackageType::Game, "debug_demo")
          .expect("valid debug package id");
        HostRoute::Confirm(ConfirmSpec {
          namespace: "cover_continue",
          title_key: "cover_continue.title",
          description_key: "cover_continue.tip",
          description_params: Some(params),
          path_line: None,
          confirm_key: "cover_continue.start",
          cancel_key: "cover_continue.back",
          cooldown_secs: 0,
          action: ConfirmAction::CoverContinue { package_id },
        })
      }
      Self::Settings => HostRoute::Settings,
      Self::DisplaySettings => HostRoute::DisplaySettings,
      Self::ToolbarCustom => HostRoute::ToolbarCustom,
      Self::ScreensaverList => HostRoute::ScreensaverList,
      Self::KeyBindings => HostRoute::KeyBindings,
      Self::Mods => HostRoute::Mods,
      Self::StorageManagement => HostRoute::StorageManagement,
      Self::ExportSettings => HostRoute::ExportSettings {
        scope: ExportScope::Data,
      },
      Self::SecuritySettings => HostRoute::SecuritySettings,
      Self::BootLoading
      | Self::LoadingOverlay
      | Self::Screensaver
      | Self::CopyMode
      | Self::WindowSizeWarning
      | Self::ExitWarning
      | Self::PopupDemo => return None,
    })
  }

  fn category(self) -> &'static str {
    match self {
      Self::LanguageSelectFirst | Self::TerminalCheckFirst => "首启页",
      Self::GameWarning | Self::ConfirmStorageClear | Self::ConfirmCoverContinue => "确认/警告",
      Self::BootLoading
      | Self::LoadingOverlay
      | Self::Screensaver
      | Self::CopyMode
      | Self::WindowSizeWarning
      | Self::ExitWarning => "覆盖屏",
      Self::PopupDemo => "弹窗",
      _ => "页面",
    }
  }

  fn title(self) -> &'static str {
    match self {
      Self::Home => "主界面",
      Self::LanguageSelectFirst => "语言选择（首启）",
      Self::LanguageSelectSettings => "语言选择（设置入口）",
      Self::TerminalCheckFirst => "终端检测（首启 4 步）",
      Self::TerminalCheckSettings => "终端检测（设置重测）",
      Self::GameList => "游戏列表",
      Self::GameWarning => "游戏异常警告",
      Self::ConfirmStorageClear => "二次确认（3s 冷却：清理缓存）",
      Self::ConfirmCoverContinue => "二次确认（0s 冷却：覆盖续玩）",
      Self::Settings => "设置主页",
      Self::DisplaySettings => "显示与界面设置",
      Self::ToolbarCustom => "顶栏自定义",
      Self::ScreensaverList => "屏保列表",
      Self::KeyBindings => "按键绑定",
      Self::Mods => "模组管理",
      Self::StorageManagement => "存储管理",
      Self::ExportSettings => "导出设置（数据）",
      Self::SecuritySettings => "安全设置",
      Self::BootLoading => "启动加载清单（64% 示例）",
      Self::LoadingOverlay => "通用加载遮罩（45%/72% 示例）",
      Self::Screensaver => "屏保运行层",
      Self::CopyMode => "复制模式层（含 4s 引导）",
      Self::WindowSizeWarning => "窗口过小警告（Esc 关闭预览）",
      Self::ExitWarning => "异常退出倒计时（Esc/3s 关闭预览）",
      Self::PopupDemo => "系统弹窗演示（富文本 4s）",
    }
  }

  fn route_label(self) -> &'static str {
    match self {
      Self::Home => "HomeUnit",
      Self::LanguageSelectFirst => "LanguageSelectUnit (first=true)",
      Self::LanguageSelectSettings => "LanguageSelectUnit (first=false)",
      Self::TerminalCheckFirst => "TerminalCheckUnit (first=true)",
      Self::TerminalCheckSettings => "TerminalCheckUnit (first=false)",
      Self::GameList => "GameListUnit",
      Self::GameWarning => "GameWarningUnit",
      Self::ConfirmStorageClear => "ConfirmUnit (StorageClear, 3s)",
      Self::ConfirmCoverContinue => "ConfirmUnit (CoverContinue, 0s)",
      Self::Settings => "SettingsUnit",
      Self::DisplaySettings => "DisplaySettingsUnit",
      Self::ToolbarCustom => "ToolbarCustomUnit",
      Self::ScreensaverList => "ScreensaverListUnit",
      Self::KeyBindings => "KeyBindingsUnit",
      Self::Mods => "ModsUnit",
      Self::StorageManagement => "StorageManagementUnit",
      Self::ExportSettings => "ExportSettingsUnit (Data)",
      Self::SecuritySettings => "SecuritySettingsUnit",
      Self::BootLoading => "BootLoadingUnit [preview]",
      Self::LoadingOverlay => "LoadingOverlayUnit [preview]",
      Self::Screensaver => "ScreensaverUnit",
      Self::CopyMode => "CopyModeUnit",
      Self::WindowSizeWarning => "WindowSizeWarningUnit [preview]",
      Self::ExitWarning => "ExitWarningUnit [preview]",
      Self::PopupDemo => "PopupUnit [demo toast]",
    }
  }
}

/// Full-screen temporary overlay allowing instant forced routing to any UI screen.
///
/// # Fields
///
/// * `host` - Page-local interaction state for the scaffold and table.
/// * `scaffold` - Header, footer hints, and right-click close handler.
/// * `table` - Scrollable target table.
/// * `current_summary` - Snapshot of the screen active before `F9` was pressed.
pub(crate) struct DebugRoutePickerUnit {
  host: UiHost,
  scaffold: PageScaffold,
  table: DataTable,
  current_summary: String,
}

impl DebugRoutePickerUnit {
  /// Build the temporary `F9` screen switcher pre-selected at `initial_row`.
  pub(crate) fn new(initial_row: usize, current_summary: String) -> Self {
    let mut host = UiHost::new();
    let scaffold = PageScaffold::new(&mut host);
    let mut title_col = DataTableColumn::new("界面名称", ColumnWidth::Weight(3));
    title_col.min_width = 18;
    let mut route_col = DataTableColumn::new("单元 / 路由", ColumnWidth::Weight(2));
    route_col.min_width = 18;
    let columns = vec![
      DataTableColumn::new("#", ColumnWidth::Fixed(4)),
      DataTableColumn::new("类型", ColumnWidth::Fixed(10)),
      title_col,
      route_col,
    ];
    let rows = DebugScreenTarget::ALL
      .iter()
      .enumerate()
      .map(|(index, target)| {
        DataTableRow::new([
          format!("{:02}", index + 1),
          target.category().to_owned(),
          target.title().to_owned(),
          target.route_label().to_owned(),
        ])
      })
      .collect();
    let style = DataTableStyle {
      border: Some(BorderStyle::Line),
      ..DataTableStyle::default()
    };
    let mut table = DataTable::new(columns, rows, TableSelectionMode::Row, style);
    let clamped = initial_row.min(DebugScreenTarget::ALL.len().saturating_sub(1));
    table.select_row(clamped);
    Self {
      host,
      scaffold,
      table,
      current_summary,
    }
  }

  /// Configure the temporary global overlay above popups (`980`) and below hotkeys (`1000`).
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("debug-route-picker", region, LayerBand::SystemPopup, 990)
      .with_occlusion(OcclusionPolicy::Opaque)
      .with_occlusion_scope(OcclusionScope::Global)
      .with_timing(on_demand())
      .with_ime_lock(true)
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for DebugRoutePickerUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    register_action_map(ctx, &Self::action_map());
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
          ACTION_UP => {
            self.table.move_up();
            ctx.request_render();
          }
          ACTION_DOWN => {
            self.table.move_down();
            ctx.request_render();
          }
          ACTION_PAGE_UP => {
            self.table.page_up();
            ctx.request_render();
          }
          ACTION_PAGE_DOWN => {
            self.table.page_down();
            ctx.request_render();
          }
          ACTION_HOME => {
            self.table.home();
            ctx.request_render();
          }
          ACTION_END => {
            self.table.end();
            ctx.request_render();
          }
          ACTION_CONFIRM => self.activate_selected(ctx),
          ACTION_CLOSE => ctx.emit_command(HostCommand::ToggleDebugRoutePicker),
          _ => {}
        }
      }
      UnitEvent::Pointer(pointer) => {
        let envelope = EventEnvelope::new(event.sequence, event.frame, pointer.event);
        let hits = self.host.handle_pointer(&envelope);
        let mut redraw = false;
        let mut closed = !self.scaffold.handle_hit_events(&hits).is_empty();
        for table_event in self.table.handle_hit_events(&hits) {
          match table_event {
            DataTableEvent::Activated { row, .. } => {
              self.activate_row(ctx, row);
              redraw = true;
            }
            DataTableEvent::SecondaryClicked { .. } => {
              closed = true;
            }
            DataTableEvent::Hovered { .. }
            | DataTableEvent::Selected { .. }
            | DataTableEvent::Scrolled(_) => {
              redraw = true;
            }
          }
        }
        if closed {
          ctx.emit_command(HostCommand::ToggleDebugRoutePicker);
        } else if redraw {
          ctx.request_render();
        }
      }
      UnitEvent::ViewportChanged { .. } => ctx.request_render(),
      UnitEvent::FocusChanged { focused: false }
      | UnitEvent::Window(WindowEvent::FocusChanged { focused: false }) => {
        self.host.cancel_interactions(event.sequence, event.frame);
        ctx.request_render();
      }
      UnitEvent::OcclusionChanged { current, .. } if current.input_blocked => {
        self.host.cancel_interactions(event.sequence, event.frame);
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
    let viewport = surface.viewport;
    if viewport.width == 0 || viewport.height == 0 {
      return None;
    }
    let status_line = format!(
      "当前画面: {}   (共 {} 个可跳转界面 · 临时调试工具)",
      self.current_summary,
      DebugScreenTarget::ALL.len()
    );
    let mut render = host_render_context(ctx, surface);
    let layer = render.ensure_primary_layer(0, true, None);
    render.clear_primary_layer();
    self.host.begin_render();
    let spec = PageScaffoldSpec::new("[F9 调试] 强制界面路由选择器")
      .with_title_fg(Some(TITLE_COLOR))
      .with_footer_hints(vec![
        "↑↓/W/S/PgUp/PgDn/滚轮 选择".into(),
        "Enter/Space/左键 强制跳转".into(),
        "F9/Esc/右键 关闭".into(),
      ])
      .with_footer_separator("  |  ")
      .with_body_padding(2, 1);
    let layout = self
      .scaffold
      .render(&mut self.host, &mut render, layer, &spec);
    let body = layout.body_rect;
    if body.width > 0 && body.height > 0 {
      let mut status = DrawTextParams::new(body.x, body.y, status_line);
      status.fg = Some(STATUS_COLOR);
      status.text_mode = TextMode::Plain;
      status.wrap_mode = TextWrapMode::None;
      status.max_width = Some(body.width);
      status.max_height = Some(1);
      render.render.draw_text(render.layers, layer, &status);

      let table_y = body.y.saturating_add(2);
      let table_height = body.height.saturating_sub(2);
      if table_height > 0 {
        self.table.render(
          &mut self.host,
          &mut render,
          layer,
          Rect {
            x: body.x,
            y: table_y,
            width: body.width,
            height: table_height,
          },
        );
      }
    }
    let _ = self
      .host
      .end_render(EventSeq(next_event_seq()), render.frame_number);
    None
  }

  fn exit(&mut self, _ctx: &mut HostContext<'_>) {
    self.table.dispose(&mut self.host);
    self.scaffold.dispose(&mut self.host);
  }
}

impl DebugRoutePickerUnit {
  fn action_map() -> [ActionMapEntry; 8] {
    [
      (ACTION_UP, &["up", "w"][..]),
      (ACTION_DOWN, &["down", "s"]),
      (ACTION_PAGE_UP, &["pageup"]),
      (ACTION_PAGE_DOWN, &["pagedown"]),
      (ACTION_HOME, &["home"]),
      (ACTION_END, &["end"]),
      (ACTION_CONFIRM, &["enter", "space"]),
      (ACTION_CLOSE, &["esc"]),
    ]
    .map(|(action, tokens)| ActionMapEntry {
      action: action.into(),
      description: action.into(),
      keys: tokens.iter().map(|key| vec![(*key).into()]).collect(),
      priority: 0,
    })
  }

  fn activate_selected(&self, ctx: &mut HostContext<'_>) {
    if let Some(row) = self.table.selected_row() {
      self.activate_row(ctx, row);
    }
  }

  fn activate_row(&self, ctx: &mut HostContext<'_>, row: usize) {
    if let Some(&target) = DebugScreenTarget::ALL.get(row) {
      ctx.emit_command(HostCommand::DebugJumpTo(target));
    }
  }
}
