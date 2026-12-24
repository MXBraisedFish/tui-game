//! Dynamic action layers in descending priority and recency order.

use super::*;
use std::cmp::Reverse;

#[derive(Default)]
pub(super) struct Layers {
  last_id: u64,
  last_order_seq: u64,
  modifiers: ModifiersState,
  ordered: Vec<Layer>,
  suppressed: HashSet<TriggerPattern>,
  events: Vec<LayeredActionEvent>,
}

struct Layer {
  id: ActionLayerId,
  priority: i32,
  order_seq: u64,
  policy: ActionMaskPolicy,
  enabled: bool,
  masked: bool,
  pointer_eligible: bool,
  blocked: HashSet<InputTrigger>,
  bindings: Vec<ActionBinding>,
  // Keep winning bindings in dispatch order, one per action.
  active: Vec<Winner>,
}

struct Winner {
  binding: usize,
  pressed_frame: u64,
  held: bool,
}

impl Layer {
  fn event(
    &self,
    index: usize,
    state: KeyState,
    modifiers: ModifiersState,
    reason: ActionTransitionReason,
  ) -> LayeredActionEvent {
    let binding = &self.bindings[index];
    LayeredActionEvent {
      layer: self.id,
      priority: self.priority,
      action: binding.action.clone(),
      state,
      event_type: binding.pattern.device_kind(),
      pattern: binding.pattern,
      modifiers,
      reason,
    }
  }

  fn close(
    &mut self,
    events: &mut Vec<LayeredActionEvent>,
    modifiers: ModifiersState,
    reason: ActionTransitionReason,
  ) {
    for winner in &self.active {
      events.push(self.event(winner.binding, KeyState::Released, modifiers, reason));
    }
    self.active.clear();
  }
}

impl Layers {
  fn next_order_seq(&mut self) -> u64 {
    self.last_order_seq = self
      .last_order_seq
      .checked_add(1)
      .expect("action layer order exhausted");
    self.last_order_seq
  }

  fn get(&self, id: ActionLayerId) -> Option<&Layer> {
    self.ordered.iter().find(|layer| layer.id == id)
  }

  fn refresh(&mut self, held: &HashSet<InputTrigger>, frame: u64) {
    self
      .ordered
      .sort_unstable_by_key(|layer| Reverse((layer.priority, layer.order_seq)));
    let mut covered = false;
    for layer in &mut self.ordered {
      let masked = layer.enabled && covered;
      if layer.masked != masked {
        layer.masked = masked;
        layer.blocked.extend(held);
      }
      covered |= layer.enabled && layer.policy == ActionMaskPolicy::Opaque;
    }
    self.resolve(held, frame);
  }

  pub(super) fn resolve(&mut self, held: &HashSet<InputTrigger>, frame: u64) {
    if self.ordered.is_empty() {
      return;
    }
    let mut candidates = Vec::new();
    let mut owners = HashMap::new();
    for (rank, layer) in self.ordered.iter().enumerate() {
      if !layer.enabled || layer.masked {
        continue;
      }
      for (index, binding) in layer.bindings.iter().enumerate() {
        let pattern = binding.pattern;
        if !layer.pointer_eligible
          && pattern.has_primary_mouse_button()
          && !layer.active.iter().any(|winner| winner.binding == index)
        {
          continue;
        }
        if !self.suppressed.contains(&pattern)
          && pattern
            .as_slice()
            .iter()
            .all(|key| held.contains(key) && !layer.blocked.contains(key))
          && *owners.entry(pattern).or_insert(rank) == rank
        {
          candidates.push((rank, binding, index));
        }
      }
    }
    suppress_subsets(&mut candidates, &mut self.suppressed);
    candidates.sort_unstable_by_key(|(rank, binding, index)| {
      (
        *rank,
        Reverse(binding.priority),
        Reverse(binding.pattern.len()),
        *index,
      )
    });
    let mut winners = vec![Vec::new(); self.ordered.len()];
    let mut seen = HashSet::new();
    for (rank, binding, index) in candidates {
      if seen.insert((rank, binding.action.as_str())) {
        winners[rank].push(index);
      }
    }
    // Close all displaced actions before announcing any replacement.
    let mut opening = Vec::new();
    for (layer, indices) in self.ordered.iter_mut().zip(winners) {
      let mut next = Vec::new();
      for index in indices {
        let name = &layer.bindings[index].action;
        if let Some(pos) = layer
          .active
          .iter()
          .position(|w| &layer.bindings[w.binding].action == name)
        {
          let mut winner = layer.active.remove(pos);
          winner.binding = index;
          next.push(winner);
        } else {
          opening.push(layer.event(
            index,
            KeyState::Pressed,
            self.modifiers,
            ActionTransitionReason::Input,
          ));
          next.push(Winner {
            binding: index,
            pressed_frame: frame,
            held: false,
          });
        }
      }
      let reason = if layer.masked {
        ActionTransitionReason::Occluded
      } else {
        ActionTransitionReason::Input
      };
      layer.close(&mut self.events, self.modifiers, reason);
      layer.active = next;
    }
    self.events.extend(opening);
  }

  pub(super) fn on_press(&mut self, trigger: InputTrigger) {
    if TriggerPattern::single(trigger).has_primary_mouse_button() {
      for layer in &mut self.ordered {
        if !layer.pointer_eligible {
          // Crossing a viewport boundary cannot admit a press that began elsewhere.
          layer.blocked.insert(trigger);
        }
      }
    }
  }

  pub(super) fn release(&mut self, trigger: InputTrigger) {
    for layer in &mut self.ordered {
      layer.blocked.remove(&trigger);
    }
    self.suppressed.retain(|pattern| !pattern.contains(trigger));
  }

  pub(super) fn reset(&mut self, held: &HashSet<InputTrigger>) {
    for layer in &mut self.ordered {
      layer.close(
        &mut self.events,
        self.modifiers,
        ActionTransitionReason::FocusLost,
      );
      layer.blocked.extend(held);
    }
    self.suppressed.clear();
  }

  pub(super) fn advance(&mut self, frame: u64) {
    for layer in &mut self.ordered {
      for index in 0..layer.active.len() {
        let winner = &mut layer.active[index];
        if !winner.held && winner.pressed_frame != frame {
          winner.held = true;
          let binding = winner.binding;
          self.events.push(layer.event(
            binding,
            KeyState::Held,
            self.modifiers,
            ActionTransitionReason::Input,
          ));
        }
      }
    }
  }
}

impl ActionService {
  /// Set the modifier snapshot attached to subsequent dynamic action events.
  ///
  /// Supply the snapshot before applying the corresponding input transition. Matching uses
  /// registered triggers, so extra modifiers in this snapshot do not filter bindings.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_action::{ActionService, ModifiersState};
  /// let mut actions = ActionService::new();
  /// assert!(actions.modifiers().is_empty());
  /// actions.set_modifiers(ModifiersState { ctrl: true, ..Default::default() });
  /// assert!(actions.modifiers().ctrl);
  /// ```
  pub fn set_modifiers(&mut self, modifiers: ModifiersState) {
    self.layers.modifiers = modifiers;
  }

  /// Return the modifier snapshot used by the dynamic action stream.
  pub fn modifiers(&self) -> ModifiersState {
    self.layers.modifiers
  }

  /// Register an enabled layer, resolving higher priorities and later ties first.
  ///
  /// The first enabled opaque layer hides all layers below it. Among visible layers,
  /// strict supersets preempt subsets and the highest matching layer owns each identical
  /// pattern. Bindings in that layer may trigger multiple distinct actions.
  ///
  /// # Panics
  ///
  /// Panic if the registration identifiers or ordering sequence are exhausted.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_action::{ActionService,ActionMaskPolicy::*};
  /// let mut actions=ActionService::new();
  /// let page=actions.create_layer(0,Transparent);
  /// let overlay=actions.create_layer(0,Opaque);
  /// assert!(actions.is_layer_masked(page));
  /// assert!(actions.set_layer_priority(page,1));
  /// assert_eq!(actions.layer_priority(page),Some(1));
  /// assert!(!actions.is_layer_masked(page));
  /// assert_eq!(actions.layer_mask_policy(overlay),Some(Opaque));
  /// assert!(actions.set_layer_mask_policy(overlay,Transparent));
  /// assert!(actions.set_layer_enabled(page,false));
  /// assert!(!actions.is_layer_enabled(page));
  /// assert!(actions.remove_layer(page));
  /// assert_eq!(actions.layer_priority(page),None);
  /// ```
  pub fn create_layer(&mut self, priority: i32, mask_policy: ActionMaskPolicy) -> ActionLayerId {
    let layers = &mut self.layers;
    layers.last_id = layers
      .last_id
      .checked_add(1)
      .expect("action layer identifiers exhausted");
    let id = ActionLayerId(layers.last_id);
    let order_seq = layers.next_order_seq();
    layers.ordered.push(Layer {
      id,
      priority,
      order_seq,
      policy: mask_policy,
      enabled: true,
      masked: false,
      pointer_eligible: true,
      blocked: self.held.clone(),
      bindings: Vec::new(),
      active: Vec::new(),
    });
    layers.refresh(&self.held, self.frame);
    id
  }

  /// Release active actions and remove the layer. Return false for an unknown identifier.
  pub fn remove_layer(&mut self, id: ActionLayerId) -> bool {
    let layers = &mut self.layers;
    let Some(index) = layers.ordered.iter().position(|layer| layer.id == id) else {
      return false;
    };
    layers.ordered.remove(index).close(
      &mut layers.events,
      layers.modifiers,
      ActionTransitionReason::LayerRemoved,
    );
    layers.refresh(&self.held, self.frame);
    true
  }

  /// Replace bindings and block currently held triggers only in this layer.
  /// Return false for an unknown layer or unchanged bindings.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_action::{ActionService,ActionMaskPolicy,ActionBinding,TriggerPattern,parse_trigger_token,KeyState};
  /// let mut actions=ActionService::new();
  /// let id=actions.create_layer(0,ActionMaskPolicy::Transparent);
  /// let key=parse_trigger_token("a").unwrap();
  /// let jump=ActionBinding{pattern:TriggerPattern::single(key),action:"jump".into(),priority:0};
  /// assert!(actions.set_layer_bindings(id,vec![jump]));
  /// assert_eq!(actions.layer_bindings(id).unwrap().len(),1);
  /// actions.apply_trigger(key,true);
  /// assert!(actions.is_layer_action_active(id,"jump"));
  /// assert_eq!(actions.layer_events()[0].state,KeyState::Pressed);
  /// actions.clear_pending_layer_events();
  /// assert!(actions.clear_layer(id));
  /// let release = &actions.drain_layer_events()[0];
  /// assert_eq!(release.state, KeyState::Released);
  /// assert_eq!(release.reason, tg_service_action::ActionTransitionReason::Rebound);
  /// assert!(actions.layer_events().is_empty());
  /// ```
  pub fn set_layer_bindings(&mut self, id: ActionLayerId, bindings: Vec<ActionBinding>) -> bool {
    let layers = &mut self.layers;
    let Some(layer) = layers.ordered.iter_mut().find(|layer| layer.id == id) else {
      return false;
    };
    if layer.bindings == bindings {
      return false;
    }
    layer.close(
      &mut layers.events,
      layers.modifiers,
      ActionTransitionReason::Rebound,
    );
    layer.blocked.extend(&self.held);
    layer.bindings = bindings;
    true
  }

  /// Remove all bindings without changing opacity. Return whether bindings changed.
  pub fn clear_layer(&mut self, id: ActionLayerId) -> bool {
    self.set_layer_bindings(id, Vec::new())
  }

  /// Return registered bindings in their original order, or None for an unknown layer.
  pub fn layer_bindings(&self, id: ActionLayerId) -> Option<&[ActionBinding]> {
    Some(&self.layers.get(id)?.bindings)
  }

  /// Change priority and immediately arbitrate visible patterns.
  /// Return false for an unknown layer or an unchanged value.
  pub fn set_layer_priority(&mut self, id: ActionLayerId, priority: i32) -> bool {
    let layers = &mut self.layers;
    let Some(layer) = layers.ordered.iter_mut().find(|layer| layer.id == id) else {
      return false;
    };
    if layer.priority == priority {
      return false;
    }
    layer.priority = priority;

    layers.refresh(&self.held, self.frame);
    true
  }
  /// Return the layer priority, or None for an unknown identifier.
  pub fn layer_priority(&self, id: ActionLayerId) -> Option<i32> {
    Some(self.layers.get(id)?.priority)
  }

  /// Move a layer to the front of its current priority and arbitrate immediately.
  ///
  /// Return false for an unknown layer.
  ///
  /// # Panics
  ///
  /// Panic if the 64-bit ordering sequence is exhausted.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_action::{ActionMaskPolicy, ActionService};
  /// let mut actions = ActionService::new();
  /// let older = actions.create_layer(1, ActionMaskPolicy::Opaque);
  /// let newer = actions.create_layer(1, ActionMaskPolicy::Opaque);
  /// assert!(actions.is_layer_masked(older));
  /// assert!(actions.bump_layer_order(older));
  /// assert!(actions.is_layer_masked(newer));
  /// assert_eq!(actions.layer_priority(older), Some(1));
  /// ```
  pub fn bump_layer_order(&mut self, id: ActionLayerId) -> bool {
    let layers = &mut self.layers;
    let Some(index) = layers.ordered.iter().position(|layer| layer.id == id) else {
      return false;
    };
    layers.ordered[index].order_seq = layers.next_order_seq();
    layers.refresh(&self.held, self.frame);
    true
  }

  /// Toggle participation and block held triggers until release.
  /// Return false for an unknown layer or an unchanged value.
  pub fn set_layer_enabled(&mut self, id: ActionLayerId, enabled: bool) -> bool {
    self.set_layer_enabled_with_reason(id, enabled, ActionTransitionReason::Disabled)
  }

  /// Toggle participation and label the releases caused by disabling this layer.
  ///
  /// Return false for an unknown layer or an unchanged value. Block held triggers until
  /// release on either transition. Other layers masked by this change emit `Occluded`.
  ///
  /// # Arguments
  ///
  /// * `id` - The layer whose participation changes.
  /// * `enabled` - Whether the layer should participate.
  /// * `reason` - The reason attached to releases emitted by disabling this layer.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_action::{ActionMaskPolicy, ActionService, ActionTransitionReason};
  /// let mut actions = ActionService::new();
  /// let id = actions.create_layer(0, ActionMaskPolicy::Transparent);
  /// assert!(actions.set_layer_enabled_with_reason(id, false, ActionTransitionReason::Occluded));
  /// assert!(!actions.is_layer_enabled(id));
  /// ```
  pub fn set_layer_enabled_with_reason(
    &mut self,
    id: ActionLayerId,
    enabled: bool,
    reason: ActionTransitionReason,
  ) -> bool {
    let layers = &mut self.layers;
    let Some(layer) = layers.ordered.iter_mut().find(|layer| layer.id == id) else {
      return false;
    };
    if layer.enabled == enabled {
      return false;
    }
    layer.enabled = enabled;
    layer.blocked.extend(&self.held);
    if !enabled {
      layer.close(&mut layers.events, layers.modifiers, reason);
    }
    layers.refresh(&self.held, self.frame);
    true
  }

  /// Set whether the layer can start a binding containing a primary mouse button.
  ///
  /// Eligibility defaults to true. Changes preserve active bindings, and a press that
  /// starts while ineligible stays blocked until release. Return false for an unknown
  /// layer or an unchanged value.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_action::{ActionMaskPolicy, ActionService};
  /// let mut actions = ActionService::new();
  /// let id = actions.create_layer(0, ActionMaskPolicy::Transparent);
  /// assert!(actions.is_layer_pointer_eligible(id));
  /// assert!(actions.set_layer_pointer_eligible(id, false));
  /// assert!(!actions.is_layer_pointer_eligible(id));
  /// ```
  pub fn set_layer_pointer_eligible(&mut self, id: ActionLayerId, eligible: bool) -> bool {
    let Some(layer) = self.layers.ordered.iter_mut().find(|layer| layer.id == id) else {
      return false;
    };
    if layer.pointer_eligible == eligible {
      return false;
    }
    layer.pointer_eligible = eligible;
    true
  }

  /// Return whether the layer exists and can start primary mouse bindings.
  pub fn is_layer_pointer_eligible(&self, id: ActionLayerId) -> bool {
    self
      .layers
      .get(id)
      .is_some_and(|layer| layer.pointer_eligible)
  }

  /// Change opacity and immediately recompute visibility.
  /// Return false for an unknown layer or an unchanged value.
  pub fn set_layer_mask_policy(&mut self, id: ActionLayerId, policy: ActionMaskPolicy) -> bool {
    let layers = &mut self.layers;
    let Some(layer) = layers.ordered.iter_mut().find(|layer| layer.id == id) else {
      return false;
    };
    if layer.policy == policy {
      return false;
    }
    layer.policy = policy;

    layers.refresh(&self.held, self.frame);
    true
  }
  /// Return the layer policy, or None for an unknown identifier.
  pub fn layer_mask_policy(&self, id: ActionLayerId) -> Option<ActionMaskPolicy> {
    Some(self.layers.get(id)?.policy)
  }

  /// Return whether the layer exists and is enabled.
  pub fn is_layer_enabled(&self, id: ActionLayerId) -> bool {
    self.layers.get(id).is_some_and(|layer| layer.enabled)
  }

  /// Return whether an enabled layer is hidden by a higher opaque layer.
  pub fn is_layer_masked(&self, id: ActionLayerId) -> bool {
    self.layers.get(id).is_some_and(|layer| layer.masked)
  }

  /// Return whether the named action is pressed or held in this layer.
  pub fn is_layer_action_active(&self, id: ActionLayerId, action: &str) -> bool {
    self.layers.get(id).is_some_and(|layer| {
      layer
        .active
        .iter()
        .any(|winner| layer.bindings[winner.binding].action == action)
    })
  }

  /// Borrow dynamic events in dispatch order.
  pub fn layer_events(&self) -> &[LayeredActionEvent] {
    &self.layers.events
  }

  /// Take pending dynamic events without draining fixed scopes.
  pub fn drain_layer_events(&mut self) -> Vec<LayeredActionEvent> {
    std::mem::take(&mut self.layers.events)
  }

  /// Discard dynamic events without affecting active actions or fixed scopes.
  pub fn clear_pending_layer_events(&mut self) {
    self.layers.events.clear();
  }
}
