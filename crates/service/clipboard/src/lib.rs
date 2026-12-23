//! Text clipboard access with an unavailable-backend fallback.
//!
//! System availability and clipboard contents vary. Read text only when the returned value is
//! `Some`; `None` also covers unavailable backends and non-text clipboard contents.
//!
//! # Examples
//!
//! ```rust
//! use tg_service_clipboard::ClipboardService;
//!
//! let mut clipboard = ClipboardService::new();
//! if let Some(text) = clipboard.read_text() {
//!     let _character_count = text.chars().count();
//!     assert!(clipboard.is_available());
//!     assert_eq!(clipboard.last_error(), None);
//! } else {
//!     assert!(clipboard.last_error().is_some());
//! }
//! ```

use std::time::{Duration, Instant};

const RECONNECT_INTERVAL: Duration = Duration::from_millis(750);

trait ClipboardBackend: Send + Sync {
  fn read(&mut self) -> Result<String, arboard::Error>;
  fn write(&mut self, text: &str) -> Result<(), arboard::Error>;
}

impl ClipboardBackend for arboard::Clipboard {
  fn read(&mut self) -> Result<String, arboard::Error> {
    self.get_text()
  }
  fn write(&mut self, text: &str) -> Result<(), arboard::Error> {
    self.set_text(text)
  }
}

type Connector = fn() -> Option<Box<dyn ClipboardBackend>>;

/// Text access to a single clipboard backend with on-demand reconnection.
pub struct ClipboardService {
  clipboard: Option<Box<dyn ClipboardBackend>>,
  connect: Connector,
  retry_at: Option<Instant>,
  last_error: Option<String>,
}

impl std::fmt::Debug for ClipboardService {
  fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    formatter
      .debug_struct("ClipboardService")
      .field("available", &self.clipboard.is_some())
      .field("last_error", &self.last_error)
      .finish_non_exhaustive()
  }
}

impl ClipboardService {
  /// Open the system clipboard and retry failed connections on demand after a cooldown.
  pub fn new() -> Self {
    Self::from_connector(|| Some(Box::new(arboard::Clipboard::new().ok()?)))
  }

  fn from_connector(connect: Connector) -> Self {
    let mut service = Self {
      clipboard: None,
      connect,
      retry_at: None,
      last_error: None,
    };
    service.connect_if_due();
    service
  }

  fn connect_if_due(&mut self) {
    if self.clipboard.is_some() || self.retry_at.is_some_and(|at| Instant::now() < at) {
      return;
    }
    self.clipboard = (self.connect)();
    if self.clipboard.is_none() {
      self.last_error = Some("Failed to open system clipboard".into());
      self.retry_at = Some(Instant::now() + RECONNECT_INTERVAL);
    } else {
      self.retry_at = None;
    }
  }

  /// Report whether a backend is connected without opening it or inspecting its contents.
  pub fn is_available(&self) -> bool {
    self.clipboard.is_some()
  }

  /// Return the latest connection or transfer error until the next successful read or write.
  pub fn last_error(&self) -> Option<&str> {
    self.last_error.as_deref()
  }

  /// Return clipboard text, or `None` when the backend or text contents are unavailable.
  pub fn read_text(&mut self) -> Option<String> {
    self.transfer("Failed to read from clipboard", |clipboard| {
      clipboard.read()
    })
  }

  /// Replace system clipboard text and return whether the backend accepted the write.
  pub fn write_text(&mut self, text: &str) -> bool {
    self
      .transfer("Failed to write to clipboard", |clipboard| {
        clipboard.write(text)
      })
      .is_some()
  }

  fn transfer<T>(
    &mut self,
    message: &str,
    operation: impl FnOnce(&mut dyn ClipboardBackend) -> Result<T, arboard::Error>,
  ) -> Option<T> {
    self.connect_if_due();
    let Some(clipboard) = self.clipboard.as_deref_mut() else {
      self.last_error = Some("Clipboard not available".into());
      return None;
    };
    match operation(clipboard) {
      Ok(value) => {
        self.last_error = None;
        Some(value)
      }
      Err(error) => {
        // Empty, busy and non-text clipboards still have a functioning connection.
        if matches!(
          error,
          arboard::Error::Unknown { .. } | arboard::Error::ClipboardNotSupported
        ) {
          self.clipboard = None;
          self.retry_at = Some(Instant::now() + RECONNECT_INTERVAL);
        }
        self.last_error = Some(message.into());
        None
      }
    }
  }

  #[cfg(test)]
  fn unavailable() -> Self {
    Self::from_connector(|| None)
  }
}

impl Default for ClipboardService {
  fn default() -> Self {
    Self::new()
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn unavailable_clipboard_reads_nothing_and_rejects_writes() {
    let mut clipboard = ClipboardService::unavailable();
    assert_eq!(clipboard.read_text(), None);
    assert!(!clipboard.write_text("text"));
    assert_eq!(
      clipboard.last_error.as_deref(),
      Some("Clipboard not available")
    );
  }

  struct FakeClipboard(Option<String>);

  impl ClipboardBackend for FakeClipboard {
    fn read(&mut self) -> Result<String, arboard::Error> {
      self.0.clone().ok_or(arboard::Error::ContentNotAvailable)
    }
    fn write(&mut self, text: &str) -> Result<(), arboard::Error> {
      match text {
        "busy" => Err(arboard::Error::ClipboardOccupied),
        "disconnect" => Err(arboard::Error::Unknown {
          description: "connection lost".into(),
        }),
        _ => {
          self.0 = Some(text.to_owned());
          Ok(())
        }
      }
    }
  }

  #[test]
  fn successful_transfers_clear_errors_without_reopening_a_busy_clipboard() {
    let mut service = ClipboardService::from_connector(|| Some(Box::new(FakeClipboard(None))));
    assert_eq!(service.read_text(), None);
    assert!(service.last_error().is_some());
    assert!(service.is_available());
    assert!(service.write_text("text"));
    assert_eq!(service.last_error(), None);
    assert!(!service.write_text("busy"));
    assert!(service.last_error().is_some());
    assert!(service.is_available());
    assert_eq!(service.read_text().as_deref(), Some("text"));
    assert_eq!(service.last_error(), None);
  }

  #[test]
  fn initialization_and_disconnect_retry_only_on_demand_after_cooldown() {
    let mut service = ClipboardService::unavailable();
    assert!(!service.is_available());
    assert!(service.last_error().is_some());
    service.connect = || Some(Box::new(FakeClipboard(Some("restored".into()))));
    assert!(!service.write_text("too soon"));
    assert!(!service.is_available());
    service.retry_at = Some(Instant::now());
    assert_eq!(service.read_text().as_deref(), Some("restored"));
    assert_eq!(service.last_error(), None);
    assert!(!service.write_text("disconnect"));
    assert!(!service.is_available());
    assert_eq!(service.read_text(), None);
    service.retry_at = Some(Instant::now());
    assert!(service.write_text("reconnected"));
    assert!(service.is_available());
    assert_eq!(service.last_error(), None);
  }
}
