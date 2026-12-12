//! Executable entry point reporting startup failures and selecting the process exit status.

mod host_engine;
fn main() -> std::process::ExitCode {
  match std::panic::catch_unwind(host_engine::run) {
    Ok(Ok(())) => std::process::ExitCode::SUCCESS,
    Ok(Err((code, error))) => {
      eprintln!("[TUI GAME] {error}");
      code.into()
    }
    Err(_) => {
      eprintln!("[TUI GAME] unexpected host failure");
      1.into()
    }
  }
}
