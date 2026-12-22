//! Shared pointer hit geometry and front-to-back routing primitives for interactive widgets.

use std::cmp::Reverse;

use tg_service_layout::Rect;

use crate::UiObjectPool;

/// Canonical clipped pointer hit geometry shared across interactive widgets.
///
/// # Fields
///
/// * `rect` - The clipped physical hit rectangle in terminal cells.
/// * `origin` - The unclipped physical surface content origin in terminal cells.
/// * `surface_rank` - The owning surface occlusion rank.
/// * `order` - The monotonic frame render order within the owning [`UiObjectPool`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PointerHit {
  /// The clipped physical hit rectangle in terminal cells.
  pub rect: Rect,
  /// The unclipped physical surface content origin in terminal cells.
  pub origin: (i32, i32),
  /// The owning surface occlusion rank.
  pub surface_rank: usize,
  /// The monotonic frame render order within the owning [`UiObjectPool`].
  pub order: u64,
}

impl PointerHit {
  /// Build a pointer hit from canvas-resolved layer geometry and pool render order.
  pub(crate) fn from_resolved(resolved: (Rect, (i32, i32), usize), order: u64) -> Self {
    let (rect, origin, surface_rank) = resolved;
    Self {
      rect,
      origin,
      surface_rank,
      order,
    }
  }

  /// Return the front-to-back ordering key `(surface_rank, order)`.
  pub(crate) const fn z_key(self) -> (usize, u64) {
    (self.surface_rank, self.order)
  }

  /// Report whether physical terminal point `(x, y)` lies inside this clipped hit rectangle.
  pub(crate) fn contains(self, x: u16, y: u16) -> bool {
    self.rect.contains(x, y)
  }

  /// Report whether this hit is unoccluded and owns pointer input at physical point `(x, y)`.
  pub(crate) fn is_top_at(self, pool: &UiObjectPool, x: u16, y: u16) -> bool {
    self.contains(x, y) && pool.pointer_region_is_top(self.surface_rank, self.order, x, y)
  }

  /// Report whether at least one cell of this hit rectangle remains visible in `pool`.
  pub(crate) fn is_visible(self, pool: &UiObjectPool) -> bool {
    pool.pointer_rect_is_visible(self.rect, self.surface_rank, self.order)
  }

  /// Report whether an active pointer capture on this hit remains unoccluded at `(x, y)`.
  pub(crate) fn capture_valid_at(self, pool: &UiObjectPool, x: u16, y: u16) -> bool {
    pool.pointer_parent_contains(self.surface_rank, self.order, x, y)
      && pool
        .pointer_order_at(x, y)
        .is_none_or(|top| top.0 <= self.surface_rank)
  }

  /// Convert physical coordinate `(x, y)` into clamped origin-relative coordinates.
  pub(crate) fn local_point(self, x: u16, y: u16) -> (u16, u16) {
    (
      i32::from(x)
        .saturating_sub(self.origin.0)
        .clamp(0, i32::from(u16::MAX)) as u16,
      i32::from(y)
        .saturating_sub(self.origin.1)
        .clamp(0, i32::from(u16::MAX)) as u16,
    )
  }
}

/// Filter candidates to unoccluded hits at `(x, y)` and return them sorted front to back.
pub(crate) fn top_hits_sorted<T>(
  pool: &UiObjectPool,
  x: u16,
  y: u16,
  candidates: impl IntoIterator<Item = (T, PointerHit)>,
) -> Vec<T> {
  let top = pool.pointer_order_at(x, y);
  let mut matched = candidates
    .into_iter()
    .filter(|(_, hit)| hit.contains(x, y) && top.is_none_or(|order| hit.z_key() >= order))
    .map(|(item, hit)| (item, hit.z_key()))
    .collect::<Vec<_>>();
  matched.sort_by_key(|(_, key)| Reverse(*key));
  matched.into_iter().map(|(item, _)| item).collect()
}

/// Return the highest `(surface_rank, order)` among hits covering physical point `(x, y)`.
pub(crate) fn max_hit_order_at(
  x: u16,
  y: u16,
  hits: impl IntoIterator<Item = PointerHit>,
) -> Option<(usize, u64)> {
  hits
    .into_iter()
    .filter(|hit| hit.contains(x, y))
    .map(PointerHit::z_key)
    .max()
}
