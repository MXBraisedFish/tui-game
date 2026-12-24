//! Device-independent action triggers and normalized combinations.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use crate::action_map::{ActionMapEntry, ActionMapTranslateError};
use crate::key_token::{display_key_token, key_token, parse_key_token};
use crate::{EventSeq, InputEventType, Key, KeyState, ModifiersState, MouseButton};

/// A keyboard or pointer button trigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum InputTrigger {
  /// A portable keyboard key.
  Key(Key),
  /// A pointer button.
  Mouse(MouseButton),
}

/// A keyboard or pointer button transition supplied to action matching.
///
/// # Fields
///
/// * `trigger` - The keyboard or pointer trigger that changed state.
/// * `pressed` - Whether the trigger is now pressed.
///
/// # Examples
///
/// ```rust
/// use tg_core_input::{InputTrigger, Key, TriggerTransition};
///
/// let edge = TriggerTransition {
///   trigger: InputTrigger::Key(Key::Space),
///   pressed: true,
/// };
/// assert!(edge.pressed);
/// assert_eq!(edge.trigger, InputTrigger::Key(Key::Space));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TriggerTransition {
  /// The keyboard or pointer trigger that changed state.
  pub trigger: InputTrigger,
  /// Whether the trigger is now pressed.
  pub pressed: bool,
}

/// A trigger transition with its original sequence and input routing context.
///
/// # Fields
///
/// * `seq` - The source event sequence.
/// * `trigger` - The key or button that changed.
/// * `pressed` - Whether the trigger became pressed.
/// * `modifiers` - The effective modifiers at this edge.
/// * `pointer_position` - The last known physical pointer cell at this edge.
///
/// # Examples
///
/// ```rust
/// use tg_core_input::{EventSeq, InputTrigger, ModifiersState, MouseButton, TriggerEdge};
/// let edge = TriggerEdge {
///   seq: EventSeq(12),
///   trigger: InputTrigger::Mouse(MouseButton::Left),
///   pressed: true,
///   modifiers: ModifiersState::default(),
///   pointer_position: Some((40, 2)),
/// };
/// assert!(edge.pressed);
/// assert_eq!(edge.pointer_position, Some((40, 2)));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TriggerEdge {
  /// The source event sequence.
  pub seq: EventSeq,
  /// The key or button that changed.
  pub trigger: InputTrigger,
  /// Whether the trigger became pressed.
  pub pressed: bool,
  /// The effective modifiers at this edge.
  pub modifiers: ModifiersState,
  /// The last known physical pointer cell at this edge.
  pub pointer_position: Option<(u16, u16)>,
}

/// Reject an invalid trigger combination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerPatternError {
  /// A pattern must contain at least one trigger.
  Empty,
  /// A pattern may contain at most three triggers.
  TooMany,
  /// A trigger occurs more than once in a pattern.
  Duplicate,
}

/// A sorted combination of one to three distinct input triggers.
///
/// Triggers are stored inline and sorted in canonical order.
///
/// # Examples
///
///     use tg_core_input::{InputTrigger, Key, MouseButton, TriggerPattern};
///     let pattern = TriggerPattern::pair(
///       InputTrigger::Key(Key::LeftCtrl), InputTrigger::Mouse(MouseButton::Back)
///     ).expect("distinct triggers");
///     assert!(pattern.is_combo());
///     assert!(pattern.contains(InputTrigger::Mouse(MouseButton::Back)));
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TriggerPattern {
  triggers: [InputTrigger; 3],
  len: u8,
}

impl TriggerPattern {
  /// Create a pattern containing one trigger.
  pub fn single(trigger: InputTrigger) -> Self {
    Self {
      triggers: [trigger; 3],
      len: 1,
    }
  }

  /// Create a pattern containing two distinct triggers.
  ///
  /// # Errors
  ///
  /// Return Duplicate when both triggers are equal.
  pub fn pair(first: InputTrigger, second: InputTrigger) -> Result<Self, TriggerPatternError> {
    Self::from_triggers(&[first, second])
  }

  /// Create a pattern containing three distinct triggers.
  ///
  /// # Errors
  ///
  /// Return Duplicate when any two triggers are equal.
  pub fn triple(
    first: InputTrigger,
    second: InputTrigger,
    third: InputTrigger,
  ) -> Result<Self, TriggerPatternError> {
    Self::from_triggers(&[first, second, third])
  }

  /// Create a pattern from one to three distinct triggers and sort them canonically.
  ///
  /// # Errors
  ///
  /// Return Empty for no triggers, TooMany for more than three, or Duplicate for a repeated trigger.
  pub fn from_triggers(triggers: &[InputTrigger]) -> Result<Self, TriggerPatternError> {
    if triggers.is_empty() {
      return Err(TriggerPatternError::Empty);
    }
    if triggers.len() > 3 {
      return Err(TriggerPatternError::TooMany);
    }
    let mut sorted = [triggers[0]; 3];
    sorted[..triggers.len()].copy_from_slice(triggers);
    sorted[..triggers.len()].sort_unstable();
    if sorted[..triggers.len()]
      .windows(2)
      .any(|pair| pair[0] == pair[1])
    {
      return Err(TriggerPatternError::Duplicate);
    }
    // Derived equality and hashing also read the unused slots.
    if triggers.len() == 2 {
      sorted[2] = sorted[0];
    }
    Ok(Self {
      triggers: sorted,
      len: triggers.len() as u8,
    })
  }

  /// Return the number of triggers in this pattern.
  pub fn len(self) -> usize {
    self.len as usize
  }

  /// Return whether the pattern contains no triggers.
  pub fn is_empty(self) -> bool {
    self.len == 0
  }

  /// Return the canonically sorted triggers.
  pub fn as_slice(&self) -> &[InputTrigger] {
    &self.triggers[..self.len as usize]
  }

  /// Return whether this pattern contains more than one trigger.
  pub fn is_combo(self) -> bool {
    self.len > 1
  }

  /// Return whether this pattern includes the supplied trigger.
  pub fn contains(self, trigger: InputTrigger) -> bool {
    self.as_slice().contains(&trigger)
  }

  /// Return whether the pattern contains the left, middle, or right mouse button.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_input::{InputTrigger, Key, MouseButton, TriggerPattern};
  /// let ctrl = InputTrigger::Key(Key::LeftCtrl);
  /// let click = TriggerPattern::pair(ctrl, InputTrigger::Mouse(MouseButton::Left)).unwrap();
  /// assert!(click.has_primary_mouse_button());
  /// assert!(!TriggerPattern::single(InputTrigger::Mouse(MouseButton::Back)).has_primary_mouse_button());
  /// ```
  pub fn has_primary_mouse_button(self) -> bool {
    self.as_slice().iter().any(|trigger| {
      matches!(
        trigger,
        InputTrigger::Mouse(MouseButton::Left | MouseButton::Middle | MouseButton::Right)
      )
    })
  }

  /// Return whether every trigger in this pattern occurs in other.
  pub fn is_subset_of(self, other: Self) -> bool {
    self
      .as_slice()
      .iter()
      .all(|trigger| other.contains(*trigger))
  }

  /// Classify this pattern by the devices it contains.
  pub fn device_kind(self) -> InputEventType {
    let keyboard = self
      .as_slice()
      .iter()
      .any(|trigger| matches!(trigger, InputTrigger::Key(_)));
    let pointer = self
      .as_slice()
      .iter()
      .any(|trigger| matches!(trigger, InputTrigger::Mouse(_)));
    match (keyboard, pointer) {
      (true, false) => InputEventType::Keyboard,
      (false, true) => InputEventType::Pointer,
      (true, true) => InputEventType::Mixed,
      (false, false) => unreachable!("valid trigger patterns are nonempty"),
    }
  }
}

/// Parse a keyboard or mouse trigger token, ignoring ASCII case and outer whitespace.
///
/// # Examples
///
///     use tg_core_input::{InputTrigger, MouseButton, parse_trigger_token};
///     assert_eq!(parse_trigger_token("mouse4"), Some(InputTrigger::Mouse(MouseButton::Back)));
pub fn parse_trigger_token(token: &str) -> Option<InputTrigger> {
  let normalized = token.trim().to_ascii_lowercase();
  let button = match normalized.as_str() {
    "mouse_left" => Some(MouseButton::Left),
    "mouse_middle" => Some(MouseButton::Middle),
    "mouse_right" => Some(MouseButton::Right),
    "mouse_back" | "xbutton1" | "mouse4" => Some(MouseButton::Back),
    "mouse_forward" | "xbutton2" | "mouse5" => Some(MouseButton::Forward),
    _ => normalized
      .strip_prefix("mouse_extra_")
      .and_then(|number| number.parse::<u8>().ok())
      .map(MouseButton::Extra),
  };
  button
    .map(InputTrigger::Mouse)
    .or_else(|| parse_key_token(&normalized).map(InputTrigger::Key))
}

/// Return the canonical persisted token for a valid keyboard or mouse trigger token.
pub fn canonical_trigger_token(token: &str) -> Option<String> {
  parse_trigger_token(token).map(trigger_token)
}

/// Return the stable persisted token for a trigger.
pub fn trigger_token(trigger: InputTrigger) -> String {
  match trigger {
    InputTrigger::Key(key) => key_token(key),
    InputTrigger::Mouse(MouseButton::Left) => "mouse_left".into(),
    InputTrigger::Mouse(MouseButton::Middle) => "mouse_middle".into(),
    InputTrigger::Mouse(MouseButton::Right) => "mouse_right".into(),
    InputTrigger::Mouse(MouseButton::Back) => "mouse_back".into(),
    InputTrigger::Mouse(MouseButton::Forward) => "mouse_forward".into(),
    InputTrigger::Mouse(MouseButton::Extra(number)) => format!("mouse_extra_{number}"),
  }
}

/// Return a user-facing label for a trigger.
pub fn display_trigger_token(trigger: InputTrigger) -> String {
  match trigger {
    InputTrigger::Key(key) => display_key_token(key),
    InputTrigger::Mouse(MouseButton::Left) => "Mouse Left".into(),
    InputTrigger::Mouse(MouseButton::Middle) => "Mouse Middle".into(),
    InputTrigger::Mouse(MouseButton::Right) => "Mouse Right".into(),
    InputTrigger::Mouse(MouseButton::Back) => "Mouse Back".into(),
    InputTrigger::Mouse(MouseButton::Forward) => "Mouse Forward".into(),
    InputTrigger::Mouse(MouseButton::Extra(number)) => format!("Mouse {number}"),
  }
}

/// Format alternative trigger combinations, sorting each combination canonically.
pub fn format_trigger_display(patterns: &[Vec<String>]) -> String {
  patterns
    .iter()
    .map(|pattern| {
      let mut triggers: Vec<_> = pattern
        .iter()
        .filter_map(|token| parse_trigger_token(token))
        .collect();
      triggers.sort_unstable();
      let labels: Vec<_> = triggers.into_iter().map(display_trigger_token).collect();
      if labels.is_empty() {
        format!("[{}]", pattern.join(" + "))
      } else {
        format!("[{}]", labels.join(" + "))
      }
    })
    .collect::<Vec<_>>()
    .join("/")
}

/// The lifetime region in which an action binding can run.
///
/// Scope precedence is available through [`ActionScope::precedence`], with system actions
/// outranking overlays and overlays outranking page actions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ActionScope {
  /// Application-wide system actions with highest precedence.
  System,
  /// Actions for the currently active overlay.
  Overlay,
  /// Actions for the current page.
  #[default]
  Page,
}

impl ActionScope {
  /// Return the scope precedence, with system actions ranked above overlays and pages.
  pub const fn precedence(self) -> u8 {
    match self {
      Self::System => 3,
      Self::Overlay => 2,
      Self::Page => 1,
    }
  }
}

impl PartialOrd for ActionScope {
  fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
    Some(self.cmp(other))
  }
}

impl Ord for ActionScope {
  fn cmp(&self, other: &Self) -> Ordering {
    self.precedence().cmp(&other.precedence())
  }
}

/// A normalized trigger combination associated with an action.
///
/// # Fields
///
/// * pattern - The normalized trigger combination.
/// * action - The action identifier.
/// * priority - The nonnegative priority; larger values sort first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionBinding {
  /// The normalized trigger combination.
  pub pattern: TriggerPattern,
  /// The action identifier.
  pub action: String,
  /// The nonnegative priority; larger values sort first.
  pub priority: u64,
}

/// An action state emitted after a binding and scope are resolved.
///
/// # Fields
///
/// * scope - The region that selected this action.
/// * action - The action identifier.
/// * state - The current action transition.
/// * event_type - The devices involved in the matched binding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionEvent {
  /// The region that selected this action.
  pub scope: ActionScope,
  /// The action identifier.
  pub action: String,
  /// The current action transition.
  pub state: KeyState,
  /// The devices involved in the matched binding.
  pub event_type: InputEventType,
}

/// Translate keyboard and pointer declarations into normalized action bindings.
///
/// # Errors
///
/// Return the corresponding ActionMapTranslateError for an empty action, empty pattern,
/// pattern with more than three triggers, repeated trigger, duplicate action binding, or
/// unknown trigger token.
pub fn translate_action_bindings(
  entries: &[ActionMapEntry],
) -> Result<Vec<ActionBinding>, ActionMapTranslateError> {
  let mut bindings = Vec::new();
  let mut registered: HashMap<&str, HashSet<TriggerPattern>> = HashMap::new();
  for (entry_index, entry) in entries.iter().enumerate() {
    if entry.action.trim().is_empty() {
      return Err(ActionMapTranslateError::EmptyAction { index: entry_index });
    }
    for (pattern_index, tokens) in entry.keys.iter().enumerate() {
      if tokens.is_empty() {
        return Err(ActionMapTranslateError::EmptyKeyPattern {
          action: entry.action.clone(),
          index: pattern_index,
        });
      }
      if tokens.len() > 3 {
        return Err(ActionMapTranslateError::TooManyKeys {
          action: entry.action.clone(),
          index: pattern_index,
          count: tokens.len(),
        });
      }
      let triggers = tokens
        .iter()
        .map(|token| {
          parse_trigger_token(token).ok_or_else(|| ActionMapTranslateError::UnknownKeyToken {
            action: entry.action.clone(),
            token: token.clone(),
          })
        })
        .collect::<Result<Vec<_>, _>>()?;
      let pattern = TriggerPattern::from_triggers(&triggers).map_err(|error| match error {
        TriggerPatternError::Empty => ActionMapTranslateError::EmptyKeyPattern {
          action: entry.action.clone(),
          index: pattern_index,
        },
        TriggerPatternError::TooMany => ActionMapTranslateError::TooManyKeys {
          action: entry.action.clone(),
          index: pattern_index,
          count: tokens.len(),
        },
        TriggerPatternError::Duplicate => ActionMapTranslateError::RepeatedTrigger {
          action: entry.action.clone(),
          index: pattern_index,
        },
      })?;
      if !registered.entry(&entry.action).or_default().insert(pattern) {
        return Err(ActionMapTranslateError::DuplicateBinding {
          action: entry.action.clone(),
          index: pattern_index,
        });
      }
      bindings.push(ActionBinding {
        pattern,
        action: entry.action.clone(),
        priority: entry.priority,
      });
    }
  }
  Ok(bindings)
}

/// A registration identifier local to one action service.
///
/// # Fields
///
/// * `0` - The stable registration identifier.
///
/// # Examples
///
/// ```rust
/// use tg_core_input::ActionLayerId;
/// assert!(ActionLayerId(2) > ActionLayerId(1));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActionLayerId(
  /// The registration sequence.
  pub u64,
);

/// The visibility policy of an enabled action layer.
///
/// # Examples
///
/// ```rust
/// use tg_core_input::ActionMaskPolicy::{Transparent, Opaque};
/// assert_ne!(Transparent, Opaque);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionMaskPolicy {
  /// Allow lower layers to match unconsumed patterns.
  Transparent,
  /// Hide lower priorities and less recent ties, even without bindings.
  Opaque,
}

/// The cause of an action state transition.
///
/// # Examples
///
/// ```rust
/// use tg_core_input::ActionTransitionReason;
/// assert_eq!(ActionTransitionReason::default(), ActionTransitionReason::Input);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ActionTransitionReason {
  /// An ordinary transition from input matching or binding arbitration.
  #[default]
  Input,
  /// Window focus was lost or the input backend changed generation.
  FocusLost,
  /// A higher layer blocked input to this layer.
  Occluded,
  /// The layer's bindings were replaced or cleared.
  Rebound,
  /// The layer was disabled.
  Disabled,
  /// The layer was removed.
  LayerRemoved,
}

/// An action transition from a dynamic layer.
///
/// # Fields
///
/// * `layer` - The originating registration.
/// * `priority` - The layer priority at emission.
/// * `action` - The action name within the layer.
/// * `state` - The lifecycle transition.
/// * `event_type` - The device classification of the winning binding.
/// * `pattern` - The matched binding's trigger pattern.
/// * `modifiers` - The modifier snapshot at emission.
/// * `reason` - The cause of the transition.
///
/// # Examples
///
/// ```rust
/// use tg_core_input::{
///   ActionLayerId, ActionTransitionReason, InputEventType, InputTrigger, Key, KeyState,
///   LayeredActionEvent, ModifiersState, TriggerPattern,
/// };
/// let pattern = TriggerPattern::single(InputTrigger::Key(Key::Space));
/// let event = LayeredActionEvent {
///   layer: ActionLayerId(1), priority: -1, action: "jump".into(),
///   state: KeyState::Pressed, event_type: InputEventType::Keyboard,
///   pattern, modifiers: ModifiersState::default(), reason: ActionTransitionReason::Input,
/// };
/// assert_eq!(event.pattern, pattern);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayeredActionEvent {
  /// The owning layer.
  pub layer: ActionLayerId,
  /// The layer priority when emitted.
  pub priority: i32,
  /// The layer-local name.
  pub action: String,
  /// The new action state.
  pub state: KeyState,
  /// The contributing device category.
  pub event_type: InputEventType,
  /// The matched binding's trigger pattern.
  pub pattern: TriggerPattern,
  /// The modifier snapshot when the event was emitted.
  pub modifiers: ModifiersState,
  /// The cause of the transition.
  pub reason: ActionTransitionReason,
}

#[cfg(test)]
mod tests {
  use super::*;

  fn entry(action: &str, keys: Vec<Vec<&str>>) -> ActionMapEntry {
    ActionMapEntry {
      action: action.into(),
      description: action.into(),
      keys: keys
        .into_iter()
        .map(|pattern| pattern.into_iter().map(str::to_owned).collect())
        .collect(),
      priority: 4,
    }
  }

  #[test]
  fn trigger_tokens_round_trip_and_aliases_are_canonical() {
    for (token, expected) in [
      ("mouse_left", "mouse_left"),
      ("xbutton1", "mouse_back"),
      ("mouse4", "mouse_back"),
      ("xbutton2", "mouse_forward"),
      ("mouse5", "mouse_forward"),
      ("mouse_extra_255", "mouse_extra_255"),
      ("f12", "f12"),
    ] {
      assert_eq!(canonical_trigger_token(token).as_deref(), Some(expected));
      let trigger = parse_trigger_token(token).unwrap();
      assert_eq!(parse_trigger_token(&trigger_token(trigger)), Some(trigger));
    }
    assert_eq!(parse_trigger_token("mouse_extra_256"), None);
  }

  #[test]
  fn trigger_patterns_are_inline_sorted_and_classified() {
    let key = InputTrigger::Key(Key::A);
    let mouse = InputTrigger::Mouse(MouseButton::Back);
    let combo = TriggerPattern::pair(mouse, key).unwrap();
    assert_eq!(combo.as_slice(), &[key, mouse]);
    assert_eq!(combo, TriggerPattern::pair(key, mouse).unwrap());
    assert_eq!(combo.device_kind(), InputEventType::Mixed);
    assert!(TriggerPattern::single(key).is_subset_of(combo));
    assert_eq!(
      TriggerPattern::single(mouse).device_kind(),
      InputEventType::Pointer
    );
    assert_eq!(
      TriggerPattern::pair(key, key),
      Err(TriggerPatternError::Duplicate)
    );
    assert_eq!(
      TriggerPattern::from_triggers(&[]),
      Err(TriggerPatternError::Empty)
    );
    assert_eq!(
      TriggerPattern::from_triggers(&[
        key,
        mouse,
        InputTrigger::Key(Key::B),
        InputTrigger::Key(Key::C)
      ]),
      Err(TriggerPatternError::TooMany)
    );
  }

  #[test]
  fn primary_button_classification_uses_every_trigger() {
    let key = InputTrigger::Key(Key::A);
    let side = InputTrigger::Mouse(MouseButton::Back);
    assert!(!TriggerPattern::single(key).has_primary_mouse_button());
    for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
      let button = InputTrigger::Mouse(button);
      assert!(TriggerPattern::single(button).has_primary_mouse_button());
      assert!(
        TriggerPattern::triple(key, side, button)
          .unwrap()
          .has_primary_mouse_button()
      );
    }
    for button in [
      MouseButton::Back,
      MouseButton::Forward,
      MouseButton::Extra(1),
    ] {
      let pattern = TriggerPattern::pair(key, InputTrigger::Mouse(button)).unwrap();
      assert!(!pattern.has_primary_mouse_button());
    }
  }

  #[test]
  fn action_bindings_support_mixed_triples_and_reject_invalid_patterns() {
    let entries = [entry(
      "zoom",
      vec![vec!["mouse_back", "ctrl", "mouse_left"]],
    )];
    let bindings = translate_action_bindings(&entries).unwrap();
    assert_eq!(bindings.len(), 1);
    assert_eq!(bindings[0].pattern.len(), 3);
    assert_eq!(bindings[0].pattern.device_kind(), InputEventType::Mixed);
    assert!(matches!(
      translate_action_bindings(&[entry("same", vec![vec!["a", "a"]])]),
      Err(ActionMapTranslateError::RepeatedTrigger { .. })
    ));
    assert!(matches!(
      translate_action_bindings(&[entry("same", vec![vec!["mouse4"], vec!["mouse_back"]])]),
      Err(ActionMapTranslateError::DuplicateBinding { .. })
    ));
    assert!(matches!(
      translate_action_bindings(&[entry("same", vec![vec!["a", "b", "c", "d"]])]),
      Err(ActionMapTranslateError::TooManyKeys { .. })
    ));
    assert!(matches!(
      translate_action_bindings(&[entry("same", vec![vec!["unknown"]])]),
      Err(ActionMapTranslateError::UnknownKeyToken { .. })
    ));
  }

  #[test]
  fn action_scope_order_and_mouse_display_are_stable() {
    assert!(ActionScope::System > ActionScope::Overlay && ActionScope::Overlay > ActionScope::Page);
    assert_eq!(ActionScope::System.precedence(), 3);
    assert_eq!(
      format_trigger_display(&[vec!["mouse_back".into(), "left_ctrl".into()]]),
      "[LCtrl + Mouse Back]"
    );
    let edge = TriggerTransition {
      trigger: InputTrigger::Mouse(MouseButton::Back),
      pressed: true,
    };
    assert_eq!(edge.trigger, InputTrigger::Mouse(MouseButton::Back));
    assert!(edge.pressed);
  }
}
