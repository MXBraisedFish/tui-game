//! Translate physical hook events without using the global text stream.

use super::CaptureReport;
use rdev::{Button, EventType, Key as RdevKey};
use tg_core_input::{Key, KeyEvent, KeyEventKind, MouseButton};
use tg_service_terminal::KeyboardEnhancementStatus;

/// The startup policy for the optional keyboard and side-button hook.
///
/// # Examples
///
/// ```rust
/// use tg_service_input_capture::GlobalHookPolicy;
/// assert_eq!(GlobalHookPolicy::default(), GlobalHookPolicy::Auto);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlobalHookPolicy {
  /// Supplement native keyboards with side buttons on local Windows. Also listen for keys on basic terminals.
  #[default]
  Auto,
  /// Explicitly opt into hook capture, including on macOS or X11.
  Enabled,
  /// Keep all keyboard input local to the terminal.
  Disabled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HookMode {
  SideButtons,
  Full,
}

impl GlobalHookPolicy {
  pub(super) fn resolve(
    self,
    keyboard: KeyboardEnhancementStatus,
    os: &str,
    env: impl Fn(&str) -> Option<String>,
  ) -> Result<HookMode, &'static str> {
    match self {
      Self::Enabled => return Ok(HookMode::Full),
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
      Ok(match keyboard {
        KeyboardEnhancementStatus::WindowsNative | KeyboardEnhancementStatus::KittyEnhanced => {
          HookMode::SideButtons
        }
        _ => HookMode::Full,
      })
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

fn mouse_side_button_from_rdev_code(os: &str, code: u8) -> MouseButton {
  let back = match os {
    "windows" => 1,
    "macos" => 3,
    _ => 8,
  };
  if code == back {
    MouseButton::Back
  } else if code == back + 1 {
    MouseButton::Forward
  } else {
    MouseButton::Extra(code)
  }
}

pub(super) fn report(event: EventType, mode: HookMode) -> Option<CaptureReport> {
  match event {
    EventType::ButtonPress(Button::Unknown(code))
    | EventType::ButtonRelease(Button::Unknown(code)) => Some(CaptureReport::GlobalMouseButton {
      button: mouse_side_button_from_rdev_code(std::env::consts::OS, code),
      pressed: matches!(event, EventType::ButtonPress(_)),
    }),
    EventType::KeyPress(key) | EventType::KeyRelease(key) if mode == HookMode::Full => {
      Some(CaptureReport::GlobalKey(KeyEvent {
        key: key_from_rdev(key)?,
        kind: if matches!(event, EventType::KeyPress(_)) {
          KeyEventKind::Press
        } else {
          KeyEventKind::Release
        },
      }))
    }
    _ => None,
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn hook_modes_and_side_buttons_are_platform_specific() {
    use KeyboardEnhancementStatus::*;
    for keyboard in [WindowsNative, KittyEnhanced, Unsupported, Disabled] {
      let expected = if matches!(keyboard, WindowsNative | KittyEnhanced) {
        HookMode::SideButtons
      } else {
        HookMode::Full
      };
      assert_eq!(
        GlobalHookPolicy::Auto.resolve(keyboard, "windows", |_| None),
        Ok(expected)
      );
      for os in ["windows", "macos", "linux"] {
        assert_eq!(
          GlobalHookPolicy::Enabled.resolve(keyboard, os, |_| None),
          Ok(HookMode::Full)
        );
      }
    }
    for (os, back) in [("windows", 1), ("macos", 3), ("linux", 8)] {
      assert_eq!(
        mouse_side_button_from_rdev_code(os, back),
        MouseButton::Back
      );
      assert_eq!(
        mouse_side_button_from_rdev_code(os, back + 1),
        MouseButton::Forward
      );
      assert_eq!(
        mouse_side_button_from_rdev_code(os, 14),
        MouseButton::Extra(14)
      );
    }
    for mode in [HookMode::Full, HookMode::SideButtons] {
      for button in [Button::Left, Button::Middle, Button::Right] {
        assert!(report(EventType::ButtonPress(button), mode).is_none());
        assert!(report(EventType::ButtonRelease(button), mode).is_none());
      }
      assert_eq!(
        report(EventType::KeyPress(RdevKey::ControlLeft), mode).is_some(),
        mode == HookMode::Full
      );
      for pressed in [true, false] {
        let button = Button::Unknown(14);
        let event = if pressed {
          EventType::ButtonPress(button)
        } else {
          EventType::ButtonRelease(button)
        };
        assert_eq!(
          report(event, mode),
          Some(CaptureReport::GlobalMouseButton {
            button: MouseButton::Extra(14),
            pressed
          })
        );
      }
    }
  }

  #[test]
  fn automatic_hook_is_local_windows_only() {
    use GlobalHookPolicy::*;
    let resolve = |policy: GlobalHookPolicy, os: &str, key: &str, value: &str| {
      policy.resolve(KeyboardEnhancementStatus::WindowsNative, os, |name| {
        (name == key).then(|| value.to_owned())
      })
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
