//! Api support for the lua service.

mod args;
mod libraries;
pub(crate) use libraries::ShaderWorkBudget;
pub use libraries::{CompiledCellShader, NativeEffectPass, NativePattern, ShaderCellFilter};
pub(crate) use libraries::{process_effect_buffer, push_host_command};
pub(crate) mod readonly;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use mlua::{Lua, Table};

use super::LuaSessionKind;
use super::object_pool::WeakLuaObjectPool;
use super::{
  LuaAsyncErrorEvent, LuaAsyncErrorSource, LuaI18nEvent, LuaI18nEventKind, LuaImageEvent,
};
use crate::LuaFileOperation;
use tg_core_random::RandomGeneratorId;
use tg_core_style::TextColor;
use tg_service_file::FileTask;
use tg_service_image::ImageConvertParams;
use tg_service_layout::Size;
use tg_service_render::BorderStyle;
use tg_service_text_layout::DrawTextParams;
use tg_service_widget::SliceId;

/// The script callback phase currently using the host API.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LuaCallPhase {
  /// The loading stage of the operation.
  Loading,
  /// The init stage of the operation.
  Init,
  /// The event stage of the operation.
  Event,
  /// The update stage of the operation.
  Update,
  /// The update frame stage of the operation.
  UpdateFrame,
  /// The render stage of the operation.
  Render,
  /// The deferred shader replay stage.
  Effect,
  /// The save game stage of the operation.
  SaveGame,
  /// The save best stage of the operation.
  SaveBest,
  /// The idle stage of the operation.
  Idle,
}

const MAX_DEBUG_LOG_ENTRIES: usize = 100;
const MAX_DEBUG_LOG_BYTES: usize = 64 * 1024;

#[derive(Debug)]
pub(crate) struct DebugLogBuffer {
  window_start: Instant,
  window_count: usize,
  entries: Vec<LuaHostCommand>,
  bytes: usize,
  dropped: usize,
  last_notice: Option<Instant>,
}

impl DebugLogBuffer {
  pub(crate) fn new() -> Self {
    Self {
      window_start: Instant::now(),
      window_count: 0,
      entries: Vec::new(),
      bytes: 0,
      dropped: 0,
      last_notice: None,
    }
  }

  fn push(&mut self, command: LuaHostCommand, bytes: usize) {
    if self.window_start.elapsed() >= std::time::Duration::from_secs(1) {
      self.window_start = Instant::now();
      self.window_count = 0;
    }
    if self.window_count >= MAX_DEBUG_LOG_ENTRIES
      || self.entries.len() >= MAX_DEBUG_LOG_ENTRIES
      || self.bytes.saturating_add(bytes) > MAX_DEBUG_LOG_BYTES
    {
      self.dropped = self.dropped.saturating_add(1);
    } else {
      self.entries.push(command);
      self.bytes += bytes;
      self.window_count += 1;
    }
  }

  pub(crate) fn drain_into(&mut self, commands: &mut Vec<LuaHostCommand>) {
    commands.append(&mut self.entries);
    self.bytes = 0;
    if self.dropped > 0
      && self
        .last_notice
        .is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(1))
    {
      self.last_notice = Some(Instant::now());
      let dropped = std::mem::take(&mut self.dropped);
      commands.push(LuaHostCommand::Log {
        level: "warn".to_string(),
        message: format!("suppressed {dropped} Lua debug log messages due to rate limiting"),
      });
    }
  }
}

const MAX_CALLBACK_DEBUG_TIME: std::time::Duration = std::time::Duration::from_millis(10);

#[derive(Debug)]
pub(crate) struct CallbackClock {
  started: Instant,
  excluded: std::cell::Cell<std::time::Duration>,
  operation: std::cell::Cell<Option<Instant>>,
}

impl CallbackClock {
  pub(crate) fn new() -> Self {
    Self {
      started: Instant::now(),
      excluded: std::cell::Cell::default(),
      operation: std::cell::Cell::default(),
    }
  }

  pub(crate) fn wall_elapsed(&self) -> std::time::Duration {
    self.started.elapsed()
  }

  pub(crate) fn charged_elapsed(&self) -> std::time::Duration {
    let current = self
      .operation
      .get()
      .map_or(std::time::Duration::ZERO, |start| start.elapsed());
    self
      .wall_elapsed()
      .saturating_sub((self.excluded.get() + current).min(MAX_CALLBACK_DEBUG_TIME))
  }
}

fn debug_host_operation<T>(state: &SharedApiState, operation: impl FnOnce() -> T) -> T {
  let clock = state
    .borrow()
    .active
    .as_ref()
    .map(|(clock, _, _)| clock.clone());
  let Some(clock) = clock else {
    return operation();
  };
  struct Guard(Rc<CallbackClock>);
  impl Drop for Guard {
    fn drop(&mut self) {
      if let Some(start) = self.0.operation.take() {
        self
          .0
          .excluded
          .set((self.0.excluded.get() + start.elapsed()).min(MAX_CALLBACK_DEBUG_TIME));
      }
    }
  }
  let _guard = if clock.operation.get().is_none() {
    clock.operation.set(Some(Instant::now()));
    Some(Guard(clock))
  } else {
    None
  };
  operation()
}

/// Provenance for the key bindings of the current game.
///
/// # Fields
///
/// * `player` - Explicitly saved player bindings, including empty lists for unbound actions.
/// * `locked` - Actions whose package declaration prevents player changes.
#[derive(Clone, Debug, Default)]
pub struct LuaKeyboardProvenance {
  /// Explicitly saved player bindings, including empty lists for unbound actions.
  pub player: HashMap<String, Vec<Vec<String>>>,
  /// Actions whose package declaration prevents player changes.
  pub locked: std::collections::HashSet<String>,
}

/// Package-scoped paths, capabilities, bindings, and initial data for API construction.
///
/// # Fields
///
/// * `debug_enabled` - The debug enabled.
/// * `key_actions` - The key actions indexed by their declared keys.
/// * `key_default_actions` - The key default actions indexed by their declared keys.
/// * `keyboard` - The saved player and lock provenance for game actions.
/// * `language_code` - The registered language code.
/// * `missing_i18n_template` - The missing i18n template.
/// * `input_method` - The shared platform input-method service.
/// * `clipboard` - The shared system clipboard.
#[derive(Clone, Debug)]
pub struct LuaApiConfig {
  /// Optional package target inherited by the session.
  pub package_target_fps: Option<u16>,
  /// Player frame limit at session initialization.
  pub player_fps_limit: Option<u16>,
  /// Optional host scheduler capability.
  pub admission: Option<tg_service_async::Admission>,
  /// The debug enabled.
  pub debug_enabled: bool,
  /// The key actions indexed by their declared keys.
  pub key_actions: HashMap<String, Vec<Vec<String>>>,
  /// The key default actions indexed by their declared keys.
  pub key_default_actions: HashMap<String, Vec<Vec<String>>>,
  /// The saved player and lock provenance for game actions.
  pub keyboard: LuaKeyboardProvenance,
  /// The registered language code.
  pub language_code: String,
  /// The missing i18n template.
  pub missing_i18n_template: String,
  /// The shared platform input-method service, when supplied by the application.
  pub input_method: Option<Rc<RefCell<tg_service_input_method::InputMethodService>>>,
  /// The shared system clipboard, when supplied by the application.
  pub clipboard: Option<Rc<RefCell<tg_service_clipboard::ClipboardService>>>,
}

impl Default for LuaApiConfig {
  fn default() -> Self {
    Self {
      package_target_fps: None,
      player_fps_limit: None,
      admission: None,
      input_method: None,
      clipboard: None,
      debug_enabled: false,
      key_actions: HashMap::new(),
      key_default_actions: HashMap::new(),
      keyboard: LuaKeyboardProvenance::default(),
      language_code: "en_us".to_string(),
      missing_i18n_template: "[Missing i18n Key: {value:missing_key}]".to_string(),
    }
  }
}

/// The service access and configuration supplied while constructing a Lua host API.
///
/// # Fields
///
/// * `package_id` - The stable source, type, and name of the package.
/// * `session_kind` - The session kind.
/// * `scripts_root` - The scripts root.
/// * `assets_root` - The assets root.
/// * `debug_enabled` - The debug enabled.
/// * `base_size` - The base size.
/// * `key_actions` - The key actions indexed by their declared keys.
/// * `key_default_actions` - The key default actions indexed by their declared keys.
/// * `keyboard` - The saved player and lock provenance for game actions.
/// * `language_code` - The registered language code.
/// * `missing_i18n_template` - The missing i18n template.
/// * `input_method` - The shared platform input-method service.
/// * `clipboard` - The shared system clipboard.
#[derive(Clone, Debug)]
pub struct LuaApiContext {
  /// Optional host scheduler capability.
  pub admission: Option<tg_service_async::Admission>,
  /// Effective VM memory ceiling.
  pub memory_limit: usize,
  /// The stable source, type, and name of the package.
  pub package_id: String,
  /// The session kind.
  pub session_kind: LuaSessionKind,
  /// The scripts root.
  pub scripts_root: PathBuf,
  /// The assets root.
  pub assets_root: PathBuf,
  /// The debug enabled.
  pub debug_enabled: bool,
  /// The base size.
  pub base_size: Size,
  /// The key actions indexed by their declared keys.
  pub key_actions: HashMap<String, Vec<Vec<String>>>,
  /// The key default actions indexed by their declared keys.
  pub key_default_actions: HashMap<String, Vec<Vec<String>>>,
  /// The saved player and lock provenance for game actions.
  pub keyboard: LuaKeyboardProvenance,
  /// The registered language code.
  pub language_code: String,
  /// The missing i18n template.
  pub missing_i18n_template: String,
  /// The shared platform input-method service, when supplied by the application.
  pub input_method: Option<Rc<RefCell<tg_service_input_method::InputMethodService>>>,
  /// The shared system clipboard, when supplied by the application.
  pub clipboard: Option<Rc<RefCell<tg_service_clipboard::ClipboardService>>>,
}

/// A session-owned base, slice, or scroll-box drawing destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LuaDrawTarget {
  /// The base setting for Lua draw target.
  Base,
  /// The slice setting for Lua draw target.
  Slice(SliceId),
}

/// One styled text run inside a batched `draw.grid` command.
#[derive(Clone, Debug)]
pub struct LuaGridRun {
  /// Horizontal offset relative to the grid origin.
  pub dx: i32,
  /// Vertical offset relative to the grid origin.
  pub dy: i32,
  /// Run text payload.
  pub text: String,
  /// Resolved cell style for this run.
  pub style: tg_core_style::TextStyle,
}

/// A structured drawing request collected during a script callback.
#[derive(Clone, Debug)]
pub enum LuaDrawCommand {
  /// Apply a captured shader after drawing its target surface.
  Effect(crate::LuaEffectRequest),
  /// Apply an L1 declarative native shader pass in Rust without Lua per-cell callbacks.
  NativeEffect {
    /// Whether this shader targets a single slice or the final composed canvas.
    scope: crate::LuaEffectScope,
    /// Target surface when `scope == Slice`.
    target: LuaDrawTarget,
    /// Signed horizontal origin in cells.
    x: i32,
    /// Signed vertical origin in cells.
    y: i32,
    /// Effect region width in cells.
    width: u16,
    /// Effect region height in cells.
    height: u16,
    /// Declarative native shader pass parameters.
    pass: NativeEffectPass,
  },
  /// Apply an L2 compiled loop-free register bytecode shader in Rust.
  CompiledShader {
    /// Whether this shader targets a single slice or the final composed canvas.
    scope: crate::LuaEffectScope,
    /// Target surface when `scope == Slice`.
    target: LuaDrawTarget,
    /// Signed horizontal origin in cells.
    x: i32,
    /// Signed vertical origin in cells.
    y: i32,
    /// Effect region width in cells.
    width: u16,
    /// Effect region height in cells.
    height: u16,
    /// Cell filter predicate.
    filter: ShaderCellFilter,
    /// Shared compiled bytecode shader.
    shader: Rc<CompiledCellShader>,
    /// Bound uniform float slots for this frame.
    uniforms: [f32; 16],
  },
  /// Draw a batched grid of styled runs in a single command.
  Grid {
    /// The owning base or slice destination.
    target: LuaDrawTarget,
    /// Base horizontal coordinate in terminal cells.
    x: i32,
    /// Base vertical coordinate in terminal cells.
    y: i32,
    /// Ordered styled text runs relative to `(x, y)`.
    runs: Vec<LuaGridRun>,
  },
  /// Draw a session-owned table in its parent surface.
  Table {
    /// The table identity within the current session.
    id: u64,
    /// The owning base or slice destination.
    target: LuaDrawTarget,
    /// The signed local column.
    x: i32,
    /// The signed local row.
    y: i32,
  },
  /// Render a session-owned single-row progress bar in its parent surface.
  Progressbar {
    /// The pool-local progress bar identity.
    id: u64,
    /// The owning base or slice destination.
    target: LuaDrawTarget,
    /// The original signed column.
    x: i32,
    /// The original signed row.
    y: i32,
  },
  /// Place an embedded layer component or a user slice within its parent.
  Surface {
    /// The canvas identity of the content surface.
    id: SliceId,
    /// The owning parent surface.
    target: LuaDrawTarget,
    /// The signed local column.
    x: i32,
    /// The signed local row.
    y: i32,
    /// The frame-local submission identity, used for last-placement semantics.
    sequence: u64,
  },
  /// Render a session-owned link inside its parent surface.
  Link {
    /// The pool-local link identity.
    id: u64,
    /// The owning base or slice.
    target: LuaDrawTarget,
    /// The signed local column.
    x: i32,
    /// The signed local row.
    y: i32,
  },
  /// Render a session-owned editable input in its parent surface.
  Input {
    /// The pool-local input identity.
    id: u64,
    /// The owning base or slice surface.
    target: LuaDrawTarget,
    /// The original signed column.
    x: i32,
    /// The original signed row.
    y: i32,
  },
  /// Register a session-owned transparent pointer region for this frame.
  Hitbox {
    /// The session-owned base or slice destination.
    target: LuaDrawTarget,
    /// The pool-local hitbox identity.
    id: u64,
    /// The signed target-surface column.
    x: i32,
    /// The signed target-surface row.
    y: i32,
  },
  /// The text setting for Lua draw command.
  Text {
    /// The object or resource affected by the operation.
    target: LuaDrawTarget,
    /// The horizontal coordinate in terminal cells.
    x: i32,
    /// The vertical coordinate in terminal cells.
    y: i32,
    /// The formatting or rendering parameters.
    params: DrawTextParams,
  },
  /// The fill rect setting for Lua draw command.
  FillRect {
    /// The object or resource affected by the operation.
    target: LuaDrawTarget,
    /// The horizontal coordinate in terminal cells.
    x: i32,
    /// The vertical coordinate in terminal cells.
    y: i32,
    /// The width in terminal columns.
    width: u16,
    /// The height in terminal rows.
    height: u16,
    /// The fill char.
    fill_char: Option<String>,
    /// The foreground color override, or `None` to inherit the default.
    fg: Option<TextColor>,
    /// The background color override, or `None` to inherit the default.
    bg: Option<TextColor>,
  },
  /// The stroke rect setting for Lua draw command.
  StrokeRect {
    /// The object or resource affected by the operation.
    target: LuaDrawTarget,
    /// The horizontal coordinate in terminal cells.
    x: i32,
    /// The vertical coordinate in terminal cells.
    y: i32,
    /// The width in terminal columns.
    width: u16,
    /// The height in terminal rows.
    height: u16,
    /// The border.
    border: BorderStyle,
    /// The foreground color override, or `None` to inherit the default.
    fg: Option<TextColor>,
    /// The background color override, or `None` to inherit the default.
    bg: Option<TextColor>,
  },
  /// The erase rect setting for Lua draw command.
  EraseRect {
    /// The object or resource affected by the operation.
    target: LuaDrawTarget,
    /// The horizontal coordinate in terminal cells.
    x: i32,
    /// The vertical coordinate in terminal cells.
    y: i32,
    /// The width in terminal columns.
    width: u16,
    /// The height in terminal rows.
    height: u16,
  },
}

/// A script request to the host for actions outside immediate drawing.
#[derive(Clone, Debug)]
pub enum LuaHostCommand {
  /// Open a validated link and optionally copy its resolved target.
  OpenLink {
    /// The deployment asset root belonging to the script package.
    assets_root: PathBuf,
    /// The original asset-relative path or HTTP/HTTPS URL.
    target: String,
    /// Whether to copy the URL or resolved absolute file/directory path.
    copy: bool,
  },
  /// The log setting for Lua host command.
  Log {
    /// The level.
    level: String,
    /// The diagnostic or display message.
    message: String,
  },
  /// The print setting for Lua host command.
  Print {
    /// The diagnostic or display message.
    message: String,
    /// The title.
    title: Option<String>,
    /// Whether the printed log header includes time.
    time: bool,
    /// The level.
    level: Option<String>,
    /// Whether the printed log header includes its source category.
    type_head: bool,
  },
  /// The ignored setting for Lua host command.
  Ignored {
    /// The method.
    method: &'static str,
    /// The reason.
    reason: &'static str,
  },
  /// The exit game setting for Lua host command.
  ExitGame,
  /// A request to save game.
  SaveGame,
  /// A request to save best.
  SaveBest,
  /// The skip actions setting for Lua host command.
  SkipActions,
  /// Close action or key input after the current callback without reentering Lua.
  InputRejected { actions: bool, keys: bool },
  /// A request to clear actions.
  ClearActions,
  /// The file request setting for Lua host command.
  FileRequest {
    /// Canonical package assets used to revalidate deferred work.
    assets_root: PathBuf,
    /// Capacity held until ownership is registered.
    reservation: Option<tg_service_async::Reservation>,
    /// The identifier of the request.
    request_id: u64,
    /// The task.
    task: FileTask,
    /// The operation to execute within the boundary.
    operation: LuaFileOperation,
    /// The filesystem path for virtual.
    virtual_path: String,
  },
  /// The i18n request setting for Lua host command.
  I18nRequest {
    /// Capacity held until ownership is registered.
    reservation: Option<tg_service_async::Reservation>,
    /// The identifier of the request.
    request_id: u64,
    /// The task.
    task: FileTask,
    /// The Lua i18n event kind carried by this Lua host command.
    kind: LuaI18nEventKind,
    /// The registered language code.
    language_code: String,
    /// The callback language code.
    callback_language_code: String,
  },
  /// The image request setting for Lua host command.
  ImageRequest {
    /// Capacity held until ownership is registered.
    reservation: Option<tg_service_async::Reservation>,
    /// The identifier of the request.
    request_id: u64,
    /// The formatting or rendering parameters.
    params: ImageConvertParams,
  },
  /// The draw setting for Lua host command.
  Draw(LuaDrawCommand),
}

/// Session-local API queues, callback registrations, and owned object access.
///
/// # Fields
///
/// * `context` - The state and services needed for the operation.
/// * `objects` - The session or page object pool.
/// * `phase` - The Lua call phase carried by this Lua api state.
/// * `commands` - The ordered commands retained by this owner.
/// * `draw_command_count` - The draw command count.
/// * `draw_text_bytes` - The draw text measured in bytes.
/// * `loader_stack` - The ordered loader stack retained by this owner.
/// * `loader_source_bytes` - The loader source measured in bytes.
/// * `next_file_request_id` - The identifier of the next file request.
/// * `next_i18n_request_id` - The identifier of the next i18n request.
/// * `next_image_request_id` - The identifier of the next image request.
/// * `pending_file_request_ids` - File requests awaiting their result events.
/// * `pending_image_request_ids` - The pending image request ids.
/// * `i18n` - The service resolving localized text.
/// * `direct_random_id` - The identifier of the direct random.
/// * `ignored_methods` - The ignored methods.
/// * `fatal_budget_exceeded` - The fatal budget exceeded.
/// * `fatal_api_error` - The fatal api error.
/// * `debug_logs` - The bounded host diagnostics buffer.
/// * `protected_call_accounting` - Whether to charge for protected-call wrappers.
#[derive(Debug)]
pub(crate) struct LuaApiState {
  pub frame_rate: crate::frame::FrameRate,
  /// The state and services needed for the operation.
  pub context: LuaApiContext,
  /// The session or page object pool.
  pub objects: WeakLuaObjectPool,
  /// The Lua call phase carried by this Lua api state.
  pub phase: LuaCallPhase,
  /// The ordered commands retained by this owner.
  pub commands: Vec<LuaHostCommand>,
  /// The draw command count.
  pub draw_command_count: usize,
  /// The draw text measured in bytes.
  pub draw_text_bytes: usize,
  /// The immutable cells from this session's most recently completed rendering frame.
  pub completed_frame: Option<Rc<tg_service_canvas::CellFrameSnapshot>>,
  /// Mapping from Lua draw targets to the unified layer IDs captured in `completed_frame`.
  pub completed_frame_layers: HashMap<LuaDrawTarget, tg_service_canvas::LayerId>,
  /// The ordered loader stack retained by this owner.
  pub loader_stack: Vec<PathBuf>,
  /// The loader source measured in bytes.
  pub loader_source_bytes: usize,
  /// The identifier of the next file request.
  pub next_file_request_id: u64,
  /// The identifier of the next i18n request.
  pub next_i18n_request_id: u64,
  /// The identifier of the next image request.
  pub next_image_request_id: u64,
  /// File requests awaiting their result events.
  pub pending_file_request_ids: HashSet<u64>,
  /// The pending image request ids.
  pub pending_image_request_ids: HashSet<u64>,
  /// The service resolving localized text.
  pub i18n: LuaI18nState,
  /// Session-local subscriptions, delivery records, and closing releases.
  pub input: super::input::LuaInputState,
  /// The identifier of the direct random.
  pub direct_random_id: Option<RandomGeneratorId>,
  /// The ignored methods.
  pub ignored_methods: HashSet<&'static str>,
  /// The fatal budget exceeded.
  pub last_clipboard: Option<Instant>,
  pub last_link: Option<Instant>,
  pub fatal_budget_exceeded: bool,
  pub active: Option<(
    Rc<CallbackClock>,
    crate::LuaExecutionBudget,
    Rc<std::cell::Cell<u64>>,
  )>,
  pub frame_stats: crate::LuaFrameStats,
  /// The fatal api error.
  pub fatal_api_error: bool,
  /// Debug diagnostics owned separately from game commands and VM allocations.
  pub debug_logs: DebugLogBuffer,
  /// Whether the protected-call Rust wrappers count toward the development time budget.
  pub protected_call_accounting: bool,
}

/// Package translations and the active runtime language exposed to one Lua session.
///
/// # Fields
///
/// * `created` - The created.
/// * `loading` - The loading.
/// * `language_code` - The registered language code.
/// * `callback_language_code` - The callback language code.
/// * `namespaces` - The namespaces indexed by their declared keys.
#[derive(Debug, Default)]
pub(crate) struct LuaI18nState {
  /// The created.
  pub created: bool,
  /// The loading.
  pub loading: bool,
  /// The registered language code.
  pub language_code: Option<String>,
  /// The callback language code.
  pub callback_language_code: Option<String>,
  /// The namespaces indexed by their declared keys.
  pub namespaces: HashMap<String, HashMap<String, String>>,
}

/// Shared interior-mutable access to one session API state.
pub(crate) type SharedApiState = Rc<RefCell<LuaApiState>>;

/// Build the session's isolated Lua environment and install its allowed host libraries.
///
/// # Arguments
///
/// * `lua` - The Lua VM in which values and callbacks are created.
/// * `context` - The state and services needed for the operation.
/// * `objects` - The session or page object pool.
///
/// # Errors
///
/// Propagate Lua errors while creating the isolated environment, installing libraries, or
/// configuring its read-only tables.
pub(crate) fn build_environment(
  lua: &Lua,
  context: LuaApiContext,
  objects: WeakLuaObjectPool,
) -> mlua::Result<(Table, SharedApiState)> {
  let state = Rc::new(RefCell::new(LuaApiState {
    context,
    objects,
    frame_rate: Default::default(),
    phase: LuaCallPhase::Loading,
    commands: Vec::new(),
    draw_command_count: 0,
    draw_text_bytes: 0,
    completed_frame: None,
    completed_frame_layers: HashMap::new(),
    loader_stack: Vec::new(),
    loader_source_bytes: 0,
    next_file_request_id: 1,
    next_i18n_request_id: 1,
    next_image_request_id: 1,
    pending_file_request_ids: HashSet::new(),
    pending_image_request_ids: HashSet::new(),
    i18n: LuaI18nState::default(),
    input: super::input::LuaInputState::default(),
    direct_random_id: None,
    ignored_methods: HashSet::new(),
    active: None,
    frame_stats: Default::default(),
    last_clipboard: None,
    last_link: None,
    fatal_budget_exceeded: false,
    fatal_api_error: false,
    debug_logs: DebugLogBuffer::new(),
    protected_call_accounting: true,
  }));
  let environment = lua.create_table()?;
  libraries::install(lua, &environment, state.clone())?;
  Ok((environment, state))
}

/// Apply a completed package translation request to the matching session context.
pub(crate) fn apply_i18n_event(state: &SharedApiState, event: &LuaI18nEvent) {
  let mut state = state.borrow_mut();
  state.i18n.loading = false;
  state.i18n.created = true;
  state.i18n.language_code = Some(event.language_code.clone());
  state.i18n.callback_language_code = Some(event.callback_language_code.clone());
  if let Some(namespaces) = &event.namespaces {
    state.i18n.namespaces = namespaces.clone();
  }
}

/// Settle a failed request before delivering its error to the script.
pub(crate) fn apply_error_event(state: &SharedApiState, event: &LuaAsyncErrorEvent) {
  let mut state = state.borrow_mut();
  match event.source {
    LuaAsyncErrorSource::File => {
      state.pending_file_request_ids.remove(&event.request_id);
    }
    LuaAsyncErrorSource::Image => {
      state.pending_image_request_ids.remove(&event.request_id);
    }
    LuaAsyncErrorSource::I18n => {
      state.i18n.loading = false;
      if event.i18n_kind == Some(LuaI18nEventKind::Created) {
        state.i18n.created = false;
      }
    }
  }
}

/// Release the file request's reserved capacity before its result callback runs.
pub(crate) fn apply_file_event(state: &SharedApiState, event: &crate::LuaFileEvent) {
  state
    .borrow_mut()
    .pending_file_request_ids
    .remove(&event.request_id);
}

/// Apply a completed image request to the matching session context.
pub(crate) fn apply_image_event(state: &SharedApiState, event: &LuaImageEvent) {
  state
    .borrow_mut()
    .pending_image_request_ids
    .remove(&event.request_id);
}
