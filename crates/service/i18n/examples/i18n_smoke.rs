//! Exercise deployed language loading, preview, and embedded English without a host.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use tg_service_i18n::{I18nService, TextDirection, embedded_namespace};
use tg_service_log::LogService;
use tg_service_storage::StorageService;

fn main() {
  let nonce = SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .unwrap()
    .as_nanos();
  let root = std::env::temp_dir().join(format!("tg_i18n_smoke_{}_{nonce}", std::process::id()));
  fs::create_dir(&root).unwrap();
  let mut log = LogService::new();
  let storage = StorageService::new(root.clone(), &mut log).unwrap();
  let mut i18n = I18nService::new();
  i18n.refresh_language_registry(&storage, &mut log);
  assert!(i18n.is_language_package_available(&storage, &mut log, "en_us"));
  let fallback = i18n.load_runtime_language(&storage, &mut log, "en_us");
  assert_eq!(fallback.missing_namespaces, 34);
  assert_eq!(fallback.invalid_files, 0);
  assert!(fallback.used_embedded_fallback);
  assert_eq!(i18n.revision(), 1);
  assert_eq!(
    i18n.try_get_runtime_text("log", "log.level.warn"),
    Some("Warn")
  );
  i18n.apply_log_translations(&mut log).unwrap();

  fs::write(
    storage.language_registry_path(),
    r#"[
    {"code":"en_us","name":"English","direction":"ltr"},
    {"code":"demo","name":"Example","direction":"rtl"}
  ]"#,
  )
  .unwrap();
  for (code, content) in [
    ("demo", r#"{"home.continue":"f%<b>Demo</b>"}"#),
    ("en_us", r#"{"home.settings":"f%Disk settings"}"#),
  ] {
    fs::create_dir_all(storage.language_runtime_path(code)).unwrap();
    fs::write(
      storage.language_runtime_namespace_path(code, "home"),
      content,
    )
    .unwrap();
  }
  i18n.refresh_language_registry(&storage, &mut log);
  assert!(i18n.is_language_package_available(&storage, &mut log, "demo"));
  let preview = i18n.preview_namespace(&storage, "demo", "home");
  assert_eq!(preview["home.continue"], "f%<b>Demo</b>");
  assert_eq!(preview["home.settings"], "f%Disk settings");
  assert_eq!(preview["home.exit"], "f%Quit");
  assert_eq!(i18n.current_language_code(), "en_us");
  assert_eq!(i18n.revision(), 1);
  let report = i18n.load_runtime_language(&storage, &mut log, "demo");
  assert_eq!(report.missing_namespaces, 33);
  assert_eq!(
    report.missing_keys,
    embedded_namespace("home").unwrap().len() - 1
  );
  assert_eq!(report.invalid_files, 0);
  assert_eq!(i18n.runtime_namespace("home"), Some(&preview));
  assert_eq!(i18n.text_direction(), TextDirection::Rtl);
  assert_eq!(i18n.revision(), 2);

  i18n.load_embedded_fallback();
  assert_eq!(i18n.revision(), 3);
  assert_eq!(i18n.text_direction(), TextDirection::Ltr);
  let text = i18n.get_runtime_text("exit_warning", "exit_warning.exception.countdown");
  assert_eq!(text, "f%Exiting in {value:second} seconds");
  fs::remove_dir_all(&root).unwrap();
  println!("i18n ok: {report:?}, revision={}", i18n.revision());
}
