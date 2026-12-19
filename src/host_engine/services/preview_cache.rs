//! Non-blocking asynchronous package image preview cache for host UI presentation.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use tg_service_async::{AsyncRuntime, TaskId, TaskStatusEvent};
use tg_service_image::{ImageConvertMode, ImageConvertParams, ImageEvent, ImageService};
use tg_service_package::PackageImageMode;

const MAX_PACKAGE_IMAGE_CACHE_ENTRIES: usize = 64;

/// Convert a package manifest image rendering mode to the image service mode.
pub fn package_image_convert_mode(mode: PackageImageMode) -> ImageConvertMode {
  match mode {
    PackageImageMode::HalfBlock => ImageConvertMode::HalfBlock,
    PackageImageMode::MixBlock => ImageConvertMode::MixBlock,
  }
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct PackageImageCacheKey {
  image_path: String,
  mode: ImageConvertMode,
  background: [u8; 3],
  output_width: Option<u32>,
  output_height: Option<u32>,
  crop_x: i32,
  crop_y: i32,
  crop_width: Option<u32>,
  crop_height: Option<u32>,
  square_crop: bool,
  scale_bits: u64,
  anti_alias_bits: u64,
}

impl PackageImageCacheKey {
  fn from_params(params: &ImageConvertParams) -> Self {
    Self {
      image_path: params.image_path.clone(),
      mode: params.mode,
      background: params.background,
      output_width: params.output_width,
      output_height: params.output_height,
      crop_x: params.crop_x,
      crop_y: params.crop_y,
      crop_width: params.crop_width,
      crop_height: params.crop_height,
      square_crop: params.square_crop,
      scale_bits: params.scale.to_bits(),
      anti_alias_bits: params.anti_alias.to_bits(),
    }
  }
}

/// Non-blocking cache mapping package image conversion parameters to rendered terminal text.
///
/// Rendering paths call [`Self::lookup_or_queue`] without blocking on disk reads or image
/// decoding; the host runtime submits queued work on [`AsyncRuntime`] and feeds completion events
/// back through [`Self::handle_image_event`].
#[derive(Default)]
pub struct PackagePreviewCache {
  snapshot_revision: Option<u64>,
  rendered: HashMap<PackageImageCacheKey, Option<Arc<str>>>,
  insertion_order: VecDeque<PackageImageCacheKey>,
  in_flight: HashMap<TaskId, (u64, PackageImageCacheKey)>,
  pending_keys: HashSet<PackageImageCacheKey>,
  queued: Vec<(PackageImageCacheKey, ImageConvertParams)>,
}

impl PackagePreviewCache {
  /// Create an empty package preview cache.
  pub fn new() -> Self {
    Self::default()
  }

  /// Return a cached preview for `params`, or enqueue an asynchronous conversion on miss.
  ///
  /// Never performs filesystem or image decoding work synchronously.
  pub fn lookup_or_queue(
    &mut self,
    snapshot_revision: u64,
    params: ImageConvertParams,
  ) -> Option<Arc<str>> {
    self.sync_revision(snapshot_revision);
    let key = PackageImageCacheKey::from_params(&params);
    if let Some(cached) = self.rendered.get(&key) {
      return cached.clone();
    }
    if self.pending_keys.insert(key.clone()) {
      self.queued.push((key, params));
    }
    None
  }

  /// Submit all queued preview conversions to the background worker runtime.
  ///
  /// Return the number of newly submitted asynchronous tasks.
  pub fn submit_queued<E>(&mut self, image: &ImageService, runtime: &AsyncRuntime<E>) -> usize
  where
    E: From<ImageEvent> + From<TaskStatusEvent> + Send + 'static,
  {
    let Some(revision) = self.snapshot_revision else {
      self.queued.clear();
      return 0;
    };
    let queued = std::mem::take(&mut self.queued);
    let submitted = queued.len();
    for (key, params) in queued {
      let task_id = image.convert_async(runtime, params);
      self.in_flight.insert(task_id, (revision, key));
    }
    submitted
  }

  /// Apply an image completion or failure event owned by this cache.
  ///
  /// Return `true` when the event matched a live preview request and updated cached output so the
  /// host can schedule a redraw.
  pub fn handle_image_event(&mut self, event: &ImageEvent) -> bool {
    let (task_id, output) = match event {
      ImageEvent::ConvertFinished { task_id, output } => {
        (*task_id, Some(Arc::<str>::from(output.as_str())))
      }
      ImageEvent::Failed { task_id, .. } => (*task_id, None),
    };
    let Some((revision, key)) = self.in_flight.remove(&task_id) else {
      return false;
    };
    if self.snapshot_revision != Some(revision) {
      return false;
    }
    self.pending_keys.remove(&key);
    self.insert_cached(key, output.clone());
    output.is_some()
  }

  /// Release an in-flight entry whose background task aborted before emitting an image event.
  pub fn handle_task_aborted(&mut self, task_id: TaskId) {
    let Some((revision, key)) = self.in_flight.remove(&task_id) else {
      return;
    };
    if self.snapshot_revision == Some(revision) {
      self.pending_keys.remove(&key);
    }
  }

  /// Return the number of background image conversions currently awaiting completion.
  #[cfg(test)]
  pub(crate) fn in_flight_count(&self) -> usize {
    self.in_flight.len()
  }

  /// Synchronously resolve a preview for deterministic unit tests.
  #[cfg(test)]
  pub(crate) fn get_or_convert_sync(
    &mut self,
    snapshot_revision: u64,
    image_service: &mut ImageService,
    params: ImageConvertParams,
  ) -> Option<Arc<str>> {
    self.sync_revision(snapshot_revision);
    let key = PackageImageCacheKey::from_params(&params);
    if let Some(cached) = self.rendered.get(&key) {
      return cached.clone();
    }
    let rendered = image_service.convert(params).ok().map(Arc::<str>::from);
    self.insert_cached(key, rendered.clone());
    rendered
  }

  fn sync_revision(&mut self, snapshot_revision: u64) {
    if self.snapshot_revision != Some(snapshot_revision) {
      self.rendered.clear();
      self.insertion_order.clear();
      self.in_flight.clear();
      self.pending_keys.clear();
      self.queued.clear();
      self.snapshot_revision = Some(snapshot_revision);
    }
  }

  fn insert_cached(&mut self, key: PackageImageCacheKey, value: Option<Arc<str>>) {
    if !self.rendered.contains_key(&key) {
      if self.rendered.len() == MAX_PACKAGE_IMAGE_CACHE_ENTRIES
        && let Some(oldest) = self.insertion_order.pop_front()
      {
        self.rendered.remove(&oldest);
      }
      self.insertion_order.push_back(key.clone());
    }
    self.rendered.insert(key, value);
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use image::{Rgb, RgbImage};
  use std::path::PathBuf;
  use std::time::{Duration, Instant};

  #[derive(Debug)]
  enum TestEvent {
    Image(ImageEvent),
    Task,
  }

  impl From<ImageEvent> for TestEvent {
    fn from(event: ImageEvent) -> Self {
      Self::Image(event)
    }
  }

  impl From<TaskStatusEvent> for TestEvent {
    fn from(_: TaskStatusEvent) -> Self {
      Self::Task
    }
  }

  fn write_solid_png(path: &std::path::Path, color: Rgb<u8>) {
    RgbImage::from_pixel(8, 8, color)
      .save(path)
      .expect("solid test PNG should be written");
  }

  fn temp_dir(name: &str) -> PathBuf {
    let nonce = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .unwrap()
      .as_nanos();
    std::env::temp_dir().join(format!("tg-preview-cache-{name}-{nonce}"))
  }

  fn params(path: &std::path::Path) -> ImageConvertParams {
    ImageConvertParams {
      image_path: path.to_string_lossy().to_string(),
      mode: ImageConvertMode::HalfBlock,
      output_width: Some(8),
      output_height: Some(4),
      square_crop: true,
      scale: 1.0,
      cache: false,
      ..Default::default()
    }
  }

  #[test]
  fn reuses_same_snapshot_and_reloads_on_revision_change() {
    let dir = temp_dir("revision");
    std::fs::create_dir_all(&dir).unwrap();
    let image_path = dir.join("icon.png");
    write_solid_png(&image_path, Rgb([255, 0, 0]));

    let mut cache = PackagePreviewCache::new();
    let mut image_service = ImageService::new(None);
    let first = cache
      .get_or_convert_sync(1, &mut image_service, params(&image_path))
      .unwrap();

    write_solid_png(&image_path, Rgb([0, 0, 255]));
    let same_revision = cache
      .get_or_convert_sync(1, &mut image_service, params(&image_path))
      .unwrap();
    assert!(Arc::ptr_eq(&first, &same_revision));

    let reloaded = cache
      .get_or_convert_sync(2, &mut image_service, params(&image_path))
      .unwrap();
    assert_ne!(first, reloaded);

    std::fs::remove_dir_all(dir).unwrap();
  }

  #[test]
  fn separates_parameters_and_retries_missing_asset_after_snapshot_change() {
    let dir = temp_dir("params");
    std::fs::create_dir_all(&dir).unwrap();
    let image_path = dir.join("icon.png");

    let mut cache = PackagePreviewCache::new();
    let mut image_service = ImageService::new(None);
    assert!(
      cache
        .get_or_convert_sync(1, &mut image_service, params(&image_path))
        .is_none()
    );

    write_solid_png(&image_path, Rgb([80, 120, 160]));
    assert!(
      cache
        .get_or_convert_sync(1, &mut image_service, params(&image_path))
        .is_none()
    );

    let half = cache
      .get_or_convert_sync(2, &mut image_service, params(&image_path))
      .unwrap();
    let mix = cache
      .get_or_convert_sync(
        2,
        &mut image_service,
        ImageConvertParams {
          mode: package_image_convert_mode(PackageImageMode::MixBlock),
          ..params(&image_path)
        },
      )
      .unwrap();
    assert!(!Arc::ptr_eq(&half, &mix));

    std::fs::remove_dir_all(dir).unwrap();
  }

  #[test]
  fn lookup_or_queue_decodes_asynchronously_without_blocking_render() {
    let dir = temp_dir("async");
    std::fs::create_dir_all(&dir).unwrap();
    let image_path = dir.join("icon.png");
    write_solid_png(&image_path, Rgb([20, 180, 90]));

    let mut cache = PackagePreviewCache::new();
    let image_service = ImageService::new(None);
    let runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);

    // First lookup misses, queues work once, and deduplicates repeat lookups.
    assert!(cache.lookup_or_queue(1, params(&image_path)).is_none());
    assert!(cache.lookup_or_queue(1, params(&image_path)).is_none());
    assert_eq!(cache.submit_queued(&image_service, &runtime), 1);
    assert_eq!(cache.in_flight_count(), 1);
    assert_eq!(cache.submit_queued(&image_service, &runtime), 0);

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut updated = false;
    while !updated && Instant::now() < deadline {
      for event in runtime.poll_events() {
        if let TestEvent::Image(image_event) = event {
          updated |= cache.handle_image_event(&image_event);
        }
      }
      std::thread::sleep(Duration::from_millis(5));
    }

    assert!(updated, "async preview decode should populate the cache");
    assert_eq!(cache.in_flight_count(), 0);
    let cached = cache
      .lookup_or_queue(1, params(&image_path))
      .expect("completed preview must be served synchronously from cache");
    assert!(cached.starts_with("f%"));

    std::fs::remove_dir_all(dir).unwrap();
  }
}
