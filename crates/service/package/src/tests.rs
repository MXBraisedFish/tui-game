use std::io;

use super::*;
use tg_service_async::{AsyncRuntime, TaskStatusEvent};

#[derive(Debug)]
enum TestEvent {
  Package(Box<PackageAsyncEvent>),
  Status,
}

impl From<PackageAsyncEvent> for TestEvent {
  fn from(event: PackageAsyncEvent) -> Self {
    Self::Package(Box::new(event))
  }
}

impl From<TaskStatusEvent> for TestEvent {
  fn from(_: TaskStatusEvent) -> Self {
    Self::Status
  }
}

const MISSING: &str = "[Missing i18n Key: {value:missing_key}]";

fn temp_root(name: &str) -> PathBuf {
  let root = std::env::temp_dir().join(format!("tg_package_{name}_{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  root
}

#[cfg(unix)]
fn create_dir_link(target: &Path, link: &Path) -> io::Result<()> {
  std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn create_dir_link(target: &Path, link: &Path) -> io::Result<()> {
  std::os::windows::fs::symlink_dir(target, link)
}

#[cfg(unix)]
fn create_file_link(target: &Path, link: &Path) -> io::Result<()> {
  std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn create_file_link(target: &Path, link: &Path) -> io::Result<()> {
  std::os::windows::fs::symlink_file(target, link)
}

fn poll_async_package_events(
  runtime: &AsyncRuntime<TestEvent>,
  service: &mut PackageService,
  log: &mut LogService,
) -> Vec<PackageEvent> {
  runtime
    .poll_events()
    .into_iter()
    .filter_map(|event| match event {
      TestEvent::Package(event) => service.handle_async_event(*event, log),
      _ => None,
    })
    .collect()
}

fn wait_for_watcher_scan(
  runtime: &AsyncRuntime<TestEvent>,
  service: &mut PackageService,
  log: &mut LogService,
  change: &str,
) -> PackageEvent {
  let deadline = Instant::now() + Duration::from_secs(8);
  let mut rescan_requested = false;
  while Instant::now() < deadline {
    for event in runtime.poll_events() {
      let TestEvent::Package(event) = event else {
        continue;
      };
      let Some(event) = service.handle_async_event(*event, log) else {
        continue;
      };
      if matches!(event, PackageEvent::WatchChanged { .. }) {
        assert!(service.request_rescan(runtime));
        rescan_requested = true;
      }
      if rescan_requested && matches!(event, PackageEvent::ScanFinished { .. }) {
        // Wait for the watcher to accept the snapshot file set before mutating the fixture
        // again.

        std::thread::sleep(Duration::from_millis(150));
        return event;
      }
    }
    std::thread::sleep(Duration::from_millis(20));
  }
  panic!("package watcher did not finish a scan after {change}");
}

#[test]
fn package_id_is_stable_validated_and_separates_source_and_type() {
  let official_game =
    PackageId::new(PackageSource::Official, PackageType::Game, "sample_game_1").unwrap();
  let mod_game = PackageId::new(PackageSource::Mod, PackageType::Game, "sample_game_1").unwrap();
  let official_screensaver = PackageId::new(
    PackageSource::Official,
    PackageType::Screensaver,
    "sample_game_1",
  )
  .unwrap();

  assert_eq!(official_game.storage_key(), "official/game/sample_game_1");
  assert_ne!(official_game, mod_game);
  assert_ne!(official_game, official_screensaver);
  assert!(PackageId::new(PackageSource::Mod, PackageType::Game, "").is_err());
  assert!(PackageId::new(PackageSource::Mod, PackageType::Game, "bad/id").is_err());
  assert!(PackageId::new(PackageSource::Mod, PackageType::Game, "old.id").is_err());
  assert!(PackageId::new(PackageSource::Mod, PackageType::Game, "old-id").is_err());
  assert!(PackageId::new(PackageSource::Mod, PackageType::Game, "中").is_err());
  assert!(PackageId::new(PackageSource::Mod, PackageType::Game, "a".repeat(129)).is_err());
  assert!(
    serde_json::from_str::<PackageId>(
      r#"{"source":"mod","package_type":"game","mod_id":"../escape"}"#,
    )
    .is_err()
  );
}

#[test]
fn package_scanner_rejects_legacy_package_ids() {
  let root = temp_root("legacy_package_ids");
  let request = ScanRequest {
    sequence: 0,
    root: root.clone(),
    language_code: "en_us".to_string(),
    missing_template: MISSING.to_string(),
  };

  for id in ["old.id", "old-id"] {
    write_game(&root, "data/mod/game", id, "Legacy ID");
    let dir = root.join("data/mod/game").join(id);
    let error =
      read_package(&dir, id, &PackageType::Game, &PackageSource::Mod, &request).unwrap_err();
    assert!(
      error
        .into_diagnostics(format!("data/mod/game/{id}/package.json"))
        .iter()
        .any(|diagnostic| diagnostic.field_path == "mod_id"),
      "scanner did not report invalid mod_id {id:?}"
    );
  }

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn package_read_error_reports_the_config_file_and_field() {
  let diagnostics = PackageReadError::at("target_fps", "unsupported target FPS")
    .in_file("game.json")
    .into_diagnostics("data/mod/game/demo/package.json".to_string());

  assert_eq!(diagnostics.len(), 1);
  assert_eq!(
    diagnostics[0].relative_package_path,
    "data/mod/game/demo/game.json"
  );
  assert_eq!(diagnostics[0].field_path, "target_fps");
  assert_eq!(diagnostics[0].reason, "unsupported target FPS");
}

#[test]
fn manifest_requires_split_config_files_and_reports_the_file() {
  let root = temp_root("manifest_file_diagnostics");
  write_game(&root, "data/mod/game", "split_game", "Split Game");
  let dir = root.join("data/mod/game/split_game");
  let request = ScanRequest {
    sequence: 0,
    root: root.clone(),
    language_code: "en_us".to_string(),
    missing_template: MISSING.to_string(),
  };

  std::fs::remove_file(dir.join("display.json")).unwrap();
  let diagnostics = read_package(
    &dir,
    "split_game",
    &PackageType::Game,
    &PackageSource::Mod,
    &request,
  )
  .unwrap_err()
  .into_diagnostics("data/mod/game/split_game/package.json".to_string());
  assert_eq!(
    diagnostics[0].relative_package_path,
    "data/mod/game/split_game/display.json"
  );

  write_game(&root, "data/mod/game", "split_game", "Split Game");
  std::fs::write(dir.join("display.json"), "[]").unwrap();
  let diagnostics = read_package(
    &dir,
    "split_game",
    &PackageType::Game,
    &PackageSource::Mod,
    &request,
  )
  .unwrap_err()
  .into_diagnostics("data/mod/game/split_game/package.json".to_string());
  assert_eq!(
    diagnostics[0].relative_package_path,
    "data/mod/game/split_game/display.json"
  );
  assert_eq!(diagnostics[0].code, "schema");

  write_game(&root, "data/mod/game", "split_game", "Split Game");
  std::fs::remove_file(dir.join("game.json")).unwrap();
  let diagnostics = read_package(
    &dir,
    "split_game",
    &PackageType::Game,
    &PackageSource::Mod,
    &request,
  )
  .unwrap_err()
  .into_diagnostics("data/mod/game/split_game/package.json".to_string());
  assert_eq!(
    diagnostics[0].relative_package_path,
    "data/mod/game/split_game/game.json"
  );

  write_game(&root, "data/mod/game", "split_game", "Split Game");
  std::fs::write(dir.join("game.json"), "{").unwrap();
  let diagnostics = read_package(
    &dir,
    "split_game",
    &PackageType::Game,
    &PackageSource::Mod,
    &request,
  )
  .unwrap_err()
  .into_diagnostics("data/mod/game/split_game/package.json".to_string());
  assert_eq!(
    diagnostics[0].relative_package_path,
    "data/mod/game/split_game/game.json"
  );
  assert_eq!(diagnostics[0].code, "json_syntax");

  write_screensaver(
    &root,
    "data/mod/screensaver",
    "split_screen",
    "Split Screen",
  );
  let screen_dir = root.join("data/mod/screensaver/split_screen");
  std::fs::remove_file(screen_dir.join("screensaver.json")).unwrap();
  let diagnostics = read_package(
    &screen_dir,
    "split_screen",
    &PackageType::Screensaver,
    &PackageSource::Mod,
    &request,
  )
  .unwrap_err()
  .into_diagnostics("data/mod/screensaver/split_screen/package.json".to_string());
  assert_eq!(
    diagnostics[0].relative_package_path,
    "data/mod/screensaver/split_screen/screensaver.json"
  );

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn manifest_version_membership_and_package_marker_are_validated() {
  let root = temp_root("manifest_header");
  write_game(&root, "data/mod/game", "schema_game", "Schema Game");
  let dir = root.join("data/mod/game/schema_game");
  let request = ScanRequest {
    sequence: 0,
    root: root.clone(),
    language_code: "en_us".to_string(),
    missing_template: MISSING.to_string(),
  };

  let mut header: serde_json::Value =
    serde_json::from_slice(&std::fs::read(dir.join("package.json")).unwrap()).unwrap();
  header["manifest_version"] = serde_json::json!([2, 3]);
  std::fs::write(
    dir.join("package.json"),
    serde_json::to_vec(&header).unwrap(),
  )
  .unwrap();
  let diagnostics = read_package(
    &dir,
    "schema_game",
    &PackageType::Game,
    &PackageSource::Mod,
    &request,
  )
  .unwrap_err()
  .into_diagnostics("data/mod/game/schema_game/package.json".to_string());
  assert_eq!(diagnostics[0].field_path, "manifest_version");

  header["manifest_version"] = serde_json::json!([1, 3]);
  header["api_version"] = serde_json::json!(">=1.0 (1.* || 3.1) <2.0");
  header["package"] = serde_json::json!("tui game");
  std::fs::write(
    dir.join("package.json"),
    serde_json::to_vec(&header).unwrap(),
  )
  .unwrap();
  let package = read_package(
    &dir,
    "schema_game",
    &PackageType::Game,
    &PackageSource::Mod,
    &request,
  )
  .unwrap();
  assert_eq!(package.manifest_version, [1, 3]);
  assert!(validate_loaded_package(&package).is_ok());
  let mut incompatible = package.clone();
  incompatible.api_version = "1.0 || 3.0 >=3.0".into();
  assert!(
    validate_loaded_package(&incompatible)
      .unwrap_err()
      .contains("host API 1.0")
  );
  incompatible.api_version = "1.0 || bad".into();
  assert!(
    validate_loaded_package(&incompatible)
      .unwrap_err()
      .contains("invalid api_version")
  );
  assert_eq!(package.game.unwrap().command, "schema_game");

  header["package"] = serde_json::json!("other");
  std::fs::write(
    dir.join("package.json"),
    serde_json::to_vec(&header).unwrap(),
  )
  .unwrap();
  let error = read_package(
    &dir,
    "schema_game",
    &PackageType::Game,
    &PackageSource::Mod,
    &request,
  )
  .unwrap_err();
  assert_eq!(error.field_path, "package");

  header["package"] = serde_json::Value::Null;
  std::fs::write(
    dir.join("package.json"),
    serde_json::to_vec(&header).unwrap(),
  )
  .unwrap();
  let error = read_package(
    &dir,
    "schema_game",
    &PackageType::Game,
    &PackageSource::Mod,
    &request,
  )
  .unwrap_err();
  assert_eq!(error.field_path, "package");

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn manifest_requires_version_lists_and_string_api_requirements() {
  let valid = serde_json::json!({
    "mod_id": "version_test",
    "type": "screensaver",
    "version": "1.0.0",
    "version_code": 1,
    "manifest_version": [1, 3],
    "api_version": "1.*",
  });
  assert!(serde_json::from_value::<RawPackageHeader>(valid.clone()).is_ok());
  for (field, invalid) in [
    ("manifest_version", serde_json::json!(1)),
    ("manifest_version", serde_json::json!(["1"])),
    ("manifest_version", serde_json::json!([1.0])),
    ("manifest_version", serde_json::json!([-1])),
    ("api_version", serde_json::json!(1.0)),
    ("api_version", serde_json::json!({"min": 1, "max": 1})),
  ] {
    let mut header = valid.clone();
    header[field] = invalid;
    assert!(serde_json::from_value::<RawPackageHeader>(header).is_err());
  }
  for (field, obsolete) in [
    ("manifest_version", "schema_version"),
    ("api_version", "api"),
  ] {
    let mut header = valid.clone();
    header.as_object_mut().unwrap().remove(field);
    assert!(serde_json::from_value::<RawPackageHeader>(header.clone()).is_err());
    header[obsolete] = valid[field].clone();
    assert!(serde_json::from_value::<RawPackageHeader>(header).is_err());
  }
}

#[test]
fn b8_flicker_review_fixture_matches_the_package_schema() {
  let repository_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    .join("../../..")
    .canonicalize()
    .unwrap();
  let package_dir = repository_root.join("tests/packages/game/b8_flicker_lab");
  let request = ScanRequest {
    sequence: 0,
    root: repository_root,
    language_code: "en_us".to_string(),
    missing_template: MISSING.to_string(),
  };

  let package = read_package(
    &package_dir,
    "b8_flicker_lab",
    &PackageType::Game,
    &PackageSource::Official,
    &request,
  )
  .unwrap_or_else(|error| panic!("B8.5 review package failed to load: {error:?}"));
  let game = package
    .game
    .unwrap_or_else(|| panic!("B8.5 review package has no game configuration"));

  assert_eq!(package.mod_id, "b8_flicker_lab");
  assert_eq!(game.target_fps, Some(120));
  assert_eq!(game.actions.len(), 7);
  assert!(package_dir.join("scripts/main.lua").is_file());
}

#[test]
fn missing_actions_file_defaults_to_empty_and_is_tracked() {
  let root = temp_root("optional_actions");
  write_game(&root, "data/mod/game", "no_actions", "No Actions");
  let dir = root.join("data/mod/game/no_actions");
  let actions_path = dir.join("actions.json");
  std::fs::remove_file(&actions_path).unwrap();
  let request = ScanRequest {
    sequence: 0,
    root: root.clone(),
    language_code: "en_us".to_string(),
    missing_template: MISSING.to_string(),
  };

  let package = read_package(
    &dir,
    "no_actions",
    &PackageType::Game,
    &PackageSource::Mod,
    &request,
  )
  .unwrap();
  assert!(package.game.as_ref().unwrap().actions.is_empty());
  assert!(package.watched_files.contains(&actions_path));

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn package_type_rejects_other_type_config_files() {
  let root = temp_root("wrong_type_configs");
  write_game(&root, "data/mod/game", "game_with_screen", "Game");
  let game_dir = root.join("data/mod/game/game_with_screen");
  std::fs::write(game_dir.join("screensaver.json"), "{}").unwrap();
  let request = ScanRequest {
    sequence: 0,
    root: root.clone(),
    language_code: "en_us".to_string(),
    missing_template: MISSING.to_string(),
  };
  let error = read_package(
    &game_dir,
    "game_with_screen",
    &PackageType::Game,
    &PackageSource::Mod,
    &request,
  )
  .unwrap_err();
  assert_eq!(error.source_file.name(), "screensaver.json");

  write_screensaver(
    &root,
    "data/mod/screensaver",
    "screen_with_actions",
    "Screen",
  );
  let screen_dir = root.join("data/mod/screensaver/screen_with_actions");
  std::fs::write(screen_dir.join("actions.json"), "{}").unwrap();
  let error = read_package(
    &screen_dir,
    "screen_with_actions",
    &PackageType::Screensaver,
    &PackageSource::Mod,
    &request,
  )
  .unwrap_err();
  assert_eq!(error.source_file.name(), "actions.json");

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn scan_allows_the_same_mod_id_across_sources_and_package_types() {
  let root = temp_root("package_id_scope");
  write_game(&root, "scripts/game", "shared_id", "Official Game");
  write_game(&root, "data/mod/game", "shared_id", "Mod Game");
  write_screensaver(
    &root,
    "data/mod/screensaver",
    "shared_id",
    "Mod Screensaver",
  );

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "en_us");

  assert_eq!(service.games().len(), 2);
  assert_eq!(service.screensavers().len(), 1);
  assert!(
    service
      .find_by_id(&PackageId::new(PackageSource::Official, PackageType::Game, "shared_id").unwrap())
      .is_some()
  );
  assert!(
    service
      .find_by_id(
        &PackageId::new(PackageSource::Mod, PackageType::Screensaver, "shared_id").unwrap()
      )
      .is_some()
  );
  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn action_validation_allows_unbound_actions_and_rejects_corrupt_bindings() {
  assert_eq!(
    normalize_action_keys("idle", Vec::new()).unwrap(),
    Vec::<Vec<String>>::new()
  );
  assert!(normalize_action_keys("move", vec![Vec::new()]).is_err());
  assert!(normalize_action_keys("move", vec![vec!["arrow_right".into()]]).is_err());
  assert!(normalize_action_keys("move", vec![vec!["ctrl".into(), "left_ctrl".into()]]).is_err());
  assert!(
    normalize_action_keys(
      "move",
      vec![
        vec!["ctrl".into(), "x".into()],
        vec!["x".into(), "left_ctrl".into()]
      ]
    )
    .is_err()
  );
  assert!(
    normalize_action_keys(
      "move",
      vec![vec!["a".into()], vec!["d".into()], vec!["right".into()]],
    )
    .is_err()
  );
  assert!(
    normalize_action_keys(
      "move",
      vec![vec!["ctrl".into(), "shift".into(), "right".into()]],
    )
    .is_err()
  );
}

#[test]
fn action_priority_preserves_declaration_order_and_reports_invalid_fields() {
  let root = temp_root("action_priority");
  write_game(&root, "data/mod/game", "priority_game", "Priority");
  let dir = root.join("data/mod/game/priority_game");
  let request = ScanRequest {
    sequence: 0,
    root: root.clone(),
    language_code: "en_us".into(),
    missing_template: MISSING.into(),
  };
  let read = || {
    read_package(
      &dir,
      "priority_game",
      &PackageType::Game,
      &PackageSource::Mod,
      &request,
    )
  };
  std::fs::write(
    dir.join("actions.json"),
    r#"{
      "z_first":{"description":"first","keys":[["esc"]]},
      "a_second":{"description":"second","keys":[["esc"]],"priority":0},
      "huge":{"description":"huge","keys":[],"priority":18446744073709551615}
    }"#,
  )
  .unwrap();
  let game = read().unwrap().game.unwrap();
  assert_eq!(game.action_order, ["z_first", "a_second", "huge"]);
  assert_eq!(game.actions["z_first"].priority, 0);
  assert_eq!(game.actions["huge"].priority, u64::MAX);
  for value in [
    "-1",
    "1.5",
    "1.0",
    r#""10""#,
    "true",
    "null",
    "18446744073709551616",
  ] {
    std::fs::write(
      dir.join("actions.json"),
      format!(r#"{{"a":{{"description":"a","keys":[],"priority":{value}}}}}"#),
    )
    .unwrap();
    let error = read().unwrap_err();
    assert!(error.field_path.contains("priority"), "{value}: {error:?}");
    assert_eq!(error.source_file, PackageSourceFile::Actions);
  }
  std::fs::write(
    dir.join("actions.json"),
    r#"{"a":{"description":"a","keys":[]},"a":{"description":"a","keys":[]}}"#,
  )
  .unwrap();
  assert!(read().unwrap_err().reason.contains("duplicate action name"));
  std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn identical_key_patterns_can_target_multiple_actions() {
  let actions = HashMap::from([
    (
      "move_left".to_string(),
      vec![vec!["left_ctrl".to_string(), "a".to_string()]],
    ),
    (
      "move_right".to_string(),
      vec![vec!["a".to_string(), "left_ctrl".to_string()]],
    ),
  ]);

  assert!(
    PackageService::new()
      .validate_game_action_map(&actions)
      .is_ok()
  );
  assert!(
    PackageService::new()
      .validate_game_action_map(&HashMap::from([
        ("move_left".to_string(), vec![vec!["a".to_string()]]),
        ("move_right".to_string(), vec![vec!["d".to_string()]]),
      ]))
      .is_ok()
  );
}

#[test]
fn manifest_semantic_validation_reports_independent_fields_together() {
  let root = temp_root("semantic_diagnostics");
  let dir = root.join("data/mod/game/invalid");
  std::fs::create_dir_all(&dir).unwrap();
  std::fs::write(
    dir.join("package.json"),
    r#"{
        "mod_id":"invalid/id",
        "manifest_version":[99],
        "type":"game",
        "version":"1.0.0",
        "version_code":0,
        "api_version":">=2.0 <1.0"
      }"#,
  )
  .unwrap();
  let request = ScanRequest {
    sequence: 0,
    root: root.clone(),
    language_code: "en_us".to_string(),
    missing_template: MISSING.to_string(),
  };

  let diagnostics = read_package(
    &dir,
    "invalid",
    &PackageType::Game,
    &PackageSource::Mod,
    &request,
  )
  .unwrap_err()
  .into_diagnostics("data/mod/game/invalid/package.json".to_string());
  let fields = diagnostics
    .iter()
    .map(|diagnostic| diagnostic.field_path.as_str())
    .collect::<Vec<_>>();
  assert!(fields.contains(&"manifest_version"));
  assert!(fields.contains(&"mod_id"));
  assert!(fields.contains(&"version_code"));
  assert!(fields.contains(&"api_version"));
  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn checked_in_lua_test_packages_have_valid_complete_manifests() {
  // Repository package fixtures are reached from the workspace root, not the deployment root.

  let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tests/packages");
  let request = ScanRequest {
    sequence: 0,
    root: root.clone(),
    language_code: "en_us".to_string(),
    missing_template: MISSING.to_string(),
  };
  let required_fixtures = [
    (
      PackageType::Game,
      &[
        "block_merge",
        "permissions_lab",
        "trail_runner",
        "b8_flicker_lab",
      ][..],
    ),
    (
      PackageType::Screensaver,
      &["layer_waves", "pulse_grid", "star_drift"][..],
    ),
  ];
  let mut package_ids = HashSet::new();

  for (relative, expected_type) in [
    ("game", PackageType::Game),
    ("screensaver", PackageType::Screensaver),
  ] {
    let category = root.join(relative);
    let mut fixture_ids = HashSet::new();
    for entry in std::fs::read_dir(&category).unwrap() {
      let entry = entry.unwrap();
      if !entry.file_type().unwrap().is_dir() {
        continue;
      }
      let dir_name = entry.file_name().to_string_lossy().into_owned();
      assert!(
        fixture_ids.insert(dir_name.clone()),
        "duplicate {relative} fixture identity {dir_name}"
      );
      let package = read_package(
        &entry.path(),
        &dir_name,
        &expected_type,
        &PackageSource::Mod,
        &request,
      )
      .unwrap_or_else(|error| panic!("{relative}/{dir_name}: {}", error.reason));
      assert!(
        package_ids.insert(package.id.clone()),
        "duplicate package identity in checked-in fixtures: {:?}",
        package.id
      );
      assert!(
        package.path.join("scripts").join(&package.entry).is_file(),
        "{relative}/{dir_name} entry {} does not exist",
        package.entry
      );
      match expected_type {
        PackageType::Game => {
          let game = package.game.expect("game configuration");
          assert!(!game.actions.is_empty());
          let action_map = game
            .actions
            .iter()
            .map(|(action, config)| tg_core_input::ActionMapEntry {
              action: action.clone(),
              description: config.description.clone(),
              keys: config.keys.clone(),
              priority: 0,
            })
            .collect::<Vec<_>>();
          tg_core_input::translate_action_map(&action_map)
            .unwrap_or_else(|error| panic!("{relative}/{dir_name}: {error:?}"));
        }
        PackageType::Screensaver => {
          assert!(package.screensaver.is_some());
        }
      }
    }
    let required = required_fixtures
      .iter()
      .find(|(package_type, _)| package_type == &expected_type)
      .map(|(_, fixtures)| *fixtures)
      .expect("required fixture list for package type");
    for fixture_id in required {
      assert!(
        fixture_ids.contains(*fixture_id),
        "required {relative} fixture {fixture_id} is missing"
      );
    }
  }
}

#[test]
fn package_dimensions_allow_zero_and_scans_allow_additional_valid_games() {
  let root = temp_root("package_dimensions");
  write_game(&root, "data/mod/game", "default_size", "Default Size");
  write_game(&root, "data/mod/game", "zero_size", "Zero Size");
  let request = ScanRequest {
    sequence: 0,
    root: root.clone(),
    language_code: "en_us".to_string(),
    missing_template: MISSING.to_string(),
  };

  let default_package = read_package(
    &root.join("data/mod/game/default_size"),
    "default_size",
    &PackageType::Game,
    &PackageSource::Mod,
    &request,
  )
  .unwrap();
  assert_eq!(default_package.runtime.min_width, 0);
  assert_eq!(default_package.runtime.min_height, 0);

  let zero_size_dir = root.join("data/mod/game/zero_size");
  let game_path = zero_size_dir.join("game.json");
  let mut game: serde_json::Value =
    serde_json::from_slice(&std::fs::read(&game_path).unwrap()).unwrap();
  game["min_width"] = serde_json::json!(0);
  game["min_height"] = serde_json::json!(0);
  std::fs::write(&game_path, serde_json::to_vec(&game).unwrap()).unwrap();
  let zero_package = read_package(
    &zero_size_dir,
    "zero_size",
    &PackageType::Game,
    &PackageSource::Mod,
    &request,
  )
  .unwrap();
  assert_eq!(zero_package.runtime.min_width, 0);
  assert_eq!(zero_package.runtime.min_height, 0);

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "en_us");
  assert_eq!(service.game_list().len(), 2);

  write_game(&root, "data/mod/game", "added_game", "Added Game");
  scan(&mut service, &root, &mut log, "en_us");
  let scanned_ids = service
    .game_list()
    .into_iter()
    .map(|package| package.mod_id)
    .collect::<HashSet<_>>();
  assert_eq!(scanned_ids.len(), 3);
  assert!(scanned_ids.contains("added_game"));

  game["min_width"] = serde_json::json!(-1);
  std::fs::write(&game_path, serde_json::to_vec(&game).unwrap()).unwrap();
  assert!(
    read_package(
      &zero_size_dir,
      "zero_size",
      &PackageType::Game,
      &PackageSource::Mod,
      &request,
    )
    .is_err()
  );

  game["min_width"] = serde_json::json!("wide");
  std::fs::write(&game_path, serde_json::to_vec(&game).unwrap()).unwrap();
  assert!(
    read_package(
      &zero_size_dir,
      "zero_size",
      &PackageType::Game,
      &PackageSource::Mod,
      &request,
    )
    .is_err()
  );

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn moved_official_packages_are_explicit_missing_entry_negative_fixtures() {
  let fixture_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    .join("../../../tests/packages/invalid/official_packages");
  let request = ScanRequest {
    sequence: 0,
    root: fixture_root.clone(),
    language_code: "en_us".to_string(),
    missing_template: MISSING.to_string(),
  };
  let mut count = 0;
  for entry in std::fs::read_dir(&fixture_root).unwrap() {
    let entry = entry.unwrap();
    if !entry.file_type().unwrap().is_dir() {
      continue;
    }
    count += 1;
    assert!(!entry.path().join("scripts").exists());
    let error = read_package(
      &entry.path(),
      &entry.file_name().to_string_lossy(),
      &PackageType::Game,
      &PackageSource::Official,
      &request,
    )
    .unwrap_err();
    assert!(error.reason.contains("scripts directory"), "{error:?}");
  }
  assert_eq!(count, 3);
}

fn write_game(root: &Path, relative: &str, id: &str, title: &str) {
  let dir = root.join(relative).join(id);
  std::fs::create_dir_all(dir.join("scripts")).unwrap();
  std::fs::write(dir.join("scripts/main.lua"), "-- test").unwrap();
  std::fs::write(
    dir.join("package.json"),
    format!(
      r#"{{
          "mod_id":"{id}",
          "manifest_version":[1],
          "type":"game",
          "version":"1.0.0",
          "version_code":1,
          "api_version":"1.0"
        }}"#
    ),
  )
  .unwrap();
  std::fs::write(
    dir.join("display.json"),
    format!(r#"{{"title":"{title}","description":"Description","author":"Tester"}}"#),
  )
  .unwrap();
  std::fs::write(
      dir.join("game.json"),
      format!(r#"{{"name":"{title}","detail":"Detail","command":"{id}","entry":"main","target_fps":60,"language":["en_us"]}}"#),
    )
    .unwrap();
  std::fs::write(dir.join("actions.json"), "{}").unwrap();
}

fn write_game_manifest_only(root: &Path, relative: &str, id: &str, title: &str) {
  let dir = root.join(relative).join(id);
  std::fs::create_dir_all(dir.join("scripts")).unwrap();
  std::fs::write(dir.join("scripts/main.lua"), "-- test").unwrap();
  std::fs::write(
    dir.join("package.json"),
    format!(
      r#"{{
          "mod_id":"{id}",
          "manifest_version":[1],
          "type":"game",
          "version":"1.0.0",
          "version_code":1,
          "api_version":"1.0"
        }}"#
    ),
  )
  .unwrap();
  std::fs::write(
    dir.join("display.json"),
    format!(r#"{{"title":"{title}","description":"Description","author":"Tester"}}"#),
  )
  .unwrap();
  std::fs::write(
      dir.join("game.json"),
      format!(r#"{{"name":"{title}","detail":"Detail","command":"{id}","entry":"main","target_fps":60,"language":["en_us"]}}"#),
    )
    .unwrap();
  std::fs::write(dir.join("actions.json"), "{}").unwrap();
}

fn write_screensaver(root: &Path, relative: &str, id: &str, title: &str) {
  let dir = root.join(relative).join(id);
  std::fs::create_dir_all(dir.join("scripts")).unwrap();
  std::fs::write(dir.join("scripts/main.lua"), "-- test").unwrap();
  std::fs::write(
    dir.join("package.json"),
    format!(
      r#"{{
          "mod_id":"{id}",
          "manifest_version":[1],
          "type":"screensaver",
          "version":"1.0.0",
          "version_code":1,
          "api_version":"1.0"
        }}"#
    ),
  )
  .unwrap();
  std::fs::write(
    dir.join("display.json"),
    format!(r#"{{"title":"{title}","description":"Description","author":"Tester"}}"#),
  )
  .unwrap();
  std::fs::write(
    dir.join("screensaver.json"),
    format!(r#"{{"name":"{title}","entry":"main","command":"screen"}}"#),
  )
  .unwrap();
}

fn scan(service: &mut PackageService, root: &Path, log: &mut LogService, language: &str) {
  service.scan_all(root, log, language, MISSING);
}

#[test]
fn package_scan_log_lists_loaded_and_failed_manifests_with_diagnostics() {
  let root = temp_root("scan_log");
  write_game(&root, "data/mod/game", "valid_game", "Valid Game");
  let invalid_dir = root.join("data/mod/game/invalid_game");
  std::fs::create_dir_all(&invalid_dir).unwrap();
  std::fs::write(
    invalid_dir.join("package.json"),
    "{\n  \"mod_id\": \"invalid_game\",\n  \"manifest_version\": ]\n}",
  )
  .unwrap();

  let log_dir = root.join("data/log");
  let main_log = log_dir.join("tui_log.log");
  let package_log = log_dir.join("package.log");
  let mut log = LogService::new();
  log.set_output_path(main_log.clone()).unwrap();
  log
    .set_package_scan_output_path(package_log.clone())
    .unwrap();
  log.activate_embedded_english().unwrap();
  let mut service = PackageService::new();

  scan(&mut service, &root, &mut log, "en_us");

  let package_text = std::fs::read_to_string(package_log).unwrap();
  assert!(package_text.contains("mod/game/valid_game"));
  assert!(package_text.contains("data/mod/game/valid_game/package.json"));
  assert!(package_text.contains("data/mod/game/invalid_game/package.json"));
  assert!(package_text.contains("[json_syntax]"));
  assert!(package_text.contains("3:"));

  let main_text = std::fs::read_to_string(main_log).unwrap();
  assert!(main_text.contains("1 loaded, 1 failed"));
  assert!(!main_text.contains("invalid_game/package.json"));
  let _ = std::fs::remove_dir_all(root);
}

fn write_package_language(
  root: &Path,
  relative: &str,
  id: &str,
  language: &str,
  file: &str,
  json: &str,
) {
  let language_root = root
    .join(relative)
    .join(id)
    .join("assets/language")
    .join(language);
  let path = if file.is_empty() {
    language_root.with_extension("json")
  } else {
    language_root.join("package").join(file)
  };
  std::fs::create_dir_all(path.parent().unwrap()).unwrap();
  std::fs::write(path, json).unwrap();
}

#[test]
fn mod_lists_exclude_official_packages() {
  let root = temp_root("mod_filter");
  write_game(&root, "scripts/game", "official_game", "Official Game");
  write_game(&root, "data/mod/game", "mod_game", "Mod Game");
  write_screensaver(
    &root,
    "data/mod/screensaver",
    "mod_screensaver",
    "Mod Screensaver",
  );

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "en_us");

  let games = service.mod_games();
  assert_eq!(games.len(), 1);
  assert_eq!(games[0].mod_id, "mod_game");
  assert_eq!(service.mod_screensavers()[0].mod_id, "mod_screensaver");

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn rejected_scan_keeps_revision_and_retries_latest_language() {
  let root = temp_root("retry");
  write_game(&root, "data/mod/game", "test", "Test");
  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "en_us");
  let runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
  let mut leases = Vec::new();
  while let Ok(lease) = runtime.admission().reserve(1) {
    leases.push(lease);
  }
  let before = service.scan_sequence;
  assert!(service.request_rescan_for_language(&runtime, "zh_cn", MISSING));
  assert_eq!(service.scan_sequence, before);
  assert!(service.pending_scan);
  drop(leases);
  let start = Instant::now();
  while !service.settled() {
    service.poll_rescan(&runtime);
    poll_async_package_events(&runtime, &mut service, &mut log);
    assert!(start.elapsed() < Duration::from_secs(5));
    std::thread::sleep(Duration::from_millis(5));
  }
  assert_eq!(service.last_scan.as_ref().unwrap().language_code, "zh_cn");
  assert_eq!(service.scan_sequence, before + 1);
  let revision = service.snapshot_revision();
  std::fs::rename(root.join("data/mod/game"), root.join("old")).unwrap();
  std::fs::write(root.join("data/mod/game"), "invalid root").unwrap();
  assert!(service.request_rescan(&runtime));
  while !service.scan_failed() {
    poll_async_package_events(&runtime, &mut service, &mut log);
    assert!(start.elapsed() < Duration::from_secs(5));
    std::thread::sleep(Duration::from_millis(5));
  }
  assert_eq!(service.snapshot_revision(), revision);
  assert_eq!(service.total_count(), 1);
  std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn burst_retains_a_single_trailing_scan() {
  let root = temp_root("burst");
  write_game(&root, "data/mod/game", "initial", "Initial");
  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "en_us");
  let runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
  let start = Instant::now();
  let initial = service.scan_sequence;
  let accepted = (0..100)
    .filter(|_| service.request_rescan(&runtime))
    .count();
  println!(
    "notifications=100 accepted={accepted} rejected={} submitted={} elapsed={:?}",
    100 - accepted,
    service.scan_sequence - initial,
    start.elapsed()
  );
  assert_eq!(service.scan_sequence - initial, 1);
  write_game(&root, "data/mod/game", "tail", "Tail");
  while !service.settled() {
    poll_async_package_events(&runtime, &mut service, &mut log);
    service.poll_rescan(&runtime);
    assert!(start.elapsed() < Duration::from_secs(10));
    std::thread::sleep(Duration::from_millis(2));
  }
  assert_eq!(service.scan_sequence - initial, 2);
  assert_eq!(service.total_count(), 2);
  println!(
    "merged=98 submitted=2 published=2 trailing=1 settled={:?}",
    start.elapsed()
  );
  std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn request_rescan_replaces_snapshot() {
  let root = temp_root("rescan");
  write_game(&root, "data/mod/game", "first", "First");

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "en_us");
  assert_eq!(service.mod_games()[0].mod_id, "first");
  let first_revision = service.snapshot_revision();
  assert!(first_revision > 0);

  std::fs::remove_dir_all(root.join("data/mod/game/first")).unwrap();
  write_game(&root, "data/mod/game", "second", "Second");
  let runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
  assert!(service.request_rescan(&runtime));

  for _ in 0..100 {
    let _ = poll_async_package_events(&runtime, &mut service, &mut log);
    if service
      .mod_games()
      .first()
      .map(|entry| entry.mod_id.as_str())
      == Some("second")
    {
      assert!(service.snapshot_revision() > first_revision);
      let _ = std::fs::remove_dir_all(root);
      return;
    }
    std::thread::sleep(std::time::Duration::from_millis(10));
  }
  panic!("rescan did not replace package snapshot");
}

#[test]
fn request_rescan_emits_started_progress_and_finished_events() {
  let root = temp_root("rescan_progress");
  write_game(&root, "data/mod/game", "first", "First");
  write_screensaver(&root, "data/mod/screensaver", "screen", "Screen");

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "en_us");
  let runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
  assert!(service.request_rescan(&runtime));

  let mut events = Vec::new();
  for _ in 0..100 {
    events.extend(poll_async_package_events(&runtime, &mut service, &mut log));
    if events
      .iter()
      .any(|event| matches!(event, PackageEvent::ScanFinished { .. }))
    {
      break;
    }
    std::thread::sleep(std::time::Duration::from_millis(10));
  }

  assert!(matches!(
    events.first(),
    Some(PackageEvent::ScanStarted { total: 2 })
  ));
  assert!(events.iter().any(|event| matches!(
    event,
    PackageEvent::ScanProgress { scanned, total: 2 } if *scanned <= 2
  )));
  assert!(
    events
      .iter()
      .any(|event| matches!(event, PackageEvent::ScanFinished { total: 2, .. }))
  );

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn package_watcher_reloads_created_actions_resources_and_repaired_packages() {
  let root = temp_root("watch_recovery");
  write_game(&root, "data/mod/game", "watch_recovery", "Initial");
  let package_dir = root.join("data/mod/game/watch_recovery");
  let actions_path = package_dir.join("actions.json");
  std::fs::remove_file(&actions_path).unwrap();
  std::fs::create_dir_all(package_dir.join("assets/ui")).unwrap();
  write_package_language(
    &root,
    "data/mod/game",
    "watch_recovery",
    "en_us",
    "display.json",
    r#"{"watch.title":"Before"}"#,
  );
  let display_json = r#"{"title":{"type":"i18n","key":"watch.title","callback":"Callback"},"description":"Description","author":"Tester","icon":{"type":"text","path":"ui/icon.txt"}}"#;
  let display_path = package_dir.join("display.json");
  std::fs::write(&display_path, display_json).unwrap();
  let icon_path = package_dir.join("assets/ui/icon.txt");
  std::fs::write(&icon_path, "before").unwrap();

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "en_us");
  assert_eq!(service.games()[0].display.title, "Before");
  assert!(matches!(
    &service.games()[0].display.icon,
    PackageAsset::Text { lines, .. } if lines.iter().any(|line| line.contains("before"))
  ));

  let mut runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
  assert!(service.start_watcher(&mut runtime));
  std::thread::sleep(Duration::from_millis(150));

  std::fs::write(&icon_path, "updated").unwrap();
  assert!(matches!(
    wait_for_watcher_scan(&runtime, &mut service, &mut log, "resource update"),
    PackageEvent::ScanFinished { errors: 0, .. }
  ));
  assert!(matches!(
    &service.games()[0].display.icon,
    PackageAsset::Text { lines, .. } if lines.iter().any(|line| line.contains("updated"))
  ));

  std::fs::write(
    &actions_path,
    r#"{"move_left":{"description":"Move left","keys":[["a"]]}}"#,
  )
  .unwrap();
  assert!(matches!(
    wait_for_watcher_scan(&runtime, &mut service, &mut log, "actions creation"),
    PackageEvent::ScanFinished { errors: 0, .. }
  ));
  assert!(
    service.games()[0]
      .game
      .as_ref()
      .unwrap()
      .actions
      .contains_key("move_left")
  );

  std::fs::write(&display_path, "{").unwrap();
  assert!(matches!(
    wait_for_watcher_scan(&runtime, &mut service, &mut log, "invalid config write"),
    PackageEvent::ScanFinished { errors: 1, .. }
  ));
  assert!(service.games().is_empty());

  std::fs::write(&display_path, display_json).unwrap();
  assert!(matches!(
    wait_for_watcher_scan(&runtime, &mut service, &mut log, "config repair"),
    PackageEvent::ScanFinished { errors: 0, .. }
  ));
  assert_eq!(service.games()[0].display.title, "Before");

  write_package_language(
    &root,
    "data/mod/game",
    "watch_recovery",
    "en_us",
    "display.json",
    r#"{"watch.title":"After"}"#,
  );
  assert!(matches!(
    wait_for_watcher_scan(&runtime, &mut service, &mut log, "language resource update"),
    PackageEvent::ScanFinished { errors: 0, .. }
  ));
  assert_eq!(service.games()[0].display.title, "After");

  drop(runtime);
  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn package_watcher_recovers_missing_and_rebuilt_language_directories() {
  let root = temp_root("watch_language_directories");
  write_game(&root, "data/mod/game", "language_watch", "Initial");
  let dir = root.join("data/mod/game/language_watch");
  std::fs::write(
      dir.join("display.json"),
      r#"{"title":{"type":"i18n","key":"title","callback":"Callback"},"description":"Description","author":"Tester"}"#,
    )
    .unwrap();
  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "zh_cn");
  assert_eq!(service.games()[0].display.title, "Callback");
  let mut runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
  assert!(service.start_watcher(&mut runtime));
  std::thread::sleep(Duration::from_millis(150));

  let english_path = dir.join("assets/language/en_us/package/display.json");
  std::fs::create_dir_all(english_path.parent().unwrap()).unwrap();
  std::fs::write(&english_path, r#"{"title":"English"}"#).unwrap();
  wait_for_watcher_scan(
    &runtime,
    &mut service,
    &mut log,
    "missing ancestor creation",
  );
  assert_eq!(service.games()[0].display.title, "English");

  let language_dir = dir.join("assets/language/zh_cn");
  std::fs::create_dir(&language_dir).unwrap();
  wait_for_watcher_scan(
    &runtime,
    &mut service,
    &mut log,
    "language directory creation",
  );
  let translations = language_dir.join("package");
  std::fs::create_dir(&translations).unwrap();
  wait_for_watcher_scan(
    &runtime,
    &mut service,
    &mut log,
    "translation directory creation",
  );
  let title_path = translations.join("display.json");
  std::fs::write(&title_path, r#"{"title":"Current"}"#).unwrap();
  wait_for_watcher_scan(
    &runtime,
    &mut service,
    &mut log,
    "translation file creation",
  );
  assert_eq!(service.games()[0].display.title, "Current");

  std::fs::remove_file(&title_path).unwrap();
  wait_for_watcher_scan(&runtime, &mut service, &mut log, "translation file removal");
  assert_eq!(service.games()[0].display.title, "English");
  std::fs::remove_dir(&translations).unwrap();
  wait_for_watcher_scan(
    &runtime,
    &mut service,
    &mut log,
    "translation directory removal",
  );
  std::fs::create_dir(&translations).unwrap();
  std::fs::write(&title_path, r#"{"title":"Rebuilt"}"#).unwrap();
  wait_for_watcher_scan(
    &runtime,
    &mut service,
    &mut log,
    "translation directory rebuild",
  );
  assert_eq!(service.games()[0].display.title, "Rebuilt");

  let replacement = translations.join("replacement.tmp");
  std::fs::write(&replacement, r#"{"title":"Replaced"}"#).unwrap();
  std::fs::rename(&replacement, &title_path).unwrap();
  wait_for_watcher_scan(
    &runtime,
    &mut service,
    &mut log,
    "translation file replacement",
  );
  assert_eq!(service.games()[0].display.title, "Replaced");

  let old_dir = language_dir.join("old_package");
  std::fs::rename(&translations, &old_dir).unwrap();
  std::fs::create_dir(&translations).unwrap();
  std::fs::write(&title_path, r#"{"title":"New directory"}"#).unwrap();
  wait_for_watcher_scan(&runtime, &mut service, &mut log, "directory replacement");
  assert_eq!(service.games()[0].display.title, "New directory");
  std::fs::write(&title_path, r#"{"title":"Still watched"}"#).unwrap();
  wait_for_watcher_scan(&runtime, &mut service, &mut log, "rebuilt directory update");
  assert_eq!(service.games()[0].display.title, "Still watched");

  drop(runtime);
  std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn older_scan_events_and_completion_are_ignored_after_newer_failed_scan() {
  let root = temp_root("scan_sequence");
  let mut service = PackageService::new();
  service.configure_scan(&root, "en_us", MISSING);
  let runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
  let mut log = LogService::new();

  assert!(service.request_rescan(&runtime));
  let older_sequence = service.scan_sequence;
  assert!(service.request_rescan_for_language(&runtime, "zh_cn", MISSING));
  assert_eq!(service.scan_sequence, older_sequence);
  assert!(
    service
      .handle_async_event(
        PackageAsyncEvent::SnapshotReady {
          sequence: older_sequence,
          snapshot: PackageSnapshot::default(),
          finished: scan_finished_event(&ScanReport {
            snapshot: PackageSnapshot::default(),
            events: vec![],
            errors: 0,
            duplicates: 0,
            watched_files: vec![]
          }),
          watched_files: vec![]
        },
        &mut log
      )
      .is_none()
  );
  service.poll_rescan(&runtime);
  let latest_sequence = service.scan_sequence;
  assert!(latest_sequence > older_sequence);
  assert_eq!(service.last_scan.as_ref().unwrap().language_code, "zh_cn");

  let diagnostic = PackageDiagnostic {
    code: "invalid_config".to_string(),
    relative_package_path: "data/mod/game/broken/package.json".to_string(),
    field_path: "id".to_string(),
    line: Some(2),
    column: Some(3),
    reason: "invalid package id".to_string(),
  };
  assert!(matches!(
    service.handle_async_event(
      PackageAsyncEvent::ScanEvent {
        sequence: latest_sequence,
        event: PackageEvent::Diagnostic {
          package_id: None,
          diagnostic: diagnostic.clone(),
        },
      },
      &mut log,
    ),
    Some(PackageEvent::Diagnostic { diagnostic: accepted, .. }) if accepted == diagnostic
  ));

  let revision_before_latest_completion = service.snapshot_revision();
  assert!(matches!(
    service.handle_async_event(
      PackageAsyncEvent::SnapshotReady {
        sequence: latest_sequence,
        snapshot: PackageSnapshot::default(),
        finished: PackageEvent::ScanFinished {
          total: 0,
          games: 0,
          screensavers: 0,
          errors: 1,
          duplicates: 0,
        },
        watched_files: Vec::new(),
      },
      &mut log,
    ),
    Some(PackageEvent::ScanFinished { errors: 1, .. })
  ));
  let revision_after_latest_completion = service.snapshot_revision();
  assert!(revision_after_latest_completion > revision_before_latest_completion);

  assert!(
    service
      .handle_async_event(
        PackageAsyncEvent::ScanEvent {
          sequence: older_sequence,
          event: PackageEvent::ScanProgress {
            scanned: 1,
            total: 1,
          },
        },
        &mut log,
      )
      .is_none()
  );
  assert!(
    service
      .handle_async_event(
        PackageAsyncEvent::ScanEvent {
          sequence: older_sequence,
          event: PackageEvent::Diagnostic {
            package_id: None,
            diagnostic,
          },
        },
        &mut log,
      )
      .is_none()
  );
  assert!(
    service
      .handle_async_event(
        PackageAsyncEvent::SnapshotReady {
          sequence: older_sequence,
          snapshot: PackageSnapshot::default(),
          finished: PackageEvent::ScanFinished {
            total: 0,
            games: 0,
            screensavers: 0,
            errors: 0,
            duplicates: 0,
          },
          watched_files: Vec::new(),
        },
        &mut log,
      )
      .is_none()
  );
  assert_eq!(
    service.snapshot_revision(),
    revision_after_latest_completion
  );

  drop(runtime);
  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn package_json_only_mod_package_is_scanned() {
  let root = temp_root("manifest_only");
  write_game_manifest_only(&root, "data/mod/game", "manifest_only", "Manifest Only");

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "en_us");

  let games = service.mod_games();
  assert_eq!(games.len(), 1);
  assert_eq!(games[0].mod_id, "manifest_only");
  assert_eq!(service.games()[0].entry, "main.lua");

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn exact_lookup_and_entry_resolution_use_package_identity() {
  let root = temp_root("lua_entry");
  write_game(&root, "scripts/game", "official_id", "Official");
  write_game(&root, "data/mod/game", "mod_id", "Mod");

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "en_us");

  let official = service
    .find_game(&PackageSource::Official, "official_id")
    .unwrap();
  let modified = service.find_game(&PackageSource::Mod, "mod_id").unwrap();
  assert!(
    service
      .find_game(&PackageSource::Mod, "official_id")
      .is_none()
  );
  assert_ne!(official.path, modified.path);
  assert!(
    service
      .resolve_entry_path(&official)
      .unwrap()
      .ends_with("scripts/main.lua")
  );
  assert!(
    service
      .resolve_entry_path(&modified)
      .unwrap()
      .ends_with("scripts/main.lua")
  );

  std::fs::remove_file(modified.path.join("scripts/main.lua")).unwrap();
  assert!(service.resolve_entry_path(&modified).is_err());
  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn package_list_entry_carries_game_action_keys() {
  let root = temp_root("entry_action_keys");
  write_game(&root, "data/mod/game", "action_keys", "Move Game");
  let dir = root.join("data/mod/game/action_keys");
  std::fs::write(
    dir.join("display.json"),
    r#"{"title":"f%{key:move_up} Move","description":"Description","author":"Tester"}"#,
  )
  .unwrap();
  std::fs::write(
      dir.join("actions.json"),
      r#"{"move_up":{"description":"Move up","keys":[["w"],["up"]],"lock":true},"move_down":{"description":"Move down","keys":[["s"],["down"]]}}"#,
    )
    .unwrap();

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "en_us");

  assert!(service.games()[0].game.as_ref().unwrap().actions["move_up"].lock);
  let entry = service.mod_games().remove(0);
  assert_eq!(
    entry.key_actions.get("move_up"),
    Some(&vec![vec!["w".to_string()], vec!["up".to_string()]])
  );
  service.set_user_game_key_actions(BTreeMap::from([(
    PackageId::new(PackageSource::Mod, PackageType::Game, "action_keys")
      .unwrap()
      .storage_key(),
    BTreeMap::from([
      ("move_up".into(), vec![vec!["k".into()]]),
      ("move_down".into(), vec![vec!["j".into()]]),
      ("unknown_action".into(), vec![vec!["x".into()]]),
    ]),
  )]));
  let entry = service.mod_games().remove(0);
  assert_eq!(
    entry.key_actions["move_up"],
    vec![vec!["w".to_string()], vec!["up".to_string()]]
  );
  assert_eq!(entry.key_actions["move_down"], vec![vec!["j".to_string()]]);
  assert!(!entry.key_actions.contains_key("unknown_action"));
  assert_eq!(
    entry.key_default_actions["move_up"],
    vec![vec!["w".to_string()], vec!["up".to_string()]]
  );
  assert_eq!(
    entry.key_default_actions["move_down"],
    vec![vec!["s".to_string()], vec!["down".to_string()]]
  );

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn game_action_may_define_no_keys() {
  let root = temp_root("empty_action_keys");
  write_game(&root, "data/mod/game", "empty_action_keys", "Empty Action");
  let dir = root.join("data/mod/game/empty_action_keys");
  std::fs::write(
    dir.join("actions.json"),
    r#"{"optional":{"description":"Optional","keys":[]}}"#,
  )
  .unwrap();

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "en_us");

  assert!(
    service.games()[0].game.as_ref().unwrap().actions["optional"]
      .keys
      .is_empty()
  );
  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn package_i18n_fields_are_resolved_during_scan() {
  let root = temp_root("i18n_fields");
  write_game_manifest_only(&root, "data/mod/game", "i18n_game", "Title");
  let dir = root.join("data/mod/game/i18n_game");
  std::fs::write(
    dir.join("package.json"),
    r#"{
        "mod_id":"i18n_game",
        "manifest_version":[1],
        "type":"game",
        "version":{"type":"i18n","key":"shared","callback":"1.0.0"},
        "version_code":1,
        "api_version":"1.0"
      }"#,
  )
  .unwrap();
  std::fs::write(
    dir.join("display.json"),
    r#"{
        "title":{"type":"i18n","key":"shared","callback":"Title"},
        "description":{"type":"i18n","key":"description","callback":"Description"},
        "author":{"type":"i18n","key":"author","callback":"Author"}
      }"#,
  )
  .unwrap();
  std::fs::write(
      dir.join("game.json"),
      r#"{
        "name":{"type":"i18n","key":"shared","callback":"Game"},
        "detail":{"type":"i18n","key":"detail","callback":"Detail"},
        "command":"i18n_game","entry":"ui/init","min_width":1,"min_height":1,
        "target_fps":60,"language":["zh_cn"],
        "best_score":{"enable":true,"empty_text":{"type":"i18n","key":"best_score.empty","callback":"Empty"}}
      }"#,
    )
    .unwrap();
  std::fs::write(
      dir.join("actions.json"),
      r#"{"move_up":{"description":{"type":"i18n","key":"shared","callback":"Move"},"keys":[["w"]]}}"#,
    )
    .unwrap();
  std::fs::create_dir_all(root.join("data/mod/game/i18n_game/scripts/ui")).unwrap();
  std::fs::write(
    root.join("data/mod/game/i18n_game/scripts/ui/init.lua"),
    "-- test",
  )
  .unwrap();
  // Reuse one key across files to verify that each manifest has its own namespace.
  for (file, json) in [
    ("package.json", r#"{"shared":"版本一"}"#),
    (
      "display.json",
      r#"{"shared":"中文标题","description":"多级简介","author":"作者"}"#,
    ),
    (
      "game.json",
      r#"{"shared":"游戏名","detail":"游戏详情","best_score.empty":"无记录"}"#,
    ),
    ("actions.json", r#"{"shared":"上移"}"#),
  ] {
    write_package_language(&root, "data/mod/game", "i18n_game", "zh_cn", file, json);
  }

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "zh_cn");

  let game = service.games().remove(0);
  let game_config = game.game.as_ref().unwrap();
  assert_eq!(game.entry, "ui/init.lua");
  assert_eq!(game.version, "版本一");
  assert_eq!(game.display.title, "中文标题");
  assert_eq!(game.display.description, "多级简介");
  assert_eq!(game.display.author, "作者");
  assert_eq!(game_config.name, "游戏名");
  assert_eq!(game_config.detail, "游戏详情");
  assert_eq!(game_config.score.as_ref().unwrap().empty_text, "无记录");
  assert_eq!(game_config.actions["move_up"].description, "上移");
  assert!(!game_config.actions["move_up"].lock);
  assert_eq!(package_list_entry(game).game_name, "游戏名");

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn package_text_rejects_a_custom_i18n_path() {
  let root = temp_root("i18n_dot_path");
  write_game(&root, "data/mod/game", "i18n_dot_game", "Dot Path Game");
  std::fs::write(
      root.join("data/mod/game/i18n_dot_game/display.json"),
      r#"{"title":{"type":"i18n","path":"nested.json","key":"title","callback":"Title"},"description":"Description","author":"Tester"}"#,
    )
    .unwrap();

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "zh_cn");

  assert!(service.games().is_empty());

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn package_i18n_falls_back_to_en_us_then_missing_template() {
  let root = temp_root("i18n_fallback");
  write_game_manifest_only(&root, "data/mod/game", "fallback_game", "Fallback Title");
  write_package_language(
    &root,
    "data/mod/game",
    "fallback_game",
    "en_us",
    "display.json",
    r#"{"title":"English Title"}"#,
  );
  std::fs::write(
      root.join("data/mod/game/fallback_game/display.json"),
      r#"{"title":{"type":"i18n","key":"title","callback":"Fallback Title"},"description":"Description","author":{"type":"i18n","key":"author","callback":"Fallback Author"}}"#,
    )
    .unwrap();

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "zh_cn");

  let game = service.games().remove(0);
  assert_eq!(game.display.title, "English Title");
  assert_eq!(game.display.author, "Fallback Author");

  let dir = root.join("data/mod/game/fallback_game");
  std::fs::create_dir_all(dir.join("assets/language/zh_cn/package")).unwrap();
  std::fs::write(
    dir.join("assets/language/zh_cn/package.json"),
    r#"{"title":"Legacy title"}"#,
  )
  .unwrap();
  std::fs::write(
    dir.join("assets/language/zh_cn/package/game.json"),
    r#"{"title":"Wrong manifest title"}"#,
  )
  .unwrap();
  let title_path = dir.join("assets/language/zh_cn/package/display.json");
  for invalid in ["{", r#"{"title":12}"#, r#"{"other":"Missing title"}"#] {
    std::fs::write(&title_path, invalid).unwrap();
    scan(&mut service, &root, &mut log, "zh_cn");
    assert_eq!(service.games()[0].display.title, "English Title");
  }
  std::fs::write(&title_path, r#"{"title":"Current title"}"#).unwrap();
  scan(&mut service, &root, &mut log, "zh_cn");
  assert_eq!(service.games()[0].display.title, "Current title");
  std::fs::remove_file(title_path).unwrap();
  std::fs::remove_file(dir.join("assets/language/en_us/package/display.json")).unwrap();
  scan(&mut service, &root, &mut log, "zh_cn");
  assert_eq!(service.games()[0].display.title, "Fallback Title");

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn screensaver_i18n_name_is_resolved() {
  let root = temp_root("screensaver_i18n");
  write_screensaver(&root, "data/mod/screensaver", "screen_i18n", "Screen Title");
  let screen_json = root.join("data/mod/screensaver/screen_i18n/screensaver.json");
  let content = std::fs::read_to_string(&screen_json).unwrap().replace(
    r#""name":"Screen Title""#,
    r#""name":{"type":"i18n","key":"name","callback":"Screen Title"}"#,
  );
  std::fs::write(screen_json, content).unwrap();
  write_package_language(
    &root,
    "data/mod/screensaver",
    "screen_i18n",
    "zh_cn",
    "screensaver.json",
    r#"{"name":"屏保名"}"#,
  );

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "zh_cn");

  assert_eq!(
    service.screensavers()[0].screensaver.as_ref().unwrap().name,
    "屏保名"
  );

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn removed_screensaver_mouse_flag_is_rejected() {
  let root = temp_root("screensaver_mouse");
  write_screensaver(
    &root,
    "data/mod/screensaver",
    "mouse_screen",
    "Mouse Screen",
  );
  let screen_json = root.join("data/mod/screensaver/mouse_screen/screensaver.json");
  let content = std::fs::read_to_string(&screen_json).unwrap().replace(
    r#""entry":"main","command":"screen""#,
    r#""entry":"main","mouse":true,"command":"screen""#,
  );
  std::fs::write(screen_json, content).unwrap();

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "en_us");

  assert!(service.mod_screensavers().is_empty());

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn game_truecolor_flag_reaches_list_entry() {
  let root = temp_root("game_truecolor");
  write_game(&root, "data/mod/game", "flag_game", "Flag Game");
  let game_json = root.join("data/mod/game/flag_game/game.json");
  let content = std::fs::read_to_string(&game_json)
    .unwrap()
    .replace(r#""target_fps":60"#, r#""target_fps":60,"truecolor":true"#);
  std::fs::write(game_json, content).unwrap();

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "en_us");

  let entry = service.mod_games().remove(0);
  assert!(entry.truecolor_required);

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn screensaver_target_fps_uses_the_game_package_validation() {
  let root = temp_root("screensaver_fps");
  let request = ScanRequest {
    sequence: 0,
    root: root.clone(),
    language_code: "en_us".to_owned(),
    missing_template: MISSING.to_owned(),
  };
  write_screensaver(&root, "data/mod/screensaver", "fps_screen", "Screen");
  let directory = root.join("data/mod/screensaver/fps_screen");
  let path = directory.join("screensaver.json");
  let read = || {
    read_package(
      &directory,
      "fps_screen",
      &PackageType::Screensaver,
      &PackageSource::Mod,
      &request,
    )
  };
  assert_eq!(read().unwrap().screensaver.unwrap().target_fps, None);
  let base: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
  for rate in [30, 60, 120] {
    let mut config = base.clone();
    config["target_fps"] = rate.into();
    std::fs::write(&path, serde_json::to_vec(&config).unwrap()).unwrap();
    let package = read().unwrap();
    assert_eq!(package.screensaver.as_ref().unwrap().target_fps, Some(rate));
    validate_loaded_package(&package).unwrap();
  }
  let mut config = base;
  config["target_fps"] = 24.into();
  std::fs::write(path, serde_json::to_vec(&config).unwrap()).unwrap();
  let error = read().unwrap_err();
  let diagnostics = error.into_diagnostics("data/mod/screensaver/fps_screen/package.json".into());
  assert!(diagnostics.iter().any(|diagnostic| {
    diagnostic.field_path == "target_fps"
      && diagnostic
        .relative_package_path
        .ends_with("/screensaver.json")
  }));
  std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn game_target_fps_stays_optional_and_invalid_values_name_game_config() {
  let root = temp_root("game_target_fps");
  let request = ScanRequest {
    sequence: 0,
    root: root.clone(),
    language_code: "en_us".to_string(),
    missing_template: MISSING.to_string(),
  };

  write_game(&root, "data/mod/game", "fps_default", "Default FPS");
  let default_dir = root.join("data/mod/game/fps_default");
  let default_game_json = default_dir.join("game.json");
  let content = std::fs::read_to_string(&default_game_json)
    .unwrap()
    .replace(r#""target_fps":60,"#, "");
  std::fs::write(default_game_json, content).unwrap();
  let package = read_package(
    &default_dir,
    "fps_default",
    &PackageType::Game,
    &PackageSource::Mod,
    &request,
  )
  .unwrap();
  assert_eq!(package.game.unwrap().target_fps, None);

  write_game(&root, "data/mod/game", "fps_explicit", "Explicit FPS");
  let explicit = read_package(
    &root.join("data/mod/game/fps_explicit"),
    "fps_explicit",
    &PackageType::Game,
    &PackageSource::Mod,
    &request,
  )
  .unwrap();
  assert_eq!(explicit.game.unwrap().target_fps, Some(60));

  write_game(&root, "data/mod/game", "fps_invalid", "Invalid FPS");
  let invalid_dir = root.join("data/mod/game/fps_invalid");
  let invalid_game_json = invalid_dir.join("game.json");
  let content = std::fs::read_to_string(&invalid_game_json)
    .unwrap()
    .replace(r#""target_fps":60"#, r#""target_fps":45"#);
  std::fs::write(invalid_game_json, content).unwrap();
  let error = read_package(
    &invalid_dir,
    "fps_invalid",
    &PackageType::Game,
    &PackageSource::Mod,
    &request,
  )
  .unwrap_err();
  let diagnostics = error.into_diagnostics("data/mod/game/fps_invalid/package.json".to_string());
  assert!(diagnostics.iter().any(|diagnostic| {
    diagnostic.field_path == "target_fps"
      && diagnostic.relative_package_path == "data/mod/game/fps_invalid/game.json"
  }));

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn removed_high_privilege_game_field_is_rejected() {
  let root = temp_root("removed_high_privilege_field");
  write_game(
    &root,
    "data/mod/game",
    "removed_field_game",
    "Removed Field Game",
  );
  let game_json = root.join("data/mod/game/removed_field_game/game.json");
  let content = std::fs::read_to_string(&game_json).unwrap().replace(
    r#""target_fps":60"#,
    r#""target_fps":60,"high_privilege":true"#,
  );
  std::fs::write(game_json, content).unwrap();

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "en_us");

  assert!(service.mod_games().is_empty());
  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn removed_game_write_field_is_rejected() {
  let root = temp_root("removed_write_field");
  write_game(
    &root,
    "data/mod/game",
    "removed_field_game",
    "Removed Field Game",
  );
  let game_json = root.join("data/mod/game/removed_field_game/game.json");
  let content = std::fs::read_to_string(&game_json)
    .unwrap()
    .replace(r#""target_fps":60"#, r#""target_fps":60,"write":true"#);
  std::fs::write(game_json, content).unwrap();

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "en_us");

  assert!(service.mod_games().is_empty());

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn screensaver_truecolor_command_and_i18n_name_are_scanned() {
  let root = temp_root("screensaver_flags");
  write_screensaver(&root, "data/mod/screensaver", "flag_screen", "Flag Screen");
  let screen_json = root.join("data/mod/screensaver/flag_screen/screensaver.json");
  let content = std::fs::read_to_string(&screen_json)
    .unwrap()
    .replace(
      r#""name":"Flag Screen""#,
      r#""name":{"type":"i18n","key":"screen.name","callback":"Flag Screen"},"truecolor":true"#,
    )
    .replace(r#""command":"screen""#, r#""command":"flag-screen""#);
  std::fs::write(screen_json, content).unwrap();
  write_package_language(
    &root,
    "data/mod/screensaver",
    "flag_screen",
    "zh_cn",
    "screensaver.json",
    r#"{"screen.name":"旗标屏保"}"#,
  );

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "zh_cn");

  let screen = service.screensavers().remove(0);
  let config = screen.screensaver.as_ref().unwrap();
  assert_eq!(config.name, "旗标屏保");
  assert!(config.truecolor);
  assert_eq!(config.command, "flag-screen");

  let entry = service.mod_screensavers().remove(0);
  assert!(!entry.mouse_required);
  assert!(entry.truecolor_required);

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn display_assets_parse_new_image_and_text_structure() {
  let root = temp_root("display_assets");
  write_game_manifest_only(&root, "data/mod/game", "asset_game", "Asset Game");
  let dir = root.join("data/mod/game/asset_game");
  std::fs::create_dir_all(dir.join("assets/ui")).unwrap();
  std::fs::copy(
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../README-i18n/image/logo.png"),
    dir.join("assets/ui/icon.png"),
  )
  .unwrap();
  std::fs::write(dir.join("assets/ui/icon.txt"), "abc\n一二三四五\nx").unwrap();
  std::fs::write(
    dir.join("assets/ui/banner.txt"),
    [
      "line00", "line01", "line02", "line03", "line04", "line05", "line06", "line07", "line08",
      "line09", "line10",
    ]
    .join("\n"),
  )
  .unwrap();

  std::fs::write(
      dir.join("display.json"),
      r#"{"title":"Asset Game","description":"Description","author":"Tester","icon":{"type":"image","path":"ui/icon.png","block":"mix_block"},"banner":{"type":"text","path":"ui/banner.txt","block":"unknown-but-ignored"}}"#,
    )
    .unwrap();

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "en_us");

  let game = service.games().remove(0);
  assert_eq!(
    game.display.icon,
    PackageAsset::Image {
      path: "ui/icon.png".to_string(),
      mode: PackageImageMode::MixBlock,
    }
  );
  let PackageAsset::Text { path, lines } = game.display.banner else {
    panic!("banner should be parsed as text asset");
  };
  assert_eq!(path, "ui/banner.txt");
  assert_eq!(lines.len(), 14);
  assert_eq!(lines[0].trim_end(), "");
  assert_eq!(lines[1].trim_end(), "");
  assert_eq!(lines[2].trim(), "line00");
  assert_eq!(lines[12].trim(), "line10");
  assert!(
    lines
      .iter()
      .all(|line| UnicodeWidthStr::width(line.as_str()) == 60)
  );

  let entry = service.mod_games().remove(0);
  let icon_path = entry.icon_path.unwrap();
  assert!(Path::new(&icon_path).ends_with(Path::new("assets").join("ui").join("icon.png")));

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn display_image_without_block_uses_half_block_mode() {
  let root = temp_root("display_image_default_mode");
  write_game(&root, "data/mod/game", "default_mode", "Default Mode");
  let dir = root.join("data/mod/game/default_mode");
  std::fs::create_dir_all(dir.join("assets/ui")).unwrap();
  std::fs::copy(
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../README-i18n/image/logo.png"),
    dir.join("assets/ui/icon.png"),
  )
  .unwrap();
  std::fs::write(
      dir.join("display.json"),
      r#"{"title":"Default Mode","description":"Description","author":"Tester","icon":{"type":"image","path":"ui/icon.png"}}"#,
    )
    .unwrap();

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "en_us");

  assert_eq!(
    service.games()[0].display.icon,
    PackageAsset::Image {
      path: "ui/icon.png".to_string(),
      mode: PackageImageMode::HalfBlock,
    }
  );
  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn text_asset_normalizes_icon_to_four_lines_and_eight_columns() {
  let lines = normalize_asset_text("abcdefghi\n中中中中中\nx", AssetShape::Icon);
  assert_eq!(lines.len(), 4);
  assert!(
    lines
      .iter()
      .all(|line| UnicodeWidthStr::width(line.as_str()) == 8)
  );
  assert_eq!(lines[0], "        ");
  assert_eq!(lines[1], "abcdefghi".chars().take(8).collect::<String>());
  assert_eq!(lines[2], "中中中中");
  assert_eq!(lines[3], "    x   ");
}

#[test]
fn rich_text_asset_lines_are_preserved_for_ui_clipping() {
  let rich_line = "f%<fg:red>RICH</fg> + plain text that is longer than the icon width";
  let lines = normalize_asset_text(&format!("{rich_line}\nx"), AssetShape::Icon);

  assert_eq!(lines.len(), 4);
  assert_eq!(lines[1], rich_line);
  assert_eq!(lines[2], "    x   ");
}

#[test]
fn package_watcher_tracks_all_config_files_across_file_mutations() {
  use notify::event::{CreateKind, DataChange, ModifyKind, RemoveKind};

  let root = PathBuf::from("root/data/mod/game");
  let roots = vec![root.clone()];
  let package_dir = root.join("alpha");
  let config_files = [
    "package.json",
    "display.json",
    "game.json",
    "screensaver.json",
    "actions.json",
  ];

  for name in config_files {
    assert_eq!(
      watched_package_dir(&roots, &package_dir.join(name)),
      Some(package_dir.clone()),
      "expected {name} to schedule its package for rescanning"
    );
    assert_eq!(
      watched_package_dir(&roots, &package_dir.join("nested").join(name)),
      None,
      "nested {name} is not a package config"
    );
  }

  assert_eq!(
    watched_package_dir(&roots, &root.join("alpha")),
    Some(root.join("alpha"))
  );
  assert_eq!(
    watched_package_dir(&roots, &root.join("alpha/nested")),
    None
  );
  assert_eq!(
    watched_package_dir(&roots, &root.join("alpha/readme.md")),
    None
  );

  let physical_temp_root = temp_root("watch_events");
  let physical_root = physical_temp_root.join("data/mod/game");
  let physical_package_dir = physical_root.join("alpha");
  std::fs::create_dir_all(&physical_package_dir).unwrap();
  let mut watcher =
    RecommendedWatcher::new(|_: notify::Result<Event>| {}, Config::default()).unwrap();
  let mut watched_dirs = HashSet::from([physical_root.clone(), physical_package_dir.clone()]);
  let mut pending = HashSet::new();
  let watched_files = HashMap::new();
  let runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
  let event_tx = runtime.task_emitter();
  let mutations = [
    EventKind::Create(CreateKind::File),
    EventKind::Modify(ModifyKind::Data(DataChange::Content)),
    EventKind::Remove(RemoveKind::File),
  ];
  for name in config_files {
    for kind in mutations {
      let event = Event::new(kind).add_path(physical_package_dir.join(name));
      queue_package_watch_event::<TestEvent>(
        &mut watcher,
        &mut watched_dirs,
        std::slice::from_ref(&physical_root),
        &watched_files,
        event,
        &event_tx,
        &mut pending,
      );
      assert!(pending.contains(&physical_package_dir), "{name}: {kind:?}");
      pending.clear();
    }
  }
  drop(watcher);
  let _ = std::fs::remove_dir_all(physical_temp_root);
}

#[test]
fn watched_resource_files_map_back_to_package_dir() {
  let root = PathBuf::from("root/data/mod/game");
  let roots = vec![root.clone()];
  let package_dir = root.join("alpha");
  let files = vec![
    package_dir.join("package.json"),
    package_dir.join("assets/ui/icon.txt"),
    package_dir.join("assets/language/zh_cn.json"),
    root.join("beta/assets/language/zh_cn/package/display.json"),
    root.join("package.json"),
  ];

  let watched = watched_file_package_dirs(&roots, files);

  assert_eq!(
    watched.get(&package_dir.join("assets/ui/icon.txt")),
    Some(&package_dir)
  );
  assert_eq!(
    watched.get(&package_dir.join("assets/language/zh_cn.json")),
    Some(&package_dir)
  );
  assert_eq!(
    watched.get(&root.join("beta/assets/language/zh_cn/package/display.json")),
    Some(&root.join("beta"))
  );
  assert!(!watched.contains_key(&root.join("package.json")));
}

#[test]
fn best_save_uses_its_own_resource_and_language_fallback() {
  let root = temp_root("best_save_text");
  write_game(&root, "data/mod/game", "best_text", "Game");
  let dir = root.join("data/mod/game/best_text");
  for (language, file, content) in [
    (
      "zh_cn",
      "best_string.json",
      r#"{"score":"f%最佳：{value:score} {value:rank}","rank":"金牌"}"#,
    ),
    (
      "en_us",
      "best_string.json",
      r#"{"score":"f%Best: {value:score} {value:rank}","only_en":"English"}"#,
    ),
    ("zh_cn", "package.json", r#"{"missing":"Wrong resource"}"#),
  ] {
    write_package_language(&root, "data/mod/game", "best_text", language, file, content);
  }
  let data = serde_json::json!({
    "best_string":{"type":"i18n","key":"score","callback":"f%Fallback: {value:score}"},
    "value":{
      "score":"42",
      "rank":{"type":"i18n","key":"rank","callback":"Gold"},
      "english":{"type":"i18n","key":"only_en","callback":"callback"},
      "missing":{"type":"i18n","key":"missing","callback":"fallback"},
      "literal":{"type":"text","text":"{value:score}<b>literal"}
    }
  });
  let mut service = PackageService::new();
  service.configure_scan(&root, "zh_cn", MISSING);
  let (text, values) = service.resolve_best_save(&dir, &data).unwrap();
  assert_eq!(text, "f%最佳：{value:score} {value:rank}");
  assert_eq!(values["rank"], "金牌");
  assert_eq!(values["english"], "English");
  assert_eq!(values["missing"], "fallback");
  assert_eq!(values["literal"], "{value:score}<b>literal");
  service.configure_scan(&root, "en_us", MISSING);
  let (text, values) = service.resolve_best_save(&dir, &data).unwrap();
  assert_eq!(text, "f%Best: {value:score} {value:rank}");
  assert_eq!(values["rank"], "Gold");
  assert_eq!(
    service
      .resolve_best_save(&dir, &serde_json::json!({"best_string":"---"}))
      .unwrap(),
    ("---".into(), HashMap::new())
  );
  std::fs::write(
    dir.join("assets/language/en_us/package/best_string.json"),
    "{",
  )
  .unwrap();
  let (text, _) = service.resolve_best_save(&dir, &data).unwrap();
  assert_eq!(text, "f%Fallback: {value:score}");
  std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn best_save_language_resource_is_watched_before_the_first_save() {
  let root = temp_root("best_save_watch");
  write_game(&root, "data/mod/game", "best_watch", "Game");
  let dir = root.join("data/mod/game/best_watch");
  let data = serde_json::json!({"best_string":{"type":"i18n","key":"score","callback":"Missing"}});
  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "zh_cn");
  assert_eq!(service.resolve_best_save(&dir, &data).unwrap().0, "Missing");
  let mut runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
  assert!(service.start_watcher(&mut runtime));
  std::thread::sleep(Duration::from_millis(150));
  let mut revision = service.snapshot_revision();
  for content in [r#"{"score":"Created"}"#, r#"{"score":"Updated"}"#] {
    write_package_language(
      &root,
      "data/mod/game",
      "best_watch",
      "zh_cn",
      "best_string.json",
      content,
    );
    wait_for_watcher_scan(
      &runtime,
      &mut service,
      &mut log,
      "best score language resource",
    );
    assert!(service.snapshot_revision() > revision);
    revision = service.snapshot_revision();
    let expected = serde_json::from_str::<serde_json::Value>(content).unwrap();
    assert_eq!(
      service.resolve_best_save(&dir, &data).unwrap().0,
      expected["score"].as_str().unwrap()
    );
  }
  std::fs::remove_file(dir.join("assets/language/zh_cn/package/best_string.json")).unwrap();
  wait_for_watcher_scan(
    &runtime,
    &mut service,
    &mut log,
    "best score language resource removal",
  );
  assert_eq!(service.resolve_best_save(&dir, &data).unwrap().0, "Missing");
  drop(runtime);
  std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn watcher_restores_a_recreated_entry_without_manifest_changes() {
  let root = temp_root("entry_repair");
  write_game(&root, "data/mod/game", "probe", "Probe");
  let entry = root.join("data/mod/game/probe/scripts/main.lua");
  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "en_us");
  let id = service.games()[0].id.clone();
  let mut runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
  assert!(service.start_watcher(&mut runtime));
  std::thread::sleep(Duration::from_millis(200));
  std::fs::remove_file(&entry).unwrap();
  wait_for_watcher_scan(&runtime, &mut service, &mut log, "entry removal");
  assert!(service.games().is_empty());
  std::fs::write(entry, "-- restored").unwrap();
  wait_for_watcher_scan(&runtime, &mut service, &mut log, "entry recovery");
  let mut reference = PackageService::new();
  scan(&mut reference, &root, &mut log, "en_us");
  assert_eq!(service.games()[0].id, id);
  assert_eq!(service.games().len(), reference.games().len());
  assert_eq!(reference.games()[0].id, id);
  drop(runtime);
  std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn scan_collects_manifest_asset_and_i18n_watch_files() {
  let root = temp_root("watch_files");
  write_game_manifest_only(&root, "data/mod/game", "watch_game", "Watch Game");
  let dir = root.join("data/mod/game/watch_game");
  std::fs::create_dir_all(dir.join("assets/ui")).unwrap();
  std::fs::write(dir.join("assets/ui/icon.txt"), "icon").unwrap();
  write_package_language(
    &root,
    "data/mod/game",
    "watch_game",
    "zh_cn",
    "display.json",
    r#"{"title":"监听标题"}"#,
  );
  let package_json = dir.join("package.json");
  std::fs::write(
      dir.join("display.json"),
      r#"{"title":{"type":"i18n","key":"title","callback":"Watch Game"},"description":"Description","author":"Tester","icon":{"type":"text","path":"ui/icon.txt"}}"#,
    )
    .unwrap();

  let request = ScanRequest {
    sequence: 0,
    root: root.clone(),
    language_code: "zh_cn".to_string(),
    missing_template: MISSING.to_string(),
  };
  let total = count_package_candidates(&request);
  let report = scan_all_packages(&request, &mut |_| {}, total);
  let files = report.watched_files;

  assert!(files.contains(&package_json));
  assert!(files.contains(&dir.join("display.json")));
  assert!(files.contains(&dir.join("game.json")));
  assert!(files.contains(&dir.join("actions.json")));
  assert!(files.contains(&dir.join("assets/language/zh_cn/package/best_string.json")));
  assert!(files.contains(&dir.join("assets/language/en_us/package/best_string.json")));
  assert!(files.contains(&dir.join("assets/ui/icon.txt")));
  assert!(files.contains(&dir.join("assets/language/zh_cn/package/display.json")));
  assert!(files.contains(&dir.join("assets/language/en_us/package/display.json")));

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn missing_assets_use_defaults_and_invalid_explicit_assets_reject_package() {
  let root = temp_root("default_assets");
  write_game_manifest_only(
    &root,
    "data/mod/game",
    "default_asset_game",
    "Default Asset Game",
  );
  let dir = root.join("data/mod/game/default_asset_game");
  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "en_us");

  let game = service.games().remove(0);
  let PackageAsset::Text { lines: icon, .. } = game.display.icon else {
    panic!("invalid icon should fall back to default text icon");
  };
  let PackageAsset::Text { lines: banner, .. } = game.display.banner else {
    panic!("missing banner should fall back to default text banner");
  };
  assert_eq!(icon, default_icon_lines());
  assert_eq!(banner.len(), 14);
  assert!(
    banner
      .iter()
      .all(|line| UnicodeWidthStr::width(line.as_str()) == 60)
  );
  assert!(service.mod_games()[0].icon_path.is_none());

  std::fs::write(
      dir.join("display.json"),
      r#"{"title":"Default Asset Game","description":"Description","author":"Tester","icon":{"type":"image","path":"bad/icon.gif"}}"#,
    )
    .unwrap();
  scan(&mut service, &root, &mut log, "en_us");
  assert!(service.games().is_empty());

  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn entry_allows_relative_scripts_path_only() {
  assert_eq!(resolve_entry(Path::new("."), "main").unwrap(), "main.lua");
  assert_eq!(
    resolve_entry(Path::new("."), "main.lua").unwrap(),
    "main.lua"
  );
  assert_eq!(
    resolve_entry(Path::new("."), "ui/init").unwrap(),
    "ui/init.lua"
  );
  assert_eq!(
    resolve_entry(Path::new("."), "ui/init.lua").unwrap(),
    "ui/init.lua"
  );
  assert!(resolve_entry(Path::new("."), "").is_err());
  assert!(resolve_entry(Path::new("."), "../main").is_err());
  assert!(resolve_entry(Path::new("."), "/main").is_err());
  assert!(resolve_entry(Path::new("."), r"..\main").is_err());
  assert!(resolve_entry(Path::new("."), r"C:\main").is_err());
}

#[test]
fn package_i18n_paths_reject_directory_traversal() {
  assert!(!safe_path_segment("../outside"));
  assert!(safe_asset_path("../outside.json").is_none());
  assert!(safe_asset_path(r"folder\..\title.json").is_none());
}

#[test]
fn package_file_resolution_stays_inside_assets() {
  let root = temp_root("asset_boundary");
  let package = root.join("package");
  std::fs::create_dir_all(package.join("assets/ui")).unwrap();
  std::fs::write(package.join("assets/ui/icon.txt"), "safe").unwrap();
  std::fs::write(root.join("outside.txt"), "outside").unwrap();

  assert!(resolve_package_file(&package, Path::new("assets"), Path::new("ui/icon.txt")).is_some());
  assert!(
    resolve_package_file(&package, Path::new("assets"), Path::new("../outside.txt")).is_none()
  );

  let link = package.join("assets/ui/outside.txt");
  if create_file_link(&root.join("outside.txt"), &link).is_ok() {
    assert!(
      resolve_package_file(&package, Path::new("assets"), Path::new("ui/outside.txt")).is_none()
    );
  }
  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn scripts_directory_link_cannot_escape_package() {
  let root = temp_root("scripts_link_boundary");
  write_game_manifest_only(&root, "data/mod/game", "linked_scripts", "Linked Scripts");
  let package = root.join("data/mod/game/linked_scripts");
  let outside = root.join("outside_scripts");
  std::fs::create_dir_all(&outside).unwrap();
  std::fs::write(outside.join("main.lua"), "-- outside").unwrap();
  std::fs::remove_dir_all(package.join("scripts")).unwrap();
  if create_dir_link(&outside, &package.join("scripts")).is_err() {
    let _ = std::fs::remove_dir_all(root);
    return;
  }

  let mut service = PackageService::new();
  let mut log = LogService::new();
  scan(&mut service, &root, &mut log, "en_us");
  assert!(service.games().is_empty());
  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn package_text_reads_are_size_limited() {
  let root = temp_root("read_limit");
  std::fs::create_dir_all(&root).unwrap();
  let path = root.join("large.txt");
  std::fs::write(&path, "12345").unwrap();
  assert_eq!(read_utf8_file_limited(&path, 5).unwrap(), "12345");
  assert!(read_utf8_file_limited(&path, 4).is_err());
  let _ = std::fs::remove_dir_all(root);
}
