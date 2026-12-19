//! Border support for the render service.

use tg_core_style::{TextColor, TextStyle};

/// A styled character occupying one position in a rectangle border.
///
/// # Fields
///
/// * `char` - The char.
/// * `fg` - The foreground color override, or `None` to inherit the default.
/// * `bg` - The background color override, or `None` to inherit the default.
/// * `style` - The text style applied to the rendered content.
#[derive(Clone, Debug, Default)]
pub struct BorderCharacter {
  /// The char.
  pub char: Option<char>,
  /// The foreground color override, or `None` to inherit the default.
  pub fg: Option<TextColor>,
  /// The background color override, or `None` to inherit the default.
  pub bg: Option<TextColor>,
  /// The text style applied to the rendered content.
  pub style: Option<TextStyle>,
}

impl BorderCharacter {
  /// Resolve a built-in or custom border into the characters used to draw its edges and corners.
  ///
  /// # Arguments
  ///
  /// * `default_fg` - The default fg.
  /// * `default_bg` - The default bg.
  /// * `default_style` - The default style.
  pub fn resolve(
    &self,
    default_fg: Option<&TextColor>,
    default_bg: Option<&TextColor>,
    default_style: Option<&TextStyle>,
  ) -> TextStyle {
    let fg = self.fg.as_ref().or(default_fg);
    let bg = self.bg.as_ref().or(default_bg);

    let base = if let Some(ref s) = self.style {
      s.clone()
    } else if let Some(s) = default_style {
      s.clone()
    } else {
      TextStyle::default()
    };

    TextStyle {
      foreground: fg.cloned(),
      background: bg.cloned(),
      ..base
    }
  }
}

/// Eight styled positions describing the edges and corners of a custom border.
///
/// # Fields
///
/// * `left_top` - The left top.
/// * `top` - The top.
/// * `right_top` - The right top.
/// * `right` - The right.
/// * `right_bottom` - The right bottom.
/// * `bottom` - The bottom.
/// * `left_bottom` - The left bottom.
/// * `left` - The left.
#[derive(Clone, Debug, Default)]
pub struct CustomBorder {
  /// The left top.
  pub left_top: BorderCharacter,
  /// The top.
  pub top: BorderCharacter,
  /// The right top.
  pub right_top: BorderCharacter,
  /// The right.
  pub right: BorderCharacter,
  /// The right bottom.
  pub right_bottom: BorderCharacter,
  /// The bottom.
  pub bottom: BorderCharacter,
  /// The left bottom.
  pub left_bottom: BorderCharacter,
  /// The left.
  pub left: BorderCharacter,
}

// Keep Custom unboxed to preserve the public border configuration type.

/// The built-in or custom character arrangement used for a rectangle border.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug)]
pub enum BorderStyle {
  /// The none setting for border style.
  None,
  /// The line setting for border style.
  Line,
  /// The bold setting for border style.
  Bold,
  /// The double setting for border style.
  Double,
  /// The circle setting for border style.
  Circle,
  /// The custom setting for border style.
  Custom(CustomBorder),
}

impl BorderStyle {
  /// Return the current to custom.
  pub fn to_custom(&self) -> Option<CustomBorder> {
    match self {
      Self::None => None,
      Self::Line => Some(CustomBorder {
        left_top: BorderCharacter {
          char: Some('┌'),
          ..Default::default()
        },
        top: BorderCharacter {
          char: Some('─'),
          ..Default::default()
        },
        right_top: BorderCharacter {
          char: Some('┐'),
          ..Default::default()
        },
        right: BorderCharacter {
          char: Some('│'),
          ..Default::default()
        },
        right_bottom: BorderCharacter {
          char: Some('┘'),
          ..Default::default()
        },
        bottom: BorderCharacter {
          char: Some('─'),
          ..Default::default()
        },
        left_bottom: BorderCharacter {
          char: Some('└'),
          ..Default::default()
        },
        left: BorderCharacter {
          char: Some('│'),
          ..Default::default()
        },
      }),
      Self::Bold => Some(CustomBorder {
        left_top: BorderCharacter {
          char: Some('┏'),
          ..Default::default()
        },
        top: BorderCharacter {
          char: Some('━'),
          ..Default::default()
        },
        right_top: BorderCharacter {
          char: Some('┓'),
          ..Default::default()
        },
        right: BorderCharacter {
          char: Some('┃'),
          ..Default::default()
        },
        right_bottom: BorderCharacter {
          char: Some('┛'),
          ..Default::default()
        },
        bottom: BorderCharacter {
          char: Some('━'),
          ..Default::default()
        },
        left_bottom: BorderCharacter {
          char: Some('┗'),
          ..Default::default()
        },
        left: BorderCharacter {
          char: Some('┃'),
          ..Default::default()
        },
      }),
      Self::Double => Some(CustomBorder {
        left_top: BorderCharacter {
          char: Some('╔'),
          ..Default::default()
        },
        top: BorderCharacter {
          char: Some('═'),
          ..Default::default()
        },
        right_top: BorderCharacter {
          char: Some('╗'),
          ..Default::default()
        },
        right: BorderCharacter {
          char: Some('║'),
          ..Default::default()
        },
        right_bottom: BorderCharacter {
          char: Some('╝'),
          ..Default::default()
        },
        bottom: BorderCharacter {
          char: Some('═'),
          ..Default::default()
        },
        left_bottom: BorderCharacter {
          char: Some('╚'),
          ..Default::default()
        },
        left: BorderCharacter {
          char: Some('║'),
          ..Default::default()
        },
      }),
      Self::Circle => Some(CustomBorder {
        left_top: BorderCharacter {
          char: Some('╭'),
          ..Default::default()
        },
        top: BorderCharacter {
          char: Some('─'),
          ..Default::default()
        },
        right_top: BorderCharacter {
          char: Some('╮'),
          ..Default::default()
        },
        right: BorderCharacter {
          char: Some('│'),
          ..Default::default()
        },
        right_bottom: BorderCharacter {
          char: Some('╯'),
          ..Default::default()
        },
        bottom: BorderCharacter {
          char: Some('─'),
          ..Default::default()
        },
        left_bottom: BorderCharacter {
          char: Some('╰'),
          ..Default::default()
        },
        left: BorderCharacter {
          char: Some('│'),
          ..Default::default()
        },
      }),
      Self::Custom(c) => Some(c.clone()),
    }
  }
}

/// Box-drawing grid border preset for multi-column structures such as tables and panels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BoxGridStyle {
  /// Single-line box-drawing characters on both outer and inner dividers.
  #[default]
  Single,
  /// Double-line box-drawing characters on both outer and inner dividers.
  Double,
  /// Double-line outer frame with single-line inner dividers.
  DoubleOuterSingleInner,
}

/// Horizontal divider position within a box-drawing grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxGridEdge {
  /// The topmost frame edge (`┌ ┬ ┐`).
  Top,
  /// An interior row separator (`├ ┼ ┤`).
  Middle,
  /// The bottommost frame edge (`└ ┴ ┘`).
  Bottom,
}

/// Canonical box-drawing glyphs for corners, junctions, and outer/inner lines.
///
/// # Fields
///
/// * `top_left` - Top-left corner glyph.
/// * `top_sep` - Top column-separator junction glyph.
/// * `top_right` - Top-right corner glyph.
/// * `mid_left` - Middle row-separator left junction glyph.
/// * `mid_sep` - Interior cross junction glyph.
/// * `mid_right` - Middle row-separator right junction glyph.
/// * `bottom_left` - Bottom-left corner glyph.
/// * `bottom_sep` - Bottom column-separator junction glyph.
/// * `bottom_right` - Bottom-right corner glyph.
/// * `outer_h` - Outer horizontal edge glyph.
/// * `inner_h` - Inner horizontal divider glyph.
/// * `outer_v` - Outer vertical edge glyph.
/// * `inner_v` - Inner vertical divider glyph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoxGridGlyphs {
  /// Top-left corner glyph.
  pub top_left: &'static str,
  /// Top column-separator junction glyph.
  pub top_sep: &'static str,
  /// Top-right corner glyph.
  pub top_right: &'static str,
  /// Middle row-separator left junction glyph.
  pub mid_left: &'static str,
  /// Interior cross junction glyph.
  pub mid_sep: &'static str,
  /// Middle row-separator right junction glyph.
  pub mid_right: &'static str,
  /// Bottom-left corner glyph.
  pub bottom_left: &'static str,
  /// Bottom column-separator junction glyph.
  pub bottom_sep: &'static str,
  /// Bottom-right corner glyph.
  pub bottom_right: &'static str,
  /// Outer horizontal edge glyph.
  pub outer_h: &'static str,
  /// Inner horizontal divider glyph.
  pub inner_h: &'static str,
  /// Outer vertical edge glyph.
  pub outer_v: &'static str,
  /// Inner vertical divider glyph.
  pub inner_v: &'static str,
}

impl BoxGridStyle {
  /// Return the canonical box-drawing glyph table for this preset.
  pub const fn glyphs(self) -> BoxGridGlyphs {
    match self {
      Self::Single => BoxGridGlyphs {
        top_left: "┌",
        top_sep: "┬",
        top_right: "┐",
        mid_left: "├",
        mid_sep: "┼",
        mid_right: "┤",
        bottom_left: "└",
        bottom_sep: "┴",
        bottom_right: "┘",
        outer_h: "─",
        inner_h: "─",
        outer_v: "│",
        inner_v: "│",
      },
      Self::Double => BoxGridGlyphs {
        top_left: "╔",
        top_sep: "╦",
        top_right: "╗",
        mid_left: "╠",
        mid_sep: "╬",
        mid_right: "╣",
        bottom_left: "╚",
        bottom_sep: "╩",
        bottom_right: "╝",
        outer_h: "═",
        inner_h: "═",
        outer_v: "║",
        inner_v: "║",
      },
      Self::DoubleOuterSingleInner => BoxGridGlyphs {
        top_left: "╔",
        top_sep: "╤",
        top_right: "╗",
        mid_left: "╟",
        mid_sep: "┼",
        mid_right: "╢",
        bottom_left: "╚",
        bottom_sep: "╧",
        bottom_right: "╝",
        outer_h: "═",
        inner_h: "─",
        outer_v: "║",
        inner_v: "│",
      },
    }
  }
}

impl BoxGridGlyphs {
  /// Build a horizontal border or divider line across the given column widths.
  pub fn horizontal_rule(&self, column_widths: &[u16], edge: BoxGridEdge) -> String {
    let (left, sep, right, horiz) = match edge {
      BoxGridEdge::Top => (self.top_left, self.top_sep, self.top_right, self.outer_h),
      BoxGridEdge::Middle => (self.mid_left, self.mid_sep, self.mid_right, self.inner_h),
      BoxGridEdge::Bottom => (
        self.bottom_left,
        self.bottom_sep,
        self.bottom_right,
        self.outer_h,
      ),
    };
    let mut line = String::from(left);
    for (index, &width) in column_widths.iter().enumerate() {
      for _ in 0..width {
        line.push_str(horiz);
      }
      line.push_str(if index + 1 == column_widths.len() {
        right
      } else {
        sep
      });
    }
    line
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn line_border_has_all_eight_positions() {
    let c = BorderStyle::Line.to_custom().unwrap();
    assert_eq!(c.left_top.char, Some('┌'));
    assert_eq!(c.top.char, Some('─'));
    assert_eq!(c.right_top.char, Some('┐'));
    assert_eq!(c.right.char, Some('│'));
    assert_eq!(c.right_bottom.char, Some('┘'));
    assert_eq!(c.bottom.char, Some('─'));
    assert_eq!(c.left_bottom.char, Some('└'));
    assert_eq!(c.left.char, Some('│'));
  }

  #[test]
  fn none_returns_none() {
    assert!(BorderStyle::None.to_custom().is_none());
  }

  #[test]
  fn resolve_uses_position_over_api() {
    let pos = BorderCharacter {
      fg: Some(TextColor::Terminal(tg_core_style::TerminalColor::Red)),
      ..Default::default()
    };
    let style = pos.resolve(
      Some(&TextColor::Terminal(tg_core_style::TerminalColor::Blue)),
      None,
      None,
    );
    assert_eq!(
      style.foreground,
      Some(TextColor::Terminal(tg_core_style::TerminalColor::Red))
    );
  }

  #[test]
  fn resolve_falls_back_to_api_when_position_none() {
    let pos = BorderCharacter::default();
    let style = pos.resolve(
      Some(&TextColor::Terminal(tg_core_style::TerminalColor::Green)),
      None,
      None,
    );
    assert_eq!(
      style.foreground,
      Some(TextColor::Terminal(tg_core_style::TerminalColor::Green))
    );
  }

  #[test]
  fn box_grid_glyphs_format_horizontal_rules() {
    let single = BoxGridStyle::Single.glyphs();
    assert_eq!(
      single.horizontal_rule(&[2, 3], BoxGridEdge::Top),
      "┌──┬───┐"
    );
    assert_eq!(
      single.horizontal_rule(&[2, 3], BoxGridEdge::Middle),
      "├──┼───┤"
    );
    assert_eq!(
      single.horizontal_rule(&[2, 3], BoxGridEdge::Bottom),
      "└──┴───┘"
    );

    let mixed = BoxGridStyle::DoubleOuterSingleInner.glyphs();
    assert_eq!(mixed.horizontal_rule(&[1, 2], BoxGridEdge::Top), "╔═╤══╗");
    assert_eq!(
      mixed.horizontal_rule(&[1, 2], BoxGridEdge::Middle),
      "╟─┼──╢"
    );
    assert_eq!(
      mixed.horizontal_rule(&[1, 2], BoxGridEdge::Bottom),
      "╚═╧══╝"
    );
  }
}
