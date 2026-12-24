//! Dynamic dock trees and floating terminal regions.

use super::{LayoutService, Rect, Size, ViewportId};
use std::collections::{HashMap, HashSet};

/// The direction in which a split allocates its child slots.
///
/// # Examples
///
/// ```rust
/// use tg_service_layout::SplitAxis;
/// assert_ne!(SplitAxis::Horizontal, SplitAxis::Vertical);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitAxis {
  /// Allocate columns from left to right.
  Horizontal,
  /// Allocate rows from top to bottom.
  Vertical,
}

/// A constraint on the space a child takes along its parent's split axis.
///
/// # Examples
///
/// ```rust
/// use tg_service_layout::RegionSize;
/// assert_eq!(RegionSize::Fixed(2), RegionSize::Fixed(2));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionSize {
  /// Reserve a fixed number of cells.
  Fixed(u16),
  /// Reserve a fraction of the parent span, rounded down. A zero denominator reserves zero.
  Ratio {
    /// The numerator.
    num: u16,
    /// The denominator.
    den: u16,
  },
  /// Reserve a minimum and share remaining space up to the maximum.
  MinMax {
    /// The minimum, clamped to the maximum when one is supplied.
    min: u16,
    /// The optional upper limit.
    max: Option<u16>,
    /// The relative share of remaining space. Zero takes only the minimum.
    weight: u16,
  },
  /// Share remaining space by weight. Zero has the same weight as one.
  Fill(u16),
}

/// A terminal region or a split containing child regions.
///
/// # Examples
///
/// ```rust
/// use tg_service_layout::{DockNode, LayoutService, RegionSize};
/// let mut layout = LayoutService::new();
/// let id = layout.allocate_viewport();
/// layout.set_dock_tree(Some(DockNode::Slot { id, size: RegionSize::Fill(1), visible: true }));
/// assert!(layout.is_region_visible(id));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DockNode {
  /// A viewport that takes no space when hidden.
  Slot {
    /// The viewport identifier.
    id: ViewportId,
    /// The constraint along the containing split's axis.
    size: RegionSize,
    /// Whether to include the slot in layout.
    visible: bool,
  },
  /// A container allocating space to its children along one axis.
  Split {
    /// The axis used to allocate children.
    axis: SplitAxis,
    /// The constraint along the containing split's axis.
    size: RegionSize,
    /// Whether to include the split and its descendants in layout.
    visible: bool,
    /// The children in spatial order.
    children: Vec<DockNode>,
  },
}

/// The coordinate space of a floating region.
///
/// # Examples
///
/// ```rust
/// use tg_service_layout::{FloatingBase, ViewportId};
/// assert_ne!(FloatingBase::Physical, FloatingBase::Region(ViewportId(1)));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatingBase {
  /// Use the entire physical terminal.
  Physical,
  /// Use the resolved viewport. Missing, hidden, or empty parents produce an empty region.
  Region(ViewportId),
}

/// The placement of a floating rectangle within its base.
///
/// # Examples
///
/// ```rust
/// use tg_service_layout::FloatingPlacement;
/// let margin = FloatingPlacement::Inset { top: 1, right: 1, bottom: 1, left: 1 };
/// assert_ne!(margin, FloatingPlacement::Full);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FloatingPlacement {
  /// Cover the whole base.
  Full,
  /// Shrink the base by the given margins.
  Inset {
    /// Rows to remove from the top.
    top: u16,
    /// Columns to remove from the right.
    right: u16,
    /// Rows to remove from the bottom.
    bottom: u16,
    /// Columns to remove from the left.
    left: u16,
  },
  /// Resolve the requested size and offsets using the layout anchors, then clip to the base.
  Anchored {
    /// The horizontal anchor keyword.
    x_anchor: String,
    /// The vertical anchor keyword.
    y_anchor: String,
    /// The requested width.
    width: u16,
    /// The requested height.
    height: u16,
    /// The horizontal offset passed to the anchor resolver.
    offset_x: u16,
    /// The vertical offset passed to the anchor resolver.
    offset_y: u16,
  },
}

/// A floating viewport positioned independently of the dock tree.
///
/// # Fields
///
/// * `base` - The coordinate space.
/// * `placement` - The rectangle within that space.
/// * `visible` - Whether the region participates in layout.
///
/// # Examples
///
/// ```rust
/// use tg_service_layout::{FloatingBase, FloatingPlacement, FloatingRegionSpec, LayoutService};
/// let mut layout = LayoutService::new();
/// let id = layout.allocate_viewport();
/// layout.upsert_floating_region(id, FloatingRegionSpec {
///   base: FloatingBase::Physical, placement: FloatingPlacement::Full, visible: true,
/// });
/// assert_eq!(layout.group_viewport_size(id), layout.physical_size());
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FloatingRegionSpec {
  /// The viewport used as the coordinate space.
  pub base: FloatingBase,
  /// The requested rectangle within the base.
  pub placement: FloatingPlacement,
  /// Whether to resolve a visible rectangle.
  pub visible: bool,
}

/// A change to one resolved dynamic viewport.
///
/// # Fields
///
/// * `id` - The affected viewport.
/// * `previous` - The previous rectangle, or None on registration.
/// * `current` - The newly resolved rectangle.
/// * `visible` - Whether the viewport now has nonempty geometry.
///
/// # Examples
///
/// ```rust
/// use tg_service_layout::{FloatingBase, FloatingPlacement, FloatingRegionSpec, LayoutService};
/// let mut layout = LayoutService::new();
/// let id = layout.allocate_viewport();
/// let changes = layout.upsert_floating_region(id, FloatingRegionSpec {
///   base: FloatingBase::Physical, placement: FloatingPlacement::Full, visible: true,
/// });
/// assert_eq!(changes[0].previous, None);
/// assert_eq!(changes[0].id, id);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegionChange {
  /// The affected viewport.
  pub id: ViewportId,
  /// The previous rectangle, if registered.
  pub previous: Option<Rect>,
  /// The new rectangle. Hidden and removed regions use an empty rectangle.
  pub current: Rect,
  /// Whether the viewport is currently visible.
  pub visible: bool,
}

#[derive(Default)]
pub(super) struct Regions {
  next_id: u64,
  dock: Option<DockNode>,
  floating: HashMap<ViewportId, FloatingRegionSpec>,
  pub(super) resolved_ids: HashSet<ViewportId>,
  pending: Vec<RegionChange>,
}

impl DockNode {
  fn constraints(&mut self) -> (&mut RegionSize, &mut bool) {
    match self {
      Self::Slot { size, visible, .. } | Self::Split { size, visible, .. } => (size, visible),
    }
  }

  fn slot_mut(&mut self, target: ViewportId) -> Option<&mut Self> {
    match self {
      Self::Slot { id, .. } if *id == target => Some(self),
      Self::Split { children, .. } => children.iter_mut().find_map(|node| node.slot_mut(target)),
      _ => None,
    }
  }

  fn slot_ids(&self, visit: &mut impl FnMut(ViewportId) -> bool) -> bool {
    match self {
      Self::Slot { id, .. } => visit(*id),
      Self::Split { children, .. } => children.iter().all(|node| node.slot_ids(visit)),
    }
  }

  fn remove_slot(&mut self, target: ViewportId) -> Removal {
    match self {
      Self::Slot { id, .. } if *id == target => Removal::Drop,
      Self::Slot { .. } => Removal::Absent,
      Self::Split {
        size,
        visible,
        children,
        ..
      } => {
        let Some((index, result)) = children.iter_mut().enumerate().find_map(|(index, node)| {
          let result = node.remove_slot(target);
          (result != Removal::Absent).then_some((index, result))
        }) else {
          return Removal::Absent;
        };
        if result == Removal::Drop {
          children.remove(index);
        }
        if children.is_empty() {
          return Removal::Drop;
        }
        if children.len() == 1 {
          let mut child = children.remove(0);
          let (child_size, child_visible) = child.constraints();
          *child_size = *size;
          *child_visible &= *visible;
          *self = child;
        }
        Removal::Retained
      }
    }
  }
}

#[derive(PartialEq, Eq)]
enum Removal {
  Absent,
  Drop,
  Retained,
}

fn nonempty(rect: Rect) -> bool {
  rect.width != 0 && rect.height != 0
}

fn allocate_spans(span: u16, children: &[DockNode]) -> Vec<u16> {
  // Allocate guarantees in spatial order before any weighted distribution.
  let mut remaining = span;
  let mut weights = Vec::with_capacity(children.len());
  let mut spans = Vec::with_capacity(children.len());
  for (index, node) in children.iter().enumerate() {
    let (size, visible) = match node {
      DockNode::Slot { size, visible, .. } | DockNode::Split { size, visible, .. } => {
        (*size, *visible)
      }
    };
    let (minimum, maximum, weight) = if !visible {
      (0, 0, 0)
    } else {
      match size {
        RegionSize::Fixed(cells) => (cells, cells, 0),
        RegionSize::Ratio { num, den } => {
          let cells = (u32::from(span) * u32::from(num))
            .checked_div(u32::from(den))
            .unwrap_or(0)
            .min(u32::from(span)) as u16;
          (cells, cells, 0)
        }
        RegionSize::MinMax { min, max, weight } => {
          let max = max.unwrap_or(span).min(span);
          (min.min(max), max, weight)
        }
        RegionSize::Fill(weight) => (0, span, weight.max(1)),
      }
    };
    let guaranteed = remaining.min(minimum);
    remaining -= guaranteed;
    spans.push(guaranteed);
    if weight != 0 && maximum > guaranteed {
      weights.push((index, maximum - guaranteed, u64::from(weight)));
    }
  }

  while remaining != 0 && !weights.is_empty() {
    let total: u64 = weights.iter().map(|entry| entry.2).sum();
    let pool = remaining;
    // Redistribute space reserved by capped children before rounding the shares.
    weights.retain(|&(index, headroom, weight)| {
      if u128::from(headroom) * u128::from(total) > u128::from(pool) * u128::from(weight) {
        return true;
      }
      spans[index] += headroom;
      remaining -= headroom;
      false
    });
    if remaining != pool {
      continue;
    }
    for &(index, _, weight) in &weights {
      let share = (u64::from(pool) * weight / total) as u16;
      spans[index] += share;
      remaining -= share;
    }
    // A fractional remainder gets one cell per eligible child, in spatial order.
    for &(index, _, _) in weights.iter().take(usize::from(remaining)) {
      spans[index] += 1;
    }
    break;
  }
  spans
}

fn solve_dock(node: &DockNode, bounds: Rect, out: &mut HashMap<ViewportId, Rect>) {
  match node {
    DockNode::Slot { id, visible, .. } => {
      out.insert(
        *id,
        if *visible && nonempty(bounds) {
          bounds
        } else {
          Rect::default()
        },
      );
    }
    DockNode::Split {
      axis,
      visible,
      children,
      ..
    } => {
      let mut cursor = if *visible { bounds } else { Rect::default() };
      let span = match axis {
        SplitAxis::Horizontal => cursor.width,
        SplitAxis::Vertical => cursor.height,
      };
      for (child, span) in children.iter().zip(allocate_spans(span, children)) {
        let mut rect = cursor;
        match axis {
          SplitAxis::Horizontal => {
            rect.width = span;
            cursor.x = cursor.x.saturating_add(span);
          }
          SplitAxis::Vertical => {
            rect.height = span;
            cursor.y = cursor.y.saturating_add(span);
          }
        }
        solve_dock(child, rect, out);
      }
    }
  }
}

fn place_floating(bounds: Rect, placement: &FloatingPlacement) -> Rect {
  let rect = match placement {
    FloatingPlacement::Full => bounds,
    FloatingPlacement::Inset {
      top,
      right,
      bottom,
      left,
    } => {
      let x = (*left).min(bounds.width);
      let y = (*top).min(bounds.height);
      Rect {
        x: bounds.x.saturating_add(x),
        y: bounds.y.saturating_add(y),
        width: bounds.width.saturating_sub(x).saturating_sub(*right),
        height: bounds.height.saturating_sub(y).saturating_sub(*bottom),
      }
    }
    FloatingPlacement::Anchored {
      x_anchor,
      y_anchor,
      width,
      height,
      offset_x,
      offset_y,
    } => {
      let size = Size {
        width: bounds.width,
        height: bounds.height,
      };
      let position = LayoutService::resolve_rect_in(
        size, x_anchor, y_anchor, *width, *height, *offset_x, *offset_y,
      );
      let x = position.x.min(bounds.width);
      let y = position.y.min(bounds.height);
      Rect {
        x: bounds.x.saturating_add(x),
        y: bounds.y.saturating_add(y),
        width: (*width).min(bounds.width - x),
        height: (*height).min(bounds.height - y),
      }
    }
  };
  if nonempty(rect) {
    rect
  } else {
    Rect::default()
  }
}

fn solve_floating(
  floating: &HashMap<ViewportId, FloatingRegionSpec>,
  physical: Rect,
  manual: &HashMap<ViewportId, Rect>,
  old_region_ids: &HashSet<ViewportId>,
  out: &mut HashMap<ViewportId, Rect>,
) {
  let mut path = Vec::new();
  let mut visited = HashSet::new();
  for &id in floating.keys() {
    let mut current = id;
    let mut bounds = loop {
      if let Some(&rect) = out.get(&current) {
        break rect;
      }
      let Some(spec) = floating.get(&current) else {
        break if old_region_ids.contains(&current) {
          Rect::default()
        } else {
          manual.get(&current).copied().unwrap_or_default()
        };
      };
      if !spec.visible || !visited.insert(current) {
        break Rect::default();
      }
      path.push((current, &spec.placement));
      match spec.base {
        FloatingBase::Physical => break physical,
        FloatingBase::Region(parent) => current = parent,
      }
    };
    for (id, placement) in path.drain(..).rev() {
      bounds = place_floating(bounds, placement);
      out.insert(id, bounds);
    }
    // A hidden base may be encountered before its own iteration.
    out.entry(id).or_default();
    visited.clear();
  }
}

impl LayoutService {
  /// Allocate a viewport ID distinct from previously allocated IDs and current registrations.
  ///
  /// # Panics
  ///
  /// Panic if every subsequent numeric ID has been used.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_layout::LayoutService;
  /// let mut layout = LayoutService::new();
  /// assert!(layout.allocate_viewport().0 < layout.allocate_viewport().0);
  /// ```
  pub fn allocate_viewport(&mut self) -> ViewportId {
    loop {
      self.regions.next_id = self
        .regions
        .next_id
        .checked_add(1)
        .expect("viewport IDs exhausted");
      let id = ViewportId(self.regions.next_id);
      if !self.group_viewports.contains_key(&id) {
        return id;
      }
    }
  }

  /// Replace the dock tree and resolve its viewports in the physical terminal.
  ///
  /// The root receives the whole terminal. Its own size constraint applies only when it
  /// has a parent. Reject duplicate slots or IDs owned by a floating or manual viewport
  /// by returning an empty diff and retaining the current tree.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_layout::{DockNode, LayoutService, RegionSize};
  /// let mut layout = LayoutService::new();
  /// let id = layout.allocate_viewport();
  /// let tree = DockNode::Slot { id, size: RegionSize::Fill(1), visible: true };
  /// assert_eq!(layout.set_dock_tree(Some(tree.clone())).len(), 1);
  /// assert_eq!(layout.dock_tree(), Some(&tree));
  /// assert!(layout.set_region_visible(id, false).iter().all(|change| !change.visible));
  /// assert!(!layout.is_region_visible(id));
  /// assert_eq!(layout.remove_dock_region(id).len(), 1);
  /// assert!(layout.dock_tree().is_none());
  /// ```
  pub fn set_dock_tree(&mut self, root: Option<DockNode>) -> Vec<RegionChange> {
    let mut ids = HashSet::new();
    if root.as_ref().is_some_and(|node| {
      !node.slot_ids(&mut |id| {
        !self.group_requests.contains_key(&id)
          && !self.regions.floating.contains_key(&id)
          && ids.insert(id)
      })
    }) {
      return Vec::new();
    }
    self.regions.dock = root;
    self.recompute_regions()
  }

  /// Borrow the configured dock tree.
  pub fn dock_tree(&self) -> Option<&DockNode> {
    self.regions.dock.as_ref()
  }

  /// Toggle a dock slot or floating region and return the changes to resolved geometry.
  pub fn set_region_visible(&mut self, id: ViewportId, visible: bool) -> Vec<RegionChange> {
    if let Some(spec) = self.regions.floating.get_mut(&id) {
      spec.visible = visible;
    } else if let Some(node) = self
      .regions
      .dock
      .as_mut()
      .and_then(|node| node.slot_mut(id))
    {
      *node.constraints().1 = visible;
    } else {
      return Vec::new();
    }
    self.recompute_regions()
  }

  /// Update a dock slot's size constraint and return the resulting changes.
  pub fn set_region_size(&mut self, id: ViewportId, size: RegionSize) -> Vec<RegionChange> {
    let Some(node) = self
      .regions
      .dock
      .as_mut()
      .and_then(|node| node.slot_mut(id))
    else {
      return Vec::new();
    };
    *node.constraints().0 = size;
    self.recompute_regions()
  }

  /// Split an existing slot, preserving its allocation in the containing split.
  ///
  /// The original slot fills the space left by the new sibling inside the new split.
  ///
  /// # Arguments
  ///
  /// * `target` - The existing dock slot.
  /// * `axis` - The direction of the new split.
  /// * `new_id` - An unused viewport ID.
  /// * `new_size` - The size constraint of the new slot.
  /// * `insert_before` - Whether to place the new slot first.
  ///
  /// # Errors
  ///
  /// Return an error if the target is not a dock slot or the new ID belongs to any viewport.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_layout::{DockNode, LayoutService, RegionSize, SplitAxis};
  /// let mut layout = LayoutService::new();
  /// let (body, side) = (layout.allocate_viewport(), layout.allocate_viewport());
  /// layout.set_dock_tree(Some(DockNode::Slot { id: body, size: RegionSize::Fill(1), visible: true }));
  /// layout.split_region(body, SplitAxis::Horizontal, side, RegionSize::Fixed(10), true).unwrap();
  /// assert_eq!(layout.group_viewport_rect(body).x, 10);
  /// layout.set_region_size(side, RegionSize::Fixed(15));
  /// assert_eq!(layout.group_viewport_rect(body).x, 15);
  /// ```
  pub fn split_region(
    &mut self,
    target: ViewportId,
    axis: SplitAxis,
    new_id: ViewportId,
    new_size: RegionSize,
    insert_before: bool,
  ) -> Result<Vec<RegionChange>, &'static str> {
    if self.group_viewports.contains_key(&new_id) {
      return Err("viewport ID is already registered");
    }
    let Some(node) = self
      .regions
      .dock
      .as_mut()
      .and_then(|node| node.slot_mut(target))
    else {
      return Err("target dock slot does not exist");
    };
    let (size, visible) = node.constraints();
    let old = DockNode::Slot {
      id: target,
      size: RegionSize::Fill(1),
      visible: *visible,
    };
    let new = DockNode::Slot {
      id: new_id,
      size: new_size,
      visible: true,
    };
    let children = if insert_before {
      vec![new, old]
    } else {
      vec![old, new]
    };
    *node = DockNode::Split {
      axis,
      size: *size,
      visible: true,
      children,
    };
    Ok(self.recompute_regions())
  }

  /// Remove a dock slot and fold empty or single-child splits along its former path.
  pub fn remove_dock_region(&mut self, id: ViewportId) -> Vec<RegionChange> {
    let Some(root) = &mut self.regions.dock else {
      return Vec::new();
    };
    match root.remove_slot(id) {
      Removal::Absent => return Vec::new(),
      Removal::Drop => self.regions.dock = None,
      Removal::Retained => {}
    }
    self.recompute_regions()
  }

  /// Register or update a floating viewport and return its changes.
  ///
  /// Return an empty diff and retain existing viewports when a dock or manual viewport
  /// already owns the ID. Missing or cyclic ancestry resolves to empty geometry.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_layout::{FloatingBase, FloatingPlacement, FloatingRegionSpec, LayoutService};
  /// let mut layout = LayoutService::new();
  /// let id = layout.allocate_viewport();
  /// let changes = layout.upsert_floating_region(id, FloatingRegionSpec {
  ///   base: FloatingBase::Physical, placement: FloatingPlacement::Full, visible: true,
  /// });
  /// assert_eq!(layout.take_region_changes(), changes);
  /// layout.resize_physical(20, 10);
  /// assert_eq!(layout.take_region_changes()[0].current.width, 20);
  /// assert!(layout.recompute_regions().is_empty());
  /// assert!(!layout.remove_floating_region(id).unwrap().visible);
  /// ```
  pub fn upsert_floating_region(
    &mut self,
    id: ViewportId,
    spec: FloatingRegionSpec,
  ) -> Vec<RegionChange> {
    if !self.regions.floating.contains_key(&id) && self.group_viewports.contains_key(&id) {
      return Vec::new();
    }
    self.regions.floating.insert(id, spec);
    self.recompute_regions()
  }

  /// Remove a floating viewport and return its removal if it was registered.
  ///
  /// Dependent changes are included in [`Self::take_region_changes`].
  pub fn remove_floating_region(&mut self, id: ViewportId) -> Option<RegionChange> {
    self.regions.floating.remove(&id)?;
    self
      .recompute_regions()
      .into_iter()
      .find(|change| change.id == id)
  }

  /// Report whether a registered dynamic region currently resolves to nonempty geometry.
  pub fn is_region_visible(&self, id: ViewportId) -> bool {
    self.regions.resolved_ids.contains(&id) && nonempty(self.group_viewport_rect(id))
  }

  /// Solve and publish all dynamic regions, returning changes in viewport ID order.
  ///
  /// Hidden and removed viewports are reported with empty geometry. Removed IDs are
  /// cleared from the viewport map and resume the standard lookup fallback.
  pub fn recompute_regions(&mut self) -> Vec<RegionChange> {
    let physical = Rect {
      x: 0,
      y: 0,
      width: self.physical.width,
      height: self.physical.height,
    };
    let mut resolved = HashMap::new();
    if let Some(root) = &self.regions.dock {
      solve_dock(root, physical, &mut resolved);
    }
    solve_floating(
      &self.regions.floating,
      physical,
      &self.group_viewports,
      &self.regions.resolved_ids,
      &mut resolved,
    );

    let mut changes = Vec::new();
    for &id in &self.regions.resolved_ids {
      if !resolved.contains_key(&id) {
        changes.push(RegionChange {
          id,
          previous: self.group_viewports.remove(&id),
          current: Rect::default(),
          visible: false,
        });
      }
    }
    self.regions.resolved_ids.clear();
    for (id, current) in resolved {
      let previous = self.group_viewports.insert(id, current);
      self.regions.resolved_ids.insert(id);
      if previous != Some(current) {
        changes.push(RegionChange {
          id,
          previous,
          current,
          visible: nonempty(current),
        });
      }
    }
    changes.sort_unstable_by_key(|change| change.id.0);
    self.regions.pending.extend_from_slice(&changes);
    changes
  }

  /// Take the accumulated changes from resizes and edits, including changes returned directly.
  ///
  /// Each recomputation appends its diff in viewport ID order. Successive recomputations
  /// retain their original order.
  pub fn take_region_changes(&mut self) -> Vec<RegionChange> {
    std::mem::take(&mut self.regions.pending)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn slot(id: ViewportId, size: RegionSize) -> DockNode {
    DockNode::Slot {
      id,
      size,
      visible: true,
    }
  }

  fn split(axis: SplitAxis, children: Vec<DockNode>) -> DockNode {
    DockNode::Split {
      axis,
      size: RegionSize::Fill(1),
      visible: true,
      children,
    }
  }

  fn floating(base: FloatingBase, placement: FloatingPlacement) -> FloatingRegionSpec {
    FloatingRegionSpec {
      base,
      placement,
      visible: true,
    }
  }

  #[test]
  fn allocation_reserves_guarantees_redistributes_caps_and_assigns_remainders_in_order() {
    let sizes = [
      RegionSize::Fixed(3),
      RegionSize::Ratio { num: 1, den: 4 },
      RegionSize::Ratio {
        num: u16::MAX,
        den: 0,
      },
      RegionSize::MinMax {
        min: 2,
        max: Some(4),
        weight: 10,
      },
      RegionSize::Fill(0),
      RegionSize::Fill(2),
    ];
    let children: Vec<_> = sizes
      .into_iter()
      .enumerate()
      .map(|(i, size)| slot(ViewportId(i as u64), size))
      .collect();
    assert_eq!(allocate_spans(21, &children), [3, 5, 0, 4, 3, 6]);
    assert_eq!(allocate_spans(3, &children), [3, 0, 0, 0, 0, 0]);
    let even = [
      slot(ViewportId(1), RegionSize::Fill(1)),
      slot(ViewportId(2), RegionSize::Fill(1)),
    ];
    assert_eq!(allocate_spans(u16::MAX, &even), [32768, 32767]);
    let over = [
      slot(ViewportId(1), RegionSize::Fixed(4)),
      slot(
        ViewportId(2),
        RegionSize::Ratio {
          num: u16::MAX,
          den: 1,
        },
      ),
      slot(ViewportId(3), RegionSize::Fill(1)),
    ];
    assert_eq!(allocate_spans(u16::MAX, &over), [4, u16::MAX - 4, 0]);
    let capped = [slot(
      ViewportId(1),
      RegionSize::MinMax {
        min: 3,
        max: Some(2),
        weight: 5,
      },
    )];
    assert_eq!(allocate_spans(50, &capped), [2]);
  }

  #[test]
  fn runtime_split_keeps_parent_allocation_and_removal_folds_it() {
    let mut layout = LayoutService::with_physical_size(Size {
      width: 17,
      height: 10,
    });
    let (bar, body, left, right) = (
      layout.allocate_viewport(),
      layout.allocate_viewport(),
      layout.allocate_viewport(),
      layout.allocate_viewport(),
    );
    layout.set_dock_tree(Some(split(
      SplitAxis::Vertical,
      vec![
        slot(bar, RegionSize::Fixed(2)),
        slot(body, RegionSize::Fill(1)),
      ],
    )));
    assert_eq!(
      layout
        .split_region(
          body,
          SplitAxis::Horizontal,
          left,
          RegionSize::Fixed(5),
          true
        )
        .unwrap()
        .len(),
      2
    );
    layout
      .split_region(
        body,
        SplitAxis::Vertical,
        right,
        RegionSize::Ratio { num: 1, den: 2 },
        false,
      )
      .unwrap();
    assert_eq!(
      layout.group_viewport_rect(right),
      Rect {
        x: 5,
        y: 6,
        width: 12,
        height: 4
      }
    );
    layout.set_region_visible(bar, false);
    assert_eq!(layout.group_viewport_rect(bar), Rect::default());
    assert_eq!(
      layout.group_viewport_rect(left),
      Rect {
        x: 0,
        y: 0,
        width: 5,
        height: 10
      }
    );
    assert_eq!(layout.group_viewport_rect(right).y, 5);
    assert!(
      layout
        .split_region(
          body,
          SplitAxis::Horizontal,
          left,
          RegionSize::Fill(1),
          false
        )
        .is_err()
    );
    assert!(
      layout
        .split_region(
          ViewportId(100),
          SplitAxis::Vertical,
          ViewportId(101),
          RegionSize::Fill(1),
          false
        )
        .is_err()
    );
    let diff = layout.remove_dock_region(left);
    assert!(
      diff
        .iter()
        .any(|change| change.id == left && !change.visible && change.current == Rect::default())
    );
    assert_eq!(layout.group_viewport_rect(body).width, 17);
    assert!(!layout.is_region_visible(left));
    layout.remove_dock_region(right);
    layout.remove_dock_region(bar);
    assert!(matches!(layout.dock_tree(),Some(DockNode::Slot{id,..}) if *id==body));
    assert_eq!(layout.group_viewport_rect(body).height, 10);
  }

  #[test]
  fn floating_chains_follow_parent_clipping_visibility_removal_and_cycles() {
    let mut layout = LayoutService::with_physical_size(Size {
      width: 20,
      height: 10,
    });
    let (body, popup, child) = (
      layout.allocate_viewport(),
      layout.allocate_viewport(),
      layout.allocate_viewport(),
    );
    layout.set_dock_tree(Some(slot(body, RegionSize::Fill(1))));
    layout.upsert_floating_region(
      child,
      floating(FloatingBase::Region(popup), FloatingPlacement::Full),
    );
    assert!(!layout.is_region_visible(child));
    layout.upsert_floating_region(
      popup,
      floating(
        FloatingBase::Region(body),
        FloatingPlacement::Inset {
          top: 2,
          right: 3,
          bottom: 2,
          left: 3,
        },
      ),
    );
    assert_eq!(
      layout.group_viewport_rect(child),
      Rect {
        x: 3,
        y: 2,
        width: 14,
        height: 6
      }
    );
    let _ = layout.take_region_changes();
    layout.resize_physical(9, 8);
    assert_eq!(
      layout.group_viewport_rect(child),
      Rect {
        x: 3,
        y: 2,
        width: 3,
        height: 4
      }
    );
    assert_eq!(
      layout
        .take_region_changes()
        .iter()
        .map(|change| change.id)
        .collect::<Vec<_>>(),
      [body, popup, child]
    );
    assert!(layout.take_region_changes().is_empty());
    assert!(layout.recompute_regions().is_empty());
    layout.set_region_visible(body, false);
    assert_eq!(layout.group_viewport_rect(child), Rect::default());
    layout.set_region_visible(body, true);
    assert!(layout.is_region_visible(child));
    layout.upsert_floating_region(
      popup,
      floating(FloatingBase::Region(child), FloatingPlacement::Full),
    );
    assert!(!layout.is_region_visible(child));
    assert!(!layout.is_region_visible(popup));

    layout.upsert_floating_region(
      popup,
      floating(FloatingBase::Physical, FloatingPlacement::Full),
    );
    assert!(layout.is_region_visible(child));
    let _ = layout.take_region_changes();
    assert_eq!(layout.remove_floating_region(popup).unwrap().id, popup);
    let changes = layout.take_region_changes();
    assert_eq!(
      changes.iter().map(|change| change.id).collect::<Vec<_>>(),
      [popup, child]
    );
    assert!(
      changes
        .iter()
        .all(|change| change.current == Rect::default() && !change.visible)
    );
    assert!(layout.remove_floating_region(popup).is_none());
  }

  #[test]
  fn id_collisions_leave_existing_registrations_and_anchor_extremes_clip() {
    let mut layout = LayoutService::new();
    let manual = ViewportId(1);
    layout.set_group_viewport(
      manual,
      Rect {
        x: 2,
        y: 1,
        width: 10,
        height: 10,
      },
    );
    let dock = layout.allocate_viewport();
    assert_eq!(dock, ViewportId(2));
    layout.set_dock_tree(Some(slot(dock, RegionSize::Fill(1))));
    assert!(
      layout
        .set_dock_tree(Some(slot(manual, RegionSize::Fill(1))))
        .is_empty()
    );
    assert!(
      layout
        .set_dock_tree(Some(split(
          SplitAxis::Horizontal,
          vec![
            slot(dock, RegionSize::Fill(1)),
            slot(dock, RegionSize::Fill(1))
          ]
        )))
        .is_empty()
    );
    assert!(layout.is_region_visible(dock));
    assert!(!layout.remove_group_viewport(dock));
    assert_eq!(layout.set_group_viewport(dock, Rect::default()).width, 95);
    let popup = layout.allocate_viewport();
    let anchor = |offset_x, offset_y| FloatingPlacement::Anchored {
      x_anchor: LayoutService::ALIGN_CENTER.into(),
      y_anchor: LayoutService::ALIGN_MIDDLE.into(),
      width: 4,
      height: 4,
      offset_x,
      offset_y,
    };
    assert!(
      layout
        .upsert_floating_region(dock, floating(FloatingBase::Physical, anchor(0, 0)))
        .is_empty()
    );
    layout.upsert_floating_region(popup, floating(FloatingBase::Region(manual), anchor(6, 5)));
    assert_eq!(
      layout.group_viewport_rect(popup),
      Rect {
        x: 11,
        y: 9,
        width: 1,
        height: 2
      }
    );
    layout.upsert_floating_region(
      popup,
      floating(FloatingBase::Region(manual), anchor(u16::MAX, u16::MAX)),
    );
    assert_eq!(layout.group_viewport_rect(popup), Rect::default());
    layout.upsert_floating_region(
      popup,
      floating(FloatingBase::Region(manual), FloatingPlacement::Full),
    );
    assert!(layout.is_region_visible(popup));
    assert!(layout.remove_group_viewport(manual));
    assert!(!layout.is_region_visible(popup));
    assert_eq!(layout.group_viewport_rect(manual).width, 95);
  }
}
