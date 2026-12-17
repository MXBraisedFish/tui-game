//! Optional sidecar provenance for explicit game key-binding edits.
//!
//! `key_bindings.json` remains the authoritative profile and keeps its existing wire format.
//! The sidecar only records which game actions the user explicitly edited, so a value can be
//! proven to be an override even when it equals the default or is an explicit unbind.

use std::{collections::BTreeMap, fs, io, path::Path};

use serde::{Deserialize, Serialize};
use tg_core_atomic_fs::atomic_write;
use tg_service_log::{LogService, LogSource};

use super::profile::{
  ActionKeyMap, KeyBindingsProfile, changed_profile_fields, log_profile_change,
  log_profile_read_error, read_checked, read_profile,
};
use super::service::StorageService;

const KEY_BINDING_OVERRIDES_VERSION: u32 = 1;

/// Explicit key-binding edits preserved as sidecar provenance for game packages.
///
/// # Fields
///
/// * `games` - Explicit action key maps indexed by game storage key and action ID.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct KeyBindingOverrides {
  /// Explicit action key maps indexed by game storage key and action ID.
  pub games: BTreeMap<String, ActionKeyMap>,
}

impl KeyBindingOverrides {
  /// Return all explicit game action key maps.
  pub fn games(&self) -> &BTreeMap<String, ActionKeyMap> {
    &self.games
  }

  /// Return the explicit actions recorded for one game package.
  pub fn actions(&self, game_key: &str) -> Option<&ActionKeyMap> {
    self.games.get(game_key)
  }

  /// Return one explicitly edited action key map when it is recorded.
  pub fn get(&self, game_key: &str, action_id: &str) -> Option<&[Vec<String>]> {
    self.games.get(game_key)?.get(action_id).map(Vec::as_slice)
  }

  /// Return whether one game action is explicitly recorded.
  pub fn contains(&self, game_key: &str, action_id: &str) -> bool {
    self.get(game_key, action_id).is_some()
  }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct KeyBindingOverridesFile {
  version: u32,
  overrides: KeyBindingOverrides,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pending: Option<KeyBindingOverridesPending>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct KeyBindingOverridesPending {
  before: KeyBindingsProfile,
  after: KeyBindingsProfile,
  overrides: KeyBindingOverrides,
}

fn empty_overrides_file() -> KeyBindingOverridesFile {
  KeyBindingOverridesFile {
    version: KEY_BINDING_OVERRIDES_VERSION,
    overrides: KeyBindingOverrides::default(),
    pending: None,
  }
}

fn normalize_overrides(
  overrides: &KeyBindingOverrides,
  profile: &KeyBindingsProfile,
) -> KeyBindingOverrides {
  let mut games = BTreeMap::new();
  for (game_key, actions) in &overrides.games {
    let Some(main_actions) = profile.user.games.get(game_key) else {
      continue;
    };
    let mut kept = ActionKeyMap::new();
    for (action, keys) in actions {
      if main_actions.get(action) == Some(keys) {
        kept.insert(action.clone(), keys.clone());
      }
    }
    if !kept.is_empty() {
      games.insert(game_key.clone(), kept);
    }
  }
  KeyBindingOverrides { games }
}

fn resolve_committed_overrides(
  file: &mut KeyBindingOverridesFile,
  main: &KeyBindingsProfile,
) -> KeyBindingOverrides {
  let base = match file.pending.take() {
    Some(pending)
      if pending.after == *main
        || pending.before.user.games != pending.after.user.games
          && pending.after.user.games == main.user.games =>
    {
      pending.overrides
    }
    Some(_) => file.overrides.clone(),
    None => file.overrides.clone(),
  };
  let resolved = normalize_overrides(&base, main);
  file.overrides = resolved.clone();
  resolved
}

fn parse_overrides_file(content: &str) -> io::Result<KeyBindingOverridesFile> {
  let file: KeyBindingOverridesFile = serde_json::from_str(content)
    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
  if file.version != KEY_BINDING_OVERRIDES_VERSION {
    return Err(io::Error::new(
      io::ErrorKind::InvalidData,
      format!("unsupported key binding overrides version {}", file.version),
    ));
  }
  Ok(file)
}

fn read_overrides_file(path: &Path) -> io::Result<Option<KeyBindingOverridesFile>> {
  match read_profile(path) {
    Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
    Err(error) => Err(error),
    Ok(content) => parse_overrides_file(&content).map(Some),
  }
}

impl StorageService {
  fn write_overrides_file(&self, path: &Path, file: &KeyBindingOverridesFile) -> io::Result<()> {
    if path.try_exists()? {
      let metadata = fs::symlink_metadata(path)?;
      if metadata.is_dir() || metadata.permissions().readonly() {
        return Err(io::Error::new(
          io::ErrorKind::PermissionDenied,
          "key binding overrides file is not writable",
        ));
      }
    }
    if let Some(parent) = path.parent() {
      fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(file).map_err(io::Error::other)?;
    if json.len() > 16 * 1024 * 1024 {
      return Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "key binding overrides exceed the profile size limit",
      ));
    }
    atomic_write(path, json.as_bytes(), true)
  }

  /// Resolve explicit game key-binding markers from the optional sidecar.
  ///
  /// The main profile is authoritative. Missing, corrupt or mismatched sidecar entries only
  /// discard provenance evidence and never invalidate the key bindings profile.
  pub fn read_key_binding_overrides(&self, log: &mut LogService) -> KeyBindingOverrides {
    let main_path = self.profile_key_bindings_path();
    let main = match read_profile(&main_path).and_then(|content| {
      serde_json::from_str::<KeyBindingsProfile>(&content).map_err(io::Error::other)
    }) {
      Ok(profile) => profile,
      Err(error) => {
        log_profile_read_error(log, "key_bindings", &main_path, &error);
        return KeyBindingOverrides::default();
      }
    };
    let path = self.key_binding_overrides_path();
    let mut file = match read_overrides_file(&path) {
      Ok(Some(file)) => file,
      Ok(None) => return KeyBindingOverrides::default(),
      Err(error) => {
        log.warn_operation_failed(
          LogSource::Storage,
          "read_profile",
          "key_binding_overrides",
          error.to_string(),
        );
        return KeyBindingOverrides::default();
      }
    };
    let previous = file.clone();
    let resolved = resolve_committed_overrides(&mut file, &main);
    let cleaned = KeyBindingOverridesFile {
      version: KEY_BINDING_OVERRIDES_VERSION,
      overrides: resolved.clone(),
      pending: None,
    };
    if cleaned != previous
      && let Err(error) = self.write_overrides_file(&path, &cleaned)
    {
      log.warn_operation_failed(
        LogSource::Storage,
        "write_profile",
        "key_binding_overrides",
        error.to_string(),
      );
    }
    resolved
  }

  /// Persist a key bindings profile together with explicit game override markers.
  ///
  /// The main profile keeps its existing format and remains authoritative. When the main value
  /// changes, the sidecar first records before and after profile snapshots with the pending
  /// markers, the atomic main-profile replacement commits the visible version, and the sidecar is
  /// finalized. An unchanged main profile performs a sidecar-only update. If staging or main
  /// replacement fails, the previous main profile and its usable markers stay visible.
  ///
  /// # Errors
  ///
  /// Return an error when the existing profile cannot be read or validated, when the sidecar
  /// staging write fails, or when the atomic main profile replacement fails.
  pub fn write_key_bindings_profile_with_overrides(
    &self,
    profile: &KeyBindingsProfile,
    overrides: &KeyBindingOverrides,
    log: &mut LogService,
  ) -> io::Result<()> {
    let main_path = self.profile_key_bindings_path();
    let current = read_checked::<KeyBindingsProfile>(&main_path)?;
    let main_exists = main_path.try_exists()?;
    let json = serde_json::to_string_pretty(profile).map_err(io::Error::other)?;
    let changed = changed_profile_fields(&main_path, &json);
    let main_changed = !main_exists || current != *profile;
    let new_overrides = normalize_overrides(overrides, profile);
    let overrides_path = self.key_binding_overrides_path();
    let mut file = match read_overrides_file(&overrides_path) {
      Ok(Some(file)) => file,
      Ok(None) => empty_overrides_file(),
      Err(error) => {
        log.warn_operation_failed(
          LogSource::Storage,
          "read_profile",
          "key_binding_overrides",
          error.to_string(),
        );
        empty_overrides_file()
      }
    };
    let committed = resolve_committed_overrides(&mut file, &current);
    if !main_changed {
      let finalized = KeyBindingOverridesFile {
        version: KEY_BINDING_OVERRIDES_VERSION,
        overrides: new_overrides,
        pending: None,
      };
      if let Err(error) = self.write_overrides_file(&overrides_path, &finalized) {
        log.error_operation_failed(
          LogSource::Storage,
          "write_profile",
          "key_binding_overrides",
          error.to_string(),
        );
        return Err(error);
      }
      log_profile_change(log, "key_bindings", changed);
      return Ok(());
    }
    let staged = KeyBindingOverridesFile {
      version: KEY_BINDING_OVERRIDES_VERSION,
      overrides: committed.clone(),
      pending: Some(KeyBindingOverridesPending {
        before: current,
        after: profile.clone(),
        overrides: new_overrides.clone(),
      }),
    };
    if let Err(error) = self.write_overrides_file(&overrides_path, &staged) {
      log.error_operation_failed(
        LogSource::Storage,
        "write_profile",
        "key_binding_overrides",
        error.to_string(),
      );
      return Err(error);
    }
    if let Err(error) = atomic_write(&main_path, json.as_bytes(), true) {
      log.error_operation_failed(
        LogSource::Storage,
        "write_profile",
        "key_bindings",
        error.to_string(),
      );
      let rollback = KeyBindingOverridesFile {
        version: KEY_BINDING_OVERRIDES_VERSION,
        overrides: committed,
        pending: None,
      };
      if let Err(rollback_error) = self.write_overrides_file(&overrides_path, &rollback) {
        log.warn_operation_failed(
          LogSource::Storage,
          "write_profile",
          "key_binding_overrides",
          rollback_error.to_string(),
        );
      }
      return Err(error);
    }
    let finalized = KeyBindingOverridesFile {
      version: KEY_BINDING_OVERRIDES_VERSION,
      overrides: new_overrides,
      pending: None,
    };
    if let Err(error) = self.write_overrides_file(&overrides_path, &finalized) {
      // The main replacement already committed the visible version, and the staged pending
      // snapshot still carries the new markers for recovery on the next read.
      log.warn_operation_failed(
        LogSource::Storage,
        "write_profile",
        "key_binding_overrides",
        error.to_string(),
      );
    }
    log_profile_change(log, "key_bindings", changed);
    Ok(())
  }
}

#[cfg(test)]
mod tests {
  use std::path::PathBuf;
  use std::time::{SystemTime, UNIX_EPOCH};

  use serde_json::Value;

  use super::*;

  fn temp_root(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap_or_default()
      .as_nanos();
    let root = std::env::temp_dir().join(format!(
      "tg_key_binding_overrides_{name}_{}_{nanos}",
      std::process::id()
    ));
    fs::create_dir_all(root.join("data/profiles")).unwrap();
    root
  }

  fn keys(values: &[&str]) -> Vec<Vec<String>> {
    vec![
      values
        .iter()
        .map(|value| value.to_string())
        .collect::<Vec<_>>(),
    ]
  }

  fn profile_with_game(
    game: &str,
    action: &str,
    default_keys: Vec<Vec<String>>,
    user_keys: Vec<Vec<String>>,
  ) -> KeyBindingsProfile {
    let mut profile = KeyBindingsProfile::default();
    profile.default.games.insert(
      game.to_string(),
      ActionKeyMap::from([(action.to_string(), default_keys)]),
    );
    profile.user.games.insert(
      game.to_string(),
      ActionKeyMap::from([(action.to_string(), user_keys)]),
    );
    profile
  }

  fn overrides_for(entries: &[(&str, &str, Vec<Vec<String>>)]) -> KeyBindingOverrides {
    let mut games: BTreeMap<String, ActionKeyMap> = BTreeMap::new();
    for (game, action, value) in entries {
      games
        .entry((*game).to_string())
        .or_default()
        .insert((*action).to_string(), value.clone());
    }
    KeyBindingOverrides { games }
  }

  #[test]
  fn old_profile_stays_readable_and_explicit_markers_round_trip() {
    let root = temp_root("round_trip");
    let mut log = LogService::new();
    let storage = StorageService::from_root_for_test(root.clone());
    let game = "mod/game/game_one";
    let mut profile = profile_with_game(game, "jump", keys(&["space"]), keys(&["space"]));
    profile
      .user
      .global
      .insert("host_key.screenshot".into(), keys(&["f9"]));
    profile
      .user
      .games
      .get_mut(game)
      .unwrap()
      .insert("unbind".into(), Vec::new());
    profile
      .default
      .games
      .get_mut(game)
      .unwrap()
      .insert("unbind".into(), keys(&["u"]));
    storage
      .write_key_bindings_profile(&profile, &mut log)
      .unwrap();
    assert_eq!(storage.read_key_bindings_profile(&mut log), profile);
    assert!(!storage.key_binding_overrides_path().exists());
    assert!(
      storage
        .read_key_binding_overrides(&mut log)
        .games
        .is_empty()
    );

    let overrides = overrides_for(&[
      (game, "jump", keys(&["space"])),
      (game, "unbind", Vec::new()),
    ]);
    storage
      .write_key_bindings_profile_with_overrides(&profile, &overrides, &mut log)
      .unwrap();
    assert_eq!(storage.read_key_bindings_profile(&mut log), profile);
    assert_eq!(storage.read_key_binding_overrides(&mut log), overrides);
    let json: Value =
      serde_json::from_str(&fs::read_to_string(storage.profile_key_bindings_path()).unwrap())
        .unwrap();
    assert_eq!(
      json
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect::<Vec<_>>(),
      vec!["default", "user"]
    );
    drop(storage);
    let reopened = StorageService::from_root_for_test(root.clone());
    assert_eq!(reopened.read_key_binding_overrides(&mut log), overrides);
    assert_eq!(reopened.read_key_bindings_profile(&mut log), profile);
    fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn restoring_default_and_removing_actions_clean_markers() {
    let root = temp_root("cleanup");
    let mut log = LogService::new();
    let storage = StorageService::from_root_for_test(root.clone());
    let game = "mod/game/game_one";
    let mut profile = profile_with_game(game, "jump", keys(&["space"]), keys(&["j"]));
    profile
      .default
      .games
      .get_mut(game)
      .unwrap()
      .insert("removed".into(), keys(&["r"]));
    profile
      .user
      .games
      .get_mut(game)
      .unwrap()
      .insert("removed".into(), keys(&["x"]));
    let overrides = overrides_for(&[
      (game, "jump", keys(&["j"])),
      (game, "removed", keys(&["x"])),
    ]);
    storage
      .write_key_bindings_profile_with_overrides(&profile, &overrides, &mut log)
      .unwrap();
    assert_eq!(storage.read_key_binding_overrides(&mut log), overrides);

    profile
      .user
      .games
      .get_mut(game)
      .unwrap()
      .insert("jump".into(), keys(&["space"]));
    let restored = overrides_for(&[(game, "removed", keys(&["x"]))]);
    storage
      .write_key_bindings_profile_with_overrides(&profile, &restored, &mut log)
      .unwrap();
    assert_eq!(storage.read_key_binding_overrides(&mut log), restored);

    let explicit_default = overrides_for(&[(game, "jump", keys(&["space"]))]);
    storage
      .write_key_bindings_profile_with_overrides(&profile, &explicit_default, &mut log)
      .unwrap();
    assert_eq!(
      storage.read_key_binding_overrides(&mut log),
      explicit_default
    );

    profile
      .default
      .games
      .get_mut(game)
      .unwrap()
      .remove("removed");
    profile.user.games.get_mut(game).unwrap().remove("removed");
    let stale = overrides_for(&[(game, "removed", keys(&["x"]))]);
    storage
      .write_key_bindings_profile_with_overrides(&profile, &stale, &mut log)
      .unwrap();
    assert_eq!(
      storage.read_key_binding_overrides(&mut log),
      KeyBindingOverrides::default()
    );
    fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn sidecar_failure_keeps_main_and_markers_and_pending_recovers() {
    let root = temp_root("failure");
    let mut log = LogService::new();
    let storage = StorageService::from_root_for_test(root.clone());
    let game = "mod/game/game_one";
    let old_profile = profile_with_game(game, "jump", keys(&["space"]), keys(&["j"]));
    let old_overrides = overrides_for(&[(game, "jump", keys(&["j"]))]);
    storage
      .write_key_bindings_profile_with_overrides(&old_profile, &old_overrides, &mut log)
      .unwrap();
    let main_bytes = fs::read(storage.profile_key_bindings_path()).unwrap();
    let sidecar_bytes = fs::read(storage.key_binding_overrides_path()).unwrap();

    let previous_permissions = fs::metadata(storage.key_binding_overrides_path())
      .unwrap()
      .permissions();
    let mut permissions = previous_permissions.clone();
    permissions.set_readonly(true);
    fs::set_permissions(storage.key_binding_overrides_path(), permissions).unwrap();
    let new_profile = profile_with_game(game, "jump", keys(&["space"]), keys(&["k"]));
    let new_overrides = overrides_for(&[(game, "jump", keys(&["k"]))]);
    assert!(
      storage
        .write_key_bindings_profile_with_overrides(&new_profile, &new_overrides, &mut log)
        .is_err()
    );
    assert_eq!(
      fs::read(storage.profile_key_bindings_path()).unwrap(),
      main_bytes
    );
    assert_eq!(
      fs::read(storage.key_binding_overrides_path()).unwrap(),
      sidecar_bytes
    );
    assert_eq!(storage.read_key_binding_overrides(&mut log), old_overrides);
    fs::set_permissions(storage.key_binding_overrides_path(), previous_permissions).unwrap();

    let staged = KeyBindingOverridesFile {
      version: KEY_BINDING_OVERRIDES_VERSION,
      overrides: old_overrides.clone(),
      pending: Some(KeyBindingOverridesPending {
        before: old_profile.clone(),
        after: new_profile.clone(),
        overrides: new_overrides.clone(),
      }),
    };
    storage
      .write_overrides_file(&storage.key_binding_overrides_path(), &staged)
      .unwrap();
    assert_eq!(storage.read_key_binding_overrides(&mut log), old_overrides);
    let after_rollback: KeyBindingOverridesFile =
      serde_json::from_str(&fs::read_to_string(storage.key_binding_overrides_path()).unwrap())
        .unwrap();
    assert!(after_rollback.pending.is_none());
    assert_eq!(after_rollback.overrides, old_overrides);

    storage
      .write_key_bindings_profile(&new_profile, &mut log)
      .unwrap();
    storage
      .write_overrides_file(&storage.key_binding_overrides_path(), &staged)
      .unwrap();
    assert_eq!(storage.read_key_binding_overrides(&mut log), new_overrides);
    let after_promotion: KeyBindingOverridesFile =
      serde_json::from_str(&fs::read_to_string(storage.key_binding_overrides_path()).unwrap())
        .unwrap();
    assert!(after_promotion.pending.is_none());
    assert_eq!(after_promotion.overrides, new_overrides);
    fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn main_profile_failure_keeps_profile_and_markers_visible() {
    let root = temp_root("main_failure");
    let mut log = LogService::new();
    let storage = StorageService::from_root_for_test(root.clone());
    let game = "mod/game/game_one";
    let old_profile = profile_with_game(game, "jump", keys(&["space"]), keys(&["j"]));
    let old_overrides = overrides_for(&[(game, "jump", keys(&["j"]))]);
    storage
      .write_key_bindings_profile_with_overrides(&old_profile, &old_overrides, &mut log)
      .unwrap();
    let main_bytes = fs::read(storage.profile_key_bindings_path()).unwrap();
    let sidecar_bytes = fs::read(storage.key_binding_overrides_path()).unwrap();

    let previous_permissions = fs::metadata(storage.profile_key_bindings_path())
      .unwrap()
      .permissions();
    let mut permissions = previous_permissions.clone();
    permissions.set_readonly(true);
    fs::set_permissions(storage.profile_key_bindings_path(), permissions).unwrap();
    let new_profile = profile_with_game(game, "jump", keys(&["space"]), keys(&["k"]));
    let new_overrides = overrides_for(&[(game, "jump", keys(&["k"]))]);
    assert!(
      storage
        .write_key_bindings_profile_with_overrides(&new_profile, &new_overrides, &mut log)
        .is_err()
    );
    assert_eq!(
      fs::read(storage.profile_key_bindings_path()).unwrap(),
      main_bytes
    );
    assert_eq!(
      fs::read(storage.key_binding_overrides_path()).unwrap(),
      sidecar_bytes
    );
    assert_eq!(storage.read_key_bindings_profile(&mut log), old_profile);
    assert_eq!(storage.read_key_binding_overrides(&mut log), old_overrides);
    fs::set_permissions(storage.profile_key_bindings_path(), previous_permissions).unwrap();
    fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn corrupt_or_mismatched_sidecar_only_drops_evidence() {
    let root = temp_root("evidence");
    let mut log = LogService::new();
    let storage = StorageService::from_root_for_test(root.clone());
    let game_a = "mod/game/game_a";
    let game_b = "mod/game/game_b";
    let mut profile = profile_with_game(game_a, "jump", keys(&["space"]), keys(&["j"]));
    profile.default.games.insert(
      game_b.into(),
      ActionKeyMap::from([("jump".into(), keys(&["enter"]))]),
    );
    profile.user.games.insert(
      game_b.into(),
      ActionKeyMap::from([("jump".into(), keys(&["enter"]))]),
    );
    profile
      .user
      .global
      .insert("host_key.screenshot".into(), keys(&["f9"]));
    storage
      .write_key_bindings_profile(&profile, &mut log)
      .unwrap();

    fs::write(storage.key_binding_overrides_path(), b"not json").unwrap();
    assert!(
      storage
        .read_key_binding_overrides(&mut log)
        .games
        .is_empty()
    );
    assert_eq!(storage.read_key_bindings_profile(&mut log), profile);

    let cross = overrides_for(&[
      (game_a, "jump", keys(&["enter"])),
      (game_b, "jump", keys(&["enter"])),
      ("mod/game/absent", "jump", keys(&["j"])),
    ]);
    storage
      .write_key_bindings_profile_with_overrides(&profile, &cross, &mut log)
      .unwrap();
    let expected = overrides_for(&[(game_b, "jump", keys(&["enter"]))]);
    assert_eq!(storage.read_key_binding_overrides(&mut log), expected);

    let mut global_edit = profile.clone();
    global_edit
      .user
      .global
      .insert("host_key.screenshot".into(), keys(&["f8"]));
    storage
      .write_key_bindings_profile(&global_edit, &mut log)
      .unwrap();
    assert_eq!(storage.read_key_bindings_profile(&mut log), global_edit);
    assert_eq!(storage.read_key_binding_overrides(&mut log), expected);

    let mut changed = global_edit.clone();
    changed
      .user
      .games
      .get_mut(game_b)
      .unwrap()
      .insert("jump".into(), keys(&["k"]));
    storage
      .write_key_bindings_profile(&changed, &mut log)
      .unwrap();
    assert!(
      storage
        .read_key_binding_overrides(&mut log)
        .games
        .is_empty()
    );
    let cleaned: KeyBindingOverridesFile =
      serde_json::from_str(&fs::read_to_string(storage.key_binding_overrides_path()).unwrap())
        .unwrap();
    assert!(cleaned.overrides.games.is_empty());
    fs::remove_dir_all(root).unwrap();
  }
}
