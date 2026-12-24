use std::collections::{HashMap, HashSet};
use std::hash::Hash;

/// How an enabled entry in a [`PriorityStack`] occludes lower-ranked entries within its scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum OcclusionPolicy {
  /// Neither block interactive input nor occlude rendering of lower-ranked entries.
  #[default]
  Transparent,
  /// Block interactive input of lower-ranked entries within scope while keeping them visible.
  InputOnly,
  /// Block both interactive input and rendering of lower-ranked entries within scope.
  Opaque,
}

/// Which regions are affected by an entry's [`OcclusionPolicy`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OcclusionScope<RegionKey> {
  /// Affect lower-ranked entries across all regions.
  Global,
  /// Affect only lower-ranked entries belonging to the matching region.
  Region(RegionKey),
}

// Manual impl avoids adding an unnecessary `RegionKey: Default` bound.
#[allow(clippy::derivable_impls)]
impl<RegionKey> Default for OcclusionScope<RegionKey> {
  fn default() -> Self {
    Self::Global
  }
}

/// Configuration for an entry managed by [`PriorityStack`].
///
/// # Fields
///
/// * `region` - The logical region that owns this entry.
/// * `priority` - Dynamic stacking priority; higher values rank above lower values.
/// * `occlusion` - How this entry blocks input or rendering of lower-ranked entries.
/// * `scope` - Whether occlusion applies globally or only to a single region.
/// * `enabled` - Whether this entry participates in ordering, focus, and occlusion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PriorityEntrySpec<RegionKey> {
  /// The logical region that owns this entry.
  pub region: RegionKey,
  /// Dynamic stacking priority; higher values rank above lower values.
  pub priority: i32,
  /// How this entry blocks input or rendering of lower-ranked entries.
  pub occlusion: OcclusionPolicy,
  /// Whether occlusion applies globally or only to a single region.
  pub scope: OcclusionScope<RegionKey>,
  /// Whether this entry participates in ordering, focus, and occlusion.
  pub enabled: bool,
}

/// Resolved occlusion flags for a single entry in a [`PriorityStack`].
///
/// # Fields
///
/// * `input_blocked` - Whether a higher-ranked enabled entry blocks interactive input.
/// * `render_occluded` - Whether a higher-ranked enabled entry occludes rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct EntryOcclusion {
  /// Whether a higher-ranked enabled entry blocks interactive input.
  pub input_blocked: bool,
  /// Whether a higher-ranked enabled entry occludes rendering.
  pub render_occluded: bool,
}

/// A transition in an entry's resolved [`EntryOcclusion`] caused by a stack mutation.
///
/// # Fields
///
/// * `id` - The identifier of the entry whose occlusion changed.
/// * `previous` - The occlusion state before the mutation.
/// * `current` - The occlusion state after the mutation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OcclusionChange<Id> {
  /// The identifier of the entry whose occlusion changed.
  pub id: Id,
  /// The occlusion state before the mutation.
  pub previous: EntryOcclusion,
  /// The occlusion state after the mutation.
  pub current: EntryOcclusion,
}

/// Snapshot and occlusion delta produced after mutating a [`PriorityStack`].
///
/// # Fields
///
/// * `ordered` - All enabled entry identifiers sorted by `(priority DESC, sequence DESC)`.
/// * `focused` - The highest-ranked enabled entry identifier, if any.
/// * `occlusion_changes` - Deterministic list of entries whose [`EntryOcclusion`] changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackDiff<Id> {
  /// All enabled entry identifiers sorted by `(priority DESC, sequence DESC)`.
  pub ordered: Vec<Id>,
  /// The highest-ranked enabled entry identifier, if any.
  pub focused: Option<Id>,
  /// Deterministic list of entries whose [`EntryOcclusion`] changed.
  pub occlusion_changes: Vec<OcclusionChange<Id>>,
}

impl<Id> Default for StackDiff<Id> {
  fn default() -> Self {
    Self {
      ordered: Vec::new(),
      focused: None,
      occlusion_changes: Vec::new(),
    }
  }
}

#[derive(Debug, Clone)]
struct StoredEntry<RegionKey> {
  spec: PriorityEntrySpec<RegionKey>,
  sequence: u64,
  occlusion: EntryOcclusion,
}

/// Dynamic priority stack that resolves focus order and scoped occlusion diffs.
///
/// Enabled entries are ranked by `(priority DESC, sequence DESC)` where `sequence`
/// increases monotonically on every [`PriorityStack::insert`]. Disabled entries stay
/// stored with default [`EntryOcclusion`] and neither appear in `ordered`/`focused`
/// nor occlude other entries.
///
/// # Examples
///
/// ```rust
/// use tg_core_ui_nav::{
///   EntryOcclusion, OcclusionPolicy, OcclusionScope, PriorityEntrySpec, PriorityStack,
/// };
///
/// let mut stack = PriorityStack::new();
/// stack.insert(
///   "left_page",
///   PriorityEntrySpec {
///     region: "left",
///     priority: 10,
///     occlusion: OcclusionPolicy::Opaque,
///     scope: OcclusionScope::Region("left"),
///     enabled: true,
///   },
/// );
/// let diff = stack.insert(
///   "left_modal",
///   PriorityEntrySpec {
///     region: "left",
///     priority: 20,
///     occlusion: OcclusionPolicy::InputOnly,
///     scope: OcclusionScope::Region("left"),
///     enabled: true,
///   },
/// );
/// assert_eq!(diff.focused, Some("left_modal"));
/// assert_eq!(
///   stack.occlusion(&"left_page"),
///   Some(EntryOcclusion {
///     input_blocked: true,
///     render_occluded: false,
///   })
/// );
/// ```
#[derive(Debug, Clone)]
pub struct PriorityStack<Id, RegionKey> {
  entries: HashMap<Id, StoredEntry<RegionKey>>,
  ordered: Vec<Id>,
  next_sequence: u64,
}

impl<Id, RegionKey> Default for PriorityStack<Id, RegionKey> {
  fn default() -> Self {
    Self::new()
  }
}

impl<Id, RegionKey> PriorityStack<Id, RegionKey> {
  /// Create an empty priority stack.
  pub fn new() -> Self {
    Self {
      entries: HashMap::new(),
      ordered: Vec::new(),
      next_sequence: 0,
    }
  }

  /// Return the total number of stored entries, including disabled ones.
  pub fn len(&self) -> usize {
    self.entries.len()
  }

  /// Return whether no entries are currently stored.
  pub fn is_empty(&self) -> bool {
    self.entries.is_empty()
  }
}

impl<Id, RegionKey> PriorityStack<Id, RegionKey>
where
  Id: Clone + Eq + Hash,
  RegionKey: Eq + Hash,
{
  /// Insert a new entry or update an existing entry's specification and refresh its sequence.
  ///
  /// Re-inserting an existing `id` bumps its tie-breaking sequence so it ranks above
  /// other entries sharing the same priority.
  pub fn insert(&mut self, id: Id, spec: PriorityEntrySpec<RegionKey>) -> StackDiff<Id> {
    let sequence = self.allocate_sequence();
    let previous_occlusion = self
      .entries
      .get(&id)
      .map_or_else(EntryOcclusion::default, |entry| entry.occlusion);
    self.entries.insert(
      id,
      StoredEntry {
        spec,
        sequence,
        occlusion: previous_occlusion,
      },
    );
    self.recompute()
  }

  /// Remove the entry identified by `id` and return the resulting diff.
  ///
  /// Return `None` if `id` is not present in the stack.
  pub fn remove(&mut self, id: &Id) -> Option<StackDiff<Id>> {
    self.entries.remove(id)?;
    Some(self.recompute())
  }

  /// Update the dynamic priority of an existing entry and recompute occlusion.
  ///
  /// Return `None` if `id` is not present in the stack.
  pub fn set_priority(&mut self, id: &Id, priority: i32) -> Option<StackDiff<Id>> {
    let entry = self.entries.get_mut(id)?;
    entry.spec.priority = priority;
    Some(self.recompute())
  }

  /// Update the [`OcclusionPolicy`] of an existing entry and recompute occlusion.
  ///
  /// Return `None` if `id` is not present in the stack.
  pub fn set_occlusion(&mut self, id: &Id, policy: OcclusionPolicy) -> Option<StackDiff<Id>> {
    let entry = self.entries.get_mut(id)?;
    entry.spec.occlusion = policy;
    Some(self.recompute())
  }

  /// Update the [`OcclusionScope`] of an existing entry and recompute occlusion.
  ///
  /// Return `None` if `id` is not present in the stack.
  pub fn set_scope(&mut self, id: &Id, scope: OcclusionScope<RegionKey>) -> Option<StackDiff<Id>> {
    let entry = self.entries.get_mut(id)?;
    entry.spec.scope = scope;
    Some(self.recompute())
  }

  /// Enable or disable an existing entry and recompute ordering and occlusion.
  ///
  /// Return `None` if `id` is not present in the stack.
  pub fn set_enabled(&mut self, id: &Id, enabled: bool) -> Option<StackDiff<Id>> {
    let entry = self.entries.get_mut(id)?;
    entry.spec.enabled = enabled;
    Some(self.recompute())
  }

  /// Move an existing entry to another logical region and recompute occlusion.
  ///
  /// Return `None` if `id` is not present in the stack.
  pub fn set_region(&mut self, id: &Id, region: RegionKey) -> Option<StackDiff<Id>> {
    let entry = self.entries.get_mut(id)?;
    entry.spec.region = region;
    Some(self.recompute())
  }

  /// Promote an existing entry to the top of its priority tier by assigning a fresh sequence.
  ///
  /// Preserve the entry's `spec`, `priority`, `enabled`, and `region` unchanged, then
  /// recompute ordering and occlusion. An entry bumped within its tier still ranks below
  /// any strictly higher-priority entry. Return `None` if `id` is not present in the stack.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_ui_nav::{OcclusionPolicy, OcclusionScope, PriorityEntrySpec, PriorityStack};
  ///
  /// let mut stack = PriorityStack::new();
  /// let entry = |region, priority| PriorityEntrySpec {
  ///   region,
  ///   priority,
  ///   occlusion: OcclusionPolicy::Transparent,
  ///   scope: OcclusionScope::Region(region),
  ///   enabled: true,
  /// };
  /// stack.insert("left", entry("left", 10));
  /// stack.insert("right", entry("right", 10));
  /// assert_eq!(stack.focused(), Some("right"));
  ///
  /// // Bumping "left" swaps focus among equal-priority siblings.
  /// let diff = stack.bump(&"left").expect("left exists");
  /// assert_eq!(diff.ordered, vec!["left", "right"]);
  /// assert_eq!(diff.focused, Some("left"));
  ///
  /// // A bumped entry never overtakes a strictly higher-priority entry.
  /// stack.insert("overlay", entry("global", 100));
  /// let diff = stack.bump(&"right").expect("right exists");
  /// assert_eq!(diff.ordered, vec!["overlay", "right", "left"]);
  /// assert_eq!(diff.focused, Some("overlay"));
  /// ```
  pub fn bump(&mut self, id: &Id) -> Option<StackDiff<Id>> {
    if !self.entries.contains_key(id) {
      return None;
    }
    let sequence = self.allocate_sequence();
    if let Some(entry) = self.entries.get_mut(id) {
      entry.sequence = sequence;
    }
    Some(self.recompute())
  }

  /// Return the current resolved occlusion state for `id`, if present.
  pub fn occlusion(&self, id: &Id) -> Option<EntryOcclusion> {
    self.entries.get(id).map(|entry| entry.occlusion)
  }

  /// Return the stored specification for `id`, if present.
  pub fn spec(&self, id: &Id) -> Option<&PriorityEntrySpec<RegionKey>> {
    self.entries.get(id).map(|entry| &entry.spec)
  }

  /// Return all enabled entry identifiers sorted by `(priority DESC, sequence DESC)`.
  pub fn ordered(&self) -> Vec<Id> {
    self.ordered.clone()
  }

  /// Return the highest-ranked enabled entry identifier, if any.
  pub fn focused(&self) -> Option<Id> {
    self.ordered.first().cloned()
  }

  /// Return whether an entry identified by `id` exists in the stack.
  pub fn contains(&self, id: &Id) -> bool {
    self.entries.contains_key(id)
  }

  fn allocate_sequence(&mut self) -> u64 {
    self.next_sequence += 1;
    self.next_sequence
  }

  fn recompute(&mut self) -> StackDiff<Id> {
    // Sort all stored ids deterministically so enabled scan and change reports are order-stable.
    let mut ranked: Vec<(Id, bool, i32, u64)> = self
      .entries
      .iter()
      .map(|(id, entry)| {
        (
          id.clone(),
          entry.spec.enabled,
          entry.spec.priority,
          entry.sequence,
        )
      })
      .collect();
    ranked.sort_by(|left, right| {
      right
        .1
        .cmp(&left.1)
        .then_with(|| right.2.cmp(&left.2))
        .then_with(|| right.3.cmp(&left.3))
    });

    let mut ordered = Vec::new();
    let mut next_occlusions: Vec<(Id, EntryOcclusion)> = Vec::with_capacity(ranked.len());

    {
      let mut global_input_blocked = false;
      let mut global_render_occluded = false;
      let mut blocked_input_regions: HashSet<&RegionKey> = HashSet::new();
      let mut occluded_render_regions: HashSet<&RegionKey> = HashSet::new();

      for (id, enabled, _, _) in &ranked {
        let entry = &self.entries[id];
        if !enabled {
          next_occlusions.push((id.clone(), EntryOcclusion::default()));
          continue;
        }

        ordered.push(id.clone());

        let current = EntryOcclusion {
          input_blocked: global_input_blocked || blocked_input_regions.contains(&entry.spec.region),
          render_occluded: global_render_occluded
            || occluded_render_regions.contains(&entry.spec.region),
        };
        next_occlusions.push((id.clone(), current));

        match entry.spec.occlusion {
          OcclusionPolicy::Transparent => {}
          OcclusionPolicy::InputOnly => match &entry.spec.scope {
            OcclusionScope::Global => global_input_blocked = true,
            OcclusionScope::Region(region) => {
              blocked_input_regions.insert(region);
            }
          },
          OcclusionPolicy::Opaque => match &entry.spec.scope {
            OcclusionScope::Global => {
              global_input_blocked = true;
              global_render_occluded = true;
            }
            OcclusionScope::Region(region) => {
              blocked_input_regions.insert(region);
              occluded_render_regions.insert(region);
            }
          },
        }
      }
    }

    let mut occlusion_changes = Vec::new();
    for (id, current) in next_occlusions {
      if let Some(entry) = self.entries.get_mut(&id) {
        let previous = entry.occlusion;
        if previous != current {
          entry.occlusion = current;
          occlusion_changes.push(OcclusionChange {
            id,
            previous,
            current,
          });
        }
      }
    }

    let focused = ordered.first().cloned();
    self.ordered = ordered.clone();

    StackDiff {
      ordered,
      focused,
      occlusion_changes,
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn spec(
    region: &'static str,
    priority: i32,
    occlusion: OcclusionPolicy,
    scope: OcclusionScope<&'static str>,
  ) -> PriorityEntrySpec<&'static str> {
    PriorityEntrySpec {
      region,
      priority,
      occlusion,
      scope,
      enabled: true,
    }
  }

  #[test]
  fn orders_by_priority_desc_then_sequence_desc() {
    let mut stack = PriorityStack::new();
    stack.insert(
      "a",
      spec(
        "main",
        10,
        OcclusionPolicy::Transparent,
        OcclusionScope::Global,
      ),
    );
    stack.insert(
      "b",
      spec(
        "main",
        10,
        OcclusionPolicy::Transparent,
        OcclusionScope::Global,
      ),
    );
    stack.insert(
      "c",
      spec(
        "main",
        20,
        OcclusionPolicy::Transparent,
        OcclusionScope::Global,
      ),
    );
    assert_eq!(stack.ordered(), vec!["c", "b", "a"]);
    assert_eq!(stack.focused(), Some("c"));

    // Re-inserting "a" at priority 10 refreshes its sequence above "b".
    let diff = stack.insert(
      "a",
      spec(
        "main",
        10,
        OcclusionPolicy::Transparent,
        OcclusionScope::Global,
      ),
    );
    assert_eq!(diff.ordered, vec!["c", "a", "b"]);
    assert_eq!(diff.focused, Some("c"));
  }

  #[test]
  fn regional_occlusion_does_not_affect_sibling_region() {
    let mut stack = PriorityStack::new();
    stack.insert(
      "left_base",
      spec(
        "left",
        10,
        OcclusionPolicy::Transparent,
        OcclusionScope::Region("left"),
      ),
    );
    stack.insert(
      "right_base",
      spec(
        "right",
        10,
        OcclusionPolicy::Transparent,
        OcclusionScope::Region("right"),
      ),
    );

    let diff = stack.insert(
      "left_modal",
      spec(
        "left",
        20,
        OcclusionPolicy::Opaque,
        OcclusionScope::Region("left"),
      ),
    );
    assert_eq!(
      diff.occlusion_changes,
      vec![OcclusionChange {
        id: "left_base",
        previous: EntryOcclusion::default(),
        current: EntryOcclusion {
          input_blocked: true,
          render_occluded: true,
        },
      }]
    );
    assert_eq!(
      stack.occlusion(&"right_base"),
      Some(EntryOcclusion::default())
    );
  }

  #[test]
  fn dynamic_priority_and_policy_and_scope_updates_emit_exact_diffs() {
    let mut stack = PriorityStack::new();
    stack.insert(
      "page",
      spec(
        "left",
        10,
        OcclusionPolicy::Transparent,
        OcclusionScope::Region("left"),
      ),
    );
    stack.insert(
      "sibling",
      spec(
        "right",
        10,
        OcclusionPolicy::Transparent,
        OcclusionScope::Region("right"),
      ),
    );
    stack.insert(
      "overlay",
      spec(
        "left",
        5,
        OcclusionPolicy::InputOnly,
        OcclusionScope::Region("left"),
      ),
    );
    assert_eq!(stack.occlusion(&"page"), Some(EntryOcclusion::default()));

    // Promote overlay above page dynamically.
    let diff = stack.set_priority(&"overlay", 30).expect("overlay exists");
    assert_eq!(diff.focused, Some("overlay"));
    assert_eq!(
      diff.occlusion_changes,
      vec![OcclusionChange {
        id: "page",
        previous: EntryOcclusion::default(),
        current: EntryOcclusion {
          input_blocked: true,
          render_occluded: false,
        },
      }]
    );

    // Upgrade InputOnly to Opaque.
    let diff = stack
      .set_occlusion(&"overlay", OcclusionPolicy::Opaque)
      .expect("overlay exists");
    assert_eq!(
      diff.occlusion_changes,
      vec![OcclusionChange {
        id: "page",
        previous: EntryOcclusion {
          input_blocked: true,
          render_occluded: false,
        },
        current: EntryOcclusion {
          input_blocked: true,
          render_occluded: true,
        },
      }]
    );

    // Widen scope from Region("left") to Global; sibling becomes occluded too.
    let diff = stack
      .set_scope(&"overlay", OcclusionScope::Global)
      .expect("overlay exists");
    assert_eq!(
      diff.occlusion_changes,
      vec![OcclusionChange {
        id: "sibling",
        previous: EntryOcclusion::default(),
        current: EntryOcclusion {
          input_blocked: true,
          render_occluded: true,
        },
      }]
    );

    // Disable overlay; both page and sibling unblock.
    let diff = stack
      .set_enabled(&"overlay", false)
      .expect("overlay exists");
    assert!(!diff.ordered.contains(&"overlay"));
    assert_eq!(diff.occlusion_changes.len(), 2);
    assert_eq!(stack.occlusion(&"page"), Some(EntryOcclusion::default()));
    assert_eq!(stack.occlusion(&"sibling"), Some(EntryOcclusion::default()));

    // Re-enable overlay on Region("right") and move sibling to Region("left").
    stack.set_scope(&"overlay", OcclusionScope::Region("right"));
    stack.set_enabled(&"overlay", true);
    assert_eq!(
      stack.occlusion(&"sibling"),
      Some(EntryOcclusion {
        input_blocked: true,
        render_occluded: true,
      })
    );
    let diff = stack
      .set_region(&"sibling", "left")
      .expect("sibling exists");
    assert_eq!(
      diff.occlusion_changes,
      vec![OcclusionChange {
        id: "sibling",
        previous: EntryOcclusion {
          input_blocked: true,
          render_occluded: true,
        },
        current: EntryOcclusion::default(),
      }]
    );
  }

  #[test]
  fn remove_and_missing_id_queries_behave_consistently() {
    let mut stack = PriorityStack::new();
    assert!(stack.is_empty());
    assert_eq!(stack.len(), 0);
    assert_eq!(stack.remove(&"missing"), None);
    assert_eq!(stack.set_priority(&"missing", 1), None);
    assert_eq!(
      stack.set_occlusion(&"missing", OcclusionPolicy::Opaque),
      None
    );
    assert_eq!(stack.set_scope(&"missing", OcclusionScope::Global), None);
    assert_eq!(stack.set_enabled(&"missing", false), None);
    assert_eq!(stack.set_region(&"missing", "left"), None);
    assert_eq!(stack.occlusion(&"missing"), None);
    assert_eq!(stack.spec(&"missing"), None);
    assert!(!stack.contains(&"missing"));

    stack.insert(
      "base",
      spec(
        "main",
        10,
        OcclusionPolicy::Transparent,
        OcclusionScope::Global,
      ),
    );
    stack.insert(
      "blocker",
      spec("main", 50, OcclusionPolicy::Opaque, OcclusionScope::Global),
    );
    assert_eq!(stack.len(), 2);
    assert!(stack.contains(&"blocker"));
    assert_eq!(stack.spec(&"blocker").map(|s| s.priority), Some(50));

    let diff = stack.remove(&"blocker").expect("blocker exists");
    assert_eq!(diff.ordered, vec!["base"]);
    assert_eq!(diff.focused, Some("base"));
    assert_eq!(
      diff.occlusion_changes,
      vec![OcclusionChange {
        id: "base",
        previous: EntryOcclusion {
          input_blocked: true,
          render_occluded: true,
        },
        current: EntryOcclusion::default(),
      }]
    );
    assert_eq!(stack.len(), 1);
  }

  #[test]
  fn inserting_under_higher_opaque_reports_initial_occlusion() {
    let mut stack = PriorityStack::new();
    stack.insert(
      "modal",
      spec("main", 100, OcclusionPolicy::Opaque, OcclusionScope::Global),
    );
    let diff = stack.insert(
      "background",
      spec(
        "main",
        10,
        OcclusionPolicy::Transparent,
        OcclusionScope::Global,
      ),
    );
    assert_eq!(
      diff.occlusion_changes,
      vec![OcclusionChange {
        id: "background",
        previous: EntryOcclusion::default(),
        current: EntryOcclusion {
          input_blocked: true,
          render_occluded: true,
        },
      }]
    );
  }

  #[test]
  fn combines_global_input_only_with_regional_opaque_and_transparent_hud() {
    let mut stack = PriorityStack::new();
    stack.insert(
      "left_page",
      spec(
        "left",
        10,
        OcclusionPolicy::Transparent,
        OcclusionScope::Region("left"),
      ),
    );
    stack.insert(
      "right_page",
      spec(
        "right",
        10,
        OcclusionPolicy::Transparent,
        OcclusionScope::Region("right"),
      ),
    );
    stack.insert(
      "left_opaque",
      spec(
        "left",
        20,
        OcclusionPolicy::Opaque,
        OcclusionScope::Region("left"),
      ),
    );
    stack.insert(
      "global_input_guard",
      spec(
        "overlay",
        30,
        OcclusionPolicy::InputOnly,
        OcclusionScope::Global,
      ),
    );
    stack.insert(
      "fps_hud",
      spec(
        "overlay",
        40,
        OcclusionPolicy::Transparent,
        OcclusionScope::Global,
      ),
    );

    assert_eq!(stack.focused(), Some("fps_hud"));
    assert_eq!(stack.occlusion(&"fps_hud"), Some(EntryOcclusion::default()));
    assert_eq!(
      stack.occlusion(&"global_input_guard"),
      Some(EntryOcclusion::default())
    );
    assert_eq!(
      stack.occlusion(&"left_opaque"),
      Some(EntryOcclusion {
        input_blocked: true,
        render_occluded: false,
      })
    );
    assert_eq!(
      stack.occlusion(&"left_page"),
      Some(EntryOcclusion {
        input_blocked: true,
        render_occluded: true,
      })
    );
    assert_eq!(
      stack.occlusion(&"right_page"),
      Some(EntryOcclusion {
        input_blocked: true,
        render_occluded: false,
      })
    );

    // Disabling an occluded entry resets its occlusion to default and emits the change.
    let diff = stack
      .set_enabled(&"left_page", false)
      .expect("left_page exists");
    assert_eq!(
      diff.occlusion_changes,
      vec![OcclusionChange {
        id: "left_page",
        previous: EntryOcclusion {
          input_blocked: true,
          render_occluded: true,
        },
        current: EntryOcclusion::default(),
      }]
    );
    // Re-enabling under active occluders restores occlusion and emits the transition.
    let diff = stack
      .set_enabled(&"left_page", true)
      .expect("left_page exists");
    assert_eq!(
      diff.occlusion_changes,
      vec![OcclusionChange {
        id: "left_page",
        previous: EntryOcclusion::default(),
        current: EntryOcclusion {
          input_blocked: true,
          render_occluded: true,
        },
      }]
    );
  }

  #[test]
  fn supports_non_default_id_and_region_keys() {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    struct EntryId(u32);
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    struct PaneId(u8);

    let mut stack: PriorityStack<EntryId, PaneId> = PriorityStack::default();
    let scope = OcclusionScope::<PaneId>::default();
    assert_eq!(scope, OcclusionScope::Global);
    let diff = stack.insert(
      EntryId(1),
      PriorityEntrySpec {
        region: PaneId(7),
        priority: 1,
        occlusion: OcclusionPolicy::Opaque,
        scope,
        enabled: true,
      },
    );
    assert_eq!(diff.focused, Some(EntryId(1)));
  }

  #[test]
  fn bump_swaps_same_priority_focus_without_overtaking_higher_priority() {
    let mut stack = PriorityStack::new();
    let left_spec = spec(
      "left",
      10,
      OcclusionPolicy::Transparent,
      OcclusionScope::Region("left"),
    );
    let right_spec = spec(
      "right",
      10,
      OcclusionPolicy::Transparent,
      OcclusionScope::Region("right"),
    );
    stack.insert("left", left_spec);
    stack.insert("right", right_spec);
    assert_eq!(stack.ordered(), vec!["right", "left"]);
    assert_eq!(stack.focused(), Some("right"));

    let diff = stack.bump(&"left").expect("left exists");
    assert_eq!(diff.ordered, vec!["left", "right"]);
    assert_eq!(diff.focused, Some("left"));
    assert_eq!(stack.spec(&"left"), Some(&left_spec));

    // Higher-priority entry stays above any bumped lower-priority sibling.
    stack.insert(
      "overlay",
      spec(
        "global",
        100,
        OcclusionPolicy::Transparent,
        OcclusionScope::Global,
      ),
    );
    let diff = stack.bump(&"right").expect("right exists");
    assert_eq!(diff.ordered, vec!["overlay", "right", "left"]);
    assert_eq!(diff.focused, Some("overlay"));
    assert_eq!(stack.spec(&"right"), Some(&right_spec));
  }

  #[test]
  fn bump_reverses_equal_priority_opaque_occlusion_and_rejects_missing_id() {
    let mut stack = PriorityStack::new();
    assert_eq!(stack.bump(&"missing"), None);

    stack.insert(
      "first",
      spec("main", 20, OcclusionPolicy::Opaque, OcclusionScope::Global),
    );
    stack.insert(
      "second",
      spec("main", 20, OcclusionPolicy::Opaque, OcclusionScope::Global),
    );
    assert_eq!(
      stack.occlusion(&"first"),
      Some(EntryOcclusion {
        input_blocked: true,
        render_occluded: true,
      })
    );
    assert_eq!(stack.occlusion(&"second"), Some(EntryOcclusion::default()));

    let diff = stack.bump(&"first").expect("first exists");
    assert_eq!(diff.ordered, vec!["first", "second"]);
    assert_eq!(diff.focused, Some("first"));
    assert_eq!(
      diff.occlusion_changes,
      vec![
        OcclusionChange {
          id: "first",
          previous: EntryOcclusion {
            input_blocked: true,
            render_occluded: true,
          },
          current: EntryOcclusion::default(),
        },
        OcclusionChange {
          id: "second",
          previous: EntryOcclusion::default(),
          current: EntryOcclusion {
            input_blocked: true,
            render_occluded: true,
          },
        },
      ]
    );
    assert_eq!(stack.bump(&"missing"), None);
  }
}
