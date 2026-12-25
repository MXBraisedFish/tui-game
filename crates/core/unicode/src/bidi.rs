//! Inline Unicode Bidirectional Algorithm (UAX #9) visual reordering for single lines.

use unicode_bidi::{BidiInfo, Level};

use crate::direction::TextDirection;

/// Position and mirroring flag of one logical grapheme in visual left-to-right display order.
///
/// # Fields
///
/// * `logical_index` - Zero-based index into the caller's logical grapheme slice.
/// * `mirrored` - Whether this grapheme resolved to an odd (RTL) BiDi embedding level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VisualGraphemeOrder {
  /// Zero-based index into the caller's logical grapheme slice.
  pub logical_index: usize,
  /// Whether this grapheme resolved to an odd (RTL) BiDi embedding level.
  pub mirrored: bool,
}

/// Report whether `text` contains any strong RTL script characters or explicit BiDi controls.
///
/// Pure ASCII strings return `false` immediately without scanning code points.
///
/// # Examples
///
/// ```rust
/// use tg_core_unicode::contains_rtl_or_bidi_controls;
///
/// assert!(!contains_rtl_or_bidi_controls("Hello 世界 123"));
/// assert!(contains_rtl_or_bidi_controls("مرحبا"));
/// assert!(contains_rtl_or_bidi_controls("שלום"));
/// assert!(contains_rtl_or_bidi_controls("a\u{200F}b"));
/// ```
pub fn contains_rtl_or_bidi_controls(text: &str) -> bool {
  if text.is_ascii() {
    return false;
  }
  text.chars().any(is_rtl_or_bidi_control)
}

const fn is_rtl_or_bidi_control(ch: char) -> bool {
  matches!(
    ch as u32,
    0x0590..=0x08FF
      | 0x200E..=0x200F
      | 0x202A..=0x202E
      | 0x2066..=0x2069
      | 0xFB1D..=0xFDFF
      | 0xFE70..=0xFEFF
      | 0x1EE00..=0x1EEFF
  )
}

/// Compute visual left-to-right grapheme order for one pre-wrapped line.
///
/// When `direction` is [`TextDirection::Ltr`] and no grapheme contains RTL or BiDi control
/// characters, returns `0..graphemes.len()` directly without invoking `unicode-bidi`.
/// Every logical index in `0..graphemes.len()` appears exactly once in the output, and
/// multi-byte or combining grapheme clusters remain atomic.
///
/// # Examples
///
/// ```rust
/// use tg_core_unicode::{TextDirection, reorder_visual_graphemes};
///
/// let ltr = ["H", "i"];
/// let ltr_order = reorder_visual_graphemes(&ltr, TextDirection::Ltr);
/// assert_eq!(ltr_order.iter().map(|entry| entry.logical_index).collect::<Vec<_>>(), vec![0, 1]);
/// assert!(ltr_order.iter().all(|entry| !entry.mirrored));
///
/// let rtl = ["م", "ر", "ح"];
/// let rtl_order = reorder_visual_graphemes(&rtl, TextDirection::Rtl);
/// assert_eq!(rtl_order.iter().map(|entry| entry.logical_index).collect::<Vec<_>>(), vec![2, 1, 0]);
/// assert!(rtl_order.iter().all(|entry| entry.mirrored));
/// ```
pub fn reorder_visual_graphemes(
  graphemes: &[&str],
  direction: TextDirection,
) -> Vec<VisualGraphemeOrder> {
  if graphemes.is_empty() {
    return Vec::new();
  }

  if direction == TextDirection::Ltr
    && graphemes
      .iter()
      .all(|grapheme| !contains_rtl_or_bidi_controls(grapheme))
  {
    return (0..graphemes.len())
      .map(|logical_index| VisualGraphemeOrder {
        logical_index,
        mirrored: false,
      })
      .collect();
  }

  let total_bytes: usize = graphemes.iter().map(|grapheme| grapheme.len()).sum();
  let mut line = String::with_capacity(total_bytes);
  let mut spans = Vec::with_capacity(graphemes.len());
  for &grapheme in graphemes {
    let start = line.len();
    line.push_str(grapheme);
    spans.push((start, line.len()));
  }

  if line.is_empty() {
    return (0..graphemes.len())
      .map(|logical_index| VisualGraphemeOrder {
        logical_index,
        mirrored: direction.is_rtl(),
      })
      .collect();
  }

  let base_level = match direction {
    TextDirection::Ltr => Level::ltr(),
    TextDirection::Rtl => Level::rtl(),
  };
  let bidi_info = BidiInfo::new(&line, Some(base_level));

  let mut seen = vec![false; graphemes.len()];
  let mut result = Vec::with_capacity(graphemes.len());
  let mut run_indices = Vec::new();

  for paragraph in &bidi_info.paragraphs {
    let (levels, runs) = bidi_info.visual_runs(paragraph, paragraph.range.clone());
    for run in runs {
      if run.is_empty() {
        continue;
      }
      let is_rtl = levels.get(run.start).is_some_and(|level| level.is_rtl());
      let first = spans.partition_point(|&(start, _)| start < run.start);
      let last = spans.partition_point(|&(start, _)| start < run.end);

      run_indices.clear();
      for idx in first..last {
        let (start, end) = spans[idx];
        if start < end && !seen[idx] {
          seen[idx] = true;
          run_indices.push(idx);
        }
      }

      if is_rtl {
        for &logical_index in run_indices.iter().rev() {
          result.push(VisualGraphemeOrder {
            logical_index,
            mirrored: true,
          });
        }
      } else {
        for &logical_index in &run_indices {
          result.push(VisualGraphemeOrder {
            logical_index,
            mirrored: false,
          });
        }
      }
    }
  }

  // Guarantee a strict bijection even if empty graphemes or stripped control boundaries occur.
  for (logical_index, visited) in seen.into_iter().enumerate() {
    if !visited {
      result.push(VisualGraphemeOrder {
        logical_index,
        mirrored: direction.is_rtl(),
      });
    }
  }

  result
}

#[cfg(test)]
mod tests {
  use crate::direction::{TextDirection, mirror_char};
  use crate::measure::grapheme_columns;

  use super::{VisualGraphemeOrder, contains_rtl_or_bidi_controls, reorder_visual_graphemes};

  fn visual_string(text: &str, direction: TextDirection) -> String {
    let clusters: Vec<&str> = grapheme_columns(text).map(|(g, _)| g).collect();
    let order = reorder_visual_graphemes(&clusters, direction);
    assert_eq!(order.len(), clusters.len());
    let mut visited = vec![false; clusters.len()];
    let mut out = String::new();
    for entry in order {
      assert!(!visited[entry.logical_index], "duplicate logical index");
      visited[entry.logical_index] = true;
      let cluster = clusters[entry.logical_index];
      let mut chars = cluster.chars();
      if entry.mirrored
        && let (Some(ch), None) = (chars.next(), chars.next())
      {
        out.push(mirror_char(ch));
      } else {
        out.push_str(cluster);
      }
    }
    assert!(visited.into_iter().all(|flag| flag));
    out
  }

  #[test]
  fn detects_rtl_scripts_and_bidi_controls_with_ascii_fast_path() {
    assert!(!contains_rtl_or_bidi_controls(""));
    assert!(!contains_rtl_or_bidi_controls("Plain ASCII 123 (abc)"));
    assert!(!contains_rtl_or_bidi_controls("中文日本語한글 😀"));
    assert!(contains_rtl_or_bidi_controls("שלום"));
    assert!(contains_rtl_or_bidi_controls("مرحبا"));
    assert!(contains_rtl_or_bidi_controls("prefix\u{200F}suffix"));
    assert!(contains_rtl_or_bidi_controls("\u{202E}abc"));
    assert!(contains_rtl_or_bidi_controls("\u{2067}abc\u{2069}"));
  }

  #[test]
  fn pure_ltr_takes_identity_fast_path_without_mirroring() {
    let clusters = ["A", "中", "(", "1", ")"];
    let order = reorder_visual_graphemes(&clusters, TextDirection::Ltr);
    assert_eq!(
      order,
      vec![
        VisualGraphemeOrder {
          logical_index: 0,
          mirrored: false,
        },
        VisualGraphemeOrder {
          logical_index: 1,
          mirrored: false,
        },
        VisualGraphemeOrder {
          logical_index: 2,
          mirrored: false,
        },
        VisualGraphemeOrder {
          logical_index: 3,
          mirrored: false,
        },
        VisualGraphemeOrder {
          logical_index: 4,
          mirrored: false,
        },
      ]
    );
  }

  #[test]
  fn reorders_rtl_arabic_hebrew_mixed_latin_numbers_and_mirrors_pairs() {
    assert_eq!(visual_string("مرحبا", TextDirection::Rtl), "ابحرم");
    assert_eq!(visual_string("שלום", TextDirection::Rtl), "םולש");
    // Latin word and digits stay forward left-to-right inside an RTL paragraph.
    assert_eq!(
      visual_string("مرحبا abc 123", TextDirection::Rtl),
      "abc 123 ابحرم"
    );
    // Symmetric brackets mirror into visually balanced pairs in RTL runs.
    assert_eq!(visual_string("(مرحبا)", TextDirection::Rtl), "(ابحرم)");
    assert_eq!(visual_string("❯ مرحبا ❮", TextDirection::Rtl), "❯ ابحرم ❮");
  }

  #[test]
  fn keeps_combining_graphemes_intact_during_rtl_reordering() {
    let text = "ب\u{064E}ت\u{064F}";
    let clusters: Vec<&str> = grapheme_columns(text).map(|(g, _)| g).collect();
    assert_eq!(clusters, vec!["ب\u{064E}", "ت\u{064F}"]);
    let order = reorder_visual_graphemes(&clusters, TextDirection::Rtl);
    assert_eq!(
      order,
      vec![
        VisualGraphemeOrder {
          logical_index: 1,
          mirrored: true,
        },
        VisualGraphemeOrder {
          logical_index: 0,
          mirrored: true,
        },
      ]
    );
    assert_eq!(
      visual_string(text, TextDirection::Rtl),
      "ت\u{064F}ب\u{064E}"
    );
  }
}
