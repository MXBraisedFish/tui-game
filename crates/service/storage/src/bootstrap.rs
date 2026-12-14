//! Creation of the deployment storage layout needed by runtime services.

use std::fs;
use std::io::ErrorKind;
use std::{io, path::Path};

use super::layout;
use super::service::StorageService;
use tg_service_log::{LogService, LogSource};

/// Create the deployment data directories and initialize required profile files.
///
/// # Errors
///
/// Return an I/O error when required deployment directories or initial profile files cannot be
/// created.
pub fn ensure_storage_layout(storage: &StorageService, log: &mut LogService) -> io::Result<()> {
  ensure_required_directories(storage, log, storage.root_dir())?;
  let _ = fs::create_dir_all(storage.system_dir_path());
  tg_core_atomic_fs::recover_backup(&storage.profile_language_path())?;
  ensure_default_files(storage, log, storage.root_dir())
}

pub(super) fn repair_subtree(
  storage: &StorageService,
  log: &mut LogService,
  target: &Path,
) -> io::Result<()> {
  ensure_required_directories(storage, log, target)?;
  ensure_default_files(storage, log, target)
}

fn ensure_required_directories(
  storage: &StorageService,
  log: &mut LogService,
  target: &Path,
) -> io::Result<()> {
  for relative_dir in layout::REQUIRED_DIRECTORIES {
    let path = storage.path(relative_dir);
    if !path.starts_with(target) {
      continue;
    }
    if let Err(error) = fs::create_dir_all(&path) {
      let detail = format!(
        "create required storage directory {}: {error}",
        path.display()
      );
      log.fatal_message(
        LogSource::Boot,
        tg_service_log::HostLogMessage::new(
          "log_info.operation.failed",
          "Host operation {operation} failed for {target}: {error}",
        )
        .param("operation", "create_required_directory")
        .param("target", path.display().to_string())
        .param("error", error.to_string()),
      );
      return Err(io::Error::new(error.kind(), detail));
    }
  }
  Ok(())
}

fn ensure_default_files(
  storage: &StorageService,
  log: &mut LogService,
  target: &Path,
) -> io::Result<()> {
  for (relative_file, default_content) in layout::DEFAULT_FILES {
    let path = storage.path(relative_file);
    if !path.starts_with(target) {
      continue;
    }
    if path.starts_with(storage.profiles_dir_path()) {
      tg_core_atomic_fs::recover_backup(&path)?;
    }
    match fs::symlink_metadata(&path) {
      Ok(metadata) => {
        if metadata.is_file() {
          const OLD_EMPTY_PACKAGE_STATE: &[u8] = br#"{"games":{},"screensavers":{}}"#;
          if *relative_file == layout::PROFILE_PACKAGE_STATE_FILE
            && metadata.len() == OLD_EMPTY_PACKAGE_STATE.len() as u64
            && fs::read(&path).is_ok_and(|data| data == OLD_EMPTY_PACKAGE_STATE)
          {
            let _: crate::PackageStateProfile = serde_json::from_str(default_content)?;
            tg_core_atomic_fs::atomic_write(&path, default_content.as_bytes(), true)?;
          }
          continue;
        }
        return Err(io::Error::new(
          ErrorKind::InvalidData,
          "unexpected storage file type",
        ));
      }
      Err(error) => {
        if error.kind() != ErrorKind::NotFound {
          log.warn_operation_failed(
            LogSource::Storage,
            "inspect_default_file",
            path.display().to_string(),
            error.to_string(),
          );
          return Err(with_path_context(
            "inspect default storage file",
            &path,
            error,
          ));
        }
      }
    }
    if let Some(parent) = path.parent()
      && let Err(error) = fs::create_dir_all(parent)
    {
      log.error_operation_failed(
        LogSource::Storage,
        "create_default_parent",
        parent.display().to_string(),
        error.to_string(),
      );
      return Err(with_path_context(
        "create default storage parent",
        parent,
        error,
      ));
    }
    if let Err(error) = tg_core_atomic_fs::atomic_write(&path, default_content.as_bytes(), false) {
      log.error_operation_failed(
        LogSource::Storage,
        "create_default_file",
        path.display().to_string(),
        error.to_string(),
      );
      return Err(with_path_context(
        "create default storage file",
        &path,
        error,
      ));
    }
  }
  Ok(())
}

fn with_path_context(operation: &str, path: &Path, error: io::Error) -> io::Error {
  io::Error::new(
    error.kind(),
    format!("{operation} {}: {error}", path.display()),
  )
}
