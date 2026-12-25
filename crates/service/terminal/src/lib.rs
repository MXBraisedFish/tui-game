//! Terminal capabilities, raw-mode entry, alternate-screen ownership, and restoration.
//!
//! # Examples
//!
//! ```rust
//! use tg_service_terminal::TerminalService;
//!
//! let mut terminal = TerminalService::new();
//! terminal.apply_capability_profile(Some(true), Some("truecolor"), Some(true));
//! assert!(terminal.capabilities().truecolor);
//! assert!(!terminal.is_active());
//! ```

use std::io::{self, Stdout, Write, stdout};
use std::sync::atomic::{AtomicBool, Ordering};

use crossterm::cursor::{Hide, Show};

use crossterm::event::{
  DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
  EnableFocusChange, EnableMouseCapture, PopKeyboardEnhancementFlags,
};

use crossterm::execute;

use crossterm::terminal::{
  EnterAlternateScreen, LeaveAlternateScreen, SetTitle, disable_raw_mode, enable_raw_mode,
};

mod capabilities;
mod events;
mod focus;
mod keyboard;

pub use capabilities::TerminalCapabilities;
pub use events::{
  TerminalEvent, TerminalEventReader, TerminalKeyCode, TerminalKeyEventKind, TerminalKeyModifiers,
  TerminalMediaKeyCode, TerminalModifierKeyCode, TerminalMouseButton, TerminalMouseEvent,
  TerminalMouseEventKind, TerminalRawKeyEvent,
};
pub use focus::ForegroundFocusState;
pub use keyboard::KeyboardEnhancementStatus;

static SURFACE_TAKEN: AtomicBool = AtomicBool::new(false);
static KITTY_ENHANCEMENT_PUSHED: AtomicBool = AtomicBool::new(false);

/// The public entry point for terminal operations.
pub struct TerminalService {
  surface: Option<TerminalSurface<Stdout>>,
  capabilities: TerminalCapabilities,
}

trait TerminalBackend {
  fn enable_raw(&mut self) -> io::Result<()>;
  fn enter_screen(&mut self) -> io::Result<()>;
  fn negotiate(&mut self) -> KeyboardEnhancementStatus;
  fn enable_capture(&mut self) -> io::Result<()>;
  fn pop_keyboard(&mut self) -> io::Result<()>;
  fn restore_screen(&mut self) -> bool;
  fn disable_raw(&mut self) -> io::Result<()>;
}

impl TerminalBackend for Stdout {
  fn enable_raw(&mut self) -> io::Result<()> {
    enable_raw_mode()
  }
  fn enter_screen(&mut self) -> io::Result<()> {
    execute!(self, EnterAlternateScreen)
  }
  fn negotiate(&mut self) -> KeyboardEnhancementStatus {
    keyboard::negotiate()
  }
  fn enable_capture(&mut self) -> io::Result<()> {
    execute!(
      self,
      EnableMouseCapture,
      EnableFocusChange,
      EnableBracketedPaste,
      Hide
    )
  }
  fn pop_keyboard(&mut self) -> io::Result<()> {
    // Execute flushes the Pop before any screen or mode restoration.
    execute!(self, PopKeyboardEnhancementFlags)
  }
  fn restore_screen(&mut self) -> bool {
    let mut ok = execute!(
      self,
      crossterm::style::SetAttribute(crossterm::style::Attribute::Reset)
    )
    .is_ok();
    ok &= execute!(self, Show).is_ok();
    ok &= execute!(self, DisableFocusChange).is_ok();
    ok &= execute!(self, DisableBracketedPaste).is_ok();
    ok &= execute!(self, DisableMouseCapture).is_ok();
    ok &= execute!(self, LeaveAlternateScreen).is_ok();
    ok
  }
  fn disable_raw(&mut self) -> io::Result<()> {
    let result = disable_raw_mode();
    result.and(io::stderr().flush())
  }
}

// A retry after partial cleanup must never pop a flag owned by the parent application.
fn restore_terminal(backend: &mut impl TerminalBackend) -> bool {
  let mut ok = true;
  if KITTY_ENHANCEMENT_PUSHED.swap(false, Ordering::AcqRel) {
    ok = backend.pop_keyboard().is_ok();
  }
  ok &= backend.restore_screen();
  ok &= backend.disable_raw().is_ok();
  ok
}

struct TerminalSurface<B: TerminalBackend> {
  backend: B,
  active: bool,
  keyboard: KeyboardEnhancementStatus,
}

impl<B: TerminalBackend> TerminalSurface<B> {
  fn enter(backend: B) -> io::Result<Self> {
    // Hold the reader slot from before raw-mode entry through the entire negotiation.
    let _reader = TerminalEventReader::acquire()
      .ok_or_else(|| io::Error::new(io::ErrorKind::WouldBlock, "terminal reader is busy"))?;
    SURFACE_TAKEN
      .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
      .map_err(|_| io::Error::new(io::ErrorKind::AlreadyExists, "terminal already owned"))?;
    let mut surface = Self {
      backend,
      active: false,
      keyboard: KeyboardEnhancementStatus::Disabled,
    };
    surface.backend.enable_raw()?;
    // From here on Drop rolls back any failed setup, including after a successful push.
    surface.active = true;
    surface.backend.enter_screen()?;
    surface.keyboard = surface.backend.negotiate();
    if surface.keyboard == KeyboardEnhancementStatus::KittyEnhanced {
      KITTY_ENHANCEMENT_PUSHED.store(true, Ordering::Release);
    }
    surface.backend.enable_capture()?;
    Ok(surface)
  }

  fn restore(&mut self) -> bool {
    if self.active {
      self.active = !restore_terminal(&mut self.backend);
      self.keyboard = KeyboardEnhancementStatus::Disabled;
    }
    !self.active
  }
}

impl<B: TerminalBackend> Drop for TerminalSurface<B> {
  fn drop(&mut self) {
    self.restore();
    SURFACE_TAKEN.store(false, Ordering::Release);
  }
}

impl TerminalService {
  /// Create a terminal service with its initial state.
  pub fn new() -> Self {
    Self {
      surface: None,
      capabilities: TerminalCapabilities::detect(),
    }
  }

  /// Query physical columns and rows without entering raw mode or the alternate screen.
  ///
  /// # Errors
  ///
  /// Propagate platform errors when the terminal size cannot be queried.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_terminal::TerminalService;
  /// let terminal = TerminalService::new();
  /// let (_columns, _rows) = TerminalService::query_physical_size().unwrap_or((95, 24));
  /// assert!(!terminal.is_active());
  /// ```
  pub fn query_physical_size() -> io::Result<(u16, u16)> {
    crossterm::terminal::size()
  }

  /// Sample foreground ownership without entering raw mode or taking the event reader.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_terminal::TerminalService;
  /// let terminal = TerminalService::new();
  /// let _focus = terminal.probe_foreground_focus();
  /// assert!(!terminal.is_active());
  /// ```
  pub fn probe_foreground_focus(&self) -> ForegroundFocusState {
    Self::query_foreground_focus()
  }

  /// Query the current foreground window without opening a terminal session.
  ///
  /// On Windows, compare the visible console window or, for a pseudoconsole, the
  /// foreground process against this process and up to eight ancestors. A shared
  /// terminal host cannot distinguish its individual tabs. Other platforms and
  /// inconclusive probes return [`ForegroundFocusState::Unknown`].
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_terminal::{ForegroundFocusState, TerminalService};
  /// let focus = TerminalService::query_foreground_focus();
  /// if !cfg!(windows) {
  ///   assert_eq!(focus, ForegroundFocusState::Unknown);
  /// }
  /// ```
  pub fn query_foreground_focus() -> ForegroundFocusState {
    focus::query()
  }

  /// Return the negotiation outcome for the current session, or disabled outside a session.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_terminal::{KeyboardEnhancementStatus, TerminalService};
  /// let terminal = TerminalService::new();
  /// assert_eq!(terminal.keyboard_enhancement_status(), KeyboardEnhancementStatus::Disabled);
  /// assert!(!terminal.supports_real_key_release());
  /// assert!(!terminal.is_kitty_enhancement_active());
  /// ```
  pub fn keyboard_enhancement_status(&self) -> KeyboardEnhancementStatus {
    match self.surface.as_ref().map(|surface| surface.keyboard) {
      Some(KeyboardEnhancementStatus::KittyEnhanced)
        if !KITTY_ENHANCEMENT_PUSHED.load(Ordering::Acquire) =>
      {
        KeyboardEnhancementStatus::Disabled
      }
      status => status.unwrap_or_default(),
    }
  }

  /// Report whether the current session can deliver native key releases.
  pub fn supports_real_key_release(&self) -> bool {
    matches!(
      self.keyboard_enhancement_status(),
      KeyboardEnhancementStatus::WindowsNative | KeyboardEnhancementStatus::KittyEnhanced
    )
  }

  /// Report whether this session owns a keyboard enhancement push awaiting restoration.
  pub fn is_kitty_enhancement_active(&self) -> bool {
    self.keyboard_enhancement_status() == KeyboardEnhancementStatus::KittyEnhanced
  }

  /// Acquire the process-wide reader unless another reader or keyboard probe owns it.
  ///
  /// Acquire after [entry](Self::enter) when using an alternate screen. Drop the reader
  /// before entering another session. The handle can move to a dedicated input thread.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_terminal::TerminalService;
  /// let mut terminal = TerminalService::new();
  /// let reader = terminal.take_event_reader().unwrap();
  /// assert!(TerminalService::new().take_event_reader().is_none());
  /// drop(reader);
  /// assert!(terminal.take_event_reader().is_some());
  /// ```
  pub fn take_event_reader(&mut self) -> Option<TerminalEventReader> {
    TerminalEventReader::acquire()
  }

  /// Return the current capabilities.
  pub fn capabilities(&self) -> &TerminalCapabilities {
    &self.capabilities
  }

  /// Apply user-selected capability overrides to the detected terminal profile.
  ///
  /// # Arguments
  ///
  /// * `unicode` - Whether Unicode output is supported; `None` keeps the detected setting.
  /// * `color` - The optional terminal color profile; `truecolor` enables full RGB output.
  /// * `mouse` - Whether terminal pointer input is supported; `None` keeps the detected setting.
  pub fn apply_capability_profile(
    &mut self,
    unicode: Option<bool>,
    color: Option<&str>,
    mouse: Option<bool>,
  ) {
    if let Some(unicode) = unicode {
      self.capabilities.unicode = unicode;
    }
    if let Some(color) = color {
      self.capabilities.truecolor = color == "truecolor";
    }
    if let Some(mouse) = mouse {
      self.capabilities.mouse = mouse;
    }
  }

  /// Acquire raw mode and alternate-screen ownership, restoring the terminal if partial setup
  /// fails.
  ///
  /// # Errors
  ///
  /// Propagate terminal I/O errors while enabling raw mode, alternate-screen output, and event
  /// capture. Return [`io::ErrorKind::WouldBlock`] for an outstanding reader or
  /// [`io::ErrorKind::AlreadyExists`] for a session held by another service.
  pub fn enter(&mut self) -> io::Result<()> {
    if self.surface.is_some() {
      return Ok(());
    }

    self.surface = Some(TerminalSurface::enter(stdout())?);
    Ok(())
  }

  /// Restore terminal mode and output state before releasing the active terminal session.
  pub fn exit(&mut self) {
    self.try_exit();
  }
  /// Attempt all restoration steps and report whether every step succeeded.
  pub fn try_exit(&mut self) -> bool {
    let Some(mut surface) = self.surface.take() else {
      return true;
    };
    if surface.restore() {
      true
    } else {
      self.surface = Some(surface);
      false
    }
  }

  /// Report whether this terminal service is active.
  pub fn is_active(&self) -> bool {
    self.surface.is_some()
  }

  /// Return mutable access to the owned writer.
  pub fn writer_mut(&mut self) -> Option<&mut Stdout> {
    self.surface.as_mut().map(|surface| &mut surface.backend)
  }

  /// Set the active terminal window or tab title.
  ///
  /// The terminal emulator controls whether application title changes are displayed.
  ///
  /// # Errors
  ///
  /// Return [`io::ErrorKind::NotConnected`] before terminal entry, or propagate output failures.
  pub fn set_title(&mut self, title: &str) -> io::Result<()> {
    let stdout = self
      .writer_mut()
      .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "terminal is not active"))?;
    execute!(stdout, SetTitle(title))
  }

  /// Clear terminal content and move the output cursor to the origin.
  ///
  /// # Errors
  ///
  /// Propagate terminal I/O errors while clearing the screen or moving the cursor.
  pub fn clear_all_and_home(&mut self) -> io::Result<()> {
    use crossterm::QueueableCommand;
    use crossterm::cursor::MoveTo;
    use crossterm::terminal::{Clear, ClearType};

    let stdout = self
      .writer_mut()
      .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "terminal is not active"))?;
    stdout.queue(Clear(ClearType::All))?;
    stdout.queue(MoveTo(0, 0))?;
    stdout.flush()
  }

  /// Attempt terminal restoration without requiring a live terminal service instance.
  pub fn force_restore() {
    restore_terminal(&mut stdout());
  }
}

impl Default for TerminalService {
  fn default() -> Self {
    Self::new()
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn capability_profile_updates_runtime_capabilities() {
    let mut terminal = TerminalService::new();

    terminal.apply_capability_profile(Some(false), Some("truecolor"), Some(true));

    assert!(!terminal.capabilities().unicode);
    assert!(terminal.capabilities().truecolor);
    assert!(terminal.capabilities().mouse);
  }

  use KeyboardEnhancementStatus::*;
  use std::{cell::RefCell, rc::Rc, sync::Mutex};

  // These tests deliberately share the real process-wide ownership guards.
  static TERMINAL_TEST: Mutex<()> = Mutex::new(());

  #[derive(Clone, Default)]
  struct FakeTerminal {
    calls: Rc<RefCell<Vec<&'static str>>>,
    status: KeyboardEnhancementStatus,
    fail_capture: bool,
    fail_pop: bool,
  }
  impl TerminalBackend for FakeTerminal {
    fn enable_raw(&mut self) -> io::Result<()> {
      self.calls.borrow_mut().push("raw");
      Ok(())
    }
    fn enter_screen(&mut self) -> io::Result<()> {
      self.calls.borrow_mut().push("enter");
      Ok(())
    }
    fn negotiate(&mut self) -> KeyboardEnhancementStatus {
      assert!(TerminalEventReader::acquire().is_none());
      if self.status == KittyEnhanced {
        self.calls.borrow_mut().push("push");
      }
      self.status
    }
    fn enable_capture(&mut self) -> io::Result<()> {
      self.calls.borrow_mut().push("capture");
      if self.fail_capture {
        Err(io::Error::other("capture failed"))
      } else {
        Ok(())
      }
    }
    fn pop_keyboard(&mut self) -> io::Result<()> {
      self.calls.borrow_mut().push("pop");
      if self.fail_pop {
        Err(io::Error::other("pop failed"))
      } else {
        Ok(())
      }
    }
    fn restore_screen(&mut self) -> bool {
      self.calls.borrow_mut().push("leave");
      true
    }
    fn disable_raw(&mut self) -> io::Result<()> {
      self.calls.borrow_mut().push("normal");
      Ok(())
    }
  }

  #[test]
  fn only_the_owner_can_read_or_negotiate() {
    let _guard = TERMINAL_TEST.lock().unwrap();
    let reader = TerminalService::new().take_event_reader().unwrap();
    assert!(
      matches!(TerminalSurface::enter(FakeTerminal::default()), Err(error) if error.kind()==io::ErrorKind::WouldBlock)
    );
    std::thread::spawn(move || {
      assert!(TerminalService::new().take_event_reader().is_none());
      drop(reader);
    })
    .join()
    .unwrap();
    let surface = TerminalSurface::enter(FakeTerminal::default()).unwrap();
    assert!(
      matches!(TerminalSurface::enter(FakeTerminal::default()), Err(error) if error.kind()==io::ErrorKind::AlreadyExists)
    );
    assert!(TerminalService::new().take_event_reader().is_some());
    drop(surface);
  }

  #[test]
  fn unsuccessful_probes_and_native_mode_never_pop() {
    let _guard = TERMINAL_TEST.lock().unwrap();
    for status in [
      Disabled,
      Unsupported,
      ProbeFailed,
      ProbeTimedOut,
      WindowsNative,
    ] {
      let backend = FakeTerminal {
        status,
        ..Default::default()
      };
      drop(TerminalSurface::enter(backend.clone()).unwrap());
      assert_eq!(
        *backend.calls.borrow(),
        ["raw", "enter", "capture", "leave", "normal"]
      );
    }
  }

  #[test]
  fn rollback_normal_exit_and_drop_pop_once_before_leaving() {
    let _guard = TERMINAL_TEST.lock().unwrap();
    for (fail_capture, explicit) in [(true, false), (false, true), (false, false)] {
      let backend = FakeTerminal {
        status: KittyEnhanced,
        fail_capture,
        ..Default::default()
      };
      let result = TerminalSurface::enter(backend.clone());
      assert_eq!(result.is_err(), fail_capture);
      if let Ok(mut surface) = result {
        if explicit {
          assert!(surface.restore());
          assert!(surface.restore());
        }
        drop(surface);
      }
      assert_eq!(
        *backend.calls.borrow(),
        ["raw", "enter", "push", "capture", "pop", "leave", "normal"]
      );
    }
  }

  #[test]
  fn emergency_restore_and_cleanup_retries_share_the_pop_guard() {
    let _guard = TERMINAL_TEST.lock().unwrap();
    for fail_pop in [true, false] {
      let mut backend = FakeTerminal {
        status: KittyEnhanced,
        fail_pop,
        ..Default::default()
      };
      let mut surface = TerminalSurface::enter(backend.clone()).unwrap();
      if fail_pop {
        assert!(!surface.restore());
      } else {
        assert!(restore_terminal(&mut backend));
      }
      drop(surface);
      assert_eq!(
        *backend.calls.borrow(),
        [
          "raw", "enter", "push", "capture", "pop", "leave", "normal", "leave", "normal"
        ]
      );
    }
  }
}
