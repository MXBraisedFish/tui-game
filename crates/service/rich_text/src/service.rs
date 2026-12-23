//! Service support for the rich text service.

use std::{cell::RefCell, sync::Arc};

use tg_core_cache::{CacheConfig, CacheOwnerId, CacheStats, RuntimeCache};

use super::{RichText, RichTextParams, parser};

/// The plain, explicit rich, or prefix-triggered automatic parsing mode.
#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum TextMode {
  /// Parse rich markup only when the text starts with `f%`; otherwise keep it literal.
  #[default]
  Auto,
  /// Keep the input unchanged as literal text.
  Plain,
  /// Parse style tags and substitutions directly from the input.
  Rich,
}

/// The template and static-result cache statistics maintained by [`RichTextService`].
///
/// # Fields
///
/// * `templates` - Statistics for compiled rich-text templates.
/// * `results` - Statistics for parameter-free parsed results.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RichTextCacheStats {
  /// Statistics for compiled rich-text templates.
  pub templates: CacheStats,
  /// Statistics for parameter-free parsed results.
  pub results: CacheStats,
}

struct RichTextCaches {
  templates: RuntimeCache<String, Arc<parser::ParsedTemplate>>,
  results: RuntimeCache<String, Arc<RichText>>,
}

impl Default for RichTextCaches {
  fn default() -> Self {
    Self {
      templates: RuntimeCache::new(CacheConfig {
        max_entries: 2048,
        max_bytes: 8 * 1024 * 1024,
        protected_ratio_percent: 75,
      }),
      results: RuntimeCache::new(CacheConfig {
        max_entries: 4096,
        max_bytes: 16 * 1024 * 1024,
        protected_ratio_percent: 75,
      }),
    }
  }
}

thread_local! {
  static CACHES: RefCell<RichTextCaches> = RefCell::new(RichTextCaches::default());
}

/// The public entry point for rich text operations.
#[derive(Clone, Copy, Debug)]
pub struct RichTextService;

impl RichTextService {
  /// Create a rich text service handle.
  pub fn new() -> Self {
    Self
  }

  /// Parse text using automatic prefix-based mode selection.
  ///
  /// The `f%` prefix enables style tags and substitutions. Other text is preserved literally,
  /// except that an initial `\\f` is reduced to `f` as an explicit plain-text escape.
  ///
  /// # Arguments
  ///
  /// * `text` - The source text to parse.
  /// * `params` - Optional values and key bindings used by rich substitutions.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_rich_text::{RichTextParams, RichTextService};
  /// let service = RichTextService::new();
  /// let mut params = RichTextParams::default();
  /// params.values.insert("name".into(), "Ada".into());
  /// let parsed = service.parse("f%Hello {value:name}", Some(&params));
  /// assert_eq!(parsed.segments[0].text, "Hello Ada");
  /// ```
  pub fn parse(&self, text: &str, params: Option<&RichTextParams>) -> RichText {
    self.parse_mode(text, TextMode::Auto, params)
  }

  /// Parse text in an explicit mode, using shared unowned cache entries.
  ///
  /// `Plain` never interprets syntax or removes a prefix. `Rich` parses the entire input without
  /// consuming leading characters. `Auto` enables rich parsing only for `f%` and treats initial
  /// `\\f` as a plain-text escape.
  ///
  /// # Arguments
  ///
  /// * `text` - The source text to parse.
  /// * `mode` - The requested text interpretation mode.
  /// * `params` - Optional values and key bindings used by rich substitutions.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_rich_text::{RichTextService, TextMode};
  /// let service = RichTextService::new();
  /// let plain = service.parse_mode(r"f%<b>A</b>", TextMode::Plain, None);
  /// assert_eq!(plain.segments[0].text, r"f%<b>A</b>");
  /// let rich = service.parse_mode(r"\f%<b>A</b>", TextMode::Rich, None);
  /// assert_eq!(rich.segments[0].text, r"\f%");
  /// assert!(rich.segments[1].style.bold);
  /// ```
  pub fn parse_mode(
    &self,
    text: &str,
    mode: TextMode,
    params: Option<&RichTextParams>,
  ) -> RichText {
    self.parse_mode_owned(0, text, mode, params)
  }

  /// Parse text in an explicit mode and associate newly cached entries with `owner`.
  ///
  /// Use [`Self::evict_cache_owner`] when an owning page or session ends. The cache keys and parser
  /// output are otherwise identical to [`Self::parse_mode`].
  ///
  /// # Arguments
  ///
  /// * `owner` - The caller-defined cache owner; zero denotes shared data.
  /// * `text` - The source text to parse.
  /// * `mode` - The requested text interpretation mode.
  /// * `params` - Optional values and key bindings used by rich substitutions.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_rich_text::{RichTextService, TextMode};
  /// let service = RichTextService::new();
  /// let _ = service.parse_mode_owned(7, "f%<b>ready</b>", TextMode::Auto, None);
  /// assert!(service.evict_cache_owner(7) > 0);
  /// ```
  pub fn parse_mode_owned(
    &self,
    owner: CacheOwnerId,
    text: &str,
    mode: TextMode,
    params: Option<&RichTextParams>,
  ) -> RichText {
    let (effective_mode, body) = match mode {
      TextMode::Plain => (TextMode::Plain, text),
      TextMode::Rich => (TextMode::Rich, text),
      TextMode::Auto if text.starts_with(parser::RICH_TEXT_PREFIX) => {
        (TextMode::Rich, &text[parser::RICH_TEXT_PREFIX.len()..])
      }
      TextMode::Auto if text.starts_with(r"\f") => (TextMode::Plain, &text[1..]),
      TextMode::Auto => (TextMode::Plain, text),
    };

    // Literal mode does not scan, hash, or retain caller text.
    if effective_mode == TextMode::Plain {
      return parser::parse_plain(body);
    }

    if params.is_none() {
      let key = owned_cache_key(owner, effective_mode, body);
      if let Some(result) = CACHES.with_borrow_mut(|caches| caches.results.get(&key).cloned()) {
        return (*result).clone();
      }
      let parsed = match effective_mode {
        TextMode::Plain => parser::parse_plain(body),
        TextMode::Rich => self.parse_rich_body(body, owner),
        TextMode::Auto => unreachable!("text mode was resolved before parsing"),
      };
      CACHES.with_borrow_mut(|caches| {
        let size = key.len().saturating_add(estimate_rich_text_bytes(&parsed));
        caches
          .results
          .insert_owned(owner, key, Arc::new(parsed.clone()), size);
      });
      return parsed;
    }

    match effective_mode {
      TextMode::Plain => parser::parse_plain(body),
      TextMode::Rich => self.parse_rich_body_with_params(body, params, owner),
      TextMode::Auto => unreachable!("text mode was resolved before parsing"),
    }
  }

  fn parse_rich_body(&self, body: &str, owner: CacheOwnerId) -> RichText {
    self.parse_rich_body_with_params(body, None, owner)
  }

  fn parse_rich_body_with_params(
    &self,
    body: &str,
    params: Option<&RichTextParams>,
    owner: CacheOwnerId,
  ) -> RichText {
    let key = owned_cache_key(owner, TextMode::Rich, body);
    let template = CACHES.with_borrow_mut(|caches| {
      if let Some(template) = caches.templates.get(&key).cloned() {
        return template;
      }
      let template = Arc::new(parser::compile_template(body));
      let weight = key.len().saturating_add(template.estimated_bytes());
      caches
        .templates
        .insert_owned(owner, key, Arc::clone(&template), weight);
      template
    });
    parser::render_template(&template, params)
  }

  /// Encode literal text for a field that accepts automatic rich-text markup.
  ///
  /// Escape delimiters and backslashes so the returned `f%`-prefixed string renders `text`
  /// literally when parsed in [`TextMode::Auto`].
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_rich_text::RichTextService;
  /// let service = RichTextService::new();
  /// let text = r"<b>{name}\\folder";
  /// let literal = service.literal_markup(text);
  /// assert_eq!(service.parse(&literal, None).segments[0].text, text);
  /// ```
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

  /// Return visible text after applying the explicitly selected mode.
  ///
  /// # Arguments
  ///
  /// * `text` - The source text to parse.
  /// * `mode` - The requested text interpretation mode.
  /// * `params` - Optional values and key bindings used by rich substitutions.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_rich_text::{RichTextService, TextMode};
  /// let service = RichTextService::new();
  /// assert_eq!(service.visible_text("f%<b>hello</b>", TextMode::Auto, None), "hello");
  /// ```
  pub fn visible_text(
    &self,
    text: &str,
    mode: TextMode,
    params: Option<&RichTextParams>,
  ) -> String {
    self
      .parse_mode(text, mode, params)
      .segments
      .into_iter()
      .map(|segment| segment.text)
      .collect()
  }

  /// Remove all cached entries associated with `owner` and return the number removed.
  pub fn evict_cache_owner(&self, owner: CacheOwnerId) -> usize {
    CACHES.with_borrow_mut(|caches| {
      caches.templates.evict_owner(owner) + caches.results.evict_owner(owner)
    })
  }

  /// Return snapshots for the compiled-template and static-result caches.
  pub fn cache_stats(&self) -> RichTextCacheStats {
    CACHES.with_borrow(|caches| RichTextCacheStats {
      templates: caches.templates.stats(),
      results: caches.results.stats(),
    })
  }
}

fn owned_cache_key(owner: CacheOwnerId, mode: TextMode, text: &str) -> String {
  let mode_marker = match mode {
    TextMode::Auto => 'a',
    TextMode::Plain => 'p',
    TextMode::Rich => 'r',
  };
  let mut key = owner.to_string();
  key.push(':');
  key.push(mode_marker);
  key.push('\0');
  key.push_str(text);
  key
}

fn estimate_rich_text_bytes(text: &RichText) -> usize {
  text.segments.iter().fold(0usize, |total, segment| {
    total.saturating_add(segment.text.len())
  })
}

impl Default for RichTextService {
  fn default() -> Self {
    Self::new()
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn visible(
    service: &RichTextService,
    text: &str,
    mode: TextMode,
    params: Option<&RichTextParams>,
  ) -> String {
    service.visible_text(text, mode, params)
  }

  #[test]
  fn plain_mode_keeps_prefixes_and_markup_literal() {
    let service = RichTextService::new();
    for text in ["f%<b>{value:name}</b>", r"\f%<b>literal</b>"] {
      assert_eq!(visible(&service, text, TextMode::Plain, None), text);
    }
    assert_eq!(service.cache_stats().results.entries, 0);
  }

  #[test]
  fn auto_prefix_enables_tags_and_parameter_substitution_together() {
    let service = RichTextService::new();
    let mut params = RichTextParams::default();
    params.values.insert("score".into(), "42".into());
    let parsed = service.parse("f%<b>Score {value:score}</b>", Some(&params));
    assert_eq!(
      parsed
        .segments
        .iter()
        .map(|part| part.text.as_str())
        .collect::<String>(),
      "Score 42"
    );
    assert!(parsed.segments.iter().all(|part| part.style.bold));
    assert_eq!(service.cache_stats().templates.entries, 1);
  }

  #[test]
  fn explicit_rich_mode_does_not_strip_leading_escape_prefix() {
    let service = RichTextService::new();
    let parsed = service.parse_mode(r"\f%<b>value</b>", TextMode::Rich, None);
    assert_eq!(
      parsed
        .segments
        .iter()
        .map(|part| part.text.as_str())
        .collect::<String>(),
      r"\f%value"
    );
    assert!(parsed.segments.last().is_some_and(|part| part.style.bold));
  }

  #[test]
  fn changing_parameters_reuses_compiled_template_and_owner_eviction_clears_both_caches() {
    let service = RichTextService::new();
    let mut params = RichTextParams::default();
    params.values.insert("score".into(), "1".into());
    let first = service.parse_mode_owned(73, "<b>{value:score}</b>", TextMode::Rich, Some(&params));
    params.values.insert("score".into(), "2".into());
    let second =
      service.parse_mode_owned(73, "<b>{value:score}</b>", TextMode::Rich, Some(&params));
    assert_eq!(first.segments[0].text, "1");
    assert_eq!(second.segments[0].text, "2");

    let stats = service.cache_stats();
    assert_eq!(stats.templates.entries, 1);
    assert!(stats.templates.hits >= 1);
    assert_eq!(stats.results.entries, 0);

    let _ = service.parse_mode_owned(73, "<b>static</b>", TextMode::Rich, None);
    assert!(service.evict_cache_owner(73) >= 2);
    assert_eq!(service.cache_stats().templates.entries, 0);
    assert_eq!(service.cache_stats().results.entries, 0);
  }
}
