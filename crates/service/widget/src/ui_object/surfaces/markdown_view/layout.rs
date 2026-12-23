//! Width-aware Markdown rows shared by measurement, rendering and text conversion.

use super::super::table::{
  TableBorderStyle, format_table_border, resolve_balanced_column_widths, table_box_glyphs,
};
use super::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use tg_core_cache::{CacheConfig, CacheOwnerId, CacheStats, RuntimeCache};

// Explicit layout callers need the same reuse as retained views, including across scroll frames.
struct Document {
  layout: MarkdownLayout,
}

#[derive(Clone)]
struct DocumentKey {
  owner: CacheOwnerId,
  options: MarkdownViewOptions,
  width: u16,
  overflow: bool,
}

impl PartialEq for DocumentKey {
  fn eq(&self, other: &Self) -> bool {
    self.owner == other.owner
      && self.options == other.options
      && self.width == other.width
      && self.overflow == other.overflow
  }
}

impl Eq for DocumentKey {}

impl Hash for DocumentKey {
  fn hash<H: Hasher>(&self, state: &mut H) {
    self.owner.hash(state);
    self.options.markdown.hash(state);
    self.width.hash(state);
    self.overflow.hash(state);
  }
}

thread_local! {
  static DOCUMENTS: RefCell<RuntimeCache<DocumentKey, Document>> = RefCell::new(RuntimeCache::new(
    CacheConfig {
      max_entries: 4,
      max_bytes: 32 * 1024 * 1024,
      protected_ratio_percent: 75,
    },
  ));
}

/// Laid-out Markdown rows with exact link rectangles and measured content dimensions.
#[derive(Clone, Debug, Default)]
pub struct MarkdownLayout {
  rows: Arc<Vec<Row>>,
  size: Size,
}
#[derive(Clone, Debug, Default)]
struct Row {
  segments: Vec<RichTextSegment>,
  links: Vec<(u16, u16, String, String)>,
}
impl MarkdownLayout {
  /// Return the complete content size in terminal cells.
  pub fn size(&self) -> Size {
    self.size
  }
  fn push(&mut self, row: Row) {
    if self.rows.len() >= u16::MAX as usize {
      return;
    }
    self.size.width = self.size.width.max(
      row
        .segments
        .iter()
        .map(|segment| display_width(&segment.text))
        .sum::<usize>()
        .min(u16::MAX as usize) as u16,
    );
    Arc::make_mut(&mut self.rows).push(row);
    self.size.height = self.rows.len() as u16;
  }
}
impl MarkdownService {
  /// Lay out Markdown with optional horizontal overflow and continuation indentation.
  ///
  /// # Arguments
  ///
  /// * `options` - The document text and styles.
  /// * `width` - The content viewport width in cells.
  /// * `allow_overflow` - Whether to preserve natural line widths instead of soft wrapping.
  /// * `code` - The syntax highlighting service.
  pub fn layout(
    &self,
    options: &MarkdownViewOptions,
    width: u16,
    allow_overflow: bool,
    code: &CodeHighlightService,
  ) -> MarkdownLayout {
    self.layout_owned(0, options, width, allow_overflow, code)
  }

  /// Lay out a Markdown document and associate any retained result with `owner`.
  pub fn layout_owned(
    &self,
    owner: CacheOwnerId,
    options: &MarkdownViewOptions,
    width: u16,
    allow_overflow: bool,
    code: &CodeHighlightService,
  ) -> MarkdownLayout {
    let key = DocumentKey {
      owner,
      options: options.clone(),
      width,
      overflow: allow_overflow,
    };
    DOCUMENTS.with_borrow_mut(|documents| {
      if let Some(hit) = documents.get(&key) {
        return hit.layout.clone();
      }

      let layout = self.build_layout(options, width, allow_overflow, code);
      if options.markdown.len() > 512 * 1024 || layout.rows.len() > 4096 {
        return layout;
      }
      let retained_bytes = document_weight(options, &layout);
      if retained_bytes <= 1024 * 1024 {
        documents.insert_owned(
          owner,
          key,
          Document {
            layout: layout.clone(),
          },
          retained_bytes,
        );
      }
      layout
    })
  }

  /// Remove cached Markdown layouts associated with `owner` and return the number removed.
  pub fn evict_cache_owner(&self, owner: CacheOwnerId) -> usize {
    DOCUMENTS.with_borrow_mut(|documents| documents.evict_owner(owner))
  }

  /// Return lookup counters and resident capacity estimates for Markdown layouts.
  pub fn cache_stats(&self) -> CacheStats {
    DOCUMENTS.with_borrow(|documents| documents.stats())
  }

  fn build_layout(
    &self,
    options: &MarkdownViewOptions,
    width: u16,
    allow_overflow: bool,
    code: &CodeHighlightService,
  ) -> MarkdownLayout {
    let mut result = MarkdownLayout::default();
    if width == 0 {
      return result;
    }
    for block in parse_markdown(options, code) {
      match block {
        MdBlock::Text {
          segments,
          links,
          continuation,
        } => text_rows(
          &mut result,
          &segments,
          &links,
          &continuation,
          width,
          allow_overflow,
        ),
        MdBlock::Blank => result.push(Row::default()),
        MdBlock::Rule => result.push(row(
          "─".repeat(width as usize),
          &options.theme.horizontal_rule,
        )),
        MdBlock::Code {
          language,
          code: source,
        } => {
          let mut content = MarkdownLayout::default();
          let inner = width.saturating_sub(2).max(1);
          let expanded = source.trim_end_matches('\n').replace('\t', "    ");
          for (line, segments) in
            expanded
              .split('\n')
              .zip(code_rows(&expanded, language.as_deref(), options, code))
          {
            let indent = line[..line.len() - line.trim_start().len()].to_owned();
            text_rows(
              &mut content,
              &segments,
              &[],
              &[RichTextSegment {
                text: indent,
                style: options.theme.code_block,
              }],
              inner,
              allow_overflow,
            );
          }
          let columns = content
            .size
            .width
            .max(if allow_overflow { 1 } else { inner });
          let glyphs = table_box_glyphs(TableBorderStyle::Single);
          let label = language.as_deref().unwrap_or("");
          let top = if !label.is_empty() && display_width(label) + 2 <= columns as usize {
            format!(
              "{}{} {}{}{}",
              glyphs.top_left,
              glyphs.outer_h,
              label,
              glyphs
                .outer_h
                .repeat(columns as usize - display_width(label) - 2),
              glyphs.top_right
            )
          } else {
            format_table_border(TableBorderStyle::Single, &[columns], BoxGridEdge::Top)
          };
          result.push(row(top, &options.theme.code_border));
          for mut line in Arc::unwrap_or_clone(content.rows) {
            let line_width = line
              .segments
              .iter()
              .map(|segment| display_width(&segment.text))
              .sum::<usize>();
            line
              .segments
              .insert(0, segment(glyphs.outer_v, &options.theme.code_border));
            line.segments.push(segment(
              &" ".repeat((columns as usize).saturating_sub(line_width)),
              &options.theme.code_block,
            ));
            line
              .segments
              .push(segment(glyphs.outer_v, &options.theme.code_border));
            result.push(line);
          }
          result.push(row(
            format_table_border(TableBorderStyle::Single, &[columns], BoxGridEdge::Bottom),
            &options.theme.code_border,
          ));
        }
        MdBlock::Table { rows, aligns } => {
          let count = rows.iter().map(Vec::len).max().unwrap_or(0);
          if count == 0 {
            continue;
          }
          let glyphs = table_box_glyphs(TableBorderStyle::Single);
          let widths = resolve_balanced_column_widths(&rows, width, count, allow_overflow);
          result.push(row(
            format_table_border(TableBorderStyle::Single, &widths, BoxGridEdge::Top),
            &options.theme.table_border,
          ));
          for (index, cells) in rows.iter().enumerate() {
            let style = if index == 0 {
              &options.theme.table_header
            } else {
              &options.theme.paragraph
            };
            let laid = cells
              .iter()
              .enumerate()
              .map(|(column, text)| {
                let mut lines = MarkdownLayout::default();
                text_rows(
                  &mut lines,
                  &[segment(text, style)],
                  &[],
                  &[],
                  widths[column],
                  allow_overflow,
                );
                Arc::unwrap_or_clone(lines.rows)
              })
              .collect::<Vec<_>>();
            let height = laid.iter().map(Vec::len).max().unwrap_or(1).max(1);
            for line in 0..height {
              let mut output = row(glyphs.outer_v.into(), &options.theme.table_border);
              for (column, width) in widths.iter().enumerate() {
                let content = laid
                  .get(column)
                  .and_then(|lines| lines.get(line))
                  .cloned()
                  .unwrap_or_default();
                let used = content
                  .segments
                  .iter()
                  .map(|segment| display_width(&segment.text))
                  .sum::<usize>();
                let padding = (*width as usize).saturating_sub(used);
                let left = match aligns.get(column) {
                  Some(TextAlign::Right) => padding,
                  Some(TextAlign::Center) => padding / 2,
                  _ => 0,
                };
                output.segments.push(segment(&" ".repeat(left), style));
                output.segments.extend(content.segments);
                output
                  .segments
                  .push(segment(&" ".repeat(padding - left), style));
                output
                  .segments
                  .push(segment(glyphs.outer_v, &options.theme.table_border));
              }
              result.push(output);
            }
            result.push(row(
              format_table_border(
                TableBorderStyle::Single,
                &widths,
                if index + 1 == rows.len() {
                  BoxGridEdge::Bottom
                } else {
                  BoxGridEdge::Middle
                },
              ),
              &options.theme.table_border,
            ));
          }
        }
      }
    }
    if !allow_overflow {
      result.size.width = result.size.width.min(width);
    }
    result
  }

  /// Render laid-out Markdown inside `layer` and register its links.
  ///
  /// # Arguments
  ///
  /// * `pool` - The owning widget pool.
  /// * `id` - The document identity.
  /// * `layer` - The target unified layer slice.
  /// * `layout` - The measured rows to replay.
  /// * `canvas` - The destination canvas.
  pub fn render_layout(
    &self,
    pool: &mut UiObjectPool,
    id: MarkdownViewId,
    layer: LayerId,
    layout: &MarkdownLayout,
    canvas: &mut LayerService,
  ) -> bool {
    render_layout(
      pool,
      id,
      layer,
      layout,
      MarkdownRenderParams {
        x: 0,
        y: 0,
        width: layout.size.width.max(1),
        max_height: None,
      },
      canvas,
    )
  }

  /// Convert Markdown to tagged rich text without applying a viewport layout or interactions.
  pub fn markdown_to_rich_text(&self, markdown: &str) -> String {
    let options = MarkdownViewOptions::new(markdown);
    let code = CodeHighlightService::new();
    let mut output = String::from("f%");
    for block in parse_markdown(&options, &code) {
      match block {
        MdBlock::Text { segments, .. } => {
          for part in segments {
            append_rich(&mut output, &part);
          }
          output.push('\n');
        }
        MdBlock::Blank => output.push('\n'),
        MdBlock::Rule => {
          append_rich(&mut output, &segment("───", &options.theme.horizontal_rule));
          output.push('\n');
        }
        MdBlock::Code {
          language,
          code: source,
        } => {
          for parts in code_rows(
            source.trim_end_matches('\n'),
            language.as_deref(),
            &options,
            &code,
          ) {
            for part in parts {
              append_rich(&mut output, &part);
            }
            output.push('\n');
          }
        }
        MdBlock::Table { rows, .. } => {
          for (index, cells) in rows.iter().enumerate() {
            append_rich(
              &mut output,
              &segment(
                &cells.join(" | "),
                if index == 0 {
                  &options.theme.table_header
                } else {
                  &options.theme.paragraph
                },
              ),
            );
            output.push('\n');
          }
        }
      }
    }
    output.push_str("<reset>");
    output
  }
}

fn document_weight(options: &MarkdownViewOptions, layout: &MarkdownLayout) -> usize {
  layout.rows.iter().fold(
    std::mem::size_of::<MarkdownViewOptions>()
      .saturating_add(std::mem::size_of::<MarkdownLayout>())
      .saturating_add(options.markdown.len()),
    |total, row| {
      let segment_bytes = row.segments.iter().fold(
        row
          .segments
          .len()
          .saturating_mul(std::mem::size_of::<RichTextSegment>()),
        |bytes, segment| bytes.saturating_add(segment.text.len()),
      );
      let link_bytes = row.links.iter().fold(
        row
          .links
          .len()
          .saturating_mul(std::mem::size_of::<(u16, u16, String, String)>()),
        |bytes, (_, _, href, text)| bytes.saturating_add(href.len()).saturating_add(text.len()),
      );
      total
        .saturating_add(std::mem::size_of::<Row>())
        .saturating_add(segment_bytes)
        .saturating_add(link_bytes)
    },
  )
}

fn code_rows(
  source: &str,
  language: Option<&str>,
  options: &MarkdownViewOptions,
  code: &CodeHighlightService,
) -> Vec<Vec<RichTextSegment>> {
  let Some(lang) = language.and_then(|name| code.language_from_name(name)) else {
    return source
      .split('\n')
      .map(|line| vec![segment(line, &options.theme.code_block)])
      .collect();
  };
  let mut rows = vec![Vec::new()];
  for part in code.highlight_segments(source, lang, &options.code_theme) {
    for (index, piece) in part.text.split('\n').enumerate() {
      if index > 0 {
        rows.push(Vec::new());
      }
      if !piece.is_empty() {
        rows.last_mut().unwrap().push(segment(piece, &part.style));
      }
    }
  }
  // Tree-sitter can change leaf categories across newlines (including error recovery).
  // Check each distinct isolated line once on cold layout to preserve legacy styles.
  if rows.len() > 1 {
    let mut isolated = HashMap::new();
    for (row, line) in rows.iter_mut().zip(source.split('\n')) {
      let expected = isolated
        .entry(line)
        .or_insert_with(|| code.highlight_segments(line, lang, &options.code_theme));
      if row.len() != expected.len()
        || row
          .iter()
          .zip(expected.iter())
          .any(|(a, b)| a.style != b.style || a.text != b.text)
      {
        row.clone_from(expected);
      }
    }
  } else if source.is_empty() {
    rows[0].push(segment("", &options.code_theme.text));
  }
  rows
}

pub(super) fn render_layout(
  pool: &mut UiObjectPool,
  id: MarkdownViewId,
  layer: LayerId,
  layout: &MarkdownLayout,
  params: MarkdownRenderParams,
  canvas: &mut LayerService,
) -> bool {
  let Some(state) = pool.markdown_views.views.get_mut(&id) else {
    return false;
  };
  state.hits.clear();
  let Some(geometry) = canvas.layer_geometry(layer) else {
    return true;
  };
  let clip = geometry.physical_clip;
  let top = i64::from(clip.y) - i64::from(geometry.content_origin.1);
  let bottom = top + i64::from(clip.height);
  let start = (top - i64::from(params.y)).max(0) as usize;
  let end = if bottom > i64::from(u16::MAX) {
    layout.rows.len()
  } else {
    (bottom - i64::from(params.y)).max(0) as usize
  };
  for (index, row) in layout.rows.iter().enumerate().take(end).skip(start) {
    let y = params.y.saturating_add(index as u16);
    if params
      .max_height
      .is_some_and(|height| index >= height as usize)
    {
      break;
    }
    let hit = pool.layer_hit_rect(
      canvas,
      layer,
      Rect {
        x: params.x,
        y,
        width: params.width,
        height: 1,
      },
    );
    if hit.is_none() {
      continue;
    }
    draw_segments(
      canvas,
      layer,
      &row.segments,
      &DrawTextParams {
        x: params.x,
        y,
        wrap_mode: TextWrapMode::None,
        max_width: Some(params.width),
        ..Default::default()
      },
    );
    for (start, width, href, text) in &row.links {
      register_links(
        pool,
        id,
        &[LinkSpan {
          start: *start as usize,
          width: *width as usize,
          href: href.clone(),
          text: text.clone(),
        }],
        params.x,
        y,
        layer,
        canvas,
      );
    }
  }
  true
}
fn row(text: String, style: &TextStyle) -> Row {
  Row {
    segments: vec![segment(&text, style)],
    links: Vec::new(),
  }
}
fn segment(text: &str, style: &TextStyle) -> RichTextSegment {
  RichTextSegment {
    text: text.into(),
    style: *style,
  }
}
fn text_rows(
  output: &mut MarkdownLayout,
  segments: &[RichTextSegment],
  links: &[LinkSpan],
  continuation: &[RichTextSegment],
  width: u16,
  overflow: bool,
) {
  let mut source_links = HashMap::new();
  let mut byte = 0;
  let mut column = 0;
  for part in segments {
    for grapheme in tg_core_unicode::graphemes(&part.text) {
      if let Some(index) = links
        .iter()
        .position(|link| column >= link.start && column < link.start + link.width)
      {
        source_links.insert(byte, index);
      }
      byte += grapheme.text.len();
      column += grapheme.display_width;
    }
  }
  let prefix_width = continuation
    .iter()
    .map(|part| display_width(&part.text))
    .sum::<usize>()
    .min(width.saturating_sub(1) as usize);
  let mut first_prefix = Vec::new();
  let mut body = segments.to_vec();
  let mut remaining = prefix_width;
  for part in &mut body {
    if remaining == 0 {
      break;
    }
    let mut bytes = 0;
    for grapheme in tg_core_unicode::graphemes(&part.text) {
      if grapheme.display_width > remaining {
        break;
      }
      bytes += grapheme.text.len();
      remaining -= grapheme.display_width;
      if remaining == 0 {
        break;
      }
    }
    first_prefix.push(segment(&part.text[..bytes], &part.style));
    part.text = part.text[bytes..].into();
  }
  let prefix_bytes = first_prefix
    .iter()
    .map(|part| part.text.len())
    .sum::<usize>();
  let params = DrawTextParams {
    max_width: if overflow {
      None
    } else {
      Some(width.saturating_sub(prefix_width as u16).max(1))
    },
    wrap_mode: TextWrapMode::Auto,
    non_truncate_word_wrap: true,
    ..Default::default()
  };
  for (index, line) in text_layout::layout_rich_text_segments(&body, &params)
    .into_iter()
    .enumerate()
  {
    let prefix = if index == 0 {
      &first_prefix
    } else {
      continuation
    };
    let mut row = Row {
      segments: prefix.to_vec(),
      links: Vec::new(),
    };
    let mut x = prefix
      .iter()
      .map(|part| display_width(&part.text))
      .sum::<usize>();
    for item in line.items {
      if let Some(link) = item
        .source_offset
        .and_then(|offset| source_links.get(&(offset + prefix_bytes)))
        .map(|index| &links[*index])
      {
        if let Some(previous) = row.links.last_mut().filter(|previous| {
          previous.0 as usize + previous.1 as usize == x
            && previous.2 == link.href
            && previous.3 == link.text
        }) {
          previous.1 = previous.1.saturating_add(item.width as u16);
        } else {
          row.links.push((
            x.min(u16::MAX as usize) as u16,
            item.width as u16,
            link.href.clone(),
            link.text.clone(),
          ));
        }
      }
      x += item.width;
      row.segments.push(RichTextSegment {
        text: item.text,
        style: item.style,
      });
    }
    output.push(row);
  }
}
fn append_rich(output: &mut String, part: &RichTextSegment) {
  output.push_str("<reset>");
  for (name, color) in [
    ("fg", &part.style.foreground),
    ("bg", &part.style.background),
  ] {
    if let Some(TextColor::Rgb { r, g, b } | TextColor::ForceRgb { r, g, b }) = color {
      output.push_str(&format!("<{name}:#{r:02X}{g:02X}{b:02X}>"));
    }
  }
  for (name, enabled) in [
    ("bold", part.style.bold),
    ("italic", part.style.italic),
    ("underline", part.style.underline),
    ("strike", part.style.strike),
    ("blink", part.style.blink),
    ("reverse", part.style.reverse),
    ("hidden", part.style.hidden),
    ("dim", part.style.dim),
  ] {
    if enabled {
      output.push_str(&format!("<{name}>"));
    }
  }
  for character in part.text.chars() {
    if matches!(character, '<' | '>' | '{' | '}' | '\\') {
      output.push('\\');
    }
    output.push(character);
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  fn text(row: &Row) -> String {
    row.segments.iter().map(|part| part.text.as_str()).collect()
  }
  #[test]
  fn retained_rows_match_fresh_layout_after_edits_and_scroll() {
    let service = MarkdownService::new();
    let code = CodeHighlightService::new();
    let mut options =
      MarkdownViewOptions::new("# A\n\n[link](url)\n\n```rust\n/* comment\nlet x = 1;\n*/\n```");
    let mut width = 16;
    let mut previous = service.layout(&options, width, false, &code);
    for step in 0..5 {
      match step {
        0 => width = 12,
        1 => options.markdown.push_str("\nmore"),
        2 => options.theme.code_block.bold = !options.theme.code_block.bold,
        3 => options.code_theme.text.bold = !options.code_theme.text.bold,
        _ => (),
      }
      let overflow = step == 4;
      let cold = service.build_layout(&options, width, overflow, &code);
      let next = service.layout(&options, width, overflow, &code);
      assert!(!Arc::ptr_eq(&previous.rows, &next.rows));
      assert!(Arc::ptr_eq(
        &next.rows,
        &service.layout(&options, width, overflow, &code).rows
      ));
      assert_eq!(format!("{next:?}"), format!("{cold:?}"));
      previous = next;
    }
    let mut pool = UiObjectPool::new();
    let id = service.create(&mut pool, options.clone()).unwrap();
    let mut canvas = LayerService::new();
    let mut geometry = tg_service_layout::LayoutService::new();
    geometry.resize_physical(width, 3);
    canvas.begin_frame(&geometry);
    let layer = pool.prepare_canvas(&mut canvas, &geometry);
    let mut spec = canvas.layer(layer).unwrap().spec.clone();
    let fresh = service.build_layout(&options, width, true, &code);
    for offset in 0..fresh.size.height {
      spec.source_y = offset;
      canvas.upsert_layer(layer, spec.clone());
      pool.begin_render();
      assert!(service.render_layout(&mut pool, id, layer, &previous, &mut canvas));
      let expected = fresh
        .rows
        .iter()
        .skip(offset as usize)
        .take(3)
        .map(|row| row.links.len())
        .sum::<usize>();
      assert_eq!(pool.markdown_views.views[&id].hits.len(), expected);
    }
  }

  #[test]
  fn owned_document_cache_reports_hits_and_reclaims_owner() {
    let service = MarkdownService::new();
    let code = CodeHighlightService::new();
    let options = MarkdownViewOptions::new("# owned cache\n\nretained **text**");
    let owner = 9173;

    let first = service.layout_owned(owner, &options, 24, false, &code);
    let second = service.layout_owned(owner, &options, 24, false, &code);
    assert_eq!(format!("{first:?}"), format!("{second:?}"));
    assert!(service.cache_stats().hits > 0);
    assert_eq!(service.evict_cache_owner(owner), 1);
    assert_eq!(service.cache_stats().entries, 0);
  }

  #[test]
  fn multiline_code_keeps_isolated_line_styles() {
    let options = MarkdownViewOptions::new("");
    let code = CodeHighlightService::new();
    let source = "/* comment\nlet x = 1;\n\n*/\nfn (";
    let rows = code_rows(source, Some("rust"), &options, &code);
    assert_eq!(rows.len(), source.lines().count());
    for (row, line) in rows.iter().zip(source.lines()) {
      let expected = code.highlight_segments(
        line,
        code.language_from_name("rust").unwrap(),
        &options.code_theme,
      );
      assert_eq!(format!("{row:?}"), format!("{expected:?}"));
    }
  }
  #[test]
  fn continuation_prefixes_and_link_rows_match_layout() {
    let service = MarkdownService::new();
    let code = CodeHighlightService::new();
    let options=MarkdownViewOptions::new("- [a very long link label](https://example.com)\n\n> quoted words that wrap\n\n```lua\n    print(123456789)\n```".replace("\\n","\n"));
    let layout = service.layout(&options, 12, false, &code);
    assert!(
      layout
        .rows
        .iter()
        .any(|row| !row.links.is_empty() && text(row).starts_with("  "))
    );
    assert!(
      layout
        .rows
        .iter()
        .filter(|row| text(row).starts_with("▌ "))
        .count()
        > 1
    );
    assert!(
      layout
        .rows
        .iter()
        .filter(|row| text(row).starts_with("│    "))
        .count()
        > 1
    );
    assert!(layout.rows.iter().all(|row| {
      row
        .links
        .iter()
        .all(|(start, width, _, _)| *start + *width <= 12)
    }));
    assert!(service.layout(&options, 12, true, &code).size().width > 12);
  }
  #[test]
  fn rich_conversion_escapes_markup_and_leaves_text_unwrapped() {
    use tg_service_layer::{LayerBand, LayerGroupId};

    let rich = MarkdownService::new().markdown_to_rich_text("**bold** `<fg:red>{value}` \\ path");
    let mut canvas = LayerService::new();
    canvas.resize_physical(40, 4);
    let layer = canvas.ensure_primary_layer(
      LayerGroupId::DEFAULT_SESSION,
      LayerBand::Session,
      0,
      true,
      None,
    );
    RenderService::new().draw_text(&mut canvas, layer, &DrawTextParams::new(0, 0, rich));
    assert_eq!(canvas.layer_cell(layer, 0, 0).unwrap().text, "b");
    assert!(canvas.layer_cell(layer, 0, 0).unwrap().style.bold);
    let text = (0..40)
      .filter_map(|x| canvas.layer_cell(layer, x, 0))
      .map(|cell| cell.text.as_str())
      .collect::<String>();
    assert!(text.contains("<fg:red>{value}"), "rendered: {text:?}");
  }
}
