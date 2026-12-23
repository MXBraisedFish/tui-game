//! Apply ordered input to frame state, capture buffers and action bindings.

use std::collections::{HashMap, HashSet, VecDeque};

use tg_core_input::{
  CapturedInputEvent, FocusEvent, InputActionEvent, InputBackendStatus, InputEventType, Key,
  KeyBinding, KeyEvent, KeyEventKind, KeyPattern, KeyState, MouseButton, MouseEvent,
  MouseEventKind, RawKeyEvent, SystemEvent, TerminalKeyEvent, display_key_token,
};

/// Text committed by the terminal, without input-method preedit information.
///
/// # Fields
///
/// * `text` - Submitted characters or pasted text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommittedTextEvent {
  /// Submitted characters or pasted text.
  pub text: String,
}

/// An ordered keyboard state change or focus boundary observed during one input frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputNotification {
  /// A physical key transition, independent of shortcut capture.
  Key { key: Key, state: KeyState },
  /// A logical action transition and its host ownership.
  Action {
    event: InputActionEvent,
    system: bool,
  },
  /// Committed text observed independently of shortcut and widget capture.
  Text { text: String },
  /// A terminal editing key in the same order as committed text and focus boundaries.
  TerminalKey(TerminalKeyEvent),
  /// A terminal focus boundary following any closing releases.
  Focus { gained: bool },
}

#[derive(Clone, Copy)]
struct ActiveAction {
  state: KeyState,
  frame: u64,
  priority: u64,
  combination: bool,
  registration: usize,
}

/// Single-threaded input state, action bindings and per-frame notifications.
/// Queue input before [polling](Self::poll) and dispatch actions after polling.
pub struct InputService {
  input_events: VecDeque<CapturedInputEvent>,
  system_events: VecDeque<SystemEvent>,
  action_events: VecDeque<InputActionEvent>,
  pending_system_events: VecDeque<SystemEvent>,
  observed_system_events: VecDeque<SystemEvent>,
  backend_status: InputBackendStatus,
  held_keys: HashSet<Key>,
  blocked_keys: HashSet<Key>,
  blocked_page_keys: HashSet<Key>,
  blocked_system_keys: HashSet<Key>,
  key_transitions: HashMap<Key, (KeyState, u64)>,
  active_actions: HashMap<(bool, String), ActiveAction>,
  notifications: Vec<InputNotification>,
  frame: u64,
  dispatch_cursor: usize,
  pressed_keys: HashSet<Key>,
  released_keys: HashSet<Key>,
  mouse_held_buttons: HashSet<MouseButton>,
  mouse_position: Option<(u16, u16)>,
  focused: bool,
  focus_confirmed: bool,
  system_bindings: Vec<KeyBinding>,
  bindings: Vec<KeyBinding>,
  action_map_dispatch_enabled: bool,
  raw_key_capture_enabled: bool,
  raw_key_events: VecDeque<RawKeyEvent>,
  raw_mouse_capture_enabled: bool,
  raw_mouse_events: VecDeque<MouseEvent>,
}

impl InputService {
  /// Create an input service with its initial state.
  pub fn new() -> Self {
    Self {
      input_events: VecDeque::new(),
      system_events: VecDeque::new(),
      action_events: VecDeque::new(),
      pending_system_events: VecDeque::new(),
      observed_system_events: VecDeque::new(),
      backend_status: InputBackendStatus::default(),
      held_keys: HashSet::new(),
      blocked_keys: HashSet::new(),
      blocked_page_keys: HashSet::new(),
      blocked_system_keys: HashSet::new(),
      key_transitions: HashMap::new(),
      active_actions: HashMap::new(),
      notifications: Vec::new(),
      frame: 0,
      dispatch_cursor: 0,
      pressed_keys: HashSet::new(),
      released_keys: HashSet::new(),
      mouse_held_buttons: HashSet::new(),
      mouse_position: None,
      focused: true,
      focus_confirmed: false,
      system_bindings: Vec::new(),
      bindings: Vec::new(),
      action_map_dispatch_enabled: true,
      raw_key_capture_enabled: false,
      raw_key_events: VecDeque::new(),
      raw_mouse_capture_enabled: false,
      raw_mouse_events: VecDeque::new(),
    }
  }

  /// Queue a physical key transition for the next [`poll`](Self::poll).
  pub fn queue_key_event(&mut self, event: KeyEvent) {
    self.input_events.push_back(CapturedInputEvent::Key(event));
  }

  /// Queue committed text in the same ordered journal as keys and focus boundaries.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_input::{CommittedTextEvent, FocusEvent, InputNotification, InputService, SystemEvent};
  /// let mut input = InputService::new();
  /// input.queue_committed_text(CommittedTextEvent { text: "a".into() });
  /// input.queue_system_event(SystemEvent::Focus(FocusEvent { gained: false }));
  /// input.queue_committed_text(CommittedTextEvent { text: "b".into() });
  /// input.poll();
  /// assert_eq!(input.notifications(), [
  ///   InputNotification::Text { text: "a".into() },
  ///   InputNotification::Focus { gained: false },
  /// ]);
  /// ```
  pub fn queue_committed_text(&mut self, event: CommittedTextEvent) {
    self
      .input_events
      .push_back(CapturedInputEvent::Text(event.text));
  }

  /// Queue a terminal event while retaining its UI-consumption order.
  pub fn queue_system_event(&mut self, event: SystemEvent) {
    match event {
      SystemEvent::Focus(_) | SystemEvent::TerminalKey(_) => {
        self
          .input_events
          .push_back(CapturedInputEvent::System(event));
      }
      SystemEvent::Mouse(mouse)
        if matches!(mouse.kind, MouseEventKind::Press | MouseEventKind::Scroll) =>
      {
        self
          .input_events
          .push_back(CapturedInputEvent::TerminalActivity);
      }
      _ => {}
    }
    self.system_events.push_back(event);
  }

  /// Queue a captured batch in arrival order for [`poll`](Self::poll).
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_core_input::{CapturedInputEvent, Key, KeyEvent, KeyEventKind};
  /// use tg_service_input::InputService;
  /// let mut input = InputService::new();
  /// input.ingest_events([KeyEventKind::Press, KeyEventKind::Release].map(|kind|
  ///   CapturedInputEvent::Key(KeyEvent { key: Key::A, kind })));
  /// input.poll();
  /// assert!(input.was_pressed(Key::A) && input.was_released(Key::A));
  /// ```
  pub fn ingest_events(&mut self, events: impl IntoIterator<Item = CapturedInputEvent>) {
    for event in events {
      match event {
        CapturedInputEvent::System(event) => self.queue_system_event(event),
        other => self.input_events.push_back(other),
      }
    }
  }

  /// Return the last backend snapshot applied during polling.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_input::InputService;
  /// assert_eq!(InputService::new().backend_status().generation, 0);
  /// ```
  pub fn backend_status(&self) -> &InputBackendStatus {
    &self.backend_status
  }

  fn apply_backend_transition(&mut self, status: InputBackendStatus) {
    if status.generation != self.backend_status.generation {
      self.released_keys.extend(&self.held_keys);
      self.close_input();
      // The previous source can no longer deliver releases to unblock these keys.
      self.blocked_keys.clear();
      self.blocked_page_keys.clear();
      self.blocked_system_keys.clear();
    }
    self.backend_status = status;
  }

  /// Apply queued system events to the current input state.
  pub fn poll_system_events(&mut self) {
    while let Some(event) = self.pop_system_event() {
      self.apply_queued_system_event(&event);
    }
  }

  /// Apply pending terminal size changes before other frame input is routed.
  pub fn poll_resize_events(&mut self, mut on_resize: impl FnMut(u16, u16)) {
    let mut others = VecDeque::new();
    while let Some(event) = self.pop_system_event() {
      match &event {
        SystemEvent::Resize(re) => {
          self.apply_queued_system_event(&event);
          on_resize(re.width, re.height);
        }
        _ => others.push_back(event),
      }
    }
    self.pending_system_events = others;
  }

  /// Drain unobserved system events without consuming the UI's delivery queue.
  pub fn drain_system_event_observations(&mut self, limit: usize) -> Vec<SystemEvent> {
    while self.pending_system_events.len() < limit {
      let Some(event) = self.system_events.pop_front() else {
        break;
      };
      self.pending_system_events.push_back(event);
      self.observed_system_events.push_back(event);
    }
    let count = self.observed_system_events.len().min(limit);
    self.observed_system_events.drain(..count).collect()
  }

  /// Drain system events in order and synthesize pointer hold events for the frame.
  pub fn drain_system_events(&mut self) -> Vec<SystemEvent> {
    self.drain_system_events_limited(128)
  }

  /// Drain at most the frame event budget, leaving excess input queued for later frames.
  pub fn drain_system_events_limited(&mut self, limit: usize) -> Vec<SystemEvent> {
    let mut events = Vec::new();
    let mut active_buttons: HashSet<MouseButton> = HashSet::new();

    while events.len() < limit {
      let Some(event) = self.pop_system_event() else {
        break;
      };
      if let SystemEvent::Mouse(me) = &event
        && let Some(button) = me.button
      {
        match me.kind {
          MouseEventKind::Press | MouseEventKind::Drag => {
            active_buttons.insert(button);
          }
          _ => {}
        }
      }
      if self.focused
        && self.raw_mouse_capture_enabled
        && let SystemEvent::Mouse(mouse) = &event
      {
        self.raw_mouse_events.push_back(*mouse);
      }
      self.apply_queued_system_event(&event);
      events.push(event);
    }

    for button in &self.mouse_held_buttons {
      if events.len() >= limit {
        break;
      }
      if !active_buttons.contains(button)
        && let Some((x, y)) = self.mouse_position
      {
        let hold = MouseEvent {
          kind: MouseEventKind::Hold,
          button: Some(*button),
          scroll: None,
          x,
          y,
        };
        if self.focused && self.raw_mouse_capture_enabled {
          self.raw_mouse_events.push_back(hold);
        }
        events.push(SystemEvent::Mouse(hold));
      }
    }

    events
  }

  fn pop_system_event(&mut self) -> Option<SystemEvent> {
    if let Some(event) = self.pending_system_events.pop_front() {
      return Some(event);
    }
    if let Some(event) = self.system_events.pop_front() {
      self.observed_system_events.push_back(event);
      return Some(event);
    }
    None
  }

  // Keyboard focus is already applied by the ordered journal. Retain pointer cleanup in the
  // system queue without replaying an old loss/gain pair over fresh keyboard input.
  fn apply_queued_system_event(&mut self, event: &SystemEvent) {
    match event {
      SystemEvent::Focus(focus) if !focus.gained => {
        self.mouse_held_buttons.clear();
        self.raw_mouse_events.clear();
      }
      SystemEvent::Focus(_) => {}
      _ => self.apply_system_event(event),
    }
  }

  fn apply_system_event(&mut self, event: &SystemEvent) {
    match event {
      SystemEvent::Focus(focus) => self.apply_focus(*focus),
      SystemEvent::Mouse(me) => {
        self.mouse_position = Some((me.x, me.y));

        if let Some(button) = me.button {
          match me.kind {
            MouseEventKind::Press => {
              self.mouse_held_buttons.insert(button);
            }
            MouseEventKind::Release => {
              self.mouse_held_buttons.remove(&button);
            }
            _ => {}
          }
        }
      }
      _ => {}
    }
  }

  /// Prepare per-frame state and discard submissions or observations belonging to the previous
  /// frame.
  pub fn begin_frame(&mut self) {
    self.pressed_keys.clear();
    self.released_keys.clear();
    self.notifications.clear();
    self.dispatch_cursor = 0;
    self.frame = self.frame.wrapping_add(1);
  }

  /// Apply queued input in arrival order, then advance held keys and actions once per frame.
  pub fn poll(&mut self) {
    while let Some(event) = self.input_events.pop_front() {
      self.apply_queued_input(event);
    }
    self.advance_held_transitions();
  }

  fn apply_queued_input(&mut self, event: CapturedInputEvent) {
    match event {
      CapturedInputEvent::BackendChanged(status) => self.apply_backend_transition(status),
      CapturedInputEvent::System(SystemEvent::Focus(focus)) => self.apply_focus(focus),
      CapturedInputEvent::Text(text) => {
        if self.focused && !text.is_empty() {
          self.focus_confirmed = true;
          self.notifications.push(InputNotification::Text { text });
        }
      }
      CapturedInputEvent::System(SystemEvent::TerminalKey(key)) => {
        if self.focused {
          self.focus_confirmed = true;
          self.notifications.push(InputNotification::TerminalKey(key));
        }
      }
      CapturedInputEvent::System(SystemEvent::Resize(_) | SystemEvent::Mouse(_)) => {}
      CapturedInputEvent::TerminalActivity => {
        if self.focused {
          self.focus_confirmed = true;
        }
      }
      CapturedInputEvent::Key(event) => {
        if self.focused && self.raw_key_capture_enabled {
          self.raw_key_events.push_back(RawKeyEvent {
            key: event.key,
            display: display_key_token(event.key),
            kind: event.kind,
          });
        }
        self.apply_key_event(event);
      }
    }
  }

  /// Return the ordered transitions retained for this frame without consuming capture events.
  pub fn notifications(&self) -> &[InputNotification] {
    &self.notifications
  }

  /// Enable raw key capture, clear stale captured events, and return whether the mode changed.
  pub fn enable_raw_key_capture(&mut self) -> bool {
    if self.raw_key_capture_enabled {
      return false;
    }
    self.raw_key_events.clear();
    self.raw_key_capture_enabled = true;
    true
  }

  /// Disable raw key capture and return whether the mode changed.
  pub fn disable_raw_key_capture(&mut self) -> bool {
    if !self.raw_key_capture_enabled {
      return false;
    }
    self.raw_key_capture_enabled = false;
    true
  }

  /// Report whether this input service is raw key capture enabled.
  pub fn is_raw_key_capture_enabled(&self) -> bool {
    self.raw_key_capture_enabled
  }

  /// Report whether this input service is focused.
  pub fn is_focused(&self) -> bool {
    self.focused
  }

  /// Return whether terminal focus or terminal input has confirmed foreground ownership.
  ///
  /// Start unconfirmed because focus reporting may not emit an initial event. Global keyboard
  /// events and resize events do not establish ownership. Use this check before restricting
  /// resources such as the system input method; [`Self::is_focused`] retains its optimistic
  /// initial state for keyboard dispatch compatibility.
  pub fn has_confirmed_focus(&self) -> bool {
    self.focused && self.focus_confirmed
  }

  /// Drain the raw keyboard events collected while key capture was enabled.
  pub fn take_raw_key_events(&mut self) -> Vec<RawKeyEvent> {
    self.raw_key_events.drain(..).collect()
  }

  /// Enable raw pointer capture, clear stale captured events, and return whether the mode changed.
  pub fn enable_raw_mouse_capture(&mut self) -> bool {
    if self.raw_mouse_capture_enabled {
      return false;
    }
    self.raw_mouse_events.clear();
    self.raw_mouse_capture_enabled = true;
    true
  }

  /// Disable raw pointer capture and return whether the mode changed.
  pub fn disable_raw_mouse_capture(&mut self) -> bool {
    if !self.raw_mouse_capture_enabled {
      return false;
    }
    self.raw_mouse_capture_enabled = false;
    true
  }

  /// Report whether this input service is raw mouse capture enabled.
  pub fn is_raw_mouse_capture_enabled(&self) -> bool {
    self.raw_mouse_capture_enabled
  }

  /// Drain the raw pointer events collected while mouse capture was enabled.
  pub fn take_raw_mouse_events(&mut self) -> Vec<MouseEvent> {
    self.raw_mouse_events.drain(..).collect()
  }

  /// Report whether the key is currently held down.
  pub fn is_down(&self, key: Key) -> bool {
    self.held_keys.contains(&key)
  }

  /// Report whether the key transitioned to pressed during the current frame.
  pub fn was_pressed(&self, key: Key) -> bool {
    self.pressed_keys.contains(&key)
  }

  /// Report whether the key transitioned to released during the current frame.
  pub fn was_released(&self, key: Key) -> bool {
    self.released_keys.contains(&key)
  }

  /// Return the key state for the addressed object when it is available.
  pub fn key_state(&self, key: Key) -> Option<KeyState> {
    if self.pressed_keys.contains(&key) {
      return Some(KeyState::Pressed);
    }

    if self.released_keys.contains(&key) {
      return Some(KeyState::Released);
    }

    if self.held_keys.contains(&key) {
      return Some(KeyState::Held);
    }

    None
  }

  /// Return the current mouse position.
  pub fn mouse_position(&self) -> Option<(u16, u16)> {
    self.mouse_position
  }

  /// Report whether the addressed object is mouse down.
  pub fn is_mouse_down(&self, button: MouseButton) -> bool {
    self.mouse_held_buttons.contains(&button)
  }

  /// Reset key states, captured events, and queued actions so stale input cannot cross ownership
  /// changes.
  pub fn clear(&mut self) {
    self.notifications.retain(|event| {
      matches!(
        event,
        InputNotification::Key {
          state: KeyState::Released,
          ..
        } | InputNotification::Action {
          event: InputActionEvent {
            state: KeyState::Released,
            ..
          },
          ..
        } | InputNotification::Focus { .. }
      )
    });
    // Keep closing notifications visible to observers without requeuing
    // discarded actions when a new owner dispatches in the same frame.
    self.dispatch_cursor = self.notifications.len();
    self.action_events.clear();
    self.raw_key_events.clear();
    let mut retained = VecDeque::new();
    while let Some(event) = self.pop_system_event() {
      if !matches!(event, SystemEvent::TerminalKey(_)) {
        retained.push_back(event);
      }
    }
    self.pending_system_events = retained;
    self.close_input();
    self.pressed_keys.clear();
    self.released_keys.clear();
  }

  /// Replace the page action bindings used by ordered input dispatch.
  pub fn load_key_bindings(&mut self, mut bindings: Vec<KeyBinding>) {
    for binding in &mut bindings {
      binding.pattern = binding.pattern.normalized();
    }
    if self.bindings == bindings {
      return;
    }
    self.release_actions(Some(false));
    self
      .blocked_page_keys
      .extend(self.held_keys.iter().copied());
    self.bindings = bindings;
  }

  /// Replace host bindings that run before page bindings and remain active when page dispatch is
  /// disabled.
  pub fn load_system_key_bindings(&mut self, mut bindings: Vec<KeyBinding>) {
    for binding in &mut bindings {
      binding.pattern = binding.pattern.normalized();
    }
    if self.system_bindings == bindings {
      return;
    }
    self.release_actions(Some(true));
    self
      .blocked_system_keys
      .extend(self.held_keys.iter().copied());
    self.system_bindings = bindings;
  }

  /// Return the current key bindings.
  pub fn key_bindings(&self) -> &[KeyBinding] {
    &self.bindings
  }

  /// Enable shortcut dispatch and return whether the mode changed.
  pub fn enable_action_map_dispatch(&mut self) -> bool {
    if self.action_map_dispatch_enabled {
      return false;
    }
    self.action_map_dispatch_enabled = true;
    true
  }

  /// Disable shortcut dispatch and return whether the mode changed.
  pub fn disable_action_map_dispatch(&mut self) -> bool {
    if !self.action_map_dispatch_enabled {
      return false;
    }
    self.release_actions(Some(false));
    self
      .blocked_page_keys
      .extend(self.held_keys.iter().copied());
    self.action_map_dispatch_enabled = false;
    true
  }

  /// Report whether this input service is action map dispatch enabled.
  pub fn is_action_map_dispatch_enabled(&self) -> bool {
    self.action_map_dispatch_enabled
  }

  /// Return this frame's ordered, deduplicated action transitions.
  pub fn collect_action_events(&self) -> Vec<InputActionEvent> {
    self
      .notifications
      .iter()
      .filter_map(|notification| match notification {
        InputNotification::Action { event, .. } => Some(event.clone()),
        _ => None,
      })
      .collect()
  }

  fn update_action_states(&mut self) {
    let mut candidates = Vec::new();
    for (system, bindings) in [(true, &self.system_bindings), (false, &self.bindings)] {
      if !system && !self.action_map_dispatch_enabled {
        continue;
      }
      for (registration, binding) in bindings.iter().enumerate() {
        let blocked = if system {
          &self.blocked_system_keys
        } else {
          &self.blocked_page_keys
        };
        let active = |key| self.held_keys.contains(&key) && !blocked.contains(&key);
        let matches = match binding.pattern {
          KeyPattern::Single(key) => active(key),
          KeyPattern::Combo(first, second) => active(first) && active(second),
        };
        if matches {
          candidates.push((
            (system, binding.action.clone()),
            ActiveAction {
              state: KeyState::Pressed,
              frame: self.frame,
              priority: binding.priority,
              combination: matches!(binding.pattern, KeyPattern::Combo(..)),
              registration,
            },
          ));
        }
      }
    }
    candidates.sort_by(|(left, a), (right, b)| Self::action_order(left.0, a, right.0, b));
    let mut matching = HashMap::new();
    for (id, rank) in candidates {
      matching.entry(id).or_insert(rank);
    }
    let mut events = Vec::new();
    for (id, previous) in &self.active_actions {
      if !matching.contains_key(id) {
        events.push((id.clone(), *previous, KeyState::Released));
      }
    }
    for (id, rank) in &mut matching {
      if let Some(previous) = self.active_actions.get(id) {
        rank.state = previous.state;
        rank.frame = previous.frame;
      } else {
        events.push((id.clone(), *rank, KeyState::Pressed));
      }
    }
    self.active_actions = matching;
    events.sort_by(|(a, ar, _), (b, br, _)| Self::action_order(a.0, ar, b.0, br));
    for ((system, action), _, state) in events {
      self.push_action(system, action, state);
    }
  }

  fn action_order(
    system_a: bool,
    a: &ActiveAction,
    system_b: bool,
    b: &ActiveAction,
  ) -> std::cmp::Ordering {
    system_b
      .cmp(&system_a)
      .then(b.priority.cmp(&a.priority))
      .then(b.combination.cmp(&a.combination))
      .then(a.registration.cmp(&b.registration))
  }

  fn push_action(&mut self, system: bool, action: String, state: KeyState) {
    self.notifications.push(InputNotification::Action {
      event: InputActionEvent {
        event_type: InputEventType::Keyboard,
        action,
        state,
      },
      system,
    });
  }

  fn release_actions(&mut self, system: Option<bool>) {
    let mut closing = self
      .active_actions
      .iter()
      .filter(|(id, _)| system.is_none_or(|scope| id.0 == scope))
      .map(|(id, rank)| (id.clone(), *rank))
      .collect::<Vec<_>>();
    closing.sort_by(|(a, ar), (b, br)| Self::action_order(a.0, ar, b.0, br));
    for ((scope, action), _) in closing {
      self.active_actions.remove(&(scope, action.clone()));
      self.push_action(scope, action, KeyState::Released);
    }
  }

  fn close_input(&mut self) {
    self.blocked_keys.extend(self.held_keys.iter().copied());
    let mut keys = self.key_transitions.keys().copied().collect::<Vec<_>>();
    keys.sort_by_key(|key| tg_core_input::key_token(*key));
    for key in keys {
      self.notifications.push(InputNotification::Key {
        key,
        state: KeyState::Released,
      });
    }
    self.key_transitions.clear();
    self.release_actions(None);
    self.held_keys.clear();
  }

  fn apply_focus(&mut self, focus: FocusEvent) {
    self.focus_confirmed = true;
    if self.focused == focus.gained {
      return;
    }
    self.focused = focus.gained;
    if !focus.gained {
      self.close_input();
      self.raw_key_events.clear();
      self.raw_mouse_events.clear();
      self.pressed_keys.clear();
      self.released_keys.clear();
      self.mouse_held_buttons.clear();
    }
    self.notifications.push(InputNotification::Focus {
      gained: focus.gained,
    });
  }

  fn advance_held_transitions(&mut self) {
    let mut keys = self
      .key_transitions
      .iter()
      .filter(|(_, (state, frame))| *state == KeyState::Pressed && *frame != self.frame)
      .map(|(key, _)| *key)
      .collect::<Vec<_>>();
    keys.sort_by_key(|key| tg_core_input::key_token(*key));
    for key in keys {
      self.key_transitions.get_mut(&key).unwrap().0 = KeyState::Held;
      self.notifications.push(InputNotification::Key {
        key,
        state: KeyState::Held,
      });
    }
    let mut actions = self
      .active_actions
      .iter()
      .filter(|(_, rank)| rank.state == KeyState::Pressed && rank.frame != self.frame)
      .map(|(id, rank)| (id.clone(), *rank))
      .collect::<Vec<_>>();
    actions.sort_by(|(a, ar), (b, br)| Self::action_order(a.0, ar, b.0, br));
    for ((system, action), _) in actions {
      self
        .active_actions
        .get_mut(&(system, action.clone()))
        .unwrap()
        .state = KeyState::Held;
      self.push_action(system, action, KeyState::Held);
    }
  }

  /// Queue all matching host and page action transitions without consuming shared keys.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_input::{InputService, Key, KeyBinding, KeyEvent, KeyEventKind, KeyPattern};
  /// let mut input = InputService::new();
  /// input.load_key_bindings(vec![KeyBinding {
  ///   pattern: KeyPattern::Single(Key::A), action: "jump".into(), priority: 0,
  /// }]);
  /// input.queue_key_event(KeyEvent { key: Key::A, kind: KeyEventKind::Press });
  /// input.poll();
  /// input.dispatch_action_events();
  /// assert_eq!(input.next_action_event().unwrap().action, "jump");
  /// input.dispatch_action_events();
  /// assert!(input.next_action_event().is_none());
  /// ```
  pub fn dispatch_action_events(&mut self) {
    self.dispatch_actions(false);
  }

  /// Queue only host actions while page-level dispatch is suspended.
  pub fn dispatch_system_action_events(&mut self) {
    self.dispatch_actions(true);
  }

  fn dispatch_actions(&mut self, system_only: bool) {
    let start = self.dispatch_cursor.min(self.notifications.len());
    self.dispatch_cursor = self.notifications.len();
    for notification in &self.notifications[start..] {
      if let InputNotification::Action { event, system } = notification
        && (!system_only || *system)
      {
        self.action_events.push_back(event.clone());
      }
    }
  }

  /// Pop the next queued action event, or return `None` when the queue is empty.
  pub fn next_action_event(&mut self) -> Option<InputActionEvent> {
    self.action_events.pop_front()
  }

  fn apply_key_event(&mut self, event: KeyEvent) {
    if matches!(event.kind, KeyEventKind::Release) {
      self.blocked_keys.remove(&event.key);
      self.blocked_page_keys.remove(&event.key);
      self.blocked_system_keys.remove(&event.key);
    }
    if !self.focused {
      if event.kind == KeyEventKind::Press {
        self.blocked_keys.insert(event.key);
      }
      return;
    }
    if self.blocked_keys.contains(&event.key) {
      return;
    }
    match event.kind {
      KeyEventKind::Press if self.held_keys.insert(event.key) => {
        self.pressed_keys.insert(event.key);
        self
          .key_transitions
          .insert(event.key, (KeyState::Pressed, self.frame));
        self.notifications.push(InputNotification::Key {
          key: event.key,
          state: KeyState::Pressed,
        });
        self.update_action_states();
      }
      KeyEventKind::Release if self.held_keys.remove(&event.key) => {
        self.released_keys.insert(event.key);
        self.key_transitions.remove(&event.key);
        self.notifications.push(InputNotification::Key {
          key: event.key,
          state: KeyState::Released,
        });
        self.update_action_states();
      }
      _ => {}
    }
  }
}

impl Default for InputService {
  fn default() -> Self {
    Self::new()
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use tg_core_input::{
    ActionMapEntry, ResizeEvent, ScrollDirection, TerminalKeyCode, translate_action_map,
  };

  #[test]
  fn backend_change_closes_old_actions_in_order_and_accepts_new_keys() {
    let mut input = InputService::new();
    input.load_key_bindings(vec![KeyBinding {
      action: "jump".into(),
      pattern: KeyPattern::Single(Key::A),
      priority: 0,
    }]);
    let press = CapturedInputEvent::Key(KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Press,
    });
    let status = InputBackendStatus {
      generation: 1,
      active_backend: tg_core_input::InputBackendKind::GlobalHook,
      ..Default::default()
    };
    input.ingest_events([
      press.clone(),
      CapturedInputEvent::BackendChanged(status.clone()),
      press,
    ]);
    assert_eq!(input.backend_status().generation, 0);
    input.poll();
    assert_eq!(input.backend_status(), &status);
    assert!(input.is_down(Key::A) && input.was_released(Key::A));
    assert_eq!(
      input
        .collect_action_events()
        .iter()
        .map(|e| e.state)
        .collect::<Vec<_>>(),
      [KeyState::Pressed, KeyState::Released, KeyState::Pressed]
    );
    input.begin_frame();
    input.ingest_events([CapturedInputEvent::BackendChanged(status)]);
    input.poll();
    assert_eq!(input.collect_action_events()[0].state, KeyState::Held);
    input.ingest_events([CapturedInputEvent::BackendChanged(InputBackendStatus {
      generation: 2,
      ..Default::default()
    })]);
    input.poll();
    assert!(!input.is_down(Key::A));
    assert_eq!(input.collect_action_events()[1].state, KeyState::Released);
  }

  #[test]
  fn long_action_stream_stays_ordered_and_clear_discards_all_pending_releases() {
    let mut input = InputService::new();
    for _ in 0..4097 {
      input.push_action(false, "a".into(), KeyState::Pressed);
      input.push_action(false, "a".into(), KeyState::Released);
    }
    input.dispatch_action_events();
    assert_eq!(input.next_action_event().unwrap().state, KeyState::Pressed);
    input.push_action(true, "next".into(), KeyState::Pressed);
    input.dispatch_system_action_events();
    for i in 1..8194 {
      assert_eq!(
        input.next_action_event().unwrap().state,
        if i % 2 == 1 {
          KeyState::Released
        } else {
          KeyState::Pressed
        }
      );
    }
    assert_eq!(input.next_action_event().unwrap().action, "next");
    for _ in 0..8193 {
      input.push_action(true, "host".into(), KeyState::Released);
    }
    input.dispatch_action_events();
    input.clear();
    assert!(input.next_action_event().is_none());
    input.dispatch_action_events();
    assert!(input.next_action_event().is_none());
  }

  #[test]
  fn focus_cleanup_releases_unblock_fresh_input_without_raw_or_action_leaks() {
    use CapturedInputEvent::{Key as Edge, System};
    let mut input = InputService::new();
    input.enable_raw_key_capture();
    let pressed = KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Press,
    };
    let released = KeyEvent {
      kind: KeyEventKind::Release,
      ..pressed
    };
    input.ingest_events([
      Edge(pressed),
      System(SystemEvent::Focus(FocusEvent { gained: false })),
      Edge(released),
      System(SystemEvent::Focus(FocusEvent { gained: true })),
      Edge(pressed),
    ]);
    input.poll();
    assert!(input.is_down(Key::A));
    assert_eq!(
      input
        .notifications()
        .iter()
        .filter(|event| matches!(
          event,
          InputNotification::Key {
            state: KeyState::Released,
            ..
          }
        ))
        .count(),
      1
    );
    let raw = input.take_raw_key_events();
    assert_eq!(raw.len(), 1);
    assert_eq!(raw[0].kind, KeyEventKind::Press);
  }

  #[test]
  fn capture_activity_confirms_focus_only_while_focused() {
    let mut input = InputService::new();
    input.ingest_events([CapturedInputEvent::TerminalActivity]);
    input.poll();
    assert!(input.has_confirmed_focus());
    input.ingest_events([
      CapturedInputEvent::System(SystemEvent::Focus(FocusEvent { gained: false })),
      CapturedInputEvent::TerminalActivity,
    ]);
    input.poll();
    assert!(!input.has_confirmed_focus());
  }

  #[test]
  fn long_input_queue_preserves_release_after_nine_thousand_presses() {
    let mut input = InputService::new();
    for _ in 0..9000 {
      input.queue_key_event(KeyEvent {
        key: Key::A,
        kind: KeyEventKind::Press,
      });
    }
    input.queue_key_event(KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Release,
    });
    input.poll();
    assert!(!input.is_down(Key::A));
    assert!(input.was_released(Key::A));
  }

  #[test]
  fn foreground_ownership_requires_terminal_evidence_and_survives_frame_cleanup() {
    let mut input = InputService::new();
    assert!(input.is_focused());
    assert!(!input.has_confirmed_focus());
    input.queue_key_event(KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Press,
    });
    input.queue_system_event(SystemEvent::Resize(ResizeEvent {
      width: 80,
      height: 24,
    }));
    input.queue_committed_text(CommittedTextEvent {
      text: String::new(),
    });
    input.poll();
    input.poll_resize_events(|_, _| {});
    assert!(!input.has_confirmed_focus());
    // A terminal may report only changes, so its first gained event can match the optimistic state.
    input.queue_system_event(SystemEvent::Focus(FocusEvent { gained: true }));
    input.poll();
    assert!(input.has_confirmed_focus());
    input.begin_frame();
    input.clear();
    assert!(input.has_confirmed_focus());
    input.queue_system_event(SystemEvent::Focus(FocusEvent { gained: false }));
    input.queue_committed_text(CommittedTextEvent {
      text: "stale".into(),
    });
    input.queue_system_event(SystemEvent::Mouse(MouseEvent {
      kind: MouseEventKind::Press,
      button: Some(MouseButton::Left),
      scroll: None,
      x: 0,
      y: 0,
    }));
    input.poll();
    input.drain_system_events();
    input.begin_frame();
    input.clear();
    assert!(!input.is_focused());
    assert!(!input.has_confirmed_focus());
    input.queue_system_event(SystemEvent::Focus(FocusEvent { gained: true }));
    input.poll();
    assert!(input.has_confirmed_focus());
  }

  #[test]
  fn terminal_input_confirms_initial_focus_when_no_gained_event_is_sent() {
    for activity in 0..3 {
      let mut input = InputService::new();
      match activity {
        0 => input.queue_committed_text(CommittedTextEvent { text: "中".into() }),
        1 => input.queue_system_event(SystemEvent::TerminalKey(TerminalKeyEvent {
          code: TerminalKeyCode::Up,
          ctrl: false,
          shift: false,
        })),
        _ => input.queue_system_event(SystemEvent::Mouse(MouseEvent {
          kind: MouseEventKind::Press,
          button: Some(MouseButton::Left),
          scroll: None,
          x: 0,
          y: 0,
        })),
      }
      input.poll();
      assert!(input.has_confirmed_focus());
    }
  }

  #[test]
  fn committed_text_keeps_focus_order_and_does_not_consume_widget_events() {
    let mut input = InputService::new();
    input.begin_frame();
    input.queue_committed_text(CommittedTextEvent {
      text: "first".into(),
    });
    input.queue_system_event(SystemEvent::Focus(FocusEvent { gained: false }));
    input.queue_committed_text(CommittedTextEvent {
      text: "unfocused".into(),
    });
    input.queue_system_event(SystemEvent::Focus(FocusEvent { gained: true }));
    input.queue_committed_text(CommittedTextEvent {
      text: "paste\n中".into(),
    });
    input.queue_committed_text(CommittedTextEvent {
      text: String::new(),
    });
    input.poll();
    assert_eq!(
      input.notifications(),
      [
        InputNotification::Text {
          text: "first".into()
        },
        InputNotification::Focus { gained: false },
        InputNotification::Focus { gained: true },
        InputNotification::Text {
          text: "paste\n中".into()
        },
      ]
    );
    input.clear();
    assert!(
      input
        .notifications()
        .iter()
        .all(|event| matches!(event, InputNotification::Focus { .. }))
    );
  }

  #[test]
  fn raw_key_capture_runs_alongside_action_map() {
    let mut input = InputService::new();
    input.load_key_bindings(vec![KeyBinding {
      pattern: KeyPattern::Single(Key::A),
      action: "test.a".to_string(),
      priority: 0,
    }]);
    assert!(input.enable_raw_key_capture());
    assert!(!input.enable_raw_key_capture());

    input.queue_key_event(KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Press,
    });
    input.poll();

    assert_eq!(
      input.take_raw_key_events(),
      vec![RawKeyEvent {
        key: Key::A,
        display: "A".to_string(),
        kind: KeyEventKind::Press,
      }]
    );
    assert_eq!(input.collect_action_events()[0].action, "test.a");
    assert_eq!(input.collect_action_events()[0].state, KeyState::Pressed);
  }

  #[test]
  fn raw_key_capture_uses_the_shared_modifier_display() {
    let mut input = InputService::new();
    input.enable_raw_key_capture();
    for key in [Key::LeftCtrl, Key::RightCtrl] {
      input.queue_key_event(KeyEvent {
        key,
        kind: KeyEventKind::Press,
      });
    }
    input.poll();

    let events = input.take_raw_key_events();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].key, Key::LeftCtrl);
    assert_eq!(events[0].display, display_key_token(Key::LeftCtrl));
    assert_eq!(events[1].key, Key::RightCtrl);
    assert_eq!(events[1].display, display_key_token(Key::RightCtrl));
    assert_ne!(events[0].display, events[1].display);
  }

  #[test]
  fn raw_key_capture_disable_preserves_events_and_enable_starts_clean() {
    let mut input = InputService::new();
    input.enable_raw_key_capture();
    input.queue_key_event(KeyEvent {
      key: Key::Left,
      kind: KeyEventKind::Press,
    });
    input.poll();
    assert!(input.disable_raw_key_capture());
    assert!(!input.disable_raw_key_capture());
    assert_eq!(input.take_raw_key_events()[0].display, "←");

    input.enable_raw_key_capture();
    input.queue_key_event(KeyEvent {
      key: Key::Left,
      kind: KeyEventKind::Release,
    });
    input.poll();
    assert_eq!(input.take_raw_key_events()[0].kind, KeyEventKind::Release);

    input.queue_key_event(KeyEvent {
      key: Key::B,
      kind: KeyEventKind::Press,
    });
    input.poll();
    input.disable_raw_key_capture();
    input.enable_raw_key_capture();
    assert!(input.take_raw_key_events().is_empty());
  }

  #[test]
  fn all_matching_actions_use_scope_priority_pattern_and_registration_order() {
    let mut input = InputService::new();
    input.load_system_key_bindings(vec![KeyBinding {
      pattern: KeyPattern::Single(Key::A),
      action: "host".into(),
      priority: 0,
    }]);
    input.load_key_bindings(vec![
      KeyBinding {
        pattern: KeyPattern::Single(Key::A),
        action: "early".into(),
        priority: 0,
      },
      KeyBinding {
        pattern: KeyPattern::Combo(Key::LeftCtrl, Key::A),
        action: "combo".into(),
        priority: 0,
      },
      KeyBinding {
        pattern: KeyPattern::Single(Key::A),
        action: "high".into(),
        priority: 10,
      },
      KeyBinding {
        pattern: KeyPattern::Single(Key::A),
        action: "late".into(),
        priority: 0,
      },
    ]);
    input.apply_key_event(KeyEvent {
      key: Key::LeftCtrl,
      kind: KeyEventKind::Press,
    });
    input.apply_key_event(KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Press,
    });
    assert_eq!(
      input
        .collect_action_events()
        .iter()
        .map(|event| event.action.as_str())
        .collect::<Vec<_>>(),
      ["host", "high", "combo", "early", "late"]
    );
    input.begin_frame();
    input.poll();
    assert_eq!(input.collect_action_events().len(), 5);
    assert!(
      input
        .collect_action_events()
        .iter()
        .all(|event| event.state == KeyState::Held)
    );
    input.begin_frame();
    input.poll();
    assert!(input.collect_action_events().is_empty());
    input.apply_key_event(KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Release,
    });
    assert_eq!(input.collect_action_events().len(), 5);
    assert!(
      input
        .collect_action_events()
        .iter()
        .all(|event| event.state == KeyState::Released)
    );
  }

  #[test]
  fn alternative_bindings_release_only_when_the_last_binding_ends() {
    let mut input = InputService::new();
    input.load_key_bindings(vec![
      KeyBinding {
        pattern: KeyPattern::Single(Key::A),
        action: "move".into(),
        priority: 0,
      },
      KeyBinding {
        pattern: KeyPattern::Single(Key::B),
        action: "move".into(),
        priority: 0,
      },
    ]);
    for key in [Key::A, Key::B] {
      input.apply_key_event(KeyEvent {
        key,
        kind: KeyEventKind::Press,
      });
    }
    assert_eq!(input.collect_action_events().len(), 1);
    input.begin_frame();
    input.poll();
    input.begin_frame();
    input.apply_key_event(KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Release,
    });
    assert!(input.collect_action_events().is_empty());
    input.apply_key_event(KeyEvent {
      key: Key::B,
      kind: KeyEventKind::Release,
    });
    assert_eq!(input.collect_action_events()[0].state, KeyState::Released);
  }

  #[test]
  fn fast_taps_and_autorepeat_preserve_edges_and_capture_is_independent() {
    let mut input = InputService::new();
    input.enable_raw_key_capture();
    input.load_key_bindings(vec![KeyBinding {
      pattern: KeyPattern::Single(Key::A),
      action: "a".into(),
      priority: 0,
    }]);
    for kind in [
      KeyEventKind::Press,
      KeyEventKind::Press,
      KeyEventKind::Release,
      KeyEventKind::Press,
      KeyEventKind::Release,
    ] {
      input.queue_key_event(KeyEvent { key: Key::A, kind });
    }
    input.poll();
    let events = input.collect_action_events();
    assert_eq!(
      events.iter().map(|event| event.state).collect::<Vec<_>>(),
      [
        KeyState::Pressed,
        KeyState::Released,
        KeyState::Pressed,
        KeyState::Released
      ]
    );
    assert_eq!(
      input
        .notifications()
        .iter()
        .filter(|event| matches!(event, InputNotification::Key { .. }))
        .count(),
      4
    );
    assert_eq!(input.take_raw_key_events().len(), 5);
  }

  #[test]
  fn focus_and_binding_changes_close_input_without_inheriting_held_keys() {
    let mut input = InputService::new();
    input.load_key_bindings(vec![KeyBinding {
      pattern: KeyPattern::Single(Key::A),
      action: "old".into(),
      priority: 0,
    }]);
    input.queue_key_event(KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Press,
    });
    input.queue_system_event(SystemEvent::Focus(FocusEvent { gained: false }));
    input.queue_system_event(SystemEvent::Focus(FocusEvent { gained: true }));
    input.queue_key_event(KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Press,
    });
    input.poll();
    assert_eq!(
      input
        .collect_action_events()
        .iter()
        .map(|event| event.state)
        .collect::<Vec<_>>(),
      [KeyState::Pressed, KeyState::Released]
    );
    input.begin_frame();
    input.queue_key_event(KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Release,
    });
    input.queue_key_event(KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Press,
    });
    input.poll();
    assert_eq!(input.collect_action_events()[0].state, KeyState::Pressed);
    input.begin_frame();
    input.load_key_bindings(vec![KeyBinding {
      pattern: KeyPattern::Single(Key::A),
      action: "new".into(),
      priority: 0,
    }]);
    input.poll();
    assert_eq!(input.collect_action_events()[0].action, "old");
    assert_eq!(input.collect_action_events()[0].state, KeyState::Released);
    assert_eq!(input.collect_action_events().len(), 1);
  }

  #[test]
  fn unchanged_noncanonical_combinations_do_not_reset_active_input() {
    let mut input = InputService::new();
    let bindings = vec![KeyBinding {
      action: "combo".into(),
      pattern: KeyPattern::Combo(Key::Z, Key::A),
      priority: 0,
    }];
    input.load_key_bindings(bindings.clone());
    for key in [Key::A, Key::Z] {
      input.apply_key_event(KeyEvent {
        key,
        kind: KeyEventKind::Press,
      });
    }
    input.begin_frame();
    input.load_key_bindings(bindings);
    input.poll();
    assert_eq!(input.collect_action_events().len(), 1);
    assert_eq!(input.collect_action_events()[0].state, KeyState::Held);
  }

  #[test]
  fn actual_single_match_is_not_ranked_as_an_inactive_alternative_combo() {
    let mut input = InputService::new();
    input.load_key_bindings(vec![
      KeyBinding {
        action: "first".into(),
        pattern: KeyPattern::Single(Key::A),
        priority: 0,
      },
      KeyBinding {
        action: "mixed".into(),
        pattern: KeyPattern::Single(Key::A),
        priority: 0,
      },
      KeyBinding {
        action: "mixed".into(),
        pattern: KeyPattern::Combo(Key::B, Key::C),
        priority: 0,
      },
    ]);
    input.apply_key_event(KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Press,
    });
    assert_eq!(
      input
        .collect_action_events()
        .iter()
        .map(|event| event.action.as_str())
        .collect::<Vec<_>>(),
      ["first", "mixed"]
    );
  }

  #[test]
  fn system_queue_observation_does_not_replay_focus_or_close_fresh_input() {
    let mut input = InputService::new();
    input.queue_system_event(SystemEvent::Focus(FocusEvent { gained: false }));
    input.queue_system_event(SystemEvent::Focus(FocusEvent { gained: true }));
    input.queue_key_event(KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Press,
    });
    input.poll();
    let notifications = input.notifications().to_vec();
    assert_eq!(input.drain_system_events().len(), 2);
    assert!(input.is_down(Key::A));
    assert_eq!(input.notifications(), notifications);
  }

  #[test]
  fn changed_host_mapping_waits_for_fresh_press_and_clear_discards_ui_queue() {
    let mut input = InputService::new();
    let binding = |name: &str| KeyBinding {
      action: name.into(),
      pattern: KeyPattern::Single(Key::A),
      priority: 0,
    };
    input.load_system_key_bindings(vec![binding("old")]);
    input.apply_key_event(KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Press,
    });
    input.dispatch_action_events();
    input.clear();
    assert!(input.next_action_event().is_none());
    input.begin_frame();
    input.apply_key_event(KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Release,
    });
    input.apply_key_event(KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Press,
    });
    input.begin_frame();
    input.load_system_key_bindings(vec![binding("new")]);
    input.apply_key_event(KeyEvent {
      key: Key::B,
      kind: KeyEventKind::Press,
    });
    assert_eq!(
      input
        .collect_action_events()
        .iter()
        .map(|event| (event.action.as_str(), event.state))
        .collect::<Vec<_>>(),
      [("old", KeyState::Released)]
    );
  }

  #[test]
  fn action_map_still_reports_pressed_held_and_released() {
    let mut input = InputService::new();
    input.load_key_bindings(vec![KeyBinding {
      pattern: KeyPattern::Single(Key::A),
      action: "test.a".to_string(),
      priority: 0,
    }]);
    input.apply_key_event(KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Press,
    });
    assert_eq!(input.collect_action_events()[0].state, KeyState::Pressed);
    input.begin_frame();
    input.poll();
    assert_eq!(input.collect_action_events()[0].state, KeyState::Held);
    input.begin_frame();
    input.apply_key_event(KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Release,
    });
    assert_eq!(input.collect_action_events()[0].state, KeyState::Released);
  }

  #[test]
  fn left_and_right_modifier_bindings_route_independently() {
    let bindings = translate_action_map(&[
      ActionMapEntry {
        action: "left_modifier".into(),
        description: String::new(),
        keys: vec![vec!["left_ctrl".into()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "right_modifier".into(),
        description: String::new(),
        keys: vec![vec!["right_ctrl".into()]],
        priority: 0,
      },
    ])
    .unwrap();
    let mut input = InputService::new();
    input.load_key_bindings(bindings);

    input.queue_key_event(KeyEvent {
      key: Key::LeftCtrl,
      kind: KeyEventKind::Press,
    });
    input.poll();
    assert_eq!(
      input.collect_action_events(),
      vec![InputActionEvent {
        event_type: InputEventType::Keyboard,
        action: "left_modifier".into(),
        state: KeyState::Pressed,
      }]
    );

    input.begin_frame();
    input.queue_key_event(KeyEvent {
      key: Key::RightCtrl,
      kind: KeyEventKind::Press,
    });
    input.poll();
    assert_eq!(
      input.collect_action_events(),
      vec![
        InputActionEvent {
          event_type: InputEventType::Keyboard,
          action: "right_modifier".into(),
          state: KeyState::Pressed,
        },
        InputActionEvent {
          event_type: InputEventType::Keyboard,
          action: "left_modifier".into(),
          state: KeyState::Held,
        },
      ]
    );

    input.begin_frame();
    input.queue_key_event(KeyEvent {
      key: Key::LeftCtrl,
      kind: KeyEventKind::Release,
    });
    input.poll();
    assert_eq!(
      input.collect_action_events(),
      vec![
        InputActionEvent {
          event_type: InputEventType::Keyboard,
          action: "left_modifier".into(),
          state: KeyState::Released,
        },
        InputActionEvent {
          event_type: InputEventType::Keyboard,
          action: "right_modifier".into(),
          state: KeyState::Held,
        },
      ]
    );
  }

  #[test]
  fn left_and_right_modifier_combinations_route_to_distinct_actions() {
    fn send(input: &mut InputService, key: Key, kind: KeyEventKind) {
      input.queue_key_event(KeyEvent { key, kind });
      input.poll();
    }

    let bindings = translate_action_map(&[
      ActionMapEntry {
        action: "left_combo".into(),
        description: String::new(),
        keys: vec![vec!["left_ctrl".into(), "x".into()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "right_combo".into(),
        description: String::new(),
        keys: vec![vec!["right_ctrl".into(), "x".into()]],
        priority: 0,
      },
    ])
    .unwrap();
    let mut input = InputService::new();
    input.load_key_bindings(bindings);

    send(&mut input, Key::LeftCtrl, KeyEventKind::Press);
    assert!(input.collect_action_events().is_empty());
    input.begin_frame();
    send(&mut input, Key::X, KeyEventKind::Press);
    let events = input.collect_action_events();
    assert_eq!(events[0].action, "left_combo");
    assert_eq!(events[0].state, KeyState::Pressed);
    input.begin_frame();
    send(&mut input, Key::X, KeyEventKind::Release);
    let events = input.collect_action_events();
    assert_eq!(events[0].action, "left_combo");
    assert_eq!(events[0].state, KeyState::Released);
    input.begin_frame();
    send(&mut input, Key::LeftCtrl, KeyEventKind::Release);
    assert!(input.collect_action_events().is_empty());

    input.begin_frame();
    send(&mut input, Key::RightCtrl, KeyEventKind::Press);
    assert!(input.collect_action_events().is_empty());
    input.begin_frame();
    send(&mut input, Key::X, KeyEventKind::Press);
    let events = input.collect_action_events();
    assert_eq!(events[0].action, "right_combo");
    assert_eq!(events[0].state, KeyState::Pressed);
  }

  #[test]
  fn action_map_dispatch_can_be_disabled_without_affecting_raw_capture() {
    let mut input = InputService::new();
    input.load_key_bindings(vec![KeyBinding {
      pattern: KeyPattern::Single(Key::A),
      action: "test.a".to_string(),
      priority: 0,
    }]);
    assert!(input.is_action_map_dispatch_enabled());
    assert!(input.disable_action_map_dispatch());
    assert!(!input.disable_action_map_dispatch());
    assert!(input.enable_raw_key_capture());

    input.queue_key_event(KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Press,
    });
    input.poll();
    input.dispatch_action_events();

    assert!(input.next_action_event().is_none());
    assert_eq!(input.take_raw_key_events()[0].display, "A");
    assert!(input.collect_action_events().is_empty());

    input.load_system_key_bindings(vec![KeyBinding {
      pattern: KeyPattern::Single(Key::Fn(4)),
      action: "host_key.force_stop".to_string(),
      priority: 0,
    }]);
    input.apply_key_event(KeyEvent {
      key: Key::Fn(4),
      kind: KeyEventKind::Press,
    });
    input.dispatch_action_events();
    assert_eq!(
      input.next_action_event().unwrap().action,
      "host_key.force_stop"
    );
    input.apply_key_event(KeyEvent {
      key: Key::Fn(4),
      kind: KeyEventKind::Release,
    });
    input.dispatch_action_events();
    assert_eq!(
      input.next_action_event().unwrap().action,
      "host_key.force_stop"
    );
    input.begin_frame();

    assert!(input.enable_action_map_dispatch());
    assert!(!input.enable_action_map_dispatch());
    input.dispatch_action_events();
    assert!(input.next_action_event().is_none());
    input.apply_key_event(KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Release,
    });
    input.apply_key_event(KeyEvent {
      key: Key::A,
      kind: KeyEventKind::Press,
    });
    input.dispatch_action_events();
    assert_eq!(input.next_action_event().unwrap().action, "test.a");
  }

  #[test]
  fn mouse_queries_track_position_buttons_and_focus_loss() {
    let mut input = InputService::new();
    assert_eq!(input.mouse_position(), None);
    assert!(!input.is_mouse_down(MouseButton::Middle));
    input.apply_system_event(&SystemEvent::Mouse(MouseEvent {
      kind: MouseEventKind::Press,
      button: Some(MouseButton::Middle),
      scroll: None,
      x: 7,
      y: 9,
    }));
    assert_eq!(input.mouse_position(), Some((7, 9)));
    assert!(input.is_mouse_down(MouseButton::Middle));
    input.apply_system_event(&SystemEvent::Focus(FocusEvent { gained: false }));
    assert!(!input.is_mouse_down(MouseButton::Middle));
    assert_eq!(input.mouse_position(), Some((7, 9)));
  }

  #[test]
  fn terminal_key_survives_resize_poll() {
    let mut input = InputService::new();
    let a = SystemEvent::TerminalKey(TerminalKeyEvent {
      code: TerminalKeyCode::Char('a'),
      ctrl: false,
      shift: false,
    });
    let b = SystemEvent::TerminalKey(TerminalKeyEvent {
      code: TerminalKeyCode::Char('b'),
      ctrl: false,
      shift: false,
    });
    input.queue_system_event(a);
    input.queue_system_event(SystemEvent::Resize(ResizeEvent {
      width: 100,
      height: 30,
    }));
    input.queue_system_event(b);

    let mut resize = None;
    input.poll_resize_events(|width, height| resize = Some((width, height)));

    assert_eq!(resize, Some((100, 30)));
    assert_eq!(input.drain_system_events(), vec![a, b]);
  }

  #[test]
  fn ownership_cleanup_drops_terminal_keys_but_keeps_resize_and_focus_observations() {
    let mut input = InputService::new();
    input.queue_system_event(SystemEvent::TerminalKey(TerminalKeyEvent {
      code: TerminalKeyCode::Enter,
      ctrl: false,
      shift: false,
    }));
    let resize = SystemEvent::Resize(ResizeEvent {
      width: 100,
      height: 30,
    });
    input.queue_system_event(resize);
    let focus = SystemEvent::Focus(FocusEvent { gained: false });
    input.queue_system_event(focus);
    input.poll();
    input.clear();
    assert_eq!(input.drain_system_events(), [resize, focus]);
    assert!(
      input
        .notifications()
        .iter()
        .any(|event| matches!(event, InputNotification::Focus { gained: false }))
    );
  }

  #[test]
  fn system_event_drain_keeps_input_beyond_the_frame_limit() {
    let mut input = InputService::new();
    for _ in 0..130 {
      input.queue_system_event(SystemEvent::TerminalKey(TerminalKeyEvent {
        code: TerminalKeyCode::Char('a'),
        ctrl: false,
        shift: false,
      }));
    }

    assert_eq!(input.drain_system_events().len(), 128);
    assert_eq!(input.drain_system_events().len(), 2);
  }

  #[test]
  fn system_event_observation_preserves_events_for_the_normal_consumer() {
    let mut input = InputService::new();
    let focus = SystemEvent::Focus(FocusEvent { gained: false });
    let key = SystemEvent::TerminalKey(TerminalKeyEvent {
      code: TerminalKeyCode::Char('a'),
      ctrl: false,
      shift: false,
    });
    input.queue_system_event(focus);
    input.queue_system_event(key);

    assert_eq!(input.drain_system_event_observations(128), vec![focus, key]);
    assert!(input.drain_system_event_observations(128).is_empty());
    assert_eq!(input.drain_system_events(), vec![focus, key]);
  }

  #[test]
  fn raw_mouse_capture_runs_alongside_system_events() {
    let mut input = InputService::new();
    assert!(!input.is_raw_mouse_capture_enabled());
    assert!(input.enable_raw_mouse_capture());
    assert!(!input.enable_raw_mouse_capture());

    let move_evt = SystemEvent::Mouse(MouseEvent {
      kind: MouseEventKind::Move,
      button: None,
      scroll: None,
      x: 10,
      y: 5,
    });
    let scroll_evt = SystemEvent::Mouse(MouseEvent {
      kind: MouseEventKind::Scroll,
      button: None,
      scroll: Some(ScrollDirection::Down),
      x: 20,
      y: 10,
    });
    input.queue_system_event(move_evt);
    input.queue_system_event(scroll_evt);

    let system_events = input.drain_system_events();
    assert_eq!(system_events, vec![move_evt, scroll_evt]);

    let raw_mouse = input.take_raw_mouse_events();
    assert_eq!(raw_mouse.len(), 2);
    assert!(matches!(raw_mouse[0].kind, MouseEventKind::Move));
    assert!(matches!(raw_mouse[1].kind, MouseEventKind::Scroll));

    assert!(input.take_raw_mouse_events().is_empty());
  }

  #[test]
  fn raw_mouse_capture_respects_focus() {
    let mut input = InputService::new();
    input.enable_raw_mouse_capture();

    input.focused = false;
    input.queue_system_event(SystemEvent::Mouse(MouseEvent {
      kind: MouseEventKind::Move,
      button: None,
      scroll: None,
      x: 1,
      y: 1,
    }));
    input.drain_system_events();
    assert!(input.take_raw_mouse_events().is_empty());

    input.focused = true;
    input.queue_system_event(SystemEvent::Mouse(MouseEvent {
      kind: MouseEventKind::Move,
      button: None,
      scroll: None,
      x: 2,
      y: 2,
    }));
    input.drain_system_events();
    assert_eq!(input.take_raw_mouse_events().len(), 1);
  }

  #[test]
  fn raw_mouse_disable_preserves_events_and_enable_starts_clean() {
    let mut input = InputService::new();
    input.enable_raw_mouse_capture();
    input.queue_system_event(SystemEvent::Mouse(MouseEvent {
      kind: MouseEventKind::Move,
      button: None,
      scroll: None,
      x: 3,
      y: 3,
    }));
    input.drain_system_events();
    assert!(input.disable_raw_mouse_capture());
    assert!(!input.disable_raw_mouse_capture());
    assert_eq!(input.take_raw_mouse_events().len(), 1);

    input.enable_raw_mouse_capture();
    assert!(input.take_raw_mouse_events().is_empty());
  }
  #[test]
  fn committed_text_and_editing_keys_keep_journal_order_across_focus_boundaries() {
    let mut input = InputService::new();
    let backspace = TerminalKeyEvent {
      code: TerminalKeyCode::Backspace,
      ctrl: false,
      shift: false,
    };
    input.queue_committed_text(CommittedTextEvent { text: "a".into() });
    input.queue_system_event(SystemEvent::TerminalKey(backspace));
    input.queue_committed_text(CommittedTextEvent { text: "b".into() });
    input.queue_system_event(SystemEvent::Focus(FocusEvent { gained: false }));
    input.queue_committed_text(CommittedTextEvent {
      text: "ignored".into(),
    });
    input.queue_system_event(SystemEvent::TerminalKey(backspace));
    input.queue_system_event(SystemEvent::Focus(FocusEvent { gained: true }));
    input.queue_committed_text(CommittedTextEvent { text: "c".into() });
    input.poll();
    assert_eq!(
      input.notifications(),
      &[
        InputNotification::Text { text: "a".into() },
        InputNotification::TerminalKey(backspace),
        InputNotification::Text { text: "b".into() },
        InputNotification::Focus { gained: false },
        InputNotification::Focus { gained: true },
        InputNotification::Text { text: "c".into() },
      ]
    );
  }
}
