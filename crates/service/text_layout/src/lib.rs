//! Styled text wrapping, alignment, clipping, and terminal-cell measurements.
//!
//! # Examples
//!
//! ```rust
//! use tg_service_text_layout::{DrawTextParams, TextWrapMode, layout_text_lines, measure_draw_text};
//!
//! fn main() {
//!   let params = DrawTextParams {
//!     text: "Hello \u{4e16}\u{754c} wrap".to_string(),
//!     max_width: Some(6),
//!     wrap_mode: TextWrapMode::Auto,
//!     ..DrawTextParams::default()
//!   };
//!   let lines = layout_text_lines(&params);
//!   assert!(lines.len() > 1, "text wraps at width 6");
//!   assert!(lines.iter().all(|line| line.width <= 6));
//!   let (width, height) = measure_draw_text(&params);
//!   assert_eq!(height as usize, lines.len());
//!   println!("text_layout ok: {width}x{height}");
//! }
//! ```

use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use tg_core_cache::{CacheConfig, CacheOwnerId, CacheStats, RuntimeCache};
pub use tg_core_unicode::TextDirection;
use tg_core_unicode::{
  char_width, contains_rtl_or_bidi_controls, grapheme_columns, mirror_char,
  reorder_visual_graphemes,
};
pub use tg_service_rich_text::TextMode;
use tg_service_rich_text::{
  RichTextParams, RichTextSegment, RichTextService, TextColor, TextStyle,
};

/// Horizontal alignment within the longest resolved line of a text block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextAlign {
  /// Align each line to the left edge of the text block.
  #[default]
  Left,
  /// Center each line within the longest resolved line.
  Center,
  /// Align each line to the right edge of the longest resolved line.
  Right,
  /// Align each line to the logical start edge of the active writing direction.
  Start,
  /// Align each line to the logical end edge of the active writing direction.
  End,
}

impl TextAlign {
  /// Resolve logical [`TextAlign::Start`] and [`TextAlign::End`] against `direction`.
  ///
  /// Physical variants (`Left`, `Center`, `Right`) are returned unchanged.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_text_layout::{TextAlign, TextDirection};
  ///
  /// assert_eq!(TextAlign::Start.resolve(TextDirection::Ltr), TextAlign::Left);
  /// assert_eq!(TextAlign::Start.resolve(TextDirection::Rtl), TextAlign::Right);
  /// assert_eq!(TextAlign::End.resolve(TextDirection::Ltr), TextAlign::Right);
  /// assert_eq!(TextAlign::End.resolve(TextDirection::Rtl), TextAlign::Left);
  /// assert_eq!(TextAlign::Center.resolve(TextDirection::Rtl), TextAlign::Center);
  /// ```
  pub const fn resolve(self, direction: TextDirection) -> Self {
    match (self, direction) {
      (Self::Start, TextDirection::Ltr) | (Self::End, TextDirection::Rtl) => Self::Left,
      (Self::Start, TextDirection::Rtl) | (Self::End, TextDirection::Ltr) => Self::Right,
      (other, _) => other,
    }
  }
}

/// The rule used to wrap or clip text at the requested width.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextWrapMode {
  /// Ignore explicit line breaks and clip text when it exceeds the width limit.
  None,

  /// Wrap automatically using Unicode break opportunities, optional word preservation, and
  /// long-word fallback.
  Auto,

  /// Preserve explicit line breaks and clip each line at the width limit.
  #[default]
  Normal,
}

/// Configuration values controlling draw text behavior.
///
/// # Fields
///
/// * `x` - The horizontal coordinate in terminal cells.
/// * `y` - The vertical coordinate in terminal cells.
/// * `text` - The text to process or display.
/// * `text_mode` - The rule selecting plain, tagged, or prefix-triggered rich text.
/// * `params` - Optional named substitutions for rich-text formatting.
/// * `fg` - The foreground color override, or `None` to inherit the default.
/// * `bg` - The background color override, or `None` to inherit the default.
/// * `line_align` - Horizontal placement of each line within the longest resolved line.
/// * `text_direction` - Base writing direction for inline BiDi reordering and logical alignment.
/// * `wrap_mode` - The policy for wrapping or clipping text at the width limit.
/// * `non_truncate_word_wrap` - Whether words should be kept intact when a legal word wrap is
///   available.
/// * `max_width` - The optional line-width limit in terminal columns.
/// * `max_height` - The optional line-count limit in terminal rows.
/// * `overflow_marker` - Optional text replacing the visible ending when content is clipped.
/// * `bold` - Whether the bold text style is enabled.
/// * `italic` - Whether the italic text style is enabled.
/// * `underline` - Whether the underline text style is enabled.
/// * `strike` - Whether the strike text style is enabled.
/// * `blink` - Whether the blink text style is enabled.
/// * `reverse` - Whether the reverse text style is enabled.
/// * `hidden` - Whether the hidden text style is enabled.
/// * `dim` - Whether the dim text style is enabled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrawTextParams {
  /// The horizontal coordinate in terminal cells.
  pub x: u16,
  /// The vertical coordinate in terminal cells.
  pub y: u16,
  /// The text to process or display.
  pub text: String,
  /// The rule selecting plain, tagged, or prefix-triggered rich text.
  pub text_mode: TextMode,

  /// Optional named substitutions for rich-text formatting.
  pub params: Option<RichTextParams>,
  /// The foreground color override, or `None` to inherit the default.
  pub fg: Option<TextColor>,
  /// The background color override, or `None` to inherit the default.
  pub bg: Option<TextColor>,
  /// Horizontal placement of each line within the longest resolved line.
  pub line_align: TextAlign,
  /// Base writing direction for inline BiDi reordering and logical alignment.
  pub text_direction: TextDirection,
  /// The policy for wrapping or clipping text at the width limit.
  pub wrap_mode: TextWrapMode,
  /// Whether words should be kept intact when a legal word wrap is available.
  pub non_truncate_word_wrap: bool,
  /// The optional line-width limit in terminal columns.
  pub max_width: Option<u16>,
  /// The optional line-count limit in terminal rows.
  pub max_height: Option<u16>,
  /// Optional text replacing the visible ending when content is clipped.
  pub overflow_marker: Option<String>,
  /// Whether the bold text style is enabled.
  pub bold: bool,
  /// Whether the italic text style is enabled.
  pub italic: bool,
  /// Whether the underline text style is enabled.
  pub underline: bool,
  /// Whether the strike text style is enabled.
  pub strike: bool,
  /// Whether the blink text style is enabled.
  pub blink: bool,
  /// Whether the reverse text style is enabled.
  pub reverse: bool,
  /// Whether the hidden text style is enabled.
  pub hidden: bool,
  /// Whether the dim text style is enabled.
  pub dim: bool,
}

impl Default for DrawTextParams {
  fn default() -> Self {
    Self {
      x: 0,
      y: 0,
      text: String::new(),
      text_mode: TextMode::default(),
      params: None,
      fg: None,
      bg: None,
      line_align: TextAlign::default(),
      text_direction: TextDirection::default(),
      wrap_mode: TextWrapMode::default(),
      non_truncate_word_wrap: true,
      max_width: None,
      max_height: None,
      overflow_marker: None,
      bold: false,
      italic: false,
      underline: false,
      strike: false,
      blink: false,
      reverse: false,
      hidden: false,
      dim: false,
    }
  }
}

impl DrawTextParams {
  /// Create a draw text params initialized from `x`, `y`, `text`.
  ///
  /// # Arguments
  ///
  /// * `x` - The horizontal coordinate in terminal cells.
  /// * `y` - The vertical coordinate in terminal cells.
  /// * `text` - The text to process or display.
  pub fn new(x: u16, y: u16, text: impl Into<String>) -> Self {
    Self {
      x,
      y,
      text: text.into(),
      ..Default::default()
    }
  }

  /// Return the base text style configured by these draw parameters.
  pub fn text_style(&self) -> TextStyle {
    TextStyle {
      foreground: self.fg,
      background: self.bg,
      bold: self.bold,
      italic: self.italic,
      underline: self.underline,
      strike: self.strike,
      blink: self.blink,
      reverse: self.reverse,
      hidden: self.hidden,
      dim: self.dim,
    }
  }
}

/// One grapheme, its terminal width, and its resolved text style.
///
/// # Fields
///
/// * `source_offset` - The byte offset in the concatenated source segments, if present.
/// * `text` - The text to process or display.
/// * `width` - The width in terminal columns.
/// * `style` - The text style applied to the rendered content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyledGrapheme {
  /// The source byte offset; generated hyphens inherit their anchor, other markers use None.
  pub source_offset: Option<usize>,
  /// The text to process or display.
  pub text: String,
  /// The width in terminal columns.
  pub width: usize,
  /// The text style applied to the rendered content.
  pub style: TextStyle,
}

/// Shared graphemes of a resolved line. Mutation detaches the line from cached copies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LayoutItems(Arc<Vec<StyledGrapheme>>);

impl std::ops::Deref for LayoutItems {
  type Target = Vec<StyledGrapheme>;

  fn deref(&self) -> &Self::Target {
    &self.0
  }
}

impl std::ops::DerefMut for LayoutItems {
  fn deref_mut(&mut self) -> &mut Self::Target {
    Arc::make_mut(&mut self.0)
  }
}

impl IntoIterator for LayoutItems {
  type Item = StyledGrapheme;
  type IntoIter = std::vec::IntoIter<Self::Item>;

  fn into_iter(self) -> Self::IntoIter {
    Arc::unwrap_or_clone(self.0).into_iter()
  }
}

impl<'a> IntoIterator for &'a LayoutItems {
  type Item = &'a StyledGrapheme;
  type IntoIter = std::slice::Iter<'a, StyledGrapheme>;

  fn into_iter(self) -> Self::IntoIter {
    self.iter()
  }
}

/// One resolved line of styled graphemes and its occupied terminal width.
///
/// # Fields
///
/// * `items` - The ordered items retained by this owner.
/// * `width` - The width in terminal columns.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LayoutLine {
  /// The ordered graphemes, shared until mutated or consumed by value.
  pub items: LayoutItems,
  /// The width in terminal columns.
  pub width: usize,
}

impl LayoutLine {
  fn push(&mut self, item: StyledGrapheme) {
    self.width += item.width;
    self.items.push(item);
  }
}

#[derive(Clone, Debug)]
enum TextToken {
  Grapheme(StyledGrapheme),
  Newline,
}

struct CachedLayout {
  lines: Vec<LayoutLine>,
  size: (u16, u16),
}

#[derive(Clone)]
struct LayoutCacheKey {
  owner: CacheOwnerId,
  params: Arc<DrawTextParams>,
  segments: Option<Arc<[RichTextSegment]>>,
}

struct LayoutKeyRef<'a> {
  owner: CacheOwnerId,
  params: &'a DrawTextParams,
  segments: Option<&'a [RichTextSegment]>,
}

trait LayoutKeyView {
  fn owner(&self) -> CacheOwnerId;
  fn params(&self) -> &DrawTextParams;
  fn segments(&self) -> Option<&[RichTextSegment]>;
}

impl LayoutKeyView for LayoutCacheKey {
  fn owner(&self) -> CacheOwnerId {
    self.owner
  }

  fn params(&self) -> &DrawTextParams {
    &self.params
  }

  fn segments(&self) -> Option<&[RichTextSegment]> {
    self.segments.as_deref()
  }
}

impl LayoutKeyView for LayoutKeyRef<'_> {
  fn owner(&self) -> CacheOwnerId {
    self.owner
  }

  fn params(&self) -> &DrawTextParams {
    self.params
  }

  fn segments(&self) -> Option<&[RichTextSegment]> {
    self.segments
  }
}

impl PartialEq for dyn LayoutKeyView + '_ {
  fn eq(&self, other: &Self) -> bool {
    self.owner() == other.owner()
      && self.params() == other.params()
      && match (self.segments(), other.segments()) {
        (None, None) => true,
        (Some(left), Some(right)) => {
          left.len() == right.len()
            && left
              .iter()
              .zip(right)
              .all(|(a, b)| a.text == b.text && a.style == b.style)
        }
        _ => false,
      }
  }
}

impl Eq for dyn LayoutKeyView + '_ {}

impl Hash for dyn LayoutKeyView + '_ {
  fn hash<H: Hasher>(&self, state: &mut H) {
    let params = self.params();
    self.owner().hash(state);
    params.text.hash(state);
    std::mem::discriminant(&params.text_mode).hash(state);
    params.line_align.hash(state);
    params.text_direction.hash(state);
    std::mem::discriminant(&params.wrap_mode).hash(state);
    params.non_truncate_word_wrap.hash(state);
    params.max_width.hash(state);
    params.max_height.hash(state);
    params.overflow_marker.hash(state);
    if let Some(segments) = self.segments() {
      segments.len().hash(state);
      for segment in segments {
        segment.text.hash(state);
      }
    }
  }
}

impl PartialEq for LayoutCacheKey {
  fn eq(&self, other: &Self) -> bool {
    <dyn LayoutKeyView>::eq(self, other)
  }
}

impl Eq for LayoutCacheKey {}

impl Hash for LayoutCacheKey {
  fn hash<H: Hasher>(&self, state: &mut H) {
    <dyn LayoutKeyView>::hash(self, state);
  }
}

impl<'a> std::borrow::Borrow<dyn LayoutKeyView + 'a> for LayoutCacheKey {
  fn borrow(&self) -> &(dyn LayoutKeyView + 'a) {
    self
  }
}

thread_local! {
  static LAYOUTS: RefCell<RuntimeCache<LayoutCacheKey, Arc<CachedLayout>>> =
    RefCell::new(RuntimeCache::new(CacheConfig {
      max_entries: 1024,
      max_bytes: 32 * 1024 * 1024,
      protected_ratio_percent: 75,
    }));
}

fn resolved_layout<T>(
  owner: CacheOwnerId,
  params: &DrawTextParams,
  segments: Option<&[RichTextSegment]>,
  read: impl FnOnce(&[LayoutLine], (u16, u16)) -> T,
) -> T {
  let key = LayoutKeyRef {
    owner,
    params,
    segments,
  };
  let bytes = params.text.len().saturating_add(
    segments
      .unwrap_or_default()
      .iter()
      .fold(0usize, |total, part| total.saturating_add(part.text.len())),
  );
  let cacheable = bytes <= 4096 && segments.is_none_or(|parts| parts.len() <= 512);
  let key_view: &dyn LayoutKeyView = &key;

  if cacheable && let Some(hit) = LAYOUTS.with_borrow_mut(|cache| cache.get(key_view).cloned()) {
    return read(&hit.lines, hit.size);
  }

  let style = params.text_style();
  let tokens = match segments {
    Some(parts) => build_segment_tokens(parts, &style),
    None => build_text_tokens(params, &style),
  };
  let lines = layout_tokens(tokens, params, &style);
  let size = measure_lines(&lines);
  let result = read(&lines, size);

  if cacheable
    && lines.len() <= 512
    && lines.iter().map(|line| line.items.len()).sum::<usize>() <= 4096
  {
    let key = LayoutCacheKey {
      owner,
      params: Arc::new(params.clone()),
      segments: segments.map(|parts| Arc::<[RichTextSegment]>::from(parts.to_vec())),
    };
    let weight = estimate_layout_bytes(&key, &lines);
    LAYOUTS.with_borrow_mut(|cache| {
      cache.insert_owned(owner, key, Arc::new(CachedLayout { lines, size }), weight);
    });
  }
  result
}

fn estimate_layout_bytes(key: &LayoutCacheKey, lines: &[LayoutLine]) -> usize {
  let input_bytes = key.params.text.len().saturating_add(
    key
      .segments
      .as_deref()
      .unwrap_or_default()
      .iter()
      .fold(0usize, |total, part| total.saturating_add(part.text.len())),
  );
  lines.iter().fold(input_bytes, |total, line| {
    let line_bytes =
      line
        .items
        .iter()
        .fold(std::mem::size_of::<LayoutLine>(), |line_total, item| {
          line_total
            .saturating_add(std::mem::size_of::<StyledGrapheme>())
            .saturating_add(item.text.len())
        });
    total.saturating_add(line_bytes)
  })
}

/// Lay out text into styled terminal lines using the requested wrapping and clipping.
pub fn layout_text_lines(params: &DrawTextParams) -> Vec<LayoutLine> {
  layout_text_lines_owned(0, params)
}

/// Lay out text and associate its reusable cache entry with `owner`.
pub fn layout_text_lines_owned(owner: CacheOwnerId, params: &DrawTextParams) -> Vec<LayoutLine> {
  resolved_layout(owner, params, None, |lines, _| lines.to_vec())
}

/// Lay out styled segments while preserving grapheme widths and formatting boundaries.
pub fn layout_rich_text_segments(
  segments: &[RichTextSegment],
  params: &DrawTextParams,
) -> Vec<LayoutLine> {
  layout_rich_text_segments_owned(0, segments, params)
}

/// Lay out styled segments and associate their reusable cache entry with `owner`.
pub fn layout_rich_text_segments_owned(
  owner: CacheOwnerId,
  segments: &[RichTextSegment],
  params: &DrawTextParams,
) -> Vec<LayoutLine> {
  resolved_layout(owner, params, Some(segments), |lines, _| lines.to_vec())
}

/// Measure the terminal-cell footprint of text after draw-parameter resolution.
///
/// The width is the longest visible resolved line, which also sets the horizontal alignment
/// bounds. A width limit controls wrapping and clipping without padding the text block.
pub fn measure_draw_text(params: &DrawTextParams) -> (u16, u16) {
  measure_draw_text_owned(0, params)
}

/// Measure text and associate its reusable cache entry with `owner`.
pub fn measure_draw_text_owned(owner: CacheOwnerId, params: &DrawTextParams) -> (u16, u16) {
  resolved_layout(owner, params, None, |_, size| size)
}

/// Measure the terminal-cell footprint of styled text segments.
pub fn measure_rich_text_segments(
  segments: &[RichTextSegment],
  params: &DrawTextParams,
) -> (u16, u16) {
  measure_rich_text_segments_owned(0, segments, params)
}

/// Measure styled segments and associate their reusable cache entry with `owner`.
pub fn measure_rich_text_segments_owned(
  owner: CacheOwnerId,
  segments: &[RichTextSegment],
  params: &DrawTextParams,
) -> (u16, u16) {
  resolved_layout(owner, params, Some(segments), |_, size| size)
}

/// Remove all cached layouts associated with `owner` and return the number removed.
pub fn evict_cache_owner(owner: CacheOwnerId) -> usize {
  LAYOUTS.with_borrow_mut(|cache| cache.evict_owner(owner))
}

/// Return lookup counters and resident memory estimates for the layout cache.
pub fn cache_stats() -> CacheStats {
  LAYOUTS.with_borrow(|cache| cache.stats())
}

/// Measure text lines previously resolved by the layout service.
pub fn measure_lines(lines: &[LayoutLine]) -> (u16, u16) {
  let width = lines
    .iter()
    .map(|line| line.width)
    .max()
    .unwrap_or(0)
    .min(u16::MAX as usize) as u16;
  let height = if lines.iter().any(|line| !line.items.is_empty()) {
    lines.len().min(u16::MAX as usize) as u16
  } else {
    0
  };

  (width, height)
}

/// Parse styled graphemes into wrapping tokens while retaining hard line breaks and display
/// widths.
fn build_text_tokens(params: &DrawTextParams, style: &TextStyle) -> Vec<TextToken> {
  let rich_text =
    RichTextService::new().parse_mode(&params.text, params.text_mode, params.params.as_ref());
  build_segment_tokens(&rich_text.segments, style)
}

fn build_segment_tokens(segments: &[RichTextSegment], style: &TextStyle) -> Vec<TextToken> {
  let mut tokens = Vec::new();

  let mut source_offset = 0;
  for segment in segments {
    let merged = merge_style(style, &segment.style);
    append_tokens(&mut tokens, &segment.text, merged, source_offset);
    source_offset += segment.text.len();
  }
  tokens
}

fn append_tokens(
  tokens: &mut Vec<TextToken>,
  text: &str,
  style: TextStyle,
  mut source_offset: usize,
) {
  for (g, width) in grapheme_columns(text) {
    if g == "\n" {
      tokens.push(TextToken::Newline);
    } else {
      tokens.push(TextToken::Grapheme(StyledGrapheme {
        source_offset: Some(source_offset),
        text: g.to_owned(),
        width,
        style,
      }));
    }
    source_offset += g.len();
  }
}

/// Resolve token line breaks within the requested terminal width and wrapping policy.
///
/// # Arguments
///
/// * `tokens` - The tokens.
/// * `params` - The formatting or rendering parameters.
/// * `default_style` - The default style.
fn layout_tokens(
  tokens: Vec<TextToken>,
  params: &DrawTextParams,
  default_style: &TextStyle,
) -> Vec<LayoutLine> {
  if params.wrap_mode == TextWrapMode::Auto && params.non_truncate_word_wrap {
    return layout_tokens_auto(tokens, params, default_style);
  }

  let max_lines = params
    .max_height
    .map(|height| height as usize)
    .unwrap_or(usize::MAX);
  if max_lines == 0 {
    return Vec::new();
  }

  let max_width = params.max_width.map(|width| width as usize);
  let mut lines = Vec::new();
  let mut current = LayoutLine::default();
  let mut overflow = false;
  let mut overflow_style = None;

  let mut tokens = tokens.into_iter();
  while let Some(token) = tokens.next() {
    match token {
      TextToken::Newline => {
        if params.wrap_mode == TextWrapMode::None {
          continue;
        }
        lines.push(std::mem::take(&mut current));
        if lines.len() >= max_lines {
          overflow_style = first_grapheme_style(tokens.as_slice());
          overflow = overflow_style.is_some();
          break;
        }
      }
      TextToken::Grapheme(item) => {
        if let Some(limit) = max_width {
          if item.width > limit {
            overflow = true;
            overflow_style = Some(item.style);
            break;
          }

          if current.width + item.width > limit {
            if params.wrap_mode == TextWrapMode::Auto && current.width > 0 {
              lines.push(std::mem::take(&mut current));
              if lines.len() >= max_lines {
                overflow = true;
                overflow_style = Some(item.style);
                break;
              }
            } else {
              overflow = true;
              overflow_style = Some(item.style);
              break;
            }
          }
        }

        current.push(item);
      }
    }
  }

  if lines.len() < max_lines {
    lines.push(current);
  }

  if overflow && let Some(line) = lines.last_mut() {
    apply_overflow_marker(
      line,
      params.overflow_marker.as_deref(),
      max_width,
      overflow_style.as_ref().unwrap_or(default_style),
    );
  }

  reorder_visual_lines(&mut lines, params.text_direction);
  lines
}

fn layout_tokens_auto(
  tokens: Vec<TextToken>,
  params: &DrawTextParams,
  default_style: &TextStyle,
) -> Vec<LayoutLine> {
  let mut lines = Vec::new();
  let mut paragraph = Vec::new();

  for token in tokens {
    match token {
      TextToken::Grapheme(item) => paragraph.push(item),
      TextToken::Newline => {
        lines.extend(wrap_paragraph(
          &paragraph,
          params.max_width.map(|width| width as usize),
        ));
        paragraph.clear();
      }
    }
  }
  lines.extend(wrap_paragraph(
    &paragraph,
    params.max_width.map(|width| width as usize),
  ));

  let mut lines = limit_lines(lines, params, default_style);
  reorder_visual_lines(&mut lines, params.text_direction);
  lines
}

/// Apply inline BiDi visual reordering and RTL paired mirroring to each laid-out line.
fn reorder_visual_lines(lines: &mut [LayoutLine], direction: TextDirection) {
  for line in lines {
    reorder_visual_line(line, direction);
  }
}

/// Reorder a single laid-out line into visual order while preserving styles and source offsets.
fn reorder_visual_line(line: &mut LayoutLine, direction: TextDirection) {
  if line.items.is_empty() {
    return;
  }
  if direction == TextDirection::Ltr
    && line
      .items
      .iter()
      .all(|item| !contains_rtl_or_bidi_controls(&item.text))
  {
    return;
  }

  let graphemes: Vec<&str> = line.items.iter().map(|item| item.text.as_str()).collect();
  let visual_order = reorder_visual_graphemes(&graphemes, direction);
  let mut reordered = Vec::with_capacity(visual_order.len());
  let mut total_width = 0usize;

  for entry in visual_order {
    let mut item = line.items[entry.logical_index].clone();
    if entry.mirrored {
      let mut chars = item.text.chars();
      if let (Some(ch), None) = (chars.next(), chars.next()) {
        let mirrored = mirror_char(ch);
        if mirrored != ch {
          item.text = mirrored.to_string();
          item.width = char_width(mirrored);
        }
      }
    }
    total_width += item.width;
    reordered.push(item);
  }

  line.items = LayoutItems(Arc::new(reordered));
  line.width = total_width;
}

fn wrap_paragraph(items: &[StyledGrapheme], max_width: Option<usize>) -> Vec<LayoutLine> {
  let Some(max_width) = max_width else {
    return vec![line_from_items(items)];
  };

  if items.is_empty() {
    return vec![LayoutLine::default()];
  }

  let mut lines = Vec::new();
  let breaks = std::cell::OnceCell::new();
  let mut start = 0usize;
  let mut remaining_width = item_width(items);
  let mut word_end = 0;

  while start < items.len() {
    let next_start = skip_leading_whitespace(items, start);
    remaining_width -= item_width(&items[start..next_start]);
    start = next_start;
    if start >= items.len() {
      lines.push(LayoutLine::default());
      break;
    }

    if remaining_width <= max_width {
      lines.push(line_from_items(&items[start..]));
      break;
    }

    let (line, next_start) = if let Some((break_index, trim_end)) = best_break(
      items,
      breaks.get_or_init(|| line_breaks(items)),
      start,
      max_width,
    ) {
      (line_from_items(&items[start..trim_end]), break_index)
    } else {
      // Consecutive wraps inside a long word can reuse its original end.
      if start >= word_end && max_width > 1 {
        word_end = english_word_end(items, start);
      }
      hyphenate_english_word(items, start, word_end, max_width).unwrap_or_else(|| {
        let next_start = hard_break(items, start, max_width);
        (line_from_items(&items[start..next_start]), next_start)
      })
    };
    lines.push(line);
    remaining_width -= item_width(&items[start..next_start]);
    start = next_start;
  }

  lines
}

fn line_breaks(items: &[StyledGrapheme]) -> Vec<bool> {
  let plain = items
    .iter()
    .map(|item| item.text.as_str())
    .collect::<String>();
  let mut breaks = vec![false; items.len() + 1];
  let mut index = 0;
  let mut byte = 0usize;
  // Both iterators advance in byte order. Ignore breaks inside a grapheme.
  for (boundary, _) in unicode_linebreak::linebreaks(&plain) {
    while byte < boundary {
      byte += items[index].text.len();
      index += 1;
    }
    if byte == boundary {
      breaks[index] = true;
    }
  }
  breaks[items.len()] = true;
  breaks
}

fn best_break(
  items: &[StyledGrapheme],
  breaks: &[bool],
  start: usize,
  max_width: usize,
) -> Option<(usize, usize)> {
  let mut width = 0usize;
  let mut best = None;

  for index in start + 1..=items.len() {
    width += items[index - 1].width;
    if breaks[index] {
      if is_inside_english_word_break(items, index) {
        continue;
      }
      let trim_end = trim_trailing_whitespace(items, start, index);
      let trimmed_width = item_width(&items[start..trim_end]);
      if trim_end > start && trimmed_width <= max_width {
        best = Some((index, trim_end));
      }
    }
    if width > max_width {
      break;
    }
  }

  best
}

fn is_inside_english_word_break(items: &[StyledGrapheme], index: usize) -> bool {
  index > 0
    && index < items.len()
    && is_english_word_grapheme(&items[index - 1])
    && is_english_word_grapheme(&items[index])
}

fn hyphenate_english_word(
  items: &[StyledGrapheme],
  start: usize,
  end: usize,
  max_width: usize,
) -> Option<(LayoutLine, usize)> {
  if max_width <= 1 {
    return None;
  }

  let word_len = end.saturating_sub(start);
  if word_len < 8 {
    return None;
  }

  let available = max_width - 1;
  let mut best = None;
  let mut best_score = isize::MIN;
  let mut width = 0usize;

  for index in start..end {
    width += items[index].width;
    let prefix_len = index + 1 - start;
    let suffix_len = end - index - 1;
    if width > available {
      break;
    }
    if prefix_len < 3 || suffix_len < 3 {
      continue;
    }

    let score = hyphen_score(items, index, width, available);
    if score > best_score {
      best_score = score;
      best = Some(index + 1);
    }
  }

  let split = best?;
  let mut line = line_from_items(&items[start..split]);
  line.push(StyledGrapheme {
    source_offset: items[split - 1].source_offset,
    text: "-".to_string(),
    width: 1,
    style: items[split - 1].style,
  });
  Some((line, split))
}

fn hyphen_score(items: &[StyledGrapheme], index: usize, width: usize, available: usize) -> isize {
  let mut score = (available.saturating_sub(width) as isize) * -10;
  let current = items[index].text.as_str();
  let next = items
    .get(index + 1)
    .map(|item| item.text.as_str())
    .unwrap_or("");

  if current == "-" {
    score += 100;
  }
  if is_lower_ascii(current) && is_upper_ascii(next) {
    score += 80;
  }
  if current.chars().any(|ch| "aeiouAEIOU".contains(ch)) {
    score += 30;
  }

  score
}

fn hard_break(items: &[StyledGrapheme], start: usize, max_width: usize) -> usize {
  let mut width = 0usize;
  let mut end = start;
  while end < items.len() {
    let next_width = width + items[end].width;
    if end > start && next_width > max_width {
      break;
    }
    width = next_width;
    end += 1;
    if width >= max_width {
      break;
    }
  }
  end.max(start + 1).min(items.len())
}

fn limit_lines(
  mut lines: Vec<LayoutLine>,
  params: &DrawTextParams,
  default_style: &TextStyle,
) -> Vec<LayoutLine> {
  let max_lines = params
    .max_height
    .map(|height| height as usize)
    .unwrap_or(usize::MAX);
  if max_lines == 0 {
    return Vec::new();
  }

  let overflow = lines.len() > max_lines;
  if overflow {
    lines.truncate(max_lines);
    if let Some(line) = lines.last_mut() {
      let style = line
        .items
        .last()
        .map(|item| item.style)
        .unwrap_or_else(|| *default_style);
      apply_overflow_marker(
        line,
        params.overflow_marker.as_deref(),
        params.max_width.map(|width| width as usize),
        &style,
      );
    }
  }

  lines
}

fn line_from_items(items: &[StyledGrapheme]) -> LayoutLine {
  let mut line = LayoutLine::default();
  for item in items {
    line.push(item.clone());
  }
  line
}

fn item_width(items: &[StyledGrapheme]) -> usize {
  items.iter().map(|item| item.width).sum()
}

fn skip_leading_whitespace(items: &[StyledGrapheme], mut index: usize) -> usize {
  while index < items.len() && is_whitespace(&items[index]) {
    index += 1;
  }
  index
}

fn trim_trailing_whitespace(items: &[StyledGrapheme], start: usize, mut end: usize) -> usize {
  while end > start && is_whitespace(&items[end - 1]) {
    end -= 1;
  }
  end
}

fn is_whitespace(item: &StyledGrapheme) -> bool {
  item.text.chars().all(char::is_whitespace)
}

fn english_word_end(items: &[StyledGrapheme], start: usize) -> usize {
  let mut end = start;
  while end < items.len() && is_english_word_grapheme(&items[end]) {
    end += 1;
  }
  end
}

fn is_english_word_grapheme(item: &StyledGrapheme) -> bool {
  item
    .text
    .chars()
    .all(|ch| ch.is_ascii_alphabetic() || ch == '\'' || ch == '-')
}

fn is_lower_ascii(text: &str) -> bool {
  text.chars().all(|ch| ch.is_ascii_lowercase())
}

fn is_upper_ascii(text: &str) -> bool {
  text.chars().all(|ch| ch.is_ascii_uppercase())
}

fn first_grapheme_style(tokens: &[TextToken]) -> Option<TextStyle> {
  tokens.iter().find_map(|token| match token {
    TextToken::Grapheme(item) => Some(item.style),
    TextToken::Newline => None,
  })
}

/// Replace the clipped line ending with a marker while keeping the result inside the width limit.
///
/// # Arguments
///
/// * `line` - The line.
/// * `marker` - The marker.
/// * `max_width` - The max width in terminal columns.
/// * `style` - The text style applied to the rendered content.
fn apply_overflow_marker(
  line: &mut LayoutLine,
  marker: Option<&str>,
  max_width: Option<usize>,
  style: &TextStyle,
) {
  let Some(marker) = marker else {
    return;
  };
  if marker.is_empty() {
    return;
  }

  let available = max_width.unwrap_or(usize::MAX);
  if available == 0 {
    line.items.clear();
    line.width = 0;
    return;
  }

  let mut marker_items = marker_graphemes(marker, available, style);
  let marker_width: usize = marker_items.iter().map(|item| item.width).sum();
  if marker_width == 0 && marker_items.is_empty() {
    return;
  }

  while line.width.saturating_add(marker_width) > available {
    let Some(removed) = line.items.pop() else {
      break;
    };
    line.width = line.width.saturating_sub(removed.width);
  }

  if line.width.saturating_add(marker_width) > available {
    let remaining = available.saturating_sub(line.width);
    marker_items = marker_graphemes(marker, remaining, style);
  }

  for item in marker_items {
    line.push(item);
  }
}

/// Segment the overflow marker into styled graphemes with terminal display widths.
///
/// # Arguments
///
/// * `marker` - The marker.
/// * `max_width` - The max width in terminal columns.
/// * `style` - The text style applied to the rendered content.
fn marker_graphemes(marker: &str, max_width: usize, style: &TextStyle) -> Vec<StyledGrapheme> {
  let mut result = Vec::new();
  let mut width = 0usize;
  for (g, columns) in grapheme_columns(marker) {
    if width + columns > max_width {
      break;
    }
    width += columns;
    result.push(StyledGrapheme {
      source_offset: None,
      text: g.to_owned(),
      width: columns,
      style: *style,
    });
  }
  result
}

/// Combine explicit drawing overrides with the style already supplied by parsed text.
fn merge_style(base: &TextStyle, overrides: &TextStyle) -> TextStyle {
  let mut merged = *base;

  if overrides.foreground.is_some() {
    merged.foreground = overrides.foreground;
  }
  if overrides.background.is_some() {
    merged.background = overrides.background;
  }

  if overrides.bold {
    merged.bold = true;
  }
  if overrides.italic {
    merged.italic = true;
  }
  if overrides.underline {
    merged.underline = true;
  }
  if overrides.strike {
    merged.strike = true;
  }
  if overrides.blink {
    merged.blink = true;
  }
  if overrides.reverse {
    merged.reverse = true;
  }
  if overrides.hidden {
    merged.hidden = true;
  }
  if overrides.dim {
    merged.dim = true;
  }

  merged
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn cached_layout_matches_builder_and_detaches_mutations() {
    let mut p = DrawTextParams::new(0, 0, "f%{value:x} world");
    p.params = Some(RichTextParams::default());
    for change in 0..8 {
      match change {
        0 => {
          p.params
            .as_mut()
            .unwrap()
            .values
            .insert("x".into(), "中文".into());
        }
        1 => p.bold = true,
        2 => p.max_width = Some(4),
        3 => p.overflow_marker = Some("…".into()),
        4 => p.wrap_mode = TextWrapMode::Auto,
        5 => p.max_height = Some(1),
        6 => p.text_mode = TextMode::Plain,
        _ => p.text.push('!'),
      }
      let style = p.text_style();
      let expected = layout_tokens(build_text_tokens(&p, &style), &p, &style);
      assert_eq!(measure_draw_text(&p), measure_lines(&expected));
      let mut first = layout_text_lines(&p);
      let second = layout_text_lines(&p);
      assert!(Arc::ptr_eq(&first[0].items.0, &second[0].items.0));
      first[0].items.clear();
      assert_eq!(layout_text_lines(&p), expected);
    }
  }
  use tg_service_rich_text::{TerminalColor, TextColor};

  fn auto_lines(text: &str, width: u16) -> Vec<String> {
    let lines = layout_text_lines(&DrawTextParams {
      text: text.to_string(),
      wrap_mode: TextWrapMode::Auto,
      max_width: Some(width),
      ..Default::default()
    });
    lines
      .iter()
      .map(|line| line.items.iter().map(|item| item.text.as_str()).collect())
      .collect()
  }

  fn line_width(text: &str) -> usize {
    grapheme_columns(text).map(|(_, width)| width).sum()
  }

  #[test]
  fn text_modes_keep_layout_and_measurement_semantics_consistent() {
    let mut rich_params = RichTextParams::default();
    rich_params.values.insert("name".into(), "Ada".into());
    let base = DrawTextParams {
      text: "f%<b>{value:name}</b>".into(),
      params: Some(rich_params),
      ..Default::default()
    };

    let visible = |mode| {
      let params = DrawTextParams {
        text_mode: mode,
        ..base.clone()
      };
      let lines = layout_text_lines(&params);
      let text = lines
        .iter()
        .flat_map(|line| line.items.iter().map(|item| item.text.as_str()))
        .collect::<String>();
      assert_eq!(measure_draw_text(&params).1 as usize, lines.len());
      text
    };

    assert_eq!(visible(TextMode::Auto), "Ada");
    assert_eq!(visible(TextMode::Plain), "f%<b>{value:name}</b>");
    assert_eq!(visible(TextMode::Rich), "f%Ada");
  }

  #[test]
  fn owned_layout_cache_reports_hits_and_evicts_owner() {
    let owner = 0x5445_5854;
    let params = DrawTextParams::new(0, 0, "owner-scoped layout");
    let before = cache_stats();

    let first = layout_text_lines_owned(owner, &params);
    let second = layout_text_lines_owned(owner, &params);

    assert_eq!(first, second);
    let after = cache_stats();
    assert!(after.hits > before.hits);
    assert!(evict_cache_owner(owner) >= 1);
    assert_eq!(cache_stats().entries, after.entries.saturating_sub(1));
  }

  #[test]
  fn explicit_rich_mode_resolves_unprefixed_key_parameters() {
    let mut rich_params = RichTextParams::default();
    rich_params
      .key_actions
      .insert("warning.back".into(), vec![vec!["esc".into()]]);
    let params = DrawTextParams {
      text: "{key:warning.back} return".into(),
      params: Some(rich_params),
      ..Default::default()
    };

    assert_eq!(
      measure_draw_text(&params),
      (line_width(&params.text) as u16, 1)
    );
    let mut formatted = params;
    formatted.text_mode = TextMode::Rich;
    let visible = layout_text_lines(&formatted)
      .into_iter()
      .flat_map(|line| line.items.into_iter().map(|item| item.text))
      .collect::<String>();

    assert_eq!(formatted.text_mode, TextMode::Rich);
    assert_eq!(visible, "[Esc] return");
  }

  #[test]
  fn auto_wrap_keeps_normal_english_words() {
    assert_eq!(
      auto_lines("Hello world, this is a test.", 12),
      vec!["Hello world,", "this is a", "test."]
    );
  }

  #[test]
  fn auto_wrap_cjk_without_losing_text() {
    let input = "这是一个中文文本换行测试。";
    let lines = auto_lines(input, 10);

    assert!(lines.iter().all(|line| line_width(line) <= 10));
    assert_eq!(lines.join(""), input);
  }

  #[test]
  fn auto_wrap_keeps_long_mixed_security_text_complete() {
    let input = "当安全模式开启时，程序会限制部分高风险 API 的访问权限，以降低脚本对本地数据和系统环境造成影响的可能性。";
    let lines = auto_lines(input, 54);
    assert_eq!(lines.join("").replace(' ', ""), input.replace(' ', ""));
  }

  #[test]
  fn auto_wrap_mixed_text_keeps_ascii_words() {
    let lines = auto_lines("你好World，这是mixed text测试。", 12);

    assert!(lines.iter().all(|line| line_width(line) <= 12));
    assert!(lines.iter().any(|line| line.contains("World")));
    assert!(!lines.iter().any(|line| line == "Wor" || line == "ld"));
    assert!(!lines.iter().any(|line| line == "mix" || line == "ed"));
  }

  #[test]
  fn auto_wrap_respects_explicit_newlines() {
    assert_eq!(
      auto_lines("第一行\nSecond line mixed 中文", 12),
      vec!["第一行", "Second line", "mixed 中文"]
    );
  }

  #[test]
  fn auto_wrap_hyphenates_overlong_english_words() {
    let input = "SuperLongEnglishWordWithoutSpaces";
    let lines = auto_lines(input, 12);

    assert!(lines.iter().all(|line| line_width(line) <= 12));
    assert!(
      lines
        .iter()
        .take(lines.len() - 1)
        .all(|line| line.ends_with('-'))
    );
    assert_eq!(
      lines
        .iter()
        .map(|line| line.trim_end_matches('-'))
        .collect::<String>(),
      input
    );
  }

  #[test]
  fn auto_wrap_does_not_split_emoji_graphemes() {
    let input = "hello 👨‍👩‍👧‍👦 world";
    let lines = auto_lines(input, 8);

    assert!(lines.iter().all(|line| line_width(line) <= 8));
    assert!(lines.iter().any(|line| line.contains("👨‍👩‍👧‍👦")));
  }

  #[test]
  fn auto_wrap_preserves_rich_text_styles() {
    let lines = layout_text_lines(&DrawTextParams {
      text: "f%<fg:red>Hello</fg> <fg:blue>world</fg>".to_string(),
      wrap_mode: TextWrapMode::Auto,
      max_width: Some(6),
      ..Default::default()
    });

    assert_eq!(
      lines[0].items[0].style.foreground,
      Some(TextColor::Terminal(TerminalColor::Red))
    );
    assert_eq!(
      lines[1].items[0].style.foreground,
      Some(TextColor::Terminal(TerminalColor::Blue))
    );
  }

  #[test]
  fn draw_text_params_default_enables_non_truncate_word_wrap() {
    assert!(DrawTextParams::default().non_truncate_word_wrap);
  }

  #[test]
  fn auto_wrap_can_use_grapheme_wrapping() {
    let lines = layout_text_lines(&DrawTextParams {
      text: "Hello".to_string(),
      wrap_mode: TextWrapMode::Auto,
      non_truncate_word_wrap: false,
      max_width: Some(3),
      ..Default::default()
    });
    let text: Vec<String> = lines
      .iter()
      .map(|line| line.items.iter().map(|item| item.text.as_str()).collect())
      .collect();

    assert_eq!(text, vec!["Hel", "lo"]);
  }

  #[test]
  fn auto_wrap_keeps_rich_text_style_after_word_wrap() {
    let lines = layout_text_lines(&DrawTextParams {
      text: "f%If you need a backup via <fg:blue>[Settings -> Storage Management -> Export Data]</fg> first.".to_string(),
      wrap_mode: TextWrapMode::Auto,
      max_width: Some(48),
      ..Default::default()
    });
    let visible = lines
      .iter()
      .flat_map(|line| line.items.iter().map(|item| item.text.as_str()))
      .collect::<String>();

    assert!(visible.contains("Export Data"));
    assert!(
      lines
        .iter()
        .flat_map(|line| &line.items)
        .any(|item| item.text == "E"
          && item.style.foreground == Some(TextColor::Terminal(TerminalColor::Blue)))
    );
  }

  #[test]
  fn auto_wrap_does_not_break_inside_ascii_words() {
    let input = "Clearing this directory will permanently remove all contents. Missing files and directories will be recreated automatically.";
    let lines = auto_lines(input, 86);
    let joined_without_spaces = lines.join("").replace(' ', "");
    let input_without_spaces = input.replace(' ', "");

    assert_eq!(joined_without_spaces, input_without_spaces);
    assert!(!lines.iter().any(|line| line.ends_with(" wi")));
    assert!(!lines.iter().any(|line| line.starts_with("ll ")));
  }

  #[test]
  fn auto_wrap_keeps_rich_text_style_across_line_breaks() {
    let blue_text = "[Settings -> Storage Management -> Export Data]";
    let lines = layout_text_lines(&DrawTextParams {
      text: format!(
        "f%If you need to proceed, create a backup via <fg:blue>{}</fg> first.",
        blue_text
      ),
      wrap_mode: TextWrapMode::Auto,
      max_width: Some(76),
      ..Default::default()
    });
    let visible = lines
      .iter()
      .flat_map(|line| line.items.iter().map(|item| item.text.as_str()))
      .collect::<String>();

    let visible_no_spaces = visible.replace(' ', "");
    let blue_text_no_spaces = blue_text.replace(' ', "");
    assert!(visible_no_spaces.contains(&blue_text_no_spaces));
    let blue_styled_text = lines
      .iter()
      .flat_map(|line| &line.items)
      .filter(|item| item.style.foreground == Some(TextColor::Terminal(TerminalColor::Blue)))
      .map(|item| item.text.as_str())
      .collect::<String>();
    assert!(
      blue_styled_text
        .replace(' ', "")
        .contains(&blue_text_no_spaces)
    );
  }

  #[test]
  fn auto_wrap_keeps_warning_text_complete_across_many_widths() {
    let blue_text = "[Settings -> Storage Management -> Export Data]";
    let input = format!(
      "f%The cache/ directory stores all cached assets.\n\
Clearing this directory will permanently remove all contents. Missing files and directories will be recreated automatically, but all cached assets will be lost.\n\
If you need to proceed, it is recommended to create a backup via <fg:bright_blue>{}</fg> first.\n\
<fg:red>This action cannot be undone!</fg>",
      blue_text
    );
    let plain = "The cache/ directory stores all cached assets.\n\
Clearing this directory will permanently remove all contents. Missing files and directories will be recreated automatically, but all cached assets will be lost.\n\
If you need to proceed, it is recommended to create a backup via [Settings -> Storage Management -> Export Data] first.\n\
This action cannot be undone!";

    for width in [36, 48, 60, 76, 86, 100, 120] {
      let lines = layout_text_lines(&DrawTextParams {
        text: input.clone(),
        wrap_mode: TextWrapMode::Auto,
        max_width: Some(width),
        ..Default::default()
      });
      let visible = lines
        .iter()
        .flat_map(|line| line.items.iter().map(|item| item.text.as_str()))
        .collect::<String>();
      let blue_styled_text = lines
        .iter()
        .flat_map(|line| &line.items)
        .filter(|item| {
          item.style.foreground == Some(TextColor::Terminal(TerminalColor::BrightBlue))
        })
        .map(|item| item.text.as_str())
        .collect::<String>();

      assert_eq!(
        visible.replace([' ', '\n'], ""),
        plain.replace([' ', '\n'], "")
      );
      assert!(
        blue_styled_text
          .replace(' ', "")
          .contains(&blue_text.replace(' ', "")),
        "blue style lost at width {width}: {blue_styled_text:?}",
      );
      assert!(
        !lines.iter().any(|line| {
          let text = line
            .items
            .iter()
            .map(|item| item.text.as_str())
            .collect::<String>();
          text.ends_with(" wi")
            || text.starts_with("ll ")
            || text.ends_with("Manageme")
            || text.starts_with("nt ->")
            || text.ends_with("Manag")
            || text.starts_with("ement")
        }),
        "word was split at width {width}: {:?}",
        lines
          .iter()
          .map(|line| line
            .items
            .iter()
            .map(|item| item.text.as_str())
            .collect::<String>())
          .collect::<Vec<_>>()
      );
    }
  }

  fn line_text(line: &LayoutLine) -> String {
    line
      .items
      .iter()
      .map(|item| item.text.as_str())
      .collect::<String>()
  }

  #[test]
  fn text_align_resolves_logical_variants_against_direction() {
    assert_eq!(
      TextAlign::Start.resolve(TextDirection::Ltr),
      TextAlign::Left
    );
    assert_eq!(
      TextAlign::Start.resolve(TextDirection::Rtl),
      TextAlign::Right
    );
    assert_eq!(TextAlign::End.resolve(TextDirection::Ltr), TextAlign::Right);
    assert_eq!(TextAlign::End.resolve(TextDirection::Rtl), TextAlign::Left);
    assert_eq!(TextAlign::Left.resolve(TextDirection::Rtl), TextAlign::Left);
    assert_eq!(
      TextAlign::Right.resolve(TextDirection::Rtl),
      TextAlign::Right
    );
    assert_eq!(
      TextAlign::Center.resolve(TextDirection::Rtl),
      TextAlign::Center
    );
  }

  #[test]
  fn pure_ltr_layout_fast_path_preserves_order_and_source_offsets() {
    let lines = layout_text_lines(&DrawTextParams::new(0, 0, "Hello (world) 123"));
    assert_eq!(lines.len(), 1);
    assert_eq!(line_text(&lines[0]), "Hello (world) 123");
    let offsets: Vec<Option<usize>> = lines[0]
      .items
      .iter()
      .map(|item| item.source_offset)
      .collect();
    assert_eq!(
      offsets,
      (0.."Hello (world) 123".len()).map(Some).collect::<Vec<_>>()
    );
  }

  #[test]
  fn rtl_layout_reorders_arabic_and_hebrew_lines() {
    let arabic = layout_text_lines(&DrawTextParams {
      text: "مرحبا".into(),
      text_direction: TextDirection::Rtl,
      ..Default::default()
    });
    assert_eq!(line_text(&arabic[0]), "ابحرم");

    let hebrew = layout_text_lines(&DrawTextParams {
      text: "שלום".into(),
      text_direction: TextDirection::Rtl,
      ..Default::default()
    });
    assert_eq!(line_text(&hebrew[0]), "םולש");
  }

  #[test]
  fn rtl_mixed_line_keeps_embedded_latin_and_digits_forward_with_styles() {
    let lines = layout_text_lines(&DrawTextParams {
      text: "f%<fg:red>مرحبا</fg> <fg:blue>abc 123</fg>".into(),
      text_direction: TextDirection::Rtl,
      ..Default::default()
    });
    assert_eq!(lines.len(), 1);
    assert_eq!(line_text(&lines[0]), "abc 123 ابحرم");
    assert_eq!(lines[0].width, line_width("abc 123 ابحرم"));
    assert_eq!(
      lines[0].items[0].style.foreground,
      Some(TextColor::Terminal(TerminalColor::Blue))
    );
    assert_eq!(
      lines[0].items.last().unwrap().style.foreground,
      Some(TextColor::Terminal(TerminalColor::Red))
    );
    assert_eq!(lines[0].items.last().unwrap().source_offset, Some(0));
  }

  #[test]
  fn rtl_layout_mirrors_paired_brackets_and_ui_chevrons() {
    let parenthesized = layout_text_lines(&DrawTextParams {
      text: "(مرحبا)".into(),
      text_direction: TextDirection::Rtl,
      ..Default::default()
    });
    assert_eq!(line_text(&parenthesized[0]), "(ابحرم)");

    let chevron = layout_text_lines(&DrawTextParams {
      text: "❯ مرحبا".into(),
      text_direction: TextDirection::Rtl,
      ..Default::default()
    });
    assert_eq!(line_text(&chevron[0]), "ابحرم ❮");

    let auto_wrapped = layout_text_lines(&DrawTextParams {
      text: "(مرحبا)".into(),
      text_direction: TextDirection::Rtl,
      wrap_mode: TextWrapMode::Auto,
      max_width: Some(12),
      ..Default::default()
    });
    assert_eq!(line_text(&auto_wrapped[0]), "(ابحرم)");
  }

  #[test]
  fn layout_cache_distinguishes_ltr_and_rtl_directions() {
    let owner = 0x4249_4449;
    let ltr_params = DrawTextParams {
      text: "مرحبا !".into(),
      text_direction: TextDirection::Ltr,
      ..Default::default()
    };
    let rtl_params = DrawTextParams {
      text: "مرحبا !".into(),
      text_direction: TextDirection::Rtl,
      ..Default::default()
    };

    let ltr = layout_text_lines_owned(owner, &ltr_params);
    let rtl = layout_text_lines_owned(owner, &rtl_params);
    assert_eq!(line_text(&ltr[0]), "ابحرم !");
    assert_eq!(line_text(&rtl[0]), "! ابحرم");
    assert_eq!(layout_text_lines_owned(owner, &ltr_params), ltr);
    assert_eq!(layout_text_lines_owned(owner, &rtl_params), rtl);
    assert!(evict_cache_owner(owner) >= 2);
  }
}
