//! Persisted user settings, validation, defaults, and atomic profile updates.

use std::{
  collections::{BTreeMap, HashMap},
  fs, io,
  path::Path,
};

use serde::{Deserialize, Serialize};

use super::layout;
use super::service::StorageService;
use tg_core_atomic_fs::atomic_write;
use tg_core_package_id::PackageId;
use tg_service_log::{HostLogMessage, LogService, LogSource};

/// Persisted user settings for terminal.
///
/// # Fields
///
/// * `unicode` - Whether Unicode output is supported; `None` keeps the detected setting.
/// * `color` - The color assigned to the target property.
/// * `mouse` - Whether terminal pointer input is supported; `None` keeps the detected setting.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalProfile {
  /// Whether Unicode output is supported; `None` keeps the detected setting.
  pub unicode: Option<bool>,

  /// The color assigned to the target property.
  pub color: Option<String>,

  /// Whether terminal pointer input is supported; `None` keeps the detected setting.
  pub mouse: Option<bool>,
}

/// Persisted user settings for package state.
///
/// # Fields
///
/// * `defaults` - The defaults.
/// * `games` - The games indexed by their declared keys.
/// * `screensavers` - The screensavers indexed by their declared keys.
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct PackageStateProfile {
  /// The defaults.
  pub defaults: PackageDefaultState,
  /// The games indexed by their declared keys.
  pub games: HashMap<String, GamePackageState>,
  /// The screensavers indexed by their declared keys.
  pub screensavers: HashMap<String, ScreensaverPackageState>,
}

impl<'de> Deserialize<'de> for PackageStateProfile {
  fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
  where
    D: serde::Deserializer<'de>,
  {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Wire {
      defaults: PackageDefaultState,
      games: HashMap<String, GamePackageState>,
      screensavers: HashMap<String, ScreensaverPackageState>,
    }

    let profile = Wire::deserialize(deserializer)?;
    validate_profile_package_keys(profile.games.keys(), tg_core_package_id::PackageType::Game)
      .map_err(serde::de::Error::custom)?;
    validate_profile_package_keys(
      profile.screensavers.keys(),
      tg_core_package_id::PackageType::Screensaver,
    )
    .map_err(serde::de::Error::custom)?;
    Ok(Self {
      defaults: profile.defaults,
      games: profile.games,
      screensavers: profile.screensavers,
    })
  }
}

fn validate_profile_package_keys<'a>(
  keys: impl Iterator<Item = &'a String>,
  expected_type: tg_core_package_id::PackageType,
) -> Result<(), String> {
  for key in keys {
    let package_id = PackageId::from_storage_key(key)
      .map_err(|error| format!("invalid package profile key {key:?}: {error}"))?;
    if package_id.package_type != expected_type {
      return Err(format!(
        "package profile key {key:?} must refer to a {expected_type:?}"
      ));
    }
  }
  Ok(())
}

impl PackageStateProfile {
  /// Apply the mod switch without hiding official games.
  pub fn game_enabled(&self, id: &PackageId) -> bool {
    id.source != tg_core_package_id::PackageSource::Mod
      || self
        .game(id)
        .map_or(self.defaults.enabled, |state| state.enabled)
  }

  /// Apply the mod switch independently of playlist membership.
  pub fn screensaver_enabled(&self, id: &PackageId) -> bool {
    id.source != tg_core_package_id::PackageSource::Mod
      || self
        .screensaver(id)
        .map_or(self.defaults.enabled, |state| state.enabled)
  }

  /// Include unconfigured screensavers by default. Explicit exclusions override stale order.
  pub fn in_rotation(&self, id: &PackageId) -> bool {
    self.screensaver_enabled(id) && self.screensaver(id).is_none_or(|s| s.playlist_enabled)
  }

  /// Keep the list and playback order identical, including ties.
  pub fn compare_rotation(&self, a: &PackageId, b: &PackageId) -> std::cmp::Ordering {
    let order = |id| self.screensaver(id).and_then(|state| state.order);
    order(a).cmp(&order(b)).then_with(|| a.cmp(b))
  }

  /// Return the configured game package state or its profile default.
  pub fn game(&self, id: &PackageId) -> Option<&GamePackageState> {
    self.games.get(&id.storage_key())
  }

  /// Return the configured screensaver package state or its profile default.
  pub fn screensaver(&self, id: &PackageId) -> Option<&ScreensaverPackageState> {
    self.screensavers.get(&id.storage_key())
  }
}

/// The shared type used for action key map.
pub type ActionKeyMap = BTreeMap<String, Vec<Vec<String>>>;

/// The key binding map group representation used by this module.
///
/// # Fields
///
/// * `global` - The global.
/// * `games` - The games indexed by their declared keys.
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct KeyBindingMapGroup {
  /// The global.
  pub global: ActionKeyMap,
  /// The games indexed by their declared keys.
  pub games: BTreeMap<String, ActionKeyMap>,
}

impl<'de> Deserialize<'de> for KeyBindingMapGroup {
  fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
  where
    D: serde::Deserializer<'de>,
  {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Wire {
      global: ActionKeyMap,
      games: BTreeMap<String, ActionKeyMap>,
    }

    let group = Wire::deserialize(deserializer)?;
    validate_profile_package_keys(group.games.keys(), tg_core_package_id::PackageType::Game)
      .map_err(serde::de::Error::custom)?;
    Ok(Self {
      global: group.global,
      games: group.games,
    })
  }
}

/// Persisted user settings for key bindings.
///
/// # Fields
///
/// * `default` - The default.
/// * `user` - The user.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct KeyBindingsProfile {
  /// The default.
  pub default: KeyBindingMapGroup,
  /// The user.
  pub user: KeyBindingMapGroup,
}

impl KeyBindingsProfile {
  /// Reconcile persisted key-binding groups with the current action declarations.
  pub fn synchronize(
    &mut self,
    global: ActionKeyMap,
    games: BTreeMap<String, ActionKeyMap>,
  ) -> bool {
    let previous = self.clone();
    synchronize_action_map(&mut self.default.global, &mut self.user.global, global);

    for (game, defaults) in games {
      synchronize_action_map(
        self.default.games.entry(game.clone()).or_default(),
        self.user.games.entry(game).or_default(),
        defaults,
      );
    }
    *self != previous
  }
}

fn synchronize_action_map(
  stored_default: &mut ActionKeyMap,
  user: &mut ActionKeyMap,
  current_default: ActionKeyMap,
) {
  user.retain(|action, _| current_default.contains_key(action));
  for (action, keys) in &current_default {
    if !user.contains_key(action) {
      user.insert(action.clone(), keys.clone());
    }
  }
  *stored_default = current_default;
}

/// The operation performed by the capture shortcut while screenshot mode is active.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ScreenshotDoubleAction {
  /// The copy setting for screenshot double action.
  Copy,
  /// The copy rich text setting for screenshot double action.
  CopyRichText,
  /// The save png setting for screenshot double action.
  #[default]
  SavePng,
  /// The all setting for screenshot double action.
  All,
}

impl ScreenshotDoubleAction {
  /// Return the current next.
  pub fn next(self) -> Self {
    match self {
      Self::Copy => Self::CopyRichText,
      Self::CopyRichText => Self::SavePng,
      Self::SavePng => Self::All,
      Self::All => Self::Copy,
    }
  }
}

/// Persisted user settings for screenshot.
///
/// # Fields
///
/// * `guide_seen` - The guide seen.
/// * `double_action` - The double action.
/// * `auto_exit` - The auto exit.
/// * `fonts` - The ordered fonts retained by this owner.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ScreenshotProfile {
  /// The guide seen.
  pub guide_seen: bool,
  /// The double action.
  pub double_action: ScreenshotDoubleAction,
  /// The auto exit.
  pub auto_exit: bool,

  /// The ordered fonts retained by this owner.
  pub fonts: Vec<String>,
}

impl Default for ScreenshotProfile {
  fn default() -> Self {
    Self {
      guide_seen: false,
      double_action: ScreenshotDoubleAction::SavePng,
      auto_exit: false,
      fonts: Vec::new(),
    }
  }
}

/// The capture frame-rate policy persisted in the recording profile.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RecordingFrameRate {
  /// The fps30 setting for recording frame rate.
  Fps30,
  /// The fps60 setting for recording frame rate.
  #[default]
  Fps60,
  /// The fps120 setting for recording frame rate.
  Fps120,
}

impl RecordingFrameRate {
  /// Return the value for the addressed object.
  pub fn value(self) -> u16 {
    match self {
      Self::Fps30 => 30,
      Self::Fps60 => 60,
      Self::Fps120 => 120,
    }
  }

  /// Return the current next.
  pub fn next(self) -> Self {
    match self {
      Self::Fps30 => Self::Fps60,
      Self::Fps60 => Self::Fps120,
      Self::Fps120 => Self::Fps30,
    }
  }
}

/// The recording operations for which the host displays status notifications.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RecordingPopupMode {
  /// The off setting for recording popup mode.
  Off,
  /// The all setting for recording popup mode.
  #[default]
  All,
  /// The split only setting for recording popup mode.
  SplitOnly,
  /// The state only setting for recording popup mode.
  StateOnly,
  /// The start stop only setting for recording popup mode.
  StartStopOnly,
}

impl RecordingPopupMode {
  /// Return the current next.
  pub fn next(self) -> Self {
    match self {
      Self::Off => Self::All,
      Self::All => Self::SplitOnly,
      Self::SplitOnly => Self::StateOnly,
      Self::StateOnly => Self::StartStopOnly,
      Self::StartStopOnly => Self::Off,
    }
  }

  /// Report whether segment-split notifications are enabled by this popup policy.
  pub fn shows_split(self) -> bool {
    matches!(self, Self::All | Self::SplitOnly)
  }

  /// Report whether pause/resume notifications are enabled by this popup policy.
  pub fn shows_pause_resume(self) -> bool {
    matches!(self, Self::All | Self::StateOnly)
  }

  /// Report whether start/stop notifications are enabled by this popup policy.
  pub fn shows_start_stop(self) -> bool {
    matches!(self, Self::All | Self::StartStopOnly)
  }
}

/// The policy controlling automatic recording of active games.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AutoRecordingMode {
  /// The off setting for auto recording mode.
  #[default]
  Off,
  /// The host setting for auto recording mode.
  Host,
  /// The game setting for auto recording mode.
  Game,
}

impl AutoRecordingMode {
  /// Return the current next.
  pub fn next(self) -> Self {
    match self {
      Self::Off => Self::Host,
      Self::Host => Self::Game,
      Self::Game => Self::Off,
    }
  }
}

/// The elapsed recording duration that triggers an automatic segment split.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AutoSplitDuration {
  /// The off setting for auto split duration.
  Off,
  /// The minutes3 setting for auto split duration.
  #[default]
  Minutes3,
  /// The minutes5 setting for auto split duration.
  Minutes5,
  /// The minutes10 setting for auto split duration.
  Minutes10,
}

impl AutoSplitDuration {
  /// Return the current next.
  pub fn next(self) -> Self {
    match self {
      Self::Off => Self::Minutes3,
      Self::Minutes3 => Self::Minutes5,
      Self::Minutes5 => Self::Minutes10,
      Self::Minutes10 => Self::Off,
    }
  }

  /// Return the duration for the addressed object when it is available.
  pub fn duration(self) -> Option<std::time::Duration> {
    match self {
      Self::Off => None,
      Self::Minutes3 => Some(std::time::Duration::from_secs(3 * 60)),
      Self::Minutes5 => Some(std::time::Duration::from_secs(5 * 60)),
      Self::Minutes10 => Some(std::time::Duration::from_secs(10 * 60)),
    }
  }
}

/// The output-frame-rate selection used during recording export.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RecordingExportFrameRate {
  /// The recorded setting for recording export frame rate.
  #[default]
  Recorded,
  /// The fps30 setting for recording export frame rate.
  Fps30,
  /// The fps60 setting for recording export frame rate.
  Fps60,
  /// The fps120 setting for recording export frame rate.
  Fps120,
}

impl RecordingExportFrameRate {
  /// Resolve the persisted setting against the supplied runtime value.
  pub fn resolve(self, recorded: u16) -> u16 {
    match self {
      Self::Recorded => recorded,
      Self::Fps30 => 30,
      Self::Fps60 => 60,
      Self::Fps120 => 120,
    }
  }

  /// Return the current next.
  pub fn next(self) -> Self {
    match self {
      Self::Recorded => Self::Fps30,
      Self::Fps30 => Self::Fps60,
      Self::Fps60 => Self::Fps120,
      Self::Fps120 => Self::Recorded,
    }
  }
}

/// The encoding-quality setting used during video export.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RecordingExportQuality {
  /// The compact setting for recording export quality.
  Compact,
  /// The balanced setting for recording export quality.
  #[default]
  Balanced,
  /// The high setting for recording export quality.
  High,
}

impl RecordingExportQuality {
  /// Return the current next.
  pub fn next(self) -> Self {
    match self {
      Self::Compact => Self::Balanced,
      Self::Balanced => Self::High,
      Self::High => Self::Compact,
    }
  }
}

/// The output cell/pixel scaling selection used during recording export.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RecordingPixelScale {
  /// The half setting for recording pixel scale.
  Half,
  /// The original setting for recording pixel scale.
  #[default]
  Original,
  /// The double setting for recording pixel scale.
  Double,
}

impl RecordingPixelScale {
  /// Return the current multiplier.
  pub fn multiplier(self) -> (u32, u32) {
    match self {
      Self::Half => (1, 2),
      Self::Original => (1, 1),
      Self::Double => (2, 1),
    }
  }

  /// Return the current next.
  pub fn next(self) -> Self {
    match self {
      Self::Half => Self::Original,
      Self::Original => Self::Double,
      Self::Double => Self::Half,
    }
  }
}

/// The policy controlling hardware-encoder attempts and software fallback.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RecordingGpuAcceleration {
  /// The off setting for recording gpu acceleration.
  Off,
  /// The auto setting for recording gpu acceleration.
  #[default]
  Auto,
  /// The nvidia setting for recording gpu acceleration.
  Nvidia,
  /// The amd setting for recording gpu acceleration.
  Amd,
  /// The intel setting for recording gpu acceleration.
  Intel,
  /// The apple setting for recording gpu acceleration.
  Apple,
}

impl RecordingGpuAcceleration {
  /// Return the current next.
  pub fn next(self) -> Self {
    match self {
      Self::Off => Self::Auto,
      Self::Auto => Self::Nvidia,
      Self::Nvidia => Self::Amd,
      Self::Amd => Self::Intel,
      Self::Intel => Self::Apple,
      Self::Apple => Self::Off,
    }
  }
}

/// Persisted user settings for recording.
///
/// # Fields
///
/// * `popup` - The popup.
/// * `auto_recording` - The auto recording.
/// * `auto_split` - The auto split.
/// * `capture_frame_rate` - The capture frame rate.
/// * `export_frame_rate` - The export frame rate.
/// * `quality` - The quality.
/// * `keyframe_interval_seconds` - The keyframe interval in seconds.
/// * `pixel_scale` - The pixel scale.
/// * `gpu_acceleration` - The gpu acceleration.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RecordingProfile {
  /// The popup.
  pub popup: RecordingPopupMode,
  /// The auto recording.
  pub auto_recording: AutoRecordingMode,
  /// The auto split.
  pub auto_split: AutoSplitDuration,
  /// The capture frame rate.
  pub capture_frame_rate: RecordingFrameRate,
  /// The export frame rate.
  pub export_frame_rate: RecordingExportFrameRate,
  /// The quality.
  pub quality: RecordingExportQuality,
  /// The keyframe interval in seconds.
  pub keyframe_interval_seconds: u16,
  /// The pixel scale.
  pub pixel_scale: RecordingPixelScale,
  /// The gpu acceleration.
  pub gpu_acceleration: RecordingGpuAcceleration,
}

fn default_keyframe_interval() -> u16 {
  2
}

impl RecordingProfile {
  /// Report whether this recording profile is valid.
  pub fn is_valid(&self) -> bool {
    (1..=10).contains(&self.keyframe_interval_seconds)
  }
}

impl Default for RecordingProfile {
  fn default() -> Self {
    Self {
      popup: RecordingPopupMode::default(),
      auto_recording: AutoRecordingMode::default(),
      auto_split: AutoSplitDuration::default(),
      capture_frame_rate: RecordingFrameRate::default(),
      export_frame_rate: RecordingExportFrameRate::default(),
      quality: RecordingExportQuality::default(),
      keyframe_interval_seconds: default_keyframe_interval(),
      pixel_scale: RecordingPixelScale::default(),
      gpu_acceleration: RecordingGpuAcceleration::default(),
    }
  }
}

/// The animation mode selected for the home-page logo.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DisplayLogoMode {
  /// The order setting for display logo mode.
  Order,
  /// The random setting for display logo mode.
  Random,
  /// The classic setting for display logo mode.
  Classic,
  /// The neon setting for display logo mode.
  Neon,
  /// The wave setting for display logo mode.
  Wave,
  /// The error setting for display logo mode.
  Error,
  /// The glitch setting for display logo mode.
  Glitch,
  /// The select setting for display logo mode.
  Select,
  /// The char setting for display logo mode.
  Char,
}

/// The package-source filter used by display lists.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DisplaySourceMode {
  /// The all setting for display source mode.
  All,
  /// The mod setting for display source mode.
  Mod,
  /// The official setting for display source mode.
  Official,
  /// The no setting for display source mode.
  No,
}

/// The ordering policy used by package display lists.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DisplayOrderMode {
  /// The random setting for display order mode.
  Random,
  /// The order setting for display order mode.
  Order,
}

/// The host frame-rate limit selected by display settings.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DisplayFpsLimit {
  /// The fps30 setting for display fps limit.
  Fps30,
  /// The fps60 setting for display fps limit.
  Fps60,
  /// The fps120 setting for display fps limit.
  Fps120,
  /// The unlimited setting for display fps limit.
  Unlimited,
}

impl DisplayLogoMode {
  /// Return the current next.
  pub fn next(self) -> Self {
    match self {
      Self::Order => Self::Random,
      Self::Random => Self::Classic,
      Self::Classic => Self::Neon,
      Self::Neon => Self::Wave,
      Self::Wave => Self::Error,
      Self::Error => Self::Glitch,
      Self::Glitch => Self::Select,
      Self::Select => Self::Char,
      Self::Char => Self::Order,
    }
  }
}

impl DisplaySourceMode {
  /// Return the current next.
  pub fn next(self) -> Self {
    match self {
      Self::All => Self::Mod,
      Self::Mod => Self::Official,
      Self::Official => Self::No,
      Self::No => Self::All,
    }
  }
}

impl DisplayOrderMode {
  /// Return the current next.
  pub fn next(self) -> Self {
    match self {
      Self::Random => Self::Order,
      Self::Order => Self::Random,
    }
  }
}

impl DisplayFpsLimit {
  /// Return the package's requested frame-rate limit, if one was declared.
  pub fn target_fps(self) -> Option<u16> {
    match self {
      Self::Fps30 => Some(30),
      Self::Fps60 => Some(60),
      Self::Fps120 => Some(120),
      Self::Unlimited => None,
    }
  }

  /// Return the current next.
  pub fn next(self) -> Self {
    match self {
      Self::Fps30 => Self::Fps60,
      Self::Fps60 => Self::Fps120,
      Self::Fps120 => Self::Unlimited,
      Self::Unlimited => Self::Fps30,
    }
  }
}

/// Persisted user settings for display settings.
///
/// # Fields
///
/// * `logo_mode` - The logo mode.
/// * `logo_sequence_cursor` - The logo sequence cursor.
/// * `top_toolbar` - The top toolbar.
/// * `top_toolbar_custom_text` - The top toolbar custom text.
/// * `screensaver_source` - The screensaver source.
/// * `screensaver_order` - The screensaver order.
/// * `screensaver_sequence_cursor` - The screensaver sequence cursor.
/// * `game_list_source` - The game list source.
/// * `game_list_warnings` - The game list warnings.
/// * `game_list_fps` - The game list fps.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DisplaySettingsProfile {
  /// The logo mode.
  pub logo_mode: DisplayLogoMode,
  /// The logo sequence cursor.
  pub logo_sequence_cursor: u64,
  /// The top toolbar.
  pub top_toolbar: bool,
  /// The top toolbar custom text.
  pub top_toolbar_custom_text: String,
  /// The screensaver source.
  pub screensaver_source: DisplaySourceMode,
  /// The screensaver order.
  pub screensaver_order: DisplayOrderMode,
  /// The screensaver sequence cursor.
  pub screensaver_sequence_cursor: u64,
  /// The game list source.
  pub game_list_source: DisplaySourceMode,
  /// The game list warnings.
  pub game_list_warnings: bool,
  /// The game list fps.
  pub game_list_fps: DisplayFpsLimit,
}

/// The retained state of package default.
///
/// # Fields
///
/// * `enabled` - Whether the feature is enabled.
/// * `debug` - The debug.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PackageDefaultState {
  /// Whether the feature is enabled.
  pub enabled: bool,
  /// The debug.
  pub debug: bool,
}

/// The retained state of game package.
///
/// # Fields
///
/// * `enabled` - Whether the feature is enabled.
/// * `debug` - The debug.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GamePackageState {
  /// Whether the feature is enabled.
  pub enabled: bool,
  /// The debug.
  pub debug: bool,
}

/// The retained state of screensaver package.
///
/// # Fields
///
/// * `enabled` - Whether the feature is enabled.
/// * `debug` - The debug.
/// * `playlist_enabled` - The playlist enabled.
/// * `order` - The order.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ScreensaverPackageState {
  /// Whether the feature is enabled.
  pub enabled: bool,
  /// The debug.
  pub debug: bool,

  /// The playlist enabled.
  pub playlist_enabled: bool,

  /// The order.
  pub order: Option<u32>,
}

impl Default for GamePackageState {
  fn default() -> Self {
    Self {
      enabled: true,
      debug: false,
    }
  }
}

impl Default for ScreensaverPackageState {
  fn default() -> Self {
    Self {
      enabled: true,
      debug: false,
      playlist_enabled: true,
      order: None,
    }
  }
}

impl Default for DisplaySettingsProfile {
  fn default() -> Self {
    Self {
      logo_mode: DisplayLogoMode::Order,
      logo_sequence_cursor: 0,
      top_toolbar: true,
      top_toolbar_custom_text: String::new(),
      screensaver_source: DisplaySourceMode::All,
      screensaver_order: DisplayOrderMode::Random,
      screensaver_sequence_cursor: 0,
      game_list_source: DisplaySourceMode::All,
      game_list_warnings: true,
      game_list_fps: DisplayFpsLimit::Fps60,
    }
  }
}

impl Default for PackageDefaultState {
  fn default() -> Self {
    Self {
      enabled: true,
      debug: false,
    }
  }
}

impl TerminalProfile {
  /// Report whether this terminal profile is complete.
  pub fn is_complete(&self) -> bool {
    self.unicode.is_some()
      && self
        .color
        .as_deref()
        .is_some_and(|c| c == "truecolor" || c == "256")
      && self.mouse.is_some()
  }
}

pub(super) fn read_profile(path: impl AsRef<Path>) -> io::Result<String> {
  let path = path.as_ref();
  if !path.try_exists()? {
    tg_core_atomic_fs::recover_backup(path)?;
  }
  let meta = fs::symlink_metadata(path)?;
  if !meta.is_file() || meta.len() > 16 * 1024 * 1024 {
    return Err(io::Error::new(
      io::ErrorKind::InvalidData,
      "invalid profile file or size",
    ));
  }
  fs::read_to_string(path)
}

pub(super) fn read_checked<T: serde::de::DeserializeOwned + Default>(path: &Path) -> io::Result<T> {
  tg_core_atomic_fs::recover_backup(path)?;
  if path.try_exists()? && fs::symlink_metadata(path)?.permissions().readonly() {
    return Err(io::ErrorKind::PermissionDenied.into());
  }
  match read_profile(path) {
    Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(T::default()),
    Err(error) => Err(error),
    Ok(content) => serde_json::from_str(&content)
      .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
  }
}

impl StorageService {
  /// Identify changes to persisted package switches and playlist settings.
  pub fn package_revision(&self) -> u64 {
    self.package_revision.get()
  }

  /// Load package switches for a launch decision.
  ///
  /// # Errors
  /// Return an error when an existing profile cannot be read or validated.
  pub fn launch_profile(&self) -> io::Result<PackageStateProfile> {
    match read_profile(self.profile_package_state_path()) {
      Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(PackageStateProfile::default()),
      Err(error) => Err(error),
      Ok(content) => serde_json::from_str(&content).map_err(io::Error::other),
    }
  }

  /// Read the persisted language code from deployment storage.
  pub fn read_language_code(&self, log: &mut LogService) -> Option<String> {
    let content = read_profile(self.profile_language_path())
      .inspect_err(|error| {
        log_profile_read_error(log, "language", &self.profile_language_path(), error);
      })
      .ok()?;
    let code = content.trim();
    if code.is_empty() {
      None
    } else {
      Some(code.to_string())
    }
  }

  /// Validate and persist the language code in deployment storage.
  ///
  /// # Errors
  ///
  /// Return an error for invalid profile values or filesystem failures while writing the profile
  /// through atomic replacement.
  pub fn write_language_code(&self, language_code: &str) -> std::io::Result<()> {
    let path = self.profile_language_path();
    tg_core_atomic_fs::recover_backup(&path)?;
    if path.try_exists()? {
      if fs::symlink_metadata(&path)?.permissions().readonly() {
        return Err(io::ErrorKind::PermissionDenied.into());
      }
      read_profile(&path)?;
    }
    atomic_write(&path, language_code.trim().as_bytes(), true)
  }

  /// Read the persisted key bindings profile from deployment storage.
  pub fn read_key_bindings_profile(&self, log: &mut LogService) -> KeyBindingsProfile {
    let path = self.profile_key_bindings_path();
    let content = match read_profile(&path) {
      Ok(content) => content,
      Err(error) => {
        log_profile_read_error(log, "key_bindings", &path, &error);
        return KeyBindingsProfile::default();
      }
    };
    serde_json::from_str(&content).unwrap_or_else(|error| {
      log.warn_operation_failed(
        LogSource::Storage,
        "parse_profile",
        "key_bindings",
        error.to_string(),
      );
      KeyBindingsProfile::default()
    })
  }

  /// Validate and persist the key bindings profile in deployment storage.
  ///
  /// # Errors
  ///
  /// Return an error for invalid profile values or filesystem failures while writing the profile
  /// through atomic replacement.
  pub fn write_key_bindings_profile(
    &self,
    profile: &KeyBindingsProfile,
    log: &mut LogService,
  ) -> io::Result<()> {
    let json = serde_json::to_string_pretty(profile).map_err(io::Error::other)?;
    let path = self.profile_key_bindings_path();
    read_checked::<KeyBindingsProfile>(&path)?;
    let changed = changed_profile_fields(&path, &json);
    atomic_write(&path, json.as_bytes(), true).inspect_err(|error| {
      log.error_operation_failed(
        LogSource::Storage,
        "write_profile",
        "key_bindings",
        error.to_string(),
      );
    })?;
    log_profile_change(log, "key_bindings", changed);
    Ok(())
  }

  /// Return the current default language code.
  pub fn default_language_code(&self) -> &'static str {
    layout::DEFAULT_LANGUAGE_CODE
  }

  /// Return the current display settings profile.
  pub fn display_settings_profile(&self) -> &DisplaySettingsProfile {
    &self.display_settings
  }

  /// Reload display settings and replace the cached profile with validated values or defaults.
  pub fn reload_display_settings_profile(
    &mut self,
    log: &mut LogService,
  ) -> DisplaySettingsProfile {
    let path = self.profile_display_settings_path();
    let profile = read_profile(&path)
      .and_then(|content| serde_json::from_str(&content).map_err(io::Error::other))
      .unwrap_or_else(|error| {
        if error.kind() != io::ErrorKind::NotFound {
          log.warn_operation_failed(
            LogSource::Storage,
            "load_profile",
            "display_settings",
            error.to_string(),
          );
        }
        DisplaySettingsProfile::default()
      });
    self.display_settings = profile.clone();
    profile
  }

  /// Validate and persist the display settings profile in deployment storage.
  ///
  /// # Errors
  ///
  /// Return an error for invalid profile values or filesystem failures while writing the profile
  /// through atomic replacement.
  pub fn write_display_settings_profile(
    &mut self,
    profile: &DisplaySettingsProfile,
    log: &mut LogService,
  ) -> io::Result<()> {
    let path = self.profile_display_settings_path();
    read_checked::<DisplaySettingsProfile>(&path)?;
    let content = serde_json::to_string_pretty(profile).map_err(io::Error::other)?;
    let changed = changed_profile_fields(&path, &content);
    atomic_write(&path, content.as_bytes(), true).inspect_err(|error| {
      log.warn_operation_failed(
        LogSource::Storage,
        "write_profile",
        "display_settings",
        error.to_string(),
      );
    })?;
    self.display_settings = profile.clone();
    log_profile_change(log, "display_settings", changed);
    Ok(())
  }

  /// Read the persisted terminal profile from deployment storage.
  pub fn read_terminal_profile(&self, log: &mut LogService) -> Option<TerminalProfile> {
    let content = read_profile(self.profile_terminal_path())
      .inspect_err(|error| {
        log_profile_read_error(log, "terminal", &self.profile_terminal_path(), error);
      })
      .ok()?;
    serde_json::from_str(&content)
      .inspect_err(|error| {
        log.warn_operation_failed(
          LogSource::Storage,
          "parse_profile",
          "terminal",
          error.to_string(),
        );
      })
      .ok()
  }

  /// Read terminal settings, falling back to defaults when persisted data is unavailable or
  /// invalid.
  pub fn read_terminal_profile_or_default(&self, log: &mut LogService) -> TerminalProfile {
    self.read_terminal_profile(log).unwrap_or_default()
  }

  /// Apply a terminal-profile mutation and atomically persist the resulting settings.
  ///
  /// # Errors
  ///
  /// Return an error for invalid profile values or filesystem failures while writing the profile
  /// through atomic replacement.
  pub fn update_terminal_profile(
    &self,
    log: &mut LogService,
    f: impl FnOnce(&mut TerminalProfile),
  ) -> std::io::Result<()> {
    let mut profile: TerminalProfile = read_checked(&self.profile_terminal_path())?;
    f(&mut profile);
    self.write_terminal_profile(&profile, log)
  }

  /// Validate and persist the terminal profile in deployment storage.
  ///
  /// # Errors
  ///
  /// Return an error for invalid profile values or filesystem failures while writing the profile
  /// through atomic replacement.
  pub fn write_terminal_profile(
    &self,
    profile: &TerminalProfile,
    log: &mut LogService,
  ) -> std::io::Result<()> {
    let json = match serde_json::to_string_pretty(profile) {
      Ok(json) => json,
      Err(error) => {
        log.error_operation_failed(
          LogSource::Storage,
          "serialize_profile",
          "terminal",
          error.to_string(),
        );
        return Err(io::Error::new(
          io::ErrorKind::InvalidData,
          format!("Serialization failed: {error}"),
        ));
      }
    };
    let path = self.profile_terminal_path();
    read_checked::<TerminalProfile>(&path)?;
    let changed = changed_profile_fields(&path, &json);
    atomic_write(&path, json.as_bytes(), true)?;
    log_profile_change(log, "terminal", changed);
    Ok(())
  }

  /// Restore and persist the default terminal capability profile.
  ///
  /// # Errors
  ///
  /// Return an error for invalid profile values or filesystem failures while writing the profile
  /// through atomic replacement.
  pub fn reset_terminal_profile(&self, log: &mut LogService) -> std::io::Result<()> {
    self.write_terminal_profile(&TerminalProfile::default(), log)
  }

  /// Report whether the addressed object is terminal profile complete.
  pub fn is_terminal_profile_complete(&self, log: &mut LogService) -> bool {
    self
      .read_terminal_profile(log)
      .is_some_and(|p| p.is_complete())
  }

  /// Read the persisted package state from deployment storage.
  pub fn read_package_state(&self, log: &mut LogService) -> Option<PackageStateProfile> {
    let content = read_profile(self.profile_package_state_path())
      .inspect_err(|error| {
        log_profile_read_error(
          log,
          "package_state",
          &self.profile_package_state_path(),
          error,
        );
      })
      .ok()?;
    serde_json::from_str(&content)
      .inspect_err(|error| {
        log.warn_operation_failed(
          LogSource::Storage,
          "parse_profile",
          "package_state",
          error.to_string(),
        );
      })
      .ok()
  }

  /// Read package enable/debug state, falling back to its defined defaults.
  pub fn read_package_state_or_default(&self, log: &mut LogService) -> PackageStateProfile {
    self.read_package_state(log).unwrap_or_default()
  }

  /// Validate and persist the package state in deployment storage.
  ///
  /// # Errors
  ///
  /// Return an error for invalid profile values or filesystem failures while writing the profile
  /// through atomic replacement.
  pub fn write_package_state(
    &self,
    profile: &PackageStateProfile,
    log: &mut LogService,
  ) -> std::io::Result<()> {
    let json = match serde_json::to_string_pretty(profile) {
      Ok(json) => json,
      Err(error) => {
        log.error_operation_failed(
          LogSource::Storage,
          "serialize_profile",
          "package_state",
          error.to_string(),
        );
        return Err(io::Error::new(
          io::ErrorKind::InvalidData,
          format!("Serialization failed: {error}"),
        ));
      }
    };
    let path = self.profile_package_state_path();
    read_checked::<PackageStateProfile>(&path)?;
    let changed = changed_profile_fields(&path, &json);
    atomic_write(&path, json.as_bytes(), true)?;
    self
      .package_revision
      .set(self.package_revision.get().wrapping_add(1));
    log_profile_change(log, "package_state", changed);
    Ok(())
  }

  /// Update and persist the enable/debug state of the identified game package.
  ///
  /// # Arguments
  ///
  /// * `package_id` - The stable source, type, and name of the package.
  /// * `log` - The service receiving diagnostic records.
  /// * `f` - The callback used to f.
  ///
  /// # Errors
  ///
  /// Return an error for invalid profile values or filesystem failures while writing the profile
  /// through atomic replacement.
  pub fn update_game_package_state(
    &self,
    package_id: &PackageId,
    log: &mut LogService,
    f: impl FnOnce(&mut GamePackageState),
  ) -> std::io::Result<()> {
    let mut profile: PackageStateProfile = read_checked(&self.profile_package_state_path())?;
    let defaults = &profile.defaults;
    let initial = GamePackageState {
      enabled: defaults.enabled,
      debug: defaults.debug,
    };
    f(profile
      .games
      .entry(package_id.storage_key())
      .or_insert(initial));
    self.write_package_state(&profile, log)
  }

  /// Update and persist the enable/debug state of the identified screensaver package.
  ///
  /// # Arguments
  ///
  /// * `package_id` - The stable source, type, and name of the package.
  /// * `log` - The service receiving diagnostic records.
  /// * `f` - The callback used to f.
  ///
  /// # Errors
  ///
  /// Return an error for invalid profile values or filesystem failures while writing the profile
  /// through atomic replacement.
  pub fn update_screensaver_package_state(
    &self,
    package_id: &PackageId,
    log: &mut LogService,
    f: impl FnOnce(&mut ScreensaverPackageState),
  ) -> std::io::Result<()> {
    let mut profile: PackageStateProfile = read_checked(&self.profile_package_state_path())?;
    let initial = ScreensaverPackageState {
      enabled: profile.defaults.enabled,
      debug: profile.defaults.debug,
      playlist_enabled: true,
      order: None,
    };
    f(profile
      .screensavers
      .entry(package_id.storage_key())
      .or_insert(initial));
    self.write_package_state(&profile, log)
  }

  /// Read the persisted screenshot profile from deployment storage.
  pub fn read_screenshot_profile(&self, log: &mut LogService) -> Option<ScreenshotProfile> {
    let content = read_profile(self.profile_screenshot_path())
      .inspect_err(|error| {
        log_profile_read_error(log, "screenshot", &self.profile_screenshot_path(), error);
      })
      .ok()?;
    serde_json::from_str(&content)
      .inspect_err(|error| {
        log.warn_operation_failed(
          LogSource::Storage,
          "parse_profile",
          "screenshot",
          error.to_string(),
        );
      })
      .ok()
  }

  /// Read the persisted recording profile from deployment storage.
  pub fn read_recording_profile(&self, log: &mut LogService) -> Option<RecordingProfile> {
    let content = read_profile(self.profile_recording_path())
      .inspect_err(|error| {
        log_profile_read_error(log, "recording", &self.profile_recording_path(), error);
      })
      .ok()?;
    let profile = serde_json::from_str::<RecordingProfile>(&content)
      .inspect_err(|error| {
        log.warn_operation_failed(
          LogSource::Storage,
          "parse_profile",
          "recording",
          error.to_string(),
        );
      })
      .ok()?;
    if !profile.is_valid() {
      log.warn_operation_failed(
        LogSource::Storage,
        "validate_profile",
        "recording",
        "profile contains values outside the current valid range",
      );
      return None;
    }
    Some(profile)
  }

  /// Read recording settings, falling back to defaults when persisted data is unavailable or
  /// invalid.
  pub fn read_recording_profile_or_default(&self, log: &mut LogService) -> RecordingProfile {
    self.read_recording_profile(log).unwrap_or_default()
  }

  /// Return the current recording profile revision.
  pub fn recording_profile_revision(&self) -> u64 {
    self.recording_profile_revision.get()
  }

  /// Validate and persist the recording profile in deployment storage.
  ///
  /// # Errors
  ///
  /// Return an error for invalid profile values or filesystem failures while writing the profile
  /// through atomic replacement.
  pub fn write_recording_profile(
    &self,
    profile: &RecordingProfile,
    log: &mut LogService,
  ) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(profile).map_err(|error| {
      log.error_operation_failed(
        LogSource::Storage,
        "serialize_profile",
        "recording",
        error.to_string(),
      );
      io::Error::new(io::ErrorKind::InvalidData, error)
    })?;
    let path = self.profile_recording_path();
    if !read_checked::<RecordingProfile>(&path)?.is_valid() || !profile.is_valid() {
      return Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid recording profile",
      ));
    }
    let changed = changed_profile_fields(&path, &json);
    let result = atomic_write(&path, json.as_bytes(), true);
    if result.is_ok() {
      self
        .recording_profile_revision
        .set(self.recording_profile_revision.get().wrapping_add(1));
      log_profile_change(log, "recording", changed);
    }
    result
  }

  /// Read screenshot settings, falling back to defaults when persisted data is unavailable or
  /// invalid.
  pub fn read_screenshot_profile_or_default(&self, log: &mut LogService) -> ScreenshotProfile {
    self.read_screenshot_profile(log).unwrap_or_default()
  }

  /// Validate and persist the screenshot profile in deployment storage.
  ///
  /// # Errors
  ///
  /// Return an error for invalid profile values or filesystem failures while writing the profile
  /// through atomic replacement.
  pub fn write_screenshot_profile(
    &self,
    profile: &ScreenshotProfile,
    log: &mut LogService,
  ) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(profile).map_err(|error| {
      log.error_operation_failed(
        LogSource::Storage,
        "serialize_profile",
        "screenshot",
        error.to_string(),
      );
      io::Error::new(
        io::ErrorKind::InvalidData,
        format!("Serialization failed: {error}"),
      )
    })?;
    let path = self.profile_screenshot_path();
    read_checked::<ScreenshotProfile>(&path)?;
    let changed = changed_profile_fields(&path, &json);
    atomic_write(&path, json.as_bytes(), true)?;
    log_profile_change(log, "screenshot", changed);
    Ok(())
  }

  /// Persist that the user has dismissed the screenshot capture guide.
  pub fn mark_screenshot_guide_seen(&self, log: &mut LogService) {
    let mut profile = self.read_screenshot_profile_or_default(log);
    if profile.guide_seen {
      return;
    }
    profile.guide_seen = true;
    if let Err(error) = self.write_screenshot_profile(&profile, log) {
      log.warn_operation_failed(
        LogSource::Storage,
        "write_profile",
        "screenshot",
        error.to_string(),
      );
    }
  }
}

pub(super) fn changed_profile_fields(path: &Path, next_json: &str) -> Option<String> {
  let next: serde_json::Value = serde_json::from_str(next_json).ok()?;
  let previous = read_profile(path)
    .ok()
    .and_then(|content| serde_json::from_str::<serde_json::Value>(&content).ok());
  if previous.as_ref() == Some(&next) {
    return None;
  }

  let Some(next_fields) = next.as_object() else {
    return Some("value".to_string());
  };
  let previous_fields = previous.as_ref().and_then(serde_json::Value::as_object);
  let mut changed = next_fields
    .iter()
    .filter_map(|(field, value)| {
      (previous_fields.and_then(|fields| fields.get(field)) != Some(value)).then_some(field.clone())
    })
    .collect::<Vec<_>>();
  if let Some(previous_fields) = previous_fields {
    changed.extend(
      previous_fields
        .keys()
        .filter(|field| !next_fields.contains_key(*field))
        .cloned(),
    );
  }
  changed.sort_unstable();
  changed.dedup();
  Some(if changed.is_empty() {
    "value".to_string()
  } else {
    changed.join(",")
  })
}

pub(super) fn log_profile_change(log: &mut LogService, group: &str, fields: Option<String>) {
  let Some(fields) = fields else {
    return;
  };
  log.info_message(
    LogSource::Storage,
    HostLogMessage::new(
      "log_info.setting.changed",
      "Setting group {group} changed fields: {fields}.",
    )
    .param("group", group)
    .param("fields", fields),
  );
}

pub(super) fn log_profile_read_error(
  log: &mut LogService,
  profile: &str,
  path: &Path,
  error: &io::Error,
) {
  if error.kind() != io::ErrorKind::NotFound {
    log.warn_operation_failed(
      LogSource::Storage,
      "read_profile",
      format!("{profile}:{}", path.display()),
      error.to_string(),
    );
  }
}

#[cfg(test)]
mod tests {
  use serde_json::Value;

  use super::*;

  #[test]
  fn display_setting_cycles_return_to_start_and_fps_limits_map_to_targets() {
    let mut fps = DisplayFpsLimit::Fps30;
    let mut targets = Vec::new();
    for _ in 0..4 {
      targets.push(fps.target_fps());
      fps = fps.next();
    }
    assert_eq!(fps, DisplayFpsLimit::Fps30);
    assert_eq!(targets, [Some(30), Some(60), Some(120), None]);
    assert_eq!(
      DisplayOrderMode::Random.next().next(),
      DisplayOrderMode::Random
    );
    assert_eq!(DisplaySourceMode::No.next(), DisplaySourceMode::All);
    assert_eq!(DisplayLogoMode::Char.next(), DisplayLogoMode::Order);
  }

  fn temp_storage(name: &str) -> StorageService {
    let root = std::env::temp_dir().join(format!("tg_storage_{name}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("data/profiles")).unwrap();
    StorageService::from_root_for_test(root)
  }

  #[test]
  fn missing_package_state_returns_default() {
    let storage = temp_storage("missing_package_state");
    let mut log = LogService::new();
    assert_eq!(
      storage.read_package_state_or_default(&mut log),
      PackageStateProfile::default()
    );
  }

  #[test]
  fn reset_terminal_profile_clears_only_capability_results() {
    let storage = temp_storage("reset_terminal_profile");
    let mut log = LogService::new();
    storage.write_language_code("zh_cn").unwrap();
    storage
      .write_terminal_profile(
        &TerminalProfile {
          unicode: Some(true),
          color: Some("truecolor".to_string()),
          mouse: Some(true),
        },
        &mut log,
      )
      .unwrap();
    assert!(storage.is_terminal_profile_complete(&mut log));

    storage.reset_terminal_profile(&mut log).unwrap();

    let profile = storage.read_terminal_profile(&mut log).unwrap();
    assert!(profile.unicode.is_none());
    assert!(profile.color.is_none());
    assert!(profile.mouse.is_none());
    assert!(!profile.is_complete());
    assert_eq!(
      storage.read_language_code(&mut log).as_deref(),
      Some("zh_cn")
    );
  }

  #[test]
  fn package_state_persists_game_and_screensaver_independently() {
    let storage = temp_storage("package_state_persists");
    let mut log = LogService::new();
    let game_id = PackageId::new(
      tg_core_package_id::PackageSource::Official,
      tg_core_package_id::PackageType::Game,
      "same_id",
    )
    .unwrap();
    let screensaver_id = PackageId::new(
      tg_core_package_id::PackageSource::Official,
      tg_core_package_id::PackageType::Screensaver,
      "same_id",
    )
    .unwrap();

    storage
      .update_game_package_state(&game_id, &mut log, |state| {
        state.enabled = false;
        state.debug = true;
      })
      .unwrap();
    storage
      .update_screensaver_package_state(&screensaver_id, &mut log, |state| {
        state.enabled = false;
        state.debug = true;
      })
      .unwrap();

    let profile = storage.read_package_state_or_default(&mut log);
    assert_eq!(
      profile.games.get(&game_id.storage_key()),
      Some(&GamePackageState {
        enabled: false,
        debug: true,
      })
    );
    assert_eq!(
      profile.screensavers.get(&screensaver_id.storage_key()),
      Some(&ScreensaverPackageState {
        enabled: false,
        debug: true,
        playlist_enabled: true,
        order: None,
      })
    );
  }

  #[test]
  fn invalid_package_state_json_falls_back_to_default() {
    let storage = temp_storage("invalid_package_state");
    let mut log = LogService::new();
    fs::write(storage.profile_package_state_path(), "{").unwrap();
    assert_eq!(
      storage.read_package_state_or_default(&mut log),
      PackageStateProfile::default()
    );
  }

  #[test]
  fn package_defaults_are_persisted_and_seed_new_package_states() {
    let storage = temp_storage("package_defaults");
    let mut log = LogService::new();
    let profile = PackageStateProfile {
      defaults: PackageDefaultState {
        enabled: false,
        debug: true,
      },
      ..Default::default()
    };
    storage.write_package_state(&profile, &mut log).unwrap();

    let game_id = PackageId::new(
      tg_core_package_id::PackageSource::Official,
      tg_core_package_id::PackageType::Game,
      "game",
    )
    .unwrap();
    let screensaver_id = PackageId::new(
      tg_core_package_id::PackageSource::Official,
      tg_core_package_id::PackageType::Screensaver,
      "screen",
    )
    .unwrap();

    storage
      .update_game_package_state(&game_id, &mut log, |state| state.debug = false)
      .unwrap();
    storage
      .update_screensaver_package_state(&screensaver_id, &mut log, |state| state.debug = false)
      .unwrap();

    let profile = storage.read_package_state_or_default(&mut log);
    assert!(!profile.games[&game_id.storage_key()].enabled);
    assert!(!profile.screensavers[&screensaver_id.storage_key()].enabled);
  }

  #[test]
  fn incomplete_package_profile_is_rejected() {
    assert!(
      serde_json::from_str::<PackageStateProfile>(r#"{"games":{},"screensavers":{}}"#).is_err()
    );
  }

  #[test]
  fn package_state_rejects_legacy_package_ids_and_removed_fields() {
    for key in ["official/game/old.id", "mod/screensaver/old-id"] {
      let json = if key.contains("screensaver") {
        format!(
          r#"{{"defaults":{{"enabled":true,"debug":false}},"games":{{}},"screensavers":{{"{key}":{{"enabled":true,"debug":false,"playlist_enabled":true,"order":null}}}}}}"#
        )
      } else {
        format!(
          r#"{{"defaults":{{"enabled":true,"debug":false}},"games":{{"{key}":{{"enabled":true,"debug":false}}}},"screensavers":{{}}}}"#
        )
      };
      assert!(
        serde_json::from_str::<PackageStateProfile>(&json).is_err(),
        "{key}"
      );
    }

    let old_field = r#"{"defaults":{"enabled":true,"debug":false,"safe_mode":false},"games":{},"screensavers":{}}"#;
    assert!(serde_json::from_str::<PackageStateProfile>(old_field).is_err());
  }

  #[test]
  fn package_state_profile_update_preserves_other_user_data() {
    let root = std::env::temp_dir().join(format!(
      "tg_storage_package_state_user_data_{}",
      std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("data/profiles")).unwrap();

    let mut log = LogService::new();
    let storage = StorageService::from_root_for_test(root.clone());
    let game_id = PackageId::new(
      tg_core_package_id::PackageSource::Official,
      tg_core_package_id::PackageType::Game,
      "legacy_game",
    )
    .unwrap();
    let screen_id = PackageId::new(
      tg_core_package_id::PackageSource::Official,
      tg_core_package_id::PackageType::Screensaver,
      "legacy_screen",
    )
    .unwrap();

    storage.write_language_code("zh_cn").unwrap();

    let mut key_bindings = KeyBindingsProfile::default();
    key_bindings
      .default
      .global
      .insert("confirm".into(), vec![vec!["enter".into()]]);
    key_bindings
      .user
      .global
      .insert("confirm".into(), vec![vec!["space".into()]]);
    storage
      .write_key_bindings_profile(&key_bindings, &mut log)
      .unwrap();

    storage
      .write_continue_game_save(&game_id, serde_json::json!({"level": 8}), &mut log)
      .unwrap();
    storage
      .write_best_game_save(
        &game_id,
        crate::BestGameSave {
          best_string: "420".into(),
          data: serde_json::json!({"best_string": "420", "score": 420}),
        },
        &mut log,
      )
      .unwrap();

    fs::write(
      storage.profile_package_state_path(),
      format!(
        r#"{{
          "defaults": {{"enabled": false, "debug": true}},
          "games": {{"{}": {{"enabled": false, "debug": true}}}},
          "screensavers": {{"{}": {{"enabled": true, "debug": false, "playlist_enabled": false, "order": 7}}}}
        }}"#,
        game_id.storage_key(),
        screen_id.storage_key(),
      ),
    )
    .unwrap();
    drop(storage);

    let storage = StorageService::new(root.clone(), &mut log).unwrap();
    assert_eq!(
      storage.read_language_code(&mut log).as_deref(),
      Some("zh_cn")
    );
    assert_eq!(storage.read_key_bindings_profile(&mut log), key_bindings);
    assert_eq!(
      storage.continue_game_save().unwrap().data,
      serde_json::json!({"level": 8})
    );
    assert_eq!(
      storage.best_game_save(&game_id).unwrap().data,
      serde_json::json!({"best_string": "420", "score": 420})
    );

    storage
      .update_game_package_state(&game_id, &mut log, |state| state.debug = false)
      .unwrap();
    let package_state = storage.read_package_state_or_default(&mut log);
    assert_eq!(
      package_state.defaults,
      PackageDefaultState {
        enabled: false,
        debug: true,
      }
    );
    assert_eq!(
      package_state.games[&game_id.storage_key()],
      GamePackageState {
        enabled: false,
        debug: false,
      }
    );
    assert_eq!(
      package_state.screensavers[&screen_id.storage_key()],
      ScreensaverPackageState {
        enabled: true,
        debug: false,
        playlist_enabled: false,
        order: Some(7),
      }
    );
    let rewritten_profile: Value =
      serde_json::from_str(&fs::read_to_string(storage.profile_package_state_path()).unwrap())
        .unwrap();
    assert_eq!(rewritten_profile["defaults"]["debug"], true);

    fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn incomplete_screenshot_profile_is_rejected() {
    assert!(serde_json::from_str::<ScreenshotProfile>(r#"{"guide_seen":true}"#).is_err());
  }

  #[test]
  fn key_bindings_profile_copies_new_defaults_without_overwriting_user_changes() {
    let mut profile = KeyBindingsProfile::default();
    let mut global = ActionKeyMap::new();
    global.insert("one".into(), vec![vec!["a".into()]]);
    assert!(profile.synchronize(global.clone(), BTreeMap::new()));
    assert_eq!(profile.default.global, global);
    assert_eq!(profile.user.global, global);

    profile
      .user
      .global
      .insert("one".into(), vec![vec!["b".into()]]);
    global.insert("one".into(), vec![vec!["c".into()]]);
    global.insert("two".into(), Vec::new());
    assert!(profile.synchronize(global.clone(), BTreeMap::new()));
    assert_eq!(profile.user.global["one"], vec![vec!["b".to_string()]]);
    assert!(profile.user.global["two"].is_empty());
    assert_eq!(profile.default.global, global);
  }

  #[test]
  fn key_bindings_profile_rejects_legacy_package_ids() {
    let profile = r#"{
      "default":{"global":{},"games":{"mod/game/old.id":{}}},
      "user":{"global":{},"games":{"mod/game/old-id":{}}}
    }"#;
    assert!(serde_json::from_str::<KeyBindingsProfile>(profile).is_err());
  }

  #[test]
  fn key_binding_modifier_tokens_survive_profile_reload() {
    let root =
      std::env::temp_dir().join(format!("tg_storage_modifier_tokens_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("data/profiles")).unwrap();
    let mut log = LogService::new();
    let storage = StorageService::from_root_for_test(root.clone());

    let mut profile = KeyBindingsProfile::default();
    profile.default.global.insert(
      "host.quit".into(),
      vec![vec!["left_ctrl".into(), "q".into()]],
    );
    profile.user.global.insert(
      "host.quit".into(),
      vec![
        vec!["left_ctrl".into(), "q".into()],
        vec!["right_ctrl".into(), "q".into()],
      ],
    );
    profile
      .user
      .global
      .insert("legacy.alias".into(), vec![vec!["ctrl".into(), "x".into()]]);
    storage
      .write_key_bindings_profile(&profile, &mut log)
      .unwrap();
    drop(storage);

    let storage = StorageService::new(root.clone(), &mut log).unwrap();
    let loaded = storage.read_key_bindings_profile(&mut log);
    assert_eq!(loaded, profile);
    assert_eq!(
      loaded.user.global["host.quit"],
      vec![
        vec!["left_ctrl".to_string(), "q".to_string()],
        vec!["right_ctrl".to_string(), "q".to_string()],
      ]
    );
    assert_eq!(
      loaded.user.global["legacy.alias"],
      vec![vec!["ctrl".to_string(), "x".to_string()]]
    );

    fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn key_bindings_profile_seeds_games_and_preserves_user_data_when_package_is_absent() {
    let mut profile = KeyBindingsProfile::default();
    let mut game_actions = ActionKeyMap::new();
    game_actions.insert("jump".into(), vec![vec!["space".into()]]);
    let mut games = BTreeMap::new();
    games.insert("mod/game/game_one".into(), game_actions.clone());
    profile.synchronize(ActionKeyMap::new(), games);
    assert_eq!(profile.user.games["mod/game/game_one"], game_actions);

    profile.synchronize(ActionKeyMap::new(), BTreeMap::new());
    assert_eq!(profile.default.games["mod/game/game_one"], game_actions);
    assert_eq!(profile.user.games["mod/game/game_one"], game_actions);
  }

  #[test]
  fn key_bindings_profile_removes_actions_no_longer_declared_by_an_installed_game() {
    let mut profile = KeyBindingsProfile::default();
    let mut original = ActionKeyMap::new();
    original.insert("jump".into(), vec![vec!["space".into()]]);
    original.insert("removed".into(), vec![vec!["r".into()]]);
    let mut games = BTreeMap::new();
    games.insert("mod/game/game_one".into(), original);
    profile.synchronize(ActionKeyMap::new(), games);

    let mut current = ActionKeyMap::new();
    current.insert("jump".into(), vec![vec!["space".into()]]);
    let mut games = BTreeMap::new();
    games.insert("mod/game/game_one".into(), current);
    profile.synchronize(ActionKeyMap::new(), games);

    assert!(!profile.user.games["mod/game/game_one"].contains_key("removed"));
  }

  #[test]
  fn incomplete_recording_profile_is_rejected() {
    assert!(serde_json::from_str::<RecordingProfile>("{}").is_err());
  }

  #[test]
  fn recording_profile_rejects_invalid_numeric_values() {
    let profile = RecordingProfile {
      keyframe_interval_seconds: 0,
      ..Default::default()
    };
    assert!(!profile.is_valid());
  }

  #[test]
  fn recording_profile_rejects_invalid_persisted_options() {
    assert!(
      serde_json::from_str::<RecordingProfile>(
        r#"{
        "popup":"all",
        "auto_recording":"off",
        "auto_split":"minutes3",
        "capture_frame_rate":"fps59",
        "export_frame_rate":"fps24",
        "quality":"lossless",
        "keyframe_interval_seconds":99,
        "pixel_scale":"triple",
        "gpu_acceleration":"unknown"
      }"#,
      )
      .is_err()
    );
  }

  #[test]
  fn reading_invalid_recording_profile_uses_default_without_rewriting_disk() {
    let storage = temp_storage("recording_profile_invalid");
    let mut log = LogService::new();
    let invalid = r#"{"capture_frame_rate":"fps59"}"#;
    fs::write(storage.profile_recording_path(), invalid).unwrap();

    assert_eq!(storage.read_recording_profile(&mut log), None);
    assert_eq!(
      storage.read_recording_profile_or_default(&mut log),
      RecordingProfile::default()
    );
    assert_eq!(
      fs::read_to_string(storage.profile_recording_path()).unwrap(),
      invalid
    );
  }

  #[test]
  fn recording_export_frame_rate_prefers_recorded_value_and_supports_fixed_values() {
    assert_eq!(RecordingExportFrameRate::Recorded.resolve(120), 120);
    assert_eq!(RecordingExportFrameRate::Fps60.resolve(120), 60);
  }

  #[test]
  fn invalid_display_settings_use_defaults_without_rewriting_disk() {
    let mut storage = temp_storage("display_settings_repair");
    let mut log = LogService::new();
    let invalid = r#"{"logo_mode":"neon","top_toolbar":"invalid","game_list_source":"mod"}"#;
    fs::write(storage.profile_display_settings_path(), invalid).unwrap();

    let profile = storage.reload_display_settings_profile(&mut log);
    assert_eq!(profile, DisplaySettingsProfile::default());
    assert_eq!(
      fs::read_to_string(storage.profile_display_settings_path()).unwrap(),
      invalid
    );
  }

  #[test]
  fn display_settings_write_updates_cache_with_current_schema() {
    let mut storage = temp_storage("display_settings_write");
    let mut log = LogService::new();
    let profile = DisplaySettingsProfile {
      game_list_source: DisplaySourceMode::Official,
      game_list_warnings: false,
      top_toolbar_custom_text: "f%<fg:red>LIVE</fg>".to_string(),
      ..Default::default()
    };

    storage
      .write_display_settings_profile(&profile, &mut log)
      .unwrap();
    assert_eq!(storage.display_settings_profile(), &profile);
    let json: Value =
      serde_json::from_str(&fs::read_to_string(storage.profile_display_settings_path()).unwrap())
        .unwrap();
    assert!(json.get("custom_field").is_none());
    assert_eq!(json["game_list_source"], "official");
    assert_eq!(json["game_list_warnings"], false);
    assert_eq!(json["top_toolbar_custom_text"], "f%<fg:red>LIVE</fg>");
  }

  #[test]
  fn reset_and_preserve_profiles() {
    let mut log = LogService::new();
    let id = PackageId::new(
      tg_core_package_id::PackageSource::Mod,
      tg_core_package_id::PackageType::Game,
      "probe",
    )
    .unwrap();
    let root = temp_storage("reset_probe").root_dir().to_owned();
    let mut storage = StorageService::new(root.clone(), &mut log).unwrap();
    for all in [false, true] {
      let mut display = storage.display_settings_profile().clone();
      display.top_toolbar_custom_text = "probe".into();
      storage
        .write_display_settings_profile(&display, &mut log)
        .unwrap();
      storage
        .write_continue_game_save(&id, serde_json::json!({"x":1}), &mut log)
        .unwrap();
      let rev = storage.recording_profile_revision();
      if all {
        storage.clear_data(&mut log)
      } else {
        storage.clear_profiles(&mut log)
      }
      .unwrap();
      let fresh = StorageService::new(root.clone(), &mut log).unwrap();
      assert_eq!(
        storage.display_settings_profile(),
        fresh.display_settings_profile()
      );
      assert!(storage.continue_game_save().is_none());
      assert_ne!(storage.recording_profile_revision(), rev);
      assert!(fresh.read_package_state(&mut log).is_some());
      assert!(fresh.read_recording_profile(&mut log).is_some());
      storage
        .write_display_settings_profile(&DisplaySettingsProfile::default(), &mut log)
        .unwrap();
      assert!(
        StorageService::new(root.clone(), &mut log)
          .unwrap()
          .continue_game_save()
          .is_none()
      );
    }
    let path = storage.profile_game_save_path();
    for bad in ["", "{", r#"{"version":99}"#] {
      fs::write(&path, bad).unwrap();
      let current = StorageService::new(root.clone(), &mut log).unwrap();
      assert!(
        current
          .write_continue_game_save(&id, serde_json::json!({}), &mut log)
          .is_err()
      );
      assert_eq!(fs::read_to_string(&path).unwrap(), bad);
    }
    fs::File::create(&path)
      .unwrap()
      .set_len(16 * 1024 * 1024 + 1)
      .unwrap();
    assert!(storage.clear_continue_game_save(&mut log).is_err());
    let display = storage.profile_display_settings_path();
    fs::rename(&display, display.with_extension("json.bak")).unwrap();
    StorageService::new(root.clone(), &mut log).unwrap();
    assert!(!display.with_extension("json.bak").exists());
    fs::write(&display, "{").unwrap();
    assert!(
      storage
        .write_display_settings_profile(&DisplaySettingsProfile::default(), &mut log)
        .is_err()
    );
    assert_eq!(fs::read(&display).unwrap(), b"{");
    fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn every_profile_refuses_damaged_or_read_only_input() {
    let mut log = LogService::new();
    let root = temp_storage("all_writes").root_dir().to_owned();
    let mut storage = StorageService::new(root.clone(), &mut log).unwrap();
    storage.write_language_code("zh_cn").unwrap();
    macro_rules! verify {
      ($path:expr,$write:expr) => {{
        let path = $path;
        let original = fs::read(&path).unwrap();
        let permissions = fs::metadata(&path).unwrap().permissions();
        let mut locked = permissions.clone();
        locked.set_readonly(true);
        fs::set_permissions(&path, locked).unwrap();
        let result = $write;
        fs::set_permissions(&path, permissions).unwrap();
        assert!(result.is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
        fs::write(&path, [0xff]).unwrap();
        assert!($write.is_err());
        assert_eq!(fs::read(&path).unwrap(), [0xff]);
        fs::write(&path, original).unwrap();
        $write.unwrap();
      }};
    }
    verify!(
      storage.profile_language_path(),
      storage.write_language_code("en_us")
    );
    verify!(
      storage.profile_terminal_path(),
      storage.reset_terminal_profile(&mut log)
    );
    verify!(
      storage.profile_key_bindings_path(),
      storage.write_key_bindings_profile(&KeyBindingsProfile::default(), &mut log)
    );
    verify!(
      storage.profile_recording_path(),
      storage.write_recording_profile(&RecordingProfile::default(), &mut log)
    );
    verify!(
      storage.profile_screenshot_path(),
      storage.write_screenshot_profile(&ScreenshotProfile::default(), &mut log)
    );
    verify!(
      storage.profile_display_settings_path(),
      storage.write_display_settings_profile(&DisplaySettingsProfile::default(), &mut log)
    );
    verify!(
      storage.profile_package_state_path(),
      storage.write_package_state(&PackageStateProfile::default(), &mut log)
    );
    let path = storage.profile_package_state_path();
    fs::write(&path, br#"{"games":{},"screensavers":{}}"#).unwrap();
    let reopened = StorageService::new(root.clone(), &mut log).unwrap();
    assert!(reopened.read_package_state(&mut log).is_some());
    fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn rotation_requires_both_switches_and_breaks_ties_by_identity() {
    use tg_core_package_id::{PackageSource, PackageType};
    let id = |source| PackageId::new(source, PackageType::Screensaver, "same").unwrap();
    let official = id(PackageSource::Official);
    let user = id(PackageSource::Mod);
    let mut profile = PackageStateProfile::default();
    assert!(profile.in_rotation(&user));
    profile.defaults.enabled = false;
    assert!(profile.in_rotation(&official));
    assert!(!profile.in_rotation(&user));
    for enabled in [true, false] {
      for playlist_enabled in [true, false] {
        for package in [&official, &user] {
          profile.screensavers.insert(
            package.storage_key(),
            ScreensaverPackageState {
              enabled,
              playlist_enabled,
              order: Some(1),
              debug: false,
            },
          );
        }
        assert_eq!(profile.in_rotation(&user), enabled && playlist_enabled);
        assert_eq!(profile.in_rotation(&official), playlist_enabled);
        assert_eq!(
          profile.compare_rotation(&official, &user),
          official.cmp(&user)
        );
      }
    }
  }
}
