//! Collect terminal input and optional physical key reports into one ordered stream.
//!
//! The terminal remains the physical source until a mapped hook event arrives.
//! Use the same runtime for construction, startup and shutdown.
//!
//! # Examples
//!
//! ```rust
//! use std::time::{Duration, Instant};
//! use tg_service_async::{AsyncRuntime, TaskStatusEvent};
//! use tg_service_input_capture::{CapturedInputEvent, InputCaptureService};
//! use tg_service_terminal::KeyboardEnhancementStatus;
//! let mut runtime = AsyncRuntime::<TaskStatusEvent>::with_worker_count(1);
//! let mut capture = InputCaptureService::new(runtime.wake_handle());
//! capture.restrict_terminal_shortcut_repeats(true);
//! assert!(capture.start_with_source(&mut runtime, KeyboardEnhancementStatus::Disabled,
//!   false, |timeout| { std::thread::sleep(timeout); Ok(None) }));
//! assert!(matches!(capture.drain_events().as_slice(), [CapturedInputEvent::BackendChanged(_)]));
//! assert!(capture.stop(&mut runtime, Instant::now() + Duration::from_secs(2)));
//! ```

mod global;
mod stream;
mod terminal;

use std::io;
use std::sync::{
  Arc, Mutex, MutexGuard, OnceLock, Weak,
  atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};
use tg_core_input::{InputBackendStatus, KeyEvent};
use tg_service_async::{
  AsyncRuntime, ManagedThreadId, ManagedThreadPolicy, StopSignal, WakeChannel, WakeHandle,
};
use tg_service_terminal::{
  KeyboardEnhancementStatus, TerminalEvent, TerminalEventReader, TerminalService,
};

pub use global::GlobalHookPolicy;
use stream::Stream;
pub use tg_core_input::CapturedInputEvent;

const POLL_INTERVAL: Duration = Duration::from_millis(50);
// The native library owns one process-wide callback and cannot interrupt listen().
static HOOK_TAKEN: AtomicBool = AtomicBool::new(false);

/// A read or hook failure reported independently of the input stream.
///
/// # Fields
///
/// * `0` - A diagnostic for the host log, without captured input data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputCaptureError(
  /// The operation and failure description.
  pub String,
);

/// A report from a device or an injected source before backend selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureReport {
  /// A raw report from the terminal reader.
  Terminal(TerminalEvent),
  /// A mapped physical key from the optional global listener.
  GlobalKey(KeyEvent),
  /// The listener exited and terminal physical input must resume.
  HookFailed(String),
}

struct Shared {
  stream: Mutex<Stream>,
  errors: WakeChannel<InputCaptureError>,
}

impl Shared {
  fn lock(&self) -> MutexGuard<'_, Stream> {
    self
      .stream
      .lock()
      .unwrap_or_else(|poison| poison.into_inner())
  }

  fn deliver(&self, stop: &StopSignal, report: CaptureReport) {
    let mut stream = self.lock();
    if stop.is_stopped() {
      return;
    }
    match report {
      CaptureReport::Terminal(event) => stream.terminal(event),
      CaptureReport::GlobalKey(key) => stream.global_key(key),
      CaptureReport::HookFailed(reason) => {
        stream.hook_failed(reason.clone());
        let _ = self.errors.try_send(InputCaptureError(reason));
      }
    }
  }
}

/// The owner of a joinable terminal reader, optional detached hook and host wake queues.
/// Call [`stop`](Self::stop) before restoring the terminal.
pub struct InputCaptureService {
  shared: Arc<Shared>,
  reader: Option<ManagedThreadId>,
  hook: Option<ManagedThreadId>,
  late_restore: Weak<OnceLock<TerminalService>>,
}

impl InputCaptureService {
  /// Bind the input and diagnostic queues to the host wake handle without opening devices.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_input_capture::InputCaptureService;
  /// let capture = InputCaptureService::new(Default::default());
  /// assert!(capture.drain_events().is_empty());
  /// assert!(capture.drain_errors().is_empty());
  /// assert_eq!(capture.backend_status().generation, 0);
  /// ```
  pub fn new(wake: WakeHandle) -> Self {
    Self {
      shared: Arc::new(Shared {
        stream: Mutex::new(Stream::new(wake.clone(), 8192)),
        errors: WakeChannel::bounded(64, wake),
      }),
      reader: None,
      hook: None,
      late_restore: Weak::new(),
    }
  }

  /// Start terminal delivery before attempting the optional global hook.
  /// Return false if a reader is already registered, including after a stop timeout.
  ///
  /// # Arguments
  ///
  /// * `runtime` - The owner of both managed threads.
  /// * `reader` - The exclusive reader acquired after entering the terminal.
  /// * `keyboard` - The result of keyboard negotiation on that terminal.
  /// * `policy` - Whether to attempt an optional global listener.
  ///
  /// # Panics
  ///
  /// Panic if the operating system cannot start a managed thread.
  ///
  /// # Examples
  ///
  /// A second start returns its reader without polling a real device.
  ///
  /// ```rust
  /// use std::time::{Duration, Instant};
  /// use tg_service_async::{AsyncRuntime, TaskStatusEvent};
  /// use tg_service_input_capture::{GlobalHookPolicy, InputCaptureService};
  /// use tg_service_terminal::TerminalService;
  /// let mut runtime = AsyncRuntime::<TaskStatusEvent>::with_worker_count(1);
  /// let mut capture = InputCaptureService::new(runtime.wake_handle());
  /// let mut terminal = TerminalService::new();
  /// let keyboard = terminal.keyboard_enhancement_status();
  /// assert!(capture.start_with_source(&mut runtime, keyboard, false, |timeout| {
  ///   std::thread::sleep(timeout);
  ///   Ok(None)
  /// }));
  /// let reader = terminal.take_event_reader().unwrap();
  /// assert!(!capture.start(&mut runtime, reader, keyboard, GlobalHookPolicy::Disabled));
  /// assert!(terminal.take_event_reader().is_some());
  /// assert!(capture.stop(&mut runtime, Instant::now() + Duration::from_secs(1)));
  /// ```
  pub fn start<E>(
    &mut self,
    runtime: &mut AsyncRuntime<E>,
    mut reader: TerminalEventReader,
    keyboard: KeyboardEnhancementStatus,
    policy: GlobalHookPolicy,
  ) -> bool {
    let hook = policy.resolve(std::env::consts::OS, |name| std::env::var(name).ok());
    if !self.start_reader(runtime, keyboard, hook, move |timeout| {
      reader
        .poll_event(timeout)
        .map(|event| event.map(CaptureReport::Terminal))
    }) {
      return false;
    }
    if hook.is_ok() {
      let shared = Arc::downgrade(&self.shared);
      self.hook = Some(runtime.spawn_managed_thread(
        "tg-input-global-key",
        ManagedThreadPolicy::Detached,
        move |stop, _| {
          listen_global(shared, stop);
        },
      ));
    }
    true
  }

  /// Start a single injected source without touching any real input device.
  /// Return false if the previous reader has not been reclaimed. See the crate example.
  ///
  /// # Arguments
  ///
  /// * `runtime` - The owner of the joinable source thread.
  /// * `keyboard` - The simulated keyboard negotiation outcome.
  /// * `hook_enabled` - Whether to accept injected global reports.
  /// * `read` - Return at most one report within the supplied timeout, or `Ok(None)` on idle.
  ///
  /// # Panics
  ///
  /// Panic if the operating system cannot start the reader thread.
  pub fn start_with_source<E>(
    &mut self,
    runtime: &mut AsyncRuntime<E>,
    keyboard: KeyboardEnhancementStatus,
    hook_enabled: bool,
    read: impl FnMut(Duration) -> io::Result<Option<CaptureReport>> + Send + 'static,
  ) -> bool {
    self.start_reader(
      runtime,
      keyboard,
      hook_enabled.then_some(()).ok_or("Injected hook disabled"),
      read,
    )
  }

  fn start_reader<E>(
    &mut self,
    runtime: &mut AsyncRuntime<E>,
    keyboard: KeyboardEnhancementStatus,
    hook: Result<(), &'static str>,
    read: impl FnMut(Duration) -> io::Result<Option<CaptureReport>> + Send + 'static,
  ) -> bool {
    if self.reader.is_some() {
      return false;
    }
    self.shared.lock().begin(keyboard, hook);
    let shared = Arc::downgrade(&self.shared);
    let late_restore = Arc::new(OnceLock::new());
    self.late_restore = Arc::downgrade(&late_restore);
    self.reader = Some(runtime.spawn_managed_thread(
      "tg-input-terminal",
      ManagedThreadPolicy::Joinable,
      move |stop, _| {
        // Drop the reader before any deferred surface, including during unwind.
        let _late_restore = late_restore;
        let mut read = read;
        while !stop.is_stopped() && shared.strong_count() != 0 {
          let report = read(POLL_INTERVAL);
          if stop.is_stopped() {
            break;
          }
          let Some(shared) = shared.upgrade() else {
            break;
          };
          match report {
            Ok(Some(report)) => shared.deliver(&stop, report),
            Ok(None) => {}
            Err(error) => {
              let _ = shared
                .errors
                .try_send(InputCaptureError(format!("Terminal input failed: {error}")));
              if stop.wait_timeout(POLL_INTERVAL) {
                break;
              }
            }
          }
        }
      },
    ));
    true
  }

  /// Restrict basic-terminal shortcut repeats to the four navigation arrows on host pages.
  /// Native repeats remain available to text and editing consumers only.
  pub fn restrict_terminal_shortcut_repeats(&self, restricted: bool) {
    self.shared.lock().restrict_repeats = restricted;
  }

  /// Return the current capture profile, which may be ahead of the last drained event.
  pub fn backend_status(&self) -> InputBackendStatus {
    self.shared.lock().status.clone()
  }

  /// Drain the ordered event stream, including retained overflow.
  pub fn drain_events(&self) -> Vec<CapturedInputEvent> {
    self.shared.lock().drain()
  }

  /// Drain pending diagnostics without consuming input. The queue retains up to 64 errors.
  pub fn drain_errors(&self) -> Vec<InputCaptureError> {
    self.shared.errors.try_iter().collect()
  }

  /// Stop hook delivery and reclaim the reader by the shared shutdown deadline.
  /// Return false for a timeout, an unknown managed thread or reader panic. A timed-out
  /// reader can be joined by calling this method again. The hook itself may remain blocked
  /// in the native library until process exit.
  pub fn stop<E>(&mut self, runtime: &mut AsyncRuntime<E>, deadline: Instant) -> bool {
    let mut stopped = true;
    if let Some(id) = self.hook.take() {
      // Synchronize with the delivery check, including callbacks already in flight.
      let _guard = self.shared.lock();
      stopped = runtime.stop_managed_thread(id, deadline);
    }
    if let Some(id) = self.reader {
      if !runtime.stop_managed_thread(id, deadline) {
        return false;
      }
      self.reader = None;
    }
    stopped
  }

  /// Transfer the terminal for restoration after a timed-out reader finishes.
  ///
  /// Use only after [`Self::stop`] misses the deadline and the reader is still busy.
  /// Dropping the terminal here would otherwise restore raw mode during a pending read.
  /// If the reader has already exited, restore immediately on the calling thread.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_input_capture::InputCaptureService;
  /// use tg_service_terminal::TerminalService;
  /// let capture = InputCaptureService::new(Default::default());
  /// let mut terminal = TerminalService::new();
  /// capture.defer_terminal_restore(std::mem::take(&mut terminal));
  /// assert!(!terminal.is_active());
  /// ```
  pub fn defer_terminal_restore(&self, terminal: TerminalService) {
    if let Some(slot) = self.late_restore.upgrade() {
      let _ = slot.set(terminal);
    }
  }
}

fn listen_global(shared: Weak<Shared>, stop: StopSignal) {
  if stop.is_stopped() {
    return;
  }
  let reason = if HOOK_TAKEN.swap(true, Ordering::AcqRel) {
    "Global keyboard listener already in use".to_owned()
  } else {
    let callback = shared.clone();
    let signal = stop.clone();
    let result = rdev::listen(move |event| {
      if !signal.is_stopped()
        && let Some(key) = global::key_event_from_rdev(event)
        && let Some(shared) = callback.upgrade()
      {
        shared.deliver(&signal, CaptureReport::GlobalKey(key));
      }
    });
    HOOK_TAKEN.store(false, Ordering::Release);
    match result {
      Ok(()) => "Global keyboard listener exited".to_owned(),
      Err(error) => format!("Global keyboard listener failed: {error:?}"),
    }
  };
  if let Some(shared) = shared.upgrade() {
    shared.deliver(&stop, CaptureReport::HookFailed(reason));
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::sync::mpsc;
  use tg_core_input::{Key, KeyEventKind};
  use tg_service_async::{TaskId, TaskStatusEvent};

  #[test]
  fn listener_queues_wake_the_host_independently_of_background_delivery() {
    let runtime = AsyncRuntime::<TaskStatusEvent>::with_worker_count(1);
    let input = InputCaptureService::new(runtime.wake_handle());
    input
      .shared
      .errors
      .try_send(InputCaptureError("listener failure".to_owned()))
      .unwrap();
    let started = Instant::now();
    runtime.wait_timeout(Duration::from_secs(3));
    assert!(started.elapsed() < Duration::from_secs(1));
    assert!(runtime.poll_events().is_empty());
    assert_eq!(
      input.drain_errors(),
      [InputCaptureError("listener failure".to_owned())]
    );
    assert!(input.drain_errors().is_empty());
    let background = runtime.task_emitter();
    for id in 0..2048 {
      background.emit(TaskStatusEvent::Finished { id: TaskId(id) });
    }
    input
      .shared
      .lock()
      .begin(KeyboardEnhancementStatus::WindowsNative, Ok(()));
    let keys =
      [KeyEventKind::Press, KeyEventKind::Release].map(|kind| KeyEvent { key: Key::A, kind });
    for event in keys {
      input.shared.lock().global_key(event);
    }
    assert_eq!(
      &input.drain_events()[2..],
      keys.map(CapturedInputEvent::Key)
    );
    assert_eq!(runtime.poll_events().len(), 2048);
  }

  #[test]
  fn timed_out_reader_retains_ownership_until_join_and_drops_late_reports() {
    let mut runtime = AsyncRuntime::<TaskStatusEvent>::with_worker_count(1);
    let mut capture = InputCaptureService::new(runtime.wake_handle());
    let mut terminal = TerminalService::new();
    let reader = terminal.take_event_reader().unwrap();
    let (started, ready) = mpsc::channel();
    let (unblock, blocked) = mpsc::channel();
    assert!(capture.start_with_source(
      &mut runtime,
      KeyboardEnhancementStatus::Disabled,
      false,
      move |_| {
        let _reader = &reader;
        started.send(()).unwrap();
        blocked.recv_timeout(Duration::from_secs(2)).unwrap();
        Ok(Some(CaptureReport::Terminal(TerminalEvent::FocusLost)))
      }
    ));
    ready.recv_timeout(Duration::from_secs(2)).unwrap();
    capture.drain_events();
    assert!(!capture.stop(&mut runtime, Instant::now()));
    assert!(terminal.take_event_reader().is_none());
    capture.defer_terminal_restore(std::mem::take(&mut terminal));
    assert!(capture.late_restore.upgrade().unwrap().get().is_some());
    assert!(!capture.start_with_source(
      &mut runtime,
      KeyboardEnhancementStatus::Disabled,
      false,
      |_| Ok(None)
    ));
    unblock.send(()).unwrap();
    assert!(capture.stop(&mut runtime, Instant::now() + Duration::from_secs(2)));
    assert!(capture.late_restore.upgrade().is_none());
    assert!(terminal.take_event_reader().is_some());
    assert!(capture.drain_events().is_empty());
    assert!(capture.stop(&mut runtime, Instant::now()));
  }
}
