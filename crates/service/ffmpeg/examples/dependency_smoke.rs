//! Run `cargo run -p tg-service-ffmpeg --example dependency_smoke --locked`.
//! Use an isolated deployment and a copy of this executable as a deliberately slow tool.
//! No installed FFmpeg, terminal or external device is required.

use std::{
  env, fs,
  path::PathBuf,
  time::{Duration, Instant},
};
use tg_service_ffmpeg::{DependencyStatus, FfmpegService};

struct Deployment(PathBuf);
impl Drop for Deployment {
  fn drop(&mut self) {
    let _ = fs::remove_dir_all(&self.0);
  }
}

fn main() {
  if env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("-hide_banner")) {
    std::thread::sleep(Duration::from_secs(30));
    return;
  }
  let root = Deployment(env::temp_dir().join(format!("tg 依赖检查 {}", std::process::id())));
  fs::create_dir(&root.0).unwrap();
  let system = root.0.join("system");
  fs::create_dir(&system).unwrap();
  let config = system.join("dependencies.json");
  let tool = system.join(if cfg!(windows) {
    "ffmpeg.exe"
  } else {
    "ffmpeg"
  });
  fs::copy(env::current_exe().unwrap(), &tool).unwrap();
  fs::write(&config, r#"{"ffmpeg":{"enabled":false}}"#).unwrap();
  assert_eq!(
    FfmpegService::new(&root.0, &system).poll(),
    Some(DependencyStatus::Disabled)
  );
  fs::write(&config, vec![b' '; 65537]).unwrap();
  assert_eq!(
    FfmpegService::new(&root.0, &system).poll(),
    Some(DependencyStatus::InvalidConfiguration)
  );
  fs::remove_file(&config).unwrap();
  let start = Instant::now();
  let mut probe = FfmpegService::background(system.clone());
  assert!(start.elapsed() < Duration::from_secs(1));
  loop {
    if let Some(status) = probe.poll_once() {
      assert_eq!(status, DependencyStatus::ProbeTimeout);
      break;
    }
    assert!(start.elapsed() < Duration::from_secs(6));
    std::thread::sleep(Duration::from_millis(10));
  }
  assert!(probe.poll_once().is_none());
  let mut interrupted = FfmpegService::background(system);
  std::thread::sleep(Duration::from_millis(200));
  assert!(interrupted.shutdown());
  fs::remove_file(tool).unwrap();
  println!("dependency probe timeout and shutdown ok");
}
