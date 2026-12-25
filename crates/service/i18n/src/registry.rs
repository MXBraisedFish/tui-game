//! Read and validate the deployed registry of selectable languages.

use std::fs;

use serde::Deserialize;
use tg_service_log::{LogService, LogSource};
use tg_service_storage::StorageService;

use crate::TextDirection;
use crate::embedded::EMBEDDED_LANGUAGE;

/// A registered language and the metadata required to locate its resources.
///
/// # Fields
///
/// * `code` - The language package directory name.
/// * `name` - The display name in the language selector.
/// * `direction` - The writing direction token as stored on disk.
#[derive(Clone, Debug, Deserialize)]
pub struct LanguageRegistryEntry {
  /// The language package directory name.
  pub code: String,
  /// The display name in the language selector.
  pub name: String,
  /// The original direction token, normally `ltr` or `rtl`.
  pub direction: String,
}

impl LanguageRegistryEntry {
  /// Parse the writing direction, using left-to-right for an unknown token.
  pub fn text_direction(&self) -> TextDirection {
    TextDirection::parse(&self.direction).unwrap_or(TextDirection::Ltr)
  }
}

pub(crate) fn valid_language_code(code: &str) -> bool {
  !code.trim().is_empty() && !matches!(code, "." | "..") && !code.contains(['/', '\\', ':', '\0'])
}

/// Read selectable languages, falling back to English if no registry entries are usable.
pub fn load_language_registry(
  storage: &StorageService,
  log: &mut LogService,
) -> Vec<LanguageRegistryEntry> {
  let path = storage.language_registry_path();
  let result = fs::read_to_string(&path)
    .map_err(|error| ("read_language_registry", error.to_string()))
    .and_then(|content| {
      serde_json::from_str::<Vec<LanguageRegistryEntry>>(&content)
        .map_err(|error| ("parse_language_registry", error.to_string()))
    });
  let (operation, error) = match result {
    Ok(mut entries) => {
      entries.retain(|entry| {
        if !valid_language_code(&entry.code) || entry.name.trim().is_empty() {
          log.warn_operation_failed(
            LogSource::I18n,
            "parse_language_registry",
            &entry.code,
            "invalid language code or empty display name",
          );
          return false;
        }
        if TextDirection::parse(&entry.direction).is_none() {
          log.warn_operation_failed(
            LogSource::I18n,
            "parse_language_direction",
            &entry.code,
            format!("unknown direction {:?}, using ltr", entry.direction),
          );
        }
        true
      });
      if !entries.is_empty() {
        return entries;
      }
      (
        "parse_language_registry",
        "empty language registry".to_owned(),
      )
    }
    Err(error) => error,
  };
  log.warn_operation_failed(
    LogSource::I18n,
    operation,
    path.display().to_string(),
    format!("{error}, using embedded English registry"),
  );
  vec![LanguageRegistryEntry {
    code: EMBEDDED_LANGUAGE.to_owned(),
    name: "English".to_owned(),
    direction: TextDirection::Ltr.as_str().to_owned(),
  }]
}
