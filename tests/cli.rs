//! Exercise the packaged executable from an unrelated directory using synthetic resources.

use std::{
  fs,
  path::{Path, PathBuf},
  process::{Command, Output, Stdio},
  time::{SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};
use tg_core_fault::ProcessExitCode;

struct Deployment {
  root: PathBuf,
  binary: PathBuf,
}

impl Deployment {
  fn new() -> Self {
    let nonce = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos();
    let root = std::env::temp_dir().join(format!("tg CLI 验证 {} {nonce}", std::process::id()));
    let binary = root.join(if cfg!(windows) { "tg.exe" } else { "tg" });
    for folder in [
      "assets/language/en_us/runtime",
      "scripts/game",
      "scripts/screensaver",
      "system",
    ] {
      fs::create_dir_all(root.join(folder)).unwrap();
    }
    fs::copy(env!("CARGO_BIN_EXE_tg"), &binary).unwrap();
    fs::write(
      root.join("assets/language/language_registry.json"),
      br#"[{"code":"en_us","name":"English","direction":"ltr"}]"#,
    )
    .unwrap();
    fs::write(
      root.join("assets/language/en_us/runtime/sample.json"),
      br#"{"title":"Sample"}"#,
    )
    .unwrap();
    Self { root, binary }
  }

  fn run(&self, arguments: &[&str], expected: u8) -> Output {
    let output = Command::new(&self.binary)
      .args(arguments)
      .current_dir(self.root.parent().unwrap())
      .stdin(Stdio::null())
      .output()
      .unwrap();
    assert_eq!(
      output.status.code(),
      Some(i32::from(expected)),
      "{arguments:?}: {} {}",
      String::from_utf8_lossy(&output.stdout),
      String::from_utf8_lossy(&output.stderr)
    );
    output
  }

  fn verify(&self, arguments: &[&str], expected: u8) -> Value {
    serde_json::from_slice(&self.run(arguments, expected).stdout).unwrap()
  }

  fn manifest(&self) -> Value {
    let mut files = [
      "assets",
      "scripts",
      "scripts/game",
      "scripts/screensaver",
      "system",
    ]
    .map(|path| json!({ "path": path, "required": true, "length": null, "sha256": null }))
    .to_vec();
    let executable = self.binary.file_name().unwrap().to_str().unwrap();
    for path in [
      executable,
      "assets/language/language_registry.json",
      "assets/language/en_us/runtime/sample.json",
    ] {
      let bytes = fs::read(self.root.join(path)).unwrap();
      let hash: String = ring::digest::digest(&ring::digest::SHA256, &bytes)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
      files.push(json!({ "path": path, "required": true, "length": bytes.len(), "sha256": hash }));
    }
    json!({
      "schema_version": 1,
      "host_version": tg_core_version::HOST_VERSION,
      "platform": std::env::consts::OS, "arch": std::env::consts::ARCH,
      "channel": option_env!("TG_BUILD_CHANNEL").unwrap_or("day"),
      "commit": option_env!("TG_BUILD_SHA").unwrap_or("0000000000000000000000000000000000000000"),
      "components": {},
      "files": files,
    })
  }

  fn write_json(&self, path: &str, value: &Value) {
    fs::write(self.root.join(path), serde_json::to_vec(value).unwrap()).unwrap();
  }

  fn package(&self, category: &str, kind: &str, id: &str, command: &str) {
    let path = format!("{category}/{kind}/{id}");
    fs::create_dir_all(self.root.join(&path).join("scripts")).unwrap();
    fs::write(
      self.root.join(&path).join("scripts/main.lua"),
      "error('CLI inspection must never execute Lua')",
    )
    .unwrap();
    self.write_json(
      &format!("{path}/package.json"),
      &json!({
        "mod_id": id, "type": kind, "version": "1.0.0", "version_code": 1,
        "manifest_version": [tg_core_version::PACKAGE_MANIFEST_VERSION],
        "api_version": tg_core_version::HOST_API_RELEASE.to_string(),
      }),
    );
    self.write_json(
      &format!("{path}/display.json"),
      &json!({
        "title": id, "description": "Inspection fixture", "author": "Tester",
      }),
    );
    let mut configuration = json!({"name": id, "entry": "main", "command": command});
    if kind == "game" {
      configuration["detail"] = json!("Fixture");
      configuration["language"] = json!(["en_us"]);
      self.write_json(&format!("{path}/actions.json"), &json!({}));
    }
    self.write_json(&format!("{path}/{kind}.json"), &configuration);
  }
}

impl Drop for Deployment {
  fn drop(&mut self) {
    let _ = fs::remove_dir_all(&self.root);
  }
}

#[test]
fn host_boot_storage_error_writes_crash_log_before_initializing_the_terminal() {
  let deployment = Deployment::new();
  fs::create_dir(deployment.root.join("data")).unwrap();
  fs::write(deployment.root.join("data/profiles"), b"blocked").unwrap();

  let output = deployment.run(&[], ProcessExitCode::STORAGE_IO_ERROR);

  let crash_path = deployment.root.join("data/log/tui_crash.log");
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(stderr.contains(crash_path.to_str().unwrap()), "{stderr}");
  let crash = fs::read_to_string(&crash_path).unwrap();
  assert!(crash.contains("run_id=boot"), "{crash}");
  assert!(crash.contains("phase=Boot"), "{crash}");
  assert!(crash.contains("domain=Storage"), "{crash}");
  assert!(
    crash.contains("create required storage directory"),
    "{crash}"
  );
}

#[test]
fn strict_inventory_detects_same_size_change_and_check_never_initializes_storage() {
  let deployed = Deployment::new();
  assert_eq!(
    deployed.verify(&["-c", "--json"], ProcessExitCode::SUCCESS)["integrity"],
    "unverified"
  );
  assert_eq!(
    deployed.verify(
      &["check", "--strict", "--json"],
      ProcessExitCode::GENERAL_FAILURE
    )["issues"][0]["code"],
    "manifest_missing"
  );
  let assets = String::from_utf8(
    deployed
      .run(&["-p", "assets"], ProcessExitCode::SUCCESS)
      .stdout,
  )
  .unwrap();
  assert_eq!(Path::new(assets.trim()), deployed.root.join("assets"));
  let manifest = deployed.manifest();
  deployed.write_json("resources.manifest.json", &manifest);
  let same = deployed.verify(&["check", "--strict", "--json"], ProcessExitCode::SUCCESS);
  assert_eq!(same["integrity"], "verified");
  let resource = deployed
    .root
    .join("assets/language/en_us/runtime/sample.json");
  let before = fs::read(&resource).unwrap();
  fs::write(&resource, br#"{"title":"SAmple"}"#).unwrap();
  let response = deployed.verify(
    &["check", "--strict", "--json"],
    ProcessExitCode::GENERAL_FAILURE,
  );
  assert_eq!(response["integrity"], "failed");
  assert_eq!(response["issues"][0]["code"], "hash_mismatch");
  assert_eq!(fs::read(&resource).unwrap().len(), before.len());
  assert!(!deployed.root.join("data").exists());
  let mut malformed = manifest;
  malformed["files"].as_array_mut().unwrap().push(json!({
    "path": "assets/../not-allowed", "required": true, "length": null, "sha256": null,
  }));
  deployed.write_json("resources.manifest.json", &malformed);
  let issues = deployed.verify(&["check", "--json"], ProcessExitCode::GENERAL_FAILURE);
  assert!(
    issues["issues"]
      .as_array()
      .unwrap()
      .iter()
      .any(|item| item["code"] == "manifest_entry")
  );
}

#[test]
fn command_aliases_use_type_scope_and_require_an_explicit_selection_when_piped() {
  let deployed = Deployment::new();
  deployed.package("scripts", "game", "sample", "Sample");
  deployed.package("data/mod", "game", "third_party", "sample");
  deployed.package("scripts", "screensaver", "saver", "sample");
  let games = deployed.verify(&["-g", "list", "--json"], ProcessExitCode::SUCCESS);
  assert_eq!(games["count"], 2);
  assert_eq!(
    deployed.verify(
      &["-s", "check", "SAMPLE", "--json"],
      ProcessExitCode::SUCCESS
    )["id"],
    "official/screensaver/saver"
  );
  let ambiguity = deployed.run(
    &["game", "info", "sample"],
    ProcessExitCode::PACKAGE_UNAVAILABLE,
  );
  let candidates = String::from_utf8(ambiguity.stderr).unwrap();
  assert!(candidates.contains("mod/game/third_party"));
  assert!(candidates.contains("official/game/sample"));
  let selected = deployed.verify(
    &["game", "check", "--id", "official/game/sample", "--json"],
    ProcessExitCode::SUCCESS,
  );
  assert_eq!(selected["lua_execution_tested"], false);
  deployed.write_json("scripts/game/sample/game.json", &json!({"entry": false}));
  deployed.run(
    &["game", "check", "--id", "official/game/sample"],
    ProcessExitCode::PACKAGE_INVALID,
  );
  deployed.run(
    &["game", "run", "--id", "official/game/sample"],
    ProcessExitCode::PACKAGE_INVALID,
  );
  assert_eq!(
    deployed
      .run(&["build", "game"], ProcessExitCode::USAGE_ERROR)
      .stdout,
    b""
  );
  assert!(!deployed.root.join("data/profiles").exists());
}
