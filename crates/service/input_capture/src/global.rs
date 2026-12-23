//! Translate physical hook events without using the global text stream.

use rdev::{Event, EventType, Key as RdevKey};
use tg_core_input::{Key, KeyEvent, KeyEventKind};

/// The startup policy for the optional physical keyboard hook.
///
/// # Examples
///
/// ```rust
/// use tg_service_input_capture::GlobalHookPolicy;
/// assert_eq!(GlobalHookPolicy::default(), GlobalHookPolicy::Auto);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlobalHookPolicy {
  /// Enable the hook on local Windows consoles. Prefer terminal input elsewhere.
  #[default]
  Auto,
  /// Explicitly opt into hook capture, including on macOS or X11.
  Enabled,
  /// Keep all keyboard input local to the terminal.
  Disabled,
}

impl GlobalHookPolicy {
  pub(super) fn resolve(
    self,
    os: &str,
    env: impl Fn(&str) -> Option<String>,
  ) -> Result<(), &'static str> {
    match self {
      Self::Enabled => return Ok(()),
      Self::Disabled => return Err("Global hook disabled by policy"),
      Self::Auto => {}
    }
    let present = |name| env(name).is_some_and(|value| !value.is_empty());
    if ["SSH_TTY", "SSH_CONNECTION", "SSH_CLIENT"]
      .into_iter()
      .any(present)
    {
      Err("Terminal input preferred over SSH")
    } else if present("WSL_INTEROP") || present("WSL_DISTRO_NAME") {
      Err("Terminal input preferred under WSL")
    } else if os == "windows" {
      Ok(())
    } else if os == "linux"
      && (present("WAYLAND_DISPLAY")
        || env("XDG_SESSION_TYPE").is_some_and(|s| s.eq_ignore_ascii_case("wayland")))
    {
      Err("No native Wayland hook available")
    } else {
      Err("Global hook requires explicit opt-in on this platform")
    }
  }
}

fn key_from_rdev(key: RdevKey) -> Option<Key> {
  match key {
    RdevKey::Escape => Some(Key::Esc),

    RdevKey::Return => Some(Key::Enter),
    RdevKey::Tab => Some(Key::Tab),
    RdevKey::Backspace => Some(Key::Backspace),
    RdevKey::Space => Some(Key::Space),

    RdevKey::UpArrow => Some(Key::Up),
    RdevKey::DownArrow => Some(Key::Down),
    RdevKey::LeftArrow => Some(Key::Left),
    RdevKey::RightArrow => Some(Key::Right),

    RdevKey::Home => Some(Key::Home),
    RdevKey::End => Some(Key::End),
    RdevKey::PageUp => Some(Key::PageUp),
    RdevKey::PageDown => Some(Key::PageDown),
    RdevKey::Insert => Some(Key::Insert),
    RdevKey::Delete => Some(Key::Delete),

    RdevKey::F1 => Some(Key::Fn(1)),
    RdevKey::F2 => Some(Key::Fn(2)),
    RdevKey::F3 => Some(Key::Fn(3)),
    RdevKey::F4 => Some(Key::Fn(4)),
    RdevKey::F5 => Some(Key::Fn(5)),
    RdevKey::F6 => Some(Key::Fn(6)),
    RdevKey::F7 => Some(Key::Fn(7)),
    RdevKey::F8 => Some(Key::Fn(8)),
    RdevKey::F9 => Some(Key::Fn(9)),
    RdevKey::F10 => Some(Key::Fn(10)),
    RdevKey::F11 => Some(Key::Fn(11)),
    RdevKey::F12 => Some(Key::Fn(12)),

    RdevKey::Num0 => Some(Key::Num(0)),
    RdevKey::Num1 => Some(Key::Num(1)),
    RdevKey::Num2 => Some(Key::Num(2)),
    RdevKey::Num3 => Some(Key::Num(3)),
    RdevKey::Num4 => Some(Key::Num(4)),
    RdevKey::Num5 => Some(Key::Num(5)),
    RdevKey::Num6 => Some(Key::Num(6)),
    RdevKey::Num7 => Some(Key::Num(7)),
    RdevKey::Num8 => Some(Key::Num(8)),
    RdevKey::Num9 => Some(Key::Num(9)),

    RdevKey::KeyA => Some(Key::A),
    RdevKey::KeyB => Some(Key::B),
    RdevKey::KeyC => Some(Key::C),
    RdevKey::KeyD => Some(Key::D),
    RdevKey::KeyE => Some(Key::E),
    RdevKey::KeyF => Some(Key::F),
    RdevKey::KeyG => Some(Key::G),
    RdevKey::KeyH => Some(Key::H),
    RdevKey::KeyI => Some(Key::I),
    RdevKey::KeyJ => Some(Key::J),
    RdevKey::KeyK => Some(Key::K),
    RdevKey::KeyL => Some(Key::L),
    RdevKey::KeyM => Some(Key::M),
    RdevKey::KeyN => Some(Key::N),
    RdevKey::KeyO => Some(Key::O),
    RdevKey::KeyP => Some(Key::P),
    RdevKey::KeyQ => Some(Key::Q),
    RdevKey::KeyR => Some(Key::R),
    RdevKey::KeyS => Some(Key::S),
    RdevKey::KeyT => Some(Key::T),
    RdevKey::KeyU => Some(Key::U),
    RdevKey::KeyV => Some(Key::V),
    RdevKey::KeyW => Some(Key::W),
    RdevKey::KeyX => Some(Key::X),
    RdevKey::KeyY => Some(Key::Y),
    RdevKey::KeyZ => Some(Key::Z),

    RdevKey::ControlLeft => Some(Key::LeftCtrl),
    RdevKey::ControlRight => Some(Key::RightCtrl),

    RdevKey::ShiftLeft => Some(Key::LeftShift),
    RdevKey::ShiftRight => Some(Key::RightShift),

    RdevKey::Alt => Some(Key::LeftAlt),
    RdevKey::AltGr => Some(Key::RightAlt),

    RdevKey::MetaLeft => Some(Key::LeftMeta),
    RdevKey::MetaRight => Some(Key::RightMeta),

    RdevKey::CapsLock => Some(Key::CapsLock),
    RdevKey::NumLock => Some(Key::NumLock),
    RdevKey::ScrollLock => Some(Key::ScrollLock),

    RdevKey::PrintScreen => Some(Key::PrintScreen),
    RdevKey::Pause => Some(Key::Pause),

    RdevKey::BackQuote => Some(Key::BackQuote),
    RdevKey::Minus => Some(Key::Minus),
    RdevKey::Equal => Some(Key::Equal),
    RdevKey::LeftBracket => Some(Key::LeftBracket),
    RdevKey::RightBracket => Some(Key::RightBracket),
    RdevKey::BackSlash => Some(Key::BackSlash),
    RdevKey::SemiColon => Some(Key::Semicolon),
    RdevKey::Quote => Some(Key::Quote),
    RdevKey::Comma => Some(Key::Comma),
    RdevKey::Dot => Some(Key::Dot),
    RdevKey::Slash => Some(Key::Slash),

    RdevKey::Kp0 => Some(Key::Numpad(0)),
    RdevKey::Kp1 => Some(Key::Numpad(1)),
    RdevKey::Kp2 => Some(Key::Numpad(2)),
    RdevKey::Kp3 => Some(Key::Numpad(3)),
    RdevKey::Kp4 => Some(Key::Numpad(4)),
    RdevKey::Kp5 => Some(Key::Numpad(5)),
    RdevKey::Kp6 => Some(Key::Numpad(6)),
    RdevKey::Kp7 => Some(Key::Numpad(7)),
    RdevKey::Kp8 => Some(Key::Numpad(8)),
    RdevKey::Kp9 => Some(Key::Numpad(9)),

    RdevKey::KpPlus => Some(Key::NumpadAdd),
    RdevKey::KpMinus => Some(Key::NumpadSubtract),
    RdevKey::KpMultiply => Some(Key::NumpadMultiply),
    RdevKey::KpDivide => Some(Key::NumpadDivide),
    RdevKey::KpReturn => Some(Key::NumpadEnter),
    RdevKey::KpDelete => Some(Key::NumpadDelete),

    RdevKey::Unknown(code) => Some(Key::Unknown(code)),
    _ => None,
  }
}

pub(super) fn key_event_from_rdev(event: Event) -> Option<KeyEvent> {
  match event.event_type {
    EventType::KeyPress(key) => key_from_rdev(key).map(|key| KeyEvent {
      key,
      kind: KeyEventKind::Press,
    }),
    EventType::KeyRelease(key) => key_from_rdev(key).map(|key| KeyEvent {
      key,
      kind: KeyEventKind::Release,
    }),
    _ => None,
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn automatic_hook_is_local_windows_only() {
    use GlobalHookPolicy::*;
    let resolve = |policy: GlobalHookPolicy, os: &str, key: &str, value: &str| {
      policy.resolve(os, |name| (name == key).then(|| value.to_owned()))
    };
    assert!(resolve(Auto, "windows", "", "").is_ok());
    for key in [
      "SSH_CLIENT",
      "SSH_TTY",
      "SSH_CONNECTION",
      "WSL_INTEROP",
      "WSL_DISTRO_NAME",
    ] {
      assert!(resolve(Auto, "windows", key, "active").is_err());
      assert!(resolve(Auto, "linux", key, "active").is_err());
    }
    for (os, key, value) in [
      ("macos", "", ""),
      ("linux", "DISPLAY", ":0"),
      ("linux", "WAYLAND_DISPLAY", "wayland-0"),
      ("linux", "XDG_SESSION_TYPE", "Wayland"),
    ] {
      assert!(resolve(Auto, os, key, value).is_err());
    }
    assert!(resolve(Enabled, "macos", "", "").is_ok());
    assert!(resolve(Enabled, "linux", "DISPLAY", ":0").is_ok());
    assert!(resolve(Disabled, "windows", "", "").is_err());
  }

  #[test]
  fn rdev_modifier_events_keep_the_reported_side() {
    let cases = [
      (RdevKey::ControlLeft, Key::LeftCtrl),
      (RdevKey::ControlRight, Key::RightCtrl),
      (RdevKey::ShiftLeft, Key::LeftShift),
      (RdevKey::ShiftRight, Key::RightShift),
      (RdevKey::Alt, Key::LeftAlt),
      (RdevKey::AltGr, Key::RightAlt),
      (RdevKey::MetaLeft, Key::LeftMeta),
      (RdevKey::MetaRight, Key::RightMeta),
    ];
    for (source, expected) in cases {
      assert_eq!(key_from_rdev(source), Some(expected));
    }
  }
}
