//! Exercise the packaged executable from an unrelated directory using synthetic resources.

use std::{
  fs,
  path::PathBuf,
  process::{Command, Output, Stdio},
  time::{SystemTime, UNIX_EPOCH},
};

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
fn inspection_arguments_return_usage_error_without_initializing_storage() {
  let deployment = Deployment::new();
  for arguments in [
    ["-c", "--json"].as_slice(),
    ["check", "--strict", "--json"].as_slice(),
    ["-p", "assets"].as_slice(),
  ] {
    assert_cli_unavailable(&deployment, arguments);
  }
}

#[test]
fn package_aliases_return_usage_error_without_initializing_storage() {
  let deployment = Deployment::new();
  for arguments in [
    ["-g", "list", "--json"].as_slice(),
    ["-s", "list", "--json"].as_slice(),
    ["game", "run", "sample"].as_slice(),
  ] {
    assert_cli_unavailable(&deployment, arguments);
  }
}

fn assert_cli_unavailable(deployment: &Deployment, arguments: &[&str]) {
  let output = deployment.run(arguments, ProcessExitCode::USAGE_ERROR);
  assert!(output.stdout.is_empty());
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(
    stderr.contains("CLI commands are being redesigned for v2"),
    "{stderr}"
  );
  assert!(stderr.contains("Run tg without arguments"), "{stderr}");
  assert!(!deployment.root.join("data").exists());
}
