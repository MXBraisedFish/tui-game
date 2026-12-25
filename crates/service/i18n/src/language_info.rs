//! Presentation metadata for the active runtime language.

use crate::TextDirection;

/// Display metadata for a selectable language package.
///
/// # Fields
///
/// * `code` - The language package identifier.
/// * `direction` - The horizontal writing direction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageInfo {
  /// The language package identifier.
  pub code: String,
  /// The horizontal writing direction.
  pub direction: TextDirection,
}
