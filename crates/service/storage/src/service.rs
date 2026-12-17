//! Service support for the storage service.

use std::{
  cell::{Cell, RefCell},
  io,
  path::{Path, PathBuf},
};

use super::GameSaveProfile;
use super::bootstrap::ensure_storage_layout;
use super::layout;
use super::profile::DisplaySettingsProfile;
use tg_core_audio::{AudioError, AudioErrorCode, ResolvedAudioFile};
use tg_service_log::LogService;

/// The public entry point for storage operations.
///
/// # Fields
///
/// * `display_settings` - The display settings.
/// * `recording_profile_revision` - The recording profile revision.
/// * `game_save` - The game save.
pub struct StorageService {
  root_dir: PathBuf,
  /// The display settings.
  pub(super) display_settings: DisplaySettingsProfile,
  /// The recording profile revision.
  pub(super) package_revision: Cell<u64>,
  pub(super) save_revision: Cell<u64>,
  pub(super) recording_profile_revision: Cell<u64>,
  /// The game save.
  pub(super) game_save: RefCell<GameSaveProfile>,
}

impl StorageService {
  /// Create a storage service initialized from `root_dir`, `log`.
  ///
  /// # Errors
  ///
  /// Return an error when deployment-relative storage directories or initial profiles cannot be
  /// created.
  pub fn new(root_dir: PathBuf, log: &mut LogService) -> io::Result<Self> {
    if !root_dir.is_absolute() {
      return Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("deployment root must be absolute: {}", root_dir.display()),
      ));
    }
    let mut service = Self {
      root_dir,
      display_settings: DisplaySettingsProfile::default(),
      package_revision: Cell::new(0),
      save_revision: Cell::new(0),
      recording_profile_revision: Cell::new(0),
      game_save: RefCell::new(GameSaveProfile::default()),
    };

    ensure_storage_layout(&service, log)?;
    verify_storage_writable(&service)?;
    service.reload_display_settings_profile(log);
    service.reload_game_save_profile(log);

    Ok(service)
  }

  /// Return the current root dir.
  pub fn root_dir(&self) -> &Path {
    &self.root_dir
  }

  /// Return the runtime configuration directory under the explicit deployment root.
  pub fn system_dir_path(&self) -> PathBuf {
    self.path(layout::SYSTEM_DIR)
  }

  /// Resolve an existing runtime file within the deployment's system directory.
  ///
  /// Follow a linked system directory while rejecting files that escape its resolved root.
  ///
  /// # Errors
  ///
  /// Return InvalidInput for empty, absolute or traversing paths; propagate filesystem errors;
  /// return PermissionDenied for links outside the resolved system root and InvalidInput for
  /// paths that do not identify a regular file.
  pub fn resolve_system_file(&self, relative: &Path) -> io::Result<PathBuf> {
    Self::resolve_in_system(&self.system_dir_path(), relative)
  }
  /// Resolve a regular file below the supplied deployment tool directory.
  ///
  /// # Errors
  /// Reject traversal, escaped links and inaccessible files.
  pub fn resolve_in_system(system: &Path, relative: &Path) -> io::Result<PathBuf> {
    if relative.as_os_str().is_empty()
      || !relative
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)))
    {
      return Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        "system file path must be a nonempty relative path without traversal",
      ));
    }
    let root = system.canonicalize()?;
    let file = system.join(relative).canonicalize()?;
    if !file.starts_with(&root) {
      return Err(io::Error::new(
        io::ErrorKind::PermissionDenied,
        "system file link escapes the system directory",
      ));
    }
    if !file.is_file() {
      return Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        "system path is not a regular file",
      ));
    }
    Ok(file)
  }

  /// Return the current data dir path.
  pub fn data_dir_path(&self) -> PathBuf {
    self.path(layout::DATA_DIR)
  }

  /// Return the current cache dir path.
  pub fn cache_dir_path(&self) -> PathBuf {
    self.path(layout::DATA_CACHE_DIR)
  }

  /// Return the current log dir path.
  pub fn log_dir_path(&self) -> PathBuf {
    self.path(layout::DATA_LOG_DIR)
  }

  /// Return the current screenshot dir path.
  pub fn screenshot_dir_path(&self) -> PathBuf {
    self.path(layout::DATA_SCREENSHOT_DIR)
  }

  /// Return the current screenshot cache dir path.
  pub fn screenshot_cache_dir_path(&self) -> PathBuf {
    self.path(layout::SCREENSHOT_CACHE_DIR)
  }

  /// Return the current recording cache dir path.
  pub fn recording_cache_dir_path(&self) -> PathBuf {
    self.path(layout::RECORDING_CACHE_DIR)
  }

  /// Return the current recording dir path.
  pub fn recording_dir_path(&self) -> PathBuf {
    self.path(layout::DATA_RECORDING_DIR)
  }

  /// Return the current tUI log path.
  pub fn tui_log_path(&self) -> PathBuf {
    self.path(layout::TUI_LOG_FILE)
  }

  /// Resolve the log file path for the validated package identity.
  pub fn package_log_path(&self) -> PathBuf {
    self.path(layout::PACKAGE_LOG_FILE)
  }

  /// Return the current mod dir path.
  pub fn mod_dir_path(&self) -> PathBuf {
    self.path(layout::DATA_MOD_DIR)
  }

  /// Return the current profiles dir path.
  pub fn profiles_dir_path(&self) -> PathBuf {
    self.path(layout::DATA_PROFILES_DIR)
  }

  /// Resolve a deployment-relative path under the storage root.
  pub fn path(&self, relative_path: &str) -> PathBuf {
    self.root_dir.join(relative_path)
  }

  /// Return the current profile language path.
  pub fn profile_language_path(&self) -> PathBuf {
    self.path(layout::PROFILE_LANGUAGE_FILE)
  }

  /// Return the current profile terminal path.
  pub fn profile_terminal_path(&self) -> PathBuf {
    self.path(layout::PROFILE_TERMINAL_FILE)
  }

  /// Return the current profile package state path.
  pub fn profile_package_state_path(&self) -> PathBuf {
    self.path(layout::PROFILE_PACKAGE_STATE_FILE)
  }

  /// Return the current profile screenshot path.
  pub fn profile_screenshot_path(&self) -> PathBuf {
    self.path(layout::PROFILE_SCREENSHOT_FILE)
  }

  /// Return the current profile recording path.
  pub fn profile_recording_path(&self) -> PathBuf {
    self.path(layout::PROFILE_RECORDING_FILE)
  }

  /// Return the current profile display settings path.
  pub fn profile_display_settings_path(&self) -> PathBuf {
    self.path(layout::PROFILE_DISPLAY_SETTINGS_FILE)
  }

  /// Return the current profile key bindings path.
  pub fn profile_key_bindings_path(&self) -> PathBuf {
    self.path(layout::PROFILE_KEY_BINDINGS_FILE)
  }

  /// Return the current key-binding override provenance sidecar path.
  pub fn key_binding_overrides_path(&self) -> PathBuf {
    self.path(layout::PROFILE_KEY_BINDING_OVERRIDES_FILE)
  }

  /// Return the current profile game save path.
  pub fn profile_game_save_path(&self) -> PathBuf {
    self.path(layout::PROFILE_GAME_SAVE_FILE)
  }

  /// Return the current language assets root path.
  pub fn language_assets_root_path(&self) -> PathBuf {
    self.path(layout::ASSETS_LANGUAGE_DIR)
  }

  /// Resolve a playable audio asset while enforcing its permitted asset root.
  ///
  /// # Errors
  ///
  /// Return an error for an invalid relative asset path, an escaping path, a missing file, or an
  /// unsupported audio source.
  pub fn resolve_audio_asset(&self, relative: &Path) -> Result<ResolvedAudioFile, AudioError> {
    if relative.as_os_str().is_empty()
      || relative.is_absolute()
      || !relative
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)))
    {
      return Err(AudioError::sanitized(AudioErrorCode::InvalidPath));
    }
    let root = self.root_dir.join("assets");
    let canonical_deployment = self
      .root_dir
      .canonicalize()
      .map_err(|_| AudioError::sanitized(AudioErrorCode::NotFound))?;
    let canonical_root = root
      .canonicalize()
      .map_err(|_| AudioError::sanitized(AudioErrorCode::NotFound))?;
    let candidate = root.join(relative);
    let canonical_file = candidate
      .canonicalize()
      .map_err(|_| AudioError::sanitized(AudioErrorCode::NotFound))?;
    if !canonical_root.is_dir()
      || !canonical_root.starts_with(&canonical_deployment)
      || !canonical_file.is_file()
      || !canonical_file.starts_with(&canonical_root)
    {
      return Err(AudioError::sanitized(AudioErrorCode::PermissionDenied));
    }
    Ok(ResolvedAudioFile::new(canonical_file))
  }

  /// Resolve a recording audio file while enforcing the recording storage root.
  ///
  /// # Errors
  ///
  /// Return an error for invalid or escaping recording paths, unavailable audio files, or
  /// mismatched target kinds.
  pub fn resolve_recording_audio(&self, path: &Path) -> Result<ResolvedAudioFile, AudioError> {
    if !path.is_absolute() {
      return Err(AudioError::sanitized(AudioErrorCode::InvalidPath));
    }
    let root = self.recording_cache_dir_path();
    let canonical_root = root
      .canonicalize()
      .map_err(|_| AudioError::sanitized(AudioErrorCode::NotFound))?;
    let canonical_file = path
      .canonicalize()
      .map_err(|_| AudioError::sanitized(AudioErrorCode::NotFound))?;
    if !canonical_root.is_dir()
      || !canonical_file.is_file()
      || !canonical_file.starts_with(&canonical_root)
    {
      return Err(AudioError::sanitized(AudioErrorCode::PermissionDenied));
    }
    Ok(ResolvedAudioFile::new(canonical_file))
  }

  /// Return the current language registry path.
  pub fn language_registry_path(&self) -> PathBuf {
    self.path(layout::LANGUAGE_REGISTRY_FILE)
  }

  /// Return the deployed metadata path for the selected language package.
  pub fn language_package_path(&self, language_code: &str) -> PathBuf {
    self.language_assets_root_path().join(language_code)
  }

  /// Return the deployed runtime-translation directory for the selected language.
  pub fn language_runtime_path(&self, language_code: &str) -> PathBuf {
    self.language_package_path(language_code).join("runtime")
  }

  /// Return the JSON path for a deployed runtime namespace in the selected language.
  pub fn language_runtime_namespace_path(&self, language_code: &str, namespace: &str) -> PathBuf {
    self
      .language_runtime_path(language_code)
      .join(format!("{}.json", namespace))
  }

  /// Clear the data retained by this storage service.
  ///
  /// # Errors
  ///
  /// Propagate filesystem errors while removing the selected storage entries and recreating their
  /// required directories.
  pub fn clear_data(&mut self, log: &mut LogService) -> io::Result<()> {
    self.reset_profiles(self.data_dir_path(), log)
  }

  /// Clear the cache retained by this storage service.
  ///
  /// # Errors
  ///
  /// Propagate filesystem errors while removing the selected storage entries and recreating their
  /// required directories.
  pub fn clear_cache(&self, log: &mut LogService) -> io::Result<()> {
    self.remove_recreate(self.cache_dir_path(), log)
  }

  /// Clear the log retained by this storage service.
  ///
  /// # Errors
  ///
  /// Propagate filesystem errors while removing the selected storage entries and recreating their
  /// required directories.
  pub fn clear_log(&self, log: &mut LogService) -> io::Result<()> {
    self.remove_recreate(self.log_dir_path(), log)
  }

  /// Clear the screenshot retained by this storage service.
  ///
  /// # Errors
  ///
  /// Propagate filesystem errors while removing the selected storage entries and recreating their
  /// required directories.
  pub fn clear_screenshot(&self, log: &mut LogService) -> io::Result<()> {
    self.remove_recreate(self.screenshot_dir_path(), log)
  }

  /// Clear the recording retained by this storage service.
  ///
  /// # Errors
  ///
  /// Propagate filesystem errors while removing the selected storage entries and recreating their
  /// required directories.
  pub fn clear_recording(&self, log: &mut LogService) -> io::Result<()> {
    self.remove_recreate(self.recording_dir_path(), log)
  }

  /// Clear the mod retained by this storage service.
  ///
  /// # Errors
  ///
  /// Propagate filesystem errors while removing the selected storage entries and recreating their
  /// required directories.
  pub fn clear_mod(&self, log: &mut LogService) -> io::Result<()> {
    self.remove_recreate(self.mod_dir_path(), log)
  }

  /// Clear the profiles retained by this storage service.
  ///
  /// # Errors
  ///
  /// Propagate filesystem errors while removing the selected storage entries and recreating their
  /// required directories.
  pub fn clear_profiles(&mut self, log: &mut LogService) -> io::Result<()> {
    self.reset_profiles(self.profiles_dir_path(), log)
  }

  fn reset_profiles(&mut self, path: PathBuf, log: &mut LogService) -> io::Result<()> {
    let result = self.remove_recreate(path, log);
    self
      .package_revision
      .set(self.package_revision.get().wrapping_add(1));
    self.reload_display_settings_profile(log);
    self.reload_game_save_profile(log);
    self
      .recording_profile_revision
      .set(self.recording_profile_revision.get().wrapping_add(1));
    result
  }

  fn remove_recreate(&self, path: PathBuf, log: &mut LogService) -> io::Result<()> {
    for directory in [self.data_dir_path(), path.clone()] {
      match std::fs::symlink_metadata(&directory) {
        Ok(meta) => {
          if !meta.is_dir() || meta.is_symlink() {
            return Err(io::Error::other("invalid cleanup directory"));
          }
          #[cfg(windows)]
          if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
            return Err(io::Error::other("linked cleanup target"));
          }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
      }
    }
    if self.log_dir_path().starts_with(&path) {
      log.flush_pending_to_file()?;
    }
    let removed = match std::fs::remove_dir_all(&path) {
      Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
      other => other,
    };
    let repaired = super::bootstrap::repair_subtree(self, log, &path);
    removed.and(repaired)
  }
}

fn verify_storage_writable(storage: &StorageService) -> io::Result<()> {
  let directory = storage.cache_dir_path();
  let nonce = std::time::SystemTime::now()
    .duration_since(std::time::UNIX_EPOCH)
    .unwrap_or_default()
    .as_nanos();
  let probe = directory.join(format!(
    ".tui-game-write-check-{}-{nonce}",
    std::process::id()
  ));
  std::fs::OpenOptions::new()
    .write(true)
    .create_new(true)
    .open(&probe)
    .map_err(|error| {
      io::Error::new(
        error.kind(),
        format!(
          "deployment storage is not writable at {}: {error}",
          probe.display()
        ),
      )
    })?;
  std::fs::remove_file(&probe).map_err(|error| {
    io::Error::new(
      error.kind(),
      format!("remove storage write check {}: {error}", probe.display()),
    )
  })
}

#[cfg(any(test, feature = "test-support"))]
impl StorageService {
  /// Create storage paths under an explicitly supplied test deployment root.
  pub fn from_root_for_test(root_dir: PathBuf) -> Self {
    Self {
      root_dir,
      display_settings: DisplaySettingsProfile::default(),
      package_revision: Cell::new(0),
      save_revision: Cell::new(0),
      recording_profile_revision: Cell::new(0),
      game_save: RefCell::new(GameSaveProfile::default()),
    }
  }
}

#[cfg(test)]
mod tests {
  use std::time::{SystemTime, UNIX_EPOCH};

  use super::*;

  #[test]
  fn host_audio_assets_are_canonical_and_cannot_escape_assets() {
    let nonce = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos();
    let root = std::env::temp_dir().join(format!(
      "tui-game-storage-audio-{}-{nonce}",
      std::process::id()
    ));
    std::fs::create_dir_all(root.join("assets/audio")).unwrap();
    std::fs::write(root.join("assets/audio/test.wav"), b"test").unwrap();
    std::fs::write(root.join("outside.wav"), b"outside").unwrap();
    let storage = StorageService::from_root_for_test(root.clone());

    let resolved = storage
      .resolve_audio_asset(Path::new("audio/test.wav"))
      .unwrap();
    assert_eq!(
      resolved.path(),
      root.join("assets/audio/test.wav").canonicalize().unwrap()
    );
    assert!(matches!(
      storage.resolve_audio_asset(Path::new("../outside.wav")),
      Err(AudioError {
        code: AudioErrorCode::InvalidPath,
        ..
      })
    ));
    assert!(matches!(
      storage.resolve_audio_asset(&root.join("outside.wav")),
      Err(AudioError {
        code: AudioErrorCode::InvalidPath,
        ..
      })
    ));

    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn production_constructor_uses_only_the_explicit_deployment_root() {
    let nonce = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos();
    let root = std::env::temp_dir().join(format!(
      "tui-game-storage-explicit-root-{}-{nonce}",
      std::process::id()
    ));
    std::fs::create_dir_all(root.join("assets")).unwrap();
    std::fs::write(root.join("Cargo.toml"), "fake deployment marker").unwrap();

    let mut log = LogService::new();
    let storage = StorageService::new(root.clone(), &mut log).unwrap();

    assert_eq!(storage.root_dir(), root);
    assert!(storage.data_dir_path().is_dir());
    assert_eq!(storage.system_dir_path(), root.join("system"));
    assert!(storage.system_dir_path().is_dir());
    assert!(storage.tui_log_path().starts_with(&root));

    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn production_constructor_reports_an_unusable_root() {
    let nonce = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos();
    let root = std::env::temp_dir().join(format!(
      "tui-game-storage-unusable-root-{}-{nonce}",
      std::process::id()
    ));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("data"), "blocks required storage directory").unwrap();

    let mut log = LogService::new();
    let result = StorageService::new(root.clone(), &mut log);

    assert!(
      result.is_err(),
      "an unusable storage root must fail startup"
    );
    let error = match result {
      Ok(_) => panic!("an unusable storage root unexpectedly initialized"),
      Err(error) => error,
    };
    assert!(error.to_string().contains("data"));

    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn system_files_resolve_within_the_deployment_directory() {
    let nonce = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos();
    let root = std::env::temp_dir().join(format!("tui system 中文 空格-{nonce}"));
    std::fs::create_dir_all(root.join("system/config")).unwrap();
    std::fs::write(root.join("system/config/runtime.json"), b"{}").unwrap();
    let storage = StorageService::from_root_for_test(root.clone());
    assert_eq!(
      storage
        .resolve_system_file(Path::new("config/runtime.json"))
        .unwrap(),
      root
        .join("system/config/runtime.json")
        .canonicalize()
        .unwrap()
    );
    for invalid in [
      Path::new(""),
      Path::new("../outside"),
      Path::new("config/../../outside"),
      root.as_path(),
    ] {
      assert_eq!(
        storage.resolve_system_file(invalid).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
      );
    }
    assert_eq!(
      storage
        .resolve_system_file(Path::new("config"))
        .unwrap_err()
        .kind(),
      io::ErrorKind::InvalidInput
    );
    assert_eq!(
      storage
        .resolve_system_file(Path::new("missing.json"))
        .unwrap_err()
        .kind(),
      io::ErrorKind::NotFound
    );
    std::fs::remove_dir_all(root).unwrap();
  }

  #[cfg(any(unix, windows))]
  #[test]
  fn linked_system_root_is_supported_but_nested_escape_is_rejected() {
    let nonce = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos();
    let root = std::env::temp_dir().join(format!("tui system links-{nonce}"));
    let target = root.join("runtime files");
    let deployment = root.join("deployment");
    let outside = root.join("outside");
    std::fs::create_dir_all(&deployment).unwrap();
    std::fs::create_dir_all(target.join("config")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(target.join("config/runtime.json"), b"{}").unwrap();
    std::fs::write(outside.join("secret.json"), b"private").unwrap();
    link_directory(&target, &deployment.join("system"));
    link_directory(&outside, &target.join("escape"));
    let mut log = LogService::new();
    let storage = StorageService::new(deployment.clone(), &mut log).unwrap();
    assert_eq!(
      storage
        .resolve_system_file(Path::new("config/runtime.json"))
        .unwrap(),
      target.join("config/runtime.json").canonicalize().unwrap()
    );
    assert_eq!(
      storage
        .resolve_system_file(Path::new("escape/secret.json"))
        .unwrap_err()
        .kind(),
      io::ErrorKind::PermissionDenied
    );
    #[cfg(windows)]
    {
      std::fs::remove_dir(target.join("escape")).unwrap();
      std::fs::remove_dir(deployment.join("system")).unwrap();
    }
    #[cfg(unix)]
    {
      std::fs::remove_file(target.join("escape")).unwrap();
      std::fs::remove_file(deployment.join("system")).unwrap();
    }
    assert_eq!(
      std::fs::read(outside.join("secret.json")).unwrap(),
      b"private"
    );
    std::fs::remove_dir_all(root).unwrap();
  }

  #[cfg(unix)]
  fn link_directory(target: &Path, link: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
  }

  #[cfg(windows)]
  fn link_directory(target: &Path, link: &Path) {
    // Junctions work without the elevated privilege required by Windows symlinks.
    let output = std::process::Command::new("powershell.exe")
      .args(["-NoProfile", "-NonInteractive", "-Command",
        "$ErrorActionPreference='Stop'; New-Item -ItemType Junction -Path $env:TG_TEST_LINK -Target $env:TG_TEST_TARGET | Out-Null"])
      .env("TG_TEST_LINK", link)
      .env("TG_TEST_TARGET", target)
      .output().unwrap();
    assert!(
      output.status.success(),
      "create directory junction: {}",
      String::from_utf8_lossy(&output.stderr)
    );
  }

  #[test]
  fn clearing_one_subtree_leaves_every_other_marker_untouched() {
    let root = std::env::temp_dir().join(format!(
      "tg-clear-scopes-{}-{}",
      std::process::id(),
      std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos()
    ));
    let mut log = LogService::new();
    let mut storage = StorageService::new(root.clone(), &mut log).unwrap();
    let dirs = [
      storage.cache_dir_path(),
      storage.screenshot_dir_path(),
      storage.recording_dir_path(),
      storage.log_dir_path(),
      storage.mod_dir_path(),
      storage.profiles_dir_path(),
      root.join("assets"),
    ];
    for selected in 0..=6 {
      for dir in &dirs {
        std::fs::write(dir.join("marker"), b"preserve").unwrap();
      }
      match selected {
        0 => storage.clear_cache(&mut log),
        1 => storage.clear_screenshot(&mut log),
        2 => storage.clear_recording(&mut log),
        3 => storage.clear_log(&mut log),
        4 => storage.clear_mod(&mut log),
        5 => storage.clear_profiles(&mut log),
        _ => storage.clear_data(&mut log),
      }
      .unwrap();
      for (index, dir) in dirs.iter().enumerate() {
        assert!(dir.is_dir());
        let marker = dir.join("marker");
        if index != 6 && (selected == 6 || selected == index) {
          assert!(!marker.exists());
        } else {
          assert_eq!(std::fs::read(marker).unwrap(), b"preserve");
        }
      }
    }
    std::fs::remove_dir_all(root).unwrap();
  }

  #[cfg(any(windows, unix))]
  #[test]
  fn usage_and_cleanup_do_not_follow_directory_links() {
    let root = std::env::temp_dir().join(format!(
      "tg-usage-link-{}",
      std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos()
    ));
    let source = root.join("data");
    let outside = root.join("outside");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("marker"), b"keep").unwrap();
    let link = source.join("cache");
    link_directory(&outside, &link);
    let storage = StorageService::from_root_for_test(root.clone());
    let (totals, _) = crate::usage::scan(&root, || false).unwrap();
    assert_eq!(totals[0], Some(4));
    assert_eq!(totals[1], Some(0));
    assert!(storage.clear_cache(&mut LogService::new()).is_err());
    assert_eq!(std::fs::read(outside.join("marker")).unwrap(), b"keep");
    std::fs::remove_dir_all(root).unwrap();
  }
}
