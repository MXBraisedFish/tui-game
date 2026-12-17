//! Read-only distribution, resource, package, and player-data checks.

use std::{
  collections::{BTreeMap, BTreeSet},
  fs::{self, File},
  io::{self, Read},
  path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use tg_core_version::HOST_VERSION;
use tg_service_package::{PackageEvent, PackageService, PackageSource};
use tg_service_storage as layout;

use super::{CliResult, io_failure, is_chinese, read_small, terminal_text, usage};

const MANIFEST: &str = "resources.manifest.json";
const MANIFEST_LIMIT: u64 = 8 * 1024 * 1024;
const FILE_LIMIT: usize = 25_000;
const REPORT_LIMIT: usize = 300;
const EXECUTABLE: &str = if cfg!(windows) { "tg.exe" } else { "tg" };
const BASE_FILES: &[&str] = &[layout::LANGUAGE_REGISTRY_FILE, "assets/fonts/mmo.ttf"];
const BASE_DIRECTORIES: &[&str] = &[
  "assets",
  "scripts",
  "scripts/game",
  "scripts/screensaver",
  "system",
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
  schema_version: u32,
  host_version: String,
  platform: String,
  arch: String,
  channel: String,
  commit: String,
  components: BTreeMap<String, bool>,
  files: Vec<ManifestFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestFile {
  path: String,
  required: bool,
  length: Option<u64>,
  sha256: Option<String>,
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
enum Severity {
  Error,
  Warning,
  Skipped,
}

#[derive(Serialize)]
struct Issue {
  code: &'static str,
  severity: Severity,
  component: &'static str,
  relative_path: String,
  reason: String,
  hint: &'static str,
}

#[derive(Serialize, Default)]
struct Counts {
  errors: usize,
  warnings: usize,
  skipped: usize,
}

#[derive(Serialize)]
struct Report {
  schema_version: u32,
  scope: String,
  integrity: &'static str,
  counts: Counts,
  issues: Vec<Issue>,
  exit_code: u8,
}

impl Report {
  fn new(scope: &str) -> Self {
    Self {
      schema_version: 1,
      scope: scope.into(),
      integrity: "unverified",
      counts: Counts::default(),
      issues: Vec::new(),
      exit_code: 0,
    }
  }

  fn add(
    &mut self,
    severity: Severity,
    code: &'static str,
    component: &'static str,
    path: &str,
    reason: impl Into<String>,
  ) {
    match severity {
      Severity::Error => {
        self.counts.errors += 1;
        self.exit_code = self.exit_code.max(if code == "io" || code == "unstable" {
          5
        } else {
          4
        });
      }
      Severity::Warning => self.counts.warnings += 1,
      Severity::Skipped => self.counts.skipped += 1,
    }
    if self.issues.len() < REPORT_LIMIT {
      self.issues.push(Issue {
        code,
        severity,
        component,
        relative_path: path.into(),
        reason: reason.into(),
        hint: match code {
          "manifest_missing" => "Use the resources manifest from the same distribution.",
          "hash_mismatch" | "required_missing" => {
            "Restore the corresponding original file if desired."
          }
          "io" | "unstable" => "Check access and retry with the deployment idle.",
          _ => "",
        },
      });
    }
  }

  fn io(&mut self, component: &'static str, path: &str, error: &io::Error) {
    let code = match error.kind() {
      io::ErrorKind::NotFound => "required_missing",
      io::ErrorKind::InvalidData => "invalid_content",
      _ => "io",
    };
    self.add(
      Severity::Error,
      code,
      component,
      path,
      error.kind().to_string(),
    );
  }

  fn finished(mut self, json: bool, chinese: bool) -> CliResult {
    self.issues.sort_by(|a, b| {
      (a.severity, a.component, &a.relative_path, a.code).cmp(&(
        b.severity,
        b.component,
        &b.relative_path,
        b.code,
      ))
    });
    if json {
      println!(
        "{}",
        serde_json::to_string(&self).map_err(|error| (1, error.to_string()))?
      );
    } else {
      for issue in &self.issues {
        let label = match (chinese, issue.severity) {
          (true, Severity::Error) => "错误",
          (true, Severity::Warning) => "警告",
          (true, Severity::Skipped) => "跳过",
          (false, Severity::Error) => "error",
          (false, Severity::Warning) => "warning",
          (false, Severity::Skipped) => "skipped",
        };
        eprintln!(
          "[{label}] {} {}",
          terminal_text(&issue.relative_path),
          terminal_text(&issue.reason)
        );
      }
      println!(
        "{} · {} · {} {} / {} {} / {} {}",
        self.scope,
        self.integrity,
        self.counts.errors,
        if chinese { "项错误" } else { "errors" },
        self.counts.warnings,
        if chinese { "项警告" } else { "warnings" },
        self.counts.skipped,
        if chinese { "项跳过" } else { "skipped" },
      );
    }
    if self.exit_code == 0 {
      Ok(())
    } else {
      Err((self.exit_code, String::new()))
    }
  }
}

pub(super) fn run(root: &Path, arguments: &[String]) -> CliResult {
  let canonical_root = root.canonicalize().map_err(io_failure)?;
  let root = canonical_root.as_path();
  let (mut scope, mut strict, mut json, mut deep) = ("all", false, false, false);
  for arg in arguments {
    match arg.as_str() {
      "assets" | "scripts" | "system" | "data" if scope == "all" => scope = arg.as_str(),
      "--strict" if !strict => strict = true,
      "--json" if !json => json = true,
      "--deep" if !deep => deep = true,
      _ => {
        return Err(usage(
          "Usage: tg check [assets|scripts|system|data] [--strict] [--deep] [--json]",
        ));
      }
    }
  }
  if (deep && scope != "data") || (strict && scope == "data") {
    return Err(usage(
      "--deep is for data. --strict requires an official resource scope.",
    ));
  }

  let mut report = Report::new(scope);
  let mut read_manifest = None;
  if scope != "data" {
    read_manifest = check_manifest(root, scope, strict, &mut report);
    if read_manifest.is_none() {
      for path in BASE_DIRECTORIES
        .iter()
        .chain(BASE_FILES)
        .copied()
        .chain([EXECUTABLE])
      {
        if in_scope(path, scope) {
          verify_required(root, path, &mut report);
        }
      }
    }
  }

  if matches!(scope, "assets" | "all") {
    check_assets(root, &mut report);
  }
  if matches!(scope, "scripts" | "all") {
    check_packages(root, &mut report);
  }
  if matches!(scope, "system" | "all") {
    use tg_service_ffmpeg::DependencyStatus;
    let ffmpeg_declared = read_manifest
      .and_then(|manifest| manifest.components.get("ffmpeg").copied())
      .unwrap_or(false);
    match tg_service_ffmpeg::inspect_candidate(&root.join("system")) {
      Ok(()) => report.add(
        Severity::Skipped,
        "ffmpeg_unprobed",
        "system",
        "system",
        "FFmpeg was found. Encoding capability was not tested.",
      ),
      Err(DependencyStatus::Disabled) if !ffmpeg_declared => {}
      Err(status) => report.add(
        if ffmpeg_declared && strict || status == DependencyStatus::InvalidConfiguration {
          Severity::Error
        } else {
          Severity::Warning
        },
        "ffmpeg_unavailable",
        "system",
        "system",
        format!("FFmpeg {status:?}; recordings with audio may only export without audio."),
      ),
    }
  }
  if scope == "data" {
    check_data(root, deep, &mut report);
  }

  report.finished(json, is_chinese(root))
}

fn in_scope(path: &str, scope: &str) -> bool {
  scope == "all" || path.split('/').next() == Some(scope)
}

fn safe_relative(path: &str) -> bool {
  !path.is_empty()
    && path.split('/').all(|part| {
      !matches!(part, "" | "." | "..")
        && !part.contains(['\\', ':', '\0'])
        && !part.ends_with(['.', ' '])
        && !part.chars().any(char::is_control)
    })
}

pub(super) fn within(root: &Path, relative: &str) -> io::Result<PathBuf> {
  if !safe_relative(relative) {
    return Err(io::Error::new(
      io::ErrorKind::InvalidData,
      "invalid relative path",
    ));
  }
  let path = root.join(relative).canonicalize()?;
  if !path.starts_with(root) {
    return Err(io::Error::new(
      io::ErrorKind::InvalidData,
      "path leaves the deployment",
    ));
  }
  Ok(path)
}

fn component(path: &str) -> &'static str {
  match path.split('/').next() {
    Some("assets") => "assets",
    Some("scripts") => "scripts",
    Some("system") => "system",
    Some("data") => "data",
    _ => "host",
  }
}

fn verify_required(root: &Path, path: &str, report: &mut Report) {
  let correct_type = |file: PathBuf| {
    let meta = file.metadata()?;
    if (BASE_DIRECTORIES.contains(&path) && meta.is_dir())
      || (!BASE_DIRECTORIES.contains(&path) && meta.is_file())
    {
      Ok(())
    } else {
      Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "unexpected file type",
      ))
    }
  };
  if let Err(error) = within(root, path).and_then(correct_type) {
    report.io(component(path), path, &error);
  }
}

fn check_manifest(root: &Path, scope: &str, strict: bool, report: &mut Report) -> Option<Manifest> {
  let manifest_text =
    match within(root, MANIFEST).and_then(|path| read_small(&path, MANIFEST_LIMIT)) {
      Ok(text) => text,
      Err(error) if error.kind() == io::ErrorKind::NotFound => {
        report.add(
          if strict {
            Severity::Error
          } else {
            Severity::Warning
          },
          "manifest_missing",
          "host",
          MANIFEST,
          "No distribution manifest. Only structure and content can be checked.",
        );
        return None;
      }
      Err(error) => {
        report.io("host", MANIFEST, &error);
        return None;
      }
    };
  let manifest: Manifest = match serde_json::from_str(&manifest_text) {
    Ok(manifest) => manifest,
    Err(error) => {
      report.add(
        Severity::Error,
        "manifest_invalid",
        "host",
        MANIFEST,
        format!("Malformed manifest at {}:{}.", error.line(), error.column()),
      );
      return None;
    }
  };
  if manifest.schema_version != 1
    || manifest.host_version != HOST_VERSION
    || manifest.platform != std::env::consts::OS
    || manifest.arch != std::env::consts::ARCH
    || option_env!("TG_BUILD_CHANNEL").is_some_and(|channel| channel != manifest.channel)
    || option_env!("TG_BUILD_SHA").is_some_and(|sha| sha != manifest.commit)
    || manifest.channel.is_empty()
    || manifest.commit.len() != 40
    || !manifest.commit.bytes().all(|byte| byte.is_ascii_hexdigit())
    || manifest.files.len() > FILE_LIMIT
  {
    report.add(
      Severity::Error,
      "manifest_invalid",
      "host",
      MANIFEST,
      "Manifest version, host, platform, architecture, commit, or inventory limit is invalid.",
    );
    return None;
  }

  let errors_before = report.counts.errors;
  let mut seen = BTreeSet::new();
  for entry in &manifest.files {
    let path = &entry.path;
    if !safe_relative(path)
      || !(BASE_DIRECTORIES.contains(&path.as_str())
        || path == EXECUTABLE
        || matches!(component(path), "assets" | "scripts" | "system"))
      || !seen.insert(path.to_lowercase())
      || entry.length.is_some() != entry.sha256.is_some()
      || entry
        .sha256
        .as_ref()
        .is_some_and(|sha| sha.len() != 64 || !sha.bytes().all(|byte| byte.is_ascii_hexdigit()))
    {
      report.add(
        Severity::Error,
        "manifest_entry",
        "host",
        MANIFEST,
        "The inventory contains an invalid, duplicate, or conflicting path or digest.",
      );
      continue;
    }
    if in_scope(path, scope) {
      verify_entry(root, entry, report);
    }
  }
  for path in BASE_DIRECTORIES
    .iter()
    .chain(BASE_FILES)
    .copied()
    .chain([EXECUTABLE])
  {
    if in_scope(path, scope)
      && !manifest.files.iter().any(|entry| {
        entry.required
          && entry.path == path
          && entry.length.is_none() == BASE_DIRECTORIES.contains(&path)
      })
    {
      report.add(
        Severity::Error,
        "manifest_coverage",
        component(path),
        path,
        "Required startup content is absent from the inventory.",
      );
    }
  }
  let mut visited = 0;
  let mut pending = ["assets", "scripts", "system"]
    .into_iter()
    .filter(|directory| in_scope(directory, scope))
    .map(|directory| (directory.to_owned(), 0))
    .collect::<Vec<_>>();
  while let Some((directory, depth)) = pending.pop() {
    if depth > 24 || visited > FILE_LIMIT {
      report.add(
        Severity::Error,
        "io",
        component(&directory),
        &directory,
        "Resource listing exceeds the inspection limit.",
      );
      break;
    }
    for path in entries(root, &directory, report) {
      visited += 1;
      let metadata = fs::symlink_metadata(root.join(&path));
      if metadata.is_ok_and(|meta| meta.is_dir()) {
        pending.push((path, depth + 1));
      } else if !seen.contains(&path.to_lowercase()) {
        report.add(
          Severity::Warning,
          "extra_resource",
          component(&path),
          &path,
          "Additional file is outside the distribution inventory.",
        );
      }
    }
  }
  report.integrity = if report.counts.errors == errors_before {
    "verified"
  } else {
    "failed"
  };
  Some(manifest)
}

fn verify_entry(root: &Path, entry: &ManifestFile, report: &mut Report) {
  let path = entry.path.as_str();
  let area = component(path);
  let absolute = match within(root, path) {
    Ok(path) => path,
    Err(error) if !entry.required && error.kind() == io::ErrorKind::NotFound => return,
    Err(error) => {
      report.io(area, path, &error);
      return;
    }
  };
  let Some((length, sha256)) = entry.length.zip(entry.sha256.as_deref()) else {
    if !absolute.is_dir() {
      report.add(
        Severity::Error,
        "file_type",
        area,
        path,
        "Expected a directory.",
      );
    }
    return;
  };
  match digest_file(&absolute) {
    Ok(Some((actual_length, actual_hash)))
      if actual_length == length && actual_hash.eq_ignore_ascii_case(sha256) => {}
    Ok(Some(_)) => report.add(
      Severity::Error,
      "hash_mismatch",
      area,
      path,
      "File contents differ from the distribution manifest.",
    ),
    Ok(None) => report.add(
      Severity::Error,
      "unstable",
      area,
      path,
      "File changed during both check attempts.",
    ),
    Err(error) => report.io(area, path, &error),
  }
}

fn digest_file(path: &Path) -> io::Result<Option<(u64, String)>> {
  let mut buffer = [0u8; 64 * 1024];
  for _ in 0..2 {
    let before = fs::metadata(path)?;
    if !before.is_file() || before.len() > 4 * 1024 * 1024 * 1024 {
      return Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "unsupported file type or size",
      ));
    }
    let mut file = File::open(path)?;
    let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
    let mut read = 0u64;
    loop {
      let length = file.read(&mut buffer)?;
      if length == 0 {
        break;
      }
      read += length as u64;
      if read > before.len() {
        break;
      }
      digest.update(&buffer[..length]);
    }
    let after = fs::metadata(path)?;
    if read == before.len() && read == after.len() && before.modified()? == after.modified()? {
      use std::fmt::Write as _;
      let hash =
        digest
          .finish()
          .as_ref()
          .iter()
          .fold(String::with_capacity(64), |mut hash, byte| {
            write!(hash, "{byte:02x}").expect("string formatting is infallible");
            hash
          });
      return Ok(Some((read, hash)));
    }
  }
  Ok(None)
}

fn check_assets(root: &Path, report: &mut Report) {
  let registry = layout::LANGUAGE_REGISTRY_FILE;
  match within(root, registry).and_then(|path| read_small(&path, 128 * 1024)) {
    Ok(text) => match serde_json::from_str::<Vec<tg_service_i18n::LanguageRegistryEntry>>(&text) {
      Ok(languages)
        if languages.iter().any(|entry| entry.code == "en_us") && languages.len() <= 64 =>
      {
        let mut codes = BTreeSet::new();
        let mut namespaces = BTreeMap::new();
        for entry in languages {
          if !entry
            .code
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
            || entry.code.is_empty()
            || !codes.insert(entry.code.clone())
          {
            report.add(
              Severity::Error,
              "language_registry",
              "assets",
              registry,
              "Invalid or repeated language code.",
            );
            continue;
          }
          let relative = format!("assets/language/{}/runtime", entry.code);
          namespaces.insert(entry.code, read_namespaces(root, &relative, report));
        }
        if let Some(fallback) = namespaces.remove("en_us") {
          for (language, translated) in namespaces {
            for (filename, baseline) in &fallback {
              let relative = format!("assets/language/{language}/runtime/{filename}");
              let matches = translated.get(filename).is_some_and(|messages| {
                baseline.keys().eq(messages.keys())
                  && baseline
                    .iter()
                    .all(|(key, text)| placeholders(text) == placeholders(&messages[key]))
              });
              if !matches
                && !report
                  .issues
                  .iter()
                  .any(|issue| issue.relative_path == relative)
              {
                report.add(Severity::Error, "translation_contract", "assets", &relative,
                  "Runtime translation keys or named placeholders differ from the English fallback.");
              }
            }
          }
        }
      }
      _ => report.add(
        Severity::Error,
        "language_registry",
        "assets",
        registry,
        "Invalid language registry or missing English fallback.",
      ),
    },
    Err(error)
      if !report
        .issues
        .iter()
        .any(|item| item.relative_path == registry) =>
    {
      report.io("assets", registry, &error)
    }
    Err(_) => {}
  }

  let font = "assets/fonts/mmo.ttf";
  match within(root, font).and_then(|path| {
    let file = File::open(path)?;
    let mut bytes = Vec::new();
    file.take(32 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > 32 * 1024 * 1024 {
      return Err(io::ErrorKind::InvalidData.into());
    }
    fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default())
      .map_err(|_| io::ErrorKind::InvalidData.into())
  }) {
    Ok(_) => {}
    Err(error) if !report.issues.iter().any(|item| item.relative_path == font) => {
      report.io("assets", font, &error)
    }
    Err(_) => {}
  }
}

fn placeholders(text: &str) -> BTreeMap<&str, usize> {
  let mut names = BTreeMap::new();
  for segment in text.split('{').skip(1) {
    if let Some((tag, _)) = segment.split_once('}')
      && let Some((kind, _)) = tag.split_once(':')
      && matches!(kind, "value" | "key" | "default_key")
    {
      *names.entry(tag).or_default() += 1;
    }
  }
  names
}

fn read_namespaces(
  root: &Path,
  directory: &str,
  report: &mut Report,
) -> BTreeMap<String, BTreeMap<String, String>> {
  let mut namespaces = BTreeMap::new();
  for path in entries(root, directory, report) {
    if !path.ends_with(".json") {
      continue;
    }
    let parsed = within(root, &path)
      .and_then(|file| read_small(&file, 1024 * 1024))
      .and_then(|text| {
        serde_json::from_str::<BTreeMap<String, String>>(&text).map_err(io::Error::other)
      });
    match parsed {
      Ok(messages) => {
        if let Some((_, filename)) = path.rsplit_once('/') {
          namespaces.insert(filename.to_owned(), messages);
        }
      }
      Err(error) => report.add(
        Severity::Error,
        "translation",
        "assets",
        &path,
        format!("Invalid runtime namespace: {}", error.kind()),
      ),
    }
  }
  namespaces
}

fn check_packages(root: &Path, report: &mut Report) {
  let mut packages = PackageService::new();
  for event in packages.inspect(
    root,
    if is_chinese(root) { "zh_cn" } else { "en_us" },
    "[Missing i18n Key: {value:missing_key}]",
  ) {
    match event {
      PackageEvent::Diagnostic {
        package_id,
        diagnostic,
      } => {
        let third_party = package_id.is_some_and(|id| id.source == PackageSource::Mod)
          || diagnostic.relative_package_path.starts_with("data/mod/");
        report.add(
          if third_party {
            Severity::Warning
          } else {
            Severity::Error
          },
          "package",
          "scripts",
          &diagnostic.relative_package_path,
          format!("{}: {}", diagnostic.field_path, diagnostic.reason),
        );
      }
      PackageEvent::PackageWarn {
        package_id,
        message,
      } => report.add(
        Severity::Warning,
        "package_warning",
        "scripts",
        &package_id.storage_key(),
        message.english_fallback,
      ),
      _ => {}
    }
  }
  if packages.scan_failed() {
    report.add(
      Severity::Error,
      "io",
      "scripts",
      "scripts",
      "Package scan did not produce a complete snapshot.",
    );
  }
  let mut aliases = BTreeSet::new();
  for package in packages.games().into_iter().chain(packages.screensavers()) {
    if let Some(command) = package.command() {
      if !tg_service_package::valid_package_command(command) {
        report.add(
          Severity::Warning,
          "legacy_command",
          "scripts",
          &package.id.storage_key(),
          "Shortcut is not usable. Select this package by its complete ID.",
        );
      } else if packages
        .command_candidates(package.package_type, command)
        .len()
        > 1
        && aliases.insert((package.package_type, command.to_ascii_lowercase()))
      {
        report.add(
          Severity::Warning,
          "ambiguous_command",
          "scripts",
          &package.id.storage_key(),
          format!("Shortcut {command:?} has multiple candidates."),
        );
      }
    }
  }
}

fn check_data(root: &Path, deep: bool, report: &mut Report) {
  macro_rules! profile {
    ($path:expr, $ty:ty) => {{
      let path = $path;
      let result = within(root, path).and_then(|file| read_small(&file, 16 * 1024 * 1024));
      match result {
        Ok(contents) => {
          if serde_json::from_str::<$ty>(&contents).is_err() {
            report.add(
              Severity::Error,
              "profile",
              "data",
              path,
              "Profile data failed validation.",
            );
          }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => report.io("data", path, &error),
      }
    }};
  }
  profile!(
    layout::PROFILE_PACKAGE_STATE_FILE,
    layout::PackageStateProfile
  );
  profile!(layout::PROFILE_GAME_SAVE_FILE, layout::GameSaveProfile);
  profile!(
    "data/profiles/key_bindings.json",
    layout::KeyBindingsProfile
  );
  profile!(
    "data/profiles/screenshot_profile.json",
    layout::ScreenshotProfile
  );
  profile!(
    "data/profiles/recording_profile.json",
    layout::RecordingProfile
  );
  profile!(
    "data/profiles/display_settings.json",
    layout::DisplaySettingsProfile
  );
  for (directory, screenshot) in [
    (layout::RECORDING_CACHE_DIR, false),
    (layout::SCREENSHOT_CACHE_DIR, true),
  ] {
    for path in entries(root, directory, report) {
      if !path.ends_with(".json") {
        continue;
      }
      let result = within(root, &path).and_then(|file| {
        if !file.is_file() {
          return Err(io::ErrorKind::InvalidData.into());
        }
        if screenshot {
          return Ok(
            tg_service_screenshot::ScreenshotService::read_json(&file)
              .is_some_and(|document| valid_screenshot(&document, deep)),
          );
        }
        let metadata = if deep {
          tg_service_recording::read_recording_playback(&file)
            .ok()
            .map(|playback| playback.metadata().clone())
        } else {
          tg_service_recording::load_recording_playback_metadata(&file)
        };
        let Some(metadata) = metadata else {
          return Ok(false);
        };
        if deep && let Some(audio) = metadata.audio {
          let valid = audio.path.canonicalize().is_ok_and(|candidate| {
            candidate.starts_with(root)
              && candidate.parent() == file.parent()
              && candidate.is_file()
              && File::open(candidate).is_ok_and(|mut audio| {
                let mut header = [0; 12];
                audio.read_exact(&mut header).is_ok()
                  && &header[0..4] == b"RIFF"
                  && &header[8..12] == b"WAVE"
              })
          });
          if !valid {
            report.add(
              Severity::Error,
              "recording_audio",
              "data",
              &path,
              "The recording audio companion is missing, unsafe, or invalid.",
            );
          }
        }
        Ok(true)
      });
      match result {
        Ok(true) => {}
        Ok(false) => report.add(
          Severity::Error,
          "media_structure",
          "data",
          &path,
          "Media record failed validation.",
        ),
        Err(error) => report.io("data", &path, &error),
      }
    }
  }
}

fn valid_screenshot(document: &serde_json::Value, deep: bool) -> bool {
  let size = |name: &str, key: &str| document.get(name)?.get(key)?.as_u64();
  let Some((width, height)) = size("selection", "width").zip(size("selection", "height")) else {
    return false;
  };
  let Some((x, y)) = size("selection", "x").zip(size("selection", "y")) else {
    return false;
  };
  if size("frame", "width").is_none_or(|bound| x.saturating_add(width) > bound)
    || size("frame", "height").is_none_or(|bound| y.saturating_add(height) > bound)
    || !document
      .get("timestamp")
      .is_some_and(serde_json::Value::is_string)
    || !document
      .get("plain_text")
      .is_some_and(serde_json::Value::is_string)
  {
    return false;
  }
  !deep
    || document
      .get("rich_text")
      .and_then(serde_json::Value::as_array)
      .is_some_and(|rows| {
        rows.len() as u64 == height
          && rows.iter().all(|row| {
            row.as_array().is_some_and(|cells| {
              cells.iter().all(|cell| {
                cell
                  .get("x")
                  .and_then(serde_json::Value::as_u64)
                  .is_some_and(|x| x < width)
                  && cell.get("text").is_some_and(serde_json::Value::is_string)
              })
            })
          })
      })
}

fn entries(root: &Path, folder: &str, report: &mut Report) -> Vec<String> {
  let directory = within(root, folder).and_then(fs::read_dir);
  let iter = match directory {
    Ok(iter) => iter,
    Err(error) if error.kind() == io::ErrorKind::NotFound && component(folder) == "data" => {
      return Vec::new();
    }
    Err(error) => {
      report.io(component(folder), folder, &error);
      return Vec::new();
    }
  };
  let mut results = Vec::new();
  for (index, entry) in iter.enumerate() {
    if index == FILE_LIMIT {
      report.add(
        Severity::Error,
        "io",
        component(folder),
        folder,
        "Directory exceeds the inspection limit.",
      );
      break;
    }
    match entry {
      Ok(entry) => results.push(format!("{folder}/{}", entry.file_name().to_string_lossy())),
      Err(error) => report.io(component(folder), folder, &error),
    }
  }
  results.sort_unstable();
  results
}
