//! Unified host notification queue, lifecycle, source scoping, and pure multi-line layout.
//!
//! Legacy callers may convert [`PopupRequest`] into [`PopupSpec`]; new callers can
//! submit [`PopupSpec`] values through [`PopupService::enqueue`] and render the non-overlapping
//! [`PopupFrameLayout`] returned by [`PopupService::layout_with_direction`] or [`PopupService::layout`].
//!
//! # Examples
//!
//! ```rust
//! use std::time::Duration;
//!
//! use tg_core_style::{TerminalColor, TextColor};
//! use tg_service_popup::{
//!   PopupDismissEvent, PopupRequest, PopupService, PopupSpec, Size, TextAlign,
//! };
//!
//! fn main() {
//!   let mut popups = PopupService::new();
//!   assert!(popups.enqueue(PopupSpec::from(PopupRequest {
//!     text: "saved".to_string(),
//!     color: TextColor::Terminal(TerminalColor::Green),
//!     duration: Duration::from_secs(2),
//!     dismiss_on: vec![PopupDismissEvent::UiInput],
//!     replaceable: true,
//!     persistent: false,
//!   }))
//!   .id()
//!   .is_some());
//!   let view = popups.view().expect("popup is visible");
//!   assert!(
//!     !popups.dismiss(PopupDismissEvent::UiInput),
//!     "too early to dismiss"
//!   );
//!   popups.update(Duration::from_secs(1));
//!   assert!(popups.dismiss(PopupDismissEvent::UiInput));
//!   assert!(popups.view().is_none());
//!
//!   let spec = PopupSpec::plain("Line 1\nLine 2", TextColor::Terminal(TerminalColor::Yellow))
//!     .with_line_align(TextAlign::Center);
//!   popups.enqueue(spec);
//!   let frame = popups.layout(Size { width: 40, height: 10 });
//!   assert_eq!(frame.items.len(), 1);
//!   assert_eq!(frame.items[0].lines.len(), 2);
//!   println!("popup ok: {}", view.text);
//! }
//! ```

mod layout;
mod types;

#[cfg(test)]
#[path = "tests.rs"]
mod direction_tests;

use std::{
  collections::{HashMap, HashSet},
  time::Duration,
};

use crate::layout::{LayoutCandidate, layout_candidates, page_count_for_viewport};
pub use crate::types::{
  CONDITIONAL_DISMISS_DELAY, DEFAULT_QUEUE_CAPACITY_PER_ANCHOR, DrawTextParams, LayoutLine,
  PopupAnchor, PopupDismissEvent, PopupEnqueueResult, PopupFrameLayout, PopupId, PopupLayout,
  PopupMargin, PopupPadding, PopupPlacedLine, PopupPriority, PopupRequest, PopupSpec, PopupTone,
  PopupView, Rect, RichTextParams, Size, StyledGrapheme, TerminalColor, TextAlign, TextColor,
  TextDirection, TextMode, TextStyle, TextWrapMode,
};

#[derive(Clone, Debug)]
struct PopupEntry {
  id: PopupId,
  seq: u64,
  spec: PopupSpec,
  elapsed: Duration,
  page_index: usize,
  merged_count: usize,
}

impl PopupEntry {
  fn accepts_dismiss(&self, event: PopupDismissEvent) -> bool {
    self.elapsed >= self.spec.dismiss_delay && self.spec.dismiss_on.contains(&event)
  }
}

#[derive(Default)]
struct AnchorSlot {
  active: Option<PopupEntry>,
  queue: Vec<PopupEntry>,
}

/// The public entry point for popup queue, lifecycle, source scoping, and layout operations.
pub struct PopupService {
  slots: HashMap<PopupAnchor, AnchorSlot>,
  suspended_sources: HashSet<String>,
  next_seq: u64,
  max_queued_per_anchor: usize,
}

impl PopupService {
  /// Create a popup service with its default per-anchor queue capacity.
  pub fn new() -> Self {
    Self::with_queue_capacity(DEFAULT_QUEUE_CAPACITY_PER_ANCHOR)
  }

  /// Create a popup service with an explicit per-anchor queue capacity.
  pub fn with_queue_capacity(max_queued_per_anchor: usize) -> Self {
    Self {
      slots: HashMap::new(),
      suspended_sources: HashSet::new(),
      next_seq: 1,
      max_queued_per_anchor: max_queued_per_anchor.max(1),
    }
  }

  /// Submit a unified popup specification with priority ordering, deduplication, and bounded
  /// queuing.
  ///
  /// Replacement requires permission from the active popup and a preemption request from
  /// the incoming popup. The plain and rich compatibility constructors also request
  /// replacement when their priority meets or exceeds the active popup's priority.
  pub fn enqueue(&mut self, spec: PopupSpec) -> PopupEnqueueResult {
    let anchor = spec.anchor;
    let is_suspended = self.is_entry_source_suspended(spec.source.as_deref());

    if let Some(key) = spec.dedup_key.as_deref()
      && let Some(updated_id) = self.update_by_dedup_key(anchor, key, &spec)
    {
      return PopupEnqueueResult::Updated(updated_id);
    }

    if spec.legacy_request
      && anchor == PopupAnchor::TopCenter
      && self
        .slots
        .get(&anchor)
        .and_then(|slot| slot.active.as_ref())
        .is_some_and(|active| !active.spec.can_be_preempted())
    {
      return PopupEnqueueResult::Dropped;
    }

    let id = self.allocate_id();
    let entry = PopupEntry {
      id,
      seq: id.0,
      spec,
      elapsed: Duration::ZERO,
      page_index: 0,
      merged_count: 0,
    };

    if is_suspended {
      return self.push_into_queue(anchor, entry);
    }

    let slot = self.slots.entry(anchor).or_default();
    match slot.active.as_ref() {
      None => {
        slot.active = Some(entry);
        PopupEnqueueResult::Shown(id)
      }
      Some(active) => {
        let requests_preemption = entry.spec.preempt_current
          || (entry.spec.priority_preemption && entry.spec.priority >= active.spec.priority);
        if active.spec.can_be_preempted() && requests_preemption {
          slot.active = Some(entry);
          PopupEnqueueResult::Replaced(id)
        } else {
          self.push_into_queue(anchor, entry)
        }
      }
    }
  }

  /// Advance the visible time of active, non-suspended popups using the supplied frame timing.
  pub fn update(&mut self, dt: Duration) {
    self.tick_visible(dt, None);
  }

  /// Advance only popups that are actually visible in `viewport` after non-overlapping layout.
  ///
  /// Queued, source-suspended, and overlap-deferred popups pause their visible time.
  /// Persistent popups track visible time for dismiss events and have no expiry.
  pub fn update_with_viewport(&mut self, dt: Duration, viewport: Size) {
    let frame = self.layout(viewport);
    let visible: HashSet<PopupId> = frame.items.iter().map(|item| item.id).collect();
    self.tick_visible(dt, Some(&visible));
  }

  /// Return the shortest remaining auto-expiry time across active, non-suspended popups.
  ///
  /// Return `None` if no active popup can expire automatically. Page changes are manual.
  /// This query is independent of viewport overlap.
  pub fn next_deadline_in(&self) -> Option<Duration> {
    self
      .slots
      .values()
      .filter_map(|slot| slot.active.as_ref())
      .filter(|entry| {
        !entry.spec.persistent && !self.is_entry_source_suspended(entry.spec.source.as_deref())
      })
      .map(|entry| entry.spec.duration.saturating_sub(entry.elapsed))
      .min()
  }

  /// Dismiss active popups whose configured dismiss event and minimum display delay permit it.
  ///
  /// Use [`Self::dismiss_id_on`] for clicks targeting a specific popup. Broadcast
  /// `ClickOutside` only when the click is outside every active popup.
  pub fn dismiss(&mut self, event: PopupDismissEvent) -> bool {
    if event == PopupDismissEvent::ClickSelf {
      return false;
    }
    let mut dismissed_any = false;
    for anchor in PopupAnchor::ALL {
      dismissed_any |= self.dismiss_active_on(anchor, None, event);
    }
    dismissed_any
  }

  /// Dismiss an active popup when its ID, configured event, and visible delay match.
  ///
  /// Promote the next eligible popup at the same anchor. Queued and source-suspended
  /// popups do not receive events.
  pub fn dismiss_id_on(&mut self, id: PopupId, event: PopupDismissEvent) -> bool {
    PopupAnchor::ALL
      .into_iter()
      .any(|anchor| self.dismiss_active_on(anchor, Some(id), event))
  }

  fn dismiss_active_on(
    &mut self,
    anchor: PopupAnchor,
    id: Option<PopupId>,
    event: PopupDismissEvent,
  ) -> bool {
    let Some(slot) = self.slots.get_mut(&anchor) else {
      return false;
    };
    let matches = slot.active.as_ref().is_some_and(|entry| {
      id.is_none_or(|id| entry.id == id)
        && entry.accepts_dismiss(event)
        && !entry
          .spec
          .source
          .as_deref()
          .is_some_and(|source| self.suspended_sources.contains(source))
    });
    if matches {
      slot.active = None;
      self.promote_anchor(anchor);
    }
    matches
  }

  /// Dismiss an active or queued popup matching `dedup_key` immediately.
  pub fn dismiss_by_key(&mut self, dedup_key: &str) -> bool {
    let mut removed = false;
    for anchor in PopupAnchor::ALL {
      let mut promote = false;
      if let Some(slot) = self.slots.get_mut(&anchor) {
        if slot
          .active
          .as_ref()
          .is_some_and(|active| active.spec.dedup_key.as_deref() == Some(dedup_key))
        {
          slot.active = None;
          promote = true;
          removed = true;
        }
        let before = slot.queue.len();
        slot
          .queue
          .retain(|entry| entry.spec.dedup_key.as_deref() != Some(dedup_key));
        if slot.queue.len() != before {
          removed = true;
        }
      }
      if promote {
        self.promote_anchor(anchor);
      }
    }
    removed
  }

  /// Dismiss an active or queued popup by its [`PopupId`].
  pub fn dismiss_id(&mut self, id: PopupId) -> bool {
    for anchor in PopupAnchor::ALL {
      let mut promote = false;
      let mut removed = false;
      if let Some(slot) = self.slots.get_mut(&anchor) {
        if slot.active.as_ref().is_some_and(|active| active.id == id) {
          slot.active = None;
          promote = true;
          removed = true;
        } else {
          let before = slot.queue.len();
          slot.queue.retain(|entry| entry.id != id);
          removed = slot.queue.len() != before;
        }
      }
      if promote {
        self.promote_anchor(anchor);
      }
      if removed {
        return true;
      }
    }
    false
  }

  /// Suspend all popups belonging to `source`, pausing their timers and hiding them until resumed.
  pub fn suspend_source(&mut self, source: &str) {
    self.suspended_sources.insert(source.to_string());
    for anchor in PopupAnchor::ALL {
      let mut displaced = None;
      if let Some(slot) = self.slots.get_mut(&anchor)
        && slot
          .active
          .as_ref()
          .is_some_and(|active| active.spec.source.as_deref() == Some(source))
      {
        displaced = slot.active.take();
      }
      if let Some(entry) = displaced {
        if let Some(slot) = self.slots.get_mut(&anchor) {
          slot.queue.push(entry);
          sort_queue(&mut slot.queue);
        }
        self.promote_anchor(anchor);
      }
    }
  }

  /// Resume popups belonging to `source` and promote eligible queued entries into empty anchors.
  pub fn resume_source(&mut self, source: &str) {
    self.suspended_sources.remove(source);
    for anchor in PopupAnchor::ALL {
      self.promote_anchor(anchor);
    }
  }

  /// Report whether `source` is currently suspended.
  pub fn is_source_suspended(&self, source: &str) -> bool {
    self.suspended_sources.contains(source)
  }

  /// Remove all active and queued popups belonging to `source`, returning the count removed.
  pub fn clear_source(&mut self, source: &str) -> usize {
    let mut removed = 0;
    for anchor in PopupAnchor::ALL {
      let mut promote = false;
      if let Some(slot) = self.slots.get_mut(&anchor) {
        if slot
          .active
          .as_ref()
          .is_some_and(|active| active.spec.source.as_deref() == Some(source))
        {
          slot.active = None;
          removed += 1;
          promote = true;
        }
        let before = slot.queue.len();
        slot
          .queue
          .retain(|entry| entry.spec.source.as_deref() != Some(source));
        removed += before.saturating_sub(slot.queue.len());
      }
      if promote {
        self.promote_anchor(anchor);
      }
    }
    removed
  }

  /// Remove all active and queued popups without waiting for dismiss events.
  pub fn clear(&mut self) {
    self.slots.clear();
  }

  /// Advance a paginated active popup at `anchor` to the next page for `viewport`.
  pub fn next_page(&mut self, anchor: PopupAnchor, viewport: Size) -> bool {
    let Some(active) = self
      .slots
      .get_mut(&anchor)
      .and_then(|slot| slot.active.as_mut())
    else {
      return false;
    };
    if !active.spec.paginated {
      return false;
    }
    let total = page_count_for_viewport(&active.spec, viewport, TextDirection::Ltr);
    if active.page_index + 1 < total {
      active.page_index += 1;
      true
    } else {
      false
    }
  }

  /// Move a paginated active popup at `anchor` to the previous page for `viewport`.
  pub fn prev_page(&mut self, anchor: PopupAnchor, viewport: Size) -> bool {
    let Some(active) = self
      .slots
      .get_mut(&anchor)
      .and_then(|slot| slot.active.as_mut())
    else {
      return false;
    };
    if !active.spec.paginated {
      return false;
    }
    let total = page_count_for_viewport(&active.spec, viewport, TextDirection::Ltr);
    let clamped = active.page_index.min(total.saturating_sub(1));
    if clamped > 0 {
      active.page_index = clamped - 1;
      true
    } else {
      false
    }
  }

  /// Return the legacy view of the primary active popup when one is visible.
  pub fn view(&self) -> Option<PopupView> {
    let active = self.primary_active()?;
    Some(PopupView {
      text: active.spec.text.clone(),
      color: active.spec.color,
    })
  }

  /// Lay out active popups with a left-to-right default for unspecified directions.
  pub fn layout(&self, viewport: Size) -> PopupFrameLayout {
    self.layout_with_direction(viewport, TextDirection::Ltr)
  }

  /// Lay out active popups without overlap using the caller's default writing direction.
  ///
  /// Each [`PopupSpec::text_direction`] override takes precedence. Logical alignment and
  /// inline bidirectional ordering use the same direction for each popup.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_popup::{PopupService, PopupSpec, Size, TextAlign, TextDirection};
  ///
  /// let mut popups = PopupService::new();
  /// popups.enqueue(PopupSpec::new("ABCD\nX").with_line_align(TextAlign::Start));
  /// let size = Size { width: 24, height: 8 };
  /// let frame = popups.layout_with_direction(size, TextDirection::Rtl);
  /// let item = &frame.items[0];
  /// assert_eq!(item.lines[1].x, item.content_rect.x + 3);
  /// ```
  pub fn layout_with_direction(
    &self,
    viewport: Size,
    default_direction: TextDirection,
  ) -> PopupFrameLayout {
    let mut active_entries: Vec<&PopupEntry> = self
      .slots
      .values()
      .filter_map(|slot| slot.active.as_ref())
      .filter(|entry| !self.is_entry_source_suspended(entry.spec.source.as_deref()))
      .collect();
    active_entries.sort_by(|a, b| {
      b.spec
        .priority
        .cmp(&a.spec.priority)
        .then_with(|| {
          a.spec
            .anchor
            .order_index()
            .cmp(&b.spec.anchor.order_index())
        })
        .then_with(|| a.seq.cmp(&b.seq))
    });
    let candidates: Vec<LayoutCandidate<'_>> = active_entries
      .into_iter()
      .map(|entry| LayoutCandidate {
        id: entry.id,
        spec: &entry.spec,
        page_index: entry.page_index,
        merged_count: entry.merged_count,
      })
      .collect();
    layout_candidates(&candidates, viewport, default_direction)
  }

  /// Return the number of currently active (non-suspended) popups across all anchors.
  pub fn active_count(&self) -> usize {
    self
      .slots
      .values()
      .filter_map(|slot| slot.active.as_ref())
      .filter(|entry| !self.is_entry_source_suspended(entry.spec.source.as_deref()))
      .count()
  }

  /// Return the number of queued (including suspended) popups waiting across all anchors.
  pub fn queued_count(&self) -> usize {
    self.slots.values().map(|slot| slot.queue.len()).sum()
  }

  fn allocate_id(&mut self) -> PopupId {
    let id = PopupId(self.next_seq);
    self.next_seq = self.next_seq.saturating_add(1);
    id
  }

  fn is_entry_source_suspended(&self, source: Option<&str>) -> bool {
    source.is_some_and(|src| self.suspended_sources.contains(src))
  }

  fn primary_active(&self) -> Option<&PopupEntry> {
    if let Some(top) = self
      .slots
      .get(&PopupAnchor::TopCenter)
      .and_then(|slot| slot.active.as_ref())
      .filter(|entry| !self.is_entry_source_suspended(entry.spec.source.as_deref()))
    {
      return Some(top);
    }
    PopupAnchor::ALL.into_iter().find_map(|anchor| {
      self
        .slots
        .get(&anchor)
        .and_then(|slot| slot.active.as_ref())
        .filter(|entry| !self.is_entry_source_suspended(entry.spec.source.as_deref()))
    })
  }

  fn update_by_dedup_key(
    &mut self,
    anchor: PopupAnchor,
    key: &str,
    incoming: &PopupSpec,
  ) -> Option<PopupId> {
    let slot = self.slots.get_mut(&anchor)?;
    if let Some(active) = slot.active.as_mut()
      && active.spec.dedup_key.as_deref() == Some(key)
    {
      let text_changed = active.spec.text != incoming.text;
      active.spec = incoming.clone();
      active.elapsed = Duration::ZERO;
      if text_changed {
        active.page_index = 0;
      }
      return Some(active.id);
    }
    if let Some(queued) = slot
      .queue
      .iter_mut()
      .find(|entry| entry.spec.dedup_key.as_deref() == Some(key))
    {
      let id = queued.id;
      let text_changed = queued.spec.text != incoming.text;
      queued.spec = incoming.clone();
      if text_changed {
        queued.page_index = 0;
      }
      sort_queue(&mut slot.queue);
      return Some(id);
    }
    None
  }

  fn push_into_queue(&mut self, anchor: PopupAnchor, entry: PopupEntry) -> PopupEnqueueResult {
    let limit = self.max_queued_per_anchor;
    let slot = self.slots.entry(anchor).or_default();
    if slot.queue.len() < limit {
      let id = entry.id;
      slot.queue.push(entry);
      sort_queue(&mut slot.queue);
      return PopupEnqueueResult::Queued(id);
    }

    if entry.spec.priority == PopupPriority::Low {
      if let Some(existing_low) = slot
        .queue
        .iter_mut()
        .rev()
        .find(|queued| queued.spec.priority == PopupPriority::Low)
      {
        existing_low.spec = entry.spec;
        existing_low.merged_count = existing_low.merged_count.saturating_add(1);
        existing_low.page_index = 0;
        let id = existing_low.id;
        return PopupEnqueueResult::Merged(id);
      }
      return PopupEnqueueResult::Dropped;
    }

    // Queue is full for a Normal/High/Critical entry: evict the lowest-priority queued item
    // strictly below the incoming priority when one exists.
    if let Some((evict_idx, _)) = slot
      .queue
      .iter()
      .enumerate()
      .filter(|(_, queued)| queued.spec.priority < entry.spec.priority)
      .min_by(|(_, a), (_, b)| {
        a.spec
          .priority
          .cmp(&b.spec.priority)
          .then_with(|| a.seq.cmp(&b.seq))
      })
    {
      slot.queue.remove(evict_idx);
      let id = entry.id;
      slot.queue.push(entry);
      sort_queue(&mut slot.queue);
      return PopupEnqueueResult::Queued(id);
    }

    PopupEnqueueResult::Dropped
  }

  fn tick_visible(&mut self, dt: Duration, visible_filter: Option<&HashSet<PopupId>>) {
    for anchor in PopupAnchor::ALL {
      let mut expired = false;
      if let Some(slot) = self.slots.get_mut(&anchor)
        && let Some(active) = slot.active.as_mut()
      {
        let suspended = active
          .spec
          .source
          .as_deref()
          .is_some_and(|src| self.suspended_sources.contains(src));
        let visible = visible_filter.is_none_or(|ids| ids.contains(&active.id));
        if !suspended && visible {
          active.elapsed = active.elapsed.saturating_add(dt);
          if !active.spec.persistent && active.elapsed >= active.spec.duration {
            slot.active = None;
            expired = true;
          }
        }
      }
      if expired {
        self.promote_anchor(anchor);
      }
    }
  }

  fn promote_anchor(&mut self, anchor: PopupAnchor) {
    let Some(slot) = self.slots.get_mut(&anchor) else {
      return;
    };
    if slot.active.is_some() {
      return;
    }
    sort_queue(&mut slot.queue);
    if let Some(index) = slot.queue.iter().position(|entry| {
      !entry
        .spec
        .source
        .as_deref()
        .is_some_and(|src| self.suspended_sources.contains(src))
    }) {
      slot.active = Some(slot.queue.remove(index));
    }
  }
}

impl Default for PopupService {
  fn default() -> Self {
    Self::new()
  }
}

fn sort_queue(queue: &mut [PopupEntry]) {
  queue.sort_by(|a, b| {
    b.spec
      .priority
      .cmp(&a.spec.priority)
      .then_with(|| a.seq.cmp(&b.seq))
  });
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::layout::rects_overlap;

  fn legacy_request(text: &str, replaceable: bool) -> PopupRequest {
    PopupRequest {
      text: text.to_string(),
      color: TextColor::Rgb { r: 1, g: 2, b: 3 },
      duration: Duration::from_secs(2),
      dismiss_on: vec![PopupDismissEvent::UiInput],
      replaceable,
      persistent: false,
    }
  }

  fn rendered_line_text(line: &PopupPlacedLine) -> String {
    line
      .line
      .items
      .iter()
      .map(|item| item.text.as_str())
      .collect()
  }

  #[test]
  fn non_replaceable_popup_rejects_new_popup_until_dismissed() {
    let mut service = PopupService::new();
    assert!(
      service
        .enqueue(PopupSpec::from(legacy_request("first", false)))
        .id()
        .is_some()
    );
    assert!(
      service
        .enqueue(PopupSpec::from(legacy_request("second", true)))
        .id()
        .is_none()
    );
    assert_eq!(service.view().unwrap().text, "first");
    service.update(CONDITIONAL_DISMISS_DELAY);
    assert!(service.dismiss(PopupDismissEvent::UiInput));
    assert!(
      service
        .enqueue(PopupSpec::from(legacy_request("second", true)))
        .id()
        .is_some()
    );
  }

  #[test]
  fn popup_expires_after_requested_duration() {
    let mut service = PopupService::new();
    service.enqueue(PopupSpec::from(legacy_request("short", true)));
    service.update(Duration::from_secs(2));
    assert!(service.view().is_none());
  }

  #[test]
  fn persistent_popup_does_not_expire_or_accept_replacement() {
    let mut service = PopupService::new();
    let mut persistent = legacy_request("stopping", false);
    persistent.persistent = true;
    persistent.dismiss_on.clear();

    assert!(service.enqueue(PopupSpec::from(persistent)).id().is_some());
    service.update(Duration::MAX);

    assert_eq!(service.view().unwrap().text, "stopping");
    assert!(!service.dismiss(PopupDismissEvent::UiInput));
    assert!(
      service
        .enqueue(PopupSpec::from(legacy_request("replacement", true)))
        .id()
        .is_none()
    );
  }

  #[test]
  fn single_two_and_seven_line_popups_size_by_real_wrapped_height_at_top_center() {
    let viewport = Size {
      width: 60,
      height: 20,
    };
    for (lines, expected_rows) in [
      ("Single line toast", 1u16),
      ("First line\nSecond line", 2u16),
      ("L1\nL2\nL3\nL4\nL5\nL6\nL7", 7u16),
    ] {
      let mut service = PopupService::new();
      service.enqueue(PopupSpec::plain(
        lines,
        TextColor::Terminal(TerminalColor::Green),
      ));
      let frame = service.layout(viewport);
      assert_eq!(frame.items.len(), 1);
      let item = &frame.items[0];
      assert_eq!(item.anchor, PopupAnchor::TopCenter);
      assert_eq!(item.lines.len(), usize::from(expected_rows));
      assert_eq!(item.content_rect.height, expected_rows);
      assert_eq!(item.frame_rect.height, expected_rows + 2);
      assert_eq!(item.frame_rect.y, 1);
      assert_eq!(
        item.frame_rect.x,
        (viewport.width - item.frame_rect.width) / 2
      );
      for (idx, placed) in item.lines.iter().enumerate() {
        assert_eq!(placed.y, item.content_rect.y + idx as u16);
      }
    }
  }

  #[test]
  fn long_cjk_english_and_emoji_wrap_accurately_and_relayout_on_resize() {
    let mut service = PopupService::new();
    let message = "已复制选区 🎉 Selected terminal cells are now available on the clipboard";
    service.enqueue(
      PopupSpec::plain(
        message,
        TextColor::Rgb {
          r: 255,
          g: 130,
          b: 85,
        },
      )
      .with_limits(Some(24), None),
    );

    let wide = service.layout(Size {
      width: 80,
      height: 24,
    });
    assert_eq!(wide.items.len(), 1);
    let wide_item = &wide.items[0];
    assert!(wide_item.lines.len() >= 3);
    assert!(wide_item.lines.iter().all(|line| line.line.width <= 24));
    assert_eq!(
      wide_item.frame_rect.height,
      wide_item.lines.len() as u16 + 2
    );

    // Resizing narrower forces tighter wrapping and taller box automatically.
    let narrow = service.layout(Size {
      width: 16,
      height: 24,
    });
    assert_eq!(narrow.items.len(), 1);
    let narrow_item = &narrow.items[0];
    assert!(narrow_item.frame_rect.width <= 16);
    assert!(narrow_item.lines.len() > wide_item.lines.len());
    assert!(
      narrow_item
        .lines
        .iter()
        .all(|line| line.line.width <= usize::from(narrow_item.content_rect.width))
    );
  }

  #[test]
  fn line_alignment_positions_left_center_and_right_per_cell() {
    let viewport = Size {
      width: 40,
      height: 12,
    };
    let text = "12345678\nab";
    for (align, expected_second_offset) in [
      (TextAlign::Left, 0u16),
      (TextAlign::Center, 3u16),
      (TextAlign::Right, 6u16),
    ] {
      let mut service = PopupService::new();
      service.enqueue(
        PopupSpec::plain(text, TextColor::Terminal(TerminalColor::White)).with_line_align(align),
      );
      let frame = service.layout(viewport);
      let item = &frame.items[0];
      assert_eq!(item.content_rect.width, 8);
      assert_eq!(item.lines[0].x, item.content_rect.x);
      assert_eq!(
        item.lines[1].x,
        item.content_rect.x + expected_second_offset
      );
      assert_eq!(rendered_line_text(&item.lines[0]), "12345678");
      assert_eq!(rendered_line_text(&item.lines[1]), "ab");
    }
  }

  #[test]
  fn plain_mode_escapes_dynamic_values_while_rich_mode_renders_tags_and_keybinds() {
    let viewport = Size {
      width: 60,
      height: 12,
    };
    let mut service = PopupService::new();
    let dynamic_plain = "f%<red>error</red> {value:name} {key:exit}";
    service.enqueue(PopupSpec::plain(
      dynamic_plain,
      TextColor::Terminal(TerminalColor::Red),
    ));
    let plain_frame = service.layout(viewport);
    let plain_line = rendered_line_text(&plain_frame.items[0].lines[0]);
    assert_eq!(plain_line, dynamic_plain);

    service.clear();
    let mut params = RichTextParams::default();
    params
      .values
      .insert("mod_id".to_string(), "demo_pack".to_string());
    params
      .key_actions
      .insert("copy_mode.exit".to_string(), vec![vec!["esc".to_string()]]);
    service.enqueue(PopupSpec::rich(
      "Press <b>{key:copy_mode.exit}</b> for {value:mod_id}",
      Some(params),
      TextColor::Terminal(TerminalColor::White),
    ));
    let rich_frame = service.layout(viewport);
    let rich_line = &rich_frame.items[0].lines[0];
    let text = rendered_line_text(rich_line);
    assert!(
      text.contains("Esc"),
      "expected rendered keybind, got {text}"
    );
    assert!(
      text.contains("demo_pack"),
      "expected substituted value, got {text}"
    );
    assert!(rich_line.line.items.iter().any(|item| item.style.bold));
  }

  #[test]
  fn critical_error_on_extreme_narrow_viewport_never_collapses_to_ellipsis_only() {
    let mut service = PopupService::new();
    service.enqueue(
      PopupSpec::plain(
        "FATAL: disk write failed",
        TextColor::Terminal(TerminalColor::Red),
      )
      .with_policy(PopupPriority::Critical, false),
    );
    let frame = service.layout(Size {
      width: 6,
      height: 3,
    });
    assert_eq!(frame.items.len(), 1);
    let item = &frame.items[0];
    let text = rendered_line_text(&item.lines[0]);
    assert!(
      !text.is_empty() && text != "..." && text != "\u{2026}",
      "critical error must retain real message characters, got {text:?}"
    );
    assert!(
      text.starts_with('F'),
      "expected actual error prefix, got {text:?}"
    );
  }

  #[test]
  fn long_guide_supports_pagination_across_narrow_height() {
    let mut service = PopupService::new();
    let guide_text = "Step 1\nStep 2\nStep 3\nStep 4\nStep 5";
    service.enqueue(
      PopupSpec::plain(guide_text, TextColor::Terminal(TerminalColor::White))
        .with_anchor(PopupAnchor::TopLeft)
        .with_box(
          false,
          PopupPadding {
            horizontal: 1,
            vertical: 1,
          },
          PopupMargin {
            horizontal: 0,
            vertical: 0,
          },
        )
        .with_limits(Some(20), Some(2))
        .with_lifetime(Duration::ZERO, true)
        .with_paginated(true),
    );
    let viewport = Size {
      width: 40,
      height: 12,
    };
    let page0 = service.layout(viewport);
    assert_eq!(page0.items[0].page_index, 0);
    assert_eq!(page0.items[0].total_pages, 3);
    assert_eq!(rendered_line_text(&page0.items[0].lines[0]), "Step 1");
    assert_eq!(rendered_line_text(&page0.items[0].lines[1]), "Step 2");

    assert!(service.next_page(PopupAnchor::TopLeft, viewport));
    let page1 = service.layout(viewport);
    assert_eq!(page1.items[0].page_index, 1);
    assert_eq!(rendered_line_text(&page1.items[0].lines[0]), "Step 3");
    assert_eq!(rendered_line_text(&page1.items[0].lines[1]), "Step 4");

    assert!(service.next_page(PopupAnchor::TopLeft, viewport));
    let page2 = service.layout(viewport);
    assert_eq!(page2.items[0].page_index, 2);
    assert_eq!(rendered_line_text(&page2.items[0].lines[0]), "Step 5");
    assert!(!service.next_page(PopupAnchor::TopLeft, viewport));

    assert!(service.prev_page(PopupAnchor::TopLeft, viewport));
    assert_eq!(service.layout(viewport).items[0].page_index, 1);
  }

  #[test]
  fn priority_queue_dedup_in_place_and_low_priority_bounded_merging_work() {
    let mut service = PopupService::with_queue_capacity(2);
    // Non-replaceable active toast keeps slot while higher/lower items queue.
    let active_id = service
      .enqueue(
        PopupSpec::plain(
          "Active progress 10%",
          TextColor::Terminal(TerminalColor::Cyan),
        )
        .with_policy(PopupPriority::Normal, false)
        .with_dedup_key("export.progress")
        .with_lifetime(Duration::from_secs(2), false),
      )
      .id()
      .unwrap();

    // Progress update with same dedup key updates in place and resets timer.
    service.update(Duration::from_secs(1));
    assert_eq!(
      service.enqueue(
        PopupSpec::plain(
          "Active progress 60%",
          TextColor::Terminal(TerminalColor::Cyan)
        )
        .with_policy(PopupPriority::Normal, false)
        .with_dedup_key("export.progress")
        .with_lifetime(Duration::from_secs(2), false),
      ),
      PopupEnqueueResult::Updated(active_id)
    );
    assert_eq!(service.view().unwrap().text, "Active progress 60%");
    service.update(Duration::from_secs(1));
    assert!(
      service.view().is_some(),
      "timer must reset on in-place update"
    );

    // Enqueue Low then High; High must display before Low once active expires.
    let low_id = match service.enqueue(
      PopupSpec::plain("low-1", TextColor::Terminal(TerminalColor::White))
        .with_policy(PopupPriority::Low, true)
        .with_lifetime(Duration::from_secs(1), false),
    ) {
      PopupEnqueueResult::Queued(id) => id,
      other => panic!("expected Queued, got {other:?}"),
    };
    assert!(matches!(
      service.enqueue(
        PopupSpec::plain("high-warn", TextColor::Terminal(TerminalColor::Yellow))
          .with_policy(PopupPriority::High, true)
          .with_lifetime(Duration::from_secs(1), false),
      ),
      PopupEnqueueResult::Queued(_)
    ));
    // Queue is now at capacity 2: another Low merges into the queued Low entry.
    assert_eq!(
      service.enqueue(
        PopupSpec::plain("low-2", TextColor::Terminal(TerminalColor::White))
          .with_policy(PopupPriority::Low, true)
          .with_lifetime(Duration::from_secs(1), false),
      ),
      PopupEnqueueResult::Merged(low_id)
    );
    assert_eq!(service.queued_count(), 2);

    // Expire active -> High comes first.
    service.update(Duration::from_secs(1));
    assert_eq!(service.view().unwrap().text, "high-warn");

    // Expire High -> coalesced Low ("low-2", merged_count=1) comes next.
    service.update(Duration::from_secs(1));
    let frame = service.layout(Size {
      width: 40,
      height: 10,
    });
    assert_eq!(rendered_line_text(&frame.items[0].lines[0]), "low-2");
    assert_eq!(frame.items[0].merged_count, 1);
  }

  #[test]
  fn source_suspend_clear_and_resume_preserves_home_continue_notice_once() {
    let mut service = PopupService::new();
    let continue_spec = PopupSpec::plain(
      "Continue save available",
      TextColor::Rgb {
        r: 255,
        g: 130,
        b: 85,
      },
    )
    .with_source("home")
    .with_dedup_key("home.continue")
    .with_lifetime(Duration::from_secs(5), false);
    service.enqueue(continue_spec);
    assert_eq!(service.view().unwrap().text, "Continue save available");

    // Enter copy mode: suspend home, show copy mode toast and top-left guide.
    service.suspend_source("home");
    assert!(service.is_source_suspended("home"));
    assert!(service.view().is_none());

    service.enqueue(
      PopupSpec::plain("Copy mode", TextColor::Terminal(TerminalColor::Green))
        .with_source("copy_mode")
        .with_lifetime(Duration::from_secs(3), false),
    );
    service.enqueue(
      PopupSpec::plain("Drag to select", TextColor::Terminal(TerminalColor::White))
        .with_anchor(PopupAnchor::TopLeft)
        .with_source("copy_mode")
        .with_lifetime(Duration::ZERO, true),
    );
    assert_eq!(service.active_count(), 2);

    // Advance time while home is suspended: home notice must NOT expire.
    service.update(Duration::from_secs(10));
    assert_eq!(service.active_count(), 1, "only persistent guide remains");

    // Exit copy mode and return home.
    assert_eq!(service.clear_source("copy_mode"), 1);
    service.resume_source("home");
    assert_eq!(service.view().unwrap().text, "Continue save available");

    // Runs its full 5s lifetime once, then disappears.
    service.update(Duration::from_secs(4));
    assert!(service.view().is_some());
    service.update(Duration::from_secs(1));
    assert!(service.view().is_none());
  }

  #[test]
  fn overlapping_anchors_yield_or_defer_without_ever_overlapping_cells() {
    let mut service = PopupService::new();
    let top_center_id = service
      .enqueue(
        PopupSpec::plain(
          "Top warning banner message",
          TextColor::Terminal(TerminalColor::Yellow),
        )
        .with_anchor(PopupAnchor::TopCenter)
        .with_policy(PopupPriority::High, true)
        .with_lifetime(Duration::from_secs(2), false),
      )
      .id()
      .unwrap();
    let guide_id = service
      .enqueue(
        PopupSpec::plain(
          "Top-left guide instructions",
          TextColor::Terminal(TerminalColor::White),
        )
        .with_anchor(PopupAnchor::TopLeft)
        .with_box(
          false,
          PopupPadding {
            horizontal: 1,
            vertical: 1,
          },
          PopupMargin {
            horizontal: 0,
            vertical: 0,
          },
        )
        .with_policy(PopupPriority::Normal, true)
        .with_lifetime(Duration::from_secs(2), false),
      )
      .id()
      .unwrap();

    // On a 36x12 terminal, TopCenter and TopLeft collide horizontally, so TopLeft yields downward.
    let shifted = service.layout(Size {
      width: 36,
      height: 12,
    });
    assert_eq!(shifted.items.len(), 2);
    assert!(shifted.deferred_ids.is_empty());
    assert!(!rects_overlap(
      shifted.items[0].frame_rect,
      shifted.items[1].frame_rect
    ));
    let center_rect = shifted
      .items
      .iter()
      .find(|item| item.id == top_center_id)
      .unwrap()
      .frame_rect;
    let guide_rect = shifted
      .items
      .iter()
      .find(|item| item.id == guide_id)
      .unwrap()
      .frame_rect;
    assert!(guide_rect.y >= center_rect.y + center_rect.height);

    // On a very short 36x5 terminal, both cannot fit vertically: guide defers and does NOT tick!
    let tight = Size {
      width: 36,
      height: 5,
    };
    let deferred = service.layout(tight);
    assert_eq!(deferred.items.len(), 1);
    assert_eq!(deferred.items[0].id, top_center_id);
    assert_eq!(deferred.deferred_ids, vec![guide_id]);

    // Advance 2s in tight viewport: top_center expires while deferred guide retains full 2s lifetime!
    service.update_with_viewport(Duration::from_secs(2), tight);
    let after = service.layout(tight);
    assert_eq!(after.items.len(), 1);
    assert_eq!(after.items[0].id, guide_id);
    service.update_with_viewport(Duration::from_secs(1), tight);
    assert_eq!(service.layout(tight).items.len(), 1);
    service.update_with_viewport(Duration::from_secs(1), tight);
    assert!(service.layout(tight).items.is_empty());
  }

  #[test]
  fn persistent_progress_updates_in_place_and_text_params_match_cell_layout_on_resize() {
    let mut service = PopupService::new();
    let progress_id = match service.enqueue(
      PopupSpec::plain("导出中 10%", TextColor::Terminal(TerminalColor::Cyan))
        .with_dedup_key("video.export")
        .with_policy(PopupPriority::High, true)
        .with_lifetime(Duration::ZERO, true),
    ) {
      PopupEnqueueResult::Shown(id) => id,
      other => panic!("expected Shown, got {other:?}"),
    };

    // Persistent progress never expires and rejects replacement by lower priority (queues instead).
    service.update(Duration::from_secs(300));
    assert!(matches!(
      service.enqueue(
        PopupSpec::plain("Low info", TextColor::Terminal(TerminalColor::White))
          .with_policy(PopupPriority::Low, true)
          .with_lifetime(Duration::from_secs(1), false),
      ),
      PopupEnqueueResult::Queued(_)
    ));
    assert_eq!(service.view().unwrap().text, "导出中 10%");

    // In-place progress update keeps the same id and updates text.
    assert_eq!(
      service.enqueue(
        PopupSpec::plain(
          "导出中 80%\n正在封装音频",
          TextColor::Terminal(TerminalColor::Cyan),
        )
        .with_dedup_key("video.export")
        .with_line_align(TextAlign::Center)
        .with_policy(PopupPriority::High, true)
        .with_lifetime(Duration::ZERO, true),
      ),
      PopupEnqueueResult::Updated(progress_id)
    );

    // Cell-by-cell check across two viewport sizes confirms layout.lines and text_params stay in sync.
    for viewport in [
      Size {
        width: 40,
        height: 12,
      },
      Size {
        width: 14,
        height: 12,
      },
    ] {
      let frame = service.layout(viewport);
      assert_eq!(frame.items.len(), 1);
      let item = &frame.items[0];
      let from_params = tg_service_text_layout::layout_text_lines(&item.text_params);
      assert_eq!(from_params.len(), item.lines.len());
      for (row_idx, (placed, expected)) in item.lines.iter().zip(from_params.iter()).enumerate() {
        assert_eq!(placed.y, item.content_rect.y + row_idx as u16);
        assert_eq!(placed.line.width, expected.width);
        let placed_text = rendered_line_text(placed);
        let expected_text: String = expected
          .items
          .iter()
          .map(|grapheme| grapheme.text.as_str())
          .collect();
        assert_eq!(placed_text, expected_text);
        assert!(placed.x >= item.content_rect.x);
        assert!(
          usize::from(placed.x) + placed.line.width
            <= usize::from(item.content_rect.x + item.content_rect.width)
        );
      }
    }

    // Explicit dismiss by dedup key closes persistent progress and promotes queued low info.
    assert!(service.dismiss_by_key("video.export"));
    assert_eq!(service.view().unwrap().text, "Low info");
  }

  #[test]
  fn semantic_constructors_provide_the_expected_defaults_and_border_colors() {
    let cases = [
      (
        PopupSpec::new("default"),
        PopupTone::Default,
        TerminalColor::White,
      ),
      (
        PopupSpec::info("info"),
        PopupTone::Info,
        TerminalColor::Green,
      ),
      (
        PopupSpec::warning("warning"),
        PopupTone::Warning,
        TerminalColor::Yellow,
      ),
      (
        PopupSpec::error("error"),
        PopupTone::Error,
        TerminalColor::Red,
      ),
    ];
    for (spec, tone, terminal) in cases {
      let color = TextColor::Terminal(terminal);
      assert_eq!(tone.border_color(), color);
      assert_eq!(spec.border_color, Some(color));
      assert_eq!(spec.color, PopupTone::Default.border_color());
      assert!(matches!(spec.line_align, TextAlign::Center));
      assert_eq!(spec.duration, Duration::from_secs(3));
      assert!(spec.dismiss_on.is_empty());
      assert_eq!(spec.dismiss_delay, Duration::ZERO);
      assert!(!spec.preempt_current && spec.allow_preempted && !spec.click_passthrough);
      assert!(spec.bordered && !spec.persistent);
    }
    let custom = TextColor::Rgb { r: 1, g: 2, b: 3 };
    assert_eq!(
      PopupSpec::info("custom")
        .with_border_color(custom)
        .border_color,
      Some(custom)
    );
  }

  #[test]
  fn default_layout_centers_explicit_and_wrapped_lines_inside_an_auto_sized_border() {
    let mut service = PopupService::new();
    service.enqueue(PopupSpec::new("Longer\nx\nsoft wrap here").with_limits(Some(6), None));
    let frame = service.layout(Size {
      width: 24,
      height: 15,
    });
    let popup = &frame.items[0];
    assert!(popup.bordered && !popup.click_passthrough);
    assert_eq!(popup.content_rect.width, 6);
    assert_eq!(popup.frame_rect.width, popup.content_rect.width + 4);
    assert_eq!(popup.frame_rect.height, popup.lines.len() as u16 + 2);
    assert!(popup.lines.len() > 3);
    assert_eq!(rendered_line_text(&popup.lines[0]), "Longer");
    assert_eq!(rendered_line_text(&popup.lines[1]), "x");
    assert_eq!(popup.lines[1].x, popup.content_rect.x + 2);

    service.clear();
    service.enqueue(PopupSpec::new("tiny viewport").with_box(
      true,
      PopupPadding::default(),
      PopupMargin {
        horizontal: u16::MAX,
        vertical: u16::MAX,
      },
    ));
    let tiny = service.layout(Size {
      width: 1,
      height: 1,
    });
    assert_eq!(
      tiny.items[0].frame_rect,
      Rect {
        x: 0,
        y: 0,
        width: 1,
        height: 1
      }
    );
    assert!(!tiny.items[0].bordered);
  }

  #[test]
  fn explicit_preemption_requires_both_switches_regardless_of_priority() {
    for allow in [false, true] {
      for request in [false, true] {
        let mut service = PopupService::new();
        service.enqueue(
          PopupSpec::new("active")
            .with_policy(PopupPriority::High, true)
            .with_allow_preempted(allow),
        );
        let incoming = PopupSpec::warning("incoming").with_preempt_current(request);
        let result = service.enqueue(incoming);
        if allow && request {
          assert!(matches!(result, PopupEnqueueResult::Replaced(_)));
          assert_eq!(service.view().unwrap().text, "incoming");
          assert_eq!(service.queued_count(), 0);
        } else {
          assert!(matches!(result, PopupEnqueueResult::Queued(_)));
          assert_eq!(service.view().unwrap().text, "active");
          service.update(Duration::from_secs(3));
          assert_eq!(service.view().unwrap().text, "incoming");
        }
      }
    }
    let mut service = PopupService::new();
    let color = PopupTone::Default.border_color();
    service.enqueue(PopupSpec::plain("legacy-compatible", color));
    assert!(matches!(
      service.enqueue(PopupSpec::plain("legacy equal priority", color)),
      PopupEnqueueResult::Replaced(_)
    ));
    assert!(matches!(
      service
        .enqueue(PopupSpec::plain("legacy explicit opt-out", color).with_preempt_current(false)),
      PopupEnqueueResult::Queued(_)
    ));
    assert!(matches!(
      service.enqueue(
        PopupSpec::error("high priority alone").with_policy(PopupPriority::Critical, true)
      ),
      PopupEnqueueResult::Queued(_)
    ));
    let mut protected = PopupSpec::new("protected");
    protected.replaceable = false;
    service.clear();
    service.enqueue(protected);
    assert!(matches!(
      service.enqueue(
        PopupSpec::error("high priority and explicit")
          .with_policy(PopupPriority::Critical, true)
          .with_preempt_current(true)
      ),
      PopupEnqueueResult::Queued(_)
    ));
  }

  #[test]
  fn targeted_click_dismisses_only_the_matching_active_popup_and_promotes_its_queue() {
    let mut service = PopupService::new();
    let click = PopupDismissEvent::ClickSelf;
    let delay = Duration::from_millis(100);
    let make_clickable = |text| PopupSpec::new(text).with_dismiss_event(click);
    let first = service
      .enqueue(make_clickable("first").with_dismiss_delay(delay))
      .id()
      .unwrap();
    let next = service.enqueue(make_clickable("queued")).id().unwrap();
    let other = service
      .enqueue(
        make_clickable("other")
          .with_anchor(PopupAnchor::BottomLeft)
          .with_click_passthrough(true),
      )
      .id()
      .unwrap();
    assert!(!service.dismiss_id_on(first, click));
    assert!(!service.dismiss_id_on(next, click));
    assert!(!service.dismiss(click));

    service.update(delay);
    assert!(!service.dismiss_id_on(first, PopupDismissEvent::ClickOutside));
    assert!(service.dismiss_id_on(first, click));
    assert!(!service.dismiss_id_on(first, click));
    let frame = service.layout(Size {
      width: 40,
      height: 12,
    });
    assert_eq!(frame.items.len(), 2);
    assert!(
      frame
        .items
        .iter()
        .any(|popup| popup.id == next && !popup.click_passthrough)
    );
    assert!(
      frame
        .items
        .iter()
        .any(|popup| popup.id == other && popup.click_passthrough)
    );
    assert!(service.dismiss_id_on(next, click));
    assert!(service.dismiss_id(other));
  }

  #[test]
  fn explicit_input_events_only_dismiss_subscribed_popups() {
    for event in [
      PopupDismissEvent::ClickOutside,
      PopupDismissEvent::MouseMove,
      PopupDismissEvent::KeyPress,
    ] {
      let mut service = PopupService::new();
      let spec = PopupSpec::new("persistent")
        .with_lifetime(Duration::ZERO, true)
        .with_dismiss_on(vec![event])
        .with_dismiss_event(event)
        .with_dismiss_delay(Duration::from_millis(20));
      assert_eq!(spec.dismiss_on, vec![event]);
      service.enqueue(spec);
      service.enqueue(PopupSpec::new("unsubscribed").with_anchor(PopupAnchor::BottomRight));
      assert!(!service.dismiss(event));
      service.update(Duration::from_millis(20));
      assert!(!service.dismiss(PopupDismissEvent::UiInput));
      assert!(service.dismiss(event));
      assert_eq!(service.view().unwrap().text, "unsubscribed");
    }
  }

  #[test]
  fn deadlines_track_only_active_finite_timers_and_preserve_suspended_remaining_time() {
    let mut service = PopupService::new();
    assert_eq!(service.next_deadline_in(), None);
    service.enqueue(PopupSpec::new("default"));
    assert_eq!(service.next_deadline_in(), Some(Duration::from_secs(3)));
    service.update(Duration::from_millis(2999));
    assert_eq!(service.next_deadline_in(), Some(Duration::from_millis(1)));
    service.update(Duration::from_millis(1));
    assert_eq!(service.next_deadline_in(), None);

    let delay = Duration::from_millis(700);
    let fast = service
      .enqueue(
        PopupSpec::info("fast")
          .with_duration(delay)
          .with_anchor(PopupAnchor::TopLeft)
          .with_source("paused"),
      )
      .id()
      .unwrap();
    service.enqueue(PopupSpec::new("persistent").with_lifetime(Duration::ZERO, true));
    service.enqueue(PopupSpec::new("queued").with_duration(Duration::ZERO));
    let slow = service
      .enqueue(
        PopupSpec::new("slow")
          .with_duration(Duration::from_secs(2))
          .with_anchor(PopupAnchor::BottomRight),
      )
      .id()
      .unwrap();
    service.update(Duration::from_millis(100));
    assert_eq!(service.next_deadline_in(), Some(Duration::from_millis(600)));
    service.suspend_source("paused");
    assert_eq!(
      service.next_deadline_in(),
      Some(Duration::from_millis(1900))
    );
    assert!(!service.dismiss_id_on(fast, PopupDismissEvent::ClickSelf));
    service.update(Duration::from_secs(1));
    service.resume_source("paused");
    assert_eq!(service.next_deadline_in(), Some(Duration::from_millis(600)));
    assert!(service.dismiss_id(slow));
    service.update(Duration::from_millis(600));
    assert_eq!(service.next_deadline_in(), None);
  }
}
