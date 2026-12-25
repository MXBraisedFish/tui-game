//! Language availability checks and updates to translated log labels.

use super::embedded::EMBEDDED_LANGUAGE;
use super::namespaces::RUNTIME_NAMESPACES;
use super::registry::valid_language_code;
use super::runtime::read_namespace;
use super::{I18nService, LanguageInfo, embedded_namespace, load_language_registry};

use tg_service_log::{LogService, LogSource};
use tg_service_storage::StorageService;

impl I18nService {
  /// Refresh the log service's localized labels from the current language.
  ///
  /// # Errors
  ///
  /// Propagate the log service's error if translated label data cannot be applied.
  pub fn apply_log_translations(&self, log: &mut LogService) -> std::io::Result<()> {
    log.refresh_labels(
      |key| self.try_get_runtime_text("log", key).map(str::to_owned),
      self
        .runtime_namespace("log_info")
        .cloned()
        .unwrap_or_default(),
    )
  }

  /// Reload the deployed language registry into the translation service.
  pub fn refresh_language_registry(&mut self, storage: &StorageService, log: &mut LogService) {
    let registry = load_language_registry(storage, log);

    self.set_language_registry(registry);
  }

  /// Load the display metadata for a registered language package.
  ///
  /// # Arguments
  ///
  /// * `storage` - The deployment-relative storage service.
  /// * `log` - The service receiving diagnostic records.
  /// * `language_code` - The registered language code.
  pub fn load_language_package_info(
    &mut self,
    storage: &StorageService,
    log: &mut LogService,
    language_code: &str,
  ) -> bool {
    if self.language_registry().is_empty() {
      self.refresh_language_registry(storage, log);
    }
    if let Some(entry) = self
      .language_registry()
      .iter()
      .find(|entry| entry.code == language_code)
    {
      self.set_current_language_info(Some(LanguageInfo {
        code: entry.code.clone(),
        direction: entry.text_direction(),
      }));
      return true;
    }

    log.warn_operation_failed(
      LogSource::I18n,
      "load_language_package",
      language_code,
      "language package is unavailable",
    );
    self.set_current_language_info(None);
    false
  }

  /// Check for a registered package with at least one readable and valid runtime namespace.
  ///
  /// Registered default English remains available through the embedded resources.
  ///
  /// # Arguments
  ///
  /// * `storage` - The deployment-relative storage service.
  /// * `log` - The service receiving diagnostic records.
  /// * `language_code` - The registered language code.
  pub fn is_language_package_available(
    &self,
    storage: &StorageService,
    log: &mut LogService,
    language_code: &str,
  ) -> bool {
    if !self.is_registered_language(language_code) || !valid_language_code(language_code) {
      return false;
    }
    if storage.language_runtime_path(language_code).is_dir()
      && RUNTIME_NAMESPACES.iter().any(|&(name, kind)| {
        let path = storage.language_runtime_namespace_path(language_code, name);
        read_namespace(&path, kind).is_ok()
      })
    {
      return true;
    }
    let embedded = language_code == storage.default_language_code()
      && language_code == EMBEDDED_LANGUAGE
      && RUNTIME_NAMESPACES
        .iter()
        .all(|&(name, _)| embedded_namespace(name).is_some());
    log.warn_operation_failed(
      LogSource::I18n,
      "check_language_package",
      language_code,
      if embedded {
        "no usable runtime files, using embedded English"
      } else {
        "no usable runtime files"
      },
    );
    embedded
  }
}
