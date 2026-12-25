//! Assemble application scenes and execute commands from the shared host loop.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::{EngineEvent, EngineServices, RuntimeWorld};
use crate::host_engine::core::{ExitState, HostFault, HostFaultDomain, catch_host_fault};
use crate::host_engine::runtime::{RuntimeDriver, run_loop};
use crate::host_engine::services::app_shell::{
  AppShell, AppUnit, ShellServices, UnitId, UnitSpec, UnitTarget,
};
use crate::host_engine::services::*;
use crate::host_engine::ui::units::*;

/// Minimum space available to the main page after reserving any chrome.
pub(crate) const MAIN_CONTENT_MIN_SIZE: Size = Size {
  width: 95,
  height: 24,
};
const TOP_CHROME_HEIGHT: u16 = 2;

/// Return the total terminal size needed for the main content and visible chrome.
pub(crate) fn required_terminal_size(toolbar_visible: bool) -> (u64, u64) {
  let chrome = if toolbar_visible {
    TOP_CHROME_HEIGHT
  } else {
    0
  };
  (
    u64::from(MAIN_CONTENT_MIN_SIZE.width),
    u64::from(MAIN_CONTENT_MIN_SIZE.height) + u64::from(chrome),
  )
}

/// Bitmask identifying host data domains invalidated by a state mutation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct DomainMask(u32);

#[allow(
  dead_code,
  reason = "Shared domain invalidation flags for hosted units"
)]
impl DomainMask {
  /// No invalidated domains.
  pub(crate) const EMPTY: Self = Self(0);
  /// Active runtime language, translations, or writing direction changed.
  pub(crate) const I18N: Self = Self(1 << 0);
  /// Display settings profile changed.
  pub(crate) const DISPLAY: Self = Self(1 << 1);
  /// Global or game key bindings profile changed.
  pub(crate) const KEY_BINDINGS: Self = Self(1 << 2);
  /// Discovered package catalog changed.
  pub(crate) const PACKAGES: Self = Self(1 << 3);
  /// Package enabled or default state profile changed.
  pub(crate) const PACKAGE_STATE: Self = Self(1 << 4);
  /// Saved game slots or continue-game save changed.
  pub(crate) const SAVES: Self = Self(1 << 5);
  /// Storage usage scan results changed.
  pub(crate) const STORAGE_USAGE: Self = Self(1 << 6);

  /// Session terminal capability overrides changed.
  pub(crate) const TERMINAL: Self = Self(1 << 7);

  /// Return whether every flag in `other` is present in `self`.
  pub(crate) const fn contains(self, other: Self) -> bool {
    (self.0 & other.0) == other.0
  }

  /// Return the bitwise union of `self` and `other`.
  pub(crate) const fn union(self, other: Self) -> Self {
    Self(self.0 | other.0)
  }

  /// Return whether no domain flags are set.
  pub(crate) const fn is_empty(self) -> bool {
    self.0 == 0
  }
}

/// Monotonic per-domain revision counters used by units to refresh lazily when revisited.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(
  dead_code,
  reason = "Revision ledger shared across hosted pages and overlays"
)]
pub(crate) struct HostRevisions {
  pub i18n: u64,
  pub display: u64,
  pub key_bindings: u64,
  pub packages: u64,
  pub package_state: u64,
  pub saves: u64,
  pub storage_usage: u64,
  pub terminal: u64,
}

/// The domain services available to application callbacks.
///
/// Layout is borrowed through the unit context and layers through the render surface.
#[allow(dead_code, reason = "Shared domain services for application units")]
pub(crate) struct HostEnv {
  pub render: RenderService,
  pub effect: EffectService,
  pub i18n: I18nService,
  pub storage: StorageService,
  pub package: PackageService,
  pub popup: PopupService,
  /// Time that the popup unit can apply before input promotes a queued message.
  pub popup_input_elapsed: Option<Duration>,
  pub animation: AnimationService,
  pub random: RandomService,
  pub time: TimeService,
  pub log: LogService,
  pub runtime_objects: RuntimeObjectPool,
  pub revisions: HostRevisions,
  pub input_backend_status: InputBackendStatus,
  pub terminal_capabilities: TerminalCapabilities,
  pub keyboard_enhancement_status: KeyboardEnhancementStatus,
  pub top_toolbar_visible: bool,
  pub clipboard_available: bool,
  pub session_display_override: Option<DisplaySettingsProfile>,
  pub host_keys: RichTextParams,
  pub tick_now: Instant,
  pub toolbar_cycle_deadline: Option<Instant>,
  pub language_selection_required: bool,
  /// Suppress system hotkeys while interactive key-capability diagnostics are active.
  pub suppress_system_hotkeys: bool,
  global_fps: f64,
}

impl HostEnv {
  pub(super) fn new(storage: StorageService, log: LogService) -> Self {
    Self {
      render: RenderService::new(),
      effect: EffectService::new(),
      i18n: I18nService::new(),
      storage,
      package: PackageService::new(),
      popup: PopupService::new(),
      popup_input_elapsed: None,
      animation: AnimationService::new(),
      random: RandomService::new(),
      time: TimeService::new(),
      log,
      runtime_objects: RuntimeObjectPool::new(),
      revisions: HostRevisions::default(),
      input_backend_status: InputBackendStatus::default(),
      terminal_capabilities: TerminalCapabilities::detect(),
      keyboard_enhancement_status: KeyboardEnhancementStatus::Disabled,
      top_toolbar_visible: false,
      clipboard_available: false,
      session_display_override: None,
      host_keys: RichTextParams::default(),
      tick_now: Instant::now(),
      toolbar_cycle_deadline: None,
      language_selection_required: false,
      suppress_system_hotkeys: false,
      global_fps: 0.0,
    }
  }

  /// Return the session preview, falling back to the persisted display profile.
  pub(crate) fn effective_display_settings(&self) -> DisplaySettingsProfile {
    self.display_settings().clone()
  }

  fn display_settings(&self) -> &DisplaySettingsProfile {
    self
      .session_display_override
      .as_ref()
      .unwrap_or_else(|| self.storage.display_settings_profile())
  }

  /// Return the measured rate of successful host presentations.
  pub(crate) fn global_fps(&self) -> f64 {
    self.global_fps
  }

  /// Store the scheduler's latest global presentation measurement.
  pub(super) fn set_global_fps(&mut self, fps: f64) {
    self.global_fps = fps;
  }
}

/// Stable IDs for the host's chrome, main content, and full-screen overlays.
///
/// # Fields
///
/// * `top_chrome` - The two-row toolbar.
/// * `main_slot` - The flexible content region.
/// * `global_overlay` - The floating region covering the physical screen.
#[derive(Clone, Copy)]
pub(crate) struct HostRegions {
  pub top_chrome: ViewportId,
  pub main_slot: ViewportId,
  pub global_overlay: ViewportId,
}

impl Default for HostRegions {
  fn default() -> Self {
    Self {
      top_chrome: ViewportId(0),
      main_slot: ViewportId(0),
      global_overlay: ViewportId(0),
    }
  }
}

impl HostRegions {
  /// Register a two-row toolbar, flexible body, and physical overlay.
  pub(crate) fn initialize(layout: &mut LayoutService, toolbar: bool) -> Self {
    let regions = Self {
      top_chrome: layout.allocate_viewport(),
      main_slot: layout.allocate_viewport(),
      global_overlay: layout.allocate_viewport(),
    };
    layout.set_dock_tree(Some(DockNode::Split {
      axis: SplitAxis::Vertical,
      size: RegionSize::Fill(1),
      visible: true,
      children: vec![
        DockNode::Slot {
          id: regions.top_chrome,
          size: RegionSize::Fixed(TOP_CHROME_HEIGHT),
          visible: toolbar,
        },
        DockNode::Slot {
          id: regions.main_slot,
          size: RegionSize::Fill(1),
          visible: true,
        },
      ],
    }));
    layout.upsert_floating_region(
      regions.global_overlay,
      FloatingRegionSpec {
        base: FloatingBase::Physical,
        placement: FloatingPlacement::Full,
        visible: true,
      },
    );
    regions
  }
}

/// A boot stage with a display fraction in percent.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BootProgress {
  pub label: &'static str,
  pub percent: u8,
}

impl BootProgress {
  /// Construct a progress message, clamped to the displayable range.
  pub(crate) fn new(label: &'static str, percent: u8) -> Self {
    Self {
      label,
      percent: percent.min(100),
    }
  }

  /// Describe the current package scan progress.
  fn packages(scanned: usize, total: usize) -> Self {
    let progress = (scanned as u128 * 24)
      .checked_div(total as u128)
      .unwrap_or(0)
      .min(24);
    Self::new("packages", 58 + progress as u8)
  }
}

/// The operation selected by an explicit confirmation.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(
  dead_code,
  reason = "Confirmation requests originate in the Phase 3 pages"
)]
pub(crate) enum ConfirmAction {
  /// Clear a storage category.
  StorageClear(ExportScope),
  /// Replace the continue slot with a new game.
  CoverContinue { package_id: PackageId },
  /// Reset the terminal profile.
  SecurityResetTerminal,
  /// Disable all mod packages.
  SecurityDisableAllMods,
  /// Turn off debug mode for all mods.
  SecurityDisableAllModDebug,
}

/// A localized confirmation request and its single continuation.
///
/// # Fields
///
/// * `namespace` - Language namespace for all five labels.
/// * `title_key` - Dialog heading.
/// * `description_key` - Body template.
/// * `description_params` - Optional body substitutions.
/// * `path_line` - Optional literal path shown below the description.
/// * `confirm_key` - Affirmative button label.
/// * `cancel_key` - Dismiss button label.
/// * `cooldown_secs` - Minimum delay before confirmation, normalized on mount.
/// * `action` - Operation returned to the host after confirmation.
#[derive(Clone, Debug)]
pub(crate) struct ConfirmSpec {
  pub namespace: &'static str,
  pub title_key: &'static str,
  pub description_key: &'static str,
  pub description_params: Option<RichTextParams>,
  pub path_line: Option<String>,
  pub confirm_key: &'static str,
  pub cancel_key: &'static str,
  pub cooldown_secs: u8,
  pub action: ConfirmAction,
}

/// Context for the game failure screen.
///
/// # Fields
///
/// * `reason_key` - Optional localized reason.
/// * `save_preserved` - Whether the existing save is intact.
#[derive(Clone, Debug)]
pub(crate) struct GameWarningSpec {
  pub reason_key: Option<&'static str>,
  pub save_preserved: bool,
}

/// Operation displayed by a loading overlay.
#[derive(Clone, Debug)]
#[allow(
  dead_code,
  reason = "Target metadata is consumed by Phase 4 language reload and export execution"
)]
pub(crate) enum LoadingKind {
  /// Preview a language change and optionally continue to terminal setup.
  LanguageReload {
    target_code: String,
    enter_terminal_check: bool,
  },
  /// Preview an archive export for a storage category.
  ExportArchive { scope: ExportScope },
}

/// Destination of the size warning's exit action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WindowSizeExitMode {
  /// Exit the host.
  Host,
  /// Return from a game to the list.
  #[allow(dead_code, reason = "No live Lua game session in Phase 3")]
  Game,
  /// Dismiss the active screensaver.
  Screensaver,
}

/// Main-slot destinations. Full-screen overlays are mounted independently.
#[derive(Clone, Debug)]
#[allow(
  dead_code,
  clippy::large_enum_variant,
  reason = "Typed route payloads shared by Phase 3 units"
)]
pub(crate) enum HostRoute {
  /// Landing menu.
  Home,
  /// Select a language, optionally during setup.
  LanguageSelect { first_selection: bool },
  /// Inspect terminal capabilities, optionally during setup.
  TerminalCheck { first_setup: bool },
  /// Browse games.
  GameList,
  /// Ask before a destructive operation.
  Confirm(ConfirmSpec),
  /// Display a launch or runtime failure.
  GameWarning(GameWarningSpec),
  /// Settings index.
  Settings,
  /// Display preferences.
  DisplaySettings,
  /// Edit custom toolbar text.
  ToolbarCustom,
  /// Browse screensavers.
  ScreensaverList,
  /// Edit action bindings.
  KeyBindings,
  /// Manage mod packages.
  Mods,
  /// Inspect storage usage.
  StorageManagement,
  /// Configure an archive for the chosen category.
  ExportSettings { scope: ExportScope },
  /// Security settings.
  SecuritySettings,
}

/// Localized feedback supplied by a clipboard writer.
///
/// # Fields
///
/// * `success` - Message after a successful copy.
/// * `failure` - Message when the clipboard rejects the write.
#[derive(Clone, Debug)]
pub(crate) struct ClipboardFeedback {
  pub success: String,
  pub failure: String,
}

/// Application events addressed to the shell's units.
#[derive(Clone, Debug)]
#[allow(
  dead_code,
  reason = "Application event contract shared across hosted units"
)]
pub(crate) enum HostEvent {
  BootProgress(BootProgress),
  DomainChanged(DomainMask),
  PackageScanFinished,
  PopupTick(Duration),
  PopupUpdated,
  TopBarCycleRequested,
  TopBarVisibilityChanged(bool),
  TopBarPreview(Option<String>),
  ToolbarChordExpired,
  LoadingProgress {
    completed: f32,
    preview: f32,
  },
  WindowSizeContext {
    required_width: u64,
    required_height: u64,
    mode: WindowSizeExitMode,
  },
  ClipboardPasted(String),
}

/// Commands emitted by a unit for the application driver.
#[derive(Clone, Debug)]
#[allow(dead_code, reason = "Application command contract for hosted units")]
pub(crate) enum HostCommand {
  Quit,
  CancelBoot,
  ExitExceptionNow,
  ToggleTopBar,
  CycleTopBar,
  ShowNotice {
    text: String,
  },
  RequestGlobalRedraw,
  PushRoute(HostRoute),
  PopRoute,
  ReplaceRoute(HostRoute),
  ReturnToHome,
  ShowPopup(PopupSpec),
  ClearPopupSource(&'static str),
  SetPopupSourceSuspended {
    source: &'static str,
    suspended: bool,
  },
  CopyToClipboard {
    text: String,
    feedback: Option<ClipboardFeedback>,
  },
  RequestClipboardPaste,
  SetTopBarPreview(Option<String>),
  ApplySessionDisplaySettings(DisplaySettingsProfile),
  OpenLoading(LoadingKind),
  CloseLoading,
  ToggleCopyMode,
  ToggleScreensaver,
  ApplyTerminalCapabilities {
    unicode: Option<bool>,
    color: Option<String>,
    mouse: Option<bool>,
  },
  CompleteTerminalCheck {
    first_setup: bool,
  },
  ApplyLanguage {
    code: String,
    enter_terminal_check: bool,
  },
  ConfirmExecuted(ConfirmAction),
  LaunchGame {
    package_id: PackageId,
    override_continue: bool,
  },
  LaunchContinueGame,
  SubmitExport {
    scope: ExportScope,
    name: String,
    output_dir: String,
    format: ExportFormat,
  },
  ReturnFromGameWarning,
  WindowSizeExit,
  ShowStubToast {
    todo_tag: &'static str,
    detail: String,
  },
  // TODO(remove-debug-route-picker): Remove temporary F9 debug route picker commands.
  ToggleDebugRoutePicker,
  DebugJumpTo(DebugScreenTarget),
}

pub(crate) type HostShell = AppShell<HostEnv, HostEvent, HostCommand>;
pub(crate) type HostContext<'a> =
  crate::host_engine::services::app_shell::UnitContext<'a, HostEnv, HostCommand>;

fn shell_services(services: &mut EngineServices) -> (ShellServices<'_>, &mut HostEnv) {
  (
    ShellServices {
      layout: &mut services.layout,
      layers: &mut services.layers,
      actions: &mut services.actions,
      frames: &mut services.frames,
    },
    &mut services.env,
  )
}

pub(crate) fn spawn(
  shell: &mut HostShell,
  services: &mut EngineServices,
  spec: UnitSpec,
  unit: impl AppUnit<HostEnv, HostEvent, HostCommand> + 'static,
) -> UnitId {
  let (mut parts, env) = shell_services(services);
  shell.spawn_unit(spec, unit, &mut parts, env)
}

pub(crate) fn close_scene(shell: &mut HostShell, services: &mut EngineServices) {
  let (mut parts, env) = shell_services(services);
  let tasks = shell.despawn_all(&mut parts, env);
  services.async_runtime.cancel_tasks(tasks);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scene {
  Boot,
  Home,
  Exception,
}

const COPY_GUIDE: &str = "copy-mode-guide";

impl HostRoute {
  fn hides_toolbar(&self) -> bool {
    matches!(
      self,
      Self::LanguageSelect {
        first_selection: true
      } | Self::TerminalCheck { first_setup: true }
        | Self::Confirm(_)
        | Self::GameWarning(_)
    )
  }
}

/// Scene coordinator. The shell owns route order and each unit's lifetime.
pub(crate) struct HostDriver {
  routes: HashMap<UnitId, HostRoute>,
  top_bar: Option<UnitId>,
  copy_mode: Option<UnitId>,
  screensaver: Option<UnitId>,
  loading: Option<UnitId>,
  loading_preview: Option<(Instant, LoadingKind)>,
  scene: Scene,
  warning: Option<UnitId>,
  popup: Option<UnitId>,
  last_tick: Option<Instant>,
  scan_deadline: Option<Instant>,
  scan_finished: bool,
  pending: Vec<(UnitTarget, HostEvent)>,
  requirement: Option<(u64, u64, WindowSizeExitMode)>,
  // TODO(remove-debug-route-picker): Remove temporary F9 debug route picker state.
  debug_picker: DebugPickerState,
}

impl HostDriver {
  fn new(scene: Scene) -> Self {
    Self {
      scene,
      warning: None,
      popup: None,
      last_tick: None,
      scan_deadline: None,
      scan_finished: false,
      pending: Vec::new(),
      requirement: None,
      top_bar: None,
      routes: HashMap::new(),
      copy_mode: None,
      screensaver: None,
      loading: None,
      loading_preview: None,
      debug_picker: DebugPickerState::default(),
    }
  }

  pub(crate) fn boot(
    shell: &mut HostShell,
    services: &mut EngineServices,
    regions: HostRegions,
  ) -> Self {
    spawn(
      shell,
      services,
      SystemHotkeyUnit::spec(regions.global_overlay),
      SystemHotkeyUnit,
    );
    spawn(
      shell,
      services,
      BootLoadingUnit::spec(regions.global_overlay),
      BootLoadingUnit::default(),
    );
    Self::new(Scene::Boot)
  }

  pub(crate) fn progress(&mut self, progress: BootProgress) {
    self
      .pending
      .push((UnitTarget::Broadcast, HostEvent::BootProgress(progress)));
  }

  pub(crate) fn wait_for_scan(&mut self, deadline: Instant) {
    self.scan_deadline = Some(deadline);
    self.scan_finished = false;
  }

  fn mount_home(
    &mut self,
    services: &mut EngineServices,
    world: &RuntimeWorld,
    shell: &mut HostShell,
  ) {
    let env = &mut services.env;
    let settings = env.effective_display_settings();
    services
      .frames
      .set_global_fps_cap(settings.game_list_fps.target_fps());
    // A missing or invalid saved language always precedes an incomplete terminal profile.
    let initial = if env.language_selection_required
      || env.storage.read_language_code(&mut env.log).is_none()
    {
      HostRoute::LanguageSelect {
        first_selection: true,
      }
    } else if !env.storage.is_terminal_profile_complete(&mut env.log) {
      HostRoute::TerminalCheck { first_setup: true }
    } else {
      HostRoute::Home
    };
    let visible = settings.top_toolbar && !initial.hides_toolbar();
    services
      .layout
      .set_region_visible(world.regions.top_chrome, visible);
    env.top_toolbar_visible = visible;
    self.top_bar = Some(spawn(
      shell,
      services,
      TopBarUnit::spec(world.regions.top_chrome),
      TopBarUnit::new(),
    ));
    self.mount_route(services, world, shell, initial, false);
    self.popup = Some(spawn(
      shell,
      services,
      PopupUnit::spec(world.regions.main_slot),
      PopupUnit::new(),
    ));
    self.reconcile_window(services, world, shell);
  }

  fn active_route(&self, shell: &HostShell, world: &RuntimeWorld) -> Option<&HostRoute> {
    self
      .routes
      .get(&shell.active_route(world.regions.main_slot)?)
  }

  fn leave_route(
    &mut self,
    services: &mut EngineServices,
    world: &RuntimeWorld,
    shell: &HostShell,
  ) {
    if matches!(
      self.active_route(shell, world),
      Some(HostRoute::ToolbarCustom)
    ) {
      self.top_bar_event(HostEvent::TopBarPreview(None));
      services.env.toolbar_cycle_deadline = None;
    }
  }

  // Keep the concrete unit type until mounting. AppShell owns type erasure and lifecycle callbacks.
  fn mount_route(
    &mut self,
    services: &mut EngineServices,
    world: &RuntimeWorld,
    shell: &mut HostShell,
    mut route: HostRoute,
    replace: bool,
  ) {
    self.leave_route(services, world, shell);
    if matches!(route, HostRoute::ToolbarCustom) {
      services.env.toolbar_cycle_deadline = None;
    }
    let region = world.regions.main_slot;
    let (mut parts, env) = shell_services(services);
    macro_rules! mount {
      ($unit:ident $(, $arg:expr)*) => {{
        let spec = $unit::spec(region);
        let unit = $unit::new($($arg),*);
        if replace {
          shell.replace_route(region,spec,unit,&mut parts,env)
        } else {
          (shell.push_route(region,spec,unit,&mut parts,env),None)
        }
      }};
    }
    let (id, retired) = match &mut route {
      HostRoute::Home => mount!(HomeUnit),
      HostRoute::LanguageSelect { first_selection } => mount!(LanguageSelectUnit, *first_selection),
      HostRoute::TerminalCheck { first_setup } => mount!(TerminalCheckUnit, *first_setup),
      HostRoute::GameList => mount!(GameListUnit),
      HostRoute::Confirm(spec) => {
        spec.cooldown_secs = if matches!(spec.action, ConfirmAction::CoverContinue { .. }) {
          0
        } else {
          3
        };
        mount!(ConfirmUnit, spec.clone())
      }
      HostRoute::GameWarning(spec) => mount!(GameWarningUnit, spec.clone()),
      HostRoute::Settings => mount!(SettingsUnit),
      HostRoute::DisplaySettings => mount!(DisplaySettingsUnit),
      HostRoute::ToolbarCustom => mount!(ToolbarCustomUnit),
      HostRoute::ScreensaverList => mount!(ScreensaverListUnit),
      HostRoute::KeyBindings => mount!(KeyBindingsUnit),
      HostRoute::Mods => mount!(ModsUnit),
      HostRoute::StorageManagement => mount!(StorageManagementUnit),
      HostRoute::ExportSettings { scope } => mount!(ExportSettingsUnit, *scope),
      HostRoute::SecuritySettings => mount!(SecuritySettingsUnit),
    };
    if let Some((old, tasks)) = retired {
      self.routes.remove(&old);
      services.async_runtime.cancel_tasks(tasks);
    }
    self.routes.insert(id, route);
  }

  fn pop_route(
    &mut self,
    services: &mut EngineServices,
    world: &RuntimeWorld,
    shell: &mut HostShell,
  ) {
    let region = world.regions.main_slot;
    if shell.route_stack(region).len() <= 1 {
      // First-run placeholders still have a safe return destination before setup is implemented.
      if !matches!(self.active_route(shell, world), Some(HostRoute::Home)) {
        self.mount_route(services, world, shell, HostRoute::Home, true);
      }
      return;
    }
    self.leave_route(services, world, shell);
    let (mut parts, env) = shell_services(services);
    if let Some((id, tasks)) = shell.pop_route_keeping_root(region, &mut parts, env) {
      self.routes.remove(&id);
      services.async_runtime.cancel_tasks(tasks);
    }
    if matches!(
      self.active_route(shell, world),
      Some(HostRoute::ToolbarCustom)
    ) {
      services.env.toolbar_cycle_deadline = None;
    }
  }

  fn return_home(
    &mut self,
    services: &mut EngineServices,
    world: &RuntimeWorld,
    shell: &mut HostShell,
  ) {
    while shell.route_stack(world.regions.main_slot).len() > 1 {
      self.pop_route(services, world, shell);
    }
    if !matches!(self.active_route(shell, world), Some(HostRoute::Home)) {
      self.mount_route(services, world, shell, HostRoute::Home, true);
    }
  }

  fn top_bar_event(&mut self, event: HostEvent) {
    if let Some(id) = self.top_bar {
      self.pending.push((UnitTarget::Unit(id), event));
    }
  }

  fn domain_changed(&mut self, mask: DomainMask) {
    self
      .pending
      .push((UnitTarget::Broadcast, HostEvent::DomainChanged(mask)));
  }

  fn apply_display(&mut self, services: &mut EngineServices, settings: DisplaySettingsProfile) {
    // TODO(biz-display-settings-persist): Persist only after the settings workflow is approved.
    services
      .frames
      .set_global_fps_cap(settings.game_list_fps.target_fps());
    services.env.session_display_override = Some(settings);
    services.env.revisions.display = services.env.revisions.display.saturating_add(1);
    self.domain_changed(DomainMask::DISPLAY);
  }

  fn dismiss(shell: &mut HostShell, services: &mut EngineServices, id: UnitId) {
    let (mut parts, env) = shell_services(services);
    if let Some(tasks) = shell.despawn_unit(id, &mut parts, env) {
      services.async_runtime.cancel_tasks(tasks);
      services.frames.mark_global_dirty();
    }
  }

  fn open_loading(
    &mut self,
    services: &mut EngineServices,
    world: &RuntimeWorld,
    shell: &mut HostShell,
    kind: LoadingKind,
  ) {
    self.close_loading(services, shell);
    let id = spawn(
      shell,
      services,
      LoadingOverlayUnit::spec(world.regions.global_overlay),
      LoadingOverlayUnit::new(kind),
    );
    self.loading = Some(id);
    self.pending.push((
      UnitTarget::Unit(id),
      HostEvent::LoadingProgress {
        completed: 0.0,
        preview: 0.0,
      },
    ));
  }

  fn close_loading(&mut self, services: &mut EngineServices, shell: &mut HostShell) {
    self.loading_preview = None;
    if let Some(id) = self.loading.take() {
      Self::dismiss(shell, services, id);
    }
  }

  fn preview_loading(
    &mut self,
    now: Instant,
    services: &mut EngineServices,
    world: &RuntimeWorld,
    shell: &mut HostShell,
    kind: LoadingKind,
  ) {
    self.open_loading(services, world, shell, kind.clone());
    self.loading_preview = Some((now + Duration::from_millis(500), kind));
  }

  fn finish_preview(
    &mut self,
    services: &mut EngineServices,
    world: &RuntimeWorld,
    shell: &mut HostShell,
  ) {
    let Some((_, kind)) = self.loading_preview.take() else {
      return;
    };
    self.close_loading(services, shell);
    if let LoadingKind::LanguageReload {
      enter_terminal_check,
      ..
    } = kind
    {
      services.env.language_selection_required = false;
      if enter_terminal_check {
        self.mount_route(
          services,
          world,
          shell,
          HostRoute::TerminalCheck { first_setup: true },
          true,
        );
      } else {
        self.pop_route(services, world, shell);
      }
    }
  }

  fn toggle_copy(
    &mut self,
    now: Instant,
    services: &mut EngineServices,
    world: &RuntimeWorld,
    shell: &mut HostShell,
  ) {
    if let Some(id) = self.copy_mode.take() {
      Self::dismiss(shell, services, id);
      services.env.popup.clear_source(COPY_GUIDE);
      self.popup_updated(services, shell);
    } else if let Some(frozen) = services.copy_mode.freeze_frame() {
      self.copy_mode = Some(spawn(
        shell,
        services,
        CopyModeUnit::spec(world.regions.global_overlay),
        CopyModeUnit::new(frozen),
      ));
      let guide = services
        .env
        .i18n
        .try_get_runtime_text("copy_mode", "copy_mode.guide")
        .unwrap_or("f%Copy mode. Press {key:host_key.copy_mode} to exit.");
      let mut spec = PopupSpec::info(guide)
        .with_source(COPY_GUIDE)
        .with_duration(Duration::from_secs(4))
        .with_preempt_current(true);
      spec.text_mode = TextMode::Auto;
      spec.rich_text_params = Some(host_key_rich_params(&services.env));
      self.enqueue_popup(now, services, shell, spec);
    }
  }

  fn toggle_screensaver(
    &mut self,
    services: &mut EngineServices,
    world: &RuntimeWorld,
    shell: &mut HostShell,
  ) {
    if self.copy_mode.is_some() {
      return;
    }
    if let Some(id) = self.screensaver.take() {
      Self::dismiss(shell, services, id);
    } else {
      let title = services
        .env
        .i18n
        .try_get_runtime_text("screensaver_list", "screensaver_list.title")
        .unwrap_or("Screensaver");
      let title = RichTextService::new().visible_text(title, TextMode::Auto, None);
      self.screensaver = Some(spawn(
        shell,
        services,
        ScreensaverUnit::spec(world.regions.global_overlay),
        ScreensaverUnit::new(title),
      ));
    }
  }

  fn forward_paste(&mut self, sender: UnitId, text: Option<String>) {
    if let Some(text) = text {
      self
        .pending
        .push((UnitTarget::Unit(sender), HostEvent::ClipboardPasted(text)));
    }
  }

  /// Submit a styled popup and wake its on-demand unit for the next tick.
  ///
  /// # Arguments
  ///
  /// * `now` - The submission timestamp, excluding any preceding idle time.
  /// * `services` - The host queue and frame clocks.
  /// * `shell` - The registry that owns the popup unit.
  /// * `spec` - The message, appearance and dismissal policy.
  pub(crate) fn enqueue_popup(
    &mut self,
    now: Instant,
    services: &mut EngineServices,
    shell: &HostShell,
    spec: PopupSpec,
  ) {
    if services.env.popup.active_count() == 0 {
      self.last_tick = Some(now);
    }
    if services.env.popup.enqueue(spec).id().is_some() {
      self.popup_updated(services, shell);
    }
  }

  fn popup_updated(&mut self, services: &mut EngineServices, shell: &HostShell) {
    if let Some(id) = self.popup
      && let Some(clock) = shell.unit_clock(id)
    {
      self
        .pending
        .push((UnitTarget::Unit(id), HostEvent::PopupUpdated));
      services.frames.mark_dirty(clock);
    }
  }

  fn reconcile_window(
    &mut self,
    services: &mut EngineServices,
    world: &RuntimeWorld,
    shell: &mut HostShell,
  ) {
    if self.scene != Scene::Home {
      return;
    }
    // Compute the size without the warning itself, otherwise hiding the bar can remove the
    // warning, immediately reveal the bar, and mount the warning again on the next tick.
    let active_route = self.active_route(shell, world);
    let suppress_hotkeys = (matches!(active_route, Some(HostRoute::TerminalCheck { .. }))
      && self.copy_mode.is_none()
      && self.screensaver.is_none()
      && self.loading.is_none())
      || self.debug_picker.is_open();
    services.env.suppress_system_hotkeys = suppress_hotkeys;
    if suppress_hotkeys {
      services.env.toolbar_cycle_deadline = None;
    }
    let want_toolbar = services.env.display_settings().top_toolbar
      && self.copy_mode.is_none()
      && self.screensaver.is_none()
      && self.loading.is_none()
      && !active_route.is_some_and(HostRoute::hides_toolbar);
    let (width, height) = required_terminal_size(want_toolbar);
    let size = services.layout.physical_size();
    let too_small = u64::from(size.width) < width || u64::from(size.height) < height;
    let mode = if self.screensaver.is_some() {
      WindowSizeExitMode::Screensaver
    } else {
      WindowSizeExitMode::Host
    };
    let visible = want_toolbar && !too_small;
    if services.env.top_toolbar_visible != visible {
      services
        .layout
        .set_region_visible(world.regions.top_chrome, visible);
      services.env.top_toolbar_visible = visible;
      self.pending.push((
        UnitTarget::Broadcast,
        HostEvent::TopBarVisibilityChanged(visible),
      ));
      services.frames.mark_global_dirty();
    }
    match (too_small, self.warning) {
      (true, None) => {
        self.warning = Some(spawn(
          shell,
          services,
          WindowSizeWarningUnit::spec(world.regions.global_overlay),
          WindowSizeWarningUnit::new(width, height, mode),
        ));
      }
      (false, Some(id)) => {
        Self::dismiss(shell, services, id);
        self.warning = None;
      }
      _ => {}
    }
    if self.requirement != Some((width, height, mode)) {
      self.requirement = Some((width, height, mode));
      self.pending.push((
        UnitTarget::Broadcast,
        HostEvent::WindowSizeContext {
          required_width: width,
          required_height: height,
          mode,
        },
      ));
    }
  }

  // TODO(remove-debug-route-picker): Remove temporary F9 debug route picker helpers below.
  fn clear_debug_preview_overlay(&mut self, services: &mut EngineServices, shell: &mut HostShell) {
    if let Some(id) = self.debug_picker.preview_overlay.take() {
      Self::dismiss(shell, services, id);
    }
  }

  fn debug_current_summary(&self, shell: &HostShell, world: &RuntimeWorld) -> String {
    if self.copy_mode.is_some() {
      return "Overlay: CopyMode".into();
    }
    if self.screensaver.is_some() {
      return "Overlay: Screensaver".into();
    }
    if self.loading.is_some() {
      return "Overlay: LoadingOverlay".into();
    }
    if self.debug_picker.preview_overlay.is_some() {
      return "Overlay: Debug Preview".into();
    }
    match self.active_route(shell, world) {
      Some(route) => format!("Route: {route:?}"),
      None => "None".into(),
    }
  }

  fn toggle_debug_picker(
    &mut self,
    services: &mut EngineServices,
    world: &RuntimeWorld,
    shell: &mut HostShell,
  ) {
    if let Some(id) = self.debug_picker.picker.take() {
      Self::dismiss(shell, services, id);
      return;
    }
    let summary = self.debug_current_summary(shell, world);
    self.debug_picker.picker = Some(spawn(
      shell,
      services,
      DebugRoutePickerUnit::spec(world.regions.global_overlay),
      DebugRoutePickerUnit::new(self.debug_picker.last_selected, summary),
    ));
  }

  fn debug_jump_to(
    &mut self,
    now: Instant,
    services: &mut EngineServices,
    world: &RuntimeWorld,
    shell: &mut HostShell,
    target: DebugScreenTarget,
  ) {
    self.debug_picker.last_selected = target.index();
    if let Some(id) = self.debug_picker.picker.take() {
      Self::dismiss(shell, services, id);
    }
    self.clear_debug_preview_overlay(services, shell);
    if let Some(id) = self.copy_mode.take() {
      Self::dismiss(shell, services, id);
      services.env.popup.clear_source(COPY_GUIDE);
      self.popup_updated(services, shell);
    }
    if let Some(id) = self.screensaver.take() {
      Self::dismiss(shell, services, id);
    }
    self.close_loading(services, shell);

    if let Some(route) = target.into_host_route() {
      while shell.route_stack(world.regions.main_slot).len() > 1 {
        self.pop_route(services, world, shell);
      }
      self.mount_route(services, world, shell, route, true);
      return;
    }

    match target {
      DebugScreenTarget::BootLoading => {
        let id = spawn(
          shell,
          services,
          BootLoadingUnit::spec(world.regions.global_overlay),
          BootLoadingUnit::default(),
        );
        self.debug_picker.preview_overlay = Some(id);
        self.pending.push((
          UnitTarget::Unit(id),
          HostEvent::BootProgress(BootProgress::new("packages", 64)),
        ));
      }
      DebugScreenTarget::LoadingOverlay => {
        self.open_loading(
          services,
          world,
          shell,
          LoadingKind::ExportArchive {
            scope: ExportScope::Data,
          },
        );
        if let Some(id) = self.loading {
          self.pending.push((
            UnitTarget::Unit(id),
            HostEvent::LoadingProgress {
              completed: 0.45,
              preview: 0.72,
            },
          ));
        }
      }
      DebugScreenTarget::Screensaver => self.toggle_screensaver(services, world, shell),
      DebugScreenTarget::CopyMode => self.toggle_copy(now, services, world, shell),
      DebugScreenTarget::WindowSizeWarning => {
        let id = spawn(
          shell,
          services,
          WindowSizeWarningUnit::spec(world.regions.global_overlay),
          WindowSizeWarningUnit::new(95, 26, WindowSizeExitMode::Host),
        );
        self.debug_picker.preview_overlay = Some(id);
      }
      DebugScreenTarget::ExitWarning => {
        let id = spawn(
          shell,
          services,
          ExitWarningUnit::spec(world.regions.global_overlay),
          ExitWarningUnit::default(),
        );
        self.debug_picker.preview_overlay = Some(id);
      }
      DebugScreenTarget::PopupDemo => {
        let mut spec = PopupSpec::info(
          "f%<fg:bright_cyan><b>[F9 调试弹窗]</b></fg> 系统弹窗定位与宽字符渲染检查 · 12345",
        )
        .with_duration(Duration::from_secs(4))
        .with_preempt_current(true);
        spec.text_mode = TextMode::Auto;
        self.enqueue_popup(now, services, shell, spec);
      }
      _ => {}
    }
  }
}

impl RuntimeDriver for HostDriver {
  fn on_background_events(
    &mut self,
    now: Instant,
    services: &mut EngineServices,
    world: &mut RuntimeWorld,
    shell: &mut HostShell,
    events: Vec<(u64, EngineEvent)>,
  ) -> Result<Vec<(UnitTarget, HostEvent)>, HostFault> {
    services.env.tick_now = now;
    if services
      .env
      .toolbar_cycle_deadline
      .is_some_and(|at| at <= now)
    {
      self
        .pending
        .push((UnitTarget::Broadcast, HostEvent::ToolbarChordExpired));
    }
    if self
      .loading_preview
      .as_ref()
      .is_some_and(|(end, _)| now >= *end)
    {
      self.finish_preview(services, world, shell);
    }
    for (_, event) in events {
      match event {
        EngineEvent::Package(event) => {
          match services
            .env
            .package
            .handle_async_event(event, &mut services.env.log)
          {
            Some(PackageEvent::ScanStarted { total }) if self.scene == Scene::Boot => {
              self.progress(BootProgress::packages(0, total))
            }
            Some(PackageEvent::ScanProgress { scanned, total }) if self.scene == Scene::Boot => {
              self.progress(BootProgress::packages(scanned, total))
            }
            Some(PackageEvent::ScanFinished { .. }) => {
              self.scan_finished = self.scan_deadline.take().is_some();
              services.env.revisions.packages = services.env.revisions.packages.saturating_add(1);
              self.domain_changed(DomainMask::PACKAGES);
              if self.scene == Scene::Boot {
                self.progress(BootProgress::new("packages", 82));
              }
              self
                .pending
                .push((UnitTarget::Broadcast, HostEvent::PackageScanFinished));
            }
            _ => {}
          }
        }
        EngineEvent::Task(event)
          if self.scan_deadline.is_some()
            && !matches!(event, tg_service_async::TaskStatusEvent::Finished { .. }) =>
        {
          return Err(HostFault::error(
            HostFaultDomain::Boot,
            format!("initial package scan failed: {event:?}"),
          ));
        }
        EngineEvent::Log { source, message } => {
          services
            .env
            .log
            .warn_operation_failed(source, "background_task", "host", message)
        }
        _ => {}
      }
    }
    if self.scan_deadline.is_some_and(|deadline| now >= deadline) {
      return Err(HostFault::error(
        HostFaultDomain::Boot,
        "initial package scan timed out",
      ));
    }
    self.reconcile_window(services, world, shell);
    let dt = now.saturating_duration_since(self.last_tick.replace(now).unwrap_or(now));
    if let Some(id) = self.popup
      && services.env.popup.active_count() != 0
    {
      // AppShell delivers input before custom events. The unit spends this interval only once.
      services.env.popup_input_elapsed = (!services.input.frame_events().is_empty()).then_some(dt);
      self
        .pending
        .push((UnitTarget::Unit(id), HostEvent::PopupTick(dt)));
    }
    Ok(std::mem::take(&mut self.pending))
  }

  fn handle_commands(
    &mut self,
    now: Instant,
    services: &mut EngineServices,
    world: &mut RuntimeWorld,
    shell: &mut HostShell,
    commands: Vec<(UnitId, HostCommand)>,
  ) {
    for (sender, command) in commands {
      match command {
        // TODO(remove-debug-route-picker): Dismiss temporary preview overlay instead of exiting.
        HostCommand::ExitExceptionNow if self.debug_picker.preview_overlay == Some(sender) => {
          self.clear_debug_preview_overlay(services, shell);
        }
        HostCommand::Quit | HostCommand::CancelBoot | HostCommand::ExitExceptionNow => {
          world.shutdown_requested = true
        }
        HostCommand::RequestGlobalRedraw => {
          services.frames.mark_global_dirty();
          services.presenter.request_render();
        }
        _ if self.scene != Scene::Home => continue,
        HostCommand::PushRoute(route) => self.mount_route(services, world, shell, route, false),
        HostCommand::ReplaceRoute(route) => self.mount_route(services, world, shell, route, true),
        HostCommand::PopRoute => self.pop_route(services, world, shell),
        HostCommand::ReturnToHome => self.return_home(services, world, shell),
        HostCommand::ToggleTopBar | HostCommand::CycleTopBar
          if matches!(
            self.active_route(shell, world),
            Some(HostRoute::ToolbarCustom)
          ) => {}
        HostCommand::ToggleTopBar => {
          let mut settings = services.env.effective_display_settings();
          settings.top_toolbar = !settings.top_toolbar;
          self.apply_display(services, settings);
        }
        HostCommand::CycleTopBar => self.top_bar_event(HostEvent::TopBarCycleRequested),
        HostCommand::SetTopBarPreview(text) => self.top_bar_event(HostEvent::TopBarPreview(text)),
        HostCommand::ApplySessionDisplaySettings(settings) => {
          self.apply_display(services, settings)
        }
        HostCommand::ShowNotice { text } => {
          let mut spec = PopupSpec::new(text);
          spec.text_mode = TextMode::Auto;
          self.enqueue_popup(now, services, shell, spec);
        }
        HostCommand::ShowPopup(spec) => self.enqueue_popup(now, services, shell, spec),
        HostCommand::ClearPopupSource(source) => {
          services.env.popup.clear_source(source);
          self.popup_updated(services, shell);
        }
        HostCommand::SetPopupSourceSuspended { source, suspended } => {
          if suspended {
            services.env.popup.suspend_source(source);
          } else {
            services.env.popup.resume_source(source);
          }
          self.popup_updated(services, shell);
        }
        HostCommand::CopyToClipboard { text, feedback } => {
          let written = services.clipboard.borrow_mut().write_text(&text);
          services.env.clipboard_available = services.clipboard.borrow().is_available();
          if let Some(feedback) = feedback {
            let mut spec = if written {
              PopupSpec::info(feedback.success)
            } else {
              PopupSpec::error(feedback.failure)
            };
            spec.text_mode = TextMode::Auto;
            self.enqueue_popup(now, services, shell, spec);
          }
        }
        HostCommand::RequestClipboardPaste => {
          let text = services.clipboard.borrow_mut().read_text();
          services.env.clipboard_available = services.clipboard.borrow().is_available();
          self.forward_paste(sender, text);
        }
        HostCommand::OpenLoading(kind) => self.open_loading(services, world, shell, kind),
        HostCommand::CloseLoading => self.close_loading(services, shell),
        HostCommand::ToggleCopyMode => self.toggle_copy(now, services, world, shell),
        HostCommand::ToggleScreensaver => self.toggle_screensaver(services, world, shell),
        HostCommand::ApplyTerminalCapabilities {
          unicode,
          color,
          mouse,
        } => {
          // TODO(biz-terminal-profile-persist): Store the completed terminal profile after setup.
          services
            .terminal
            .apply_capability_profile(unicode, color.as_deref(), mouse);
          services.env.terminal_capabilities = services.terminal.capabilities().clone();
          services
            .input_capture
            .set_pointer_enabled(services.env.terminal_capabilities.mouse);
          services.env.revisions.terminal = services.env.revisions.terminal.saturating_add(1);
          self.domain_changed(DomainMask::TERMINAL);
        }
        HostCommand::CompleteTerminalCheck { first_setup } => {
          // TODO(biz-terminal-profile-persist): Mark the keyboard check complete in storage.
          if first_setup {
            self.mount_route(services, world, shell, HostRoute::Home, true);
          } else {
            self.pop_route(services, world, shell);
          }
        }
        HostCommand::ApplyLanguage {
          code,
          enter_terminal_check,
        } => {
          // TODO(biz-i18n-apply-reload): Replace the preview with an actual language reload.
          self.preview_loading(
            now,
            services,
            world,
            shell,
            LoadingKind::LanguageReload {
              target_code: code,
              enter_terminal_check,
            },
          );
        }
        HostCommand::ConfirmExecuted(action) => {
          let tag = match &action {
            // TODO(biz-storage-clear-exec): Clear the confirmed scope only.
            ConfirmAction::StorageClear(_) => "biz-storage-clear-exec",
            // TODO(biz-cover-continue-exec): Replace the save only after confirmation.
            ConfirmAction::CoverContinue { .. } => "biz-cover-continue-exec",
            // TODO(biz-security-reset-exec): Apply the confirmed security operation.
            ConfirmAction::SecurityResetTerminal
            | ConfirmAction::SecurityDisableAllMods
            | ConfirmAction::SecurityDisableAllModDebug => "biz-security-reset-exec",
          };
          if matches!(self.active_route(shell, world), Some(HostRoute::Confirm(_))) {
            self.pop_route(services, world, shell);
          }
          self.enqueue_popup(now, services, shell, stub_toast(tag, format!("{action:?}")));
        }
        HostCommand::LaunchGame {
          package_id,
          override_continue,
        } => {
          // TODO(biz-game-launch): Hand the launch request to the game session manager.
          self.enqueue_popup(
            now,
            services,
            shell,
            stub_toast(
              "biz-game-launch",
              format!("{package_id:?}, override={override_continue}"),
            ),
          );
        }
        HostCommand::LaunchContinueGame => {
          // TODO(biz-home-continue-launch): Resume the validated continue slot.
          self.enqueue_popup(
            now,
            services,
            shell,
            stub_toast("biz-home-continue-launch", "Continue".into()),
          );
        }
        HostCommand::SubmitExport {
          scope,
          name,
          output_dir,
          format,
        } => {
          // TODO(biz-export-submit): Submit the archive job and relay actual progress.
          self.preview_loading(
            now,
            services,
            world,
            shell,
            LoadingKind::ExportArchive { scope },
          );
          self.enqueue_popup(
            now,
            services,
            shell,
            stub_toast(
              "biz-export-submit",
              format!("{name} ({format:?}) — {output_dir}"),
            ),
          );
        }
        HostCommand::ReturnFromGameWarning => {
          if matches!(
            self.active_route(shell, world),
            Some(HostRoute::GameWarning(_))
          ) && shell.route_stack(world.regions.main_slot).len() > 1
          {
            self.pop_route(services, world, shell);
          }
          if !matches!(self.active_route(shell, world), Some(HostRoute::GameList)) {
            let replace = matches!(
              self.active_route(shell, world),
              Some(HostRoute::GameWarning(_))
            );
            self.mount_route(services, world, shell, HostRoute::GameList, replace);
          }
        }
        // TODO(remove-debug-route-picker): Dismiss temporary window-size preview instead of exiting.
        HostCommand::WindowSizeExit if self.debug_picker.preview_overlay == Some(sender) => {
          self.clear_debug_preview_overlay(services, shell);
        }
        HostCommand::WindowSizeExit => match self
          .requirement
          .map(|(_, _, mode)| mode)
          .unwrap_or(WindowSizeExitMode::Host)
        {
          WindowSizeExitMode::Host => world.shutdown_requested = true,
          WindowSizeExitMode::Screensaver => {
            if let Some(id) = self.screensaver.take() {
              Self::dismiss(shell, services, id);
            }
          }
          WindowSizeExitMode::Game => {
            // TODO(biz-window-size-exit-lua): Stop the live session before returning to the list.
            self.enqueue_popup(
              now,
              services,
              shell,
              stub_toast("biz-window-size-exit-lua", "Game".into()),
            );
          }
        },
        HostCommand::ShowStubToast { todo_tag, detail } => {
          self.enqueue_popup(now, services, shell, stub_toast(todo_tag, detail))
        }
        // TODO(remove-debug-route-picker): Remove temporary F9 debug route picker handlers.
        HostCommand::ToggleDebugRoutePicker => self.toggle_debug_picker(services, world, shell),
        HostCommand::DebugJumpTo(target) => self.debug_jump_to(now, services, world, shell, target),
      }
    }
    self.reconcile_window(services, world, shell);
  }

  fn copy_mode_active(&self) -> bool {
    self.copy_mode.is_some()
  }

  fn is_finished(&self) -> bool {
    self.scan_finished
  }

  fn deadline(&self, services: &EngineServices, now: Instant) -> Option<Instant> {
    let popup_deadline = self
      .popup
      .and_then(|_| services.env.popup.next_deadline_in())
      .and_then(|remaining| now.checked_add(remaining));
    self
      .scan_deadline
      .into_iter()
      .chain(popup_deadline)
      .chain(services.env.toolbar_cycle_deadline)
      .chain(self.loading_preview.as_ref().map(|(end, _)| *end))
      .chain((!self.pending.is_empty()).then_some(now))
      .min()
  }
}

fn stub_toast(tag: &str, detail: String) -> PopupSpec {
  PopupSpec::info(format!("TODO({tag})  {detail}"))
}

/// Run the application's main scene through the shared scheduler.
///
/// # Errors
///
/// Return a supervised frame or callback failure.
pub(crate) fn run_application(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
) -> Result<ExitState, HostFault> {
  drive_scene(Scene::Home, services, world)
}

/// Run the exceptional exit scene through the shared scheduler.
///
/// # Errors
///
/// Return a supervised frame or callback failure.
pub(crate) fn run_exception(
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
) -> Result<ExitState, HostFault> {
  world.shutdown_requested = false;
  if world.regions.global_overlay == ViewportId(0) {
    world.regions = HostRegions::initialize(&mut services.layout, false);
  }
  drive_scene(Scene::Exception, services, world)
}

fn drive_scene(
  scene: Scene,
  services: &mut EngineServices,
  world: &mut RuntimeWorld,
) -> Result<ExitState, HostFault> {
  let mut shell = HostShell::new();
  let mut driver = HostDriver::new(scene);
  let mut previous = Instant::now();
  let result = catch_host_fault(HostFaultDomain::Runtime, || {
    spawn(
      &mut shell,
      services,
      SystemHotkeyUnit::spec(world.regions.global_overlay),
      SystemHotkeyUnit,
    );
    match scene {
      Scene::Home => driver.mount_home(services, world, &mut shell),
      Scene::Exception => {
        spawn(
          &mut shell,
          services,
          ExitWarningUnit::spec(world.regions.global_overlay),
          ExitWarningUnit::default(),
        );
      }
      Scene::Boot => unreachable!("boot initializes its own scene"),
    }
    run_loop(&mut driver, services, world, &mut shell, &mut previous)
  })
  .and_then(|result| result);
  let cleanup = catch_host_fault(HostFaultDomain::Runtime, || {
    close_scene(&mut shell, services)
  });
  result.and(cleanup).map(|()| ExitState::new())
}

/// Return the timing policy for a unit that redraws only on demand.
pub(crate) fn on_demand() -> app_shell::SessionTimingPolicy {
  app_shell::SessionTimingPolicy::new().with_target_fps(app_shell::TargetFps::OnDemand)
}

#[cfg(test)]
pub(crate) mod tests {
  use super::*;
  use crate::host_engine::runtime::step_once;

  fn with_host(test: impl FnOnce(&mut EngineServices, &mut RuntimeWorld, Instant)) {
    let root = std::env::temp_dir().join(format!(
      "tg-host-shell-{}-{}",
      std::process::id(),
      next_event_seq(),
    ));
    std::fs::create_dir_all(root.join("data/profiles")).unwrap();
    let mut services = EngineServices::for_test(root.clone());
    assert_eq!(services.frames.global_fps_cap(), Some(60));
    let now = Instant::now();
    services.frames = FrameService::new(now);
    services.layout.resize_physical(120, 40);
    let mut world = RuntimeWorld::new();
    world.regions = HostRegions::initialize(&mut services.layout, true);
    test(&mut services, &mut world, now);
    drop(services);
    std::fs::remove_dir_all(root).unwrap();
  }

  fn complete_setup(env: &mut HostEnv) {
    env.storage.write_language_code("en_us").unwrap();
    env
      .storage
      .write_terminal_profile(
        &TerminalProfile {
          unicode: Some(true),
          color: Some("truecolor".into()),
          mouse: Some(true),
          keyboard_checked: Some(true),
        },
        &mut env.log,
      )
      .unwrap();
  }

  pub(crate) fn with_home_scene(
    test: impl FnOnce(&mut HostDriver, &mut EngineServices, &mut RuntimeWorld, &mut HostShell, Instant),
  ) {
    with_host(|services, world, now| {
      services.env.i18n.load_embedded_fallback();
      complete_setup(&mut services.env);
      let mut profile = services.env.storage.display_settings_profile().clone();
      profile.logo_mode = DisplayLogoMode::Classic;
      profile.top_toolbar = false;
      services
        .env
        .storage
        .write_display_settings_profile(&profile, &mut services.env.log)
        .unwrap();
      let mut shell = HostShell::new();
      spawn(
        &mut shell,
        services,
        SystemHotkeyUnit::spec(world.regions.global_overlay),
        SystemHotkeyUnit,
      );
      let mut driver = HostDriver::new(Scene::Home);
      driver.mount_home(services, world, &mut shell);
      test(&mut driver, services, world, &mut shell, now);
      close_scene(&mut shell, services);
    });
  }

  pub(crate) fn input(services: &mut EngineServices, event: FunnelInputEvent) {
    services.input.push_funnel_event(Sequenced {
      seq: EventSeq(next_event_seq()),
      event,
    });
  }

  pub(crate) fn press(services: &mut EngineServices, key: Key) {
    key_transition(services, key, KeyTransitionKind::Press);
  }

  fn key_transition(services: &mut EngineServices, key: Key, kind: KeyTransitionKind) {
    input(
      services,
      FunnelInputEvent::Key(KeyTransition {
        key,
        kind,
        modifiers: ModifiersState::default(),
        source: InputBackendKind::Mock,
        synthetic: false,
      }),
    );
  }

  pub(crate) fn rendered_text(services: &EngineServices, shell: &HostShell, id: UnitId) -> String {
    let group = shell.unit_layer_group(id).unwrap();
    let layer = services
      .layers
      .layer(services.layers.primary_layer(group).unwrap())
      .unwrap();
    let mut screen = String::new();
    for y in 0..layer.buffer.height() {
      for x in 0..layer.buffer.width() {
        if let Some(cell) = services.layers.layer_cell(layer.id, x, y) {
          screen.push_str(&cell.text);
        }
      }
      screen.push('\n');
    }
    screen
  }

  // Keep command delivery, input processing and frame time on the production driver path.
  struct SceneHarness<'a> {
    driver: &'a mut HostDriver,
    services: &'a mut EngineServices,
    world: &'a mut RuntimeWorld,
    shell: &'a mut HostShell,
    now: Instant,
  }

  impl SceneHarness<'_> {
    fn frame(&mut self, elapsed_ms: u64) -> Option<Instant> {
      let mut previous = self.now;
      self.now += Duration::from_millis(elapsed_ms);
      step_once(
        self.driver,
        self.services,
        self.world,
        self.shell,
        self.now,
        &mut previous,
      )
      .unwrap()
    }

    fn active(&self) -> UnitId {
      self
        .shell
        .active_route(self.world.regions.main_slot)
        .unwrap()
    }

    fn send(&mut self, command: HostCommand) {
      let sender = self.active();
      self.driver.handle_commands(
        self.now,
        self.services,
        self.world,
        self.shell,
        vec![(sender, command)],
      );
    }

    fn tap(&mut self, key: Key) {
      press(self.services, key);
      key_transition(self.services, key, KeyTransitionKind::Release);
      self.frame(0);
    }

    fn right_click(&mut self) {
      for kind in [MouseEventKind::Press, MouseEventKind::Release] {
        input(
          self.services,
          FunnelInputEvent::Pointer(PointerEvent {
            kind,
            button: Some(MouseButton::Right),
            position: Some((1, 4)),
            scroll: None,
            modifiers: ModifiersState::default(),
          }),
        );
      }
      self.frame(0);
    }
  }

  fn with_scene(test: impl FnOnce(&mut SceneHarness<'_>)) {
    with_home_scene(|driver, services, world, shell, now| {
      let mut scene = SceneHarness {
        driver,
        services,
        world,
        shell,
        now,
      };
      scene.frame(0);
      test(&mut scene);
    });
  }

  #[test]
  fn first_run_gates_language_before_terminal_and_replaces_the_setup_root() {
    for saved_language in [false, true] {
      with_host(|services, world, now| {
        services.env.i18n.load_embedded_fallback();
        if saved_language {
          services.env.storage.write_language_code("en_us").unwrap();
        }
        let mut settings = services.env.effective_display_settings();
        settings.top_toolbar = true;
        services.env.session_display_override = Some(settings);
        let mut shell = HostShell::new();
        let mut driver = HostDriver::new(Scene::Home);
        driver.mount_home(services, world, &mut shell);
        let mut scene = SceneHarness {
          driver: &mut driver,
          services,
          world,
          shell: &mut shell,
          now,
        };
        scene.frame(0);
        if !saved_language {
          assert!(matches!(
            scene.driver.active_route(scene.shell, scene.world),
            Some(HostRoute::LanguageSelect {
              first_selection: true
            })
          ));
          assert!(!scene.services.env.top_toolbar_visible);
          scene.send(HostCommand::ApplyLanguage {
            code: "en_us".into(),
            enter_terminal_check: true,
          });
          scene.frame(499);
          assert!(scene.driver.loading.is_some());
          scene.frame(1);
          assert!(scene.driver.loading.is_none());
        }
        assert!(matches!(
          scene.driver.active_route(scene.shell, scene.world),
          Some(HostRoute::TerminalCheck { first_setup: true })
        ));
        assert!(!scene.services.env.top_toolbar_visible);
        scene.send(HostCommand::ApplyTerminalCapabilities {
          unicode: Some(false),
          color: Some("truecolor".into()),
          mouse: Some(true),
        });
        let caps = &scene.services.env.terminal_capabilities;
        assert!(!caps.unicode && caps.truecolor && caps.mouse);
        assert_eq!(scene.services.env.revisions.terminal, 1);
        assert!(scene.driver.pending.iter().any(|event| matches!(
          event,
          (
            UnitTarget::Broadcast,
            HostEvent::DomainChanged(DomainMask::TERMINAL)
          )
        )));
        scene.send(HostCommand::CompleteTerminalCheck { first_setup: true });
        scene.frame(0);
        assert!(matches!(
          scene.driver.active_route(scene.shell, scene.world),
          Some(HostRoute::Home)
        ));
        assert_eq!(
          scene.shell.route_stack(scene.world.regions.main_slot).len(),
          1
        );
        assert!(scene.services.env.top_toolbar_visible);
        let env = &mut scene.services.env;
        assert!(!env.storage.is_terminal_profile_complete(&mut env.log));
        assert_eq!(
          env.storage.read_language_code(&mut env.log).is_some(),
          saved_language
        );
        close_scene(scene.shell, scene.services);
      });
    }
  }

  fn confirmation(action: ConfirmAction) -> HostRoute {
    HostRoute::Confirm(ConfirmSpec {
      namespace: "clear_warning",
      title_key: "clear_warning.title",
      description_key: "clear_warning.description.cache",
      description_params: None,
      path_line: None,
      confirm_key: "clear_warning.button.confirm",
      cancel_key: "clear_warning.button.cancel",
      cooldown_secs: 9,
      action,
    })
  }

  #[test]
  fn every_page_mounts_and_returns_to_the_same_home_on_escape_or_right_press() {
    with_scene(|scene| {
      let home = scene.active();
      let slot = scene.world.regions.main_slot;
      let mut settings = scene.services.env.effective_display_settings();
      settings.top_toolbar = true;
      settings.game_list_fps = DisplayFpsLimit::Fps30;
      scene.send(HostCommand::ApplySessionDisplaySettings(settings));
      assert_eq!(scene.services.frames.global_fps_cap(), Some(30));
      assert!(
        !scene
          .services
          .env
          .storage
          .display_settings_profile()
          .top_toolbar
      );
      let package_id = PackageId::new(PackageSource::Official, PackageType::Game, "probe").unwrap();
      let pages = [
        HostRoute::LanguageSelect {
          first_selection: false,
        },
        HostRoute::TerminalCheck { first_setup: false },
        HostRoute::GameList,
        confirmation(ConfirmAction::StorageClear(ExportScope::Cache)),
        confirmation(ConfirmAction::CoverContinue { package_id }),
        confirmation(ConfirmAction::SecurityResetTerminal),
        HostRoute::Settings,
        HostRoute::DisplaySettings,
        HostRoute::ToolbarCustom,
        HostRoute::ScreensaverList,
        HostRoute::KeyBindings,
        HostRoute::Mods,
        HostRoute::StorageManagement,
        HostRoute::ExportSettings {
          scope: ExportScope::Data,
        },
        HostRoute::SecuritySettings,
      ];
      for (index, route) in pages.into_iter().enumerate() {
        let visible = !matches!(route, HostRoute::Confirm(_) | HostRoute::GameWarning(_));
        scene.send(HostCommand::PushRoute(route));
        scene.frame(0);
        let page = scene.active();
        assert_eq!(scene.shell.route_stack(slot), &[home, page]);
        assert_eq!(scene.services.env.top_toolbar_visible, visible);
        if let Some(HostRoute::Confirm(spec)) = scene.driver.active_route(scene.shell, scene.world)
        {
          let cover = matches!(spec.action, ConfirmAction::CoverContinue { .. });
          assert_eq!(spec.cooldown_secs, if cover { 0 } else { 3 });
        }
        if index % 2 == 0 {
          scene.tap(Key::Esc);
        } else {
          scene.right_click();
        }
        assert_eq!(scene.shell.route_stack(slot), &[home], "page {index}");
        assert!(!scene.shell.contains(page));
        assert_eq!(scene.driver.routes.len(), 1);
        assert!(scene.services.env.top_toolbar_visible);
      }
      // GameWarning returns to GameList rather than jumping directly back to Home.
      scene.send(HostCommand::PushRoute(HostRoute::GameList));
      scene.frame(0);
      let game_list = scene.active();
      scene.send(HostCommand::PushRoute(HostRoute::GameWarning(
        GameWarningSpec {
          reason_key: None,
          save_preserved: true,
        },
      )));
      scene.frame(0);
      let warning = scene.active();
      assert!(!scene.services.env.top_toolbar_visible);
      scene.tap(Key::Esc);
      assert_eq!(scene.shell.route_stack(slot), &[home, game_list]);
      assert!(!scene.shell.contains(warning));
      assert!(scene.services.env.top_toolbar_visible);
      scene.tap(Key::Esc);
      assert_eq!(scene.shell.route_stack(slot), &[home]);
      scene.send(HostCommand::PopRoute);
      assert_eq!(scene.active(), home);
      assert!(!scene.world.shutdown_requested);
    });
  }

  #[test]
  fn terminal_check_suppresses_system_hotkeys_while_testing_f_keys() {
    with_scene(|scene| {
      let home = scene.active();
      scene.send(HostCommand::PushRoute(HostRoute::TerminalCheck {
        first_setup: false,
      }));
      scene.frame(0);
      assert!(scene.services.env.suppress_system_hotkeys);
      for key in [Key::Fn(1), Key::Fn(3), Key::Fn(4), Key::Fn(5)] {
        scene.tap(key);
        assert!(!scene.world.shutdown_requested);
        assert_eq!(scene.driver.copy_mode, None);
        assert_eq!(scene.driver.screensaver, None);
      }
      scene.tap(Key::Esc);
      assert_eq!(scene.active(), home);
      assert!(!scene.services.env.suppress_system_hotkeys);
    });
  }

  #[test]
  fn replacement_and_unwind_reclaim_routes_and_clear_the_custom_preview() {
    with_scene(|scene| {
      let home = scene.active();
      let bar = scene.driver.top_bar.unwrap();
      scene.send(HostCommand::ToggleTopBar);
      scene.tap(Key::Enter);
      assert!(matches!(
        scene.driver.active_route(scene.shell, scene.world),
        Some(HostRoute::GameList)
      ));
      let list = scene.active();
      scene.send(HostCommand::ReplaceRoute(HostRoute::Settings));
      assert!(!scene.shell.contains(list));
      scene.send(HostCommand::PushRoute(HostRoute::ToolbarCustom));
      scene.send(HostCommand::SetTopBarPreview(Some("Editor draft".into())));
      scene.send(HostCommand::ToggleTopBar);
      scene.send(HostCommand::CycleTopBar);
      assert!(scene.services.env.top_toolbar_visible);
      assert!(
        !scene
          .driver
          .pending
          .iter()
          .any(|(_, e)| matches!(e, HostEvent::TopBarCycleRequested))
      );
      scene.frame(0);
      assert!(rendered_text(scene.services, scene.shell, bar).contains("Editor draft"));
      scene.send(HostCommand::ReturnToHome);
      scene.frame(0);
      assert_eq!(
        scene.shell.route_stack(scene.world.regions.main_slot),
        &[home]
      );
      assert_eq!(scene.driver.routes.len(), 1);
      assert!(rendered_text(scene.services, scene.shell, bar).contains("CPU"));
    });
  }

  #[test]
  fn f5_waits_for_the_chord_and_never_cycles_on_a_matched_toggle() {
    with_scene(|scene| {
      scene.tap(Key::Fn(5));
      let end = scene.now + Duration::from_millis(100);
      assert_eq!(scene.driver.deadline(scene.services, scene.now), Some(end));
      scene.frame(99);
      assert!(scene.driver.pending.is_empty());
      scene.frame(1);
      assert!(
        matches!(scene.driver.pending.as_slice(), [(UnitTarget::Unit(id), HostEvent::TopBarCycleRequested)] if Some(*id) == scene.driver.top_bar)
      );
      assert!(!scene.services.env.top_toolbar_visible);
      scene.frame(0);
      for wait in [50, 100] {
        let was_visible = scene.services.env.top_toolbar_visible;
        press(scene.services, Key::Fn(5));
        scene.frame(0);
        press(scene.services, Key::Q);
        scene.frame(wait);
        assert_eq!(scene.services.env.top_toolbar_visible, !was_visible);
        assert_eq!(scene.services.env.toolbar_cycle_deadline, None);
        assert!(
          !scene
            .driver
            .pending
            .iter()
            .any(|(_, e)| matches!(e, HostEvent::TopBarCycleRequested))
        );
        key_transition(scene.services, Key::Q, KeyTransitionKind::Release);
        key_transition(scene.services, Key::Fn(5), KeyTransitionKind::Release);
        scene.frame(100);
        assert!(scene.driver.pending.is_empty());
      }
    });
  }

  #[test]
  fn key_domain_reload_replaces_only_user_overrides_and_cancels_pending_chords() {
    with_scene(|scene| {
      scene.tap(Key::Fn(5));
      let mut profile = KeyBindingsProfile::default();
      profile
        .user
        .global
        .insert("host_key.force_stop".into(), vec![vec!["f9".into()]]);
      profile.user.global.insert(
        "host_key.screensaver".into(),
        vec![vec!["invalid-key".into()]],
      );
      let env = &mut scene.services.env;
      env
        .storage
        .write_key_bindings_profile(&profile, &mut env.log)
        .unwrap();
      scene.driver.domain_changed(DomainMask::KEY_BINDINGS);
      scene.frame(1);
      assert_eq!(scene.services.env.toolbar_cycle_deadline, None);
      scene.tap(Key::Fn(4));
      assert!(!scene.world.shutdown_requested);
      scene.tap(Key::Fn(3));
      assert!(scene.driver.screensaver.is_some());
      scene.tap(Key::Fn(9));
      assert!(scene.world.shutdown_requested);
    });
  }

  #[test]
  fn copy_and_screensaver_hotkeys_preserve_the_snapshot_and_restore_chrome() {
    with_scene(|scene| {
      scene.send(HostCommand::ToggleTopBar);
      scene.frame(0);
      let frozen = scene.services.copy_mode.freeze_frame().unwrap();
      scene.tap(Key::Fn(1));
      let copy = scene.driver.copy_mode.unwrap();
      assert!(!scene.services.env.top_toolbar_visible);
      scene.frame(0);
      assert_eq!(
        scene.services.env.popup.next_deadline_in(),
        Some(Duration::from_secs(4))
      );
      let layers = &scene.services.layers;
      let presented = scene.services.compositor.compose(layers);
      let text = CopyModeService::plain_text(
        &presented,
        CopyModeService::whole_frame_rect(&presented).unwrap(),
      );
      assert!(text.contains("Copy Mode.") && !text.contains("{key:"));
      assert!(
        scene
          .shell
          .unit_occlusion(scene.active())
          .unwrap()
          .render_occluded
      );
      scene.tap(Key::Fn(3));
      assert_eq!(scene.driver.screensaver, None);
      assert_eq!(
        scene.services.copy_mode.freeze_frame().as_ref(),
        Some(&frozen)
      );
      scene.tap(Key::Esc);
      assert!(!scene.shell.contains(copy));
      assert_eq!(scene.services.env.popup.active_count(), 0);
      assert_eq!(
        scene.services.copy_mode.freeze_frame().as_ref(),
        Some(&frozen)
      );
      assert!(scene.services.env.top_toolbar_visible);
      scene.tap(Key::Fn(3));
      let saver = scene.driver.screensaver.unwrap();
      assert!(!scene.services.env.top_toolbar_visible);
      scene.frame(0);
      assert_ne!(
        scene.services.copy_mode.freeze_frame().as_ref(),
        Some(&frozen)
      );
      scene.right_click();
      assert!(scene.shell.contains(saver));
      scene.tap(Key::Fn(3));
      assert!(!scene.shell.contains(saver));
      assert!(scene.services.env.top_toolbar_visible);
      scene.tap(Key::Fn(4));
      assert!(scene.world.shutdown_requested);
    });
  }

  #[test]
  fn loading_and_size_warning_dismiss_only_their_own_session() {
    with_scene(|scene| {
      scene.send(HostCommand::ToggleTopBar);
      scene.send(HostCommand::OpenLoading(LoadingKind::ExportArchive {
        scope: ExportScope::Log,
      }));
      scene.frame(0);
      assert!(!scene.services.env.top_toolbar_visible);
      let loading = scene.driver.loading.unwrap();
      scene.tap(Key::Esc);
      assert!(scene.shell.contains(loading));
      scene.send(HostCommand::CloseLoading);
      scene.frame(0);
      assert!(!scene.shell.contains(loading));
      assert!(scene.services.env.top_toolbar_visible);
      scene.tap(Key::Fn(3));
      input(
        scene.services,
        FunnelInputEvent::Window(WindowEvent::Resized {
          width: 90,
          height: 24,
        }),
      );
      scene.frame(0);
      assert_eq!(
        scene.driver.requirement,
        Some((95, 24, WindowSizeExitMode::Screensaver))
      );
      scene.tap(Key::Esc);
      assert!(scene.driver.screensaver.is_none());
      assert!(!scene.world.shutdown_requested);
      assert_eq!(
        scene.driver.requirement,
        Some((95, 26, WindowSizeExitMode::Host))
      );
      scene.frame(0);
      assert!(scene.driver.warning.is_some());
      assert!(!scene.services.env.top_toolbar_visible);
      scene.right_click();
      assert!(scene.world.shutdown_requested);
    });
  }

  #[test]
  fn clipboard_results_go_only_to_the_live_requester_and_preserve_text() {
    struct Receiver;
    impl AppUnit<HostEnv, HostEvent, HostCommand> for Receiver {
      fn handle_event(
        &mut self,
        ctx: &mut HostContext<'_>,
        event: &EventEnvelope<app_shell::UnitEvent<HostEvent>>,
      ) {
        if let app_shell::UnitEvent::Custom(HostEvent::ClipboardPasted(text)) = &event.payload {
          ctx.emit_command(HostCommand::ShowNotice { text: text.clone() });
        }
      }
    }
    with_scene(|scene| {
      let region = scene.world.regions.main_slot;
      let requester = spawn(
        scene.shell,
        scene.services,
        UnitSpec::new("paste", region, LayerBand::Session, 100),
        Receiver,
      );
      // Exercise both backend outcomes without touching the user's system clipboard.
      scene.driver.forward_paste(requester, None);
      assert!(scene.driver.pending.is_empty());
      let payload = "paste\n剪贴板";
      scene.driver.forward_paste(requester, Some(payload.into()));
      assert!(
        matches!(scene.driver.pending.as_slice(), [(UnitTarget::Unit(id), HostEvent::ClipboardPasted(text))] if *id == requester && text == payload)
      );
      scene.frame(0);
      assert_eq!(scene.services.env.popup.view().unwrap().text, payload);
      scene.driver.forward_paste(requester, Some("stale".into()));
      HostDriver::dismiss(scene.shell, scene.services, requester);
      scene.frame(0);
      assert_eq!(scene.services.env.popup.queued_count(), 0);
    });
  }

  #[test]
  fn localized_boot_checklist_collapses_to_progress_in_one_row() {
    with_host(|services, world, now| {
      services.env.i18n.load_embedded_fallback();
      let mut shell = HostShell::new();
      let mut driver = HostDriver::boot(&mut shell, services, world.regions);
      let boot = shell.ordered_units()[1];
      let mut previous = now;
      driver.progress(BootProgress::new("packages", 58));
      step_once(&mut driver, services, world, &mut shell, now, &mut previous).unwrap();
      let screen = rendered_text(services, &shell, boot);
      for stage in [
        "storage",
        "terminal",
        "language",
        "services",
        "packages",
        "listeners",
        "runtime",
        "ready",
      ] {
        let label = services
          .env
          .i18n
          .get_runtime_text("boot_loading", &format!("boot_loading.stage.{stage}"));
        assert!(screen.contains(label.trim_start_matches("f%")));
      }
      assert!(screen.contains("[>] Preparing mod packages") && !screen.contains("f%"));
      input(
        services,
        FunnelInputEvent::Window(WindowEvent::Resized {
          width: 12,
          height: 1,
        }),
      );
      driver.progress(BootProgress::new("ready", 100));
      step_once(&mut driver, services, world, &mut shell, now, &mut previous).unwrap();
      assert_eq!(rendered_text(services, &shell, boot).trim(), "100%");
      close_scene(&mut shell, services);
    });
  }

  #[test]
  fn exception_panel_localizes_the_countdown_and_exit_binding() {
    with_host(|services, world, now| {
      services.env.i18n.load_embedded_fallback();
      let mut shell = HostShell::new();
      let mut driver = HostDriver::new(Scene::Exception);
      let spec = ExitWarningUnit::spec(world.regions.global_overlay);
      assert!(spec.input.ime_lock);
      let warning = spawn(&mut shell, services, spec, ExitWarningUnit::default());
      let mut previous = now;
      step_once(&mut driver, services, world, &mut shell, now, &mut previous).unwrap();
      let screen = rendered_text(services, &shell, warning);
      for label in [
        "Unexpected Exit",
        "Check the log",
        "Exiting in 3 seconds",
        "Exit Now",
      ] {
        assert!(screen.contains(label));
      }
      assert!(!screen.contains("{value:") && !screen.contains("{key:") && !screen.contains("f%"));
      close_scene(&mut shell, services);
    });
  }

  #[test]
  fn boot_progress_and_f4_share_the_host_tick() {
    with_host(|services, world, now| {
      let mut shell = HostShell::new();
      let mut driver = HostDriver::boot(&mut shell, services, world.regions);
      let boot = shell.ordered_units()[1];
      let mut previous = now;
      driver.progress(BootProgress::new("Configuring terminal", 35));
      step_once(&mut driver, services, world, &mut shell, now, &mut previous).unwrap();
      let screen = rendered_text(services, &shell, boot);
      assert!(screen.contains("Configuring terminal") && screen.contains("35%"));
      driver.progress(BootProgress::new("Indexing packages", 72));
      press(services, Key::Fn(4));
      step_once(
        &mut driver,
        services,
        world,
        &mut shell,
        now + Duration::from_millis(1),
        &mut previous,
      )
      .unwrap();
      assert!(world.shutdown_requested);
      let screen = rendered_text(services, &shell, boot);
      assert!(screen.contains("Indexing packages") && screen.contains("72%"));
      close_scene(&mut shell, services);
    });
  }

  #[test]
  fn system_quit_prefers_player_binding() {
    with_host(|services, world, now| {
      let mut profile = KeyBindingsProfile::default();
      profile
        .user
        .global
        .insert("host_key.force_stop".into(), vec![vec!["f9".into()]]);
      services
        .env
        .storage
        .write_key_bindings_profile(&profile, &mut services.env.log)
        .unwrap();
      let mut shell = HostShell::new();
      let mut driver = HostDriver::boot(&mut shell, services, world.regions);
      let mut previous = now;
      press(services, Key::Fn(4));
      step_once(&mut driver, services, world, &mut shell, now, &mut previous).unwrap();
      assert!(!world.shutdown_requested);
      press(services, Key::Fn(9));
      step_once(&mut driver, services, world, &mut shell, now, &mut previous).unwrap();
      assert!(world.shutdown_requested);
      close_scene(&mut shell, services);
    });
  }

  #[test]
  fn exception_exit_uses_fixed_countdown_and_escape_action() {
    for escape in [false, true] {
      with_host(|services, world, now| {
        let mut shell = HostShell::new();
        let mut driver = HostDriver::new(Scene::Exception);
        let warning = spawn(
          &mut shell,
          services,
          ExitWarningUnit::spec(world.regions.global_overlay),
          ExitWarningUnit::default(),
        );
        let mut previous = now;
        step_once(&mut driver, services, world, &mut shell, now, &mut previous).unwrap();
        assert!(rendered_text(services, &shell, warning).contains("3 s"));
        if escape {
          press(services, Key::Esc);
          step_once(&mut driver, services, world, &mut shell, now, &mut previous).unwrap();
        } else {
          for tick in 1..=30 {
            assert!(!world.shutdown_requested);
            step_once(
              &mut driver,
              services,
              world,
              &mut shell,
              now + Duration::from_millis(tick * 100),
              &mut previous,
            )
            .unwrap();
          }
        }
        assert!(world.shutdown_requested);
        close_scene(&mut shell, services);
      });
    }
  }

  #[test]
  fn terminal_minimum_adds_only_visible_chrome() {
    assert_eq!(required_terminal_size(false), (95, 24));
    assert_eq!(required_terminal_size(true), (95, 26));
  }

  #[test]
  fn warning_tracks_toolbar_changes_until_the_whole_terminal_fits() {
    with_home_scene(|driver, services, world, shell, now| {
      let mut previous = now;
      services.layout.resize_physical(95, 24);
      let mut settings = services.env.effective_display_settings();
      settings.top_toolbar = true;
      driver.apply_display(services, settings);
      step_once(driver, services, world, shell, now, &mut previous).unwrap();
      let warning = driver.warning.unwrap();
      let screen = rendered_text(services, shell, warning);
      assert!(screen.contains("Terminal needs at least: 95 x 26"));
      assert!(screen.contains("Current terminal: 95 x 24"));
      services.layout.resize_physical(95, 26);
      step_once(driver, services, world, shell, now, &mut previous).unwrap();
      assert_eq!(driver.warning, None);
      assert_eq!(
        services
          .layout
          .group_viewport_rect(world.regions.main_slot)
          .height,
        24
      );
    });
  }

  #[test]
  fn home_uses_the_profile_fps_and_reserves_visible_chrome() {
    with_host(|services, world, now| {
      complete_setup(&mut services.env);
      let mut shell = HostShell::new();
      let mut driver = HostDriver::new(Scene::Home);
      let mut previous = now;
      let mut profile = services.env.storage.display_settings_profile().clone();
      profile.logo_mode = DisplayLogoMode::Classic;
      profile.top_toolbar = true;
      profile.game_list_fps = DisplayFpsLimit::Fps30;
      services
        .env
        .storage
        .write_display_settings_profile(&profile, &mut services.env.log)
        .unwrap();
      services.frames.set_global_fps_cap(Some(60));
      spawn(
        &mut shell,
        services,
        SystemHotkeyUnit::spec(world.regions.global_overlay),
        SystemHotkeyUnit,
      );
      driver.mount_home(services, world, &mut shell);
      let home = shell.active_route(world.regions.main_slot).unwrap();
      assert_eq!(services.frames.global_fps_cap(), Some(30));
      assert!(services.env.top_toolbar_visible);
      assert_eq!(shell.unit_count(), 4);
      assert!(services.layout.is_region_visible(world.regions.top_chrome));
      step_once(&mut driver, services, world, &mut shell, now, &mut previous).unwrap();
      assert_eq!(
        services.layout.group_viewport_rect(world.regions.main_slot),
        Rect {
          x: 0,
          y: 2,
          width: 120,
          height: 38
        }
      );
      press(services, Key::Fn(2));
      step_once(
        &mut driver,
        services,
        world,
        &mut shell,
        now + Duration::from_millis(10),
        &mut previous,
      )
      .unwrap();
      assert_eq!(
        services.layout.group_viewport_rect(world.regions.main_slot),
        Rect {
          x: 0,
          y: 2,
          width: 120,
          height: 38
        }
      );
      assert_eq!(shell.unit_count(), 4);

      input(
        services,
        FunnelInputEvent::Window(WindowEvent::Resized {
          width: 94,
          height: 24,
        }),
      );
      step_once(
        &mut driver,
        services,
        world,
        &mut shell,
        now + Duration::from_millis(20),
        &mut previous,
      )
      .unwrap();
      let warning = driver.warning.unwrap();
      assert!(rendered_text(services, &shell, warning).contains("95 x 26"));
      assert!(!services.layout.is_region_visible(world.regions.top_chrome));
      assert!(shell.unit_occlusion(home).unwrap().render_occluded);
      assert_eq!(
        services
          .frames
          .is_render_eligible(shell.unit_clock(home).unwrap()),
        Some(false)
      );
      input(
        services,
        FunnelInputEvent::Window(WindowEvent::Resized {
          width: 95,
          height: 26,
        }),
      );
      step_once(
        &mut driver,
        services,
        world,
        &mut shell,
        now + Duration::from_millis(30),
        &mut previous,
      )
      .unwrap();
      assert_eq!(driver.warning, None);
      assert!(!shell.contains(warning));
      assert_eq!(
        services
          .frames
          .is_render_eligible(shell.unit_clock(home).unwrap()),
        Some(true)
      );
      assert!(rendered_text(services, &shell, home).contains(&format!("v{HOST_VERSION}")));
      close_scene(&mut shell, services);
    });
  }

  #[test]
  fn domain_mask_revisions_and_auto_rich_notice_work_end_to_end() {
    assert!(DomainMask::EMPTY.is_empty());
    let mask = DomainMask::I18N.union(DomainMask::DISPLAY);
    assert!(!mask.is_empty());
    assert!(mask.contains(DomainMask::I18N));
    assert!(mask.contains(DomainMask::DISPLAY));
    assert!(!mask.contains(DomainMask::PACKAGES));

    with_home_scene(|driver, services, world, shell, now| {
      let unit = shell.active_route(world.regions.main_slot).unwrap();
      assert_eq!(services.env.revisions.display, 0);
      driver.handle_commands(
        now,
        services,
        world,
        shell,
        vec![(unit, HostCommand::ToggleTopBar)],
      );
      assert_eq!(services.env.revisions.display, 1);
      assert!(services.env.top_toolbar_visible);
      assert!(!services.env.storage.display_settings_profile().top_toolbar);
    });

    with_home_scene(|driver, services, world, shell, now| {
      let mut previous = now;
      let home = shell.active_route(world.regions.main_slot).unwrap();
      driver.handle_commands(
        now,
        services,
        world,
        shell,
        vec![(
          home,
          HostCommand::ShowNotice {
            text: "f%<fg:green>Saved</fg>".into(),
          },
        )],
      );
      step_once(driver, services, world, shell, now, &mut previous).unwrap();
      let slice = services
        .layers
        .ordered_layers()
        .into_iter()
        .find(|layer| layer.spec.band == LayerBand::SystemPopup)
        .expect("visible popup slice");
      let row: String = (0..slice.spec.rect.width)
        .map(|x| {
          services
            .layers
            .layer_cell(slice.id, x, 1)
            .unwrap()
            .text
            .as_str()
        })
        .collect();
      assert!(row.contains("Saved"));
      assert!(!row.contains("f%"));
      let start = row.find('S').unwrap() as u16;
      assert_eq!(
        services
          .layers
          .layer_cell(slice.id, start, 1)
          .unwrap()
          .style
          .foreground,
        Some(TextColor::Terminal(TerminalColor::Green))
      );
    });
  }

  // TODO(remove-debug-route-picker): Remove temporary F9 debug route picker regression test.
  #[test]
  fn debug_f9_route_picker_jumps_to_routes_and_safe_overlay_previews() {
    with_scene(|scene| {
      // Reachable even while TerminalCheck suppresses ordinary system hotkeys.
      scene.send(HostCommand::ReplaceRoute(HostRoute::TerminalCheck {
        first_setup: true,
      }));
      scene.frame(0);
      assert!(scene.services.env.suppress_system_hotkeys);

      scene.tap(Key::Fn(9));
      assert!(scene.driver.debug_picker.is_open());

      // Pressing F9 again closes the picker without leaving TerminalCheck.
      scene.tap(Key::Fn(9));
      assert!(!scene.driver.debug_picker.is_open());
      assert!(matches!(
        scene.driver.active_route(scene.shell, scene.world),
        Some(HostRoute::TerminalCheck { first_setup: true })
      ));

      // Force-route to Settings via DebugJumpTo and verify clean root replacement.
      scene.tap(Key::Fn(9));
      assert!(scene.driver.debug_picker.is_open());
      scene.send(HostCommand::DebugJumpTo(DebugScreenTarget::Settings));
      scene.frame(0);
      assert!(!scene.driver.debug_picker.is_open());
      assert!(matches!(
        scene.driver.active_route(scene.shell, scene.world),
        Some(HostRoute::Settings)
      ));
      assert_eq!(
        scene.shell.route_stack(scene.world.regions.main_slot).len(),
        1
      );

      // Previewing ExitWarning dismisses on Esc instead of terminating the host.
      scene.send(HostCommand::DebugJumpTo(DebugScreenTarget::ExitWarning));
      scene.frame(0);
      assert!(scene.driver.debug_picker.preview_overlay.is_some());
      scene.tap(Key::Esc);
      assert!(scene.driver.debug_picker.preview_overlay.is_none());
      assert!(!scene.world.shutdown_requested);

      // Previewing WindowSizeWarning dismisses on Esc instead of terminating the host.
      scene.send(HostCommand::DebugJumpTo(
        DebugScreenTarget::WindowSizeWarning,
      ));
      scene.frame(0);
      assert!(scene.driver.debug_picker.preview_overlay.is_some());
      scene.tap(Key::Esc);
      assert!(scene.driver.debug_picker.preview_overlay.is_none());
      assert!(!scene.world.shutdown_requested);
    });
  }
}
