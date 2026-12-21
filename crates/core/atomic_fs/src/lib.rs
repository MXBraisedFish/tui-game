//! File replacement using a sibling temporary file and a recoverable backup.
//!
//! # Examples
//!
//! ```rust
//! use std::path::{Path, PathBuf};
//! use tg_core_atomic_fs::temporary_path;
//!
//! assert_eq!(temporary_path(Path::new("profile.json")), PathBuf::from("profile.json.tmp"));
//! ```

use std::sync::atomic::{AtomicU64, Ordering};
use std::{
  fs::{self, OpenOptions},
  io::{self, Write},
  path::{Path, PathBuf},
};

// Lock stripes serialize sibling replacement without retaining a path registry.
fn file_lock(path: &Path) -> std::sync::MutexGuard<'static, ()> {
  use std::hash::{Hash, Hasher};
  static LOCKS: [std::sync::Mutex<()>; 64] = [const { std::sync::Mutex::new(()) }; 64];
  let mut hash = std::collections::hash_map::DefaultHasher::new();
  path
    .file_name()
    .unwrap_or_default()
    .to_string_lossy()
    .to_lowercase()
    .hash(&mut hash);
  LOCKS[hash.finish() as usize % LOCKS.len()]
    .lock()
    .unwrap_or_else(|e| e.into_inner())
}
/// Restore the last committed backup after interrupted replacement.
///
/// # Errors
/// Return an I/O error when recovery fails.
pub fn recover_backup(path: &Path) -> io::Result<()> {
  let _guard = file_lock(path);
  restore_previous(path)?;
  let tmp = temporary_path(path);
  if tmp.is_file() {
    fs::remove_file(tmp)?;
  }
  for tmp in unique_sibling_candidates(path, "tmp")? {
    fs::remove_file(tmp)?;
  }
  Ok(())
}
fn restore_previous(path: &Path) -> io::Result<()> {
  let backup = recovery_backup_path(path)?;
  if !path.try_exists()?
    && let Some(backup) = backup
  {
    fs::rename(backup, path)?;
  }
  Ok(())
}

fn recovery_backup_path(path: &Path) -> io::Result<Option<PathBuf>> {
  let deterministic = backup_path(path);
  if deterministic.is_file() && !deterministic.is_symlink() {
    return Ok(Some(deterministic));
  }
  let mut candidates = unique_sibling_candidates(path, "bak")?;
  candidates.sort();
  Ok(candidates.pop())
}

fn unique_sibling_candidates(path: &Path, suffix: &str) -> io::Result<Vec<PathBuf>> {
  let Some(parent) = path.parent() else {
    return Ok(Vec::new());
  };
  let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
    return Ok(Vec::new());
  };
  let prefix = format!(".{file_name}.{suffix}.");
  let candidates = fs::read_dir(parent)?
    .filter_map(Result::ok)
    .filter_map(|entry| {
      let name = entry.file_name();
      let name = name.to_str()?;
      name.starts_with(&prefix).then_some(entry.path())
    })
    .collect::<Vec<_>>();
  Ok(candidates)
}
/// Replace a file with the supplied bytes using a temporary sibling and backup.
///
/// # Arguments
///
/// * `path` - The filesystem path to read, write, or resolve.
/// * `bytes` - The binary payload.
/// * `durable` - Whether to synchronize the temporary file before replacing the destination.
///
/// # Errors
///
/// Propagate I/O errors from opening, writing, flushing, synchronizing, or renaming the
/// replacement file.
pub fn atomic_write(path: &Path, bytes: &[u8], durable: bool) -> io::Result<()> {
  atomic_write_checked(path, bytes, durable, || Ok(()))
}

/// Check cancellation after flushing the temporary file and before replacing the original.
///
/// # Arguments
///
/// * `path` - Destination file.
/// * `bytes` - Complete replacement contents.
/// * `durable` - Synchronize the temporary file before committing.
/// * `before_commit` - Reject a cancelled operation without changing the destination.
///
/// # Errors
///
/// Propagate write, synchronization, cancellation and replacement failures.
pub fn atomic_write_checked(
  path: &Path,
  bytes: &[u8],
  durable: bool,
  before_commit: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
  replace_checked(path, durable, before_commit, |temporary| {
    let mut file = OpenOptions::new()
      .create_new(true)
      .truncate(true)
      .write(true)
      .open(temporary)?;
    file.write_all(bytes)?;
    file.flush()
  })
}

/// Write a complete temporary file and replace the destination, restoring its backup on rename
/// failure.
///
/// # Arguments
///
/// * `path` - The filesystem path to read, write, or resolve.
/// * `durable` - Whether to synchronize the temporary file before replacing the destination.
/// * `write` - The callback that writes the complete temporary file.
///
/// # Errors
///
/// Propagate the writer callback's error or an I/O error while synchronizing or renaming files.
/// Failed replacement attempts remove the temporary file and attempt to restore the backup.
pub fn atomic_replace_with(
  path: &Path,
  durable: bool,
  write: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
  replace_checked(path, durable, || Ok(()), write)
}

fn replace_checked(
  path: &Path,
  durable: bool,
  before_commit: impl FnOnce() -> io::Result<()>,
  write: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
  let _guard = file_lock(path);
  restore_previous(path)?;
  if path.is_dir() {
    return Err(io::Error::from(io::ErrorKind::IsADirectory));
  }
  struct Cleanup(PathBuf);
  impl Drop for Cleanup {
    fn drop(&mut self) {
      let _ = fs::remove_file(&self.0);
    }
  }
  let temporary = unique_sibling(path, "tmp");
  let _cleanup = Cleanup(temporary.clone());
  let backup = unique_sibling(path, "bak");
  if let Err(error) = write(&temporary) {
    let _ = fs::remove_file(&temporary);
    return Err(error);
  }
  if durable {
    let sync_result = OpenOptions::new()
      .read(true)
      .write(true)
      .open(&temporary)
      .and_then(|file| file.sync_all());
    if let Err(error) = sync_result {
      let _ = fs::remove_file(&temporary);
      return Err(error);
    }
  }

  before_commit()?;
  let had_original = path.try_exists()?;
  if had_original {
    let _ = fs::remove_file(&backup);
    if let Err(error) = fs::rename(path, &backup) {
      let _ = fs::remove_file(&temporary);
      return Err(error);
    }
  }
  match fs::rename(&temporary, path) {
    Ok(()) => {
      if had_original {
        fs::remove_file(&backup).map_err(|cleanup_error| {
          io::Error::other(format!(
            "replacement committed but backup cleanup failed: {cleanup_error}"
          ))
        })?;
      }
      Ok(())
    }
    Err(error) => {
      if had_original && let Err(rollback_error) = fs::rename(&backup, path) {
        return Err(io::Error::other(format!(
          "replacement failed: {error}; rollback failed: {rollback_error}"
        )));
      }
      let _ = fs::remove_file(temporary);
      Err(error)
    }
  }
}

/// Return the sibling path ending in `.tmp` used by atomic replacement.
pub fn temporary_path(path: &Path) -> PathBuf {
  let extension = path
    .extension()
    .and_then(|value| value.to_str())
    .map(|value| format!("{value}.tmp"))
    .unwrap_or_else(|| "tmp".to_string());
  path.with_extension(extension)
}

fn backup_path(path: &Path) -> PathBuf {
  let extension = path
    .extension()
    .and_then(|value| value.to_str())
    .map(|value| format!("{value}.bak"))
    .unwrap_or_else(|| "bak".to_string());
  path.with_extension(extension)
}

fn unique_sibling(path: &Path, suffix: &str) -> PathBuf {
  static NEXT_ID: AtomicU64 = AtomicU64::new(1);
  let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
  let file = path
    .file_name()
    .and_then(|name| name.to_str())
    .unwrap_or("file");
  path.with_file_name(format!(".{file}.{suffix}.{}.{}", std::process::id(), id))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn cancellation_before_commit_preserves_original() {
    let path = std::env::temp_dir().join(format!("tg-commit-{}.txt", std::process::id()));
    std::fs::write(&path, b"original").unwrap();
    let rejected = super::atomic_write_checked(&path, b"new", true, || {
      Err(std::io::ErrorKind::Interrupted.into())
    });
    assert_eq!(
      rejected.unwrap_err().kind(),
      std::io::ErrorKind::Interrupted
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"original");
    assert!(!super::temporary_path(&path).exists());
    std::fs::remove_file(path).unwrap();
  }

  #[test]
  fn simultaneous_replacements_and_recovery() {
    let root = std::env::temp_dir().join(format!("tg_commit_{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let path = root.join("save");
    std::thread::scope(|scope| {
      for i in 0..16 {
        let path = &path;
        scope.spawn(move || atomic_write(path, &[i; 8192], true).unwrap());
      }
    });
    let data = fs::read(&path).unwrap();
    assert_eq!(data, vec![data[0]; 8192]);
    fs::rename(&path, backup_path(&path)).unwrap();
    fs::write(temporary_path(&path), b"incomplete").unwrap();
    recover_backup(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), data);
    fs::remove_dir_all(root).unwrap();
  }
  #[test]
  fn replaces_complete_file_and_removes_temporary_files() {
    let dir = std::env::temp_dir().join(format!("tg_atomic_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("profile.json");
    fs::write(&path, b"old").unwrap();
    atomic_write(&path, b"new", false).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"new");
    assert!(!dir.join("profile.json.tmp").exists());
    assert!(!dir.join("profile.json.bak").exists());
    let _ = fs::remove_dir_all(dir);
  }

  #[test]
  fn preserves_user_named_tmp_and_backup_siblings() {
    let dir = std::env::temp_dir().join(format!("tg_atomic_collision_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("profile.json");
    let tmp = dir.join("profile.json.tmp");
    let backup = dir.join("profile.json.bak");
    fs::write(&path, b"old").unwrap();
    fs::write(&tmp, b"user tmp").unwrap();
    fs::write(&backup, b"user backup").unwrap();

    atomic_write(&path, b"new", false).unwrap();

    assert_eq!(fs::read(&path).unwrap(), b"new");
    assert_eq!(fs::read(&tmp).unwrap(), b"user tmp");
    assert_eq!(fs::read(&backup).unwrap(), b"user backup");
    let _ = fs::remove_dir_all(dir);
  }

  #[test]
  fn failed_write_keeps_the_original_and_removes_temporary_file() {
    let dir = std::env::temp_dir().join(format!("tg_atomic_failure_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("profile.json");
    fs::write(&path, b"old").unwrap();

    let error = atomic_replace_with(&path, false, |temporary| {
      fs::write(temporary, b"incomplete")?;
      Err(io::Error::other("interrupted"))
    })
    .unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::Other);
    assert_eq!(fs::read(&path).unwrap(), b"old");
    assert!(!dir.join("profile.json.tmp").exists());
    let _ = fs::remove_dir_all(dir);
  }
}
