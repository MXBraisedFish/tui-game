//! Discover, resolve, inspect, and launch an exact package identity.

use std::{io, path::Path};

use serde_json::{Value, json};
use tg_core_fault::ProcessExitCode;
use tg_core_package_id::{PackageId, PackageType};
use tg_service_package::{PackageInfo, PackageService};
use tg_service_storage::{
  GameSaveProfile, PROFILE_GAME_SAVE_FILE, PROFILE_PACKAGE_STATE_FILE, PackageStateProfile,
};

use super::{
  CliResult, cancellation, check::within, interactive, io_failure, is_chinese, prompt, read_small,
  terminal_text, usage,
};

pub(super) fn run(root: &Path, kind: PackageType, arguments: &[String]) -> CliResult {
  let root = root.canonicalize().map_err(io_failure)?;
  let chinese = is_chinese(&root);
  let language = if chinese { "zh_cn" } else { "en_us" };
  let (action, rest) = arguments
    .split_first()
    .map_or(("list", &[][..]), |(action, rest)| (action.as_str(), rest));
  let mut options = Options::parse(rest)?;
  if action == "list" && options.target.is_some()
    || action != "list" && options.page.is_some()
    || action != "quick" && options.debug
    || !matches!(action, "list" | "info" | "check") && options.json
    || !matches!(
      action,
      "list" | "info" | "path" | "check" | "run" | "quick" | "debug"
    )
  {
    return Err(usage(format!("Usage: tg help {}", kind.as_str())));
  }
  let mut packages = inspection(&root, language)?;
  let state_profile: PackageStateProfile = profile(&root, PROFILE_PACKAGE_STATE_FILE)?;
  if action == "list" {
    let mut entries = match kind {
      PackageType::Game => packages.games(),
      PackageType::Screensaver => packages.screensavers(),
    };
    entries.sort_unstable_by_key(|entry| entry.id.storage_key());
    return list(
      &entries,
      &state_profile,
      options.page,
      options.json,
      chinese,
    );
  }

  let target = options
    .target
    .take()
    .ok_or_else(|| usage("Supply a package shortcut or --id <source/type/id>."))?;
  let id = resolve(
    &packages,
    &state_profile,
    kind,
    &target,
    options.explicit,
    !options.json && interactive(),
    chinese,
  )?;
  // A choice may take arbitrarily long, so resolve the identity in a fresh snapshot.
  packages = inspection(&root, language)?;
  let package = packages.find_by_id(&id).ok_or_else(|| {
    if packages.invalid_package(&id) {
      (
        ProcessExitCode::PACKAGE_INVALID,
        "The selected package failed validation.".into(),
      )
    } else {
      (
        ProcessExitCode::PACKAGE_UNAVAILABLE,
        "The selected package is no longer available.".into(),
      )
    }
  })?;
  match action {
    "path" => println!("{}", package.path.display()),
    "info" => {
      let details = package_info(&package, enabled(&state_profile, &id));
      if options.json {
        emit_json(details);
      } else {
        print_package(&package, &state_profile, chinese);
        println!("{}", terminal_text(&package.display.description));
      }
    }
    "check" => {
      packages
        .validate_for_launch(&package)
        .map_err(|error| (ProcessExitCode::PACKAGE_INVALID, terminal_text(&error)))?;
      if options.json {
        emit_json(
          json!({ "id": package.id.storage_key(), "valid": true, "lua_execution_tested": false }),
        );
      } else {
        println!(
          "{} · {}",
          package.id.storage_key(),
          if chinese {
            "包清单和入口有效"
          } else {
            "package manifest and entry verified"
          }
        );
      }
    }
    "run" | "quick" | "debug" => {
      if !enabled(&state_profile, &id) {
        return Err((
          ProcessExitCode::PACKAGE_UNAVAILABLE,
          "The selected package is disabled.".into(),
        ));
      }
      packages
        .validate_for_launch(&package)
        .map_err(|error| (ProcessExitCode::PACKAGE_INVALID, terminal_text(&error)))?;
      let saved = if kind == PackageType::Game {
        profile::<GameSaveProfile>(&root, PROFILE_GAME_SAVE_FILE)?.continue_slot
      } else {
        None
      };
      if let Some(slot) = &saved {
        if !interactive() {
          return Err((
            ProcessExitCode::USAGE_ERROR,
            "A continuation save exists. Interactive confirmation is required.".into(),
          ));
        }
        let question = if chinese {
          "开始新游戏将覆盖现有续玩记录。确认？[y/N] "
        } else {
          "Starting a new game will replace the current continuation save. Continue? [y/N] "
        };
        eprintln!("{}", slot.package.storage_key());
        if !prompt(question)?.eq_ignore_ascii_case("y") {
          return Err(cancellation());
        }
      }
      if !interactive() {
        return Err(usage(
          "Starting a package requires an interactive terminal.",
        ));
      }
      crate::host_engine::run_package(crate::host_engine::app::CliLaunch {
        id,
        quick: action == "quick",
        debug: action == "debug" || options.debug,
        confirmed_save: saved,
      })?;
    }
    _ => unreachable!("the command was validated"),
  }
  Ok(())
}

#[derive(Default)]
struct Options {
  target: Option<String>,
  explicit: bool,
  page: Option<usize>,
  json: bool,
  debug: bool,
}

impl Options {
  fn parse(arguments: &[String]) -> CliResult<Self> {
    let mut options = Self::default();
    let mut args = arguments.iter().map(String::as_str);
    while let Some(arg) = args.next() {
      match arg {
        "--json" if !options.json => options.json = true,
        "--debug" if !options.debug => options.debug = true,
        "--id" if options.target.is_none() => {
          options.target = Some(
            args
              .next()
              .ok_or_else(|| usage("--id expects a complete package ID."))?
              .into(),
          );
          options.explicit = true;
        }
        "--page" if options.page.is_none() => {
          options.page = Some(
            args
              .next()
              .and_then(|page| page.parse().ok())
              .filter(|page| *page > 0)
              .ok_or_else(|| usage("--page expects a positive page number."))?,
          );
        }
        value if !value.starts_with('-') && options.target.is_none() => {
          options.target = Some(value.into())
        }
        _ => return Err(usage(format!("Unexpected argument {arg:?}."))),
      }
    }
    Ok(options)
  }
}

fn inspection(root: &Path, language: &str) -> CliResult<PackageService> {
  let mut packages = PackageService::new();
  packages.inspect(root, language, "[Missing i18n Key: {value:missing_key}]");
  if packages.scan_failed() {
    Err((
      ProcessExitCode::STORAGE_IO_ERROR,
      "Package scan failed to read a complete deployment snapshot.".into(),
    ))
  } else {
    Ok(packages)
  }
}

fn profile<T: serde::de::DeserializeOwned + Default>(root: &Path, relative: &str) -> CliResult<T> {
  let read = within(root, relative).and_then(|path| read_small(&path, 16 * 1024 * 1024));
  match read {
    Ok(text) => serde_json::from_str(&text).map_err(|e| {
      (
        ProcessExitCode::STORAGE_IO_ERROR,
        format!(
          "{relative}: invalid profile at {}:{}.",
          e.line(),
          e.column()
        ),
      )
    }),
    Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(T::default()),
    Err(error) => Err(io_failure(error)),
  }
}

fn resolve(
  packages: &PackageService,
  profile: &PackageStateProfile,
  kind: PackageType,
  target: &str,
  explicit: bool,
  interactive: bool,
  chinese: bool,
) -> CliResult<PackageId> {
  if explicit {
    let id = PackageId::from_storage_key(target).map_err(usage)?;
    if id.package_type != kind {
      return Err((
        ProcessExitCode::PACKAGE_UNAVAILABLE,
        "The ID does not refer to the requested package type.".into(),
      ));
    }
    return Ok(id);
  }
  let ids = packages.command_candidates(kind, target);
  match ids {
    [] => Err((
      ProcessExitCode::PACKAGE_UNAVAILABLE,
      format!(
        "Shortcut {target:?} was not found. Try tg {} list.",
        kind.as_str()
      ),
    )),
    [id] => Ok(id.clone()),
    ids => {
      for (index, id) in ids.iter().enumerate() {
        if let Some(package) = packages.find_by_id(id) {
          eprintln!(
            "{}. {} · {} · {} · {} · {}",
            index + 1,
            id.storage_key(),
            terminal_text(&package.display.title),
            terminal_text(&package.display.author),
            terminal_text(&package.version),
            state_label(chinese, enabled(profile, id))
          );
        }
      }
      if !interactive {
        return Err((
          ProcessExitCode::PACKAGE_UNAVAILABLE,
          "The shortcut is ambiguous. Select a candidate with --id.".into(),
        ));
      }
      loop {
        let answer = prompt(if chinese {
          "输入候选序号，或 q 取消 "
        } else {
          "Select a candidate number, or q to cancel: "
        })?;
        if answer.eq_ignore_ascii_case("q") || answer.is_empty() {
          return Err(cancellation());
        }
        if let Some(id) = answer
          .parse::<usize>()
          .ok()
          .and_then(|index| index.checked_sub(1))
          .and_then(|index| ids.get(index))
        {
          return Ok(id.clone());
        }
      }
    }
  }
}

fn enabled(profile: &PackageStateProfile, id: &PackageId) -> bool {
  match id.package_type {
    PackageType::Game => profile.game_enabled(id),
    PackageType::Screensaver => profile.screensaver_enabled(id),
  }
}

fn state_label(chinese: bool, enabled: bool) -> &'static str {
  match (chinese, enabled) {
    (true, true) => "启用",
    (true, false) => "禁用",
    (false, true) => "enabled",
    (false, false) => "disabled",
  }
}

fn package_info(package: &PackageInfo, enabled: bool) -> Value {
  json!({
    "id": package.id.storage_key(),
    "command": package.command(),
    "registered_command": package.command().filter(|alias| tg_service_package::valid_package_command(alias)),
    "title": package.display.title,
    "author": package.display.author,
    "description": package.display.description,
    "version": package.version,
    "version_code": package.version_code,
    "path": package.path,
    "enabled": enabled,
  })
}

fn emit_json(value: Value) {
  println!("{value}");
}

fn print_package(package: &PackageInfo, profile: &PackageStateProfile, chinese: bool) {
  println!(
    "{}\t{}\t{}\t{}",
    package.id.storage_key(),
    terminal_text(package.command().unwrap_or("")),
    terminal_text(&package.display.title),
    state_label(chinese, enabled(profile, &package.id))
  );
}

fn list(
  entries: &[PackageInfo],
  profile: &PackageStateProfile,
  page: Option<usize>,
  json: bool,
  chinese: bool,
) -> CliResult {
  use unicode_segmentation::UnicodeSegmentation;
  use unicode_width::UnicodeWidthStr;

  let pager = !json && page.is_none() && interactive();
  let (columns, rows) =
    tg_service_terminal::TerminalService::query_physical_size().unwrap_or((80, 24));
  let page_size = usize::from(rows.saturating_sub(3).max(1));
  let total = entries.len().div_ceil(page_size).max(1);
  let mut current = page.unwrap_or(1);
  if current > total {
    return Err(usage("The page number is outside the available range."));
  }
  loop {
    let selected = if pager || page.is_some() {
      let start = (current - 1) * page_size;
      &entries[start..(start + page_size).min(entries.len())]
    } else {
      entries
    };
    if json {
      emit_json(json!({
        "count": entries.len(),
        "page": page,
        "packages": selected.iter().map(|package| package_info(package, enabled(profile, &package.id))).collect::<Vec<_>>(),
      }));
      return Ok(());
    }
    for package in selected {
      if pager {
        let text = format!(
          "{}  {}  {}",
          terminal_text(package.command().unwrap_or("")),
          terminal_text(&package.display.title),
          package.id.storage_key()
        );
        let limit = usize::from(columns.max(1));
        if text.width() <= limit {
          println!("{text}");
        } else {
          let mut width = 0;
          let prefix = text
            .graphemes(true)
            .take_while(|glyph| {
              width += glyph.width();
              width < limit
            })
            .collect::<String>();
          println!("{prefix}…");
        }
      } else {
        print_package(package, profile, chinese);
      }
    }
    if !pager || total == 1 {
      return Ok(());
    }
    let action = prompt(&format!(
      "[{current}/{total}] {}",
      if chinese {
        "Enter 下一页 / p 上一页 / 页码 / q 退出 "
      } else {
        "Enter next / p previous / page number / q quit: "
      }
    ))?;
    match action.as_str() {
      "q" => return Ok(()),
      "p" => current = current.saturating_sub(1).max(1),
      "" if current == total => return Ok(()),
      "" => current += 1,
      value => {
        if let Some(page) = value
          .parse::<usize>()
          .ok()
          .filter(|page| (1..=total).contains(page))
        {
          current = page;
        }
      }
    }
  }
}
