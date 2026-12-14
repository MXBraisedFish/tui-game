use std::{fs, path::PathBuf, time::Duration};
use tg_service_layout::{LayoutService, Size};
use tg_service_lua::*;
fn main() {
  let root = PathBuf::from(std::env::args_os().nth(1).unwrap())
    .canonicalize()
    .unwrap();
  let mut packages = tg_service_package::PackageService::new();
  let mut log = tg_service_log::LogService::new();
  packages.scan_all(&root, &mut log, "zh_cn", "missing {key}");
  println!(
    "games={} savers={}",
    packages.games().len(),
    packages.screensavers().len()
  );
  for dir in ["game", "screensaver"] {
    let folder = root.join("data/mod").join(dir);
    if !folder.exists() {
      continue;
    }
    let game = dir == "game";
    let dirs: Vec<_> = fs::read_dir(folder)
      .unwrap()
      .map(|f| f.unwrap().path())
      .collect();
    let list = if game {
      packages.games()
    } else {
      packages.screensavers()
    };
    assert_eq!(list.len(), dirs.len());
    for p in &list {
      packages.validate_for_launch(p).unwrap();
    }
    for p in dirs.iter().take(3) {
      let id = p.file_name().unwrap().to_string_lossy().to_string();
      let lab = id == "qa_lab";
      let mut saved = None;
      for run in 0..=usize::from(lab) {
        let mut s = LuaService::new()
          .create_session(LuaSessionSpec {
            package_id: id.clone(),
            session_kind: if game {
              LuaSessionKind::Game
            } else {
              LuaSessionKind::Screensaver
            },
            entry_path: p.join("scripts/main.lua"),
            fixed_delta: Duration::from_secs_f64(1. / 60.),
            base_size: Size {
              width: 104,
              height: 104,
            },
            continue_data: saved.take(),
            best_data: None,
            save_game_enabled: lab,
            save_best_enabled: false,
          })
          .unwrap();
        let mut layout = LayoutService::new();
        layout.resize_physical(104, 104);
        let mut canvas = tg_service_canvas::CanvasService::new();
        let mut render = tg_service_render::RenderService::new();
        let actions = if lab && run == 0 {
          "init advance store rate rate rate rate rate batch pass pass grid grid effectsize mode mode mode mode effectsize effectsize"
        } else {
          "init"
        };
        for (seq, a) in actions.split_whitespace().enumerate() {
          if seq > 0 {
            s.handle_event(&LuaRuntimeEvent {
              sequence: seq as _,
              frame: 1,
              data: LuaEventData::Action {
                action: a.into(),
                state: LuaActionState::Pressed,
              },
            })
            .unwrap();
          }
          s.update().unwrap();
          s.update_frame(Duration::from_millis(16), 0.).unwrap();
          s.render().unwrap();
          canvas.begin_frame(&layout);
          s.with_objects_mut(|o| {
            o.ui_mut().begin_render();
            o.ui().prepare_canvas(&mut canvas, &layout);
          })
          .unwrap();
          s.replay_draw_commands(&mut render, &mut canvas).unwrap();
        }
        if lab {
          saved = s.save_game().unwrap();
          assert_eq!(saved.as_ref().unwrap()["level"], 2);
        }
        println!("{id} pass {run}");
      }
    }
  }
  for name in ["screenshot", "recording"] {
    let dir = root.join("data/cache").join(name);
    if !dir.exists() {
      continue;
    }
    let entries = tg_service_recording::media::scan(&dir, || false).unwrap();
    for file in &entries {
      let path = &file.path;
      if name == "screenshot" {
        assert!(tg_service_screenshot::ScreenshotService::read_json(path).is_some());
      } else {
        assert!(
          tg_service_recording::load_recording_playback(path).is_some(),
          "{path:?}"
        );
      }
    }
    println!("{name} {} ok", entries.len());
  }
}
