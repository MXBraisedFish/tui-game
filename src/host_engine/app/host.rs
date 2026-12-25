//! Assemble application scenes and execute commands from the shared host loop.

use std::time::{Duration, Instant};

use super::services::default_terminal_fps_cap;
use super::{EngineEvent, EngineServices, RuntimeWorld};
use crate::host_engine::core::{ExitState, HostFault, HostFaultDomain, catch_host_fault};
use crate::host_engine::runtime::{RuntimeDriver, run_loop};
use crate::host_engine::services::app_shell::{
  AppShell, AppUnit, ShellServices, UnitId, UnitSpec, UnitTarget,
};
use crate::host_engine::services::*;
use crate::host_engine::ui::units::{
  BootLoadingUnit, ExitWarningUnit, HomeUnit, PopupUnit, SystemHotkeyUnit, WindowSizeWarningUnit,
};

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
      global_fps: 0.0,
    }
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
    Self::new("Scanning packages", 58 + progress as u8)
  }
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
  /// Advance visible popup lifetimes by the elapsed host time.
  PopupTick(Duration),
  /// Refresh the popup slices after a queue submission.
  PopupUpdated,
  TopBarCycleRequested,
  TopBarVisibilityChanged(bool),
  WindowSizeRequirement {
    required_width: u64,
    required_height: u64,
  },
}

/// Commands emitted by a unit for the application driver.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code, reason = "Application command contract for hosted units")]
pub(crate) enum HostCommand {
  Quit,
  CancelBoot,
  ExitExceptionNow,
  ToggleTopBar,
  CycleTopBar,
  ShowNotice { text: String },
  RequestGlobalRedraw,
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

pub(crate) struct HostDriver {
  scene: Scene,
  warning: Option<UnitId>,
  popup: Option<UnitId>,
  last_tick: Option<Instant>,
  scan_deadline: Option<Instant>,
  scan_finished: bool,
  pending: Vec<(UnitTarget, HostEvent)>,
  requirement: Option<(u64, u64)>,
  toolbar: Option<bool>,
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
      toolbar: None,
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
    services
      .frames
      .set_global_fps_cap(default_terminal_fps_cap());
    services
      .layout
      .set_region_visible(world.regions.top_chrome, false);
    self.toolbar = Some(false);
    let (mut parts, env) = shell_services(services);
    shell.push_route(
      world.regions.main_slot,
      HomeUnit::spec(world.regions.main_slot),
      HomeUnit::new(),
      &mut parts,
      env,
    );
    self.popup = Some(shell.spawn_unit(
      PopupUnit::spec(world.regions.main_slot),
      PopupUnit::new(),
      &mut parts,
      env,
    ));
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
    if services.env.popup.enqueue(spec).id().is_some()
      && let Some(id) = self.popup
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
    let required = required_terminal_size(self.toolbar.unwrap_or(false));
    let size = services.layout.physical_size();
    let too_small = u64::from(size.width) < required.0 || u64::from(size.height) < required.1;
    match (too_small, self.warning) {
      (true, None) => {
        let unit = WindowSizeWarningUnit::new(required.0, required.1);
        self.warning = Some(spawn(
          shell,
          services,
          WindowSizeWarningUnit::spec(world.regions.global_overlay),
          unit,
        ));
      }
      (false, Some(id)) => {
        let (mut parts, env) = shell_services(services);
        let tasks = shell.despawn_unit(id, &mut parts, env).unwrap_or_default();
        services.async_runtime.cancel_tasks(tasks);
        self.warning = None;
      }
      _ => {}
    }
    if self.requirement != Some(required) {
      self.requirement = Some(required);
      self.pending.push((
        UnitTarget::Broadcast,
        HostEvent::WindowSizeRequirement {
          required_width: required.0,
          required_height: required.1,
        },
      ));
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
              if self.scene == Scene::Boot {
                self.progress(BootProgress::new("Packages ready", 82));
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
    for (_, command) in commands {
      match command {
        HostCommand::Quit | HostCommand::CancelBoot | HostCommand::ExitExceptionNow => {
          world.shutdown_requested = true
        }
        HostCommand::ToggleTopBar | HostCommand::CycleTopBar if self.scene == Scene::Home => {}
        HostCommand::ToggleTopBar => {
          let mut profile = services.env.storage.display_settings_profile().clone();
          profile.top_toolbar = !self.toolbar.unwrap_or(profile.top_toolbar);
          self.toolbar = Some(profile.top_toolbar);
          if let Err(error) = services
            .env
            .storage
            .write_display_settings_profile(&profile, &mut services.env.log)
          {
            services.env.log.warn_operation_failed(
              LogSource::Storage,
              "toggle_toolbar",
              "display_settings",
              error.to_string(),
            );
          } else {
            services.env.revisions.display = services.env.revisions.display.saturating_add(1);
          }
          services
            .layout
            .set_region_visible(world.regions.top_chrome, profile.top_toolbar);
          self.pending.push((
            UnitTarget::Broadcast,
            HostEvent::TopBarVisibilityChanged(profile.top_toolbar),
          ));
          services.frames.mark_global_dirty();
        }
        HostCommand::CycleTopBar => {
          self
            .pending
            .push((UnitTarget::Broadcast, HostEvent::TopBarCycleRequested));
          services.frames.mark_global_dirty();
        }
        HostCommand::ShowNotice { text } => {
          let mut spec = PopupSpec::new(text);
          spec.text_mode = TextMode::Auto;
          self.enqueue_popup(now, services, shell, spec);
        }
        HostCommand::RequestGlobalRedraw => {
          services.frames.mark_global_dirty();
          services.presenter.request_render();
        }
      }
    }
    self.reconcile_window(services, world, shell);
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
      .chain((!self.pending.is_empty()).then_some(now))
      .min()
  }
}

/// Run the application's neutral home scene through the shared scheduler.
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

  pub(crate) fn with_home_scene(
    test: impl FnOnce(&mut HostDriver, &mut EngineServices, &mut RuntimeWorld, &mut HostShell, Instant),
  ) {
    with_host(|services, world, now| {
      services.env.i18n.load_embedded_fallback();
      let mut profile = services.env.storage.display_settings_profile().clone();
      profile.logo_mode = DisplayLogoMode::Classic;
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
    input(
      services,
      FunnelInputEvent::Key(KeyTransition {
        key,
        kind: KeyTransitionKind::Press,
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
        .insert("host.quit".into(), vec![vec!["f9".into()]]);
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
      services
        .layout
        .set_region_visible(world.regions.top_chrome, true);
      driver.toolbar = Some(true);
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
  fn home_uses_sixty_hz_and_the_full_viewport_with_a_95_by_24_minimum() {
    with_host(|services, world, now| {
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
      services.frames.set_global_fps_cap(Some(30));
      spawn(
        &mut shell,
        services,
        SystemHotkeyUnit::spec(world.regions.global_overlay),
        SystemHotkeyUnit,
      );
      driver.mount_home(services, world, &mut shell);
      let home = shell.active_route(world.regions.main_slot).unwrap();
      assert_eq!(services.frames.global_fps_cap(), Some(60));
      assert_eq!(driver.toolbar, Some(false));
      assert_eq!(shell.unit_count(), 3);
      assert!(!services.layout.is_region_visible(world.regions.top_chrome));
      step_once(&mut driver, services, world, &mut shell, now, &mut previous).unwrap();
      assert_eq!(
        services.layout.group_viewport_rect(world.regions.main_slot),
        Rect {
          x: 0,
          y: 0,
          width: 120,
          height: 40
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
          y: 0,
          width: 120,
          height: 40
        }
      );
      assert_eq!(shell.unit_count(), 3);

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
      assert!(rendered_text(services, &shell, warning).contains("95 x 24"));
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
          height: 24,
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

    with_host(|services, world, now| {
      let mut shell = HostShell::new();
      let mut driver = HostDriver::new(Scene::Exception);
      let unit = spawn(
        &mut shell,
        services,
        ExitWarningUnit::spec(world.regions.global_overlay),
        ExitWarningUnit::default(),
      );
      assert_eq!(services.env.revisions.display, 0);
      driver.handle_commands(
        now,
        services,
        world,
        &mut shell,
        vec![(unit, HostCommand::ToggleTopBar)],
      );
      assert_eq!(services.env.revisions.display, 1);
      close_scene(&mut shell, services);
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
}
