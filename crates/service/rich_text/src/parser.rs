//! Parser support for the rich text service.

use super::params::RichTextParams;
use super::{RichText, RichTextSegment, TextStyle, parse_text_color};
use tg_core_input::format_key_display;

pub(super) const RICH_TEXT_PREFIX: &str = "f%";

enum ParameterReadResult {
  Closed(String),
  Broken(String),
}

enum TagReadResult {
  Closed(String),
  Broken(String),
}

#[derive(Clone)]
pub(super) struct ParsedTemplate {
  parts: Vec<TemplatePart>,
  literal_bytes: usize,
}

impl ParsedTemplate {
  pub(super) fn estimated_bytes(&self) -> usize {
    self.parts.iter().fold(self.literal_bytes, |total, part| {
      let part_bytes = match part {
        TemplatePart::Literal(_) => 0,
        TemplatePart::Parameter(name) => name.len(),
        TemplatePart::Tag(CompiledTag::Unknown(tag)) => tag.len(),
        TemplatePart::Tag(_) => 0,
      };
      total.saturating_add(part_bytes)
    })
  }
}

#[derive(Clone)]
enum TemplatePart {
  Literal(String),
  Parameter(String),
  Tag(CompiledTag),
}

#[derive(Clone)]
enum CompiledTag {
  Reset,
  ClearForeground,
  ClearBackground,
  Enable(&'static str),
  Disable(&'static str),
  SetForeground(super::TextColor),
  ReverseForeground,
  SetBackground(super::TextColor),
  ReverseBackground,
  Unknown(String),
}

/// Parse tagged text only when automatic-mode syntax explicitly enables rich formatting.
#[cfg(test)]
fn parse_auto(text: &str, params: Option<&RichTextParams>) -> RichText {
  if let Some(body) = text.strip_prefix(RICH_TEXT_PREFIX) {
    render_template(&compile_template(body), params)
  } else if text.starts_with(r"\f") {
    plain_text(&text[1..])
  } else {
    plain_text(text)
  }
}

/// Treat the input as literal text without interpreting formatting tags.
pub(super) fn parse_plain(text: &str) -> RichText {
  plain_text(text)
}

fn plain_text(text: &str) -> RichText {
  RichText {
    segments: vec![RichTextSegment {
      text: text.to_string(),
      style: TextStyle::default(),
    }],
  }
}

pub(super) fn compile_template(text: &str) -> ParsedTemplate {
  let mut parts = Vec::new();
  let mut literal = String::new();
  let mut literal_bytes = 0;
  let mut chars = text.chars().peekable();

  while let Some(ch) = chars.next() {
    if ch == '\\' {
      if let Some(escaped) = read_escaped_char(&mut chars) {
        literal.push(escaped);
      } else {
        literal.push(ch);
      }
      continue;
    }

    if ch == '{' {
      match read_parameter_name(&mut chars) {
        ParameterReadResult::Closed(name) => {
          push_template_literal(&mut parts, &mut literal, &mut literal_bytes);
          parts.push(TemplatePart::Parameter(name));
        }
        ParameterReadResult::Broken(content) => {
          literal.push('{');
          literal.push_str(&content);
        }
      }
      continue;
    }

    if ch == '<' {
      match read_tag(&mut chars) {
        TagReadResult::Closed(tag) => {
          push_template_literal(&mut parts, &mut literal, &mut literal_bytes);
          parts.push(TemplatePart::Tag(compile_tag(&tag)));
        }
        TagReadResult::Broken(content) => {
          literal.push('<');
          literal.push_str(&content);
        }
      }
      continue;
    }

    literal.push(ch);
  }

  push_template_literal(&mut parts, &mut literal, &mut literal_bytes);
  ParsedTemplate {
    parts,
    literal_bytes,
  }
}

fn push_template_literal(
  parts: &mut Vec<TemplatePart>,
  literal: &mut String,
  byte_count: &mut usize,
) {
  if !literal.is_empty() {
    *byte_count = byte_count.saturating_add(literal.len());
    parts.push(TemplatePart::Literal(std::mem::take(literal)));
  }
}

pub(super) fn render_template(
  template: &ParsedTemplate,
  params: Option<&RichTextParams>,
) -> RichText {
  let mut segments = Vec::with_capacity(template.parts.len());
  let mut output = String::with_capacity(template.literal_bytes);
  let mut current_style = TextStyle::default();

  for part in &template.parts {
    match part {
      TemplatePart::Literal(text) => output.push_str(text),
      TemplatePart::Parameter(name) => write_resolved_parameter(&mut output, name, params),
      TemplatePart::Tag(tag) => {
        flush_segment(&mut segments, &mut output, &current_style);
        apply_compiled_tag(tag, &mut current_style, &mut output);
      }
    }
  }

  flush_segment(&mut segments, &mut output, &current_style);
  RichText { segments }
}

fn read_parameter_name<I>(chars: &mut std::iter::Peekable<I>) -> ParameterReadResult
where
  I: Iterator<Item = char>,
{
  let mut name = String::new();

  while let Some(next) = chars.peek() {
    if *next == '{' {
      return ParameterReadResult::Broken(name);
    }

    let ch = chars.next().unwrap();

    if ch == '\\' {
      if let Some(escaped) = read_escaped_char(chars) {
        name.push(escaped);
      } else {
        name.push(ch);
      }
      continue;
    }

    if ch == '}' {
      return ParameterReadResult::Closed(name);
    }

    name.push(ch);
  }

  ParameterReadResult::Broken(name)
}

fn write_resolved_parameter(output: &mut String, name: &str, params: Option<&RichTextParams>) {
  if name.is_empty() {
    output.push_str("{}");
    return;
  }

  if let Some(value) = resolve_parameter(name, params) {
    output.push_str(&value);
  } else {
    output.push('{');
    output.push_str(name);
    output.push('}');
  }
}

fn resolve_parameter(name: &str, params: Option<&RichTextParams>) -> Option<String> {
  if let Some((ns, key)) = name.split_once(':') {
    match ns {
      "value" => resolve_value(key, params),
      "key" => resolve_key(key, params),
      "key_default" => resolve_default_key(key, params),
      _ => None,
    }
  } else {
    None
  }
}

fn resolve_value(key: &str, params: Option<&RichTextParams>) -> Option<String> {
  params.and_then(|p| p.values.get(key)).cloned()
}

fn resolve_key(action: &str, params: Option<&RichTextParams>) -> Option<String> {
  let patterns = params?.key_actions.get(action)?;
  Some(format_key_parameter(patterns))
}

fn resolve_default_key(action: &str, params: Option<&RichTextParams>) -> Option<String> {
  let patterns = params?.key_default_actions.get(action)?;
  Some(format_key_parameter(patterns))
}

fn format_key_parameter(patterns: &[Vec<String>]) -> String {
  if patterns.is_empty() {
    "[]".to_string()
  } else {
    format_key_display(patterns)
  }
}

fn read_tag<I>(chars: &mut std::iter::Peekable<I>) -> TagReadResult
where
  I: Iterator<Item = char>,
{
  let mut tag = String::new();

  while let Some(next) = chars.peek() {
    if *next == '<' {
      return TagReadResult::Broken(tag);
    }

    let ch = chars.next().unwrap();

    if ch == '\\' {
      if let Some(escaped) = read_escaped_char(chars) {
        tag.push(escaped);
      } else {
        tag.push(ch);
      }
      continue;
    }

    if ch == '>' {
      return TagReadResult::Closed(tag);
    }

    tag.push(ch);
  }

  TagReadResult::Broken(tag)
}

fn read_escaped_char<I>(chars: &mut std::iter::Peekable<I>) -> Option<char>
where
  I: Iterator<Item = char>,
{
  let next = chars.peek()?;
  match next {
    '{' | '}' | '<' | '>' | '\\' => chars.next(),
    _ => None,
  }
}

fn flush_segment(segments: &mut Vec<RichTextSegment>, output: &mut String, style: &TextStyle) {
  if output.is_empty() {
    return;
  }
  segments.push(RichTextSegment {
    text: std::mem::take(output),
    style: *style,
  });
}

fn compile_tag(tag: &str) -> CompiledTag {
  let normalized = tag.trim();
  match normalized {
    "reset" => return CompiledTag::Reset,
    "/fg" => return CompiledTag::ClearForeground,
    "/bg" => return CompiledTag::ClearBackground,
    _ => {}
  }

  if let Some(name) = normalized.strip_prefix('/') {
    return known_style_tag(name.trim()).map_or_else(
      || CompiledTag::Unknown(tag.to_string()),
      CompiledTag::Disable,
    );
  }

  if let Some(color_value) = normalized.strip_prefix("fg:") {
    return match color_value.trim() {
      "reverse" => CompiledTag::ReverseForeground,
      _ => parse_text_color(color_value).map_or_else(
        || CompiledTag::Unknown(tag.to_string()),
        CompiledTag::SetForeground,
      ),
    };
  }

  if let Some(color_value) = normalized.strip_prefix("bg:") {
    return match color_value.trim() {
      "reverse" => CompiledTag::ReverseBackground,
      _ => parse_text_color(color_value).map_or_else(
        || CompiledTag::Unknown(tag.to_string()),
        CompiledTag::SetBackground,
      ),
    };
  }

  known_style_tag(normalized).map_or_else(
    || CompiledTag::Unknown(tag.to_string()),
    CompiledTag::Enable,
  )
}

fn known_style_tag(name: &str) -> Option<&'static str> {
  match name {
    "bold" | "b" => Some("bold"),
    "italic" | "i" => Some("italic"),
    "underline" | "u" => Some("underline"),
    "strike" | "s" => Some("strike"),
    "blink" | "l" => Some("blink"),
    "reverse" | "r" => Some("reverse"),
    "hidden" | "h" => Some("hidden"),
    "dim" | "d" => Some("dim"),
    _ => None,
  }
}

fn apply_compiled_tag(tag: &CompiledTag, current_style: &mut TextStyle, output: &mut String) {
  match tag {
    CompiledTag::Reset => current_style.reset(),
    CompiledTag::ClearForeground => current_style.clear_foreground(),
    CompiledTag::ClearBackground => current_style.clear_background(),
    CompiledTag::Enable(name) => {
      current_style.enable_style(name);
    }
    CompiledTag::Disable(name) => {
      current_style.disable_style(name);
    }
    CompiledTag::SetForeground(color) => current_style.set_foreground(*color),
    CompiledTag::ReverseForeground => current_style.reverse_foreground(),
    CompiledTag::SetBackground(color) => current_style.set_background(*color),
    CompiledTag::ReverseBackground => current_style.reverse_background(),
    CompiledTag::Unknown(tag) => {
      output.push('<');
      output.push_str(tag);
      output.push('>');
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn plain_formatted_fast_path_preserves_escapes_and_empty_segments() {
    assert!(parse_auto("f%", None).segments.is_empty());
    for (source, visible) in [
      ("f%a{value:x}", "a{value:x}"),
      (r"f%a\<b>", "a<b>"),
      ("f%{<b>}", "{<b>}"),
    ] {
      assert_eq!(parse_auto(source, None).segments[0].text, visible);
    }
  }
  use crate::{TerminalColor, TextColor};
  use std::collections::HashMap;

  fn make_params(
    values: HashMap<String, String>,
    key_actions: HashMap<String, Vec<Vec<String>>>,
  ) -> RichTextParams {
    RichTextParams {
      values,
      key_default_actions: key_actions.clone(),
      key_actions,
    }
  }

  #[test]
  fn key_param_single() {
    let mut ka = HashMap::new();
    ka.insert("jump".to_string(), vec![vec!["shift".to_string()]]);
    let params = RichTextParams::from_key_actions(&ka);
    let rt = parse_auto("f%{key:jump}", Some(&params));
    assert_eq!(rt.segments[0].text, "[LShift]");
  }

  #[test]
  fn key_and_key_default_use_separate_maps() {
    let user = HashMap::from([("jump".to_string(), vec![vec!["j".to_string()]])]);
    let defaults = HashMap::from([("jump".to_string(), vec![vec!["space".to_string()]])]);
    let params = RichTextParams::from_key_action_maps(&user, &defaults);
    let rt = parse_auto("f%{key:jump}/{key_default:jump}", Some(&params));
    assert_eq!(rt.segments[0].text, "[J]/[Space]");
  }

  #[test]
  fn key_placeholders_use_the_shared_side_specific_modifier_display() {
    let user = HashMap::from([(
      "jump".to_string(),
      vec![vec!["left_ctrl".into(), "j".into()]],
    )]);
    let defaults = HashMap::from([(
      "jump".to_string(),
      vec![vec!["right_shift".into(), "k".into()]],
    )]);
    let params = RichTextParams::from_key_action_maps(&user, &defaults);
    let rendered = parse_auto("f%{key:jump}/{key_default:jump}", Some(&params));
    let expected = format!(
      "{}/{}",
      format_key_display(&user["jump"]),
      format_key_display(&defaults["jump"])
    );

    assert_eq!(rendered.segments[0].text, expected);
  }

  #[test]
  fn empty_key_parameter_is_visible() {
    let keys = HashMap::from([("optional".to_string(), Vec::new())]);
    let params = RichTextParams::from_key_actions(&keys);
    let rt = parse_auto("f%{key:optional}/{key_default:optional}", Some(&params));
    assert_eq!(rt.segments[0].text, "[]/[]");
  }

  #[test]
  fn package_key_params_do_not_resolve_values() {
    let mut ka = HashMap::new();
    ka.insert("move_up".to_string(), vec![vec!["w".to_string()]]);
    let params = RichTextParams::from_key_actions(&ka);
    let rt = parse_auto("f%{key:move_up} {value:name}", Some(&params));
    assert_eq!(rt.segments[0].text, "[W] {value:name}");
  }

  #[test]
  fn key_param_multi_pattern() {
    let mut ka = HashMap::new();
    ka.insert(
      "move".to_string(),
      vec![
        vec!["d".to_string()],
        vec!["left".to_string(), "shift".to_string()],
      ],
    );
    let params = make_params(HashMap::new(), ka);
    let rt = parse_auto("f%{key:move}", Some(&params));
    assert_eq!(rt.segments[0].text, "[D]/[LShift + ←]");
  }

  #[test]
  fn value_param() {
    let mut values = HashMap::new();
    values.insert("name".to_string(), "Alice".to_string());
    let params = make_params(values, HashMap::new());
    let rt = parse_auto("f%{value:name}", Some(&params));
    assert_eq!(rt.segments[0].text, "Alice");
  }

  #[test]
  fn value_parameters_require_an_explicit_namespace() {
    let mut values = HashMap::new();
    values.insert("name".to_string(), "Bob".to_string());
    let params = make_params(values, HashMap::new());
    let rt = parse_auto("f%{name}", Some(&params));
    assert_eq!(rt.segments[0].text, "{name}");
  }

  #[test]
  fn key_not_found_keeps_original() {
    let params = make_params(HashMap::new(), HashMap::new());
    let rt = parse_auto("f%{key:unknown}", Some(&params));
    assert_eq!(rt.segments[0].text, "{key:unknown}");
  }

  #[test]
  fn mixed_value_and_key() {
    let mut values = HashMap::new();
    values.insert("action".to_string(), "Jump".to_string());
    let mut ka = HashMap::new();
    ka.insert("jump".to_string(), vec![vec!["space".to_string()]]);
    let params = make_params(values, ka);
    let rt = parse_auto("f%{value:action}: press {key:jump}", Some(&params));
    assert_eq!(rt.segments[0].text, "Jump: press [Space]");
  }

  #[test]
  fn reverse_explicit_rgb_foreground_and_background() {
    let rt = parse_auto(
      "f%<fg:#102030><bg:rgb(1,2,3)>A<fg:reverse><bg:reverse>B",
      None,
    );

    assert_eq!(rt.segments.len(), 2);
    assert_eq!(
      rt.segments[0].style.foreground,
      Some(TextColor::Rgb {
        r: 0x10,
        g: 0x20,
        b: 0x30,
      })
    );
    assert_eq!(
      rt.segments[1].style.foreground,
      Some(TextColor::Rgb {
        r: 0xef,
        g: 0xdf,
        b: 0xcf,
      })
    );
    assert_eq!(
      rt.segments[1].style.background,
      Some(TextColor::Rgb {
        r: 254,
        g: 253,
        b: 252,
      })
    );
  }

  #[test]
  fn reverse_keeps_terminal_colors_and_is_not_rendered() {
    let rt = parse_auto("f%<fg:red>A<fg:reverse>B<bg:reverse>C", None);

    assert_eq!(rt.segments.len(), 3);
    assert_eq!(
      rt.segments[2].style.foreground,
      Some(TextColor::Terminal(TerminalColor::Red))
    );
    assert_eq!(rt.segments[2].style.background, None);
    assert_eq!(
      rt.segments
        .iter()
        .map(|segment| segment.text.as_str())
        .collect::<String>(),
      "ABC"
    );
  }

  #[test]
  fn semantic_color_aliases_apply_to_foreground_and_background() {
    let rt = parse_auto("f%<fg:gray>A<fg:bright_gray>B<fg:white><bg:grey>C", None);

    assert_eq!(
      rt.segments[0].style.foreground,
      Some(TextColor::Terminal(TerminalColor::BrightBlack))
    );
    assert_eq!(
      rt.segments[1].style.foreground,
      Some(TextColor::Terminal(TerminalColor::White))
    );
    assert_eq!(
      rt.segments[2].style.foreground,
      Some(TextColor::Terminal(TerminalColor::BrightWhite))
    );
    assert_eq!(
      rt.segments[2].style.background,
      Some(TextColor::Terminal(TerminalColor::BrightBlack))
    );
  }
}
