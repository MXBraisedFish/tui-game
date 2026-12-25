//! Single-queue pure input state machine for keyboard, pointer, window, and text tracks.

use std::collections::{HashMap, HashSet, VecDeque};

use tg_core_input::{
  EventSeq, FunnelInputEvent, InputBackendKind, InputBackendStatus, InputTrigger, Key, KeyState,
  KeyTransition, KeyTransitionKind, ModifiersState, MouseButton, MouseEventKind, PointerEvent,
  Sequenced, TextInputEvent, TriggerEdge, TriggerTransition, WindowEvent, key_token,
};

/// An ordered, device-independent input event retained for the current frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputFrameEvent {
  /// A window focus, resize, or backend profile transition.
  Window(WindowEvent),
  /// A physical or synthetic keyboard state transition.
  Key {
    /// The device-independent key identity.
    key: Key,
    /// The pressed, held, or released state for this frame.
    state: KeyState,
    /// The modifier snapshot associated with this transition.
    modifiers: ModifiersState,
    /// The backend that produced this transition.
    source: InputBackendKind,
    /// Whether the transition was synthesized by a fallback or closing guard.
    synthetic: bool,
  },
  /// A pointer move, press, release, drag, hold, or scroll event.
  Pointer(PointerEvent),
  /// Committed text or a device-independent text editing command.
  Text(TextInputEvent),
}

#[derive(Clone, Copy)]
struct HeldKeyInfo {
  state: KeyState,
  frame: u64,
  source: InputBackendKind,
}

#[derive(Clone, Copy)]
struct HeldMouseInfo {
  frame: u64,
  active_in_frame: bool,
}

/// Pure single-threaded input state machine without device ownership or action mapping.
///
/// Feed [`Sequenced<FunnelInputEvent>`] via [`Self::ingest_funnel_events`] or
/// [`Self::push_funnel_event`], call [`Self::begin_frame`] at frame boundaries, and call
/// [`Self::poll`] to advance state and populate [`Self::frame_events`] and
/// [`Self::trigger_edges`].
pub struct InputService {
  queue: VecDeque<Sequenced<FunnelInputEvent>>,
  frame: u64,
  last_seq: EventSeq,
  backend_status: InputBackendStatus,
  focused: bool,
  focus_confirmed: bool,
  window_size: Option<(u16, u16)>,
  modifiers: ModifiersState,
  held_keys: HashMap<Key, HeldKeyInfo>,
  blocked_keys: HashSet<Key>,
  pressed_keys: HashSet<Key>,
  released_keys: HashSet<Key>,
  mouse_position: Option<(u16, u16)>,
  mouse_held_buttons: HashMap<MouseButton, HeldMouseInfo>,
  blocked_mouse_buttons: HashSet<MouseButton>,
  text_input_active: bool,
  suppress_text_this_frame: bool,
  frame_events: Vec<Sequenced<InputFrameEvent>>,
  trigger_transitions: Vec<TriggerTransition>,
  trigger_edges: Vec<TriggerEdge>,
  unfocused_trigger_releases: Vec<InputTrigger>,
  focus_lost_in_frame: bool,
  backend_generation_changed_in_frame: bool,
  raw_key_capture_enabled: bool,
  raw_key_events: VecDeque<KeyTransition>,
  raw_mouse_capture_enabled: bool,
  raw_mouse_events: VecDeque<PointerEvent>,
}

impl InputService {
  /// Create an input service with optimistic initial focus and empty queues.
  pub fn new() -> Self {
    Self {
      queue: VecDeque::new(),
      frame: 0,
      last_seq: EventSeq(0),
      backend_status: InputBackendStatus::default(),
      focused: true,
      focus_confirmed: false,
      window_size: None,
      modifiers: ModifiersState::default(),
      held_keys: HashMap::new(),
      blocked_keys: HashSet::new(),
      pressed_keys: HashSet::new(),
      released_keys: HashSet::new(),
      mouse_position: None,
      mouse_held_buttons: HashMap::new(),
      blocked_mouse_buttons: HashSet::new(),
      text_input_active: false,
      suppress_text_this_frame: false,
      frame_events: Vec::new(),
      trigger_transitions: Vec::new(),
      trigger_edges: Vec::new(),
      unfocused_trigger_releases: Vec::new(),
      focus_lost_in_frame: false,
      backend_generation_changed_in_frame: false,
      raw_key_capture_enabled: false,
      raw_key_events: VecDeque::new(),
      raw_mouse_capture_enabled: false,
      raw_mouse_events: VecDeque::new(),
    }
  }

  /// Append one sequenced funnel event to the input queue.
  pub fn push_funnel_event(&mut self, event: Sequenced<FunnelInputEvent>) {
    self.queue.push_back(event);
  }

  /// Append a batch of sequenced funnel events in arrival order.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_input::{
  ///   EventSeq, FunnelInputEvent, InputBackendKind, InputService, Key, KeyTransition,
  ///   KeyTransitionKind, ModifiersState, Sequenced,
  /// };
  ///
  /// let mut input = InputService::new();
  /// input.begin_frame();
  /// input.ingest_funnel_events([
  ///   Sequenced {
  ///     seq: EventSeq(1),
  ///     event: FunnelInputEvent::Key(KeyTransition {
  ///       key: Key::A,
  ///       kind: KeyTransitionKind::Press,
  ///       modifiers: ModifiersState::default(),
  ///       source: InputBackendKind::Mock,
  ///       synthetic: false,
  ///     }),
  ///   },
  ///   Sequenced {
  ///     seq: EventSeq(2),
  ///     event: FunnelInputEvent::Key(KeyTransition {
  ///       key: Key::A,
  ///       kind: KeyTransitionKind::Release,
  ///       modifiers: ModifiersState::default(),
  ///       source: InputBackendKind::Mock,
  ///       synthetic: false,
  ///     }),
  ///   },
  /// ]);
  /// input.poll();
  /// assert!(input.was_pressed(Key::A) && input.was_released(Key::A));
  /// assert!(!input.is_down(Key::A));
  /// ```
  pub fn ingest_funnel_events(
    &mut self,
    events: impl IntoIterator<Item = Sequenced<FunnelInputEvent>>,
  ) {
    self.queue.extend(events);
  }

  /// Start a new frame, clearing prior frame-local outputs while retaining physical held state.
  pub fn begin_frame(&mut self) {
    self.frame = self.frame.wrapping_add(1);
    self.pressed_keys.clear();
    self.released_keys.clear();
    self.frame_events.clear();
    self.trigger_transitions.clear();
    self.trigger_edges.clear();
    self.unfocused_trigger_releases.clear();
    self.focus_lost_in_frame = false;
    self.backend_generation_changed_in_frame = false;
    self.suppress_text_this_frame = false;
    for info in self.mouse_held_buttons.values_mut() {
      info.active_in_frame = false;
    }
  }

  /// Drain queued funnel events in sequence, then synthesize cross-frame held key and pointer
  /// hold events.
  pub fn poll(&mut self) {
    while let Some(sequenced) = self.queue.pop_front() {
      self.apply_funnel_event(sequenced);
    }
    self.advance_held_transitions();
  }

  /// Discard unconsumed queued events and current-frame outputs without breaking physical held
  /// key or pointer state consistency.
  pub fn clear(&mut self) {
    self.queue.clear();
    self.frame_events.clear();
    self.trigger_transitions.clear();
    self.trigger_edges.clear();
    self.unfocused_trigger_releases.clear();
    self.pressed_keys.clear();
    self.released_keys.clear();
    self.raw_key_events.clear();
    self.raw_mouse_events.clear();
    self.focus_lost_in_frame = false;
    self.backend_generation_changed_in_frame = false;
  }

  /// Return whether `key` is currently physically held down.
  pub fn is_down(&self, key: Key) -> bool {
    self.held_keys.contains_key(&key)
  }

  /// Return whether `key` transitioned to pressed during the current frame.
  pub fn was_pressed(&self, key: Key) -> bool {
    self.pressed_keys.contains(&key)
  }

  /// Return whether `key` transitioned to released during the current frame.
  pub fn was_released(&self, key: Key) -> bool {
    self.released_keys.contains(&key)
  }

  /// Return the frame-local state of `key` when it transitioned or remains held.
  pub fn key_state(&self, key: Key) -> Option<KeyState> {
    if self.pressed_keys.contains(&key) {
      return Some(KeyState::Pressed);
    }
    if self.released_keys.contains(&key) {
      return Some(KeyState::Released);
    }
    if self.held_keys.contains_key(&key) {
      return Some(KeyState::Held);
    }
    None
  }

  /// Return the latest modifier snapshot.
  pub fn modifiers(&self) -> ModifiersState {
    self.modifiers
  }

  /// Return the last known terminal-cell pointer position.
  pub fn mouse_position(&self) -> Option<(u16, u16)> {
    self.mouse_position
  }

  /// Return whether `button` is currently held down.
  pub fn is_mouse_down(&self, button: MouseButton) -> bool {
    self.mouse_held_buttons.contains_key(&button)
  }

  /// Return the latest input backend profile applied during polling.
  pub fn backend_status(&self) -> &InputBackendStatus {
    &self.backend_status
  }

  /// Return whether the application window is currently considered focused.
  pub fn is_focused(&self) -> bool {
    self.focused
  }

  /// Return whether a startup probe, focus report, or terminal input confirmed foreground ownership.
  ///
  /// Starts unconfirmed because terminals may omit an initial focus-gained report. Global hook
  /// transitions and resize events do not establish ownership on their own.
  pub fn has_confirmed_focus(&self) -> bool {
    self.focused && self.focus_confirmed
  }

  /// Apply a known startup focus result only while focus is still unconfirmed.
  ///
  /// Return `true` if the result was accepted. An unfocused result closes held
  /// inputs without inventing a window event. Subsequent window reports still
  /// take precedence. Skip this call when the platform probe is inconclusive.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_input::InputService;
  /// let mut input = InputService::new();
  /// assert!(input.confirm_initial_focus(false));
  /// assert!(!input.confirm_initial_focus(true));
  /// assert!(!input.is_focused());
  /// ```
  pub fn confirm_initial_focus(&mut self, focused: bool) -> bool {
    if self.focus_confirmed {
      return false;
    }
    self.focus_confirmed = true;
    self.focused = focused;
    if !focused {
      self.close_on_focus_loss(self.last_seq);
    }
    true
  }

  /// Return the last terminal dimensions reported by [`WindowEvent::Resized`].
  pub fn window_size(&self) -> Option<(u16, u16)> {
    self.window_size
  }

  /// Set whether a text or IME input consumer is currently active.
  pub fn set_text_input_active(&mut self, active: bool) {
    self.text_input_active = active;
  }

  /// Return whether a text or IME input consumer is currently active.
  pub fn is_text_input_active(&self) -> bool {
    self.text_input_active
  }

  /// Suppress text and editing events for the remainder of the current frame.
  ///
  /// Call when transitioning into text-input mode so the activating key does not leak into the
  /// newly focused text field, whether invoked before or after [`Self::poll`].
  pub fn suppress_text_for_current_frame(&mut self) {
    self.suppress_text_this_frame = true;
    self
      .frame_events
      .retain(|event| !matches!(event.event, InputFrameEvent::Text(_)));
  }

  /// Return the ordered frame events produced during the current frame.
  pub fn frame_events(&self) -> &[Sequenced<InputFrameEvent>] {
    &self.frame_events
  }

  /// Return keyboard and pointer trigger edges produced during the current frame for action
  /// resolution.
  pub fn trigger_transitions(&self) -> &[TriggerTransition] {
    &self.trigger_transitions
  }

  /// Return this frame's trigger transitions with the routing context at each edge.
  pub fn trigger_edges(&self) -> &[TriggerEdge] {
    &self.trigger_edges
  }

  fn record_trigger(&mut self, seq: EventSeq, trigger: InputTrigger, pressed: bool) {
    self
      .trigger_transitions
      .push(TriggerTransition { trigger, pressed });
    self.trigger_edges.push(TriggerEdge {
      seq,
      trigger,
      pressed,
      modifiers: self.modifiers,
      pointer_position: self.mouse_position,
    });
  }

  /// Return physical triggers released while unfocused during the current frame.
  pub fn unfocused_trigger_releases(&self) -> &[InputTrigger] {
    &self.unfocused_trigger_releases
  }

  /// Return whether focus transitioned to unfocused during the current frame.
  pub fn focus_lost_in_frame(&self) -> bool {
    self.focus_lost_in_frame
  }

  /// Return whether an input backend generation boundary occurred during the current frame.
  pub fn backend_generation_changed_in_frame(&self) -> bool {
    self.backend_generation_changed_in_frame
  }

  /// Enable raw key recording, clearing any stale buffer, and return whether the mode changed.
  pub fn enable_raw_key_capture(&mut self) -> bool {
    if self.raw_key_capture_enabled {
      return false;
    }
    self.raw_key_events.clear();
    self.raw_key_capture_enabled = true;
    true
  }

  /// Disable raw key recording while retaining already captured events, returning whether the mode
  /// changed.
  pub fn disable_raw_key_capture(&mut self) -> bool {
    if !self.raw_key_capture_enabled {
      return false;
    }
    self.raw_key_capture_enabled = false;
    true
  }

  /// Report whether raw key recording is enabled.
  pub fn is_raw_key_capture_enabled(&self) -> bool {
    self.raw_key_capture_enabled
  }

  /// Drain recorded raw key transitions.
  pub fn take_raw_key_events(&mut self) -> Vec<KeyTransition> {
    self.raw_key_events.drain(..).collect()
  }

  /// Enable raw pointer recording, clearing any stale buffer, and return whether the mode changed.
  pub fn enable_raw_mouse_capture(&mut self) -> bool {
    if self.raw_mouse_capture_enabled {
      return false;
    }
    self.raw_mouse_events.clear();
    self.raw_mouse_capture_enabled = true;
    true
  }

  /// Disable raw pointer recording while retaining already captured events, returning whether the
  /// mode changed.
  pub fn disable_raw_mouse_capture(&mut self) -> bool {
    if !self.raw_mouse_capture_enabled {
      return false;
    }
    self.raw_mouse_capture_enabled = false;
    true
  }

  /// Report whether raw pointer recording is enabled.
  pub fn is_raw_mouse_capture_enabled(&self) -> bool {
    self.raw_mouse_capture_enabled
  }

  /// Drain recorded raw pointer events.
  pub fn take_raw_mouse_events(&mut self) -> Vec<PointerEvent> {
    self.raw_mouse_events.drain(..).collect()
  }

  fn apply_funnel_event(&mut self, sequenced: Sequenced<FunnelInputEvent>) {
    let seq = sequenced.seq;
    if seq > self.last_seq {
      self.last_seq = seq;
    }
    match sequenced.event {
      FunnelInputEvent::Window(window_event) => self.apply_window_event(seq, window_event),
      FunnelInputEvent::Key(transition) => self.apply_key_transition(seq, transition),
      FunnelInputEvent::Pointer(pointer) => self.apply_pointer_event(seq, pointer),
      FunnelInputEvent::Text(text_event) => self.apply_text_event(seq, text_event),
      FunnelInputEvent::TerminalActivity => {
        self.focus_confirmed = true;
        if !self.focused {
          self.focused = true;
          self.frame_events.push(Sequenced {
            seq,
            event: InputFrameEvent::Window(WindowEvent::FocusChanged { focused: true }),
          });
        }
      }
    }
  }

  fn apply_window_event(&mut self, seq: EventSeq, event: WindowEvent) {
    match event {
      WindowEvent::FocusChanged { focused } => {
        self.focus_confirmed = true;
        if self.focused == focused {
          return;
        }
        if !focused {
          self.close_on_focus_loss(seq);
          self.focused = false;
          self.focus_lost_in_frame = true;
        } else {
          self.focused = true;
        }
        self.frame_events.push(Sequenced {
          seq,
          event: InputFrameEvent::Window(WindowEvent::FocusChanged { focused }),
        });
      }
      WindowEvent::Resized { width, height } => {
        self.window_size = Some((width, height));
        self.frame_events.push(Sequenced {
          seq,
          event: InputFrameEvent::Window(WindowEvent::Resized { width, height }),
        });
      }
      WindowEvent::BackendChanged(status) => {
        if status.generation != self.backend_status.generation {
          self.close_held_inputs(seq, false);
          // The previous backend can no longer deliver releases to unblock old triggers.
          self.blocked_keys.clear();
          self.blocked_mouse_buttons.clear();
          self.backend_generation_changed_in_frame = true;
        }
        self.backend_status = status.clone();
        self.frame_events.push(Sequenced {
          seq,
          event: InputFrameEvent::Window(WindowEvent::BackendChanged(status)),
        });
      }
    }
  }

  fn close_on_focus_loss(&mut self, seq: EventSeq) {
    self.close_held_inputs(seq, true);
    self.raw_key_events.clear();
    self.raw_mouse_events.clear();
  }

  fn close_held_inputs(&mut self, seq: EventSeq, block_until_release: bool) {
    self.modifiers = ModifiersState::default();
    let mut keys = self
      .held_keys
      .iter()
      .map(|(&key, &info)| (key, info))
      .collect::<Vec<_>>();
    keys.sort_by_key(|(key, _)| key_token(*key));
    for (key, info) in keys {
      if block_until_release {
        self.blocked_keys.insert(key);
      }
      self.released_keys.insert(key);
      self.frame_events.push(Sequenced {
        seq,
        event: InputFrameEvent::Key {
          key,
          state: KeyState::Released,
          modifiers: ModifiersState::default(),
          source: info.source,
          synthetic: true,
        },
      });
      self.record_trigger(seq, InputTrigger::Key(key), false);
    }
    self.held_keys.clear();

    let mut buttons = self.mouse_held_buttons.keys().copied().collect::<Vec<_>>();
    buttons.sort_unstable();
    for button in buttons {
      if block_until_release {
        self.blocked_mouse_buttons.insert(button);
      }
      self.frame_events.push(Sequenced {
        seq,
        event: InputFrameEvent::Pointer(PointerEvent {
          kind: MouseEventKind::Release,
          button: Some(button),
          scroll: None,
          position: self.mouse_position,
          modifiers: ModifiersState::default(),
        }),
      });
      self.record_trigger(seq, InputTrigger::Mouse(button), false);
    }
    self.mouse_held_buttons.clear();
  }

  fn apply_key_transition(&mut self, seq: EventSeq, transition: KeyTransition) {
    if !self.focused {
      match transition.kind {
        KeyTransitionKind::Release => {
          self.blocked_keys.remove(&transition.key);
          self
            .unfocused_trigger_releases
            .push(InputTrigger::Key(transition.key));
        }
        KeyTransitionKind::Press | KeyTransitionKind::Repeat => {
          self.blocked_keys.insert(transition.key);
        }
      }
      return;
    }

    if transition.kind == KeyTransitionKind::Release {
      self.blocked_keys.remove(&transition.key);
    }

    if self.blocked_keys.contains(&transition.key) {
      return;
    }

    if self.raw_key_capture_enabled {
      self.raw_key_events.push_back(transition);
    }

    match transition.kind {
      KeyTransitionKind::Press => {
        if self.held_keys.contains_key(&transition.key) {
          self.modifiers = self.effective_modifiers(transition.modifiers);
          return;
        }
        self.held_keys.insert(
          transition.key,
          HeldKeyInfo {
            state: KeyState::Pressed,
            frame: self.frame,
            source: transition.source,
          },
        );
        self.pressed_keys.insert(transition.key);
        self.modifiers = self.effective_modifiers(transition.modifiers);
        self.frame_events.push(Sequenced {
          seq,
          event: InputFrameEvent::Key {
            key: transition.key,
            state: KeyState::Pressed,
            modifiers: self.modifiers,
            source: transition.source,
            synthetic: transition.synthetic,
          },
        });
        self.record_trigger(seq, InputTrigger::Key(transition.key), true);
      }
      KeyTransitionKind::Repeat => {
        self.modifiers = self.effective_modifiers(transition.modifiers);
      }
      KeyTransitionKind::Release => {
        if self.held_keys.remove(&transition.key).is_some() {
          self.released_keys.insert(transition.key);
          self.modifiers = self.effective_modifiers(transition.modifiers);
          self.frame_events.push(Sequenced {
            seq,
            event: InputFrameEvent::Key {
              key: transition.key,
              state: KeyState::Released,
              modifiers: self.modifiers,
              source: transition.source,
              synthetic: transition.synthetic,
            },
          });
          self.record_trigger(seq, InputTrigger::Key(transition.key), false);
        } else {
          self.modifiers = self.effective_modifiers(transition.modifiers);
        }
      }
    }
  }

  fn apply_pointer_event(&mut self, seq: EventSeq, pointer: PointerEvent) {
    if !self.focused {
      // Primary terminal clicks with cell coordinates only come from direct terminal input.
      let direct_terminal_click = pointer.kind == MouseEventKind::Press
        && pointer.position.is_some()
        && matches!(
          pointer.button,
          Some(MouseButton::Left | MouseButton::Right | MouseButton::Middle)
        );
      if direct_terminal_click {
        self.focus_confirmed = true;
        self.focused = true;
        self.frame_events.push(Sequenced {
          seq,
          event: InputFrameEvent::Window(WindowEvent::FocusChanged { focused: true }),
        });
      } else {
        if let Some(button) = pointer.button {
          match pointer.kind {
            MouseEventKind::Release => {
              self.blocked_mouse_buttons.remove(&button);
              self
                .unfocused_trigger_releases
                .push(InputTrigger::Mouse(button));
            }
            MouseEventKind::Press => {
              self.blocked_mouse_buttons.insert(button);
            }
            _ => {}
          }
        }
        return;
      }
    }

    if matches!(pointer.kind, MouseEventKind::Press | MouseEventKind::Scroll)
      && pointer.position.is_some()
    {
      self.focus_confirmed = true;
    }
    if let Some(position) = pointer.position {
      self.mouse_position = Some(position);
    }
    self.modifiers = self.effective_modifiers(pointer.modifiers);

    if let Some(button) = pointer.button {
      match pointer.kind {
        MouseEventKind::Press => {
          if self.blocked_mouse_buttons.contains(&button) {
            return;
          }
          if self.raw_mouse_capture_enabled {
            self.raw_mouse_events.push_back(pointer);
          }
          let newly_pressed = !self.mouse_held_buttons.contains_key(&button);
          self.mouse_held_buttons.insert(
            button,
            HeldMouseInfo {
              frame: self.frame,
              active_in_frame: true,
            },
          );
          self.frame_events.push(Sequenced {
            seq,
            event: InputFrameEvent::Pointer(pointer),
          });
          if newly_pressed {
            self.record_trigger(seq, InputTrigger::Mouse(button), true);
          }
        }
        MouseEventKind::Release => {
          let was_blocked = self.blocked_mouse_buttons.remove(&button);
          let was_held = self.mouse_held_buttons.remove(&button).is_some();
          if was_blocked && !was_held {
            return;
          }
          if self.raw_mouse_capture_enabled {
            self.raw_mouse_events.push_back(pointer);
          }
          self.frame_events.push(Sequenced {
            seq,
            event: InputFrameEvent::Pointer(pointer),
          });
          if was_held {
            self.record_trigger(seq, InputTrigger::Mouse(button), false);
          }
        }
        MouseEventKind::Drag => {
          if self.blocked_mouse_buttons.contains(&button) {
            return;
          }
          if let Some(info) = self.mouse_held_buttons.get_mut(&button) {
            info.active_in_frame = true;
          }
          if self.raw_mouse_capture_enabled {
            self.raw_mouse_events.push_back(pointer);
          }
          self.frame_events.push(Sequenced {
            seq,
            event: InputFrameEvent::Pointer(pointer),
          });
        }
        MouseEventKind::Move | MouseEventKind::Hold | MouseEventKind::Scroll => {
          if self.raw_mouse_capture_enabled {
            self.raw_mouse_events.push_back(pointer);
          }
          self.frame_events.push(Sequenced {
            seq,
            event: InputFrameEvent::Pointer(pointer),
          });
        }
      }
    } else {
      if self.raw_mouse_capture_enabled {
        self.raw_mouse_events.push_back(pointer);
      }
      self.frame_events.push(Sequenced {
        seq,
        event: InputFrameEvent::Pointer(pointer),
      });
    }
  }

  fn apply_text_event(&mut self, seq: EventSeq, text_event: TextInputEvent) {
    if !self.focused {
      return;
    }
    if matches!(&text_event, TextInputEvent::Commit { text, .. } if text.is_empty()) {
      return;
    }
    self.focus_confirmed = true;
    if self.suppress_text_this_frame {
      return;
    }
    self.frame_events.push(Sequenced {
      seq,
      event: InputFrameEvent::Text(text_event),
    });
  }

  fn advance_held_transitions(&mut self) {
    let mut keys = self
      .held_keys
      .iter()
      .filter(|(_, info)| info.state == KeyState::Pressed && info.frame != self.frame)
      .map(|(&key, &info)| (key, info))
      .collect::<Vec<_>>();
    keys.sort_by_key(|(key, _)| key_token(*key));
    for (key, info) in keys {
      if let Some(entry) = self.held_keys.get_mut(&key) {
        entry.state = KeyState::Held;
      }
      self.frame_events.push(Sequenced {
        seq: self.last_seq,
        event: InputFrameEvent::Key {
          key,
          state: KeyState::Held,
          modifiers: self.modifiers,
          source: info.source,
          synthetic: true,
        },
      });
    }

    if !self.focused {
      return;
    }

    let mut buttons = self
      .mouse_held_buttons
      .iter()
      .filter(|(_, info)| info.frame != self.frame && !info.active_in_frame)
      .map(|(&button, _)| button)
      .collect::<Vec<_>>();
    buttons.sort_unstable();
    for button in buttons {
      if let Some(info) = self.mouse_held_buttons.get_mut(&button) {
        info.active_in_frame = true;
      }
      let hold = PointerEvent {
        kind: MouseEventKind::Hold,
        button: Some(button),
        scroll: None,
        position: self.mouse_position,
        modifiers: self.modifiers,
      };
      if self.raw_mouse_capture_enabled {
        self.raw_mouse_events.push_back(hold);
      }
      self.frame_events.push(Sequenced {
        seq: self.last_seq,
        event: InputFrameEvent::Pointer(hold),
      });
    }
  }

  fn effective_modifiers(&self, reported: ModifiersState) -> ModifiersState {
    ModifiersState {
      shift: reported.shift
        || self.held_keys.contains_key(&Key::LeftShift)
        || self.held_keys.contains_key(&Key::RightShift),
      ctrl: reported.ctrl
        || self.held_keys.contains_key(&Key::LeftCtrl)
        || self.held_keys.contains_key(&Key::RightCtrl),
      alt: reported.alt
        || self.held_keys.contains_key(&Key::LeftAlt)
        || self.held_keys.contains_key(&Key::RightAlt),
      meta: reported.meta
        || self.held_keys.contains_key(&Key::LeftMeta)
        || self.held_keys.contains_key(&Key::RightMeta),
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
  use tg_core_input::{EditCommand, ScrollDirection};

  fn seq(n: u64, event: FunnelInputEvent) -> Sequenced<FunnelInputEvent> {
    Sequenced {
      seq: EventSeq(n),
      event,
    }
  }

  fn key_evt(n: u64, key: Key, kind: KeyTransitionKind) -> Sequenced<FunnelInputEvent> {
    seq(
      n,
      FunnelInputEvent::Key(KeyTransition {
        key,
        kind,
        modifiers: ModifiersState::default(),
        source: InputBackendKind::Mock,
        synthetic: false,
      }),
    )
  }

  fn pointer_evt(
    n: u64,
    kind: MouseEventKind,
    button: Option<MouseButton>,
    position: Option<(u16, u16)>,
  ) -> Sequenced<FunnelInputEvent> {
    seq(
      n,
      FunnelInputEvent::Pointer(PointerEvent {
        kind,
        button,
        scroll: None,
        position,
        modifiers: ModifiersState::default(),
      }),
    )
  }

  #[test]
  fn startup_focus_is_accepted_once_and_window_reports_override_it() {
    for focused in [true, false] {
      let mut input = InputService::new();
      assert!(!input.has_confirmed_focus());
      assert!(input.confirm_initial_focus(focused));
      assert!(!input.confirm_initial_focus(!focused));
      assert_eq!(input.is_focused(), focused);
      assert_eq!(input.has_confirmed_focus(), focused);
      assert!(input.frame_events().is_empty());

      input.begin_frame();
      input.push_funnel_event(seq(
        1,
        FunnelInputEvent::Window(WindowEvent::FocusChanged { focused: !focused }),
      ));
      input.poll();
      assert_eq!(input.is_focused(), !focused);
      assert_eq!(input.has_confirmed_focus(), !focused);
      assert!(!input.confirm_initial_focus(focused));
    }
  }

  #[test]
  fn terminal_evidence_prevents_a_late_startup_probe_from_changing_focus() {
    for (event, focused) in [
      (FunnelInputEvent::TerminalActivity, true),
      (
        FunnelInputEvent::Window(WindowEvent::FocusChanged { focused: true }),
        true,
      ),
      (
        FunnelInputEvent::Window(WindowEvent::FocusChanged { focused: false }),
        false,
      ),
    ] {
      let mut input = InputService::new();
      input.begin_frame();
      input.push_funnel_event(seq(1, event));
      input.poll();
      assert!(!input.confirm_initial_focus(!focused));
      assert_eq!(input.is_focused(), focused);
      assert_eq!(input.has_confirmed_focus(), focused);
    }
  }

  #[test]
  fn terminal_activity_recovers_focus_when_focus_gained_was_missed() {
    let mut input = InputService::new();
    assert!(input.confirm_initial_focus(false));
    assert!(!input.is_focused());
    assert!(!input.has_confirmed_focus());

    input.begin_frame();
    input.ingest_funnel_events([
      seq(1, FunnelInputEvent::TerminalActivity),
      key_evt(2, Key::Down, KeyTransitionKind::Press),
    ]);
    input.poll();

    assert!(input.is_focused());
    assert!(input.has_confirmed_focus());
    assert!(input.was_pressed(Key::Down));
    assert!(matches!(
      input.frame_events()[0].event,
      InputFrameEvent::Window(WindowEvent::FocusChanged { focused: true })
    ));
    assert!(matches!(
      input.frame_events()[1].event,
      InputFrameEvent::Key {
        key: Key::Down,
        state: KeyState::Pressed,
        ..
      }
    ));
  }

  #[test]
  fn direct_terminal_primary_click_recovers_focus_while_positionless_side_click_stays_blocked() {
    let mut input = InputService::new();
    assert!(input.confirm_initial_focus(false));
    assert!(!input.is_focused());

    // Positionless side-button press while unfocused remains ignored and blocked.
    input.begin_frame();
    input.push_funnel_event(pointer_evt(
      1,
      MouseEventKind::Press,
      Some(MouseButton::Back),
      None,
    ));
    input.poll();
    assert!(!input.is_focused());
    assert!(input.frame_events().is_empty());

    // A positioned primary click from the terminal recovers focus and delivers the press.
    input.begin_frame();
    input.push_funnel_event(pointer_evt(
      2,
      MouseEventKind::Press,
      Some(MouseButton::Left),
      Some((10, 5)),
    ));
    input.poll();
    assert!(input.is_focused());
    assert!(input.has_confirmed_focus());
    assert!(input.is_mouse_down(MouseButton::Left));
    assert!(matches!(
      input.frame_events()[0].event,
      InputFrameEvent::Window(WindowEvent::FocusChanged { focused: true })
    ));
    assert!(matches!(
      input.frame_events()[1].event,
      InputFrameEvent::Pointer(PointerEvent {
        kind: MouseEventKind::Press,
        button: Some(MouseButton::Left),
        position: Some((10, 5)),
        ..
      })
    ));
  }

  #[test]
  fn unfocused_startup_closes_unconfirmed_keys_and_positionless_buttons() {
    let mut input = InputService::new();
    input.enable_raw_key_capture();
    input.enable_raw_mouse_capture();
    input.begin_frame();
    input.ingest_funnel_events([
      key_evt(1, Key::LeftCtrl, KeyTransitionKind::Press),
      pointer_evt(2, MouseEventKind::Press, Some(MouseButton::Back), None),
    ]);
    input.poll();
    assert!(input.is_down(Key::LeftCtrl) && input.is_mouse_down(MouseButton::Back));
    input.begin_frame();
    assert!(input.confirm_initial_focus(false));
    assert!(!input.is_down(Key::LeftCtrl) && !input.is_mouse_down(MouseButton::Back));
    assert!(input.was_released(Key::LeftCtrl) && input.modifiers().is_empty());
    assert!(input.take_raw_key_events().is_empty());
    assert!(input.take_raw_mouse_events().is_empty());
    assert_eq!(input.trigger_edges().len(), 2);
    assert!(
      input
        .trigger_edges()
        .iter()
        .all(|edge| !edge.pressed && edge.seq == EventSeq(2))
    );
  }

  #[test]
  fn trigger_edges_retain_the_original_position_modifiers_and_boundary() {
    let mut input = InputService::new();
    input.begin_frame();
    input.ingest_funnel_events([
      pointer_evt(
        1,
        MouseEventKind::Press,
        Some(MouseButton::Left),
        Some((60, 4)),
      ),
      pointer_evt(2, MouseEventKind::Move, None, Some((5, 4))),
      key_evt(3, Key::LeftCtrl, KeyTransitionKind::Press),
      pointer_evt(
        4,
        MouseEventKind::Press,
        Some(MouseButton::Right),
        Some((7, 2)),
      ),
      seq(
        5,
        FunnelInputEvent::Window(WindowEvent::FocusChanged { focused: false }),
      ),
    ]);
    input.poll();
    let edges = input.trigger_edges();
    assert_eq!(edges[0].seq, EventSeq(1));
    assert_eq!(edges[0].pointer_position, Some((60, 4)));
    assert_eq!(
      (edges[1].seq, edges[1].pointer_position),
      (EventSeq(3), Some((5, 4)))
    );
    assert!(edges[1].modifiers.ctrl && edges[2].modifiers.ctrl);
    assert_eq!(
      (edges[2].seq, edges[2].pointer_position),
      (EventSeq(4), Some((7, 2)))
    );
    assert_eq!(edges.len(), 6);
    assert!(
      edges[3..]
        .iter()
        .all(|edge| edge.seq == EventSeq(5) && !edge.pressed && edge.modifiers.is_empty())
    );
    assert_eq!(
      edges
        .iter()
        .map(|edge| (edge.trigger, edge.pressed))
        .collect::<Vec<_>>(),
      input
        .trigger_transitions()
        .iter()
        .map(|edge| (edge.trigger, edge.pressed))
        .collect::<Vec<_>>()
    );
    input.clear();
    assert!(input.trigger_edges().is_empty());
    input.begin_frame();
    assert!(input.trigger_edges().is_empty());
  }

  #[test]
  fn single_queue_preserves_order_and_updates_window_size_and_modifiers() {
    let mut input = InputService::new();
    input.begin_frame();
    input.ingest_funnel_events([
      seq(
        1,
        FunnelInputEvent::Window(WindowEvent::Resized {
          width: 120,
          height: 40,
        }),
      ),
      key_evt(2, Key::LeftCtrl, KeyTransitionKind::Press),
      seq(
        3,
        FunnelInputEvent::Text(TextInputEvent::Commit {
          text: "hi".into(),
          is_paste: false,
        }),
      ),
      seq(
        4,
        FunnelInputEvent::Text(TextInputEvent::Edit(EditCommand::Backspace)),
      ),
    ]);
    input.poll();

    assert_eq!(input.window_size(), Some((120, 40)));
    assert!(input.modifiers().ctrl);
    assert!(input.has_confirmed_focus());
    let seqs: Vec<_> = input.frame_events().iter().map(|e| e.seq.0).collect();
    assert_eq!(seqs, vec![1, 2, 3, 4]);
    assert!(matches!(
      &input.frame_events()[0].event,
      InputFrameEvent::Window(WindowEvent::Resized {
        width: 120,
        height: 40
      })
    ));
    assert!(matches!(
      &input.frame_events()[1].event,
      InputFrameEvent::Key {
        key: Key::LeftCtrl,
        state: KeyState::Pressed,
        ..
      }
    ));
    assert!(matches!(
      &input.frame_events()[2].event,
      InputFrameEvent::Text(TextInputEvent::Commit { text, is_paste: false }) if text == "hi"
    ));
    assert!(matches!(
      &input.frame_events()[3].event,
      InputFrameEvent::Text(TextInputEvent::Edit(EditCommand::Backspace))
    ));
  }

  #[test]
  fn focus_loss_closes_keys_and_pointer_before_emitting_focus_lost_and_tracks_unfocused_releases() {
    let mut input = InputService::new();
    input.enable_raw_key_capture();
    input.enable_raw_mouse_capture();

    input.begin_frame();
    input.ingest_funnel_events([
      key_evt(1, Key::A, KeyTransitionKind::Press),
      pointer_evt(
        2,
        MouseEventKind::Press,
        Some(MouseButton::Left),
        Some((4, 6)),
      ),
    ]);
    input.poll();
    assert!(input.is_down(Key::A));
    assert!(input.is_mouse_down(MouseButton::Left));
    assert_eq!(input.mouse_position(), Some((4, 6)));

    // Focus loss must close held keys and mouse buttons BEFORE emitting FocusChanged(false)
    // and clear raw capture buffers.
    input.begin_frame();
    input.push_funnel_event(seq(
      3,
      FunnelInputEvent::Window(WindowEvent::FocusChanged { focused: false }),
    ));
    input.poll();

    assert!(!input.is_focused());
    assert!(!input.has_confirmed_focus());
    assert!(input.focus_lost_in_frame());
    assert!(!input.is_down(Key::A));
    assert!(!input.is_mouse_down(MouseButton::Left));
    assert!(input.take_raw_key_events().is_empty());
    assert!(input.take_raw_mouse_events().is_empty());
    assert_eq!(input.frame_events().len(), 3);
    assert!(matches!(
      input.frame_events()[0].event,
      InputFrameEvent::Key {
        key: Key::A,
        state: KeyState::Released,
        synthetic: true,
        ..
      }
    ));
    assert!(matches!(
      input.frame_events()[1].event,
      InputFrameEvent::Pointer(PointerEvent {
        kind: MouseEventKind::Release,
        button: Some(MouseButton::Left),
        position: Some((4, 6)),
        ..
      })
    ));
    assert!(matches!(
      input.frame_events()[2].event,
      InputFrameEvent::Window(WindowEvent::FocusChanged { focused: false })
    ));
    assert_eq!(
      input.trigger_transitions(),
      &[
        TriggerTransition {
          trigger: InputTrigger::Key(Key::A),
          pressed: false,
        },
        TriggerTransition {
          trigger: InputTrigger::Mouse(MouseButton::Left),
          pressed: false,
        },
      ]
    );

    // While unfocused, presses are ignored and releases are recorded for ActionService unblocking.
    input.begin_frame();
    input.ingest_funnel_events([
      key_evt(4, Key::B, KeyTransitionKind::Press),
      key_evt(5, Key::A, KeyTransitionKind::Release),
      pointer_evt(
        6,
        MouseEventKind::Release,
        Some(MouseButton::Left),
        Some((4, 6)),
      ),
    ]);
    input.poll();
    assert!(input.frame_events().is_empty());
    assert!(!input.is_down(Key::B));
    assert_eq!(
      input.unfocused_trigger_releases(),
      &[
        InputTrigger::Key(Key::A),
        InputTrigger::Mouse(MouseButton::Left),
      ]
    );

    // After regaining focus, A (released while unfocused) works, while B (pressed while unfocused)
    // remains blocked until released.
    input.begin_frame();
    input.ingest_funnel_events([
      seq(
        7,
        FunnelInputEvent::Window(WindowEvent::FocusChanged { focused: true }),
      ),
      key_evt(8, Key::A, KeyTransitionKind::Press),
      key_evt(9, Key::B, KeyTransitionKind::Press),
    ]);
    input.poll();
    assert!(input.is_down(Key::A));
    assert!(!input.is_down(Key::B));
    assert!(input.has_confirmed_focus());
  }

  #[test]
  fn backend_generation_change_closes_previous_stream_and_accepts_new_inputs() {
    let mut input = InputService::new();
    input.begin_frame();
    input.ingest_funnel_events([
      key_evt(1, Key::A, KeyTransitionKind::Press),
      pointer_evt(2, MouseEventKind::Press, Some(MouseButton::Back), None),
    ]);
    input.poll();

    let next_status = InputBackendStatus {
      active_backend: InputBackendKind::GlobalHook,
      generation: 1,
      ..Default::default()
    };
    input.begin_frame();
    input.ingest_funnel_events([
      seq(
        3,
        FunnelInputEvent::Window(WindowEvent::BackendChanged(next_status.clone())),
      ),
      key_evt(4, Key::A, KeyTransitionKind::Press),
    ]);
    input.poll();

    assert!(input.backend_generation_changed_in_frame());
    assert_eq!(input.backend_status(), &next_status);
    assert!(input.is_down(Key::A));
    assert!(!input.is_mouse_down(MouseButton::Back));
    assert_eq!(
      input.trigger_transitions(),
      &[
        TriggerTransition {
          trigger: InputTrigger::Key(Key::A),
          pressed: false,
        },
        TriggerTransition {
          trigger: InputTrigger::Mouse(MouseButton::Back),
          pressed: false,
        },
        TriggerTransition {
          trigger: InputTrigger::Key(Key::A),
          pressed: true,
        },
      ]
    );

    // Same-generation backend status update does not close held inputs.
    input.begin_frame();
    input.push_funnel_event(seq(
      5,
      FunnelInputEvent::Window(WindowEvent::BackendChanged(next_status)),
    ));
    input.poll();
    assert!(!input.backend_generation_changed_in_frame());
    assert!(input.is_down(Key::A));
  }

  #[test]
  fn cross_frame_key_held_and_mouse_hold_are_synthesized_cleanly() {
    let mut input = InputService::new();
    input.begin_frame();
    input.ingest_funnel_events([
      key_evt(1, Key::Space, KeyTransitionKind::Press),
      pointer_evt(
        2,
        MouseEventKind::Press,
        Some(MouseButton::Left),
        Some((3, 5)),
      ),
    ]);
    input.poll();
    // Same frame as Press: no Held or Hold synthesized yet.
    assert_eq!(input.frame_events().len(), 2);

    // Frame 2: keyboard emits Held once; mouse emits Hold.
    input.begin_frame();
    input.poll();
    assert_eq!(input.frame_events().len(), 2);
    assert!(matches!(
      input.frame_events()[0].event,
      InputFrameEvent::Key {
        key: Key::Space,
        state: KeyState::Held,
        synthetic: true,
        ..
      }
    ));
    assert!(matches!(
      input.frame_events()[1].event,
      InputFrameEvent::Pointer(PointerEvent {
        kind: MouseEventKind::Hold,
        button: Some(MouseButton::Left),
        position: Some((3, 5)),
        ..
      })
    ));

    // Frame 3: keyboard Held is not repeated; mouse Hold continues while held without Drag.
    input.begin_frame();
    input.poll();
    assert_eq!(input.frame_events().len(), 1);
    assert!(matches!(
      input.frame_events()[0].event,
      InputFrameEvent::Pointer(PointerEvent {
        kind: MouseEventKind::Hold,
        button: Some(MouseButton::Left),
        ..
      })
    ));

    // Frame 4: Drag suppresses redundant Hold for that frame.
    input.begin_frame();
    input.push_funnel_event(pointer_evt(
      3,
      MouseEventKind::Drag,
      Some(MouseButton::Left),
      Some((4, 5)),
    ));
    input.poll();
    assert_eq!(input.frame_events().len(), 1);
    assert!(matches!(
      input.frame_events()[0].event,
      InputFrameEvent::Pointer(PointerEvent {
        kind: MouseEventKind::Drag,
        position: Some((4, 5)),
        ..
      })
    ));
  }

  #[test]
  fn entering_text_mode_suppresses_same_frame_character_leak_both_before_and_after_poll() {
    let mut input = InputService::new();
    assert!(!input.is_text_input_active());

    // Suppress before poll:
    input.begin_frame();
    input.set_text_input_active(true);
    assert!(input.is_text_input_active());
    input.suppress_text_for_current_frame();
    input.ingest_funnel_events([
      key_evt(1, Key::T, KeyTransitionKind::Press),
      seq(
        2,
        FunnelInputEvent::Text(TextInputEvent::Commit {
          text: "t".into(),
          is_paste: false,
        }),
      ),
    ]);
    input.poll();
    assert_eq!(input.frame_events().len(), 1);
    assert!(matches!(
      input.frame_events()[0].event,
      InputFrameEvent::Key { key: Key::T, .. }
    ));

    // Next frame resets suppression and admits text normally.
    input.begin_frame();
    input.push_funnel_event(seq(
      3,
      FunnelInputEvent::Text(TextInputEvent::Commit {
        text: "ok".into(),
        is_paste: false,
      }),
    ));
    input.poll();
    assert!(matches!(
      &input.frame_events()[0].event,
      InputFrameEvent::Text(TextInputEvent::Commit { text, .. }) if text == "ok"
    ));

    // Suppress after poll strips already-emitted Text events from frame_events.
    input.begin_frame();
    input.ingest_funnel_events([
      key_evt(4, Key::C, KeyTransitionKind::Press),
      seq(
        5,
        FunnelInputEvent::Text(TextInputEvent::Commit {
          text: "c".into(),
          is_paste: false,
        }),
      ),
    ]);
    input.poll();
    assert_eq!(input.frame_events().len(), 2);
    input.suppress_text_for_current_frame();
    assert_eq!(input.frame_events().len(), 1);
    assert!(matches!(
      input.frame_events()[0].event,
      InputFrameEvent::Key { key: Key::C, .. }
    ));
  }

  #[test]
  fn raw_key_and_mouse_capture_toggle_cleanly() {
    let mut input = InputService::new();
    assert!(input.enable_raw_key_capture());
    assert!(!input.enable_raw_key_capture());
    assert!(input.enable_raw_mouse_capture());
    assert!(!input.enable_raw_mouse_capture());

    input.begin_frame();
    input.ingest_funnel_events([
      key_evt(1, Key::LeftCtrl, KeyTransitionKind::Press),
      seq(
        2,
        FunnelInputEvent::Pointer(PointerEvent {
          kind: MouseEventKind::Scroll,
          button: None,
          scroll: Some(ScrollDirection::Down),
          position: Some((9, 2)),
          modifiers: ModifiersState::default(),
        }),
      ),
    ]);
    input.poll();

    assert!(input.disable_raw_key_capture());
    assert!(!input.disable_raw_key_capture());
    assert!(input.disable_raw_mouse_capture());
    assert!(!input.disable_raw_mouse_capture());

    let raw_keys = input.take_raw_key_events();
    let raw_mouse = input.take_raw_mouse_events();
    assert_eq!(raw_keys.len(), 1);
    assert_eq!(raw_keys[0].key, Key::LeftCtrl);
    assert_eq!(raw_mouse.len(), 1);
    assert_eq!(raw_mouse[0].scroll, Some(ScrollDirection::Down));
  }

  #[test]
  fn clear_drops_pending_queue_and_frame_output_while_preserving_held_physical_state() {
    let mut input = InputService::new();
    input.begin_frame();
    input.ingest_funnel_events([
      key_evt(1, Key::A, KeyTransitionKind::Press),
      pointer_evt(
        2,
        MouseEventKind::Press,
        Some(MouseButton::Left),
        Some((2, 3)),
      ),
    ]);
    input.poll();

    // Queue another event that has not been polled yet, then clear.
    input.push_funnel_event(key_evt(3, Key::B, KeyTransitionKind::Press));
    input.clear();

    assert!(input.frame_events().is_empty());
    assert!(input.trigger_transitions().is_empty());
    assert!(!input.was_pressed(Key::A));
    // Physical held state stays consistent.
    assert!(input.is_down(Key::A));
    assert!(input.is_mouse_down(MouseButton::Left));
    assert_eq!(input.key_state(Key::A), Some(KeyState::Held));

    // Queued B press was discarded by clear(); subsequent release of A still emits cleanly.
    input.begin_frame();
    input.push_funnel_event(key_evt(4, Key::A, KeyTransitionKind::Release));
    input.poll();
    assert!(!input.is_down(Key::B));
    assert!(!input.is_down(Key::A));
    assert!(input.was_released(Key::A));
    assert_eq!(
      input.trigger_transitions(),
      &[TriggerTransition {
        trigger: InputTrigger::Key(Key::A),
        pressed: false,
      }]
    );
  }
}
