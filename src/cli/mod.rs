//! Ordinary terminal commands for inspecting an existing deployment and launching packages.

mod check;
mod packages;
mod wizard;

use std::{
  io::{self, IsTerminal, Write},
  path::{Path, PathBuf},
};

use tg_core_package_id::PackageType;
use tg_service_storage as layout;

type CliResult<T = ()> = Result<T, (u8, String)>;

const COMMANDS: &[(&str, &str, &str)] = &[
  ("help", "-h", "help [command]"),
  ("version", "-v", "version"),
  (
    "check",
    "-c",
    "check [assets|scripts|system|data] [--strict] [--deep] [--json]",
  ),
  (
    "game",
    "-g",
    "game list | info | path | check | run | quick | debug",
  ),
  (
    "screensaver",
    "-s",
    "screensaver list | info | path | check | run | quick | debug",
  ),
  ("path", "-p", "path [category]"),
  ("build", "-b", "build [game|screensaver]"),
];
const PATHS: &[(&str, &str)] = &[
  ("root", ""),
  ("system", layout::SYSTEM_DIR),
  ("assets", layout::ASSETS_DIR),
  ("scripts", layout::SCRIPTS_DIR),
  ("data", layout::DATA_DIR),
  ("mods", layout::DATA_MOD_DIR),
  ("logs", layout::DATA_LOG_DIR),
  ("profiles", layout::DATA_PROFILES_DIR),
  ("saves", layout::PROFILE_GAME_SAVE_FILE),
  ("screenshots", layout::DATA_SCREENSHOT_DIR),
  ("recordings", layout::DATA_RECORDING_DIR),
];

pub(crate) fn run(arguments: &[String]) -> CliResult {
  let [first, arguments @ ..] = arguments else {
    return Err(usage("An explicit command is required."));
  };
  let command =
    canonical(first).ok_or_else(|| usage(format!("Unknown command {first:?}. Try tg help.")))?;
  if command == "help" || arguments.last().is_some_and(|arg| arg == "-h") {
    let root = crate::host_engine::app::current_deployment_root().ok();
    let subject = if command == "help" {
      match arguments {
        [] => None,
        [argument] => {
          Some(canonical(argument).ok_or_else(|| usage("Unknown help command. Try tg help."))?)
        }
        _ => return Err(usage("Usage: tg help [command]")),
      }
    } else {
      Some(command)
    };
    help(subject, root.as_deref().is_some_and(is_chinese));
    return Ok(());
  }

  if command == "version" {
    if !arguments.is_empty() {
      return Err(usage("Usage: tg version"));
    }
    return version();
  }

  let root = crate::host_engine::app::current_deployment_root().map_err(io_failure)?;
  match command {
    "path" => paths(&root, arguments),
    "check" => check::run(&root, arguments),
    "game" => packages::run(&root, PackageType::Game, arguments),
    "screensaver" => packages::run(&root, PackageType::Screensaver, arguments),
    "build" => wizard::run(arguments, is_chinese(&root)),
    _ => unreachable!("only registered commands are accepted"),
  }
}

fn canonical(name: &str) -> Option<&'static str> {
  COMMANDS
    .iter()
    .find(|(long, short, _)| name == *long || name == *short)
    .map(|row| row.0)
}

fn help(command: Option<&str>, chinese: bool) {
  let label = if chinese { "用法" } else { "Usage" };
  for (long, short, syntax) in COMMANDS {
    if command.is_none_or(|command| command == *long) {
      println!("{label}: tg {syntax}   ({short})");
    }
  }
  if matches!(command, None | Some("game" | "screensaver")) {
    println!("  tg game run tg_tetris");
    println!("  tg game quick --id official/game/tui_game_official_tetris --debug");
    println!("  tg screensaver list --page 2");
    println!(
      "{}",
      if chinese {
        "列表翻页：Enter 下一页、p 上一页、页码跳转、q 退出。可用 --json 输出数据。"
      } else {
        "Pages: Enter for next, p for previous, a page number to jump, q to quit. Use --json for data."
      }
    );
  }
  if matches!(command, None | Some("path")) {
    println!(
      "  {}",
      PATHS
        .iter()
        .map(|(key, _)| *key)
        .collect::<Vec<_>>()
        .join(", ")
    );
    println!(
      "{}",
      if chinese {
        "截图与录制的源记录位于 data/cache，导出文件位于 screenshots 和 recordings 所指目录。"
      } else {
        "Source records are under data/cache. Exported media is in the screenshots and recordings paths."
      }
    );
  }
  println!(
    "{}",
    if chinese {
      "退出码：0 成功，1 运行失败，2 用法错误，3 目标缺失或歧义，4 校验失败，5 检查不完整，130 取消。"
    } else {
      "Exit codes: 0 success, 1 runtime failure, 2 usage, 3 missing or ambiguous target, 4 invalid content, 5 incomplete check, 130 cancellation."
    }
  );
}

fn version() -> CliResult {
  use tg_core_version::*;
  println!("TUI GAME {HOST_VERSION}");
  println!("Lua {}", tg_service_lua::LUA_RELEASE);
  println!("API {HOST_API_RELEASE}");
  println!("Package manifest {PACKAGE_MANIFEST_VERSION}");
  println!("Recording format {MEDIA_MANIFEST_VERSION}");
  println!("Screenshot format {MEDIA_MANIFEST_VERSION}");
  println!("Image cache format {IMAGE_CACHE_FORMAT_VERSION}");
  if let Some(channel) = option_env!("TG_BUILD_CHANNEL") {
    println!("Channel {channel}");
  }
  if let Some(sha) = option_env!("TG_BUILD_SHA") {
    println!("Commit {sha}");
  }
  Ok(())
}

fn paths(root: &Path, arguments: &[String]) -> CliResult {
  match arguments {
    [] => {
      for (name, relative) in PATHS {
        println!("{name}\t{}", root.join(relative).display());
      }
    }
    [name] => {
      let (_, relative) = PATHS
        .iter()
        .find(|(key, _)| *key == name)
        .ok_or_else(|| usage("Unknown path category. Try tg help path."))?;
      println!("{}", root.join(relative).display());
    }
    _ => return Err(usage("Usage: tg path [category]")),
  }
  Ok(())
}

fn usage(message: impl Into<String>) -> (u8, String) {
  (2, message.into())
}

fn io_failure(error: io::Error) -> (u8, String) {
  (5, error.to_string())
}

fn cancellation() -> (u8, String) {
  (130, String::new())
}

fn interactive() -> bool {
  io::stdin().is_terminal() && io::stdout().is_terminal()
}

fn prompt(label: &str) -> CliResult<String> {
  print!("{label}");
  io::stdout().flush().map_err(io_failure)?;
  let mut line = String::new();
  if io::stdin().read_line(&mut line).map_err(io_failure)? == 0 {
    return Err(cancellation());
  }
  Ok(line.trim().to_string())
}

fn is_chinese(root: &Path) -> bool {
  read_small(&root.join(layout::PROFILE_LANGUAGE_FILE), 128)
    .is_ok_and(|value| value.trim() == "zh_cn")
}

fn read_small(path: &Path, limit: u64) -> io::Result<String> {
  use std::io::Read;
  if !std::fs::metadata(path)?.is_file() {
    return Err(io::Error::new(
      io::ErrorKind::InvalidData,
      "Expected a regular file.",
    ));
  }
  let file = std::fs::File::open(path)?;
  let mut contents = String::new();
  file.take(limit + 1).read_to_string(&mut contents)?;
  if contents.len() as u64 > limit {
    return Err(io::Error::new(
      io::ErrorKind::InvalidData,
      "The file exceeds its size limit.",
    ));
  }
  Ok(contents)
}

fn absolute(path: PathBuf) -> CliResult<PathBuf> {
  std::path::absolute(path).map_err(io_failure)
}

fn terminal_text(text: &str) -> String {
  text
    .chars()
    .map(|ch| if ch.is_control() { ' ' } else { ch })
    .collect()
}
