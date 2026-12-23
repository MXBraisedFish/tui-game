//! Platform input-method restrictions reconciled with the current host policy.
//!
//! # Examples
//!
//! ```rust
//! use tg_service_input_method::{ImPolicy, InputMethodService};
//!
//! fn main() {
//!   let service = InputMethodService::new();
//!   assert_eq!(service.policy(), ImPolicy::Free);
//!   assert!(!service.is_input_method_restricted());
//!   println!(
//!     "input_method ok: ascii={:?} error={:?}",
//!     service.ascii_input_method(),
//!     service.last_error()
//!   );
//! }
//! ```

use std::env;
use std::time::Duration;

const ASCII_IM_ENV: &str = "IM_GUARD_ASCII_IM";
const RECONCILE_INTERVAL: Duration = Duration::from_millis(750);

/// The host policy governing when platform input methods must be restricted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImPolicy {
  /// The free setting for im policy.
  Free,
  /// The force ascii setting for im policy.
  ForceAscii,
}

trait InputMethodBackend: Send {
  fn list_input_methods(&mut self) -> Result<Vec<String>, String>;
  fn get_input_method(&mut self) -> Result<String, String>;
  fn set_input_method(&mut self, input_method: &str) -> Result<(), String>;

  fn get_ime_state(&mut self) -> Result<Option<bool>, String> {
    Ok(None)
  }

  fn set_ime_state(&mut self, _enabled: bool) -> Result<(), String> {
    Ok(())
  }
}

struct SystemInputMethodBackend;

impl InputMethodBackend for SystemInputMethodBackend {
  fn list_input_methods(&mut self) -> Result<Vec<String>, String> {
    im_switch::list_input_methods().map_err(|err| err.to_string())
  }

  fn get_input_method(&mut self) -> Result<String, String> {
    im_switch::get_input_method().map_err(|err| err.to_string())
  }

  fn set_input_method(&mut self, input_method: &str) -> Result<(), String> {
    im_switch::set_input_method(input_method).map_err(|err| err.to_string())
  }

  #[cfg(target_os = "windows")]
  fn get_ime_state(&mut self) -> Result<Option<bool>, String> {
    im_switch::get_ime_state()
      .map(Some)
      .map_err(|err| err.to_string())
  }

  #[cfg(target_os = "windows")]
  fn set_ime_state(&mut self, enabled: bool) -> Result<(), String> {
    im_switch::set_ime_state(enabled).map_err(|err| err.to_string())
  }
}

/// The public entry point for input method operations.
pub struct InputMethodService {
  backend: Box<dyn InputMethodBackend>,
  ascii_im: Option<String>,
  saved_im: Option<String>,
  saved_ime_state: Option<bool>,
  active: bool,
  policy: ImPolicy,
  pending_retry: Option<ImPolicy>,
  reconcile_elapsed: Duration,
  last_error: Option<String>,
}

impl std::fmt::Debug for InputMethodService {
  fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    formatter
      .debug_struct("InputMethodService")
      .field("policy", &self.policy)
      .field("active", &self.active)
      .field("last_error", &self.last_error)
      .finish_non_exhaustive()
  }
}

impl InputMethodService {
  /// Create an input method service with its initial state.
  pub fn new() -> Self {
    Self::from_backend(Box::new(SystemInputMethodBackend), read_ascii_im_override())
  }

  fn from_backend(
    mut backend: Box<dyn InputMethodBackend>,
    ascii_override: Option<String>,
  ) -> Self {
    let methods = backend.list_input_methods().unwrap_or_default();
    let ascii_im = resolve_ascii_input_method(&methods, ascii_override);
    let last_error = ascii_im.is_none().then(|| {
      format!(
        "unable to resolve ASCII input method; set {ASCII_IM_ENV} or install an English/ASCII input method"
      )
    });

    Self {
      backend,
      ascii_im,
      saved_im: None,
      saved_ime_state: None,
      active: false,
      policy: ImPolicy::Free,
      pending_retry: None,
      reconcile_elapsed: Duration::ZERO,
      last_error,
    }
  }

  /// Apply a host policy, coalescing repeated requests between [updates](Self::update).
  ///
  /// A failed request returns `false` during the 750 ms retry interval. Switching policies
  /// or explicitly requesting [reconciliation](Self::reconcile_now) bypasses the cooldown.
  pub fn set_policy(&mut self, policy: ImPolicy) -> bool {
    if self.pending_retry == Some(policy) {
      return false;
    }
    if self.pending_retry.is_none() && self.policy == policy && self.last_error.is_none() {
      return true;
    }
    self.apply_policy(policy)
  }

  fn apply_policy(&mut self, policy: ImPolicy) -> bool {
    let success = match policy {
      ImPolicy::Free => {
        let released = self.release();
        if released {
          self.policy = ImPolicy::Free;
        }
        released
      }
      ImPolicy::ForceAscii => {
        self.policy = ImPolicy::ForceAscii;
        self.restrict()
      }
    };
    self.record_attempt(policy, success)
  }

  fn record_attempt(&mut self, policy: ImPolicy, success: bool) -> bool {
    self.pending_retry = (!success).then_some(policy);
    self.reconcile_elapsed = Duration::ZERO;
    success
  }

  /// Return the current policy.
  pub fn policy(&self) -> ImPolicy {
    self.policy
  }

  /// Explicitly acquire a restriction, retrying any failed switch immediately.
  pub fn restrict_input_method(&mut self) -> bool {
    self.apply_policy(ImPolicy::ForceAscii)
  }

  /// Restore the saved input mode immediately, including during shutdown or recovery.
  pub fn release_input_method(&mut self) -> bool {
    self.apply_policy(ImPolicy::Free)
  }

  /// Release the restriction, optionally restoring the input mode saved before locking.
  pub fn unlock_input_method(&mut self, restore: bool) -> bool {
    self.policy = ImPolicy::Free;
    if restore {
      return self.release_input_method();
    }
    self.pending_retry = None;
    self.saved_im = None;
    self.saved_ime_state = None;
    self.active = false;
    self.reconcile_elapsed = Duration::ZERO;
    self.last_error = None;
    true
  }

  /// Report whether this input method service is input method restricted.
  pub fn is_input_method_restricted(&self) -> bool {
    self.active
  }

  /// Advance the 750 ms reconciliation and retry interval using elapsed frame time.
  ///
  /// A delayed frame triggers at most one attempt. A failed release keeps its restore
  /// direction so periodic reconciliation cannot force ASCII during recovery.
  pub fn update(&mut self, dt: Duration) {
    if self.pending_retry.is_none() && (self.policy != ImPolicy::ForceAscii || !self.active) {
      return;
    }
    self.reconcile_elapsed = self.reconcile_elapsed.saturating_add(dt);
    if self.reconcile_elapsed >= RECONCILE_INTERVAL {
      let _ = self.reconcile_now();
    }
  }

  /// Recheck the requested policy immediately, bypassing any remaining cooldown.
  pub fn reconcile_now(&mut self) -> bool {
    let policy = self.pending_retry.unwrap_or(self.policy);
    if policy == ImPolicy::ForceAscii && self.active {
      let success = self.reconcile_restriction();
      self.record_attempt(policy, success)
    } else {
      self.apply_policy(policy)
    }
  }

  fn reconcile_restriction(&mut self) -> bool {
    let Some(ascii_im) = self.ascii_im.clone() else {
      self.last_error = Some("ASCII input method is unavailable".to_string());
      return false;
    };

    let input_method_ok = match self.backend.get_input_method() {
      Ok(current) if current == ascii_im => true,
      Ok(current) => {
        // A previous release may have restored the layout before IME restoration failed.
        if self.pending_retry == Some(ImPolicy::Free) && self.saved_im.is_none() {
          self.saved_im = Some(current);
        }
        self.set_ascii_input_method(&ascii_im)
      }
      Err(err) => {
        self.last_error = Some(format!("failed to get current input method: {err}"));
        false
      }
    };
    let ime_ok = self.ensure_ime_closed();

    if input_method_ok && ime_ok {
      self.last_error = None;
      true
    } else {
      false
    }
  }

  /// Return the ASCII input method discovered for the current platform.
  pub fn ascii_input_method(&self) -> Option<&str> {
    self.ascii_im.as_deref()
  }

  /// Return the current last error.
  pub fn last_error(&self) -> Option<&str> {
    self.last_error.as_deref()
  }

  fn restrict(&mut self) -> bool {
    if self.active {
      return self.last_error.is_none() || self.reconcile_restriction();
    }

    let Some(ascii_im) = self.ascii_im.clone() else {
      self.last_error = Some("ASCII input method is unavailable".to_string());
      return false;
    };

    let current = match self.backend.get_input_method() {
      Ok(current) => current,
      Err(err) => {
        self.last_error = Some(format!("failed to get current input method: {err}"));
        return false;
      }
    };

    let ime_state = match self.backend.get_ime_state() {
      Ok(state) => state,
      Err(err) => {
        self.last_error = Some(format!("failed to get IME state: {err}"));
        return false;
      }
    };

    if current != ascii_im && !self.set_ascii_input_method(&ascii_im) {
      return false;
    }
    self.saved_im = (current != ascii_im).then_some(current);
    self.saved_ime_state = ime_state.filter(|enabled| *enabled);
    self.active = true;
    self.last_error = None;
    self.ensure_ime_closed()
  }

  fn release(&mut self) -> bool {
    if !self.active {
      if self.ascii_im.is_some() {
        self.last_error = None;
      }
      return true;
    }

    if let Some(saved) = &self.saved_im {
      if let Err(err) = self.backend.set_input_method(saved) {
        self.last_error = Some(format!("failed to restore input method: {err}"));
        return false;
      }
      self.saved_im = None;
    }
    if let Some(enabled) = self.saved_ime_state {
      if let Err(err) = self.backend.set_ime_state(enabled) {
        self.last_error = Some(format!("failed to restore IME state: {err}"));
        return false;
      }
      self.saved_ime_state = None;
    }
    self.active = false;
    self.last_error = None;
    true
  }

  fn set_ascii_input_method(&mut self, ascii_im: &str) -> bool {
    match self.backend.set_input_method(ascii_im) {
      Ok(()) => {
        self.last_error = None;
        true
      }
      Err(err) => {
        self.last_error = Some(format!("failed to switch to ASCII input method: {err}"));
        false
      }
    }
  }

  fn ensure_ime_closed(&mut self) -> bool {
    match self.backend.get_ime_state() {
      Ok(Some(true)) => match self.backend.set_ime_state(false) {
        Ok(()) => true,
        Err(err) => {
          self.last_error = Some(format!("failed to close IME: {err}"));
          false
        }
      },
      Ok(Some(false)) | Ok(None) => true,
      Err(err) => {
        self.last_error = Some(format!("failed to get IME state: {err}"));
        false
      }
    }
  }
}

impl Default for InputMethodService {
  fn default() -> Self {
    Self::new()
  }
}

impl Drop for InputMethodService {
  fn drop(&mut self) {
    if !self.release_input_method()
      && let Some(ref err) = self.last_error
    {
      eprintln!("[InputMethodService] drop restore failed: {err}");
    }
  }
}

fn read_ascii_im_override() -> Option<String> {
  env::var(ASCII_IM_ENV)
    .ok()
    .map(|value| value.trim().to_string())
    .filter(|value| !value.is_empty())
}

fn resolve_ascii_input_method(
  methods: &[String],
  ascii_override: Option<String>,
) -> Option<String> {
  if let Some(value) = ascii_override.filter(|value| !value.trim().is_empty()) {
    return Some(value);
  }

  let exact_candidates = [
    "com.apple.keylayout.ABC",
    "com.apple.keylayout.US",
    "00000409",
    "keyboard-us",
    "xkb:us::eng",
  ];
  for candidate in exact_candidates {
    if let Some(found) = methods.iter().find(|method| method.as_str() == candidate) {
      return Some(found.clone());
    }
  }

  let weak_keywords = [
    "abc",
    "ascii",
    "english",
    "keyboard-us",
    "xkb:us",
    "us",
    "en",
  ];
  for keyword in weak_keywords {
    if let Some(found) = methods.iter().find(|method| {
      method
        .to_lowercase()
        .split(|character: char| !character.is_ascii_alphanumeric())
        .any(|token| token == keyword)
    }) {
      return Some(found.clone());
    }
  }

  None
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::sync::{Arc, Mutex};

  #[derive(Default)]
  struct FakeState {
    calls: usize,
    methods: Vec<String>,
    current: String,
    ime_state: Option<bool>,
    set_calls: Vec<String>,
    ime_set_calls: Vec<bool>,
    get_error: Option<String>,
    set_error: Option<String>,
    ime_get_error: Option<String>,
    ime_set_error: Option<String>,
  }

  struct FakeBackend {
    state: Arc<Mutex<FakeState>>,
  }

  impl FakeBackend {
    fn new(state: Arc<Mutex<FakeState>>) -> Self {
      Self { state }
    }
  }

  impl InputMethodBackend for FakeBackend {
    fn list_input_methods(&mut self) -> Result<Vec<String>, String> {
      Ok(self.state.lock().unwrap().methods.clone())
    }

    fn get_input_method(&mut self) -> Result<String, String> {
      let mut state = self.state.lock().unwrap();
      state.calls += 1;
      if let Some(err) = &state.get_error {
        Err(err.clone())
      } else {
        Ok(state.current.clone())
      }
    }

    fn set_input_method(&mut self, input_method: &str) -> Result<(), String> {
      let mut state = self.state.lock().unwrap();
      state.calls += 1;
      if let Some(err) = &state.set_error {
        return Err(err.clone());
      }
      state.current = input_method.to_string();
      state.set_calls.push(input_method.to_string());
      Ok(())
    }

    fn get_ime_state(&mut self) -> Result<Option<bool>, String> {
      let mut state = self.state.lock().unwrap();
      state.calls += 1;
      if let Some(err) = &state.ime_get_error {
        Err(err.clone())
      } else {
        Ok(state.ime_state)
      }
    }

    fn set_ime_state(&mut self, enabled: bool) -> Result<(), String> {
      let mut state = self.state.lock().unwrap();
      state.calls += 1;
      if let Some(err) = &state.ime_set_error {
        return Err(err.clone());
      }
      state.ime_state = Some(enabled);
      state.ime_set_calls.push(enabled);
      Ok(())
    }
  }

  fn service_with_state(
    state: Arc<Mutex<FakeState>>,
    ascii_override: Option<String>,
  ) -> InputMethodService {
    InputMethodService::from_backend(Box::new(FakeBackend::new(state)), ascii_override)
  }

  #[test]
  fn ascii_input_method_can_be_overridden() {
    let state = Arc::new(Mutex::new(FakeState {
      methods: vec!["zh".to_string()],
      current: "zh".to_string(),
      ..Default::default()
    }));
    let service = service_with_state(state, Some("custom-ascii".to_string()));

    assert_eq!(service.ascii_input_method(), Some("custom-ascii"));
  }

  #[test]
  fn ascii_input_method_can_be_guessed_from_methods() {
    let state = Arc::new(Mutex::new(FakeState {
      methods: vec!["zh".to_string(), "00000409".to_string()],
      current: "zh".to_string(),
      ..Default::default()
    }));
    let service = service_with_state(state, None);

    assert_eq!(service.ascii_input_method(), Some("00000409"));
  }

  #[test]
  fn missing_ascii_input_method_degrades_without_panic() {
    let state = Arc::new(Mutex::new(FakeState {
      methods: vec!["zh".to_string()],
      current: "zh".to_string(),
      ..Default::default()
    }));
    let mut service = service_with_state(state, None);

    assert_eq!(service.ascii_input_method(), None);
    assert!(!service.restrict_input_method());
    assert!(service.last_error().is_some());
  }

  #[test]
  fn restrict_saves_original_and_switches_to_ascii_once() {
    let state = Arc::new(Mutex::new(FakeState {
      methods: vec!["zh".to_string(), "00000409".to_string()],
      current: "zh".to_string(),
      ime_state: Some(true),
      ..Default::default()
    }));
    let mut service = service_with_state(state.clone(), None);

    assert!(service.restrict_input_method());
    assert!(service.restrict_input_method());

    let state = state.lock().unwrap();
    assert_eq!(state.current, "00000409");
    assert_eq!(state.set_calls, vec!["00000409"]);
    assert_eq!(state.ime_state, Some(false));
    assert_eq!(state.ime_set_calls, vec![false]);
  }

  #[test]
  fn release_restores_saved_input_method() {
    let state = Arc::new(Mutex::new(FakeState {
      methods: vec!["zh".to_string(), "00000409".to_string()],
      current: "zh".to_string(),
      ime_state: Some(true),
      ..Default::default()
    }));
    let mut service = service_with_state(state.clone(), None);

    assert!(service.restrict_input_method());
    assert!(service.release_input_method());

    let state = state.lock().unwrap();
    assert_eq!(state.current, "zh");
    assert_eq!(state.ime_state, Some(true));
    assert_eq!(state.set_calls, vec!["00000409", "zh"]);
    assert_eq!(state.ime_set_calls, vec![false, true]);
  }

  #[test]
  fn failed_release_keeps_saved_input_method_for_retry() {
    let state = Arc::new(Mutex::new(FakeState {
      methods: vec!["zh".to_string(), "00000409".to_string()],
      current: "zh".to_string(),
      ..Default::default()
    }));
    let mut service = service_with_state(state.clone(), None);
    assert!(service.restrict_input_method());

    state.lock().unwrap().set_error = Some("restore failed".to_string());
    assert!(!service.release_input_method());
    assert!(service.is_input_method_restricted());

    state.lock().unwrap().set_error = None;
    assert!(service.release_input_method());
    assert_eq!(state.lock().unwrap().current, "zh");
  }

  #[test]
  fn reconcile_runs_only_after_interval() {
    let state = Arc::new(Mutex::new(FakeState {
      methods: vec!["zh".to_string(), "00000409".to_string()],
      current: "zh".to_string(),
      ime_state: Some(false),
      ..Default::default()
    }));
    let mut service = service_with_state(state.clone(), None);
    assert!(service.restrict_input_method());
    state.lock().unwrap().set_calls.clear();
    state.lock().unwrap().current = "zh".to_string();

    service.update(Duration::from_millis(749));
    assert!(state.lock().unwrap().set_calls.is_empty());

    service.update(Duration::from_millis(1));
    assert_eq!(state.lock().unwrap().set_calls, vec!["00000409"]);
  }

  #[test]
  fn reconcile_closes_ime_when_layout_is_already_ascii() {
    let state = Arc::new(Mutex::new(FakeState {
      methods: vec!["zh".to_string(), "00000409".to_string()],
      current: "zh".to_string(),
      ime_state: Some(false),
      ..Default::default()
    }));
    let mut service = service_with_state(state.clone(), None);
    assert!(service.restrict_input_method());
    state.lock().unwrap().ime_set_calls.clear();
    state.lock().unwrap().ime_state = Some(true);

    service.update(Duration::from_millis(750));

    let state = state.lock().unwrap();
    assert_eq!(state.current, "00000409");
    assert_eq!(state.ime_state, Some(false));
    assert_eq!(state.ime_set_calls, vec![false]);
  }

  #[test]
  fn unlock_without_restore_discards_saved_mode_and_allows_a_new_lock() {
    let state = Arc::new(Mutex::new(FakeState {
      methods: vec!["zh".into(), "00000409".into()],
      current: "zh".into(),
      ime_state: Some(true),
      ..Default::default()
    }));
    let mut service = service_with_state(state.clone(), None);
    assert!(service.restrict_input_method());
    assert!(service.unlock_input_method(false));
    assert!(service.unlock_input_method(false));
    assert_eq!(service.policy(), ImPolicy::Free);
    assert!(!service.is_input_method_restricted());
    assert_eq!(state.lock().unwrap().current, "00000409");
    assert!(service.release_input_method());
    assert_eq!(state.lock().unwrap().current, "00000409");
    state.lock().unwrap().current = "zh".into();
    assert!(service.restrict_input_method());
    assert!(service.unlock_input_method(true));
    assert_eq!(state.lock().unwrap().current, "zh");
  }

  #[test]
  fn repeated_lock_retries_failed_ime_closure() {
    let state = Arc::new(Mutex::new(FakeState {
      methods: vec!["zh".into(), "00000409".into()],
      current: "zh".into(),
      ime_state: Some(true),
      ime_set_error: Some("denied".into()),
      ..Default::default()
    }));
    let mut service = service_with_state(state.clone(), None);
    assert!(!service.restrict_input_method());
    assert!(!service.restrict_input_method());
    state.lock().unwrap().ime_set_error = None;
    assert!(service.restrict_input_method());
    assert_eq!(state.lock().unwrap().ime_state, Some(false));
  }

  #[test]
  fn drop_releases_restricted_input_method() {
    let state = Arc::new(Mutex::new(FakeState {
      methods: vec!["zh".to_string(), "00000409".to_string()],
      current: "zh".to_string(),
      ..Default::default()
    }));
    {
      let mut service = service_with_state(state.clone(), None);
      assert!(service.restrict_input_method());
    }

    assert_eq!(state.lock().unwrap().current, "zh");
  }

  #[test]
  fn host_requests_coalesce_and_retry_a_failed_initial_lock_once_per_interval() {
    let state = Arc::new(Mutex::new(FakeState {
      current: "zh".into(),
      get_error: Some("temporarily unavailable".into()),
      ..Default::default()
    }));
    let mut service = service_with_state(state.clone(), Some("ascii".into()));
    for _ in 0..120 {
      assert!(!service.set_policy(ImPolicy::ForceAscii));
    }
    service.update(Duration::from_millis(749));
    assert_eq!(state.lock().unwrap().calls, 1);
    service.update(Duration::from_millis(1));
    assert_eq!(state.lock().unwrap().calls, 2);
    state.lock().unwrap().get_error = None;
    assert!(!service.set_policy(ImPolicy::ForceAscii));
    assert!(service.reconcile_now());
    assert!(service.last_error().is_none());
    let calls = state.lock().unwrap().calls;
    for _ in 0..120 {
      assert!(service.set_policy(ImPolicy::ForceAscii));
    }
    assert_eq!(state.lock().unwrap().calls, calls);
    assert!(service.set_policy(ImPolicy::Free));
    let calls = state.lock().unwrap().calls;
    assert!(service.set_policy(ImPolicy::Free));
    assert_eq!(state.lock().unwrap().calls, calls);
  }

  #[test]
  fn failed_active_reconciliation_does_not_delay_release_or_drop() {
    let state = Arc::new(Mutex::new(FakeState {
      current: "zh".into(),
      ime_state: Some(true),
      ..Default::default()
    }));
    let mut service = service_with_state(state.clone(), Some("ascii".into()));
    assert!(service.set_policy(ImPolicy::ForceAscii));
    state.lock().unwrap().ime_get_error = Some("IME unavailable".into());
    service.update(RECONCILE_INTERVAL);
    assert!(service.last_error().is_some());
    let calls = state.lock().unwrap().calls;
    for _ in 0..60 {
      assert!(!service.set_policy(ImPolicy::ForceAscii));
    }
    assert_eq!(state.lock().unwrap().calls, calls);
    state.lock().unwrap().ime_set_error = Some("busy".into());
    assert!(!service.set_policy(ImPolicy::Free));
    assert_eq!(state.lock().unwrap().current, "zh");
    let calls = state.lock().unwrap().calls;
    for _ in 0..60 {
      assert!(!service.set_policy(ImPolicy::Free));
    }
    assert_eq!(state.lock().unwrap().calls, calls);
    state.lock().unwrap().ime_set_error = None;
    drop(service);
    let state = state.lock().unwrap();
    assert_eq!(state.ime_state, Some(true));
    assert_eq!(state.set_calls, ["ascii", "zh"]);
  }

  #[test]
  fn automatic_retry_restores_only_the_unfinished_part_of_release() {
    let state = Arc::new(Mutex::new(FakeState {
      current: "zh".into(),
      ime_state: Some(true),
      ..Default::default()
    }));
    let mut service = service_with_state(state.clone(), Some("ascii".into()));
    assert!(service.set_policy(ImPolicy::ForceAscii));
    state.lock().unwrap().ime_set_error = Some("busy".into());
    assert!(!service.set_policy(ImPolicy::Free));
    state.lock().unwrap().ime_set_error = None;
    service.update(RECONCILE_INTERVAL);
    assert_eq!(service.policy(), ImPolicy::Free);
    assert!(!service.is_input_method_restricted());
    assert!(service.last_error().is_none());
    let state = state.lock().unwrap();
    assert_eq!(state.set_calls, ["ascii", "zh"]);
    assert_eq!(state.ime_set_calls, [false, true]);
  }
}
