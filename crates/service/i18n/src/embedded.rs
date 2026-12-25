//! Compiled English strings used when deployed translations are unavailable.

use std::collections::HashMap;

pub(crate) const EMBEDDED_LANGUAGE: &str = "en_us";

/// Borrow the compiled English entries for a known runtime namespace without allocating.
///
/// # Examples
///
/// ```rust
/// use tg_service_i18n::embedded_namespace;
///
/// let home = embedded_namespace("home").unwrap();
/// assert!(home.contains(&("home.continue", "f%Continue")));
/// assert!(embedded_namespace("unknown").is_none());
/// ```
pub fn embedded_namespace(ns: &str) -> Option<&'static [(&'static str, &'static str)]> {
  include!(concat!(env!("OUT_DIR"), "/embedded_en_us.rs"))
}

/// Fill missing runtime translation keys from the compiled English namespace.
pub fn fill_embedded_namespace(ns: &str, map: &mut HashMap<String, String>) -> bool {
  let Some(entries) = embedded_namespace(ns) else {
    return false;
  };
  for &(key, value) in entries {
    if !map.contains_key(key) {
      map.insert(key.to_owned(), value.to_owned());
    }
  }
  true
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn embedded_english_covers_runtime_namespaces_and_rejects_unknown_ones() {
    let mut map = HashMap::from([(
      "exit_warning.exception.tip".to_owned(),
      "f%Custom".to_owned(),
    )]);
    assert!(fill_embedded_namespace("exit_warning", &mut map));
    assert_eq!(map["exit_warning.exception.tip"], "f%Custom");
    assert_eq!(map.len(), embedded_namespace("exit_warning").unwrap().len());
    let mut unknown = HashMap::new();
    assert!(!fill_embedded_namespace("no_such_namespace", &mut unknown));
    assert!(unknown.is_empty());
  }
}
