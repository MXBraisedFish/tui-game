//! Independent storage smoke entry exercising the public API and checking its results.

use std::collections::BTreeMap;
use std::path::PathBuf;

use tg_core_package_id::{PackageId, PackageSource, PackageType};
use tg_service_log::LogService;
use tg_service_storage::{
  ActionKeyMap, BestGameSave, DisplaySettingsProfile, KeyBindingMapGroup, KeyBindingOverrides,
  KeyBindingsProfile, StorageService,
};

fn main() {
  let root = create_temp_dir("tg-storage-smoke");
  std::fs::create_dir_all(root.join("assets")).expect("temp root");

  let mut log = LogService::new();
  let storage = StorageService::new(root.clone(), &mut log).expect("initialize explicit root");
  let registry: serde_json::Value =
    serde_json::from_slice(&std::fs::read(storage.language_registry_path()).unwrap()).unwrap();
  assert_eq!(
    registry,
    serde_json::json!([{"code":"en_us","name":"English","direction":"ltr"}])
  );
  let profile = storage.read_terminal_profile(&mut log).unwrap();
  assert_eq!(profile.keyboard_checked, None);
  storage
    .update_terminal_profile(&mut log, |profile| {
      profile.unicode = Some(true);
      profile.color = Some("256".into());
      profile.mouse = Some(false);
      assert!(!profile.is_complete());
      profile.keyboard_checked = Some(true);
    })
    .unwrap();
  assert!(storage.is_terminal_profile_complete(&mut log));
  assert!(
    storage.data_dir_path().is_dir(),
    "data directory is created"
  );
  assert_eq!(storage.system_dir_path(), root.join("system"));
  assert!(storage.system_dir_path().is_dir());
  std::fs::write(storage.system_dir_path().join("runtime.json"), b"{}").unwrap();
  let configuration = storage
    .resolve_system_file(std::path::Path::new("runtime.json"))
    .expect("resolve deployment runtime configuration");
  assert_eq!(std::fs::read(configuration).unwrap(), b"{}");
  assert!(
    storage
      .resolve_system_file(std::path::Path::new("../runtime.json"))
      .is_err()
  );
  let fps = storage.display_settings_profile().game_list_fps;
  assert_eq!(
    fps,
    DisplaySettingsProfile::default().game_list_fps,
    "fresh root uses defaults"
  );
  println!(
    "storage ok: root={} fps={fps:?}",
    storage.root_dir().display()
  );

  let id = PackageId::new(PackageSource::Mod, PackageType::Game, "best_smoke").expect("package ID");
  let data = serde_json::json!({
    "best_string":{"type":"i18n","key":"score","callback":"f%Best: {value:score}"},
    "value":{"score":"42"}, "score":42
  });
  let best = BestGameSave::try_from(data.clone()).expect("valid localized best score");
  storage
    .write_best_game_save(&id, best.clone(), &mut log)
    .expect("persist best score");
  storage.reload_game_save_profile(&mut log);
  assert_eq!(storage.best_game_save(&id), Some(best));
  assert_eq!(storage.best_game_save(&id).unwrap().data, data);
  assert!(
    BestGameSave::try_from(serde_json::json!({"best_string":"x","value":{"score":42}})).is_err()
  );

  let game_id =
    PackageId::new(PackageSource::Mod, PackageType::Game, "binding_smoke").expect("game ID");
  let game_key = game_id.storage_key();
  let main_keys: ActionKeyMap = ActionKeyMap::from([("jump".into(), vec![vec!["k".into()]])]);
  let default_keys: ActionKeyMap =
    ActionKeyMap::from([("jump".into(), vec![vec!["space".into()]])]);
  let binding_profile = KeyBindingsProfile {
    default: KeyBindingMapGroup {
      global: ActionKeyMap::new(),
      games: BTreeMap::from([(game_key.clone(), default_keys)]),
    },
    user: KeyBindingMapGroup {
      global: ActionKeyMap::new(),
      games: BTreeMap::from([(game_key.clone(), main_keys.clone())]),
    },
  };
  let overrides = KeyBindingOverrides {
    games: BTreeMap::from([(game_key.clone(), main_keys)]),
  };
  storage
    .write_key_bindings_profile_with_overrides(&binding_profile, &overrides, &mut log)
    .expect("persist profile with explicit markers");
  assert_eq!(storage.read_key_bindings_profile(&mut log), binding_profile);
  assert_eq!(storage.read_key_binding_overrides(&mut log), overrides);
  assert_eq!(
    storage
      .read_key_binding_overrides(&mut log)
      .get(&game_key, "jump"),
    Some([vec!["k".to_string()]].as_slice())
  );
  std::fs::remove_dir_all(&root).expect("clean temp root");
}

fn create_temp_dir(prefix: &str) -> PathBuf {
  let nonce = std::time::SystemTime::now()
    .duration_since(std::time::UNIX_EPOCH)
    .unwrap_or_default()
    .as_nanos();
  let root = std::env::temp_dir().join(format!("{prefix}_{}_{nonce}", std::process::id()));
  std::fs::create_dir(&root)
    .unwrap_or_else(|error| panic!("create temporary directory {}: {error}", root.display()));
  root
}
