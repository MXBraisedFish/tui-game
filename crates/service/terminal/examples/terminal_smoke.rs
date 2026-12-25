//! Independent terminal smoke entry exercising the public API and checking its results.
//!
//! Run `cargo run -p tg-service-terminal --example terminal_smoke --locked` for passive checks.
//! Add `-- --interactive` to exercise raw mode, title output, and restoration on a real terminal.

use tg_service_terminal::{ForegroundFocusState, TerminalService};

fn main() {
  let mut terminal = TerminalService::new();
  terminal.apply_capability_profile(Some(true), Some("truecolor"), Some(true));
  assert!(terminal.capabilities().truecolor);
  assert!(!terminal.is_active());
  assert!(!terminal.supports_real_key_release());
  assert!(!terminal.is_kitty_enhancement_active());
  let _size = TerminalService::query_physical_size();
  let reader = terminal.take_event_reader().expect("first reader");
  let focus = terminal.probe_foreground_focus();
  let queried = TerminalService::query_foreground_focus();
  if !cfg!(windows) {
    assert_eq!(focus, ForegroundFocusState::Unknown);
    assert_eq!(queried, ForegroundFocusState::Unknown);
  }
  assert!(!terminal.is_active());
  assert!(TerminalService::new().take_event_reader().is_none());
  drop(reader);
  assert!(terminal.take_event_reader().is_some());
  assert_eq!(
    terminal.set_title("Tui Game").unwrap_err().kind(),
    std::io::ErrorKind::NotConnected
  );
  if std::env::args().any(|argument| argument == "--interactive") {
    terminal.enter().expect("enter terminal");
    terminal.set_title("Tui Game").expect("set title");
    terminal.exit();
    assert!(!terminal.is_active());
  }
  println!(
    "terminal ok: {:?}, focus={focus:?}",
    terminal.capabilities()
  );
}
