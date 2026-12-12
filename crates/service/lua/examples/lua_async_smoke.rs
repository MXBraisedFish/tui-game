//! Exercise asynchronous admission, string IDs, failures, and capacity reuse through public APIs.
//!
//! Run `cargo run -p tg-service-lua --example lua_async_smoke --locked`.
//! Temporary deployment assets and a single background worker require no terminal or devices.

use std::{
  fs,
  path::PathBuf,
  time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tg_service_async::{AsyncRuntime, TaskStatusEvent};
use tg_service_file::FileEvent;
use tg_service_image::{ImageEvent, ImageService};
use tg_service_layout::Size;
use tg_service_lua::{
  LuaEventBroker, LuaEventRoute, LuaHostCommand, LuaRoutableEvent, LuaService, LuaSessionKind,
  LuaSessionSpec, LuaSessionToken, LuaTaskOperation,
};

struct Deployment(PathBuf);

impl Drop for Deployment {
  fn drop(&mut self) {
    let _ = fs::remove_dir_all(&self.0);
  }
}

enum Event {
  File(FileEvent),
  Image(ImageEvent),
  Status,
}

impl From<FileEvent> for Event {
  fn from(event: FileEvent) -> Self {
    Self::File(event)
  }
}

impl From<ImageEvent> for Event {
  fn from(event: ImageEvent) -> Self {
    Self::Image(event)
  }
}

impl From<TaskStatusEvent> for Event {
  fn from(_: TaskStatusEvent) -> Self {
    Self::Status
  }
}

fn main() {
  let nonce = SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .unwrap()
    .as_nanos();
  let root =
    Deployment(std::env::temp_dir().join(format!("tg_lua_async_{}_{nonce}", std::process::id())));
  let assets = root.0.join("assets");
  let scripts = root.0.join("scripts");
  fs::create_dir_all(&assets).unwrap();
  fs::create_dir_all(&scripts).unwrap();
  let system = root.0.join("system");
  fs::create_dir(&system).unwrap();
  let config = system.join("dependencies.json");
  fs::write(&config, "{}").unwrap();
  fs::write(assets.join("input.txt"), "hello").unwrap();
  fs::write(assets.join("broken.txt"), [0xff]).unwrap();
  fs::write(assets.join("remove.txt"), "remove").unwrap();
  fs::write(assets.join("broken.png"), b"\x89PNG\r\n\x1a\n").unwrap();
  image::RgbImage::new(2, 2)
    .save(assets.join("sample.png"))
    .unwrap();
  fs::copy(assets.join("sample.png"), assets.join("vanishing.png")).unwrap();
  fs::copy(assets.join("sample.png"), assets.join("unsupported.gif")).unwrap();
  fs::create_dir(assets.join("folder.png")).unwrap();
  for language in ["zh_cn", "en_us"] {
    let directory = assets.join("language").join(language);
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("ui.json"), r#"{"title":"ready"}"#).unwrap();
  }
  let primary = assets.join("language/zh_cn/ui.json");
  fs::write(&primary, "{").unwrap();
  let entry = scripts.join("main.lua");
  fs::write(
    &entry,
    r#"
    local phase_ok, phase_error = debug.pcall(debug.get_callback_time)
    debug.assert(not phase_ok and string.find(phase_error,"[E_PHASE]",{plain=true}))
    debug.assert(debug.get_memory_limit()==67108864 and debug.get_memory_used()>0 and debug.get_memory_available()>0)
    local pending = {file={}, image={}, i18n={}}
    local files, images, languages = 0, 0, 0
    local failed_files, failed_images, failed_languages = 0, 0, 0
    local expected_image_codes = {}
    local filtered_request
    local submitted = {file=0, image=0, i18n=0}
    local function remember(kind, id)
      submitted[kind] = submitted[kind] + 1
      debug.assert(id == string.format("%s_%03d", kind, submitted[kind]) and not pending[kind][id])
      pending[kind][id] = true
    end
    function Init(ctx)
      debug.assert(debug.get_callback_time_limit()==100 and debug.get_callback_instruction_limit()==1000000)
      debug.assert(debug.get_callback_instructions()>=0 and debug.get_callback_time()>=0)
      debug.assert(file.ANY == "any" and file.ALL == nil)
      debug.assert(not debug.pcall(file.read,"../system/dependencies.json"))
      debug.assert(not debug.pcall(file.write,"../system/dependencies.json","changed"))
      debug.assert(not debug.pcall(file.list_dir,"../system"))
      debug.assert(not debug.pcall(file.remove,"../system/dependencies.json"))
      debug.assert(not debug.pcall(function() return file.read("missing.txt") end))
      debug.assert(not debug.pcall(function() return image.load("missing.png") end))
      for _, path in ipairs({"missing_dir/sample.png", "folder.png", "unsupported.gif"}) do
        debug.assert(not debug.pcall(image.load, path))
      end
      for _, options in ipairs({{block_width=2049}, {block_height=2049},
        {block_width=129,block_height=128}, {scale=0}, {crop_width=0}}) do
        debug.assert(not debug.pcall(image.load, "sample.png", options))
      end
      debug.assert(not debug.pcall(i18n.reload))
      remember("file", file.read("input.txt"))
      remember("file", file.read("input.txt", {binary_mode=true}))
      remember("file", file.write("text.txt", "written"))
      remember("file", file.write("bytes.bin", "a\0b", {binary_mode=true}))
      remember("file", file.create_dir("created"))
      remember("file", file.list_dir(".", {extension=file.ANY}))
      remember("file", file.remove("remove.txt"))
      remember("file", file.read("broken.txt", {encoding="utf-8"}))
      remember("file",file.read("input.txt"))

      local broken = image.load("broken.png")
      remember("image", broken)
      expected_image_codes[broken] = 422
      for i = 1, 3 do remember("image", image.load("sample.png")) end
      remember("image",image.load("sample.png"))
      remember("i18n", i18n.create({language_code="zh_cn", callback_language_code="en_us"}))
      debug.assert(not debug.pcall(i18n.create) and not debug.pcall(i18n.reload))
    end
    function HandleEvent(e)
      local source = e.type == "error" and e.data.type or e.type
      local id = e.type == "error" and e.data.id or e.data.request_id
      debug.assert(type(id) == "string" and pending[source][id])
      pending[source][id] = nil
      debug.assert(e.data.ok == nil and e.data.error == nil)
      if e.type == "error" then
        local fields = 0
        for _ in pairs(e.data) do fields = fields + 1 end
        debug.assert(fields == 4 and type(e.data.code) == "number")
        if source == "file" then
          debug.assert(e.data.code == 422)
          debug.assert(e.data.message == "resource content could not be decoded or parsed")
          failed_files = failed_files + 1
        elseif source == "image" then
          debug.assert(e.data.code == expected_image_codes[id])
          failed_images = failed_images + 1
        elseif source == "i18n" then
          debug.assert(e.data.code == 422)
          failed_languages = failed_languages + 1
          if failed_languages == 1 then
            remember("i18n", i18n.create({language_code="zh_cn", callback_language_code="en_us"}))
          else
            debug.assert(i18n.get_value("ui", "title") == "ready")
            remember("i18n", i18n.reload({language_code="zh_cn", callback_language_code="en_us"}))
          end
        end
      end
      if source == "file" then
        if e.type == "file" then debug.assert(e.data.tip == nil) end
        if id == filtered_request then
          debug.assert(e.type == "file" and e.data.kind == "list_dir" and #e.data.entries > 0)
          for _, entry in ipairs(e.data.entries) do
            debug.assert(entry.file_type == "txt" and entry.extension == nil)
          end
        end
        files = files + 1
        if files == 1 then
          filtered_request = file.list_dir(".", {extension="TXT"})
          remember("file", filtered_request)
          remember("file",file.read("input.txt"))
        end
      elseif source == "image" then
        if e.type == "image" then
          debug.assert(e.data.kind == nil and type(e.data.output) == "string")
        end
        images = images + 1
        local added, code
        if images == 1 then
          added, code = image.load("sample.png", {crop_x=2}), 422
        elseif images == 2 then
          added, code = image.load("sample.png", {scale=10000}), 413
        elseif images == 3 then
          added, code = image.load("vanishing.png"), 404
        end
        if added then
          remember("image", added)
          expected_image_codes[added] = code
        end
      elseif e.type == "i18n" then
        debug.assert(i18n.get_value("ui", "title") == "ready")
        languages = languages + 1
        if e.data.kind == "created" then remember("i18n", i18n.reload({language_code="zh_cn", callback_language_code="en_us"})) end
      end
    end
    function SaveGame()
      return {files=files, images=images, languages=languages,
        failed_files=failed_files, failed_images=failed_images, failed_languages=failed_languages}
    end
    function Update(dt) end
    function UpdateFrame(dt, alpha) end
    function Render() end
  "#,
  )
  .unwrap();
  let runtime = AsyncRuntime::<Event>::with_worker_count(1);
  let mut session = LuaService::new()
    .create_session_with_api(
      LuaSessionSpec {
        package_id: "async_smoke".into(),
        session_kind: LuaSessionKind::Game,
        entry_path: entry,
        fixed_delta: Duration::from_secs_f64(1.0 / 60.0),
        base_size: Size {
          width: 80,
          height: 24,
        },
        continue_data: None,
        best_data: None,
        save_game_enabled: true,
        save_best_enabled: false,
      },
      tg_service_lua::LuaApiConfig {
        debug_enabled: true,
        admission: Some(runtime.admission()),
        ..Default::default()
      },
    )
    .unwrap();

  assert_eq!(fs::read_to_string(config).unwrap(), "{}");
  let images = ImageService::new(None);
  let mut broker = LuaEventBroker::new();
  let token = LuaSessionToken {
    kind: LuaSessionKind::Game,
    generation: 1,
  };
  broker.synchronize_sessions(Some(token), None);
  let deadline = Instant::now() + Duration::from_secs(10);
  let mut completed = 0;
  let expected_completions = 23;
  while completed < expected_completions && Instant::now() < deadline {
    for command in session.take_host_commands() {
      let mut file = None;
      let mut image = None;
      let (lease, operation) = match command {
        LuaHostCommand::FileRequest {
          assets_root: _,
          reservation: Some(lease),
          request_id,
          task,
          operation,
          virtual_path,
        } => (
          {
            file = Some(task);
            lease
          },
          LuaTaskOperation::File {
            request_id,
            kind: operation,
            virtual_path,
          },
        ),
        LuaHostCommand::I18nRequest {
          reservation: Some(lease),
          request_id,
          task,
          kind,
          language_code,
          callback_language_code,
        } => {
          let content = if matches!(request_id, 1 | 3) {
            "{"
          } else {
            r#"{"title":"ready"}"#
          };
          fs::write(&primary, content).unwrap();
          (
            {
              file = Some(task);
              lease
            },
            LuaTaskOperation::I18n {
              request_id,
              kind,
              language_code,
              callback_language_code,
            },
          )
        }
        LuaHostCommand::ImageRequest {
          reservation: Some(lease),
          request_id,
          params,
        } => {
          if std::path::Path::new(&params.image_path).ends_with("vanishing.png") {
            fs::remove_file(&params.image_path).unwrap();
          }
          (
            {
              image = Some(images.conversion_job(params));
              lease
            },
            LuaTaskOperation::ImageConvert { request_id },
          )
        }
        _ => panic!("unexpected host command"),
      };
      broker
        .register_task(lease.id(), token, operation, LuaEventRoute::HandleEvent)
        .unwrap();
      if let Some(job) = file {
        runtime.submit_reserved(lease, job)
      } else {
        runtime.submit_reserved(lease, image.unwrap())
      }
    }
    for event in runtime.poll_events() {
      let event = match &event {
        Event::File(event) => LuaRoutableEvent::File(event),
        Event::Image(event) => LuaRoutableEvent::Image(event),
        Event::Status => continue,
      };
      broker.route_service_event(1, event).unwrap();
    }
    for delivery in broker.drain_frame(token.kind) {
      session.dispatch_event(&delivery).unwrap();
      completed += 1;
    }
    if completed < expected_completions {
      std::thread::sleep(Duration::from_millis(5));
    }
  }
  assert_eq!(
    completed, expected_completions,
    "every admitted request must receive a terminal event"
  );
  let saved = session.save_game().unwrap().unwrap();
  assert_eq!(saved["files"], 11);
  assert_eq!(saved["images"], 8);
  assert_eq!(saved["languages"], 2);
  assert_eq!(saved["failed_languages"], 2);
  assert_eq!(saved["failed_files"], 1);
  assert_eq!(saved["failed_images"], 4);
  assert_eq!(
    fs::read_to_string(assets.join("text.txt")).unwrap(),
    "written"
  );
  assert_eq!(fs::read(assets.join("bytes.bin")).unwrap(), b"a\0b");
  assert!(assets.join("created").is_dir());
  assert!(!assets.join("remove.txt").exists());
  assert!(!assets.join("rejected.txt").exists());
  session.stop();
  drop(runtime);

  // An exception after reservation must release the lease before the host sees any work.
  let runtime = AsyncRuntime::<Event>::new();
  let entry = scripts.join("aborted.lua");
  fs::write(&entry,r#"
    function Init() file.write("aborted.txt","never committed") debug.assert(false,{message="after reservation"}) end
    function Update() end
    function UpdateFrame() end
    function HandleEvent() end
    function Render() end
  "#).unwrap();
  let result = LuaService::new().create_session_with_api(
    LuaSessionSpec {
      package_id: "abort_smoke".into(),
      session_kind: LuaSessionKind::Game,
      entry_path: entry,
      fixed_delta: Duration::from_secs_f64(1.0 / 60.0),
      base_size: Size {
        width: 80,
        height: 24,
      },
      continue_data: None,
      best_data: None,
      save_game_enabled: false,
      save_best_enabled: false,
    },
    tg_service_lua::LuaApiConfig {
      admission: Some(runtime.admission()),
      ..Default::default()
    },
  );
  assert!(result.err().unwrap().message.contains("after reservation"));
  assert!(!assets.join("aborted.txt").exists());
  let admission = runtime.admission();
  let reserved = admission.reserve(tg_service_async::BYTE_LIMIT).unwrap();
  broker.synchronize_sessions(None, None);
  assert!(
    broker
      .register_task(
        reserved.id(),
        token,
        LuaTaskOperation::ImageConvert { request_id: 1 },
        LuaEventRoute::HandleEvent
      )
      .is_err()
  );
  drop(reserved);
  assert!(admission.reserve(tg_service_async::BYTE_LIMIT).is_ok());
  assert!(runtime.poll_events().is_empty());
  drop(runtime);
  println!(
    "Lua async ok: string IDs, admission errors, shared quotas, terminal failures and capacity reuse"
  );
}
