//! Dynamic host UI page and overlay sessions bound 1:1 to navigation and overlay stacks.
//!
//! Every host page in [`UiTreeState`] and every overlay in [`OverlayStackState`] is created lazily
//! on entry and torn down immediately when popped or removed, releasing its [`UiObjectPool`] and
//! clearing focus/hover captures without retaining inactive page instances across the runtime.

use super::*;
use crate::host_engine::services::{UiObjectPool, UiObjectPoolOwner};
use std::collections::HashSet;

/// Dynamic session host managing live host UI pages, live overlays, and runtime coordinators.
pub(super) struct HostSessionHost {
  logo_mode: DisplayLogoMode,
  logo_seed: u64,
  pub screensaver_random: RandomGeneratorId,

  // Dynamic page sessions (live only while present in the active or return UiTreeState path).
  pub home: Option<HomeUi>,
  pub settings: Option<SettingsUi>,
  pub key_bindings: Option<KeyBindingsUi>,
  pub global_key_bindings: Option<GlobalKeyBindingsUi>,
  pub game_key_bindings: Option<GameKeyBindingsUi>,
  pub display_settings: Option<DisplaySettingsUi>,
  pub toolbar_custom: Option<ToolbarCustomUi>,
  pub screensaver_list: Option<ScreensaverListUi>,
  pub security_settings: Option<SecuritySettingsUi>,
  pub storage_management: Option<StorageManagementUi>,
  pub storage_management_clear: Option<StorageManagementClearUi>,
  pub storage_management_export: Option<StorageManagementExportUi>,
  pub storage_management_view: Option<StorageManagementViewUi>,
  pub language_select: Option<LanguageSelectUi>,
  pub terminal_check: Option<TerminalCheckUi>,
  pub mods: Option<ModsUi>,
  pub game_list: Option<GameListUi>,
  pub game_package: Option<GamePackageUi>,
  pub screensaver_package: Option<ScreensaverPackageUi>,
  pub about: Option<AboutUi>,

  // Dynamic overlay sessions (live only while present in OverlayStackState).
  pub window_size: Option<WindowSizeWarningUi>,
  pub game_warning: Option<GameWarningUi>,
  pub clear_warning: Option<ClearWarningUi>,
  pub cover_continue: Option<CoverContinueUi>,
  pub export_settings: Option<ExportSettingsUi>,
  pub copy_mode: Option<CopyModeUi>,
  pub screensaver_overlay: Option<ScreensaverOverlayUi>,
  pub export_loading: Option<ExportLoadingUi>,
  pub language_loading: Option<LanguageLoadingUi>,

  // Host-level runtime coordinators.
  pub top_toolbar: TopToolbarRuntime,
  pub language_loading_state: LanguageLoadingRuntime,
  pub export_loading_state: ExportLoadingRuntime,
  pub pending_screensaver_hotkey: Option<PendingHostHotkey>,
  pub pending_toolbar_hotkey: Option<PendingHostHotkey>,
  pub lua_events: LuaEventBroker,
  pub frame: u64,
}

impl HostSessionHost {
  /// Create a dynamic session host with no eagerly constructed pages or overlays.
  pub(super) fn new(
    logo_mode: DisplayLogoMode,
    logo_seed: u64,
    screensaver_random: RandomGeneratorId,
  ) -> Self {
    Self {
      logo_mode,
      logo_seed,
      screensaver_random,
      home: None,
      settings: None,
      key_bindings: None,
      global_key_bindings: None,
      game_key_bindings: None,
      display_settings: None,
      toolbar_custom: None,
      screensaver_list: None,
      security_settings: None,
      storage_management: None,
      storage_management_clear: None,
      storage_management_export: None,
      storage_management_view: None,
      language_select: None,
      terminal_check: None,
      mods: None,
      game_list: None,
      game_package: None,
      screensaver_package: None,
      about: None,
      window_size: None,
      game_warning: None,
      clear_warning: None,
      cover_continue: None,
      export_settings: None,
      copy_mode: None,
      screensaver_overlay: None,
      export_loading: None,
      language_loading: None,
      top_toolbar: TopToolbarRuntime::new(),
      language_loading_state: LanguageLoadingRuntime::default(),
      export_loading_state: ExportLoadingRuntime::default(),
      pending_screensaver_hotkey: None,
      pending_toolbar_hotkey: None,
      lua_events: LuaEventBroker::new(),
      frame: 0,
    }
  }

  /// Reconcile live page and overlay sessions with `UiTreeState` and `OverlayStackState`.
  ///
  /// Destroys and releases object pools for any page or overlay no longer on its stack, and
  /// lazily instantiates any newly pushed page or overlay session.
  pub(super) fn sync_sessions(&mut self, world: &RuntimeWorld, services: &mut EngineServices) {
    let live_pages = retained_ui_kinds(world);
    let live_overlays = active_overlay_kinds(world);

    // 1. Tear down popped/exited page sessions and release their widget pools.
    macro_rules! drop_if_absent_page {
      ($kind:expr, $field:ident) => {
        if !live_pages.contains(&$kind)
          && let Some(mut ui) = self.$field.take()
        {
          clear_exiting_pool(ui.objects_mut(), services);
        }
      };
    }
    drop_if_absent_page!(UiNodeKind::Home, home);
    drop_if_absent_page!(UiNodeKind::Settings, settings);
    drop_if_absent_page!(UiNodeKind::KeyBindings, key_bindings);
    drop_if_absent_page!(UiNodeKind::GlobalKeyBindings, global_key_bindings);
    drop_if_absent_page!(UiNodeKind::GameKeyBindings, game_key_bindings);
    drop_if_absent_page!(UiNodeKind::DisplaySettings, display_settings);
    drop_if_absent_page!(UiNodeKind::ToolbarCustom, toolbar_custom);
    drop_if_absent_page!(UiNodeKind::ScreensaverList, screensaver_list);
    drop_if_absent_page!(UiNodeKind::SecuritySettings, security_settings);
    drop_if_absent_page!(UiNodeKind::StorageManagement, storage_management);
    drop_if_absent_page!(UiNodeKind::StorageManagementClear, storage_management_clear);
    drop_if_absent_page!(
      UiNodeKind::StorageManagementExport,
      storage_management_export
    );
    drop_if_absent_page!(UiNodeKind::StorageManagementView, storage_management_view);
    drop_if_absent_page!(UiNodeKind::LanguageSelect, language_select);
    drop_if_absent_page!(UiNodeKind::TerminalCheck, terminal_check);
    drop_if_absent_page!(UiNodeKind::Mods, mods);
    drop_if_absent_page!(UiNodeKind::GameList, game_list);
    drop_if_absent_page!(UiNodeKind::GamePackage, game_package);
    drop_if_absent_page!(UiNodeKind::ScreensaverPackage, screensaver_package);
    drop_if_absent_page!(UiNodeKind::About, about);

    // 2. Tear down closed overlay sessions and release their widget pools.
    macro_rules! drop_if_absent_overlay {
      ($kind:expr, $field:ident) => {
        if !live_overlays.contains(&$kind)
          && let Some(mut ui) = self.$field.take()
        {
          clear_exiting_pool(ui.objects_mut(), services);
        }
      };
    }
    drop_if_absent_overlay!(OverlayKind::WindowSizeWarning, window_size);
    drop_if_absent_overlay!(OverlayKind::GameWarning, game_warning);
    drop_if_absent_overlay!(OverlayKind::ClearWarning, clear_warning);
    drop_if_absent_overlay!(OverlayKind::CoverContinue, cover_continue);
    drop_if_absent_overlay!(OverlayKind::ExportSettings, export_settings);
    if !live_overlays.contains(&OverlayKind::CopyMode) {
      self.copy_mode = None;
    }
    drop_if_absent_overlay!(OverlayKind::Screensaver, screensaver_overlay);
    drop_if_absent_overlay!(OverlayKind::ExportLoading, export_loading);
    drop_if_absent_overlay!(OverlayKind::LanguageLoading, language_loading);

    // 3. Lazily instantiate any page currently on the stack.
    for kind in live_pages {
      self.ensure_page(kind, services);
    }

    // 4. Lazily instantiate any overlay currently on the stack.
    for kind in live_overlays {
      self.ensure_overlay(kind, services);
    }
  }

  /// Ensure the dynamic page session for `kind` exists, initializing it with current host state.
  pub(super) fn ensure_page(&mut self, kind: UiNodeKind, services: &mut EngineServices) {
    match kind {
      UiNodeKind::Home => {
        let logo_mode = self.logo_mode;
        let logo_seed = self.logo_seed;
        self.home.get_or_insert_with(|| {
          HomeUi::init(
            &services.hit_area,
            &services.animation,
            &services.random,
            logo_mode,
            logo_seed,
          )
        });
      }
      UiNodeKind::Settings => {
        self
          .settings
          .get_or_insert_with(|| SettingsUi::init(&services.hit_area));
      }
      UiNodeKind::KeyBindings => {
        self
          .key_bindings
          .get_or_insert_with(|| KeyBindingsUi::init(&services.hit_area));
      }
      UiNodeKind::GlobalKeyBindings => {
        if self.global_key_bindings.is_none() {
          let mut ui = GlobalKeyBindingsUi::init(&services.hit_area);
          let profile = synchronize_key_bindings_profile(services, false);
          let entries = host_key_action_entries_from_profile(services, &profile);
          ui.load(entries, profile);
          self.global_key_bindings = Some(ui);
        }
      }
      UiNodeKind::GameKeyBindings => {
        if self.game_key_bindings.is_none() {
          let mut ui = GameKeyBindingsUi::init(
            &services.hit_area,
            &services.text_input,
            &services.scroll_box,
          );
          let profile = synchronize_key_bindings_profile(services, false);
          let games = services.package.games();
          ui.load(games, profile);
          self.game_key_bindings = Some(ui);
        }
      }
      UiNodeKind::DisplaySettings => {
        self.display_settings.get_or_insert_with(|| {
          DisplaySettingsUi::init(
            &services.hit_area,
            services.storage.display_settings_profile().clone(),
          )
        });
      }
      UiNodeKind::ToolbarCustom => {
        if self.toolbar_custom.is_none() {
          let initial = self
            .display_settings
            .as_ref()
            .map(|ui| ui.custom_text().to_string())
            .unwrap_or_else(|| {
              services
                .storage
                .display_settings_profile()
                .top_toolbar_custom_text
                .clone()
            });
          let mut ui = ToolbarCustomUi::init(&services.text_input, initial);
          ui.enter(&mut services.text_input);
          self.toolbar_custom = Some(ui);
        }
      }
      UiNodeKind::ScreensaverList => {
        self.screensaver_list.get_or_insert_with(|| {
          ScreensaverListUi::init(
            &services.hit_area,
            &services.text_input,
            &services.scroll_box,
          )
        });
      }
      UiNodeKind::SecuritySettings => {
        if self.security_settings.is_none() {
          let mut ui = SecuritySettingsUi::init(&services.hit_area);
          let defaults = services
            .storage
            .read_package_state_or_default(&mut services.log)
            .defaults;
          ui.set_defaults(defaults.enabled, defaults.debug);
          self.security_settings = Some(ui);
        }
      }
      UiNodeKind::StorageManagement => {
        self
          .storage_management
          .get_or_insert_with(|| StorageManagementUi::init(&services.hit_area));
      }
      UiNodeKind::StorageManagementClear => {
        self
          .storage_management_clear
          .get_or_insert_with(|| StorageManagementClearUi::init(&services.hit_area));
      }
      UiNodeKind::StorageManagementExport => {
        self
          .storage_management_export
          .get_or_insert_with(|| StorageManagementExportUi::init(&services.hit_area));
      }
      UiNodeKind::StorageManagementView => {
        self.storage_management_view.get_or_insert_with(|| {
          StorageManagementViewUi::init(&services.hit_area, &services.table)
        });
      }
      UiNodeKind::LanguageSelect => {
        if self.language_select.is_none() {
          let registry = services.i18n.language_registry().to_vec();
          if !registry.is_empty() {
            self.language_select = Some(LanguageSelectUi::init(
              registry,
              &services.storage,
              &mut services.log,
              &services.hit_area,
            ));
          }
        }
      }
      UiNodeKind::TerminalCheck => {
        self
          .terminal_check
          .get_or_insert_with(TerminalCheckUi::init);
      }
      UiNodeKind::Mods => {
        self
          .mods
          .get_or_insert_with(|| ModsUi::init(&services.hit_area));
      }
      UiNodeKind::GameList => {
        self.game_list.get_or_insert_with(|| {
          GameListUi::init(
            &services.hit_area,
            &services.text_input,
            &services.scroll_box,
          )
        });
      }
      UiNodeKind::GamePackage => {
        self.game_package.get_or_insert_with(|| {
          GamePackageUi::init(
            &services.hit_area,
            &services.text_input,
            &services.scroll_box,
          )
        });
      }
      UiNodeKind::ScreensaverPackage => {
        self.screensaver_package.get_or_insert_with(|| {
          ScreensaverPackageUi::init(
            &services.hit_area,
            &services.text_input,
            &services.scroll_box,
          )
        });
      }
      UiNodeKind::About => {
        self.about.get_or_insert_with(AboutUi::init);
      }
    }
  }

  /// Ensure the dynamic overlay session for `kind` exists.
  pub(super) fn ensure_overlay(&mut self, kind: OverlayKind, services: &EngineServices) {
    match kind {
      OverlayKind::WindowSizeWarning => {
        self
          .window_size
          .get_or_insert_with(|| WindowSizeWarningUi::init(&services.hit_area));
      }
      OverlayKind::GameWarning => {
        self.game_warning.get_or_insert_with(GameWarningUi::init);
      }
      OverlayKind::ClearWarning => {
        self
          .clear_warning
          .get_or_insert_with(|| ClearWarningUi::init(&services.hit_area));
      }
      OverlayKind::CoverContinue => {
        self
          .cover_continue
          .get_or_insert_with(|| CoverContinueUi::init(&services.hit_area));
      }
      OverlayKind::ExportSettings => {
        self
          .export_settings
          .get_or_insert_with(|| ExportSettingsUi::init(&services.hit_area, &services.text_input));
      }
      OverlayKind::CopyMode => {
        self.copy_mode.get_or_insert_with(CopyModeUi::default);
      }
      OverlayKind::Screensaver => {
        self
          .screensaver_overlay
          .get_or_insert_with(ScreensaverOverlayUi::init);
      }
      OverlayKind::ExportLoading => {
        self
          .export_loading
          .get_or_insert_with(|| ExportLoadingUi::init(&services.progress_bar, &services.time));
      }
      OverlayKind::LanguageLoading => {
        self
          .language_loading
          .get_or_insert_with(|| LanguageLoadingUi::init(&services.progress_bar, &services.time));
      }
    }
  }

  /// Ensure and return mutable access to the `ClearWarning` overlay session.
  pub(super) fn ensure_clear_warning_mut(
    &mut self,
    services: &EngineServices,
  ) -> &mut ClearWarningUi {
    self.ensure_overlay(OverlayKind::ClearWarning, services);
    self.clear_warning.as_mut().unwrap()
  }

  /// Ensure and return mutable access to the `ExportSettings` overlay session.
  pub(super) fn ensure_export_settings_mut(
    &mut self,
    services: &EngineServices,
  ) -> &mut ExportSettingsUi {
    self.ensure_overlay(OverlayKind::ExportSettings, services);
    self.export_settings.as_mut().unwrap()
  }

  /// Ensure and return mutable access to the `CopyMode` overlay session.
  pub(super) fn ensure_copy_mode_mut(&mut self, services: &EngineServices) -> &mut CopyModeUi {
    self.ensure_overlay(OverlayKind::CopyMode, services);
    self.copy_mode.as_mut().unwrap()
  }

  /// Return mutable access to the currently active page's [`UiObjectPool`], if live.
  pub(super) fn active_page_pool_mut(&mut self, world: &RuntimeWorld) -> Option<&mut UiObjectPool> {
    match world.state.current_ui_kind()? {
      UiNodeKind::Home => self.home.as_mut().map(UiObjectPoolOwner::objects_mut),
      UiNodeKind::Settings => self.settings.as_mut().map(UiObjectPoolOwner::objects_mut),
      UiNodeKind::KeyBindings => self
        .key_bindings
        .as_mut()
        .map(UiObjectPoolOwner::objects_mut),
      UiNodeKind::GlobalKeyBindings => self
        .global_key_bindings
        .as_mut()
        .map(UiObjectPoolOwner::objects_mut),
      UiNodeKind::GameKeyBindings => self
        .game_key_bindings
        .as_mut()
        .map(UiObjectPoolOwner::objects_mut),
      UiNodeKind::DisplaySettings => self
        .display_settings
        .as_mut()
        .map(UiObjectPoolOwner::objects_mut),
      UiNodeKind::ToolbarCustom => self
        .toolbar_custom
        .as_mut()
        .map(UiObjectPoolOwner::objects_mut),
      UiNodeKind::ScreensaverList => self
        .screensaver_list
        .as_mut()
        .map(UiObjectPoolOwner::objects_mut),
      UiNodeKind::SecuritySettings => self
        .security_settings
        .as_mut()
        .map(UiObjectPoolOwner::objects_mut),
      UiNodeKind::StorageManagement => self
        .storage_management
        .as_mut()
        .map(UiObjectPoolOwner::objects_mut),
      UiNodeKind::StorageManagementClear => self
        .storage_management_clear
        .as_mut()
        .map(UiObjectPoolOwner::objects_mut),
      UiNodeKind::StorageManagementExport => self
        .storage_management_export
        .as_mut()
        .map(UiObjectPoolOwner::objects_mut),
      UiNodeKind::StorageManagementView => self
        .storage_management_view
        .as_mut()
        .map(UiObjectPoolOwner::objects_mut),
      UiNodeKind::LanguageSelect => self
        .language_select
        .as_mut()
        .map(UiObjectPoolOwner::objects_mut),
      UiNodeKind::TerminalCheck => self
        .terminal_check
        .as_mut()
        .map(UiObjectPoolOwner::objects_mut),
      UiNodeKind::Mods => self.mods.as_mut().map(UiObjectPoolOwner::objects_mut),
      UiNodeKind::GameList => self.game_list.as_mut().map(UiObjectPoolOwner::objects_mut),
      UiNodeKind::GamePackage => self
        .game_package
        .as_mut()
        .map(UiObjectPoolOwner::objects_mut),
      UiNodeKind::ScreensaverPackage => self
        .screensaver_package
        .as_mut()
        .map(UiObjectPoolOwner::objects_mut),
      UiNodeKind::About => self.about.as_mut().map(UiObjectPoolOwner::objects_mut),
    }
  }

  /// Deactivate widget pools belonging to live but currently covered or inactive sessions.
  pub(super) fn deactivate_hidden_pools(
    &mut self,
    world: &RuntimeWorld,
    services: &mut EngineServices,
  ) {
    let active_page = world
      .state
      .current_overlay_kind()
      .is_none()
      .then(|| world.state.current_ui_kind())
      .flatten();
    let active_overlay = world.state.current_overlay_kind();

    macro_rules! deactivate_page {
      ($kind:expr, $field:ident) => {
        if active_page != Some($kind)
          && let Some(ui) = self.$field.as_mut()
        {
          services.text_input.deactivate_pool(ui.objects_mut());
          services.hit_area.deactivate(ui.objects_mut());
        }
      };
    }
    deactivate_page!(UiNodeKind::Home, home);
    deactivate_page!(UiNodeKind::Settings, settings);
    deactivate_page!(UiNodeKind::KeyBindings, key_bindings);
    deactivate_page!(UiNodeKind::GlobalKeyBindings, global_key_bindings);
    deactivate_page!(UiNodeKind::GameKeyBindings, game_key_bindings);
    deactivate_page!(UiNodeKind::DisplaySettings, display_settings);
    deactivate_page!(UiNodeKind::ToolbarCustom, toolbar_custom);
    deactivate_page!(UiNodeKind::ScreensaverList, screensaver_list);
    deactivate_page!(UiNodeKind::SecuritySettings, security_settings);
    deactivate_page!(UiNodeKind::StorageManagement, storage_management);
    deactivate_page!(UiNodeKind::StorageManagementClear, storage_management_clear);
    deactivate_page!(
      UiNodeKind::StorageManagementExport,
      storage_management_export
    );
    deactivate_page!(UiNodeKind::StorageManagementView, storage_management_view);
    deactivate_page!(UiNodeKind::LanguageSelect, language_select);
    deactivate_page!(UiNodeKind::TerminalCheck, terminal_check);
    deactivate_page!(UiNodeKind::Mods, mods);
    deactivate_page!(UiNodeKind::GameList, game_list);
    deactivate_page!(UiNodeKind::GamePackage, game_package);
    deactivate_page!(UiNodeKind::ScreensaverPackage, screensaver_package);
    deactivate_page!(UiNodeKind::About, about);

    macro_rules! deactivate_overlay {
      ($kind:expr, $field:ident) => {
        if active_overlay != Some($kind)
          && let Some(ui) = self.$field.as_mut()
        {
          services.text_input.deactivate_pool(ui.objects_mut());
          services.hit_area.deactivate(ui.objects_mut());
        }
      };
    }
    deactivate_overlay!(OverlayKind::WindowSizeWarning, window_size);
    deactivate_overlay!(OverlayKind::GameWarning, game_warning);
    deactivate_overlay!(OverlayKind::ClearWarning, clear_warning);
    deactivate_overlay!(OverlayKind::CoverContinue, cover_continue);
    deactivate_overlay!(OverlayKind::ExportSettings, export_settings);
    deactivate_overlay!(OverlayKind::Screensaver, screensaver_overlay);
    deactivate_overlay!(OverlayKind::ExportLoading, export_loading);
    deactivate_overlay!(OverlayKind::LanguageLoading, language_loading);
  }

  /// Reset cached display settings profile view after a storage profile clear.
  pub(super) fn reload_display_settings(&mut self, services: &mut EngineServices) {
    if let Some(mut ui) = self.display_settings.take() {
      clear_exiting_pool(ui.objects_mut(), services);
      self.display_settings = Some(DisplaySettingsUi::init(
        &services.hit_area,
        services.storage.display_settings_profile().clone(),
      ));
    }
  }

  /// Return the number of currently allocated dynamic page and overlay sessions.
  #[cfg(test)]
  pub(super) fn live_session_counts(&self) -> (usize, usize) {
    let pages = usize::from(self.home.is_some())
      + usize::from(self.settings.is_some())
      + usize::from(self.key_bindings.is_some())
      + usize::from(self.global_key_bindings.is_some())
      + usize::from(self.game_key_bindings.is_some())
      + usize::from(self.display_settings.is_some())
      + usize::from(self.toolbar_custom.is_some())
      + usize::from(self.screensaver_list.is_some())
      + usize::from(self.security_settings.is_some())
      + usize::from(self.storage_management.is_some())
      + usize::from(self.storage_management_clear.is_some())
      + usize::from(self.storage_management_export.is_some())
      + usize::from(self.storage_management_view.is_some())
      + usize::from(self.language_select.is_some())
      + usize::from(self.terminal_check.is_some())
      + usize::from(self.mods.is_some())
      + usize::from(self.game_list.is_some())
      + usize::from(self.game_package.is_some())
      + usize::from(self.screensaver_package.is_some())
      + usize::from(self.about.is_some());
    let overlays = usize::from(self.window_size.is_some())
      + usize::from(self.game_warning.is_some())
      + usize::from(self.clear_warning.is_some())
      + usize::from(self.cover_continue.is_some())
      + usize::from(self.export_settings.is_some())
      + usize::from(self.copy_mode.is_some())
      + usize::from(self.screensaver_overlay.is_some())
      + usize::from(self.export_loading.is_some())
      + usize::from(self.language_loading.is_some());
    (pages, overlays)
  }
}

/// Collect the page kinds currently retained on either the active host tree or a game's return tree.
fn retained_ui_kinds(world: &RuntimeWorld) -> HashSet<UiNodeKind> {
  let Some(runtime) = world.state.runtime() else {
    return HashSet::new();
  };
  let host = match runtime.main_host() {
    MainHostState::Host(host) => host,
    MainHostState::Game(game) => game.return_host.as_ref(),
  };
  host.ui_tree().path().iter().map(|node| node.kind).collect()
}

/// Collect the overlay kinds currently present in the runtime overlay stack.
fn active_overlay_kinds(world: &RuntimeWorld) -> HashSet<OverlayKind> {
  let Some(runtime) = world.state.runtime() else {
    return HashSet::new();
  };
  runtime
    .overlays()
    .stack
    .iter()
    .map(|overlay| overlay.kind)
    .collect()
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::time::{SystemTime, UNIX_EPOCH};

  fn test_root(label: &str) -> std::path::PathBuf {
    let nonce = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos();
    std::env::temp_dir().join(format!("tg-session-host-{label}-{nonce}"))
  }

  #[test]
  fn dynamic_page_and_overlay_sessions_track_state_stacks_strictly() {
    let root = test_root("lifecycle");
    std::fs::create_dir_all(root.join("data/profiles")).unwrap();
    let mut services = EngineServices::for_test(root.clone());
    services.i18n.load_embedded_fallback();
    let mut world = RuntimeWorld::new();
    world.state.enter_runtime();

    let random = services.random.create(
      &mut services.runtime_objects.random_generators,
      RandomSeed::U64(1),
    );
    let mut host = HostSessionHost::new(DisplayLogoMode::Neon, 1, random);
    assert_eq!(host.live_session_counts(), (0, 0));

    // Only Home is on UiTreeState initially -> exactly 1 dynamic page session exists.
    host.sync_sessions(&world, &mut services);
    assert_eq!(host.live_session_counts(), (1, 0));
    assert!(host.home.is_some());
    assert!(host.settings.is_none());

    // Entering Settings -> DisplaySettings -> ToolbarCustom allocates each lazily and focuses input.
    world.state.enter_ui_node(UiNodeState::settings());
    world.state.enter_ui_node(UiNodeState::display_settings());
    world.state.enter_ui_node(UiNodeState::toolbar_custom());
    host.sync_sessions(&world, &mut services);
    assert_eq!(host.live_session_counts(), (4, 0));
    assert!(services.text_input.is_active());

    // Popping ToolbarCustom automatically blurs its input and destroys the session.
    world.state.pop_ui_node();
    host.sync_sessions(&world, &mut services);
    assert_eq!(host.live_session_counts(), (3, 0));
    assert!(host.toolbar_custom.is_none());
    assert!(!services.text_input.is_active());

    // Pushing and removing an overlay creates and destroys its session automatically.
    world.state.push_clear_warning_overlay();
    host.sync_sessions(&world, &mut services);
    assert_eq!(host.live_session_counts(), (3, 1));
    assert!(host.clear_warning.is_some());

    world.state.remove_overlay_kind(OverlayKind::ClearWarning);
    host.sync_sessions(&world, &mut services);
    assert_eq!(host.live_session_counts(), (3, 0));
    assert!(host.clear_warning.is_none());

    // Returning to Home tears down DisplaySettings and Settings completely.
    world.state.pop_ui_node();
    world.state.pop_ui_node();
    host.sync_sessions(&world, &mut services);
    assert_eq!(host.live_session_counts(), (1, 0));
    assert!(host.settings.is_none());
    assert!(host.display_settings.is_none());

    drop(services);
    std::fs::remove_dir_all(root).unwrap();
  }
}
