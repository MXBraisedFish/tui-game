//! Serialize backend decisions, event delivery and overflow under one lock.

use super::{global::HookMode, terminal};
use std::collections::{HashSet, VecDeque};
use tg_core_input::{
  EditCommand, EventSeq, FunnelInputEvent as Input, InputBackendKind, InputBackendStatus,
  InputCapabilities, Key, KeyEvent, KeyEventKind, KeyTransition, KeyTransitionKind as Kind,
  ModifiersState, MouseButton, MouseEventKind, PointerCapabilities, PointerEvent, PointerTier,
  Sequenced, TextInputEvent, WindowEvent,
};
use tg_service_async::{WakeChannel, WakeHandle, next_event_seq};
use tg_service_terminal::{
  KeyboardEnhancementStatus, TerminalEvent, TerminalKeyCode, TerminalKeyEventKind,
  TerminalRawKeyEvent,
};

pub(super) struct Stream {
  events: WakeChannel<Sequenced<Input>>,
  overflow: VecDeque<Sequenced<Input>>,
  wake: WakeHandle,
  pub(super) status: InputBackendStatus,
  keyboard: KeyboardEnhancementStatus,
  focused: bool,
  pub(super) restrict_repeats: bool,
  hook_mode: Option<HookMode>,
  hook_down: HashSet<Key>,
  hook_pointer_down: HashSet<MouseButton>,
  released_while_away: Vec<Input>,
  pointer_enabled: bool,
  basic_clicks_only: bool,
  last_pointer_position: Option<(u16, u16)>,
  last_modifiers: ModifiersState,
}

impl Stream {
  pub(super) fn new(wake: WakeHandle, capacity: usize) -> Self {
    let mut stream = Self {
      events: WakeChannel::bounded(capacity, wake.clone()),
      overflow: VecDeque::new(),
      wake,
      status: InputBackendStatus::default(),
      keyboard: KeyboardEnhancementStatus::Disabled,
      focused: true,
      restrict_repeats: false,
      hook_mode: None,
      hook_down: HashSet::new(),
      hook_pointer_down: HashSet::new(),
      released_while_away: Vec::new(),
      pointer_enabled: true,
      basic_clicks_only: false,
      last_pointer_position: None,
      last_modifiers: Default::default(),
    };
    stream.refresh_pointer();
    stream
  }

  pub(super) fn set_pointer_enabled(&mut self, enabled: bool) {
    self.pointer_enabled = enabled;
    self.update_pointer();
  }

  pub(super) fn set_basic_clicks_only(&mut self, basic: bool) {
    self.basic_clicks_only = basic;
    self.update_pointer();
  }

  fn update_pointer(&mut self) {
    let previous = self.status.pointer_tier;
    self.refresh_pointer();
    if previous != self.status.pointer_tier && self.status.generation != 0 {
      self.backend_changed();
    }
  }

  fn refresh_pointer(&mut self) {
    use PointerTier::*;
    let tier = if !self.pointer_enabled {
      Unavailable
    } else if self.basic_clicks_only {
      BasicClicks
    } else if self.status.global_hook_enabled {
      FullWithSideButtons
    } else {
      TerminalStandard
    };
    let motion = matches!(tier, FullWithSideButtons | TerminalStandard);
    self.status.pointer_tier = tier;
    self.status.pointer_capabilities = PointerCapabilities {
      available: self.pointer_enabled,
      cell_coordinates: self.pointer_enabled,
      hover_motion: motion,
      drag: motion,
      scroll: self.pointer_enabled,
      extra_buttons: tier == FullWithSideButtons,
    };
    if tier != FullWithSideButtons {
      self.hook_pointer_down.clear();
      self
        .released_while_away
        .retain(|event| !matches!(event, Input::Pointer(_)));
    }
    if !self.pointer_enabled {
      self.last_pointer_position = None;
    }
  }

  fn backend_changed(&mut self) {
    self.send(Input::Window(WindowEvent::BackendChanged(
      self.status.clone(),
    )));
  }

  pub(super) fn begin(
    &mut self,
    keyboard: KeyboardEnhancementStatus,
    hook: Result<HookMode, &'static str>,
  ) {
    self.keyboard = keyboard;
    self.focused = true;
    self.hook_mode = hook.ok();
    self.status.global_hook_enabled = hook.is_ok();
    self.status.global_hook_observed = false;
    self.last_pointer_position = None;
    self.last_modifiers = Default::default();
    self.hook_pointer_down.clear();
    self.select_terminal(hook.err().map(str::to_owned), true);
  }

  fn select_terminal(&mut self, reason: Option<String>, new_stream: bool) {
    use KeyboardEnhancementStatus::{KittyEnhanced, WindowsNative};
    let native = matches!(self.keyboard, WindowsNative | KittyEnhanced);
    self.refresh_pointer();
    self.hook_down.clear();
    self.released_while_away.clear();
    self.status.active_backend = if native {
      InputBackendKind::TerminalNative
    } else {
      InputBackendKind::TerminalBasic
    };
    self.status.capabilities = InputCapabilities {
      real_key_release: native,
      key_repeat: native,
      modifier_sides: self.keyboard == KittyEnhanced,
      confirmed_focus: true,
      committed_text: true,
      bracketed_paste: self.keyboard != WindowsNative,
    };
    self.status.fallback_reason = if native {
      reason
    } else {
      Some(format!(
        "Basic terminal ({:?}){}",
        self.keyboard,
        reason.map_or_else(String::new, |why| format!(", {why}"))
      ))
    };
    if new_stream {
      self.status.generation += 1;
    }
    self.backend_changed();
  }

  pub(super) fn hook_failed(&mut self, reason: String) {
    if self.status.active_backend == InputBackendKind::GlobalHook {
      self.last_modifiers = ModifiersState::default();
    }
    self.hook_mode = None;
    self.status.global_hook_enabled = false;
    self.select_terminal(
      Some(reason),
      self.status.active_backend == InputBackendKind::GlobalHook,
    );
  }

  pub(super) fn global_key(&mut self, event: KeyEvent) {
    if self.hook_mode != Some(HookMode::Full)
      || (!self.status.global_hook_observed && matches!(event.key, Key::Unknown(_)))
    {
      return;
    }
    if !self.focused {
      if event.kind == KeyEventKind::Release && self.hook_down.remove(&event.key) {
        self.update_modifier(event.key);
        self.key(event.key, Kind::Release, true);
      }
      return;
    }
    if !self.status.global_hook_observed {
      self.status.global_hook_observed = true;
      self.status.active_backend = InputBackendKind::GlobalHook;
      self.status.generation += 1;
      self.status.capabilities.real_key_release = true;
      self.status.capabilities.modifier_sides = true;
      self.status.capabilities.key_repeat = true;
      self.status.fallback_reason = None;
      self.backend_changed();
    }
    // A generation barrier closes every old terminal key, even a matching press.
    let kind = match event.kind {
      KeyEventKind::Release => {
        self.hook_down.remove(&event.key);
        Kind::Release
      }
      KeyEventKind::Press if self.hook_down.insert(event.key) => Kind::Press,
      KeyEventKind::Press => Kind::Repeat,
    };
    self.update_modifier(event.key);
    self.key(event.key, kind, false);
  }

  fn update_modifier(&mut self, key: Key) {
    use Key::*;
    let held = |left, right| self.hook_down.contains(&left) || self.hook_down.contains(&right);
    match key {
      LeftShift | RightShift => self.last_modifiers.shift = held(LeftShift, RightShift),
      LeftCtrl | RightCtrl => self.last_modifiers.ctrl = held(LeftCtrl, RightCtrl),
      LeftAlt | RightAlt => self.last_modifiers.alt = held(LeftAlt, RightAlt),
      LeftMeta | RightMeta => self.last_modifiers.meta = held(LeftMeta, RightMeta),
      _ => {}
    }
  }

  fn key(&mut self, key: Key, kind: Kind, synthetic: bool) {
    let event = Input::Key(KeyTransition {
      key,
      kind,
      modifiers: self.last_modifiers,
      source: self.status.active_backend,
      synthetic,
    });
    if self.status.active_backend == InputBackendKind::GlobalHook {
      self.deliver_hook_edge(event);
    } else {
      self.send(event);
    }
  }

  pub(super) fn global_button(&mut self, button: MouseButton, pressed: bool) {
    if !self.status.pointer_capabilities.extra_buttons
      || matches!(
        button,
        MouseButton::Left | MouseButton::Middle | MouseButton::Right
      )
    {
      return;
    }
    let kind = if pressed {
      if !self.focused || !self.hook_pointer_down.insert(button) {
        return;
      }
      MouseEventKind::Press
    } else {
      if !self.hook_pointer_down.remove(&button) {
        return;
      }
      MouseEventKind::Release
    };
    let event = Input::Pointer(PointerEvent {
      kind,
      button: Some(button),
      scroll: None,
      position: self.last_pointer_position,
      modifiers: self.last_modifiers,
    });
    self.deliver_hook_edge(event);
  }

  // Only matching releases may reach this point while focus is away.
  fn deliver_hook_edge(&mut self, event: Input) {
    if self.focused {
      self.send(event);
    } else {
      self.released_while_away.push(event);
    }
  }

  pub(super) fn terminal(&mut self, event: TerminalEvent) {
    match event {
      TerminalEvent::Key(raw) => {
        self.last_modifiers = terminal::modifiers(raw.modifiers);
        if raw.kind != TerminalKeyEventKind::Release {
          if !self.focused {
            self.focused = true;
            for release in std::mem::take(&mut self.released_while_away) {
              self.send(release);
            }
          }
          self.send(Input::TerminalActivity);
        }
        self.physical(raw);
        if let Some(text) = terminal::committed_text(raw) {
          self.send(Input::Text(TextInputEvent::Commit {
            text,
            is_paste: false,
          }));
        } else if let Some(command) = terminal::editing_key(raw).and_then(terminal::edit_command) {
          self.send(Input::Text(TextInputEvent::Edit(command)));
        } else if raw.code == TerminalKeyCode::Tab
          && raw.kind != TerminalKeyEventKind::Release
          && self.last_modifiers.is_empty()
        {
          self.send(Input::Text(TextInputEvent::Edit(EditCommand::Tab)));
        }
      }
      TerminalEvent::Paste(text) => {
        if !text.is_empty() {
          self.send(Input::Text(TextInputEvent::Commit {
            text,
            is_paste: true,
          }));
        }
      }
      TerminalEvent::FocusGained | TerminalEvent::FocusLost => {
        self.focused = event == TerminalEvent::FocusGained;
        if self.focused {
          // Unblock held inputs while consumers still consider the window unfocused.
          for release in std::mem::take(&mut self.released_while_away) {
            self.send(release);
          }
        } else {
          self.last_modifiers = ModifiersState::default();
        }
        self.send(Input::Window(WindowEvent::FocusChanged {
          focused: self.focused,
        }));
      }
      TerminalEvent::Mouse(mouse) => {
        if !self.pointer_enabled {
          return;
        }
        let pointer = terminal::mouse_event(mouse);
        if self.basic_clicks_only
          && matches!(pointer.kind, MouseEventKind::Move | MouseEventKind::Drag)
        {
          return;
        }
        if pointer.kind == MouseEventKind::Press && !self.focused {
          self.focused = true;
          for release in std::mem::take(&mut self.released_while_away) {
            self.send(release);
          }
          self.send(Input::TerminalActivity);
        }
        self.last_pointer_position = pointer.position;
        self.last_modifiers = pointer.modifiers;
        self.send(Input::Pointer(pointer));
      }
      TerminalEvent::Resize(width, height) => {
        self.send(Input::Window(WindowEvent::Resized { width, height }))
      }
    }
  }

  fn physical(&mut self, raw: TerminalRawKeyEvent) {
    use TerminalKeyEventKind::{Press, Release, Repeat};
    match self.status.active_backend {
      InputBackendKind::TerminalNative => {
        let kind = match raw.kind {
          Press => Kind::Press,
          Release => Kind::Release,
          Repeat => Kind::Repeat,
        };
        if let Some(key) = terminal::physical_key(raw) {
          self.key(key, kind, false);
        }
      }
      InputBackendKind::TerminalBasic => {
        let Some(key) = terminal::basic_key(raw.code) else {
          return;
        };
        if raw.kind == Release
          || (raw.kind == Repeat
            && self.restrict_repeats
            && !matches!(key, Key::Up | Key::Down | Key::Left | Key::Right))
        {
          return;
        }
        self.key(key, Kind::Press, true);
        self.key(key, Kind::Release, true);
      }
      InputBackendKind::GlobalHook | InputBackendKind::Mock => {}
    }
  }

  fn send(&mut self, event: Input) {
    let event = Sequenced {
      seq: EventSeq(next_event_seq()),
      event,
    };
    // Once spilling, never use a newly freed slot ahead of earlier overflow.
    let event = if self.overflow.is_empty() {
      match self.events.try_send(event) {
        Ok(()) => return,
        Err(event) => event,
      }
    } else {
      event
    };
    // Discard expendable activity and motion under pressure. Retain discrete
    // input, including both edges, text, focus and generation barriers.
    if matches!(
      event.event,
      Input::TerminalActivity
        | Input::Pointer(PointerEvent {
          kind: MouseEventKind::Move | MouseEventKind::Drag,
          ..
        })
    ) {
      return;
    }
    self.overflow.push_back(event);
    self.wake.wake();
  }

  pub(super) fn drain_funnel(&mut self) -> Vec<Sequenced<Input>> {
    self
      .events
      .try_iter()
      .chain(self.overflow.drain(..))
      .collect()
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use KeyEventKind::{Press, Release};
  use KeyboardEnhancementStatus::{KittyEnhanced, Unsupported, WindowsNative};

  use tg_service_terminal::TerminalKeyCode as Code;

  fn report(code: Code, kind: TerminalKeyEventKind) -> TerminalEvent {
    TerminalEvent::Key(TerminalRawKeyEvent {
      code,
      kind,
      modifiers: Default::default(),
      keypad: false,
      caps_lock: false,
      num_lock: false,
    })
  }

  fn key_edges(events: &[Input]) -> Vec<(Key, Kind)> {
    events
      .iter()
      .filter_map(|event| match event {
        Input::Key(key) => Some((key.key, key.kind)),
        _ => None,
      })
      .collect()
  }

  #[test]
  fn full_listener_queues_preserve_focus_and_pointer_release() {
    let mut stream = Stream::new(Default::default(), 8192);
    for _ in 0..8192 {
      stream.send(Input::TerminalActivity);
      stream.terminal(TerminalEvent::Resize(80, 25));
    }
    let release = Input::Pointer(PointerEvent {
      kind: MouseEventKind::Release,
      button: Some(MouseButton::Left),
      position: Some((1, 1)),
      scroll: None,
      modifiers: Default::default(),
    });
    let focus = Input::Window(WindowEvent::FocusChanged { focused: false });
    stream.send(release.clone());
    stream.terminal(TerminalEvent::FocusLost);
    assert!(!stream.focused);
    let events = payloads(&mut stream);
    assert_eq!(
      events
        .iter()
        .filter(|e| matches!(e, Input::Window(WindowEvent::Resized { .. })))
        .count(),
      8192
    );
    assert_eq!(&events[events.len() - 2..], [release, focus]);
  }

  #[test]
  fn overflow_release_and_generation_cannot_be_overtaken_after_a_slot_opens() {
    let mut stream = Stream::new(Default::default(), 1);
    stream.begin(WindowsNative, Ok(HookMode::Full));
    stream.drain_funnel();
    stream.key(Key::A, Kind::Press, false);
    stream.key(Key::A, Kind::Release, false);
    let first = stream.events.try_recv().unwrap().event;
    assert!(matches!(
      first,
      Input::Key(KeyTransition {
        key: Key::A,
        kind: Kind::Press,
        ..
      })
    ));
    stream.global_key(KeyEvent {
      key: Key::B,
      kind: Press,
    });
    let status = stream.status.clone();
    assert!(stream.events.is_empty());
    let rest = payloads(&mut stream);
    assert_eq!(rest.len(), 3);
    assert!(matches!(
      rest[0],
      Input::Key(KeyTransition {
        key: Key::A,
        kind: Kind::Release,
        ..
      })
    ));
    assert_eq!(rest[1], Input::Window(WindowEvent::BackendChanged(status)));
    assert!(matches!(
      rest[2],
      Input::Key(KeyTransition {
        key: Key::B,
        kind: Kind::Press,
        ..
      })
    ));
    assert!(stream.drain_funnel().is_empty());
  }

  #[test]
  fn native_repeats_edit_text_without_repeating_physical_presses() {
    for keyboard in [WindowsNative, KittyEnhanced] {
      let mut stream = Stream::new(Default::default(), 16);
      stream.begin(keyboard, Ok(HookMode::Full));
      assert_eq!(
        stream.status.capabilities.modifier_sides,
        keyboard == KittyEnhanced
      );
      for kind in [
        TerminalKeyEventKind::Press,
        TerminalKeyEventKind::Repeat,
        TerminalKeyEventKind::Release,
      ] {
        stream.terminal(report(Code::Char('a'), kind));
      }
      let events = payloads(&mut stream);
      assert_eq!(
        events
          .iter()
          .filter(|e| matches!(e, Input::Text(TextInputEvent::Commit { text, is_paste: false }) if text == "a"))
          .count(),
        2
      );
      assert_eq!(
        key_edges(&events),
        [
          (Key::A, Kind::Press),
          (Key::A, Kind::Repeat),
          (Key::A, Kind::Release)
        ]
      );
    }
  }

  #[test]
  fn silent_hook_preserves_all_seven_basic_pulses_and_repeat_restrictions() {
    let mut stream = Stream::new(Default::default(), 64);
    stream.begin(Unsupported, Ok(HookMode::Full));
    stream.restrict_repeats = true;
    for (code, expected) in [
      (Code::F(4), Key::Fn(4)),
      (Code::Enter, Key::Enter),
      (Code::Esc, Key::Esc),
      (Code::Left, Key::Left),
      (Code::Right, Key::Right),
      (Code::Up, Key::Up),
      (Code::Down, Key::Down),
    ] {
      stream.terminal(report(code, TerminalKeyEventKind::Press));
      stream.terminal(report(code, TerminalKeyEventKind::Release));
      let pulse = [(expected, Kind::Press), (expected, Kind::Release)];
      assert_eq!(key_edges(&payloads(&mut stream)), pulse);
      stream.terminal(report(code, TerminalKeyEventKind::Repeat));
      let repeated = key_edges(&payloads(&mut stream));
      if matches!(expected, Key::Up | Key::Down | Key::Left | Key::Right) {
        assert_eq!(repeated, pulse);
      } else {
        assert!(repeated.is_empty());
      }
    }
    stream.terminal(report(Code::Char('b'), TerminalKeyEventKind::Press));
    assert!(key_edges(&payloads(&mut stream)).is_empty());
    assert!(!stream.status.global_hook_observed);
  }

  #[test]
  fn first_hook_f4_opens_the_new_generation_in_both_report_orders() {
    for keyboard in [WindowsNative, KittyEnhanced, Unsupported] {
      for terminal_first in [false, true] {
        let mut stream = Stream::new(Default::default(), 16);
        stream.begin(keyboard, Ok(HookMode::Full));
        let f4 = report(Code::F(4), TerminalKeyEventKind::Press);
        if terminal_first {
          stream.terminal(f4.clone());
        }
        stream.global_key(KeyEvent {
          key: Key::Fn(4),
          kind: Press,
        });
        if !terminal_first {
          stream.terminal(f4);
        }
        stream.global_key(KeyEvent {
          key: Key::Fn(4),
          kind: Release,
        });
        assert_eq!(
          key_edges(&payloads(&mut stream))
            .iter()
            .filter(|edge| **edge == (Key::Fn(4), Kind::Press))
            .count(),
          1 + usize::from(terminal_first)
        );
        stream.global_key(KeyEvent {
          key: Key::Fn(4),
          kind: Press,
        });
        assert_eq!(
          key_edges(&payloads(&mut stream)),
          [(Key::Fn(4), Kind::Press)]
        );
      }
    }
  }

  #[test]
  fn focus_recovery_unblocks_only_keys_held_before_focus_loss() {
    let mut stream = Stream::new(Default::default(), 1);
    stream.begin(WindowsNative, Ok(HookMode::Full));
    stream.global_key(KeyEvent {
      key: Key::A,
      kind: Press,
    });
    stream.terminal(TerminalEvent::FocusLost);
    stream.drain_funnel();
    for (key, kind) in [(Key::B, Press), (Key::A, Release), (Key::B, Release)] {
      stream.global_key(KeyEvent { key, kind });
    }
    assert!(stream.drain_funnel().is_empty());
    stream.terminal(TerminalEvent::FocusGained);
    stream.global_key(KeyEvent {
      key: Key::A,
      kind: Press,
    });
    assert!(matches!(
      payloads(&mut stream).as_slice(),
      [
        Input::Key(KeyTransition {
          key: Key::A,
          kind: Kind::Release,
          synthetic: true,
          ..
        }),
        Input::Window(WindowEvent::FocusChanged { focused: true }),
        Input::Key(KeyTransition {
          key: Key::A,
          kind: Kind::Press,
          ..
        }),
      ]
    ));
  }

  #[test]
  fn failures_preserve_or_restore_the_negotiated_terminal_profile() {
    for keyboard in [WindowsNative, KittyEnhanced, Unsupported] {
      let mut stream = Stream::new(Default::default(), 16);
      stream.begin(keyboard, Ok(HookMode::Full));
      let initial = stream.status.clone();
      stream.hook_failed("denied".into());
      assert_eq!(stream.status.generation, initial.generation);
      assert!(!stream.status.global_hook_enabled);
      assert!(
        stream
          .status
          .fallback_reason
          .as_deref()
          .unwrap()
          .contains("denied")
      );
      stream.begin(keyboard, Ok(HookMode::Full));
      stream.terminal(TerminalEvent::FocusLost);
      stream.global_key(KeyEvent {
        key: Key::A,
        kind: Press,
      });
      assert!(!stream.status.global_hook_observed);
      stream.terminal(TerminalEvent::FocusGained);
      stream.global_key(KeyEvent {
        key: Key::A,
        kind: Release,
      });
      assert!(stream.status.global_hook_observed);
      let active = stream.status.generation;
      stream.hook_failed("disconnected".into());
      assert_eq!(stream.status.generation, active + 1);
      assert_eq!(stream.status.active_backend, initial.active_backend);
      assert_eq!(stream.status.capabilities, initial.capabilities);
    }
  }

  use tg_service_terminal::{
    TerminalMouseButton, TerminalMouseEvent, TerminalMouseEventKind as Motion,
  };

  fn mouse(kind: Motion) -> TerminalEvent {
    TerminalEvent::Mouse(TerminalMouseEvent {
      kind,
      column: 7,
      row: 4,
      modifiers: tg_service_terminal::TerminalKeyModifiers {
        shift: true,
        ..Default::default()
      },
    })
  }

  fn payloads(stream: &mut Stream) -> Vec<Input> {
    let events = stream.drain_funnel();
    assert!(events.windows(2).all(|pair| pair[0].seq < pair[1].seq));
    events.into_iter().map(|event| event.event).collect()
  }

  #[test]
  fn supplement_keeps_native_keyboard_and_tracks_cells() {
    for keyboard in [WindowsNative, KittyEnhanced] {
      let mut stream = Stream::new(Default::default(), 32);
      stream.begin(keyboard, Ok(HookMode::SideButtons));
      stream.drain_funnel();
      stream.global_key(KeyEvent {
        key: Key::A,
        kind: Press,
      });
      stream.terminal(mouse(Motion::Moved));
      stream.global_button(MouseButton::Back, true);
      stream.global_button(MouseButton::Back, false);
      for kind in [
        TerminalKeyEventKind::Press,
        TerminalKeyEventKind::Repeat,
        TerminalKeyEventKind::Release,
      ] {
        stream.terminal(report(Code::Char('a'), kind));
      }
      let events = payloads(&mut stream);
      assert_eq!(
        stream.status.active_backend,
        InputBackendKind::TerminalNative
      );
      assert!(!stream.status.global_hook_observed);
      assert_eq!(stream.status.generation, 1);
      for (index, kind) in [(1, MouseEventKind::Press), (2, MouseEventKind::Release)] {
        assert_eq!(
          events[index],
          Input::Pointer(PointerEvent {
            kind,
            button: Some(MouseButton::Back),
            position: Some((7, 4)),
            scroll: None,
            modifiers: ModifiersState {
              shift: true,
              ..Default::default()
            }
          })
        );
      }
      let keys: Vec<_> = events
        .iter()
        .filter_map(|event| {
          if let Input::Key(key) = event {
            Some(*key)
          } else {
            None
          }
        })
        .collect();
      assert_eq!(
        keys,
        [Kind::Press, Kind::Repeat, Kind::Release].map(|kind| KeyTransition {
          key: Key::A,
          kind,
          source: InputBackendKind::TerminalNative,
          synthetic: false,
          modifiers: Default::default()
        })
      );
      assert_eq!(
        events
          .iter()
          .filter(
            |e| matches!(e,Input::Text(TextInputEvent::Commit{text,is_paste:false}) if text=="a")
          )
          .count(),
        2
      );
    }
  }

  #[test]
  fn away_releases_keep_cross_device_order_and_ignore_external_edges() {
    let mut stream = Stream::new(Default::default(), 1);
    stream.begin(WindowsNative, Ok(HookMode::Full));
    stream.global_key(KeyEvent {
      key: Key::Unknown(123),
      kind: Press,
    });
    assert!(!stream.status.global_hook_observed);
    stream.global_key(KeyEvent {
      key: Key::LeftCtrl,
      kind: Press,
    });
    stream.global_button(MouseButton::Forward, true);
    stream.terminal(TerminalEvent::FocusLost);
    stream.drain_funnel();
    stream.global_button(MouseButton::Back, true);
    stream.global_button(MouseButton::Back, false);
    stream.global_button(MouseButton::Forward, false);
    stream.global_key(KeyEvent {
      key: Key::LeftCtrl,
      kind: Release,
    });
    assert!(stream.drain_funnel().is_empty());
    stream.terminal(TerminalEvent::FocusGained);
    assert!(matches!(
      payloads(&mut stream).as_slice(),
      [
        Input::Pointer(PointerEvent {
          button: Some(MouseButton::Forward),
          kind: MouseEventKind::Release,
          position: None,
          ..
        }),
        Input::Key(KeyTransition {
          key: Key::LeftCtrl,
          kind: Kind::Release,
          synthetic: true,
          ..
        }),
        Input::Window(WindowEvent::FocusChanged { focused: true })
      ]
    ));
  }

  #[test]
  fn tiers_filter_reports_and_publish_capabilities() {
    let mut stream = Stream::new(Default::default(), 32);
    stream.begin(WindowsNative, Ok(HookMode::SideButtons));
    for tier in [
      PointerTier::FullWithSideButtons,
      PointerTier::TerminalStandard,
      PointerTier::BasicClicks,
      PointerTier::Unavailable,
    ] {
      let level = tier.level();
      match tier {
        PointerTier::FullWithSideButtons => {}
        PointerTier::TerminalStandard => stream.hook_failed("denied".into()),
        PointerTier::BasicClicks => stream.set_basic_clicks_only(true),
        PointerTier::Unavailable => stream.set_pointer_enabled(false),
      }
      assert_eq!(stream.status.pointer_tier, tier);
      assert_eq!(
        stream.status.pointer_capabilities,
        PointerCapabilities {
          available: level > 0,
          cell_coordinates: level > 0,
          scroll: level > 0,
          drag: level >= 2,
          hover_motion: level >= 2,
          extra_buttons: level == 3
        }
      );
      assert_eq!(
        payloads(&mut stream),
        [Input::Window(WindowEvent::BackendChanged(
          stream.status.clone()
        ))]
      );
      stream.global_button(MouseButton::Extra(5), true);
      for kind in [
        Motion::Moved,
        Motion::Drag(TerminalMouseButton::Left),
        Motion::Down(TerminalMouseButton::Left),
        Motion::Up(TerminalMouseButton::Left),
        Motion::ScrollUp,
      ] {
        stream.terminal(mouse(kind));
      }
      assert_eq!(payloads(&mut stream).len(), [0, 3, 5, 6][level as usize]);
    }
    stream.set_pointer_enabled(true);
    assert_eq!(stream.status.pointer_tier, PointerTier::BasicClicks);
    stream.set_basic_clicks_only(false);
    assert_eq!(stream.status.pointer_tier, PointerTier::TerminalStandard);
  }

  #[test]
  fn direct_terminal_click_while_unfocused_restores_focus_and_emits_activity() {
    let mut stream = Stream::new(Default::default(), 16);
    stream.begin(WindowsNative, Ok(HookMode::SideButtons));
    stream.drain_funnel();
    stream.terminal(TerminalEvent::FocusLost);
    stream.drain_funnel();
    assert!(!stream.focused);

    stream.terminal(mouse(Motion::Down(TerminalMouseButton::Left)));
    assert!(stream.focused);
    let events = payloads(&mut stream);
    assert!(matches!(
      events.as_slice(),
      [
        Input::TerminalActivity,
        Input::Pointer(PointerEvent {
          kind: MouseEventKind::Press,
          button: Some(MouseButton::Left),
          ..
        })
      ]
    ));
  }

  #[test]
  fn overflow_drops_only_motion_and_activity() {
    let mut stream = Stream::new(Default::default(), 1);
    stream.begin(Unsupported, Err("disabled"));
    stream.terminal(report(Code::Enter, TerminalKeyEventKind::Press));
    stream.terminal(TerminalEvent::Paste("abc".into()));
    for kind in [
      Motion::Moved,
      Motion::Drag(TerminalMouseButton::Left),
      Motion::Down(TerminalMouseButton::Left),
      Motion::Up(TerminalMouseButton::Left),
      Motion::ScrollUp,
    ] {
      stream.terminal(mouse(kind));
    }
    stream.terminal(TerminalEvent::Resize(4, 5));
    assert!(matches!(payloads(&mut stream).as_slice(),[
      Input::Window(WindowEvent::BackendChanged(_)),
      Input::Key(KeyTransition{kind:Kind::Press,source:InputBackendKind::TerminalBasic,synthetic:true,..}),
      Input::Key(KeyTransition{kind:Kind::Release,source:InputBackendKind::TerminalBasic,synthetic:true,..}),
      Input::Text(TextInputEvent::Edit(EditCommand::Enter)),
      Input::Text(TextInputEvent::Commit{is_paste:true,text}),
      Input::Pointer(PointerEvent{kind:MouseEventKind::Press,..}),
      Input::Pointer(PointerEvent{kind:MouseEventKind::Release,..}),
      Input::Pointer(PointerEvent{kind:MouseEventKind::Scroll,..}),
      Input::Window(WindowEvent::Resized{width:4,height:5})
    ] if text=="abc"));
  }
}
