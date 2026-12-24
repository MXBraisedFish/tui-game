//! Generate and verify a minimal development package in an explicitly selected directory.

use std::{
  fs::{self, OpenOptions},
  io::{self, Write},
  path::{Path, PathBuf},
  time::{SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};
use tg_core_fault::ProcessExitCode;
use tg_core_package_id::{PackageId, PackageSource, PackageType};
use tg_core_version::{HOST_API_RELEASE, PACKAGE_MANIFEST_VERSION};
use tg_service_package::PackageService;

use super::{CliResult, absolute, cancellation, interactive, io_failure, prompt, usage};

const MAIN: &str = r#"function Init(context) end
function HandleEvent(event)
  if event.type == "action" and event.data.action == "exit" and event.data.state == "pressed" then
    game.exit_game()
  end
end
function Update(delta) end
function UpdateFrame(delta, alpha) end
function Render()
  draw.text(0, 0, "TUI Game")
end
"#;

const SAVER: &str = r#"function Init(context) end
function HandleEvent(event) end
function Update(delta) end
function UpdateFrame(delta, alpha) end
function Render()
  draw.text(0, 0, "TUI Game")
end
"#;

pub(super) fn run(arguments: &[String], chinese: bool) -> CliResult {
  let fixed_kind = match arguments {
    [] => None,
    [kind] => Some(parse_kind(kind).ok_or_else(|| usage("Usage: tg build [game|screensaver]"))?),
    _ => return Err(usage("Usage: tg build [game|screensaver]")),
  };
  if !interactive() {
    return Err(usage(
      "The build wizard requires an interactive terminal. Try tg help build.",
    ));
  }
  println!(
    "{}",
    if chinese {
      "按 Enter 使用默认值，输入 :back 返回上一步，输入 :quit 取消。"
    } else {
      "Enter accepts a default. Use :back to go back or :quit to cancel."
    }
  );
  let mut inputs = Vec::<String>::new();
  let mut index = usize::from(fixed_kind.is_some());
  if let Some(kind) = fixed_kind {
    inputs.push(kind.as_str().into());
  }

  let steps = [
    ("Package type", "game"),
    ("Display name", "Example"),
    ("Author", "Developer"),
    ("Package ID", "example"),
    ("Command", ""),
    ("Version", "1.0.0"),
    ("Version code", "1"),
    ("Advanced settings", "n"),
    ("Target FPS (30/60/120 or auto)", "auto"),
    ("Minimum width", "0"),
    ("Minimum height", "0"),
    ("Require truecolor", "n"),
    ("Require mouse (game)", "n"),
    ("Enable game save (game)", "n"),
    ("Languages separated by commas (game)", "en_us"),
    ("Exit key or two-key combination (game)", "esc"),
    ("Target path", ""),
  ];
  let chinese_labels = [
    "包类型",
    "显示名称",
    "作者",
    "包 ID",
    "快捷命令",
    "版本",
    "版本码",
    "高级设置",
    "目标帧率（30、60、120 或 auto）",
    "最小宽度",
    "最小高度",
    "要求真彩",
    "要求鼠标（游戏）",
    "启用存档（游戏）",
    "语言，用逗号分隔（游戏）",
    "退出键或双键组合，用 + 连接（游戏）",
    "生成目录",
  ];
  loop {
    let kind = inputs
      .first()
      .and_then(|value| parse_kind(value))
      .unwrap_or(PackageType::Game);
    let advanced = inputs.get(7).is_some_and(|value| answer_yes(value));
    let active = |step: usize| {
      !(8..=15).contains(&step) || advanced && (step < 12 || kind == PackageType::Game)
    };
    if index < steps.len() && !active(index) {
      index += 1;
      continue;
    }
    if index == steps.len() {
      let generated = PackageDraft::from_answers(&inputs)?;
      println!(
        "{} / {} / {} / version {}",
        generated.kind.as_str(),
        generated.id,
        generated.command,
        generated.version
      );
      println!("{}", generated.destination.display());
      let confirm = if chinese {
        "在此生成？[y/N、:back、:quit] "
      } else {
        "Generate here? [y/N, :back, :quit] "
      };
      match prompt(confirm)?.as_str() {
        ":back" => index -= 1,
        answer if answer_yes(answer) => {
          generated.write()?;
          println!("{}", generated.destination.display());
          println!(
            "After installing in a test deployment, run tg {} check {} and tg {} run {}.",
            generated.kind.as_str(),
            generated.command,
            generated.kind.as_str(),
            generated.command
          );
          return Ok(());
        }
        _ => return Err(cancellation()),
      }
      continue;
    }
    let (label, fallback) = steps[index];
    let label = if chinese {
      chinese_labels[index]
    } else {
      label
    };
    let default = inputs
      .get(index)
      .filter(|value| !value.is_empty())
      .map(String::as_str)
      .unwrap_or_else(|| {
        if matches!(index, 4 | 16) {
          inputs.get(3).map(String::as_str).unwrap_or("example")
        } else {
          fallback
        }
      });
    let response = prompt(&format!("{label} [{default}]: "))?;
    match response.as_str() {
      ":quit" => return Err(cancellation()),
      ":back" => {
        let minimum = usize::from(fixed_kind.is_some());
        index = (minimum..index)
          .rev()
          .find(|step| active(*step))
          .unwrap_or(minimum);
      }
      _ => {
        let response = if response.is_empty() {
          default.to_string()
        } else {
          response
        };
        if let Err(message) = validate_answer(index, &response, kind) {
          eprintln!("{message}");
          continue;
        }
        inputs.resize(inputs.len().max(index + 1), String::new());
        inputs[index] = response;
        index += 1;
      }
    }
  }
}

fn parse_kind(kind: &str) -> Option<PackageType> {
  match kind {
    "game" => Some(PackageType::Game),
    "screensaver" => Some(PackageType::Screensaver),
    _ => None,
  }
}

fn answer_yes(value: &str) -> bool {
  value.eq_ignore_ascii_case("y") || value.eq_ignore_ascii_case("yes")
}

fn validate_answer(step: usize, value: &str, kind: PackageType) -> Result<(), &'static str> {
  let valid = match step {
    0 => parse_kind(value).is_some(),
    1 | 2 => !value.is_empty() && value.len() <= 120 && !value.chars().any(char::is_control),
    3 => PackageId::new(PackageSource::Mod, kind, value).is_ok(),
    4 => tg_service_package::valid_package_command(value),
    5 => {
      let components: Vec<_> = value.split('.').collect();
      components.len() == 3 && components.iter().all(|part| part.parse::<u32>().is_ok())
    }
    6 => value.parse::<u32>().is_ok_and(|value| value > 0),
    7 | 11..=13 => matches!(
      value.to_ascii_lowercase().as_str(),
      "y" | "yes" | "n" | "no"
    ),
    8 => matches!(value, "auto" | "30" | "60" | "120"),
    9 | 10 => value.parse::<u16>().is_ok(),
    14 => value.split(',').all(|code| {
      let code = code.trim();
      !code.is_empty()
        && code
          .bytes()
          .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    }),
    15 => exit_binding(value).is_some(),
    16 => !value.is_empty() && !value.chars().any(char::is_control),
    _ => false,
  };
  valid.then_some(()).ok_or("Invalid value for this field.")
}

fn exit_binding(value: &str) -> Option<Vec<String>> {
  let combination = value
    .split('+')
    .map(|key| key.trim().to_ascii_lowercase())
    .collect::<Vec<_>>();
  let action = tg_service_action::ActionMapEntry {
    action: "exit".into(),
    description: "Exit".into(),
    keys: vec![combination.clone()],
    priority: 0,
  };
  tg_service_action::translate_action_bindings(&[action]).ok()?;
  (!combination.is_empty() && !combination.iter().any(String::is_empty)).then_some(combination)
}

struct PackageDraft {
  kind: PackageType,
  id: String,
  command: String,
  version: String,
  destination: PathBuf,
  package: Value,
  display: Value,
  config: Value,
  save: bool,
  exit_keys: Vec<String>,
}

impl PackageDraft {
  fn from_answers(answers: &[String]) -> CliResult<Self> {
    let value = |index| answers.get(index).map(String::as_str).unwrap_or_default();
    let kind = parse_kind(value(0)).ok_or_else(|| usage("Invalid package type."))?;
    let advanced = answer_yes(value(7));
    let save = advanced && kind == PackageType::Game && answer_yes(value(13));
    let mut config = json!({
      "name": value(1), "command": value(4), "entry": "main",
      "target_fps": if advanced { value(8).parse::<u16>().ok() } else { None },
      "min_width": if advanced { value(9).parse::<u16>().unwrap_or(0) } else { 0 },
      "min_height": if advanced { value(10).parse::<u16>().unwrap_or(0) } else { 0 },
      "truecolor": advanced && answer_yes(value(11)),
    });
    if kind == PackageType::Game {
      let languages: Vec<&str> = if advanced {
        value(14).split(',').map(str::trim).collect()
      } else {
        vec!["en_us"]
      };
      config["detail"] = json!("");
      config["mouse"] = json!(advanced && answer_yes(value(12)));
      config["save_game"] = json!(save);
      config["language"] = json!(languages);
    }
    Ok(Self {
      kind,
      id: value(3).to_owned(),
      command: value(4).to_owned(),
      version: value(5).to_owned(),
      destination: absolute(PathBuf::from(value(16)))?,
      package: json!({
        "mod_id": value(3), "type": kind.as_str(),
        "version": value(5), "version_code": value(6).parse::<u32>().map_err(|_| usage("Invalid version code."))?,
        "manifest_version": [PACKAGE_MANIFEST_VERSION],
        "api_version": HOST_API_RELEASE.to_string()
      }),
      display: json!({ "title": value(1), "description": "TUI Game development package", "author": value(2) }),
      config,
      save,
      exit_keys: if advanced && kind == PackageType::Game {
        exit_binding(value(15)).ok_or_else(|| usage("Invalid exit binding."))?
      } else {
        vec!["esc".into()]
      },
    })
  }

  fn write(&self) -> CliResult {
    let parent = self
      .destination
      .parent()
      .ok_or_else(|| usage("A parent directory is required."))?;
    if self.destination.symlink_metadata().is_ok() {
      return Err(usage("The destination already exists."));
    }
    let stamp = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap_or_default()
      .as_nanos();
    let stage = parent.join(format!(".tg-build-{}-{stamp}", std::process::id()));
    fs::create_dir(&stage).map_err(io_failure)?;
    let stage = StagedPackage(stage);
    let files = self.files()?;
    fs::create_dir(stage.0.join("scripts")).map_err(io_failure)?;
    for (name, contents) in &files {
      write_new(&stage.0.join(name), contents).map_err(io_failure)?;
    }
    PackageService::inspect_development_package(&stage.0, self.kind, "en_us")
      .map_err(|error| (ProcessExitCode::PACKAGE_INVALID, error))?;

    // Reserving the destination atomically prevents overwriting a newly created directory.
    fs::create_dir(&self.destination).map_err(io_failure)?;
    let mut moved = Vec::new();
    let result = (|| {
      fs::create_dir(self.destination.join("scripts"))?;
      // Keep the package unpublished to the scanner until its manifest is present.
      for (name, contents) in &files {
        let output = self.destination.join(name);
        write_new(&output, contents)?;
        moved.push(output);
      }
      Ok(())
    })();
    if let Err(error) = result {
      for path in moved.into_iter().rev() {
        let _ = fs::remove_file(path);
      }
      let _ = fs::remove_dir(self.destination.join("scripts"));
      let _ = fs::remove_dir(&self.destination);
      return Err(io_failure(error));
    }
    Ok(())
  }

  fn files(&self) -> CliResult<Vec<(String, Vec<u8>)>> {
    let mut script = if self.kind == PackageType::Game {
      MAIN.to_owned()
    } else {
      SAVER.to_owned()
    };
    if self.save {
      script.push_str("function SaveGame() return {} end\n");
    }
    let mut files = vec![("scripts/main.lua".into(), script.into_bytes())];
    files.push(("display.json".into(), to_bytes(&self.display)?));
    files.push((
      format!("{}.json", self.kind.as_str()),
      to_bytes(&self.config)?,
    ));
    if self.kind == PackageType::Game {
      files.push((
        "actions.json".into(),
        to_bytes(&json!({
          "exit": { "description": "Exit", "keys": [self.exit_keys], "lock": false, "priority": 0 }
        }))?,
      ));
    }
    files.push(("package.json".into(), to_bytes(&self.package)?));
    Ok(files)
  }
}

struct StagedPackage(PathBuf);

impl Drop for StagedPackage {
  fn drop(&mut self) {
    let _ = fs::remove_dir_all(&self.0);
  }
}

fn write_new(path: &Path, contents: &[u8]) -> io::Result<()> {
  let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
  match file.write_all(contents).and_then(|()| file.sync_all()) {
    Ok(()) => Ok(()),
    Err(error) => {
      drop(file);
      let _ = fs::remove_file(path);
      Err(error)
    }
  }
}

fn to_bytes(value: &Value) -> CliResult<Vec<u8>> {
  serde_json::to_vec_pretty(value)
    .map_err(|error| (ProcessExitCode::GENERAL_FAILURE, error.to_string()))
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::time::Duration;
  use tg_service_layout::Size;
  use tg_service_lua::{LuaService, LuaSessionKind, LuaSessionSpec};

  #[test]
  fn generated_packages_pass_inspection_and_run_their_lifecycle_without_overwriting() {
    let root = std::env::temp_dir().join(format!("tg-build-fixture-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let _root = StagedPackage(root.clone());
    for game in [false, true] {
      let kind = if game { "game" } else { "screensaver" };
      let destination = root.join(format!("example {kind}"));
      let choices = [
        kind,
        "Sample package",
        "Tester",
        "fixture",
        "fixture",
        "1.0.0",
        "1",
        "y",
        "60",
        "16",
        "8",
        "n",
        "n",
        "y",
        "en_us",
        "ctrl+q",
        destination.to_str().unwrap(),
      ]
      .iter()
      .map(|choice| choice.to_string())
      .collect::<Vec<_>>();
      let draft = PackageDraft::from_answers(&choices).unwrap();
      draft.write().unwrap();
      let validation =
        PackageService::inspect_development_package(&destination, draft.kind, "en_us").unwrap();
      assert_eq!(validation.command(), Some("fixture"));
      assert!(draft.write().is_err());
      let mut session = LuaService::new()
        .create_session(LuaSessionSpec {
          package_id: "fixture".into(),
          session_kind: if game {
            LuaSessionKind::Game
          } else {
            LuaSessionKind::Screensaver
          },
          entry_path: destination.join("scripts/main.lua"),
          fixed_delta: Duration::from_secs_f64(1.0 / 60.0),
          base_size: Size {
            width: 16,
            height: 8,
          },
          continue_data: None,
          best_data: None,
          save_game_enabled: game,
          save_best_enabled: false,
        })
        .unwrap();
      session.update().unwrap();
      session.render().unwrap();
      assert!(!session.take_draw_commands().is_empty());
      if game {
        assert!(session.save_game().unwrap().is_some());
      }
    }
  }
}
