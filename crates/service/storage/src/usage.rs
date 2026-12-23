//! Aggregate deployment storage usage in a cancellable background job.
use crate::{StorageService, layout};
use crossbeam_channel::TryRecvError;
use std::{
  fs,
  path::{Path, PathBuf},
};
use tg_service_async::{AsyncRuntime, Rejection, TaskHandle, TaskStatusEvent};

/// Ordered paths for the deployment total and its overlapping subtotals.
pub const USAGE_PATHS: [&str; 6] = [
  "",
  layout::DATA_DIR,
  layout::DATA_CACHE_DIR,
  layout::DATA_LOG_DIR,
  layout::DATA_PROFILES_DIR,
  layout::DATA_MOD_DIR,
];
type Sizes = [Option<u64>; USAGE_PATHS.len()];

/// Page-owned subscription. Dropping it cancels pending traversal.
pub struct StorageScan {
  task: Result<TaskHandle<Sizes>, Rejection>,
}

impl StorageScan {
  /// Return the reason scheduling failed, if any.
  pub fn rejection(&self) -> Option<Rejection> {
    self.task.as_ref().err().copied()
  }

  /// Poll once without blocking. Rejected or interrupted scans yield unknown totals.
  pub fn poll(&self) -> Option<Sizes> {
    let Ok(handle) = &self.task else {
      return Some([None; USAGE_PATHS.len()]);
    };
    match handle.poll() {
      Ok(sizes) => Some(sizes),
      Err(TryRecvError::Empty) => None,
      Err(TryRecvError::Disconnected) => Some([None; USAGE_PATHS.len()]),
    }
  }
}

impl StorageService {
  /// Schedule one scan on the shared worker pool and retain any admission rejection.
  pub fn scan_usage<E: From<TaskStatusEvent> + Send + 'static>(
    &self,
    runtime: &AsyncRuntime<E>,
  ) -> StorageScan {
    let root = self.root_dir().to_owned();
    let task = runtime.submit_handle(move |token| {
      scan(&root, || token.is_cancelled()).map_or([None; USAGE_PATHS.len()], |(sizes, _)| sizes)
    });
    StorageScan { task }
  }
}

pub(super) fn scan(root: &Path, mut cancelled: impl FnMut() -> bool) -> Option<(Sizes, usize)> {
  let paths = USAGE_PATHS.map(|p| root.join(p));
  let mut sizes = [Some(0u64); USAGE_PATHS.len()];
  let mut visited = 0;
  let mut stack = vec![(root.to_owned(), 0)];
  while let Some((dir, depth)) = stack.pop() {
    if cancelled() {
      return None;
    }
    if depth > 0
      && !fs::symlink_metadata(&dir).is_ok_and(|meta| meta.is_dir() && !meta.is_symlink())
    {
      mark_unknown(&dir, &paths, &mut sizes);
      continue;
    }
    let Ok(entries) = fs::read_dir(&dir) else {
      mark_unknown(&dir, &paths, &mut sizes);
      continue;
    };
    for item in entries {
      if cancelled() {
        return None;
      }
      visited += 1;
      if visited > 1_000_000 {
        return Some(([None; USAGE_PATHS.len()], visited));
      }
      let Ok(item) = item else {
        mark_unknown(&dir, &paths, &mut sizes);
        continue;
      };
      let path = item.path();
      let Ok(meta) = fs::symlink_metadata(&path) else {
        mark_unknown(&path, &paths, &mut sizes);
        continue;
      };
      if meta.is_symlink() {
        continue;
      }
      #[cfg(windows)]
      if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
        continue;
      }
      if meta.is_dir() {
        if depth >= 128 {
          mark_unknown(&path, &paths, &mut sizes);
        } else {
          stack.push((path, depth + 1));
        }
      } else if meta.is_file() {
        for (prefix, total) in paths.iter().zip(&mut sizes) {
          if path.starts_with(prefix) {
            *total = total.and_then(|size| size.checked_add(meta.len()));
          }
        }
      }
    }
  }
  Some((sizes, visited))
}
fn mark_unknown(path: &Path, paths: &[PathBuf; USAGE_PATHS.len()], sizes: &mut Sizes) {
  for (prefix, total) in paths.iter().zip(sizes) {
    if path.starts_with(prefix) || prefix.starts_with(path) {
      *total = None;
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::time::Instant;

  #[test]
  fn rejected_scan_retains_the_reason_and_returns_unknown_sizes() {
    let runtime = AsyncRuntime::<TaskStatusEvent>::with_worker_count(1);
    runtime.stop_admission();
    let storage = StorageService::from_root_for_test(std::env::temp_dir());
    let scan = storage.scan_usage(&runtime);
    assert_eq!(scan.rejection(), Some(Rejection::Closed));
    assert_eq!(scan.poll(), Some([None; USAGE_PATHS.len()]));
  }

  #[test]
  fn single_walk_totals_and_cancellation() {
    let root = std::env::temp_dir().join(format!(
      "tg-usage-{}-{}",
      std::process::id(),
      std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    assert_eq!(
      scan(&root, || false).unwrap().0,
      [Some(0); USAGE_PATHS.len()]
    );
    let cache = root.join("data/cache");
    fs::create_dir_all(&cache).unwrap();
    fs::write(root.join("a"), b"123").unwrap();
    fs::write(root.join("data/b"), b"12").unwrap();
    for i in 0..1000 {
      fs::write(cache.join(i.to_string()), b"1234").unwrap();
    }
    let (sizes, count) = scan(&root, || false).unwrap();
    assert_eq!(count, 1004);
    assert_eq!(
      sizes,
      [
        Some(4005),
        Some(4002),
        Some(4000),
        Some(0),
        Some(0),
        Some(0)
      ]
    );
    let mut calls = 0;
    let start = Instant::now();
    assert!(
      scan(&root, || {
        calls += 1;
        calls > 10
      })
      .is_none()
    );
    println!("walks=1 entries={count} cancellation={:?}", start.elapsed());
    let runtime = AsyncRuntime::<TaskStatusEvent>::with_worker_count(1);
    let storage = StorageService::from_root_for_test(root.clone());
    let handle = storage.scan_usage(&runtime);
    let mut samples = Vec::new();
    loop {
      let start = Instant::now();
      let result = handle.poll();
      samples.push(start.elapsed());
      if let Some(result) = result {
        assert_eq!(result, sizes);
        break;
      }
      std::thread::sleep(std::time::Duration::from_micros(100));
      assert!(samples.len() < 10000);
    }
    samples.sort();
    println!(
      "poll n={} p50={:?} p95={:?} max={:?}",
      samples.len(),
      samples[samples.len() / 2],
      samples[samples.len() * 95 / 100],
      samples.last().unwrap()
    );
    fs::write(cache.join("new"), b"changed").unwrap();
    let deep = cache.join("d/".repeat(130));
    fs::create_dir_all(&deep).unwrap();
    let (partial, _) = scan(&root, || false).unwrap();
    assert_eq!(partial[..3], [None; 3]);
    assert_eq!(partial[3], Some(0));
    fs::remove_dir_all(cache.join("d")).unwrap();
    assert_eq!(scan(&root, || false).unwrap().0[0], Some(4012));
    fs::remove_dir_all(root).unwrap();
  }
}
