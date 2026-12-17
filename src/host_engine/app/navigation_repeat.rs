//! Repeat non-committing navigation while the binding and owning page stay active.

use std::time::{Duration, Instant};

use tg_service_input::{
  InputActionEvent, InputEventType, InputService, KeyBinding, KeyPattern, KeyState,
};

use super::UiNodeKind;

const INITIAL_DELAY: Duration = Duration::from_millis(350);
const INTERVAL: Duration = Duration::from_millis(70);

#[derive(Default)]
pub(super) struct NavigationRepeat {
  pending: Option<Pending>,
}

struct Pending {
  owner: UiNodeKind,
  binding: KeyBinding,
  next: Instant,
}

impl NavigationRepeat {
  pub(super) fn clear(&mut self) {
    self.pending = None;
  }

  pub(super) fn observe(
    &mut self,
    owner: Option<UiNodeKind>,
    event: &InputActionEvent,
    input: &InputService,
    now: Instant,
  ) {
    match event.state {
      KeyState::Pressed => {
        self.clear();
        let Some(owner) = owner else { return };
        if !input.has_confirmed_focus() || !is_navigation(&event.action) {
          return;
        }
        // Terminal-only key reports arrive as press/release pairs. They never arm this timer.
        if let Some(binding) = input.key_bindings().iter().find(|binding| {
          binding.action == event.action
            && matches!(binding.pattern, KeyPattern::Single(key) if input.is_down(key))
        }) {
          self.arm(owner, binding.clone(), now);
        }
      }
      KeyState::Released => {
        if self
          .pending
          .as_ref()
          .is_some_and(|pending| pending.binding.action == event.action)
        {
          self.clear();
        }
      }
      KeyState::Held => {}
    }
  }

  pub(super) fn next(
    &mut self,
    owner: Option<UiNodeKind>,
    input: &InputService,
    now: Instant,
  ) -> Option<InputActionEvent> {
    if !input.has_confirmed_focus() {
      self.clear();
      return None;
    }
    self.take_due(owner, now, |binding| {
      input.key_bindings().contains(binding)
        && matches!(binding.pattern, KeyPattern::Single(key) if input.is_down(key))
    })
  }

  fn arm(&mut self, owner: UiNodeKind, binding: KeyBinding, now: Instant) {
    self.pending = Some(Pending {
      owner,
      binding,
      next: now + INITIAL_DELAY,
    });
  }

  fn take_due(
    &mut self,
    owner: Option<UiNodeKind>,
    now: Instant,
    still_bound_and_held: impl FnOnce(&KeyBinding) -> bool,
  ) -> Option<InputActionEvent> {
    let pending = self.pending.as_mut()?;
    if Some(pending.owner) != owner || !still_bound_and_held(&pending.binding) {
      self.clear();
      return None;
    }
    if now < pending.next {
      return None;
    }
    // Deliver at most one event after a slow frame.
    pending.next = now + INTERVAL;
    Some(InputActionEvent {
      event_type: InputEventType::Keyboard,
      action: pending.binding.action.clone(),
      state: KeyState::Pressed,
    })
  }
}

fn is_navigation(action: &str) -> bool {
  let Some((scope, name)) = action.split_once('.') else {
    return false;
  };
  let name = if scope == "fonts_settings" {
    match name {
      "focus_up.move_up" => "focus_up",
      "focus_down.move_down" => "focus_down",
      _ => name,
    }
  } else {
    name
  };
  matches!(
    name,
    "focus_up"
      | "focus_down"
      | "focus_left"
      | "focus_right"
      | "scroll_up"
      | "scroll_down"
      | "scroll_left"
      | "scroll_right"
      | "previous_page"
      | "next_page"
      | "page_up"
      | "page_down"
      | "flip_forward"
      | "flip_backward"
  )
}

#[cfg(test)]
mod tests {
  use super::*;
  use tg_service_input::{FocusEvent, Key, KeyEvent, KeyEventKind, SystemEvent};
  use tg_service_log::LogService;

  #[test]
  fn repeats_one_navigation_step_after_delay_and_never_catches_up() {
    let mut input = InputService::new();
    let mut log = LogService::new();
    let binding = KeyBinding {
      pattern: KeyPattern::Single(Key::Down),
      action: "recording_list.focus_down".to_string(),
      priority: 0,
    };
    input.load_key_bindings(vec![binding.clone()]);
    input.queue_system_event(SystemEvent::Focus(FocusEvent { gained: true }), &mut log);
    input.queue_key_event(
      KeyEvent {
        key: Key::Down,
        kind: KeyEventKind::Press,
      },
      &mut log,
    );
    input.poll();
    let owner = UiNodeKind::RecordingList;
    let now = Instant::now();
    let mut repeat = NavigationRepeat::default();
    let event = input.collect_action_events().into_iter().next().unwrap();
    repeat.observe(Some(owner), &event, &input, now);
    assert!(
      repeat
        .next(
          Some(owner),
          &input,
          now + INITIAL_DELAY - Duration::from_millis(1)
        )
        .is_none()
    );
    let late = now + Duration::from_secs(3);
    assert_eq!(repeat.next(Some(owner), &input, late), Some(event));
    assert!(repeat.next(Some(owner), &input, late).is_none());
    assert!(repeat.next(Some(owner), &input, late + INTERVAL).is_some());
    input.queue_key_event(
      KeyEvent {
        key: Key::Down,
        kind: KeyEventKind::Release,
      },
      &mut log,
    );
    input.poll();
    assert!(
      repeat
        .next(Some(owner), &input, late + 2 * INTERVAL)
        .is_none()
    );
    repeat.arm(owner, binding.clone(), now);
    assert!(
      repeat
        .take_due(Some(UiNodeKind::ScreenshotList), late, |_| true)
        .is_none()
    );
    repeat.arm(owner, binding, now);
    assert!(repeat.take_due(Some(owner), late, |_| false).is_none());
  }

  #[test]
  fn committing_actions_are_never_repeatable() {
    for action in [
      "fonts_settings.confirm",
      "fonts_settings.del",
      "recording_list.back",
      "home.confirm",
      "recording_list.switch",
      "screenshot_list.copy",
      "game_list.start",
    ] {
      assert!(!is_navigation(action), "{action}");
    }
    assert!(is_navigation("fonts_settings.focus_up.move_up"));
  }
}
