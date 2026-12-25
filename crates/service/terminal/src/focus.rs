//! Sample foreground ownership without polling the terminal event stream.

#[cfg(any(windows, test))]
use std::collections::HashMap;

/// Foreground ownership at the instant of a terminal focus probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForegroundFocusState {
  /// The foreground window belongs to the console or its host process.
  Focused,
  /// Another window has focus, or no window is in the foreground.
  Unfocused,
  /// The platform or available process information cannot establish ownership.
  Unknown,
}

#[cfg(not(windows))]
pub(super) fn query() -> ForegroundFocusState {
  ForegroundFocusState::Unknown
}

#[cfg(windows)]
pub(super) fn query() -> ForegroundFocusState {
  use windows_sys::Win32::{
    System::Console::GetConsoleWindow,
    UI::WindowsAndMessaging::{
      GA_ROOTOWNER, GetAncestor, GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible,
    },
  };

  // SAFETY: The window handles are borrowed from Windows and only used for queries.
  let foreground = unsafe { GetForegroundWindow() };
  if foreground.is_null() {
    return ForegroundFocusState::Unfocused;
  }
  let foreground_root = unsafe { GetAncestor(foreground, GA_ROOTOWNER) };
  let console = unsafe { GetConsoleWindow() };
  if !console.is_null() {
    let console_visible = unsafe { IsWindowVisible(console) } != 0;
    let console_is_pseudoconsole =
      window_class_name(console).as_deref() == Some("PseudoConsoleWindow");
    let console_owner = unsafe { GetAncestor(console, GA_ROOTOWNER) };
    let console_owner_visible = !console_owner.is_null()
      && console_owner != console
      && unsafe { IsWindowVisible(console_owner) } != 0;
    if let Some(state) = classify_console_window(
      foreground,
      foreground_root,
      console,
      console_visible,
      console_is_pseudoconsole,
      console_owner,
      console_owner_visible,
    ) {
      return state;
    }
  }

  // A pseudoconsole's window may belong to a delegated host outside our parent chain.
  let mut foreground_pid = 0;
  // SAFETY: The output pointer is valid for the duration of this call.
  unsafe { GetWindowThreadProcessId(foreground, &mut foreground_pid) };
  if foreground_pid == 0 {
    return ForegroundFocusState::Unknown;
  }
  let console_pid = if !console.is_null() {
    let mut pid = 0;
    // SAFETY: The console handle is non-null and the output pointer stays valid for the call.
    unsafe { GetWindowThreadProcessId(console, &mut pid) };
    (pid != 0).then_some(pid)
  } else {
    None
  };
  classify_process(
    foreground_pid,
    std::process::id(),
    console_pid,
    process_parents(),
  )
}

#[cfg(windows)]
fn window_class_name(hwnd: windows_sys::Win32::Foundation::HWND) -> Option<String> {
  use windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW;

  let mut buffer = [0u16; 64];
  // SAFETY: `hwnd` is non-null and `buffer` provides the exact writable length in UTF-16 units.
  let len = unsafe { GetClassNameW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
  (len > 0).then(|| String::from_utf16_lossy(&buffer[..len as usize]))
}

#[cfg(windows)]
fn process_parents() -> Option<HashMap<u32, u32>> {
  use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
  use windows_sys::Win32::{
    Foundation::{ERROR_NO_MORE_FILES, GetLastError, INVALID_HANDLE_VALUE},
    System::Diagnostics::ToolHelp::{
      CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
      TH32CS_SNAPPROCESS,
    },
  };

  // SAFETY: The process snapshot takes no pointers and returns an owned handle on success.
  let handle = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
  if handle == INVALID_HANDLE_VALUE || handle.is_null() {
    return None;
  }
  // SAFETY: Transfer the valid snapshot handle exactly once to its CloseHandle owner.
  let snapshot = unsafe { OwnedHandle::from_raw_handle(handle) };
  let mut entry = PROCESSENTRY32W {
    dwSize: size_of::<PROCESSENTRY32W>() as u32,
    ..Default::default()
  };
  // SAFETY: The snapshot stays open and the writable entry has the required size.
  if unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) } == 0 {
    return None;
  }
  let mut parents = HashMap::new();
  loop {
    parents.insert(entry.th32ProcessID, entry.th32ParentProcessID);
    if unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) } == 0 {
      // An interrupted enumeration cannot reliably exclude a terminal ancestor.
      return (unsafe { GetLastError() } == ERROR_NO_MORE_FILES).then_some(parents);
    }
  }
}

#[cfg(any(windows, test))]
fn classify_console_window<Window: Eq>(
  foreground: Window,
  foreground_root: Window,
  console: Window,
  console_visible: bool,
  console_is_pseudoconsole: bool,
  console_owner: Window,
  console_owner_visible: bool,
) -> Option<ForegroundFocusState> {
  // Windows Terminal sets a pseudoconsole's root owner to its visible top-level window,
  // even when IsWindowVisible(console) is true on a zero-sized PseudoConsoleWindow.
  if console_owner_visible && (foreground == console_owner || foreground_root == console_owner) {
    return Some(ForegroundFocusState::Focused);
  }
  if foreground == console || foreground_root == console {
    return Some(ForegroundFocusState::Focused);
  }
  // Only a real visible classic ConHost window is authoritative for negative Unfocused.
  if console_visible && !console_is_pseudoconsole {
    return Some(ForegroundFocusState::Unfocused);
  }
  None
}

#[cfg(any(windows, test))]
fn is_same_or_ancestor(target_pid: u32, mut pid: u32, parents: &HashMap<u32, u32>) -> bool {
  const MAX_ANCESTORS: usize = 8;
  if pid == target_pid {
    return true;
  }
  let mut visited = [0u32; MAX_ANCESTORS];
  for index in 0..MAX_ANCESTORS {
    visited[index] = pid;
    let Some(&parent) = parents.get(&pid).filter(|&&parent| parent != 0) else {
      break;
    };
    if parent == target_pid {
      return true;
    }
    if visited[..=index].contains(&parent) {
      break;
    }
    pid = parent;
  }
  false
}

#[cfg(any(windows, test))]
fn classify_process(
  foreground_pid: u32,
  current_pid: u32,
  console_pid: Option<u32>,
  parents: Option<HashMap<u32, u32>>,
) -> ForegroundFocusState {
  let Some(parents) = parents else {
    return ForegroundFocusState::Unknown;
  };
  if is_same_or_ancestor(foreground_pid, current_pid, &parents)
    || console_pid.is_some_and(|pid| is_same_or_ancestor(foreground_pid, pid, &parents))
  {
    return ForegroundFocusState::Focused;
  }
  // Delegated ConPTY hosts (such as Windows 11 Default Terminal) sit outside the parent chain.
  ForegroundFocusState::Unknown
}

#[cfg(test)]
mod tests {
  use super::{ForegroundFocusState::*, *};

  #[test]
  fn visible_console_accepts_its_window_and_owned_dialogs_only() {
    assert_eq!(
      classify_console_window(1, 0, 1, true, false, 1, false),
      Some(Focused)
    );
    assert_eq!(
      classify_console_window(2, 1, 1, true, false, 1, false),
      Some(Focused)
    );
    assert_eq!(
      classify_console_window(2, 3, 1, true, false, 1, false),
      Some(Unfocused)
    );
  }

  #[test]
  fn pseudoconsole_matches_visible_terminal_owner_even_when_marked_visible() {
    for console_visible in [false, true] {
      assert_eq!(
        classify_console_window(10, 10, 1, console_visible, true, 10, true),
        Some(Focused)
      );
      assert_eq!(
        classify_console_window(11, 10, 1, console_visible, true, 10, true),
        Some(Focused)
      );
      assert_eq!(
        classify_console_window(20, 20, 1, console_visible, true, 10, true),
        None
      );
      assert_eq!(
        classify_console_window(10, 10, 1, console_visible, true, 10, false),
        None
      );
    }
  }

  #[test]
  fn pseudoconsole_matches_current_or_console_ancestors_and_returns_unknown_otherwise() {
    let parents = || Some(HashMap::from([(7, 6), (6, 5), (5, 0), (20, 15), (4, 6)]));
    assert_eq!(classify_process(7, 7, None, parents()), Focused);
    assert_eq!(classify_process(5, 7, None, parents()), Focused);
    assert_eq!(classify_process(15, 7, Some(20), parents()), Focused);
    assert_eq!(classify_process(4, 7, Some(20), parents()), Unknown);
    assert_eq!(classify_process(5, 7, None, None), Unknown);
  }

  #[test]
  fn ancestry_stops_on_cycles_and_after_eight_parents() {
    let cycle = HashMap::from([(1, 2), (2, 1)]);
    assert_eq!(classify_process(3, 1, None, Some(cycle)), Unknown);
    let chain = || Some((1..=9).map(|id| (id, id + 1)).collect());
    assert_eq!(classify_process(9, 1, None, chain()), Focused);
    assert_eq!(classify_process(10, 1, None, chain()), Unknown);
  }
}
