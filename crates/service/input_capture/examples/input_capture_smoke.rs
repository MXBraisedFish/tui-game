//! Exercise the managed capture pipeline with injected reports and no physical devices.
//!
//! Run `cargo run -p tg-service-input-capture --example input_capture_smoke --locked`.

use std::sync::mpsc;
use std::time::{Duration, Instant};
use tg_core_input::{
  EditCommand, FunnelInputEvent, InputBackendKind, Key, KeyEvent, KeyEventKind, KeyTransitionKind,
  MouseButton, MouseEventKind, PointerEvent, PointerTier, TextInputEvent, WindowEvent,
};
use tg_service_async::{AsyncRuntime, TaskStatusEvent};
use tg_service_input_capture::{CaptureReport, InputCaptureService};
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
    let initial_events = capture.drain_funnel_events();
    assert_eq!(initial_events.len(), 1);
    assert_eq!(
      initial_events[0].event,
      FunnelInputEvent::Window(WindowEvent::BackendChanged(initial.clone()))
    );
    assert_eq!(initial.pointer_tier, PointerTier::FullWithSideButtons);
    for pressed in [true, false] {
      sender
        .send(CaptureReport::GlobalMouseButton {
          button: MouseButton::Back,
          pressed,
        })
        .unwrap();
    }
    let mut sides = Vec::new();
    let limit = Instant::now() + Duration::from_secs(2);
    while sides.len() < 2 {
      assert!(Instant::now() < limit);
      runtime.wait_until(limit);
      sides.extend(capture.drain_funnel_events());
    }
    assert!(sides[0].seq < sides[1].seq);
    for (edge, kind) in sides
      .iter()
      .zip([MouseEventKind::Press, MouseEventKind::Release])
    {
      assert_eq!(
        edge.event,
        FunnelInputEvent::Pointer(PointerEvent {
          kind,
          button: Some(MouseButton::Back),
          position: None,
          scroll: None,
          modifiers: Default::default()
        })
      );
    }
    assert_eq!(capture.backend_status(), initial);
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
    let mut sequenced = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
      sequenced.extend(capture.drain_funnel_events());
      if sequenced.last().map(|item| &item.event)
        == Some(&FunnelInputEvent::Window(WindowEvent::Resized {
          width: 90,
          height: 30,
        }))
      {
        break;
      }
      assert!(
        Instant::now() < deadline,
        "incomplete capture stream {sequenced:?}"
      );
      runtime.wait_until(deadline);
    }
    assert!(sequenced.windows(2).all(|pair| pair[0].seq < pair[1].seq));
    let events: Vec<_> = sequenced.into_iter().map(|item| item.event).collect();
    let edges: Vec<_> = events
      .iter()
      .filter_map(|event| match event {
        FunnelInputEvent::Key(edge) => Some((edge.key, edge.kind)),
        _ => None,
      })
      .collect();
    assert_eq!(
      edges,
      [
        (Key::Enter, KeyTransitionKind::Press),
        (Key::Enter, KeyTransitionKind::Release),
        (Key::RightCtrl, KeyTransitionKind::Press),
        (Key::RightCtrl, KeyTransitionKind::Release),
        (Key::Enter, KeyTransitionKind::Press),
        (Key::Enter, KeyTransitionKind::Release),
      ]
    );
    let boundary = events
      .iter()
      .position(|e| matches!(e, FunnelInputEvent::Window(WindowEvent::BackendChanged(_))))
      .unwrap();
    let FunnelInputEvent::Window(WindowEvent::BackendChanged(active)) = &events[boundary] else {
      unreachable!()
    };
    assert_eq!(active.generation, initial.generation + 1);
    assert_eq!(active.active_backend, InputBackendKind::GlobalHook);
    assert!(active.global_hook_observed);
    assert!(matches!(
      events[boundary + 1],
      FunnelInputEvent::Key(edge) if edge.key == Key::RightCtrl && edge.kind == KeyTransitionKind::Press
    ));
    assert!(
      events.contains(&FunnelInputEvent::Window(WindowEvent::FocusChanged {
        focused: false,
      }))
    );
    assert_eq!(
      events
        .iter()
        .filter(|e| matches!(
          e,
          FunnelInputEvent::Text(TextInputEvent::Edit(EditCommand::Enter))
        ))
        .count(),
      3
    );
    assert!(
      events.contains(&FunnelInputEvent::Text(TextInputEvent::Commit {
        text: "text".into(),
        is_paste: true,
      }))
    );
    let restored = capture.backend_status();
    assert_eq!(restored.active_backend, backend);
    assert_eq!(restored.pointer_tier, PointerTier::TerminalStandard);
    assert_eq!(restored.generation, initial.generation + 2);
    assert!(
      events.contains(&FunnelInputEvent::Window(WindowEvent::BackendChanged(
        restored
      )))
    );
    assert_eq!(capture.drain_errors()[0].0, "simulated disconnect");
    assert!(capture.drain_errors().is_empty());
    assert!(capture.stop(&mut runtime, deadline));
    assert!(sender.send(CaptureReport::GlobalKey(press)).is_err());
  }
  assert!(runtime.shutdown());
  println!("input capture ok, terminal fallback, hook evidence, focus, wake and stop verified");
}
