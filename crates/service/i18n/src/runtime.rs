//! Runtime support for the i18n service.

use std::collections::{HashMap, HashSet};
use std::fs;

use super::embedded;
use super::service::I18nService;
use tg_service_log::{LogService, LogSource};
use tg_service_storage::StorageService;

#[path = "namespaces.rs"]
mod namespaces;
use namespaces::RUNTIME_NAMESPACES;
impl I18nService {
  /// Load the selected language's runtime namespaces and apply fallback text where needed.
  ///
  /// # Arguments
  ///
  /// * `storage` - The deployment-relative storage service.
  /// * `log` - The service receiving diagnostic records.
  /// * `language_code` - The registered language code.
  pub fn load_runtime_language(
    &mut self,
    storage: &StorageService,
    log: &mut LogService,
    language_code: &str,
  ) {
    self.clear_runtime_texts();

    let loaded = self.load_namespaces_for(storage, log, language_code);
    if !loaded.is_empty() {
      self.fill_missing_runtime_texts(storage, log, language_code);
      self.set_current_language(language_code);
      return;
    }

    let fallback = storage.default_language_code();
    if language_code != fallback {
      let loaded = self.load_namespaces_for(storage, log, fallback);
      if !loaded.is_empty() {
        self.fill_missing_runtime_texts(storage, log, fallback);
        self.set_current_language(fallback);
        return;
      }
    }

    log.warn_message(
      LogSource::I18n,
      tg_service_log::HostLogMessage::new(
        "log_info.fallback.activated",
        "{domain} entered fallback mode: {reason}",
      )
      .param("domain", "i18n")
      .param("reason", "disk language resources are unavailable"),
    );
    self.load_embedded_fallback();

    if self.is_runtime_empty() {
      log.error_operation_failed(
        LogSource::I18n,
        "load_embedded_language",
        fallback,
        "embedded language fallback is empty",
      );
    }

    self.set_current_language(fallback);
  }

  /// Populate runtime namespaces from the compiled English translation set.
  pub fn load_embedded_fallback(&mut self) {
    self.clear_runtime_texts();
    for namespace in RUNTIME_NAMESPACES {
      let mut map = HashMap::new();
      if embedded::fill_embedded_namespace(namespace, &mut map) {
        self.insert_runtime_namespace(*namespace, map);
      }
    }
  }

  fn load_namespaces_for(
    &mut self,
    storage: &StorageService,
    log: &mut LogService,
    language_code: &str,
  ) -> HashSet<&'static str> {
    let mut loaded = HashSet::new();

    for &namespace in RUNTIME_NAMESPACES {
      if let Some(texts) = Self::load_namespace_file(storage, log, language_code, namespace) {
        self.insert_runtime_namespace(namespace, texts);
        loaded.insert(namespace);
      }
    }

    loaded
  }

  fn fill_missing_runtime_texts(
    &mut self,
    storage: &StorageService,
    log: &mut LogService,
    language_code: &str,
  ) {
    let fallback = storage.default_language_code();

    for &namespace in RUNTIME_NAMESPACES {
      if language_code != fallback
        && let Some(texts) = Self::load_namespace_file(storage, log, fallback, namespace)
      {
        self.merge_runtime_namespace(namespace, texts);
      }

      let mut map = HashMap::new();
      if embedded::fill_embedded_namespace(namespace, &mut map) {
        self.merge_runtime_namespace(namespace, map);
      }
    }
  }

  fn load_namespace_file(
    storage: &StorageService,
    _log: &mut LogService,
    language_code: &str,
    namespace: &str,
  ) -> Option<HashMap<String, String>> {
    let path = storage.language_runtime_namespace_path(language_code, namespace);

    let content = match fs::read_to_string(&path) {
      Ok(c) => c,
      Err(_) => return None,
    };

    serde_json::from_str::<HashMap<String, String>>(&content).ok()
  }
}

#[cfg(test)]
#[path = "../validation.rs"]
mod validation;
#[test]
fn official_resources_match_embedded_fallback() {
  use std::collections::BTreeSet;
  let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/language");
  let expected = RUNTIME_NAMESPACES
    .iter()
    .copied()
    .map(String::from)
    .collect::<BTreeSet<_>>();
  for lang in ["zh_cn", "en_us"] {
    let names = fs::read_dir(root.join(lang).join("runtime"))
      .unwrap()
      .map(|entry| entry.unwrap().path())
      .filter(|p| p.extension().is_some_and(|e| e == "json"))
      .map(|p| p.file_stem().unwrap().to_string_lossy().to_string())
      .collect::<BTreeSet<_>>();
    assert_eq!(names, expected);
  }
  fn variables(value: &str) -> Vec<&str> {
    let mut names = value
      .split('{')
      .skip(1)
      .filter_map(|v| v.split_once('}').map(|p| p.0))
      .collect::<Vec<_>>();
    names.sort();
    names
  }
  let mut service = I18nService::new();
  service.load_embedded_fallback();
  for name in expected {
    let read = |lang: &str| {
      validation::parse(
        &fs::read_to_string(root.join(lang).join("runtime").join(format!("{name}.json"))).unwrap(),
      )
      .unwrap()
    };
    let en = read("en_us");
    let zh = read("zh_cn");
    assert!(en.keys().eq(zh.keys()), "{name}");
    for (key, text) in en {
      assert_eq!(variables(&text), variables(&zh[&key]), "{key}");
      assert_eq!(service.get_runtime_text(&name, &key), text, "{key}");
    }
  }
  assert!(validation::parse(r#"{"x":"a","x":"b"}"#).is_err());
}
