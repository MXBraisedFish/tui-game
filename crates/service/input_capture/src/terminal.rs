//! Map device-neutral terminal reports to physical keys, editing keys and committed text.

use tg_core_input::{
  EditCommand, Key, ModifiersState, MouseButton, MouseEventKind, PointerEvent, ScrollDirection,
  TerminalKeyCode, TerminalKeyEvent, parse_key_token,
};
use tg_service_terminal::{
  TerminalKeyCode as RawCode, TerminalKeyEventKind, TerminalKeyModifiers,
  TerminalModifierKeyCode as Modifier, TerminalMouseButton, TerminalMouseEvent,
  TerminalMouseEventKind, TerminalRawKeyEvent,
};

pub(super) fn basic_key(code: RawCode) -> Option<Key> {
  Some(match code {
    RawCode::F(4) => Key::Fn(4),
    RawCode::Enter => Key::Enter,
    RawCode::Esc => Key::Esc,
    RawCode::Up => Key::Up,
    RawCode::Down => Key::Down,
    RawCode::Left => Key::Left,
    RawCode::Right => Key::Right,
    _ => return None,
  })
}

pub(super) fn physical_key(event: TerminalRawKeyEvent) -> Option<Key> {
  if event.keypad {
    match event.code {
      RawCode::Char(digit @ '0'..='9') => return Some(Key::Numpad(digit as u8 - b'0')),
      RawCode::Char('+') => return Some(Key::NumpadAdd),
      RawCode::Char('-') => return Some(Key::NumpadSubtract),
      RawCode::Char('*') => return Some(Key::NumpadMultiply),
      RawCode::Char('/') => return Some(Key::NumpadDivide),
      RawCode::Char('.') | RawCode::Delete => return Some(Key::NumpadDelete),
      RawCode::Enter => return Some(Key::NumpadEnter),
      _ => {}
    }
  }
  Some(match event.code {
    RawCode::Char(' ') => Key::Space,
    RawCode::Char(ch) if ch.is_ascii_graphic() => {
      // Match shifted punctuation with its unshifted release, even if Shift went up first.
      let ch = "~!@#$%^&*()_+{}|:\"<>?"
        .find(ch)
        .map_or(ch, |index| b"`1234567890-=[]\\;',./"[index] as char);
      return parse_key_token(ch.encode_utf8(&mut [0; 4]));
    }
    RawCode::F(n) => Key::Fn(n),
    RawCode::Backspace => Key::Backspace,
    RawCode::Tab | RawCode::BackTab => Key::Tab,
    RawCode::Insert => Key::Insert,
    RawCode::Delete => Key::Delete,
    RawCode::Home => Key::Home,
    RawCode::End => Key::End,
    RawCode::PageUp => Key::PageUp,
    RawCode::PageDown => Key::PageDown,
    RawCode::CapsLock => Key::CapsLock,
    RawCode::ScrollLock => Key::ScrollLock,
    RawCode::NumLock => Key::NumLock,
    RawCode::PrintScreen => Key::PrintScreen,
    RawCode::Pause => Key::Pause,
    RawCode::Modifier(modifier) => match modifier {
      Modifier::LeftControl => Key::LeftCtrl,
      Modifier::RightControl => Key::RightCtrl,
      Modifier::LeftShift => Key::LeftShift,
      Modifier::RightShift => Key::RightShift,
      Modifier::LeftAlt => Key::LeftAlt,
      Modifier::RightAlt | Modifier::IsoLevel3Shift => Key::RightAlt,
      Modifier::LeftSuper | Modifier::LeftMeta => Key::LeftMeta,
      Modifier::RightSuper | Modifier::RightMeta => Key::RightMeta,
      _ => return None,
    },
    other => return basic_key(other),
  })
}

fn other_shortcut_modifier(modifiers: TerminalKeyModifiers) -> bool {
  modifiers.alt || modifiers.super_key || modifiers.hyper || modifiers.meta
}

pub(super) fn committed_text(event: TerminalRawKeyEvent) -> Option<String> {
  if event.kind == TerminalKeyEventKind::Release
    || event.modifiers.control
    || other_shortcut_modifier(event.modifiers)
  {
    return None;
  }
  match event.code {
    RawCode::Char(ch) if !ch.is_control() => Some(ch.to_string()),
    _ => None,
  }
}

pub(super) fn modifiers(raw: TerminalKeyModifiers) -> ModifiersState {
  ModifiersState {
    shift: raw.shift,
    ctrl: raw.control,
    alt: raw.alt,
    meta: raw.super_key || raw.meta || raw.hyper,
  }
}

pub(super) fn edit_command(event: TerminalKeyEvent) -> Option<EditCommand> {
  use TerminalKeyCode as Code;
  let select = event.shift;
  let word = event.ctrl;
  Some(match event.code {
    Code::Char(ch) if event.ctrl => match ch.to_ascii_lowercase() {
      'a' => EditCommand::SelectAll,
      'c' => EditCommand::Copy,
      'x' => EditCommand::Cut,
      'v' => EditCommand::Paste,
      _ => return None,
    },
    Code::Char(_) => return None,
    Code::Enter => EditCommand::Enter,
    Code::Esc => EditCommand::Escape,
    Code::Backspace => EditCommand::Backspace,
    Code::Delete => EditCommand::Delete,
    Code::Left => EditCommand::MoveLeft { select, word },
    Code::Right => EditCommand::MoveRight { select, word },
    Code::Up => EditCommand::MoveUp { select },
    Code::Down => EditCommand::MoveDown { select },
    Code::Home => EditCommand::Home { select },
    Code::End => EditCommand::End { select },
  })
}

pub(super) fn editing_key(event: TerminalRawKeyEvent) -> Option<TerminalKeyEvent> {
  if event.kind == TerminalKeyEventKind::Release {
    return None;
  }

  let ctrl = event.modifiers.control;
  let shift = event.modifiers.shift;
  if other_shortcut_modifier(event.modifiers) {
    return None;
  }
  let allowed_modifiers = match event.code {
    RawCode::Char(ch) if ctrl => "acxv".contains(ch.to_ascii_lowercase()) && !shift,
    RawCode::Char(_) => !ctrl,
    RawCode::Enter => !shift,
    RawCode::Left | RawCode::Right => true,
    RawCode::Up | RawCode::Down | RawCode::Home | RawCode::End => !ctrl,
    _ => !ctrl && !shift,
  };
  if !allowed_modifiers {
    return None;
  }

  let code = match event.code {
    RawCode::Char(ch) if !ch.is_control() => TerminalKeyCode::Char(ch),
    RawCode::Enter => TerminalKeyCode::Enter,
    RawCode::Esc => TerminalKeyCode::Esc,
    RawCode::Backspace => TerminalKeyCode::Backspace,
    RawCode::Delete => TerminalKeyCode::Delete,
    RawCode::Left => TerminalKeyCode::Left,
    RawCode::Right => TerminalKeyCode::Right,
    RawCode::Up => TerminalKeyCode::Up,
    RawCode::Down => TerminalKeyCode::Down,
    RawCode::Home => TerminalKeyCode::Home,
    RawCode::End => TerminalKeyCode::End,
    _ => return None,
  };

  Some(TerminalKeyEvent { code, ctrl, shift })
}

pub(super) fn mouse_event(me: TerminalMouseEvent) -> PointerEvent {
  let (kind, button, scroll) = match me.kind {
    TerminalMouseEventKind::Down(btn) => (MouseEventKind::Press, Some(mouse_button(btn)), None),
    TerminalMouseEventKind::Up(btn) => (MouseEventKind::Release, Some(mouse_button(btn)), None),
    TerminalMouseEventKind::Drag(btn) => (MouseEventKind::Drag, Some(mouse_button(btn)), None),
    TerminalMouseEventKind::Moved => (MouseEventKind::Move, None, None),
    TerminalMouseEventKind::ScrollDown => {
      (MouseEventKind::Scroll, None, Some(ScrollDirection::Down))
    }
    TerminalMouseEventKind::ScrollUp => (MouseEventKind::Scroll, None, Some(ScrollDirection::Up)),
    TerminalMouseEventKind::ScrollLeft => {
      (MouseEventKind::Scroll, None, Some(ScrollDirection::Left))
    }
    TerminalMouseEventKind::ScrollRight => {
      (MouseEventKind::Scroll, None, Some(ScrollDirection::Right))
    }
  };

  PointerEvent {
    kind,
    button,
    scroll,
    position: Some((me.column, me.row)),
    modifiers: modifiers(me.modifiers),
  }
}

fn mouse_button(button: TerminalMouseButton) -> MouseButton {
  match button {
    TerminalMouseButton::Left => MouseButton::Left,
    TerminalMouseButton::Middle => MouseButton::Middle,
    TerminalMouseButton::Right => MouseButton::Right,
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  fn raw_key(
    code: RawCode,
    modifiers: TerminalKeyModifiers,
    kind: TerminalKeyEventKind,
  ) -> TerminalRawKeyEvent {
    TerminalRawKeyEvent {
      code,
      modifiers,
      kind,
      keypad: false,
      caps_lock: false,
      num_lock: false,
    }
  }
  fn press(code: RawCode, modifiers: TerminalKeyModifiers) -> TerminalRawKeyEvent {
    raw_key(code, modifiers, TerminalKeyEventKind::Press)
  }
  fn key(code: RawCode) -> TerminalRawKeyEvent {
    press(code, TerminalKeyModifiers::default())
  }

  #[test]
  fn native_key_identity_handles_shift_keypad_and_modifier_sides() {
    for (code, expected) in [
      (RawCode::Char('A'), Key::A),
      (RawCode::Char('!'), Key::Num(1)),
      (RawCode::Char('?'), Key::Slash),
      (RawCode::Char(' '), Key::Space),
      (RawCode::Modifier(Modifier::LeftControl), Key::LeftCtrl),
      (RawCode::Modifier(Modifier::RightControl), Key::RightCtrl),
      (RawCode::Modifier(Modifier::RightAlt), Key::RightAlt),
      (RawCode::Modifier(Modifier::LeftShift), Key::LeftShift),
      (RawCode::BackTab, Key::Tab),
      (RawCode::PageUp, Key::PageUp),
    ] {
      assert_eq!(physical_key(key(code)), Some(expected));
    }
    let mut pad = key(RawCode::Char('1'));
    pad.keypad = true;
    assert_eq!(physical_key(pad), Some(Key::Numpad(1)));
    assert_eq!(physical_key(key(RawCode::Char('中'))), None);
  }

  fn terminal_code(event: TerminalRawKeyEvent) -> Option<TerminalKeyCode> {
    editing_key(event).map(|event| event.code)
  }

  #[test]
  fn editing_commands_preserve_navigation_and_shortcuts() {
    for (ch, command) in [
      ('A', EditCommand::SelectAll),
      ('c', EditCommand::Copy),
      ('x', EditCommand::Cut),
      ('v', EditCommand::Paste),
    ] {
      let key = press(
        RawCode::Char(ch),
        TerminalKeyModifiers {
          control: true,
          ..Default::default()
        },
      );
      assert_eq!(editing_key(key).and_then(edit_command), Some(command));
    }
    assert_eq!(
      editing_key(press(
        RawCode::Left,
        TerminalKeyModifiers {
          control: true,
          shift: true,
          ..Default::default()
        }
      ))
      .and_then(edit_command),
      Some(EditCommand::MoveLeft {
        select: true,
        word: true
      })
    );
  }

  #[test]
  fn terminal_text_accepts_committed_characters_and_repeats_without_shortcuts() {
    let event = raw_key;
    for (character, modifiers) in [
      ('a', TerminalKeyModifiers::default()),
      ('中', TerminalKeyModifiers::default()),
      (
        'A',
        TerminalKeyModifiers {
          shift: true,
          ..Default::default()
        },
      ),
    ] {
      for kind in [TerminalKeyEventKind::Press, TerminalKeyEventKind::Repeat] {
        assert_eq!(
          committed_text(event(RawCode::Char(character), modifiers, kind)),
          Some(character.to_string())
        );
      }
    }
    for (code, modifiers, kind) in [
      (
        RawCode::Char('a'),
        TerminalKeyModifiers::default(),
        TerminalKeyEventKind::Release,
      ),
      (
        RawCode::Char('c'),
        TerminalKeyModifiers {
          control: true,
          ..Default::default()
        },
        TerminalKeyEventKind::Press,
      ),
      (
        RawCode::Char('a'),
        TerminalKeyModifiers {
          alt: true,
          ..Default::default()
        },
        TerminalKeyEventKind::Press,
      ),
      (
        RawCode::Enter,
        TerminalKeyModifiers::default(),
        TerminalKeyEventKind::Press,
      ),
      (
        RawCode::Backspace,
        TerminalKeyModifiers::default(),
        TerminalKeyEventKind::Press,
      ),
    ] {
      assert!(committed_text(event(code, modifiers, kind)).is_none());
    }
  }

  #[test]
  fn editing_key_maps_supported_keys() {
    let cases = [
      (RawCode::Char('a'), TerminalKeyCode::Char('a')),
      (RawCode::Char('我'), TerminalKeyCode::Char('我')),
      (RawCode::Enter, TerminalKeyCode::Enter),
      (RawCode::Esc, TerminalKeyCode::Esc),
      (RawCode::Backspace, TerminalKeyCode::Backspace),
      (RawCode::Delete, TerminalKeyCode::Delete),
      (RawCode::Left, TerminalKeyCode::Left),
      (RawCode::Right, TerminalKeyCode::Right),
      (RawCode::Up, TerminalKeyCode::Up),
      (RawCode::Down, TerminalKeyCode::Down),
      (RawCode::Home, TerminalKeyCode::Home),
      (RawCode::End, TerminalKeyCode::End),
    ];

    for (input, expected) in cases {
      assert_eq!(terminal_code(key(input)), Some(expected));
    }
    assert_eq!(terminal_code(key(RawCode::F(1))), None);
    assert_eq!(terminal_code(key(RawCode::Tab)), None);
  }

  #[test]
  fn editing_key_filters_kind_and_modifiers() {
    assert_eq!(
      terminal_code(raw_key(
        RawCode::Char('a'),
        TerminalKeyModifiers::default(),
        TerminalKeyEventKind::Repeat,
      )),
      Some(TerminalKeyCode::Char('a'))
    );
    assert_eq!(
      terminal_code(raw_key(
        RawCode::Char('a'),
        TerminalKeyModifiers::default(),
        TerminalKeyEventKind::Release,
      )),
      None
    );
    assert_eq!(
      terminal_code(press(
        RawCode::Char('A'),
        TerminalKeyModifiers {
          shift: true,
          ..Default::default()
        },
      )),
      Some(TerminalKeyCode::Char('A'))
    );
    assert_eq!(
      editing_key(press(
        RawCode::Enter,
        TerminalKeyModifiers {
          control: true,
          ..Default::default()
        }
      )),
      Some(TerminalKeyEvent {
        code: TerminalKeyCode::Enter,
        ctrl: true,
        shift: false,
      })
    );
    assert_eq!(
      editing_key(press(
        RawCode::Char('a'),
        TerminalKeyModifiers {
          control: true,
          ..Default::default()
        },
      )),
      Some(TerminalKeyEvent {
        code: TerminalKeyCode::Char('a'),
        ctrl: true,
        shift: false,
      })
    );
    assert_eq!(
      terminal_code(press(
        RawCode::Left,
        TerminalKeyModifiers {
          control: true,
          shift: true,
          ..Default::default()
        },
      )),
      Some(TerminalKeyCode::Left)
    );
    assert_eq!(
      terminal_code(press(
        RawCode::Char('z'),
        TerminalKeyModifiers {
          control: true,
          ..Default::default()
        },
      )),
      None
    );
    for modifiers in [
      TerminalKeyModifiers {
        alt: true,
        ..Default::default()
      },
      TerminalKeyModifiers {
        super_key: true,
        ..Default::default()
      },
      TerminalKeyModifiers {
        hyper: true,
        ..Default::default()
      },
      TerminalKeyModifiers {
        meta: true,
        ..Default::default()
      },
    ] {
      assert_eq!(terminal_code(press(RawCode::Char('a'), modifiers)), None);
    }
  }
}
