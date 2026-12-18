//! Package discovery, validated launch snapshots, and background rescans.
//!
//! # Examples
//!
//! ```rust
//! use tg_service_package::PackageService;
//!
//! let packages = PackageService::new();
//! assert_eq!(packages.total_count(), 0);
//! assert!(packages.game_list().is_empty());
//! ```

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::{
  Arc,
  atomic::{AtomicBool, Ordering},
};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tg_service_async::AsyncRuntime;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, unbounded};
use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, de::DeserializeOwned};

pub use tg_core_package_id::{PackageId, PackageSource, PackageType};

use tg_core_input::canonical_key_token;
use tg_core_log::{HostLogMessage, LogSource};
use tg_core_version::{HOST_API_RELEASE, PACKAGE_MANIFEST_VERSION};
use tg_service_async::{ManagedThreadId, TaskId};
use tg_service_log::LogService;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const VALID_TARGET_FPS: &[u32] = &[30, 60, 120];
const MAX_PACKAGE_MANIFEST_BYTES: usize = 1024 * 1024;
const MAX_PACKAGE_TEXT_BYTES: usize = 1024 * 1024;
const MAX_PACKAGE_I18N_BYTES: usize = 1024 * 1024;

/// Literal package text or an explicitly declared package translation reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackageText {
  /// The literal setting for package text.
  Literal(String),
  /// The i18n setting for package text.
  I18n {
    /// The filesystem path to read, write, or resolve.
    path: String,
    /// The lookup key.
    key: String,
    /// The callback.
    callback: String,
  },
}

/// A validated package snapshot including display data, requirements, and launch configuration.
///
/// # Fields
///
/// * `id` - The identifier of the owned object.
/// * `source` - The package source carried by this package info.
/// * `dir_name` - The dir name.
/// * `mod_id` - The validated package name within its source and type.
/// * `package_type` - Whether the package is a game or screensaver.
/// * `version` - The version.
/// * `version_code` - The version code.
/// * `manifest_version` - The supported manifest validation versions.
/// * `api_version` - The API compatibility expression.
/// * `entry` - The entry.
/// * `display` - The display.
/// * `runtime` - The runtime.
/// * `game` - The game.
/// * `screensaver` - The screensaver.
/// * `path` - The filesystem path to read, write, or resolve.
#[derive(Clone, Debug)]
pub struct PackageInfo {
  /// The identifier of the owned object.
  pub id: PackageId,
  /// The package source carried by this package info.
  pub source: PackageSource,
  /// The dir name.
  pub dir_name: String,
  /// The validated package name within its source and type.
  pub mod_id: String,
  /// Whether the package is a game or screensaver.
  pub package_type: PackageType,
  /// The version.
  pub version: String,
  /// The version code.
  pub version_code: u32,
  /// The supported manifest validation versions.
  pub manifest_version: Vec<u32>,
  /// The API compatibility expression.
  pub api_version: String,
  /// The entry.
  pub entry: String,
  /// The display.
  pub display: PackageDisplay,
  /// The runtime.
  pub runtime: PackageRuntime,
  /// The game.
  pub game: Option<GameConfig>,
  /// The screensaver.
  pub screensaver: Option<ScreensaverConfig>,
  /// The filesystem path to read, write, or resolve.
  pub path: PathBuf,
  watched_files: Vec<PathBuf>,
}

impl PackageInfo {
  /// Return the declared command without changing the package's launch eligibility.
  pub fn command(&self) -> Option<&str> {
    self
      .game
      .as_ref()
      .map(|game| game.command.as_str())
      .or_else(|| {
        self
          .screensaver
          .as_ref()
          .map(|saver| saver.command.as_str())
      })
  }
}

/// Report whether a package command can be registered as a CLI shortcut.
pub fn valid_package_command(command: &str) -> bool {
  let mut bytes = command.bytes();
  bytes
    .next()
    .is_some_and(|first| first.is_ascii_alphabetic())
    && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

/// A lightweight package snapshot for UI lists.
///
/// # Fields
///
/// * `id` - The identifier of the owned object.
/// * `mod_id` - The validated package name within its source and type.
/// * `source` - The package source carried by this package list entry.
/// * `package_type` - Whether the package is a game or screensaver.
/// * `key_actions` - The key actions indexed by their declared keys.
/// * `key_default_actions` - The key default actions indexed by their declared keys.
/// * `title` - The title.
/// * `game_name` - The game name.
/// * `screensaver_name` - The screensaver name.
/// * `game_detail` - The game detail.
/// * `description` - The description.
/// * `author` - The author.
/// * `version` - The version.
/// * `icon` - The icon.
/// * `icon_path` - The filesystem path for icon.
/// * `banner` - The banner.
/// * `path` - The filesystem path to read, write, or resolve.
/// * `enabled` - Whether the feature is enabled.
/// * `debug` - The debug.
/// * `mouse_required` - The mouse required.
/// * `truecolor_required` - The truecolor required.
/// * `supported_languages` - The ordered supported languages retained by this owner.
/// * `score_enabled` - The score enabled.
/// * `score_empty_text` - The score empty text.
/// * `best_string` - The localized best-score template.
/// * `best_values` - Literal substitutions for the best-score display.
/// * `min_width` - The min width in terminal columns.
/// * `min_height` - The min height in terminal rows.
/// * `screensaver_command` - The screensaver command.
#[derive(Clone, Debug)]
pub struct PackageListEntry {
  /// The identifier of the owned object.
  pub id: PackageId,
  /// The validated package name within its source and type.
  pub mod_id: String,
  /// The package source carried by this package list entry.
  pub source: PackageSource,
  /// Whether the package is a game or screensaver.
  pub package_type: PackageType,
  /// The key actions indexed by their declared keys.
  pub key_actions: HashMap<String, Vec<Vec<String>>>,
  /// The key default actions indexed by their declared keys.
  pub key_default_actions: HashMap<String, Vec<Vec<String>>>,
  /// The title.
  pub title: String,
  /// The game name.
  pub game_name: String,
  /// The screensaver name.
  pub screensaver_name: String,
  /// The game detail.
  pub game_detail: String,
  /// The description.
  pub description: String,
  /// The author.
  pub author: String,
  /// The version.
  pub version: String,
  /// The icon.
  pub icon: PackageAsset,
  /// The filesystem path for icon.
  pub icon_path: Option<String>,
  /// The banner.
  pub banner: PackageAsset,
  /// The filesystem path to read, write, or resolve.
  pub path: PathBuf,
  /// Whether the feature is enabled.
  pub enabled: bool,
  /// The debug.
  pub debug: bool,
  /// The mouse required.
  pub mouse_required: bool,
  /// The truecolor required.
  pub truecolor_required: bool,
  /// The ordered supported languages retained by this owner.
  pub supported_languages: Vec<String>,
  /// The score enabled.
  pub score_enabled: bool,
  /// The score empty text.
  pub score_empty_text: String,
  /// The best string.
  pub best_string: Option<String>,
  /// Localized literal substitutions for the best-score display only.
  pub best_values: HashMap<String, String>,
  /// The min width in terminal columns.
  pub min_width: u32,
  /// The min height in terminal rows.
  pub min_height: u32,
  /// The screensaver command.
  pub screensaver_command: String,
}

/// The visible package labels, icon, banner, and display asset declarations.
///
/// # Fields
///
/// * `title` - The title.
/// * `description` - The description.
/// * `author` - The author.
/// * `icon` - The icon.
/// * `banner` - The banner.
#[derive(Clone, Debug)]
pub struct PackageDisplay {
  /// The title.
  pub title: String,
  /// The description.
  pub description: String,
  /// The author.
  pub author: String,
  /// The icon.
  pub icon: PackageAsset,
  /// The banner.
  pub banner: PackageAsset,
}

/// A package display resource and its validated rendering configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackageAsset {
  /// The image setting for package asset.
  Image {
    /// The filesystem path to read, write, or resolve.
    path: String,
    /// The package image mode carried by this package asset.
    mode: PackageImageMode,
  },
  /// The text setting for package asset.
  Text {
    /// The filesystem path to read, write, or resolve.
    path: String,
    /// The ordered lines retained by this owner.
    lines: Vec<String>,
  },
}

/// The image sampling mode declared by a package display asset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageImageMode {
  /// The half block setting for package image mode.
  HalfBlock,
  /// The mix block setting for package image mode.
  MixBlock,
}

impl PackageAsset {
  /// Create the default package-icon asset settings.
  pub fn default_icon() -> Self {
    default_icon_asset()
  }

  /// Create the default package-banner asset settings.
  pub fn default_banner() -> Self {
    default_banner_asset()
  }
}

/// The package-declared terminal size and execution requirements.
///
/// # Fields
///
/// * `min_width` - The minimum developer-area width in columns; zero imposes no minimum.
/// * `min_height` - The minimum developer-area height in rows; zero imposes no minimum.
#[derive(Clone, Debug)]
pub struct PackageRuntime {
  /// The minimum developer-area width in columns; zero imposes no minimum.
  pub min_width: u32,
  /// The minimum developer-area height in rows; zero imposes no minimum.
  pub min_height: u32,
}

/// The game's script callbacks, save capabilities, and score configuration.
///
/// # Fields
///
/// * `name` - The name used to identify the object or field.
/// * `detail` - The diagnostic detail attached to the fault.
/// * `command` - The command.
/// * `mouse` - Whether this package requires terminal pointer support.
/// * `truecolor` - The truecolor.
/// * `target_fps` - The requested frame rate, or no explicit limit.
/// * `save` - The save.
/// * `supported_languages` - The ordered supported languages retained by this owner.
/// * `score` - The score.
/// * `actions` - The actions indexed by their declared keys.
/// * `action_order` - The ordered action order retained by this owner.
#[derive(Clone, Debug)]
pub struct GameConfig {
  /// The name used to identify the object or field.
  pub name: String,
  /// The diagnostic detail attached to the fault.
  pub detail: String,
  /// The command.
  pub command: String,
  /// Whether this package requires terminal pointer support.
  pub mouse: bool,
  /// The truecolor.
  pub truecolor: bool,
  /// The requested frame rate, or no explicit limit.
  pub target_fps: Option<u32>,
  /// The save.
  pub save: bool,
  /// The ordered supported languages retained by this owner.
  pub supported_languages: Vec<String>,
  /// The score.
  pub score: Option<ScoreConfig>,
  /// The actions indexed by their declared keys.
  pub actions: HashMap<String, ActionConfig>,
  /// The ordered action order retained by this owner.
  pub action_order: Vec<String>,
}

/// The enabled best-score behavior and comparison ordering.
///
/// # Fields
///
/// * `enabled` - Whether the feature is enabled.
/// * `empty_text` - The empty text.
#[derive(Clone, Debug)]
pub struct ScoreConfig {
  /// Whether the feature is enabled.
  pub enabled: bool,
  /// The empty text.
  pub empty_text: String,
}

/// One package action with its label and default shortcut patterns.
///
/// # Fields
///
/// * `description` - The description.
/// * `keys` - The ordered keys retained by this owner.
/// * `lock` - The lock.
/// * `priority` - The nonnegative dispatch priority; larger values are dispatched first.
#[derive(Clone, Debug)]
pub struct ActionConfig {
  /// The description.
  pub description: String,
  /// The ordered keys retained by this owner.
  pub keys: Vec<Vec<String>>,
  /// The lock.
  pub lock: bool,
  /// The nonnegative dispatch priority; larger values are dispatched first.
  pub priority: u64,
}

/// The screensaver's script and runtime configuration.
///
/// # Fields
///
/// * `name` - The name used to identify the object or field.
/// * `truecolor` - The truecolor.
/// * `command` - The command.
#[derive(Clone, Debug)]
pub struct ScreensaverConfig {
  /// Optional package frame rate limit.
  pub target_fps: Option<u32>,
  /// The name used to identify the object or field.
  pub name: String,
  /// The truecolor.
  pub truecolor: bool,
  /// The command.
  pub command: String,
}

/// Validated package metadata retained for discovery and launch.
#[derive(Clone, Debug, Default)]
pub struct PackageSnapshot {
  incomplete: bool,
  invalid: HashSet<PackageId>,
  repair_files: Vec<PathBuf>,
  games: Vec<PackageInfo>,
  screensavers: Vec<PackageInfo>,
}

#[derive(Clone, Debug)]
struct ScanRequest {
  sequence: u64,
  root: PathBuf,
  language_code: String,
  missing_template: String,
}

/// The inputs of an asynchronous package operation.
#[derive(Clone, Debug)]
pub(crate) enum PackageTask {
  /// The scan setting for package task.
  Scan(ScanRequest),
}

/// A package async event payload queued for its owning consumer.
#[derive(Clone, Debug)]
pub enum PackageAsyncEvent {
  /// A event notification delivered to the owning consumer.
  Event(PackageEvent),
  /// A scan event notification delivered to the owning consumer.
  ScanEvent {
    /// The sequence.
    sequence: u64,
    /// The event to apply or route.
    event: PackageEvent,
  },
  /// A watch changed notification delivered to the owning consumer.
  WatchChanged {
    /// The ordered package dirs retained by this owner.
    package_dirs: Vec<PathBuf>,
  },
  /// A snapshot ready notification delivered to the owning consumer.
  SnapshotReady {
    /// The sequence.
    sequence: u64,
    /// The snapshot.
    snapshot: PackageSnapshot,
    /// The finished.
    finished: PackageEvent,
    /// The ordered watched files retained by this owner.
    watched_files: Vec<PathBuf>,
  },
}

/// A package event payload queued for its owning consumer.
#[derive(Clone, Debug)]
pub enum PackageEvent {
  /// A info notification delivered to the owning consumer.
  Info(HostLogMessage),
  /// A warn notification delivered to the owning consumer.
  Warn(HostLogMessage),
  /// A package warn notification delivered to the owning consumer.
  PackageWarn {
    /// The stable source, type, and name of the package.
    package_id: PackageId,
    /// The diagnostic or display message.
    message: HostLogMessage,
  },
  /// A diagnostic notification delivered to the owning consumer.
  Diagnostic {
    /// The stable source, type, and name of the package.
    package_id: Option<PackageId>,
    /// The diagnostic.
    diagnostic: PackageDiagnostic,
  },
  /// A loaded notification delivered to the owning consumer.
  Loaded {
    /// The stable source, type, and name of the package.
    package_id: PackageId,
    /// The filesystem path for relative package.
    relative_package_path: String,
  },
  /// A scan started notification delivered to the owning consumer.
  ScanStarted {
    /// The total.
    total: usize,
  },
  /// A scan progress notification delivered to the owning consumer.
  ScanProgress {
    /// The scanned.
    scanned: usize,
    /// The total.
    total: usize,
  },
  /// A watch changed notification delivered to the owning consumer.
  WatchChanged {
    /// The folders.
    folders: usize,
  },
  /// A scan finished notification delivered to the owning consumer.
  ScanFinished {
    /// The total.
    total: usize,
    /// The games.
    games: usize,
    /// The screensavers.
    screensavers: usize,
    /// The errors.
    errors: u32,
    /// The duplicates.
    duplicates: u32,
  },
}

/// The package diagnostic representation used by this module.
///
/// # Fields
///
/// * `code` - The stable error or language code.
/// * `relative_package_path` - The filesystem path for relative package.
/// * `field_path` - The filesystem path for field.
/// * `line` - The line.
/// * `column` - The column.
/// * `reason` - The reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageDiagnostic {
  /// The stable error or language code.
  pub code: String,
  /// The filesystem path for relative package.
  pub relative_package_path: String,
  /// The filesystem path for field.
  pub field_path: String,
  /// The line.
  pub line: Option<usize>,
  /// The column.
  pub column: Option<usize>,
  /// The reason.
  pub reason: String,
}

#[derive(Debug)]
struct PackageReadError {
  code: &'static str,
  source_file: PackageSourceFile,
  field_path: String,
  line: Option<u32>,
  column: Option<u32>,
  reason: String,
  related: Vec<PackageReadError>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PackageSourceFile {
  Package,
  Display,
  Game,
  Screensaver,
  Actions,
}

impl PackageSourceFile {
  fn from_name(name: &'static str) -> Self {
    match name {
      "package.json" => Self::Package,
      "display.json" => Self::Display,
      "game.json" => Self::Game,
      "screensaver.json" => Self::Screensaver,
      "actions.json" => Self::Actions,
      _ => panic!("unknown package config file: {name}"),
    }
  }

  fn name(self) -> &'static str {
    match self {
      Self::Package => "package.json",
      Self::Display => "display.json",
      Self::Game => "game.json",
      Self::Screensaver => "screensaver.json",
      Self::Actions => "actions.json",
    }
  }
}

impl From<String> for PackageReadError {
  fn from(reason: String) -> Self {
    Self::semantic(reason)
  }
}

impl From<&str> for PackageReadError {
  fn from(reason: &str) -> Self {
    Self::semantic(reason.to_string())
  }
}

impl PackageReadError {
  fn semantic(reason: String) -> Self {
    Self::at(infer_field_path(&reason), reason)
  }

  fn at(field_path: impl Into<String>, reason: impl Into<String>) -> Self {
    Self {
      code: "semantic",
      source_file: PackageSourceFile::Package,
      field_path: field_path.into(),
      line: None,
      column: None,
      reason: reason.into(),
      related: Vec::new(),
    }
  }

  fn in_file(mut self, source_file: &'static str) -> Self {
    self.source_file = PackageSourceFile::from_name(source_file);
    self
  }

  fn combine(mut errors: Vec<Self>) -> Self {
    debug_assert!(!errors.is_empty());
    let mut first = errors.remove(0);
    first.related.extend(errors);
    first
  }

  fn into_diagnostics(self, relative_package_path: String) -> Vec<PackageDiagnostic> {
    let source_file = self.source_file.name();
    let relative_package_path = if self.source_file == PackageSourceFile::Package {
      relative_package_path
    } else {
      let package_dir = relative_package_path
        .rsplit_once('/')
        .map(|(package_dir, _)| package_dir)
        .unwrap_or("");
      if package_dir.is_empty() {
        source_file.to_string()
      } else {
        format!("{package_dir}/{source_file}")
      }
    };
    let mut diagnostics = vec![PackageDiagnostic {
      code: self.code.to_string(),
      relative_package_path: relative_package_path.clone(),
      field_path: self.field_path,
      line: self.line.map(|line| line as usize),
      column: self.column.map(|column| column as usize),
      reason: self.reason,
    }];
    diagnostics.extend(
      self
        .related
        .into_iter()
        .flat_map(|error| error.into_diagnostics(relative_package_path.clone())),
    );
    diagnostics
  }

  fn push_if(errors: &mut Vec<Self>, condition: bool, field_path: &str, reason: String) {
    if condition {
      errors.push(Self::at(field_path, reason));
    }
  }
}

struct ScanReport {
  snapshot: PackageSnapshot,
  events: Vec<PackageEvent>,
  errors: u32,
  duplicates: u32,
  watched_files: Vec<PathBuf>,
}

/// The public entry point for package operations.
#[derive(Default)]
pub struct PackageService {
  snapshot: PackageSnapshot,
  snapshot_revision: u64,
  scan_sequence: u64,
  active_scan: Option<TaskId>,
  pending_scan: bool,
  pending_language: bool,
  retry_after: Option<Instant>,
  scan_failed: bool,
  index: HashMap<PackageId, usize>,
  command_index: HashMap<(PackageType, String), Vec<PackageId>>,
  bindings_revision: u64,
  user_game_key_actions: BTreeMap<String, BTreeMap<String, Vec<Vec<String>>>>,
  last_scan: Option<ScanRequest>,
  watcher_thread: Option<ManagedThreadId>,
  watcher_tx: Option<Sender<PackageWatcherCommand>>,
}

enum PackageWatcherCommand {
  SetFiles(Vec<PathBuf>),
}

impl PackageService {
  /// Create a package service with its initial state.
  pub fn new() -> Self {
    Self::default()
  }

  /// Resolve a saved best-score template and its literal substitutions for the current language.
  ///
  /// References use the package's `assets/language/<code>/package/best_string.json` file,
  /// followed by English and the declared callback. Preserve the original save for language changes.
  ///
  /// # Errors
  ///
  /// Return an error if the template or any named substitution is not valid package text.
  pub fn resolve_best_save(
    &self,
    package_dir: &Path,
    data: &serde_json::Value,
  ) -> Result<(String, HashMap<String, String>), String> {
    validate_best_save(data)?;
    let language = self
      .last_scan
      .as_ref()
      .map_or("en_us", |scan| scan.language_code.as_str());
    let mut resources = HashMap::new();
    let mut resolve = |value: &serde_json::Value, field: &str| -> Result<String, String> {
      let value = parse_best_text(value, field)?;
      match value {
        RawPackageText::Literal(text) => Ok(text),
        RawPackageText::Object(value) if value.text_type == "text" => Ok(value.text.unwrap()),
        RawPackageText::Object(value) => {
          let key = value.key.unwrap();
          let translated = [language, "en_us"].into_iter().find_map(|code| {
            resources
              .entry(code)
              .or_insert_with(|| load_package_i18n_values(package_dir, code, "best_string.json"))
              .as_ref()
              .and_then(|values| values.get(&key))
              .cloned()
          });
          Ok(translated.unwrap_or_else(|| value.callback.unwrap()))
        }
      }
    };
    let text = resolve(&data["best_string"], "best_string")?;
    let mut values = HashMap::new();
    if let Some(params) = data.get("value").and_then(serde_json::Value::as_object) {
      for (key, value) in params {
        values.insert(key.clone(), resolve(value, &format!("value.{key}"))?);
      }
    }
    Ok((text, values))
  }

  /// Configure package scan language and profile-derived package visibility.
  ///
  /// # Arguments
  ///
  /// * `root_dir` - The deployment root containing assets, data, and scripts.
  /// * `language_code` - The registered language code.
  /// * `missing_template` - The missing template.
  pub fn configure_scan(&mut self, root_dir: &Path, language_code: &str, missing_template: &str) {
    self.last_scan = Some(ScanRequest {
      sequence: self.scan_sequence,
      root: root_dir.to_path_buf(),
      language_code: language_code.to_string(),
      missing_template: missing_template.to_string(),
    });
  }

  /// Scan game and screensaver roots and wait for the initial validated package snapshot.
  ///
  /// # Arguments
  ///
  /// * `root_dir` - The deployment root containing assets, data, and scripts.
  /// * `log` - The service receiving diagnostic records.
  /// * `language_code` - The registered language code.
  /// * `missing_template` - The missing template.
  pub fn scan_all(
    &mut self,
    root_dir: &Path,
    log: &mut LogService,
    language_code: &str,
    missing_template: &str,
  ) {
    self.configure_scan(root_dir, language_code, missing_template);
    let request = self.last_scan.clone().unwrap();
    let mut scan_events = Vec::new();
    let total_candidates = count_package_candidates(&request);
    scan_events.push(PackageEvent::ScanStarted {
      total: total_candidates,
    });
    let report = scan_all_packages(
      &request,
      &mut |event| scan_events.push(event),
      total_candidates,
    );
    let finished = scan_finished_event(&report);
    if report.snapshot.incomplete {
      self.defer_retry();
    } else {
      self.publish_snapshot(report.snapshot);
    }
    for event in scan_events
      .into_iter()
      .chain(report.events)
      .chain([finished])
    {
      log_package_event(log, event);
    }
  }

  /// Discover packages through the normal parser without watchers, repairs, or log writes.
  ///
  /// # Arguments
  ///
  /// * `root` - The existing deployment to inspect.
  /// * `language` - The registered language selected for package text.
  /// * `missing_template` - The fallback for unavailable translations.
  pub fn inspect(
    &mut self,
    root: &Path,
    language: &str,
    missing_template: &str,
  ) -> Vec<PackageEvent> {
    self.configure_scan(root, language, missing_template);
    let request = self.last_scan.as_ref().expect("scan has been configured");
    let report = scan_all_packages(request, &mut |_| {}, count_package_candidates(request));
    let mut events = report.events;
    if report.snapshot.incomplete {
      self.defer_retry();
    } else {
      self.publish_snapshot(report.snapshot);
    }
    events.sort_by_cached_key(|event| format!("{event:?}"));
    events
  }

  /// Return all current game or screensaver IDs matching a shortcut, in stable order.
  pub fn command_candidates(&self, kind: PackageType, command: &str) -> &[PackageId] {
    self
      .command_index
      .get(&(kind, command.to_ascii_lowercase()))
      .map_or(&[], Vec::as_slice)
  }

  /// Inspect a package before finalizing a generated development directory.
  ///
  /// # Arguments
  ///
  /// * `directory` - The staging directory holding a complete package.
  /// * `kind` - The expected package type.
  /// * `language` - The registered language for package text.
  ///
  /// # Errors
  ///
  /// Return the manifest, metadata, or entry error found by the normal package parser.
  pub fn inspect_development_package(
    directory: &Path,
    kind: PackageType,
    language: &str,
  ) -> Result<PackageInfo, String> {
    let name = directory
      .file_name()
      .and_then(|name| name.to_str())
      .ok_or("invalid package directory name")?;
    let request = ScanRequest {
      sequence: 0,
      root: directory.to_path_buf(),
      language_code: language.to_string(),
      missing_template: "[Missing i18n Key: {value:missing_key}]".to_string(),
    };
    let info = read_package(directory, name, &kind, &PackageSource::Mod, &request)
      .map_err(|error| format!("{}: {}", error.field_path, error.reason))?;
    resolve_package_entry_path(&info)?;
    Ok(info)
  }

  /// Queue a background package rescan without blocking the host frame.
  pub fn request_rescan<
    E: From<PackageAsyncEvent> + From<tg_service_async::TaskStatusEvent> + Send + 'static,
  >(
    &mut self,
    async_runtime: &AsyncRuntime<E>,
  ) -> bool {
    if self.last_scan.is_none() {
      return false;
    }
    self.pending_scan = true;
    self.poll_rescan(async_runtime);
    self.active_scan.is_some() || self.snapshot_revision != 0
  }

  /// Start the manifest watcher that requests rescans without mutating snapshots off the host
  /// thread.
  pub fn start_watcher<E>(&mut self, async_runtime: &mut AsyncRuntime<E>) -> bool
  where
    E: From<PackageAsyncEvent> + From<tg_service_async::TaskStatusEvent> + Send + 'static,
  {
    if self.watcher_thread.is_some() {
      return false;
    }
    let Some(request) = self.last_scan.clone() else {
      return false;
    };

    let (watcher_tx, watcher_rx) = unbounded();
    let id = async_runtime.spawn_managed_listener(true, move |event_tx, stop| {
      run_package_watcher(request, watcher_rx, event_tx, stop)
    });
    self.watcher_thread = Some(id);
    self.watcher_tx = Some(watcher_tx.clone());
    let _ = watcher_tx.send(PackageWatcherCommand::SetFiles(snapshot_watched_files(
      &self.snapshot,
    )));
    true
  }

  /// Queue a package rescan using the selected translation language.
  ///
  /// # Arguments
  ///
  /// * `async_runtime` - The shared background-task executor.
  /// * `language_code` - The registered language code.
  /// * `missing_template` - The missing template.
  pub fn request_rescan_for_language<
    E: From<PackageAsyncEvent> + From<tg_service_async::TaskStatusEvent> + Send + 'static,
  >(
    &mut self,
    async_runtime: &AsyncRuntime<E>,
    language_code: &str,
    missing_template: &str,
  ) -> bool {
    let Some(request) = self.last_scan.as_mut() else {
      return false;
    };
    request.language_code = language_code.to_owned();
    request.missing_template = missing_template.to_owned();
    self.pending_language = true;
    self.request_rescan(async_runtime)
  }

  /// Submit at most one full scan, retaining the latest intent across admission failures.
  pub fn poll_rescan<
    E: From<PackageAsyncEvent> + From<tg_service_async::TaskStatusEvent> + Send + 'static,
  >(
    &mut self,
    runtime: &AsyncRuntime<E>,
  ) {
    if !self.pending_scan
      || self.active_scan.is_some()
      || self
        .retry_after
        .is_some_and(|deadline| Instant::now() < deadline)
    {
      return;
    }
    let Some(mut request) = self.last_scan.clone() else {
      return;
    };
    request.sequence = self.scan_sequence.wrapping_add(1);
    match runtime.try_submit(PackageTask::Scan(request.clone())) {
      Ok(id) => {
        self.scan_sequence = request.sequence;
        self.last_scan = Some(request);
        self.pending_scan = false;
        self.pending_language = false;
        self.retry_after = None;
        self.active_scan = Some(id);
      }
      Err(_) => {
        self.retry_after = Some(Instant::now() + Duration::from_millis(200));
      }
    }
  }

  /// Retry aborted scans without replacing the last complete snapshot.
  pub fn scan_aborted(&mut self, id: TaskId) {
    if self.active_scan == Some(id) {
      self.defer_retry();
    }
  }

  fn defer_retry(&mut self) {
    self.active_scan = None;
    self.pending_scan = true;
    self.scan_failed = true;
    self.retry_after = Some(Instant::now() + Duration::from_secs(1));
  }

  /// Report a failed traversal separately from individual invalid packages.
  pub fn scan_failed(&self) -> bool {
    self.scan_failed
  }

  /// Report whether absence in the published view is conclusive.
  pub fn settled(&self) -> bool {
    self.snapshot_revision != 0
      && !self.pending_scan
      && self.active_scan.is_none()
      && !self.scan_failed
  }

  /// Distinguish a malformed package from an absent one.
  pub fn invalid_package(&self, id: &PackageId) -> bool {
    self.snapshot.invalid.contains(id)
  }

  /// Identify changes to effective game bindings.
  pub fn bindings_revision(&self) -> u64 {
    self.bindings_revision
  }

  /// Publish a matching completed package snapshot or retain the scan failure diagnostic.
  pub fn handle_async_event(
    &mut self,
    event: PackageAsyncEvent,
    log: &mut LogService,
  ) -> Option<PackageEvent> {
    match event {
      PackageAsyncEvent::Event(event) => {
        log_package_event(log, event.clone());
        Some(event)
      }
      PackageAsyncEvent::ScanEvent { sequence, event } => {
        if sequence != self.scan_sequence {
          return None;
        }
        log_package_event(log, event.clone());
        Some(event)
      }
      PackageAsyncEvent::WatchChanged { package_dirs } => {
        let event = PackageEvent::WatchChanged {
          folders: package_dirs.len(),
        };
        log_package_event(log, event.clone());
        Some(event)
      }
      PackageAsyncEvent::SnapshotReady {
        sequence,
        snapshot,
        finished,
        watched_files,
      } => {
        if sequence != self.scan_sequence {
          return None;
        }
        self.active_scan = None;
        if self.pending_language {
          return None;
        }
        if snapshot.incomplete {
          if self.snapshot_revision == 0 {
            self.defer_retry();
            return Some(finished);
          }
          self.defer_retry();
          return None;
        }
        self.publish_snapshot(snapshot);
        if let Some(tx) = &self.watcher_tx {
          let _ = tx.send(PackageWatcherCommand::SetFiles(watched_files));
        }
        log_package_event(log, finished.clone());
        Some(finished)
      }
    }
  }

  /// Return the current games.
  pub fn games(&self) -> Vec<PackageInfo> {
    self.snapshot.games.clone()
  }

  /// Return the revision of the currently published package snapshot.
  pub fn snapshot_revision(&self) -> u64 {
    self.snapshot_revision
  }

  /// Return the current screensavers.
  pub fn screensavers(&self) -> Vec<PackageInfo> {
    self.snapshot.screensavers.clone()
  }

  /// Find a game by its complete source/type/name identity.
  pub fn find_game(&self, source: &PackageSource, mod_id: &str) -> Option<PackageInfo> {
    find_package(&self.snapshot.games, source, mod_id)
  }

  /// Find a screensaver by its complete source/type/name identity.
  pub fn find_screensaver(&self, source: &PackageSource, mod_id: &str) -> Option<PackageInfo> {
    find_package(&self.snapshot.screensavers, source, mod_id)
  }

  /// Find a package by its complete stable identity.
  pub fn find_by_id(&self, package_id: &PackageId) -> Option<PackageInfo> {
    let packages = match package_id.package_type {
      PackageType::Game => &self.snapshot.games,
      PackageType::Screensaver => &self.snapshot.screensavers,
    };
    packages.get(*self.index.get(package_id)?).cloned()
  }

  /// Build just one effective entry for the current input owner.
  pub fn entry_by_id(&self, id: &PackageId) -> Option<PackageListEntry> {
    self
      .find_by_id(id)
      .map(|package| self.package_list_entry(package))
  }

  /// Revalidate a scanned package and resolve its current entry immediately before launching it.
  ///
  /// # Errors
  ///
  /// Return an error when the package files no longer satisfy the schema or its entry cannot be
  /// resolved safely.
  pub fn validate_for_launch(&self, package: &PackageInfo) -> Result<PathBuf, String> {
    validate_loaded_package(package)?;
    if let Some(request) = &self.last_scan {
      let parent = package.path.parent().ok_or("package root is missing")?;
      let (_, category) =
        canonical_scan_root(&request.root, parent).ok_or("invalid package category")?;
      if package
        .path
        .canonicalize()
        .map_err(|error| error.to_string())?
        .parent()
        != Some(category.as_path())
      {
        return Err("package is no longer in its scanned category".into());
      }
      let current = read_package(
        &package.path,
        &package.dir_name,
        &package.package_type,
        &package.source,
        request,
      )
      .map_err(|e| e.reason)?;
      if current.id != package.id
        || current.entry != package.entry
        || current.game.as_ref().map(|g| g.save) != package.game.as_ref().map(|g| g.save)
      {
        return Err("package identity, entry or save policy changed during launch".into());
      }
    }
    resolve_package_entry_path(package)
  }

  /// Validate the game's action declarations and effective user bindings.
  ///
  /// # Errors
  ///
  /// Return an error for invalid action names, patterns, key tokens, or effective user bindings.
  pub fn validate_game_action_map(
    &self,
    actions: &HashMap<String, Vec<Vec<String>>>,
  ) -> Result<(), String> {
    for (action, keys) in actions {
      let normalized = normalize_action_keys(action, keys.clone())?;
      if normalized != *keys {
        return Err(format!(
          "game action '{action}' contains non-canonical keys"
        ));
      }
    }
    Ok(())
  }

  /// Resolve the existing Lua entry while enforcing containment within the package scripts
  /// directory.
  ///
  /// # Errors
  ///
  /// Return an error for an invalid entry, missing script, non-file target, or a canonical path
  /// outside `scripts/`.
  pub fn resolve_entry_path(&self, package: &PackageInfo) -> Result<PathBuf, String> {
    resolve_package_entry_path(package)
  }

  /// Resolve a playable audio asset while enforcing its permitted asset root.
  ///
  /// # Errors
  ///
  /// Return an error for an invalid relative asset path, an escaping path, a missing file, or an
  /// unsupported audio source.
  pub fn resolve_audio_asset(
    &self,
    package: &PackageInfo,
    relative: &Path,
  ) -> Result<tg_core_audio::ResolvedAudioFile, tg_core_audio::AudioError> {
    resolve_package_file(&package.path, Path::new("assets"), relative)
      .map(tg_core_audio::ResolvedAudioFile::new)
      .ok_or_else(|| {
        tg_core_audio::AudioError::sanitized(tg_core_audio::AudioErrorCode::InvalidPath)
      })
  }

  /// Return the current mod games.
  pub fn mod_games(&self) -> Vec<PackageListEntry> {
    self
      .games()
      .into_iter()
      .filter(|info| info.source == PackageSource::Mod)
      .map(|info| self.package_list_entry(info))
      .collect()
  }

  /// Return the current game list.
  pub fn game_list(&self) -> Vec<PackageListEntry> {
    self
      .games()
      .into_iter()
      .map(|info| self.package_list_entry(info))
      .collect()
  }

  /// Return the current mod screensavers.
  pub fn mod_screensavers(&self) -> Vec<PackageListEntry> {
    self
      .screensavers()
      .into_iter()
      .filter(|info| info.source == PackageSource::Mod)
      .map(package_list_entry)
      .collect()
  }

  /// Return the current screensaver list.
  pub fn screensaver_list(&self) -> Vec<PackageListEntry> {
    self
      .screensavers()
      .into_iter()
      .map(package_list_entry)
      .collect()
  }

  /// Return the current total count.
  pub fn total_count(&self) -> usize {
    self.snapshot.games.len() + self.snapshot.screensavers.len()
  }

  /// Update the user game key actions used by this package service.
  pub fn set_user_game_key_actions(
    &mut self,
    actions: BTreeMap<String, BTreeMap<String, Vec<Vec<String>>>>,
  ) {
    if self.user_game_key_actions != actions {
      self.bindings_revision = self.bindings_revision.wrapping_add(1);
      self.user_game_key_actions = actions;
    }
  }

  fn package_list_entry(&self, info: PackageInfo) -> PackageListEntry {
    let locked_actions = info
      .game
      .as_ref()
      .map(|game| {
        game
          .actions
          .iter()
          .filter(|(_, action)| action.lock)
          .map(|(name, _)| name.clone())
          .collect::<HashSet<_>>()
      })
      .unwrap_or_default();
    let mut entry = package_list_entry(info);
    if let Some(actions) = self.user_game_key_actions.get(&entry.id.storage_key()) {
      for (action, keys) in actions {
        if !locked_actions.contains(action) && entry.key_default_actions.contains_key(action) {
          entry.key_actions.insert(action.clone(), keys.clone());
        }
      }
    }
    entry
  }

  fn publish_snapshot(&mut self, snapshot: PackageSnapshot) {
    self.scan_failed = false;
    let mut index = HashMap::new();
    let mut commands = HashMap::<_, Vec<_>>::new();
    for list in [&snapshot.games, &snapshot.screensavers] {
      for (position, package) in list.iter().enumerate() {
        index.insert(package.id.clone(), position);
        if let Some(command) = package
          .command()
          .filter(|command| valid_package_command(command))
        {
          commands
            .entry((package.package_type, command.to_ascii_lowercase()))
            .or_default()
            .push(package.id.clone());
        }
      }
    }
    for ids in commands.values_mut() {
      ids.sort_unstable_by_key(PackageId::storage_key);
    }
    self.index = index;
    self.command_index = commands;
    self.snapshot = snapshot;
    self.snapshot_revision = self.snapshot_revision.wrapping_add(1);
  }
}

fn find_package(
  packages: &[PackageInfo],
  source: &PackageSource,
  mod_id: &str,
) -> Option<PackageInfo> {
  packages
    .iter()
    .find(|package| &package.source == source && package.mod_id == mod_id)
    .cloned()
}

/// Execute a package scan or metadata task and emit its completion through the shared event sink.
///
/// # Arguments
///
/// * `task_id` - The identifier of the asynchronous task.
/// * `task` - The task.
/// * `event_tx` - The event tx.
///
/// # Errors
///
/// Return an error for cancelled scans, unavailable package roots, invalid package metadata, or
/// task-specific validation failures.
pub(crate) fn run_package_task<E: From<PackageAsyncEvent>>(
  task_id: TaskId,
  task: PackageTask,
  event_tx: &Sender<E>,
) -> Result<(), String> {
  match task {
    PackageTask::Scan(request) => {
      let total_candidates = count_package_candidates(&request);
      send_scan_event(
        event_tx,
        request.sequence,
        PackageEvent::ScanStarted {
          total: total_candidates,
        },
      );
      let mut report = scan_all_packages(
        &request,
        &mut |event| send_scan_event(event_tx, request.sequence, event),
        total_candidates,
      );
      for event in report.events.drain(..) {
        send_scan_event(event_tx, request.sequence, event);
      }
      let finished = scan_finished_event(&report);
      let _ = event_tx.send(E::from(PackageAsyncEvent::SnapshotReady {
        sequence: request.sequence,
        snapshot: report.snapshot,
        finished,
        watched_files: report.watched_files,
      }));
      let _ = task_id;
      Ok(())
    }
  }
}

fn send_package_event<E: From<PackageAsyncEvent>>(event_tx: &Sender<E>, event: PackageEvent) {
  let _ = event_tx.send(E::from(PackageAsyncEvent::Event(event)));
}

fn send_scan_event<E: From<PackageAsyncEvent>>(
  event_tx: &Sender<E>,
  sequence: u64,
  event: PackageEvent,
) {
  let _ = event_tx.send(E::from(PackageAsyncEvent::ScanEvent { sequence, event }));
}

fn scan_finished_event(report: &ScanReport) -> PackageEvent {
  PackageEvent::ScanFinished {
    total: report.snapshot.games.len() + report.snapshot.screensavers.len(),
    games: report.snapshot.games.len(),
    screensavers: report.snapshot.screensavers.len(),
    errors: report.errors,
    duplicates: report.duplicates,
  }
}

fn log_package_event(log: &mut LogService, event: PackageEvent) {
  match event {
    PackageEvent::Info(message) => {
      log.info_message(LogSource::Pack, message.clone());
      log.info_package_scan_message(message);
    }
    PackageEvent::Warn(message) => {
      log.warn_message(LogSource::Pack, message.clone());
      log.warn_package_scan_message(message);
    }
    PackageEvent::PackageWarn {
      package_id: _,
      message,
    } => {
      log.warn_package_scan_message(message);
    }
    PackageEvent::Diagnostic {
      package_id,
      diagnostic,
    } => {
      let message = HostLogMessage::new(
        "log_info.package.diagnostic",
        "Package manifest {path} failed [{code}] at {field} ({line}:{column}): {reason}",
      )
      .param("code", &diagnostic.code)
      .param("path", &diagnostic.relative_package_path)
      .param("field", &diagnostic.field_path)
      .param(
        "line",
        diagnostic.line.map_or("-".to_string(), |v| v.to_string()),
      )
      .param(
        "column",
        diagnostic.column.map_or("-".to_string(), |v| v.to_string()),
      )
      .param("reason", &diagnostic.reason);
      let message = if let Some(package_id) = package_id {
        message.param("package", package_id.storage_key())
      } else {
        message.param("package", "-")
      };
      log.warn_package_scan_message(message);
    }
    PackageEvent::Loaded {
      package_id,
      relative_package_path,
    } => log.info_package_scan_message(
      HostLogMessage::new(
        "log_info.package.loaded",
        "Package {package} loaded successfully from {path}.",
      )
      .param("package", package_id.storage_key())
      .param("path", relative_package_path),
    ),
    PackageEvent::ScanStarted { total } => {
      let message = HostLogMessage::new(
        "log_info.package.scan_started",
        "Package scan started ({total} candidates).",
      )
      .param("total", total.to_string());
      log.info_message(LogSource::Pack, message.clone());
      log.info_package_scan_message(message);
    }
    PackageEvent::ScanProgress { .. } => {}
    PackageEvent::WatchChanged { folders } => log.info_message(
      LogSource::Pack,
      HostLogMessage::new(
        "log_info.hot_reload.changed",
        "Package files changed; a rescan was scheduled.",
      )
      .param("folders", folders.to_string()),
    ),
    PackageEvent::ScanFinished {
      total,
      games,
      screensavers,
      errors,
      duplicates,
    } => {
      let message = HostLogMessage::new(
        "log_info.package.scan_finished",
        "Package scan finished: {success} loaded, {failed} failed, {duplicate} duplicates.",
      )
      .param("success", (games + screensavers).to_string())
      .param("failed", errors.to_string())
      .param("duplicate", duplicates.to_string())
      .param("total", total.to_string());
      log.info_message(LogSource::Pack, message.clone());
      log.info_package_scan_message(message);
    }
  }
}

fn infer_field_path(reason: &str) -> String {
  let candidate = reason
    .split_whitespace()
    .next()
    .unwrap_or("$")
    .trim_matches(|character: char| {
      !character.is_ascii_alphanumeric() && !matches!(character, '.' | '_' | '[' | ']' | '-')
    });
  if candidate.contains('.') || candidate.contains('[') || candidate.contains('_') {
    candidate.to_string()
  } else {
    "$".to_string()
  }
}

fn run_package_watcher<E: From<PackageAsyncEvent> + Send + 'static>(
  request: ScanRequest,
  command_rx: Receiver<PackageWatcherCommand>,
  event_tx: Sender<E>,
  stop: Arc<AtomicBool>,
) -> JoinHandle<()> {
  std::thread::spawn(move || {
    let roots = package_scan_roots(&request);
    let (raw_event_tx, raw_event_rx) = crossbeam_channel::bounded::<Event>(2048);
    let lost_events = Arc::new(AtomicBool::new(false));
    let overflow = lost_events.clone();

    let mut watcher = match RecommendedWatcher::new(
      move |result: notify::Result<Event>| {
        if result.is_err() || result.is_ok_and(|event| raw_event_tx.try_send(event).is_err()) {
          overflow.store(true, Ordering::Release);
        }
      },
      Config::default(),
    ) {
      Ok(watcher) => watcher,
      Err(error) => {
        send_package_event(
          &event_tx,
          PackageEvent::Warn(
            HostLogMessage::new(
              "log_info.package.watch_failed",
              "Package watcher could not start: {error}",
            )
            .param("error", error.to_string()),
          ),
        );
        // Keep hot reload available even when native notifications are unavailable.
        while !stop.load(Ordering::Acquire) {
          for _ in 0..50 {
            if stop.load(Ordering::Acquire) {
              return;
            }
            std::thread::sleep(Duration::from_millis(100));
          }
          while command_rx.try_recv().is_ok() {}
          let _ = event_tx.try_send(E::from(PackageAsyncEvent::WatchChanged {
            package_dirs: roots.clone(),
          }));
        }
        return;
      }
    };

    let mut watched_dirs = HashSet::<PathBuf>::new();
    let mut watched_files = HashMap::<PathBuf, PathBuf>::new();

    for root in &roots {
      if root.exists() {
        watch_package_dir(&mut watcher, &mut watched_dirs, root, &event_tx);
      } else {
        send_package_event(
          &event_tx,
          PackageEvent::Warn(
            HostLogMessage::new(
              "log_info.package.root_missing",
              "Package watch root does not exist: {path}",
            )
            .param("path", root.display().to_string()),
          ),
        );
      }
    }
    send_package_event(
      &event_tx,
      PackageEvent::Info(
        HostLogMessage::new(
          "log_info.package.watch_started",
          "Package watcher started on {count} roots.",
        )
        .param("count", roots.len().to_string()),
      ),
    );

    let debounce = Duration::from_millis(500);
    let mut pending = HashSet::<PathBuf>::new();
    let mut last_repair = Instant::now();
    let mut first_pending = None;
    let mut last_event_at: Option<Instant> = None;

    while !stop.load(Ordering::SeqCst) {
      if lost_events.swap(false, Ordering::AcqRel)
        || (last_repair.elapsed() >= Duration::from_secs(5)
          && roots
            .iter()
            .any(|root| root.is_dir() && !watched_dirs.contains(root)))
      {
        pending.extend(roots.iter().cloned());
        last_repair = Instant::now();
        sync_package_watch_dirs(
          &mut watcher,
          &mut watched_dirs,
          &roots,
          watched_files.keys(),
          &event_tx,
        );
      }
      for command in command_rx.try_iter() {
        match command {
          PackageWatcherCommand::SetFiles(files) => {
            watched_files = watched_file_package_dirs(&roots, files);
            sync_package_watch_dirs(
              &mut watcher,
              &mut watched_dirs,
              &roots,
              watched_files.keys(),
              &event_tx,
            );
          }
        }
      }

      match raw_event_rx.recv_timeout(Duration::from_millis(100)) {
        Ok(event) => {
          queue_package_watch_event(
            &mut watcher,
            &mut watched_dirs,
            &roots,
            &watched_files,
            event,
            &event_tx,
            &mut pending,
          );
          last_event_at = Some(Instant::now());
        }
        Err(RecvTimeoutError::Timeout) => {}
        Err(RecvTimeoutError::Disconnected) => break,
      }

      for event in raw_event_rx.try_iter().take(255) {
        queue_package_watch_event(
          &mut watcher,
          &mut watched_dirs,
          &roots,
          &watched_files,
          event,
          &event_tx,
          &mut pending,
        );
        last_event_at = Some(Instant::now());
      }

      if !pending.is_empty()
        && (first_pending.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(1)
          || last_event_at.is_some_and(|time| time.elapsed() >= debounce))
      {
        first_pending = None;
        let mut package_dirs = pending.drain().collect::<Vec<_>>();
        package_dirs.sort();
        if event_tx
          .try_send(E::from(PackageAsyncEvent::WatchChanged { package_dirs }))
          .is_err()
        {
          lost_events.store(true, Ordering::Release);
        }
        last_event_at = None;
      }
    }
  })
}

fn snapshot_watched_files(snapshot: &PackageSnapshot) -> Vec<PathBuf> {
  snapshot
    .games
    .iter()
    .chain(snapshot.screensavers.iter())
    .flat_map(|info| info.watched_files.clone())
    .chain(snapshot.repair_files.iter().cloned())
    .collect()
}

fn watched_file_package_dirs(roots: &[PathBuf], files: Vec<PathBuf>) -> HashMap<PathBuf, PathBuf> {
  files
    .into_iter()
    .filter_map(|file| watched_file_package_dir(roots, &file).map(|dir| (file, dir)))
    .collect()
}

fn sync_package_watch_dirs<'a, E: From<PackageAsyncEvent>>(
  watcher: &mut RecommendedWatcher,
  watched_dirs: &mut HashSet<PathBuf>,
  roots: &[PathBuf],
  files: impl Iterator<Item = &'a PathBuf>,
  event_tx: &Sender<E>,
) {
  let mut next_dirs = roots.iter().cloned().collect::<HashSet<_>>();
  next_dirs.extend(roots.iter().flat_map(first_level_package_dirs));
  // Watch each ancestor so missing resource directories can be created or rebuilt later.
  for file in files {
    let Some(package_dir) = watched_file_package_dir(roots, file) else {
      continue;
    };
    let mut parent = file.parent();
    while let Some(dir) = parent {
      next_dirs.insert(dir.to_path_buf());
      if dir == package_dir {
        break;
      }
      parent = dir.parent();
    }
  }

  for dir in watched_dirs
    .iter()
    .filter(|dir| !next_dirs.contains(*dir) || !dir.is_dir())
    .cloned()
    .collect::<Vec<_>>()
  {
    let _ = watcher.unwatch(&dir);
    watched_dirs.remove(&dir);
  }

  for dir in next_dirs {
    if dir.is_dir() {
      watch_package_dir(watcher, watched_dirs, &dir, event_tx);
    }
  }
}

fn first_level_package_dirs(root: &PathBuf) -> Vec<PathBuf> {
  std::fs::read_dir(root)
    .map(|entries| {
      entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect()
    })
    .unwrap_or_default()
}

fn watch_package_dir<E: From<PackageAsyncEvent>>(
  watcher: &mut RecommendedWatcher,
  watched_dirs: &mut HashSet<PathBuf>,
  dir: &Path,
  event_tx: &Sender<E>,
) {
  let dir = dir.to_path_buf();
  if !watched_dirs.insert(dir.clone()) {
    return;
  }

  if let Err(error) = watcher.watch(&dir, RecursiveMode::NonRecursive) {
    watched_dirs.remove(&dir);
    send_package_event(
      event_tx,
      PackageEvent::Warn(
        HostLogMessage::new(
          "log_info.package.watch_path_failed",
          "Package path {path} could not be watched: {error}",
        )
        .param("path", dir.display().to_string())
        .param("error", error.to_string()),
      ),
    );
  }
}

fn queue_package_watch_event<E: From<PackageAsyncEvent>>(
  watcher: &mut RecommendedWatcher,
  watched_dirs: &mut HashSet<PathBuf>,
  roots: &[PathBuf],
  watched_files: &HashMap<PathBuf, PathBuf>,
  event: Event,
  event_tx: &Sender<E>,
  pending: &mut HashSet<PathBuf>,
) {
  if !matches!(
    event.kind,
    EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
  ) {
    return;
  }

  let mut refresh_dirs = false;
  for path in event.paths {
    if matches!(
      event.kind,
      EventKind::Remove(_) | EventKind::Modify(notify::event::ModifyKind::Name(_))
    ) {
      // A replacement directory needs a new OS watch even when the path already exists.
      for dir in watched_dirs
        .iter()
        .filter(|dir| dir.starts_with(&path))
        .cloned()
        .collect::<Vec<_>>()
      {
        let _ = watcher.unwatch(&dir);
        watched_dirs.remove(&dir);
      }
    }
    if let Some(package_dir) = watched_package_dir(roots, &path) {
      if package_dir.exists() {
        watch_package_dir(watcher, watched_dirs, &package_dir, event_tx);
      }
      pending.insert(package_dir);
      refresh_dirs = true;
    }

    // Directory events also affect tracked files beneath that directory.
    for (file, package_dir) in watched_files {
      if file.starts_with(&path) {
        pending.insert(package_dir.clone());
        refresh_dirs = true;
      }
    }
  }
  if refresh_dirs {
    sync_package_watch_dirs(watcher, watched_dirs, roots, watched_files.keys(), event_tx);
  }
}

fn watched_package_dir(roots: &[PathBuf], path: &Path) -> Option<PathBuf> {
  if matches!(
    path.file_name().and_then(|name| name.to_str()),
    Some("package.json" | "display.json" | "game.json" | "screensaver.json" | "actions.json")
  ) {
    let dir = path.parent()?;
    return roots
      .iter()
      .any(|root| dir.parent().is_some_and(|parent| parent == root))
      .then(|| dir.to_path_buf());
  }

  roots
    .iter()
    .any(|root| path.parent().is_some_and(|parent| parent == root))
    .then(|| path.to_path_buf())
}

fn watched_file_package_dir(roots: &[PathBuf], path: &Path) -> Option<PathBuf> {
  roots.iter().find_map(|root| {
    let relative = path.strip_prefix(root).ok()?;
    let mut components = relative.components();
    let package_name = components.next()?;
    components.next()?;
    match package_name {
      Component::Normal(name) => Some(root.join(name)),
      _ => None,
    }
  })
}

fn package_scan_roots(request: &ScanRequest) -> Vec<PathBuf> {
  [
    "scripts/game",
    "scripts/screensaver",
    "data/mod/game",
    "data/mod/screensaver",
  ]
  .into_iter()
  .map(|relative| request.root.join(relative))
  .collect()
}

fn package_list_entry(info: PackageInfo) -> PackageListEntry {
  let icon_path = match &info.display.icon {
    PackageAsset::Image { path, .. } => resolve_package_image_path(&info.path, Path::new(path))
      .map(|path| path.to_string_lossy().to_string()),
    _ => None,
  };
  let icon = icon_path
    .as_ref()
    .map(|path| match &info.display.icon {
      PackageAsset::Image { mode, .. } => PackageAsset::Image {
        path: path.clone(),
        mode: *mode,
      },
      PackageAsset::Text { .. } => unreachable!("icon path only exists for image assets"),
    })
    .unwrap_or_else(|| info.display.icon.clone());
  let banner = match &info.display.banner {
    PackageAsset::Image { path, mode } => resolve_package_image_path(&info.path, Path::new(path))
      .map(|path| PackageAsset::Image {
        path: path.to_string_lossy().to_string(),
        mode: *mode,
      })
      .unwrap_or_else(default_banner_asset),
    PackageAsset::Text { .. } => info.display.banner.clone(),
  };
  let mouse_required = info.game.as_ref().is_some_and(|game| game.mouse);
  let truecolor_required = info.game.as_ref().is_some_and(|game| game.truecolor)
    || info
      .screensaver
      .as_ref()
      .is_some_and(|screensaver| screensaver.truecolor);
  let supported_languages = info
    .game
    .as_ref()
    .map(|game| game.supported_languages.clone())
    .unwrap_or_default();
  let key_actions: HashMap<String, Vec<Vec<String>>> = info
    .game
    .as_ref()
    .map(|game| {
      game
        .actions
        .iter()
        .map(|(name, action)| (name.clone(), action.keys.clone()))
        .collect()
    })
    .unwrap_or_default();
  let game_name = info
    .game
    .as_ref()
    .map(|game| game.name.clone())
    .unwrap_or_default();
  let screensaver_name = info
    .screensaver
    .as_ref()
    .map(|screensaver| screensaver.name.clone())
    .unwrap_or_default();
  let game_detail = info
    .game
    .as_ref()
    .map(|game| game.detail.clone())
    .unwrap_or_else(|| info.display.description.clone());
  let score_enabled = info
    .game
    .as_ref()
    .and_then(|game| game.score.as_ref())
    .is_some_and(|score| score.enabled);
  let score_empty_text = info
    .game
    .as_ref()
    .and_then(|game| game.score.as_ref())
    .map(|score| score.empty_text.clone())
    .unwrap_or_default();
  let screensaver_command = info
    .screensaver
    .as_ref()
    .map(|screensaver| screensaver.command.clone())
    .unwrap_or_default();

  PackageListEntry {
    id: info.id,
    mod_id: info.mod_id,
    source: info.source,
    package_type: info.package_type,
    key_default_actions: key_actions.clone(),
    key_actions,
    title: info.display.title,
    game_name,
    screensaver_name,
    game_detail,
    description: info.display.description,
    author: info.display.author,
    version: info.version,
    icon,
    icon_path,
    banner,
    path: info.path,
    enabled: true,
    debug: false,
    mouse_required,
    truecolor_required,
    supported_languages,
    score_enabled,
    score_empty_text,
    best_string: None,
    best_values: HashMap::new(),
    min_width: info.runtime.min_width,
    min_height: info.runtime.min_height,
    screensaver_command,
  }
}

fn scan_all_packages(
  request: &ScanRequest,
  emit_event: &mut impl FnMut(PackageEvent),
  total: usize,
) -> ScanReport {
  let mut report = ScanReport {
    snapshot: PackageSnapshot::default(),
    events: Vec::new(),
    errors: 0,
    duplicates: 0,
    watched_files: Vec::new(),
  };
  let mut scanned = 0;

  scan_dir(
    &mut report,
    request,
    emit_event,
    total,
    &mut scanned,
    ScanTarget {
      relative: "scripts/game",
      expected_type: PackageType::Game,
      source: PackageSource::Official,
    },
  );
  scan_dir(
    &mut report,
    request,
    emit_event,
    total,
    &mut scanned,
    ScanTarget {
      relative: "scripts/screensaver",
      expected_type: PackageType::Screensaver,
      source: PackageSource::Official,
    },
  );
  scan_dir(
    &mut report,
    request,
    emit_event,
    total,
    &mut scanned,
    ScanTarget {
      relative: "data/mod/game",
      expected_type: PackageType::Game,
      source: PackageSource::Mod,
    },
  );
  scan_dir(
    &mut report,
    request,
    emit_event,
    total,
    &mut scanned,
    ScanTarget {
      relative: "data/mod/screensaver",
      expected_type: PackageType::Screensaver,
      source: PackageSource::Mod,
    },
  );

  report
}

struct ScanTarget {
  relative: &'static str,
  expected_type: PackageType,
  source: PackageSource,
}

fn scan_dir(
  report: &mut ScanReport,
  request: &ScanRequest,
  emit_event: &mut impl FnMut(PackageEvent),
  total: usize,
  scanned: &mut usize,
  target: ScanTarget,
) {
  let ScanTarget {
    relative,
    expected_type,
    source,
  } = target;
  let dir = request.root.join(relative);
  let Some((canonical_root, canonical_dir)) = canonical_scan_root(&request.root, &dir) else {
    if dir.try_exists().unwrap_or(true) {
      report.snapshot.incomplete = true;
    }
    return;
  };
  if !canonical_dir.starts_with(&canonical_root) {
    return;
  }
  let entries = match std::fs::read_dir(&dir) {
    Ok(e) => e,
    Err(_) => {
      report.snapshot.incomplete = true;
      return;
    }
  };

  for entry in entries {
    let Ok(entry) = entry else {
      report.snapshot.incomplete = true;
      continue;
    };
    let path = entry.path();
    if path.try_exists().is_err() {
      report.snapshot.incomplete = true;
      continue;
    }
    if !path.is_dir() {
      continue;
    }
    let dir_name = path.file_name().unwrap().to_string_lossy().to_string();
    let package_is_direct_child = path
      .canonicalize()
      .ok()
      .and_then(|canonical| canonical.parent().map(|parent| parent == canonical_dir))
      .unwrap_or(false);
    if !package_is_direct_child {
      report.events.push(PackageEvent::Warn(
        HostLogMessage::new(
          "log_info.package.path_rejected",
          "Package directory {path} escapes its scan root and was rejected.",
        )
        .param("path", format!("{relative}/{dir_name}")),
      ));
      report.errors += 1;
      *scanned += 1;
      emit_event(PackageEvent::ScanProgress {
        scanned: *scanned,
        total,
      });
      continue;
    }

    match read_package(&path, &dir_name, &expected_type, &source, request) {
      Ok(info) => {
        if has_package_id(&report.snapshot, &info.id) {
          report.events.push(PackageEvent::PackageWarn {
            package_id: info.id.clone(),
            message: HostLogMessage::new(
              "log_info.package.duplicate",
              "Duplicate package id {package} was found at {path}; the first package was kept.",
            )
            .param("package", info.id.to_string())
            .param("path", dir_name),
          });
          report.duplicates += 1;
          *scanned += 1;
          emit_event(PackageEvent::ScanProgress {
            scanned: *scanned,
            total,
          });
          continue;
        }
        report.watched_files.extend(info.watched_files.clone());
        report.events.push(PackageEvent::Loaded {
          package_id: info.id.clone(),
          relative_package_path: format!("{relative}/{dir_name}/package.json"),
        });
        insert(&mut report.snapshot, info);
      }
      Err(error) => {
        if error.code == "read_failed"
          && std::fs::File::open(path.join(error.source_file.name()))
            .is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound)
        {
          report.snapshot.incomplete = true;
        }
        if let Ok(raw) = read_package_config_file::<serde_json::Value>(
          &path,
          config_file_for(expected_type),
          MAX_PACKAGE_MANIFEST_BYTES,
        ) && let Some(value) = raw["entry"].as_str()
          && let Ok(entry) = resolve_entry(&path, value)
        {
          let file = path.join("scripts").join(entry);
          report.snapshot.repair_files.push(file.clone());
          report.watched_files.push(file);
        }
        let package_id = read_manifest_package_id(&path, source);
        if let Some(id) = &package_id {
          report.snapshot.invalid.insert(id.clone());
        }
        let relative_package_path = format!("{relative}/{dir_name}/package.json");
        report.events.extend(
          error
            .into_diagnostics(relative_package_path)
            .into_iter()
            .map(|diagnostic| PackageEvent::Diagnostic {
              package_id: package_id.clone(),
              diagnostic,
            }),
        );
        report.errors += 1;
      }
    }
    *scanned += 1;
    emit_event(PackageEvent::ScanProgress {
      scanned: *scanned,
      total,
    });
  }
}

fn canonical_scan_root(root: &Path, category: &Path) -> Option<(PathBuf, PathBuf)> {
  let canonical_root = root.canonicalize().ok()?;
  let canonical_category = category.canonicalize().ok()?;
  canonical_category
    .starts_with(&canonical_root)
    .then_some((canonical_root, canonical_category))
}

fn count_package_candidates(request: &ScanRequest) -> usize {
  [
    "scripts/game",
    "scripts/screensaver",
    "data/mod/game",
    "data/mod/screensaver",
  ]
  .into_iter()
  .map(|relative| count_child_dirs(&request.root.join(relative)))
  .sum()
}

fn count_child_dirs(dir: &Path) -> usize {
  std::fs::read_dir(dir)
    .map(|entries| {
      entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .count()
    })
    .unwrap_or(0)
}

fn read_package(
  dir: &Path,
  dir_name: &str,
  expected_type: &PackageType,
  source: &PackageSource,
  request: &ScanRequest,
) -> Result<PackageInfo, PackageReadError> {
  let raw =
    read_package_config_file::<RawPackageHeader>(dir, "package.json", MAX_PACKAGE_MANIFEST_BYTES)?;
  let mut watched_files = vec![dir.join("package.json")];
  if *expected_type == PackageType::Game {
    push_package_i18n_watch_path(
      dir,
      &request.language_code,
      "best_string.json",
      &mut watched_files,
    );
    push_package_i18n_watch_path(dir, "en_us", "best_string.json", &mut watched_files);
  }
  let mut manifest_errors = Vec::new();

  if let Err(reason) = validate_manifest_version(&raw.manifest_version) {
    manifest_errors.push(PackageReadError::at("manifest_version", reason));
  }
  if raw
    .package
    .as_deref()
    .is_some_and(|value| value != "tui game")
  {
    manifest_errors.push(PackageReadError::at(
      "package",
      "package must be the string 'tui game' when present",
    ));
  }

  let pkg_type = match parse_package_type(&raw.package_type) {
    Ok(package_type) => {
      PackageReadError::push_if(
        &mut manifest_errors,
        package_type != *expected_type,
        "type",
        format!(
          "type mismatch: manifest says {:?}, directory expects {:?}",
          package_type, expected_type
        ),
      );
      Some(package_type)
    }
    Err(reason) => {
      manifest_errors.push(PackageReadError::at("type", reason));
      None
    }
  };
  let package_id = pkg_type.and_then(|package_type| {
    match PackageId::new(*source, package_type, raw.mod_id.clone()) {
      Ok(package_id) => Some(package_id),
      Err(reason) => {
        manifest_errors.push(PackageReadError::at("mod_id", reason));
        None
      }
    }
  });
  PackageReadError::push_if(
    &mut manifest_errors,
    raw.version_code == 0,
    "version_code",
    "version_code must be > 0".to_string(),
  );
  if let Err(reason) = validate_api_version(&raw.api_version) {
    manifest_errors.push(PackageReadError::at("api_version", reason));
  }
  if !manifest_errors.is_empty() {
    return Err(PackageReadError::combine(manifest_errors));
  }
  let pkg_type = pkg_type.expect("valid package type checked above");
  let package_id = package_id.expect("valid package ID checked above");

  let display: RawDisplay =
    read_package_config_file(dir, "display.json", MAX_PACKAGE_MANIFEST_BYTES)?;
  watched_files.push(dir.join("display.json"));
  match pkg_type {
    PackageType::Game => reject_config_file_if_present(dir, "screensaver.json")?,
    PackageType::Screensaver => {
      reject_config_file_if_present(dir, "game.json")?;
      reject_config_file_if_present(dir, "actions.json")?;
    }
  }
  let (raw_entry, runtime, raw_game, raw_screensaver, raw_actions) = match pkg_type {
    PackageType::Game => {
      let game: RawGameConfig =
        read_package_config_file(dir, "game.json", MAX_PACKAGE_MANIFEST_BYTES)?;
      watched_files.push(dir.join("game.json"));
      let actions = read_optional_package_config_file::<RawActions>(
        dir,
        "actions.json",
        MAX_PACKAGE_MANIFEST_BYTES,
      )?;
      watched_files.push(dir.join("actions.json"));
      (
        game.entry.clone(),
        PackageRuntime {
          min_width: game.min_width,
          min_height: game.min_height,
        },
        Some(game),
        None,
        actions.unwrap_or_default(),
      )
    }
    PackageType::Screensaver => {
      let screen: RawScreensaverConfig =
        read_package_config_file(dir, "screensaver.json", MAX_PACKAGE_MANIFEST_BYTES)?;
      validate_target_fps(screen.target_fps)
        .map_err(|reason| PackageReadError::at("target_fps", reason).in_file("screensaver.json"))?;
      watched_files.push(dir.join("screensaver.json"));
      (
        screen.entry.clone(),
        PackageRuntime {
          min_width: screen.min_width,
          min_height: screen.min_height,
        },
        None,
        Some(screen),
        RawActions::default(),
      )
    }
  };
  let entry = resolve_entry(dir, &raw_entry)
    .map_err(|reason| PackageReadError::at("entry", reason).in_file(config_file_for(pkg_type)))?;

  let version = resolve_config_text(
    dir,
    &raw.version,
    request,
    &mut watched_files,
    "version",
    "package.json",
  )?;
  if version.trim().is_empty() {
    return Err(PackageReadError::at("version", "version is empty"));
  }
  let title = resolve_config_text(
    dir,
    &display.title,
    request,
    &mut watched_files,
    "display.title",
    "display.json",
  )?;
  if title.trim().is_empty() {
    return Err(PackageReadError::at("title", "display.title is empty").in_file("display.json"));
  }
  let description = resolve_config_text(
    dir,
    &display.description,
    request,
    &mut watched_files,
    "display.description",
    "display.json",
  )?;
  let author = resolve_config_text(
    dir,
    &display.author,
    request,
    &mut watched_files,
    "display.author",
    "display.json",
  )?;
  let icon = parse_package_asset(dir, &display.icon, AssetShape::Icon, &mut watched_files)
    .map_err(|reason| PackageReadError::at("icon", reason).in_file("display.json"))?
    .unwrap_or_else(default_icon_asset);
  let banner = parse_package_asset(dir, &display.banner, AssetShape::Banner, &mut watched_files)
    .map_err(|reason| PackageReadError::at("banner", reason).in_file("display.json"))?
    .unwrap_or_else(default_banner_asset);

  let (game, screensaver) = match (raw_game, raw_screensaver) {
    (Some(g), None) => {
      let source_file = "game.json";
      validate_target_fps(g.target_fps)
        .map_err(|reason| PackageReadError::at("target_fps", reason).in_file(source_file))?;
      if g.command.trim().is_empty() {
        return Err(PackageReadError::at("command", "game.command is empty").in_file(source_file));
      }
      let name = resolve_config_text(
        dir,
        &g.name,
        request,
        &mut watched_files,
        "name",
        source_file,
      )?;
      if name.trim().is_empty() {
        return Err(PackageReadError::at("name", "game.name is empty").in_file(source_file));
      }
      let detail = resolve_config_text(
        dir,
        &g.detail,
        request,
        &mut watched_files,
        "detail",
        source_file,
      )?;
      let supported_languages = normalize_language_codes(&g.language)
        .map_err(|reason| PackageReadError::at("language", reason).in_file(source_file))?;
      let mut actions = HashMap::new();
      let mut action_order = Vec::new();
      for (name, action) in raw_actions {
        let description = resolve_config_text(
          dir,
          &action.description,
          request,
          &mut watched_files,
          &format!("{name}.description"),
          "actions.json",
        )?;
        let keys = normalize_action_keys(&name, action.keys)
          .map_err(|reason| PackageReadError::at(name.clone(), reason).in_file("actions.json"))?;
        action_order.push(name.clone());
        actions.insert(
          name,
          ActionConfig {
            description,
            keys,
            lock: action.lock,
            priority: action.priority,
          },
        );
      }

      let score = g
        .best_score
        .map(|score| {
          let empty_text = if score.enable {
            match score.empty_text {
              Some(value) => resolve_config_text(
                dir,
                &value,
                request,
                &mut watched_files,
                "best_score.empty_text",
                source_file,
              )?,
              None => String::new(),
            }
          } else {
            String::new()
          };
          Ok::<_, PackageReadError>(ScoreConfig {
            enabled: score.enable,
            empty_text,
          })
        })
        .transpose()?;
      (
        Some(GameConfig {
          name,
          detail,
          command: g.command,
          mouse: g.mouse.unwrap_or(false),
          truecolor: g.truecolor.unwrap_or(false),
          target_fps: g.target_fps,
          save: g.save_game.unwrap_or(false),
          supported_languages,
          score,
          actions,
          action_order,
        }),
        None,
      )
    }
    (None, Some(s)) => {
      if s.command.trim().is_empty() {
        return Err(
          PackageReadError::at("command", "screensaver.command is empty")
            .in_file("screensaver.json"),
        );
      }
      let name = resolve_config_text(
        dir,
        &s.name,
        request,
        &mut watched_files,
        "name",
        "screensaver.json",
      )?;
      if name.trim().is_empty() {
        return Err(
          PackageReadError::at("name", "screensaver.name is empty").in_file("screensaver.json"),
        );
      }
      (
        None,
        Some(ScreensaverConfig {
          name,
          truecolor: s.truecolor.unwrap_or(false),
          command: s.command,
          target_fps: s.target_fps,
        }),
      )
    }
    _ => {
      return Err(PackageReadError::at(
        "type",
        "package config did not match package type",
      ));
    }
  };

  watched_files.push(dir.join("scripts").join(&entry));
  let package = PackageInfo {
    id: package_id,
    source: *source,
    dir_name: dir_name.to_string(),
    mod_id: raw.mod_id,
    package_type: pkg_type,
    version,
    version_code: raw.version_code,
    manifest_version: raw.manifest_version,
    api_version: raw.api_version,
    entry,
    display: PackageDisplay {
      title,
      description,
      author,
      icon,
      banner,
    },
    runtime,
    game,
    screensaver,
    path: dir.to_path_buf(),
    watched_files,
  };
  validate_loaded_package(&package)
    .map_err(|reason| PackageReadError::semantic(reason).in_file(config_file_for(pkg_type)))?;
  resolve_package_entry_path(&package)
    .map_err(|reason| PackageReadError::semantic(reason).in_file(config_file_for(pkg_type)))?;
  Ok(package)
}

fn config_file_for(package_type: PackageType) -> &'static str {
  match package_type {
    PackageType::Game => "game.json",
    PackageType::Screensaver => "screensaver.json",
  }
}

fn reject_config_file_if_present(
  package_dir: &Path,
  file_name: &'static str,
) -> Result<(), PackageReadError> {
  match std::fs::symlink_metadata(package_dir.join(file_name)) {
    Ok(_) => Err(
      PackageReadError::at(
        "$",
        format!("this package type must not include {file_name}"),
      )
      .in_file(file_name),
    ),
    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
    Err(error) => Err(
      PackageReadError::at("$", format!("cannot inspect {file_name}: {error}")).in_file(file_name),
    ),
  }
}

fn resolve_config_text(
  package_dir: &Path,
  value: &RawPackageText,
  request: &ScanRequest,
  watched_files: &mut Vec<PathBuf>,
  field: &str,
  source_file: &'static str,
) -> Result<String, PackageReadError> {
  resolve_package_text(
    package_dir,
    value,
    request,
    watched_files,
    field,
    source_file,
  )
  .map_err(|reason| PackageReadError::semantic(reason).in_file(source_file))
}

fn normalize_action_keys(action: &str, keys: Vec<Vec<String>>) -> Result<Vec<Vec<String>>, String> {
  if action.trim().is_empty() {
    return Err("game action name is empty".to_string());
  }
  if keys.len() > 2 {
    return Err(format!(
      "game action '{action}' registers {} key bindings; at most 2 are allowed",
      keys.len()
    ));
  }
  let mut normalized_patterns = Vec::with_capacity(keys.len());
  let mut seen_patterns = HashSet::new();
  for (pattern_index, pattern) in keys.into_iter().enumerate() {
    if pattern.is_empty() {
      return Err(format!(
        "game action '{action}' key pattern {pattern_index} is empty"
      ));
    }
    if pattern.len() > 2 {
      return Err(format!(
        "game action '{action}' key pattern {pattern_index} contains {} keys; at most 2 are allowed",
        pattern.len()
      ));
    }

    let mut normalized = Vec::with_capacity(pattern.len());
    for token in pattern {
      normalized.push(
        canonical_key_token(&token)
          .ok_or_else(|| format!("game action '{action}' contains unknown key token '{token}'"))?,
      );
    }
    if normalized.len() == 2 && normalized[0] == normalized[1] {
      return Err(format!(
        "game action '{action}' key pattern {pattern_index} contains the same key twice"
      ));
    }

    let mut pattern_identity = normalized.clone();
    pattern_identity.sort_unstable();
    if !seen_patterns.insert(pattern_identity) {
      return Err(format!(
        "game action '{action}' contains a duplicate key binding"
      ));
    }
    normalized_patterns.push(normalized);
  }
  Ok(normalized_patterns)
}

fn read_manifest_package_id(dir: &Path, source: PackageSource) -> Option<PackageId> {
  let content =
    read_utf8_file_limited(&dir.join("package.json"), MAX_PACKAGE_MANIFEST_BYTES).ok()?;
  let value: serde_json::Value = serde_json::from_str(&content).ok()?;
  let mod_id = value.get("mod_id")?.as_str()?;
  let package_type = value
    .get("type")?
    .as_str()
    .and_then(|value| parse_package_type(value).ok())?;
  PackageId::new(source, package_type, mod_id).ok()
}

fn validate_manifest_version(versions: &[u32]) -> Result<(), String> {
  if versions.contains(&PACKAGE_MANIFEST_VERSION) {
    Ok(())
  } else {
    Err(format!(
      "manifest_version must include the host manifest version {PACKAGE_MANIFEST_VERSION}"
    ))
  }
}

fn validate_api_version(requirement: &str) -> Result<(), String> {
  match HOST_API_RELEASE.matches(requirement) {
    Ok(true) => Ok(()),
    Ok(false) => Err(format!(
      "api_version does not match host API {HOST_API_RELEASE}"
    )),
    Err(error) => Err(format!("invalid api_version: {error}")),
  }
}

fn validate_target_fps(target: Option<u32>) -> Result<(), String> {
  if let Some(fps) = target
    && !VALID_TARGET_FPS.contains(&fps)
  {
    return Err(format!(
      "target_fps must be one of {VALID_TARGET_FPS:?}, got {fps}"
    ));
  }
  Ok(())
}

fn validate_loaded_package(package: &PackageInfo) -> Result<(), String> {
  let expected_id = PackageId::new(package.source, package.package_type, package.mod_id.clone())?;
  if expected_id != package.id {
    return Err("package identity does not match the loaded manifest".to_string());
  }
  validate_manifest_version(&package.manifest_version)?;
  validate_api_version(&package.api_version)?;
  match package.package_type {
    PackageType::Game => {
      let game = package
        .game
        .as_ref()
        .ok_or("game package has no game configuration")?;
      if package.screensaver.is_some() {
        return Err("game package contains screensaver configuration".to_string());
      }
      validate_target_fps(game.target_fps)?;
      if normalize_language_codes(&game.supported_languages)? != game.supported_languages {
        return Err("game.language contains non-canonical language codes".to_string());
      }
      for (action, config) in &game.actions {
        let normalized = normalize_action_keys(action, config.keys.clone())?;
        if normalized != config.keys {
          return Err(format!(
            "game action '{action}' contains non-canonical keys"
          ));
        }
      }
    }
    PackageType::Screensaver => {
      let screensaver = package
        .screensaver
        .as_ref()
        .ok_or("screensaver package has no screensaver configuration")?;
      validate_target_fps(screensaver.target_fps)?;
      if screensaver.command.trim().is_empty() {
        return Err("screensaver.command is empty".to_string());
      }
      if package.game.is_some() {
        return Err("screensaver package contains game configuration".to_string());
      }
    }
  }
  Ok(())
}

fn resolve_package_entry_path(package: &PackageInfo) -> Result<PathBuf, String> {
  let canonical_package = package.path.canonicalize().map_err(|error| {
    format!(
      "Failed to resolve package directory '{}': {error}",
      package.path.display()
    )
  })?;
  if !canonical_package.is_dir() {
    return Err(format!(
      "Package path '{}' is not a directory",
      canonical_package.display()
    ));
  }

  let scripts_dir = package.path.join("scripts");
  let canonical_scripts = scripts_dir.canonicalize().map_err(|error| {
    format!(
      "Failed to resolve scripts directory '{}': {error}",
      scripts_dir.display()
    )
  })?;
  if !canonical_scripts.is_dir() || !canonical_scripts.starts_with(&canonical_package) {
    return Err(format!(
      "Scripts directory '{}' escapes package directory '{}'",
      canonical_scripts.display(),
      canonical_package.display()
    ));
  }

  let normalized_entry = resolve_entry(&package.path, &package.entry)?;
  let entry_path = scripts_dir.join(normalized_entry);
  let canonical_entry = entry_path.canonicalize().map_err(|error| {
    format!(
      "Failed to resolve package entry '{}': {error}",
      entry_path.display()
    )
  })?;
  if !canonical_entry.starts_with(&canonical_scripts) {
    return Err(format!(
      "Package entry '{}' escapes scripts directory '{}'",
      canonical_entry.display(),
      canonical_scripts.display()
    ));
  }
  if !extension_is(canonical_entry.to_string_lossy().as_ref(), &["lua"]) {
    return Err(format!(
      "Package entry '{}' is not a Lua source file",
      canonical_entry.display()
    ));
  }
  if !canonical_entry.is_file() {
    return Err(format!(
      "Package entry '{}' is not a file",
      canonical_entry.display()
    ));
  }
  Ok(canonical_entry)
}

fn insert(snapshot: &mut PackageSnapshot, info: PackageInfo) {
  match info.package_type {
    PackageType::Game => snapshot.games.push(info),
    PackageType::Screensaver => snapshot.screensavers.push(info),
  }
}

fn has_package_id(snapshot: &PackageSnapshot, id: &PackageId) -> bool {
  snapshot.games.iter().any(|package| &package.id == id)
    || snapshot
      .screensavers
      .iter()
      .any(|package| &package.id == id)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPackageHeader {
  #[serde(default, deserialize_with = "deserialize_package_marker")]
  package: Option<String>,
  mod_id: String,
  manifest_version: Vec<u32>,
  #[serde(rename = "type")]
  package_type: String,
  version: RawPackageText,
  version_code: u32,
  api_version: String,
}

fn deserialize_package_marker<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
  D: serde::Deserializer<'de>,
{
  String::deserialize(deserializer).map(Some)
}

/// Validate the presentation fields in a best-score save without reading language resources.
///
/// The optional `value` object contains named literal or package-text substitutions.
/// Other save fields belong to the game and are left untouched.
///
/// # Errors
///
/// Return an error for a missing template, malformed text reference, or non-object substitutions.
///
/// # Examples
///
/// ```rust
/// use tg_service_package::validate_best_save;
/// let data = serde_json::json!({
///   "best_string": {"type": "i18n", "key": "score", "callback": "f%Best: {value:score}"},
///   "value": {"score": "42"}
/// });
/// assert!(validate_best_save(&data).is_ok());
/// assert!(validate_best_save(&serde_json::json!({"best_string": 42})).is_err());
/// ```
pub fn validate_best_save(data: &serde_json::Value) -> Result<(), String> {
  let object = data
    .as_object()
    .ok_or("best save must be an object table")?;
  let text = object
    .get("best_string")
    .ok_or("best save must contain field 'best_string'")?;
  parse_best_text(text, "best_string")?;
  if let Some(value) = object.get("value") {
    let values = value
      .as_object()
      .ok_or("best save field 'value' must be an object table")?;
    for (key, value) in values {
      if key.trim().is_empty() {
        return Err("best save substitution names must not be empty".into());
      }
      parse_best_text(value, &format!("value.{key}"))?;
    }
  }
  Ok(())
}

fn parse_best_text(value: &serde_json::Value, field: &str) -> Result<RawPackageText, String> {
  let text: RawPackageText = serde_json::from_value(value.clone())
    .map_err(|error| format!("{field} must be a string or package text object: {error}"))?;
  validate_package_text(&text, field)?;
  Ok(text)
}

fn validate_package_text(value: &RawPackageText, field: &str) -> Result<(), String> {
  match value {
    RawPackageText::Literal(_) => Ok(()),
    RawPackageText::Object(value) if value.text_type == "text" => {
      value
        .text
        .as_ref()
        .ok_or_else(|| format!("{field}.text is required when type is 'text'"))?;
      Ok(())
    }
    RawPackageText::Object(value) if value.text_type == "i18n" => {
      value
        .key
        .as_deref()
        .filter(|key| !key.trim().is_empty())
        .ok_or_else(|| format!("{field}.key is required when type is 'i18n'"))?;
      value
        .callback
        .as_ref()
        .ok_or_else(|| format!("{field}.callback is required when type is 'i18n'"))?;
      Ok(())
    }
    RawPackageText::Object(value) => Err(format!(
      "{field}.type must be 'text' or 'i18n', got '{}'",
      value.text_type
    )),
  }
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum RawPackageText {
  Literal(String),
  Object(RawPackageTextObject),
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPackageTextObject {
  #[serde(rename = "type")]
  text_type: String,
  text: Option<String>,
  key: Option<String>,
  callback: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDisplay {
  title: RawPackageText,
  description: RawPackageText,
  author: RawPackageText,
  #[serde(default)]
  icon: Option<RawDisplayAsset>,
  #[serde(default)]
  banner: Option<RawDisplayAsset>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDisplayAsset {
  #[serde(rename = "type")]
  asset_type: String,
  path: String,
  #[serde(default)]
  block: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGameConfig {
  name: RawPackageText,
  detail: RawPackageText,
  command: String,
  entry: String,
  #[serde(default)]
  min_width: u32,
  #[serde(default)]
  min_height: u32,
  mouse: Option<bool>,
  truecolor: Option<bool>,
  target_fps: Option<u32>,
  save_game: Option<bool>,
  language: Vec<String>,
  best_score: Option<RawScoreConfig>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawScoreConfig {
  enable: bool,
  empty_text: Option<RawPackageText>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawActionConfig {
  description: RawPackageText,
  keys: Vec<Vec<String>>,
  #[serde(default)]
  lock: bool,
  #[serde(default)]
  priority: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawScreensaverConfig {
  target_fps: Option<u32>,
  name: RawPackageText,
  entry: String,
  #[serde(default)]
  min_width: u32,
  #[serde(default)]
  min_height: u32,
  truecolor: Option<bool>,
  command: String,
}

#[derive(Default)]
struct RawActions(Vec<(String, RawActionConfig)>);

impl<'de> serde::Deserialize<'de> for RawActions {
  fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
    struct OrderedActions;
    impl<'de> serde::de::Visitor<'de> for OrderedActions {
      type Value = RawActions;
      fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("an ordered action object")
      }
      fn visit_map<A: serde::de::MapAccess<'de>>(
        self,
        mut map: A,
      ) -> Result<Self::Value, A::Error> {
        let mut names = HashSet::new();
        let mut actions = Vec::new();
        while let Some(name) = map.next_key::<String>()? {
          if !names.insert(name.clone()) {
            return Err(serde::de::Error::custom(format!(
              "duplicate action name '{name}'"
            )));
          }
          actions.push((name, map.next_value::<RawActionConfig>()?));
        }
        Ok(RawActions(actions))
      }
    }
    deserializer.deserialize_map(OrderedActions)
  }
}

impl IntoIterator for RawActions {
  type Item = (String, RawActionConfig);
  type IntoIter = std::vec::IntoIter<Self::Item>;
  fn into_iter(self) -> Self::IntoIter {
    self.0.into_iter()
  }
}

fn parse_package_type(s: &str) -> Result<PackageType, String> {
  match s {
    "game" => Ok(PackageType::Game),
    "screensaver" => Ok(PackageType::Screensaver),
    other => Err(format!("Unknown package type: '{}'", other)),
  }
}

#[derive(Clone, Copy)]
enum AssetShape {
  Icon,
  Banner,
}

impl AssetShape {
  fn size(self) -> (usize, usize) {
    match self {
      AssetShape::Icon => (8, 4),
      AssetShape::Banner => (60, 14),
    }
  }
}

fn parse_package_asset(
  package_dir: &Path,
  raw: &Option<RawDisplayAsset>,
  shape: AssetShape,
  watched_files: &mut Vec<PathBuf>,
) -> Result<Option<PackageAsset>, String> {
  let Some(raw) = raw.as_ref() else {
    return Ok(None);
  };
  let path = safe_asset_path(&raw.path)
    .ok_or_else(|| format!("display asset path '{}' is invalid", raw.path))?;
  let watched_path = package_dir.join("assets").join(&path);
  let asset = match raw.asset_type.as_str() {
    "image" if is_supported_image_path(&path) => {
      resolve_package_image_path(package_dir, Path::new(&path))
        .ok_or_else(|| format!("display image asset '{path}' is missing or unsafe"))?;
      watched_files.push(watched_path);
      let mode = match raw.block.as_deref().unwrap_or("half_block") {
        "half_block" => PackageImageMode::HalfBlock,
        "mix_block" => PackageImageMode::MixBlock,
        other => {
          return Err(format!(
            "display image block '{other}' must be 'half_block' or 'mix_block'"
          ));
        }
      };
      PackageAsset::Image { path, mode }
    }
    "text" if is_supported_text_path(&path) => {
      let asset_path = resolve_package_file(package_dir, Path::new("assets"), Path::new(&path))
        .ok_or_else(|| format!("display text asset '{path}' is missing or unsafe"))?;
      watched_files.push(watched_path);
      let content = read_utf8_file_limited(&asset_path, MAX_PACKAGE_TEXT_BYTES)
        .map_err(|error| format!("cannot read display text asset '{path}': {error}"))?;
      PackageAsset::Text {
        path,
        lines: normalize_asset_text(&content, shape),
      }
    }
    "image" => {
      return Err(format!(
        "display image asset '{path}' has an unsupported extension"
      ));
    }
    "text" => {
      return Err(format!(
        "display text asset '{path}' must use the .txt extension"
      ));
    }
    other => {
      return Err(format!(
        "display asset type '{other}' must be 'image' or 'text'"
      ));
    }
  };
  Ok(Some(asset))
}

/// Return the built-in package icon as terminal text lines.
pub(crate) fn default_icon_lines() -> Vec<String> {
  normalize_asset_lines(
    ["████████", "██ ██ ██", "   ██   ", "  ████  "],
    AssetShape::Icon,
  )
}

fn default_icon_asset() -> PackageAsset {
  PackageAsset::Text {
    path: String::new(),
    lines: default_icon_lines(),
  }
}

fn default_banner_asset() -> PackageAsset {
  PackageAsset::Text {
    path: String::new(),
    lines: normalize_asset_lines(
      [
        "`7MMM.     ,MMF' .g8\"\"8q. `7MM\"\"\"Yb.   ",
        "  MMMb    dPMM .dP'    `YM. MM    `Yb. ",
        "  M YM   ,M MM dM'      `MM MM     `Mb ",
        "  M  Mb  M' MM MM        MM MM      MM ",
        "  M  YM.P'  MM MM.      ,MP MM     ,MP ",
        "  M  `YM'   MM `Mb.    ,dP' MM    ,dP' ",
        ".JML. `'  .JMML. `\"bmmd\"' .JMMmmmdP'   ",
      ],
      AssetShape::Banner,
    ),
  }
}

fn normalize_asset_lines<const N: usize>(lines: [&str; N], shape: AssetShape) -> Vec<String> {
  normalize_asset_text(&lines.join("\n"), shape)
}

fn safe_asset_path(path: &str) -> Option<String> {
  let trimmed = path.trim();
  if trimmed.is_empty() || trimmed.contains('\\') {
    return None;
  }

  let mut parts = Vec::new();
  for component in Path::new(trimmed).components() {
    match component {
      Component::Normal(part) => parts.push(part.to_string_lossy().to_string()),
      _ => return None,
    }
  }

  (!parts.is_empty()).then(|| parts.join("/"))
}

fn safe_path_segment(value: &str) -> bool {
  let value = value.trim();
  !value.is_empty()
    && value != "."
    && value != ".."
    && !value
      .chars()
      .any(|character| matches!(character, '/' | '\\' | ':'))
    && matches!(
      Path::new(value).components().collect::<Vec<_>>().as_slice(),
      [Component::Normal(_)]
    )
}

fn safe_relative_path(path: &Path) -> bool {
  !path.as_os_str().is_empty()
    && path
      .components()
      .all(|component| matches!(component, Component::Normal(_)))
}

fn resolve_package_file(
  package_dir: &Path,
  allowed_root: &Path,
  relative: &Path,
) -> Option<PathBuf> {
  if !safe_relative_path(allowed_root) || !safe_relative_path(relative) {
    return None;
  }
  let canonical_package = package_dir.canonicalize().ok()?;
  let root = package_dir.join(allowed_root);
  let canonical_root = root.canonicalize().ok()?;
  if !canonical_root.is_dir() || !canonical_root.starts_with(&canonical_package) {
    return None;
  }
  let canonical_file = root.join(relative).canonicalize().ok()?;
  (canonical_file.is_file() && canonical_file.starts_with(&canonical_root))
    .then_some(canonical_file)
}

fn resolve_package_image_path(package_dir: &Path, relative: &Path) -> Option<PathBuf> {
  if !safe_relative_path(relative) {
    return None;
  }
  let canonical_package = package_dir.canonicalize().ok()?;
  let root = package_dir.join("assets");
  let canonical_root = match root.canonicalize() {
    Ok(root) => {
      if !root.is_dir() || !root.starts_with(&canonical_package) {
        return None;
      }
      Some(root)
    }
    Err(_) => None,
  };
  let candidate = root.join(relative);
  match candidate.canonicalize() {
    Ok(file) => {
      let root = canonical_root?;
      (file.is_file() && file.starts_with(root)).then_some(file)
    }
    Err(_) => {
      let parent_is_safe = candidate
        .parent()
        .and_then(|parent| parent.canonicalize().ok())
        .is_none_or(|parent| {
          canonical_root
            .as_ref()
            .is_some_and(|root| parent.starts_with(root))
        });
      parent_is_safe.then_some(candidate)
    }
  }
}

fn read_utf8_file_limited(path: &Path, limit: usize) -> Result<String, String> {
  let file = File::open(path).map_err(|error| error.to_string())?;
  let metadata = file.metadata().map_err(|error| error.to_string())?;
  if !metadata.is_file() {
    return Err("path is not a regular file".to_string());
  }
  if metadata.len() > limit as u64 {
    return Err(format!(
      "file is {} bytes; limit is {limit} bytes",
      metadata.len()
    ));
  }

  let mut bytes = Vec::with_capacity(metadata.len() as usize);
  file
    .take(limit.saturating_add(1) as u64)
    .read_to_end(&mut bytes)
    .map_err(|error| error.to_string())?;
  if bytes.len() > limit {
    return Err(format!(
      "file exceeds the {limit} byte limit while being read"
    ));
  }
  String::from_utf8(bytes).map_err(|error| error.to_string())
}

fn read_package_json_file<T: DeserializeOwned>(
  path: &Path,
  source_file: &'static str,
  limit: usize,
) -> Result<T, PackageReadError> {
  let content = read_utf8_file_limited(path, limit).map_err(|error| PackageReadError {
    code: "read_failed",
    source_file: PackageSourceFile::from_name(source_file),
    field_path: "$".to_string(),
    line: None,
    column: None,
    reason: format!("cannot read {source_file}: {error}"),
    related: Vec::new(),
  })?;

  let mut deserializer = serde_json::Deserializer::from_str(&content);
  serde_path_to_error::deserialize(&mut deserializer).map_err(|error| {
    let field_path = error.path().to_string();
    let inner = error.into_inner();
    PackageReadError {
      code: match inner.classify() {
        serde_json::error::Category::Syntax | serde_json::error::Category::Eof => "json_syntax",
        _ => "schema",
      },
      source_file: PackageSourceFile::from_name(source_file),
      field_path: if field_path.is_empty() {
        "$".to_string()
      } else {
        field_path
      },
      line: Some(inner.line() as u32),
      column: Some(inner.column() as u32),
      reason: inner.to_string(),
      related: Vec::new(),
    }
  })
}

fn read_package_config_file<T: DeserializeOwned>(
  package_dir: &Path,
  file_name: &'static str,
  limit: usize,
) -> Result<T, PackageReadError> {
  let candidate = package_dir.join(file_name);
  let canonical_package = package_dir.canonicalize().map_err(|error| {
    PackageReadError::at("$", format!("cannot resolve package directory: {error}"))
      .in_file(file_name)
  })?;
  let canonical_file = match candidate.canonicalize() {
    Ok(path) => path,
    Err(_) => return read_package_json_file(&candidate, file_name, limit),
  };
  if !canonical_file.starts_with(&canonical_package) {
    return Err(
      PackageReadError::at("$", format!("{file_name} escapes the package directory"))
        .in_file(file_name),
    );
  }
  if !canonical_file.is_file() {
    return Err(
      PackageReadError::at("$", format!("{file_name} is not a regular file")).in_file(file_name),
    );
  }
  read_package_json_file(&canonical_file, file_name, limit)
}

fn read_optional_package_config_file<T: DeserializeOwned>(
  package_dir: &Path,
  file_name: &'static str,
  limit: usize,
) -> Result<Option<T>, PackageReadError> {
  match std::fs::symlink_metadata(package_dir.join(file_name)) {
    Ok(_) => read_package_config_file(package_dir, file_name, limit).map(Some),
    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
    Err(error) => Err(
      PackageReadError::at("$", format!("cannot inspect {file_name}: {error}")).in_file(file_name),
    ),
  }
}

fn is_supported_image_path(path: &str) -> bool {
  extension_is(path, &["png", "jpg", "jpeg"])
}

fn is_supported_text_path(path: &str) -> bool {
  extension_is(path, &["txt"])
}

fn extension_is(path: &str, allowed: &[&str]) -> bool {
  Path::new(path)
    .extension()
    .and_then(|ext| ext.to_str())
    .map(|ext| allowed.iter().any(|item| ext.eq_ignore_ascii_case(item)))
    .unwrap_or(false)
}

fn normalize_asset_text(content: &str, shape: AssetShape) -> Vec<String> {
  let (width, height) = shape.size();
  let mut lines: Vec<String> = content
    .lines()
    .map(|line| {
      let line = line.trim_end_matches('\r');
      if line.trim_start().starts_with("f%") {
        line.to_string()
      } else {
        fit_line_width(line, width)
      }
    })
    .collect();

  if lines.len() > height {
    let start = (lines.len() - height) / 2;
    lines = lines[start..start + height].to_vec();
  }

  while lines.len() < height {
    if (height - lines.len()) % 2 == 1 {
      lines.insert(0, " ".repeat(width));
    } else {
      lines.push(" ".repeat(width));
    }
  }

  lines
}

fn fit_line_width(line: &str, width: usize) -> String {
  let mut result = String::new();
  let mut used = 0;
  for grapheme in UnicodeSegmentation::graphemes(line.trim_end_matches('\r'), true) {
    let grapheme_width = UnicodeWidthStr::width(grapheme);
    if used + grapheme_width > width {
      break;
    }
    used += grapheme_width;
    result.push_str(grapheme);
  }
  let padding = width.saturating_sub(UnicodeWidthStr::width(result.as_str()));
  let left = padding.div_ceil(2);
  format!(
    "{}{}{}",
    " ".repeat(left),
    result,
    " ".repeat(padding - left)
  )
}

fn resolve_package_text(
  pkg_dir: &Path,
  value: &RawPackageText,
  request: &ScanRequest,
  watched_files: &mut Vec<PathBuf>,
  field: &str,
  source_file: &str,
) -> Result<String, String> {
  validate_package_text(value, field)?;
  match value {
    RawPackageText::Literal(text) => Ok(text.clone()),
    RawPackageText::Object(value) if value.text_type == "text" => Ok(value.text.clone().unwrap()),
    RawPackageText::Object(value) => Ok(resolve_package_i18n(
      pkg_dir,
      source_file,
      value.key.as_deref().unwrap(),
      value.callback.as_deref().unwrap(),
      request,
      watched_files,
    )),
  }
}

fn resolve_package_i18n(
  pkg_dir: &Path,
  path: &str,
  key: &str,
  callback: &str,
  request: &ScanRequest,
  watched_files: &mut Vec<PathBuf>,
) -> String {
  push_package_i18n_watch_path(pkg_dir, &request.language_code, path, watched_files);
  push_package_i18n_watch_path(pkg_dir, "en_us", path, watched_files);
  load_package_i18n_value(pkg_dir, &request.language_code, path, key)
    .or_else(|| load_package_i18n_value(pkg_dir, "en_us", path, key))
    .unwrap_or_else(|| callback.to_string())
}

fn push_package_i18n_watch_path(
  pkg_dir: &Path,
  language_code: &str,
  path: &str,
  watched_files: &mut Vec<PathBuf>,
) {
  if safe_path_segment(language_code) {
    watched_files.push(
      pkg_dir
        .join("assets/language")
        .join(language_code)
        .join("package")
        .join(path),
    );
  }
}

fn load_package_i18n_value(
  pkg_dir: &Path,
  language_code: &str,
  relative_path: &str,
  key: &str,
) -> Option<String> {
  load_package_i18n_values(pkg_dir, language_code, relative_path)?
    .get(key)
    .cloned()
}

fn load_package_i18n_values(
  pkg_dir: &Path,
  language_code: &str,
  relative_path: &str,
) -> Option<HashMap<String, String>> {
  if !safe_path_segment(language_code) {
    return None;
  }
  let relative = Path::new("language")
    .join(language_code)
    .join("package")
    .join(relative_path);
  let path = resolve_package_file(pkg_dir, Path::new("assets"), &relative)?;
  let content = read_utf8_file_limited(&path, MAX_PACKAGE_I18N_BYTES).ok()?;
  serde_json::from_str(&content).ok()
}

fn normalize_language_codes(values: &[String]) -> Result<Vec<String>, String> {
  let mut seen = HashSet::new();
  let mut normalized = Vec::with_capacity(values.len());
  for (index, value) in values.iter().enumerate() {
    let code = value.trim().to_ascii_lowercase();
    if code.is_empty()
      || code.len() > 64
      || !code
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
      return Err(format!(
        "game.language[{index}] contains an invalid language code"
      ));
    }
    if seen.insert(code.clone()) {
      normalized.push(code);
    }
  }
  Ok(normalized)
}

// Scan-time normalization checks portable entry semantics; launch-time resolution checks the
// actual file.

fn resolve_entry(pkg_dir: &Path, entry: &str) -> Result<String, String> {
  let _ = pkg_dir;
  let trimmed = entry.trim();
  if trimmed.is_empty() {
    return Err("Entry is empty".to_string());
  }
  if trimmed.contains('\\') || trimmed.contains(':') {
    return Err(format!(
      "Entry '{}' must use a portable relative scripts path",
      entry
    ));
  }
  let mut parts = Vec::new();
  for component in Path::new(trimmed).components() {
    match component {
      Component::Normal(part) => parts.push(part.to_string_lossy().to_string()),
      _ => return Err(format!("Entry '{}' must be a relative scripts path", entry)),
    }
  }
  if parts.is_empty() {
    return Err("Entry is empty".to_string());
  }
  if let Some(last) = parts.last_mut()
    && !last.ends_with(".lua")
  {
    last.push_str(".lua");
  }
  Ok(parts.join("/"))
}

impl<E: From<PackageAsyncEvent> + Send + 'static> tg_service_async::AsyncJob<E> for PackageTask {
  fn run(
    self: Box<Self>,
    id: tg_service_async::TaskId,
    events: &crossbeam_channel::Sender<E>,
    cancellation: &tg_service_async::TaskCancellation,
  ) -> Result<(), String> {
    let _ = cancellation;
    run_package_task(id, *self, events)
  }
}

#[cfg(test)]
mod tests {
  use std::io;

  use super::*;
  use tg_service_async::{AsyncRuntime, TaskStatusEvent};

  #[derive(Debug)]
  enum TestEvent {
    Package(Box<PackageAsyncEvent>),
    Status,
  }

  impl From<PackageAsyncEvent> for TestEvent {
    fn from(event: PackageAsyncEvent) -> Self {
      Self::Package(Box::new(event))
    }
  }

  impl From<TaskStatusEvent> for TestEvent {
    fn from(_: TaskStatusEvent) -> Self {
      Self::Status
    }
  }

  const MISSING: &str = "[Missing i18n Key: {value:missing_key}]";

  fn temp_root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("tg_package_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    root
  }

  #[cfg(unix)]
  fn create_dir_link(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
  }

  #[cfg(windows)]
  fn create_dir_link(target: &Path, link: &Path) -> io::Result<()> {
    std::os::windows::fs::symlink_dir(target, link)
  }

  #[cfg(unix)]
  fn create_file_link(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
  }

  #[cfg(windows)]
  fn create_file_link(target: &Path, link: &Path) -> io::Result<()> {
    std::os::windows::fs::symlink_file(target, link)
  }

  fn poll_async_package_events(
    runtime: &AsyncRuntime<TestEvent>,
    service: &mut PackageService,
    log: &mut LogService,
  ) -> Vec<PackageEvent> {
    runtime
      .poll_events()
      .into_iter()
      .filter_map(|event| match event {
        TestEvent::Package(event) => service.handle_async_event(*event, log),
        _ => None,
      })
      .collect()
  }

  fn wait_for_watcher_scan(
    runtime: &AsyncRuntime<TestEvent>,
    service: &mut PackageService,
    log: &mut LogService,
    change: &str,
  ) -> PackageEvent {
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut rescan_requested = false;
    while Instant::now() < deadline {
      for event in runtime.poll_events() {
        let TestEvent::Package(event) = event else {
          continue;
        };
        let Some(event) = service.handle_async_event(*event, log) else {
          continue;
        };
        if matches!(event, PackageEvent::WatchChanged { .. }) {
          assert!(service.request_rescan(runtime));
          rescan_requested = true;
        }
        if rescan_requested && matches!(event, PackageEvent::ScanFinished { .. }) {
          // Wait for the watcher to accept the snapshot file set before mutating the fixture
          // again.

          std::thread::sleep(Duration::from_millis(150));
          return event;
        }
      }
      std::thread::sleep(Duration::from_millis(20));
    }
    panic!("package watcher did not finish a scan after {change}");
  }

  #[test]
  fn package_id_is_stable_validated_and_separates_source_and_type() {
    let official_game =
      PackageId::new(PackageSource::Official, PackageType::Game, "sample_game_1").unwrap();
    let mod_game = PackageId::new(PackageSource::Mod, PackageType::Game, "sample_game_1").unwrap();
    let official_screensaver = PackageId::new(
      PackageSource::Official,
      PackageType::Screensaver,
      "sample_game_1",
    )
    .unwrap();

    assert_eq!(official_game.storage_key(), "official/game/sample_game_1");
    assert_ne!(official_game, mod_game);
    assert_ne!(official_game, official_screensaver);
    assert!(PackageId::new(PackageSource::Mod, PackageType::Game, "").is_err());
    assert!(PackageId::new(PackageSource::Mod, PackageType::Game, "bad/id").is_err());
    assert!(PackageId::new(PackageSource::Mod, PackageType::Game, "old.id").is_err());
    assert!(PackageId::new(PackageSource::Mod, PackageType::Game, "old-id").is_err());
    assert!(PackageId::new(PackageSource::Mod, PackageType::Game, "中").is_err());
    assert!(PackageId::new(PackageSource::Mod, PackageType::Game, "a".repeat(129)).is_err());
    assert!(
      serde_json::from_str::<PackageId>(
        r#"{"source":"mod","package_type":"game","mod_id":"../escape"}"#,
      )
      .is_err()
    );
  }

  #[test]
  fn package_scanner_rejects_legacy_package_ids() {
    let root = temp_root("legacy_package_ids");
    let request = ScanRequest {
      sequence: 0,
      root: root.clone(),
      language_code: "en_us".to_string(),
      missing_template: MISSING.to_string(),
    };

    for id in ["old.id", "old-id"] {
      write_game(&root, "data/mod/game", id, "Legacy ID");
      let dir = root.join("data/mod/game").join(id);
      let error =
        read_package(&dir, id, &PackageType::Game, &PackageSource::Mod, &request).unwrap_err();
      assert!(
        error
          .into_diagnostics(format!("data/mod/game/{id}/package.json"))
          .iter()
          .any(|diagnostic| diagnostic.field_path == "mod_id"),
        "scanner did not report invalid mod_id {id:?}"
      );
    }

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn package_read_error_reports_the_config_file_and_field() {
    let diagnostics = PackageReadError::at("target_fps", "unsupported target FPS")
      .in_file("game.json")
      .into_diagnostics("data/mod/game/demo/package.json".to_string());

    assert_eq!(diagnostics.len(), 1);
    assert_eq!(
      diagnostics[0].relative_package_path,
      "data/mod/game/demo/game.json"
    );
    assert_eq!(diagnostics[0].field_path, "target_fps");
    assert_eq!(diagnostics[0].reason, "unsupported target FPS");
  }

  #[test]
  fn manifest_requires_split_config_files_and_reports_the_file() {
    let root = temp_root("manifest_file_diagnostics");
    write_game(&root, "data/mod/game", "split_game", "Split Game");
    let dir = root.join("data/mod/game/split_game");
    let request = ScanRequest {
      sequence: 0,
      root: root.clone(),
      language_code: "en_us".to_string(),
      missing_template: MISSING.to_string(),
    };

    std::fs::remove_file(dir.join("display.json")).unwrap();
    let diagnostics = read_package(
      &dir,
      "split_game",
      &PackageType::Game,
      &PackageSource::Mod,
      &request,
    )
    .unwrap_err()
    .into_diagnostics("data/mod/game/split_game/package.json".to_string());
    assert_eq!(
      diagnostics[0].relative_package_path,
      "data/mod/game/split_game/display.json"
    );

    write_game(&root, "data/mod/game", "split_game", "Split Game");
    std::fs::write(dir.join("display.json"), "[]").unwrap();
    let diagnostics = read_package(
      &dir,
      "split_game",
      &PackageType::Game,
      &PackageSource::Mod,
      &request,
    )
    .unwrap_err()
    .into_diagnostics("data/mod/game/split_game/package.json".to_string());
    assert_eq!(
      diagnostics[0].relative_package_path,
      "data/mod/game/split_game/display.json"
    );
    assert_eq!(diagnostics[0].code, "schema");

    write_game(&root, "data/mod/game", "split_game", "Split Game");
    std::fs::remove_file(dir.join("game.json")).unwrap();
    let diagnostics = read_package(
      &dir,
      "split_game",
      &PackageType::Game,
      &PackageSource::Mod,
      &request,
    )
    .unwrap_err()
    .into_diagnostics("data/mod/game/split_game/package.json".to_string());
    assert_eq!(
      diagnostics[0].relative_package_path,
      "data/mod/game/split_game/game.json"
    );

    write_game(&root, "data/mod/game", "split_game", "Split Game");
    std::fs::write(dir.join("game.json"), "{").unwrap();
    let diagnostics = read_package(
      &dir,
      "split_game",
      &PackageType::Game,
      &PackageSource::Mod,
      &request,
    )
    .unwrap_err()
    .into_diagnostics("data/mod/game/split_game/package.json".to_string());
    assert_eq!(
      diagnostics[0].relative_package_path,
      "data/mod/game/split_game/game.json"
    );
    assert_eq!(diagnostics[0].code, "json_syntax");

    write_screensaver(
      &root,
      "data/mod/screensaver",
      "split_screen",
      "Split Screen",
    );
    let screen_dir = root.join("data/mod/screensaver/split_screen");
    std::fs::remove_file(screen_dir.join("screensaver.json")).unwrap();
    let diagnostics = read_package(
      &screen_dir,
      "split_screen",
      &PackageType::Screensaver,
      &PackageSource::Mod,
      &request,
    )
    .unwrap_err()
    .into_diagnostics("data/mod/screensaver/split_screen/package.json".to_string());
    assert_eq!(
      diagnostics[0].relative_package_path,
      "data/mod/screensaver/split_screen/screensaver.json"
    );

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn manifest_version_membership_and_package_marker_are_validated() {
    let root = temp_root("manifest_header");
    write_game(&root, "data/mod/game", "schema_game", "Schema Game");
    let dir = root.join("data/mod/game/schema_game");
    let request = ScanRequest {
      sequence: 0,
      root: root.clone(),
      language_code: "en_us".to_string(),
      missing_template: MISSING.to_string(),
    };

    let mut header: serde_json::Value =
      serde_json::from_slice(&std::fs::read(dir.join("package.json")).unwrap()).unwrap();
    header["manifest_version"] = serde_json::json!([2, 3]);
    std::fs::write(
      dir.join("package.json"),
      serde_json::to_vec(&header).unwrap(),
    )
    .unwrap();
    let diagnostics = read_package(
      &dir,
      "schema_game",
      &PackageType::Game,
      &PackageSource::Mod,
      &request,
    )
    .unwrap_err()
    .into_diagnostics("data/mod/game/schema_game/package.json".to_string());
    assert_eq!(diagnostics[0].field_path, "manifest_version");

    header["manifest_version"] = serde_json::json!([1, 3]);
    header["api_version"] = serde_json::json!(">=1.0 (1.* || 3.1) <2.0");
    header["package"] = serde_json::json!("tui game");
    std::fs::write(
      dir.join("package.json"),
      serde_json::to_vec(&header).unwrap(),
    )
    .unwrap();
    let package = read_package(
      &dir,
      "schema_game",
      &PackageType::Game,
      &PackageSource::Mod,
      &request,
    )
    .unwrap();
    assert_eq!(package.manifest_version, [1, 3]);
    assert!(validate_loaded_package(&package).is_ok());
    let mut incompatible = package.clone();
    incompatible.api_version = "1.0 || 3.0 >=3.0".into();
    assert!(
      validate_loaded_package(&incompatible)
        .unwrap_err()
        .contains("host API 1.0")
    );
    incompatible.api_version = "1.0 || bad".into();
    assert!(
      validate_loaded_package(&incompatible)
        .unwrap_err()
        .contains("invalid api_version")
    );
    assert_eq!(package.game.unwrap().command, "schema_game");

    header["package"] = serde_json::json!("other");
    std::fs::write(
      dir.join("package.json"),
      serde_json::to_vec(&header).unwrap(),
    )
    .unwrap();
    let error = read_package(
      &dir,
      "schema_game",
      &PackageType::Game,
      &PackageSource::Mod,
      &request,
    )
    .unwrap_err();
    assert_eq!(error.field_path, "package");

    header["package"] = serde_json::Value::Null;
    std::fs::write(
      dir.join("package.json"),
      serde_json::to_vec(&header).unwrap(),
    )
    .unwrap();
    let error = read_package(
      &dir,
      "schema_game",
      &PackageType::Game,
      &PackageSource::Mod,
      &request,
    )
    .unwrap_err();
    assert_eq!(error.field_path, "package");

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn manifest_requires_version_lists_and_string_api_requirements() {
    let valid = serde_json::json!({
      "mod_id": "version_test",
      "type": "screensaver",
      "version": "1.0.0",
      "version_code": 1,
      "manifest_version": [1, 3],
      "api_version": "1.*",
    });
    assert!(serde_json::from_value::<RawPackageHeader>(valid.clone()).is_ok());
    for (field, invalid) in [
      ("manifest_version", serde_json::json!(1)),
      ("manifest_version", serde_json::json!(["1"])),
      ("manifest_version", serde_json::json!([1.0])),
      ("manifest_version", serde_json::json!([-1])),
      ("api_version", serde_json::json!(1.0)),
      ("api_version", serde_json::json!({"min": 1, "max": 1})),
    ] {
      let mut header = valid.clone();
      header[field] = invalid;
      assert!(serde_json::from_value::<RawPackageHeader>(header).is_err());
    }
    for (field, obsolete) in [
      ("manifest_version", "schema_version"),
      ("api_version", "api"),
    ] {
      let mut header = valid.clone();
      header.as_object_mut().unwrap().remove(field);
      assert!(serde_json::from_value::<RawPackageHeader>(header.clone()).is_err());
      header[obsolete] = valid[field].clone();
      assert!(serde_json::from_value::<RawPackageHeader>(header).is_err());
    }
  }

  #[test]
  fn b8_flicker_review_fixture_matches_the_package_schema() {
    let repository_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
      .join("../../..")
      .canonicalize()
      .unwrap();
    let package_dir = repository_root.join("tests/packages/game/b8_flicker_lab");
    let request = ScanRequest {
      sequence: 0,
      root: repository_root,
      language_code: "en_us".to_string(),
      missing_template: MISSING.to_string(),
    };

    let package = read_package(
      &package_dir,
      "b8_flicker_lab",
      &PackageType::Game,
      &PackageSource::Official,
      &request,
    )
    .unwrap_or_else(|error| panic!("B8.5 review package failed to load: {error:?}"));
    let game = package
      .game
      .unwrap_or_else(|| panic!("B8.5 review package has no game configuration"));

    assert_eq!(package.mod_id, "b8_flicker_lab");
    assert_eq!(game.target_fps, Some(120));
    assert_eq!(game.actions.len(), 7);
    assert!(package_dir.join("scripts/main.lua").is_file());
  }

  #[test]
  fn missing_actions_file_defaults_to_empty_and_is_tracked() {
    let root = temp_root("optional_actions");
    write_game(&root, "data/mod/game", "no_actions", "No Actions");
    let dir = root.join("data/mod/game/no_actions");
    let actions_path = dir.join("actions.json");
    std::fs::remove_file(&actions_path).unwrap();
    let request = ScanRequest {
      sequence: 0,
      root: root.clone(),
      language_code: "en_us".to_string(),
      missing_template: MISSING.to_string(),
    };

    let package = read_package(
      &dir,
      "no_actions",
      &PackageType::Game,
      &PackageSource::Mod,
      &request,
    )
    .unwrap();
    assert!(package.game.as_ref().unwrap().actions.is_empty());
    assert!(package.watched_files.contains(&actions_path));

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn package_type_rejects_other_type_config_files() {
    let root = temp_root("wrong_type_configs");
    write_game(&root, "data/mod/game", "game_with_screen", "Game");
    let game_dir = root.join("data/mod/game/game_with_screen");
    std::fs::write(game_dir.join("screensaver.json"), "{}").unwrap();
    let request = ScanRequest {
      sequence: 0,
      root: root.clone(),
      language_code: "en_us".to_string(),
      missing_template: MISSING.to_string(),
    };
    let error = read_package(
      &game_dir,
      "game_with_screen",
      &PackageType::Game,
      &PackageSource::Mod,
      &request,
    )
    .unwrap_err();
    assert_eq!(error.source_file.name(), "screensaver.json");

    write_screensaver(
      &root,
      "data/mod/screensaver",
      "screen_with_actions",
      "Screen",
    );
    let screen_dir = root.join("data/mod/screensaver/screen_with_actions");
    std::fs::write(screen_dir.join("actions.json"), "{}").unwrap();
    let error = read_package(
      &screen_dir,
      "screen_with_actions",
      &PackageType::Screensaver,
      &PackageSource::Mod,
      &request,
    )
    .unwrap_err();
    assert_eq!(error.source_file.name(), "actions.json");

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn scan_allows_the_same_mod_id_across_sources_and_package_types() {
    let root = temp_root("package_id_scope");
    write_game(&root, "scripts/game", "shared_id", "Official Game");
    write_game(&root, "data/mod/game", "shared_id", "Mod Game");
    write_screensaver(
      &root,
      "data/mod/screensaver",
      "shared_id",
      "Mod Screensaver",
    );

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "en_us");

    assert_eq!(service.games().len(), 2);
    assert_eq!(service.screensavers().len(), 1);
    assert!(
      service
        .find_by_id(
          &PackageId::new(PackageSource::Official, PackageType::Game, "shared_id").unwrap()
        )
        .is_some()
    );
    assert!(
      service
        .find_by_id(
          &PackageId::new(PackageSource::Mod, PackageType::Screensaver, "shared_id").unwrap()
        )
        .is_some()
    );
    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn action_validation_allows_unbound_actions_and_rejects_corrupt_bindings() {
    assert_eq!(
      normalize_action_keys("idle", Vec::new()).unwrap(),
      Vec::<Vec<String>>::new()
    );
    assert!(normalize_action_keys("move", vec![Vec::new()]).is_err());
    assert!(normalize_action_keys("move", vec![vec!["arrow_right".into()]]).is_err());
    assert!(normalize_action_keys("move", vec![vec!["ctrl".into(), "left_ctrl".into()]]).is_err());
    assert!(
      normalize_action_keys(
        "move",
        vec![
          vec!["ctrl".into(), "x".into()],
          vec!["x".into(), "left_ctrl".into()]
        ]
      )
      .is_err()
    );
    assert!(
      normalize_action_keys(
        "move",
        vec![vec!["a".into()], vec!["d".into()], vec!["right".into()]],
      )
      .is_err()
    );
    assert!(
      normalize_action_keys(
        "move",
        vec![vec!["ctrl".into(), "shift".into(), "right".into()]],
      )
      .is_err()
    );
  }

  #[test]
  fn action_priority_preserves_declaration_order_and_reports_invalid_fields() {
    let root = temp_root("action_priority");
    write_game(&root, "data/mod/game", "priority_game", "Priority");
    let dir = root.join("data/mod/game/priority_game");
    let request = ScanRequest {
      sequence: 0,
      root: root.clone(),
      language_code: "en_us".into(),
      missing_template: MISSING.into(),
    };
    let read = || {
      read_package(
        &dir,
        "priority_game",
        &PackageType::Game,
        &PackageSource::Mod,
        &request,
      )
    };
    std::fs::write(
      dir.join("actions.json"),
      r#"{
      "z_first":{"description":"first","keys":[["esc"]]},
      "a_second":{"description":"second","keys":[["esc"]],"priority":0},
      "huge":{"description":"huge","keys":[],"priority":18446744073709551615}
    }"#,
    )
    .unwrap();
    let game = read().unwrap().game.unwrap();
    assert_eq!(game.action_order, ["z_first", "a_second", "huge"]);
    assert_eq!(game.actions["z_first"].priority, 0);
    assert_eq!(game.actions["huge"].priority, u64::MAX);
    for value in [
      "-1",
      "1.5",
      "1.0",
      r#""10""#,
      "true",
      "null",
      "18446744073709551616",
    ] {
      std::fs::write(
        dir.join("actions.json"),
        format!(r#"{{"a":{{"description":"a","keys":[],"priority":{value}}}}}"#),
      )
      .unwrap();
      let error = read().unwrap_err();
      assert!(error.field_path.contains("priority"), "{value}: {error:?}");
      assert_eq!(error.source_file, PackageSourceFile::Actions);
    }
    std::fs::write(
      dir.join("actions.json"),
      r#"{"a":{"description":"a","keys":[]},"a":{"description":"a","keys":[]}}"#,
    )
    .unwrap();
    assert!(read().unwrap_err().reason.contains("duplicate action name"));
    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn identical_key_patterns_can_target_multiple_actions() {
    let actions = HashMap::from([
      (
        "move_left".to_string(),
        vec![vec!["left_ctrl".to_string(), "a".to_string()]],
      ),
      (
        "move_right".to_string(),
        vec![vec!["a".to_string(), "left_ctrl".to_string()]],
      ),
    ]);

    assert!(
      PackageService::new()
        .validate_game_action_map(&actions)
        .is_ok()
    );
    assert!(
      PackageService::new()
        .validate_game_action_map(&HashMap::from([
          ("move_left".to_string(), vec![vec!["a".to_string()]]),
          ("move_right".to_string(), vec![vec!["d".to_string()]]),
        ]))
        .is_ok()
    );
  }

  #[test]
  fn manifest_semantic_validation_reports_independent_fields_together() {
    let root = temp_root("semantic_diagnostics");
    let dir = root.join("data/mod/game/invalid");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
      dir.join("package.json"),
      r#"{
        "mod_id":"invalid/id",
        "manifest_version":[99],
        "type":"game",
        "version":"1.0.0",
        "version_code":0,
        "api_version":">=2.0 <1.0"
      }"#,
    )
    .unwrap();
    let request = ScanRequest {
      sequence: 0,
      root: root.clone(),
      language_code: "en_us".to_string(),
      missing_template: MISSING.to_string(),
    };

    let diagnostics = read_package(
      &dir,
      "invalid",
      &PackageType::Game,
      &PackageSource::Mod,
      &request,
    )
    .unwrap_err()
    .into_diagnostics("data/mod/game/invalid/package.json".to_string());
    let fields = diagnostics
      .iter()
      .map(|diagnostic| diagnostic.field_path.as_str())
      .collect::<Vec<_>>();
    assert!(fields.contains(&"manifest_version"));
    assert!(fields.contains(&"mod_id"));
    assert!(fields.contains(&"version_code"));
    assert!(fields.contains(&"api_version"));
    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn checked_in_lua_test_packages_have_valid_complete_manifests() {
    // Repository package fixtures are reached from the workspace root, not the deployment root.

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tests/packages");
    let request = ScanRequest {
      sequence: 0,
      root: root.clone(),
      language_code: "en_us".to_string(),
      missing_template: MISSING.to_string(),
    };
    let required_fixtures = [
      (
        PackageType::Game,
        &[
          "block_merge",
          "permissions_lab",
          "trail_runner",
          "b8_flicker_lab",
        ][..],
      ),
      (
        PackageType::Screensaver,
        &["layer_waves", "pulse_grid", "star_drift"][..],
      ),
    ];
    let mut package_ids = HashSet::new();

    for (relative, expected_type) in [
      ("game", PackageType::Game),
      ("screensaver", PackageType::Screensaver),
    ] {
      let category = root.join(relative);
      let mut fixture_ids = HashSet::new();
      for entry in std::fs::read_dir(&category).unwrap() {
        let entry = entry.unwrap();
        if !entry.file_type().unwrap().is_dir() {
          continue;
        }
        let dir_name = entry.file_name().to_string_lossy().into_owned();
        assert!(
          fixture_ids.insert(dir_name.clone()),
          "duplicate {relative} fixture identity {dir_name}"
        );
        let package = read_package(
          &entry.path(),
          &dir_name,
          &expected_type,
          &PackageSource::Mod,
          &request,
        )
        .unwrap_or_else(|error| panic!("{relative}/{dir_name}: {}", error.reason));
        assert!(
          package_ids.insert(package.id.clone()),
          "duplicate package identity in checked-in fixtures: {:?}",
          package.id
        );
        assert!(
          package.path.join("scripts").join(&package.entry).is_file(),
          "{relative}/{dir_name} entry {} does not exist",
          package.entry
        );
        match expected_type {
          PackageType::Game => {
            let game = package.game.expect("game configuration");
            assert!(!game.actions.is_empty());
            let action_map = game
              .actions
              .iter()
              .map(|(action, config)| tg_core_input::ActionMapEntry {
                action: action.clone(),
                description: config.description.clone(),
                keys: config.keys.clone(),
                priority: 0,
              })
              .collect::<Vec<_>>();
            tg_core_input::translate_action_map(&action_map)
              .unwrap_or_else(|error| panic!("{relative}/{dir_name}: {error:?}"));
          }
          PackageType::Screensaver => {
            assert!(package.screensaver.is_some());
          }
        }
      }
      let required = required_fixtures
        .iter()
        .find(|(package_type, _)| package_type == &expected_type)
        .map(|(_, fixtures)| *fixtures)
        .expect("required fixture list for package type");
      for fixture_id in required {
        assert!(
          fixture_ids.contains(*fixture_id),
          "required {relative} fixture {fixture_id} is missing"
        );
      }
    }
  }

  #[test]
  fn package_dimensions_allow_zero_and_scans_allow_additional_valid_games() {
    let root = temp_root("package_dimensions");
    write_game(&root, "data/mod/game", "default_size", "Default Size");
    write_game(&root, "data/mod/game", "zero_size", "Zero Size");
    let request = ScanRequest {
      sequence: 0,
      root: root.clone(),
      language_code: "en_us".to_string(),
      missing_template: MISSING.to_string(),
    };

    let default_package = read_package(
      &root.join("data/mod/game/default_size"),
      "default_size",
      &PackageType::Game,
      &PackageSource::Mod,
      &request,
    )
    .unwrap();
    assert_eq!(default_package.runtime.min_width, 0);
    assert_eq!(default_package.runtime.min_height, 0);

    let zero_size_dir = root.join("data/mod/game/zero_size");
    let game_path = zero_size_dir.join("game.json");
    let mut game: serde_json::Value =
      serde_json::from_slice(&std::fs::read(&game_path).unwrap()).unwrap();
    game["min_width"] = serde_json::json!(0);
    game["min_height"] = serde_json::json!(0);
    std::fs::write(&game_path, serde_json::to_vec(&game).unwrap()).unwrap();
    let zero_package = read_package(
      &zero_size_dir,
      "zero_size",
      &PackageType::Game,
      &PackageSource::Mod,
      &request,
    )
    .unwrap();
    assert_eq!(zero_package.runtime.min_width, 0);
    assert_eq!(zero_package.runtime.min_height, 0);

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "en_us");
    assert_eq!(service.game_list().len(), 2);

    write_game(&root, "data/mod/game", "added_game", "Added Game");
    scan(&mut service, &root, &mut log, "en_us");
    let scanned_ids = service
      .game_list()
      .into_iter()
      .map(|package| package.mod_id)
      .collect::<HashSet<_>>();
    assert_eq!(scanned_ids.len(), 3);
    assert!(scanned_ids.contains("added_game"));

    game["min_width"] = serde_json::json!(-1);
    std::fs::write(&game_path, serde_json::to_vec(&game).unwrap()).unwrap();
    assert!(
      read_package(
        &zero_size_dir,
        "zero_size",
        &PackageType::Game,
        &PackageSource::Mod,
        &request,
      )
      .is_err()
    );

    game["min_width"] = serde_json::json!("wide");
    std::fs::write(&game_path, serde_json::to_vec(&game).unwrap()).unwrap();
    assert!(
      read_package(
        &zero_size_dir,
        "zero_size",
        &PackageType::Game,
        &PackageSource::Mod,
        &request,
      )
      .is_err()
    );

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn moved_official_packages_are_explicit_missing_entry_negative_fixtures() {
    let fixture_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
      .join("../../../tests/packages/invalid/official_packages");
    let request = ScanRequest {
      sequence: 0,
      root: fixture_root.clone(),
      language_code: "en_us".to_string(),
      missing_template: MISSING.to_string(),
    };
    let mut count = 0;
    for entry in std::fs::read_dir(&fixture_root).unwrap() {
      let entry = entry.unwrap();
      if !entry.file_type().unwrap().is_dir() {
        continue;
      }
      count += 1;
      assert!(!entry.path().join("scripts").exists());
      let error = read_package(
        &entry.path(),
        &entry.file_name().to_string_lossy(),
        &PackageType::Game,
        &PackageSource::Official,
        &request,
      )
      .unwrap_err();
      assert!(error.reason.contains("scripts directory"), "{error:?}");
    }
    assert_eq!(count, 3);
  }

  fn write_game(root: &Path, relative: &str, id: &str, title: &str) {
    let dir = root.join(relative).join(id);
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(dir.join("scripts/main.lua"), "-- test").unwrap();
    std::fs::write(
      dir.join("package.json"),
      format!(
        r#"{{
          "mod_id":"{id}",
          "manifest_version":[1],
          "type":"game",
          "version":"1.0.0",
          "version_code":1,
          "api_version":"1.0"
        }}"#
      ),
    )
    .unwrap();
    std::fs::write(
      dir.join("display.json"),
      format!(r#"{{"title":"{title}","description":"Description","author":"Tester"}}"#),
    )
    .unwrap();
    std::fs::write(
      dir.join("game.json"),
      format!(r#"{{"name":"{title}","detail":"Detail","command":"{id}","entry":"main","target_fps":60,"language":["en_us"]}}"#),
    )
    .unwrap();
    std::fs::write(dir.join("actions.json"), "{}").unwrap();
  }

  fn write_game_manifest_only(root: &Path, relative: &str, id: &str, title: &str) {
    let dir = root.join(relative).join(id);
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(dir.join("scripts/main.lua"), "-- test").unwrap();
    std::fs::write(
      dir.join("package.json"),
      format!(
        r#"{{
          "mod_id":"{id}",
          "manifest_version":[1],
          "type":"game",
          "version":"1.0.0",
          "version_code":1,
          "api_version":"1.0"
        }}"#
      ),
    )
    .unwrap();
    std::fs::write(
      dir.join("display.json"),
      format!(r#"{{"title":"{title}","description":"Description","author":"Tester"}}"#),
    )
    .unwrap();
    std::fs::write(
      dir.join("game.json"),
      format!(r#"{{"name":"{title}","detail":"Detail","command":"{id}","entry":"main","target_fps":60,"language":["en_us"]}}"#),
    )
    .unwrap();
    std::fs::write(dir.join("actions.json"), "{}").unwrap();
  }

  fn write_screensaver(root: &Path, relative: &str, id: &str, title: &str) {
    let dir = root.join(relative).join(id);
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(dir.join("scripts/main.lua"), "-- test").unwrap();
    std::fs::write(
      dir.join("package.json"),
      format!(
        r#"{{
          "mod_id":"{id}",
          "manifest_version":[1],
          "type":"screensaver",
          "version":"1.0.0",
          "version_code":1,
          "api_version":"1.0"
        }}"#
      ),
    )
    .unwrap();
    std::fs::write(
      dir.join("display.json"),
      format!(r#"{{"title":"{title}","description":"Description","author":"Tester"}}"#),
    )
    .unwrap();
    std::fs::write(
      dir.join("screensaver.json"),
      format!(r#"{{"name":"{title}","entry":"main","command":"screen"}}"#),
    )
    .unwrap();
  }

  fn scan(service: &mut PackageService, root: &Path, log: &mut LogService, language: &str) {
    service.scan_all(root, log, language, MISSING);
  }

  #[test]
  fn package_scan_log_lists_loaded_and_failed_manifests_with_diagnostics() {
    let root = temp_root("scan_log");
    write_game(&root, "data/mod/game", "valid_game", "Valid Game");
    let invalid_dir = root.join("data/mod/game/invalid_game");
    std::fs::create_dir_all(&invalid_dir).unwrap();
    std::fs::write(
      invalid_dir.join("package.json"),
      "{\n  \"mod_id\": \"invalid_game\",\n  \"manifest_version\": ]\n}",
    )
    .unwrap();

    let log_dir = root.join("data/log");
    let main_log = log_dir.join("tui_log.log");
    let package_log = log_dir.join("package.log");
    let mut log = LogService::new();
    log.set_output_path(main_log.clone()).unwrap();
    log
      .set_package_scan_output_path(package_log.clone())
      .unwrap();
    log.activate_embedded_english().unwrap();
    let mut service = PackageService::new();

    scan(&mut service, &root, &mut log, "en_us");

    let package_text = std::fs::read_to_string(package_log).unwrap();
    assert!(package_text.contains("mod/game/valid_game"));
    assert!(package_text.contains("data/mod/game/valid_game/package.json"));
    assert!(package_text.contains("data/mod/game/invalid_game/package.json"));
    assert!(package_text.contains("[json_syntax]"));
    assert!(package_text.contains("3:"));

    let main_text = std::fs::read_to_string(main_log).unwrap();
    assert!(main_text.contains("1 loaded, 1 failed"));
    assert!(!main_text.contains("invalid_game/package.json"));
    let _ = std::fs::remove_dir_all(root);
  }

  fn write_package_language(
    root: &Path,
    relative: &str,
    id: &str,
    language: &str,
    file: &str,
    json: &str,
  ) {
    let language_root = root
      .join(relative)
      .join(id)
      .join("assets/language")
      .join(language);
    let path = if file.is_empty() {
      language_root.with_extension("json")
    } else {
      language_root.join("package").join(file)
    };
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, json).unwrap();
  }

  #[test]
  fn mod_lists_exclude_official_packages() {
    let root = temp_root("mod_filter");
    write_game(&root, "scripts/game", "official_game", "Official Game");
    write_game(&root, "data/mod/game", "mod_game", "Mod Game");
    write_screensaver(
      &root,
      "data/mod/screensaver",
      "mod_screensaver",
      "Mod Screensaver",
    );

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "en_us");

    let games = service.mod_games();
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].mod_id, "mod_game");
    assert_eq!(service.mod_screensavers()[0].mod_id, "mod_screensaver");

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn rejected_scan_keeps_revision_and_retries_latest_language() {
    let root = temp_root("retry");
    write_game(&root, "data/mod/game", "test", "Test");
    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "en_us");
    let runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
    let mut leases = Vec::new();
    while let Ok(lease) = runtime.admission().reserve(1) {
      leases.push(lease);
    }
    let before = service.scan_sequence;
    assert!(service.request_rescan_for_language(&runtime, "zh_cn", MISSING));
    assert_eq!(service.scan_sequence, before);
    assert!(service.pending_scan);
    drop(leases);
    let start = Instant::now();
    while !service.settled() {
      service.poll_rescan(&runtime);
      poll_async_package_events(&runtime, &mut service, &mut log);
      assert!(start.elapsed() < Duration::from_secs(5));
      std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(service.last_scan.as_ref().unwrap().language_code, "zh_cn");
    assert_eq!(service.scan_sequence, before + 1);
    let revision = service.snapshot_revision();
    std::fs::rename(root.join("data/mod/game"), root.join("old")).unwrap();
    std::fs::write(root.join("data/mod/game"), "invalid root").unwrap();
    assert!(service.request_rescan(&runtime));
    while !service.scan_failed() {
      poll_async_package_events(&runtime, &mut service, &mut log);
      assert!(start.elapsed() < Duration::from_secs(5));
      std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(service.snapshot_revision(), revision);
    assert_eq!(service.total_count(), 1);
    std::fs::remove_dir_all(root).unwrap();
  }
  #[test]
  fn burst_retains_a_single_trailing_scan() {
    let root = temp_root("burst");
    write_game(&root, "data/mod/game", "initial", "Initial");
    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "en_us");
    let runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
    let start = Instant::now();
    let initial = service.scan_sequence;
    let accepted = (0..100)
      .filter(|_| service.request_rescan(&runtime))
      .count();
    println!(
      "notifications=100 accepted={accepted} rejected={} submitted={} elapsed={:?}",
      100 - accepted,
      service.scan_sequence - initial,
      start.elapsed()
    );
    assert_eq!(service.scan_sequence - initial, 1);
    write_game(&root, "data/mod/game", "tail", "Tail");
    while !service.settled() {
      poll_async_package_events(&runtime, &mut service, &mut log);
      service.poll_rescan(&runtime);
      assert!(start.elapsed() < Duration::from_secs(10));
      std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(service.scan_sequence - initial, 2);
    assert_eq!(service.total_count(), 2);
    println!(
      "merged=98 submitted=2 published=2 trailing=1 settled={:?}",
      start.elapsed()
    );
    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn request_rescan_replaces_snapshot() {
    let root = temp_root("rescan");
    write_game(&root, "data/mod/game", "first", "First");

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "en_us");
    assert_eq!(service.mod_games()[0].mod_id, "first");
    let first_revision = service.snapshot_revision();
    assert!(first_revision > 0);

    std::fs::remove_dir_all(root.join("data/mod/game/first")).unwrap();
    write_game(&root, "data/mod/game", "second", "Second");
    let runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
    assert!(service.request_rescan(&runtime));

    for _ in 0..100 {
      let _ = poll_async_package_events(&runtime, &mut service, &mut log);
      if service
        .mod_games()
        .first()
        .map(|entry| entry.mod_id.as_str())
        == Some("second")
      {
        assert!(service.snapshot_revision() > first_revision);
        let _ = std::fs::remove_dir_all(root);
        return;
      }
      std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("rescan did not replace package snapshot");
  }

  #[test]
  fn request_rescan_emits_started_progress_and_finished_events() {
    let root = temp_root("rescan_progress");
    write_game(&root, "data/mod/game", "first", "First");
    write_screensaver(&root, "data/mod/screensaver", "screen", "Screen");

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "en_us");
    let runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
    assert!(service.request_rescan(&runtime));

    let mut events = Vec::new();
    for _ in 0..100 {
      events.extend(poll_async_package_events(&runtime, &mut service, &mut log));
      if events
        .iter()
        .any(|event| matches!(event, PackageEvent::ScanFinished { .. }))
      {
        break;
      }
      std::thread::sleep(std::time::Duration::from_millis(10));
    }

    assert!(matches!(
      events.first(),
      Some(PackageEvent::ScanStarted { total: 2 })
    ));
    assert!(events.iter().any(|event| matches!(
      event,
      PackageEvent::ScanProgress { scanned, total: 2 } if *scanned <= 2
    )));
    assert!(
      events
        .iter()
        .any(|event| matches!(event, PackageEvent::ScanFinished { total: 2, .. }))
    );

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn package_watcher_reloads_created_actions_resources_and_repaired_packages() {
    let root = temp_root("watch_recovery");
    write_game(&root, "data/mod/game", "watch_recovery", "Initial");
    let package_dir = root.join("data/mod/game/watch_recovery");
    let actions_path = package_dir.join("actions.json");
    std::fs::remove_file(&actions_path).unwrap();
    std::fs::create_dir_all(package_dir.join("assets/ui")).unwrap();
    write_package_language(
      &root,
      "data/mod/game",
      "watch_recovery",
      "en_us",
      "display.json",
      r#"{"watch.title":"Before"}"#,
    );
    let display_json = r#"{"title":{"type":"i18n","key":"watch.title","callback":"Callback"},"description":"Description","author":"Tester","icon":{"type":"text","path":"ui/icon.txt"}}"#;
    let display_path = package_dir.join("display.json");
    std::fs::write(&display_path, display_json).unwrap();
    let icon_path = package_dir.join("assets/ui/icon.txt");
    std::fs::write(&icon_path, "before").unwrap();

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "en_us");
    assert_eq!(service.games()[0].display.title, "Before");
    assert!(matches!(
      &service.games()[0].display.icon,
      PackageAsset::Text { lines, .. } if lines.iter().any(|line| line.contains("before"))
    ));

    let mut runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
    assert!(service.start_watcher(&mut runtime));
    std::thread::sleep(Duration::from_millis(150));

    std::fs::write(&icon_path, "updated").unwrap();
    assert!(matches!(
      wait_for_watcher_scan(&runtime, &mut service, &mut log, "resource update"),
      PackageEvent::ScanFinished { errors: 0, .. }
    ));
    assert!(matches!(
      &service.games()[0].display.icon,
      PackageAsset::Text { lines, .. } if lines.iter().any(|line| line.contains("updated"))
    ));

    std::fs::write(
      &actions_path,
      r#"{"move_left":{"description":"Move left","keys":[["a"]]}}"#,
    )
    .unwrap();
    assert!(matches!(
      wait_for_watcher_scan(&runtime, &mut service, &mut log, "actions creation"),
      PackageEvent::ScanFinished { errors: 0, .. }
    ));
    assert!(
      service.games()[0]
        .game
        .as_ref()
        .unwrap()
        .actions
        .contains_key("move_left")
    );

    std::fs::write(&display_path, "{").unwrap();
    assert!(matches!(
      wait_for_watcher_scan(&runtime, &mut service, &mut log, "invalid config write"),
      PackageEvent::ScanFinished { errors: 1, .. }
    ));
    assert!(service.games().is_empty());

    std::fs::write(&display_path, display_json).unwrap();
    assert!(matches!(
      wait_for_watcher_scan(&runtime, &mut service, &mut log, "config repair"),
      PackageEvent::ScanFinished { errors: 0, .. }
    ));
    assert_eq!(service.games()[0].display.title, "Before");

    write_package_language(
      &root,
      "data/mod/game",
      "watch_recovery",
      "en_us",
      "display.json",
      r#"{"watch.title":"After"}"#,
    );
    assert!(matches!(
      wait_for_watcher_scan(&runtime, &mut service, &mut log, "language resource update"),
      PackageEvent::ScanFinished { errors: 0, .. }
    ));
    assert_eq!(service.games()[0].display.title, "After");

    drop(runtime);
    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn package_watcher_recovers_missing_and_rebuilt_language_directories() {
    let root = temp_root("watch_language_directories");
    write_game(&root, "data/mod/game", "language_watch", "Initial");
    let dir = root.join("data/mod/game/language_watch");
    std::fs::write(
      dir.join("display.json"),
      r#"{"title":{"type":"i18n","key":"title","callback":"Callback"},"description":"Description","author":"Tester"}"#,
    )
    .unwrap();
    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "zh_cn");
    assert_eq!(service.games()[0].display.title, "Callback");
    let mut runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
    assert!(service.start_watcher(&mut runtime));
    std::thread::sleep(Duration::from_millis(150));

    let english_path = dir.join("assets/language/en_us/package/display.json");
    std::fs::create_dir_all(english_path.parent().unwrap()).unwrap();
    std::fs::write(&english_path, r#"{"title":"English"}"#).unwrap();
    wait_for_watcher_scan(
      &runtime,
      &mut service,
      &mut log,
      "missing ancestor creation",
    );
    assert_eq!(service.games()[0].display.title, "English");

    let language_dir = dir.join("assets/language/zh_cn");
    std::fs::create_dir(&language_dir).unwrap();
    wait_for_watcher_scan(
      &runtime,
      &mut service,
      &mut log,
      "language directory creation",
    );
    let translations = language_dir.join("package");
    std::fs::create_dir(&translations).unwrap();
    wait_for_watcher_scan(
      &runtime,
      &mut service,
      &mut log,
      "translation directory creation",
    );
    let title_path = translations.join("display.json");
    std::fs::write(&title_path, r#"{"title":"Current"}"#).unwrap();
    wait_for_watcher_scan(
      &runtime,
      &mut service,
      &mut log,
      "translation file creation",
    );
    assert_eq!(service.games()[0].display.title, "Current");

    std::fs::remove_file(&title_path).unwrap();
    wait_for_watcher_scan(&runtime, &mut service, &mut log, "translation file removal");
    assert_eq!(service.games()[0].display.title, "English");
    std::fs::remove_dir(&translations).unwrap();
    wait_for_watcher_scan(
      &runtime,
      &mut service,
      &mut log,
      "translation directory removal",
    );
    std::fs::create_dir(&translations).unwrap();
    std::fs::write(&title_path, r#"{"title":"Rebuilt"}"#).unwrap();
    wait_for_watcher_scan(
      &runtime,
      &mut service,
      &mut log,
      "translation directory rebuild",
    );
    assert_eq!(service.games()[0].display.title, "Rebuilt");

    let replacement = translations.join("replacement.tmp");
    std::fs::write(&replacement, r#"{"title":"Replaced"}"#).unwrap();
    std::fs::rename(&replacement, &title_path).unwrap();
    wait_for_watcher_scan(
      &runtime,
      &mut service,
      &mut log,
      "translation file replacement",
    );
    assert_eq!(service.games()[0].display.title, "Replaced");

    let old_dir = language_dir.join("old_package");
    std::fs::rename(&translations, &old_dir).unwrap();
    std::fs::create_dir(&translations).unwrap();
    std::fs::write(&title_path, r#"{"title":"New directory"}"#).unwrap();
    wait_for_watcher_scan(&runtime, &mut service, &mut log, "directory replacement");
    assert_eq!(service.games()[0].display.title, "New directory");
    std::fs::write(&title_path, r#"{"title":"Still watched"}"#).unwrap();
    wait_for_watcher_scan(&runtime, &mut service, &mut log, "rebuilt directory update");
    assert_eq!(service.games()[0].display.title, "Still watched");

    drop(runtime);
    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn older_scan_events_and_completion_are_ignored_after_newer_failed_scan() {
    let root = temp_root("scan_sequence");
    let mut service = PackageService::new();
    service.configure_scan(&root, "en_us", MISSING);
    let runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
    let mut log = LogService::new();

    assert!(service.request_rescan(&runtime));
    let older_sequence = service.scan_sequence;
    assert!(service.request_rescan_for_language(&runtime, "zh_cn", MISSING));
    assert_eq!(service.scan_sequence, older_sequence);
    assert!(
      service
        .handle_async_event(
          PackageAsyncEvent::SnapshotReady {
            sequence: older_sequence,
            snapshot: PackageSnapshot::default(),
            finished: scan_finished_event(&ScanReport {
              snapshot: PackageSnapshot::default(),
              events: vec![],
              errors: 0,
              duplicates: 0,
              watched_files: vec![]
            }),
            watched_files: vec![]
          },
          &mut log
        )
        .is_none()
    );
    service.poll_rescan(&runtime);
    let latest_sequence = service.scan_sequence;
    assert!(latest_sequence > older_sequence);
    assert_eq!(service.last_scan.as_ref().unwrap().language_code, "zh_cn");

    let diagnostic = PackageDiagnostic {
      code: "invalid_config".to_string(),
      relative_package_path: "data/mod/game/broken/package.json".to_string(),
      field_path: "id".to_string(),
      line: Some(2),
      column: Some(3),
      reason: "invalid package id".to_string(),
    };
    assert!(matches!(
      service.handle_async_event(
        PackageAsyncEvent::ScanEvent {
          sequence: latest_sequence,
          event: PackageEvent::Diagnostic {
            package_id: None,
            diagnostic: diagnostic.clone(),
          },
        },
        &mut log,
      ),
      Some(PackageEvent::Diagnostic { diagnostic: accepted, .. }) if accepted == diagnostic
    ));

    let revision_before_latest_completion = service.snapshot_revision();
    assert!(matches!(
      service.handle_async_event(
        PackageAsyncEvent::SnapshotReady {
          sequence: latest_sequence,
          snapshot: PackageSnapshot::default(),
          finished: PackageEvent::ScanFinished {
            total: 0,
            games: 0,
            screensavers: 0,
            errors: 1,
            duplicates: 0,
          },
          watched_files: Vec::new(),
        },
        &mut log,
      ),
      Some(PackageEvent::ScanFinished { errors: 1, .. })
    ));
    let revision_after_latest_completion = service.snapshot_revision();
    assert!(revision_after_latest_completion > revision_before_latest_completion);

    assert!(
      service
        .handle_async_event(
          PackageAsyncEvent::ScanEvent {
            sequence: older_sequence,
            event: PackageEvent::ScanProgress {
              scanned: 1,
              total: 1,
            },
          },
          &mut log,
        )
        .is_none()
    );
    assert!(
      service
        .handle_async_event(
          PackageAsyncEvent::ScanEvent {
            sequence: older_sequence,
            event: PackageEvent::Diagnostic {
              package_id: None,
              diagnostic,
            },
          },
          &mut log,
        )
        .is_none()
    );
    assert!(
      service
        .handle_async_event(
          PackageAsyncEvent::SnapshotReady {
            sequence: older_sequence,
            snapshot: PackageSnapshot::default(),
            finished: PackageEvent::ScanFinished {
              total: 0,
              games: 0,
              screensavers: 0,
              errors: 0,
              duplicates: 0,
            },
            watched_files: Vec::new(),
          },
          &mut log,
        )
        .is_none()
    );
    assert_eq!(
      service.snapshot_revision(),
      revision_after_latest_completion
    );

    drop(runtime);
    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn package_json_only_mod_package_is_scanned() {
    let root = temp_root("manifest_only");
    write_game_manifest_only(&root, "data/mod/game", "manifest_only", "Manifest Only");

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "en_us");

    let games = service.mod_games();
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].mod_id, "manifest_only");
    assert_eq!(service.games()[0].entry, "main.lua");

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn exact_lookup_and_entry_resolution_use_package_identity() {
    let root = temp_root("lua_entry");
    write_game(&root, "scripts/game", "official_id", "Official");
    write_game(&root, "data/mod/game", "mod_id", "Mod");

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "en_us");

    let official = service
      .find_game(&PackageSource::Official, "official_id")
      .unwrap();
    let modified = service.find_game(&PackageSource::Mod, "mod_id").unwrap();
    assert!(
      service
        .find_game(&PackageSource::Mod, "official_id")
        .is_none()
    );
    assert_ne!(official.path, modified.path);
    assert!(
      service
        .resolve_entry_path(&official)
        .unwrap()
        .ends_with("scripts/main.lua")
    );
    assert!(
      service
        .resolve_entry_path(&modified)
        .unwrap()
        .ends_with("scripts/main.lua")
    );

    std::fs::remove_file(modified.path.join("scripts/main.lua")).unwrap();
    assert!(service.resolve_entry_path(&modified).is_err());
    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn package_list_entry_carries_game_action_keys() {
    let root = temp_root("entry_action_keys");
    write_game(&root, "data/mod/game", "action_keys", "Move Game");
    let dir = root.join("data/mod/game/action_keys");
    std::fs::write(
      dir.join("display.json"),
      r#"{"title":"f%{key:move_up} Move","description":"Description","author":"Tester"}"#,
    )
    .unwrap();
    std::fs::write(
      dir.join("actions.json"),
      r#"{"move_up":{"description":"Move up","keys":[["w"],["up"]],"lock":true},"move_down":{"description":"Move down","keys":[["s"],["down"]]}}"#,
    )
    .unwrap();

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "en_us");

    assert!(service.games()[0].game.as_ref().unwrap().actions["move_up"].lock);
    let entry = service.mod_games().remove(0);
    assert_eq!(
      entry.key_actions.get("move_up"),
      Some(&vec![vec!["w".to_string()], vec!["up".to_string()]])
    );
    service.set_user_game_key_actions(BTreeMap::from([(
      PackageId::new(PackageSource::Mod, PackageType::Game, "action_keys")
        .unwrap()
        .storage_key(),
      BTreeMap::from([
        ("move_up".into(), vec![vec!["k".into()]]),
        ("move_down".into(), vec![vec!["j".into()]]),
        ("unknown_action".into(), vec![vec!["x".into()]]),
      ]),
    )]));
    let entry = service.mod_games().remove(0);
    assert_eq!(
      entry.key_actions["move_up"],
      vec![vec!["w".to_string()], vec!["up".to_string()]]
    );
    assert_eq!(entry.key_actions["move_down"], vec![vec!["j".to_string()]]);
    assert!(!entry.key_actions.contains_key("unknown_action"));
    assert_eq!(
      entry.key_default_actions["move_up"],
      vec![vec!["w".to_string()], vec!["up".to_string()]]
    );
    assert_eq!(
      entry.key_default_actions["move_down"],
      vec![vec!["s".to_string()], vec!["down".to_string()]]
    );

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn game_action_may_define_no_keys() {
    let root = temp_root("empty_action_keys");
    write_game(&root, "data/mod/game", "empty_action_keys", "Empty Action");
    let dir = root.join("data/mod/game/empty_action_keys");
    std::fs::write(
      dir.join("actions.json"),
      r#"{"optional":{"description":"Optional","keys":[]}}"#,
    )
    .unwrap();

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "en_us");

    assert!(
      service.games()[0].game.as_ref().unwrap().actions["optional"]
        .keys
        .is_empty()
    );
    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn package_i18n_fields_are_resolved_during_scan() {
    let root = temp_root("i18n_fields");
    write_game_manifest_only(&root, "data/mod/game", "i18n_game", "Title");
    let dir = root.join("data/mod/game/i18n_game");
    std::fs::write(
      dir.join("package.json"),
      r#"{
        "mod_id":"i18n_game",
        "manifest_version":[1],
        "type":"game",
        "version":{"type":"i18n","key":"shared","callback":"1.0.0"},
        "version_code":1,
        "api_version":"1.0"
      }"#,
    )
    .unwrap();
    std::fs::write(
      dir.join("display.json"),
      r#"{
        "title":{"type":"i18n","key":"shared","callback":"Title"},
        "description":{"type":"i18n","key":"description","callback":"Description"},
        "author":{"type":"i18n","key":"author","callback":"Author"}
      }"#,
    )
    .unwrap();
    std::fs::write(
      dir.join("game.json"),
      r#"{
        "name":{"type":"i18n","key":"shared","callback":"Game"},
        "detail":{"type":"i18n","key":"detail","callback":"Detail"},
        "command":"i18n_game","entry":"ui/init","min_width":1,"min_height":1,
        "target_fps":60,"language":["zh_cn"],
        "best_score":{"enable":true,"empty_text":{"type":"i18n","key":"best_score.empty","callback":"Empty"}}
      }"#,
    )
    .unwrap();
    std::fs::write(
      dir.join("actions.json"),
      r#"{"move_up":{"description":{"type":"i18n","key":"shared","callback":"Move"},"keys":[["w"]]}}"#,
    )
    .unwrap();
    std::fs::create_dir_all(root.join("data/mod/game/i18n_game/scripts/ui")).unwrap();
    std::fs::write(
      root.join("data/mod/game/i18n_game/scripts/ui/init.lua"),
      "-- test",
    )
    .unwrap();
    // Reuse one key across files to verify that each manifest has its own namespace.
    for (file, json) in [
      ("package.json", r#"{"shared":"版本一"}"#),
      (
        "display.json",
        r#"{"shared":"中文标题","description":"多级简介","author":"作者"}"#,
      ),
      (
        "game.json",
        r#"{"shared":"游戏名","detail":"游戏详情","best_score.empty":"无记录"}"#,
      ),
      ("actions.json", r#"{"shared":"上移"}"#),
    ] {
      write_package_language(&root, "data/mod/game", "i18n_game", "zh_cn", file, json);
    }

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "zh_cn");

    let game = service.games().remove(0);
    let game_config = game.game.as_ref().unwrap();
    assert_eq!(game.entry, "ui/init.lua");
    assert_eq!(game.version, "版本一");
    assert_eq!(game.display.title, "中文标题");
    assert_eq!(game.display.description, "多级简介");
    assert_eq!(game.display.author, "作者");
    assert_eq!(game_config.name, "游戏名");
    assert_eq!(game_config.detail, "游戏详情");
    assert_eq!(game_config.score.as_ref().unwrap().empty_text, "无记录");
    assert_eq!(game_config.actions["move_up"].description, "上移");
    assert!(!game_config.actions["move_up"].lock);
    assert_eq!(package_list_entry(game).game_name, "游戏名");

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn package_text_rejects_a_custom_i18n_path() {
    let root = temp_root("i18n_dot_path");
    write_game(&root, "data/mod/game", "i18n_dot_game", "Dot Path Game");
    std::fs::write(
      root.join("data/mod/game/i18n_dot_game/display.json"),
      r#"{"title":{"type":"i18n","path":"nested.json","key":"title","callback":"Title"},"description":"Description","author":"Tester"}"#,
    )
    .unwrap();

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "zh_cn");

    assert!(service.games().is_empty());

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn package_i18n_falls_back_to_en_us_then_missing_template() {
    let root = temp_root("i18n_fallback");
    write_game_manifest_only(&root, "data/mod/game", "fallback_game", "Fallback Title");
    write_package_language(
      &root,
      "data/mod/game",
      "fallback_game",
      "en_us",
      "display.json",
      r#"{"title":"English Title"}"#,
    );
    std::fs::write(
      root.join("data/mod/game/fallback_game/display.json"),
      r#"{"title":{"type":"i18n","key":"title","callback":"Fallback Title"},"description":"Description","author":{"type":"i18n","key":"author","callback":"Fallback Author"}}"#,
    )
    .unwrap();

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "zh_cn");

    let game = service.games().remove(0);
    assert_eq!(game.display.title, "English Title");
    assert_eq!(game.display.author, "Fallback Author");

    let dir = root.join("data/mod/game/fallback_game");
    std::fs::create_dir_all(dir.join("assets/language/zh_cn/package")).unwrap();
    std::fs::write(
      dir.join("assets/language/zh_cn/package.json"),
      r#"{"title":"Legacy title"}"#,
    )
    .unwrap();
    std::fs::write(
      dir.join("assets/language/zh_cn/package/game.json"),
      r#"{"title":"Wrong manifest title"}"#,
    )
    .unwrap();
    let title_path = dir.join("assets/language/zh_cn/package/display.json");
    for invalid in ["{", r#"{"title":12}"#, r#"{"other":"Missing title"}"#] {
      std::fs::write(&title_path, invalid).unwrap();
      scan(&mut service, &root, &mut log, "zh_cn");
      assert_eq!(service.games()[0].display.title, "English Title");
    }
    std::fs::write(&title_path, r#"{"title":"Current title"}"#).unwrap();
    scan(&mut service, &root, &mut log, "zh_cn");
    assert_eq!(service.games()[0].display.title, "Current title");
    std::fs::remove_file(title_path).unwrap();
    std::fs::remove_file(dir.join("assets/language/en_us/package/display.json")).unwrap();
    scan(&mut service, &root, &mut log, "zh_cn");
    assert_eq!(service.games()[0].display.title, "Fallback Title");

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn screensaver_i18n_name_is_resolved() {
    let root = temp_root("screensaver_i18n");
    write_screensaver(&root, "data/mod/screensaver", "screen_i18n", "Screen Title");
    let screen_json = root.join("data/mod/screensaver/screen_i18n/screensaver.json");
    let content = std::fs::read_to_string(&screen_json).unwrap().replace(
      r#""name":"Screen Title""#,
      r#""name":{"type":"i18n","key":"name","callback":"Screen Title"}"#,
    );
    std::fs::write(screen_json, content).unwrap();
    write_package_language(
      &root,
      "data/mod/screensaver",
      "screen_i18n",
      "zh_cn",
      "screensaver.json",
      r#"{"name":"屏保名"}"#,
    );

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "zh_cn");

    assert_eq!(
      service.screensavers()[0].screensaver.as_ref().unwrap().name,
      "屏保名"
    );

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn removed_screensaver_mouse_flag_is_rejected() {
    let root = temp_root("screensaver_mouse");
    write_screensaver(
      &root,
      "data/mod/screensaver",
      "mouse_screen",
      "Mouse Screen",
    );
    let screen_json = root.join("data/mod/screensaver/mouse_screen/screensaver.json");
    let content = std::fs::read_to_string(&screen_json).unwrap().replace(
      r#""entry":"main","command":"screen""#,
      r#""entry":"main","mouse":true,"command":"screen""#,
    );
    std::fs::write(screen_json, content).unwrap();

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "en_us");

    assert!(service.mod_screensavers().is_empty());

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn game_truecolor_flag_reaches_list_entry() {
    let root = temp_root("game_truecolor");
    write_game(&root, "data/mod/game", "flag_game", "Flag Game");
    let game_json = root.join("data/mod/game/flag_game/game.json");
    let content = std::fs::read_to_string(&game_json)
      .unwrap()
      .replace(r#""target_fps":60"#, r#""target_fps":60,"truecolor":true"#);
    std::fs::write(game_json, content).unwrap();

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "en_us");

    let entry = service.mod_games().remove(0);
    assert!(entry.truecolor_required);

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn screensaver_target_fps_uses_the_game_package_validation() {
    let root = temp_root("screensaver_fps");
    let request = ScanRequest {
      sequence: 0,
      root: root.clone(),
      language_code: "en_us".to_owned(),
      missing_template: MISSING.to_owned(),
    };
    write_screensaver(&root, "data/mod/screensaver", "fps_screen", "Screen");
    let directory = root.join("data/mod/screensaver/fps_screen");
    let path = directory.join("screensaver.json");
    let read = || {
      read_package(
        &directory,
        "fps_screen",
        &PackageType::Screensaver,
        &PackageSource::Mod,
        &request,
      )
    };
    assert_eq!(read().unwrap().screensaver.unwrap().target_fps, None);
    let base: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    for rate in [30, 60, 120] {
      let mut config = base.clone();
      config["target_fps"] = rate.into();
      std::fs::write(&path, serde_json::to_vec(&config).unwrap()).unwrap();
      let package = read().unwrap();
      assert_eq!(package.screensaver.as_ref().unwrap().target_fps, Some(rate));
      validate_loaded_package(&package).unwrap();
    }
    let mut config = base;
    config["target_fps"] = 24.into();
    std::fs::write(path, serde_json::to_vec(&config).unwrap()).unwrap();
    let error = read().unwrap_err();
    let diagnostics = error.into_diagnostics("data/mod/screensaver/fps_screen/package.json".into());
    assert!(diagnostics.iter().any(|diagnostic| {
      diagnostic.field_path == "target_fps"
        && diagnostic
          .relative_package_path
          .ends_with("/screensaver.json")
    }));
    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn game_target_fps_stays_optional_and_invalid_values_name_game_config() {
    let root = temp_root("game_target_fps");
    let request = ScanRequest {
      sequence: 0,
      root: root.clone(),
      language_code: "en_us".to_string(),
      missing_template: MISSING.to_string(),
    };

    write_game(&root, "data/mod/game", "fps_default", "Default FPS");
    let default_dir = root.join("data/mod/game/fps_default");
    let default_game_json = default_dir.join("game.json");
    let content = std::fs::read_to_string(&default_game_json)
      .unwrap()
      .replace(r#""target_fps":60,"#, "");
    std::fs::write(default_game_json, content).unwrap();
    let package = read_package(
      &default_dir,
      "fps_default",
      &PackageType::Game,
      &PackageSource::Mod,
      &request,
    )
    .unwrap();
    assert_eq!(package.game.unwrap().target_fps, None);

    write_game(&root, "data/mod/game", "fps_explicit", "Explicit FPS");
    let explicit = read_package(
      &root.join("data/mod/game/fps_explicit"),
      "fps_explicit",
      &PackageType::Game,
      &PackageSource::Mod,
      &request,
    )
    .unwrap();
    assert_eq!(explicit.game.unwrap().target_fps, Some(60));

    write_game(&root, "data/mod/game", "fps_invalid", "Invalid FPS");
    let invalid_dir = root.join("data/mod/game/fps_invalid");
    let invalid_game_json = invalid_dir.join("game.json");
    let content = std::fs::read_to_string(&invalid_game_json)
      .unwrap()
      .replace(r#""target_fps":60"#, r#""target_fps":45"#);
    std::fs::write(invalid_game_json, content).unwrap();
    let error = read_package(
      &invalid_dir,
      "fps_invalid",
      &PackageType::Game,
      &PackageSource::Mod,
      &request,
    )
    .unwrap_err();
    let diagnostics = error.into_diagnostics("data/mod/game/fps_invalid/package.json".to_string());
    assert!(diagnostics.iter().any(|diagnostic| {
      diagnostic.field_path == "target_fps"
        && diagnostic.relative_package_path == "data/mod/game/fps_invalid/game.json"
    }));

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn removed_high_privilege_game_field_is_rejected() {
    let root = temp_root("removed_high_privilege_field");
    write_game(
      &root,
      "data/mod/game",
      "removed_field_game",
      "Removed Field Game",
    );
    let game_json = root.join("data/mod/game/removed_field_game/game.json");
    let content = std::fs::read_to_string(&game_json).unwrap().replace(
      r#""target_fps":60"#,
      r#""target_fps":60,"high_privilege":true"#,
    );
    std::fs::write(game_json, content).unwrap();

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "en_us");

    assert!(service.mod_games().is_empty());
    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn removed_game_write_field_is_rejected() {
    let root = temp_root("removed_write_field");
    write_game(
      &root,
      "data/mod/game",
      "removed_field_game",
      "Removed Field Game",
    );
    let game_json = root.join("data/mod/game/removed_field_game/game.json");
    let content = std::fs::read_to_string(&game_json)
      .unwrap()
      .replace(r#""target_fps":60"#, r#""target_fps":60,"write":true"#);
    std::fs::write(game_json, content).unwrap();

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "en_us");

    assert!(service.mod_games().is_empty());

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn screensaver_truecolor_command_and_i18n_name_are_scanned() {
    let root = temp_root("screensaver_flags");
    write_screensaver(&root, "data/mod/screensaver", "flag_screen", "Flag Screen");
    let screen_json = root.join("data/mod/screensaver/flag_screen/screensaver.json");
    let content = std::fs::read_to_string(&screen_json)
      .unwrap()
      .replace(
        r#""name":"Flag Screen""#,
        r#""name":{"type":"i18n","key":"screen.name","callback":"Flag Screen"},"truecolor":true"#,
      )
      .replace(r#""command":"screen""#, r#""command":"flag-screen""#);
    std::fs::write(screen_json, content).unwrap();
    write_package_language(
      &root,
      "data/mod/screensaver",
      "flag_screen",
      "zh_cn",
      "screensaver.json",
      r#"{"screen.name":"旗标屏保"}"#,
    );

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "zh_cn");

    let screen = service.screensavers().remove(0);
    let config = screen.screensaver.as_ref().unwrap();
    assert_eq!(config.name, "旗标屏保");
    assert!(config.truecolor);
    assert_eq!(config.command, "flag-screen");

    let entry = service.mod_screensavers().remove(0);
    assert!(!entry.mouse_required);
    assert!(entry.truecolor_required);

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn display_assets_parse_new_image_and_text_structure() {
    let root = temp_root("display_assets");
    write_game_manifest_only(&root, "data/mod/game", "asset_game", "Asset Game");
    let dir = root.join("data/mod/game/asset_game");
    std::fs::create_dir_all(dir.join("assets/ui")).unwrap();
    std::fs::copy(
      PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../README-i18n/image/logo.png"),
      dir.join("assets/ui/icon.png"),
    )
    .unwrap();
    std::fs::write(dir.join("assets/ui/icon.txt"), "abc\n一二三四五\nx").unwrap();
    std::fs::write(
      dir.join("assets/ui/banner.txt"),
      [
        "line00", "line01", "line02", "line03", "line04", "line05", "line06", "line07", "line08",
        "line09", "line10",
      ]
      .join("\n"),
    )
    .unwrap();

    std::fs::write(
      dir.join("display.json"),
      r#"{"title":"Asset Game","description":"Description","author":"Tester","icon":{"type":"image","path":"ui/icon.png","block":"mix_block"},"banner":{"type":"text","path":"ui/banner.txt","block":"unknown-but-ignored"}}"#,
    )
    .unwrap();

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "en_us");

    let game = service.games().remove(0);
    assert_eq!(
      game.display.icon,
      PackageAsset::Image {
        path: "ui/icon.png".to_string(),
        mode: PackageImageMode::MixBlock,
      }
    );
    let PackageAsset::Text { path, lines } = game.display.banner else {
      panic!("banner should be parsed as text asset");
    };
    assert_eq!(path, "ui/banner.txt");
    assert_eq!(lines.len(), 14);
    assert_eq!(lines[0].trim_end(), "");
    assert_eq!(lines[1].trim_end(), "");
    assert_eq!(lines[2].trim(), "line00");
    assert_eq!(lines[12].trim(), "line10");
    assert!(
      lines
        .iter()
        .all(|line| UnicodeWidthStr::width(line.as_str()) == 60)
    );

    let entry = service.mod_games().remove(0);
    let icon_path = entry.icon_path.unwrap();
    assert!(Path::new(&icon_path).ends_with(Path::new("assets").join("ui").join("icon.png")));

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn display_image_without_block_uses_half_block_mode() {
    let root = temp_root("display_image_default_mode");
    write_game(&root, "data/mod/game", "default_mode", "Default Mode");
    let dir = root.join("data/mod/game/default_mode");
    std::fs::create_dir_all(dir.join("assets/ui")).unwrap();
    std::fs::copy(
      PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../README-i18n/image/logo.png"),
      dir.join("assets/ui/icon.png"),
    )
    .unwrap();
    std::fs::write(
      dir.join("display.json"),
      r#"{"title":"Default Mode","description":"Description","author":"Tester","icon":{"type":"image","path":"ui/icon.png"}}"#,
    )
    .unwrap();

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "en_us");

    assert_eq!(
      service.games()[0].display.icon,
      PackageAsset::Image {
        path: "ui/icon.png".to_string(),
        mode: PackageImageMode::HalfBlock,
      }
    );
    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn text_asset_normalizes_icon_to_four_lines_and_eight_columns() {
    let lines = normalize_asset_text("abcdefghi\n中中中中中\nx", AssetShape::Icon);
    assert_eq!(lines.len(), 4);
    assert!(
      lines
        .iter()
        .all(|line| UnicodeWidthStr::width(line.as_str()) == 8)
    );
    assert_eq!(lines[0], "        ");
    assert_eq!(lines[1], "abcdefghi".chars().take(8).collect::<String>());
    assert_eq!(lines[2], "中中中中");
    assert_eq!(lines[3], "    x   ");
  }

  #[test]
  fn rich_text_asset_lines_are_preserved_for_ui_clipping() {
    let rich_line = "f%<fg:red>RICH</fg> + plain text that is longer than the icon width";
    let lines = normalize_asset_text(&format!("{rich_line}\nx"), AssetShape::Icon);

    assert_eq!(lines.len(), 4);
    assert_eq!(lines[1], rich_line);
    assert_eq!(lines[2], "    x   ");
  }

  #[test]
  fn package_watcher_tracks_all_config_files_across_file_mutations() {
    use notify::event::{CreateKind, DataChange, ModifyKind, RemoveKind};

    let root = PathBuf::from("root/data/mod/game");
    let roots = vec![root.clone()];
    let package_dir = root.join("alpha");
    let config_files = [
      "package.json",
      "display.json",
      "game.json",
      "screensaver.json",
      "actions.json",
    ];

    for name in config_files {
      assert_eq!(
        watched_package_dir(&roots, &package_dir.join(name)),
        Some(package_dir.clone()),
        "expected {name} to schedule its package for rescanning"
      );
      assert_eq!(
        watched_package_dir(&roots, &package_dir.join("nested").join(name)),
        None,
        "nested {name} is not a package config"
      );
    }

    assert_eq!(
      watched_package_dir(&roots, &root.join("alpha")),
      Some(root.join("alpha"))
    );
    assert_eq!(
      watched_package_dir(&roots, &root.join("alpha/nested")),
      None
    );
    assert_eq!(
      watched_package_dir(&roots, &root.join("alpha/readme.md")),
      None
    );

    let physical_temp_root = temp_root("watch_events");
    let physical_root = physical_temp_root.join("data/mod/game");
    let physical_package_dir = physical_root.join("alpha");
    std::fs::create_dir_all(&physical_package_dir).unwrap();
    let mut watcher =
      RecommendedWatcher::new(|_: notify::Result<Event>| {}, Config::default()).unwrap();
    let mut watched_dirs = HashSet::from([physical_root.clone(), physical_package_dir.clone()]);
    let mut pending = HashSet::new();
    let watched_files = HashMap::new();
    let (event_tx, _event_rx) = unbounded::<PackageAsyncEvent>();
    let mutations = [
      EventKind::Create(CreateKind::File),
      EventKind::Modify(ModifyKind::Data(DataChange::Content)),
      EventKind::Remove(RemoveKind::File),
    ];
    for name in config_files {
      for kind in mutations {
        let event = Event::new(kind).add_path(physical_package_dir.join(name));
        queue_package_watch_event::<PackageAsyncEvent>(
          &mut watcher,
          &mut watched_dirs,
          std::slice::from_ref(&physical_root),
          &watched_files,
          event,
          &event_tx,
          &mut pending,
        );
        assert!(pending.contains(&physical_package_dir), "{name}: {kind:?}");
        pending.clear();
      }
    }
    drop(watcher);
    let _ = std::fs::remove_dir_all(physical_temp_root);
  }

  #[test]
  fn watched_resource_files_map_back_to_package_dir() {
    let root = PathBuf::from("root/data/mod/game");
    let roots = vec![root.clone()];
    let package_dir = root.join("alpha");
    let files = vec![
      package_dir.join("package.json"),
      package_dir.join("assets/ui/icon.txt"),
      package_dir.join("assets/language/zh_cn.json"),
      root.join("beta/assets/language/zh_cn/package/display.json"),
      root.join("package.json"),
    ];

    let watched = watched_file_package_dirs(&roots, files);

    assert_eq!(
      watched.get(&package_dir.join("assets/ui/icon.txt")),
      Some(&package_dir)
    );
    assert_eq!(
      watched.get(&package_dir.join("assets/language/zh_cn.json")),
      Some(&package_dir)
    );
    assert_eq!(
      watched.get(&root.join("beta/assets/language/zh_cn/package/display.json")),
      Some(&root.join("beta"))
    );
    assert!(!watched.contains_key(&root.join("package.json")));
  }

  #[test]
  fn best_save_uses_its_own_resource_and_language_fallback() {
    let root = temp_root("best_save_text");
    write_game(&root, "data/mod/game", "best_text", "Game");
    let dir = root.join("data/mod/game/best_text");
    for (language, file, content) in [
      (
        "zh_cn",
        "best_string.json",
        r#"{"score":"f%最佳：{value:score} {value:rank}","rank":"金牌"}"#,
      ),
      (
        "en_us",
        "best_string.json",
        r#"{"score":"f%Best: {value:score} {value:rank}","only_en":"English"}"#,
      ),
      ("zh_cn", "package.json", r#"{"missing":"Wrong resource"}"#),
    ] {
      write_package_language(&root, "data/mod/game", "best_text", language, file, content);
    }
    let data = serde_json::json!({
      "best_string":{"type":"i18n","key":"score","callback":"f%Fallback: {value:score}"},
      "value":{
        "score":"42",
        "rank":{"type":"i18n","key":"rank","callback":"Gold"},
        "english":{"type":"i18n","key":"only_en","callback":"callback"},
        "missing":{"type":"i18n","key":"missing","callback":"fallback"},
        "literal":{"type":"text","text":"{value:score}<b>literal"}
      }
    });
    let mut service = PackageService::new();
    service.configure_scan(&root, "zh_cn", MISSING);
    let (text, values) = service.resolve_best_save(&dir, &data).unwrap();
    assert_eq!(text, "f%最佳：{value:score} {value:rank}");
    assert_eq!(values["rank"], "金牌");
    assert_eq!(values["english"], "English");
    assert_eq!(values["missing"], "fallback");
    assert_eq!(values["literal"], "{value:score}<b>literal");
    service.configure_scan(&root, "en_us", MISSING);
    let (text, values) = service.resolve_best_save(&dir, &data).unwrap();
    assert_eq!(text, "f%Best: {value:score} {value:rank}");
    assert_eq!(values["rank"], "Gold");
    assert_eq!(
      service
        .resolve_best_save(&dir, &serde_json::json!({"best_string":"---"}))
        .unwrap(),
      ("---".into(), HashMap::new())
    );
    std::fs::write(
      dir.join("assets/language/en_us/package/best_string.json"),
      "{",
    )
    .unwrap();
    let (text, _) = service.resolve_best_save(&dir, &data).unwrap();
    assert_eq!(text, "f%Fallback: {value:score}");
    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn best_save_language_resource_is_watched_before_the_first_save() {
    let root = temp_root("best_save_watch");
    write_game(&root, "data/mod/game", "best_watch", "Game");
    let dir = root.join("data/mod/game/best_watch");
    let data =
      serde_json::json!({"best_string":{"type":"i18n","key":"score","callback":"Missing"}});
    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "zh_cn");
    assert_eq!(service.resolve_best_save(&dir, &data).unwrap().0, "Missing");
    let mut runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
    assert!(service.start_watcher(&mut runtime));
    std::thread::sleep(Duration::from_millis(150));
    let mut revision = service.snapshot_revision();
    for content in [r#"{"score":"Created"}"#, r#"{"score":"Updated"}"#] {
      write_package_language(
        &root,
        "data/mod/game",
        "best_watch",
        "zh_cn",
        "best_string.json",
        content,
      );
      wait_for_watcher_scan(
        &runtime,
        &mut service,
        &mut log,
        "best score language resource",
      );
      assert!(service.snapshot_revision() > revision);
      revision = service.snapshot_revision();
      let expected = serde_json::from_str::<serde_json::Value>(content).unwrap();
      assert_eq!(
        service.resolve_best_save(&dir, &data).unwrap().0,
        expected["score"].as_str().unwrap()
      );
    }
    std::fs::remove_file(dir.join("assets/language/zh_cn/package/best_string.json")).unwrap();
    wait_for_watcher_scan(
      &runtime,
      &mut service,
      &mut log,
      "best score language resource removal",
    );
    assert_eq!(service.resolve_best_save(&dir, &data).unwrap().0, "Missing");
    drop(runtime);
    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn watcher_restores_a_recreated_entry_without_manifest_changes() {
    let root = temp_root("entry_repair");
    write_game(&root, "data/mod/game", "probe", "Probe");
    let entry = root.join("data/mod/game/probe/scripts/main.lua");
    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "en_us");
    let id = service.games()[0].id.clone();
    let mut runtime = AsyncRuntime::<TestEvent>::with_worker_count(1);
    assert!(service.start_watcher(&mut runtime));
    std::thread::sleep(Duration::from_millis(200));
    std::fs::remove_file(&entry).unwrap();
    wait_for_watcher_scan(&runtime, &mut service, &mut log, "entry removal");
    assert!(service.games().is_empty());
    std::fs::write(entry, "-- restored").unwrap();
    wait_for_watcher_scan(&runtime, &mut service, &mut log, "entry recovery");
    let mut reference = PackageService::new();
    scan(&mut reference, &root, &mut log, "en_us");
    assert_eq!(service.games()[0].id, id);
    assert_eq!(service.games().len(), reference.games().len());
    assert_eq!(reference.games()[0].id, id);
    drop(runtime);
    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn scan_collects_manifest_asset_and_i18n_watch_files() {
    let root = temp_root("watch_files");
    write_game_manifest_only(&root, "data/mod/game", "watch_game", "Watch Game");
    let dir = root.join("data/mod/game/watch_game");
    std::fs::create_dir_all(dir.join("assets/ui")).unwrap();
    std::fs::write(dir.join("assets/ui/icon.txt"), "icon").unwrap();
    write_package_language(
      &root,
      "data/mod/game",
      "watch_game",
      "zh_cn",
      "display.json",
      r#"{"title":"监听标题"}"#,
    );
    let package_json = dir.join("package.json");
    std::fs::write(
      dir.join("display.json"),
      r#"{"title":{"type":"i18n","key":"title","callback":"Watch Game"},"description":"Description","author":"Tester","icon":{"type":"text","path":"ui/icon.txt"}}"#,
    )
    .unwrap();

    let request = ScanRequest {
      sequence: 0,
      root: root.clone(),
      language_code: "zh_cn".to_string(),
      missing_template: MISSING.to_string(),
    };
    let total = count_package_candidates(&request);
    let report = scan_all_packages(&request, &mut |_| {}, total);
    let files = report.watched_files;

    assert!(files.contains(&package_json));
    assert!(files.contains(&dir.join("display.json")));
    assert!(files.contains(&dir.join("game.json")));
    assert!(files.contains(&dir.join("actions.json")));
    assert!(files.contains(&dir.join("assets/language/zh_cn/package/best_string.json")));
    assert!(files.contains(&dir.join("assets/language/en_us/package/best_string.json")));
    assert!(files.contains(&dir.join("assets/ui/icon.txt")));
    assert!(files.contains(&dir.join("assets/language/zh_cn/package/display.json")));
    assert!(files.contains(&dir.join("assets/language/en_us/package/display.json")));

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn missing_assets_use_defaults_and_invalid_explicit_assets_reject_package() {
    let root = temp_root("default_assets");
    write_game_manifest_only(
      &root,
      "data/mod/game",
      "default_asset_game",
      "Default Asset Game",
    );
    let dir = root.join("data/mod/game/default_asset_game");
    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "en_us");

    let game = service.games().remove(0);
    let PackageAsset::Text { lines: icon, .. } = game.display.icon else {
      panic!("invalid icon should fall back to default text icon");
    };
    let PackageAsset::Text { lines: banner, .. } = game.display.banner else {
      panic!("missing banner should fall back to default text banner");
    };
    assert_eq!(icon, default_icon_lines());
    assert_eq!(banner.len(), 14);
    assert!(
      banner
        .iter()
        .all(|line| UnicodeWidthStr::width(line.as_str()) == 60)
    );
    assert!(service.mod_games()[0].icon_path.is_none());

    std::fs::write(
      dir.join("display.json"),
      r#"{"title":"Default Asset Game","description":"Description","author":"Tester","icon":{"type":"image","path":"bad/icon.gif"}}"#,
    )
    .unwrap();
    scan(&mut service, &root, &mut log, "en_us");
    assert!(service.games().is_empty());

    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn entry_allows_relative_scripts_path_only() {
    assert_eq!(resolve_entry(Path::new("."), "main").unwrap(), "main.lua");
    assert_eq!(
      resolve_entry(Path::new("."), "main.lua").unwrap(),
      "main.lua"
    );
    assert_eq!(
      resolve_entry(Path::new("."), "ui/init").unwrap(),
      "ui/init.lua"
    );
    assert_eq!(
      resolve_entry(Path::new("."), "ui/init.lua").unwrap(),
      "ui/init.lua"
    );
    assert!(resolve_entry(Path::new("."), "").is_err());
    assert!(resolve_entry(Path::new("."), "../main").is_err());
    assert!(resolve_entry(Path::new("."), "/main").is_err());
    assert!(resolve_entry(Path::new("."), r"..\main").is_err());
    assert!(resolve_entry(Path::new("."), r"C:\main").is_err());
  }

  #[test]
  fn package_i18n_paths_reject_directory_traversal() {
    assert!(!safe_path_segment("../outside"));
    assert!(safe_asset_path("../outside.json").is_none());
    assert!(safe_asset_path(r"folder\..\title.json").is_none());
  }

  #[test]
  fn package_file_resolution_stays_inside_assets() {
    let root = temp_root("asset_boundary");
    let package = root.join("package");
    std::fs::create_dir_all(package.join("assets/ui")).unwrap();
    std::fs::write(package.join("assets/ui/icon.txt"), "safe").unwrap();
    std::fs::write(root.join("outside.txt"), "outside").unwrap();

    assert!(
      resolve_package_file(&package, Path::new("assets"), Path::new("ui/icon.txt")).is_some()
    );
    assert!(
      resolve_package_file(&package, Path::new("assets"), Path::new("../outside.txt")).is_none()
    );

    let link = package.join("assets/ui/outside.txt");
    if create_file_link(&root.join("outside.txt"), &link).is_ok() {
      assert!(
        resolve_package_file(&package, Path::new("assets"), Path::new("ui/outside.txt")).is_none()
      );
    }
    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn scripts_directory_link_cannot_escape_package() {
    let root = temp_root("scripts_link_boundary");
    write_game_manifest_only(&root, "data/mod/game", "linked_scripts", "Linked Scripts");
    let package = root.join("data/mod/game/linked_scripts");
    let outside = root.join("outside_scripts");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("main.lua"), "-- outside").unwrap();
    std::fs::remove_dir_all(package.join("scripts")).unwrap();
    if create_dir_link(&outside, &package.join("scripts")).is_err() {
      let _ = std::fs::remove_dir_all(root);
      return;
    }

    let mut service = PackageService::new();
    let mut log = LogService::new();
    scan(&mut service, &root, &mut log, "en_us");
    assert!(service.games().is_empty());
    let _ = std::fs::remove_dir_all(root);
  }

  #[test]
  fn package_text_reads_are_size_limited() {
    let root = temp_root("read_limit");
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("large.txt");
    std::fs::write(&path, "12345").unwrap();
    assert_eq!(read_utf8_file_limited(&path, 5).unwrap(), "12345");
    assert!(read_utf8_file_limited(&path, 4).is_err());
    let _ = std::fs::remove_dir_all(root);
  }
}
