//! Independent input method smoke entry exercising the public API and checking its results.

use tg_service_input_method::{ImCapabilityTier, ImPolicy, InputMethodService};

fn main() {
  let mut service = InputMethodService::new();
  assert_eq!(service.policy(), ImPolicy::Free);
  assert!(!service.is_input_method_restricted());
  assert_eq!(service.next_retry_in(), None);
  let tier = service.capability_tier();
  assert_eq!(
    service.ascii_input_method().is_some(),
    tier == ImCapabilityTier::LayoutAndIme
  );
  assert_eq!(
    service.last_error().is_some(),
    tier == ImCapabilityTier::Unavailable
  );
  // Never change the foreground window's input mode during a passive smoke run.
  if tier == ImCapabilityTier::Unavailable {
    assert!(!service.set_policy(ImPolicy::ForceAscii));
    assert_eq!(service.next_retry_in(), None);
  }
  assert!(service.set_policy(ImPolicy::Free));
  assert_eq!(service.next_retry_in(), None);
  println!(
    "input_method ok: tier={tier:?} ascii={:?} error={:?}",
    service.ascii_input_method(),
    service.last_error()
  );
}
