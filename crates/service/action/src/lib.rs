//! Resolve device-independent input triggers into scoped action events.
//!
//! [`ActionService`] evaluates keyboard, pointer-button, and mixed trigger patterns across three
//! ordered scopes ([`ActionScope::System`] > [`ActionScope::Overlay`] > [`ActionScope::Page`])
//! without owning input devices or frame queues. Dynamic layers share the same physical input
//! but have independent arbitration and output. See [`ActionService::create_layer`].
//!
//! # Examples
//!
//! ```rust
//! use tg_core_input::{
//!   ActionBinding, ActionScope, InputTrigger, Key, KeyState, TriggerPattern, TriggerTransition,
//! };
//! use tg_service_action::ActionService;
//!
//! let mut actions = ActionService::new();
//! actions.set_bindings(
//!   ActionScope::Page,
//!   vec![ActionBinding {
//!     pattern: TriggerPattern::single(InputTrigger::Key(Key::A)),
//!     action: "jump".into(),
//!     priority: 0,
//!   }],
//! );
//! actions.begin_frame();
//! actions.apply_transitions(&[TriggerTransition {
//!   trigger: InputTrigger::Key(Key::A),
//!   pressed: true,
//! }]);
//! actions.advance_held();
//! assert_eq!(actions.events().len(), 1);
//! assert_eq!(actions.events()[0].action, "jump");
//! assert_eq!(actions.events()[0].state, KeyState::Pressed);
//!
//! actions.begin_frame();
//! actions.advance_held();
//! assert_eq!(actions.events()[0].state, KeyState::Held);
//! ```

mod layers;
use layers::Layers;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

pub use tg_core_input::{
  ActionBinding, ActionEvent, ActionLayerId, ActionMapEntry, ActionMapTranslateError,
  ActionMaskPolicy, ActionScope, ActionTransitionReason, EventEnvelope, InputEventType,
  InputTrigger, KeyState, LayeredActionEvent, ModifiersState, TriggerPattern, TriggerPatternError,
  TriggerTransition, canonical_trigger_token, display_trigger_token, format_trigger_display,
  parse_trigger_token, translate_action_bindings, trigger_token,
};

#[derive(Clone, Copy)]
struct Active {
  state: KeyState,
  frame: u64,
  priority: u64,
  length: usize,
  registration: usize,
  event_type: InputEventType,
}

/// Resolve scoped action bindings from ordered trigger edges without owning input devices.
///
/// Scopes follow [`ActionScope::precedence`] (`System > Overlay > Page`). When
/// [`Self::set_overlay_masks_page`] is enabled (the default) and the overlay scope is both enabled
/// and nonempty, page bindings are suppressed and their active actions are closed.
///
/// Trigger anti-sticky blocks are isolated per scope so rebinding or toggling one scope never
/// disrupts active actions held in another scope. When a higher-arity combination strictly
/// preempts a proper subset pattern, the preempted subset remains suppressed until one of its
/// member triggers is released, preventing phantom triggers when releasing a modifier key.
pub struct ActionService {
  bindings: [Vec<ActionBinding>; 3],
  enabled: [bool; 3],
  overlay_masks_page: bool,
  overlay_masked: bool,
  frame: u64,
  held: HashSet<InputTrigger>,
  blocked: [HashSet<InputTrigger>; 3],
  suppressed_patterns: HashSet<TriggerPattern>,
  active: HashMap<(ActionScope, String), Active>,
  events: Vec<ActionEvent>,
  layers: Layers,
}

impl ActionService {
  /// Create an action service with all scopes enabled and overlay masking active.
  pub fn new() -> Self {
    Self {
      bindings: std::array::from_fn(|_| Vec::new()),
      enabled: [true; 3],
      overlay_masks_page: true,
      overlay_masked: false,
      frame: 0,
      held: HashSet::new(),
      blocked: std::array::from_fn(|_| HashSet::new()),
      suppressed_patterns: HashSet::new(),
      active: HashMap::new(),
      events: Vec::new(),
      layers: Layers::default(),
    }
  }

  /// Replace the bindings registered for `scope`, closing its prior active actions.
  ///
  /// Currently held triggers are blocked only within `scope` until released, leaving active
  /// actions in other scopes undisturbed.
  pub fn set_bindings(&mut self, scope: ActionScope, bindings: Vec<ActionBinding>) {
    let idx = scope_index(scope);
    if self.bindings[idx] == bindings {
      return;
    }
    self.close_scope(scope);
    self.blocked[idx].extend(self.held.iter().copied());
    self.bindings[idx] = bindings;
    self.refresh_overlay_mask();
    self.reconcile();
  }

  /// Remove all bindings registered for `scope`.
  pub fn clear_scope(&mut self, scope: ActionScope) {
    self.set_bindings(scope, Vec::new());
  }

  /// Return the bindings currently registered for `scope`.
  pub fn bindings(&self, scope: ActionScope) -> &[ActionBinding] {
    &self.bindings[scope_index(scope)]
  }

  /// Enable or disable `scope` and return whether its enabled state changed.
  ///
  /// Disabling closes active actions in `scope` and blocks currently held triggers within `scope`.
  /// Re-enabling also blocks currently held triggers within `scope` so previously held inputs
  /// require a fresh press.
  pub fn set_scope_enabled(&mut self, scope: ActionScope, enabled: bool) -> bool {
    let idx = scope_index(scope);
    if self.enabled[idx] == enabled {
      return false;
    }
    self.enabled[idx] = enabled;
    if !enabled {
      self.close_scope(scope);
    }
    self.blocked[idx].extend(self.held.iter().copied());
    self.refresh_overlay_mask();
    self.reconcile();
    true
  }

  /// Report whether `scope` is currently enabled.
  pub fn is_scope_enabled(&self, scope: ActionScope) -> bool {
    self.enabled[scope_index(scope)]
  }

  /// Configure whether an active, nonempty overlay scope suppresses page bindings.
  pub fn set_overlay_masks_page(&mut self, masks: bool) {
    if self.overlay_masks_page == masks {
      return;
    }
    self.overlay_masks_page = masks;
    self.refresh_overlay_mask();
    self.reconcile();
  }

  /// Report whether overlay masking of the page scope is configured.
  pub fn overlay_masks_page(&self) -> bool {
    self.overlay_masks_page
  }

  /// Report whether the page scope is currently masked by an enabled, nonempty overlay scope.
  pub fn is_page_masked_by_overlay(&self) -> bool {
    self.overlay_masked
  }

  /// Start a new frame by clearing the previous frame's action output.
  ///
  /// Call [`Self::advance_held`] after applying this frame's trigger transitions and boundary
  /// notifications so actions pressed in an earlier frame transition to [`KeyState::Held`] once.
  pub fn begin_frame(&mut self) {
    self.events.clear();
    self.clear_pending_layer_events();
    self.frame = self.frame.wrapping_add(1);
  }

  /// Apply one physical or synthetic trigger edge and reconcile matching bindings.
  pub fn apply_trigger(&mut self, trigger: InputTrigger, pressed: bool) {
    if pressed {
      if !self.held.insert(trigger) {
        return;
      }
      self.layers.on_press(trigger);
    } else {
      self.layers.release(trigger);
      let was_held = self.held.remove(&trigger);
      let mut unblocked = false;
      for blocked in &mut self.blocked {
        unblocked |= blocked.remove(&trigger);
      }
      let before = self.suppressed_patterns.len();
      self
        .suppressed_patterns
        .retain(|pattern| !pattern.contains(trigger));
      let unsuppressed = self.suppressed_patterns.len() != before;
      if !was_held && !unblocked && !unsuppressed {
        return;
      }
    }
    self.reconcile();
    self.layers.resolve(&self.held, self.frame);
  }

  /// Apply ordered trigger transitions produced during the current frame.
  pub fn apply_transitions(&mut self, transitions: &[TriggerTransition]) {
    for transition in transitions {
      self.apply_trigger(transition.trigger, transition.pressed);
    }
  }

  /// Promote actions pressed in an earlier frame to [`KeyState::Held`] once.
  pub fn advance_held(&mut self) {
    self.layers.advance(self.frame);
    let mut promoting = self
      .active
      .iter()
      .filter(|(_, state)| state.state == KeyState::Pressed && state.frame != self.frame)
      .map(|(id, state)| (id.clone(), *state))
      .collect::<Vec<_>>();
    promoting.sort_by(|(a, aa), (b, bb)| order(a, *aa, b, *bb));
    for ((scope, action), state) in promoting {
      if let Some(entry) = self.active.get_mut(&(scope, action.clone())) {
        entry.state = KeyState::Held;
      }
      self.events.push(ActionEvent {
        scope,
        action,
        state: KeyState::Held,
        event_type: state.event_type,
      });
    }
  }

  /// Close active actions across all scopes and block held triggers until their releases arrive.
  pub fn on_focus_lost(&mut self) {
    self.close_all();
    self.layers.reset(&self.held);
    for blocked in &mut self.blocked {
      blocked.extend(self.held.iter().copied());
    }
    self.suppressed_patterns.clear();
  }

  /// Close active actions across all scopes at an input backend generation boundary.
  pub fn on_backend_generation_changed(&mut self) {
    self.on_focus_lost();
  }

  /// Remove a trigger released while unfocused from the held state and all scope block sets.
  pub fn on_trigger_released_while_unfocused(&mut self, trigger: InputTrigger) {
    self.held.remove(&trigger);
    self.layers.release(trigger);
    for blocked in &mut self.blocked {
      blocked.remove(&trigger);
    }
    self
      .suppressed_patterns
      .retain(|pattern| !pattern.contains(trigger));
  }

  /// Return the ordered action events emitted during the current frame.
  pub fn events(&self) -> &[ActionEvent] {
    &self.events
  }

  /// Drain the ordered action events emitted during the current frame.
  pub fn drain_events(&mut self) -> Vec<ActionEvent> {
    std::mem::take(&mut self.events)
  }

  /// Report whether `action` is currently active in `scope`.
  pub fn is_action_active(&self, scope: ActionScope, action: &str) -> bool {
    self.active.contains_key(&(scope, action.to_owned()))
  }

  /// Clear pending frame events without altering active action states.
  pub fn clear_pending(&mut self) {
    self.events.clear();
    self.clear_pending_layer_events();
  }

  fn refresh_overlay_mask(&mut self) {
    let mask = self.enabled[scope_index(ActionScope::Overlay)]
      && self.overlay_masks_page
      && !self.bindings[scope_index(ActionScope::Overlay)].is_empty();
    if mask != self.overlay_masked {
      if mask {
        self.close_scope(ActionScope::Page);
      }
      // Block held triggers on both masking transitions so opening or dismissing an overlay
      // (such as pressing Esc to close a modal) cannot leak a held trigger into the page below.
      self.blocked[scope_index(ActionScope::Page)].extend(self.held.iter().copied());
      self.overlay_masked = mask;
    }
  }

  fn reconcile(&mut self) {
    self.refresh_overlay_mask();
    let mut candidates = Vec::new();
    for scope in [ActionScope::System, ActionScope::Overlay, ActionScope::Page] {
      let idx = scope_index(scope);
      if !self.enabled[idx] || (scope == ActionScope::Page && self.overlay_masked) {
        continue;
      }
      for (registration, binding) in self.bindings[idx].iter().enumerate() {
        if self.suppressed_patterns.contains(&binding.pattern) {
          continue;
        }
        if binding
          .pattern
          .as_slice()
          .iter()
          .all(|key| self.held.contains(key) && !self.blocked[idx].contains(key))
        {
          candidates.push((scope, binding, registration));
        }
      }
    }

    suppress_subsets(&mut candidates, &mut self.suppressed_patterns);
    candidates.sort_by(|(scope_a, a, index_a), (scope_b, b, index_b)| {
      scope_b
        .precedence()
        .cmp(&scope_a.precedence())
        .then(b.priority.cmp(&a.priority))
        .then(b.pattern.len().cmp(&a.pattern.len()))
        .then(index_a.cmp(index_b))
    });

    let mut next = HashMap::new();
    for (scope, binding, registration) in candidates {
      let id = (scope, binding.action.clone());
      let (state, frame) = self
        .active
        .get(&id)
        .map_or((KeyState::Pressed, self.frame), |active| {
          (active.state, active.frame)
        });
      next.entry(id).or_insert(Active {
        state,
        frame,
        priority: binding.priority,
        length: binding.pattern.len(),
        registration,
        event_type: binding.pattern.device_kind(),
      });
    }

    let mut closing = self
      .active
      .iter()
      .filter(|(id, _)| !next.contains_key(*id))
      .collect::<Vec<_>>();
    closing.sort_by(|(a, aa), (b, bb)| order(a, **aa, b, **bb));
    for ((scope, action), active) in closing {
      self.events.push(ActionEvent {
        scope: *scope,
        action: action.clone(),
        state: KeyState::Released,
        event_type: active.event_type,
      });
    }

    let mut opening = next
      .iter()
      .filter(|(id, _)| !self.active.contains_key(*id))
      .collect::<Vec<_>>();
    opening.sort_by(|(a, aa), (b, bb)| order(a, **aa, b, **bb));
    for ((scope, action), active) in opening {
      self.events.push(ActionEvent {
        scope: *scope,
        action: action.clone(),
        state: KeyState::Pressed,
        event_type: active.event_type,
      });
    }

    self.active = next;
  }

  fn close_scope(&mut self, scope: ActionScope) {
    let mut items = self
      .active
      .iter()
      .filter(|(id, _)| id.0 == scope)
      .map(|(id, active)| (id.clone(), *active))
      .collect::<Vec<_>>();
    items.sort_by(|(a, aa), (b, bb)| order(a, *aa, b, *bb));
    for ((scope, action), active) in items {
      self.active.remove(&(scope, action.clone()));
      self.events.push(ActionEvent {
        scope,
        action,
        state: KeyState::Released,
        event_type: active.event_type,
      });
    }
  }

  fn close_all(&mut self) {
    for scope in [ActionScope::System, ActionScope::Overlay, ActionScope::Page] {
      self.close_scope(scope);
    }
  }
}

impl Default for ActionService {
  fn default() -> Self {
    Self::new()
  }
}

fn suppress_subsets<S>(
  candidates: &mut Vec<(S, &ActionBinding, usize)>,
  suppressed: &mut HashSet<TriggerPattern>,
) {
  let patterns = candidates
    .iter()
    .map(|(_, binding, _)| binding.pattern)
    .collect::<Vec<_>>();
  let mut newly_suppressed = Vec::new();
  candidates.retain(|(_, binding, _)| {
    let preempted = patterns
      .iter()
      .any(|other| binding.pattern.len() < other.len() && binding.pattern.is_subset_of(*other));
    if preempted {
      newly_suppressed.push(binding.pattern);
    }
    !preempted
  });
  suppressed.extend(newly_suppressed);
}
fn scope_index(scope: ActionScope) -> usize {
  match scope {
    ActionScope::System => 0,
    ActionScope::Overlay => 1,
    ActionScope::Page => 2,
  }
}

fn order(a: &(ActionScope, String), aa: Active, b: &(ActionScope, String), bb: Active) -> Ordering {
  b.0
    .precedence()
    .cmp(&a.0.precedence())
    .then(bb.priority.cmp(&aa.priority))
    .then(bb.length.cmp(&aa.length))
    .then(aa.registration.cmp(&bb.registration))
}

#[cfg(test)]
mod tests {
  use super::*;
  use tg_core_input::{Key, MouseButton, TriggerPattern};

  fn binding(keys: &[InputTrigger], action: &str, priority: u64) -> ActionBinding {
    ActionBinding {
      pattern: TriggerPattern::from_triggers(keys).unwrap(),
      action: action.into(),
      priority,
    }
  }

  #[test]
  fn triple_combo_and_side_buttons_match_single_and_mixed_patterns() {
    let ctrl = InputTrigger::Key(Key::LeftCtrl);
    let shift = InputTrigger::Key(Key::LeftShift);
    let k = InputTrigger::Key(Key::K);
    let back = InputTrigger::Mouse(MouseButton::Back);
    let forward = InputTrigger::Mouse(MouseButton::Forward);
    let extra = InputTrigger::Mouse(MouseButton::Extra(7));

    let mut actions = ActionService::new();
    actions.set_bindings(
      ActionScope::Page,
      vec![
        binding(&[ctrl, shift, k], "triple_key", 0),
        binding(&[back], "nav_back", 0),
        binding(&[forward], "nav_forward", 0),
        binding(&[extra], "macro_7", 0),
        binding(&[ctrl, back], "ctrl_back", 0),
      ],
    );

    actions.begin_frame();
    actions.apply_transitions(&[
      TriggerTransition {
        trigger: ctrl,
        pressed: true,
      },
      TriggerTransition {
        trigger: shift,
        pressed: true,
      },
      TriggerTransition {
        trigger: k,
        pressed: true,
      },
      TriggerTransition {
        trigger: back,
        pressed: true,
      },
      TriggerTransition {
        trigger: forward,
        pressed: true,
      },
      TriggerTransition {
        trigger: extra,
        pressed: true,
      },
    ]);
    actions.advance_held();

    let emitted = actions
      .events()
      .iter()
      .map(|e| (e.action.as_str(), e.state, e.event_type))
      .collect::<Vec<_>>();
    assert_eq!(
      emitted,
      vec![
        ("triple_key", KeyState::Pressed, InputEventType::Keyboard),
        ("ctrl_back", KeyState::Pressed, InputEventType::Mixed),
        ("nav_forward", KeyState::Pressed, InputEventType::Pointer),
        ("macro_7", KeyState::Pressed, InputEventType::Pointer),
      ]
    );
    assert!(!actions.is_action_active(ActionScope::Page, "nav_back"));
  }

  #[test]
  fn strict_superset_preempts_subset_without_combo_release_phantom_trigger() {
    let ctrl = InputTrigger::Key(Key::LeftCtrl);
    let shift = InputTrigger::Key(Key::LeftShift);
    let q = InputTrigger::Key(Key::Q);
    let c = InputTrigger::Key(Key::C);

    let mut actions = ActionService::new();
    actions.set_bindings(
      ActionScope::Page,
      vec![
        binding(&[q], "single_q", 0),
        binding(&[ctrl, q], "ctrl_q", 0),
        binding(&[ctrl, shift, q], "ctrl_shift_q", 0),
        binding(&[ctrl, c], "ctrl_c", 0),
      ],
    );

    // Activate 2-key combo Ctrl+Q; single Q must not fire.
    actions.begin_frame();
    actions.apply_trigger(ctrl, true);
    actions.apply_trigger(q, true);
    assert_eq!(
      actions
        .drain_events()
        .iter()
        .map(|e| (e.action.as_str(), e.state))
        .collect::<Vec<_>>(),
      vec![("ctrl_q", KeyState::Pressed)]
    );

    // Release Ctrl while still holding Q: ctrl_q releases, single_q must NOT phantom-trigger.
    actions.apply_trigger(ctrl, false);
    assert_eq!(
      actions
        .drain_events()
        .iter()
        .map(|e| (e.action.as_str(), e.state))
        .collect::<Vec<_>>(),
      vec![("ctrl_q", KeyState::Released)]
    );
    assert!(!actions.is_action_active(ActionScope::Page, "single_q"));

    // Only after releasing Q and freshly pressing Q can single_q trigger again.
    actions.apply_trigger(q, false);
    assert!(actions.drain_events().is_empty());
    actions.apply_trigger(q, true);
    assert_eq!(
      actions
        .drain_events()
        .iter()
        .map(|e| (e.action.as_str(), e.state))
        .collect::<Vec<_>>(),
      vec![("single_q", KeyState::Pressed)]
    );

    // Escalate Q -> Ctrl+Q -> Ctrl+Shift+Q, then release Shift and Ctrl while still holding Q.
    actions.apply_trigger(ctrl, true);
    assert_eq!(
      actions
        .drain_events()
        .iter()
        .map(|e| (e.action.as_str(), e.state))
        .collect::<Vec<_>>(),
      vec![
        ("single_q", KeyState::Released),
        ("ctrl_q", KeyState::Pressed),
      ]
    );
    actions.apply_trigger(shift, true);
    assert_eq!(
      actions
        .drain_events()
        .iter()
        .map(|e| (e.action.as_str(), e.state))
        .collect::<Vec<_>>(),
      vec![
        ("ctrl_q", KeyState::Released),
        ("ctrl_shift_q", KeyState::Pressed),
      ]
    );
    actions.apply_trigger(shift, false);
    assert_eq!(
      actions
        .drain_events()
        .iter()
        .map(|e| (e.action.as_str(), e.state))
        .collect::<Vec<_>>(),
      vec![("ctrl_shift_q", KeyState::Released)]
    );
    // Releasing Q while still holding Ctrl keeps Ctrl usable for Ctrl+C.
    actions.apply_trigger(q, false);
    assert!(actions.drain_events().is_empty());
    actions.apply_trigger(c, true);
    assert_eq!(
      actions
        .drain_events()
        .iter()
        .map(|e| (e.action.as_str(), e.state))
        .collect::<Vec<_>>(),
      vec![("ctrl_c", KeyState::Pressed)]
    );
  }

  #[test]
  fn same_arity_shared_bindings_fire_in_scope_priority_length_registration_order() {
    let esc = InputTrigger::Key(Key::Esc);
    let mut actions = ActionService::new();
    actions.set_overlay_masks_page(false);
    actions.set_bindings(
      ActionScope::System,
      vec![
        binding(&[esc], "sys_low", 0),
        binding(&[esc], "sys_high", 5),
      ],
    );
    actions.set_bindings(ActionScope::Overlay, vec![binding(&[esc], "ovl", 100)]);
    actions.set_bindings(
      ActionScope::Page,
      vec![
        binding(&[esc], "page_first", 1),
        binding(&[esc], "page_high", 10),
        binding(&[esc], "page_second", 1),
      ],
    );

    actions.begin_frame();
    actions.apply_trigger(esc, true);
    actions.advance_held();
    assert_eq!(
      actions
        .events()
        .iter()
        .map(|e| (e.scope, e.action.as_str(), e.state))
        .collect::<Vec<_>>(),
      vec![
        (ActionScope::System, "sys_high", KeyState::Pressed),
        (ActionScope::System, "sys_low", KeyState::Pressed),
        (ActionScope::Overlay, "ovl", KeyState::Pressed),
        (ActionScope::Page, "page_high", KeyState::Pressed),
        (ActionScope::Page, "page_first", KeyState::Pressed),
        (ActionScope::Page, "page_second", KeyState::Pressed),
      ]
    );
  }

  #[test]
  fn rebinding_or_disabling_page_never_interrupts_active_system_action() {
    let f5 = InputTrigger::Key(Key::Fn(5));
    let mut actions = ActionService::new();
    actions.set_bindings(ActionScope::System, vec![binding(&[f5], "sys_toolbar", 0)]);
    actions.set_bindings(ActionScope::Page, vec![binding(&[f5], "page_old", 0)]);

    actions.begin_frame();
    actions.apply_trigger(f5, true);
    actions.advance_held();
    assert!(actions.is_action_active(ActionScope::System, "sys_toolbar"));
    assert!(actions.is_action_active(ActionScope::Page, "page_old"));

    // Rebind Page while F5 is still held: only Page closes and blocks F5; System stays active.
    actions.begin_frame();
    actions.set_bindings(ActionScope::Page, vec![binding(&[f5], "page_new", 0)]);
    actions.advance_held();
    assert!(actions.is_action_active(ActionScope::System, "sys_toolbar"));
    assert!(!actions.is_action_active(ActionScope::Page, "page_old"));
    assert!(!actions.is_action_active(ActionScope::Page, "page_new"));
    assert_eq!(
      actions
        .events()
        .iter()
        .map(|e| (e.scope, e.action.as_str(), e.state))
        .collect::<Vec<_>>(),
      vec![
        (ActionScope::Page, "page_old", KeyState::Released),
        (ActionScope::System, "sys_toolbar", KeyState::Held),
      ]
    );

    // Disabling Page also leaves System undisturbed.
    actions.begin_frame();
    assert!(actions.set_scope_enabled(ActionScope::Page, false));
    actions.advance_held();
    assert!(actions.is_action_active(ActionScope::System, "sys_toolbar"));
    assert!(actions.events().is_empty());

    // Releasing F5 closes System cleanly and unblocks Page.
    actions.begin_frame();
    assert!(actions.set_scope_enabled(ActionScope::Page, true));
    actions.apply_trigger(f5, false);
    assert_eq!(
      actions
        .drain_events()
        .iter()
        .map(|e| (e.scope, e.action.as_str(), e.state))
        .collect::<Vec<_>>(),
      vec![(ActionScope::System, "sys_toolbar", KeyState::Released)]
    );

    // Fresh press now triggers both System and new Page binding.
    actions.apply_trigger(f5, true);
    assert!(actions.is_action_active(ActionScope::System, "sys_toolbar"));
    assert!(actions.is_action_active(ActionScope::Page, "page_new"));
  }

  #[test]
  fn overlay_mask_and_dismissal_prevent_esc_bleed_into_page() {
    let esc = InputTrigger::Key(Key::Esc);
    let space = InputTrigger::Key(Key::Space);
    let mut actions = ActionService::new();
    actions.set_bindings(
      ActionScope::Page,
      vec![
        binding(&[esc], "page_back", 0),
        binding(&[space], "page_open", 0),
      ],
    );

    // Hold Space on Page, then open Overlay with Esc binding -> Page closes and blocks Space.
    actions.begin_frame();
    actions.apply_trigger(space, true);
    assert!(actions.is_action_active(ActionScope::Page, "page_open"));
    actions.set_bindings(
      ActionScope::Overlay,
      vec![binding(&[esc], "modal_close", 0)],
    );
    assert!(actions.is_page_masked_by_overlay());
    assert!(!actions.is_action_active(ActionScope::Page, "page_open"));
    actions.apply_trigger(space, false);
    actions.drain_events();

    // User presses Esc to dismiss modal; host clears Overlay while Esc is still physically held.
    actions.begin_frame();
    actions.apply_trigger(esc, true);
    assert_eq!(
      actions
        .drain_events()
        .iter()
        .map(|e| (e.scope, e.action.as_str(), e.state))
        .collect::<Vec<_>>(),
      vec![(ActionScope::Overlay, "modal_close", KeyState::Pressed)]
    );
    actions.clear_scope(ActionScope::Overlay);
    assert!(!actions.is_page_masked_by_overlay());
    assert!(!actions.is_action_active(ActionScope::Page, "page_back"));
    assert_eq!(
      actions
        .drain_events()
        .iter()
        .map(|e| (e.scope, e.action.as_str(), e.state))
        .collect::<Vec<_>>(),
      vec![(ActionScope::Overlay, "modal_close", KeyState::Released)]
    );

    // Only a fresh Esc press after releasing Esc can trigger page_back.
    actions.apply_trigger(esc, false);
    assert!(actions.drain_events().is_empty());
    actions.apply_trigger(esc, true);
    assert!(actions.is_action_active(ActionScope::Page, "page_back"));
  }

  #[test]
  fn focus_loss_generation_boundary_and_unfocused_release_recover_cleanly() {
    let a = InputTrigger::Key(Key::A);
    let side = InputTrigger::Mouse(MouseButton::Back);
    let mut actions = ActionService::new();
    actions.set_bindings(ActionScope::System, vec![binding(&[side], "sys_side", 0)]);
    actions.set_bindings(ActionScope::Page, vec![binding(&[a], "page_a", 0)]);

    actions.begin_frame();
    actions.apply_trigger(a, true);
    actions.apply_trigger(side, true);
    actions.advance_held();
    assert!(actions.is_action_active(ActionScope::System, "sys_side"));
    assert!(actions.is_action_active(ActionScope::Page, "page_a"));

    // Focus loss closes all scopes and blocks held triggers across every scope.
    actions.begin_frame();
    actions.on_focus_lost();
    actions.advance_held();
    assert!(!actions.is_action_active(ActionScope::System, "sys_side"));
    assert!(!actions.is_action_active(ActionScope::Page, "page_a"));
    assert_eq!(
      actions
        .events()
        .iter()
        .map(|e| (e.scope, e.action.as_str(), e.state))
        .collect::<Vec<_>>(),
      vec![
        (ActionScope::System, "sys_side", KeyState::Released),
        (ActionScope::Page, "page_a", KeyState::Released),
      ]
    );

    // Stale press before release stays blocked.
    actions.begin_frame();
    actions.apply_trigger(a, true);
    actions.apply_trigger(side, true);
    assert!(actions.events().is_empty());

    // Unfocused release unblocks only that trigger.
    actions.on_trigger_released_while_unfocused(a);
    actions.apply_trigger(a, true);
    assert!(actions.is_action_active(ActionScope::Page, "page_a"));
    assert!(!actions.is_action_active(ActionScope::System, "sys_side"));

    // Backend generation change also closes all scopes cleanly.
    actions.begin_frame();
    actions.on_backend_generation_changed();
    assert!(!actions.is_action_active(ActionScope::Page, "page_a"));
    assert_eq!(actions.events().len(), 1);
    assert_eq!(actions.events()[0].state, KeyState::Released);
  }

  #[test]
  fn cross_frame_held_emits_once_and_never_before_same_frame_release() {
    let a = InputTrigger::Key(Key::A);
    let mut actions = ActionService::new();
    actions.set_bindings(ActionScope::Page, vec![binding(&[a], "hold", 0)]);

    // Frame 1: Pressed only.
    actions.begin_frame();
    actions.apply_trigger(a, true);
    actions.advance_held();
    assert_eq!(actions.events().len(), 1);
    assert_eq!(actions.events()[0].state, KeyState::Pressed);

    // Frame 2: Held once.
    actions.begin_frame();
    actions.advance_held();
    assert_eq!(actions.events().len(), 1);
    assert_eq!(actions.events()[0].state, KeyState::Held);

    // Frame 3: Still held -> no duplicate Held.
    actions.begin_frame();
    actions.advance_held();
    assert!(actions.events().is_empty());

    // Release and press in Frame 4, then release in Frame 5 -> no Held before Released.
    actions.begin_frame();
    actions.apply_trigger(a, false);
    actions.apply_trigger(a, true);
    actions.advance_held();
    assert_eq!(
      actions.events().iter().map(|e| e.state).collect::<Vec<_>>(),
      vec![KeyState::Released, KeyState::Pressed]
    );

    actions.begin_frame();
    actions.apply_trigger(a, false);
    actions.advance_held();
    assert_eq!(
      actions.events().iter().map(|e| e.state).collect::<Vec<_>>(),
      vec![KeyState::Released]
    );
  }

  use ActionMaskPolicy::{Opaque, Transparent};

  #[test]
  fn dynamic_ties_empty_masks_and_priority_changes_guard_held_input() {
    let mut service = ActionService::new();
    let key = InputTrigger::Key(Key::A);
    let page = service.create_layer(0, Transparent);
    service.set_layer_bindings(page, vec![binding(&[key], "page", 0)]);
    service.apply_trigger(key, true);
    let modal = service.create_layer(0, Opaque);
    assert!(service.is_layer_masked(page));
    assert_eq!(service.layer_events()[1].state, KeyState::Released);
    let later = service.create_layer(0, Transparent);
    assert!(!service.is_layer_masked(later));
    service.set_layer_priority(page, i32::MAX);
    assert!(!service.is_layer_masked(page));
    service.apply_trigger(key, true);
    assert!(!service.is_layer_action_active(page, "page"));
    service.apply_trigger(key, false);
    service.apply_trigger(key, true);
    assert!(service.is_layer_action_active(page, "page"));
    service.set_layer_priority(modal, i32::MAX);
    assert!(service.is_layer_masked(page));
    assert!(service.set_layer_mask_policy(modal, Transparent));
    assert!(!service.is_layer_masked(page));
    assert!(service.set_layer_mask_policy(modal, Opaque));
    assert!(service.set_layer_enabled(modal, false));
    assert!(!service.is_layer_masked(page));
    assert!(service.set_layer_enabled(modal, true));
    assert!(service.remove_layer(modal));
    assert!(!service.is_layer_masked(page));
    assert!(!service.is_layer_action_active(page, "page"));
    assert!(!service.remove_layer(modal));
    assert!(!service.set_layer_bindings(modal, Vec::new()));
    assert_eq!(service.layer_bindings(modal), None);
    assert_eq!(service.layer_mask_policy(modal), None);
    assert!(!service.set_layer_priority(modal, 2));
    assert!(!service.set_layer_enabled(modal, true));
    assert!(!service.set_layer_mask_policy(modal, Opaque));
  }

  #[test]
  fn cross_layer_supersets_consume_reversed_pairs_and_never_revive_subsets() {
    let mut s = ActionService::new();
    let a = InputTrigger::Key(Key::A);
    let side = InputTrigger::Mouse(MouseButton::Back);
    let high = s.create_layer(5, Transparent);
    let low = s.create_layer(-5, Transparent);
    s.set_layer_bindings(
      high,
      vec![binding(&[a], "single", 5), binding(&[side, a], "pair", 0)],
    );
    s.set_layer_bindings(low, vec![binding(&[a, side], "other", 100)]);
    s.apply_transitions(&[
      TriggerTransition {
        trigger: a,
        pressed: true,
      },
      TriggerTransition {
        trigger: side,
        pressed: true,
      },
    ]);
    assert_eq!(
      s.layer_events()
        .iter()
        .map(|e| (e.action.as_str(), e.state))
        .collect::<Vec<_>>(),
      [
        ("single", KeyState::Pressed),
        ("single", KeyState::Released),
        ("pair", KeyState::Pressed)
      ]
    );
    s.begin_frame();
    s.set_layer_priority(low, 6);
    assert_eq!(
      s.layer_events()
        .iter()
        .map(|e| (e.layer, e.priority, e.state, e.event_type))
        .collect::<Vec<_>>(),
      [
        (high, 5, KeyState::Released, InputEventType::Mixed),
        (low, 6, KeyState::Pressed, InputEventType::Mixed)
      ]
    );
    s.apply_trigger(side, false);
    assert!(!s.is_layer_action_active(high, "single"));
    s.apply_trigger(a, false);
    s.clear_layer(high);
    s.set_layer_bindings(high, vec![binding(&[a], "single", 5)]);
    s.set_layer_priority(high, 10);
    s.apply_trigger(a, true);
    s.apply_trigger(side, true);
    assert!(s.is_layer_action_active(low, "other"));
    assert!(!s.is_layer_action_active(high, "single"));
    s.apply_trigger(side, false);
    assert!(!s.is_layer_action_active(high, "single"));
  }

  #[test]
  fn independent_channels_rebinding_and_boundaries_preserve_action_lifetimes() {
    let mut s = ActionService::new();
    let a = InputTrigger::Key(Key::A);
    let b = InputTrigger::Key(Key::B);
    let one = s.create_layer(0, Transparent);
    let two = s.create_layer(1, Transparent);
    let first = binding(&[a], "same", 0);
    s.set_bindings(ActionScope::Page, vec![first.clone()]);
    s.set_layer_bindings(one, vec![first.clone()]);
    s.set_layer_bindings(two, vec![binding(&[b], "same", 1)]);
    s.apply_trigger(a, true);
    s.apply_trigger(b, true);
    assert!(!s.set_layer_bindings(one, vec![first]));
    s.advance_held();
    assert_eq!(s.drain_layer_events().len(), 2);
    assert_eq!(s.events().len(), 1);
    s.begin_frame();
    s.advance_held();
    s.advance_held();
    assert_eq!(
      s.layer_events()
        .iter()
        .map(|e| (e.layer, e.state))
        .collect::<Vec<_>>(),
      [(two, KeyState::Held), (one, KeyState::Held)]
    );
    s.clear_pending_layer_events();
    assert_eq!(s.events().len(), 1);
    s.set_layer_bindings(one, vec![binding(&[a], "new", 0)]);
    assert_eq!(s.layer_events()[0].state, KeyState::Released);
    assert!(s.is_layer_action_active(two, "same"));
    assert!(s.is_action_active(ActionScope::Page, "same"));
    s.clear_pending();
    assert!(s.layer_events().is_empty() && s.events().is_empty());
    s.remove_layer(two);
    assert_eq!(s.layer_events()[0].layer, two);
    assert_eq!(s.layer_events()[0].state, KeyState::Released);
    assert!(!s.is_layer_action_active(one, "new"));
    for boundary in [
      ActionService::on_focus_lost,
      ActionService::on_backend_generation_changed,
    ] {
      s.on_trigger_released_while_unfocused(a);
      s.apply_trigger(a, true);
      assert!(s.is_layer_action_active(one, "new"));
      boundary(&mut s);
      assert_eq!(s.layer_events().last().unwrap().state, KeyState::Released);
      s.apply_trigger(a, true);
      assert!(!s.is_layer_action_active(one, "new"));
    }
  }

  #[test]
  fn action_details_report_whitelisted_bindings_and_current_modifiers() {
    use ActionTransitionReason::Input;

    let mut actions = ActionService::new();
    let layer = actions.create_layer(0, ActionMaskPolicy::Transparent);
    let a = InputTrigger::Key(Key::A);
    let ctrl = InputTrigger::Key(Key::LeftCtrl);
    let alt = InputTrigger::Key(Key::LeftAlt);
    let modifiers = ModifiersState {
      ctrl: true,
      alt: true,
      ..Default::default()
    };
    let pattern = TriggerPattern::single(a);
    actions.set_layer_bindings(
      layer,
      vec![binding(&[a], "select", 1), binding(&[a], "activate", 5)],
    );
    actions.begin_frame();
    actions.set_modifiers(modifiers);
    for trigger in [ctrl, alt, a] {
      actions.apply_trigger(trigger, true);
    }
    let assert_details = |events: &[LayeredActionEvent], state, modifiers| {
      assert_eq!(
        events
          .iter()
          .map(|event| event.action.as_str())
          .collect::<Vec<_>>(),
        ["activate", "select"]
      );
      for event in events {
        assert_eq!(
          (
            event.layer,
            event.state,
            event.pattern,
            event.modifiers,
            event.reason
          ),
          (layer, state, pattern, modifiers, Input)
        );
      }
    };
    assert_details(actions.layer_events(), KeyState::Pressed, modifiers);

    actions.begin_frame();
    actions.advance_held();
    assert_details(actions.layer_events(), KeyState::Held, modifiers);
    actions.clear_pending_layer_events();
    actions.set_modifiers(ModifiersState::default());
    for trigger in [ctrl, alt, a] {
      actions.apply_trigger(trigger, false);
    }
    assert_details(
      actions.layer_events(),
      KeyState::Released,
      ModifiersState::default(),
    );
  }

  #[test]
  fn action_release_reasons_distinguish_each_boundary() {
    use ActionMaskPolicy::{Opaque, Transparent};
    use ActionTransitionReason::*;

    let key = InputTrigger::Key(Key::A);
    let bound = binding(&[key], "run", 1);
    let modifiers = ModifiersState {
      shift: true,
      ..Default::default()
    };
    let mut actions = ActionService::new();
    for (boundary, reason) in [
      ("input", Input),
      ("focus", FocusLost),
      ("backend", FocusLost),
      ("mask", Occluded),
      ("bindings", Rebound),
      ("clear", Rebound),
      ("disabled", Disabled),
      ("region", Occluded),
      ("remove", LayerRemoved),
    ] {
      let layer = actions.create_layer(0, Transparent);
      actions.set_layer_bindings(layer, vec![bound.clone()]);
      actions.apply_trigger(key, true);
      actions.clear_pending_layer_events();
      actions.set_modifiers(modifiers);
      match boundary {
        "input" => actions.apply_trigger(key, false),
        "focus" => actions.on_focus_lost(),
        "backend" => actions.on_backend_generation_changed(),
        "mask" => {
          let modal = actions.create_layer(1, Opaque);
          assert!(actions.remove_layer(modal));
        }
        "bindings" => assert!(actions.set_layer_bindings(layer, vec![binding(&[key], "walk", 1)])),
        "clear" => assert!(actions.clear_layer(layer)),
        "disabled" => assert!(actions.set_layer_enabled(layer, false)),
        "region" => assert!(actions.set_layer_enabled_with_reason(layer, false, Occluded)),
        "remove" => assert!(actions.remove_layer(layer)),
        _ => unreachable!(),
      }
      let [event] = actions.layer_events() else {
        panic!("expected one release for {boundary}")
      };
      assert_eq!(event.layer, layer);
      assert_eq!(event.state, KeyState::Released);
      assert_eq!(event.reason, reason);
      assert_eq!(event.pattern, bound.pattern);
      assert_eq!(event.modifiers, modifiers);
      assert_eq!(event.action, "run");
      actions.remove_layer(layer);
      actions.apply_trigger(key, false);
      actions.set_modifiers(ModifiersState::default());
    }
  }

  #[test]
  fn bump_reassigns_same_priority_input_and_masking_without_crossing_higher_layers() {
    use ActionMaskPolicy::{Opaque, Transparent};
    let mut actions = ActionService::new();
    let high = actions.create_layer(2, Transparent);
    let left = actions.create_layer(1, Transparent);
    let right = actions.create_layer(1, Transparent);
    let a = InputTrigger::Key(Key::A);
    let b = InputTrigger::Key(Key::B);
    actions.set_layer_bindings(high, vec![binding(&[b], "high", 0)]);
    for layer in [left, right] {
      actions.set_layer_bindings(
        layer,
        vec![binding(&[a], "local", 0), binding(&[b], "local_b", 0)],
      );
    }
    actions.apply_trigger(a, true);
    assert_eq!(actions.layer_events()[0].layer, right);
    actions.clear_pending_layer_events();
    assert!(actions.bump_layer_order(left));
    assert_eq!(actions.layer_priority(left), Some(1));
    assert_eq!(
      actions
        .layer_events()
        .iter()
        .map(|event| (event.layer, event.state))
        .collect::<Vec<_>>(),
      [(right, KeyState::Released), (left, KeyState::Pressed)]
    );
    actions.apply_trigger(b, true);
    assert_eq!(actions.layer_events().last().unwrap().layer, high);
    assert!(actions.set_layer_mask_policy(right, Opaque));
    assert!(!actions.is_layer_masked(left));
    actions.clear_pending_layer_events();
    assert!(actions.bump_layer_order(right));
    assert!(actions.is_layer_masked(left));
    assert_eq!(
      actions
        .layer_events()
        .iter()
        .map(|event| (event.layer, event.state, event.reason))
        .collect::<Vec<_>>(),
      [
        (left, KeyState::Released, ActionTransitionReason::Occluded),
        (right, KeyState::Pressed, ActionTransitionReason::Input),
      ]
    );
    assert!(actions.is_layer_action_active(high, "high"));
    assert!(!actions.bump_layer_order(ActionLayerId(u64::MAX)));
  }

  #[test]
  fn pointer_eligibility_routes_primary_presses_and_keeps_the_drag_until_release() {
    let mut actions = ActionService::new();
    let right = actions.create_layer(0, ActionMaskPolicy::Transparent);
    let left = actions.create_layer(0, ActionMaskPolicy::Transparent);
    assert!(actions.is_layer_pointer_eligible(left));
    assert!(actions.set_layer_pointer_eligible(left, false));
    let unknown = ActionLayerId(u64::MAX);
    assert!(!actions.set_layer_pointer_eligible(unknown, true));
    assert!(!actions.is_layer_pointer_eligible(unknown));

    let ctrl = InputTrigger::Key(Key::LeftCtrl);
    let key = InputTrigger::Key(Key::A);
    let click = InputTrigger::Mouse(MouseButton::Left);
    let middle = InputTrigger::Mouse(MouseButton::Middle);
    let secondary = InputTrigger::Mouse(MouseButton::Right);
    let mut left_bindings = vec![
      binding(&[click], "left_click", 1),
      binding(&[ctrl, middle], "left_combo", 1),
      binding(&[secondary], "left_secondary", 1),
      binding(&[key], "key", 1),
    ];
    for button in [
      MouseButton::Back,
      MouseButton::Forward,
      MouseButton::Extra(7),
    ] {
      left_bindings.push(binding(&[InputTrigger::Mouse(button)], "side", 1));
    }
    actions.set_layer_bindings(left, left_bindings);
    actions.set_layer_bindings(right, vec![binding(&[click], "drag", 1)]);

    for trigger in [ctrl, middle, secondary, click] {
      actions.apply_trigger(trigger, true);
    }
    assert_eq!(actions.layer_events().len(), 1);
    assert_eq!(actions.layer_events()[0].layer, right);
    assert_eq!(actions.layer_events()[0].action, "drag");
    actions.apply_trigger(key, true);
    assert!(actions.is_layer_action_active(left, "key"));
    for button in [
      MouseButton::Back,
      MouseButton::Forward,
      MouseButton::Extra(7),
    ] {
      let side = InputTrigger::Mouse(button);
      actions.apply_trigger(side, true);
      assert!(actions.is_layer_action_active(left, "side"));
      actions.apply_trigger(side, false);
    }
    actions.apply_trigger(key, false);

    assert!(actions.set_layer_pointer_eligible(right, false));
    assert!(actions.set_layer_pointer_eligible(left, true));
    actions.begin_frame();
    actions.apply_trigger(key, true);
    actions.advance_held();
    assert!(!actions.is_layer_action_active(left, "left_click"));
    assert!(!actions.is_layer_action_active(left, "left_combo"));
    assert!(!actions.is_layer_action_active(left, "left_secondary"));
    assert!(
      actions
        .layer_events()
        .iter()
        .any(|event| event.layer == right && event.state == KeyState::Held)
    );
    actions.apply_trigger(click, false);
    let release = actions.layer_events().last().unwrap();
    assert_eq!(
      (release.layer, release.state, release.pattern),
      (right, KeyState::Released, TriggerPattern::single(click))
    );
    actions.apply_trigger(click, true);
    assert!(actions.is_layer_action_active(left, "left_click"));
    assert!(!actions.is_layer_action_active(right, "drag"));
  }

  #[test]
  fn binding_order_and_duplicate_action_winners_are_stable() {
    let mut s = ActionService::new();
    let id = s.create_layer(1, Transparent);
    let a = InputTrigger::Key(Key::A);
    let b = InputTrigger::Key(Key::B);
    let c = InputTrigger::Key(Key::C);
    s.set_layer_bindings(
      id,
      vec![
        binding(&[a], "first", 1),
        binding(&[a], "second", 1),
        binding(&[a], "third", 2),
        binding(&[b, c], "pair", 1),
        binding(&[b, c], "first", 1),
      ],
    );
    for key in [a, b, c] {
      s.apply_trigger(key, true);
    }
    assert_eq!(s.layer_events().len(), 4);
    s.begin_frame();
    s.advance_held();
    assert_eq!(
      s.layer_events()
        .iter()
        .map(|e| e.action.as_str())
        .collect::<Vec<_>>(),
      ["third", "pair", "first", "second"]
    );
  }
}
