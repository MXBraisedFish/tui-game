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

use crossterm::cursor::{Hide, Show};

use crossterm::event::{
  DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
  EnableFocusChange, EnableMouseCapture,
};

use crossterm::execute;

use crossterm::terminal::{
  EnterAlternateScreen, LeaveAlternateScreen, SetTitle, disable_raw_mode, enable_raw_mode,
};

mod capabilities;

pub use capabilities::TerminalCapabilities;

/// The public entry point for terminal operations.
pub struct TerminalService {
  surface: Option<TerminalSurface>,
  capabilities: TerminalCapabilities,
}

struct TerminalSurface {
  stdout: Stdout,
  active: bool,
}

impl TerminalSurface {
  /// Acquire raw mode and alternate-screen ownership, restoring the terminal if partial setup
  /// fails.
  ///
  /// # Errors
  ///
  /// Propagate terminal I/O errors while enabling raw mode, alternate-screen output, and event
  /// capture.
  fn enter() -> io::Result<Self> {
    enable_raw_mode()?;

    let mut stdout = stdout();
    let result = (|| {
      execute!(stdout, EnterAlternateScreen)?;
      execute!(stdout, EnableMouseCapture)?;
      execute!(stdout, EnableFocusChange)?;
      execute!(stdout, EnableBracketedPaste)?;
      execute!(stdout, Hide)?;
      stdout.flush()?;

      Ok(Self {
        stdout,
        active: true,
      })
    })();

    if result.is_err() {
      TerminalService::force_restore();
    }
    result
  }

  fn writer(&mut self) -> &mut Stdout {
    &mut self.stdout
  }

  /// Restore cursor, capture, screen, and raw-mode state once, using best-effort cleanup for
  /// Drop.
  fn restore(&mut self) -> bool {
    if !self.active {
      return true;
    }

    let mut ok = true;

    ok &= execute!(
      self.stdout,
      crossterm::style::SetAttribute(crossterm::style::Attribute::Reset)
    )
    .is_ok();
    ok &= execute!(self.stdout, Show).is_ok();
    ok &= execute!(self.stdout, DisableFocusChange).is_ok();
    ok &= execute!(self.stdout, DisableBracketedPaste).is_ok();
    ok &= execute!(self.stdout, DisableMouseCapture).is_ok();
    ok &= execute!(self.stdout, LeaveAlternateScreen).is_ok();
    ok &= self.stdout.flush().is_ok();

    ok &= disable_raw_mode().is_ok();
    ok &= io::stderr().flush().is_ok();

    if ok {
      self.active = false;
    }
    ok
  }
}

impl Drop for TerminalSurface {
  fn drop(&mut self) {
    self.restore();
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
  /// capture.
  pub fn enter(&mut self) -> io::Result<()> {
    if self.surface.is_some() {
      return Ok(());
    }

    self.surface = Some(TerminalSurface::enter()?);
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
    self.surface.as_mut().map(|surface| surface.writer())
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
    // Forced restoration is best-effort and has no log-service dependency.

    let _ = disable_raw_mode();

    let mut stdout = stdout();

    let _ = execute!(
      stdout,
      crossterm::style::SetAttribute(crossterm::style::Attribute::Reset)
    );
    let _ = execute!(stdout, Show);
    let _ = execute!(stdout, DisableFocusChange);
    let _ = execute!(stdout, DisableBracketedPaste);
    let _ = execute!(stdout, DisableMouseCapture);
    let _ = execute!(stdout, LeaveAlternateScreen);
    let _ = stdout.flush();

    let _ = io::stderr().flush();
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
}
