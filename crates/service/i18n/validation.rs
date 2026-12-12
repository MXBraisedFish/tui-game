//! Parse a flat namespace without silently overwriting duplicate translations.
use serde::Deserializer;
use serde::de::{Error, MapAccess, Visitor};
use std::collections::BTreeMap;

struct Namespace;
impl<'de> Visitor<'de> for Namespace {
  type Value = BTreeMap<String, String>;
  fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str("non-empty translation map")
  }
  fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
    let mut values = BTreeMap::new();
    while let Some((key, value)) = map.next_entry::<String, String>()? {
      if key.trim().is_empty()
        || value.trim().is_empty()
        || values.insert(key.clone(), value).is_some()
      {
        return Err(M::Error::custom(format!(
          "empty or duplicate translation: {key}"
        )));
      }
    }
    if values.is_empty() {
      return Err(M::Error::custom("empty namespace"));
    }
    Ok(values)
  }
}
pub fn parse(content: &str) -> serde_json::Result<BTreeMap<String, String>> {
  let mut decoder = serde_json::Deserializer::from_str(content);
  let result = decoder.deserialize_map(Namespace)?;
  decoder.end()?;
  Ok(result)
}
