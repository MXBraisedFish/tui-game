//! Visible text measurements that account for terminal column widths.

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use super::types::GraphemeInfo;

/// Return the terminal column width of one Unicode scalar value.
pub fn char_width(ch: char) -> usize {
  UnicodeWidthChar::width(ch).unwrap_or(0)
}

/// Return the terminal column width of the supplied text.
pub fn display_width(text: &str) -> usize {
  // UnicodeWidthStr counts ASCII controls as one column, with CRLF as one unit.
  if text.is_ascii() {
    return text.len() - text.matches("\r\n").count();
  }
  UnicodeWidthStr::width(text)
}

/// Split text into graphemes and retain each grapheme's text and terminal column width.
pub fn graphemes(text: &str) -> Vec<GraphemeInfo> {
  grapheme_columns(text)
    .map(|(grapheme, display_width)| GraphemeInfo {
      display_width,
      text: grapheme.to_owned(),
    })
    .collect()
}

/// Iterate over borrowed grapheme clusters and their terminal column widths.
pub fn grapheme_columns(mut text: &str) -> impl Iterator<Item = (&str, usize)> {
  let mut unicode = (!text.is_ascii()).then(|| UnicodeSegmentation::graphemes(text, true));
  std::iter::from_fn(move || {
    if let Some(iter) = &mut unicode {
      return iter.next().map(|g| (g, UnicodeWidthStr::width(g)));
    }
    if text.is_empty() {
      return None;
    }
    let (cluster, rest) = text.split_at(if text.starts_with("\r\n") { 2 } else { 1 });
    text = rest;
    Some((cluster, 1))
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn ascii_controls_and_mixed_clusters_match_unicode_rules() {
    let ascii: String = (0..=127).map(char::from).collect();
    for text in ["", &ascii, "\r\r\n\r\n\t\0", "a\r\ne\u{301}世👩‍💻"] {
      assert_eq!(display_width(text), UnicodeWidthStr::width(text));
      assert!(
        grapheme_columns(text)
          .eq(UnicodeSegmentation::graphemes(text, true).map(|g| (g, UnicodeWidthStr::width(g))))
      );
    }
  }

  #[test]
  fn zero_width_zwj() {
    assert_eq!(display_width("\u{200D}"), 0);
    assert_eq!(char_width('\u{200D}'), 0);
  }

  #[test]
  fn zero_width_zws() {
    assert_eq!(display_width("\u{200B}"), 0);
    assert_eq!(char_width('\u{200B}'), 0);
  }

  #[test]
  fn zero_width_combining_mark() {
    assert_eq!(display_width("\u{0301}"), 0);
  }

  #[test]
  fn zero_width_variation_selector() {
    assert_eq!(display_width("\u{FE0F}"), 0);
    assert_eq!(display_width("\u{FE0E}"), 0);
  }

  #[test]
  fn wide_cjk() {
    assert_eq!(display_width("你好"), 4);
    assert_eq!(char_width('你'), 2);
    assert_eq!(char_width('好'), 2);
  }

  #[test]
  fn wide_emoji() {
    assert_eq!(display_width("😀"), 2);
    assert_eq!(display_width("🚀"), 2);
  }

  #[test]
  fn wide_fullwidth() {
    assert_eq!(display_width("Ａ"), 2);
    assert_eq!(char_width('Ａ'), 2);
  }

  #[test]
  fn normal_ascii() {
    assert_eq!(display_width("Hello"), 5);
    assert_eq!(char_width('a'), 1);
  }

  #[test]
  fn mixed_cjk_ascii() {
    assert_eq!(display_width("Hello世界"), 9);
  }

  #[test]
  fn mixed_with_zwj() {
    assert_eq!(display_width("a\u{200D}b"), 2);
  }

  #[test]
  fn grapheme_combining_accent() {
    let gs = graphemes("e\u{0301}");
    assert_eq!(gs.len(), 1);
    assert_eq!(gs[0].text, "e\u{0301}");
    assert_eq!(gs[0].display_width, 1);
  }

  #[test]
  fn grapheme_separate_chars() {
    let gs = graphemes("abc");
    assert_eq!(gs.len(), 3);
    assert_eq!(gs[0].display_width, 1);
    assert_eq!(gs[1].display_width, 1);
    assert_eq!(gs[2].display_width, 1);
  }

  #[test]
  fn grapheme_cjk() {
    let gs = graphemes("你好");
    assert_eq!(gs.len(), 2);
    assert_eq!(gs[0].display_width, 2);
    assert_eq!(gs[1].display_width, 2);
  }
}
