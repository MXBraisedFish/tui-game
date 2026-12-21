//! Styled terminal graphemes and explicit wide-cell continuation markers.

use std::borrow::Borrow;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Deref;

use crate::TextStyle;

const INLINE_CAP: usize = 22;

/// Small-string storage for one terminal grapheme.
///
/// Stores up to 22 UTF-8 bytes inline with zero heap allocation (covering ASCII, CJK, box-drawing,
/// and most multi-codepoint emoji) and transparently spills longer graphemes to a boxed slice.
#[derive(Clone)]
pub struct CellText(CellTextRepr);

#[derive(Clone)]
enum CellTextRepr {
  Inline { len: u8, bytes: [u8; INLINE_CAP] },
  Heap(Box<str>),
}

impl CellText {
  /// Create an empty cell text value without allocating.
  #[inline]
  pub const fn empty() -> Self {
    Self(CellTextRepr::Inline {
      len: 0,
      bytes: [0; INLINE_CAP],
    })
  }

  /// Create a single ASCII space cell text value without allocating.
  #[inline]
  pub const fn space() -> Self {
    let mut bytes = [0; INLINE_CAP];
    bytes[0] = b' ';
    Self(CellTextRepr::Inline { len: 1, bytes })
  }

  /// Create a single ASCII byte cell text value without allocating.
  ///
  /// # Panics
  ///
  /// Panics if `byte` is not valid ASCII (`byte >= 0x80`).
  #[inline]
  pub(crate) const fn from_ascii_byte(byte: u8) -> Self {
    assert!(byte < 0x80, "from_ascii_byte requires an ASCII byte");
    let mut bytes = [0; INLINE_CAP];
    bytes[0] = byte;
    Self(CellTextRepr::Inline { len: 1, bytes })
  }

  /// Create cell text from a UTF-8 string slice, storing short graphemes inline.
  #[inline]
  pub(crate) fn from_str_inline(text: &str) -> Self {
    let raw = text.as_bytes();
    if raw.len() <= INLINE_CAP {
      let mut bytes = [0; INLINE_CAP];
      bytes[..raw.len()].copy_from_slice(raw);
      Self(CellTextRepr::Inline {
        len: raw.len() as u8,
        bytes,
      })
    } else {
      Self(CellTextRepr::Heap(text.into()))
    }
  }

  /// Borrow the underlying UTF-8 string slice.
  #[inline]
  pub fn as_str(&self) -> &str {
    match &self.0 {
      CellTextRepr::Inline { len, bytes } => {
        // SAFETY: only valid UTF-8 slices of length <= INLINE_CAP are stored inline.
        unsafe { std::str::from_utf8_unchecked(&bytes[..usize::from(*len)]) }
      }
      CellTextRepr::Heap(boxed) => boxed,
    }
  }

  /// Report whether the stored text has zero bytes.
  #[inline]
  pub fn is_empty(&self) -> bool {
    self.as_str().is_empty()
  }

  /// Return the UTF-8 byte length.
  #[inline]
  pub fn len(&self) -> usize {
    self.as_str().len()
  }

  /// Reset the stored text to empty without allocating.
  #[inline]
  pub fn clear(&mut self) {
    *self = Self::empty();
  }

  /// Append one Unicode scalar value.
  pub fn push(&mut self, ch: char) {
    let mut buf = [0u8; 4];
    self.push_str(ch.encode_utf8(&mut buf));
  }

  /// Append a UTF-8 string slice.
  pub fn push_str(&mut self, extra: &str) {
    if extra.is_empty() {
      return;
    }
    match &mut self.0 {
      CellTextRepr::Inline { len, bytes } if usize::from(*len) + extra.len() <= INLINE_CAP => {
        let start = usize::from(*len);
        bytes[start..start + extra.len()].copy_from_slice(extra.as_bytes());
        *len = (start + extra.len()) as u8;
      }
      _ => {
        let mut owned = String::with_capacity(self.len() + extra.len());
        owned.push_str(self.as_str());
        owned.push_str(extra);
        *self = Self::from(owned);
      }
    }
  }
}

impl Default for CellText {
  #[inline]
  fn default() -> Self {
    Self::empty()
  }
}

impl Deref for CellText {
  type Target = str;

  #[inline]
  fn deref(&self) -> &Self::Target {
    self.as_str()
  }
}

impl AsRef<str> for CellText {
  #[inline]
  fn as_ref(&self) -> &str {
    self.as_str()
  }
}

impl Borrow<str> for CellText {
  #[inline]
  fn borrow(&self) -> &str {
    self.as_str()
  }
}

impl fmt::Display for CellText {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(self.as_str())
  }
}

impl fmt::Debug for CellText {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    fmt::Debug::fmt(self.as_str(), f)
  }
}

impl PartialEq for CellText {
  #[inline]
  fn eq(&self, other: &Self) -> bool {
    match (&self.0, &other.0) {
      (
        CellTextRepr::Inline { len: l1, bytes: b1 },
        CellTextRepr::Inline { len: l2, bytes: b2 },
      ) => l1 == l2 && b1[..usize::from(*l1)] == b2[..usize::from(*l2)],
      _ => self.as_str() == other.as_str(),
    }
  }
}

impl Eq for CellText {}

impl Hash for CellText {
  fn hash<H: Hasher>(&self, state: &mut H) {
    self.as_str().hash(state);
  }
}

impl PartialEq<str> for CellText {
  #[inline]
  fn eq(&self, other: &str) -> bool {
    self.as_str() == other
  }
}

impl PartialEq<&str> for CellText {
  #[inline]
  fn eq(&self, other: &&str) -> bool {
    self.as_str() == *other
  }
}

impl PartialEq<String> for CellText {
  #[inline]
  fn eq(&self, other: &String) -> bool {
    self.as_str() == other.as_str()
  }
}

impl PartialEq<CellText> for String {
  #[inline]
  fn eq(&self, other: &CellText) -> bool {
    self.as_str() == other.as_str()
  }
}

impl PartialEq<CellText> for &str {
  #[inline]
  fn eq(&self, other: &CellText) -> bool {
    *self == other.as_str()
  }
}

impl From<&str> for CellText {
  #[inline]
  fn from(value: &str) -> Self {
    Self::from_str_inline(value)
  }
}

impl From<&String> for CellText {
  #[inline]
  fn from(value: &String) -> Self {
    Self::from_str_inline(value.as_str())
  }
}

impl From<String> for CellText {
  #[inline]
  fn from(value: String) -> Self {
    if value.len() <= INLINE_CAP {
      Self::from_str_inline(&value)
    } else {
      Self(CellTextRepr::Heap(value.into_boxed_str()))
    }
  }
}

impl From<char> for CellText {
  #[inline]
  fn from(ch: char) -> Self {
    let mut buf = [0u8; 4];
    Self::from_str_inline(ch.encode_utf8(&mut buf))
  }
}

impl From<CellText> for String {
  #[inline]
  fn from(value: CellText) -> Self {
    match value.0 {
      CellTextRepr::Heap(boxed) => boxed.into_string(),
      CellTextRepr::Inline { .. } => value.as_str().to_owned(),
    }
  }
}

/// A styled grapheme or a trailing-column marker for a wide grapheme.
///
/// # Fields
///
/// * `text` - The text to process or display.
/// * `style` - The text style applied to the rendered content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanvasCell {
  /// The text to process or display.
  pub text: CellText,
  /// The text style applied to the rendered content.
  pub style: TextStyle,
  continuation: bool,
}

impl CanvasCell {
  /// Create a blank terminal cell with the default text style (zero heap allocation).
  #[inline]
  pub const fn blank() -> Self {
    Self {
      text: CellText::space(),
      style: TextStyle {
        foreground: None,
        background: None,
        bold: false,
        italic: false,
        underline: false,
        strike: false,
        blink: false,
        reverse: false,
        hidden: false,
        dim: false,
      },
      continuation: false,
    }
  }

  /// Create a single ASCII byte styled cell with zero heap allocation.
  #[inline]
  pub const fn ascii_styled(byte: u8, style: TextStyle) -> Self {
    Self {
      text: CellText::from_ascii_byte(byte),
      style,
      continuation: false,
    }
  }

  /// Create a text cell with the default style and no wide-cell continuation marker.
  #[inline]
  pub fn new(text: impl Into<CellText>) -> Self {
    Self {
      text: text.into(),
      style: TextStyle::default(),
      continuation: false,
    }
  }

  /// Create a text cell carrying the supplied terminal style.
  #[inline]
  pub fn styled(text: impl Into<CellText>, style: TextStyle) -> Self {
    Self {
      text: text.into(),
      style,
      continuation: false,
    }
  }

  /// Create the marker occupying the trailing column of a wide grapheme (zero heap allocation).
  #[inline]
  pub const fn continuation() -> Self {
    Self {
      text: CellText::empty(),
      style: TextStyle {
        foreground: None,
        background: None,
        bold: false,
        italic: false,
        underline: false,
        strike: false,
        blink: false,
        reverse: false,
        hidden: false,
        dim: false,
      },
      continuation: true,
    }
  }

  /// Report whether this cell is the trailing marker of a wide grapheme.
  #[inline]
  pub const fn is_continuation(&self) -> bool {
    self.continuation
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn only_continuation_cells_are_marked_and_they_carry_no_text() {
    assert_eq!(CanvasCell::blank().text, " ");
    assert!(!CanvasCell::new("a").is_continuation());
    let continuation = CanvasCell::continuation();
    assert!(continuation.is_continuation());
    assert!(continuation.text.is_empty());
    assert_ne!(continuation, CanvasCell::new(""));
  }

  #[test]
  fn cell_text_inline_and_heap_spillover_preserve_equality_and_debug() {
    let ascii = CellText::from("A");
    let cjk = CellText::from("世界");
    let long = CellText::from("👨‍👩‍👧‍👦_extended_cluster_spillover");
    assert_eq!(ascii, "A");
    assert_eq!(cjk, "世界");
    assert_eq!(long, "👨‍👩‍👧‍👦_extended_cluster_spillover");
    assert_eq!(format!("{ascii:?}"), format!("{:?}", "A".to_string()));
    assert!(std::mem::size_of::<CellText>() <= 24);
  }
}
