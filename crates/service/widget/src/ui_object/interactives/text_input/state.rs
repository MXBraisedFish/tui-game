//! Owned component state and per-frame hit-test caches.

use std::collections::HashMap;
use std::time::Instant;

use tg_service_layout::Rect;

use super::buffer::TextBuffer;
use super::types::{TextInputId, TextInputMode};

/// A retained copy of hit data for later inspection or replay.
///
/// # Fields
///
/// * `rect` - The rectangular region in terminal cells.
/// * `content_origin` - The unclipped physical text origin after alignment.
/// * `surface_rank` - The surface rank.
/// * `width` - The width in terminal columns.
/// * `text_align` - The alignment applied to each displayed line.
/// * `max_line_width` - The width of the longest displayed line.
/// * `first_line` - The first line.
/// * `single_start` - The single start.
/// * `order` - The order.
#[derive(Clone, Copy)]
pub(super) struct HitSnapshot {
  /// The rectangular region in terminal cells.
  pub rect: Rect,
  /// The original physical input origin, including alignment and clipping offsets.
  pub content_origin: (i32, i32),
  /// The surface rank.
  pub surface_rank: usize,
  /// The width in terminal columns.
  pub width: usize,
  /// The alignment used to resolve pointer positions within rendered lines.
  pub text_align: super::types::TextAlign,
  /// The widest displayed line used as the horizontal alignment container.
  pub max_line_width: u16,
  /// The first line.
  pub first_line: usize,
  /// The single start.
  pub single_start: usize,
  /// The order.
  pub order: u64,
}

/// The retained state of text input.
///
/// # Fields
///
/// * `buffer` - The buffer.
/// * `mode` - The text input mode carried by this text input state.
/// * `mouse` - Whether this input accepts pointer-driven focus and selection.
/// * `enter_submit` - Whether unmodified Enter submits.
/// * `hit` - The hit.
/// * `pending_cursor` - The pending cursor.
/// * `visual_line` - The visual line.
pub(super) struct TextInputState {
  /// The buffer.
  pub buffer: TextBuffer,
  /// The text input mode carried by this text input state.
  pub mode: TextInputMode,
  /// Whether this input accepts pointer-driven focus and selection.
  pub mouse: bool,
  /// Whether this input permits pointer delivery to controls below it.
  pub event_passthrough: bool,
  /// Whether unmodified Enter submits instead of inserting a newline.
  pub enter_submit: bool,
  /// The hit.
  pub hit: Option<HitSnapshot>,
  /// The pending cursor.
  pub pending_cursor: Option<(usize, usize)>,
  /// The visual line.
  pub visual_line: Option<usize>,
}

/// The collection of owned text input instances and their queued events.
///
/// # Fields
///
/// * `next_input_id` - The identifier of the next input.
/// * `inputs` - The inputs indexed by their declared keys.
pub(crate) struct TextInputObjects {
  /// The identifier of the next input.
  pub(super) next_input_id: u64,
  /// The inputs indexed by their declared keys.
  pub(super) inputs: HashMap<TextInputId, TextInputState>,
}

impl TextInputObjects {
  pub(crate) fn invalidate_orders(&mut self, orders: &std::collections::HashSet<u64>) {
    for state in self.inputs.values_mut() {
      if state.hit.is_some_and(|hit| orders.contains(&hit.order)) {
        state.hit = None;
      }
    }
  }
  /// Return the last submitted pointer order for one input.
  pub(crate) fn pointer_order(&self, id: TextInputId) -> Option<(usize, u64)> {
    self
      .inputs
      .get(&id)
      .and_then(|state| state.hit)
      .map(|hit| (hit.surface_rank, hit.order))
  }
  /// Return the foremost mouse-enabled input order at a physical point.
  pub(crate) fn pointer_order_at(&self, x: u16, y: u16) -> Option<(usize, u64)> {
    self
      .inputs
      .values()
      .filter_map(|state| {
        let hit = state.hit?;
        (state.mouse && !state.event_passthrough && hit.rect.contains(x, y))
          .then_some((hit.surface_rank, hit.order))
      })
      .max()
  }
  /// Create a text input objects with its initial state.
  pub(crate) fn new() -> Self {
    Self {
      next_input_id: 1,
      inputs: HashMap::new(),
    }
  }

  /// Discard hit rectangles from the previous drawing pass.
  pub(crate) fn clear_hits(&mut self) {
    for state in self.inputs.values_mut() {
      state.hit = None;
    }
  }
}

/// The active text input representation used by this module.
///
/// # Fields
///
/// * `pool_id` - The identity of the owning pool.
/// * `input_id` - The identifier of the input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ActiveTextInput {
  /// The identity of the owning pool.
  pub pool_id: u64,
  /// The identifier of the input.
  pub input_id: TextInputId,
}

/// The text input active representation used by this module.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum TextInputActive {
  /// The inactive setting for text input active.
  #[default]
  Inactive,
  /// The focused setting for text input active.
  Focused(ActiveTextInput),
}

/// The drag selection representation used by this module.
///
/// # Fields
///
/// * `active` - The active.
/// * `last_scroll` - The last scroll.
pub(super) struct DragSelection {
  /// The active.
  pub active: ActiveTextInput,
  /// The last scroll.
  pub last_scroll: Instant,
}
