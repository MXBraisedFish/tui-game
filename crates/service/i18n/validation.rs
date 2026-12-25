//! Validate translation maps for both the asset compiler and runtime loader.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use serde::Deserializer;
use serde::de::{Error, MapAccess, Visitor};

use crate::namespaces::NamespaceKind;

struct Namespace {
  kind: NamespaceKind,
  require_ui_prefix: bool,
}

impl<'de> Visitor<'de> for Namespace {
  type Value = HashMap<String, String>;

  fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str("non-empty translation map")
  }

  fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
    let mut values = HashMap::new();
    while let Some((key, value)) = map.next_entry::<String, String>()? {
      if key.trim().is_empty() || value.trim().is_empty() {
        return Err(M::Error::custom(format!("empty translation: {key}")));
      }
      match (self.kind, value.strip_prefix("f%")) {
        (NamespaceKind::PlainText, Some(_)) => {
          return Err(M::Error::custom(format!("unexpected f% prefix: {key}")));
        }
        (NamespaceKind::UiRich, None) if self.require_ui_prefix => {
          return Err(M::Error::custom(format!("missing f% prefix: {key}")));
        }
        (NamespaceKind::UiRich, Some(body)) => {
          if body.trim().is_empty() || body.starts_with("f%") {
            return Err(M::Error::custom(format!(
              "empty or repeated f% prefix: {key}"
            )));
          }
          validate_rich_tags(body).map_err(|error| M::Error::custom(format!("{key}: {error}")))?;
        }
        _ => {}
      }
      match values.entry(key) {
        Entry::Vacant(slot) => {
          slot.insert(value);
        }
        Entry::Occupied(slot) => {
          return Err(M::Error::custom(format!(
            "duplicate translation: {}",
            slot.key()
          )));
        }
      }
    }
    if values.is_empty() {
      return Err(M::Error::custom("empty namespace"));
    }
    Ok(values)
  }
}

/// Decode a complete JSON object, rejecting duplicate keys and invalid markup.
///
/// # Arguments
///
/// * `content` - UTF-8 JSON source for a single namespace.
/// * `kind` - Presentation rules for the namespace.
/// * `require_ui_prefix` - Require explicit rich text in official UI resources.
///
/// # Errors
///
/// Return the JSON or translation validation error with the offending key when available.
pub(crate) fn parse(
  content: &str,
  kind: NamespaceKind,
  require_ui_prefix: bool,
) -> serde_json::Result<HashMap<String, String>> {
  let mut decoder = serde_json::Deserializer::from_str(content);
  let result = decoder.deserialize_map(Namespace {
    kind,
    require_ui_prefix,
  })?;
  decoder.end()?;
  Ok(result)
}

// Check structural balance only. Color interpretation belongs to the rich text renderer.
fn validate_rich_tags(text: &str) -> Result<(), String> {
  if !text.contains('<') {
    return Ok(());
  }
  let mut open = Vec::new();
  let mut chars = text.char_indices();
  while let Some((offset, ch)) = chars.next() {
    match ch {
      '\\' => {
        chars.next();
      }
      '<' => {
        let end = chars.by_ref().find(|&(_, c)| c == '>' || c == '<');
        let Some((end, '>')) = end else {
          return Err(format!("unterminated tag at byte {offset}"));
        };
        let tag = text[offset + 1..end].trim();
        match tag {
          "reset" => open.clear(),
          "b" | "i" | "u" | "s" | "l" | "r" | "h" | "d" | "bold" | "italic" | "underline"
          | "strike" | "blink" | "reverse" | "hidden" | "dim" => open.push(tag),
          _ if tag.starts_with('/') => {
            if open.pop() != Some(tag[1..].trim()) {
              return Err(format!("unexpected closing tag <{tag}>"));
            }
          }
          _ => match tag.split_once(':') {
            Some((name @ ("fg" | "bg"), color)) if !color.trim().is_empty() => open.push(name),
            _ => return Err(format!("invalid tag <{tag}>")),
          },
        }
      }
      _ => {}
    }
  }
  if let Some(tag) = open.last() {
    return Err(format!("unclosed tag <{tag}>"));
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;
  use NamespaceKind::{PlainText, UiRich};

  #[test]
  fn rejects_empty_duplicate_nonstring_and_trailing_data() {
    for invalid in [
      "{}",
      "[]",
      r#"{"a":1}"#,
      r#"{" ":"value"}"#,
      r#"{"key":" "}"#,
      r#"{"x":"a","x":"b"}"#,
      r#"{"x":"a"}{}"#,
    ] {
      assert!(parse(invalid, UiRich, false).is_err(), "{invalid}");
    }
  }

  #[test]
  fn official_ui_requires_one_prefix_and_logs_never_accept_it() {
    let plain = r#"{"key":"Welcome"}"#;
    let rich = r#"{"key":"f%Welcome"}"#;
    assert!(parse(plain, UiRich, false).is_ok());
    assert!(parse(plain, UiRich, true).is_err());
    assert!(parse(rich, UiRich, true).is_ok());
    for official in [false, true] {
      assert!(parse(plain, PlainText, official).is_ok());
      assert!(parse(rich, PlainText, official).is_err());
      for invalid in [
        r#"{"x":"f%"}"#,
        r#"{"x":"f%f%Welcome"}"#,
        r#"{"x":"f%<b>Oops<b>"}"#,
      ] {
        assert!(parse(invalid, UiRich, official).is_err(), "{invalid}");
      }
    }
  }

  #[test]
  fn rich_tags_balance_across_lines_and_respect_escaping_and_reset() {
    for style in ["b", "i", "u", "s", "l", "r", "h", "d"] {
      assert!(validate_rich_tags(&format!("<{style}>text</{style}>")).is_ok());
      assert!(validate_rich_tags(&format!("<{style}>text<{style}>")).is_err());
    }
    for valid in [
      "<b><fg:red>Title\n<bg:blue>Body</bg></fg></b>",
      "<i><fg:red>reset<reset>plain -> text",
      r"\<b\> and \</b\>",
      r"\\<b>text</b>",
    ] {
      assert!(validate_rich_tags(valid).is_ok(), "{valid}");
    }
    for invalid in [
      "<fg:red>",
      "</bg>",
      "<fg:>text</fg>",
      "<b><i>text</b></i>",
      "<reset></reset>",
      "<b>text<reset></b>",
      "<unknown>",
      "<b",
      "<fg:red<bg:blue></bg>",
      r"<b>\</b\>",
    ] {
      assert!(validate_rich_tags(invalid).is_err(), "{invalid}");
    }
  }
}
