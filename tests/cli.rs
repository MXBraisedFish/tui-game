//! Exercise the packaged executable from an unrelated directory using synthetic resources.

use std::{
  fs,
  path::{Path, PathBuf},
  process::{Command, Output, Stdio},
  time::{SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};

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
      "assets/fonts",
      "assets/language/en_us/runtime",
      "scripts/game",
      "scripts/screensaver",
      "system",
    ] {
      fs::create_dir_all(root.join(folder)).unwrap();
    }
    fs::copy(env!("CARGO_BIN_EXE_tg"), &binary).unwrap();
    fs::copy(
      Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts/mmo.ttf"),
      root.join("assets/fonts/mmo.ttf"),
    )
    .unwrap();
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
    fs::write(
      root.join("system/dependencies.json"),
      br#"{"ffmpeg":{"enabled":false}}"#,
    )
    .unwrap();
    Self { root, binary }
  }

  fn run(&self, arguments: &[&str], expected: i32) -> Output {
    let output = Command::new(&self.binary)
      .args(arguments)
      .current_dir(self.root.parent().unwrap())
      .stdin(Stdio::null())
      .output()
      .unwrap();
    assert_eq!(
      output.status.code(),
      Some(expected),
      "{arguments:?}: {} {}",
      String::from_utf8_lossy(&output.stdout),
      String::from_utf8_lossy(&output.stderr)
    );
    output
  }

  fn verify(&self, arguments: &[&str], expected: i32) -> Value {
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
      "assets/fonts/mmo.ttf",
      "assets/language/language_registry.json",
      "assets/language/en_us/runtime/sample.json",
      "system/dependencies.json",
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
      "components": { "ffmpeg": false },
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
fn strict_inventory_detects_same_size_change_and_check_never_initializes_storage() {
  let deployed = Deployment::new();
  assert_eq!(
    deployed.verify(&["-c", "--json"], 0)["integrity"],
    "unverified"
  );
  assert_eq!(
    deployed.verify(&["check", "--strict", "--json"], 4)["issues"][0]["code"],
    "manifest_missing"
  );
  let assets = String::from_utf8(deployed.run(&["-p", "assets"], 0).stdout).unwrap();
  assert_eq!(Path::new(assets.trim()), deployed.root.join("assets"));
  let manifest = deployed.manifest();
  deployed.write_json("resources.manifest.json", &manifest);
  let same = deployed.verify(&["check", "--strict", "--json"], 0);
  assert_eq!(same["integrity"], "verified");
  let resource = deployed
    .root
    .join("assets/language/en_us/runtime/sample.json");
  let before = fs::read(&resource).unwrap();
  fs::write(&resource, br#"{"title":"SAmple"}"#).unwrap();
  let response = deployed.verify(&["check", "--strict", "--json"], 4);
  assert_eq!(response["integrity"], "failed");
  assert_eq!(response["issues"][0]["code"], "hash_mismatch");
  assert_eq!(fs::read(&resource).unwrap().len(), before.len());
  assert!(!deployed.root.join("data").exists());
  let mut malformed = manifest;
  malformed["files"].as_array_mut().unwrap().push(json!({
    "path": "assets/../not-allowed", "required": true, "length": null, "sha256": null,
  }));
  deployed.write_json("resources.manifest.json", &malformed);
  let issues = deployed.verify(&["check", "--json"], 4);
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
  let games = deployed.verify(&["-g", "list", "--json"], 0);
  assert_eq!(games["count"], 2);
  assert_eq!(
    deployed.verify(&["-s", "check", "SAMPLE", "--json"], 0)["id"],
    "official/screensaver/saver"
  );
  let ambiguity = deployed.run(&["game", "info", "sample"], 3);
  let candidates = String::from_utf8(ambiguity.stderr).unwrap();
  assert!(candidates.contains("mod/game/third_party"));
  assert!(candidates.contains("official/game/sample"));
  let selected = deployed.verify(
    &["game", "check", "--id", "official/game/sample", "--json"],
    0,
  );
  assert_eq!(selected["lua_execution_tested"], false);
  assert_eq!(deployed.run(&["build", "game"], 2).stdout, b"");
  assert!(!deployed.root.join("data/profiles").exists());
}
