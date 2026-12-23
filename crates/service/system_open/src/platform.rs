//! Platform default applications and Windows association checks.

use std::ffi::OsStr;
#[cfg(windows)]
use std::path::Path;

#[cfg(not(windows))]
pub(super) fn open_resolved_target(target: &OsStr) -> bool {
  open::that_detached(target).is_ok()
}

#[cfg(windows)]
pub(super) fn open_resolved_target(target: &OsStr) -> bool {
  use std::os::windows::ffi::OsStrExt;
  use windows_sys::Win32::{
    Foundation::RPC_E_CHANGED_MODE,
    System::Com::{
      COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    },
    UI::{
      Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW},
      WindowsAndMessaging::SW_SHOWNORMAL,
    },
  };
  let target_wide = target
    .encode_wide()
    .chain(std::iter::once(0))
    .collect::<Vec<_>>();
  // The reserved pointer is null and the flags describe one compatible COM apartment.
  let initialized = unsafe {
    CoInitializeEx(
      std::ptr::null(),
      (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
    )
  };
  if initialized < 0 && initialized != RPC_E_CHANGED_MODE {
    return false;
  }
  struct ComApartment(bool);
  impl Drop for ComApartment {
    fn drop(&mut self) {
      if self.0 {
        // Balance S_OK and S_FALSE on this thread, including during unwinding.
        unsafe { CoUninitialize() };
      }
    }
  }
  let _apartment = ComApartment(initialized >= 0);
  // Optional handles and pointers may be null. Required members are assigned below.
  let mut info = SHELLEXECUTEINFOW {
    cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
    fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
    lpFile: target_wide.as_ptr(),
    nShow: SW_SHOWNORMAL,
    ..unsafe { std::mem::zeroed() }
  };
  // The target is NUL-terminated and remains alive for the synchronous shell handoff.
  // Omitting NOCLOSEPROCESS leaves external application handles owned by the shell.
  windows_default_handler_exists(target) && unsafe { ShellExecuteExW(&mut info) } != 0
}

#[cfg(windows)]
fn windows_default_handler_exists(target: &OsStr) -> bool {
  use std::{ffi::OsString, os::windows::ffi::OsStrExt};
  use windows_sys::Win32::UI::Shell::{
    ASSOCF_INIT_IGNOREUNKNOWN, ASSOCF_IS_PROTOCOL, ASSOCSTR_PROGID, AssocQueryStringW,
  };
  let path = Path::new(target);
  if path.is_dir() {
    return true;
  }
  let (association, flags) = if let Some(url) = target
    .to_str()
    .and_then(|text| url::Url::parse(text).ok())
    .filter(|url| matches!(url.scheme(), "http" | "https"))
  {
    (
      OsString::from(url.scheme()),
      ASSOCF_INIT_IGNOREUNKNOWN | ASSOCF_IS_PROTOCOL,
    )
  } else if let Some(extension) = path.extension() {
    let mut association = OsString::from(".");
    association.push(extension);
    (association, ASSOCF_INIT_IGNOREUNKNOWN)
  } else {
    return false;
  };
  let association = association
    .encode_wide()
    .chain(std::iter::once(0))
    .collect::<Vec<_>>();
  let mut length = 0;
  // Query only the required string size. IGNOREUNKNOWN excludes the shell's OpenWith fallback.
  let result = unsafe {
    AssocQueryStringW(
      flags,
      ASSOCSTR_PROGID,
      association.as_ptr(),
      std::ptr::null(),
      std::ptr::null_mut(),
      &mut length,
    )
  };
  result >= 0 && length > 1
}
