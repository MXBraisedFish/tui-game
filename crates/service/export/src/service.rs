//! Service support for the export service.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crossbeam_channel::Sender;

use tg_core_atomic_fs::atomic_replace_with;
use tg_core_version::{HOST_API_VERSION, HOST_VERSION, PACKAGE_MANIFEST_VERSION};
use tg_service_async::TaskId;
use tg_service_log::LogService;
use tg_service_storage::StorageService;

/// The archive format used for a directory export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
  /// The zip setting for export format.
  Zip,
  /// The tar setting for export format.
  Tar,
  /// The tar gz setting for export format.
  TarGz,
}

impl ExportFormat {
  /// Return the current extension.
  pub fn extension(self) -> &'static str {
    match self {
      Self::Zip => "zip",
      Self::Tar => "tar",
      Self::TarGz => "tar.gz",
    }
  }
}

/// The deployment content included in a directory export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportScope {
  /// The cache setting for export scope.
  Cache,
  /// The log setting for export scope.
  Log,
  /// The mod setting for export scope.
  Mod,
  /// The profile setting for export scope.
  Profile,
  /// The screenshot setting for export scope.
  Screenshot,
  /// The recording setting for export scope.
  Recording,
  /// The data setting for export scope.
  Data,
}

impl ExportScope {
  fn dir_path(self, storage: &StorageService) -> PathBuf {
    match self {
      Self::Cache => storage.cache_dir_path(),
      Self::Log => storage.log_dir_path(),
      Self::Mod => storage.mod_dir_path(),
      Self::Profile => storage.profiles_dir_path(),
      Self::Screenshot => storage.screenshot_dir_path(),
      Self::Recording => storage.recording_dir_path(),
      Self::Data => storage.data_dir_path(),
    }
  }

  fn dir_path_from_root(self, root_dir: &Path) -> PathBuf {
    match self {
      Self::Cache => root_dir.join("data/cache"),
      Self::Log => root_dir.join("data/log"),
      Self::Mod => root_dir.join("data/mod"),
      Self::Profile => root_dir.join("data/profiles"),
      Self::Screenshot => root_dir.join("data/screenshot"),
      Self::Recording => root_dir.join("data/recording"),
      Self::Data => root_dir.join("data"),
    }
  }
}

/// The inputs of an asynchronous export operation.
///
/// # Fields
///
/// * `scope` - The set of content included in the operation.
/// * `output_dir` - The destination directory for the exported file.
/// * `file_stem` - The output filename without its format extension.
/// * `format` - The requested output format.
/// * `root_dir` - The deployment root containing assets, data, and scripts.
#[derive(Clone, Debug)]
pub struct ExportTask {
  /// The set of content included in the operation.
  pub scope: ExportScope,
  /// The destination directory for the exported file.
  pub output_dir: PathBuf,
  /// The output filename without its format extension.
  pub file_stem: String,
  /// The requested output format.
  pub format: ExportFormat,
  /// The deployment root containing assets, data, and scripts.
  pub root_dir: PathBuf,
}

/// A export async event payload queued for its owning consumer.
#[derive(Clone, Debug)]
pub enum ExportAsyncEvent {
  /// A started notification delivered to the owning consumer.
  Started {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The total.
    total: usize,
  },
  /// A progress notification delivered to the owning consumer.
  Progress {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The packed.
    packed: usize,
    /// The total.
    total: usize,
  },
  /// The operation is finished.
  Finished {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
  },
  /// A failed notification delivered to the owning consumer.
  Failed {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The error.
    error: String,
  },
}

struct Entry {
  relative: PathBuf,
  is_dir: bool,
  full_path: PathBuf,
}

fn collect_entries(
  root: &Path,
  source: &Path,
  output: &Path,
  stem: &str,
  format: ExportFormat,
  mut cancelled: impl FnMut() -> bool,
) -> io::Result<Vec<Entry>> {
  ensure_not_cancelled(&mut cancelled)?;
  if !root.is_absolute() || !output.is_absolute() || !ExportService::valid_file_stem(stem) {
    return Err(io::Error::new(
      io::ErrorKind::InvalidInput,
      "invalid export destination",
    ));
  }
  let root = root.canonicalize()?;
  let source_path = source.canonicalize()?;
  if !source_path.starts_with(&root)
    || source.is_symlink()
    || source.parent().is_some_and(Path::is_symlink)
  {
    return Err(io::Error::other("linked export source"));
  }
  let output = output.canonicalize()?;
  if !output.is_dir() {
    return Err(io::ErrorKind::NotADirectory.into());
  }
  let base = source_path
    .parent()
    .ok_or_else(|| io::Error::other("missing source parent"))?;
  let mut entries = Vec::new();
  let mut pending = vec![source_path.clone()];
  while let Some(dir) = pending.pop() {
    ensure_not_cancelled(&mut cancelled)?;
    if dir.canonicalize()? != dir {
      return Err(io::Error::other("changed export source"));
    }
    for item in fs::read_dir(&dir)? {
      ensure_not_cancelled(&mut cancelled)?;
      let item = item?;
      let path = item.path();
      let kind = item.file_type()?;
      let name = item.file_name();
      let name = name
        .to_str()
        .ok_or_else(|| io::Error::other("invalid archive path"))?;
      if name.contains('\\') || name.contains(':') {
        return Err(io::Error::other("unsafe archive path"));
      }
      if (!kind.is_dir() && !kind.is_file())
        || (kind.is_dir() && name.starts_with(".tg-export-"))
        || (kind.is_file() && name.ends_with(".tmp"))
      {
        continue;
      }
      if dir == output
        && let Some(base_name) = name
          .to_lowercase()
          .strip_suffix(&format!(".{}", format.extension()))
        && let Some(suffix) = base_name.strip_prefix(&stem.to_lowercase())
        && (suffix.is_empty()
          || suffix
            .strip_prefix(" (")
            .and_then(|n| n.strip_suffix(')'))
            .is_some_and(|n| n.parse::<u32>().is_ok()))
      {
        continue;
      }
      if path.canonicalize()? != path {
        continue;
      }
      if kind.is_dir() {
        pending.push(path.clone());
      }
      entries.push(Entry {
        relative: path
          .strip_prefix(base)
          .map_err(io::Error::other)?
          .to_owned(),
        is_dir: kind.is_dir(),
        full_path: path,
      });
    }
  }
  Ok(entries)
}

// A private staging directory keeps the atomic writer away from user-owned .tmp and .bak files.
fn publish(
  output: &Path,
  stem: &str,
  format: ExportFormat,
  write: impl FnOnce(&Path) -> io::Result<()>,
  mut cancelled: impl FnMut() -> bool,
) -> io::Result<PathBuf> {
  static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
  let staging = output.join(format!(
    ".tg-export-{}-{}",
    std::process::id(),
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
  ));
  fs::create_dir(&staging)?;
  let archive = staging.join("archive");
  let result = (|| {
    atomic_replace_with(&archive, true, write)?;
    for number in 1..=10000 {
      ensure_not_cancelled(&mut cancelled)?;
      let suffix = if number == 1 {
        String::new()
      } else {
        format!(" ({number})")
      };
      let target = output.join(format!("{stem}{suffix}.{}", format.extension()));
      let commit = fs::hard_link(&archive, &target);
      match commit {
        Ok(()) => return Ok(target),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
        Err(error) => return Err(error),
      }
    }
    Err(io::ErrorKind::AlreadyExists.into())
  })();
  let _ = fs::remove_file(archive);
  let _ = fs::remove_dir(staging);
  result
}

struct CheckedReader<'a> {
  file: fs::File,
  cancelled: &'a mut dyn FnMut() -> bool,
}
impl io::Read for CheckedReader<'_> {
  fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
    if (self.cancelled)() {
      return Err(io::Error::other("export cancelled"));
    }
    let size = buf.len().min(65536);
    self.file.read(&mut buf[..size])
  }
}
impl Entry {
  fn open<'a>(&self, cancelled: &'a mut dyn FnMut() -> bool) -> io::Result<CheckedReader<'a>> {
    if self.full_path.canonicalize()? != self.full_path
      || !fs::symlink_metadata(&self.full_path)?.is_file()
    {
      return Err(io::Error::other("changed export entry"));
    }
    Ok(CheckedReader {
      file: fs::File::open(&self.full_path)?,
      cancelled,
    })
  }
}

/// The public entry point for export operations.
#[derive(Default)]
pub struct ExportService;

impl ExportService {
  /// Check a single portable archive name without its extension.
  pub fn valid_file_stem(name: &str) -> bool {
    let device = name
      .split('.')
      .next()
      .unwrap_or_default()
      .trim_end()
      .to_ascii_uppercase();
    !name.is_empty()
      && name.trim() == name
      && !name.ends_with('.')
      && !name
        .chars()
        .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
      && !matches!(
        device.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
      )
      && !["COM", "LPT"].iter().any(|prefix| {
        device
          .strip_prefix(prefix)
          .is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
      })
  }

  /// Create an export service with its initial state.
  pub fn new() -> Self {
    Self
  }

  /// Archive the selected deployment content and return the completed output path.
  ///
  /// # Arguments
  ///
  /// * `scope` - The set of content included in the operation.
  /// * `output_dir` - The destination directory for the exported file.
  /// * `file_stem` - The output filename without its format extension.
  /// * `format` - The requested output format.
  /// * `storage` - The deployment-relative storage service.
  /// * `log` - The service receiving diagnostic records.
  ///
  /// # Errors
  ///
  /// Return an error when the output name or directory is invalid, source entries cannot be read,
  /// or the archive cannot be created or written.
  pub fn export(
    &self,
    scope: ExportScope,
    output_dir: &Path,
    file_stem: &str,
    format: ExportFormat,
    storage: &StorageService,
    log: &mut LogService,
  ) -> io::Result<PathBuf> {
    let src_dir = scope.dir_path(storage);
    if !src_dir.is_dir() {
      log.warn_operation_failed(
        tg_core_log::LogSource::Storage,
        "export_archive",
        src_dir.display().to_string(),
        "source directory does not exist",
      );
      return Err(io::Error::new(
        io::ErrorKind::NotFound,
        format!("源目录不存在: {}", src_dir.display()),
      ));
    }

    let entries = collect_entries(
      storage.root_dir(),
      &src_dir,
      output_dir,
      file_stem,
      format,
      || false,
    )?;
    let out_path = publish(
      output_dir,
      file_stem,
      format,
      |temporary| self.export_entries(temporary, format, &entries, || false, |_| {}),
      || false,
    )?;
    log.info_message(
      tg_core_log::LogSource::Storage,
      tg_core_log::HostLogMessage::new(
        "log_info.external.operation",
        "Host {operation} operation entered {state}.",
      )
      .param("operation", "export_archive")
      .param("state", format!("completed:{}", out_path.display())),
    );

    Ok(out_path)
  }

  /// Queue an archive export and return its asynchronous task identifier.
  pub fn submit_export<E>(
    &self,
    async_runtime: &tg_service_async::AsyncRuntime<E>,
    task: ExportTask,
  ) -> TaskId
  where
    E: From<ExportAsyncEvent> + From<tg_service_async::TaskStatusEvent> + Send + 'static,
  {
    async_runtime.submit(task)
  }

  fn export_entries<C, F>(
    &self,
    out_path: &Path,
    format: ExportFormat,
    entries: &[Entry],
    cancelled: C,
    progress: F,
  ) -> io::Result<()>
  where
    C: FnMut() -> bool,
    F: FnMut(usize),
  {
    match format {
      ExportFormat::Zip => self.pack_zip(out_path, entries, cancelled, progress),
      ExportFormat::Tar => self.pack_tar(out_path, entries, cancelled, progress),
      ExportFormat::TarGz => self.pack_tar_gz(out_path, entries, cancelled, progress),
    }
  }

  fn write_manifest<W: Write>(&self, writer: &mut W) -> io::Result<()> {
    let manifest = serde_json::json!({
      "version": HOST_VERSION,
      "manifest_version": PACKAGE_MANIFEST_VERSION,
      "api_version": HOST_API_VERSION,
    });
    writer.write_all(serde_json::to_string_pretty(&manifest)?.as_bytes())?;
    Ok(())
  }

  fn pack_zip<C, F>(
    &self,
    out: &Path,
    entries: &[Entry],
    mut cancelled: C,
    mut progress: F,
  ) -> io::Result<()>
  where
    C: FnMut() -> bool,
    F: FnMut(usize),
  {
    let file = fs::File::create(out)?;
    let mut zip = zip::ZipWriter::new(file);
    let options =
      zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let mut manifest_bytes = Vec::new();
    self.write_manifest(&mut manifest_bytes)?;
    zip.start_file("manifest.json", options)?;
    zip.write_all(&manifest_bytes)?;

    for (index, entry) in entries.iter().enumerate() {
      ensure_not_cancelled(&mut cancelled)?;
      let relative_str = entry.relative.to_string_lossy().replace('\\', "/");
      if entry.is_dir {
        zip.add_directory(&relative_str, options)?;
      } else {
        zip.start_file(&relative_str, options)?;
        let mut file = entry.open(&mut cancelled)?;
        io::copy(&mut file, &mut zip)?;
      }
      progress(index + 1);
    }

    zip.finish()?;
    Ok(())
  }

  fn pack_tar<C, F>(
    &self,
    out: &Path,
    entries: &[Entry],
    mut cancelled: C,
    mut progress: F,
  ) -> io::Result<()>
  where
    C: FnMut() -> bool,
    F: FnMut(usize),
  {
    let file = fs::File::create(out)?;
    let mut tar = tar::Builder::new(file);

    let mut manifest_bytes = Vec::new();
    self.write_manifest(&mut manifest_bytes)?;
    let mut header = tar::Header::new_gnu();
    header.set_size(manifest_bytes.len() as u64);
    header.set_mode(0o644);
    tar.append_data(&mut header, "manifest.json", &manifest_bytes[..])?;

    for (index, entry) in entries.iter().enumerate() {
      ensure_not_cancelled(&mut cancelled)?;
      if entry.is_dir {
        tar.append_dir(&entry.relative, &entry.full_path)?;
      } else {
        let reader = entry.open(&mut cancelled)?;
        let mut header = tar::Header::new_gnu();
        header.set_metadata(&reader.file.metadata()?);
        tar.append_data(&mut header, &entry.relative, reader)?;
      }
      progress(index + 1);
    }

    tar.finish()?;
    Ok(())
  }

  fn pack_tar_gz<C, F>(
    &self,
    out: &Path,
    entries: &[Entry],
    mut cancelled: C,
    mut progress: F,
  ) -> io::Result<()>
  where
    C: FnMut() -> bool,
    F: FnMut(usize),
  {
    let file = fs::File::create(out)?;
    let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
    let mut tar = tar::Builder::new(encoder);

    let mut manifest_bytes = Vec::new();
    self.write_manifest(&mut manifest_bytes)?;
    let mut header = tar::Header::new_gnu();
    header.set_size(manifest_bytes.len() as u64);
    header.set_mode(0o644);
    tar.append_data(&mut header, "manifest.json", &manifest_bytes[..])?;

    for (index, entry) in entries.iter().enumerate() {
      ensure_not_cancelled(&mut cancelled)?;
      if entry.is_dir {
        tar.append_dir(&entry.relative, &entry.full_path)?;
      } else {
        let reader = entry.open(&mut cancelled)?;
        let mut header = tar::Header::new_gnu();
        header.set_metadata(&reader.file.metadata()?);
        tar.append_data(&mut header, &entry.relative, reader)?;
      }
      progress(index + 1);
    }

    let encoder = tar.into_inner()?;
    encoder.finish()?;
    Ok(())
  }
}

/// Execute an archive task and publish its progress and completion through the event sink.
///
/// # Arguments
///
/// * `task_id` - The identifier of the asynchronous task.
/// * `task` - The task.
/// * `event_tx` - The event tx.
/// * `cancellation` - The cancellation token for the operation.
///
/// # Errors
///
/// Return an error for cancellation, invalid export parameters, source access failures, or
/// archive output failures.
pub(crate) fn run_export_task<E: From<ExportAsyncEvent>>(
  task_id: TaskId,
  task: ExportTask,
  event_tx: &Sender<E>,
  cancellation: &tg_service_async::TaskCancellation,
) -> Result<(), String> {
  match run_export_task_inner(task_id, task, event_tx, cancellation) {
    Ok(()) => Ok(()),
    Err(error) => {
      let _ = event_tx.send(E::from(ExportAsyncEvent::Failed {
        task_id,
        error: error.clone(),
      }));
      Err(error)
    }
  }
}

fn run_export_task_inner<E: From<ExportAsyncEvent>>(
  task_id: TaskId,
  task: ExportTask,
  event_tx: &Sender<E>,
  cancellation: &tg_service_async::TaskCancellation,
) -> Result<(), String> {
  let src_dir = task.scope.dir_path_from_root(&task.root_dir);
  if !src_dir.is_dir() {
    return Err(format!("源目录不存在: {}", src_dir.display()));
  }

  let entries = collect_entries(
    &task.root_dir,
    &src_dir,
    &task.output_dir,
    &task.file_stem,
    task.format,
    || cancellation.is_cancelled(),
  )
  .map_err(|error| error.to_string())?;
  let total = entries.len();

  let _ = event_tx.send(E::from(ExportAsyncEvent::Started { task_id, total }));

  let service = ExportService::new();
  let out_path = publish(
    &task.output_dir,
    &task.file_stem,
    task.format,
    |temporary| {
      service.export_entries(
        temporary,
        task.format,
        &entries,
        || cancellation.is_cancelled(),
        |packed| {
          let _ = event_tx.try_send(E::from(ExportAsyncEvent::Progress {
            task_id,
            packed,
            total,
          }));
        },
      )
    },
    || cancellation.is_cancelled(),
  )
  .map_err(|error| error.to_string())?;

  let _ = event_tx.send(E::from(ExportAsyncEvent::Finished {
    task_id,
    path: out_path,
  }));
  Ok(())
}

fn ensure_not_cancelled(cancelled: &mut impl FnMut() -> bool) -> io::Result<()> {
  if cancelled() {
    Err(io::Error::new(
      io::ErrorKind::Interrupted,
      "export cancelled",
    ))
  } else {
    Ok(())
  }
}

impl<E: From<ExportAsyncEvent> + Send + 'static> tg_service_async::AsyncJob<E> for ExportTask {
  fn run(
    self: Box<Self>,
    id: tg_service_async::TaskId,
    events: &crossbeam_channel::Sender<E>,
    cancellation: &tg_service_async::TaskCancellation,
  ) -> Result<(), String> {
    run_export_task(id, *self, events, cancellation)
  }

  fn write_target(&self, _id: tg_service_async::TaskId) -> Option<(PathBuf, PathBuf)> {
    if !ExportService::valid_file_stem(&self.file_stem) || !self.output_dir.is_absolute() {
      return None;
    }
    let target = self
      .output_dir
      .join(format!("{}.{}", self.file_stem, self.format.extension()));
    let temporary = tg_core_atomic_fs::temporary_path(&target);
    Some((target, temporary))
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::io::Read;

  #[test]
  fn archive_round_trips_and_never_replaces() {
    let root = std::env::temp_dir().join(format!(
      "tg-roundtrip-{}-{}",
      std::process::id(),
      std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos()
    ));
    let data = root.join("data");
    fs::create_dir_all(&data).unwrap();
    let storage = StorageService::from_root_for_test(root.clone());
    let mut log = LogService::new();
    let service = ExportService::new();
    for bad in [
      "../x", "a/b", "a\\b", "NUL", "con.txt", "x.", " ", "x:", "..",
    ] {
      assert!(!ExportService::valid_file_stem(bad));
    }
    for format in [ExportFormat::Zip, ExportFormat::Tar, ExportFormat::TarGz] {
      fs::write(data.join("payload"), b"original").unwrap();
      fs::write(data.join("part.tmp"), b"partial").unwrap();
      fs::write(root.join("secret"), b"secret").unwrap();
      #[cfg(unix)]
      std::os::unix::fs::symlink(&root, data.join("link")).unwrap();
      #[cfg(windows)]
      assert!(std::process::Command::new("powershell.exe")
      .args(["-NoProfile","-NonInteractive","-Command","New-Item -ItemType Junction -Path $env:TG_TEST_LINK -Target $env:TG_TEST_TARGET -ErrorAction Stop | Out-Null"])
      .env("TG_TEST_LINK",data.join("link")).env("TG_TEST_TARGET",&root)
      .output().unwrap().status.success());
      let mut export = || {
        service
          .export(
            ExportScope::Data,
            &data,
            "备份 test",
            format,
            &storage,
            &mut log,
          )
          .unwrap()
      };
      let first = export();
      let bytes = fs::read(&first).unwrap();
      let second = export();
      assert_ne!(first, second);
      assert_eq!(fs::read(first).unwrap(), bytes);
      let file = fs::File::open(second).unwrap();
      let mut payload = Vec::new();
      match format {
        ExportFormat::Zip => {
          let mut zip = zip::ZipArchive::new(file).unwrap();
          assert_eq!(zip.len(), 2);
          zip
            .by_name("data/payload")
            .unwrap()
            .read_to_end(&mut payload)
            .unwrap();
        }
        _ => {
          let reader: Box<dyn Read> = if format == ExportFormat::Tar {
            Box::new(file)
          } else {
            Box::new(flate2::read::GzDecoder::new(file))
          };
          let mut tar = tar::Archive::new(reader);
          let mut entries = tar.entries().unwrap();
          assert_eq!(
            entries.next().unwrap().unwrap().path().unwrap(),
            Path::new("manifest.json")
          );
          let mut entry = entries.next().unwrap().unwrap();
          assert_eq!(entry.path().unwrap(), Path::new("data/payload"));
          entry.read_to_end(&mut payload).unwrap();
          assert!(entries.next().is_none());
        }
      }
      assert_eq!(payload, b"original");
      let mut ticks = 0;
      assert!(
        collect_entries(&root, &data, &data, "test", format, || {
          ticks += 1;
          ticks > 2
        })
        .is_err()
      );
      let entries = collect_entries(&root, &data, &data, "备份 test", format, || false).unwrap();
      let mut checks = 0;
      assert!(
        publish(
          &data,
          "partial",
          format,
          |p| service.export_entries(
            p,
            format,
            &entries,
            || {
              checks += 1;
              checks >= 2
            },
            |_| {}
          ),
          || false
        )
        .is_err()
      );
      assert!(
        !data
          .join(format!("partial.{}", format.extension()))
          .exists()
      );
      assert!(
        service
          .export(
            ExportScope::Data,
            &data.join("payload"),
            "bad",
            format,
            &storage,
            &mut log
          )
          .is_err()
      );
      assert!(publish(&data, "stop", format, |p| fs::write(p, b"x"), || true).is_err());
      assert!(!fs::read_dir(&data).unwrap().any(|e| {
        e.unwrap()
          .file_name()
          .to_string_lossy()
          .starts_with(".tg-export-")
      }));
      fs::remove_dir_all(&data).unwrap();
      fs::create_dir(&data).unwrap();
    }
    fs::remove_dir_all(root).unwrap();
  }
}
