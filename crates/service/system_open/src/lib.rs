//! Resolve package-scoped link targets and hand them to the system default application.

use std::{
  ffi::{OsStr, OsString},
  path::{Path, PathBuf},
};
use tg_core_sandbox_path::{SafeRelativePath, SandboxPathKind, resolve_sandbox_path};
use tg_service_async::{
  AsyncJob, AsyncRuntime, TaskCancellation, TaskEmitter, TaskId, TaskStatusEvent,
};
use tg_service_clipboard::ClipboardService;

mod platform;

/// Report whether a target is a portable asset-relative path or an HTTP/HTTPS URL.
///
/// Existence is checked when resolving the target, so links may be configured before assets exist.
///
/// # Examples
///
/// ```rust
/// use tg_service_system_open::is_valid_link_target;
/// assert!(is_valid_link_target("./manual.txt"));
/// assert!(is_valid_link_target("https://example.com"));
/// assert!(!is_valid_link_target("../outside"));
/// assert!(!is_valid_link_target("file:///outside"));
/// ```
pub fn is_valid_link_target(target: &str) -> bool {
  if target.is_empty() || target.chars().any(char::is_control) {
    return false;
  }
  if let Ok(url) = url::Url::parse(target) {
    return matches!(url.scheme(), "http" | "https")
      && url.has_host()
      && target
        .split_once(':')
        .is_some_and(|(_, rest)| rest.starts_with("//"));
  }
  SafeRelativePath::parse(target).is_ok()
}

/// Resolve a supported URL or an existing file/directory contained by the package asset root.
///
/// Return `None` for missing paths, unsupported targets, and canonical paths escaping the root.
/// File-system links are checked after canonicalization on every activation.
/// Only allowlisted file extensions and non-executable files (on Unix) are eligible.
///
/// # Examples
///
/// ```rust
/// use std::{ffi::OsString, path::Path};
/// use tg_service_system_open::resolve_link_target;
/// let root = Path::new("assets");
/// let url = "https://example.com/docs";
/// assert_eq!(resolve_link_target(root, url), Some(OsString::from(url)));
/// assert!(resolve_link_target(root, "../private.txt").is_none());
/// ```
pub fn resolve_link_target(assets_root: &Path, target: &str) -> Option<OsString> {
  if !is_valid_link_target(target) {
    return None;
  }
  if url::Url::parse(target).is_ok() {
    return Some(target.into());
  }
  let relative = SafeRelativePath::parse(target).ok()?;
  let path = resolve_sandbox_path(assets_root, &relative, SandboxPathKind::Any).ok()?;
  if !path.is_file() && !path.is_dir() {
    return None;
  }
  if path.is_file() {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(
      extension.as_str(),
      "txt"
        | "md"
        | "pdf"
        | "png"
        | "jpg"
        | "jpeg"
        | "gif"
        | "webp"
        | "bmp"
        | "wav"
        | "mp3"
        | "ogg"
        | "mp4"
        | "webm"
        | "json"
        | "csv"
    ) {
      return None;
    }
    #[cfg(unix)]
    {
      use std::os::unix::fs::PermissionsExt;
      if path.metadata().ok()?.permissions().mode() & 0o111 != 0 {
        return None;
      }
    }
  }
  Some(dunce::simplified(&path).as_os_str().to_owned())
}

/// Open an asset or web link synchronously and optionally copy its target.
///
/// Use [`SystemOpenService::open_link_async`] from an event loop.
///
/// Copy resolved absolute paths for assets and the original URL for web links. Return whether
/// the launcher accepted the target; clipboard and launcher failures produce no output or UI
/// error request from this service. The external application may outlive the engine.
///
/// # Arguments
///
/// * `assets_root` - The owning package asset directory.
/// * `target` - The HTTP/HTTPS URL or portable asset-relative file/directory path.
/// * `copy` - Whether to copy the resolved target before attempting to open it.
/// * `clipboard` - The platform clipboard supplied by the caller.
///
/// # Examples
///
/// ```rust
/// use std::path::Path;
/// use tg_service_clipboard::ClipboardService;
/// use tg_service_system_open::open_link_target;
/// let mut clipboard = ClipboardService::new();
/// assert!(!open_link_target(Path::new("assets"), "file:///outside", false, &mut clipboard));
/// ```
pub fn open_link_target(
  assets_root: &Path,
  target: &str,
  copy: bool,
  clipboard: &mut ClipboardService,
) -> bool {
  let Some(resolved) = resolve_link_target(assets_root, target) else {
    return false;
  };
  if copy && let Some(text) = resolved.to_str() {
    let _ = clipboard.write_text(text);
  }
  platform::open_resolved_target(&resolved)
}

/// The system handler for sandboxed package assets and HTTP/HTTPS links.
pub struct SystemOpenService;

impl SystemOpenService {
  /// Submit a link to the runtime's I/O lane and return its task identifier.
  ///
  /// With a clipboard, resolve and copy the original URL or absolute asset path on the
  /// calling thread first. Copy failure does not prevent launch. The worker always checks
  /// the target again before handing it to the platform. Admission, resolution and launch
  /// failures are reported through [`TaskStatusEvent`]. Completion means that the platform
  /// accepted the request. The external application can outlive the runtime.
  ///
  /// # Arguments
  ///
  /// * `runtime` - The runtime receiving the job and publishing its status.
  /// * `assets_root` - The owning package asset directory.
  /// * `target` - The HTTP/HTTPS URL or portable asset-relative file/directory path.
  /// * `clipboard` - An optional caller-owned clipboard for a copy before opening.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use std::time::Duration;
  /// use tg_service_async::{AsyncRuntime,TaskStatusEvent};
  /// use tg_service_system_open::SystemOpenService;
  /// let runtime = AsyncRuntime::<TaskStatusEvent>::with_worker_count(1);
  /// let id = SystemOpenService::open_link_async(&runtime, "assets".into(), "../outside".into(), None);
  /// runtime.wait_timeout(Duration::from_secs(5));
  /// assert!(matches!(runtime.poll_events().as_slice(),[TaskStatusEvent::Failed {id:failed,..}] if *failed==id));
  /// ```
  pub fn open_link_async<E: From<TaskStatusEvent> + Send + 'static>(
    runtime: &AsyncRuntime<E>,
    assets_root: PathBuf,
    target: String,
    clipboard: Option<&mut ClipboardService>,
  ) -> TaskId {
    let copy = clipboard.map(|clipboard| move |text: &str| clipboard.write_text(text));
    submit_link(
      runtime,
      assets_root,
      target,
      copy,
      platform::open_resolved_target,
    )
  }
}

fn submit_link<E: From<TaskStatusEvent> + Send + 'static>(
  runtime: &AsyncRuntime<E>,
  assets_root: PathBuf,
  target: String,
  copy: Option<impl FnOnce(&str) -> bool>,
  launch: impl FnOnce(&OsStr) -> bool + Send + 'static,
) -> TaskId {
  if let Some(copy) = copy
    && let Some(resolved) = resolve_link_target(&assets_root, &target)
    && let Some(text) = resolved.to_str()
  {
    let _ = copy(text);
  }
  runtime.submit(OpenLinkJob {
    assets_root,
    target,
    launch,
  })
}

struct OpenLinkJob<F> {
  assets_root: PathBuf,
  target: String,
  launch: F,
}

impl<E, F: FnOnce(&OsStr) -> bool + Send + 'static> AsyncJob<E> for OpenLinkJob<F> {
  fn retained_bytes(&self) -> usize {
    std::mem::size_of_val(self) + self.assets_root.capacity() + self.target.capacity()
  }

  fn run(
    self: Box<Self>,
    _id: TaskId,
    _events: &TaskEmitter<E>,
    cancellation: &TaskCancellation,
  ) -> Result<(), String> {
    if cancellation.is_cancelled() {
      return Ok(());
    }
    let resolved = resolve_link_target(&self.assets_root, &self.target)
      .ok_or_else(|| "Invalid or unavailable link target".to_string())?;
    if cancellation.is_cancelled() || (self.launch)(&resolved) {
      Ok(())
    } else {
      Err("System link handler unavailable or rejected the target".into())
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::{
    fs, thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
  };

  struct Assets(PathBuf);
  impl Assets {
    fn new() -> Self {
      let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
      let root =
        std::env::temp_dir().join(format!("tg-system-open-{}-{stamp}", std::process::id()));
      fs::create_dir(&root).unwrap();
      Self(root)
    }
  }
  impl Drop for Assets {
    fn drop(&mut self) {
      let _ = fs::remove_dir_all(&self.0);
    }
  }

  fn completion(runtime: &AsyncRuntime<TaskStatusEvent>) -> TaskStatusEvent {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
      runtime.wait_until(deadline);
      let events = runtime.poll_events();
      if !events.is_empty() {
        assert_eq!(events.len(), 1);
        return events.into_iter().next().unwrap();
      }
      assert!(Instant::now() < deadline, "expected a terminal task event");
    }
  }

  #[test]
  fn copy_failure_on_the_calling_thread_still_launches_on_a_worker() {
    let runtime = AsyncRuntime::with_worker_count(1);
    let owner = thread::current().id();
    let url = "https://example.com/a?query=1";
    let mut copied = None;
    let id = submit_link(
      &runtime,
      PathBuf::new(),
      url.into(),
      Some(|text: &str| {
        assert_eq!(thread::current().id(), owner);
        copied = Some(text.to_owned());
        false
      }),
      move |resolved| {
        assert_ne!(thread::current().id(), owner);
        assert_eq!(resolved, OsStr::new(url));
        true
      },
    );
    assert_eq!(copied.as_deref(), Some(url));
    assert_eq!(completion(&runtime), TaskStatusEvent::Finished { id });
  }

  #[test]
  fn valid_asset_without_an_association_reports_a_launch_failure() {
    let assets = Assets::new();
    let path = assets.0.join("notes.txt");
    fs::write(&path, "notes").unwrap();
    let runtime = AsyncRuntime::with_worker_count(1);
    let mut copied = None;
    let id = submit_link(
      &runtime,
      assets.0.clone(),
      "notes.txt".into(),
      Some(|text: &str| {
        copied = Some(PathBuf::from(text));
        true
      }),
      move |resolved| {
        assert_eq!(
          Path::new(resolved).canonicalize().unwrap(),
          path.canonicalize().unwrap()
        );
        false
      },
    );
    assert!(copied.unwrap().is_absolute());
    assert!(
      matches!(completion(&runtime),TaskStatusEvent::Failed{id:failed,error} if failed==id && error.contains("handler"))
    );
  }

  #[test]
  fn invalid_targets_never_reach_the_clipboard_or_platform() {
    let assets = Assets::new();
    fs::write(assets.0.join("forbidden.exe"), "test").unwrap();
    let runtime = AsyncRuntime::with_worker_count(1);
    for invalid in [
      "../outside.txt",
      "file:///outside",
      "javascript:alert(1)",
      "https://",
      "missing.txt",
      "forbidden.exe",
      "x\0y",
    ] {
      let id = submit_link(
        &runtime,
        assets.0.clone(),
        invalid.into(),
        Some(|_: &str| -> bool { panic!("unexpected copy") }),
        |_| panic!("unexpected launch"),
      );
      assert!(
        matches!(completion(&runtime),TaskStatusEvent::Failed{id:failed,error} if failed==id && error.contains("target"))
      );
    }
  }

  #[test]
  fn worker_revalidates_assets_after_copy_and_reports_closed_admission() {
    let assets = Assets::new();
    let path = assets.0.join("notes.txt");
    fs::write(&path, "notes").unwrap();
    let runtime = AsyncRuntime::with_worker_count(1);
    let id = submit_link(
      &runtime,
      assets.0.clone(),
      "notes.txt".into(),
      Some(|_: &str| {
        fs::remove_file(&path).unwrap();
        true
      }),
      |_| panic!("stale launch"),
    );
    assert!(
      matches!(completion(&runtime),TaskStatusEvent::Failed{id:failed,error} if failed==id && error.contains("target"))
    );
    runtime.stop_admission();
    let rejected =
      SystemOpenService::open_link_async(&runtime, assets.0.clone(), "missing.txt".into(), None);
    assert!(
      matches!(completion(&runtime),TaskStatusEvent::Failed{id:failed,error} if failed==rejected && error.contains("Closed"))
    );
  }

  #[cfg(unix)]
  #[test]
  fn executable_assets_are_rejected_even_with_allowed_extensions() {
    use std::os::unix::fs::PermissionsExt;
    let assets = Assets::new();
    let path = assets.0.join("notes.txt");
    fs::write(&path, "notes").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(resolve_link_target(&assets.0, "notes.txt").is_none());
  }
}
