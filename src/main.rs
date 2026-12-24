//! Executable entry point reporting startup failures and selecting the process exit status.

use tg_core_fault::ProcessExitCode;

mod host_engine;

fn main() -> std::process::ExitCode {
  match std::panic::catch_unwind(|| {
    if std::env::args_os().nth(1).is_none() {
      host_engine::run()
    } else {
      Err((
        ProcessExitCode::USAGE_ERROR,
        "CLI commands are being redesigned for v2. Run tg without arguments.".into(),
      ))
    }
  }) {
    Ok(Ok(())) => ProcessExitCode::SUCCESS.into(),
    Ok(Err((code, error))) => {
      if !error.is_empty() {
        eprintln!("[TUI GAME] {error}");
      }
      code.into()
    }
    Err(_) => {
      eprintln!("[TUI GAME] unexpected host failure");
      ProcessExitCode::GENERAL_FAILURE.into()
    }
  }
}
