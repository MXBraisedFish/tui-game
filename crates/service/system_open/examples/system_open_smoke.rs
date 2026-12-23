//! Check link resolution and asynchronous rejection without invoking desktop applications.
//!
//! Run `cargo run -p tg-service-system-open --example system_open_smoke --locked`.
//! No graphical session, clipboard or network connection is required.

use std::{ffi::OsString, path::PathBuf, time::Duration};
use tg_service_async::{AsyncRuntime, TaskStatusEvent};
use tg_service_system_open::{SystemOpenService, is_valid_link_target, resolve_link_target};

fn main() {
  let root = PathBuf::from("assets");
  let url = "https://example.com/reference";
  assert!(is_valid_link_target(url));
  assert_eq!(resolve_link_target(&root, url), Some(OsString::from(url)));
  assert!(!is_valid_link_target("file:///outside"));
  let runtime = AsyncRuntime::<TaskStatusEvent>::with_worker_count(1);
  let id = SystemOpenService::open_link_async(&runtime, root, "../outside.txt".into(), None);
  runtime.wait_timeout(Duration::from_secs(5));
  assert!(
    matches!(runtime.poll_events().as_slice(),[TaskStatusEvent::Failed{id:failed,error}] if *failed==id && error.contains("target"))
  );
  println!("system_open ok: URL resolved and out-of-root activation rejected");
}
