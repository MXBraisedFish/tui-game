//! Match the COM apartment lifetime to CPAL's process-wide WASAPI device enumerator.

use std::{marker::PhantomData, ptr::null_mut, sync::OnceLock};

use windows_sys::Win32::System::Com::{
  COINIT_MULTITHREADED, CoIncrementMTAUsage, CoInitializeEx, CoUninitialize,
};

pub(super) struct AudioApartment(PhantomData<*mut ()>);

impl AudioApartment {
  pub(super) fn enter() -> Option<Self> {
    // SAFETY: The reserved parameter is null. The guard balances a successful call on this thread.
    if unsafe { CoInitializeEx(null_mut(), COINIT_MULTITHREADED as u32) } < 0 {
      return None;
    }
    let apartment = Self(PhantomData);

    // CPAL 0.17 caches the enumerator for the process and can reuse it on a later audio worker.
    // Keep the MTA alive for that same lifetime even while no audio worker is running.
    // https://github.com/RustAudio/cpal/issues/1302
    static MTA_ACTIVE: OnceLock<bool> = OnceLock::new();
    let active = *MTA_ACTIVE.get_or_init(|| {
      let mut cookie = null_mut();
      // SAFETY: The output pointer is writable for the duration of the call.
      unsafe { CoIncrementMTAUsage(&mut cookie) >= 0 }
    });
    active.then_some(apartment)
  }
}

impl Drop for AudioApartment {
  fn drop(&mut self) {
    // SAFETY: This guard cannot leave the thread that successfully entered COM.
    unsafe { CoUninitialize() };
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use windows_sys::Win32::System::Com::{APTTYPE_MTA, CoGetApartmentType};

  #[test]
  fn audio_workers_join_the_mta_across_successive_thread_lifetimes() {
    for _ in 0..2 {
      std::thread::spawn(|| {
        let _apartment = AudioApartment::enter().expect("enter the audio worker's MTA");
        let mut apartment_type = 0;
        let mut qualifier = 0;
        // SAFETY: Both output pointers refer to initialized, writable stack variables.
        assert!(unsafe { CoGetApartmentType(&mut apartment_type, &mut qualifier) } >= 0);
        assert_eq!(apartment_type, APTTYPE_MTA);
      })
      .join()
      .unwrap();
    }
  }
}
