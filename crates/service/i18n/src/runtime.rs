//! Load runtime namespaces with per-key disk and embedded fallback.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;

use tg_service_log::{HostLogMessage, LogService, LogSource};
use tg_service_storage::StorageService;

use crate::embedded::{EMBEDDED_LANGUAGE, embedded_namespace, fill_embedded_namespace};
use crate::namespaces::{NamespaceKind, RUNTIME_NAMESPACES};
use crate::registry::valid_language_code;
use crate::{I18nService, validation};

/// The outcome of loading one runtime language, before and after fallback.
///
/// # Fields
///
/// * `requested_language` - The language requested by the caller.
/// * `effective_language` - The active language after resolving the request.
/// * `missing_namespaces` - Requested namespaces with no usable translation map.
/// * `missing_keys` - Missing expected keys in usable requested maps only.
/// * `invalid_files` - Read, parse, or validation failures across both disk tiers, excluding absent files.
/// * `used_embedded_fallback` - Whether compiled English supplied at least one translation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LanguageLoadReport {
  /// The language requested by the caller.
  pub requested_language: String,
  /// The requested code if any of its namespaces loaded, otherwise the default code.
  pub effective_language: String,
  /// The number of missing or unusable requested namespaces.
  pub missing_namespaces: usize,
  /// The number of expected keys absent from successfully loaded requested namespaces.
  pub missing_keys: usize,
  /// The number of failed disk reads or invalid documents, excluding missing files.
  pub invalid_files: usize,
  /// Whether any translation came from the embedded English table.
  pub used_embedded_fallback: bool,
}

impl I18nService {
  /// Load runtime translations and publish the effective language, direction and revision together.
  ///
  /// Complete namespaces never read a second file. Missing keys use the default language on
  /// disk first, followed by the compiled English table.
  ///
  /// # Arguments
  ///
  /// * `storage` - The deployment-relative storage service.
  /// * `log` - The service receiving diagnostics for failed reads and invalid resources.
  /// * `language_code` - The requested language package directory name.
  pub fn load_runtime_language(
    &mut self,
    storage: &StorageService,
    log: &mut LogService,
    language_code: &str,
  ) -> LanguageLoadReport {
    if self.language_registry().is_empty() {
      self.refresh_language_registry(storage, log);
    }
    let mut report = LanguageLoadReport {
      requested_language: language_code.to_owned(),
      ..LanguageLoadReport::default()
    };
    if !valid_language_code(language_code) {
      log.warn_operation_failed(
        LogSource::I18n,
        "load_runtime_language",
        language_code,
        "invalid language code",
      );
    }
    self.clear_runtime_texts();
    for &(name, kind) in RUNTIME_NAMESPACES {
      let texts = resolve_namespace(storage, language_code, name, kind, Some(log), &mut report);
      self.insert_runtime_namespace(name, texts);
    }
    if report.used_embedded_fallback {
      log.warn_message(
        LogSource::I18n,
        HostLogMessage::new(
          "log_info.fallback.activated",
          "{domain} entered fallback mode: {reason}",
        )
        .param("domain", "i18n")
        .param(
          "reason",
          "disk translations are incomplete, using embedded English",
        ),
      );
    }
    let effective = if report.missing_namespaces == RUNTIME_NAMESPACES.len() {
      storage.default_language_code()
    } else {
      language_code
    };
    self.set_current_language(effective);
    report.effective_language = effective.to_owned();
    report
  }

  /// Preview one runtime namespace using the same fallback order as a full load.
  ///
  /// Unknown namespaces return an empty map. The active language and revision stay unchanged.
  ///
  /// # Arguments
  ///
  /// * `storage` - The deployment-relative storage service.
  /// * `language_code` - The language to preview.
  /// * `namespace` - The runtime namespace to resolve.
  pub fn preview_namespace(
    &self,
    storage: &StorageService,
    language_code: &str,
    namespace: &str,
  ) -> HashMap<String, String> {
    let Some(&(_, kind)) = RUNTIME_NAMESPACES
      .iter()
      .find(|&&(name, _)| name == namespace)
    else {
      return HashMap::new();
    };
    resolve_namespace(
      storage,
      language_code,
      namespace,
      kind,
      None,
      &mut LanguageLoadReport::default(),
    )
  }

  /// Activate the compiled English translations without consulting deployment files.
  pub fn load_embedded_fallback(&mut self) {
    self.clear_runtime_texts();
    for &(name, _) in RUNTIME_NAMESPACES {
      let mut texts = HashMap::new();
      fill_embedded_namespace(name, &mut texts);
      self.insert_runtime_namespace(name, texts);
    }
    self.set_current_language(EMBEDDED_LANGUAGE);
  }
}

pub(super) fn read_namespace(
  path: &Path,
  kind: NamespaceKind,
) -> io::Result<HashMap<String, String>> {
  let content = fs::read_to_string(path)?;
  validation::parse(&content, kind, false)
    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn resolve_namespace(
  storage: &StorageService,
  language_code: &str,
  name: &str,
  kind: NamespaceKind,
  mut log: Option<&mut LogService>,
  report: &mut LanguageLoadReport,
) -> HashMap<String, String> {
  let mut read = |code: &str| {
    let path = storage.language_runtime_namespace_path(code, name);
    match read_namespace(&path, kind) {
      Ok(texts) => Some(texts),
      Err(error) => {
        if error.kind() != io::ErrorKind::NotFound {
          report.invalid_files += 1;
        }
        if let Some(log) = log.as_deref_mut() {
          log.warn_operation_failed(
            LogSource::I18n,
            "load_runtime_namespace",
            path.display().to_string(),
            error.to_string(),
          );
        }
        None
      }
    }
  };
  let mut texts = if valid_language_code(language_code)
    && let Some(texts) = read(language_code)
  {
    let expected = embedded_namespace(name).expect("all runtime namespaces are compiled");
    let missing = expected
      .iter()
      .filter(|(key, _)| !texts.contains_key(*key))
      .count();
    if missing == 0 {
      return texts;
    }
    report.missing_keys += missing;
    texts
  } else {
    report.missing_namespaces += 1;
    HashMap::new()
  };
  let fallback = storage.default_language_code();
  if language_code != fallback
    && let Some(defaults) = read(fallback)
  {
    if texts.is_empty() {
      texts = defaults;
    } else {
      for (key, value) in defaults {
        texts.entry(key).or_insert(value);
      }
    }
  }
  let disk_keys = texts.len();
  fill_embedded_namespace(name, &mut texts);
  report.used_embedded_fallback |= texts.len() > disk_keys;
  texts
}

#[test]
fn official_resources_match_embedded_fallback() {
  use std::collections::BTreeSet;

  fn variables(text: &str) -> Vec<&str> {
    let mut vars = text
      .split('{')
      .skip(1)
      .map(|part| part.split_once('}').expect("closed placeholder").0)
      .collect::<Vec<_>>();
    vars.sort_unstable();
    vars
  }

  let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/language");
  let expected: BTreeSet<_> = RUNTIME_NAMESPACES
    .iter()
    .map(|&(name, _)| name.to_owned())
    .collect();
  assert_eq!(expected.len(), 34);
  assert_eq!(expected.len(), RUNTIME_NAMESPACES.len());
  for lang in ["zh_cn", "en_us"] {
    let names = fs::read_dir(root.join(lang).join("runtime"))
      .unwrap()
      .map(|entry| entry.unwrap().path())
      .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
      .map(|path| path.file_stem().unwrap().to_str().unwrap().to_owned())
      .collect::<BTreeSet<_>>();
    assert_eq!(names, expected, "{lang}");
  }
  let check_pair = |relative: &str, kind| {
    let read = |lang: &str| {
      let path = root.join(lang).join(relative);
      let content = fs::read_to_string(&path).unwrap();
      validation::parse(&content, kind, true)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    };
    let en = read("en_us");
    let zh = read("zh_cn");
    assert_eq!(
      en.keys().collect::<BTreeSet<_>>(),
      zh.keys().collect::<BTreeSet<_>>(),
      "{relative}"
    );
    for (key, text) in &en {
      assert_eq!(variables(text), variables(&zh[key]), "{relative}: {key}");
    }
    en
  };
  let mut service = I18nService::new();
  service.load_embedded_fallback();
  let mut keys = BTreeSet::new();
  for &(name, kind) in RUNTIME_NAMESPACES {
    assert_eq!(
      kind == NamespaceKind::PlainText,
      matches!(name, "log" | "log_info")
    );
    let en = check_pair(&format!("runtime/{name}.json"), kind);
    let embedded = embedded_namespace(name).unwrap();
    assert_eq!(embedded.len(), en.len(), "{name}");
    for &(key, value) in embedded {
      assert!(key.starts_with(&format!("{name}.")), "{key}");
      assert_eq!(en[key], value, "{name}: {key}");
    }
    assert_eq!(service.runtime_namespace(name), Some(&en), "{name}");
    keys.extend(en.into_keys());
  }
  let focus: Vec<_> = keys
    .iter()
    .filter(|key| key.ends_with(".action.focus"))
    .collect();
  assert_eq!(focus, ["home.action.focus"]);
  for key in [
    "home.continue",
    "storage_management_clear.cache",
    "storage_management_clear.log",
    "storage_management_clear.mod",
    "storage_management_clear.profile",
    "storage_management_clear.data",
  ] {
    assert!(keys.contains(key), "{key}");
  }
  let placeholders: &[(&str, &[&str])] = &[
    (
      "language.action.select",
      &[
        "key:language.focus_down",
        "key:language.focus_left",
        "key:language.focus_right",
        "key:language.focus_up",
      ],
    ),
    (
      "mods.action.select",
      &["key:mods.focus_down", "key:mods.focus_up"],
    ),
    ("mods.action.confirm", &["key:mods.confirm"]),
    ("mods.action.back", &["key:mods.back"]),
    ("cover_continue.start", &["key:cover_continue.start"]),
    ("cover_continue.back", &["key:cover_continue.back"]),
    ("toolbar.system_info.cpu", &["value:cpu"]),
    ("toolbar.system_info.mem", &["value:mem"]),
    ("toolbar.system_info.net.upload", &["value:upload"]),
    ("toolbar.system_info.net.download", &["value:download"]),
    ("toolbar.system_info.fps", &["value:fps"]),
  ];
  for &(key, expected) in placeholders {
    let (name, _) = key.split_once('.').unwrap();
    let text = service.try_get_runtime_text(name, key).unwrap();
    assert_eq!(variables(text), expected, "{key}");
  }
  let command = check_pair("command/build_pack.json", NamespaceKind::PlainText);
  assert!(command.contains_key("build_pack.build.failed"));
  assert!(!command.contains_key("build_pack.build.faild"));
}
