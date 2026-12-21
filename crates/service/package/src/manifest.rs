//! Package manifest parsing, validation, and package-text helpers.

use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawPackageHeader {
  #[serde(default, deserialize_with = "deserialize_package_marker")]
  pub(super) package: Option<String>,
  pub(super) mod_id: String,
  pub(super) manifest_version: Vec<u32>,
  #[serde(rename = "type")]
  pub(super) package_type: String,
  pub(super) version: RawPackageText,
  pub(super) version_code: u32,
  pub(super) api_version: String,
}

pub(super) fn deserialize_package_marker<'de, D>(
  deserializer: D,
) -> Result<Option<String>, D::Error>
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

pub(super) fn parse_best_text(
  value: &serde_json::Value,
  field: &str,
) -> Result<RawPackageText, String> {
  let text: RawPackageText = serde_json::from_value(value.clone())
    .map_err(|error| format!("{field} must be a string or package text object: {error}"))?;
  validate_package_text(&text, field)?;
  Ok(text)
}

pub(super) fn validate_package_text(value: &RawPackageText, field: &str) -> Result<(), String> {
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
pub(super) enum RawPackageText {
  Literal(String),
  Object(RawPackageTextObject),
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawPackageTextObject {
  #[serde(rename = "type")]
  pub(super) text_type: String,
  pub(super) text: Option<String>,
  pub(super) key: Option<String>,
  pub(super) callback: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawDisplay {
  pub(super) title: RawPackageText,
  pub(super) description: RawPackageText,
  pub(super) author: RawPackageText,
  #[serde(default)]
  pub(super) icon: Option<RawDisplayAsset>,
  #[serde(default)]
  pub(super) banner: Option<RawDisplayAsset>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawDisplayAsset {
  #[serde(rename = "type")]
  pub(super) asset_type: String,
  pub(super) path: String,
  #[serde(default)]
  pub(super) block: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawGameConfig {
  pub(super) name: RawPackageText,
  pub(super) detail: RawPackageText,
  pub(super) command: String,
  pub(super) entry: String,
  #[serde(default)]
  pub(super) min_width: u32,
  #[serde(default)]
  pub(super) min_height: u32,
  pub(super) mouse: Option<bool>,
  pub(super) truecolor: Option<bool>,
  pub(super) target_fps: Option<u32>,
  pub(super) save_game: Option<bool>,
  pub(super) language: Vec<String>,
  pub(super) best_score: Option<RawScoreConfig>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawScoreConfig {
  pub(super) enable: bool,
  pub(super) empty_text: Option<RawPackageText>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawActionConfig {
  pub(super) description: RawPackageText,
  pub(super) keys: Vec<Vec<String>>,
  #[serde(default)]
  pub(super) lock: bool,
  #[serde(default)]
  pub(super) priority: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawScreensaverConfig {
  pub(super) target_fps: Option<u32>,
  pub(super) name: RawPackageText,
  pub(super) entry: String,
  #[serde(default)]
  pub(super) min_width: u32,
  #[serde(default)]
  pub(super) min_height: u32,
  pub(super) truecolor: Option<bool>,
  pub(super) command: String,
}

#[derive(Default)]
pub(super) struct RawActions(pub(super) Vec<(String, RawActionConfig)>);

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

pub(super) fn parse_package_type(s: &str) -> Result<PackageType, String> {
  match s {
    "game" => Ok(PackageType::Game),
    "screensaver" => Ok(PackageType::Screensaver),
    other => Err(format!("Unknown package type: '{}'", other)),
  }
}

#[derive(Clone, Copy)]
pub(super) enum AssetShape {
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

pub(super) fn parse_package_asset(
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

pub(super) fn default_icon_asset() -> PackageAsset {
  PackageAsset::Text {
    path: String::new(),
    lines: default_icon_lines(),
  }
}

pub(super) fn default_banner_asset() -> PackageAsset {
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

pub(super) fn normalize_asset_lines<const N: usize>(
  lines: [&str; N],
  shape: AssetShape,
) -> Vec<String> {
  normalize_asset_text(&lines.join("\n"), shape)
}

pub(super) fn safe_asset_path(path: &str) -> Option<String> {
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

pub(super) fn safe_path_segment(value: &str) -> bool {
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

pub(super) fn safe_relative_path(path: &Path) -> bool {
  !path.as_os_str().is_empty()
    && path
      .components()
      .all(|component| matches!(component, Component::Normal(_)))
}

pub(super) fn resolve_package_file(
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

pub(super) fn resolve_package_image_path(package_dir: &Path, relative: &Path) -> Option<PathBuf> {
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

pub(super) fn read_utf8_file_limited(path: &Path, limit: usize) -> Result<String, String> {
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

pub(super) fn read_package_json_file<T: DeserializeOwned>(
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

pub(super) fn read_package_config_file<T: DeserializeOwned>(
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

pub(super) fn read_optional_package_config_file<T: DeserializeOwned>(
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

pub(super) fn is_supported_image_path(path: &str) -> bool {
  extension_is(path, &["png", "jpg", "jpeg"])
}

pub(super) fn is_supported_text_path(path: &str) -> bool {
  extension_is(path, &["txt"])
}

pub(super) fn extension_is(path: &str, allowed: &[&str]) -> bool {
  Path::new(path)
    .extension()
    .and_then(|ext| ext.to_str())
    .map(|ext| allowed.iter().any(|item| ext.eq_ignore_ascii_case(item)))
    .unwrap_or(false)
}

pub(super) fn normalize_asset_text(content: &str, shape: AssetShape) -> Vec<String> {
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

pub(super) fn fit_line_width(line: &str, width: usize) -> String {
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

pub(super) fn resolve_package_text(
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

pub(super) fn resolve_package_i18n(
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

pub(super) fn push_package_i18n_watch_path(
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

pub(super) fn load_package_i18n_value(
  pkg_dir: &Path,
  language_code: &str,
  relative_path: &str,
  key: &str,
) -> Option<String> {
  load_package_i18n_values(pkg_dir, language_code, relative_path)?
    .get(key)
    .cloned()
}

pub(super) fn load_package_i18n_values(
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

pub(super) fn normalize_language_codes(values: &[String]) -> Result<Vec<String>, String> {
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

pub(super) fn resolve_entry(pkg_dir: &Path, entry: &str) -> Result<String, String> {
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
