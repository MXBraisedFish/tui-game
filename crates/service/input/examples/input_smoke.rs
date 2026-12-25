//! Exercise the purified single-queue input state machine without a terminal device.
//!
//! Run `cargo run -p tg-service-input --example input_smoke --locked`.

use tg_service_input::{
  EditCommand, EventSeq, FunnelInputEvent, InputBackendKind, InputFrameEvent, InputService,
  InputTrigger, Key, KeyState, KeyTransition, KeyTransitionKind, ModifiersState, MouseButton,
  MouseEventKind, PointerEvent, Sequenced, TextInputEvent, TriggerTransition, WindowEvent,
};

fn main() {
  let mut input = InputService::new();
  let mut seq_num = 0u64;
  let mut next = |event: FunnelInputEvent| {
    seq_num += 1;
    Sequenced {
      seq: EventSeq(seq_num),
      event,
    }
  };
  let key = |key, kind| {
    FunnelInputEvent::Key(KeyTransition {
      key,
      kind,
      modifiers: ModifiersState::default(),
      source: InputBackendKind::Mock,
      synthetic: false,
    })
  };

  assert!(!input.has_confirmed_focus());
  let mut startup = InputService::new();
  assert!(startup.confirm_initial_focus(false));
  assert!(!startup.is_focused() && !startup.confirm_initial_focus(true));

  // Frame 1: resize + key press + mouse press.
  input.begin_frame();
  input.ingest_funnel_events([
    next(FunnelInputEvent::Window(WindowEvent::Resized {
      width: 100,
      height: 30,
    })),
    next(key(Key::A, KeyTransitionKind::Press)),
    next(FunnelInputEvent::Pointer(PointerEvent {
      kind: MouseEventKind::Press,
      button: Some(MouseButton::Left),
      scroll: None,
      position: Some((5, 8)),
      modifiers: ModifiersState::default(),
    })),
  ]);
  input.poll();
  assert_eq!(input.window_size(), Some((100, 30)));
  assert!(input.is_down(Key::A) && input.was_pressed(Key::A));
  assert!(input.is_mouse_down(MouseButton::Left));
  assert!(input.has_confirmed_focus());
  assert!(!input.confirm_initial_focus(false));
  assert_eq!(
    input.trigger_transitions(),
    &[
      TriggerTransition {
        trigger: InputTrigger::Key(Key::A),
        pressed: true,
      },
      TriggerTransition {
        trigger: InputTrigger::Mouse(MouseButton::Left),
        pressed: true,
      },
    ]
  );

  // Frame 2: cross-frame keyboard Held and mouse Hold.
  input.begin_frame();
  input.poll();
  assert!(matches!(
    input.frame_events()[0].event,
    InputFrameEvent::Key {
      key: Key::A,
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
      ..
    })
  ));

  // Frame 3: focus loss closes held inputs before emitting Window(FocusChanged(false)).
  input.begin_frame();
  input.push_funnel_event(next(FunnelInputEvent::Window(WindowEvent::FocusChanged {
    focused: false,
  })));
  input.poll();
  assert!(input.focus_lost_in_frame());
  assert!(!input.confirm_initial_focus(true));
  assert!(!input.is_focused());
  assert!(!input.is_down(Key::A));
  assert!(!input.is_mouse_down(MouseButton::Left));
  assert!(matches!(
    input.frame_events().last().unwrap().event,
    InputFrameEvent::Window(WindowEvent::FocusChanged { focused: false })
  ));

  // Frame 4: unfocused release unblocks A; focus regained + fresh press + text track.
  input.begin_frame();
  input.ingest_funnel_events([
    next(key(Key::A, KeyTransitionKind::Release)),
    next(FunnelInputEvent::Window(WindowEvent::FocusChanged {
      focused: true,
    })),
    next(key(Key::A, KeyTransitionKind::Press)),
    next(FunnelInputEvent::Text(TextInputEvent::Commit {
      text: "hello".into(),
      is_paste: false,
    })),
    next(FunnelInputEvent::Text(TextInputEvent::Edit(
      EditCommand::Backspace,
    ))),
  ]);
  input.poll();
  assert_eq!(
    input.unfocused_trigger_releases(),
    &[InputTrigger::Key(Key::A)]
  );
  assert!(input.is_down(Key::A));
  assert!(input.frame_events().iter().any(|e| matches!(
    &e.event,
    InputFrameEvent::Text(TextInputEvent::Commit { text, .. }) if text == "hello"
  )));

  println!(
    "input ok: single funnel queue, startup focus, focus guard, mouse hold, text isolation verified"
  );
}
