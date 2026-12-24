//! Host and page shortcut registration with stable declaration order.

use super::*;
use crate::host_engine::services::{ActionMapEntry, ActionScope, translate_action_bindings};
use std::collections::BTreeMap;

/// The host key copy mode used by this module.
pub(super) const HOST_KEY_COPY_MODE: &str = "host_key.copy_mode";
/// The host key screensaver used by this module.
pub(super) const HOST_KEY_SCREENSAVER: &str = "host_key.screensaver";
/// The host key force stop used by this module.
pub(super) const HOST_KEY_FORCE_STOP: &str = "host_key.force_stop";
/// The host key top toolbar used by this module.
pub(super) const HOST_KEY_TOP_TOOLBAR: &str = "host_key.top_toolbar";
/// The host key top toolbar switch used by this module.
pub(super) const HOST_KEY_TOP_TOOLBAR_SWITCH: &str = "host_key.top_toolbar.switch";

/// The host key order used by this module.
pub(super) const HOST_KEY_ORDER: &[&str] = &[
  HOST_KEY_COPY_MODE,
  HOST_KEY_SCREENSAVER,
  HOST_KEY_FORCE_STOP,
  HOST_KEY_TOP_TOOLBAR,
  HOST_KEY_TOP_TOOLBAR_SWITCH,
];

fn host_key_defaults() -> ActionKeyMap {
  [
    (HOST_KEY_COPY_MODE, vec![vec!["f1".to_string()]]),
    (HOST_KEY_SCREENSAVER, vec![vec!["f3".to_string()]]),
    (HOST_KEY_FORCE_STOP, vec![vec!["f4".to_string()]]),
    (HOST_KEY_TOP_TOOLBAR, vec![vec!["f5".to_string()]]),
    (
      HOST_KEY_TOP_TOOLBAR_SWITCH,
      vec![vec!["f5".to_string(), "q".to_string()]],
    ),
  ]
  .into_iter()
  .map(|(action, keys)| (action.to_string(), keys))
  .collect()
}

/// Reconcile persisted host and game shortcuts with current action declarations, saving changes
/// when needed.
pub(super) fn synchronize_key_bindings_profile(
  services: &mut EngineServices,
  persist: bool,
) -> KeyBindingsProfile {
  let packages = services.package.games();
  let games = packages
    .iter()
    .filter_map(|package| {
      let game = package.game.as_ref()?;
      let actions = game
        .actions
        .iter()
        .map(|(action, config)| (action.clone(), config.keys.clone()))
        .collect::<BTreeMap<_, _>>();
      Some((package.id.storage_key(), actions))
    })
    .collect();
  let mut profile = services
    .storage
    .read_key_bindings_profile(&mut services.log);
  let mut changed = profile.synchronize(host_key_defaults(), games);
  for package in &packages {
    let Some(game) = &package.game else {
      continue;
    };
    let user = profile
      .user
      .games
      .entry(package.id.storage_key())
      .or_default();
    for (action, config) in &game.actions {
      if config.lock && user.get(action) != Some(&config.keys) {
        user.insert(action.clone(), config.keys.clone());
        changed = true;
      }
    }
  }
  if persist
    && changed
    && services
      .storage
      .write_key_bindings_profile(&profile, &mut services.log)
      .is_err()
  {
    super::storage_notice(services, "save_failed");
  }
  services
    .package
    .set_user_game_key_actions(profile.user.games.clone());
  profile
}

/// Build translated host actions from the user-selected shortcut profile.
pub(super) fn host_key_action_entries_from_profile(
  services: &EngineServices,
  profile: &KeyBindingsProfile,
) -> Vec<ActionMapEntry> {
  HOST_KEY_ORDER
    .iter()
    .map(|action| ActionMapEntry {
      action: (*action).to_string(),
      description: services.i18n.get_runtime_text("host_key", action),
      keys: profile
        .user
        .global
        .get(*action)
        .cloned()
        .unwrap_or_default(),
      priority: 0,
    })
    .collect()
}

/// Install host shortcuts in registration order and return the reconciled profile.
pub(super) fn load_host_key_action_map(services: &mut EngineServices) -> KeyBindingsProfile {
  let profile = synchronize_key_bindings_profile(services, true);
  let entries = host_key_action_entries_from_profile(services, &profile);
  match translate_action_bindings(&entries) {
    Ok(bindings) => services.actions.set_bindings(ActionScope::System, bindings),
    Err(error) => {
      services.log.error_operation_failed(
        LogSource::Input,
        "translate_action_bindings",
        "host",
        format!("{error:?}"),
      );
      services.actions.clear_scope(ActionScope::System);
    }
  }
  profile
}

/// Expose user and default shortcut labels as rich-text substitutions.
pub(super) fn host_key_rich_text_params(
  profile: &KeyBindingsProfile,
) -> crate::host_engine::services::RichTextParams {
  let user = profile.user.global.clone().into_iter().collect();
  let defaults = profile.default.global.clone().into_iter().collect();
  crate::host_engine::services::RichTextParams::from_key_action_maps(&user, &defaults)
}

/// Install shortcuts for the active program page.
pub(super) fn load_current_action_map(services: &mut EngineServices, world: &RuntimeWorld) {
  match world.state.current_ui_kind() {
    Some(UiNodeKind::Home) => load_home_action_map(services),
    Some(UiNodeKind::Settings) => load_settings_action_map(services),
    Some(UiNodeKind::KeyBindings) => {
      load_page_action_map(services, &KeyBindingsUi::action_map(), "KeyBindingsUi")
    }
    Some(UiNodeKind::GlobalKeyBindings) => load_page_action_map(
      services,
      &GlobalKeyBindingsUi::action_map(),
      "GlobalKeyBindingsUi",
    ),
    Some(UiNodeKind::GameKeyBindings) => load_page_action_map(
      services,
      &GameKeyBindingsUi::action_map(),
      "GameKeyBindingsUi",
    ),
    Some(UiNodeKind::DisplaySettings) => load_display_settings_action_map(services),
    Some(UiNodeKind::ToolbarCustom) => {}
    Some(UiNodeKind::ScreensaverList) => load_screensaver_list_action_map(services),
    Some(UiNodeKind::SecuritySettings) => load_security_settings_action_map(services),
    Some(UiNodeKind::StorageManagement) => load_storage_management_action_map(services),
    Some(UiNodeKind::StorageManagementClear) => load_storage_management_clear_action_map(services),
    Some(UiNodeKind::StorageManagementExport) => {
      load_storage_management_export_action_map(services)
    }
    Some(UiNodeKind::StorageManagementView) => load_storage_management_view_action_map(services),
    Some(UiNodeKind::LanguageSelect) => load_language_select_action_map(services),
    Some(UiNodeKind::Mods) => load_mods_action_map(services),
    Some(UiNodeKind::GameList) => load_game_list_action_map(services),
    Some(UiNodeKind::GamePackage) => load_game_package_action_map(services),
    Some(UiNodeKind::ScreensaverPackage) => load_screensaver_package_action_map(services),
    Some(UiNodeKind::TerminalCheck) => load_terminal_check_action_map(services),
    Some(UiNodeKind::About) => load_about_action_map(services),
    _ => {}
  }
}

pub(super) fn game_keyboard_provenance(
  services: &mut EngineServices,
  package: &crate::host_engine::services::PackageInfo,
  effective: &std::collections::HashMap<String, Vec<Vec<String>>>,
) -> tg_service_lua::LuaKeyboardProvenance {
  let Some(game) = &package.game else {
    return Default::default();
  };
  let overrides = services
    .storage
    .read_key_binding_overrides(&mut services.log);
  let stored = overrides.actions(&package.id.storage_key());
  let mut provenance = tg_service_lua::LuaKeyboardProvenance::default();
  for (id, action) in &game.actions {
    if action.lock {
      provenance.locked.insert(id.clone());
    } else if let Some(keys) = stored.and_then(|actions| actions.get(id))
      && effective.get(id) == Some(keys)
    {
      provenance.player.insert(id.clone(), keys.clone());
    }
  }
  provenance
}

/// Install a validated game action snapshot and publish its bindings to the Lua session.
pub(super) fn load_game_action_map(services: &mut EngineServices, world: &RuntimeWorld) -> bool {
  let Some(game_service) = world.lua_sessions.game() else {
    return false;
  };
  let Some(package_id) = game_service.package().cloned() else {
    return false;
  };
  let Some(entry) = services.package.entry_by_id(&package_id) else {
    return false;
  };
  let Some(package) = services.package.find_by_id(&package_id) else {
    return false;
  };
  let Some(game) = &package.game else {
    return false;
  };
  let entries = game
    .action_order
    .iter()
    .filter_map(|action| {
      Some(ActionMapEntry {
        description: action.clone(),
        action: action.clone(),
        keys: entry.key_actions.get(action)?.clone(),
        priority: game.actions.get(action)?.priority,
      })
    })
    .collect::<Vec<_>>();
  match translate_action_bindings(&entries) {
    Ok(action_bindings) => {
      let provenance = game_keyboard_provenance(services, &package, &entry.key_actions);
      services
        .actions
        .set_bindings(ActionScope::Page, action_bindings);
      game_service.replace_keyboard_bindings(
        entry.key_actions,
        entry.key_default_actions,
        provenance,
      );
      true
    }
    Err(error) => {
      services.log.error_package(
        &package_id,
        LogSource::Input,
        format!("Failed to translate active game action map: {error:?}"),
      );
      false
    }
  }
}

/// Install shortcuts owned by the window size view.
pub(super) fn load_window_size_action_map(services: &mut EngineServices) {
  load_overlay_action_map(services, &WindowSizeWarningUi::action_map(), "window_size");
}

/// Install shortcuts owned by the game warning view.
pub(super) fn load_game_warning_action_map(services: &mut EngineServices) {
  load_overlay_action_map(services, &GameWarningUi::action_map(), "game_warning");
}

/// Install shortcuts owned by the cover continue view.
pub(super) fn load_cover_continue_action_map(services: &mut EngineServices) {
  load_overlay_action_map(services, &CoverContinueUi::action_map(), "CoverContinueUi");
}

/// Install shortcuts owned by the copy mode view.
pub(super) fn load_copy_mode_action_map(services: &mut EngineServices) {
  load_overlay_action_map(services, &CopyModeUi::action_map(), "CopyModeUi");
}

fn load_home_action_map(services: &mut EngineServices) {
  load_page_action_map(services, &HomeUi::action_map(), "HomeUi");
}

fn load_settings_action_map(services: &mut EngineServices) {
  load_page_action_map(services, &SettingsUi::action_map(), "SettingsUi");
}

fn load_display_settings_action_map(services: &mut EngineServices) {
  load_page_action_map(
    services,
    &DisplaySettingsUi::action_map(),
    "DisplaySettingsUi",
  );
}

fn load_screensaver_list_action_map(services: &mut EngineServices) {
  load_page_action_map(
    services,
    &ScreensaverListUi::action_map(),
    "ScreensaverListUi",
  );
}

fn load_security_settings_action_map(services: &mut EngineServices) {
  load_page_action_map(
    services,
    &SecuritySettingsUi::action_map(),
    "SecuritySettingsUi",
  );
}

fn load_storage_management_action_map(services: &mut EngineServices) {
  load_page_action_map(
    services,
    &StorageManagementUi::action_map(),
    "StorageManagementUi",
  );
}

fn load_storage_management_clear_action_map(services: &mut EngineServices) {
  load_page_action_map(
    services,
    &StorageManagementClearUi::action_map(),
    "StorageManagementClearUi",
  );
}

fn load_storage_management_export_action_map(services: &mut EngineServices) {
  load_page_action_map(
    services,
    &StorageManagementExportUi::action_map(),
    "StorageManagementExportUi",
  );
}

fn load_storage_management_view_action_map(services: &mut EngineServices) {
  load_page_action_map(
    services,
    &StorageManagementViewUi::action_map(),
    "StorageManagementViewUi",
  );
}

/// Install shortcuts owned by the export settings view.
pub(super) fn load_export_settings_action_map(services: &mut EngineServices) {
  load_overlay_action_map(
    services,
    &ExportSettingsUi::action_map(),
    "ExportSettingsUi",
  );
}

/// Install the immediate-exit shortcut for the exceptional shutdown page.
pub(super) fn load_exit_warning_action_map(services: &mut EngineServices) {
  load_page_action_map(services, &ExitWarningUi::action_map(), "ExitWarningUi");
}

fn load_language_select_action_map(services: &mut EngineServices) {
  load_page_action_map(
    services,
    &LanguageSelectUi::action_map(),
    "LanguageSelectUi",
  );
}

fn load_mods_action_map(services: &mut EngineServices) {
  load_page_action_map(services, &ModsUi::action_map(), "ModsUi");
}

/// Install shortcuts owned by the game list view.
pub(super) fn load_game_list_action_map(services: &mut EngineServices) {
  load_page_action_map(services, &GameListUi::action_map(), "GameListUi");
}

fn load_game_package_action_map(services: &mut EngineServices) {
  load_page_action_map(services, &GamePackageUi::action_map(), "GamePackageUi");
}

fn load_screensaver_package_action_map(services: &mut EngineServices) {
  load_page_action_map(
    services,
    &ScreensaverPackageUi::action_map(),
    "ScreensaverPackageUi",
  );
}

fn load_terminal_check_action_map(services: &mut EngineServices) {
  load_page_action_map(services, &TerminalCheckUi::action_map(), "TerminalCheckUi");
}

fn load_about_action_map(services: &mut EngineServices) {
  load_page_action_map(services, &AboutUi::action_map(), "AboutUi");
}

fn load_page_action_map(services: &mut EngineServices, action_map: &[ActionMapEntry], name: &str) {
  load_scoped_action_map(services, ActionScope::Page, action_map, name);
}

fn load_overlay_action_map(
  services: &mut EngineServices,
  action_map: &[ActionMapEntry],
  name: &str,
) {
  load_scoped_action_map(services, ActionScope::Overlay, action_map, name);
}

fn load_scoped_action_map(
  services: &mut EngineServices,
  scope: ActionScope,
  action_map: &[ActionMapEntry],
  name: &str,
) {
  match translate_action_bindings(action_map) {
    Ok(action_bindings) => services.actions.set_bindings(scope, action_bindings),
    Err(error) => {
      services.log.error_operation_failed(
        LogSource::Input,
        "translate_action_bindings",
        name,
        format!("{error:?}"),
      );
      services.actions.clear_scope(scope);
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::host_engine::services::{RichTextService, TextMode};

  #[test]
  fn host_rich_text_uses_user_and_default_global_maps_independently() {
    let mut profile = KeyBindingsProfile::default();
    profile
      .default
      .global
      .insert(HOST_KEY_COPY_MODE.to_string(), vec![vec!["f1".to_string()]]);
    profile.user.global.insert(
      HOST_KEY_COPY_MODE.to_string(),
      vec![vec!["1".to_string()], vec!["2".to_string()]],
    );

    let params = host_key_rich_text_params(&profile);
    let visible = RichTextService::new().visible_text(
      "f%{key:host_key.copy_mode}|{key_default:host_key.copy_mode}",
      TextMode::Auto,
      Some(&params),
    );

    assert_eq!(visible, "[1]/[2]|[F1]");
  }
}
