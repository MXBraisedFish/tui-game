//! Owned component state and per-frame hit-test caches.

use std::collections::HashMap;

use tg_core_input::MouseButton;

use super::super::pointer::PointerHit;
use super::types::{HitAreaId, HitAreaOptions};

/// The retained state of press.
///
/// # Fields
///
/// * `id` - The identifier of the owned object.
/// * `last_x` - The last x.
/// * `last_y` - The last y.
#[derive(Clone, Copy)]
pub(crate) struct PressState {
  /// The identifier of the owned object.
  pub id: HitAreaId,
  /// The last x.
  pub last_x: u16,
  /// The last y.
  pub last_y: u16,
}

/// The retained state of hit area.
///
/// # Fields
///
/// * `hit` - The clipped pointer hit geometry from the current frame.
/// * `options` - The hit area options carried by this hit area state.
pub(crate) struct HitAreaState {
  /// The clipped pointer hit geometry from the current frame.
  pub hit: Option<PointerHit>,
  /// The hit area options carried by this hit area state.
  pub options: HitAreaOptions,
}

/// The collection of owned hit area instances and their queued events.
///
/// # Fields
///
/// * `next_id` - The identifier of the next.
/// * `areas` - The areas indexed by their declared keys.
/// * `hovered` - The hovered.
/// * `pressed` - The pressed indexed by their declared keys.
/// * `pointer` - The pointer.
/// * `physical_pointer` - The physical pointer.
pub(crate) struct HitAreaObjects {
  /// The identifier of the next.
  pub next_id: u64,
  /// The areas indexed by their declared keys.
  pub areas: HashMap<HitAreaId, HitAreaState>,
  /// The hovered.
  pub hovered: Vec<HitAreaId>,
  pub candidates: Vec<HitAreaId>,
  pub captured: Vec<(HitAreaId, PressState)>,
  /// The pressed indexed by their declared keys.
  pub pressed: HashMap<(MouseButton, HitAreaId), PressState>,
  /// The pointer.
  pub pointer: Option<(u16, u16)>,
  /// The physical pointer.
  pub physical_pointer: Option<(u16, u16)>,
}

impl HitAreaObjects {
  /// Create a hit area objects with its initial state.
  pub(crate) fn new() -> Self {
    Self {
      next_id: 1,
      areas: HashMap::new(),
      hovered: Vec::new(),
      candidates: Vec::new(),
      captured: Vec::new(),
      pressed: HashMap::new(),
      pointer: None,
      physical_pointer: None,
    }
  }

  /// Discard hit rectangles from the previous drawing pass.
  pub(crate) fn clear_hits(&mut self) {
    for state in self.areas.values_mut() {
      state.hit = None;
    }
  }
}
