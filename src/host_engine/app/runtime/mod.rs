//! Application runtime updates, input ownership, service events, script callbacks, and frame presentation.

use tg_service_popup::{PopupPriority, PopupSpec};

const CONTINUE_POPUP_SOURCE: &str = "continue";

mod action_map;
mod commands;
mod engine_events;
#[cfg(test)]
mod frame_tests;
mod host_viewport;
mod overlay;
mod render;
mod router;
#[cfg(test)]
mod storage_tests;
mod toolbar;

pub(crate) use host_viewport::required_physical_size;

use action_map::*;
use commands::*;
use engine_events::{drain_engine_events, reconcile_game_save_profile};
use overlay::*;
use render::route_render;
use router::*;
use toolbar::TopToolbarRuntime;

use crate::host_engine::app::{
  EngineServices, HostState, MainHostState, OverlayKind, OverlayStackTransition,
  RuntimeClosingState, RuntimeWorld, UiNodeKind, UiNodeState,
};
use crate::host_engine::core::{
  ExitState, FrameScheduler, HostFaultDomain, set_crash_phase, with_fault_domain,
};
use crate::host_engine::services::{
  ActionKeyMap, ActionMapEntry, AutoRecordingMode, BorderStyle, DisplayLogoMode, DisplayOrderMode,
  DrawTextParams, HostAreaKind, HostLogMessage, ImPolicy, InputActionEvent, InputNotification,
  KeyBindingsProfile, KeyState, LogLevel, LogPrintOptions, LogSource, LuaActionState,
  LuaEnqueueError, LuaErrorStage, LuaEventBroker, LuaEventData, LuaEventRoute, LuaHostCommand,
  LuaSessionDiagnostics, LuaSessionError, LuaSessionKind, LuaSessionToken, LuaTaskOperation,
  PackageEvent, PackageListEntry, PopupDismissEvent, PopupRequest, RandomGeneratorId, RandomSeed,
  RecordingState, ScreenshotAsyncEvent, ScreenshotDoubleAction, ScreenshotService, ScreenshotTask,
  Size, SystemEvent, TaskId, TextColor, UiEvent, UiObjectPoolOwner, VideoAsyncEvent,
  VideoExportStage, translate_action_map,
};
use crate::host_engine::ui::{
  AboutUi, ClearWarningCommand, ClearWarningTarget, ClearWarningUi, CoverContinueCommand,
  CoverContinueUi, DisplaySettingsCommand, DisplaySettingsUi, ExitWarningCommand, ExitWarningMode,
  ExitWarningUi, ExportFormat, ExportLoadingUi, ExportSettingsCommand, ExportSettingsUi,
  ExportType, GameKeyBindingsCommand, GameKeyBindingsUi, GameListCommand, GameListRenderContext,
  GameListUi, GamePackageCommand, GamePackageUi, GameWarningCommand, GameWarningUi,
  GlobalKeyBindingsCommand, GlobalKeyBindingsUi, HomeUi, HomeUiCommand, KeyBindingsCommand,
  KeyBindingsUi, LanguageLoadingUi, LanguageSelectCommand, LanguageSelectUi, MediaListNotice,
  MediaRenameError, ModsCommand, ModsUi, PackageListRenderContext, RecordingListCommand,
  RecordingListUi, RecordingSettingsCommand, RecordingSettingsUi, ScreensaverListCommand,
  ScreensaverListUi, ScreensaverOverlayUi, ScreensaverPackageCommand, ScreensaverPackageUi,
  ScreenshotCaptureCommand, ScreenshotCaptureUi, ScreenshotListCommand, ScreenshotListUi,
  ScreenshotRecordingCommand, ScreenshotRecordingUi, ScreenshotSettingsCommand,
  ScreenshotSettingsUi, SecuritySettingsCommand, SecuritySettingsUi, SettingsUi, SettingsUiCommand,
  StorageManagementClearCommand, StorageManagementClearUi, StorageManagementCommand,
  StorageManagementExportCommand, StorageManagementExportUi, StorageManagementUi,
  StorageManagementViewCommand, StorageManagementViewUi, TerminalCheckCommand, TerminalCheckLayout,
  TerminalCheckUi, ToolbarCustomCommand, WindowSizeWarningCommand, WindowSizeWarningUi,
};
use std::{
  collections::HashMap,
  time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const SCREENSHOT_DOUBLE_ACTION_WINDOW: Duration = Duration::from_millis(300);
const HOST_KEY_CHORD_WINDOW: Duration = Duration::from_millis(100);

/// The language loading runtime representation used by this module.
#[derive(Default)]
pub(super) struct LanguageLoadingRuntime {
  active: bool,
  pending_language: Option<String>,
  enter_terminal_check_after_finish: bool,
}

/// The export loading runtime representation used by this module.
#[derive(Default)]
pub(super) struct ExportLoadingRuntime {
  active: bool,
  task_id: Option<TaskId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScreenshotModeToastKind {
  Enter,
  Exit,
  MediaRename {
    namespace: &'static str,
    error: MediaRenameError,
  },
  Operation {
    copy_succeeded: Option<bool>,
    save: Option<ScreenshotSaveState>,
  },
  VideoExport(VideoExportToastState),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScreenshotSaveState {
  HistorySaved,
  HistoryFailed,
  Rejected,
  Loading,
  Succeeded,
  Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VideoExportToastState {
  AudioOmitted(&'static str),
  Loading,
  Succeeded,
  Failed,
  AudioFailed,
  AudioMissing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PendingScreenshotHotkey {
  elapsed: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PendingHostHotkey {
  elapsed: Duration,
}

/// The specific host commands captured by one physical key change.
struct HostChordFlags {
  recording_pause: bool,
  toolbar_switch: bool,
}

impl HostChordFlags {
  /// Capture the specific recording and toolbar commands before handling their base actions.
  fn new(events: &[InputActionEvent]) -> Self {
    Self {
      recording_pause: has_pressed_action(events, HOST_KEY_RECORDING_PAUSE),
      toolbar_switch: has_pressed_action(events, HOST_KEY_TOP_TOOLBAR_SWITCH),
    }
  }

  /// Allow an action unless a specific command from the same key change replaces it.
  fn allows(&self, action: &str) -> bool {
    match action {
      HOST_KEY_RECORDING => !self.recording_pause,
      HOST_KEY_TOP_TOOLBAR => !self.toolbar_switch,
      _ => true,
    }
  }
}

struct AutoRecordingRuntime {
  profile: crate::host_engine::services::RecordingProfile,
  profile_revision: u64,
  startup_mode: AutoRecordingMode,
  host_started: bool,
  game_owner: Option<tg_service_lua::LuaSessionToken>,
  seen_game: Option<tg_service_lua::LuaSessionToken>,
  manually_stopped: bool,
  restart_after_split: bool,
}

impl AutoRecordingRuntime {
  fn new(profile: crate::host_engine::services::RecordingProfile, profile_revision: u64) -> Self {
    let startup_mode = profile.auto_recording;
    Self {
      profile,
      profile_revision,
      startup_mode,
      host_started: false,
      game_owner: None,
      seen_game: None,
      manually_stopped: false,
      restart_after_split: false,
    }
  }

  fn should_start_host(&self, state: RecordingState) -> bool {
    self.startup_mode == AutoRecordingMode::Host
      && !self.host_started
      && !self.manually_stopped
      && state == RecordingState::Stopped
  }
}

#[derive(Clone, Copy)]
enum RecordingPopupKind {
  AutoSplit,
  Pause,
  Start,
  Stop,
  Resume,
}

impl PendingHostHotkey {
  fn new() -> Self {
    Self {
      elapsed: Duration::ZERO,
    }
  }

  fn update(&mut self, dt: Duration) -> bool {
    self.elapsed = self.elapsed.saturating_add(dt);
    self.elapsed < HOST_KEY_CHORD_WINDOW
  }
}

impl PendingScreenshotHotkey {
  fn new() -> Self {
    Self {
      elapsed: Duration::ZERO,
    }
  }

  fn update(&mut self, dt: Duration) -> bool {
    self.elapsed = self.elapsed.saturating_add(dt);
    self.elapsed < SCREENSHOT_DOUBLE_ACTION_WINDOW
  }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PendingScreenshotSave {
  progress: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct InputModeScope {
  overlay: Option<OverlayKind>,
  ui_path: Vec<UiNodeKind>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct InputModePolicy {
  action_map_dispatch: bool,
  raw_key_capture: bool,
}

struct RuntimeUiContext<'a> {
  home_ui: &'a mut HomeUi,
  settings_ui: &'a mut SettingsUi,
  display_settings_ui: &'a mut DisplaySettingsUi,
  screensaver_list_ui: &'a mut ScreensaverListUi,
  security_settings_ui: &'a mut SecuritySettingsUi,
  storage_management_ui: &'a mut StorageManagementUi,
  storage_management_clear_ui: &'a mut StorageManagementClearUi,
  storage_management_export_ui: &'a mut StorageManagementExportUi,
  storage_management_view_ui: &'a mut StorageManagementViewUi,
  language_select_ui: Option<&'a mut LanguageSelectUi>,
  terminal_check_ui: &'a mut TerminalCheckUi,
  mods_ui: &'a mut ModsUi,
  game_list_ui: &'a mut GameListUi,
  game_package_ui: &'a mut GamePackageUi,
  screensaver_package_ui: &'a mut ScreensaverPackageUi,
  about_ui: &'a mut AboutUi,
  window_size_ui: &'a mut WindowSizeWarningUi,
  game_warning_ui: &'a mut GameWarningUi,
  clear_warning_ui: &'a mut ClearWarningUi,
  cover_continue_ui: &'a mut CoverContinueUi,
  export_settings_ui: &'a mut ExportSettingsUi,
  screenshot_capture_ui: &'a mut ScreenshotCaptureUi,
  exit_warning_ui: &'a mut ExitWarningUi,
  screensaver_overlay_ui: &'a mut ScreensaverOverlayUi,
  export_loading_ui: &'a mut ExportLoadingUi,
  language_loading_ui: &'a mut LanguageLoadingUi,
  top_toolbar: &'a mut TopToolbarRuntime,
  language_loading: &'a mut LanguageLoadingRuntime,
  export_loading: &'a mut ExportLoadingRuntime,
  pending_screenshot_saves: &'a mut HashMap<TaskId, PendingScreenshotSave>,
  pending_screenshot_hotkey: &'a mut Option<PendingScreenshotHotkey>,
  pending_recording_hotkey: &'a mut Option<PendingHostHotkey>,
  pending_screensaver_hotkey: &'a mut Option<PendingHostHotkey>,
  pending_toolbar_hotkey: &'a mut Option<PendingHostHotkey>,
  lua_events: &'a mut LuaEventBroker,
  frame: u64,
}

struct RuntimePageContext<'a> {
  home_ui: &'a mut HomeUi,
  settings_ui: &'a mut SettingsUi,
  display_settings_ui: &'a mut DisplaySettingsUi,
  screensaver_list_ui: &'a mut ScreensaverListUi,
  security_settings_ui: &'a mut SecuritySettingsUi,
  storage_management_ui: &'a mut StorageManagementUi,
  storage_management_clear_ui: &'a mut StorageManagementClearUi,
  storage_management_export_ui: &'a mut StorageManagementExportUi,
  storage_management_view_ui: &'a mut StorageManagementViewUi,
  language_select_ui: Option<&'a mut LanguageSelectUi>,
  terminal_check_ui: &'a mut TerminalCheckUi,
  mods_ui: &'a mut ModsUi,
  game_list_ui: &'a mut GameListUi,
  game_package_ui: &'a mut GamePackageUi,
  screensaver_package_ui: &'a mut ScreensaverPackageUi,
  about_ui: &'a mut AboutUi,
  window_size_ui: &'a mut WindowSizeWarningUi,
  clear_warning_ui: &'a mut ClearWarningUi,
  cover_continue_ui: &'a mut CoverContinueUi,
  export_settings_ui: &'a mut ExportSettingsUi,
  export_loading_ui: &'a mut ExportLoadingUi,
  language_loading_ui: &'a mut LanguageLoadingUi,
  language_loading: &'a mut LanguageLoadingRuntime,
  export_loading: &'a mut ExportLoadingRuntime,
}

impl RuntimePageContext<'_> {
  fn reborrow(&mut self) -> RuntimePageContext<'_> {
    RuntimePageContext {
      home_ui: &mut *self.home_ui,
      settings_ui: &mut *self.settings_ui,
      display_settings_ui: &mut *self.display_settings_ui,
      screensaver_list_ui: &mut *self.screensaver_list_ui,
      security_settings_ui: &mut *self.security_settings_ui,
      storage_management_ui: &mut *self.storage_management_ui,
      storage_management_clear_ui: &mut *self.storage_management_clear_ui,
      storage_management_export_ui: &mut *self.storage_management_export_ui,
      storage_management_view_ui: &mut *self.storage_management_view_ui,
      language_select_ui: self.language_select_ui.as_deref_mut(),
      terminal_check_ui: &mut *self.terminal_check_ui,
      mods_ui: &mut *self.mods_ui,
      game_list_ui: &mut *self.game_list_ui,
      game_package_ui: &mut *self.game_package_ui,
      screensaver_package_ui: &mut *self.screensaver_package_ui,
      about_ui: &mut *self.about_ui,
      window_size_ui: &mut *self.window_size_ui,
      clear_warning_ui: &mut *self.clear_warning_ui,
      cover_continue_ui: &mut *self.cover_continue_ui,
      export_settings_ui: &mut *self.export_settings_ui,
      export_loading_ui: &mut *self.export_loading_ui,
      language_loading_ui: &mut *self.language_loading_ui,
      language_loading: &mut *self.language_loading,
      export_loading: &mut *self.export_loading,
    }
  }
}

impl RuntimeUiContext<'_> {
  fn page_context(&mut self) -> RuntimePageContext<'_> {
    RuntimePageContext {
      home_ui: &mut *self.home_ui,
      settings_ui: &mut *self.settings_ui,
      display_settings_ui: &mut *self.display_settings_ui,
      screensaver_list_ui: &mut *self.screensaver_list_ui,
      security_settings_ui: &mut *self.security_settings_ui,
      storage_management_ui: &mut *self.storage_management_ui,
      storage_management_clear_ui: &mut *self.storage_management_clear_ui,
      storage_management_export_ui: &mut *self.storage_management_export_ui,
      storage_management_view_ui: &mut *self.storage_management_view_ui,
      language_select_ui: self.language_select_ui.as_deref_mut(),
      terminal_check_ui: &mut *self.terminal_check_ui,
      mods_ui: &mut *self.mods_ui,
      game_list_ui: &mut *self.game_list_ui,
      game_package_ui: &mut *self.game_package_ui,
      screensaver_package_ui: &mut *self.screensaver_package_ui,
      about_ui: &mut *self.about_ui,
      window_size_ui: &mut *self.window_size_ui,
      clear_warning_ui: &mut *self.clear_warning_ui,
      cover_continue_ui: &mut *self.cover_continue_ui,
      export_settings_ui: &mut *self.export_settings_ui,
      export_loading_ui: &mut *self.export_loading_ui,
      language_loading_ui: &mut *self.language_loading_ui,
      language_loading: &mut *self.language_loading,
      export_loading: &mut *self.export_loading,
    }
  }
}

impl InputModePolicy {
  fn normal() -> Self {
    Self {
      action_map_dispatch: true,
      raw_key_capture: false,
    }
  }

  fn clear_warning() -> Self {
    Self {
      action_map_dispatch: false,
      raw_key_capture: true,
    }
  }

  fn screenshot_overlay() -> Self {
    Self {
      action_map_dispatch: true,
      raw_key_capture: true,
    }
  }
}

/// Run application frames until shutdown, coordinating input, services, scripts, and
/// presentation.
///
/// # Panics
///
/// Panic when terminal frame presentation fails; the lifecycle supervisor converts this into a
/// host fault.
pub fn run(services: &mut EngineServices, world: &mut RuntimeWorld) -> ExitState {
  let host_key_profile = load_host_key_action_map(services);
  reconcile_game_save_profile(services);

  let mut scheduler = FrameScheduler::default();
  let mut clocks = SessionClocks::default();
  let mut previous_view = None;
  let mut previous_owner = None;
  let mut game_bindings_owner = None;
  let mut installed_game_bindings = None;
  let mut scan_failure_notified = false;
  let mut previous_cursor = None;

  world.state.enter_init();
  set_crash_phase(world.state.crash_phase());
  world.state.enter_runtime();
  set_crash_phase(world.state.crash_phase());
  services.log.info_message(
    LogSource::Runtime,
    HostLogMessage::new("log_info.runtime.started", "Runtime event loop started."),
  );

  let registry = services.i18n.language_registry().to_vec();
  let mut display_profile = services.storage.display_settings_profile().clone();
  let logo_mode = if display_profile.logo_mode == DisplayLogoMode::Order {
    let mode = HomeUi::sequential_logo_mode(display_profile.logo_sequence_cursor);
    display_profile.logo_sequence_cursor = display_profile.logo_sequence_cursor.wrapping_add(1);
    if services
      .storage
      .write_display_settings_profile(&display_profile, &mut services.log)
      .is_err()
    {
      storage_notice(services, "save_failed");
    }
    mode
  } else {
    display_profile.logo_mode
  };
  let logo_seed = std::time::SystemTime::now()
    .duration_since(std::time::UNIX_EPOCH)
    .map(|duration| duration.as_nanos() as u64)
    .unwrap_or(0);
  let mut home_ui = HomeUi::init(
    &services.hit_area,
    &services.animation,
    &services.random,
    logo_mode,
    logo_seed,
  );
  let mut settings_ui = SettingsUi::init(
    &services.hit_area,
    &services.text_input,
    &services.scroll_box,
  );
  let mut display_settings_ui = DisplaySettingsUi::init(
    &services.hit_area,
    &services.text_input,
    services.storage.display_settings_profile().clone(),
  );
  let mut screensaver_list_ui = ScreensaverListUi::init(
    &services.hit_area,
    &services.text_input,
    &services.scroll_box,
  );
  let mut security_settings_ui = SecuritySettingsUi::init(&services.hit_area);
  let mut storage_management_ui = StorageManagementUi::init(&services.hit_area);
  let mut storage_management_clear_ui = StorageManagementClearUi::init(&services.hit_area);
  let mut storage_management_export_ui = StorageManagementExportUi::init(&services.hit_area);
  let mut storage_management_view_ui =
    StorageManagementViewUi::init(&services.hit_area, &services.table);
  let mut language_select_ui = if registry.is_empty() {
    None
  } else {
    Some(LanguageSelectUi::init(
      registry,
      &services.storage,
      &mut services.log,
      &services.hit_area,
    ))
  };
  let mut terminal_check_ui = TerminalCheckUi::init();
  let mut mods_ui = ModsUi::init(&services.hit_area);
  let mut game_list_ui = GameListUi::init(
    &services.hit_area,
    &services.text_input,
    &services.scroll_box,
  );
  let mut game_package_ui = GamePackageUi::init(
    &services.hit_area,
    &services.text_input,
    &services.scroll_box,
  );
  let mut screensaver_package_ui = ScreensaverPackageUi::init(
    &services.hit_area,
    &services.text_input,
    &services.scroll_box,
  );
  let mut about_ui = AboutUi::init();
  let mut window_size_ui = WindowSizeWarningUi::init(&services.hit_area);
  let mut game_warning_ui = GameWarningUi::init();
  let mut language_loading_ui = LanguageLoadingUi::init(&services.progress_bar, &services.time);
  let mut export_loading_ui = ExportLoadingUi::init(&services.progress_bar, &services.time);
  let mut clear_warning_ui = ClearWarningUi::init(&services.hit_area);
  let mut cover_continue_ui = CoverContinueUi::init(&services.hit_area);
  let mut export_settings_ui = ExportSettingsUi::init(&services.hit_area, &services.text_input);
  let mut screenshot_capture_ui = ScreenshotCaptureUi::init();
  let mut exit_warning_ui = ExitWarningUi::init(&services.progress_bar, &services.hit_area);
  screenshot_capture_ui.set_host_key_params(host_key_rich_text_params(&host_key_profile));
  let mut screensaver_overlay_ui = ScreensaverOverlayUi::init();
  let mut top_toolbar = TopToolbarRuntime::new(&services.progress_bar);
  let screensaver_random = services.random.create(
    &mut services.runtime_objects.random_generators,
    RandomSeed::U64(
      SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64,
    ),
  );
  let mut pending_screenshot_saves = HashMap::new();
  let mut pending_screenshot_hotkey: Option<PendingScreenshotHotkey> = None;
  let mut pending_recording_hotkey: Option<PendingHostHotkey> = None;
  let recording_profile = services
    .storage
    .read_recording_profile_or_default(&mut services.log);
  let recording_profile_revision = services.storage.recording_profile_revision();
  let mut auto_recording = AutoRecordingRuntime::new(recording_profile, recording_profile_revision);
  let mut pending_screensaver_hotkey: Option<PendingHostHotkey> = None;
  let mut pending_toolbar_hotkey: Option<PendingHostHotkey> = None;
  let mut language_loading = LanguageLoadingRuntime::default();
  let mut export_loading = ExportLoadingRuntime::default();
  let mut input_mode_scope = None;
  let mut lua_event_router = LuaEventBroker::new();
  let mut exception_countdown_elapsed = Duration::ZERO;
  let mut recording_stop_started = None;
  let mut game_warning_elapsed = Duration::ZERO;

  macro_rules! runtime_ui_context {
    ($frame:expr) => {
      RuntimeUiContext {
        home_ui: &mut home_ui,
        settings_ui: &mut settings_ui,
        display_settings_ui: &mut display_settings_ui,
        screensaver_list_ui: &mut screensaver_list_ui,
        security_settings_ui: &mut security_settings_ui,
        storage_management_ui: &mut storage_management_ui,
        storage_management_clear_ui: &mut storage_management_clear_ui,
        storage_management_export_ui: &mut storage_management_export_ui,
        storage_management_view_ui: &mut storage_management_view_ui,
        language_select_ui: language_select_ui.as_mut(),
        terminal_check_ui: &mut terminal_check_ui,
        mods_ui: &mut mods_ui,
        game_list_ui: &mut game_list_ui,
        game_package_ui: &mut game_package_ui,
        screensaver_package_ui: &mut screensaver_package_ui,
        about_ui: &mut about_ui,
        window_size_ui: &mut window_size_ui,
        game_warning_ui: &mut game_warning_ui,
        clear_warning_ui: &mut clear_warning_ui,
        cover_continue_ui: &mut cover_continue_ui,
        export_settings_ui: &mut export_settings_ui,
        screenshot_capture_ui: &mut screenshot_capture_ui,
        exit_warning_ui: &mut exit_warning_ui,
        screensaver_overlay_ui: &mut screensaver_overlay_ui,
        export_loading_ui: &mut export_loading_ui,
        language_loading_ui: &mut language_loading_ui,
        top_toolbar: &mut top_toolbar,
        language_loading: &mut language_loading,
        export_loading: &mut export_loading,
        pending_screenshot_saves: &mut pending_screenshot_saves,
        pending_screenshot_hotkey: &mut pending_screenshot_hotkey,
        pending_recording_hotkey: &mut pending_recording_hotkey,
        pending_screensaver_hotkey: &mut pending_screensaver_hotkey,
        pending_toolbar_hotkey: &mut pending_toolbar_hotkey,
        lua_events: &mut lua_event_router,
        frame: $frame,
      }
    };
  }

  if language_select_ui
    .as_ref()
    .is_some_and(LanguageSelectUi::is_first_selection)
  {
    world.state.enter_ui_node(UiNodeState::language_select());
  } else if !services
    .storage
    .is_terminal_profile_complete(&mut services.log)
  {
    world.state.enter_ui_node(UiNodeState::terminal_check());
  }
  let mut logged_ui = world.state.current_ui_kind();
  let mut logged_overlay = world.state.current_overlay_kind();

  while !world.state.is_shutdown() && !world.is_stopped() {
    if let Some(session) = &world.cli_session
      && services.game.session_token() != Some(session.token)
      && services.screensaver.session_token() != Some(session.token)
    {
      let quick = session.quick;
      world.cli_session = None;
      if quick {
        world.state.request_shutdown();
      }
    }
    if world.state.current_ui_kind() == Some(UiNodeKind::Home)
      && world.state.current_overlay_kind().is_none()
      && let Some(launch) = world.cli_launch.take()
    {
      let is_game = launch.id.package_type == tg_core_package_id::PackageType::Game;
      let token = if is_game {
        if services.storage.continue_game_save() != launch.confirmed_save {
          world.cli_error =
            Some("The continuation save changed before startup. It was preserved.".into());
          None
        } else {
          world.state.enter_ui_node(UiNodeState::game_list());
          game_list_ui.select_package_on_render(launch.id.clone());
          start_game(
            launch.id.clone(),
            None,
            launch.confirmed_save.is_some(),
            launch.debug,
            services,
            world,
          )
          .then(|| services.game.session_token())
          .flatten()
        }
      } else {
        world.state.enter_ui_node(UiNodeState::settings());
        world.state.enter_ui_node(UiNodeState::display_settings());
        world.state.enter_ui_node(UiNodeState::screensaver_list());
        screensaver_list_ui.select_package_on_render(launch.id.clone());
        let entry = services
          .storage
          .launch_profile()
          .ok()
          .filter(|profile| profile.screensaver_enabled(&launch.id))
          .and_then(|profile| {
            services.package.entry_by_id(&launch.id).map(|mut entry| {
              entry.debug = profile
                .screensaver(&launch.id)
                .map_or(profile.defaults.debug, |state| state.debug);
              entry
            })
          });
        entry
          .filter(|entry| {
            start_screensaver_session(
              services,
              world,
              &mut screensaver_overlay_ui,
              &mut lua_event_router,
              entry.clone(),
              Some(launch.debug),
            )
          })
          .and_then(|_| services.screensaver.session_token())
      };
      if let Some(token) = token {
        world.cli_session = Some(super::world::CliSession {
          token,
          quick: launch.quick,
        });
      } else {
        world.cli_error.get_or_insert_with(|| {
          format!(
            "Could not start {}. See its package log.",
            launch.id.storage_key()
          )
        });
        world.state.request_shutdown();
      }
    }
    end_finished_game_recording(services, &mut auto_recording);
    let frame = scheduler.frame_number();
    let player_limit = player_fps_limit(services);
    services.game.set_player_fps_limit(player_limit);
    services.screensaver.set_player_fps_limit(player_limit);
    if let Some(status) = services.ffmpeg.poll_once() {
      use tg_service_ffmpeg::DependencyStatus::*;
      if !matches!(status, Available | Disabled) {
        services.log.warn_message(
          LogSource::Boot,
          HostLogMessage::new(
            "log_info.ffmpeg.unavailable",
            "FFmpeg unavailable: {reason}",
          )
          .param("reason", format!("{status:?}")),
        );
      }
    }

    let host_tick = Instant::now();
    world.clock.tick();
    let frame_delta = world.clock.delta_time();
    services
      .popup
      .update_with_viewport(frame_delta, services.layout.physical_size());
    services
      .time
      .update(&mut services.runtime_objects.time, frame_delta);
    services.animation.update(
      &mut services.runtime_objects.animation,
      crate::host_engine::services::AnimationClock::Ui,
      frame_delta,
    );
    services.animation.update(
      &mut services.runtime_objects.animation,
      crate::host_engine::services::AnimationClock::Game,
      frame_delta,
    );
    let time = &services.time;
    let animation = &services.animation;
    services
      .game
      .with_objects_mut(|objects| update_lua_object_pool(objects, time, animation, frame_delta));
    services
      .screensaver
      .with_objects_mut(|objects| update_lua_object_pool(objects, time, animation, frame_delta));
    top_toolbar.update(frame_delta);

    let engine_events = with_fault_domain(HostFaultDomain::Async, || {
      services
        .engine_events
        .extend(services.async_runtime.poll_events());
      synchronize_lua_event_sessions(services, &mut lua_event_router);
      queue_lua_object_events(services, &mut lua_event_router, frame);
      drain_engine_events(
        services,
        &mut lua_event_router,
        frame,
        export_loading.task_id,
        &pending_screenshot_saves,
      )
    });

    let batch_owner = (
      world.state.current_ui_kind(),
      world.state.current_overlay_kind(),
    );
    with_fault_domain(HostFaultDomain::Input, || {
      services.input.restrict_terminal_shortcut_repeats(
        !world.state.is_game_mode() || world.state.current_overlay_kind().is_some(),
      );
      services.input.begin_frame();
      let owner = if world.state.is_game_mode() && world.state.current_overlay_kind().is_none() {
        services.game.session_token().map(|token| {
          (
            token,
            services.package.snapshot_revision(),
            services.package.bindings_revision(),
          )
        })
      } else {
        None
      };
      let reuse = owner.is_some() && owner == game_bindings_owner;
      game_bindings_owner = owner;
      let previous_bindings =
        (!reuse && world.state.is_game_mode()).then(|| services.input.key_bindings().to_vec());
      match world.state.current_overlay_kind() {
        Some(OverlayKind::WindowSizeWarning) => load_window_size_action_map(services),
        Some(OverlayKind::GameWarning) => load_game_warning_action_map(services),
        Some(OverlayKind::CoverContinue) => load_cover_continue_action_map(services),
        Some(OverlayKind::ExportSettings) => load_export_settings_action_map(services),
        Some(OverlayKind::ScreenshotCapture) => load_screenshot_capture_action_map(services),
        Some(_) => services.input.load_key_bindings(Vec::new()),
        None if reuse => {}
        None if world.state.is_game_mode() => {
          if load_game_action_map(services) {
            installed_game_bindings = services
              .game
              .session_token()
              .map(|token| (token, services.input.key_bindings().to_vec()));
          } else {
            let previous = installed_game_bindings
              .as_ref()
              .filter(|(token, _)| Some(*token) == services.game.session_token())
              .map(|(_, bindings)| bindings.clone())
              .unwrap_or_default();
            services.input.load_key_bindings(previous);
          }
        }
        None => load_current_action_map(services, world),
      }
      if previous_bindings.is_some_and(|previous| previous != services.input.key_bindings()) {
        let releases = services.game.close_input(true, false);
        queue_game_input_releases(services, &mut lua_event_router, frame, releases);
        lua_event_router.clear_pending_actions(LuaSessionKind::Game);
      }
      services.input.poll();
      if world.state.current_overlay_kind().is_some()
        || world.state.is_game_mode()
        || services.text_input.is_active()
        || services.input.is_raw_key_capture_enabled()
        || !services.input.is_focused()
        || services
          .input
          .notifications()
          .iter()
          .any(|event| matches!(event, InputNotification::Focus { gained: false }))
      {
        world.navigation_repeat.clear();
      }
    });
    if !services.package.scan_failed() {
      scan_failure_notified = false;
    } else if !scan_failure_notified
      && world.state.current_overlay_kind().is_none()
      && services.popup.view().is_none()
    {
      scan_failure_notified = services.popup.show(PopupRequest {
        text: services
          .i18n
          .get_runtime_text("home", "home.continue_scan_failed"),
        color: TextColor::Rgb {
          r: 255,
          g: 130,
          b: 85,
        },
        duration: Duration::from_secs(5),
        dismiss_on: vec![PopupDismissEvent::UiInput],
        replaceable: true,
        persistent: false,
      });
    }
    let packages_changed = engine_events
      .package
      .iter()
      .any(|e| matches!(e, PackageEvent::ScanFinished { .. }));
    if world.state.current_ui_kind() == Some(UiNodeKind::GameKeyBindings) && packages_changed {
      let profile = synchronize_key_bindings_profile(services, false);
      settings_ui
        .key_bindings_mut()
        .game_mut()
        .refresh(services.package.games(), profile);
    }
    apply_language_loading_package_events(
      &engine_events.package,
      &mut language_loading,
      &mut language_loading_ui,
      services,
      world,
    );
    apply_export_loading_events(
      &engine_events.export,
      &mut export_loading,
      &mut export_loading_ui,
      services,
      world,
    );
    if engine_events
      .screenshot
      .iter()
      .any(|e| matches!(e, ScreenshotAsyncEvent::Saved { .. }))
      || engine_events
        .video
        .iter()
        .any(|e| matches!(e, VideoAsyncEvent::Saved { .. }))
      || engine_events.export.iter().any(|e| {
        matches!(
          e,
          crate::host_engine::services::ExportAsyncEvent::Finished { .. }
        )
      })
    {
      storage_management_view_ui.invalidate_usage();
    }
    apply_screenshot_events(
      &engine_events.screenshot,
      &mut pending_screenshot_saves,
      services,
    );
    apply_video_events(&engine_events.video, services);
    update_exit_preparation(
      services,
      world,
      &pending_screenshot_saves,
      frame_delta,
      &mut exception_countdown_elapsed,
      &mut recording_stop_started,
    );
    update_game_warning(world, frame_delta, &mut game_warning_elapsed);
    if game_warning_elapsed >= Duration::from_secs(5) {
      return_from_game_warning(services, world, &mut lua_event_router);
      game_warning_elapsed = Duration::ZERO;
    }
    if world.state.is_shutdown() || world.is_stopped() {
      break;
    }

    services.input.poll_resize_events(|w, h| {
      services.layout.resize_physical(w, h);
      services.canvas.resize(w, h);
      services.canvas.request_render();
      services.presenter.request_render();
      let _ = lua_event_router.push_system(
        frame,
        LuaEventData::Resize {
          width: w,
          height: h,
        },
      );
    });

    manage_window_size_overlay(services, world);
    cancel_interrupted_capture(services, world, &mut settings_ui, packages_changed);
    if batch_owner
      != (
        world.state.current_ui_kind(),
        world.state.current_overlay_kind(),
      )
    {
      services.input.clear();
    }
    restore_input_modes_if_scope_changed(services, world, &mut input_mode_scope);
    deactivate_hidden_pools(services, world, &mut runtime_ui_context!(frame));
    if world.state.current_ui_kind() != Some(UiNodeKind::ExitWarning)
      || world.state.current_overlay_kind().is_some()
    {
      services.hit_area.deactivate(exit_warning_ui.objects_mut());
    }

    if matches!(
      world.state.closing_state(),
      Some(RuntimeClosingState::Exception { .. })
    ) {
      route_exception_exit_input(
        services,
        world,
        &exit_warning_ui,
        &mut pending_screenshot_saves,
      );
    } else {
      with_fault_domain(HostFaultDomain::Input, || {
        let mut context = runtime_ui_context!(frame);
        route_frame_input(services, world, &mut context);
      });
    }
    apply_screenshot_operation_feedback(services, &mut pending_screenshot_saves);
    apply_video_submission_feedback(services);
    apply_media_list_notices(services, &mut settings_ui);
    if let Some(fonts) = services.screenshot.take_font_preview_request() {
      submit_font_preview_png(services, fonts, &mut pending_screenshot_saves);
    }
    update_pending_host_hotkeys(
      services,
      world,
      &mut screensaver_overlay_ui,
      screensaver_random,
      &mut top_toolbar,
      &mut pending_recording_hotkey,
      &mut auto_recording,
      &mut pending_screensaver_hotkey,
      &mut pending_toolbar_hotkey,
      &mut lua_event_router,
      world.clock.delta_time(),
    );
    update_pending_screenshot_hotkey(
      services,
      world,
      &mut screenshot_capture_ui,
      &mut pending_screenshot_hotkey,
    );
    queue_lua_overlay_transitions(services, world, &mut lua_event_router, frame);
    let player_limit = player_fps_limit(services);
    services.game.set_player_fps_limit(player_limit);
    services.screensaver.set_player_fps_limit(player_limit);
    dispatch_lua_events(services, world, &mut lua_event_router);
    let dismiss_screenshot_toast = screenshot_capture_ui.take_mode_toast_dismiss_requested();
    let dismiss_screenshot_operation_toast =
      screenshot_capture_ui.take_operation_toast_dismiss_requested();
    if world.state.current_overlay_kind() == Some(OverlayKind::ScreenshotCapture) {
      if dismiss_screenshot_operation_toast {
        services
          .popup
          .dismiss(PopupDismissEvent::ScreenshotOperationInput);
      }
      if dismiss_screenshot_toast {
        services
          .popup
          .dismiss(PopupDismissEvent::ScreenshotModeInput);
      }
    }
    sync_input_method_policy(world, services);
    restore_input_modes_if_scope_changed(services, world, &mut input_mode_scope);

    if world.state.is_shutdown() || world.is_stopped() {
      break;
    }

    if !matches!(
      world.state.closing_state(),
      Some(RuntimeClosingState::Exception { .. })
    ) {
      with_fault_domain(HostFaultDomain::Ui, || {
        let mut context = runtime_ui_context!(frame);
        route_update(services, world, &mut context);
      });
      with_fault_domain(HostFaultDomain::Lua, || {
        update_lua_sessions(services, world, &mut lua_event_router, frame_delta)
      });
    }
    sync_input_method_policy(world, services);
    services
      .input_method
      .borrow_mut()
      .update(world.clock.delta_time());
    restore_input_modes_if_scope_changed(services, world, &mut input_mode_scope);
    log_host_view_changes(services, world, &mut logged_ui, &mut logged_overlay);

    if world.state.is_shutdown() || world.is_stopped() {
      break;
    }

    // A frame-rate change requested in UpdateFrame affects the next scheduling decision.
    let scheduled_owner = visible_script(services, world);
    let scheduled_limit = presentation_limit(services, world);
    let frame_deadline = with_fault_domain(HostFaultDomain::Lua, || {
      clocks.advance(services, world, &mut lua_event_router, Instant::now())
    });
    if world.state.is_shutdown() || world.is_stopped() {
      break;
    }
    end_finished_game_recording(services, &mut auto_recording);
    let next_update = [
      services.game.time_until_update(),
      services.screensaver.time_until_update(),
    ]
    .into_iter()
    .flatten()
    .min()
    .map(|wait| host_tick + wait)
    .into_iter()
    .chain(frame_deadline)
    .min();
    let owner = visible_script(services, world);
    let view = (
      world.state.current_ui_kind(),
      world.state.current_overlay_kind(),
      owner,
      services.layout.physical_size(),
      services.storage.display_settings_profile().top_toolbar,
    );
    if previous_owner != owner {
      services.game.reset_frame_samples();
      services.screensaver.reset_frame_samples();
      scheduler.reset();
      previous_owner = owner;
    }

    let limit = if owner == scheduled_owner {
      scheduled_limit
    } else {
      presentation_limit(services, world)
    };
    let now = Instant::now();
    let view_changed = previous_view != Some(view);
    if !view_changed
      && scheduler
        .deadline(limit)
        .is_some_and(|deadline| now < deadline)
    {
      let force = services.canvas.take_render_requested();
      let cursor = cursor_when_terminal_focused(previous_cursor, services.input.is_focused());
      with_fault_domain(HostFaultDomain::Render, || {
        services
          .presenter
          .redraw_cached(&mut services.terminal, force, cursor)
          .unwrap_or_else(|error| panic!("cached frame presentation failed: {error}"));
      });
      wait_for_host_work(&scheduler, limit, next_update);
      continue;
    }
    if view_changed {
      previous_view = Some(view);
    }
    scheduler.begin(now, limit);
    let frame = scheduler.frame_number();
    lua_event_router.set_current_frame(frame);
    services.canvas.begin_frame(&services.layout);
    render_lua_session(services, world, &mut lua_event_router, owner);
    services.previous_lua_frame = [
      services.game.take_frame_stats(),
      services.screensaver.take_frame_stats(),
    ];

    let input_cursor =
      if let Some(ExitWarningMode::Exception { seconds_left }) = exit_warning_mode(world) {
        let video_progress = video_exit_progress(services);
        exit_warning_ui.render(
          &mut services.render,
          &mut services.canvas,
          &services.layout,
          &services.i18n,
          &services.progress_bar,
          &services.hit_area,
          ExitWarningMode::Exception { seconds_left },
          screenshot_exit_progress(&pending_screenshot_saves),
          video_progress,
        );
        None
      } else {
        let mut context = runtime_ui_context!(frame);
        route_render(
          services,
          world,
          &mut context,
          game_warning_seconds_left(game_warning_elapsed),
        )
      };
    previous_cursor = input_cursor;
    let input_cursor = cursor_when_terminal_focused(input_cursor, services.input.is_focused());
    let overlay = world.state.current_overlay_kind();
    if !screenshot_capture_ui.is_guide_visible()
      || !world.state.runtime().is_some_and(|runtime| {
        runtime
          .overlays()
          .get(OverlayKind::ScreenshotCapture)
          .is_some()
      })
    {
      services
        .popup
        .clear_source(ScreenshotCaptureUi::GUIDE_SOURCE);
    } else if overlay == Some(OverlayKind::ScreenshotCapture) {
      services
        .popup
        .resume_source(ScreenshotCaptureUi::GUIDE_SOURCE);
    } else {
      services
        .popup
        .suspend_source(ScreenshotCaptureUi::GUIDE_SOURCE);
    }
    if world.state.current_ui_kind() == Some(UiNodeKind::Home) && overlay.is_none() {
      services.popup.resume_source(CONTINUE_POPUP_SOURCE);
    } else {
      services.popup.suspend_source(CONTINUE_POPUP_SOURCE);
    }
    let popup_layout = services.popup.layout(services.layout.physical_size());
    let capture_allowed = overlay != Some(OverlayKind::ScreenshotCapture);
    let capture_without_popups = (capture_allowed && !popup_layout.items.is_empty())
      .then(|| services.compositor.compose(&services.canvas));
    draw_popup(services, popup_layout);
    let text_force_redraw = services.canvas.take_render_requested();
    let composed = services.compositor.compose(&services.canvas);
    let presented = with_fault_domain(HostFaultDomain::Render, || {
      services
        .presenter
        .present(
          &composed,
          &mut services.terminal,
          text_force_redraw,
          input_cursor,
        )
        .unwrap_or_else(|error| panic!("frame presentation failed: {error}"));
      true
    });
    if presented {
      if capture_allowed {
        services
          .screenshot
          .remember_presented_frame(capture_without_popups.unwrap_or_else(|| composed.clone()));
      }
      end_finished_game_recording(services, &mut auto_recording);
      services.recording.capture_presented_frame(&composed);
      top_toolbar.record_frame();
      if world.state.closing_state().is_none() {
        let presented_game = owner.filter(|token| {
          token.kind == LuaSessionKind::Game && Some(*token) == services.game.session_token()
        });
        update_auto_recording(services, &mut auto_recording, presented_game);
      }
    }

    if presented && services.terminal.is_active() && visible_script(services, world) == owner {
      let completed = Instant::now();
      match owner.map(|token| token.kind) {
        Some(LuaSessionKind::Game) => services.game.record_presented_frame(completed),
        Some(LuaSessionKind::Screensaver) => services.screensaver.record_presented_frame(completed),
        None => {}
      }
    }
    wait_for_host_work(&scheduler, presentation_limit(services, world), next_update);
  }

  // Detach broker task ownership and request cancellation before shutdown waits for work whose
  // Lua session no longer receives completion.

  lua_event_router.synchronize_sessions(None, None);
  services
    .async_runtime
    .cancel_tasks(lua_event_router.take_orphaned_tasks());
  for audio_id in lua_event_router.take_orphaned_audio() {
    let _ = services.audio.remove_owned(audio_id);
  }

  if matches!(
    services.recording.state(),
    RecordingState::Recording | RecordingState::Paused
  ) {
    let _ = stop_recording(services);
  }

  services.log.info_message(
    LogSource::Runtime,
    HostLogMessage::new(
      "log_info.runtime.stopped",
      "Runtime event loop stopped with exit mode {mode}.",
    )
    .param("mode", "shutdown-requested"),
  );

  ExitState::new()
}

fn log_host_view_changes(
  services: &mut EngineServices,
  world: &RuntimeWorld,
  logged_ui: &mut Option<UiNodeKind>,
  logged_overlay: &mut Option<OverlayKind>,
) {
  let current_ui = world.state.current_ui_kind();
  if current_ui != *logged_ui {
    services.log.info_message(
      LogSource::Ui,
      HostLogMessage::new(
        "log_info.ui.changed",
        "Host UI changed from {from} to {to}.",
      )
      .param("from", format_optional_state(*logged_ui))
      .param("to", format_optional_state(current_ui)),
    );
    *logged_ui = current_ui;
  }

  let current_overlay = world.state.current_overlay_kind();
  if current_overlay != *logged_overlay {
    services.log.info_message(
      LogSource::Overlay,
      HostLogMessage::new(
        "log_info.overlay.changed",
        "Overlay state changed from {from} to {to}.",
      )
      .param("from", format_optional_state(*logged_overlay))
      .param("to", format_optional_state(current_overlay)),
    );
    *logged_overlay = current_overlay;
  }
}

fn format_optional_state<T: std::fmt::Debug>(state: Option<T>) -> String {
  state.map_or_else(|| "none".to_string(), |value| format!("{value:?}"))
}

/// Run the bounded exceptional-exit display before returning shutdown context.
///
/// # Panics
///
/// Panic when the exceptional-exit page cannot be presented to the terminal.
pub fn run_exception(services: &mut EngineServices, world: &mut RuntimeWorld) -> ExitState {
  if !world.state.is_runtime() {
    world.state.enter_runtime();
  }
  world.state.request_exception_shutdown();
  services.input.clear();
  load_exit_warning_action_map(services, false);

  let mut ui = ExitWarningUi::init(&services.progress_bar, &services.hit_area);
  let mut scheduler = FrameScheduler::default();
  let mut remaining: u8 = 3;
  let mut elapsed = Duration::ZERO;

  let deadline = std::time::Instant::now() + Duration::from_secs(3);
  while remaining > 0 && !world.state.is_shutdown() && std::time::Instant::now() < deadline {
    scheduler.begin(Instant::now(), Some(30));
    world.clock.tick();
    let delta = world.clock.delta_time();
    elapsed = elapsed.saturating_add(delta);
    let elapsed_seconds = elapsed.as_secs().min(u8::MAX as u64) as u8;
    if elapsed_seconds > 0 {
      elapsed = elapsed.saturating_sub(Duration::from_secs(elapsed_seconds as u64));
      remaining = remaining.saturating_sub(elapsed_seconds);
      world
        .state
        .set_closing_state(RuntimeClosingState::Exception {
          seconds_left: remaining,
        });
    }

    services.input.begin_frame();
    services.input.poll();
    services.input.poll_resize_events(|width, height| {
      services.layout.resize_physical(width, height);
      services.canvas.resize(width, height);
      services.canvas.request_render();
      services.presenter.request_render();
    });
    services.input.dispatch_action_events(&mut services.log);
    let exit_now = std::iter::from_fn(|| services.input.next_action_event()).any(|event| {
      ui.handle_event(
        ExitWarningMode::Exception {
          seconds_left: remaining,
        },
        &UiEvent::Action(event),
      ) == Some(ExitWarningCommand::ExitNow)
    });
    if exit_now || remaining == 0 {
      world.state.enter_shutdown();
      break;
    }

    services.canvas.begin_frame(&services.layout);
    ui.render(
      &mut services.render,
      &mut services.canvas,
      &services.layout,
      &services.i18n,
      &services.progress_bar,
      &services.hit_area,
      ExitWarningMode::Exception {
        seconds_left: remaining,
      },
      None,
      None,
    );
    let force_redraw = services.canvas.take_render_requested();
    let composed = services.compositor.compose(&services.canvas);
    if let Err(error) =
      services
        .presenter
        .present(&composed, &mut services.terminal, force_redraw, None)
    {
      panic!("exception page presentation failed: {error}");
    }
    if let Some(deadline) = scheduler.deadline(Some(30)) {
      std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
    }
  }

  world.state.enter_shutdown();
  ExitState::new()
}

fn sync_input_method_policy(world: &RuntimeWorld, services: &mut EngineServices) {
  let unrestricted_game = world.state.is_game_mode()
    && world.state.current_overlay_kind().is_none()
    && !services.game.input_method_locked();
  let policy = input_method_policy(
    &services.input,
    services.text_input.is_active(),
    unrestricted_game,
  );
  let _ = services.input_method.borrow_mut().set_policy(policy);
}

fn input_method_policy(
  input: &crate::host_engine::services::InputService,
  text_input_active: bool,
  unrestricted_game: bool,
) -> ImPolicy {
  if !input.has_confirmed_focus() || text_input_active || unrestricted_game {
    ImPolicy::Free
  } else {
    ImPolicy::ForceAscii
  }
}

fn cursor_when_terminal_focused(
  cursor: Option<(u16, u16)>,
  terminal_focused: bool,
) -> Option<(u16, u16)> {
  if terminal_focused { cursor } else { None }
}

fn update_exit_preparation(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  pending_images: &HashMap<TaskId, PendingScreenshotSave>,
  delta: Duration,
  exception_elapsed: &mut Duration,
  recording_stop_started: &mut Option<std::time::Instant>,
) {
  if matches!(
    world.state.closing_state(),
    Some(RuntimeClosingState::Requested)
  ) {
    if matches!(
      services.recording.state(),
      RecordingState::Recording | RecordingState::Paused
    ) {
      let _ = stop_recording(services);
    }
    if services.recording.state() != RecordingState::Stopped {
      let started = recording_stop_started.get_or_insert_with(std::time::Instant::now);
      if started.elapsed() < Duration::from_secs(3) {
        return;
      }
      services.important_write_failed = true;
      services.log.warn_operation_failed(
        LogSource::Runtime,
        "finalize_recording",
        "shutdown",
        "recording did not finish within 3 seconds",
      );
    }
  } else {
    *recording_stop_started = None;
  }
  let exports_active = !pending_images.is_empty() || services.video.active_export_count() > 0;
  match world.state.closing_state() {
    Some(RuntimeClosingState::Requested) => {
      if !exports_active {
        finish_runtime_exit(world);
      } else {
        world
          .state
          .set_closing_state(RuntimeClosingState::ExportWarning);
        world.state.enter_ui_node(UiNodeState::exit_warning());
        load_exit_warning_action_map(services, false);
        services.input.clear();
      }
    }
    Some(RuntimeClosingState::WaitingForExports) if !exports_active => {
      finish_runtime_exit(world);
    }
    Some(RuntimeClosingState::Stopping { .. }) => {
      finish_runtime_exit(world);
    }
    Some(RuntimeClosingState::Exception { seconds_left }) => {
      *exception_elapsed = exception_elapsed.saturating_add(delta);
      let elapsed_seconds = exception_elapsed.as_secs().min(u8::MAX as u64) as u8;
      if elapsed_seconds == 0 {
        return;
      }
      *exception_elapsed =
        exception_elapsed.saturating_sub(Duration::from_secs(elapsed_seconds as u64));
      let seconds_left = seconds_left.saturating_sub(elapsed_seconds);
      if seconds_left == 0 {
        finish_runtime_exit(world);
      } else {
        world
          .state
          .set_closing_state(RuntimeClosingState::Exception { seconds_left });
      }
    }
    _ => {
      *exception_elapsed = Duration::ZERO;
    }
  }
}

fn route_exception_exit_input(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  ui: &ExitWarningUi,
  pending_images: &mut HashMap<TaskId, PendingScreenshotSave>,
) {
  let Some(mode) = exit_warning_mode(world) else {
    return;
  };
  load_exit_warning_action_map(services, false);
  services.input.dispatch_action_events(&mut services.log);
  let command = std::iter::from_fn(|| services.input.next_action_event())
    .find_map(|event| ui.handle_event(mode, &UiEvent::Action(event)));
  let Some(command) = command else { return };
  apply_exit_warning_command(command, services, world, pending_images);
}

fn apply_exit_warning_command(
  command: ExitWarningCommand,
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  pending_images: &mut HashMap<TaskId, PendingScreenshotSave>,
) {
  match command {
    ExitWarningCommand::WaitForExports => {
      world
        .state
        .set_closing_state(RuntimeClosingState::WaitingForExports);
      load_exit_warning_action_map(services, true);
      services.input.clear();
    }
    ExitWarningCommand::Back => {
      world.state.cancel_shutdown_request();
      if world.state.current_ui_kind() == Some(UiNodeKind::ExitWarning) {
        let _ = world.state.pop_ui_node();
      }
      load_current_action_map(services, world);
      services.input.clear();
    }
    ExitWarningCommand::ExitNow => {
      let waiting_for_exports = matches!(
        world.state.closing_state(),
        Some(RuntimeClosingState::WaitingForExports)
      );
      let show_stopping_popup = matches!(
        world.state.closing_state(),
        Some(RuntimeClosingState::ExportWarning | RuntimeClosingState::WaitingForExports)
      );
      services
        .async_runtime
        .cancel_tasks(pending_images.keys().copied());
      services
        .async_runtime
        .cancel_tasks(services.video.active_task_ids());
      pending_images.clear();
      if show_stopping_popup {
        services.popup.clear();
        services.popup.show(PopupRequest {
          text: services
            .i18n
            .get_runtime_text("exit_warning", "exit_warning.stop.tip.export.stopping"),
          color: TextColor::Rgb {
            r: 255,
            g: 76,
            b: 76,
          },
          duration: Duration::ZERO,
          dismiss_on: Vec::new(),
          replaceable: false,
          persistent: true,
        });
        world
          .state
          .set_closing_state(RuntimeClosingState::Stopping {
            waiting_for_exports,
          });
        services.input.clear();
      } else {
        finish_runtime_exit(world);
      }
    }
  }
}

fn finish_runtime_exit(world: &mut RuntimeWorld) {
  world.state.enter_shutdown();
  set_crash_phase(world.state.crash_phase());
}

fn exit_warning_mode(world: &RuntimeWorld) -> Option<ExitWarningMode> {
  match world.state.closing_state()? {
    RuntimeClosingState::Requested => None,
    RuntimeClosingState::ExportWarning => Some(ExitWarningMode::ExportWarning),
    RuntimeClosingState::WaitingForExports => Some(ExitWarningMode::WaitingForExports),
    RuntimeClosingState::Stopping {
      waiting_for_exports,
    } => Some(if waiting_for_exports {
      ExitWarningMode::WaitingForExports
    } else {
      ExitWarningMode::ExportWarning
    }),
    RuntimeClosingState::Exception { seconds_left } => {
      Some(ExitWarningMode::Exception { seconds_left })
    }
  }
}

fn screenshot_exit_progress(
  pending: &HashMap<TaskId, PendingScreenshotSave>,
) -> Option<(usize, f32)> {
  let progress = pending
    .iter()
    .min_by_key(|(task_id, _)| task_id.0)
    .map(|(_, task)| task.progress)
    .unwrap_or(0.0);
  (!pending.is_empty()).then_some((pending.len(), progress))
}

fn video_exit_progress(services: &EngineServices) -> Option<(usize, f32)> {
  let count = services.video.active_export_count();
  (count > 0).then(|| {
    (
      count,
      services
        .video
        .first_active_progress()
        .map(|progress| progress.ratio)
        .unwrap_or(0.0),
    )
  })
}

fn apply_screenshot_events(
  events: &[ScreenshotAsyncEvent],
  pending: &mut HashMap<TaskId, PendingScreenshotSave>,
  services: &mut EngineServices,
) {
  for event in events {
    if let ScreenshotAsyncEvent::Progress {
      task_id,
      completed_rows,
      total_rows,
    } = event
    {
      if let Some(save) = pending.get_mut(task_id) {
        save.progress = if *total_rows == 0 {
          1.0
        } else {
          *completed_rows as f32 / *total_rows as f32
        };
      }
      continue;
    }
    let (task_id, save) = match event {
      ScreenshotAsyncEvent::Saved { task_id, .. } => (*task_id, ScreenshotSaveState::Succeeded),
      ScreenshotAsyncEvent::Failed { task_id, .. } => (*task_id, ScreenshotSaveState::Failed),
      ScreenshotAsyncEvent::Progress { .. } => unreachable!(),
    };
    if pending.remove(&task_id).is_none() {
      continue;
    }
    show_popup(
      services,
      ScreenshotModeToastKind::Operation {
        copy_succeeded: None,
        save: Some(save),
      },
    );
  }
}

fn apply_video_events(events: &[VideoAsyncEvent], services: &mut EngineServices) {
  for event in events {
    let state = match event {
      VideoAsyncEvent::Preparing { .. } => Some(VideoExportToastState::Loading),
      VideoAsyncEvent::Saved {
        audio_omitted,
        fallback_reason,
        ..
      } => Some(if *audio_omitted {
        use tg_service_ffmpeg::DependencyStatus;
        use tg_service_video::VideoFallbackReason;

        let key = match fallback_reason {
          Some(VideoFallbackReason::FfmpegUnavailable {
            status: Some(DependencyStatus::Disabled),
          }) => "recording.mode.export.audio_omitted_disabled",
          Some(VideoFallbackReason::FfmpegUnavailable { .. }) => {
            "recording.mode.export.audio_omitted_unavailable"
          }
          Some(VideoFallbackReason::AacEncoderUnavailable) => {
            "recording.mode.export.audio_omitted_aac"
          }
          Some(VideoFallbackReason::NoUsableVideoEncoder { .. }) => {
            "recording.mode.export.audio_omitted_h264"
          }
          Some(VideoFallbackReason::ExternalEncodeFailed { .. }) => {
            "recording.mode.export.audio_omitted_encode"
          }
          None => "recording.mode.export.audio_omitted",
        };
        VideoExportToastState::AudioOmitted(key)
      } else {
        VideoExportToastState::Succeeded
      }),
      VideoAsyncEvent::Failed {
        stage, diagnostics, ..
      } => Some(if *stage == VideoExportStage::Audio {
        if diagnostics.audio_sidecar_present == Some(false) {
          VideoExportToastState::AudioMissing
        } else {
          VideoExportToastState::AudioFailed
        }
      } else {
        VideoExportToastState::Failed
      }),
      VideoAsyncEvent::Progress { .. }
      | VideoAsyncEvent::Finalizing { .. }
      | VideoAsyncEvent::Encoder { .. } => None,
    };
    if let Some(state) = state {
      show_popup(services, ScreenshotModeToastKind::VideoExport(state));
    }
  }
}

fn apply_video_submission_feedback(services: &mut EngineServices) {
  let Some(submitted) = services.video.take_submission_feedback() else {
    return;
  };
  show_popup(
    services,
    ScreenshotModeToastKind::VideoExport(if submitted {
      VideoExportToastState::Loading
    } else {
      VideoExportToastState::Failed
    }),
  );
}

fn apply_screenshot_operation_feedback(
  services: &mut EngineServices,
  pending: &mut HashMap<TaskId, PendingScreenshotSave>,
) {
  let Some(feedback) = services.screenshot.take_operation_feedback() else {
    return;
  };
  if let Some(task_id) = feedback.save_task {
    pending.insert(task_id, PendingScreenshotSave { progress: 0.0 });
  }
  show_popup(
    services,
    ScreenshotModeToastKind::Operation {
      copy_succeeded: feedback.copy_succeeded,
      save: feedback.save_task.map(|_| ScreenshotSaveState::Loading),
    },
  );
}

fn draw_popup(services: &mut EngineServices, layout: tg_service_popup::PopupFrameLayout) {
  for popup in layout.items {
    let rect = popup.frame_rect;
    if popup.bordered {
      services.render.draw_top_border_rect(
        &mut services.canvas,
        rect.x,
        rect.y,
        rect.width,
        rect.height,
        &BorderStyle::Circle,
        popup.border_color,
        popup.background.clone(),
        popup.background,
        None,
      );
    } else if let Some(background) = popup.background {
      let mut fill = DrawTextParams {
        x: rect.x,
        text: " ".repeat(usize::from(rect.width)),
        bg: Some(background),
        ..Default::default()
      };
      for y in rect.y..rect.y + rect.height {
        fill.y = y;
        services.canvas.top_text(&fill);
      }
    }
    for line in popup.lines {
      services.canvas.top_layout_line(line.x, line.y, &line.line);
    }
  }
}

fn popup_color(kind: ScreenshotModeToastKind) -> TextColor {
  match kind {
    ScreenshotModeToastKind::Enter => TextColor::Rgb {
      r: 95,
      g: 215,
      b: 105,
    },
    ScreenshotModeToastKind::Exit => TextColor::Rgb {
      r: 255,
      g: 76,
      b: 76,
    },
    ScreenshotModeToastKind::MediaRename { .. } => TextColor::Rgb {
      r: 255,
      g: 76,
      b: 76,
    },
    ScreenshotModeToastKind::Operation {
      copy_succeeded,
      save,
    } => {
      if copy_succeeded == Some(false)
        || matches!(
          save,
          Some(
            ScreenshotSaveState::Failed
              | ScreenshotSaveState::HistoryFailed
              | ScreenshotSaveState::Rejected
          )
        )
      {
        TextColor::Rgb {
          r: 255,
          g: 76,
          b: 76,
        }
      } else if save == Some(ScreenshotSaveState::Loading) {
        TextColor::Rgb {
          r: 249,
          g: 232,
          b: 147,
        }
      } else {
        TextColor::Rgb {
          r: 95,
          g: 215,
          b: 105,
        }
      }
    }
    ScreenshotModeToastKind::VideoExport(state) => match state {
      VideoExportToastState::Loading => TextColor::Rgb {
        r: 249,
        g: 232,
        b: 147,
      },
      VideoExportToastState::Succeeded => TextColor::Rgb {
        r: 95,
        g: 215,
        b: 105,
      },
      VideoExportToastState::AudioOmitted(_)
      | VideoExportToastState::Failed
      | VideoExportToastState::AudioFailed
      | VideoExportToastState::AudioMissing => TextColor::Rgb {
        r: 255,
        g: 76,
        b: 76,
      },
    },
  }
}

fn show_popup(services: &mut EngineServices, kind: ScreenshotModeToastKind) {
  let duration = match kind {
    ScreenshotModeToastKind::Enter | ScreenshotModeToastKind::Exit => Duration::from_secs(3),
    ScreenshotModeToastKind::MediaRename { .. }
    | ScreenshotModeToastKind::Operation { .. }
    | ScreenshotModeToastKind::VideoExport(_) => Duration::from_secs(2),
  };
  let dismiss_on = match kind {
    ScreenshotModeToastKind::Enter | ScreenshotModeToastKind::Exit => {
      vec![PopupDismissEvent::ScreenshotModeInput]
    }
    ScreenshotModeToastKind::Operation { .. } => {
      vec![PopupDismissEvent::ScreenshotOperationInput]
    }
    ScreenshotModeToastKind::MediaRename { .. } => {
      vec![PopupDismissEvent::MediaRenameResolved]
    }
    ScreenshotModeToastKind::VideoExport(_) => Vec::new(),
  };
  let popup = PopupSpec::plain(screenshot_toast_text(services, kind), popup_color(kind))
    .with_lifetime(duration, false)
    .with_dismiss(dismiss_on, tg_service_popup::CONDITIONAL_DISMISS_DELAY);
  let popup = match kind {
    ScreenshotModeToastKind::Enter | ScreenshotModeToastKind::Exit => popup
      .with_policy(PopupPriority::High, true)
      .with_dedup_key("screenshot-mode"),
    ScreenshotModeToastKind::Operation { .. } => popup.with_dedup_key("screenshot-operation"),
    ScreenshotModeToastKind::VideoExport(_) => popup.with_dedup_key("video-export"),
    ScreenshotModeToastKind::MediaRename { .. } => popup.with_dedup_key("media-rename"),
  };
  services.popup.enqueue(popup);
}

fn screenshot_toast_text(services: &EngineServices, kind: ScreenshotModeToastKind) -> String {
  let text = |key| services.i18n.get_runtime_text("screenshot", key);
  match kind {
    ScreenshotModeToastKind::Enter => text("screenshot.mode.enter"),
    ScreenshotModeToastKind::Exit => text("screenshot.mode.exit"),
    ScreenshotModeToastKind::MediaRename { namespace, error } => services.i18n.get_runtime_text(
      namespace,
      &format!(
        "{namespace}.modify.{}",
        match error {
          MediaRenameError::Invalid => "invalid",
          MediaRenameError::Duplicate => "duplicate",
        }
      ),
    ),
    ScreenshotModeToastKind::Operation {
      copy_succeeded,
      save,
    } => {
      let mut parts = Vec::new();
      if let Some(succeeded) = copy_succeeded {
        parts.push(text(if succeeded {
          "screenshot.mode.copy.success"
        } else {
          "screenshot.mode.copy.failed"
        }));
      }
      if let Some(state) = save {
        parts.push(text(match state {
          ScreenshotSaveState::HistorySaved => "screenshot.mode.history.saved",
          ScreenshotSaveState::HistoryFailed => "screenshot.mode.history.failed",
          ScreenshotSaveState::Rejected => "screenshot.mode.save_png.rejected",
          ScreenshotSaveState::Loading => "screenshot.mode.save_png.loading",
          ScreenshotSaveState::Succeeded => "screenshot.mode.save_png.success",
          ScreenshotSaveState::Failed => "screenshot.mode.save_png.failed",
        }));
      }
      parts.join(" / ")
    }
    ScreenshotModeToastKind::VideoExport(state) => services.i18n.get_runtime_text(
      "recording",
      match state {
        VideoExportToastState::Loading => "recording.mode.export.loading",
        VideoExportToastState::Succeeded => "recording.mode.export.success",
        VideoExportToastState::Failed => "recording.mode.export.failed",
        VideoExportToastState::AudioOmitted(key) => key,
        VideoExportToastState::AudioFailed => "recording.mode.export.audio_failed",
        VideoExportToastState::AudioMissing => "recording.mode.export.audio_missing",
      },
    ),
  }
}

fn apply_media_list_notices(services: &mut EngineServices, settings_ui: &mut SettingsUi) {
  let screenshot = settings_ui
    .screenshot_recording_mut()
    .screenshot_list_mut()
    .take_notice();
  let recording = settings_ui
    .screenshot_recording_mut()
    .recording_list_mut()
    .take_notice();
  for notice in [screenshot, recording].into_iter().flatten() {
    match notice {
      MediaListNotice::RenameError { namespace, error } => {
        show_popup(
          services,
          ScreenshotModeToastKind::MediaRename { namespace, error },
        );
      }
      MediaListNotice::ClearRenameError => {
        services
          .popup
          .dismiss(PopupDismissEvent::MediaRenameResolved);
      }
    }
  }
}

fn cancel_interrupted_capture(
  services: &mut EngineServices,
  world: &RuntimeWorld,
  settings: &mut SettingsUi,
  rescanned: bool,
) {
  let interrupted = rescanned
    || world.state.current_overlay_kind().is_some()
    || !services.input.is_focused()
    || services
      .input
      .notifications()
      .iter()
      .any(|event| matches!(event, InputNotification::Focus { gained: false }));
  let page = world.state.current_ui_kind();
  let bindings = settings.key_bindings_mut();
  let global = (interrupted || page != Some(UiNodeKind::GlobalKeyBindings))
    && bindings.global_mut().cancel_capture();
  let game = (interrupted || page != Some(UiNodeKind::GameKeyBindings))
    && bindings.game_mut().cancel_capture();
  if global || game {
    services.input.take_raw_key_events();
    services.input.clear();
    apply_input_mode_policy(services, input_mode_policy(world));
    services.canvas.request_render();
  }
}

fn restore_input_modes_if_scope_changed(
  services: &mut EngineServices,
  world: &RuntimeWorld,
  previous: &mut Option<InputModeScope>,
) {
  let current = InputModeScope {
    overlay: world.state.current_overlay_kind(),
    ui_path: world.state.current_ui_path_kinds(),
  };
  if previous.as_ref() == Some(&current) {
    return;
  }
  apply_input_mode_policy(services, input_mode_policy(world));
  *previous = Some(current);
}

fn input_mode_policy(world: &RuntimeWorld) -> InputModePolicy {
  match world.state.current_overlay_kind() {
    Some(OverlayKind::ClearWarning) => InputModePolicy::clear_warning(),
    Some(OverlayKind::ScreenshotCapture) => InputModePolicy::screenshot_overlay(),
    _ => InputModePolicy::normal(),
  }
}

fn apply_input_mode_policy(services: &mut EngineServices, policy: InputModePolicy) {
  if policy.action_map_dispatch {
    let _ = services.input.enable_action_map_dispatch();
  } else {
    let _ = services.input.disable_action_map_dispatch();
  }

  if policy.raw_key_capture {
    let _ = services.input.enable_raw_key_capture();
  } else {
    let _ = services.input.disable_raw_key_capture();
  }
}

fn route_frame_input(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  context: &mut RuntimeUiContext<'_>,
) {
  let RuntimeUiContext {
    settings_ui,
    display_settings_ui,
    game_warning_ui,
    export_settings_ui,
    screenshot_capture_ui,
    exit_warning_ui,
    pending_screenshot_saves,
    pending_screenshot_hotkey,
    pending_recording_hotkey,
    pending_screensaver_hotkey,
    pending_toolbar_hotkey,
    frame,
    ..
  } = context;
  for event in services.input.drain_system_event_observations(128) {
    let data = match event {
      SystemEvent::Focus(_) => None,
      SystemEvent::Resize(event) => Some(LuaEventData::Resize {
        width: event.width,
        height: event.height,
      }),
      SystemEvent::Mouse(_) | SystemEvent::TerminalKey(_) => None,
    };
    if let Some(data) = data
      && let Err(error) = context.lua_events.push_system(*frame, data)
    {
      log_lua_enqueue_error(services, error);
    }
  }

  // Snapshot input ownership before executing host behavior; callbacks run after host routing.
  let accepts_game_keyboard = services.input.has_confirmed_focus()
    && world.state.is_game_mode()
    && world.state.current_overlay_kind().is_none()
    && !services.text_input.is_active();
  let notifications = services.input.notifications().to_vec();
  for notification in notifications.iter().cloned() {
    let data = match notification {
      InputNotification::TerminalKey(_) => None,
      InputNotification::Text { text } => Some(LuaEventData::Input { text }),
      InputNotification::Key { key, state } => Some(LuaEventData::Key {
        key: crate::host_engine::services::key_token(key),
        state: LuaActionState::from(state),
      }),
      InputNotification::Action { system: true, .. } => None,
      InputNotification::Action {
        event,
        system: false,
      } => Some(LuaEventData::Action {
        action: event.action,
        state: LuaActionState::from(event.state),
      }),
      InputNotification::Focus { gained } => {
        if !gained {
          services
            .game
            .with_objects_mut(|objects| services.hit_area.deactivate(objects.ui_mut()));
          let releases = services.game.focus_lost_input();
          queue_game_input_releases(services, context.lua_events, *frame, releases);
          context
            .lua_events
            .clear_pending_interactive(LuaSessionKind::Game);
        }
        if let Err(error) = context
          .lua_events
          .push_system(*frame, LuaEventData::Focus { gained })
        {
          log_lua_enqueue_error(services, error);
        }
        None
      }
    };
    if accepts_game_keyboard
      && let Some(data) = data
      && let Some(token) = services.game.session_token()
      && let Some(generation) = services.game.input_generation(&data)
    {
      let route = LuaEventRoute::Input { generation };
      if let Err(error) = context.lua_events.push_owned(token, *frame, data, route) {
        log_lua_enqueue_error(services, error);
      }
    }
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::ScreenshotCapture) {
    load_screenshot_capture_action_map(services);
  }
  if world.state.current_overlay_kind().is_none() {
    let capture_finished = match world.state.current_ui_kind() {
      Some(UiNodeKind::GlobalKeyBindings)
        if settings_ui.key_bindings_mut().global_mut().is_capturing() =>
      {
        Some(
          settings_ui
            .key_bindings_mut()
            .global_mut()
            .handle_raw_key_events(&mut services.input, world.clock.delta_time()),
        )
      }
      Some(UiNodeKind::GameKeyBindings)
        if settings_ui.key_bindings_mut().game_mut().is_capturing() =>
      {
        Some(
          settings_ui
            .key_bindings_mut()
            .game_mut()
            .handle_raw_key_events(&mut services.input, world.clock.delta_time()),
        )
      }
      _ => None,
    };
    if let Some(finished) = capture_finished {
      if finished {
        services.canvas.request_render();
        let _ = services.input.disable_raw_key_capture();
      }
      // Binding capture owns raw key events and must not trigger host shortcuts or page actions.

      services.input.clear();
      let _ = services.input.drain_system_events();
      return;
    }
    if matches!(
      world.state.current_ui_kind(),
      Some(UiNodeKind::GlobalKeyBindings | UiNodeKind::GameKeyBindings)
    ) {
      let _ = services.input.take_raw_key_events();
    }
  }
  let host_actions = services.input.collect_action_events();
  let owner = (
    world.state.current_ui_kind(),
    world.state.current_overlay_kind(),
  );
  let mut ordinary_input_valid = true;
  for batch in host_action_batches(services.input.notifications()) {
    let chord_flags = HostChordFlags::new(&batch);
    for event in batch {
      let events = std::slice::from_ref(&event);
      let _ = handle_screenshot_hotkey(
        services,
        world,
        screenshot_capture_ui,
        pending_screenshot_saves,
        pending_screenshot_hotkey,
        events,
      );
      if chord_flags.allows(&event.action) {
        let _ = handle_host_chord_input(
          services,
          world,
          display_settings_ui,
          pending_recording_hotkey,
          pending_screensaver_hotkey,
          pending_toolbar_hotkey,
          events,
        );
      }
      let _ = handle_host_key_action(&event.action, event.state, world);
      if world.state.is_shutdown() {
        services.input.clear();
        context
          .lua_events
          .clear_pending_interactive(LuaSessionKind::Game);
        return;
      }
      if owner
        != (
          world.state.current_ui_kind(),
          world.state.current_overlay_kind(),
        )
      {
        // Host matches remain valid; the old page/game must not receive the rest of this batch.
        ordinary_input_valid = false;
        services.input.clear();
      }
    }
  }

  if !ordinary_input_valid {
    return;
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::WindowSizeWarning) {
    let screensaver_was_active = services.screensaver.is_active();
    let game_was_active = services.game.is_active();
    load_window_size_action_map(services);
    services.input.dispatch_action_events(&mut services.log);
    route_input_events(services, world, &mut context.page_context());
    if screensaver_was_active
      && world
        .state
        .runtime()
        .is_none_or(|runtime| runtime.overlays().get(OverlayKind::Screensaver).is_none())
    {
      if let Some(id) = services.screensaver.stop() {
        services.log.close_session(id);
      }
      synchronize_lua_event_sessions(services, context.lua_events);
    }
    if game_was_active && world.state.is_host_mode() {
      if let Some(id) = services.game.stop() {
        services.log.close_session(id);
      }
      synchronize_lua_event_sessions(services, context.lua_events);
    }
  } else if world.state.current_overlay_kind() == Some(OverlayKind::GameWarning) {
    load_game_warning_action_map(services);
    services.input.dispatch_action_events(&mut services.log);
    while let Some(event) = services.input.next_action_event() {
      if let Some(GameWarningCommand::Back) = game_warning_ui.handle_event(&UiEvent::Action(event))
      {
        return_from_game_warning(services, world, context.lua_events);
        break;
      }
    }
    services.input.clear();
    let _ = services.input.drain_system_events();
  } else if world.state.current_overlay_kind() == Some(OverlayKind::ClearWarning) {
    services.input.dispatch_action_events(&mut services.log);
    route_input_events(services, world, &mut context.page_context());
  } else if world.state.current_overlay_kind() == Some(OverlayKind::CoverContinue) {
    load_cover_continue_action_map(services);
    services.input.dispatch_action_events(&mut services.log);
    route_input_events(services, world, &mut context.page_context());
  } else if world.state.current_overlay_kind() == Some(OverlayKind::ExportSettings) {
    if services.text_input.is_active() {
      // Suspend action dispatch while editing so Enter does not interrupt IME composition.

      services
        .input
        .dispatch_system_action_events(&mut services.log);
      while let Some(event) = services.input.next_action_event() {
        let _ = handle_host_key_action(event.action.as_str(), event.state, world);
      }
      route_export_settings_text_input_events(
        services,
        world,
        export_settings_ui,
        context.export_loading_ui,
        context.export_loading,
      );
    } else {
      load_export_settings_action_map(services);
      services.input.dispatch_action_events(&mut services.log);
      route_export_settings_overlay_events(
        services,
        world,
        export_settings_ui,
        context.export_loading_ui,
        context.export_loading,
      );
    }
  } else if world.state.current_overlay_kind() == Some(OverlayKind::ScreenshotCapture) {
    if let Some(command) = screenshot_capture_ui.handle_input(
      &mut services.input,
      &mut services.popup,
      &services.layout,
      &services.i18n,
      &services.storage,
      &mut services.log,
      &host_actions,
    ) {
      apply_screenshot_capture_command(
        command,
        services,
        world,
        screenshot_capture_ui,
        pending_screenshot_saves,
      );
      if world.state.current_overlay_kind() != Some(OverlayKind::ScreenshotCapture) {
        show_popup(services, ScreenshotModeToastKind::Exit);
      }
    }
  } else if world.state.current_overlay_kind() == Some(OverlayKind::Screensaver) {
    services
      .input
      .dispatch_system_action_events(&mut services.log);
    while let Some(event) = services.input.next_action_event() {
      let _ = handle_host_key_action(event.action.as_str(), event.state, world);
    }
    let _ = services.input.drain_system_events();
    services.input.clear();
  } else if matches!(
    world.state.current_overlay_kind(),
    Some(OverlayKind::LanguageLoading | OverlayKind::ExportLoading)
  ) {
    services
      .input
      .dispatch_system_action_events(&mut services.log);
    while let Some(event) = services.input.next_action_event() {
      let _ = handle_host_key_action(event.action.as_str(), event.state, world);
    }
    services.input.clear();
    let _ = services.input.drain_system_events();
  } else if world.state.current_ui_kind() == Some(UiNodeKind::ExitWarning) {
    route_exit_warning_runtime_events(services, world, exit_warning_ui, pending_screenshot_saves);
  } else if world.state.is_game_mode() {
    if accepts_game_keyboard && world.state.current_overlay_kind().is_none() {
      services.game.with_objects_mut(|objects| {
        for notification in &notifications {
          match notification {
            InputNotification::Text { text } => objects.route_input_text(text),
            InputNotification::TerminalKey(key) => {
              objects.route_input_key(&mut services.clipboard.borrow_mut(), *key)
            }
            _ => {}
          }
        }
      });
      if let Some(token) = services.game.session_token() {
        let events = services
          .game
          .with_objects_mut(|objects| objects.take_widget_events())
          .unwrap_or_default();
        for data in events {
          if let Err(error) =
            context
              .lua_events
              .push_owned(token, *frame, data, LuaEventRoute::HandleEvent)
          {
            log_lua_enqueue_error(services, error);
          }
        }
      }
    }
    let allow_mouse = services.input.is_focused() && world.state.current_overlay_kind().is_none();
    for event in services.input.drain_system_events() {
      if let SystemEvent::Mouse(mouse) = event
        && allow_mouse
        && let Some(token) = services.game.session_token()
      {
        let events = services
          .game
          .with_objects_mut(|objects| {
            let mut events = objects.route_widget_mouse(&services.canvas, mouse);
            events.extend(objects.route_canvas_mouse(&services.canvas, mouse));
            events
          })
          .unwrap_or_default();
        for data in events {
          let route = if matches!(data, LuaEventData::Mouse { .. }) {
            let Some(generation) = services.game.input_generation(&data) else {
              continue;
            };
            LuaEventRoute::Input { generation }
          } else {
            LuaEventRoute::HandleEvent
          };
          if let Err(error) = context.lua_events.push_owned(token, *frame, data, route) {
            log_lua_enqueue_error(services, error);
          }
        }
      }
    }
  } else if services.text_input.is_active() {
    services
      .input
      .dispatch_system_action_events(&mut services.log);
    while let Some(event) = services.input.next_action_event() {
      let _ = handle_host_key_action(event.action.as_str(), event.state, world);
    }
    route_text_input_events(services, world, &mut context.page_context());
  } else {
    load_current_action_map(services, world);
    services.input.dispatch_action_events(&mut services.log);
    route_input_events(services, world, &mut context.page_context());
  }
}

fn queue_game_input_releases(
  services: &mut EngineServices,
  router: &mut LuaEventBroker,
  frame: u64,
  releases: Vec<LuaEventData>,
) {
  if let Some(token) = services.game.session_token() {
    for data in releases {
      if let Err(error) = router.push_owned(token, frame, data, LuaEventRoute::InputRelease) {
        log_lua_enqueue_error(services, error);
      }
    }
  }
}

fn dispatch_lua_events(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  router: &mut LuaEventBroker,
) {
  for token in router.take_overflowed_sessions() {
    handle_lua_queue_overflow(services, world, token);
  }
  synchronize_lua_event_sessions(services, router);

  // Snapshot receivers and batches before callbacks. Closing input releases are the only
  // callback-generated deliveries allowed in this frame, within its existing event budget.

  let game_owner = services.game.session_token();
  let screensaver_owner = services.screensaver.session_token();
  let game_deliveries = router.drain_frame(LuaSessionKind::Game);
  let screensaver_deliveries = router.drain_frame(LuaSessionKind::Screensaver);
  for (kind, owner, deliveries) in [
    (LuaSessionKind::Game, game_owner, game_deliveries),
    (
      LuaSessionKind::Screensaver,
      screensaver_owner,
      screensaver_deliveries,
    ),
  ] {
    let mut deliveries = std::collections::VecDeque::from(deliveries);
    let mut delivered_count = 0;
    let started = Instant::now();
    let allowance = router.event_allowance(kind, started);
    loop {
      if world.state.is_shutdown() || world.is_stopped() || owner != session_owner(services, kind) {
        break;
      }
      if delivered_count >= allowance
        || delivered_count > 0 && started.elapsed() >= Duration::from_millis(4)
      {
        router.requeue_front(kind, deliveries.into_iter());
        break;
      }
      let releases = router.take_input_releases(kind);
      for release in releases.into_iter().rev() {
        deliveries.push_front(release);
      }
      let Some(mut delivery) = deliveries.pop_front() else {
        break;
      };
      delivered_count += 1;
      router.charge_event(kind);
      if let LuaEventData::Resize { width, height } = &delivery.event.data {
        let physical = crate::host_engine::services::Size {
          width: *width,
          height: *height,
        };
        let size = lua_session_base_size_for_physical(services, kind, physical);
        replace_lua_resize_size(&mut delivery.event.data, size);
        match kind {
          LuaSessionKind::Game => services.game.set_base_size(size),
          LuaSessionKind::Screensaver => services.screensaver.set_base_size(size),
        }
      }
      let result = match kind {
        LuaSessionKind::Game => services.game.dispatch_event(&delivery),
        LuaSessionKind::Screensaver => services.screensaver.dispatch_event(&delivery),
      };
      if let Err(error) = result {
        handle_lua_fault(services, world, error);
        break;
      }
      match apply_lua_host_commands(kind, services, world, router) {
        LuaEventFlow::Continue => {}
        LuaEventFlow::Skip => {
          deliveries = defer_script_actions(router, kind, deliveries);
        }
        LuaEventFlow::Clear => {
          deliveries.retain(|delivery| {
            !matches!(
              delivery.event.data,
              LuaEventData::Action {
                state: LuaActionState::Pressed | LuaActionState::Held,
                ..
              }
            ) || delivery.route == LuaEventRoute::InputRelease
          });
          router.clear_pending_actions(kind);
        }
      }
    }
  }
  synchronize_lua_event_sessions(services, router);
}

// Keep complete action lifetimes together when a script postpones ordinary input.
fn defer_script_actions(
  router: &mut LuaEventBroker,
  kind: LuaSessionKind,
  deliveries: std::collections::VecDeque<tg_service_lua::LuaEventDelivery>,
) -> std::collections::VecDeque<tg_service_lua::LuaEventDelivery> {
  let (deferred, remaining): (Vec<_>, Vec<_>) = deliveries.into_iter().partition(|delivery| {
    matches!(delivery.event.data, LuaEventData::Action { .. })
      && delivery.route != LuaEventRoute::InputRelease
  });
  router.requeue_front(kind, deferred);
  remaining.into()
}

fn synchronize_lua_event_sessions(services: &mut EngineServices, router: &mut LuaEventBroker) {
  router.synchronize_sessions(
    services.game.session_token(),
    services.screensaver.session_token(),
  );
  services
    .async_runtime
    .cancel_tasks(router.take_orphaned_tasks());
  for audio_id in router.take_orphaned_audio() {
    let _ = services.audio.remove_owned(audio_id);
  }
}

fn update_lua_object_pool(
  objects: &mut crate::host_engine::services::LuaObjectPool,
  time: &crate::host_engine::services::TimeService,
  animation: &crate::host_engine::services::AnimationService,
  frame_delta: Duration,
) {
  objects.begin_frame();
  time.update(&mut objects.runtime_mut().time, frame_delta);
  animation.update(
    &mut objects.runtime_mut().animation,
    crate::host_engine::services::AnimationClock::Ui,
    frame_delta,
  );
  animation.update(
    &mut objects.runtime_mut().animation,
    crate::host_engine::services::AnimationClock::Game,
    frame_delta,
  );
}

fn queue_lua_object_events(services: &mut EngineServices, router: &mut LuaEventBroker, frame: u64) {
  router.set_current_frame(frame);
  for kind in [LuaSessionKind::Game, LuaSessionKind::Screensaver] {
    let (token, events) = match kind {
      LuaSessionKind::Game => (
        services.game.session_token(),
        services.game.with_objects_mut(|objects| {
          let mut events = objects.take_timer_events();
          events.extend(objects.take_widget_events());
          events
        }),
      ),
      LuaSessionKind::Screensaver => (
        services.screensaver.session_token(),
        services.screensaver.with_objects_mut(|objects| {
          let mut events = objects.take_timer_events();
          events.extend(objects.take_widget_events());
          events
        }),
      ),
    };
    let Some(token) = token else {
      continue;
    };
    for event in events.unwrap_or_default() {
      if kind == LuaSessionKind::Screensaver
        && matches!(
          event,
          tg_service_lua::LuaEventData::ScrollBox(_) | tg_service_lua::LuaEventData::Markdown(_)
        )
      {
        continue;
      }
      if let Err(error) = router.push_owned(token, frame, event, LuaEventRoute::HandleEvent) {
        log_lua_enqueue_error(services, error);
      }
    }
  }
}

fn handle_lua_queue_overflow(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  token: LuaSessionToken,
) {
  if session_owner(services, token.kind) != Some(token) {
    return;
  }
  let package_id = match token.kind {
    LuaSessionKind::Game => services.game.package_id(),
    LuaSessionKind::Screensaver => services.screensaver.package_id(),
  }
  .unwrap_or("<stale-session>")
  .to_string();
  handle_lua_fault(
    services,
    world,
    LuaSessionError {
      package_id,
      session_kind: token.kind,
      stage: LuaErrorStage::EventQueue,
      callback: None,
      message: "pending event queue exceeded 1024 events".to_string(),
      diagnostic_commands: Vec::new(),
    },
  );
}

fn log_lua_enqueue_error(services: &mut EngineServices, error: LuaEnqueueError) {
  if !matches!(error, LuaEnqueueError::QueueOverflow(_)) {
    services.log.warn_operation_failed(
      LogSource::Lua,
      "queue_lua_event",
      "session_event_queue",
      format!("{error:?}"),
    );
  }
}

fn queue_lua_overlay_transitions(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  router: &mut LuaEventBroker,
  frame: u64,
) {
  for transition in world.state.take_overlay_transitions() {
    if matches!(
      transition,
      OverlayStackTransition::ScreensaverCovered | OverlayStackTransition::ScreensaverUncovered
    ) {
      let started = transition == OverlayStackTransition::ScreensaverCovered;
      if let Some(token) = services.screensaver.session_token()
        && let Err(error) = router.push_owned(
          token,
          frame,
          LuaEventData::Overlay { started },
          LuaEventRoute::HandleEvent,
        )
      {
        log_lua_enqueue_error(services, error);
      }
      continue;
    }
    let started = matches!(transition, OverlayStackTransition::Started);
    if started {
      services
        .game
        .with_objects_mut(|objects| services.hit_area.deactivate(objects.ui_mut()));
      let releases = services.game.focus_lost_input();
      queue_game_input_releases(services, router, frame, releases);
      // Discard undelivered script input when an overlay acquires interaction ownership.
      router.clear_pending_interactive(LuaSessionKind::Game);
    }
    if let Err(error) = router.push_system(frame, LuaEventData::Overlay { started }) {
      log_lua_enqueue_error(services, error);
    }
  }
}

fn update_lua_sessions(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  router: &mut LuaEventBroker,
  frame_delta: Duration,
) {
  let game_size = lua_session_base_size(services, LuaSessionKind::Game);
  let screensaver_size = lua_session_base_size(services, LuaSessionKind::Screensaver);
  services.game.set_base_size(game_size);
  services.screensaver.set_base_size(screensaver_size);

  if services.game.is_active()
    && let Err(error) = services.game.advance(frame_delta)
  {
    handle_lua_fault(services, world, error);
  }
  let _ = apply_lua_host_commands(LuaSessionKind::Game, services, world, router);
  if world.is_stopped() || world.state.is_shutdown() {
    return;
  }
  if services.screensaver.is_active()
    && let Err(error) = services.screensaver.advance(frame_delta)
  {
    handle_lua_fault(services, world, error);
  }
  let _ = apply_lua_host_commands(LuaSessionKind::Screensaver, services, world, router);
}

fn visible_script(
  services: &EngineServices,
  world: &RuntimeWorld,
) -> Option<tg_service_lua::LuaSessionToken> {
  match world.state.current_overlay_kind() {
    Some(OverlayKind::Screensaver) => services.screensaver.session_token(),
    None if world.state.current_ui_kind().is_none() => services.game.session_token(),
    _ => None,
  }
}

fn player_fps_limit(services: &EngineServices) -> Option<u16> {
  services
    .storage
    .display_settings_profile()
    .game_list_fps
    .target_fps()
}

fn presentation_limit(services: &EngineServices, world: &RuntimeWorld) -> Option<u16> {
  match visible_script(services, world).map(|token| token.kind) {
    Some(kind) => session_limit(services, kind),
    None => player_fps_limit(services),
  }
}

fn wait_for_host_work(schedule: &FrameScheduler, limit: Option<u16>, next_update: Option<Instant>) {
  // The input and async queues have separate producers. Bound polling latency without
  // sleeping through a presentation deadline or spinning while on a capped display.
  const POLL_INTERVAL: Duration = Duration::from_millis(4);
  if let Some(deadline) = schedule.deadline(limit) {
    let deadline = next_update.map_or(deadline, |update| deadline.min(update));
    let wait = deadline
      .saturating_duration_since(Instant::now())
      .min(POLL_INTERVAL);
    if !wait.is_zero() {
      std::thread::sleep(wait);
    }
  } else {
    std::thread::yield_now();
  }
}

#[derive(Default)]
struct SessionClocks {
  slots: [Option<(tg_service_lua::LuaSessionToken, FrameScheduler)>; 2],
}

fn session_owner(
  services: &EngineServices,
  kind: LuaSessionKind,
) -> Option<tg_service_lua::LuaSessionToken> {
  match kind {
    LuaSessionKind::Game => services.game.session_token(),
    LuaSessionKind::Screensaver => services.screensaver.session_token(),
  }
}

impl SessionClocks {
  fn advance(
    &mut self,
    services: &mut EngineServices,
    world: &mut RuntimeWorld,
    router: &mut LuaEventBroker,
    now: Instant,
  ) -> Option<Instant> {
    let mut wake: Option<Instant> = None;
    for (slot, kind) in self
      .slots
      .iter_mut()
      .zip([LuaSessionKind::Game, LuaSessionKind::Screensaver])
    {
      if world.state.is_shutdown()
        || world.is_stopped()
        || matches!(
          world.state.closing_state(),
          Some(RuntimeClosingState::Exception { .. })
        )
      {
        break;
      }
      let Some(token) = session_owner(services, kind) else {
        *slot = None;
        continue;
      };
      if slot
        .as_ref()
        .is_some_and(|(previous, _)| *previous != token)
      {
        *slot = None;
      }
      let (_, clock) = slot.get_or_insert_with(|| (token, FrameScheduler::default()));
      let limit = session_limit(services, kind);
      if clock.deadline(limit).is_none_or(|deadline| now >= deadline) {
        let delta = clock.begin(now, limit);
        let result = match kind {
          LuaSessionKind::Game => services.game.update_frame(delta),
          LuaSessionKind::Screensaver => services.screensaver.update_frame(delta),
        };
        if let Err(error) = result {
          handle_lua_fault(services, world, error);
          continue;
        }
        let _ = apply_lua_host_commands(kind, services, world, router);
      }
      if session_owner(services, kind) != Some(token) {
        continue;
      }
      if visible_script(services, world) != Some(token) {
        match kind {
          LuaSessionKind::Game => {
            services.game.take_draw_commands();
          }
          LuaSessionKind::Screensaver => {
            services.screensaver.take_draw_commands();
          }
        }
      }
      // Uncapped sessions run once per host turn without scheduling an extra wakeup.
      if let Some(deadline) = clock.deadline(session_limit(services, kind)) {
        wake = Some(wake.map_or(deadline, |old| old.min(deadline)));
      }
    }
    wake
  }
}

fn session_limit(services: &EngineServices, kind: LuaSessionKind) -> Option<u16> {
  match kind {
    LuaSessionKind::Game => services.game.effective_fps_limit(),
    LuaSessionKind::Screensaver => services.screensaver.effective_fps_limit(),
  }
}

fn render_lua_session(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  router: &mut LuaEventBroker,
  owner: Option<tg_service_lua::LuaSessionToken>,
) {
  let Some(kind) = owner.map(|token| token.kind) else {
    return;
  };
  let result = match kind {
    LuaSessionKind::Game => services.game.render(),
    LuaSessionKind::Screensaver => services.screensaver.render(),
  };
  if let Err(error) = result {
    handle_lua_fault(services, world, error);
    return;
  }
  let _ = apply_lua_host_commands(kind, services, world, router);
}

fn lua_session_base_size(services: &EngineServices, kind: LuaSessionKind) -> Size {
  lua_session_base_size_for_physical(services, kind, services.layout.physical_size())
}

fn lua_session_base_size_for_physical(
  services: &EngineServices,
  kind: LuaSessionKind,
  physical: Size,
) -> Size {
  match kind {
    LuaSessionKind::Game => host_viewport::developer_size(
      physical,
      services.storage.display_settings_profile().top_toolbar,
    ),
    LuaSessionKind::Screensaver => physical,
  }
}

fn replace_lua_resize_size(data: &mut LuaEventData, size: Size) {
  if let LuaEventData::Resize { width, height } = data {
    *width = size.width;
    *height = size.height;
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LuaEventFlow {
  Continue,
  Skip,
  Clear,
}

fn apply_lua_host_commands(
  kind: LuaSessionKind,
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  router: &mut LuaEventBroker,
) -> LuaEventFlow {
  let owner = session_owner(services, kind);
  let commands = take_lua_host_commands(kind, services);
  let mut flow = LuaEventFlow::Continue;
  for command in commands {
    if owner.is_none()
      || session_owner(services, kind) != owner
      || world.is_stopped()
      || world.state.is_shutdown()
    {
      break;
    }
    if apply_lua_diagnostic_host_command(services, kind, &command) {
      continue;
    }
    match command {
      LuaHostCommand::OpenLink {
        assets_root,
        target,
        copy,
      } => {
        let _ = tg_service_widget::open_link_target(
          &assets_root,
          &target,
          copy,
          &mut services.clipboard.borrow_mut(),
        );
      }
      LuaHostCommand::FileRequest {
        assets_root,
        reservation,
        request_id,
        task,
        operation,
        virtual_path,
      } => {
        let token = match kind {
          LuaSessionKind::Game => services.game.session_token(),
          LuaSessionKind::Screensaver => services.screensaver.session_token(),
        };
        let Some(token) = token else {
          continue;
        };
        let task = task.checked(assets_root, virtual_path.clone());
        let Some(reservation) = reservation else {
          continue;
        };
        let task_id = reservation.id();
        if let Err(error) = router.register_task(
          task_id,
          token,
          LuaTaskOperation::File {
            request_id,
            kind: operation,
            virtual_path,
          },
          LuaEventRoute::HandleEvent,
        ) {
          let failure = LuaEventData::Error(tg_service_lua::LuaAsyncErrorEvent {
            source: tg_service_lua::LuaAsyncErrorSource::File,
            request_id,
            code: tg_service_lua::LuaAsyncErrorCode::Internal,
            i18n_kind: None,
          });
          if let Err(e) = router.push_owned(
            token,
            router.current_frame(),
            failure,
            LuaEventRoute::HandleEvent,
          ) {
            log_lua_enqueue_error(services, e);
          }
          log_lua_session_message(
            services,
            kind,
            "warn",
            format!("Lua file request rejected: {error:?}"),
          );
        } else {
          services.async_runtime.submit_reserved(reservation, task);
        }
      }
      LuaHostCommand::I18nRequest {
        reservation,
        request_id,
        task,
        kind: event_kind,
        language_code,
        callback_language_code,
      } => {
        let token = match kind {
          LuaSessionKind::Game => services.game.session_token(),
          LuaSessionKind::Screensaver => services.screensaver.session_token(),
        };
        let Some(token) = token else {
          continue;
        };
        let Some(reservation) = reservation else {
          continue;
        };
        let task_id = reservation.id();
        if let Err(error) = router.register_task(
          task_id,
          token,
          LuaTaskOperation::I18n {
            request_id,
            kind: event_kind,
            language_code,
            callback_language_code,
          },
          LuaEventRoute::HandleEvent,
        ) {
          let failure = LuaEventData::Error(tg_service_lua::LuaAsyncErrorEvent {
            source: tg_service_lua::LuaAsyncErrorSource::I18n,
            request_id,
            code: tg_service_lua::LuaAsyncErrorCode::Internal,
            i18n_kind: Some(event_kind),
          });
          if let Err(e) = router.push_owned(
            token,
            router.current_frame(),
            failure,
            LuaEventRoute::HandleEvent,
          ) {
            log_lua_enqueue_error(services, e);
          }
          log_lua_session_message(
            services,
            kind,
            "warn",
            format!("Lua i18n request rejected: {error:?}"),
          );
        } else {
          services.async_runtime.submit_reserved(reservation, task);
        }
      }
      LuaHostCommand::ImageRequest {
        reservation,
        request_id,
        params,
      } => {
        let token = match kind {
          LuaSessionKind::Game => services.game.session_token(),
          LuaSessionKind::Screensaver => services.screensaver.session_token(),
        };
        let Some(token) = token else {
          continue;
        };
        let Some(reservation) = reservation else {
          continue;
        };
        let task_id = reservation.id();
        if let Err(error) = router.register_task(
          task_id,
          token,
          LuaTaskOperation::ImageConvert { request_id },
          LuaEventRoute::HandleEvent,
        ) {
          let failure = LuaEventData::Error(tg_service_lua::LuaAsyncErrorEvent {
            source: tg_service_lua::LuaAsyncErrorSource::Image,
            request_id,
            code: tg_service_lua::LuaAsyncErrorCode::Internal,
            i18n_kind: None,
          });
          if let Err(e) = router.push_owned(
            token,
            router.current_frame(),
            failure,
            LuaEventRoute::HandleEvent,
          ) {
            log_lua_enqueue_error(services, e);
          }
          log_lua_session_message(
            services,
            kind,
            "warn",
            format!("Lua image request rejected: {error:?}"),
          );
        } else {
          services
            .async_runtime
            .submit_reserved(reservation, services.image.conversion_job(params));
        }
      }
      LuaHostCommand::ExitGame if kind == LuaSessionKind::Game => {
        if let Some(id) = services.game.stop() {
          services.log.close_session(id);
        }
        let return_host = world
          .state
          .runtime()
          .and_then(|runtime| runtime.main_host().game())
          .map(|game| (*game.return_host).clone());
        if let (Some(runtime), Some(host)) = (world.state.runtime_mut(), return_host) {
          runtime.set_main_host(MainHostState::Host(host));
        }
        services.canvas.request_render();
        services.presenter.request_render();
      }
      LuaHostCommand::SaveGame if kind == LuaSessionKind::Game => {
        let identity = services.game.package().cloned();
        match services.game.save_game() {
          Ok(Some(value)) => {
            if let Some(package) = identity {
              services.important_write_failed |= services
                .storage
                .write_game_results(&package, Some(value), None, &mut services.log)
                .is_err();
            }
          }
          Ok(None) => {}
          Err(error) => {
            handle_lua_fault(services, world, error);
            return flow;
          }
        }
      }
      LuaHostCommand::SaveBest if kind == LuaSessionKind::Game => {
        let identity = services.game.package().cloned();
        match services.game.save_best() {
          Ok(Some(value)) => match crate::host_engine::services::BestGameSave::try_from(value) {
            Ok(best) => {
              if let Some(package) = identity {
                services.important_write_failed |= services
                  .storage
                  .write_game_results(&package, None, Some(best), &mut services.log)
                  .is_err();
              }
            }
            Err(error) => log_lua_session_message(services, LuaSessionKind::Game, "error", error),
          },
          Ok(None) => {}
          Err(error) => {
            handle_lua_fault(services, world, error);
            return flow;
          }
        }
      }
      LuaHostCommand::InputRejected { actions, keys } if kind == LuaSessionKind::Game => {
        if actions {
          router.clear_pending_actions(kind);
        }
        if keys {
          router.clear_pending_keys(kind);
        }
        let releases = services.game.take_input_releases();
        queue_game_input_releases(services, router, router.current_frame(), releases);
      }
      LuaHostCommand::SkipActions if kind == LuaSessionKind::Game => flow = LuaEventFlow::Skip,
      LuaHostCommand::ClearActions if kind == LuaSessionKind::Game => flow = LuaEventFlow::Clear,
      LuaHostCommand::Draw(_) => {}
      LuaHostCommand::Log { .. }
      | LuaHostCommand::Print { .. }
      | LuaHostCommand::Ignored { .. } => {}
      LuaHostCommand::ExitGame
      | LuaHostCommand::SaveGame
      | LuaHostCommand::SaveBest
      | LuaHostCommand::InputRejected { .. }
      | LuaHostCommand::SkipActions
      | LuaHostCommand::ClearActions => {}
    }
  }
  flow
}

fn take_lua_host_commands(
  kind: LuaSessionKind,
  services: &mut EngineServices,
) -> Vec<LuaHostCommand> {
  match kind {
    LuaSessionKind::Game => services.game.take_host_commands(),
    LuaSessionKind::Screensaver => services.screensaver.take_host_commands(),
  }
}

/// Translate a Lua diagnostic host command into the owning package/session log route.
///
/// # Arguments
///
/// * `services` - The application services supplied by the lifecycle phase.
/// * `kind` - The requested event, object, or path kind.
/// * `command` - The command.
fn apply_lua_diagnostic_host_command(
  services: &mut EngineServices,
  kind: LuaSessionKind,
  command: &LuaHostCommand,
) -> bool {
  match command {
    LuaHostCommand::Log { level, message } => {
      log_lua_session_message(services, kind, level, message.clone());
    }
    LuaHostCommand::Print {
      message,
      title,
      time,
      level,
      type_head,
    } => print_lua_session_message(
      services,
      kind,
      message.clone(),
      LogPrintOptions {
        time: *time,
        level: level.as_deref().and_then(lua_log_level),
        type_head: *type_head,
        title: title.clone(),
      },
    ),
    LuaHostCommand::Ignored { method, reason } => log_lua_session_message(
      services,
      kind,
      "debug",
      format!("{method} ignored: {reason}"),
    ),
    _ => return false,
  }
  true
}

/// Flush diagnostics collected during package startup to their host or package log destinations.
///
/// # Arguments
///
/// * `services` - The application services supplied by the lifecycle phase.
/// * `log_session` - The log session.
/// * `kind` - The requested event, object, or path kind.
/// * `commands` - The commands.
fn flush_lua_startup_diagnostics(
  services: &mut EngineServices,
  log_session: Option<crate::host_engine::services::LogSessionId>,
  kind: LuaSessionKind,
  commands: &[LuaHostCommand],
) {
  let Some(id) = log_session else {
    return;
  };
  let print_source = match kind {
    LuaSessionKind::Game => LogSource::Game,
    LuaSessionKind::Screensaver => LogSource::Screensaver,
  };
  for command in commands {
    match command {
      LuaHostCommand::Log { level, message } => match level.as_str() {
        "error" => services.log.error_session(id, LogSource::Lua, message),
        "warn" => services.log.warn_session(id, LogSource::Lua, message),
        "debug" => services.log.debug_session(id, LogSource::Lua, message),
        _ => services.log.info_session(id, LogSource::Lua, message),
      },
      LuaHostCommand::Print {
        message,
        title,
        time,
        level,
        type_head,
      } => services.log.print_session(
        id,
        print_source,
        message,
        LogPrintOptions {
          time: *time,
          level: level.as_deref().and_then(lua_log_level),
          type_head: *type_head,
          title: title.clone(),
        },
      ),
      LuaHostCommand::Ignored { method, reason } => {
        services
          .log
          .debug_session(id, LogSource::Lua, format!("{method} ignored: {reason}"))
      }
      _ => {}
    }
  }
}

/// Flush retained Lua diagnostics after a session fault before releasing its ownership.
fn flush_lua_fault_diagnostics(services: &mut EngineServices, kind: LuaSessionKind) {
  for command in take_lua_host_commands(kind, services) {
    let _ = apply_lua_diagnostic_host_command(services, kind, &command);
  }
}

fn handle_lua_fault(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  error: LuaSessionError,
) {
  flush_lua_fault_diagnostics(services, error.session_kind);
  let package = match error.session_kind {
    LuaSessionKind::Game => services.game.package(),
    LuaSessionKind::Screensaver => services.screensaver.package(),
  }
  .cloned();
  let diagnostics = match error.session_kind {
    LuaSessionKind::Game => services.game.diagnostics(),
    LuaSessionKind::Screensaver => services.screensaver.diagnostics(),
  };
  let message = format_lua_fault_message(&error, diagnostics.as_ref());
  log_lua_session_message(services, error.session_kind, "error", message);
  if let Some(package) = &package {
    services.log.error_message(
      LogSource::Runtime,
      HostLogMessage::new(
        "log_info.session.faulted",
        "{kind} session for {package} was isolated after a fault; see its package log.",
      )
      .param("kind", error.session_kind.as_str())
      .param("package", package.to_string()),
    );
  }
  if world.cli_session.as_ref().is_some_and(|session| {
    let current = match error.session_kind {
      LuaSessionKind::Game => services.game.session_token(),
      LuaSessionKind::Screensaver => services.screensaver.session_token(),
    };
    current == Some(session.token)
  }) {
    world.cli_error = Some(format!(
      "Package {} stopped after a Lua error. See its package log.",
      error.package_id
    ));
  }
  match error.session_kind {
    LuaSessionKind::Game => {
      if let Some(id) = services.game.stop() {
        services.log.close_session(id);
      }
      world.state.push_game_warning_overlay();
    }
    LuaSessionKind::Screensaver => {
      if let Some(id) = services.screensaver.stop() {
        services.log.close_session(id);
      }
      let _ = world
        .state
        .remove_overlay_kind(OverlayKind::WindowSizeWarning);
      let _ = world.state.remove_overlay_kind(OverlayKind::Screensaver);
    }
  }
  services.canvas.request_render();
  services.presenter.request_render();
}

fn format_lua_fault_message(
  error: &LuaSessionError,
  diagnostics: Option<&LuaSessionDiagnostics>,
) -> String {
  diagnostics.map_or_else(
    || error.to_string(),
    |diagnostics| {
      format!(
        "{error}; entry={}; memory_bytes={}",
        diagnostics.entry_path.display(),
        diagnostics.memory_bytes,
      )
    },
  )
}

fn update_game_warning(world: &RuntimeWorld, delta: Duration, elapsed: &mut Duration) {
  let visible = world
    .state
    .runtime()
    .is_some_and(|runtime| runtime.overlays().get(OverlayKind::GameWarning).is_some());
  if visible {
    *elapsed = elapsed.saturating_add(delta);
  } else {
    *elapsed = Duration::ZERO;
  }
}

fn game_warning_seconds_left(elapsed: Duration) -> u8 {
  5_u8.saturating_sub(elapsed.as_secs().min(5) as u8)
}

fn return_from_game_warning(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  lua_events: &mut LuaEventBroker,
) {
  let return_host = world
    .state
    .runtime()
    .and_then(|runtime| runtime.main_host().game())
    .map(|game| (*game.return_host).clone());
  if let Some(id) = services.screensaver.stop() {
    services.log.close_session(id);
  }
  let _ = world.state.remove_overlay_kind(OverlayKind::GameWarning);
  let _ = world
    .state
    .remove_overlay_kind(OverlayKind::WindowSizeWarning);
  let _ = world.state.remove_overlay_kind(OverlayKind::Screensaver);
  if let (Some(runtime), Some(host)) = (world.state.runtime_mut(), return_host) {
    runtime.set_main_host(MainHostState::Host(host));
  }
  synchronize_lua_event_sessions(services, lua_events);
  services.input.clear();
  services.canvas.request_render();
  services.presenter.request_render();
}

fn log_lua_session_message(
  services: &mut EngineServices,
  kind: LuaSessionKind,
  level: &str,
  message: impl Into<String>,
) {
  let message = message.into();
  let id = match kind {
    LuaSessionKind::Game => services.game.log_session(),
    LuaSessionKind::Screensaver => services.screensaver.log_session(),
  };
  if let Some(id) = id {
    match level {
      "error" => services.log.error_session(id, LogSource::Lua, message),
      "warn" => services.log.warn_session(id, LogSource::Lua, message),
      "debug" => services.log.debug_session(id, LogSource::Lua, message),
      _ => services.log.info_session(id, LogSource::Lua, message),
    }
  } else if let Some(package) = match kind {
    LuaSessionKind::Game => services.game.package(),
    LuaSessionKind::Screensaver => services.screensaver.package(),
  }
  .cloned()
  {
    match level {
      "error" => services
        .log
        .error_package(&package, LogSource::Lua, message),
      "warn" => services.log.warn_package(&package, LogSource::Lua, message),
      "debug" => services
        .log
        .debug_package(&package, LogSource::Lua, message),
      _ => services.log.info_package(&package, LogSource::Lua, message),
    }
  } else {
    services.log.error_operation_failed(
      LogSource::Lua,
      "route_package_log",
      format!("{kind:?}"),
      message,
    );
  }
}

fn print_lua_session_message(
  services: &mut EngineServices,
  kind: LuaSessionKind,
  message: String,
  options: LogPrintOptions,
) {
  let id = match kind {
    LuaSessionKind::Game => services.game.log_session(),
    LuaSessionKind::Screensaver => services.screensaver.log_session(),
  };
  let source = match kind {
    LuaSessionKind::Game => LogSource::Game,
    LuaSessionKind::Screensaver => LogSource::Screensaver,
  };
  if let Some(id) = id {
    services.log.print_session(id, source, message, options);
    return;
  }
  if let Some(package) = match kind {
    LuaSessionKind::Game => services.game.package(),
    LuaSessionKind::Screensaver => services.screensaver.package(),
  }
  .cloned()
  {
    services
      .log
      .print_package(&package, source, message, options);
  } else {
    services.log.warn_operation_failed(
      LogSource::Lua,
      "route_package_print",
      format!("{kind:?}"),
      message,
    );
  }
}

fn lua_log_level(level: &str) -> Option<LogLevel> {
  match level {
    "trace" => Some(LogLevel::Trace),
    "debug" => Some(LogLevel::Debug),
    "info" => Some(LogLevel::Info),
    "warn" => Some(LogLevel::Warn),
    "error" => Some(LogLevel::Error),
    "fatal" => Some(LogLevel::Fatal),
    _ => None,
  }
}

fn route_exit_warning_runtime_events(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  ui: &mut ExitWarningUi,
  pending_images: &mut HashMap<TaskId, PendingScreenshotSave>,
) {
  let Some(mode @ (ExitWarningMode::ExportWarning | ExitWarningMode::WaitingForExports)) =
    exit_warning_mode(world)
  else {
    return;
  };
  load_exit_warning_action_map(services, mode == ExitWarningMode::WaitingForExports);
  services.input.dispatch_action_events(&mut services.log);
  while let Some(event) = services.input.next_action_event() {
    if event.action == HOST_KEY_FORCE_STOP
      || handle_host_key_action(event.action.as_str(), event.state, world)
    {
      continue;
    }
    if let Some(command) = ui.handle_event(mode, &UiEvent::Action(event)) {
      apply_exit_warning_command(command, services, world, pending_images);
      return;
    }
  }

  for event in services.input.drain_system_events() {
    match event {
      SystemEvent::Mouse(mouse) if services.input.is_focused() => {
        services.hit_area.route_mouse_event(
          ui.objects_mut(),
          &mut services.text_input,
          &services.canvas,
          mouse,
        );
      }
      SystemEvent::Focus(focus) if !focus.gained => {
        services.hit_area.focus_lost(ui.objects_mut());
      }
      _ => {}
    }
    while let Some(event) = ui.objects_mut().pop_event() {
      if let Some(command) = ui.handle_event(mode, &event) {
        apply_exit_warning_command(command, services, world, pending_images);
        return;
      }
    }
  }
}

fn handle_screenshot_hotkey(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  screenshot_ui: &mut ScreenshotCaptureUi,
  pending_screenshot_saves: &mut HashMap<TaskId, PendingScreenshotSave>,
  pending_screenshot_hotkey: &mut Option<PendingScreenshotHotkey>,
  host_actions: &[InputActionEvent],
) -> bool {
  if !has_pressed_action(host_actions, HOST_KEY_SCREENSHOT) {
    return false;
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::ScreenshotCapture) {
    if screenshot_ui.is_guide_visible() {
      if screenshot_ui.can_dismiss_guide_by_screenshot_action() {
        screenshot_ui.dismiss_guide(&services.storage, &mut services.log);
      }
      services.input.clear();
      return true;
    }
    let command = if screenshot_ui.can_run_double_action() {
      screenshot_ui.select_whole_frame();
      match services
        .storage
        .read_screenshot_profile_or_default(&mut services.log)
        .double_action
      {
        ScreenshotDoubleAction::Copy => ScreenshotCaptureCommand::Copy,
        ScreenshotDoubleAction::CopyRichText => ScreenshotCaptureCommand::CopyRichText,
        ScreenshotDoubleAction::SavePng => ScreenshotCaptureCommand::SavePng,
        ScreenshotDoubleAction::All => ScreenshotCaptureCommand::All,
      }
    } else {
      ScreenshotCaptureCommand::Exit
    };
    apply_screenshot_capture_command(
      command,
      services,
      world,
      screenshot_ui,
      pending_screenshot_saves,
    );
    if world.state.current_overlay_kind() != Some(OverlayKind::ScreenshotCapture) {
      show_popup(services, ScreenshotModeToastKind::Exit);
    }
    services.input.clear();
    return true;
  }

  if pending_screenshot_hotkey.take().is_some() {
    run_quick_screenshot_action(services, pending_screenshot_saves);
    return true;
  }

  *pending_screenshot_hotkey = Some(PendingScreenshotHotkey::new());
  true
}

fn toggle_screensaver(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  screensaver_ui: &mut ScreensaverOverlayUi,
  random_id: RandomGeneratorId,
  lua_events: &mut LuaEventBroker,
) {
  let screensaver_active = world
    .state
    .runtime()
    .is_some_and(|runtime| runtime.overlays().get(OverlayKind::Screensaver).is_some());
  if screensaver_active {
    if let Some(id) = services.screensaver.stop() {
      services.log.close_session(id);
    }
    synchronize_lua_event_sessions(services, lua_events);
    let _ = world
      .state
      .remove_overlay_kind(OverlayKind::WindowSizeWarning);
    let _ = world.state.remove_overlay_kind(OverlayKind::Screensaver);
    services.input.clear();
    return;
  }

  let Some(entry) = select_screensaver(services, random_id) else {
    services.input.clear();
    return;
  };
  start_screensaver_session(services, world, screensaver_ui, lua_events, entry, None);
}

fn start_screensaver_session(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  screensaver_ui: &mut ScreensaverOverlayUi,
  lua_events: &mut LuaEventBroker,
  entry: PackageListEntry,
  manual_debug: Option<bool>,
) -> bool {
  let Some(package) = services.package.find_by_id(&entry.id) else {
    commands::log_package_start_error(
      services,
      &entry.id,
      "screensaver package was not found".to_string(),
    );
    services.input.clear();
    return false;
  };
  let entry_path = match services.package.validate_for_launch(&package) {
    Ok(path) => path,
    Err(error) => {
      commands::log_package_start_error(
        services,
        &package.id,
        format!("screensaver launch validation failed: {error}"),
      );
      services.input.clear();
      return false;
    }
  };
  let log_entry_path = entry_path.clone();
  let spec = crate::host_engine::services::LuaSessionSpec {
    package_id: package.mod_id.clone(),
    session_kind: LuaSessionKind::Screensaver,
    entry_path,
    fixed_delta: Duration::from_secs_f64(1.0 / 60.0),
    base_size: lua_session_base_size(services, LuaSessionKind::Screensaver),
    continue_data: None,
    best_data: None,
    save_game_enabled: false,
    save_best_enabled: false,
  };
  let api = crate::host_engine::services::LuaApiConfig {
    package_target_fps: package
      .screensaver
      .as_ref()
      .and_then(|config| config.target_fps)
      .map(|fps| fps as u16),
    player_fps_limit: services
      .storage
      .display_settings_profile()
      .game_list_fps
      .target_fps(),
    admission: Some(services.async_runtime.admission()),
    input_method: None,
    clipboard: None,
    debug_enabled: entry.debug || manual_debug.unwrap_or(false),
    key_actions: entry.key_actions.clone(),
    key_default_actions: entry.key_default_actions.clone(),
    keyboard: Default::default(),
    language_code: services.i18n.current_language_code().to_string(),
    missing_i18n_template: services
      .i18n
      .get_runtime_text("language_warning", "language_warning.missing"),
  };
  let session_log = services
    .log
    .open_session(
      crate::host_engine::services::LogSessionKind::Screensaver,
      &package.id,
    )
    .ok();
  let session = match services.lua.create_session_with_api(spec, api) {
    Ok(session) => session,
    Err(error) => {
      flush_lua_startup_diagnostics(
        services,
        session_log,
        LuaSessionKind::Screensaver,
        &error.diagnostic_commands,
      );
      let message = format!("{error}; entry={}", log_entry_path.display());
      if let Some(id) = session_log {
        services.log.error_session(id, LogSource::Lua, message);
        services.log.close_session(id);
      } else {
        commands::log_package_start_error(services, &package.id, message);
      }
      services.input.clear();
      return false;
    }
  };
  if let Some(previous) = services
    .screensaver
    .start(session, package.id.clone(), session_log)
  {
    services.log.close_session(previous);
  }
  synchronize_lua_event_sessions(services, lua_events);
  let _ = world
    .state
    .remove_overlay_kind(OverlayKind::WindowSizeWarning);
  let mut display = services.storage.display_settings_profile().clone();
  if manual_debug.is_none() && display.screensaver_order == DisplayOrderMode::Order {
    display.screensaver_sequence_cursor = display.screensaver_sequence_cursor.wrapping_add(1);
    if services
      .storage
      .write_display_settings_profile(&display, &mut services.log)
      .is_err()
    {
      storage_notice(services, "save_failed");
    }
  }
  screensaver_ui.start(&entry);
  world
    .state
    .push_screensaver_overlay(entry.min_width, entry.min_height);
  services.input.clear();
  true
}

fn handle_host_chord_input(
  services: &mut EngineServices,
  world: &RuntimeWorld,
  display_settings_ui: &mut DisplaySettingsUi,
  pending_recording: &mut Option<PendingHostHotkey>,
  pending_screensaver: &mut Option<PendingHostHotkey>,
  pending_toolbar: &mut Option<PendingHostHotkey>,
  host_actions: &[InputActionEvent],
) -> bool {
  if has_pressed_action(host_actions, HOST_KEY_RECORDING_PAUSE) {
    services.popup.dismiss(PopupDismissEvent::RecordingControl);
    *pending_recording = None;
    match services.recording.state() {
      RecordingState::Recording => {
        if services.recording.pause() {
          if let Some(capture_id) = services.recording.audio_capture()
            && let Err(error) = services.audio.pause_capture(capture_id)
          {
            services.log.warn_operation_failed(
              LogSource::Audio,
              "pause_recording_capture",
              capture_id.0.to_string(),
              error.to_string(),
            );
          }
          show_recording_popup(services, RecordingPopupKind::Pause);
        }
      }
      RecordingState::Paused => {
        if services.recording.resume() {
          if let Some(capture_id) = services.recording.audio_capture()
            && let Err(error) = services.audio.resume_capture(capture_id)
          {
            services.log.warn_operation_failed(
              LogSource::Audio,
              "resume_recording_capture",
              capture_id.0.to_string(),
              error.to_string(),
            );
          }
          show_recording_popup(services, RecordingPopupKind::Resume);
        }
      }
      RecordingState::Stopped | RecordingState::Finalizing => {}
    }
  }
  if has_pressed_action(host_actions, HOST_KEY_RECORDING) {
    services.popup.dismiss(PopupDismissEvent::RecordingControl);
    *pending_recording = Some(PendingHostHotkey::new());
  }
  let screensaver_pressed = has_pressed_action(host_actions, HOST_KEY_SCREENSAVER);
  let toolbar_pressed = has_pressed_action(host_actions, HOST_KEY_TOP_TOOLBAR);
  let toolbar_switch_pressed = has_pressed_action(host_actions, HOST_KEY_TOP_TOOLBAR_SWITCH);

  if world.state.current_ui_kind() == Some(UiNodeKind::ToolbarCustom)
    && (toolbar_pressed || toolbar_switch_pressed)
  {
    *pending_toolbar = None;
    return true;
  }

  if world.state.current_overlay_kind() == Some(OverlayKind::ScreenshotCapture)
    && screensaver_pressed
  {
    return true;
  }

  if toolbar_switch_pressed {
    *pending_toolbar = None;
    toggle_toolbar_enabled(services, display_settings_ui);
  }
  if screensaver_pressed {
    *pending_screensaver = Some(PendingHostHotkey::new());
  }
  if toolbar_pressed {
    *pending_toolbar = Some(PendingHostHotkey::new());
  }
  false
}

/// Group host matches by physical key or focus change without altering the input journal.
fn host_action_batches(notifications: &[InputNotification]) -> Vec<Vec<InputActionEvent>> {
  let mut batches = Vec::new();
  let mut actions = Vec::new();
  for notification in notifications {
    match notification {
      InputNotification::Key { .. } | InputNotification::Focus { .. } => {
        if !actions.is_empty() {
          batches.push(std::mem::take(&mut actions));
        }
      }
      InputNotification::Action {
        event,
        system: true,
      } => actions.push(event.clone()),
      InputNotification::Action { system: false, .. }
      | InputNotification::Text { .. }
      | InputNotification::TerminalKey(_) => {}
    }
  }
  if !actions.is_empty() {
    batches.push(actions);
  }
  batches
}

fn has_pressed_action(events: &[InputActionEvent], action: &str) -> bool {
  events
    .iter()
    .any(|event| event.state == KeyState::Pressed && event.action == action)
}

#[allow(clippy::too_many_arguments)]
fn update_pending_host_hotkeys(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  screensaver_ui: &mut ScreensaverOverlayUi,
  random_id: RandomGeneratorId,
  toolbar: &mut TopToolbarRuntime,
  pending_recording: &mut Option<PendingHostHotkey>,
  auto_recording: &mut AutoRecordingRuntime,
  pending_screensaver: &mut Option<PendingHostHotkey>,
  pending_toolbar: &mut Option<PendingHostHotkey>,
  lua_events: &mut LuaEventBroker,
  dt: Duration,
) {
  if pending_recording
    .as_mut()
    .is_some_and(|pending| !pending.update(dt))
  {
    *pending_recording = None;
    toggle_recording(services, auto_recording);
  }
  if pending_screensaver
    .as_mut()
    .is_some_and(|pending| !pending.update(dt))
  {
    *pending_screensaver = None;
    toggle_screensaver(services, world, screensaver_ui, random_id, lua_events);
  }
  if pending_toolbar
    .as_mut()
    .is_some_and(|pending| !pending.update(dt))
  {
    *pending_toolbar = None;
    if world.state.current_ui_kind() != Some(UiNodeKind::ToolbarCustom) {
      toolbar.cycle();
    }
  }
}

fn toggle_recording(services: &mut EngineServices, auto: &mut AutoRecordingRuntime) {
  match services.recording.state() {
    RecordingState::Stopped => {
      if start_recording(services) {
        auto.game_owner = None;
        auto.restart_after_split = false;
        auto.manually_stopped = false;
        services.log.info_message(
          LogSource::Runtime,
          HostLogMessage::new(
            "log_info.external.operation",
            "Host {operation} operation entered {state}.",
          )
          .param("operation", "recording")
          .param("state", "started"),
        );
        show_recording_popup(services, RecordingPopupKind::Start);
      }
    }
    RecordingState::Recording | RecordingState::Paused => {
      if stop_recording(services) {
        auto.seen_game = services.game.session_token();
        auto.game_owner = None;
        auto.manually_stopped = true;
        auto.restart_after_split = false;
        services.log.info_message(
          LogSource::Runtime,
          HostLogMessage::new(
            "log_info.external.operation",
            "Host {operation} operation entered {state}.",
          )
          .param("operation", "recording")
          .param("state", "finalizing"),
        );
        show_recording_popup(services, RecordingPopupKind::Stop);
      }
    }
    RecordingState::Finalizing => {}
  }
}

fn start_recording(services: &mut EngineServices) -> bool {
  let Some(frame) = services.recording.capture_last_frame() else {
    services.log.warn_operation_failed(
      LogSource::Runtime,
      "start_recording",
      "last_presented_frame",
      "no frame is available",
    );
    return false;
  };
  let frame_rate = Some(
    services
      .storage
      .read_recording_profile_or_default(&mut services.log)
      .capture_frame_rate
      .value(),
  );
  if !services
    .recording
    .start(frame, frame_rate, &services.storage)
  {
    return false;
  }
  if let Some(path) = services.recording.pending_audio_path() {
    let path_display = path.display().to_string();
    match services.audio.start_capture(path) {
      Ok(capture_id) => {
        let _ = services.recording.attach_audio_capture(capture_id);
      }
      Err(error) => services.log.warn_operation_failed(
        LogSource::Audio,
        "start_recording_capture",
        path_display,
        error.to_string(),
      ),
    }
  }
  true
}

fn stop_recording(services: &mut EngineServices) -> bool {
  if let Some(capture_id) = services.recording.audio_capture()
    && let Err(error) = services.audio.stop_capture(capture_id)
  {
    let _ = services.recording.detach_audio_capture(capture_id);
    services.log.warn_operation_failed(
      LogSource::Audio,
      "finalize_recording_capture",
      capture_id.0.to_string(),
      error.to_string(),
    );
  }
  services.recording.stop(&services.async_runtime)
}

fn end_finished_game_recording(services: &mut EngineServices, auto: &mut AutoRecordingRuntime) {
  if auto.game_owner.is_some() && auto.game_owner != services.game.session_token() {
    auto.game_owner = None;
    auto.restart_after_split = false;
    if matches!(
      services.recording.state(),
      RecordingState::Recording | RecordingState::Paused
    ) {
      stop_recording(services);
    }
  }
}

fn update_auto_recording(
  services: &mut EngineServices,
  auto: &mut AutoRecordingRuntime,
  presented_game: Option<tg_service_lua::LuaSessionToken>,
) {
  let profile_revision = services.storage.recording_profile_revision();
  if auto.profile_revision != profile_revision {
    auto.profile = services
      .storage
      .read_recording_profile_or_default(&mut services.log);
    auto.profile_revision = services.storage.recording_profile_revision();
  }
  let profile = &auto.profile;
  if let Some(token) = presented_game
    && auto.seen_game != Some(token)
    && services.recording.state() != RecordingState::Finalizing
  {
    auto.seen_game = Some(token);
    if profile.auto_recording == AutoRecordingMode::Game
      && auto.startup_mode != AutoRecordingMode::Host
      && services.recording.state() == RecordingState::Stopped
      && !auto.restart_after_split
    {
      if start_recording(services) {
        auto.game_owner = Some(token);
        show_recording_popup(services, RecordingPopupKind::Start);
      }
      return;
    }
  }
  if services.recording.state() == RecordingState::Recording
    && (services.recording.segment_full()
      || profile
        .auto_split
        .duration()
        .is_some_and(|duration| services.recording.snapshot().active_duration >= duration))
  {
    if stop_recording(services) {
      auto.restart_after_split = true;
    }
    return;
  }

  if services.recording.state() == RecordingState::Stopped && auto.restart_after_split {
    auto.restart_after_split = false;
    if start_recording(services) {
      show_recording_popup(services, RecordingPopupKind::AutoSplit);
    }
    return;
  }

  if auto.should_start_host(services.recording.state()) && start_recording(services) {
    auto.host_started = true;
    services.log.info_message(
      LogSource::Runtime,
      HostLogMessage::new(
        "log_info.external.operation",
        "Host {operation} operation entered {state}.",
      )
      .param("operation", "automatic_recording")
      .param("state", "started"),
    );
    show_recording_popup(services, RecordingPopupKind::Start);
  }
}

fn show_recording_popup(services: &mut EngineServices, kind: RecordingPopupKind) {
  let mode = services
    .storage
    .read_recording_profile_or_default(&mut services.log)
    .popup;
  let visible = match kind {
    RecordingPopupKind::AutoSplit => mode.shows_split(),
    RecordingPopupKind::Pause | RecordingPopupKind::Resume => mode.shows_pause_resume(),
    RecordingPopupKind::Start | RecordingPopupKind::Stop => mode.shows_start_stop(),
  };
  if !visible {
    return;
  }
  let (key, color) = match kind {
    RecordingPopupKind::AutoSplit => (
      "recording_settings.popup.auto_split",
      TextColor::Rgb {
        r: 249,
        g: 232,
        b: 147,
      },
    ),
    RecordingPopupKind::Pause => (
      "recording_settings.popup.pause",
      TextColor::Rgb {
        r: 249,
        g: 232,
        b: 147,
      },
    ),
    RecordingPopupKind::Start => (
      "recording_settings.popup.start",
      TextColor::Rgb {
        r: 95,
        g: 215,
        b: 105,
      },
    ),
    RecordingPopupKind::Resume => (
      "recording_settings.popup.resume",
      TextColor::Rgb {
        r: 95,
        g: 215,
        b: 105,
      },
    ),
    RecordingPopupKind::Stop => (
      "recording_settings.popup.stop",
      TextColor::Rgb {
        r: 255,
        g: 76,
        b: 76,
      },
    ),
  };
  services.popup.show(PopupRequest {
    text: services.i18n.get_runtime_text("recording_settings", key),
    color,
    duration: Duration::from_secs(2),
    dismiss_on: vec![PopupDismissEvent::RecordingControl],
    replaceable: true,
    persistent: false,
  });
}

fn toggle_toolbar_enabled(
  services: &mut EngineServices,
  display_settings_ui: &mut DisplaySettingsUi,
) {
  let mut profile = services.storage.display_settings_profile().clone();
  profile.top_toolbar = !profile.top_toolbar;
  if services
    .storage
    .write_display_settings_profile(&profile, &mut services.log)
    .is_ok()
  {
    display_settings_ui.set_top_toolbar(profile.top_toolbar);
  } else {
    storage_notice(services, "save_failed");
  }
}

fn select_screensaver(
  services: &mut EngineServices,
  random_id: RandomGeneratorId,
) -> Option<PackageListEntry> {
  let profile = services.storage.launch_profile().ok()?;
  let mut entries = services.package.screensaver_list();
  entries.retain(|entry| profile.in_rotation(&entry.id));
  for entry in &mut entries {
    entry.debug = profile
      .screensaver(&entry.id)
      .map_or(profile.defaults.debug, |state| state.debug);
  }
  if entries.is_empty() {
    return None;
  }
  entries.sort_by(|a, b| profile.compare_rotation(&a.id, &b.id));
  let display = services.storage.display_settings_profile();
  let index = match display.screensaver_order {
    DisplayOrderMode::Random => services.random.int_range(
      &mut services.runtime_objects.random_generators,
      random_id,
      0,
      entries.len() as i64,
    )? as usize,
    DisplayOrderMode::Order => {
      sequential_screensaver_index(display.screensaver_sequence_cursor, entries.len())?
    }
  };
  entries.get(index).cloned()
}

fn sequential_screensaver_index(cursor: u64, enabled_count: usize) -> Option<usize> {
  (enabled_count > 0).then(|| (cursor % enabled_count as u64) as usize)
}

fn update_pending_screenshot_hotkey(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  screenshot_ui: &mut ScreenshotCaptureUi,
  pending_screenshot_hotkey: &mut Option<PendingScreenshotHotkey>,
) {
  let Some(pending) = pending_screenshot_hotkey else {
    return;
  };
  if pending.update(world.clock.delta_time()) {
    return;
  }
  *pending_screenshot_hotkey = None;
  start_screenshot_capture(services, world, screenshot_ui);
}

fn start_screenshot_capture(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  screenshot_ui: &mut ScreenshotCaptureUi,
) {
  let Some(frame) = services.screenshot.capture_last_frame() else {
    services.log.warn_operation_failed(
      LogSource::Render,
      "start_screenshot",
      "last_presented_frame",
      "no frame is available",
    );
    services.input.clear();
    return;
  };
  let screenshot_profile = services
    .storage
    .read_screenshot_profile_or_default(&mut services.log);
  let show_guide = !screenshot_profile.guide_seen;
  let profile = synchronize_key_bindings_profile(services, false);
  screenshot_ui.set_host_key_params(host_key_rich_text_params(&profile));
  screenshot_ui.start(frame, show_guide, screenshot_profile.auto_exit);
  world.state.push_screenshot_capture_overlay();
  services.popup.suspend_source(CONTINUE_POPUP_SOURCE);
  if show_guide {
    services
      .popup
      .resume_source(ScreenshotCaptureUi::GUIDE_SOURCE);
    services
      .popup
      .enqueue(screenshot_ui.guide_popup(&services.i18n));
  }
  show_popup(services, ScreenshotModeToastKind::Enter);
  services.input.clear();
}

fn run_quick_screenshot_action(
  services: &mut EngineServices,
  pending_screenshot_saves: &mut HashMap<TaskId, PendingScreenshotSave>,
) {
  let Some(frame) = services.screenshot.capture_last_frame() else {
    services.log.warn_operation_failed(
      LogSource::Render,
      "quick_screenshot",
      "last_presented_frame",
      "no frame is available",
    );
    return;
  };
  let rect = crate::host_engine::services::ScreenshotRect {
    x: 0,
    y: 0,
    width: frame.width(),
    height: frame.height(),
  };
  let action = services
    .storage
    .read_screenshot_profile_or_default(&mut services.log)
    .double_action;
  let command = match action {
    ScreenshotDoubleAction::Copy => ScreenshotCaptureCommand::Copy,
    ScreenshotDoubleAction::CopyRichText => ScreenshotCaptureCommand::CopyRichText,
    ScreenshotDoubleAction::All => ScreenshotCaptureCommand::All,
    ScreenshotDoubleAction::SavePng => ScreenshotCaptureCommand::SavePng,
  };
  execute_capture(services, frame, rect, command, pending_screenshot_saves);
}

fn execute_capture(
  services: &mut EngineServices,
  frame: crate::host_engine::services::ComposedFrame,
  rect: crate::host_engine::services::ScreenshotRect,
  command: ScreenshotCaptureCommand,
  pending: &mut HashMap<TaskId, PendingScreenshotSave>,
) -> bool {
  let copy_succeeded = match command {
    ScreenshotCaptureCommand::Copy | ScreenshotCaptureCommand::All => {
      Some(copy_screenshot_text(services, &frame, rect))
    }
    ScreenshotCaptureCommand::CopyRichText => {
      Some(copy_screenshot_rich_text(services, &frame, rect))
    }
    ScreenshotCaptureCommand::SavePng => None,
    ScreenshotCaptureCommand::Exit => return false,
  };
  let save = if matches!(
    command,
    ScreenshotCaptureCommand::SavePng | ScreenshotCaptureCommand::All
  ) {
    match submit_screenshot_png(services, frame, rect) {
      Ok(task_id) => {
        pending.insert(task_id, PendingScreenshotSave { progress: 0.0 });
        ScreenshotSaveState::Loading
      }
      Err(error) => error,
    }
  } else if services
    .screenshot
    .write_json(&services.storage, &frame, rect, None, &mut services.log)
    .is_some()
  {
    ScreenshotSaveState::HistorySaved
  } else {
    ScreenshotSaveState::HistoryFailed
  };
  show_popup(
    services,
    ScreenshotModeToastKind::Operation {
      copy_succeeded,
      save: Some(save),
    },
  );
  copy_succeeded != Some(false)
    && matches!(
      save,
      ScreenshotSaveState::HistorySaved | ScreenshotSaveState::Loading
    )
}

fn apply_screenshot_capture_command(
  command: ScreenshotCaptureCommand,
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  screenshot_ui: &mut ScreenshotCaptureUi,
  pending_screenshot_saves: &mut HashMap<TaskId, PendingScreenshotSave>,
) {
  if command == ScreenshotCaptureCommand::Exit {
    finish_screenshot_capture(services, world, screenshot_ui);
  } else if let Some((frame, rect)) = screenshot_ui.current_selection()
    && execute_capture(services, frame, rect, command, pending_screenshot_saves)
  {
    screenshot_ui.clear_selection();
    if screenshot_ui.auto_exit() {
      finish_screenshot_capture(services, world, screenshot_ui);
    }
  }
}

fn finish_screenshot_capture(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
  screenshot_ui: &mut ScreenshotCaptureUi,
) {
  let _ = world
    .state
    .remove_overlay_kind(OverlayKind::ScreenshotCapture);
  screenshot_ui.finish();
  // Keys observed while capture owns input must not leak into restored game action bindings.

  services.input.clear();
  let _ = services.input.take_raw_key_events();
  while services.input.next_action_event().is_some() {}
}

/// Copy the selected frame as plain text, logging clipboard rejection and returning success.
///
/// # Arguments
///
/// * `services` - The application services supplied by the lifecycle phase.
/// * `frame` - The composed terminal-cell frame.
/// * `rect` - The rectangular region in terminal cells.
pub(super) fn copy_screenshot_text(
  services: &mut EngineServices,
  frame: &crate::host_engine::services::ComposedFrame,
  rect: crate::host_engine::services::ScreenshotRect,
) -> bool {
  let text = ScreenshotService::plain_text(frame, rect);
  let copied = services.clipboard.borrow_mut().write_text(&text);
  if !copied {
    services.log.warn_operation_failed(
      LogSource::Storage,
      "copy_screenshot_text",
      "clipboard",
      "clipboard rejected the text",
    );
  }
  copied
}

/// Copy the selected frame as tagged rich text, logging clipboard rejection and returning
/// success.
///
/// # Arguments
///
/// * `services` - The application services supplied by the lifecycle phase.
/// * `frame` - The composed terminal-cell frame.
/// * `rect` - The rectangular region in terminal cells.
pub(super) fn copy_screenshot_rich_text(
  services: &mut EngineServices,
  frame: &crate::host_engine::services::ComposedFrame,
  rect: crate::host_engine::services::ScreenshotRect,
) -> bool {
  let text = ScreenshotService::rich_text(frame, rect);
  let copied = services.clipboard.borrow_mut().write_text(&text);
  if !copied {
    services.log.warn_operation_failed(
      LogSource::Storage,
      "copy_screenshot_rich_text",
      "clipboard",
      "clipboard rejected the text",
    );
  }
  copied
}

/// Persist the structured capture and queue PNG export using the configured fonts and deployment
/// root.
///
/// # Arguments
///
/// * `services` - The application services supplied by the lifecycle phase.
/// * `frame` - The composed terminal-cell frame.
/// * `rect` - The rectangular region in terminal cells.
fn submit_screenshot_png(
  services: &mut EngineServices,
  frame: crate::host_engine::services::ComposedFrame,
  rect: crate::host_engine::services::ScreenshotRect,
) -> Result<TaskId, ScreenshotSaveState> {
  let fonts = services
    .storage
    .read_screenshot_profile_or_default(&mut services.log)
    .fonts;
  submit_png_with_fonts(services, frame, rect, fonts)
}

fn submit_png_with_fonts(
  services: &mut EngineServices,
  frame: crate::host_engine::services::ComposedFrame,
  rect: crate::host_engine::services::ScreenshotRect,
  fonts: Vec<String>,
) -> Result<TaskId, ScreenshotSaveState> {
  let png_path = ScreenshotService::next_png_path(&services.storage);
  let task = ScreenshotTask {
    frame,
    selection: rect,
    png_path,
    fonts,
    deployment_root: services.storage.root_dir().to_path_buf(),
  };
  use tg_service_async::AsyncJob;
  let bytes =
    <ScreenshotTask as AsyncJob<crate::host_engine::app::EngineEvent>>::retained_bytes(&task);
  let lease = services
    .async_runtime
    .admission()
    .reserve(bytes)
    .map_err(|_| ScreenshotSaveState::Rejected)?;
  let source = services
    .screenshot
    .write_json(
      &services.storage,
      &task.frame,
      rect,
      Some(&task.png_path),
      &mut services.log,
    )
    .ok_or(ScreenshotSaveState::HistoryFailed)?;
  let id = lease.id();
  services.async_runtime.submit_reserved(lease, task);
  services.screenshot.register_source_export(id, source);
  Ok(id)
}

fn submit_font_preview_png(
  services: &mut EngineServices,
  fonts: Vec<String>,
  pending_screenshot_saves: &mut HashMap<TaskId, PendingScreenshotSave>,
) {
  let frame = ScreenshotService::font_preview_frame();
  let Some(rect) = ScreenshotService::whole_frame_rect(&frame) else {
    return;
  };
  let task_id = match submit_png_with_fonts(services, frame, rect, fonts) {
    Ok(id) => id,
    Err(error) => {
      show_popup(
        services,
        ScreenshotModeToastKind::Operation {
          copy_succeeded: None,
          save: Some(error),
        },
      );
      return;
    }
  };
  pending_screenshot_saves.insert(task_id, PendingScreenshotSave { progress: 0.0 });
  show_popup(
    services,
    ScreenshotModeToastKind::Operation {
      copy_succeeded: None,
      save: Some(ScreenshotSaveState::Loading),
    },
  );
}

#[cfg(test)]
mod tests {
  use std::path::PathBuf;
  use std::time::Duration;

  use super::{
    AutoRecordingRuntime, cursor_when_terminal_focused, defer_script_actions,
    format_lua_fault_message, has_pressed_action, replace_lua_resize_size,
    sequential_screensaver_index,
  };
  use crate::host_engine::services::{
    AutoRecordingMode, InputActionEvent, InputEventType, KeyState, LuaErrorStage, LuaEventBroker,
    LuaEventData, LuaExecutionStats, LuaSessionDiagnostics, LuaSessionError, LuaSessionKind,
    LuaSessionToken, MouseEvent, MouseEventKind, RecordingProfile, RecordingState, Rect,
    SystemEvent,
  };

  #[test]
  fn overlay_stack_preserves_game_edges_without_live_saver() {
    use super::{EngineServices, OverlayKind, RuntimeWorld, queue_lua_overlay_transitions};
    let root = std::env::temp_dir().join(format!(
      "tg-overlay-test-{}-{}",
      std::process::id(),
      std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let mut services = EngineServices::for_test(root.clone());
    let mut world = RuntimeWorld::new();
    world.state.enter_runtime();
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(
      Some(LuaSessionToken {
        kind: LuaSessionKind::Game,
        generation: 1,
      }),
      Some(LuaSessionToken {
        kind: LuaSessionKind::Screensaver,
        generation: 1,
      }),
    );

    world.state.push_screensaver_overlay(0, 0);
    world.state.push_window_size_overlay(100, 30);
    world.state.push_window_size_overlay(110, 30);
    world
      .state
      .remove_overlay_kind(OverlayKind::WindowSizeWarning);
    world.state.remove_overlay_kind(OverlayKind::Screensaver);
    world.state.push_screensaver_overlay(0, 0);
    world.state.pop_overlay();
    queue_lua_overlay_transitions(&mut services, &mut world, &mut broker, 42);
    queue_lua_overlay_transitions(&mut services, &mut world, &mut broker, 43);

    let game = broker.drain_frame(LuaSessionKind::Game);
    assert_eq!(game.len(), 4);
    assert!(
      game
        .windows(2)
        .all(|pair| pair[0].event.sequence < pair[1].event.sequence)
    );
    for (delivery, started) in game.iter().zip([true, false, true, false]) {
      assert_eq!(delivery.event.frame, 42);
      assert_eq!(delivery.event.data, LuaEventData::Overlay { started });
    }
    assert!(broker.drain_frame(LuaSessionKind::Screensaver).is_empty());
    assert!(broker.drain_frame(LuaSessionKind::Game).is_empty());
    drop(services);
    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn skipping_actions_defers_both_tap_edges_but_keeps_keys_and_closing_releases() {
    use crate::host_engine::services::{LuaActionState, LuaEventRoute};
    let game = LuaSessionToken {
      kind: LuaSessionKind::Game,
      generation: 1,
    };
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(game), None);
    for state in [LuaActionState::Pressed, LuaActionState::Released] {
      broker
        .push_owned(
          game,
          1,
          LuaEventData::Action {
            action: "tap".into(),
            state,
          },
          LuaEventRoute::Input { generation: 0 },
        )
        .unwrap();
    }
    broker
      .push_owned(
        game,
        1,
        LuaEventData::Key {
          key: "esc".into(),
          state: LuaActionState::Pressed,
        },
        LuaEventRoute::Input { generation: 0 },
      )
      .unwrap();
    broker
      .push_owned(
        game,
        1,
        LuaEventData::Action {
          action: "old".into(),
          state: LuaActionState::Released,
        },
        LuaEventRoute::InputRelease,
      )
      .unwrap();
    broker
      .push_owned(
        game,
        1,
        LuaEventData::Input {
          text: "submitted".into(),
        },
        LuaEventRoute::Input { generation: 0 },
      )
      .unwrap();
    let batch = broker.drain_frame(LuaSessionKind::Game).into();
    let remaining = defer_script_actions(&mut broker, LuaSessionKind::Game, batch);
    assert_eq!(remaining.len(), 3);
    assert!(matches!(remaining[0].event.data, LuaEventData::Key { .. }));
    assert_eq!(remaining[1].route, LuaEventRoute::InputRelease);
    assert!(matches!(
      remaining[2].event.data,
      LuaEventData::Input { .. }
    ));
    let next = broker.drain_frame(LuaSessionKind::Game);
    assert_eq!(next.len(), 2);
    assert!(matches!(
      next[0].event.data,
      LuaEventData::Action {
        state: LuaActionState::Pressed,
        ..
      }
    ));
    assert!(matches!(
      next[1].event.data,
      LuaEventData::Action {
        state: LuaActionState::Released,
        ..
      }
    ));
  }

  #[test]
  fn input_method_stays_free_through_unconfirmed_boot_and_focus_loss() {
    use crate::host_engine::services::{
      ImPolicy, InputService, Key, KeyEvent, KeyEventKind, LogService,
    };
    use tg_service_input::FocusEvent;
    let mut input = InputService::new();
    let mut log = LogService::new();
    assert_eq!(
      super::input_method_policy(&input, false, false),
      ImPolicy::Free
    );
    input.queue_key_event(
      KeyEvent {
        key: Key::A,
        kind: KeyEventKind::Press,
      },
      &mut log,
    );
    input.poll();
    assert_eq!(
      super::input_method_policy(&input, false, false),
      ImPolicy::Free
    );
    input.queue_system_event(SystemEvent::Focus(FocusEvent { gained: false }), &mut log);
    input.poll();
    input.clear();
    input.begin_frame();
    assert_eq!(
      super::input_method_policy(&input, false, false),
      ImPolicy::Free
    );
    input.queue_system_event(SystemEvent::Focus(FocusEvent { gained: true }), &mut log);
    input.poll();
    assert_eq!(
      super::input_method_policy(&input, false, false),
      ImPolicy::ForceAscii
    );
    assert_eq!(
      super::input_method_policy(&input, true, false),
      ImPolicy::Free
    );
    assert_eq!(
      super::input_method_policy(&input, false, true),
      ImPolicy::Free
    );
    input.queue_system_event(SystemEvent::Focus(FocusEvent { gained: false }), &mut log);
    input.poll();
    assert_eq!(
      super::input_method_policy(&input, false, false),
      ImPolicy::Free
    );
  }

  #[test]
  fn terminal_focus_gates_final_input_cursor() {
    assert_eq!(
      cursor_when_terminal_focused(Some((4, 7)), true),
      Some((4, 7))
    );
    assert_eq!(cursor_when_terminal_focused(Some((4, 7)), false), None);
    assert_eq!(cursor_when_terminal_focused(None, true), None);
  }

  #[test]
  fn lua_fault_log_does_not_append_stale_successful_callback_stats() {
    let error = LuaSessionError {
      package_id: "test_package".to_string(),
      session_kind: LuaSessionKind::Game,
      stage: LuaErrorStage::ExecutionLimit,
      callback: Some("Render"),
      message: "instructions execution limit exceeded: elapsed_ms=15.000; time_limit_ms=75.000; instructions=201000; instruction_limit=200000".to_string(),
      diagnostic_commands: Vec::new(),
    };
    let diagnostics = LuaSessionDiagnostics {
      entry_path: PathBuf::from("scripts/main.lua"),
      stats: LuaExecutionStats {
        instructions: 0,
        elapsed: Duration::ZERO,
        memory_bytes: 1,
      },
      memory_bytes: 97_617,
    };

    let message = format_lua_fault_message(&error, Some(&diagnostics));
    assert!(message.contains("instructions=201000; instruction_limit=200000"));
    assert!(message.contains("memory_bytes=97617"));
    assert!(!message.contains("instructions=0"));
    assert!(!message.contains("elapsed_ms=0"));
  }

  #[test]
  fn screensaver_sequence_handles_empty_and_changed_enabled_lists() {
    assert_eq!(sequential_screensaver_index(8, 0), None);
    assert_eq!(sequential_screensaver_index(8, 5), Some(3));
    assert_eq!(sequential_screensaver_index(5, 5), Some(0));
  }

  #[test]
  fn host_hotkeys_are_matched_by_semantic_action() {
    let events = vec![InputActionEvent {
      event_type: InputEventType::Keyboard,
      action: "host_key.screenshot".to_string(),
      state: KeyState::Pressed,
    }];
    assert!(has_pressed_action(&events, "host_key.screenshot"));
    assert!(!has_pressed_action(&events, "host_key.recording"));
  }

  #[test]
  fn host_chord_flags_keep_specific_commands_exclusive_and_preserve_game_matches() {
    use super::action_map::{
      HOST_KEY_RECORDING, HOST_KEY_RECORDING_PAUSE, HOST_KEY_SCREENSHOT, HOST_KEY_TOP_TOOLBAR,
      HOST_KEY_TOP_TOOLBAR_SWITCH,
    };
    use super::{HostChordFlags, host_action_batches};
    use crate::host_engine::services::{
      ActionMapEntry, InputNotification, InputService, Key, KeyEvent, KeyEventKind, LogService,
      translate_action_map,
    };

    for (key, token, base_action, specific_action) in [
      (
        Key::Fn(2),
        "f2",
        HOST_KEY_RECORDING,
        HOST_KEY_RECORDING_PAUSE,
      ),
      (
        Key::Fn(5),
        "f5",
        HOST_KEY_TOP_TOOLBAR,
        HOST_KEY_TOP_TOOLBAR_SWITCH,
      ),
    ] {
      for base_priority in [0, 10] {
        let mut input = InputService::new();
        let mut log = LogService::new();
        input.load_system_key_bindings(
          translate_action_map(&[
            ActionMapEntry {
              action: base_action.into(),
              description: String::new(),
              keys: vec![vec![token.into()]],
              priority: base_priority,
            },
            ActionMapEntry {
              action: specific_action.into(),
              description: String::new(),
              keys: vec![vec!["q".into(), token.into()]],
              priority: 0,
            },
          ])
          .unwrap(),
        );
        input.load_key_bindings(
          translate_action_map(&[ActionMapEntry {
            action: "game_action".into(),
            description: String::new(),
            keys: vec![vec![token.into()]],
            priority: 100,
          }])
          .unwrap(),
        );
        input.begin_frame();
        for key in [Key::Q, key] {
          input.queue_key_event(
            KeyEvent {
              key,
              kind: KeyEventKind::Press,
            },
            &mut log,
          );
        }
        input.poll();
        let batches = host_action_batches(input.notifications());
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].len(), 2);
        let flags = HostChordFlags::new(&batches[0]);
        assert!(flags.allows(HOST_KEY_SCREENSHOT));
        let accepted = batches[0]
          .iter()
          .filter(|event| flags.allows(&event.action))
          .map(|event| event.action.as_str())
          .collect::<Vec<_>>();
        assert_eq!(accepted, [specific_action]);
        assert!(
          input
            .notifications()
            .iter()
            .any(|notification| matches!(notification,
              InputNotification::Action { event, system: false }
                if event.action == "game_action" && event.state == KeyState::Pressed
            ))
        );

        input.begin_frame();
        input.queue_key_event(
          KeyEvent {
            key,
            kind: KeyEventKind::Press,
          },
          &mut log,
        );
        input.poll();
        assert!(
          !host_action_batches(input.notifications())
            .iter()
            .flatten()
            .any(|event| event.state == KeyState::Pressed)
        );
        input.begin_frame();
        input.queue_key_event(
          KeyEvent {
            key: Key::Q,
            kind: KeyEventKind::Release,
          },
          &mut log,
        );
        input.queue_key_event(
          KeyEvent {
            key,
            kind: KeyEventKind::Release,
          },
          &mut log,
        );
        input.poll();
        let released = host_action_batches(input.notifications())
          .into_iter()
          .flatten()
          .filter(|event| event.state == KeyState::Released)
          .map(|event| event.action)
          .collect::<Vec<_>>();
        assert_eq!(released, [specific_action, base_action]);
      }
    }
  }

  #[test]
  fn host_chord_flags_reset_between_physical_changes_within_one_frame() {
    use super::action_map::{HOST_KEY_RECORDING, HOST_KEY_RECORDING_PAUSE};
    use super::{HostChordFlags, host_action_batches};
    use crate::host_engine::services::{
      ActionMapEntry, InputService, Key, KeyEvent, KeyEventKind, LogService, translate_action_map,
    };
    let mut input = InputService::new();
    let mut log = LogService::new();
    input.load_system_key_bindings(
      translate_action_map(&[
        ActionMapEntry {
          action: HOST_KEY_RECORDING.into(),
          description: String::new(),
          keys: vec![vec!["f2".into()]],
          priority: 0,
        },
        ActionMapEntry {
          action: HOST_KEY_RECORDING_PAUSE.into(),
          description: String::new(),
          keys: vec![vec!["q".into(), "f2".into()]],
          priority: 0,
        },
      ])
      .unwrap(),
    );
    input.begin_frame();
    for (key, kind) in [
      (Key::Q, KeyEventKind::Press),
      (Key::Fn(2), KeyEventKind::Press),
      (Key::Fn(2), KeyEventKind::Release),
      (Key::Q, KeyEventKind::Release),
      (Key::Fn(2), KeyEventKind::Press),
      (Key::Q, KeyEventKind::Press),
    ] {
      input.queue_key_event(KeyEvent { key, kind }, &mut log);
    }
    input.poll();
    let accepted = host_action_batches(input.notifications())
      .into_iter()
      .flat_map(|batch| {
        let flags = HostChordFlags::new(&batch);
        batch
          .into_iter()
          .filter(move |event| event.state == KeyState::Pressed && flags.allows(&event.action))
      })
      .map(|event| event.action)
      .collect::<Vec<_>>();
    assert_eq!(
      accepted,
      [
        HOST_KEY_RECORDING_PAUSE,
        HOST_KEY_RECORDING,
        HOST_KEY_RECORDING_PAUSE
      ]
    );
  }

  #[test]
  fn host_auto_recording_uses_the_startup_snapshot() {
    let mut disabled = AutoRecordingRuntime::new(RecordingProfile::default(), 0);
    disabled.profile.auto_recording = AutoRecordingMode::Host;
    assert!(!disabled.should_start_host(RecordingState::Stopped));

    let profile = RecordingProfile {
      auto_recording: AutoRecordingMode::Host,
      ..Default::default()
    };
    let mut enabled = AutoRecordingRuntime::new(profile, 0);
    assert!(enabled.should_start_host(RecordingState::Stopped));
    assert!(!enabled.should_start_host(RecordingState::Recording));
    enabled.manually_stopped = true;
    assert!(!enabled.should_start_host(RecordingState::Stopped));
  }

  #[test]
  fn lua_mouse_coordinates_are_clipped_and_mapped_to_the_base_viewport() {
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(
      Some(LuaSessionToken {
        kind: LuaSessionKind::Game,
        generation: 1,
      }),
      None,
    );
    let mut layout = tg_service_layout::LayoutService::new();
    layout.resize_physical(40, 20);
    layout.set_developer_viewport(Rect {
      x: 10,
      y: 3,
      width: 20,
      height: 10,
    });
    let mut canvas = tg_service_canvas::CanvasService::new();
    canvas.begin_frame(&layout);
    let mut objects = tg_service_lua::LuaObjectPool::new();
    objects.ui().prepare_canvas(&mut canvas, &layout);
    for x in [12, 9] {
      let events = objects.route_canvas_mouse(
        &canvas,
        MouseEvent {
          kind: MouseEventKind::Move,
          button: None,
          scroll: None,
          x,
          y: 7,
        },
      );
      for event in events {
        broker.push_system(1, event).unwrap();
      }
    }

    let events = broker.drain_frame(LuaSessionKind::Game);
    assert_eq!(events.len(), 1);
    assert!(matches!(
      events[0].event.data,
      LuaEventData::Mouse { x: 2, y: 4, .. }
    ));
  }

  #[test]
  fn lua_resize_event_exposes_the_session_base_size() {
    let mut data = LuaEventData::Resize {
      width: 160,
      height: 50,
    };

    replace_lua_resize_size(
      &mut data,
      crate::host_engine::services::Size {
        width: 120,
        height: 40,
      },
    );

    assert_eq!(
      data,
      LuaEventData::Resize {
        width: 120,
        height: 40,
      }
    );
  }
}

#[cfg(test)]
#[test]
fn rotation_cursor_commits_only_after_successful_init() {
  use std::fs;
  let root = std::env::temp_dir().join(format!(
    "tg-rotation-{}",
    SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos()
  ));
  let dir = root.join("data/mod/screensaver/probe");
  fs::create_dir_all(dir.join("scripts")).unwrap();
  fs::create_dir_all(root.join("data/profiles")).unwrap();
  fs::write(dir.join("package.json"),r#"{"mod_id":"probe","manifest_version":[1],"type":"screensaver","version":"1.0","version_code":1,"api_version":"1.0"}"#).unwrap();
  fs::write(
    dir.join("display.json"),
    r#"{"title":"Probe","description":"Test","author":"Tester"}"#,
  )
  .unwrap();
  fs::write(
    dir.join("screensaver.json"),
    r#"{"name":"Probe","entry":"main","command":"screen"}"#,
  )
  .unwrap();
  let entry = dir.join("scripts/main.lua");
  fs::write(
    &entry,
    "function Init() debug.assert(false) end function HandleEvent() end function Update() end function UpdateFrame() end function Render() end",
  )
  .unwrap();
  let mut services = EngineServices::for_test(root.clone());
  services
    .package
    .scan_all(&root, &mut services.log, "en_us", "missing");
  let mut display = services.storage.display_settings_profile().clone();
  display.screensaver_order = DisplayOrderMode::Order;
  services
    .storage
    .write_display_settings_profile(&display, &mut services.log)
    .unwrap();
  let random = services.random.create(
    &mut services.runtime_objects.random_generators,
    RandomSeed::U64(1),
  );
  let mut world = RuntimeWorld::new();
  world.state.enter_runtime();
  let mut ui = ScreensaverOverlayUi::init();
  let mut broker = LuaEventBroker::new();
  let id = select_screensaver(&mut services, random).unwrap().id;
  services
    .storage
    .update_screensaver_package_state(&id, &mut services.log, |s| {
      s.playlist_enabled = false;
      s.order = Some(0);
    })
    .unwrap();
  assert!(select_screensaver(&mut services, random).is_none());
  services
    .storage
    .update_screensaver_package_state(&id, &mut services.log, |s| s.playlist_enabled = true)
    .unwrap();
  toggle_screensaver(&mut services, &mut world, &mut ui, random, &mut broker);
  assert!(!services.screensaver.is_active());
  assert_eq!(
    services
      .storage
      .display_settings_profile()
      .screensaver_sequence_cursor,
    0
  );
  fs::write(
    entry,
    "function Init() end function HandleEvent() end function Update() end function UpdateFrame() end function Render() end",
  )
  .unwrap();
  toggle_screensaver(&mut services, &mut world, &mut ui, random, &mut broker);
  assert!(services.screensaver.is_active());
  assert_eq!(
    services
      .storage
      .reload_display_settings_profile(&mut services.log)
      .screensaver_sequence_cursor,
    1
  );
  drop(services);
  fs::remove_dir_all(root).unwrap();
}
