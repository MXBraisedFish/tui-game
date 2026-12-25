//! Exercise deployment loading, fallback diagnostics, and language switching on disk.

use std::collections::HashMap;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use tg_service_log::{HostLogMessage, LogLevel, LogService, LogSource};
use tg_service_storage::StorageService;

use crate::namespaces::RUNTIME_NAMESPACES;
use crate::{
  I18nService, LanguageLoadReport, TextDirection, embedded_namespace, load_language_registry,
};

const REGISTRY: &str = r#"[
  {"code":"en_us","name":"English","direction":"ltr"},
  {"code":"custom","name":"Custom","direction":" RTL "}
]"#;

struct Deployment(StorageService);

impl Deployment {
  fn new(name: &str) -> Self {
    let nonce = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos();
    let root = std::env::temp_dir().join(format!("tg_i18n_{name}_{}_{nonce}", std::process::id()));
    fs::create_dir(&root).unwrap();
    Self(StorageService::new(root, &mut LogService::new()).unwrap())
  }

  fn write(&self, code: &str, namespace: &str, content: &str) {
    fs::create_dir_all(self.0.language_runtime_path(code)).unwrap();
    fs::write(
      self.0.language_runtime_namespace_path(code, namespace),
      content,
    )
    .unwrap();
  }

  fn write_complete_language(&self, code: &str) {
    for &(name, _) in RUNTIME_NAMESPACES {
      let map: HashMap<_, _> = embedded_namespace(name).unwrap().iter().copied().collect();
      self.write(code, name, &serde_json::to_string(&map).unwrap());
    }
  }
}

impl Drop for Deployment {
  fn drop(&mut self) {
    fs::remove_dir_all(self.0.root_dir()).unwrap();
  }
}

#[test]
fn registry_defaults_are_usable_and_damaged_files_stay_untouched() {
  let deployment = Deployment::new("registry");
  let storage = &deployment.0;
  let mut log = LogService::new();
  log.activate_embedded_english().unwrap();
  let path = storage.language_registry_path();
  let initial = load_language_registry(storage, &mut log);
  assert!(log.is_empty());
  assert_eq!(initial.len(), 1);
  assert_eq!(initial[0].code, storage.default_language_code());
  fs::remove_file(&path).unwrap();
  for content in [
    None,
    Some("{}"),
    Some("["),
    Some("[]"),
    Some(r#"[{"code":"..","name":"test","direction":"ltr"}]"#),
  ] {
    if let Some(text) = content {
      fs::write(&path, text).unwrap();
    }
    let entries = load_language_registry(storage, &mut log);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].code, "en_us");
    assert_eq!(entries[0].name, "English");
    assert_eq!(entries[0].direction, "ltr");
    assert_eq!(fs::read_to_string(&path).ok().as_deref(), content);
    assert!(
      log
        .drain()
        .iter()
        .any(|e| e.source == LogSource::I18n && e.level == LogLevel::Warn)
    );
  }
  fs::write(path, REGISTRY.replace(" RTL ", "sideways")).unwrap();
  let entries = load_language_registry(storage, &mut log);
  assert_eq!(entries[1].direction, "sideways");
  assert_eq!(entries[1].text_direction(), TextDirection::Ltr);
  assert!(log.entries().iter().any(|e| e.message.contains("sideways")));
}

#[test]
fn availability_requires_registration_and_a_usable_namespace_unless_embedded() {
  let deployment = Deployment::new("available");
  let storage = &deployment.0;
  let mut service = I18nService::new();
  let mut log = LogService::new();
  log.activate_embedded_english().unwrap();
  fs::write(storage.language_registry_path(), REGISTRY).unwrap();
  service.refresh_language_registry(storage, &mut log);
  assert!(service.is_language_package_available(storage, &mut log, "en_us"));
  assert!(
    log
      .entries()
      .back()
      .unwrap()
      .message
      .contains("embedded English")
  );
  assert!(!service.is_language_package_available(storage, &mut log, "custom"));
  deployment.write("unlisted", "home", r#"{"home.continue":"Continue"}"#);
  assert!(!service.is_language_package_available(storage, &mut log, "unlisted"));
  deployment.write("custom", "unknown", r#"{"a":"b"}"#);
  deployment.write("custom", "log", r#"{"log.level.info":"f%Invalid"}"#);
  for invalid in ["{}", "{", r#"{"x":"y","x":"z"}"#, r#"{"x":"f%<b>Open"}"#] {
    deployment.write("custom", "home", invalid);
    assert!(!service.is_language_package_available(storage, &mut log, "custom"));
  }
  deployment.write("custom", "home", r#"{"home.continue":"Continue"}"#);
  assert!(service.is_language_package_available(storage, &mut log, "custom"));
  assert_eq!(service.revision(), 0);
}

#[test]
fn fallback_merge_fills_only_missing_keys_and_preview_does_not_switch() {
  let deployment = Deployment::new("merge");
  let storage = &deployment.0;
  fs::write(storage.language_registry_path(), REGISTRY).unwrap();
  // The map has as many entries as the compiled namespace, but three are unrelated.
  deployment.write(
    "custom",
    "exit_warning",
    r#"{
    "exit_warning.exception.tip":"Custom", "extra1":"a", "extra2":"b", "extra3":"c"
  }"#,
  );
  deployment.write(
    "en_us",
    "exit_warning",
    r#"{
    "exit_warning.exception.tip":"English", "exit_warning.title.exception":"f%Disk"
  }"#,
  );
  deployment.write("custom", "home", r#"{"x":"a","x":"b"}"#);
  deployment.write("custom", "log_info", r#"{"x":"f%Invalid"}"#);
  let mut log = LogService::new();
  let mut service = I18nService::new();
  service.load_embedded_fallback();
  let preview = service.preview_namespace(storage, "custom", "exit_warning");
  assert_eq!(preview["exit_warning.exception.tip"], "Custom");
  assert_eq!(preview["exit_warning.title.exception"], "f%Disk");
  assert_eq!(
    preview["exit_warning.exception.countdown"],
    "f%Exiting in {value:second} seconds"
  );
  assert_eq!(preview["extra1"], "a");
  assert!(
    service
      .preview_namespace(storage, "custom", "unknown")
      .is_empty()
  );
  assert_eq!(service.current_language_code(), "en_us");
  assert_eq!(service.revision(), 1);
  assert_eq!(service.text_direction(), TextDirection::Ltr);
  assert_ne!(service.runtime_namespace("exit_warning"), Some(&preview));

  let report = service.load_runtime_language(storage, &mut log, "custom");
  assert_eq!(
    report,
    LanguageLoadReport {
      requested_language: "custom".into(),
      effective_language: "custom".into(),
      missing_namespaces: 33,
      missing_keys: 3,
      invalid_files: 2,
      used_embedded_fallback: true,
    }
  );
  assert_eq!(service.runtime_namespace("exit_warning"), Some(&preview));
  assert_eq!(service.current_language_info().unwrap().code, "custom");
  assert_eq!(service.text_direction(), TextDirection::Rtl);
  assert_eq!(service.revision(), 2);
  service.apply_log_translations(&mut log).unwrap();
  assert!(
    log
      .entries()
      .iter()
      .any(|e| e.message.contains("home.json") && e.message.contains("duplicate translation"))
  );
  assert!(
    log
      .entries()
      .iter()
      .any(|e| e.message.contains("log_info.json") && e.message.contains("unexpected f%"))
  );
  service.load_embedded_fallback();
  assert_eq!(service.revision(), 3);
  assert_eq!(service.text_direction(), TextDirection::Ltr);
  assert_eq!(service.current_language_info().unwrap().code, "en_us");
}

#[test]
fn complete_targets_skip_the_default_disk_and_reloads_advance_once() {
  let deployment = Deployment::new("lazy");
  let storage = &deployment.0;
  fs::write(storage.language_registry_path(), REGISTRY).unwrap();
  deployment.write_complete_language("custom");
  deployment.write("en_us", "home", "invalid JSON");
  let mut service = I18nService::new();
  let mut log = LogService::new();
  log.activate_embedded_english().unwrap();
  for revision in 1..=2 {
    let report = service.load_runtime_language(storage, &mut log, "custom");
    assert_eq!(
      report,
      LanguageLoadReport {
        requested_language: "custom".into(),
        effective_language: "custom".into(),
        ..LanguageLoadReport::default()
      }
    );
    assert_eq!(service.revision(), revision);
    assert_eq!(service.text_direction(), TextDirection::Rtl);
    assert!(log.is_empty());
  }
  deployment.write("custom", "home", r#"{"home.continue":"Custom"}"#);
  let report = service.load_runtime_language(storage, &mut log, "custom");
  assert_eq!(report.invalid_files, 1);
  assert_eq!(report.missing_namespaces, 0);
  assert_eq!(
    report.missing_keys,
    embedded_namespace("home").unwrap().len() - 1
  );
  assert!(report.used_embedded_fallback);
  assert_eq!(
    service.try_get_runtime_text("home", "home.continue"),
    Some("Custom")
  );
  assert_eq!(service.revision(), 3);
}

#[test]
fn missing_target_uses_default_disk_before_embedded_and_never_retries_the_same_file() {
  let deployment = Deployment::new("default");
  let storage = &deployment.0;
  deployment.write_complete_language("en_us");
  deployment.write(
    "en_us",
    "language_loading",
    r#"{"language_loading.tip":"Disk English"}"#,
  );
  let mut service = I18nService::new();
  let mut log = LogService::new();
  let report = service.load_runtime_language(storage, &mut log, "absent");
  assert_eq!(report.requested_language, "absent");
  assert_eq!(report.effective_language, "en_us");
  assert_eq!(report.missing_namespaces, 34);
  assert_eq!(report.missing_keys, 0);
  assert_eq!(report.invalid_files, 0);
  assert!(!report.used_embedded_fallback);
  assert_eq!(service.current_language_info().unwrap().code, "en_us");
  assert_eq!(
    service.try_get_runtime_text("language_loading", "language_loading.tip"),
    Some("Disk English")
  );
  fs::write(
    storage.language_runtime_namespace_path("en_us", "language_loading"),
    [0xff],
  )
  .unwrap();
  let report = service.load_runtime_language(storage, &mut log, "en_us");
  assert_eq!(report.invalid_files, 1);
  assert_eq!(report.missing_namespaces, 1);
  assert_eq!(report.missing_keys, 0);
  assert!(report.used_embedded_fallback);
  assert_eq!(service.revision(), 2);
  assert_eq!(
    service.runtime_namespace("language_loading"),
    Some(&service.preview_namespace(storage, "en_us", "language_loading"))
  );
}

#[test]
fn log_labels_do_not_depend_on_the_missing_ui_template() {
  let deployment = Deployment::new("logs");
  let path = deployment.0.root_dir().join("labels.log");
  let mut log = LogService::new();
  log.set_output_path(path.clone()).unwrap();
  let mut service = I18nService::new();
  service.insert_runtime_namespace(
    "language_warning",
    HashMap::from([(
      "language_warning.missing".into(),
      "{value:missing_key}".into(),
    )]),
  );
  service.insert_runtime_namespace(
    "log",
    HashMap::from([("log.service.i18n".into(), "log.service.i18n".into())]),
  );
  service.insert_runtime_namespace(
    "log_info",
    HashMap::from([("message".into(), "Translated".into())]),
  );
  log.info_message(LogSource::I18n, HostLogMessage::new("message", "Default"));
  service.apply_log_translations(&mut log).unwrap();
  let output = fs::read_to_string(path).unwrap();
  assert!(output.contains("[log.service.i18n]"));
  assert!(output.contains("[INFO] Translated"));
}
