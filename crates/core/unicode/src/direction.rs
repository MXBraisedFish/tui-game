//! Base writing direction primitives and symmetric character mirroring.

/// Logical reading and writing direction of a text run or layout container.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextDirection {
  /// Left-to-right writing order (for example Latin and CJK scripts).
  #[default]
  Ltr,
  /// Right-to-left writing order (for example Arabic and Hebrew scripts).
  Rtl,
}

impl TextDirection {
  /// Parse a direction token (`"ltr"` or `"rtl"`), ignoring surrounding whitespace and ASCII case.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_unicode::TextDirection;
  ///
  /// assert_eq!(TextDirection::parse("ltr"), Some(TextDirection::Ltr));
  /// assert_eq!(TextDirection::parse(" RTL "), Some(TextDirection::Rtl));
  /// assert_eq!(TextDirection::parse("vertical"), None);
  /// ```
  pub fn parse(value: &str) -> Option<Self> {
    let trimmed = value.trim();
    if trimmed.eq_ignore_ascii_case("ltr") {
      Some(Self::Ltr)
    } else if trimmed.eq_ignore_ascii_case("rtl") {
      Some(Self::Rtl)
    } else {
      None
    }
  }

  /// Return the canonical lowercase token (`"ltr"` or `"rtl"`).
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Ltr => "ltr",
      Self::Rtl => "rtl",
    }
  }

  /// Return whether this direction is right-to-left.
  pub const fn is_rtl(self) -> bool {
    matches!(self, Self::Rtl)
  }

  /// Return the opposite horizontal direction.
  pub const fn opposite(self) -> Self {
    match self {
      Self::Ltr => Self::Rtl,
      Self::Rtl => Self::Ltr,
    }
  }
}

/// Return the horizontally mirrored counterpart of a paired bracket, chevron, or arrow.
///
/// Unpaired characters are returned unchanged. This mapping is strictly involutive:
/// `mirror_char(mirror_char(ch)) == ch` for every Unicode scalar value.
///
/// # Examples
///
/// ```rust
/// use tg_core_unicode::mirror_char;
///
/// assert_eq!(mirror_char('('), ')');
/// assert_eq!(mirror_char('❯'), '❮');
/// assert_eq!(mirror_char('←'), '→');
/// assert_eq!(mirror_char('A'), 'A');
/// ```
pub const fn mirror_char(ch: char) -> char {
  match ch {
    '(' => ')',
    ')' => '(',
    '[' => ']',
    ']' => '[',
    '{' => '}',
    '}' => '{',
    '<' => '>',
    '>' => '<',
    '«' => '»',
    '»' => '«',
    '‹' => '›',
    '›' => '‹',
    '❮' => '❯',
    '❯' => '❮',
    '⟨' => '⟩',
    '⟩' => '⟨',
    '「' => '」',
    '」' => '「',
    '『' => '』',
    '』' => '『',
    '【' => '】',
    '】' => '【',
    '（' => '）',
    '）' => '（',
    '《' => '》',
    '》' => '《',
    '〈' => '〉',
    '〉' => '〈',
    '←' => '→',
    '→' => '←',
    other => other,
  }
}

#[cfg(test)]
mod tests {
  use super::{TextDirection, mirror_char};

  #[test]
  fn text_direction_parse_format_and_helpers() {
    assert_eq!(TextDirection::default(), TextDirection::Ltr);
    assert_eq!(TextDirection::parse("ltr"), Some(TextDirection::Ltr));
    assert_eq!(TextDirection::parse("  LtR\t"), Some(TextDirection::Ltr));
    assert_eq!(TextDirection::parse("rtl"), Some(TextDirection::Rtl));
    assert_eq!(TextDirection::parse(" RTL\n"), Some(TextDirection::Rtl));
    assert_eq!(TextDirection::parse(""), None);
    assert_eq!(TextDirection::parse("auto"), None);

    assert_eq!(TextDirection::Ltr.as_str(), "ltr");
    assert_eq!(TextDirection::Rtl.as_str(), "rtl");
    assert!(!TextDirection::Ltr.is_rtl());
    assert!(TextDirection::Rtl.is_rtl());
    assert_eq!(TextDirection::Ltr.opposite(), TextDirection::Rtl);
    assert_eq!(TextDirection::Rtl.opposite(), TextDirection::Ltr);
  }

  #[test]
  fn mirror_char_is_involutive_for_all_supported_pairs_and_plain_chars() {
    let pairs = [
      ('(', ')'),
      ('[', ']'),
      ('{', '}'),
      ('<', '>'),
      ('«', '»'),
      ('‹', '›'),
      ('❮', '❯'),
      ('⟨', '⟩'),
      ('「', '」'),
      ('『', '』'),
      ('【', '】'),
      ('（', '）'),
      ('《', '》'),
      ('〈', '〉'),
      ('←', '→'),
    ];
    for (left, right) in pairs {
      assert_eq!(mirror_char(left), right);
      assert_eq!(mirror_char(right), left);
      assert_eq!(mirror_char(mirror_char(left)), left);
      assert_eq!(mirror_char(mirror_char(right)), right);
    }
    for ch in ['a', 'Z', '0', '中', 'م', ' ', '-'] {
      assert_eq!(mirror_char(ch), ch);
    }
  }
}
