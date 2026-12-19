//! Executable entry point reporting startup failures and selecting the process exit status.

use tg_core_fault::ProcessExitCode;

mod cli;
mod host_engine;

fn main() -> std::process::ExitCode {
  match std::panic::catch_unwind(|| {
    let mut arguments = std::env::args_os().skip(1).peekable();
    if arguments.peek().is_none() {
      host_engine::run()
    } else {
      let arguments = arguments
        .map(|arg| {
          arg.into_string().map_err(|_| {
            (
              ProcessExitCode::USAGE_ERROR,
              "Arguments must be valid Unicode.".into(),
            )
          })
        })
        .collect::<Result<Vec<_>, (u8, String)>>()?;
      cli::run(&arguments)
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
