//! Task support for the file service.

use std::{
  collections::HashMap,
  fs,
  io::{self, Read},
  path::{Path, PathBuf},
};

use chardetng::{Iso2022JpDetection, Utf8Detection};
use encoding_rs::Encoding;
use tg_core_atomic_fs::{atomic_write_checked, temporary_path};
use tg_core_sandbox_path::{
  SafeRelativePath, SandboxPathError, SandboxPathKind, resolve_sandbox_path,
};
use tg_service_async::{AsyncJob, TaskCancellation, TaskEmitter, TaskId};

/// Classify a failed file or language resource operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileErrorCode {
  /// A required file or directory is missing.
  NotFound,
  /// An access rule or the operating system denied the operation.
  PermissionDenied,
  /// An operating system operation timed out.
  Timeout,
  /// The resource state conflicts with the operation.
  Conflict,
  /// A size, entry count, or nesting limit was exceeded.
  TooLarge,
  /// The requested encoding or mode is unsupported.
  Unsupported,
  /// The resource cannot be decoded, encoded, or parsed as requested.
  InvalidContent,
  /// The operation was cancelled before completion.
  Cancelled,
  /// A filesystem operation failed without a more specific classification.
  Io,
}

#[derive(Debug)]
struct FileFailure {
  code: FileErrorCode,
  message: String,
}

impl FileFailure {
  fn new(code: FileErrorCode, message: impl Into<String>) -> Self {
    Self {
      code,
      message: message.into(),
    }
  }
}

impl From<io::Error> for FileFailure {
  fn from(error: io::Error) -> Self {
    use io::ErrorKind;
    let code = match error.kind() {
      ErrorKind::NotFound => FileErrorCode::NotFound,
      ErrorKind::PermissionDenied => FileErrorCode::PermissionDenied,
      ErrorKind::Interrupted => FileErrorCode::Cancelled,
      ErrorKind::TimedOut => FileErrorCode::Timeout,
      ErrorKind::DirectoryNotEmpty
      | ErrorKind::NotADirectory
      | ErrorKind::IsADirectory
      | ErrorKind::AlreadyExists => FileErrorCode::Conflict,
      ErrorKind::InvalidData => FileErrorCode::InvalidContent,
      _ => FileErrorCode::Io,
    };
    Self::new(code, error.to_string())
  }
}

impl From<SandboxPathError> for FileFailure {
  fn from(error: SandboxPathError) -> Self {
    let code = match error {
      SandboxPathError::NotFound
      | SandboxPathError::ParentUnavailable
      | SandboxPathError::RootUnavailable => FileErrorCode::NotFound,
      SandboxPathError::NotFile | SandboxPathError::NotDirectory => FileErrorCode::Conflict,
      SandboxPathError::TooLong => FileErrorCode::TooLarge,
      SandboxPathError::ContainsNul => FileErrorCode::InvalidContent,
      SandboxPathError::EscapesRoot
      | SandboxPathError::Absolute
      | SandboxPathError::ParentTraversal
      | SandboxPathError::InvalidSegment
      | SandboxPathError::Empty => FileErrorCode::PermissionDenied,
    };
    Self::new(code, error.to_string())
  }
}

/// The inputs of an asynchronous file operation.
#[derive(Clone, Debug)]
pub enum FileTask {
  /// The read text setting for file task.
  ReadText {
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
  },
  /// The write text setting for file task.
  WriteText {
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
    /// The text to process or display.
    text: String,
  },
  /// The read bytes setting for file task.
  ReadBytes {
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
  },
  /// The write bytes setting for file task.
  WriteBytes {
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
    /// The ordered bytes retained by this owner.
    bytes: Vec<u8>,
  },
  /// The Lua read text setting for file task.
  LuaReadText {
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
    /// The encoding.
    encoding: String,
  },
  /// The Lua read bytes setting for file task.
  LuaReadBytes {
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
  },
  /// The Lua write text setting for file task.
  LuaWriteText {
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
    /// The text to process or display.
    text: String,
    /// The encoding.
    encoding: String,
    /// The end of line.
    end_of_line: String,
  },
  /// The Lua write bytes setting for file task.
  LuaWriteBytes {
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
    /// The ordered bytes retained by this owner.
    bytes: Vec<u8>,
  },
  /// The Lua list dir setting for file task.
  LuaListDir {
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
    /// The recursive.
    recursive: bool,
    /// The file type.
    file_type: Option<String>,
  },
  /// The Lua create dir setting for file task.
  LuaCreateDir {
    /// The filesystem root that bounds path resolution.
    root: PathBuf,
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
    /// The filesystem path for virtual.
    virtual_path: String,
  },
  /// The Lua remove setting for file task.
  LuaRemove {
    /// The filesystem root that bounds path resolution.
    root: PathBuf,
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
    /// The filesystem path for virtual.
    virtual_path: String,
    /// The recursive.
    recursive: bool,
  },
  /// The Lua load i18n setting for file task.
  LuaLoadI18n {
    /// The assets root.
    assets_root: PathBuf,
    /// The registered language code.
    language_code: String,
    /// The callback language code.
    callback_language_code: String,
  },
}

/// One directory entry with its package-relative path and file kind.
///
/// # Fields
///
/// * `path` - The filesystem path to read, write, or resolve.
/// * `file_type` - The file type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileListEntry {
  /// The filesystem path to read, write, or resolve.
  pub path: String,
  /// The file type.
  pub file_type: String,
}

/// A file event payload queued for its owning consumer.
#[derive(Clone, Debug)]
pub enum FileEvent {
  /// A read text finished notification delivered to the owning consumer.
  ReadTextFinished {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
    /// The text to process or display.
    text: String,
  },
  /// A write text finished notification delivered to the owning consumer.
  WriteTextFinished {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
  },
  /// A read bytes finished notification delivered to the owning consumer.
  ReadBytesFinished {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
    /// The ordered bytes retained by this owner.
    bytes: Vec<u8>,
  },
  /// A write bytes finished notification delivered to the owning consumer.
  WriteBytesFinished {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
  },
  /// A Lua read text finished notification delivered to the owning consumer.
  LuaReadTextFinished {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
    /// The text to process or display.
    text: String,
  },
  /// A Lua write text finished notification delivered to the owning consumer.
  LuaWriteTextFinished {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
  },
  /// A Lua list dir finished notification delivered to the owning consumer.
  LuaListDirFinished {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
    /// The ordered entries retained by this owner.
    entries: Vec<FileListEntry>,
  },
  /// A Lua create dir finished notification delivered to the owning consumer.
  LuaCreateDirFinished {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
  },
  /// A Lua remove finished notification delivered to the owning consumer.
  LuaRemoveFinished {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
  },
  /// A Lua i18n finished notification delivered to the owning consumer.
  LuaI18nFinished {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The registered language code.
    language_code: String,
    /// The callback language code.
    callback_language_code: String,
    /// The namespaces indexed by their declared keys.
    namespaces: HashMap<String, HashMap<String, String>>,
  },
  /// A failed notification delivered to the owning consumer.
  Failed {
    /// The identifier of the asynchronous task.
    task_id: TaskId,
    /// The filesystem path to read, write, or resolve.
    path: PathBuf,
    /// The category of the failure.
    code: FileErrorCode,
    /// Diagnostic details for the host.
    error: String,
  },
}

/// File work whose caller validated the virtual path before waiting.
pub struct AssetJob {
  task: FileTask,
  root: PathBuf,
  relative: String,
}
impl<E: From<FileEvent> + Send + 'static> AsyncJob<E> for AssetJob {
  fn run(
    self: Box<Self>,
    id: TaskId,
    events: &TaskEmitter<E>,
    cancel: &TaskCancellation,
  ) -> Result<(), String> {
    let check = match &self.task {
      FileTask::LuaReadText { path, .. } | FileTask::LuaReadBytes { path } => {
        Some((path, SandboxPathKind::File))
      }
      FileTask::LuaWriteText { path, .. } | FileTask::LuaWriteBytes { path, .. } => {
        Some((path, SandboxPathKind::WritableFile))
      }
      FileTask::LuaListDir { path, .. } => Some((path, SandboxPathKind::Directory)),
      _ => None,
    };
    if let Some((path, kind)) = check
      && let Err(error) = revalidate_lua_path(&self.root, path, &self.relative, kind)
    {
      return Err(send_file_error(events, id, path.clone(), error));
    }
    run_cancellable(id, self.task, events, Some(cancel))
  }
  fn write_target(&self, id: TaskId) -> Option<(PathBuf, PathBuf)> {
    <FileTask as AsyncJob<E>>::write_target(&self.task, id)
  }
  fn retained_bytes(&self) -> usize {
    self.task.payload_bytes() + self.relative.len()
  }
}
impl FileTask {
  /// Recheck the original path against the asset sandbox when execution starts.
  pub fn checked(self, root: PathBuf, relative: String) -> AssetJob {
    AssetJob {
      task: self,
      root,
      relative,
    }
  }
  /// Estimate queued input including owned strings and binary contents.
  pub fn payload_bytes(&self) -> usize {
    std::mem::size_of_val(self)
      + match self {
        Self::WriteText { text, .. } | Self::LuaWriteText { text, .. } => text.len(),
        Self::WriteBytes { bytes, .. } | Self::LuaWriteBytes { bytes, .. } => bytes.len(),
        _ => 0,
      }
  }
}
impl<E: From<FileEvent> + Send + 'static> AsyncJob<E> for FileTask {
  fn retained_bytes(&self) -> usize {
    self.payload_bytes()
  }
  fn run(
    self: Box<Self>,
    id: TaskId,
    events: &TaskEmitter<E>,
    _cancellation: &TaskCancellation,
  ) -> Result<(), String> {
    run_cancellable(id, *self, events, Some(_cancellation))
  }

  fn write_target(&self, _id: TaskId) -> Option<(PathBuf, PathBuf)> {
    match self {
      FileTask::WriteText { path, .. }
      | FileTask::WriteBytes { path, .. }
      | FileTask::LuaWriteText { path, .. }
      | FileTask::LuaWriteBytes { path, .. }
      | FileTask::LuaCreateDir { path, .. }
      | FileTask::LuaRemove { path, .. } => Some((path.clone(), temporary_path(path))),
      FileTask::ReadText { .. }
      | FileTask::ReadBytes { .. }
      | FileTask::LuaReadText { .. }
      | FileTask::LuaReadBytes { .. }
      | FileTask::LuaListDir { .. }
      | FileTask::LuaLoadI18n { .. } => None,
    }
  }
}

#[cfg(test)]
fn run_file_task<E: From<FileEvent>>(
  id: TaskId,
  task: FileTask,
  tx: &TaskEmitter<E>,
) -> Result<(), String> {
  run_cancellable(id, task, tx, None)
}
fn write_checked(path: &Path, bytes: &[u8], cancel: Option<&TaskCancellation>) -> io::Result<()> {
  atomic_write_checked(path, bytes, true, || {
    if cancel.is_some_and(TaskCancellation::is_cancelled) {
      return Err(io::ErrorKind::Interrupted.into());
    }
    Ok(())
  })
}

fn run_cancellable<E: From<FileEvent>>(
  task_id: TaskId,
  task: FileTask,
  event_tx: &TaskEmitter<E>,
  cancel: Option<&TaskCancellation>,
) -> Result<(), String> {
  if cancel.is_some_and(TaskCancellation::is_cancelled) {
    return Err("cancelled".into());
  }
  match task {
    FileTask::ReadText { path } => match fs::read_to_string(&path) {
      Ok(text) => {
        event_tx.emit(
          FileEvent::ReadTextFinished {
            task_id,
            path,
            text,
          }
          .into(),
        );
        Ok(())
      }
      Err(error) => Err(send_file_error(event_tx, task_id, path, error.into())),
    },
    FileTask::WriteText { path, text } => match write_checked(&path, text.as_bytes(), cancel) {
      Ok(()) => {
        event_tx.emit(FileEvent::WriteTextFinished { task_id, path }.into());
        Ok(())
      }
      Err(error) => Err(send_file_error(event_tx, task_id, path, error.into())),
    },
    FileTask::ReadBytes { path } => match fs::read(&path) {
      Ok(bytes) => {
        event_tx.emit(
          FileEvent::ReadBytesFinished {
            task_id,
            path,
            bytes,
          }
          .into(),
        );
        Ok(())
      }
      Err(error) => Err(send_file_error(event_tx, task_id, path, error.into())),
    },
    FileTask::WriteBytes { path, bytes } => match write_checked(&path, &bytes, cancel) {
      Ok(()) => {
        event_tx.emit(FileEvent::WriteBytesFinished { task_id, path }.into());
        Ok(())
      }
      Err(error) => Err(send_file_error(event_tx, task_id, path, error.into())),
    },
    FileTask::LuaReadText { path, encoding } => match read_lua_text(&path, &encoding) {
      Ok(text) => {
        event_tx.emit(
          FileEvent::LuaReadTextFinished {
            task_id,
            path,
            text,
          }
          .into(),
        );
        Ok(())
      }
      Err(error) => Err(send_file_error(event_tx, task_id, path, error)),
    },
    FileTask::LuaReadBytes { path } => match read_lua_bytes(&path) {
      Ok(bytes) => {
        event_tx.emit(
          FileEvent::ReadBytesFinished {
            task_id,
            path,
            bytes,
          }
          .into(),
        );
        Ok(())
      }
      Err(error) => Err(send_file_error(event_tx, task_id, path, error)),
    },
    FileTask::LuaWriteText {
      path,
      text,
      encoding,
      end_of_line,
    } => match write_lua_text(&path, &text, &encoding, &end_of_line, cancel) {
      Ok(()) => {
        event_tx.emit(FileEvent::LuaWriteTextFinished { task_id, path }.into());
        Ok(())
      }
      Err(error) => Err(send_file_error(event_tx, task_id, path, error)),
    },
    FileTask::LuaWriteBytes { path, bytes } => {
      let result = if bytes.len() > LUA_FILE_LIMIT {
        Err(FileFailure::new(
          FileErrorCode::TooLarge,
          "file exceeds 1 MiB",
        ))
      } else {
        write_checked(&path, &bytes, cancel).map_err(FileFailure::from)
      };
      match result {
        Ok(()) => {
          event_tx.emit(FileEvent::WriteBytesFinished { task_id, path }.into());
          Ok(())
        }
        Err(error) => Err(send_file_error(event_tx, task_id, path, error)),
      }
    }
    FileTask::LuaListDir {
      path,
      recursive,
      file_type,
    } => match list_checked(&path, recursive, file_type.as_deref(), cancel) {
      Ok(entries) => {
        event_tx.emit(
          FileEvent::LuaListDirFinished {
            task_id,
            path,
            entries,
          }
          .into(),
        );
        Ok(())
      }
      Err(error) => Err(send_file_error(event_tx, task_id, path, error)),
    },
    FileTask::LuaCreateDir {
      root,
      path,
      virtual_path,
    } => match revalidate_lua_path(
      &root,
      &path,
      &virtual_path,
      SandboxPathKind::WritableDirectory,
    )
    .and_then(|path| {
      create_lua_directory_tree(&root, &path)?;
      Ok(path)
    }) {
      Ok(path) => {
        event_tx.emit(FileEvent::LuaCreateDirFinished { task_id, path }.into());
        Ok(())
      }
      Err(error) => Err(send_file_error(event_tx, task_id, path, error)),
    },
    FileTask::LuaRemove {
      root,
      path,
      virtual_path,
      recursive,
    } => match revalidate_lua_path(&root, &path, &virtual_path, SandboxPathKind::Removable)
      .and_then(|path| remove_lua_path(&path, recursive).map(|_| path))
    {
      Ok(path) => {
        event_tx.emit(FileEvent::LuaRemoveFinished { task_id, path }.into());
        Ok(())
      }
      Err(error) => Err(send_file_error(event_tx, task_id, path, error)),
    },
    FileTask::LuaLoadI18n {
      assets_root,
      language_code,
      callback_language_code,
    } => match load_lua_i18n(&assets_root, &language_code, &callback_language_code) {
      Ok(namespaces) => {
        event_tx.emit(
          FileEvent::LuaI18nFinished {
            task_id,
            language_code,
            callback_language_code,
            namespaces,
          }
          .into(),
        );
        Ok(())
      }
      Err(error) => Err(send_file_error(event_tx, task_id, assets_root, error)),
    },
  }
}

const LUA_FILE_LIMIT: usize = 1024 * 1024;
const LUA_DIRECTORY_LIMIT: usize = 4096;
const VISIT_LIMIT: usize = 16384;
const RESULT_BYTES: usize = 4 * 1024 * 1024;
#[derive(Default)]
struct Traversal<'a> {
  visited: std::collections::HashSet<PathBuf>,
  entries: usize,
  bytes: usize,
  cancel: Option<&'a TaskCancellation>,
}
impl Traversal<'_> {
  fn step(&mut self) -> Result<(), FileFailure> {
    if self.cancel.is_some_and(TaskCancellation::is_cancelled) {
      return Err(FileFailure::new(FileErrorCode::Cancelled, "cancelled"));
    }
    self.entries += 1;
    if self.entries > VISIT_LIMIT {
      return Err(FileFailure::new(
        FileErrorCode::TooLarge,
        "directory scan limit exceeded",
      ));
    }
    Ok(())
  }
}
const LUA_DIRECTORY_DEPTH_LIMIT: usize = 32;
const LUA_I18N_NAMESPACE_LIMIT: usize = 256;
const LUA_I18N_TOTAL_LIMIT: usize = 4 * 1024 * 1024;

type I18nNamespaces = HashMap<String, HashMap<String, String>>;

/// Load package translations with callback-language fallback, filling missing keys without
/// replacing primary translations.
///
/// # Arguments
///
/// * `assets_root` - The assets root.
/// * `language_code` - The registered language code.
/// * `callback_language_code` - The callback language code.
///
/// # Errors
///
/// Return an error for invalid language identifiers, unreadable or invalid translation files,
/// resource limits, or unsafe paths. Missing languages contribute no translations.
fn load_lua_i18n(
  assets_root: &Path,
  language_code: &str,
  callback_language_code: &str,
) -> Result<I18nNamespaces, FileFailure> {
  validate_lua_language_code(language_code)?;
  validate_lua_language_code(callback_language_code)?;

  let mut namespaces = load_lua_language(assets_root, language_code)?;
  if callback_language_code != language_code {
    let fallback = load_lua_language(assets_root, callback_language_code)?;
    for (namespace, values) in fallback {
      let target = namespaces.entry(namespace).or_default();
      for (key, value) in values {
        target.entry(key).or_insert(value);
      }
    }
  }
  Ok(namespaces)
}

fn validate_lua_language_code(language_code: &str) -> Result<(), FileFailure> {
  if language_code.is_empty()
    || language_code.len() > 64
    || !language_code
      .bytes()
      .all(|value| value.is_ascii_alphanumeric() || matches!(value, b'.' | b'_' | b'-'))
  {
    return Err(FileFailure::new(
      FileErrorCode::InvalidContent,
      "invalid i18n language code",
    ));
  }
  Ok(())
}

fn load_lua_language(
  assets_root: &Path,
  language_code: &str,
) -> Result<I18nNamespaces, FileFailure> {
  let root = assets_root.canonicalize()?;
  if !root.metadata()?.is_dir() {
    return Err(FileFailure::from(SandboxPathError::NotDirectory));
  }
  let relative = SafeRelativePath::parse(&format!("language/{language_code}"))?;
  let canonical_directory = match root.join(relative.virtual_path()).canonicalize() {
    Ok(directory) if !directory.starts_with(&root) => {
      return Err(FileFailure::from(SandboxPathError::EscapesRoot));
    }
    Ok(directory) => directory,
    Err(error) if error.kind() == io::ErrorKind::NotFound => {
      // Check existing ancestors before accepting missing language resources.
      resolve_sandbox_path(&root, &relative, SandboxPathKind::WritableDirectory)?;
      return Ok(HashMap::new());
    }
    Err(error) => return Err(error.into()),
  };
  let mut paths = Vec::new();
  for (index, entry) in fs::read_dir(&canonical_directory)?.enumerate() {
    if index >= VISIT_LIMIT || paths.len() > LUA_I18N_NAMESPACE_LIMIT {
      return Err(FileFailure::new(
        FileErrorCode::TooLarge,
        "language traversal limit exceeded",
      ));
    }
    let entry = entry?;
    let path = entry.path();
    let metadata = fs::symlink_metadata(&path)?;
    if metadata.is_dir() {
      continue;
    }
    let resolved = path.canonicalize()?;
    if !resolved.starts_with(&canonical_directory) {
      return Err(FileFailure::new(
        FileErrorCode::PermissionDenied,
        "i18n language file escapes its language directory",
      ));
    }
    if !resolved.metadata()?.is_file() {
      return Err(FileFailure::from(SandboxPathError::NotFile));
    }
    if resolved
      .extension()
      .and_then(|value| value.to_str())
      .is_some_and(|value| value.eq_ignore_ascii_case("json"))
    {
      paths.push(resolved);
    }
  }
  paths.sort();
  if paths.len() > LUA_I18N_NAMESPACE_LIMIT {
    return Err(FileFailure::new(
      FileErrorCode::TooLarge,
      "i18n language exceeds 256 namespaces",
    ));
  }

  let mut total_bytes = 0usize;
  let mut namespaces = HashMap::new();
  for path in paths {
    let namespace = path
      .file_stem()
      .and_then(|value| value.to_str())
      .ok_or_else(|| {
        FileFailure::new(
          FileErrorCode::InvalidContent,
          "i18n namespace is not valid UTF-8",
        )
      })?;
    if namespace.is_empty()
      || namespace.len() > 128
      || !namespace
        .bytes()
        .all(|value| value.is_ascii_alphanumeric() || matches!(value, b'.' | b'_' | b'-'))
    {
      return Err(FileFailure::new(
        FileErrorCode::InvalidContent,
        "invalid i18n namespace name",
      ));
    }
    let bytes = read_lua_bytes(&path)?;
    total_bytes += bytes.len();
    if total_bytes > LUA_I18N_TOTAL_LIMIT {
      return Err(FileFailure::new(
        FileErrorCode::TooLarge,
        "i18n language exceeds 4 MiB",
      ));
    }
    let _: &str = std::str::from_utf8(&bytes).map_err(|_| {
      FileFailure::new(
        FileErrorCode::InvalidContent,
        "i18n language file is not valid UTF-8",
      )
    })?;
    let values: HashMap<String, String> = serde_json::from_slice(&bytes).map_err(|_| {
      FileFailure::new(
        FileErrorCode::InvalidContent,
        "i18n namespace must be a flat string object",
      )
    })?;
    namespaces.insert(namespace.to_string(), values);
  }
  Ok(namespaces)
}

fn read_lua_bytes(path: &Path) -> Result<Vec<u8>, FileFailure> {
  let metadata = fs::metadata(path)?;
  if !metadata.is_file() {
    return Err(FileFailure::from(SandboxPathError::NotFile));
  }
  let size = metadata.len();
  if size > LUA_FILE_LIMIT as u64 {
    return Err(FileFailure::new(
      FileErrorCode::TooLarge,
      "file exceeds 1 MiB",
    ));
  }
  let mut bytes = Vec::new();
  fs::File::open(path)?
    .take(LUA_FILE_LIMIT as u64 + 1)
    .read_to_end(&mut bytes)?;
  if bytes.len() > LUA_FILE_LIMIT {
    return Err(FileFailure::new(
      FileErrorCode::TooLarge,
      "file exceeds 1 MiB",
    ));
  }
  Ok(bytes)
}

fn revalidate_lua_path(
  root: &Path,
  submitted_path: &Path,
  virtual_path: &str,
  kind: SandboxPathKind,
) -> Result<PathBuf, FileFailure> {
  let relative = SafeRelativePath::parse(virtual_path)?;
  if relative.is_root() && matches!(kind, SandboxPathKind::Removable) {
    return Err(FileFailure::new(
      FileErrorCode::PermissionDenied,
      "cannot remove the assets root",
    ));
  }
  // Preserve OS error categories that the shared sandbox resolver summarizes.
  let canonical_root = root.canonicalize()?;
  if !canonical_root.metadata()?.is_dir() {
    return Err(FileFailure::from(SandboxPathError::NotDirectory));
  }
  let candidate = canonical_root.join(relative.virtual_path());
  match fs::symlink_metadata(&candidate) {
    Ok(_) => {}
    Err(error)
      if error.kind() == io::ErrorKind::NotFound
        && matches!(
          kind,
          SandboxPathKind::WritableDirectory | SandboxPathKind::WritableFile
        ) => {}
    Err(error) => return Err(error.into()),
  }
  let resolved = resolve_sandbox_path(&canonical_root, &relative, kind)?;
  if resolved != submitted_path {
    return Err(FileFailure::new(
      FileErrorCode::Conflict,
      "safe path changed before the operation started",
    ));
  }
  Ok(resolved)
}

fn create_lua_directory_tree(root: &Path, target: &Path) -> Result<(), FileFailure> {
  let canonical_root = root.canonicalize()?;
  let relative = target.strip_prefix(&canonical_root).map_err(|_| {
    FileFailure::new(
      FileErrorCode::PermissionDenied,
      "directory path escapes assets root",
    )
  })?;
  if relative.components().count() > LUA_DIRECTORY_DEPTH_LIMIT {
    return Err(FileFailure::new(
      FileErrorCode::TooLarge,
      "directory creation exceeds 32 levels",
    ));
  }

  let mut current = canonical_root.clone();
  for component in relative.components() {
    current.push(component.as_os_str());
    match fs::symlink_metadata(&current) {
      Ok(_) => {
        let resolved = current.canonicalize()?;
        if !resolved.starts_with(&canonical_root) {
          return Err(FileFailure::new(
            FileErrorCode::PermissionDenied,
            "symbolic link escapes assets root",
          ));
        }
        if !resolved.metadata()?.is_dir() {
          return Err(FileFailure::new(
            FileErrorCode::Conflict,
            "directory path contains a non-directory entry",
          ));
        }
        current = resolved;
      }
      Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
        fs::create_dir(&current)?;
        let resolved = current.canonicalize()?;
        if !resolved.starts_with(&canonical_root) {
          return Err(FileFailure::new(
            FileErrorCode::PermissionDenied,
            "created directory escapes assets root",
          ));
        }
        current = resolved;
      }
      Err(error) => return Err(error.into()),
    }
  }
  Ok(())
}

fn remove_lua_path(path: &Path, recursive: bool) -> Result<(), FileFailure> {
  let metadata = fs::symlink_metadata(path)?;
  let file_type = metadata.file_type();
  if file_type.is_symlink() {
    #[cfg(windows)]
    {
      use std::os::windows::fs::FileTypeExt;

      if file_type.is_symlink_dir() {
        return fs::remove_dir(path).map_err(FileFailure::from);
      }
    }
    return fs::remove_file(path).map_err(FileFailure::from);
  }
  if metadata.is_file() {
    return fs::remove_file(path).map_err(FileFailure::from);
  }
  if !metadata.is_dir() {
    return Err(FileFailure::new(
      FileErrorCode::Conflict,
      "path is not a file or directory",
    ));
  }
  if !recursive {
    return fs::remove_dir(path).map_err(FileFailure::from);
  }

  let mut entries = 0usize;
  validate_lua_remove_tree(path, 0, &mut entries)?;
  fs::remove_dir_all(path).map_err(FileFailure::from)
}

fn validate_lua_remove_tree(
  directory: &Path,
  depth: usize,
  entries: &mut usize,
) -> Result<(), FileFailure> {
  if depth > LUA_DIRECTORY_DEPTH_LIMIT {
    return Err(FileFailure::new(
      FileErrorCode::TooLarge,
      "directory recursion exceeds 32 levels",
    ));
  }
  for entry in fs::read_dir(directory)? {
    let entry = entry?;
    *entries = entries.saturating_add(1);
    if *entries > LUA_DIRECTORY_LIMIT {
      return Err(FileFailure::new(
        FileErrorCode::TooLarge,
        "directory operation exceeds 4096 entries",
      ));
    }
    let metadata = fs::symlink_metadata(entry.path())?;
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
      validate_lua_remove_tree(&entry.path(), depth + 1, entries)?;
    }
  }
  Ok(())
}

fn read_lua_text(path: &Path, encoding: &str) -> Result<String, FileFailure> {
  let bytes = read_lua_bytes(path)?;
  let text = decode_lua_text(&bytes, encoding)?;
  validate_lua_text(&text)?;
  Ok(normalize_lua_newlines(&text))
}

fn write_lua_text(
  path: &Path,
  text: &str,
  encoding: &str,
  end_of_line: &str,
  cancel: Option<&TaskCancellation>,
) -> Result<(), FileFailure> {
  validate_lua_text(text)?;
  let normalized = normalize_lua_newlines(text);
  let eol = match end_of_line {
    "cr" => "\r",
    "lf" => "\n",
    "crlf" => "\r\n",
    "auto" if path.is_file() => {
      let old = read_lua_bytes(path)?;
      let old = decode_lua_text(&old, "auto")?;
      if old.contains("\r\n") {
        "\r\n"
      } else if old.contains('\r') {
        "\r"
      } else {
        "\n"
      }
    }
    "auto" => {
      if cfg!(windows) {
        "\r\n"
      } else {
        "\n"
      }
    }
    _ => {
      return Err(FileFailure::new(
        FileErrorCode::Unsupported,
        "unsupported end-of-line mode",
      ));
    }
  };
  let converted = if eol == "\n" {
    normalized
  } else {
    normalized.replace('\n', eol)
  };
  let selected_encoding = if encoding == "auto" && path.is_file() {
    detect_encoding_name(&read_lua_bytes(path)?)
  } else if encoding == "auto" {
    "utf-8".to_string()
  } else {
    encoding.to_string()
  };
  let bytes = encode_lua_text(&converted, &selected_encoding)?;
  if bytes.len() > LUA_FILE_LIMIT {
    return Err(FileFailure::new(
      FileErrorCode::TooLarge,
      "encoded file exceeds 1 MiB",
    ));
  }
  write_checked(path, &bytes, cancel).map_err(FileFailure::from)
}

fn decode_lua_text(bytes: &[u8], encoding: &str) -> Result<String, FileFailure> {
  if encoding.eq_ignore_ascii_case("auto") {
    if let Some(bytes) = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]) {
      return String::from_utf8(bytes.to_vec())
        .map_err(|_| FileFailure::new(FileErrorCode::InvalidContent, "invalid UTF-8 text"));
    }
    if bytes.starts_with(&[0xff, 0xfe]) {
      return decode_utf16(&bytes[2..], true);
    }
    if bytes.starts_with(&[0xfe, 0xff]) {
      return decode_utf16(&bytes[2..], false);
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
      return Ok(text.to_string());
    }
    let mut detector = chardetng::EncodingDetector::new(Iso2022JpDetection::Allow);
    detector.feed(bytes, true);
    let guessed = detector.guess(None, Utf8Detection::Allow);
    return guessed
      .decode_without_bom_handling_and_without_replacement(bytes)
      .map(|text| text.into_owned())
      .ok_or_else(|| {
        FileFailure::new(
          FileErrorCode::InvalidContent,
          "text cannot be decoded without replacement",
        )
      });
  }
  match encoding.to_ascii_lowercase().as_str() {
    "utf-16le" => decode_utf16(bytes.strip_prefix(&[0xff, 0xfe]).unwrap_or(bytes), true),
    "utf-16be" => decode_utf16(bytes.strip_prefix(&[0xfe, 0xff]).unwrap_or(bytes), false),
    name => {
      let encoding = Encoding::for_label(name.as_bytes())
        .ok_or_else(|| FileFailure::new(FileErrorCode::Unsupported, "unsupported text encoding"))?;
      encoding
        .decode_without_bom_handling_and_without_replacement(bytes)
        .map(|text| text.into_owned())
        .ok_or_else(|| {
          FileFailure::new(
            FileErrorCode::InvalidContent,
            "text cannot be decoded without replacement",
          )
        })
    }
  }
}

fn encode_lua_text(text: &str, encoding: &str) -> Result<Vec<u8>, FileFailure> {
  match encoding.to_ascii_lowercase().as_str() {
    "utf-16le" => Ok(
      text
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>(),
    ),
    "utf-16be" => Ok(
      text
        .encode_utf16()
        .flat_map(u16::to_be_bytes)
        .collect::<Vec<_>>(),
    ),
    name => {
      let encoding = Encoding::for_label(name.as_bytes())
        .ok_or_else(|| FileFailure::new(FileErrorCode::Unsupported, "unsupported text encoding"))?;
      let (bytes, _, had_errors) = encoding.encode(text);
      if had_errors {
        Err(FileFailure::new(
          FileErrorCode::InvalidContent,
          "text cannot be encoded without replacement",
        ))
      } else {
        Ok(bytes.into_owned())
      }
    }
  }
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> Result<String, FileFailure> {
  if !bytes.len().is_multiple_of(2) {
    return Err(FileFailure::new(
      FileErrorCode::InvalidContent,
      "invalid UTF-16 text",
    ));
  }
  let units = bytes.chunks_exact(2).map(|bytes| {
    let pair = [bytes[0], bytes[1]];
    if little_endian {
      u16::from_le_bytes(pair)
    } else {
      u16::from_be_bytes(pair)
    }
  });
  std::char::decode_utf16(units)
    .collect::<Result<String, _>>()
    .map_err(|_| FileFailure::new(FileErrorCode::InvalidContent, "invalid UTF-16 text"))
}

fn detect_encoding_name(bytes: &[u8]) -> String {
  if bytes.starts_with(&[0xff, 0xfe]) {
    return "utf-16le".to_string();
  }
  if bytes.starts_with(&[0xfe, 0xff]) {
    return "utf-16be".to_string();
  }
  if bytes.starts_with(&[0xef, 0xbb, 0xbf]) || std::str::from_utf8(bytes).is_ok() {
    return "utf-8".to_string();
  }
  let mut detector = chardetng::EncodingDetector::new(Iso2022JpDetection::Allow);
  detector.feed(bytes, true);
  detector
    .guess(None, Utf8Detection::Allow)
    .name()
    .to_ascii_lowercase()
}

fn validate_lua_text(text: &str) -> Result<(), FileFailure> {
  if text.contains('\0') {
    return Err(FileFailure::new(
      FileErrorCode::InvalidContent,
      "NUL is not allowed in text files",
    ));
  }
  let suspicious = text
    .chars()
    .filter(|value| value.is_control() && !matches!(*value, '\n' | '\r' | '\t'))
    .count();
  if suspicious > text.chars().count().saturating_div(20).max(8) {
    return Err(FileFailure::new(
      FileErrorCode::InvalidContent,
      "file appears to contain binary data",
    ));
  }
  Ok(())
}

fn normalize_lua_newlines(text: &str) -> String {
  text.replace("\r\n", "\n").replace('\r', "\n")
}

#[cfg(test)]
fn list_lua_files(
  path: &Path,
  recursive: bool,
  file_type: Option<&str>,
) -> Result<Vec<FileListEntry>, FileFailure> {
  list_checked(path, recursive, file_type, None)
}
fn list_checked(
  path: &Path,
  recursive: bool,
  file_type: Option<&str>,
  cancel: Option<&TaskCancellation>,
) -> Result<Vec<FileListEntry>, FileFailure> {
  let root = path.canonicalize()?;
  if !root.metadata()?.is_dir() {
    return Err(FileFailure::new(
      FileErrorCode::Conflict,
      "path is not a directory",
    ));
  }
  let mut entries = Vec::new();
  collect_lua_files(
    &root,
    &root,
    recursive,
    file_type,
    0,
    &mut entries,
    &mut Traversal {
      cancel,
      ..Default::default()
    },
  )?;
  entries.sort_by(|left, right| left.path.cmp(&right.path));
  Ok(entries)
}

fn collect_lua_files(
  root: &Path,
  directory: &Path,
  recursive: bool,
  file_type: Option<&str>,
  depth: usize,
  output: &mut Vec<FileListEntry>,
  scan: &mut Traversal,
) -> Result<(), FileFailure> {
  if depth > LUA_DIRECTORY_DEPTH_LIMIT {
    return Err(FileFailure::new(
      FileErrorCode::TooLarge,
      "directory recursion exceeds 32 levels",
    ));
  }
  if !scan.visited.insert(directory.into()) {
    return Ok(());
  }
  if scan.visited.len() > LUA_DIRECTORY_LIMIT {
    return Err(FileFailure::new(
      FileErrorCode::TooLarge,
      "directory count exceeded",
    ));
  }
  for entry in fs::read_dir(directory)? {
    scan.step()?;
    let entry = entry?;
    let canonical = entry.path().canonicalize()?;
    if !canonical.starts_with(root) {
      return Err(FileFailure::new(
        FileErrorCode::PermissionDenied,
        "symbolic link escapes assets root",
      ));
    }
    let metadata = canonical.metadata()?;
    if metadata.is_dir() {
      if recursive {
        collect_lua_files(root, &canonical, true, file_type, depth + 1, output, scan)?;
      }
      continue;
    }
    if !metadata.is_file() {
      continue;
    }
    let extension = canonical
      .extension()
      .and_then(|value| value.to_str())
      .unwrap_or_default();
    if file_type.is_some_and(|filter| !extension.eq_ignore_ascii_case(filter)) {
      continue;
    }
    if output.len() >= LUA_DIRECTORY_LIMIT {
      return Err(FileFailure::new(
        FileErrorCode::TooLarge,
        "directory result exceeds 4096 files",
      ));
    }
    let relative = canonical
      .strip_prefix(root)
      .map_err(|_| FileFailure::new(FileErrorCode::PermissionDenied, "invalid directory entry"))?
      .to_string_lossy()
      .replace('\\', "/");
    scan.bytes += relative.len() + extension.len() + std::mem::size_of::<FileListEntry>();
    if scan.bytes > RESULT_BYTES {
      return Err(FileFailure::new(
        FileErrorCode::TooLarge,
        "directory data exceeds 4 MiB",
      ));
    }
    output.push(FileListEntry {
      path: relative,
      file_type: extension.to_ascii_lowercase(),
    });
  }
  Ok(())
}

fn send_file_error<E: From<FileEvent>>(
  event_tx: &TaskEmitter<E>,
  task_id: TaskId,
  path: PathBuf,
  failure: FileFailure,
) -> String {
  event_tx.emit(
    FileEvent::Failed {
      task_id,
      path,
      code: failure.code,
      error: failure.message.clone(),
    }
    .into(),
  );
  failure.message
}

#[cfg(test)]
mod tests {
  use super::*;
  use tg_service_async::{AsyncRuntime, TaskStatusEvent};

  struct TestEvent(FileEvent);

  impl From<FileEvent> for TestEvent {
    fn from(event: FileEvent) -> Self {
      Self(event)
    }
  }

  impl From<TaskStatusEvent> for TestEvent {
    fn from(event: TaskStatusEvent) -> Self {
      panic!("unexpected status in inline job: {event:?}")
    }
  }

  fn file_event(runtime: &AsyncRuntime<TestEvent>) -> FileEvent {
    let mut events = runtime.poll_events();
    assert_eq!(events.len(), 1);
    events.pop().unwrap().0
  }
  use std::sync::atomic::{AtomicU64, Ordering};

  static FILE_TEST_ID: AtomicU64 = AtomicU64::new(1);

  fn file_test_directory() -> PathBuf {
    let id = FILE_TEST_ID.fetch_add(1, Ordering::Relaxed);
    let path =
      std::env::temp_dir().join(format!("tui_game_lua_file_{}_{}", std::process::id(), id));
    fs::create_dir_all(&path).unwrap();
    path
  }

  #[cfg(unix)]
  fn create_directory_link(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
  }

  #[cfg(windows)]
  fn create_directory_link(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_dir(target, link)
  }

  #[test]
  fn lua_file_failures_keep_their_codes_in_service_events() {
    let root = file_test_directory();
    let invalid = root.join("invalid.txt");
    fs::write(&invalid, b"a\0b").unwrap();
    let runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
    let sender = runtime.task_emitter();
    for (task, expected) in [
      (
        FileTask::LuaReadBytes {
          path: root.join("missing"),
        },
        FileErrorCode::NotFound,
      ),
      (
        FileTask::LuaReadBytes { path: root.clone() },
        FileErrorCode::Conflict,
      ),
      (
        FileTask::LuaReadText {
          path: invalid,
          encoding: "utf-8".into(),
        },
        FileErrorCode::InvalidContent,
      ),
      (
        FileTask::LuaRemove {
          root: root.clone(),
          path: root.clone(),
          virtual_path: ".".into(),
          recursive: true,
        },
        FileErrorCode::PermissionDenied,
      ),
      (
        FileTask::LuaWriteText {
          path: root.join("text.txt"),
          text: "text".into(),
          encoding: "utf-8".into(),
          end_of_line: "unsupported".into(),
        },
        FileErrorCode::Unsupported,
      ),
    ] {
      assert!(run_file_task(TaskId(1), task, &sender).is_err());
      assert!(matches!(file_event(&runtime), FileEvent::Failed { code, .. } if code == expected));
    }
    fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn lua_i18n_merges_fallback_keys_without_overwriting_primary_values() {
    let root = file_test_directory();
    let primary = root.join("language/zh_cn");
    let fallback = root.join("language/en_us");
    fs::create_dir_all(&primary).unwrap();
    fs::create_dir_all(&fallback).unwrap();
    fs::write(
      primary.join("menu.json"),
      r#"{"title":"标题","primary":"主语言"}"#,
    )
    .unwrap();
    fs::write(
      fallback.join("menu.json"),
      r#"{"title":"Title","fallback":"Fallback"}"#,
    )
    .unwrap();
    fs::write(fallback.join("extra.json"), r#"{"value":"Extra"}"#).unwrap();

    let namespaces = load_lua_i18n(&root, "zh_cn", "en_us").unwrap();
    assert_eq!(namespaces["menu"]["title"], "标题");
    assert_eq!(namespaces["menu"]["fallback"], "Fallback");
    assert_eq!(namespaces["extra"]["value"], "Extra");
    fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn lua_i18n_uses_fallback_language_when_primary_directory_is_missing() {
    let root = file_test_directory();
    let fallback = root.join("language/en_us");
    fs::create_dir_all(&fallback).unwrap();
    fs::write(fallback.join("menu.json"), r#"{"title":"Title"}"#).unwrap();

    let namespaces = load_lua_i18n(&root, "missing", "en_us").unwrap();
    assert_eq!(namespaces["menu"]["title"], "Title");
    fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn lua_i18n_rejects_nested_values_and_unsafe_language_codes() {
    let root = file_test_directory();
    let language = root.join("language/en_us");
    fs::create_dir_all(&language).unwrap();
    fs::write(language.join("bad.json"), r#"{"nested":{"value":"no"}}"#).unwrap();

    assert!(
      load_lua_i18n(&root, "en_us", "en_us").unwrap_err().code == FileErrorCode::InvalidContent
    );
    assert!(load_lua_i18n(&root, "../secret", "en_us").is_err());
    fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn lua_i18n_missing_or_empty_language_resources_load_an_empty_map() {
    let root = file_test_directory();
    for primary_exists in [false, true] {
      for fallback_exists in [false, true] {
        for code in ["zh_cn", "en_us"] {
          let path = root.join("language").join(code);
          if path.exists() {
            fs::remove_dir_all(&path).unwrap();
          }
        }
        for (code, exists) in [("zh_cn", primary_exists), ("en_us", fallback_exists)] {
          if exists {
            fs::create_dir_all(root.join("language").join(code)).unwrap();
          }
        }
        let namespaces = load_lua_i18n(&root, "zh_cn", "en_us").unwrap();
        assert!(namespaces.is_empty());
      }
    }
    assert_eq!(
      load_lua_i18n(&root.join("absent_assets"), "zh_cn", "en_us")
        .unwrap_err()
        .code,
      FileErrorCode::NotFound
    );
    fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn lua_i18n_preserves_primary_values_with_missing_or_empty_fallback() {
    let root = file_test_directory();
    fs::create_dir_all(root.join("language/zh_cn")).unwrap();
    fs::write(root.join("language/zh_cn/menu.json"), r#"{"title":"标题"}"#).unwrap();
    let namespaces = load_lua_i18n(&root, "zh_cn", "en_us").unwrap();
    assert_eq!(namespaces["menu"]["title"], "标题");
    assert_eq!(load_lua_i18n(&root, "zh_cn", "zh_cn").unwrap(), namespaces);
    assert!(load_lua_i18n(&root, "absent", "absent").unwrap().is_empty());
    fs::create_dir_all(root.join("language/en_us")).unwrap();
    fs::write(root.join("language/en_us/menu.json"), "{}").unwrap();
    assert_eq!(load_lua_i18n(&root, "zh_cn", "en_us").unwrap(), namespaces);
    fs::write(root.join("language/en_us/menu.json"), "not json").unwrap();
    assert!(load_lua_i18n(&root, "zh_cn", "en_us").is_err());
    fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn lua_text_read_normalizes_newlines_and_rejects_non_text() {
    let directory = file_test_directory();
    let mixed = directory.join("mixed.txt");
    fs::write(&mixed, b"one\r\ntwo\rthree\nfour").unwrap();
    assert_eq!(
      read_lua_text(&mixed, "utf-8").unwrap(),
      "one\ntwo\nthree\nfour"
    );

    let nul = directory.join("nul.txt");
    fs::write(&nul, b"text\0data").unwrap();
    assert!(read_lua_text(&nul, "utf-8").is_err());

    let invalid = directory.join("invalid.txt");
    fs::write(&invalid, [0xff, 0xfe, 0xfd]).unwrap();
    assert!(read_lua_text(&invalid, "utf-8").is_err());
    fs::remove_dir_all(directory).unwrap();
  }

  #[test]
  fn lua_byte_tasks_preserve_binary_data_and_enforce_the_file_limit() {
    let directory = file_test_directory();
    let input = directory.join("input.bin");
    let output = directory.join("output.bin");
    let oversized_input = directory.join("oversized-input.bin");
    let protected_output = directory.join("protected-output.bin");
    let bytes = vec![0x00, 0xff, b'\r', b'\n', 0x7f];
    fs::write(&input, &bytes).unwrap();
    fs::write(&oversized_input, vec![0u8; LUA_FILE_LIMIT + 1]).unwrap();
    fs::write(&protected_output, b"keep").unwrap();
    let runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
    let event_tx = runtime.task_emitter();

    run_file_task(
      TaskId(1),
      FileTask::LuaReadBytes {
        path: input.clone(),
      },
      &event_tx,
    )
    .unwrap();
    assert!(matches!(
      file_event(&runtime),
      FileEvent::ReadBytesFinished {
        task_id: TaskId(1),
        path,
        bytes: found,
      } if path == input && found == bytes
    ));

    run_file_task(
      TaskId(2),
      FileTask::LuaWriteBytes {
        path: output.clone(),
        bytes: bytes.clone(),
      },
      &event_tx,
    )
    .unwrap();
    assert_eq!(fs::read(&output).unwrap(), bytes);
    assert!(matches!(
      file_event(&runtime),
      FileEvent::WriteBytesFinished {
        task_id: TaskId(2),
        path,
      } if path == output
    ));

    assert!(
      run_file_task(
        TaskId(3),
        FileTask::LuaReadBytes {
          path: oversized_input.clone(),
        },
        &event_tx,
      )
      .is_err()
    );
    assert!(matches!(
      file_event(&runtime),
      FileEvent::Failed {
        task_id: TaskId(3),
        path,
        code: FileErrorCode::TooLarge,
        ..
      } if path == oversized_input
    ));

    assert!(
      run_file_task(
        TaskId(4),
        FileTask::LuaWriteBytes {
          path: protected_output.clone(),
          bytes: vec![0u8; LUA_FILE_LIMIT + 1],
        },
        &event_tx,
      )
      .is_err()
    );
    assert_eq!(fs::read(&protected_output).unwrap(), b"keep");
    assert!(matches!(
      file_event(&runtime),
      FileEvent::Failed {
        task_id: TaskId(4),
        path,
        code: FileErrorCode::TooLarge,
        ..
      } if path == protected_output
    ));

    fs::remove_dir_all(directory).unwrap();
  }

  #[test]
  fn traversal_counts_filtered_entries() {
    let mut scan = Traversal::default();
    for _ in 0..VISIT_LIMIT {
      scan.step().unwrap()
    }
    assert!(scan.step().is_err());
  }
  #[test]
  fn lua_directory_listing_returns_only_matching_files() {
    let directory = file_test_directory();
    let nested = directory.join("nested");
    fs::create_dir_all(&nested).unwrap();
    fs::write(directory.join("first.RS"), "one").unwrap();
    fs::write(directory.join("other.txt"), "two").unwrap();
    fs::write(nested.join("second.rs"), "three").unwrap();

    assert_eq!(
      list_lua_files(&directory, false, Some("rs")).unwrap(),
      vec![FileListEntry {
        path: "first.RS".to_string(),
        file_type: "rs".to_string(),
      }]
    );
    assert_eq!(
      list_lua_files(&directory, true, Some("rs")).unwrap(),
      vec![
        FileListEntry {
          path: "first.RS".to_string(),
          file_type: "rs".to_string(),
        },
        FileListEntry {
          path: "nested/second.rs".to_string(),
          file_type: "rs".to_string(),
        },
      ]
    );
    fs::remove_dir_all(directory).unwrap();
  }

  #[test]
  fn lua_directory_recursion_is_limited_to_32_levels_below_the_root() {
    let directory = file_test_directory();
    let mut nested = directory.clone();
    for _ in 0..32 {
      nested.push("d");
      fs::create_dir(&nested).unwrap();
    }
    fs::write(nested.join("allowed.txt"), "allowed").unwrap();
    assert!(list_lua_files(&directory, true, None).is_ok());

    nested.push("d");
    fs::create_dir(&nested).unwrap();
    fs::write(nested.join("too-deep.txt"), "too deep").unwrap();
    assert_eq!(
      list_lua_files(&directory, true, None).unwrap_err().code,
      FileErrorCode::TooLarge
    );
    fs::remove_dir_all(directory).unwrap();
  }

  #[test]
  fn lua_directory_creation_and_removal_are_revalidated_and_reported() {
    let directory = file_test_directory().canonicalize().unwrap();
    let created = directory.join("created/nested/leaf");
    let runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
    let event_tx = runtime.task_emitter();

    run_file_task(
      TaskId(1),
      FileTask::LuaCreateDir {
        root: directory.clone(),
        path: created.clone(),
        virtual_path: "created/nested/leaf".to_string(),
      },
      &event_tx,
    )
    .unwrap();
    assert!(created.is_dir());
    assert!(directory.join("created").is_dir());
    assert!(directory.join("created/nested").is_dir());
    create_lua_directory_tree(&directory, &created).unwrap();
    assert!(matches!(
      file_event(&runtime),
      FileEvent::LuaCreateDirFinished { task_id: TaskId(1), path }
        if path == created
    ));

    fs::write(created.join("child.txt"), "child").unwrap();
    assert!(
      run_file_task(
        TaskId(2),
        FileTask::LuaRemove {
          root: directory.clone(),
          path: created.clone(),
          virtual_path: "created/nested/leaf".to_string(),
          recursive: false,
        },
        &event_tx,
      )
      .is_err()
    );
    assert!(created.is_dir());
    assert!(matches!(
      file_event(&runtime),
      FileEvent::Failed { task_id: TaskId(2), path, code: FileErrorCode::Conflict, error }
        if path == created && !error.is_empty()
    ));

    run_file_task(
      TaskId(3),
      FileTask::LuaRemove {
        root: directory.clone(),
        path: created.clone(),
        virtual_path: "created/nested/leaf".to_string(),
        recursive: true,
      },
      &event_tx,
    )
    .unwrap();
    assert!(!created.exists());
    assert!(matches!(
      file_event(&runtime),
      FileEvent::LuaRemoveFinished { task_id: TaskId(3), path }
        if path == created
    ));

    let root_removal = run_file_task(
      TaskId(4),
      FileTask::LuaRemove {
        root: directory.clone(),
        path: directory.clone(),
        virtual_path: ".".to_string(),
        recursive: true,
      },
      &event_tx,
    );
    assert_eq!(root_removal.unwrap_err(), "cannot remove the assets root");
    assert!(directory.is_dir());
    fs::remove_dir_all(directory).unwrap();
  }

  #[test]
  fn lua_directory_creation_checks_depth_before_creating_any_level() {
    let directory = file_test_directory().canonicalize().unwrap();
    let mut target = directory.clone();
    for _ in 0..33 {
      target.push("d");
    }

    assert_eq!(
      create_lua_directory_tree(&directory, &target)
        .unwrap_err()
        .code,
      FileErrorCode::TooLarge
    );
    assert!(!directory.join("d").exists());
    fs::remove_dir_all(directory).unwrap();
  }

  #[test]
  fn lua_recursive_remove_preflights_depth_before_deleting() {
    let directory = file_test_directory();
    let target = directory.join("target");
    fs::create_dir(&target).unwrap();
    let mut nested = target.clone();
    for _ in 0..33 {
      nested.push("d");
      fs::create_dir(&nested).unwrap();
    }
    fs::write(nested.join("kept.txt"), "kept").unwrap();

    assert_eq!(
      remove_lua_path(&target, true).unwrap_err().code,
      FileErrorCode::TooLarge
    );
    assert!(target.is_dir());
    assert!(nested.join("kept.txt").is_file());
    fs::remove_dir_all(directory).unwrap();
  }

  #[test]
  fn lua_remove_deletes_a_symbolic_link_without_following_it() {
    let directory = file_test_directory().canonicalize().unwrap();
    let target = directory.join("target");
    let link = directory.join("link");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("kept.txt"), "kept").unwrap();
    if let Err(error) = create_directory_link(&target, &link) {
      #[cfg(windows)]
      if error.raw_os_error() == Some(1314) {
        fs::remove_dir_all(directory).unwrap();
        return;
      }
      panic!("create directory link: {error}");
    }

    let relative = SafeRelativePath::parse("link").unwrap();
    let removable =
      resolve_sandbox_path(&directory, &relative, SandboxPathKind::Removable).unwrap();
    assert_eq!(removable, link);
    remove_lua_path(&removable, true).unwrap();
    assert!(fs::symlink_metadata(&link).is_err());
    assert!(target.join("kept.txt").is_file());

    let missing_target = directory.join("missing");
    create_directory_link(&missing_target, &link).unwrap();
    let removable =
      resolve_sandbox_path(&directory, &relative, SandboxPathKind::Removable).unwrap();
    remove_lua_path(&removable, false).unwrap();
    assert!(link.symlink_metadata().is_err());
    assert!(!missing_target.exists());
    fs::remove_dir_all(directory).unwrap();
  }

  #[test]
  fn lua_text_write_is_strict_and_preserves_requested_eol() {
    let directory = file_test_directory();
    let path = directory.join("output.txt");
    write_lua_text(&path, "one\r\ntwo\rthree", "utf-8", "crlf", None).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"one\r\ntwo\r\nthree");
    assert!(write_lua_text(&path, "bad\0text", "utf-8", "lf", None).is_err());
    fs::remove_dir_all(directory).unwrap();
  }

  #[test]
  fn documented_file_encodings_are_supported() {
    for encoding in [
      "utf-8",
      "gbk",
      "gb18030",
      "big5",
      "shift_jis",
      "euc-jp",
      "iso-2022-jp",
      "euc-kr",
      "windows-874",
      "windows-1250",
      "windows-1251",
      "windows-1252",
      "windows-1253",
      "windows-1254",
      "windows-1255",
      "windows-1256",
      "windows-1257",
      "windows-1258",
      "iso-8859-2",
      "iso-8859-3",
      "iso-8859-4",
      "iso-8859-5",
      "iso-8859-6",
      "iso-8859-7",
      "iso-8859-8",
      "iso-8859-8-i",
      "iso-8859-10",
      "iso-8859-13",
      "iso-8859-14",
      "iso-8859-15",
      "iso-8859-16",
      "koi8-r",
      "koi8-u",
      "ibm866",
      "macintosh",
      "x-mac-cyrillic",
    ] {
      assert!(
        Encoding::for_label(encoding.as_bytes()).is_some(),
        "{encoding}"
      );
    }
  }
}
