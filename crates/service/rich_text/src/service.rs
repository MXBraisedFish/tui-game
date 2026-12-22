//! Service support for the rich text service.

use super::{RichText, RichTextParams, parser};

/// The plain, explicit rich, or prefix-triggered automatic parsing mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextMode {
  /// The auto setting for text mode.
  #[default]
  Auto,
  /// The plain setting for text mode.
  Plain,
  /// The rich setting for text mode.
  Rich,
}

/// The public entry point for rich text operations.
pub struct RichTextService;

impl RichTextService {
  /// Create a rich text service with its initial state.
  pub fn new() -> Self {
    Self
  }

  /// Parse host text, explicitly enabling substitutions when parameters are supplied.
  pub fn parse(&self, text: &str, params: Option<&RichTextParams>) -> RichText {
    parser::parse_auto(text, params)
  }

  /// Encode literal text for a field that accepts automatic rich-text markup.
  ///
  /// Preserve delimiters, escapes, and parameter-looking text as visible characters.
  pub fn literal_markup(&self, text: &str) -> String {
    let mut markup = String::with_capacity(text.len() + 2);
    markup.push_str("f%");
    for character in text.chars() {
      if matches!(character, '<' | '>' | '{' | '}' | '\\') {
        markup.push('\\');
      }
      markup.push(character);
    }
    markup
  }

  /// Return literal text directly when no rich-text parsing is required for `mode`.
  ///
  /// Return `None` when tag or parameter parsing must run.
  pub fn resolve_plain_text(text: &str, mode: TextMode) -> Option<&str> {
    match mode {
      TextMode::Plain => Some(text),
      TextMode::Auto if !text.starts_with(parser::RICH_TEXT_PREFIX) => {
        Some(parser::unescape_initial_f(text))
      }
      TextMode::Auto | TextMode::Rich => None,
    }
  }

  /// Resolve the effective parsing mode for host-formatted text.
  ///
  /// Host strings carrying formatting parameters promote automatic mode to rich mode unless
  /// prefixed with `f%` or escaped with `\f`.
  ///
  /// # Arguments
  ///
  /// * `text` - The text to classify.
  /// * `mode` - The caller-requested text mode.
  /// * `has_params` - Whether named host formatting parameters are supplied.
  pub fn resolve_host_mode(text: &str, mode: TextMode, has_params: bool) -> TextMode {
    if has_params
      && mode == TextMode::Auto
      && !text.starts_with(parser::RICH_TEXT_PREFIX)
      && !text.starts_with(r"\f")
    {
      TextMode::Rich
    } else {
      mode
    }
  }

  /// Parse literal or tagged text according to the explicitly selected mode.
  ///
  /// # Arguments
  ///
  /// * `text` - The text to process or display.
  /// * `params` - The formatting or rendering parameters.
  /// * `mode` - The mode.
  pub fn parse_mode(
    &self,
    text: &str,
    params: Option<&RichTextParams>,
    mode: TextMode,
  ) -> RichText {
    match mode {
      TextMode::Auto => parser::parse_auto(text, params),
      TextMode::Plain => parser::parse_plain(text),
      TextMode::Rich => parser::parse_rich(text, params),
    }
  }

  /// Return rendered text with formatting directives removed.
  pub fn visible_text(&self, text: &str, params: Option<&RichTextParams>) -> String {
    let mode = Self::resolve_host_mode(text, TextMode::Auto, params.is_some());
    if let Some(plain) = Self::resolve_plain_text(text, mode) {
      return plain.to_string();
    }

    let rich_text = self.parse_mode(text, params, mode);
    let mut segments = rich_text.segments.into_iter();
    let mut result = segments
      .next()
      .map(|segment| segment.text)
      .unwrap_or_default();
    for segment in segments {
      result.push_str(&segment.text);
    }
    result
  }
}

impl Default for RichTextService {
  fn default() -> Self {
    Self::new()
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn leading_f_escape_uses_the_original_string_start() {
    let service = RichTextService::new();
    let plain = service.parse_mode(r"\f%<b>A</b>", None, TextMode::Plain);
    assert_eq!(plain.segments[0].text, r"\f%<b>A</b>");

    let auto = service.parse(r"\f%<b>A</b>", None);
    assert_eq!(auto.segments[0].text, "f%<b>A</b>");

    let rich = service.parse_mode(r"\f%<b>A</b>\f", None, TextMode::Rich);
    assert_eq!(rich.segments[0].text, "f%");
    assert!(rich.segments[1].style.bold);
    assert_eq!(rich.segments[1].text, "A");
    assert_eq!(rich.segments[2].text, r"\f");

    assert_eq!(service.visible_text(r"f%\f%", None), r"\f%");
    assert_eq!(service.visible_text(r"A \f%", None), r"A \f%");
    assert_eq!(
      service.visible_text(r"\f%<b>A</b>", Some(&RichTextParams::default())),
      "f%<b>A</b>"
    );
  }

  #[test]
  fn literal_markup_preserves_delimiters_and_parameter_spelling() {
    let service = RichTextService::new();
    let text = r"f%<b>name</b>\folder\{value:name}{key:confirm}<unknown>";
    let markup = service.literal_markup(text);
    let mut params = RichTextParams::default();
    params.values.insert("name".into(), "replacement".into());
    let parsed = service.parse(&markup, Some(&params));
    assert_eq!(parsed.segments.len(), 1);
    assert_eq!(parsed.segments[0].text, text);
    assert!(!parsed.segments[0].style.bold);
  }

  #[test]
  fn repeated_colors_and_reset_keep_existing_close_semantics() {
    let service = RichTextService::new();
    let parsed = service.parse("f%<fg:red>A<fg:blue>B</fg>C<b>D<reset>E", None);
    let segments = parsed.segments;
    assert_eq!(
      segments
        .iter()
        .map(|part| part.text.as_str())
        .collect::<String>(),
      "ABCDE"
    );
    assert!(segments[0].style.foreground.is_some());
    assert_ne!(segments[0].style.foreground, segments[1].style.foreground);
    assert!(segments[2].style.foreground.is_none());
    assert!(segments[3].style.bold);
    assert!(!segments[4].style.bold);
  }

  #[test]
  fn host_visible_text_resolves_unprefixed_parameters() {
    let mut params = RichTextParams::default();
    params.values.insert("action".into(), "[Enter]".into());

    let rich = RichTextService::new();
    assert_eq!(
      rich.visible_text("{value:action}", Some(&params)),
      "[Enter]"
    );
    assert_eq!(
      rich.visible_text("f%{value:action}", Some(&params)),
      "[Enter]"
    );
  }
}
