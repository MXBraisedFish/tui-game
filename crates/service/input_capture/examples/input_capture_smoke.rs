//! Exercise the managed capture pipeline with injected reports and no physical devices.
//!
//! Run `cargo run -p tg-service-input-capture --example input_capture_smoke --locked`.

use std::sync::mpsc;
use std::time::{Duration, Instant};
use tg_core_input::{
  FocusEvent, InputBackendKind, Key, KeyEvent, KeyEventKind, ResizeEvent, SystemEvent,
};
use tg_service_async::{AsyncRuntime, TaskStatusEvent};
use tg_service_input_capture::{CaptureReport, CapturedInputEvent as Event, InputCaptureService};
use tg_service_terminal::{
  KeyboardEnhancementStatus, TerminalEvent, TerminalKeyCode, TerminalKeyEventKind,
  TerminalRawKeyEvent,
};

fn main() {
  let mut runtime = AsyncRuntime::<TaskStatusEvent>::with_worker_count(1);
  let mut capture = InputCaptureService::new(runtime.wake_handle());
  for (keyboard, backend) in [
    (
      KeyboardEnhancementStatus::Unsupported,
      InputBackendKind::TerminalBasic,
    ),
    (
      KeyboardEnhancementStatus::KittyEnhanced,
      InputBackendKind::TerminalNative,
    ),
    (
      KeyboardEnhancementStatus::WindowsNative,
      InputBackendKind::TerminalNative,
    ),
  ] {
    let (sender, receiver) = mpsc::channel();
    assert!(
      capture.start_with_source(&mut runtime, keyboard, true, move |timeout| Ok(
        receiver.recv_timeout(timeout).ok()
      ))
    );
    let initial = capture.backend_status();
    assert_eq!(initial.active_backend, backend);
    assert!(initial.global_hook_enabled && !initial.global_hook_observed);
    assert_eq!(
      capture.drain_events(),
      [Event::BackendChanged(initial.clone())]
    );
    runtime.wait_timeout(Duration::ZERO);
    let enter = |kind| {
      CaptureReport::Terminal(TerminalEvent::Key(TerminalRawKeyEvent {
        code: TerminalKeyCode::Enter,
        kind,
        modifiers: Default::default(),
        keypad: false,
        caps_lock: false,
        num_lock: false,
      }))
    };
    let press = KeyEvent {
      key: Key::RightCtrl,
      kind: KeyEventKind::Press,
    };
    let release = KeyEvent {
      kind: KeyEventKind::Release,
      ..press
    };
    let started = Instant::now();
    sender.send(enter(TerminalKeyEventKind::Press)).unwrap();
    runtime.wait_timeout(Duration::from_secs(3));
    assert!(started.elapsed() < Duration::from_secs(1));
    assert!(runtime.poll_events().is_empty());
    for event in [
      enter(TerminalKeyEventKind::Release),
      CaptureReport::GlobalKey(press),
      enter(TerminalKeyEventKind::Press),
      CaptureReport::GlobalKey(release),
      CaptureReport::Terminal(TerminalEvent::FocusLost),
      CaptureReport::GlobalKey(press),
      CaptureReport::GlobalKey(release),
      CaptureReport::Terminal(TerminalEvent::FocusGained),
      CaptureReport::Terminal(TerminalEvent::Paste("text".to_owned())),
      CaptureReport::HookFailed("simulated disconnect".into()),
      enter(TerminalKeyEventKind::Press),
      enter(TerminalKeyEventKind::Release),
      CaptureReport::Terminal(TerminalEvent::Resize(90, 30)),
    ] {
      sender.send(event).unwrap();
    }
    let mut events = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
      events.extend(capture.drain_events());
      if events.last()
        == Some(&Event::System(SystemEvent::Resize(ResizeEvent {
          width: 90,
          height: 30,
        })))
      {
        break;
      }
      assert!(
        Instant::now() < deadline,
        "incomplete capture stream {events:?}"
      );
      runtime.wait_until(deadline);
    }
    let edges: Vec<_> = events
      .iter()
      .filter_map(|event| match event {
        Event::Key(edge) => Some(*edge),
        _ => None,
      })
      .collect();
    let down = KeyEvent {
      key: Key::Enter,
      kind: KeyEventKind::Press,
    };
    let up = KeyEvent {
      kind: KeyEventKind::Release,
      ..down
    };
    assert_eq!(edges, [down, up, press, release, down, up]);
    let boundary = events
      .iter()
      .position(|e| matches!(e, Event::BackendChanged(_)))
      .unwrap();
    let Event::BackendChanged(active) = &events[boundary] else {
      unreachable!()
    };
    assert_eq!(active.generation, initial.generation + 1);
    assert_eq!(active.active_backend, InputBackendKind::GlobalHook);
    assert!(active.global_hook_observed);
    assert_eq!(events[boundary + 1], Event::Key(press));
    assert!(
      events.contains(&Event::System(SystemEvent::Focus(FocusEvent {
        gained: false
      })))
    );
    assert_eq!(
      events
        .iter()
        .filter(|e| matches!(e, Event::System(SystemEvent::TerminalKey(_))))
        .count(),
      3
    );
    assert!(events.contains(&Event::Text("text".into())));
    let restored = capture.backend_status();
    assert_eq!(restored.active_backend, backend);
    assert_eq!(restored.generation, initial.generation + 2);
    assert!(events.contains(&Event::BackendChanged(restored)));
    assert_eq!(capture.drain_errors()[0].0, "simulated disconnect");
    assert!(capture.drain_errors().is_empty());
    assert!(capture.stop(&mut runtime, deadline));
    assert!(sender.send(CaptureReport::GlobalKey(press)).is_err());
  }
  assert!(runtime.shutdown());
  println!("input capture ok, terminal fallback, hook evidence, focus, wake and stop verified");
}
