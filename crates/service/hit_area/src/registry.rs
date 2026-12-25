//! Layer-backed hit area registry and pointer interaction state machine.

use std::collections::HashMap;

use tg_core_geometry::{Rect, Size};
use tg_core_input::{
  EventEnvelope, EventSeq, ModifiersState, MouseButton, MouseEventKind, PointerEvent,
};
use tg_service_layer::{LayerBand, LayerGroupId, LayerId, LayerService, LayerSlice};

use crate::types::{HitAreaEvent, HitAreaId, HitAreaOptions, PointerDispatchOutcome};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct LayerZKey {
  band: LayerBand,
  band_priority: u16,
  group_order: u32,
  layer_order: i32,
  sequence: u64,
}

#[derive(Clone, Copy, Debug)]
struct RegisteredArea {
  id: HitAreaId,
  clipped: Rect,
  origin: (i64, i64),
  size: Size,
  z_key: LayerZKey,
  registration_order: u64,
}

impl RegisteredArea {
  fn to_local(self, physical: (u16, u16)) -> (u16, u16) {
    let max_x = i64::from(self.size.width.saturating_sub(1));
    let max_y = i64::from(self.size.height.saturating_sub(1));
    let lx = (i64::from(physical.0) - self.origin.0).clamp(0, max_x) as u16;
    let ly = (i64::from(physical.1) - self.origin.1).clamp(0, max_y) as u16;
    (lx, ly)
  }
}

#[derive(Clone, Copy, Debug)]
struct BlockerEntry {
  group: LayerGroupId,
  clipped: Rect,
  z_key: LayerZKey,
  interleaved: bool,
  registration_order: u64,
}

#[derive(Clone, Copy, Debug)]
struct HoveredState {
  id: HitAreaId,
  last_local: (u16, u16),
}

#[derive(Clone, Copy, Debug)]
struct PressedCapture {
  button: MouseButton,
  id: HitAreaId,
  last_local: (u16, u16),
}

#[derive(Clone, Copy)]
enum HitCandidate {
  Area(RegisteredArea),
  Blocker(Rect),
}

struct HitTestResult {
  hits: Vec<HitAreaId>,
  absorbed: bool,
}

/// Private per-unit registry resolving pointer hits against authoritative [`LayerService`] slices.
///
/// Each frame, call [`Self::begin_frame`], register visible areas with [`Self::register_rect`]
/// or [`Self::register_at`] (and optionally sync or register blockers), route incoming
/// `EventEnvelope<PointerEvent>` instances through [`Self::handle_pointer`], and finalize the
/// frame with [`Self::end_frame`]. When focus is lost or the hosting unit is occluded or parked,
/// call [`Self::cancel_interactions`] to cleanly close active hover and press states without
/// emitting a false [`HitAreaEvent::Click`].
///
/// # Examples
///
/// ```rust
/// use tg_core_geometry::Rect;
/// use tg_core_input::{
///   EventEnvelope, EventSeq, ModifiersState, MouseButton, MouseEventKind, PointerEvent,
/// };
/// use tg_service_hit_area::{HitAreaEvent, HitAreaOptions, HitAreaRegistry};
/// use tg_service_layer::{LayerBand, LayerGroupId, LayerService, LayerSpec};
///
/// let mut layers = LayerService::new();
/// layers.resize_physical(40, 12);
/// let layer = layers.create_layer(LayerSpec::new(
///   LayerGroupId::DEFAULT_SESSION,
///   LayerBand::Session,
///   Rect { x: 0, y: 0, width: 40, height: 12 },
/// ));
///
/// let mut registry = HitAreaRegistry::new();
/// let button = registry.create(HitAreaOptions::default());
/// registry.begin_frame();
/// assert!(registry.register_rect(button, layer, Rect { x: 4, y: 2, width: 8, height: 1 }, &layers));
///
/// let press = EventEnvelope::new(
///   EventSeq(1),
///   1,
///   PointerEvent {
///     kind: MouseEventKind::Press,
///     button: Some(MouseButton::Left),
///     scroll: None,
///     position: Some((6, 2)),
///     modifiers: ModifiersState::default(),
///   },
/// );
/// let events = registry.handle_pointer(&press);
/// assert!(events.iter().any(|ev| matches!(
///   ev.payload,
///   HitAreaEvent::Press { id, button: MouseButton::Left, local: (2, 0), .. } if id == button
/// )));
/// ```
#[derive(Clone, Debug, Default)]
pub struct HitAreaRegistry {
  next_id: u64,
  next_registration_order: u64,
  areas: HashMap<HitAreaId, HitAreaOptions>,
  frame_entries: HashMap<HitAreaId, RegisteredArea>,
  explicit_blockers: Vec<BlockerEntry>,
  layer_blockers: HashMap<LayerId, BlockerEntry>,
  blocker_group: Option<LayerGroupId>,
  hovered: Vec<HoveredState>,
  pressed: Vec<PressedCapture>,
  pointer_position: Option<(u16, u16)>,
}

impl HitAreaRegistry {
  /// Create an empty registry that automatically synchronizes blockers from all layer groups.
  pub fn new() -> Self {
    Self::default()
  }

  /// Set the layer group used for automatic blocker synchronization during registration.
  ///
  /// Pass `None` to synchronize all groups on the next successful registration. Setting a
  /// group immediately discards cached layer blockers from other groups. Explicitly registered
  /// rectangles and direct synchronization calls keep their own scope.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_hit_area::{HitAreaRegistry, LayerGroupId};
  ///
  /// let mut registry = HitAreaRegistry::new();
  /// registry.set_blocker_group(Some(LayerGroupId::SYSTEM_POPUP));
  /// registry.begin_frame();
  /// assert_eq!(registry.blocker_group(), Some(LayerGroupId::SYSTEM_POPUP));
  /// ```
  pub fn set_blocker_group(&mut self, group: Option<LayerGroupId>) {
    self.blocker_group = group;
    if let Some(group) = group {
      self
        .layer_blockers
        .retain(|_, blocker| blocker.group == group);
    }
  }

  /// Return the automatic blocker scope, or `None` for all layer groups.
  pub fn blocker_group(&self) -> Option<LayerGroupId> {
    self.blocker_group
  }

  /// Allocate a new hit area with the specified interaction options.
  pub fn create(&mut self, options: HitAreaOptions) -> HitAreaId {
    self.next_id = self.next_id.saturating_add(1);
    let id = HitAreaId(self.next_id);
    self.areas.insert(id, options);
    id
  }

  /// Remove a hit area and purge any cached geometry, hover, or press state for it.
  pub fn remove(&mut self, id: HitAreaId) -> bool {
    let removed = self.areas.remove(&id).is_some();
    if removed {
      self.frame_entries.remove(&id);
      self.hovered.retain(|state| state.id != id);
      self.pressed.retain(|capture| capture.id != id);
    }
    removed
  }

  /// Report whether `id` exists in this registry.
  pub fn exists(&self, id: HitAreaId) -> bool {
    self.areas.contains_key(&id)
  }

  /// Update options for an existing hit area, returning `false` when `id` does not exist.
  pub fn set_options(&mut self, id: HitAreaId, options: HitAreaOptions) -> bool {
    let Some(slot) = self.areas.get_mut(&id) else {
      return false;
    };
    *slot = options;
    true
  }

  /// Return the current options for `id`, if it exists.
  pub fn options(&self, id: HitAreaId) -> Option<HitAreaOptions> {
    self.areas.get(&id).copied()
  }

  /// Return the number of allocated hit areas in this registry.
  pub fn len(&self) -> usize {
    self.areas.len()
  }

  /// Return whether no hit areas are currently allocated.
  pub fn is_empty(&self) -> bool {
    self.areas.is_empty()
  }

  /// Remove all hit areas, frame geometry, blockers, and active interaction states.
  ///
  /// Preserve the configured [`Self::blocker_group`].
  pub fn clear(&mut self) {
    self.areas.clear();
    self.frame_entries.clear();
    self.explicit_blockers.clear();
    self.layer_blockers.clear();
    self.hovered.clear();
    self.pressed.clear();
    self.pointer_position = None;
    self.next_registration_order = 0;
  }

  /// Begin a new frame by clearing the previous frame's geometry and blocker snapshots.
  ///
  /// Preserve created [`HitAreaId`] identities, options, the blocker group, and active
  /// hover or press states so re-registered areas continue interacting seamlessly.
  pub fn begin_frame(&mut self) {
    self.frame_entries.clear();
    self.explicit_blockers.clear();
    self.layer_blockers.clear();
    self.next_registration_order = 0;
  }

  /// Register a hit area using unsigned layer-local coordinates clipped against `layer`.
  ///
  /// Return `false` if `id` does not exist, `layer` is missing or invisible, or clipping
  /// produces an empty rectangle.
  ///
  /// # Arguments
  ///
  /// * `id` - The hit area to register for this frame.
  /// * `layer` - The visual layer slice owning the area.
  /// * `local_rect` - The hit rectangle in logical coordinates of `layer`.
  /// * `layers` - The authoritative layer service providing clipping and Z order.
  pub fn register_rect(
    &mut self,
    id: HitAreaId,
    layer: LayerId,
    local_rect: Rect,
    layers: &LayerService,
  ) -> bool {
    self.register_at(
      id,
      layer,
      (i32::from(local_rect.x), i32::from(local_rect.y)),
      Size {
        width: local_rect.width,
        height: local_rect.height,
      },
      layers,
    )
  }

  /// Register a hit area using signed layer-local origin coordinates clipped against `layer`.
  ///
  /// Preserves the unclipped physical origin so local pointer coordinates stay accurate even
  /// when the top or left edge has scrolled past the clipping boundary.
  ///
  /// # Arguments
  ///
  /// * `id` - The hit area to register for this frame.
  /// * `layer` - The visual layer slice owning the area.
  /// * `origin` - The signed `(x, y)` origin in logical coordinates of `layer`.
  /// * `size` - The unclipped width and height in terminal cells.
  /// * `layers` - The authoritative layer service providing clipping and Z order.
  pub fn register_at(
    &mut self,
    id: HitAreaId,
    layer: LayerId,
    origin: (i32, i32),
    size: Size,
    layers: &LayerService,
  ) -> bool {
    if !self.areas.contains_key(&id) || size.width == 0 || size.height == 0 {
      return false;
    }
    let Some((z_key, clipped, phys_origin)) = resolve_layer_region(layer, origin, size, layers)
    else {
      return false;
    };

    self.sync_registration_blockers(layers);
    let registration_order = self.allocate_registration_order();
    self.frame_entries.insert(
      id,
      RegisteredArea {
        id,
        clipped,
        origin: phys_origin,
        size,
        z_key,
        registration_order,
      },
    );
    true
  }

  /// Register an explicit opaque blocking rectangle on `layer` for the current frame.
  ///
  /// Explicit blockers interleave with hit areas on the same layer by registration order
  /// and stop hit testing for any lower-ranked areas behind `local_rect`.
  ///
  /// # Arguments
  ///
  /// * `layer` - The visual layer slice owning the blocker.
  /// * `local_rect` - The blocking rectangle in logical coordinates of `layer`.
  /// * `layers` - The authoritative layer service providing clipping and Z order.
  pub fn register_blocker(
    &mut self,
    layer: LayerId,
    local_rect: Rect,
    layers: &LayerService,
  ) -> bool {
    if local_rect.width == 0 || local_rect.height == 0 {
      return false;
    }
    let Some(slice) = layers.layer(layer) else {
      return false;
    };
    let Some((z_key, clipped, _)) = resolve_layer_region(
      layer,
      (i32::from(local_rect.x), i32::from(local_rect.y)),
      Size {
        width: local_rect.width,
        height: local_rect.height,
      },
      layers,
    ) else {
      return false;
    };

    self.sync_registration_blockers(layers);
    let registration_order = self.allocate_registration_order();
    self.explicit_blockers.push(BlockerEntry {
      group: slice.spec.group,
      clipped,
      z_key,
      interleaved: true,
      registration_order,
    });
    true
  }

  /// Synchronize automatic pointer blockers for all visible blocking layers in `group`.
  ///
  /// Layers participate as whole-surface blockers when `spec.visible && spec.blocks_pointer()`.
  /// Call this after creating or updating layers in `group` later in the same frame than
  /// [`Self::register_rect`] or [`Self::register_at`].
  pub fn sync_layer_blockers(&mut self, layers: &LayerService, group: LayerGroupId) {
    self
      .layer_blockers
      .retain(|_, blocker| blocker.group != group);
    for slice in layers.ordered_group_layers(group) {
      if let Some(blocker) = layer_blocker_for_slice(slice, layers) {
        self.layer_blockers.insert(slice.id, blocker);
      }
    }
  }

  /// Synchronize automatic pointer blockers for all visible blocking layers across `layers`.
  ///
  /// Layers participate as whole-surface blockers when `spec.visible && spec.blocks_pointer()`.
  pub fn sync_all_layer_blockers(&mut self, layers: &LayerService) {
    self.layer_blockers.clear();
    for slice in layers.ordered_layers() {
      if let Some(blocker) = layer_blocker_for_slice(slice, layers) {
        self.layer_blockers.insert(slice.id, blocker);
      }
    }
  }

  fn sync_registration_blockers(&mut self, layers: &LayerService) {
    match self.blocker_group {
      Some(group) => self.sync_layer_blockers(layers, group),
      None => self.sync_all_layer_blockers(layers),
    }
  }

  /// Finalize the current frame, emitting [`HitAreaEvent::HoverLeave`] for vanished hovered areas.
  ///
  /// Any active press capture whose target did not register in this frame is cleared without
  /// emitting a false [`HitAreaEvent::Click`].
  pub fn end_frame(&mut self, seq: EventSeq, frame: u64) -> Vec<EventEnvelope<HitAreaEvent>> {
    let mut events = Vec::new();
    let mut still_hovered = Vec::with_capacity(self.hovered.len());
    for state in self.hovered.drain(..) {
      if self.frame_entries.contains_key(&state.id) {
        still_hovered.push(state);
      } else {
        events.push(EventEnvelope::new(
          seq,
          frame,
          HitAreaEvent::HoverLeave {
            id: state.id,
            local: state.last_local,
            modifiers: ModifiersState::default(),
          },
        ));
      }
    }
    self.hovered = still_hovered;
    self
      .pressed
      .retain(|capture| self.frame_entries.contains_key(&capture.id));
    events
  }

  /// Route one enveloped pointer event and report both emitted events and whether it was consumed.
  ///
  /// Preserves the input envelope's `sequence` and `frame` on every emitted event.
  /// `consumed` is `true` when:
  /// - for `Move`, `Press`, and `Scroll`: the position hits a non-passthrough area or any blocking
  ///   layer/explicit blocker;
  /// - for `Hold`, `Drag`, and `Release`: the affected button is currently captured by a
  ///   non-passthrough area in this registry, or the event position is absorbed.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_geometry::Rect;
  /// use tg_core_input::{
  ///   EventEnvelope, EventSeq, ModifiersState, MouseButton, MouseEventKind, PointerEvent,
  /// };
  /// use tg_service_hit_area::{HitAreaOptions, HitAreaRegistry};
  /// use tg_service_layer::{LayerBand, LayerGroupId, LayerService, LayerSpec};
  ///
  /// let mut layers = LayerService::new();
  /// layers.resize_physical(20, 10);
  /// let base = layers.create_layer(LayerSpec::new(
  ///   LayerGroupId::DEFAULT_SESSION,
  ///   LayerBand::Session,
  ///   Rect { x: 0, y: 0, width: 20, height: 10 },
  /// ));
  ///
  /// let mut registry = HitAreaRegistry::new();
  /// let observer = registry.create(HitAreaOptions::new().with_passthrough(true));
  /// registry.begin_frame();
  /// registry.register_rect(observer, base, Rect { x: 0, y: 0, width: 5, height: 2 }, &layers);
  ///
  /// let outcome = registry.dispatch_pointer(&EventEnvelope::new(
  ///   EventSeq(1),
  ///   1,
  ///   PointerEvent {
  ///     kind: MouseEventKind::Press,
  ///     button: Some(MouseButton::Left),
  ///     scroll: None,
  ///     position: Some((1, 1)),
  ///     modifiers: ModifiersState::default(),
  ///   },
  /// ));
  /// assert!(!outcome.consumed);
  /// assert!(!outcome.events.is_empty());
  /// ```
  pub fn dispatch_pointer(
    &mut self,
    envelope: &EventEnvelope<PointerEvent>,
  ) -> PointerDispatchOutcome {
    let seq = envelope.sequence;
    let frame = envelope.frame;
    let pointer = envelope.payload;
    let modifiers = pointer.modifiers;
    let mut out = Vec::new();
    let consumed;

    if let Some(pos) = pointer.position {
      self.pointer_position = Some(pos);
    }

    match pointer.kind {
      MouseEventKind::Move => {
        if let Some(pos) = pointer.position {
          let result = self.hit_test_detailed(pos);
          consumed = result.absorbed;
          self.update_hover(&result.hits, pos, modifiers, seq, frame, true, &mut out);
        } else {
          consumed = false;
        }
      }
      MouseEventKind::Press => {
        if let Some(pos) = pointer.position {
          let result = self.hit_test_detailed(pos);
          consumed = result.absorbed;
          self.update_hover(&result.hits, pos, modifiers, seq, frame, false, &mut out);
          if let Some(button) = pointer.button {
            for &id in &result.hits {
              let local = self.local_for_area(id, pos);
              self.upsert_press_capture(button, id, local);
              out.push(EventEnvelope::new(
                seq,
                frame,
                HitAreaEvent::Press {
                  id,
                  button,
                  local,
                  modifiers,
                },
              ));
            }
          }
        } else {
          consumed = false;
        }
      }
      MouseEventKind::Drag => {
        let pos = pointer.position;
        let captured = pointer
          .button
          .is_some_and(|button| self.has_absorbing_capture(button));
        if let Some(button) = pointer.button {
          let drag_events = self.collect_drag_events(button, pos, modifiers, seq, frame);
          out.extend(drag_events);
        }
        if let Some(pos) = pos {
          let result = self.hit_test_detailed(pos);
          consumed = captured || result.absorbed;
          self.update_hover(&result.hits, pos, modifiers, seq, frame, false, &mut out);
        } else {
          consumed = captured;
        }
      }
      MouseEventKind::Hold => {
        let captured = pointer
          .button
          .is_some_and(|button| self.has_absorbing_capture(button));
        let point_absorbed = pointer
          .position
          .is_some_and(|pos| self.hit_test_detailed(pos).absorbed);
        consumed = captured || point_absorbed;
        if let Some(button) = pointer.button {
          let pos = pointer.position.or(self.pointer_position);
          for capture in &mut self.pressed {
            if capture.button != button {
              continue;
            }
            if let Some(p) = pos
              && let Some(entry) = self.frame_entries.get(&capture.id)
            {
              capture.last_local = entry.to_local(p);
            }
            out.push(EventEnvelope::new(
              seq,
              frame,
              HitAreaEvent::Hold {
                id: capture.id,
                button,
                local: capture.last_local,
                modifiers,
              },
            ));
          }
        }
      }
      MouseEventKind::Release => {
        let pos = pointer.position;
        let captured = pointer
          .button
          .is_some_and(|button| self.has_absorbing_capture(button));
        let result = pos.map(|p| self.hit_test_detailed(p));
        let point_absorbed = result.as_ref().is_some_and(|r| r.absorbed);
        consumed = captured || point_absorbed;
        let hits = result.map(|r| r.hits).unwrap_or_default();
        if let Some(button) = pointer.button {
          let mut remaining = Vec::with_capacity(self.pressed.len());
          let captures = std::mem::take(&mut self.pressed);
          for capture in captures {
            if capture.button != button {
              remaining.push(capture);
              continue;
            }
            let inside = pos.is_some() && hits.contains(&capture.id);
            let local = pos
              .and_then(|p| {
                self
                  .frame_entries
                  .get(&capture.id)
                  .map(|entry| entry.to_local(p))
              })
              .unwrap_or(capture.last_local);
            out.push(EventEnvelope::new(
              seq,
              frame,
              HitAreaEvent::Release {
                id: capture.id,
                button,
                local,
                inside,
                modifiers,
              },
            ));
            if inside {
              out.push(EventEnvelope::new(
                seq,
                frame,
                HitAreaEvent::Click {
                  id: capture.id,
                  button,
                  local,
                  modifiers,
                },
              ));
            }
          }
          self.pressed = remaining;
        }
        if let Some(pos) = pos {
          self.update_hover(&hits, pos, modifiers, seq, frame, false, &mut out);
        }
      }
      MouseEventKind::Scroll => {
        if let (Some(pos), Some(direction)) = (pointer.position, pointer.scroll) {
          let result = self.hit_test_detailed(pos);
          consumed = result.absorbed;
          for id in result.hits {
            let local = self.local_for_area(id, pos);
            out.push(EventEnvelope::new(
              seq,
              frame,
              HitAreaEvent::Scroll {
                id,
                direction,
                local,
                modifiers,
              },
            ));
          }
        } else {
          consumed = false;
        }
      }
    }

    PointerDispatchOutcome {
      events: out,
      consumed,
    }
  }

  /// Route one enveloped pointer event and return all resulting hit area events in order.
  ///
  /// Preserves the input envelope's `sequence` and `frame` on every emitted event.
  pub fn handle_pointer(
    &mut self,
    envelope: &EventEnvelope<PointerEvent>,
  ) -> Vec<EventEnvelope<HitAreaEvent>> {
    self.dispatch_pointer(envelope).events
  }

  /// Report whether physical cell `point` lands on a non-passthrough hit area or blocking surface.
  pub fn point_is_absorbed(&self, point: (u16, u16)) -> bool {
    self.hit_test_detailed(point).absorbed
  }

  /// Cancel all active hover and press interactions immediately without emitting [`HitAreaEvent::Click`].
  ///
  /// Emits [`HitAreaEvent::HoverLeave`] for every currently hovered area and
  /// [`HitAreaEvent::Release`] with `inside: false` for every active press capture, then
  /// clears hover, press, and pointer position state.
  pub fn cancel_interactions(
    &mut self,
    seq: EventSeq,
    frame: u64,
  ) -> Vec<EventEnvelope<HitAreaEvent>> {
    let mut events = Vec::with_capacity(self.hovered.len() + self.pressed.len());
    for state in self.hovered.drain(..) {
      events.push(EventEnvelope::new(
        seq,
        frame,
        HitAreaEvent::HoverLeave {
          id: state.id,
          local: state.last_local,
          modifiers: ModifiersState::default(),
        },
      ));
    }
    for capture in self.pressed.drain(..) {
      events.push(EventEnvelope::new(
        seq,
        frame,
        HitAreaEvent::Release {
          id: capture.id,
          button: capture.button,
          local: capture.last_local,
          inside: false,
          modifiers: ModifiersState::default(),
        },
      ));
    }
    self.pointer_position = None;
    events
  }

  /// Report whether `id` is currently hovered.
  pub fn is_hovered(&self, id: HitAreaId) -> bool {
    self.hovered.iter().any(|state| state.id == id)
  }

  /// Report whether `id` currently holds a press capture for `button`.
  pub fn is_pressed(&self, id: HitAreaId, button: MouseButton) -> bool {
    self
      .pressed
      .iter()
      .any(|capture| capture.id == id && capture.button == button)
  }

  /// Return all currently hovered hit area identifiers in front-to-back order.
  pub fn hovered_ids(&self) -> Vec<HitAreaId> {
    self.hovered.iter().map(|state| state.id).collect()
  }

  /// Return the last observed physical pointer cell position, if any.
  pub fn pointer_position(&self) -> Option<(u16, u16)> {
    self.pointer_position
  }

  /// Return the pointer's local coordinates inside `id` if the pointer lies within its clipped rect.
  pub fn local_pointer_position(&self, id: HitAreaId) -> Option<(u16, u16)> {
    let pos = self.pointer_position?;
    let entry = self.frame_entries.get(&id)?;
    entry
      .clipped
      .contains(pos.0, pos.1)
      .then(|| entry.to_local(pos))
  }

  /// Return the clipped physical rectangle registered for `id` in the current frame, if any.
  pub fn registered_rect(&self, id: HitAreaId) -> Option<Rect> {
    self.frame_entries.get(&id).map(|entry| entry.clipped)
  }

  fn allocate_registration_order(&mut self) -> u64 {
    self.next_registration_order = self.next_registration_order.saturating_add(1);
    self.next_registration_order
  }

  fn has_absorbing_capture(&self, button: MouseButton) -> bool {
    self.pressed.iter().any(|capture| {
      capture.button == button
        && self
          .areas
          .get(&capture.id)
          .is_some_and(|options| !options.passthrough)
    })
  }

  fn hit_test_detailed(&self, pos: (u16, u16)) -> HitTestResult {
    let mut candidates: Vec<((LayerZKey, bool, u64), HitCandidate)> = Vec::with_capacity(
      self.frame_entries.len() + self.explicit_blockers.len() + self.layer_blockers.len(),
    );

    for &entry in self.frame_entries.values() {
      candidates.push((
        (entry.z_key, true, entry.registration_order),
        HitCandidate::Area(entry),
      ));
    }
    for &blocker in &self.explicit_blockers {
      candidates.push((
        (
          blocker.z_key,
          blocker.interleaved,
          blocker.registration_order,
        ),
        HitCandidate::Blocker(blocker.clipped),
      ));
    }
    for &blocker in self.layer_blockers.values() {
      candidates.push((
        (
          blocker.z_key,
          blocker.interleaved,
          blocker.registration_order,
        ),
        HitCandidate::Blocker(blocker.clipped),
      ));
    }

    // Front-to-back order: higher Z key and later registration win; automatic blocking layer
    // surfaces (interleaved = false) sit immediately beneath hit areas on the same layer.
    candidates.sort_by(|left, right| right.0.cmp(&left.0));

    let mut hits = Vec::new();
    let mut absorbed = false;
    for (_, candidate) in candidates {
      match candidate {
        HitCandidate::Blocker(rect) => {
          if rect.contains(pos.0, pos.1) {
            absorbed = true;
            break;
          }
        }
        HitCandidate::Area(entry) => {
          if !entry.clipped.contains(pos.0, pos.1) {
            continue;
          }
          hits.push(entry.id);
          let passthrough = self
            .areas
            .get(&entry.id)
            .is_some_and(|options| options.passthrough);
          if !passthrough {
            absorbed = true;
            break;
          }
        }
      }
    }
    HitTestResult { hits, absorbed }
  }

  #[allow(clippy::too_many_arguments)]
  fn update_hover(
    &mut self,
    hits: &[HitAreaId],
    pos: (u16, u16),
    modifiers: ModifiersState,
    seq: EventSeq,
    frame: u64,
    emit_hover_move: bool,
    out: &mut Vec<EventEnvelope<HitAreaEvent>>,
  ) {
    let previous = std::mem::take(&mut self.hovered);

    for state in &previous {
      if !hits.contains(&state.id) {
        let local = self
          .frame_entries
          .get(&state.id)
          .map(|entry| entry.to_local(pos))
          .unwrap_or(state.last_local);
        out.push(EventEnvelope::new(
          seq,
          frame,
          HitAreaEvent::HoverLeave {
            id: state.id,
            local,
            modifiers,
          },
        ));
      }
    }

    let mut next_hovered = Vec::with_capacity(hits.len());
    for &id in hits {
      let local = self.local_for_area(id, pos);
      let was_hovered = previous.iter().any(|state| state.id == id);
      if !was_hovered {
        out.push(EventEnvelope::new(
          seq,
          frame,
          HitAreaEvent::HoverEnter {
            id,
            local,
            modifiers,
          },
        ));
      } else if emit_hover_move
        && self
          .areas
          .get(&id)
          .is_some_and(|options| options.hover_move)
      {
        out.push(EventEnvelope::new(
          seq,
          frame,
          HitAreaEvent::HoverMove {
            id,
            local,
            modifiers,
          },
        ));
      }
      next_hovered.push(HoveredState {
        id,
        last_local: local,
      });
    }

    self.hovered = next_hovered;
  }

  fn upsert_press_capture(&mut self, button: MouseButton, id: HitAreaId, local: (u16, u16)) {
    if let Some(existing) = self
      .pressed
      .iter_mut()
      .find(|capture| capture.button == button && capture.id == id)
    {
      existing.last_local = local;
    } else {
      self.pressed.push(PressedCapture {
        button,
        id,
        last_local: local,
      });
    }
  }

  fn collect_drag_events(
    &mut self,
    button: MouseButton,
    pos: Option<(u16, u16)>,
    modifiers: ModifiersState,
    seq: EventSeq,
    frame: u64,
  ) -> Vec<EventEnvelope<HitAreaEvent>> {
    let mut events = Vec::new();
    for capture in &mut self.pressed {
      if capture.button != button {
        continue;
      }
      if let Some(p) = pos
        && let Some(entry) = self.frame_entries.get(&capture.id)
      {
        capture.last_local = entry.to_local(p);
      }
      if self
        .areas
        .get(&capture.id)
        .is_some_and(|options| options.drag)
      {
        events.push(EventEnvelope::new(
          seq,
          frame,
          HitAreaEvent::Drag {
            id: capture.id,
            button,
            local: capture.last_local,
            modifiers,
          },
        ));
      }
    }
    events
  }

  fn local_for_area(&self, id: HitAreaId, pos: (u16, u16)) -> (u16, u16) {
    self
      .frame_entries
      .get(&id)
      .map(|entry| entry.to_local(pos))
      .unwrap_or((0, 0))
  }
}

fn layer_z_key(slice: &LayerSlice, layers: &LayerService) -> LayerZKey {
  LayerZKey {
    band: slice.spec.band,
    band_priority: slice.spec.band_priority,
    group_order: layers.group_order_of(slice.spec.group).unwrap_or(0),
    layer_order: slice.spec.layer_order,
    sequence: slice.sequence,
  }
}

fn layer_blocker_for_slice(slice: &LayerSlice, layers: &LayerService) -> Option<BlockerEntry> {
  if !slice.spec.visible || !slice.spec.blocks_pointer() {
    return None;
  }
  let geometry = layers.layer_geometry(slice.id)?;
  if geometry.physical_clip.width == 0 || geometry.physical_clip.height == 0 {
    return None;
  }
  Some(BlockerEntry {
    group: slice.spec.group,
    clipped: geometry.physical_clip,
    z_key: layer_z_key(slice, layers),
    interleaved: false,
    registration_order: 0,
  })
}

fn resolve_layer_region(
  layer: LayerId,
  origin: (i32, i32),
  size: Size,
  layers: &LayerService,
) -> Option<(LayerZKey, Rect, (i64, i64))> {
  let slice = layers.layer(layer)?;
  if !slice.spec.visible {
    return None;
  }
  let geometry = layers.layer_geometry(layer)?;
  let phys_origin = (
    i64::from(geometry.content_origin.0) + i64::from(origin.0),
    i64::from(geometry.content_origin.1) + i64::from(origin.1),
  );
  let clipped = intersect_signed_rect(phys_origin, size, geometry.physical_clip)?;
  Some((layer_z_key(slice, layers), clipped, phys_origin))
}

fn intersect_signed_rect(origin: (i64, i64), size: Size, clip: Rect) -> Option<Rect> {
  if size.width == 0 || size.height == 0 || clip.width == 0 || clip.height == 0 {
    return None;
  }
  let x0 = origin.0;
  let y0 = origin.1;
  let x1 = x0 + i64::from(size.width);
  let y1 = y0 + i64::from(size.height);

  let cx0 = i64::from(clip.x);
  let cy0 = i64::from(clip.y);
  let cx1 = cx0 + i64::from(clip.width);
  let cy1 = cy0 + i64::from(clip.height);

  let ix0 = x0.max(cx0);
  let iy0 = y0.max(cy0);
  let ix1 = x1.min(cx1);
  let iy1 = y1.min(cy1);

  if ix1 <= ix0 || iy1 <= iy0 {
    return None;
  }

  Some(Rect {
    x: ix0 as u16,
    y: iy0 as u16,
    width: (ix1 - ix0) as u16,
    height: (iy1 - iy0) as u16,
  })
}
