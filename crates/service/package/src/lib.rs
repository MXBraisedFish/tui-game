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
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, bounded};
use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, de::DeserializeOwned};

pub use tg_core_package_id::{PackageId, PackageSource, PackageType};

use tg_core_input::canonical_key_token;
use tg_core_log::{HostLogMessage, LogSource};
use tg_core_version::{HOST_API_RELEASE, PACKAGE_MANIFEST_VERSION};
use tg_service_async::{
  AsyncRuntime, ManagedThreadId, ManagedThreadPolicy, StopSignal, TaskEmitter, TaskId,
};
use tg_service_log::LogService;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

mod manifest;
mod scan;
mod watcher;
pub use manifest::validate_best_save;
use manifest::*;
use scan::*;
use watcher::*;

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

    let (watcher_tx, watcher_rx) = bounded(64);
    let event_tx = async_runtime.task_emitter();
    let id = async_runtime.spawn_managed_thread(
      "tg-package-watcher",
      ManagedThreadPolicy::Joinable,
      move |stop, _| run_package_watcher(request, watcher_rx, event_tx, stop),
    );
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
/// * `event_tx` - The ordered event producer.
///
/// # Errors
///
/// Return an error for cancelled scans, unavailable package roots, invalid package metadata, or
/// task-specific validation failures.
pub(crate) fn run_package_task<E: From<PackageAsyncEvent>>(
  task_id: TaskId,
  task: PackageTask,
  event_tx: &TaskEmitter<E>,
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
      event_tx.emit(E::from(PackageAsyncEvent::SnapshotReady {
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

fn send_package_event<E: From<PackageAsyncEvent>>(event_tx: &TaskEmitter<E>, event: PackageEvent) {
  event_tx.emit(E::from(PackageAsyncEvent::Event(event)));
}

fn send_scan_event<E: From<PackageAsyncEvent>>(
  event_tx: &TaskEmitter<E>,
  sequence: u64,
  event: PackageEvent,
) {
  event_tx.emit(E::from(PackageAsyncEvent::ScanEvent { sequence, event }));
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
  event_tx: &TaskEmitter<E>,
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
  event_tx: &TaskEmitter<E>,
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
  event_tx: &TaskEmitter<E>,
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

impl<E: From<PackageAsyncEvent> + Send + 'static> tg_service_async::AsyncJob<E> for PackageTask {
  fn run(
    self: Box<Self>,
    id: tg_service_async::TaskId,
    events: &TaskEmitter<E>,
    cancellation: &tg_service_async::TaskCancellation,
  ) -> Result<(), String> {
    let _ = cancellation;
    run_package_task(id, *self, events)
  }
}

#[cfg(test)]
mod tests;
