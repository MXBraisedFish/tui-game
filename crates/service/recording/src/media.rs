//! Mutate cached media records without guessing companion names.
use super::load_recording_playback_metadata;
use std::{fs, io, path::Path};

/// File identity and timestamps for one cached media document.
pub struct MediaFile {
  /// Absolute or deployment-relative path from the requested directory.
  pub path: std::path::PathBuf,
  /// Length and creation time used for stale-result detection.
  pub version: (u64, Option<std::time::SystemTime>),
  /// Modification time used for sorting and change detection.
  pub modified: std::time::SystemTime,
}

/// Enumerate regular JSON files, discarding partial results on cancellation.
///
/// # Errors
///
/// Return an I/O error when reading a directory or metadata fails, or the operation is cancelled.
pub fn scan(directory: &Path, cancelled: impl Fn() -> bool) -> io::Result<Vec<MediaFile>> {
  let mut entries = Vec::new();
  for item in fs::read_dir(directory)? {
    if cancelled() {
      return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
    }
    let item = item?;
    let path = item.path();
    if !item.file_type()?.is_file() || path.extension().and_then(|v| v.to_str()) != Some("json") {
      continue;
    }
    let metadata = item.metadata()?;
    entries.push(MediaFile {
      path,
      version: (metadata.len(), metadata.created().ok()),
      modified: metadata
        .modified()
        .unwrap_or(std::time::SystemTime::UNIX_EPOCH),
    });
  }
  Ok(entries)
}

fn check(directory: &Path, path: &Path) -> io::Result<()> {
  if path.parent() != Some(directory)
    || path.extension().and_then(|v| v.to_str()) != Some("json")
    || !fs::symlink_metadata(path)?.file_type().is_file()
    || fs::symlink_metadata(directory)?.is_symlink()
  {
    return Err(io::Error::other("invalid media source"));
  }
  Ok(())
}

/// Rename the JSON record without changing any reference in its body.
///
/// # Arguments
///
/// * `directory` - Active cache directory.
/// * `path` - Existing record.
/// * `target` - New sibling name.
///
/// # Errors
/// Reject non-regular files, path escapes, conflicts and filesystem failures.
pub fn rename(directory: &Path, path: &Path, target: &Path) -> io::Result<()> {
  check(directory, path)?;
  if target.parent() != Some(directory) || target.extension() != path.extension() {
    return Err(io::Error::other("invalid media name"));
  }
  if path == target {
    return Ok(());
  }
  // Create the new directory entry atomically without replacing a competing writer.
  fs::hard_link(path, target)?;
  if let Err(error) = fs::remove_file(path) {
    let _ = fs::remove_file(target);
    return Err(error);
  }
  Ok(())
}

/// Delete a record and return whether audio may have been retained.
///
/// # Arguments
///
/// * `directory` - Active cache directory.
/// * `path` - Existing record.
/// * `recording` - Whether this record can reference audio.
///
/// # Errors
/// Return an error if the source cannot be validated or removed.
pub fn delete(directory: &Path, path: &Path, recording: bool) -> io::Result<bool> {
  check(directory, path)?;
  let mut retained = false;
  let mut owned = None;
  if recording {
    if let Some(meta) = load_recording_playback_metadata(path) {
      if let Some(audio) = meta.audio {
        retained = true;
        let expected = chrono::DateTime::parse_from_rfc3339(&meta.started_at)
          .ok()
          .map(|time| {
            time
              .with_timezone(&chrono::Local)
              .format("%Y%m%d_%H%M%S_%3f.audio.wav")
              .to_string()
          });
        if expected.as_deref() == audio.path.file_name().and_then(|s| s.to_str())
          && expected.is_some()
          && fs::symlink_metadata(&audio.path).is_ok_and(|m| m.file_type().is_file())
          && exclusive(directory, path, &audio.path)
        {
          owned = Some(audio.path);
        }
      }
    } else {
      retained = true;
    }
  }
  fs::remove_file(path)?;
  if let Some(audio) = owned {
    retained = fs::remove_file(audio).is_err();
  }
  Ok(retained)
}

fn exclusive(directory: &Path, path: &Path, audio: &Path) -> bool {
  let Ok(mut entries) = fs::read_dir(directory) else {
    return false;
  };
  entries.all(|item| {
    let Ok(item) = item else { return false };
    let other = item.path();
    if other == path
      || !other
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("json"))
    {
      return true;
    }
    check(directory, &other).is_ok()
      && load_recording_playback_metadata(&other).is_some_and(|meta| {
        meta
          .audio
          .is_none_or(|a| !a.path.as_os_str().eq_ignore_ascii_case(audio.as_os_str()))
      })
  })
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
  };

  struct TestDirectory(PathBuf);

  impl TestDirectory {
    fn new() -> Self {
      static NEXT: AtomicU64 = AtomicU64::new(0);
      let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
      let path = std::env::temp_dir().join(format!(
        "tg-media-{}-{nonce}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
      ));
      fs::create_dir_all(&path).unwrap();
      Self(path)
    }
  }

  impl Drop for TestDirectory {
    fn drop(&mut self) {
      let _ = fs::remove_dir_all(&self.0);
    }
  }

  fn recording(directory: &Path, name: &str, audio: &str, started_at: &str) -> PathBuf {
    let path = directory.join(name);
    let document = serde_json::json!({
      "schema_version":super::super::MEDIA_MANIFEST_VERSION,
      "started_at":started_at,
      "finished_at":started_at,
      "frame_rate":30,
      "canvas":{"max_width":1,"max_height":1},
      "duration_us":{"active":1000,"paused":0,"wall":1000},
      "audio":{"file":audio,"codec":"pcm_s16le","sample_rate":44100,"channels":2,"duration_us":1000},
      "palette":[],"initial":{"width":1,"height":1,"rows":[]},"events":[]
    });
    fs::write(&path, serde_json::to_vec(&document).unwrap()).unwrap();
    path
  }

  #[test]
  fn rename_preserves_audio_reference_and_audio_file() {
    let directory = TestDirectory::new();
    let started = chrono::Local::now();
    let started_at = started.to_rfc3339_opts(chrono::SecondsFormat::Millis, false);
    let audio = started.format("%Y%m%d_%H%M%S_%3f.audio.wav").to_string();
    let source = recording(&directory.0, "first.json", &audio, &started_at);
    let audio_path = directory.0.join(&audio);
    fs::write(&audio_path, b"audio").unwrap();
    let target = directory.0.join("renamed.json");

    rename(&directory.0, &source, &target).unwrap();

    let document: serde_json::Value = serde_json::from_slice(&fs::read(&target).unwrap()).unwrap();
    assert_eq!(document["audio"]["file"], audio);
    assert_eq!(fs::read(&audio_path).unwrap(), b"audio");
    assert!(!source.exists());
  }

  #[test]
  fn shared_audio_is_removed_only_after_the_last_record() {
    let directory = TestDirectory::new();
    let started = chrono::Local::now();
    let started_at = started.to_rfc3339_opts(chrono::SecondsFormat::Millis, false);
    let audio = started.format("%Y%m%d_%H%M%S_%3f.audio.wav").to_string();
    let first = recording(&directory.0, "first.json", &audio, &started_at);
    let second = recording(&directory.0, "second.json", &audio, &started_at);
    let audio_path = directory.0.join(audio);
    fs::write(&audio_path, b"audio").unwrap();

    assert!(delete(&directory.0, &first, true).unwrap());
    assert!(!delete(&directory.0, &second, true).unwrap());
    assert!(!audio_path.exists());
  }

  #[test]
  fn malformed_neighbor_keeps_audio_as_unverified() {
    let directory = TestDirectory::new();
    let started = chrono::Local::now();
    let started_at = started.to_rfc3339_opts(chrono::SecondsFormat::Millis, false);
    let audio = started.format("%Y%m%d_%H%M%S_%3f.audio.wav").to_string();
    let source = recording(&directory.0, "first.json", &audio, &started_at);
    let audio_path = directory.0.join(audio);
    fs::write(&audio_path, b"audio").unwrap();
    fs::write(directory.0.join("damaged.json"), b"{").unwrap();

    assert!(delete(&directory.0, &source, true).unwrap());
    assert!(audio_path.exists());
  }

  #[test]
  fn scan_ignores_companions_and_never_returns_partial_results() {
    let directory = TestDirectory::new();
    fs::write(directory.0.join("one.json"), b"{}").unwrap();
    fs::write(directory.0.join("one.wav"), b"sound").unwrap();
    fs::create_dir(directory.0.join("nested.json")).unwrap();
    assert!(scan(&directory.0, || true).is_err());
    let files = scan(&directory.0, || false).unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, directory.0.join("one.json"));
    assert_eq!(files[0].version.0, 2);
  }

  #[test]
  fn screenshot_deletion_does_not_remove_audio() {
    let directory = TestDirectory::new();
    let source = directory.0.join("capture.json");
    let audio = directory.0.join("capture.audio.wav");
    fs::write(&source, b"{}").unwrap();
    fs::write(&audio, b"unrelated").unwrap();

    assert!(!delete(&directory.0, &source, false).unwrap());
    assert!(audio.exists());
  }
}
