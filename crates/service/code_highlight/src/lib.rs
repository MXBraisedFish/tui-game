//! Language detection and styled source-code segments from deployed syntax definitions.
//!
//! # Examples
//!
//! ```rust
//! use tg_service_code_highlight::{CodeHighlightService, CodeTokenKind};
//!
//! fn main() {
//!   let service = CodeHighlightService::new();
//!   let language = service
//!     .language_from_name("rust")
//!     .expect("rust is supported");
//!   let source = "fn main() { let x = 1; }";
//!   let tokens = service.highlight(source, language);
//!   let keyword = tokens
//!     .iter()
//!     .find(|token| token.kind == CodeTokenKind::Keyword)
//!     .expect("keyword token");
//!   assert_eq!(&source[keyword.start_byte..keyword.end_byte], "fn");
//!   println!("code_highlight ok: {} tokens", tokens.len());
//! }
//! ```

use std::{cell::RefCell, collections::HashSet, path::Path, sync::OnceLock};

use serde::Deserialize;
use tg_core_cache::{CacheConfig, CacheOwnerId, CacheStats, RuntimeCache};
use tg_core_style::{RichTextSegment, TextColor, TextStyle};
use tree_sitter::{Node, Parser, Tree};

/// A supported syntax-definition language.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CodeLanguage {
  /// The Rust source language.
  Rust,
  /// The Python source language.
  Python,
  /// The JavaScript source language.
  JavaScript,
  /// The TypeScript source language.
  TypeScript,
  /// The Tsx source language.
  Tsx,
  /// The Json source language.
  Json,
  /// The Toml source language.
  Toml,
  /// The Yaml source language.
  Yaml,
  /// The Lua source language.
  Lua,
  /// The Shell source language.
  Shell,
}

/// The syntax category used to select a token style.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CodeTokenKind {
  /// Source text classified as keyword.
  Keyword,
  /// Source text classified as string.
  String,
  /// Source text classified as comment.
  Comment,
  /// Source text classified as function.
  Function,
  /// Source text classified as type name.
  TypeName,
  /// Source text classified as number.
  Number,
  /// Source text classified as operator.
  Operator,
  /// Source text classified as punctuation.
  Punctuation,
  /// Source text classified as variable.
  Variable,
  /// Source text classified as property.
  Property,
  /// Source text classified as constant.
  Constant,
  /// Source text classified as builtin.
  Builtin,
  /// Source text classified as attribute.
  Attribute,
  /// Source text classified as text.
  Text,
}

/// A syntax category covering a half-open UTF-8 byte range in source text.
///
/// # Fields
///
/// * `start_byte` - The inclusive UTF-8 byte offset of this token.
/// * `end_byte` - The exclusive UTF-8 byte offset of this token.
/// * `kind` - The syntax category assigned to this source span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeHighlightToken {
  /// The inclusive UTF-8 byte offset of this token.
  pub start_byte: usize,
  /// The exclusive UTF-8 byte offset of this token.
  pub end_byte: usize,
  /// The syntax category assigned to this source span.
  pub kind: CodeTokenKind,
}

/// Styles assigned to syntax categories during highlighted segment rendering.
///
/// # Fields
///
/// * `keyword` - The style applied to keyword content.
/// * `string` - The style applied to string content.
/// * `comment` - The style applied to comment content.
/// * `function` - The style applied to function content.
/// * `type_name` - The style applied to type name content.
/// * `number` - The style applied to number content.
/// * `operator` - The style applied to operator content.
/// * `punctuation` - The style applied to punctuation content.
/// * `variable` - The style applied to variable content.
/// * `property` - The style applied to property content.
/// * `constant` - The style applied to constant content.
/// * `builtin` - The style applied to builtin content.
/// * `attribute` - The style applied to attribute content.
/// * `text` - The style applied to text content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeHighlightTheme {
  /// The style applied to keyword content.
  pub keyword: TextStyle,
  /// The style applied to string content.
  pub string: TextStyle,
  /// The style applied to comment content.
  pub comment: TextStyle,
  /// The style applied to function content.
  pub function: TextStyle,
  /// The style applied to type name content.
  pub type_name: TextStyle,
  /// The style applied to number content.
  pub number: TextStyle,
  /// The style applied to operator content.
  pub operator: TextStyle,
  /// The style applied to punctuation content.
  pub punctuation: TextStyle,
  /// The style applied to variable content.
  pub variable: TextStyle,
  /// The style applied to property content.
  pub property: TextStyle,
  /// The style applied to constant content.
  pub constant: TextStyle,
  /// The style applied to builtin content.
  pub builtin: TextStyle,
  /// The style applied to attribute content.
  pub attribute: TextStyle,
  /// The style applied to text content.
  pub text: TextStyle,
}

/// The public entry point for code highlight operations.
pub struct CodeHighlightService;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct HighlightKey {
  owner: CacheOwnerId,
  language: CodeLanguage,
  source: String,
}

struct Highlight {
  tokens: Vec<CodeHighlightToken>,
  styled: Option<(CodeHighlightTheme, Vec<RichTextSegment>)>,
}

struct Highlighter {
  parser: Parser,
  language: Option<CodeLanguage>,
  entries: RuntimeCache<HighlightKey, RefCell<Highlight>>,
}

impl Default for Highlighter {
  fn default() -> Self {
    Self {
      parser: Parser::new(),
      language: None,
      entries: RuntimeCache::new(CacheConfig {
        max_entries: 128,
        max_bytes: 64 * 1024 * 1024,
        protected_ratio_percent: 75,
      }),
    }
  }
}

thread_local! {
  static HIGHLIGHTER: RefCell<Highlighter> = RefCell::new(Highlighter::default());
}

fn cached<T>(
  owner: CacheOwnerId,
  source: &str,
  language: CodeLanguage,
  read: impl FnOnce(&mut Highlight) -> T,
) -> T {
  HIGHLIGHTER.with_borrow_mut(|state| {
    let key = HighlightKey {
      owner,
      language,
      source: source.to_owned(),
    };
    if let Some(entry) = state.entries.get(&key) {
      return read(&mut entry.borrow_mut());
    }
    let tokens = state.parse(source, language).unwrap_or_default();
    let mut entry = RefCell::new(Highlight {
      tokens,
      styled: None,
    });
    let result = read(entry.get_mut());
    if source.len() <= 32768 && entry.get_mut().tokens.len() <= 4096 {
      let weight = estimate_highlight_bytes(source, entry.get_mut());
      state.entries.insert_owned(owner, key, entry, weight);
    }
    result
  })
}

fn estimate_highlight_bytes(source: &str, entry: &Highlight) -> usize {
  let token_bytes = entry
    .tokens
    .len()
    .saturating_mul(std::mem::size_of::<CodeHighlightToken>());
  let styled_bytes = entry.styled.as_ref().map_or(0, |(_, segments)| {
    segments.iter().fold(
      std::mem::size_of::<CodeHighlightTheme>(),
      |total, segment| total.saturating_add(segment.text.len()),
    )
  });
  source
    .len()
    .saturating_add(token_bytes)
    .saturating_add(styled_bytes)
}

impl Highlighter {
  fn parse(&mut self, source: &str, language: CodeLanguage) -> Option<Vec<CodeHighlightToken>> {
    if self.language != Some(language) {
      self
        .parser
        .set_language(&tree_sitter_language(language)?)
        .ok()?;
      self.language = Some(language);
    }
    self.parser.reset();
    let tree = self.parser.parse(source, None)?;
    Some(collect_tokens(&tree, source, language))
  }
}

#[derive(Deserialize)]
struct CodeLightWords {
  keywords: Vec<String>,
  builtins: Vec<String>,
  constants: Vec<String>,
  operators: Vec<String>,
}

struct CodeLightLexicon {
  keywords: HashSet<String>,
  builtins: HashSet<String>,
  constants: HashSet<String>,
  operators: HashSet<String>,
}

const SUPPORTED: &[CodeLanguage] = &[
  CodeLanguage::Rust,
  CodeLanguage::Python,
  CodeLanguage::JavaScript,
  CodeLanguage::TypeScript,
  CodeLanguage::Tsx,
  CodeLanguage::Json,
  CodeLanguage::Toml,
  CodeLanguage::Yaml,
  CodeLanguage::Lua,
  CodeLanguage::Shell,
];

impl CodeHighlightService {
  /// Create a code highlight service with its initial state.
  pub fn new() -> Self {
    Self
  }

  /// Return the language names supported by the loaded syntax definitions.
  pub fn supported_languages(&self) -> &'static [CodeLanguage] {
    SUPPORTED
  }

  /// Resolve a supported syntax language from its name.
  pub fn language_from_name(&self, name: &str) -> Option<CodeLanguage> {
    language_from_name(name)
  }

  /// Infer the syntax language from the supplied filename or extension.
  pub fn detect_language_from_path(&self, path: &Path) -> Option<CodeLanguage> {
    detect_language_from_path(path)
  }

  /// Return syntax categories and byte spans for source text in the selected language.
  pub fn highlight(&self, source: &str, language: CodeLanguage) -> Vec<CodeHighlightToken> {
    self.highlight_owned(0, source, language)
  }

  /// Return syntax categories and byte spans, associating the cache entry with `owner`.
  pub fn highlight_owned(
    &self,
    owner: CacheOwnerId,
    source: &str,
    language: CodeLanguage,
  ) -> Vec<CodeHighlightToken> {
    cached(owner, source, language, |entry| entry.tokens.clone())
  }

  /// Convert source text into styled segments without inserting text-format tags.
  ///
  /// # Arguments
  ///
  /// * `source` - The source value or package origin.
  /// * `language` - The language.
  /// * `theme` - The theme.
  pub fn highlight_segments(
    &self,
    source: &str,
    language: CodeLanguage,
    theme: &CodeHighlightTheme,
  ) -> Vec<RichTextSegment> {
    self.highlight_segments_owned(0, source, language, theme)
  }

  /// Convert source text into styled segments and associate the cache entry with `owner`.
  pub fn highlight_segments_owned(
    &self,
    owner: CacheOwnerId,
    source: &str,
    language: CodeLanguage,
    theme: &CodeHighlightTheme,
  ) -> Vec<RichTextSegment> {
    cached(owner, source, language, |entry| {
      if let Some((key, segments)) = &entry.styled
        && key == theme
      {
        return segments.clone();
      }
      let segments = styled_segments(source, &entry.tokens, theme);
      if source.len() <= 32768 && entry.tokens.len() <= 4096 {
        entry.styled = Some((theme.clone(), segments.clone()));
      }
      segments
    })
  }

  /// Remove all cached highlights associated with `owner` and return the number removed.
  pub fn evict_cache_owner(&self, owner: CacheOwnerId) -> usize {
    HIGHLIGHTER.with_borrow_mut(|state| state.entries.evict_owner(owner))
  }

  /// Return cache lookup counters and resident capacity estimates.
  pub fn cache_stats(&self) -> CacheStats {
    HIGHLIGHTER.with_borrow(|state| state.entries.stats())
  }
}

fn styled_segments(
  source: &str,
  tokens: &[CodeHighlightToken],
  theme: &CodeHighlightTheme,
) -> Vec<RichTextSegment> {
  if tokens.is_empty() {
    return vec![RichTextSegment {
      text: source.to_string(),
      style: theme.text,
    }];
  }

  let mut segments = Vec::new();
  let mut cursor = 0usize;
  for token in tokens {
    if token.start_byte > cursor {
      push_segment(
        &mut segments,
        &source[cursor..token.start_byte],
        &theme.text,
      );
    }
    if token.end_byte > token.start_byte && token.end_byte <= source.len() {
      push_segment(
        &mut segments,
        &source[token.start_byte..token.end_byte],
        theme.style(token.kind),
      );
      cursor = token.end_byte;
    }
  }
  if cursor < source.len() {
    push_segment(&mut segments, &source[cursor..], &theme.text);
  }
  segments
}

impl Default for CodeHighlightService {
  fn default() -> Self {
    Self::new()
  }
}

impl Default for CodeHighlightTheme {
  fn default() -> Self {
    Self {
      keyword: fg(210, 204, 255),
      string: fg(164, 223, 174),
      comment: fg(153, 153, 153),
      function: fg(143, 199, 255),
      type_name: TextStyle {
        bold: true,
        ..fg(240, 192, 168)
      },
      number: fg(213, 242, 136),
      operator: fg(184, 215, 249),
      punctuation: fg(184, 215, 249),
      variable: fg(238, 207, 160),
      property: fg(222, 214, 207),
      constant: fg(240, 192, 168),
      builtin: fg(213, 242, 136),
      attribute: fg(143, 199, 255),
      text: fg(203, 213, 225),
    }
  }
}

impl CodeHighlightTheme {
  fn style(&self, kind: CodeTokenKind) -> &TextStyle {
    match kind {
      CodeTokenKind::Keyword => &self.keyword,
      CodeTokenKind::String => &self.string,
      CodeTokenKind::Comment => &self.comment,
      CodeTokenKind::Function => &self.function,
      CodeTokenKind::TypeName => &self.type_name,
      CodeTokenKind::Number => &self.number,
      CodeTokenKind::Operator => &self.operator,
      CodeTokenKind::Punctuation => &self.punctuation,
      CodeTokenKind::Variable => &self.variable,
      CodeTokenKind::Property => &self.property,
      CodeTokenKind::Constant => &self.constant,
      CodeTokenKind::Builtin => &self.builtin,
      CodeTokenKind::Attribute => &self.attribute,
      CodeTokenKind::Text => &self.text,
    }
  }
}

/// Resolve a supported syntax language from its name.
pub fn language_from_name(name: &str) -> Option<CodeLanguage> {
  match name.trim().to_ascii_lowercase().as_str() {
    "rust" | "rs" => Some(CodeLanguage::Rust),
    "python" | "py" => Some(CodeLanguage::Python),
    "javascript" | "js" | "mjs" | "cjs" => Some(CodeLanguage::JavaScript),
    "typescript" | "ts" => Some(CodeLanguage::TypeScript),
    "tsx" => Some(CodeLanguage::Tsx),
    "json" => Some(CodeLanguage::Json),
    "toml" => Some(CodeLanguage::Toml),
    "yaml" | "yml" => Some(CodeLanguage::Yaml),
    "lua" => Some(CodeLanguage::Lua),
    "shell" | "sh" | "bash" => Some(CodeLanguage::Shell),
    _ => None,
  }
}

/// Infer the syntax language from the supplied filename or extension.
pub fn detect_language_from_path(path: &Path) -> Option<CodeLanguage> {
  let ext = path.extension()?.to_str()?;
  language_from_name(ext)
}

fn tree_sitter_language(language: CodeLanguage) -> Option<tree_sitter::Language> {
  Some(match language {
    CodeLanguage::Rust => tree_sitter_rust::LANGUAGE.into(),
    CodeLanguage::Python => tree_sitter_python::LANGUAGE.into(),
    CodeLanguage::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
    CodeLanguage::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
    CodeLanguage::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
    CodeLanguage::Json => tree_sitter_json::LANGUAGE.into(),
    CodeLanguage::Toml => tree_sitter_toml::LANGUAGE.into(),
    CodeLanguage::Yaml => tree_sitter_yaml::LANGUAGE.into(),
    CodeLanguage::Lua => tree_sitter_lua::LANGUAGE.into(),
    CodeLanguage::Shell => tree_sitter_bash::LANGUAGE.into(),
  })
}

fn collect_tokens(tree: &Tree, source: &str, language: CodeLanguage) -> Vec<CodeHighlightToken> {
  let mut tokens = Vec::new();
  let root = tree.root_node();
  let root_kind = root.kind().to_string();
  walk_tree(root, source, &mut tokens, &root_kind, language);
  tokens.sort_by_key(|token| token.start_byte);
  tokens
}

fn walk_tree(
  node: Node,
  source: &str,
  tokens: &mut Vec<CodeHighlightToken>,
  root_kind: &str,
  language: CodeLanguage,
) {
  let kind = node.kind();
  if node.start_byte() >= node.end_byte() {
    return;
  }
  if node.child_count() == 0 {
    add_leaf_token(node, kind, source, tokens, root_kind, language);
    return;
  }
  let kind = categorize_node(kind);
  if kind != CodeTokenKind::Text {
    tokens.push(CodeHighlightToken {
      start_byte: node.start_byte(),
      end_byte: node.end_byte(),
      kind,
    });
    return;
  }
  for i in 0..node.child_count() {
    if let Some(child) = node.child(i as u32) {
      walk_tree(child, source, tokens, root_kind, language);
    }
  }
}

fn add_leaf_token(
  node: Node,
  kind: &str,
  source: &str,
  tokens: &mut Vec<CodeHighlightToken>,
  root_kind: &str,
  language: CodeLanguage,
) {
  let text = &source[node.start_byte()..node.end_byte()];
  if text.trim().is_empty() {
    return;
  }
  tokens.push(CodeHighlightToken {
    start_byte: node.start_byte(),
    end_byte: node.end_byte(),
    kind: categorize_leaf(kind, node, source, root_kind, language),
  });
}

fn categorize_node(kind: &str) -> CodeTokenKind {
  let kl = kind.to_ascii_lowercase();
  if kl.contains("comment") || kl == "docstring" {
    return CodeTokenKind::Comment;
  }
  if kl.contains("string") || kl.contains("char") || kl.contains("regex") {
    return CodeTokenKind::String;
  }
  if kl == "number" || kl == "integer" || kl == "float" || kl.contains("number") {
    return CodeTokenKind::Number;
  }
  CodeTokenKind::Text
}

fn categorize_leaf(
  kind: &str,
  node: Node,
  source: &str,
  root_kind: &str,
  language: CodeLanguage,
) -> CodeTokenKind {
  let kl = kind.to_ascii_lowercase();
  let parent = node.parent();
  let parent_kind = parent
    .as_ref()
    .map(|parent| parent.kind().to_ascii_lowercase())
    .unwrap_or_default();
  let text = &source[node.start_byte()..node.end_byte()];
  let trimmed = text.trim();

  if kl.contains("comment")
    || parent_kind.contains("comment")
    || (trimmed.starts_with('#') && matches!(root_kind, "module" | "source_file" | "document"))
    || trimmed.starts_with("--")
  {
    return CodeTokenKind::Comment;
  }
  if kl.contains("string")
    || kl == "string_content"
    || kl == "string_fragment"
    || kl == "escape_sequence"
    || parent_kind.contains("string")
    || parent_kind.contains("char")
    || text.starts_with('"')
    || text.starts_with('\'')
    || text.starts_with("r\"")
    || text.starts_with("r'")
    || text.starts_with("`")
  {
    return CodeTokenKind::String;
  }
  if kl == "number" || kl == "integer" || kl == "float" || trimmed.parse::<f64>().is_ok() {
    return CodeTokenKind::Number;
  }
  if is_keyword(language, kind) || is_keyword(language, trimmed) {
    return CodeTokenKind::Keyword;
  }
  if is_builtin(language, kind) || is_builtin(language, trimmed) {
    return CodeTokenKind::Builtin;
  }
  if is_constant(language, kind) || is_constant(language, trimmed) {
    return CodeTokenKind::Constant;
  }
  if kl.contains("type") || kl == "type_identifier" || kl == "primitive_type" {
    return CodeTokenKind::TypeName;
  }
  if is_function_like(&kl, &parent_kind) {
    return CodeTokenKind::Function;
  }
  if kl.contains("attribute")
    || kl.contains("decorator")
    || parent_kind.contains("attribute")
    || parent_kind.contains("decorator")
  {
    return CodeTokenKind::Attribute;
  }
  if kl.contains("operator") || is_operator_symbol(language, text) {
    return CodeTokenKind::Operator;
  }
  if kl.contains("punctuation")
    || kl.contains("delimiter")
    || kl.contains("bracket")
    || kl.contains("brace")
    || kl.contains("paren")
    || (text.len() == 1 && "()[]{},.;:@".contains(text.chars().next().unwrap_or_default()))
  {
    return CodeTokenKind::Punctuation;
  }
  if kl == "identifier" || kl == "name" || kl == "property_identifier" {
    if parent_kind.contains("property")
      || parent_kind.contains("field")
      || parent_kind == "field_expression"
    {
      return CodeTokenKind::Property;
    }
    return CodeTokenKind::Variable;
  }
  CodeTokenKind::Text
}

fn is_function_like(kind: &str, parent_kind: &str) -> bool {
  (kind == "identifier" || kind == "property_identifier" || kind == "name")
    && (parent_kind.contains("function")
      || parent_kind.contains("method")
      || parent_kind == "call"
      || parent_kind == "function_call"
      || parent_kind == "function_definition")
}

fn is_keyword(language: CodeLanguage, s: &str) -> bool {
  code_light(language).keywords.contains(s)
}

fn is_builtin(language: CodeLanguage, s: &str) -> bool {
  code_light(language).builtins.contains(s)
}

fn is_constant(language: CodeLanguage, s: &str) -> bool {
  code_light(language).constants.contains(s)
}

fn is_operator_symbol(language: CodeLanguage, text: &str) -> bool {
  code_light(language).operators.contains(text)
}

fn code_light(language: CodeLanguage) -> &'static CodeLightLexicon {
  static RUST: OnceLock<CodeLightLexicon> = OnceLock::new();
  static PYTHON: OnceLock<CodeLightLexicon> = OnceLock::new();
  static JAVASCRIPT: OnceLock<CodeLightLexicon> = OnceLock::new();
  static TYPESCRIPT: OnceLock<CodeLightLexicon> = OnceLock::new();
  static TSX: OnceLock<CodeLightLexicon> = OnceLock::new();
  static JSON: OnceLock<CodeLightLexicon> = OnceLock::new();
  static TOML: OnceLock<CodeLightLexicon> = OnceLock::new();
  static YAML: OnceLock<CodeLightLexicon> = OnceLock::new();
  static LUA: OnceLock<CodeLightLexicon> = OnceLock::new();
  static SHELL: OnceLock<CodeLightLexicon> = OnceLock::new();

  match language {
    CodeLanguage::Rust => {
      RUST.get_or_init(|| parse_code_light(include_str!("../../../../assets/code_light/rust.json")))
    }
    CodeLanguage::Python => PYTHON
      .get_or_init(|| parse_code_light(include_str!("../../../../assets/code_light/python.json"))),
    CodeLanguage::JavaScript => JAVASCRIPT.get_or_init(|| {
      parse_code_light(include_str!(
        "../../../../assets/code_light/javascript.json"
      ))
    }),
    CodeLanguage::TypeScript => TYPESCRIPT.get_or_init(|| {
      parse_code_light(include_str!(
        "../../../../assets/code_light/typescript.json"
      ))
    }),
    CodeLanguage::Tsx => {
      TSX.get_or_init(|| parse_code_light(include_str!("../../../../assets/code_light/tsx.json")))
    }
    CodeLanguage::Json => {
      JSON.get_or_init(|| parse_code_light(include_str!("../../../../assets/code_light/json.json")))
    }
    CodeLanguage::Toml => {
      TOML.get_or_init(|| parse_code_light(include_str!("../../../../assets/code_light/toml.json")))
    }
    CodeLanguage::Yaml => {
      YAML.get_or_init(|| parse_code_light(include_str!("../../../../assets/code_light/yaml.json")))
    }
    CodeLanguage::Lua => {
      LUA.get_or_init(|| parse_code_light(include_str!("../../../../assets/code_light/lua.json")))
    }
    CodeLanguage::Shell => SHELL
      .get_or_init(|| parse_code_light(include_str!("../../../../assets/code_light/shell.json"))),
  }
}

fn parse_code_light(json: &str) -> CodeLightLexicon {
  let words: CodeLightWords = serde_json::from_str(json).expect("valid code_light json");
  CodeLightLexicon {
    keywords: words.keywords.into_iter().collect(),
    builtins: words.builtins.into_iter().collect(),
    constants: words.constants.into_iter().collect(),
    operators: words.operators.into_iter().collect(),
  }
}

fn push_segment(segments: &mut Vec<RichTextSegment>, text: &str, style: &TextStyle) {
  if !text.is_empty() {
    segments.push(RichTextSegment {
      text: text.to_string(),
      style: *style,
    });
  }
}

fn fg(r: u8, g: u8, b: u8) -> TextStyle {
  TextStyle {
    foreground: Some(TextColor::Rgb { r, g, b }),
    ..Default::default()
  }
}

#[cfg(test)]
mod tests {
  #[test]
  fn cache_respects_theme_language_and_source() {
    let service = super::CodeHighlightService::new();
    let mut theme = super::CodeHighlightTheme::default();
    for language in [super::CodeLanguage::Lua, super::CodeLanguage::Rust] {
      for source in ["let x = 1;", "let x = (", "let x = 1;"] {
        let tokens = super::Highlighter::default()
          .parse(source, language)
          .unwrap();
        assert_eq!(service.highlight(source, language), tokens);
        for bold in [true, false] {
          theme.text.bold = bold;
          let actual = service.highlight_segments(source, language, &theme);
          let expected = super::styled_segments(source, &tokens, &theme);
          assert_eq!(actual.len(), expected.len());
          assert!(
            actual
              .iter()
              .zip(expected)
              .all(|(a, b)| a.text == b.text && a.style == b.style)
          );
        }
      }
    }
  }
  use super::*;

  #[test]
  fn owner_cache_reuses_highlights_and_evicts_owned_entries() {
    let service = CodeHighlightService::new();
    let source = "fn owner_test() {}";
    let owner = 8127;
    let expected = service.highlight(source, CodeLanguage::Rust);
    assert_eq!(
      service.highlight_owned(owner, source, CodeLanguage::Rust),
      expected
    );
    assert_eq!(
      service.highlight_owned(owner, source, CodeLanguage::Rust),
      expected
    );
    assert!(service.cache_stats().hits > 0);
    assert!(service.evict_cache_owner(owner) > 0);
  }

  #[test]
  fn detects_supported_languages_from_path() {
    let service = CodeHighlightService::new();
    assert_eq!(
      service.detect_language_from_path(Path::new("main.rs")),
      Some(CodeLanguage::Rust)
    );
    assert_eq!(
      service.detect_language_from_path(Path::new("config.yaml")),
      Some(CodeLanguage::Yaml)
    );
    assert_eq!(
      service.detect_language_from_path(Path::new("run.sh")),
      Some(CodeLanguage::Shell)
    );
  }

  #[test]
  fn highlights_rust_without_losing_text() {
    let service = CodeHighlightService::new();
    let source = "fn main() {\n  println!(\"hi\");\n}";
    let segments =
      service.highlight_segments(source, CodeLanguage::Rust, &CodeHighlightTheme::default());
    assert_eq!(
      segments
        .iter()
        .map(|segment| segment.text.as_str())
        .collect::<String>(),
      source
    );
    assert!(!service.highlight(source, CodeLanguage::Rust).is_empty());
  }

  #[test]
  fn highlights_all_declared_languages() {
    let service = CodeHighlightService::new();
    let samples = [
      (CodeLanguage::Rust, "fn main() { let x = 1; }"),
      (CodeLanguage::Python, "def main():\n    print('hi')"),
      (
        CodeLanguage::JavaScript,
        "function main() { console.log('hi'); }",
      ),
      (CodeLanguage::TypeScript, "const x: number = 1;"),
      (CodeLanguage::Tsx, "const x = <div>Hello</div>;"),
      (CodeLanguage::Json, "{\"a\": 1}"),
      (CodeLanguage::Toml, "a = 1"),
      (CodeLanguage::Yaml, "a: 1"),
      (CodeLanguage::Lua, "local x = 1"),
      (CodeLanguage::Shell, "echo hi"),
    ];
    for (language, source) in samples {
      assert!(
        !service.highlight(source, language).is_empty(),
        "{language:?}"
      );
    }
  }

  #[test]
  fn maple_dark_theme_uses_expected_palette() {
    let theme = CodeHighlightTheme::default();

    assert_rgb(&theme.text, 203, 213, 225);
    assert_rgb(&theme.comment, 153, 153, 153);
    assert_rgb(&theme.keyword, 210, 204, 255);
    assert_rgb(&theme.function, 143, 199, 255);
    assert_rgb(&theme.variable, 238, 207, 160);
    assert_rgb(&theme.property, 222, 214, 207);
    assert_rgb(&theme.type_name, 240, 192, 168);
    assert_rgb(&theme.string, 164, 223, 174);
    assert_rgb(&theme.number, 213, 242, 136);
    assert_rgb(&theme.operator, 184, 215, 249);
    assert!(theme.type_name.bold);
  }

  #[test]
  fn code_light_assets_drive_word_categories() {
    for language in SUPPORTED {
      let lexicon = code_light(*language);
      assert!(
        !lexicon.keywords.is_empty()
          || !lexicon.builtins.is_empty()
          || !lexicon.constants.is_empty(),
        "{language:?} words"
      );
      assert!(!lexicon.operators.is_empty(), "{language:?} operators");
    }

    assert!(is_keyword(CodeLanguage::Rust, "fn"));
    assert!(is_builtin(CodeLanguage::Python, "print"));
    assert!(is_constant(CodeLanguage::JavaScript, "undefined"));
    assert!(is_operator_symbol(CodeLanguage::Shell, "&&"));
  }

  fn assert_rgb(style: &TextStyle, r: u8, g: u8, b: u8) {
    assert_eq!(style.foreground, Some(TextColor::Rgb { r, g, b }));
  }
}
