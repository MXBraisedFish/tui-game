//! FFmpeg discovery and encoder capability checks for video export.
//!
//! # Examples
//!
//! ```rust
//! use tg_service_ffmpeg::FfmpegService;
//!
//! let executable = std::env::current_exe().unwrap();
//! let root = executable.parent().unwrap();
//! let mut ffmpeg = FfmpegService::new(root, root.join("system"));
//! let found = ffmpeg.refresh();
//! assert_eq!(found, ffmpeg.installation().is_some());
//! ```

use std::{
  collections::HashSet,
  ffi::OsStr,
  path::{Path, PathBuf},
  process::{Command, Stdio},
};

/// A discovered FFmpeg executable and its advertised encoder names.
#[derive(Clone, Debug)]
pub struct FfmpegInstallation {
  executable: PathBuf,
  encoders: HashSet<String>,
}

impl FfmpegInstallation {
  /// Return the current executable.
  pub fn executable(&self) -> &Path {
    &self.executable
  }

  /// Report whether the discovered FFmpeg installation advertises the specified encoder.
  pub fn supports_encoder(&self, encoder: &str) -> bool {
    self.encoders.contains(encoder)
  }
}

use std::{
  io::Read,
  sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
  },
  time::{Duration, Instant},
};
use tg_service_storage::StorageService;
/// Result of resolving and probing the configured dependency.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DependencyStatus {
  /// Disabled by the deployment.
  Disabled,
  /// No candidate was found.
  NotFound,
  /// Invalid configuration or explicit path.
  InvalidConfiguration,
  /// Access to the tool was denied.
  PermissionDenied,
  /// The probe exceeded its deadline.
  ProbeTimeout,
  /// The executable lacks H.264 encoding support.
  Unsupported,
  /// The executable passed the probe.
  Available,
  /// The tool failed to run.
  Failed,
}
use DependencyStatus as Status;
type Discovery = Result<FfmpegInstallation, Status>;
#[derive(serde::Deserialize, Default)]
struct Dependencies {
  #[serde(default)]
  ffmpeg: Config,
}
#[derive(serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Config {
  enabled: bool,
  path: Option<PathBuf>,
  allow_system_path: bool,
}
impl Default for Config {
  fn default() -> Self {
    Self {
      enabled: true,
      path: None,
      allow_system_path: true,
    }
  }
}
/// Determine whether an FFmpeg executable candidate exists without probing or running it.
///
/// # Errors
///
/// Return the discovery status for disabled, unavailable, or invalid configuration.
pub fn inspect_candidate(system: &Path) -> Result<(), DependencyStatus> {
  candidate(system, std::env::var_os("PATH").as_deref()).map(|_| ())
}

/// Deployment-specific probe state.
pub struct FfmpegService {
  reported: bool,
  system: PathBuf,
  result: Option<Discovery>,
  stop: Arc<AtomicBool>,
  probe: Option<std::thread::JoinHandle<Discovery>>,
}
impl FfmpegService {
  /// Probe synchronously for standalone consumers.
  pub fn new(_root: impl Into<PathBuf>, system: impl Into<PathBuf>) -> Self {
    let mut service = Self::idle(system.into());
    service.refresh();
    service
  }
  fn idle(system: PathBuf) -> Self {
    Self {
      reported: false,
      system,
      result: None,
      stop: Arc::new(AtomicBool::new(false)),
      probe: None,
    }
  }
  /// Start a cancellable probe without delaying boot.
  pub fn background(system: PathBuf) -> Self {
    let mut service = Self::idle(system.clone());
    let stop = service.stop.clone();
    match std::thread::Builder::new()
      .name("ffmpeg-probe".into())
      .spawn(move || discover(&system, &stop))
    {
      Ok(handle) => service.probe = Some(handle),
      Err(_) => service.result = Some(Err(Status::Failed)),
    }
    service
  }
  /// Report the completed startup result once.
  pub fn poll_once(&mut self) -> Option<Status> {
    if self.reported {
      return None;
    }
    let result = self.poll()?;
    self.reported = true;
    Some(result)
  }
  /// Collect a completed probe without waiting.
  pub fn poll(&mut self) -> Option<Status> {
    if self.probe.as_ref().is_some_and(|h| h.is_finished()) {
      self.result = Some(self.probe.take()?.join().unwrap_or(Err(Status::Failed)));
    }
    self.result.as_ref().map(|r| match r {
      Ok(_) => Status::Available,
      Err(status) => *status,
    })
  }
  /// Repeat synchronous discovery outside the application loop.
  pub fn refresh(&mut self) -> bool {
    if self.probe.is_some() {
      return self.poll() == Some(Status::Available);
    }
    self.result = Some(discover(&self.system, &self.stop));
    self.installation().is_some()
  }
  /// Return a validated executable only after successful probing.
  pub fn installation(&self) -> Option<&FfmpegInstallation> {
    self.result.as_ref()?.as_ref().ok()
  }
  /// Cancel and reap an outstanding probe within the teardown budget.
  pub fn shutdown(&mut self) -> bool {
    self.stop.store(true, Ordering::Release);
    if let Some(handle) = self.probe.take() {
      let until = Instant::now() + Duration::from_secs(2);
      while !handle.is_finished() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
      }
      return handle.is_finished() && handle.join().is_ok();
    }
    true
  }
}
impl Drop for FfmpegService {
  fn drop(&mut self) {
    self.shutdown();
  }
}
fn config(system: &Path) -> Result<Config, Status> {
  let name = Path::new("dependencies.json");
  let invalid = Status::InvalidConfiguration;
  match system.join(name).symlink_metadata() {
    Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
    Err(_) => return Err(Status::PermissionDenied),
    _ => {}
  }
  let path = StorageService::resolve_in_system(system, name).map_err(|_| invalid)?;
  let mut data = Vec::new();
  std::fs::File::open(path)
    .and_then(|f| f.take(65537).read_to_end(&mut data))
    .map_err(|_| Status::PermissionDenied)?;
  if data.len() > 65536 {
    return Err(invalid);
  }
  Ok(
    serde_json::from_slice::<Dependencies>(&data)
      .map_err(|_| invalid)?
      .ffmpeg,
  )
}
fn candidate(system: &Path, path: Option<&OsStr>) -> Result<PathBuf, Status> {
  if !system.is_absolute() {
    return Err(Status::InvalidConfiguration);
  }
  let cfg = config(system)?;
  if !cfg.enabled {
    return Err(Status::Disabled);
  }
  let name = Platform::current().file_name();
  let selected = if let Some(p) = cfg.path {
    if p.is_absolute() {
      p.canonicalize()
    } else {
      StorageService::resolve_in_system(system, &p)
    }
    .map_err(|_| Status::InvalidConfiguration)?
  } else {
    match StorageService::resolve_in_system(system, Path::new(name)) {
      Ok(file) => file,
      Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
        if !cfg.allow_system_path {
          return Err(Status::NotFound);
        }
        let cwd = std::env::current_dir().and_then(|p| p.canonicalize()).ok();
        let cache = system
          .parent()
          .map(|p| p.join("data"))
          .and_then(|p| p.canonicalize().ok());
        std::env::split_paths(path.ok_or(Status::NotFound)?)
          .filter(|p| p.is_absolute())
          .filter_map(|p| p.join(name).canonicalize().ok())
          .find(|p| {
            p.is_file()
              && p.parent() != cwd.as_deref()
              && !cache.as_ref().is_some_and(|root| p.starts_with(root))
          })
          .ok_or(Status::NotFound)?
      }
      Err(_) => return Err(Status::PermissionDenied),
    }
  };
  if !selected.is_file() {
    return Err(Status::InvalidConfiguration);
  }
  #[cfg(windows)]
  if !selected
    .extension()
    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
  {
    return Err(Status::InvalidConfiguration);
  }
  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    if selected
      .metadata()
      .map_err(|_| Status::PermissionDenied)?
      .permissions()
      .mode()
      & 0o111
      == 0
    {
      return Err(Status::PermissionDenied);
    }
  }
  Ok(selected)
}
fn discover(system: &Path, stop: &AtomicBool) -> Discovery {
  let executable = candidate(system, std::env::var_os("PATH").as_deref())?;
  if stop.load(Ordering::Acquire) {
    return Err(Status::Failed);
  }
  let mut cmd = Command::new(&executable);
  cmd
    .args(["-hide_banner", "-encoders"])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
  suppress_command_window(&mut cmd);
  let mut child = cmd.spawn().map_err(|e| {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
      Status::PermissionDenied
    } else {
      Status::Failed
    }
  })?;
  let out = child.stdout.take().unwrap();
  let reader = std::thread::spawn(move || {
    let mut bytes = Vec::new();
    let _ = out.take(256 * 1024).read_to_end(&mut bytes);
    bytes
  });
  let deadline = Instant::now() + Duration::from_secs(3);
  loop {
    match child.try_wait() {
      Ok(Some(status)) if status.success() => break,
      Ok(Some(_)) => return Err(Status::Failed),
      Ok(None) if Instant::now() < deadline && !stop.load(Ordering::Acquire) => {
        std::thread::sleep(Duration::from_millis(10))
      }
      _ => {
        let _ = child.kill();
        let _ = child.wait();
        return Err(Status::ProbeTimeout);
      }
    }
  }
  while !reader.is_finished() {
    if Instant::now() >= deadline {
      return Err(Status::ProbeTimeout);
    }
    std::thread::sleep(Duration::from_millis(2));
  }
  let encoders = parse_encoders(&String::from_utf8_lossy(
    &reader.join().map_err(|_| Status::Failed)?,
  ));
  if !encoders
    .iter()
    .any(|e| e.starts_with("h264_") || e == "libx264")
  {
    return Err(Status::Unsupported);
  }
  Ok(FfmpegInstallation {
    executable,
    encoders,
  })
}
fn parse_encoders(output: &str) -> HashSet<String> {
  output
    .lines()
    .filter_map(|line| {
      let mut fields = line.split_whitespace();
      let flags = fields.next()?;
      let name = fields.next()?;
      (flags.len() == 6
        && flags
          .chars()
          .all(|character| character == '.' || character.is_ascii_alphabetic()))
      .then(|| name.to_string())
    })
    .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Platform {
  Windows,
  Linux,
  MacOs,
  Other,
}

impl Platform {
  fn current() -> Self {
    if cfg!(target_os = "windows") {
      Self::Windows
    } else if cfg!(target_os = "linux") {
      Self::Linux
    } else if cfg!(target_os = "macos") {
      Self::MacOs
    } else {
      Self::Other
    }
  }

  fn file_name(self) -> &'static str {
    if self == Self::Windows {
      "ffmpeg.exe"
    } else {
      "ffmpeg"
    }
  }
}
#[cfg(windows)]
fn suppress_command_window(command: &mut Command) {
  use std::os::windows::process::CommandExt;

  command.creation_flags(0x0800_0000);
}

#[cfg(not(windows))]
fn suppress_command_window(_command: &mut Command) {}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn platform_file_names_are_correct() {
    assert_eq!(Platform::Windows.file_name(), "ffmpeg.exe");
    assert_eq!(Platform::Linux.file_name(), "ffmpeg");
    assert_eq!(Platform::MacOs.file_name(), "ffmpeg");
  }

  #[test]
  fn configuration_controls_discovery() {
    let root = std::env::temp_dir().join(format!("tg 中文 dependency {}", std::process::id()));
    let system = root.join("system");
    let name = Platform::current().file_name();
    assert_eq!(candidate(&system, None), Err(Status::NotFound));
    std::fs::create_dir_all(&system).unwrap();
    let path = root.join(name);
    std::fs::copy(std::env::current_exe().unwrap(), &path).unwrap();
    assert_eq!(
      candidate(&system, Some(root.as_os_str())).unwrap(),
      path.canonicalize().unwrap()
    );
    let local = system.join(name);
    std::fs::copy(&path, &local).unwrap();
    assert_eq!(
      candidate(&system, Some(root.as_os_str())).unwrap(),
      local.canonicalize().unwrap()
    );
    let config = system.join("dependencies.json");
    for data in [
      "",
      "{",
      "{\"ffmpeg\":{\"path\":\"../tool\"}}",
      "{\"ffmpeg\":{\"enabled\":1}}",
    ] {
      std::fs::write(&config, data).unwrap();
      assert_eq!(candidate(&system, None), Err(Status::InvalidConfiguration));
    }
    std::fs::write(&config, r#"{"ffmpeg":{"enabled":false}}"#).unwrap();
    assert_eq!(candidate(&system, None), Err(Status::Disabled));
    std::fs::write(
      &config,
      serde_json::json!({"ffmpeg":{"path":path}}).to_string(),
    )
    .unwrap();
    assert_eq!(
      candidate(&system, None).unwrap(),
      path.canonicalize().unwrap()
    );
    std::fs::remove_file(local).unwrap();
    std::fs::write(&config, r#"{"ffmpeg":{"allow_system_path":false}}"#).unwrap();
    assert_eq!(
      candidate(&system, Some(root.as_os_str())),
      Err(Status::NotFound)
    );
    std::fs::remove_dir_all(root).unwrap();
  }
  #[test]
  fn encoder_output_is_parsed_by_exact_name() {
    let encoders = parse_encoders(
      "Encoders:\n V....D libx264 H.264\n V....D h264_nvenc NVIDIA\n A..... aac AAC\n",
    );
    assert!(encoders.contains("libx264"));
    assert!(encoders.contains("h264_nvenc"));
    assert!(encoders.contains("aac"));
    assert!(!encoders.contains("Encoders:"));
  }
}
