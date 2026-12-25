//! Grapheme segmentation, terminal column widths, writing direction, and inline BiDi reordering.
//!
//! # Examples
//!
//! ```rust
//! use tg_core_unicode::{
//!   TextDirection, display_width, graphemes, mirror_char, reorder_visual_graphemes,
//! };
//!
//! assert_eq!(display_width("abc"), 3);
//! let combined = graphemes("e\u{0301}");
//! assert_eq!(combined.len(), 1);
//! assert_eq!(combined[0].display_width, 1);
//! assert_eq!(TextDirection::parse("RTL"), Some(TextDirection::Rtl));
//! assert_eq!(mirror_char('❮'), '❯');
//!
//! let rtl = ["א", "ב", "ג"];
//! let order = reorder_visual_graphemes(&rtl, TextDirection::Rtl);
//! assert_eq!(order.iter().map(|entry| entry.logical_index).collect::<Vec<_>>(), vec![2, 1, 0]);
//! ```

mod bidi;
mod direction;
mod measure;
mod types;

pub use bidi::{VisualGraphemeOrder, contains_rtl_or_bidi_controls, reorder_visual_graphemes};
pub use direction::{TextDirection, mirror_char};
pub use measure::{char_width, display_width, grapheme_columns, graphemes};
pub use types::GraphemeInfo;
