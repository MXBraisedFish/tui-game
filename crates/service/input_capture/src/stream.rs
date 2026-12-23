//! Serialize backend decisions, event delivery and overflow under one lock.

use super::{CapturedInputEvent as Event, terminal};
use std::collections::{HashSet, VecDeque};
use std::time::Instant;
use tg_core_input::{
  FocusEvent, InputBackendKind, InputBackendStatus, InputCapabilities, Key, KeyEvent, KeyEventKind,
  MouseEvent, MouseEventKind, ResizeEvent, SystemEvent,
};
use tg_service_async::{WakeChannel, WakeHandle};
use tg_service_terminal::{
  KeyboardEnhancementStatus, TerminalEvent, TerminalKeyEventKind, TerminalRawKeyEvent,
};

pub(super) struct Stream {
  events: WakeChannel<Event>,
  overflow: VecDeque<Event>,
  wake: WakeHandle,
  pub(super) status: InputBackendStatus,
  keyboard: KeyboardEnhancementStatus,
  focused: bool,
  pub(super) restrict_repeats: bool,
  // Only used to disambiguate terminal-first presses at the initial hook boundary.
  terminal_down: HashSet<Key>,
  last_pulse: Option<(Key, Instant)>,
  // Remember only keys pressed in this window. A release while away can then
  // lift a focus block without recording any keys from another window.
  hook_down: HashSet<Key>,
  released_while_away: Vec<Key>,
}

impl Stream {
  pub(super) fn new(wake: WakeHandle, capacity: usize) -> Self {
    Self {
      events: WakeChannel::bounded(capacity, wake.clone()),
      overflow: VecDeque::new(),
      wake,
      status: InputBackendStatus::default(),
      keyboard: KeyboardEnhancementStatus::Disabled,
      focused: true,
      restrict_repeats: false,
      terminal_down: HashSet::new(),
      last_pulse: None,
      hook_down: HashSet::new(),
      released_while_away: Vec::new(),
    }
  }

  pub(super) fn begin(
    &mut self,
    keyboard: KeyboardEnhancementStatus,
    hook: Result<(), &'static str>,
  ) {
    self.keyboard = keyboard;
    self.focused = true;
    self.status.global_hook_enabled = hook.is_ok();
    self.status.global_hook_observed = false;
    self.select_terminal(hook.err().map(str::to_owned), true);
  }

  fn select_terminal(&mut self, reason: Option<String>, new_stream: bool) {
    use KeyboardEnhancementStatus::{KittyEnhanced, WindowsNative};
    let native = matches!(self.keyboard, WindowsNative | KittyEnhanced);
    self.terminal_down.clear();
    self.last_pulse = None;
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
    self.send(Event::BackendChanged(self.status.clone()));
  }

  pub(super) fn hook_failed(&mut self, reason: String) {
    self.status.global_hook_enabled = false;
    self.select_terminal(
      Some(reason),
      self.status.active_backend == InputBackendKind::GlobalHook,
    );
  }

  pub(super) fn global_key(&mut self, event: KeyEvent) {
    if !self.status.global_hook_enabled {
      return;
    }
    if !self.focused {
      if event.kind == KeyEventKind::Release && self.hook_down.remove(&event.key) {
        self.released_while_away.push(event.key);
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
      self.send(Event::BackendChanged(self.status.clone()));
      // A basic pulse has no real release. Match only the first hook report
      // within one terminal poll interval to avoid swallowing later presses.
      if let Some((key, time)) = self.last_pulse.take()
        && key == event.key
        && time.elapsed() <= super::POLL_INTERVAL
      {
        self.terminal_down.insert(key);
      }
    }
    if event.kind == KeyEventKind::Release {
      self.terminal_down.remove(&event.key);
      self.hook_down.remove(&event.key);
    } else if self.terminal_down.contains(&event.key) {
      return;
    } else {
      self.hook_down.insert(event.key);
    }
    self.send(Event::Key(event));
  }

  pub(super) fn terminal(&mut self, event: TerminalEvent) {
    match event {
      TerminalEvent::Key(raw) => {
        if raw.kind != TerminalKeyEventKind::Release {
          self.send(Event::TerminalActivity);
        }
        self.physical(raw);
        if let Some(text) = terminal::committed_text(raw) {
          self.send(Event::Text(text));
        }
        if let Some(key) = terminal::editing_key(raw) {
          self.send(Event::System(key));
        }
      }
      TerminalEvent::Paste(text) => {
        if !text.is_empty() {
          self.send(Event::Text(text));
        }
      }
      TerminalEvent::FocusGained | TerminalEvent::FocusLost => {
        self.focused = event == TerminalEvent::FocusGained;
        if self.focused {
          // The logic layer still sees lost focus here. These releases only
          // clear its blocks and cannot reach raw capture or trigger actions.
          for key in std::mem::take(&mut self.released_while_away) {
            self.send(Event::Key(KeyEvent {
              key,
              kind: KeyEventKind::Release,
            }));
          }
        } else {
          self.terminal_down.clear();
          self.last_pulse = None;
        }
        self.send(Event::System(SystemEvent::Focus(FocusEvent {
          gained: self.focused,
        })));
      }
      TerminalEvent::Mouse(mouse) => self.send(Event::System(SystemEvent::Mouse(
        terminal::mouse_event(mouse),
      ))),
      TerminalEvent::Resize(width, height) => {
        self.send(Event::System(SystemEvent::Resize(ResizeEvent {
          width,
          height,
        })))
      }
    }
  }

  fn physical(&mut self, raw: TerminalRawKeyEvent) {
    use TerminalKeyEventKind::{Press, Release, Repeat};
    match self.status.active_backend {
      InputBackendKind::TerminalNative => {
        let kind = match raw.kind {
          Press => KeyEventKind::Press,
          Release => KeyEventKind::Release,
          Repeat => return,
        };
        if let Some(key) = terminal::physical_key(raw) {
          if self.status.global_hook_enabled {
            if kind == KeyEventKind::Press {
              self.terminal_down.insert(key);
            } else {
              self.terminal_down.remove(&key);
            }
          }
          self.send(Event::Key(KeyEvent { key, kind }));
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
        if self.status.global_hook_enabled {
          self.last_pulse = Some((key, Instant::now()));
        }
        for kind in [KeyEventKind::Press, KeyEventKind::Release] {
          self.send(Event::Key(KeyEvent { key, kind }));
        }
      }
      InputBackendKind::GlobalHook | InputBackendKind::Mock => {}
    }
  }

  fn send(&mut self, event: Event) {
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
      event,
      Event::TerminalActivity
        | Event::System(SystemEvent::Mouse(MouseEvent {
          kind: MouseEventKind::Move | MouseEventKind::Drag,
          ..
        }))
    ) {
      return;
    }
    self.overflow.push_back(event);
    self.wake.wake();
  }

  pub(super) fn drain(&mut self) -> Vec<Event> {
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
  use tg_core_input::MouseButton;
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

  fn key(key: Key, kind: KeyEventKind) -> Event {
    Event::Key(KeyEvent { key, kind })
  }

  fn physical(events: Vec<Event>) -> Vec<Event> {
    events
      .into_iter()
      .filter(|event| matches!(event, Event::Key(_)))
      .collect()
  }

  #[test]
  fn full_listener_queues_preserve_focus_and_pointer_release() {
    let mut stream = Stream::new(Default::default(), 8192);
    for _ in 0..8192 {
      stream.send(Event::TerminalActivity);
      stream.terminal(TerminalEvent::Resize(80, 25));
    }
    let release = Event::System(SystemEvent::Mouse(MouseEvent {
      kind: MouseEventKind::Release,
      button: Some(MouseButton::Left),
      x: 1,
      y: 1,
      scroll: None,
    }));
    let focus = Event::System(SystemEvent::Focus(FocusEvent { gained: false }));
    stream.send(release.clone());
    stream.terminal(TerminalEvent::FocusLost);
    assert!(!stream.focused);
    let events = stream.drain();
    assert_eq!(
      events
        .iter()
        .filter(|e| matches!(e, Event::System(SystemEvent::Resize(_))))
        .count(),
      8192
    );
    assert_eq!(&events[events.len() - 2..], [release, focus]);
  }

  #[test]
  fn overflow_release_and_generation_cannot_be_overtaken_after_a_slot_opens() {
    let mut stream = Stream::new(Default::default(), 1);
    stream.begin(WindowsNative, Ok(()));
    stream.drain();
    stream.send(key(Key::A, Press));
    stream.send(key(Key::A, Release));
    assert_eq!(stream.events.try_recv(), Some(key(Key::A, Press)));
    stream.global_key(KeyEvent {
      key: Key::B,
      kind: Press,
    });
    let status = stream.status.clone();
    assert!(stream.events.is_empty());
    assert_eq!(
      stream.drain(),
      [
        key(Key::A, Release),
        Event::BackendChanged(status),
        key(Key::B, Press)
      ]
    );
    assert!(stream.drain().is_empty());
  }

  #[test]
  fn native_repeats_edit_text_without_repeating_physical_presses() {
    for keyboard in [WindowsNative, KittyEnhanced] {
      let mut stream = Stream::new(Default::default(), 16);
      stream.begin(keyboard, Ok(()));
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
      let events = stream.drain();
      assert_eq!(
        events
          .iter()
          .filter(|e| matches!(e, Event::Text(text) if text=="a"))
          .count(),
        2
      );
      assert_eq!(
        events
          .iter()
          .filter(|e| matches!(e, Event::System(SystemEvent::TerminalKey(_))))
          .count(),
        2
      );
      assert_eq!(physical(events), [key(Key::A, Press), key(Key::A, Release)]);
    }
  }

  #[test]
  fn silent_hook_preserves_all_seven_basic_pulses_and_repeat_restrictions() {
    let mut stream = Stream::new(Default::default(), 64);
    stream.begin(Unsupported, Ok(()));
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
      let pulse = [key(expected, Press), key(expected, Release)];
      assert_eq!(physical(stream.drain()), pulse);
      stream.terminal(report(code, TerminalKeyEventKind::Repeat));
      let repeated = physical(stream.drain());
      if matches!(expected, Key::Up | Key::Down | Key::Left | Key::Right) {
        assert_eq!(repeated, pulse);
      } else {
        assert!(repeated.is_empty());
      }
    }
    stream.terminal(report(Code::Char('b'), TerminalKeyEventKind::Press));
    assert!(physical(stream.drain()).is_empty());
    assert!(!stream.status.global_hook_observed);
  }

  #[test]
  fn physical_f4_is_single_sourced_in_both_report_orders() {
    for keyboard in [WindowsNative, KittyEnhanced, Unsupported] {
      for terminal_first in [false, true] {
        let mut stream = Stream::new(Default::default(), 16);
        stream.begin(keyboard, Ok(()));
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
          physical(stream.drain())
            .iter()
            .filter(|e| **e == key(Key::Fn(4), Press))
            .count(),
          1
        );
        stream.global_key(KeyEvent {
          key: Key::Fn(4),
          kind: Press,
        });
        assert_eq!(stream.drain(), [key(Key::Fn(4), Press)]);
      }
    }
  }

  #[test]
  fn focus_recovery_unblocks_only_keys_held_before_focus_loss() {
    let mut stream = Stream::new(Default::default(), 1);
    stream.begin(WindowsNative, Ok(()));
    stream.global_key(KeyEvent {
      key: Key::A,
      kind: Press,
    });
    stream.terminal(TerminalEvent::FocusLost);
    stream.drain();
    for (key, kind) in [(Key::B, Press), (Key::A, Release), (Key::B, Release)] {
      stream.global_key(KeyEvent { key, kind });
    }
    assert!(stream.drain().is_empty());
    stream.terminal(TerminalEvent::FocusGained);
    stream.global_key(KeyEvent {
      key: Key::A,
      kind: Press,
    });
    assert_eq!(
      stream.drain(),
      [
        key(Key::A, Release),
        Event::System(SystemEvent::Focus(FocusEvent { gained: true })),
        key(Key::A, Press),
      ]
    );
  }

  #[test]
  fn failures_preserve_or_restore_the_negotiated_terminal_profile() {
    for keyboard in [WindowsNative, KittyEnhanced, Unsupported] {
      let mut stream = Stream::new(Default::default(), 16);
      stream.begin(keyboard, Ok(()));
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
      stream.begin(keyboard, Ok(()));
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
}
