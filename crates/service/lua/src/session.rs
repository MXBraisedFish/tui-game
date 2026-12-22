//! One Lua VM and its loading, callback execution, coroutine cleanup, and owned objects.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use mlua::chunk::ChunkMode;
use mlua::{
  Function, HookTriggers, IntoLuaMulti, Lua, LuaOptions, MultiValue, RegistryKey, StdLib, Table,
  Value, VmState,
};
use serde_json::{Map as JsonMap, Number as JsonNumber, Value as JsonValue};

use tg_core_version::HOST_API_VERSION;
use tg_service_layout::Size;

use super::api::{
  self, LuaApiConfig, LuaApiContext, LuaCallPhase, LuaDrawCommand, LuaHostCommand, SharedApiState,
};
use super::events::{LuaEventCallbackId, LuaEventDelivery, LuaEventRoute, LuaRuntimeEvent};
use super::object_pool::{SharedLuaObjectPool, shared_lua_object_pool};
use super::policy::{LuaBudgetKind, LuaExecutionBudget, LuaPolicy};

const REQUIRED_CALLBACKS: &[&str] = &["Init", "HandleEvent", "Update", "UpdateFrame", "Render"];
const MAX_NATIVE_SHADER_CELL_VISITS: u64 = 65_536;
const MAX_NATIVE_SHADER_PASSES: u32 = 256;

/// The game or screensaver role of an isolated Lua VM.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LuaSessionKind {
  /// The game setting for Lua session kind.
  Game,
  /// The screensaver setting for Lua session kind.
  Screensaver,
}

impl LuaSessionKind {
  /// Return the stable string key for this Lua session kind.
  pub fn as_str(self) -> &'static str {
    match self {
      Self::Game => "game",
      Self::Screensaver => "screensaver",
    }
  }
}

impl fmt::Display for LuaSessionKind {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(self.as_str())
  }
}

/// The loaded, running, stopped, or faulted state of a Lua VM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LuaSessionState {
  /// The operation is loading.
  Loading,
  /// The operation is running.
  Running,
  /// The operation is faulted.
  Faulted,
  /// The operation is stopped.
  Stopped,
}

/// The script loading or callback stage that produced a session failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LuaErrorStage {
  /// The validate policy failure condition.
  ValidatePolicy,
  /// The read source failure condition.
  ReadSource,
  /// The create vm failure condition.
  CreateVm,
  /// The build sandbox failure condition.
  BuildSandbox,
  /// The execute entry failure condition.
  ExecuteEntry,
  /// The discover callbacks failure condition.
  DiscoverCallbacks,
  /// The callback failure condition.
  Callback,
  /// The execution limit failure condition.
  ExecutionLimit,
  /// The memory limit failure condition.
  MemoryLimit,
  /// The continue data validation failure condition.
  ContinueDataValidation,
  /// The best data validation failure condition.
  BestDataValidation,
  /// The save validation failure condition.
  SaveValidation,
  /// The event callback failure condition.
  EventCallback,
  /// The event queue failure condition.
  EventQueue,
}

/// Package entry, callback names, and initial data defining a new Lua session.
///
/// # Fields
///
/// * `package_id` - The stable source, type, and name of the package.
/// * `session_kind` - The session kind.
/// * `entry_path` - The filesystem path for entry.
/// * `fixed_delta` - The fixed delta.
/// * `base_size` - The base size.
/// * `continue_data` - The continue data.
/// * `best_data` - The best data.
/// * `save_game_enabled` - The save game enabled.
/// * `save_best_enabled` - The save best enabled.
#[derive(Clone, Debug)]
pub struct LuaSessionSpec {
  /// The stable source, type, and name of the package.
  pub package_id: String,
  /// The session kind.
  pub session_kind: LuaSessionKind,
  /// The filesystem path for entry.
  pub entry_path: PathBuf,
  /// The fixed delta.
  pub fixed_delta: Duration,
  /// The base size.
  pub base_size: Size,
  /// The continue data.
  pub continue_data: Option<JsonValue>,
  /// The best data.
  pub best_data: Option<JsonValue>,
  /// The save game enabled.
  pub save_game_enabled: bool,
  /// The save best enabled.
  pub save_best_enabled: bool,
}

/// Failures reported by Lua session operations.
///
/// # Fields
///
/// * `package_id` - The stable source, type, and name of the package.
/// * `session_kind` - The session kind.
/// * `stage` - The Lua error stage carried by this Lua session error.
/// * `callback` - The callback.
/// * `message` - The diagnostic or display message.
/// * `diagnostic_commands` - The ordered diagnostic commands retained by this owner.
#[derive(Clone, Debug)]
pub struct LuaSessionError {
  /// The stable source, type, and name of the package.
  pub package_id: String,
  /// The session kind.
  pub session_kind: LuaSessionKind,
  /// The Lua error stage carried by this Lua session error.
  pub stage: LuaErrorStage,
  /// The callback.
  pub callback: Option<&'static str>,
  /// The diagnostic or display message.
  pub message: String,

  /// The ordered diagnostic commands retained by this owner.
  pub diagnostic_commands: Vec<LuaHostCommand>,
}

impl fmt::Display for LuaSessionError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(
      f,
      "Lua {} session '{}' failed during {:?}",
      self.session_kind, self.package_id, self.stage
    )?;
    if let Some(callback) = self.callback {
      write!(f, " ({callback})")?;
    }
    write!(f, ": {}", self.message)
  }
}

impl std::error::Error for LuaSessionError {}

/// Execution time and instruction counters retained from supervised Lua callbacks.
///
/// # Fields
///
/// * `instructions` - The instructions.
/// * `elapsed` - The elapsed represented as a duration.
/// * `memory_bytes` - The memory measured in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LuaExecutionStats {
  /// The instructions.
  pub instructions: u64,
  /// The elapsed represented as a duration.
  pub elapsed: Duration,
  /// The memory measured in bytes.
  pub memory_bytes: usize,
}

/// The time, instruction, memory, or command limit reported by session supervision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LuaExecutionLimitKind {
  /// The time setting for Lua execution limit kind.
  Time,
  /// The instructions setting for Lua execution limit kind.
  Instructions,
}

impl LuaExecutionLimitKind {
  fn as_str(self) -> &'static str {
    match self {
      Self::Time => "time",
      Self::Instructions => "instructions",
    }
  }
}

#[derive(Clone, Copy, Debug)]
struct SlowCallbackWarning {
  last_logged: Instant,
  suppressed: u64,
}

struct LuaCallbacks {
  init: RegistryKey,
  handle_event: RegistryKey,
  update: RegistryKey,
  update_frame: RegistryKey,
  render: RegistryKey,
  save_game: Option<RegistryKey>,
  save_best: Option<RegistryKey>,
}

/// The one-shot or persistent lifetime of a registered session callback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LuaCallbackLifetime {
  /// The once setting for Lua callback lifetime.
  Once,
  /// The until terminal setting for Lua callback lifetime.
  UntilTerminal,
}

struct LuaRegisteredCallback {
  key: RegistryKey,
  lifetime: LuaCallbackLifetime,
}

/// One isolated Lua VM with bounded callbacks and its own host-managed objects.
pub struct LuaSession {
  callbacks: LuaCallbacks,
  #[cfg(test)]
  environment: RegistryKey,
  lua: Lua,
  policy: LuaPolicy,
  package_id: String,
  session_kind: LuaSessionKind,
  entry_path: PathBuf,
  fixed_delta: Duration,
  base_size: Size,
  state: LuaSessionState,
  last_stats: LuaExecutionStats,
  objects: SharedLuaObjectPool,
  event_callbacks: HashMap<LuaEventCallbackId, LuaRegisteredCallback>,
  #[cfg(test)]
  next_event_callback_id: u64,
  api_state: SharedApiState,
  slow_callback_warnings: HashMap<(&'static str, Option<&'static str>), SlowCallbackWarning>,
  event_diagnostic: Option<(&'static str, Duration)>,
}

impl LuaSession {
  /// Read and initialize the package entry in a new isolated Lua VM.
  ///
  /// # Errors
  ///
  /// Return a session error for invalid session state, callback failures, invalid script data, or
  /// execution/memory budget exhaustion.
  pub(super) fn load(spec: LuaSessionSpec, policy: LuaPolicy) -> Result<Self, LuaSessionError> {
    Self::load_with_api(spec, policy, LuaApiConfig::default())
  }

  /// Load the package entry into an isolated session and install the supplied host API.
  ///
  /// # Arguments
  ///
  /// * `spec` - The spec.
  /// * `policy` - The policy.
  /// * `api_config` - The api config.
  ///
  /// # Errors
  ///
  /// Return a session error for an invalid policy or entry, failed Lua initialization, script
  /// load errors, or failed initialization callbacks.
  pub(super) fn load_with_api(
    spec: LuaSessionSpec,
    policy: LuaPolicy,
    api_config: LuaApiConfig,
  ) -> Result<Self, LuaSessionError> {
    policy
      .validate()
      .map_err(|error| session_error(&spec, LuaErrorStage::ValidatePolicy, None, error))?;
    validate_continue_data(&spec, &policy)?;
    validate_best_data(&spec, &policy)?;
    let source = read_source(&spec, &policy)?;
    let lua = Lua::new_with(StdLib::TABLE, LuaOptions::default())
      .map_err(|error| session_error(&spec, LuaErrorStage::CreateVm, None, error))?;
    lua
      .set_memory_limit(policy.memory_limit(spec.session_kind))
      .map_err(|error| session_error(&spec, LuaErrorStage::MemoryLimit, None, error))?;

    let scripts_root = spec
      .entry_path
      .ancestors()
      .find(|path| {
        path
          .file_name()
          .is_some_and(|name| name.eq_ignore_ascii_case("scripts"))
      })
      .unwrap_or_else(|| spec.entry_path.parent().unwrap_or(Path::new(".")))
      .to_path_buf();
    let assets_root = scripts_root
      .parent()
      .unwrap_or_else(|| Path::new("."))
      .join("assets");
    let objects = shared_lua_object_pool();
    let (environment, api_state) = api::build_environment(
      &lua,
      LuaApiContext {
        admission: api_config.admission,
        memory_limit: policy.memory_limit(spec.session_kind),
        package_id: spec.package_id.clone(),
        session_kind: spec.session_kind,
        scripts_root,
        assets_root,
        input_method: api_config.input_method,
        clipboard: api_config.clipboard,
        debug_enabled: api_config.debug_enabled,
        base_size: spec.base_size,
        key_actions: api_config.key_actions,
        key_default_actions: api_config.key_default_actions,
        keyboard: api_config.keyboard,
        language_code: api_config.language_code,
        missing_i18n_template: api_config.missing_i18n_template,
      },
      Rc::downgrade(&objects),
    )
    .map_err(|error| session_error(&spec, LuaErrorStage::BuildSandbox, None, error))?;
    api_state
      .borrow_mut()
      .frame_rate
      .configure(api_config.package_target_fps, api_config.player_fps_limit);
    let entry_function = lua
      .load(source)
      .set_name(spec.entry_path.to_string_lossy())
      .set_mode(ChunkMode::Text)
      .set_environment(environment.clone())
      .into_function()
      .map_err(|error| session_error(&spec, LuaErrorStage::ExecuteEntry, None, error))?;
    let (_, load_stats) = run_with_budget(
      &lua,
      entry_function,
      (),
      policy.budget(LuaBudgetKind::Load),
      policy.hook_interval,
      &api_state,
    )
    .map_err(|failure| execution_error(&spec, LuaErrorStage::ExecuteEntry, None, failure))?;

    let callbacks = discover_callbacks(&lua, &environment, &spec)?;
    #[cfg(test)]
    let environment_key = lua
      .create_registry_value(environment)
      .map_err(|error| session_error(&spec, LuaErrorStage::BuildSandbox, None, error))?;

    let mut session = Self {
      callbacks,
      #[cfg(test)]
      environment: environment_key,
      lua,
      policy,
      package_id: spec.package_id,
      session_kind: spec.session_kind,
      entry_path: spec.entry_path,
      fixed_delta: spec.fixed_delta,
      base_size: spec.base_size,
      state: LuaSessionState::Loading,
      last_stats: LuaExecutionStats::default(),
      objects,
      event_callbacks: HashMap::new(),
      #[cfg(test)]
      next_event_callback_id: 1,
      api_state,
      slow_callback_warnings: HashMap::new(),
      event_diagnostic: None,
    };
    let load_budget = session.policy.budget(LuaBudgetKind::Load);
    session.record_slow_callback("Load", load_budget, load_stats);
    let context = session.context_table(spec.continue_data.as_ref(), spec.best_data.as_ref())?;
    if let Err(mut error) = session.invoke_required(
      Callback::Init,
      context,
      LuaBudgetKind::Init,
      LuaErrorStage::Callback,
    ) {
      error.diagnostic_commands = session.take_pending_diagnostic_commands();
      return Err(error);
    }
    session.state = LuaSessionState::Running;
    Ok(session)
  }

  /// Return the current package id.
  pub fn package_id(&self) -> &str {
    &self.package_id
  }

  /// Return the current session kind.
  pub fn session_kind(&self) -> LuaSessionKind {
    self.session_kind
  }

  /// Return the state for the addressed object.
  pub fn state(&self) -> LuaSessionState {
    self.state
  }

  /// Return the current entry path.
  pub fn entry_path(&self) -> &std::path::Path {
    &self.entry_path
  }

  /// Return the current base size.
  pub fn base_size(&self) -> Size {
    self.base_size
  }

  /// Update the base dimensions exposed to subsequent script drawing callbacks.
  pub fn set_base_size(&mut self, size: Size) {
    self.base_size = size;
    self.api_state.borrow_mut().context.base_size = size;
  }

  /// Attach the host API configuration used by subsequent session callbacks.
  ///
  /// # Arguments
  ///
  /// * `debug_enabled` - The debug enabled.
  /// * `key_actions` - The action labels used to format key hints.
  /// * `key_default_actions` - The key default actions.
  pub fn configure_api(
    &mut self,
    debug_enabled: bool,
    key_actions: HashMap<String, Vec<Vec<String>>>,
    key_default_actions: HashMap<String, Vec<Vec<String>>>,
  ) {
    let mut state = self.api_state.borrow_mut();
    state.context.debug_enabled = debug_enabled;
    if !debug_enabled {
      state.protected_call_accounting = true;
    }
    state.context.key_actions = key_actions;
    state.context.key_default_actions = key_default_actions;
    state.context.keyboard = Default::default();
  }

  pub(crate) fn replace_keyboard_bindings(
    &self,
    effective: HashMap<String, Vec<Vec<String>>>,
    defaults: HashMap<String, Vec<Vec<String>>>,
    provenance: crate::LuaKeyboardProvenance,
  ) {
    let mut state = self.api_state.borrow_mut();
    state.context.key_actions = effective;
    state.context.key_default_actions = defaults;
    state.context.keyboard = provenance;
  }

  /// Return the execution statistics retained from the most recent callback.
  pub fn last_stats(&self) -> LuaExecutionStats {
    self.last_stats
  }
  /// Return and reset the preceding frame's samples.
  pub fn take_frame_stats(&self) -> crate::LuaFrameStats {
    std::mem::take(&mut self.api_state.borrow_mut().frame_stats)
  }

  /// Return the Lua VM's currently reported memory usage in bytes.
  pub fn memory_used(&self) -> usize {
    self.lua.used_memory()
  }

  /// Report whether the session owns a host object pool.
  pub fn has_objects(&self) -> bool {
    self.objects.borrow().is_some()
  }

  /// Read the session-owned object pool through the supplied callback when it exists.
  pub fn with_objects<R>(&self, operation: impl FnOnce(&super::LuaObjectPool) -> R) -> Option<R> {
    let objects = self.objects.borrow();
    Some(operation(objects.as_ref()?))
  }

  /// Mutate the session-owned object pool through the supplied callback when it exists.
  pub fn with_objects_mut<R>(
    &self,
    operation: impl FnOnce(&mut super::LuaObjectPool) -> R,
  ) -> Option<R> {
    let mut objects = self.objects.borrow_mut();
    Some(operation(objects.as_mut()?))
  }

  /// Invoke the script HandleEvent callback under the session execution budget.
  ///
  /// # Errors
  ///
  /// Return a session error for invalid session state, callback failures, invalid script data, or
  /// execution/memory budget exhaustion.
  pub fn handle_event(&mut self, event: &LuaRuntimeEvent) -> Result<(), LuaSessionError> {
    let event_type = event.data.event_type();
    let conversion_started = Instant::now();
    let event = match self.event_table(event, LuaErrorStage::Callback, "HandleEvent") {
      Ok(event) => event,
      Err(error) => {
        self.mark_faulted();
        return Err(error);
      }
    };
    self.event_diagnostic = Some((event_type, conversion_started.elapsed()));
    let result = self.invoke_hot(Callback::HandleEvent, event, LuaBudgetKind::HandleEvent);
    self.event_diagnostic = None;
    result
  }

  /// Deliver one owned event to its callback or HandleEvent under the session budget.
  ///
  /// # Errors
  ///
  /// Return a session error for invalid session state, callback failures, invalid script data, or
  /// execution/memory budget exhaustion.
  pub fn dispatch_event(&mut self, delivery: &LuaEventDelivery) -> Result<(), LuaSessionError> {
    let is_mouse = matches!(delivery.event.data, super::LuaEventData::Mouse { .. });
    let is_keyboard = matches!(
      delivery.event.data,
      super::LuaEventData::Action { .. }
        | super::LuaEventData::Key { .. }
        | super::LuaEventData::Input { .. }
    );
    if self.session_kind != LuaSessionKind::Game && (is_mouse || is_keyboard) {
      return Ok(());
    }
    if is_mouse || (is_keyboard && delivery.route != LuaEventRoute::InputRelease) {
      if is_keyboard
        && self
          .with_objects(|objects| objects.input_is_focused())
          .unwrap_or(false)
      {
        return Ok(());
      }
      let mut api = self.api_state.borrow_mut();
      if let LuaEventRoute::Input { generation } = delivery.route
        && generation != api.input.generation(&delivery.event.data)
      {
        return Ok(());
      }
      if !api.input.accept(&delivery.event.data) {
        return Ok(());
      }
    }
    if let super::LuaEventData::HitArea(event) = &delivery.event.data
      && !self
        .with_objects(|objects| objects.hitboxes.contains_key(&event.id))
        .unwrap_or(false)
    {
      return Ok(());
    }
    if let super::LuaEventData::TextInput(event) = &delivery.event.data
      && !self
        .with_objects(|objects| objects.inputs.contains_key(&event.id))
        .unwrap_or(false)
    {
      return Ok(());
    }
    if let super::LuaEventData::ScrollBox(event) = &delivery.event.data
      && (self.session_kind != LuaSessionKind::Game
        || !self
          .with_objects(|objects| objects.scrollboxes.contains_key(&event.id))
          .unwrap_or(false))
    {
      return Ok(());
    }
    if let super::LuaEventData::Markdown(event) = &delivery.event.data {
      if self.session_kind != LuaSessionKind::Game
        || !self
          .with_objects(|objects| objects.markdowns.contains_key(&event.id))
          .unwrap_or(false)
      {
        return Ok(());
      }
      if event.scroll_offset.is_none() && tg_service_widget::is_valid_link_target(&event.href) {
        let mut api = self.api_state.borrow_mut();
        let assets_root = api.context.assets_root.clone();
        api::push_host_command(
          &mut api,
          api::LuaHostCommand::OpenLink {
            assets_root,
            target: event.href.clone(),
            copy: false,
          },
        );
      }
    }
    if let super::LuaEventData::Hyperlink(event) = &delivery.event.data {
      if self.session_kind != LuaSessionKind::Game {
        return Ok(());
      }
      let Some(copy) = self
        .with_objects(|objects| objects.links.get(&event.id).map(|binding| binding.copy))
        .flatten()
      else {
        return Ok(());
      };
      if event.simulated {
        return self.handle_event(&delivery.event);
      }
      let mut api = self.api_state.borrow_mut();
      let assets_root = api.context.assets_root.clone();
      api::push_host_command(
        &mut api,
        api::LuaHostCommand::OpenLink {
          assets_root,
          target: event.link.clone(),
          copy,
        },
      );
    }
    if let super::LuaEventData::Timer(event) = &delivery.event.data
      && let Some(revision) = event.revision
    {
      let current = self
        .with_objects(|objects| {
          let id = tg_service_time::ScheduledTimerId(event.id);
          objects.timers.contains_key(&id)
            && tg_service_time::TimeService::new()
              .scheduled_timer_info(&objects.runtime().time, id)
              .is_some_and(|info| info.revision == revision)
        })
        .unwrap_or(false);
      return if current {
        self.handle_event(&delivery.event)
      } else {
        Ok(())
      };
    }
    if let super::LuaEventData::Error(event) = &delivery.event.data {
      api::apply_error_event(&self.api_state, event);
    }
    if let super::LuaEventData::File(event) = &delivery.event.data {
      api::apply_file_event(&self.api_state, event);
    }
    if let super::LuaEventData::I18n(event) = &delivery.event.data {
      api::apply_i18n_event(&self.api_state, event);
    }
    if let super::LuaEventData::Image(event) = &delivery.event.data {
      api::apply_image_event(&self.api_state, event);
    }
    match delivery.route {
      LuaEventRoute::HandleEvent | LuaEventRoute::Input { .. } | LuaEventRoute::InputRelease => {
        self.handle_event(&delivery.event)
      }
      LuaEventRoute::Callback(callback) => self.invoke_event_callback(callback, &delivery.event),
    }
  }

  /// Return the active subscription generation, or `None` when this input is not accepted.
  ///
  /// Check this before enqueueing so callbacks cannot retroactively enable a previously
  /// rejected press and disabled subscriptions do not consume the session queue budget.
  pub fn input_generation(&self, data: &super::LuaEventData) -> Option<u64> {
    if self.session_kind != LuaSessionKind::Game || self.state != LuaSessionState::Running {
      return None;
    }
    let api = self.api_state.borrow();
    if !matches!(data, super::LuaEventData::Mouse { .. })
      && self
        .with_objects(|objects| objects.input_is_focused())
        .unwrap_or(false)
    {
      return None;
    }
    let enabled = match data {
      super::LuaEventData::Action { .. } => api.input.actions,
      super::LuaEventData::Key { .. } => api.input.keys,
      super::LuaEventData::Input { .. } => api.input.text,
      super::LuaEventData::Mouse { .. } => api.input.mouse,
      _ => false,
    };
    enabled.then(|| api.input.generation(data))
  }

  /// Report whether the live game asks the application to restrict input methods.
  pub fn input_method_locked(&self) -> bool {
    self.state != LuaSessionState::Running
      || (!self
        .with_objects(|objects| objects.input_is_focused())
        .unwrap_or(false)
        && self.api_state.borrow().input.ime_locked)
  }

  /// Close delivered input without changing subscriptions and return balanced releases.
  pub fn close_input(&mut self, actions: bool, keys: bool) -> Vec<super::LuaEventData> {
    self.api_state.borrow_mut().input.close(actions, keys);
    self.take_input_releases()
  }

  /// Forget input on terminal focus loss or overlay takeover under the session's policy.
  ///
  /// Pending releases from other ownership changes are preserved when focus releases are disabled.
  pub fn focus_lost_input(&mut self) -> Vec<super::LuaEventData> {
    self.with_objects_mut(|objects| objects.deactivate_inputs());
    self.api_state.borrow_mut().input.focus_lost();
    self.take_input_releases()
  }

  /// Drain releases created by a subscription change after the callback returns.
  pub fn take_input_releases(&mut self) -> Vec<super::LuaEventData> {
    self.api_state.borrow_mut().input.take_releases()
  }

  /// Associate a callback with a session-local event or request identifier.
  ///
  /// # Errors
  ///
  /// Return a session error when the callback cannot be registered under the session policy or VM
  /// state.
  #[cfg(test)]
  pub(crate) fn register_event_callback(
    &mut self,
    function: Function,
    lifetime: LuaCallbackLifetime,
  ) -> Result<LuaEventCallbackId, LuaSessionError> {
    let id = LuaEventCallbackId(self.next_event_callback_id);
    self.next_event_callback_id = self.next_event_callback_id.saturating_add(1);
    let key = self
      .lua
      .create_registry_value(function)
      .map_err(|error| self.error(LuaErrorStage::EventCallback, Some("EventCallback"), error))?;
    self
      .event_callbacks
      .insert(id, LuaRegisteredCallback { key, lifetime });
    Ok(id)
  }

  /// Remove a session-local event callback and report whether it existed.
  pub(crate) fn unregister_event_callback(&mut self, id: LuaEventCallbackId) -> bool {
    let Some(callback) = self.event_callbacks.remove(&id) else {
      return false;
    };
    self.lua.remove_registry_value(callback.key).is_ok()
  }

  /// Invoke the script fixed-update callback under its configured execution budget.
  ///
  /// # Errors
  ///
  /// Return a session error for invalid session state, callback failures, invalid script data, or
  /// execution/memory budget exhaustion.
  pub fn update(&mut self) -> Result<(), LuaSessionError> {
    self.invoke_hot(
      Callback::Update,
      self.fixed_delta.as_secs_f64(),
      LuaBudgetKind::Update,
    )
  }

  /// Invoke the script's frame-update callback under its configured execution budget.
  ///
  /// # Errors
  ///
  /// Return a session error for an invalid callback state, a Lua callback failure, or an exceeded
  /// execution budget.
  pub fn update_frame(&mut self, real_delta: Duration, alpha: f64) -> Result<(), LuaSessionError> {
    self.with_objects_mut(|objects| {
      objects.table_clock = objects.table_clock.saturating_add(real_delta);
    });
    self.invoke_hot(
      Callback::UpdateFrame,
      (real_delta.as_secs_f64(), alpha.clamp(0.0, 1.0)),
      LuaBudgetKind::UpdateFrame,
    )
  }

  /// Invoke the script Render callback and collect bounded draw commands for the frame.
  ///
  /// # Errors
  ///
  /// Return a session error for invalid session state, callback failures, invalid script data, or
  /// execution/memory budget exhaustion.
  pub fn render(&mut self) -> Result<(), LuaSessionError> {
    self.with_objects_mut(|objects| {
      objects.surface_placements.clear();
      objects.surface_sequence = 0;
    });
    self.invoke_hot(Callback::Render, (), LuaBudgetKind::Render)
  }

  /// Replay collected drawings and deferred cell shaders into a prepared canvas.
  ///
  /// Prepare the canvas from this session's object pool before calling this method. Slice
  /// shaders run before parent composition; canvas shaders run after all developer surfaces.
  /// Shader callbacks share one render execution budget and may call the session's other APIs.
  ///
  /// # Errors
  ///
  /// Fault the session for invalid state, shader failures, malformed cell output, or exhausted
  /// instruction, time, or memory budgets. Release all session-owned objects on failure.
  pub fn replay_draw_commands(
    &mut self,
    render: &mut tg_service_render::RenderService,
    canvas: &mut tg_service_canvas::CanvasService,
  ) -> Result<(), LuaSessionError> {
    if self.state != LuaSessionState::Running {
      return Err(self.error(
        LuaErrorStage::Callback,
        Some("Effect"),
        format!("session is {:?}", self.state),
      ));
    }
    let group = self
      .with_objects(|objects| objects.ui.layer_group())
      .unwrap_or(tg_service_canvas::LayerGroupId::DEFAULT_SESSION);
    let commands = self.take_draw_commands();
    let has_effects = commands
      .iter()
      .any(|command| matches!(command, LuaDrawCommand::Effect(_)));
    if !has_effects {
      let primary_only = canvas.is_primary_only(group);
      if !primary_only {
        canvas.begin_cell_source_tracking(group);
      }
      let result = self
        .with_objects_mut(|objects| objects.replay_draw_commands(render, canvas, commands))
        .unwrap_or_else(|| {
          Err(mlua::Error::RuntimeError(
            "session object pool is unavailable".into(),
          ))
        })
        .map_err(|error| self.error(LuaErrorStage::Callback, Some("Effect"), error));
      if result.is_ok() {
        if primary_only && canvas.is_primary_only(group) {
          let layers = self
            .with_objects(|pool| pool.snapshot_target_layers())
            .unwrap_or_default();
          let mut state = self.api_state.borrow_mut();
          state.completed_frame = canvas.snapshot_primary_only(group).map(Rc::new);
          state.completed_frame_layers = layers;
        } else {
          self.record_completed_frame(canvas, group);
        }
      }
      return result;
    }
    canvas.begin_cell_source_tracking(group);
    let steps = self
      .with_objects_mut(|objects| objects.prepare_draw_commands(canvas, commands))
      .ok_or_else(|| {
        self.error(
          LuaErrorStage::Callback,
          Some("Effect"),
          "session object pool is unavailable",
        )
      })?;
    let objects = self.objects.clone();
    let budget = self.policy.budget(LuaBudgetKind::Render);
    let native_deadline = Instant::now() + budget.hard_duration;
    let mut steps = steps;
    self.api_state.borrow_mut().phase = LuaCallPhase::Effect;
    let outcome = self.lua.scope(|scope| {
      enum PendingCanvasEffect {
        Lua(crate::LuaEffectRequest),
        Rust(crate::object_pool::RustEffectStep),
      }
      let function = scope.create_function_mut(|lua, ()| {
        let mut skipped = 0;
        let mut native_budget = crate::api::ShaderWorkBudget::new(
          native_deadline,
          MAX_NATIVE_SHADER_CELL_VISITS,
          MAX_NATIVE_SHADER_PASSES,
        );
        let mut canvas_effects: Vec<PendingCanvasEffect> = Vec::new();
        for step in steps.drain(..) {
          match step {
            crate::object_pool::ReplayStep::Effect(request) => {
              if skipped > 0 {
                continue;
              }
              if request.effect.scope == crate::LuaEffectScope::Canvas {
                canvas_effects.push(PendingCanvasEffect::Lua(request));
              } else {
                let target_layer = objects
                  .borrow()
                  .as_ref()
                  .and_then(|pool| pool.resolve_target_layer(request.target));
                if let Some(layer) = target_layer {
                  if canvas.layer_descendants(layer).is_empty() {
                    if let Some((buffer, offset)) = canvas.cell_effect_buffer(layer) {
                      let changes = api::process_effect_buffer(lua, &request, buffer, offset)?;
                      canvas.project_cell_changes(&changes, false);
                    }
                  } else if let Some(mut subtree) =
                    tg_service_render_pipeline::FrameCompositor::new()
                      .compose_layer_subtree(canvas, layer)
                  {
                    let offset = canvas.layer_source_origin(layer).unwrap_or((0, 0));
                    let changes = api::process_effect_buffer(lua, &request, &mut subtree, offset)?;
                    canvas.apply_subtree_cell_changes(layer, &changes);
                  }
                }
              }
            }
            crate::object_pool::ReplayStep::RustEffect(rust_effect) => {
              if skipped > 0 {
                continue;
              }
              if rust_effect.scope() == crate::LuaEffectScope::Canvas {
                canvas_effects.push(PendingCanvasEffect::Rust(rust_effect));
              } else if let Some(pool) = objects.borrow_mut().as_mut() {
                pool
                  .apply_rust_slice_effect(canvas, &rust_effect, &mut native_budget)
                  .map_err(mlua::Error::RuntimeError)?;
              }
            }
            other => {
              let mut objects = objects.borrow_mut();
              let pool = objects.as_mut().ok_or_else(|| {
                mlua::Error::RuntimeError("session object pool is unavailable".into())
              })?;
              pool.replay_step(render, canvas, other, &mut skipped);
            }
          }
        }
        if !canvas_effects.is_empty() {
          let mut buffer =
            tg_service_render_pipeline::FrameCompositor::new().compose_group(canvas, group);
          for effect in canvas_effects {
            match effect {
              PendingCanvasEffect::Lua(request) => {
                let changes = api::process_effect_buffer(lua, &request, &mut buffer, (0, 0))?;
                canvas.project_cell_changes(&changes, true);
              }
              PendingCanvasEffect::Rust(rust_effect) => {
                rust_effect
                  .apply_to_buffer_with_budget(&mut buffer, (0, 0), &mut native_budget, None)
                  .map_err(mlua::Error::RuntimeError)?;
              }
            }
          }
          canvas.set_group_composed_override(group, buffer);
        }
        Ok(())
      })?;
      Ok(run_with_budget(
        &self.lua,
        function,
        (),
        budget,
        self.policy.hook_interval,
        &self.api_state,
      ))
    });
    steps.clear();
    self.with_objects_mut(|pool| pool.recycle_steps(steps));
    self.api_state.borrow_mut().phase = LuaCallPhase::Idle;
    let result = match outcome {
      Ok(Ok((_, stats))) => {
        self.last_stats = stats;
        self.record_slow_callback("Effect", budget, stats);
        Ok(())
      }
      Ok(Err(failure)) => Err(self.execution_error(LuaErrorStage::Callback, "Effect", failure)),
      Err(error) => Err(self.error(LuaErrorStage::Callback, Some("Effect"), error)),
    };
    if result.is_err() {
      self.mark_faulted();
    } else {
      self.with_objects_mut(|pool| pool.finish_pointer_frame());
      self.record_completed_frame(canvas, group);
    }
    result
  }

  fn record_completed_frame(
    &self,
    canvas: &mut tg_service_canvas::CanvasService,
    group: tg_service_canvas::LayerGroupId,
  ) {
    let buffer = canvas
      .take_group_composed_override(group)
      .unwrap_or_else(|| {
        tg_service_render_pipeline::FrameCompositor::new().compose_group(canvas, group)
      });
    let snapshot = canvas.snapshot_cells(group, &buffer);
    let layers = self
      .with_objects(|pool| pool.snapshot_target_layers())
      .unwrap_or_default();
    {
      let mut state = self.api_state.borrow_mut();
      state.completed_frame = Some(Rc::new(snapshot));
      state.completed_frame_layers = layers;
    }
    canvas.set_group_composed_override(group, buffer);
  }

  /// Update the player limit used by this session's frame queries.
  pub fn set_player_fps_limit(&self, limit: Option<u16>) {
    self.api_state.borrow_mut().frame_rate.player = limit;
  }

  /// Return the theoretical upper limit for this session's frames.
  pub fn effective_fps_limit(&self) -> Option<u16> {
    self.api_state.borrow().frame_rate.effective_limit()
  }

  /// Record a frame only after its composition and presentation succeed.
  pub fn record_presented_frame(&self, now: Instant) {
    self.api_state.borrow_mut().frame_rate.record(now);
  }

  /// Clear samples on a presentation ownership change.
  pub fn reset_frame_samples(&self) {
    self.api_state.borrow_mut().frame_rate.reset_samples();
  }

  /// Drain host commands produced by the session callbacks.
  pub fn take_host_commands(&mut self) -> Vec<LuaHostCommand> {
    let mut state = self.api_state.borrow_mut();
    let mut commands = state
      .commands
      .extract_if(.., |cmd| !matches!(cmd, LuaHostCommand::Draw(_)))
      .collect();
    state.debug_logs.drain_into(&mut commands);
    commands
  }

  fn take_pending_diagnostic_commands(&mut self) -> Vec<LuaHostCommand> {
    let mut state = self.api_state.borrow_mut();
    let mut commands: Vec<_> = std::mem::take(&mut state.commands)
      .into_iter()
      .filter(|command| {
        matches!(
          command,
          LuaHostCommand::Log { .. }
            | LuaHostCommand::Print { .. }
            | LuaHostCommand::Ignored { .. }
        )
      })
      .collect();
    state.debug_logs.drain_into(&mut commands);
    commands
  }

  /// Drain the structured drawing commands produced for the current frame.
  pub fn take_draw_commands(&mut self) -> Vec<LuaDrawCommand> {
    let mut state = self.api_state.borrow_mut();
    let draw = state
      .commands
      .extract_if(.., |command| matches!(command, LuaHostCommand::Draw(_)))
      .map(|command| match command {
        LuaHostCommand::Draw(draw) => draw,
        _ => unreachable!("only drawing commands are extracted"),
      })
      .collect();
    state.draw_command_count = 0;
    state.draw_text_bytes = 0;
    draw
  }

  /// Invoke the game-save callback and return its validated serializable result.
  ///
  /// # Errors
  ///
  /// Return a session error for a failing save callback or a result that violates the supported
  /// save-data contract.
  pub fn save_game(&mut self) -> Result<Option<JsonValue>, LuaSessionError> {
    self.invoke_save(Callback::SaveGame)
  }

  /// Invoke the best-score callback and return its validated score result.
  ///
  /// # Errors
  ///
  /// Return a session error for a failing score callback or a score that violates the supported
  /// result contract.
  pub fn save_best(&mut self) -> Result<Option<JsonValue>, LuaSessionError> {
    self.invoke_save(Callback::SaveBest)
  }

  /// Stop the Lua session state addressed by this operation.
  pub fn stop(&mut self) {
    if self.state == LuaSessionState::Stopped {
      return;
    }
    self.state = LuaSessionState::Stopped;
    {
      let mut state = self.api_state.borrow_mut();
      state.commands.clear();
      state.debug_logs = api::DebugLogBuffer::new();
      state.protected_call_accounting = true;
    }
    {
      let mut state = self.api_state.borrow_mut();
      state.completed_frame = None;
      state.completed_frame_layers.clear();
      state.input = crate::input::LuaInputState::default();
    }
    for (_, callback) in self.event_callbacks.drain() {
      let _ = self.lua.remove_registry_value(callback.key);
    }
    self.objects.borrow_mut().take();
    let _ = self.lua.gc_collect();
  }

  fn context_table(
    &self,
    continue_data: Option<&JsonValue>,
    best_data: Option<&JsonValue>,
  ) -> Result<Table, LuaSessionError> {
    let context = self
      .lua
      .create_table()
      .map_err(|error| self.error(LuaErrorStage::Callback, Some("Init"), error))?;
    let base = self
      .lua
      .create_table()
      .map_err(|error| self.error(LuaErrorStage::Callback, Some("Init"), error))?;
    base
      .set("width", self.base_size.width)
      .and_then(|_| base.set("height", self.base_size.height))
      .map_err(|error| self.error(LuaErrorStage::Callback, Some("Init"), error))?;

    context
      .set("package_id", self.package_id.as_str())
      .and_then(|_| context.set("package_type", self.session_kind.as_str()))
      .and_then(|_| context.set("base", base))
      .and_then(|_| {
        context.set(
          "start_mode",
          if continue_data.is_some() {
            "continue"
          } else {
            "new"
          },
        )
      })
      .and_then(|_| context.set("api_version", HOST_API_VERSION))
      .map_err(|error| self.error(LuaErrorStage::Callback, Some("Init"), error))?;
    if let Some(value) = best_data {
      let value = json_to_lua(&self.lua, value)
        .map_err(|error| self.error(LuaErrorStage::Callback, Some("Init"), error))?;
      context
        .set("best_data", value)
        .map_err(|error| self.error(LuaErrorStage::Callback, Some("Init"), error))?;
    }
    if let Some(value) = continue_data {
      let value = json_to_lua(&self.lua, value)
        .map_err(|error| self.error(LuaErrorStage::Callback, Some("Init"), error))?;
      context
        .set("continue_data", value)
        .map_err(|error| self.error(LuaErrorStage::Callback, Some("Init"), error))?;
    }
    Ok(context)
  }

  fn event_table(
    &self,
    event: &LuaRuntimeEvent,
    stage: LuaErrorStage,
    callback: &'static str,
  ) -> Result<Table, LuaSessionError> {
    let table = self
      .lua
      .create_table()
      .map_err(|error| self.error(stage, Some(callback), error))?;
    let data = event
      .data
      .to_lua_table(&self.lua)
      .map_err(|error| self.error(stage, Some(callback), error))?;

    table
      .set("type", event.data.event_type())
      .and_then(|_| table.set("sequence", event.sequence))
      .and_then(|_| table.set("frame", event.frame))
      .and_then(|_| table.set("data", data))
      .map_err(|error| self.error(stage, Some(callback), error))?;
    Ok(table)
  }

  fn invoke_event_callback(
    &mut self,
    callback_id: LuaEventCallbackId,
    event: &LuaRuntimeEvent,
  ) -> Result<(), LuaSessionError> {
    if self.state != LuaSessionState::Running {
      return Err(self.error(
        LuaErrorStage::EventCallback,
        Some("EventCallback"),
        format!("session is {:?}", self.state),
      ));
    }
    let Some(registered) = self.event_callbacks.get(&callback_id) else {
      return Ok(());
    };
    let remove_after =
      registered.lifetime == LuaCallbackLifetime::Once || event.data.callback_is_terminal();
    let function = self
      .lua
      .registry_value::<Function>(&registered.key)
      .map_err(|error| self.error(LuaErrorStage::EventCallback, Some("EventCallback"), error))?;
    if remove_after {
      self.unregister_event_callback(callback_id);
    }
    self.invoke_event_function(function, event)
  }

  fn invoke_event_function(
    &mut self,
    function: Function,
    event: &LuaRuntimeEvent,
  ) -> Result<(), LuaSessionError> {
    if self.state != LuaSessionState::Running {
      return Err(self.error(
        LuaErrorStage::EventCallback,
        Some("EventCallback"),
        format!("session is {:?}", self.state),
      ));
    }
    let event_table = match self.event_table(event, LuaErrorStage::EventCallback, "EventCallback") {
      Ok(event) => event,
      Err(error) => {
        self.mark_faulted();
        return Err(error);
      }
    };
    let budget = self.policy.budget(LuaBudgetKind::HandleEvent);
    self.api_state.borrow_mut().phase = LuaCallPhase::Event;
    let outcome = run_with_budget(
      &self.lua,
      function,
      event_table,
      budget,
      self.policy.hook_interval,
      &self.api_state,
    );
    self.api_state.borrow_mut().phase = LuaCallPhase::Idle;
    match outcome {
      Ok((_, stats)) => {
        self.last_stats = LuaExecutionStats {
          memory_bytes: self.lua.used_memory(),
          ..stats
        };
        self.record_slow_callback("EventCallback", budget, stats);
        if let Err(error) = self.lua.gc_step() {
          self.mark_faulted();
          return Err(self.error(LuaErrorStage::EventCallback, Some("EventCallback"), error));
        }
        Ok(())
      }
      Err(failure) => {
        self.mark_faulted();
        Err(self.execution_error(LuaErrorStage::EventCallback, "EventCallback", failure))
      }
    }
  }

  fn invoke_hot<A>(
    &mut self,
    callback: Callback,
    args: A,
    budget_kind: LuaBudgetKind,
  ) -> Result<(), LuaSessionError>
  where
    A: IntoLuaMulti,
  {
    if self.state != LuaSessionState::Running {
      return Err(self.error(
        LuaErrorStage::Callback,
        Some(callback.name()),
        format!("session is {:?}", self.state),
      ));
    }
    let result = self.invoke_required(callback, args, budget_kind, LuaErrorStage::Callback);
    if result.is_err() {
      self.mark_faulted();
    }
    result
  }

  fn mark_faulted(&mut self) {
    self.state = LuaSessionState::Faulted;
    self.api_state.borrow_mut().commands.retain(|c| {
      matches!(
        c,
        LuaHostCommand::Log { .. } | LuaHostCommand::Print { .. } | LuaHostCommand::Ignored { .. }
      )
    });
    {
      let mut state = self.api_state.borrow_mut();
      state.completed_frame = None;
      state.completed_frame_layers.clear();
      state.input = crate::input::LuaInputState::default();
    }
    self.objects.take();
  }

  fn invoke_required<A>(
    &mut self,
    callback: Callback,
    args: A,
    budget_kind: LuaBudgetKind,
    stage: LuaErrorStage,
  ) -> Result<(), LuaSessionError>
  where
    A: IntoLuaMulti,
  {
    let function = self
      .lua
      .registry_value::<Function>(self.callback_key(callback).expect("required callback"))
      .map_err(|error| self.error(stage, Some(callback.name()), error))?;
    {
      let mut api = self.api_state.borrow_mut();
      api.phase = callback.phase();
    }
    let budget = self.policy.budget(budget_kind);
    let outcome = run_with_budget(
      &self.lua,
      function,
      args,
      budget,
      self.policy.hook_interval,
      &self.api_state,
    );
    self.api_state.borrow_mut().phase = LuaCallPhase::Idle;
    match outcome {
      Ok((_, stats)) => {
        self.last_stats = LuaExecutionStats {
          memory_bytes: self.lua.used_memory(),
          ..stats
        };
        self.record_slow_callback(callback.name(), budget, stats);
        self
          .lua
          .gc_step()
          .map_err(|error| self.error(stage, Some(callback.name()), error))?;
        Ok(())
      }
      Err(failure) => Err(self.execution_error(stage, callback.name(), failure)),
    }
  }

  fn invoke_save(&mut self, callback: Callback) -> Result<Option<JsonValue>, LuaSessionError> {
    if self.session_kind != LuaSessionKind::Game {
      return Ok(None);
    }
    if self.state != LuaSessionState::Running {
      return Err(self.error(
        LuaErrorStage::Callback,
        Some(callback.name()),
        format!("session is {:?}", self.state),
      ));
    }
    let result = self.invoke_save_inner(callback);
    if result.is_err() {
      self.mark_faulted();
    }
    result
  }

  fn invoke_save_inner(
    &mut self,
    callback: Callback,
  ) -> Result<Option<JsonValue>, LuaSessionError> {
    let Some(key) = self.callback_key(callback) else {
      return Ok(None);
    };
    let function = self
      .lua
      .registry_value::<Function>(key)
      .map_err(|error| self.error(LuaErrorStage::Callback, Some(callback.name()), error))?;
    self.api_state.borrow_mut().phase = callback.phase();
    let budget = self.policy.budget(LuaBudgetKind::Save);
    let outcome = run_with_budget(
      &self.lua,
      function,
      (),
      budget,
      self.policy.hook_interval,
      &self.api_state,
    );
    self.api_state.borrow_mut().phase = LuaCallPhase::Idle;
    let (values, stats) = outcome
      .map_err(|failure| self.execution_error(LuaErrorStage::Callback, callback.name(), failure))?;
    self.last_stats = LuaExecutionStats {
      memory_bytes: self.lua.used_memory(),
      ..stats
    };
    self.record_slow_callback(callback.name(), budget, stats);
    self
      .lua
      .gc_step()
      .map_err(|error| self.error(LuaErrorStage::Callback, Some(callback.name()), error))?;

    let value = values.into_iter().next().unwrap_or(Value::Nil);
    if matches!(value, Value::Nil) {
      return Err(self.error(
        LuaErrorStage::SaveValidation,
        Some(callback.name()),
        "callback must return a serializable value",
      ));
    }
    if callback == Callback::SaveBest && !matches!(value, Value::Table(_)) {
      return Err(self.error(
        LuaErrorStage::SaveValidation,
        Some(callback.name()),
        "callback must return a serializable table containing field 'best_string'",
      ));
    }
    let mut seen = HashSet::new();
    let json = lua_to_json(value, 0, self.policy.save_max_depth, &mut seen).map_err(|message| {
      self.error(
        LuaErrorStage::SaveValidation,
        Some(callback.name()),
        message,
      )
    })?;
    let encoded = serde_json::to_vec(&json)
      .map_err(|error| self.error(LuaErrorStage::SaveValidation, Some(callback.name()), error))?;
    if encoded.len() > self.policy.save_limit_bytes {
      return Err(self.error(
        LuaErrorStage::SaveValidation,
        Some(callback.name()),
        format!(
          "serialized save value is {} bytes; limit is {} bytes",
          encoded.len(),
          self.policy.save_limit_bytes
        ),
      ));
    }
    if callback == Callback::SaveBest {
      tg_service_package::validate_best_save(&json).map_err(|message| {
        self.error(
          LuaErrorStage::SaveValidation,
          Some(callback.name()),
          message,
        )
      })?;
    }
    Ok(Some(json))
  }

  fn callback_key(&self, callback: Callback) -> Option<&RegistryKey> {
    match callback {
      Callback::Init => Some(&self.callbacks.init),
      Callback::HandleEvent => Some(&self.callbacks.handle_event),
      Callback::Update => Some(&self.callbacks.update),
      Callback::UpdateFrame => Some(&self.callbacks.update_frame),
      Callback::Render => Some(&self.callbacks.render),
      Callback::SaveGame => self.callbacks.save_game.as_ref(),
      Callback::SaveBest => self.callbacks.save_best.as_ref(),
    }
  }

  fn execution_error(
    &self,
    stage: LuaErrorStage,
    callback: &'static str,
    failure: LuaExecutionFailure,
  ) -> LuaSessionError {
    let (actual_stage, message) = match failure {
      LuaExecutionFailure::Lua(error) => {
        let error_stage = if is_memory_error(&error) {
          LuaErrorStage::MemoryLimit
        } else {
          stage
        };
        (error_stage, error.to_string())
      }
      LuaExecutionFailure::Limit {
        kind,
        instructions,
        instruction_limit,
        elapsed,
        duration_limit,
      } => (
        LuaErrorStage::ExecutionLimit,
        format_execution_limit(
          kind,
          instructions,
          instruction_limit,
          elapsed,
          duration_limit,
        ),
      ),
    };
    self.error(actual_stage, Some(callback), message)
  }

  fn record_slow_callback(
    &mut self,
    callback: &'static str,
    budget: LuaExecutionBudget,
    stats: LuaExecutionStats,
  ) {
    self.record_slow_callback_at(callback, budget, stats, Instant::now());
  }

  fn record_slow_callback_at(
    &mut self,
    callback: &'static str,
    budget: LuaExecutionBudget,
    stats: LuaExecutionStats,
    now: Instant,
  ) {
    const LOG_INTERVAL: Duration = Duration::from_secs(5);

    if stats.elapsed <= budget.warn_duration || !self.api_state.borrow().context.debug_enabled {
      return;
    }
    let warning = self
      .slow_callback_warnings
      .entry((callback, self.event_diagnostic.map(|(kind, _)| kind)))
      .or_insert(SlowCallbackWarning {
        last_logged: now.checked_sub(LOG_INTERVAL).unwrap_or(now),
        suppressed: 0,
      });
    if now.duration_since(warning.last_logged) < LOG_INTERVAL {
      warning.suppressed = warning.suppressed.saturating_add(1);
      return;
    }
    let suppressed = warning.suppressed;
    warning.last_logged = now;
    warning.suppressed = 0;
    let mut message = format!(
      "slow Lua callback: callback={callback}; elapsed_ms={:.3}; warn_ms={:.3}; hard_ms={:.3}; instructions={}; instruction_limit={}; hook_interval={}; memory_bytes={}; suppressed={suppressed}",
      duration_millis(stats.elapsed),
      duration_millis(budget.warn_duration),
      duration_millis(budget.hard_duration),
      stats.instructions,
      budget.max_instructions,
      self.policy.hook_interval,
      stats.memory_bytes,
    );
    if let Some((event_type, conversion)) = self.event_diagnostic {
      use std::fmt::Write;
      let _ = write!(
        message,
        "; event={event_type}; event_conversion_ms={:.3}",
        duration_millis(conversion)
      );
    }
    self
      .api_state
      .borrow_mut()
      .commands
      .push(LuaHostCommand::Log {
        level: "warn".to_string(),
        message,
      });
  }

  fn error(
    &self,
    stage: LuaErrorStage,
    callback: Option<&'static str>,
    message: impl ToString,
  ) -> LuaSessionError {
    LuaSessionError {
      package_id: self.package_id.clone(),
      session_kind: self.session_kind,
      stage,
      callback,
      message: message.to_string(),
      diagnostic_commands: Vec::new(),
    }
  }

  #[cfg(test)]
  fn environment_value(&self, name: &str) -> Value {
    let environment: Table = self.lua.registry_value(&self.environment).unwrap();
    environment.get(name).unwrap()
  }

  #[cfg(test)]
  fn register_environment_event_callback(
    &mut self,
    name: &str,
    lifetime: LuaCallbackLifetime,
  ) -> LuaEventCallbackId {
    let environment: Table = self.lua.registry_value(&self.environment).unwrap();
    let function: Function = environment.get(name).unwrap();
    self.register_event_callback(function, lifetime).unwrap()
  }
}

impl Drop for LuaSession {
  fn drop(&mut self) {
    self.stop();
  }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Callback {
  Init,
  HandleEvent,
  Update,
  UpdateFrame,
  Render,
  SaveGame,
  SaveBest,
}

impl Callback {
  fn name(self) -> &'static str {
    match self {
      Self::Init => "Init",
      Self::HandleEvent => "HandleEvent",
      Self::Update => "Update",
      Self::UpdateFrame => "UpdateFrame",
      Self::Render => "Render",
      Self::SaveGame => "SaveGame",
      Self::SaveBest => "SaveBest",
    }
  }

  fn phase(self) -> LuaCallPhase {
    match self {
      Self::Init => LuaCallPhase::Init,
      Self::HandleEvent => LuaCallPhase::Event,
      Self::Update => LuaCallPhase::Update,
      Self::UpdateFrame => LuaCallPhase::UpdateFrame,
      Self::Render => LuaCallPhase::Render,
      Self::SaveGame => LuaCallPhase::SaveGame,
      Self::SaveBest => LuaCallPhase::SaveBest,
    }
  }
}

fn read_source(spec: &LuaSessionSpec, policy: &LuaPolicy) -> Result<String, LuaSessionError> {
  if !has_lua_extension(&spec.entry_path) {
    return Err(session_error(
      spec,
      LuaErrorStage::ReadSource,
      None,
      "entry source must use the .lua extension",
    ));
  }

  let file = File::open(&spec.entry_path)
    .map_err(|error| session_error(spec, LuaErrorStage::ReadSource, None, error))?;
  let metadata = file
    .metadata()
    .map_err(|error| session_error(spec, LuaErrorStage::ReadSource, None, error))?;
  if !metadata.is_file() {
    return Err(session_error(
      spec,
      LuaErrorStage::ReadSource,
      None,
      "entry source is not a regular file",
    ));
  }
  if metadata.len() > policy.source_limit_bytes as u64 {
    return Err(session_error(
      spec,
      LuaErrorStage::ReadSource,
      None,
      format!(
        "entry source is {} bytes; limit is {} bytes",
        metadata.len(),
        policy.source_limit_bytes
      ),
    ));
  }

  let read_limit = policy.source_limit_bytes.saturating_add(1) as u64;
  let mut bytes = Vec::with_capacity(metadata.len() as usize);
  file
    .take(read_limit)
    .read_to_end(&mut bytes)
    .map_err(|error| session_error(spec, LuaErrorStage::ReadSource, None, error))?;
  if bytes.len() > policy.source_limit_bytes {
    return Err(session_error(
      spec,
      LuaErrorStage::ReadSource,
      None,
      format!(
        "entry source exceeds the {} byte limit while being read",
        policy.source_limit_bytes
      ),
    ));
  }
  String::from_utf8(bytes)
    .map_err(|error| session_error(spec, LuaErrorStage::ReadSource, None, error))
}

fn has_lua_extension(path: &Path) -> bool {
  path
    .extension()
    .and_then(|extension| extension.to_str())
    .is_some_and(|extension| extension.eq_ignore_ascii_case("lua"))
}

fn validate_continue_data(
  spec: &LuaSessionSpec,
  policy: &LuaPolicy,
) -> Result<(), LuaSessionError> {
  let Some(value) = spec.continue_data.as_ref() else {
    return Ok(());
  };
  validate_json_depth(value, 0, policy.save_max_depth, "continue data").map_err(|message| {
    session_error(
      spec,
      LuaErrorStage::ContinueDataValidation,
      Some("Init"),
      message,
    )
  })?;
  let encoded = serde_json::to_vec(value).map_err(|error| {
    session_error(
      spec,
      LuaErrorStage::ContinueDataValidation,
      Some("Init"),
      error,
    )
  })?;
  if encoded.len() > policy.save_limit_bytes {
    return Err(session_error(
      spec,
      LuaErrorStage::ContinueDataValidation,
      Some("Init"),
      format!(
        "continue data is {} bytes; limit is {} bytes",
        encoded.len(),
        policy.save_limit_bytes
      ),
    ));
  }
  Ok(())
}

fn validate_best_data(spec: &LuaSessionSpec, policy: &LuaPolicy) -> Result<(), LuaSessionError> {
  let Some(value) = spec.best_data.as_ref() else {
    return Ok(());
  };
  validate_json_depth(value, 0, policy.save_max_depth, "best data").map_err(|message| {
    session_error(
      spec,
      LuaErrorStage::BestDataValidation,
      Some("Init"),
      message,
    )
  })?;
  let encoded = serde_json::to_vec(value)
    .map_err(|error| session_error(spec, LuaErrorStage::BestDataValidation, Some("Init"), error))?;
  if encoded.len() > policy.save_limit_bytes {
    return Err(session_error(
      spec,
      LuaErrorStage::BestDataValidation,
      Some("Init"),
      format!(
        "best data is {} bytes; limit is {} bytes",
        encoded.len(),
        policy.save_limit_bytes
      ),
    ));
  }
  Ok(())
}

fn validate_json_depth(
  value: &JsonValue,
  depth: usize,
  max_depth: usize,
  label: &str,
) -> Result<(), String> {
  if depth > max_depth {
    return Err(format!("{label} exceeds maximum depth {max_depth}"));
  }
  match value {
    JsonValue::Array(values) => {
      for value in values {
        validate_json_depth(value, depth + 1, max_depth, label)?;
      }
    }
    JsonValue::Object(values) => {
      for value in values.values() {
        validate_json_depth(value, depth + 1, max_depth, label)?;
      }
    }
    _ => {}
  }
  Ok(())
}

fn discover_callbacks(
  lua: &Lua,
  environment: &Table,
  spec: &LuaSessionSpec,
) -> Result<LuaCallbacks, LuaSessionError> {
  let required = |name: &'static str| -> Result<RegistryKey, LuaSessionError> {
    let value = environment
      .get::<Value>(name)
      .map_err(|error| session_error(spec, LuaErrorStage::DiscoverCallbacks, Some(name), error))?;
    let Value::Function(function) = value else {
      return Err(session_error(
        spec,
        LuaErrorStage::DiscoverCallbacks,
        Some(name),
        format!("required callback '{name}' is missing or is not a function"),
      ));
    };
    lua
      .create_registry_value(function)
      .map_err(|error| session_error(spec, LuaErrorStage::DiscoverCallbacks, Some(name), error))
  };
  let optional = |name: &'static str| -> Result<Option<RegistryKey>, LuaSessionError> {
    match environment
      .get::<Value>(name)
      .map_err(|error| session_error(spec, LuaErrorStage::DiscoverCallbacks, Some(name), error))?
    {
      Value::Nil => Ok(None),
      Value::Function(function) => lua
        .create_registry_value(function)
        .map(Some)
        .map_err(|error| session_error(spec, LuaErrorStage::DiscoverCallbacks, Some(name), error)),
      _ => Err(session_error(
        spec,
        LuaErrorStage::DiscoverCallbacks,
        Some(name),
        format!("optional callback '{name}' exists but is not a function"),
      )),
    }
  };

  let mut keys = Vec::with_capacity(REQUIRED_CALLBACKS.len());
  for name in REQUIRED_CALLBACKS {
    keys.push(required(name)?);
  }
  let mut keys = keys.into_iter();
  Ok(LuaCallbacks {
    init: keys.next().unwrap(),
    handle_event: keys.next().unwrap(),
    update: keys.next().unwrap(),
    update_frame: keys.next().unwrap(),
    render: keys.next().unwrap(),
    save_game: if spec.session_kind != LuaSessionKind::Game {
      None
    } else if spec.save_game_enabled {
      Some(required("SaveGame")?)
    } else {
      optional("SaveGame")?
    },
    save_best: if spec.session_kind != LuaSessionKind::Game {
      None
    } else if spec.save_best_enabled {
      Some(required("SaveBest")?)
    } else {
      optional("SaveBest")?
    },
  })
}

enum LuaExecutionFailure {
  Lua(mlua::Error),
  Limit {
    kind: LuaExecutionLimitKind,
    instructions: u64,
    instruction_limit: u64,
    elapsed: Duration,
    duration_limit: Duration,
  },
}

fn run_with_budget<A>(
  lua: &Lua,
  function: Function,
  args: A,
  budget: LuaExecutionBudget,
  hook_interval: u32,
  api_state: &SharedApiState,
) -> Result<(MultiValue, LuaExecutionStats), LuaExecutionFailure>
where
  A: IntoLuaMulti,
{
  {
    let mut api = api_state.borrow_mut();
    api.fatal_budget_exceeded = false;
    api.fatal_api_error = false;
  }
  let thread = lua
    .create_thread(function)
    .map_err(LuaExecutionFailure::Lua)?;
  let clock = Rc::new(api::CallbackClock::new());
  let hook_clock = clock.clone();
  let instructions = Rc::new(Cell::new(0_u64));
  let exceeded = Rc::new(Cell::new(None));
  let hook_instructions = Rc::clone(&instructions);
  let hook_exceeded = Rc::clone(&exceeded);
  let hook_api_state = api_state.clone();
  let hook_ticks = Cell::new(0_u32);
  thread
    .set_hook(
      HookTriggers::new().every_nth_instruction(hook_interval),
      move |_, _| {
        let current = hook_instructions
          .get()
          .saturating_add(u64::from(hook_interval));
        hook_instructions.set(current);
        let ticks = hook_ticks.get().wrapping_add(1);
        hook_ticks.set(ticks);
        let limit = if current > budget.max_instructions {
          Some(LuaExecutionLimitKind::Instructions)
        } else if (ticks & 3) == 0 && hook_clock.charged_elapsed() > budget.hard_duration {
          Some(LuaExecutionLimitKind::Time)
        } else {
          None
        };
        if let Some(limit) = limit {
          hook_exceeded.set(Some(limit));
          hook_api_state.borrow_mut().fatal_budget_exceeded = true;
          Err(mlua::Error::RuntimeError(format!(
            "Lua {} execution limit exceeded",
            limit.as_str()
          )))
        } else {
          Ok(VmState::Continue)
        }
      },
    )
    .map_err(LuaExecutionFailure::Lua)?;

  api_state.borrow_mut().active = Some((clock.clone(), budget, instructions.clone()));
  struct ActiveGuard<'a>(&'a SharedApiState);
  impl Drop for ActiveGuard<'_> {
    fn drop(&mut self) {
      let mut api = self.0.borrow_mut();
      if let Some((clock, budget, counter)) = api.active.take() {
        let elapsed = clock.charged_elapsed();
        api.frame_stats.elapsed += clock.wall_elapsed();
        api.frame_stats.instructions += counter.get();
        api.frame_stats.callbacks += 1;
        api.frame_stats.slow_callbacks += u64::from(elapsed > budget.warn_duration);
      }
    }
  }
  let _guard = ActiveGuard(api_state);
  let result = thread.resume::<MultiValue>(args);
  if result.is_err() {
    // Reset the failed Lua 5.4 coroutine to unwind to-be-closed values and pass the original
    // error to __close. The active hook keeps cleanup within the callback budget.

    if let Ok(noop) = lua.create_function(|_, _: MultiValue| Ok(MultiValue::new())) {
      // Reset may repeat the coroutine failure; preserve the original resume error after cleanup.

      let _ = thread.reset(noop);
    }
  }
  thread.remove_hook();
  let elapsed = clock.charged_elapsed();
  let values = match result {
    Err(error) if is_memory_error(&error) => return Err(LuaExecutionFailure::Lua(error)),
    Err(_) if exceeded.get().is_some() || api_state.borrow().fatal_budget_exceeded => {
      return Err(LuaExecutionFailure::Limit {
        kind: exceeded
          .get()
          .unwrap_or(LuaExecutionLimitKind::Instructions),
        instructions: instructions.get(),
        instruction_limit: budget.max_instructions,
        elapsed,
        duration_limit: budget.hard_duration,
      });
    }
    Err(_) if elapsed > budget.hard_duration => {
      return Err(LuaExecutionFailure::Limit {
        kind: LuaExecutionLimitKind::Time,
        instructions: instructions.get(),
        instruction_limit: budget.max_instructions,
        elapsed,
        duration_limit: budget.hard_duration,
      });
    }
    Err(error) => return Err(LuaExecutionFailure::Lua(error)),
    Ok(values) => values,
  };
  if let Some(kind) = exceeded.get() {
    return Err(LuaExecutionFailure::Limit {
      kind,
      instructions: instructions.get(),
      instruction_limit: budget.max_instructions,
      elapsed,
      duration_limit: budget.hard_duration,
    });
  }
  if instructions.get() > budget.max_instructions {
    return Err(LuaExecutionFailure::Limit {
      kind: LuaExecutionLimitKind::Instructions,
      instructions: instructions.get(),
      instruction_limit: budget.max_instructions,
      elapsed,
      duration_limit: budget.hard_duration,
    });
  }
  if elapsed > budget.hard_duration {
    return Err(LuaExecutionFailure::Limit {
      kind: LuaExecutionLimitKind::Time,
      instructions: instructions.get(),
      instruction_limit: budget.max_instructions,
      elapsed,
      duration_limit: budget.hard_duration,
    });
  }
  if !thread.is_finished() {
    return Err(LuaExecutionFailure::Lua(mlua::Error::RuntimeError(
      "Lua callback yielded before completion".to_string(),
    )));
  }
  if api_state.borrow().fatal_api_error {
    return Err(LuaExecutionFailure::Lua(mlua::Error::RuntimeError(
      "fatal Lua API resource limit exceeded".to_string(),
    )));
  }
  Ok((
    values,
    LuaExecutionStats {
      instructions: instructions.get(),
      elapsed,
      memory_bytes: lua.used_memory(),
    },
  ))
}

fn is_memory_error(error: &mlua::Error) -> bool {
  match error {
    mlua::Error::MemoryError(_) => true,
    mlua::Error::BadArgument { cause, .. } | mlua::Error::CallbackError { cause, .. } => {
      is_memory_error(cause)
    }
    _ => false,
  }
}

fn session_error(
  spec: &LuaSessionSpec,
  stage: LuaErrorStage,
  callback: Option<&'static str>,
  message: impl ToString,
) -> LuaSessionError {
  LuaSessionError {
    package_id: spec.package_id.clone(),
    session_kind: spec.session_kind,
    stage,
    callback,
    message: message.to_string(),
    diagnostic_commands: Vec::new(),
  }
}

fn execution_error(
  spec: &LuaSessionSpec,
  stage: LuaErrorStage,
  callback: Option<&'static str>,
  failure: LuaExecutionFailure,
) -> LuaSessionError {
  match failure {
    LuaExecutionFailure::Lua(error) => {
      let stage = if is_memory_error(&error) {
        LuaErrorStage::MemoryLimit
      } else {
        stage
      };
      session_error(spec, stage, callback, error)
    }
    LuaExecutionFailure::Limit {
      kind,
      instructions,
      instruction_limit,
      elapsed,
      duration_limit,
    } => session_error(
      spec,
      LuaErrorStage::ExecutionLimit,
      callback,
      format_execution_limit(
        kind,
        instructions,
        instruction_limit,
        elapsed,
        duration_limit,
      ),
    ),
  }
}

fn duration_millis(duration: Duration) -> f64 {
  duration.as_secs_f64() * 1_000.0
}

fn format_execution_limit(
  kind: LuaExecutionLimitKind,
  instructions: u64,
  instruction_limit: u64,
  elapsed: Duration,
  duration_limit: Duration,
) -> String {
  format!(
    "{} execution limit exceeded: elapsed_ms={:.3}; time_limit_ms={:.3}; instructions={instructions}; instruction_limit={instruction_limit}",
    kind.as_str(),
    duration_millis(elapsed),
    duration_millis(duration_limit),
  )
}

fn json_to_lua(lua: &Lua, value: &JsonValue) -> mlua::Result<Value> {
  match value {
    JsonValue::Null => Ok(Value::Nil),
    JsonValue::Bool(value) => Ok(Value::Boolean(*value)),
    JsonValue::Number(value) => {
      if let Some(integer) = value.as_i64() {
        Ok(Value::Integer(integer))
      } else {
        Ok(Value::Number(value.as_f64().unwrap_or_default()))
      }
    }
    JsonValue::String(value) => lua.create_string(value).map(Value::String),
    JsonValue::Array(values) => {
      let table = lua.create_table_with_capacity(values.len(), 0)?;
      for (index, value) in values.iter().enumerate() {
        table.raw_set(index + 1, json_to_lua(lua, value)?)?;
      }
      Ok(Value::Table(table))
    }
    JsonValue::Object(values) => {
      let table = lua.create_table_with_capacity(0, values.len())?;
      for (key, value) in values {
        table.raw_set(key.as_str(), json_to_lua(lua, value)?)?;
      }
      Ok(Value::Table(table))
    }
  }
}

fn lua_to_json(
  value: Value,
  depth: usize,
  max_depth: usize,
  seen: &mut HashSet<usize>,
) -> Result<JsonValue, String> {
  if depth > max_depth {
    return Err(format!("save value exceeds maximum depth {max_depth}"));
  }
  match value {
    Value::Nil => Ok(JsonValue::Null),
    Value::Boolean(value) => Ok(JsonValue::Bool(value)),
    Value::Integer(value) => Ok(JsonValue::Number(JsonNumber::from(value))),
    Value::Number(value) => {
      if !value.is_finite() {
        return Err("save value contains a non-finite number".to_string());
      }
      JsonNumber::from_f64(value)
        .map(JsonValue::Number)
        .ok_or_else(|| "save value contains an invalid number".to_string())
    }
    Value::String(value) => value
      .to_str()
      .map(|value| JsonValue::String(value.to_string()))
      .map_err(|_| "save value contains a non-UTF-8 string".to_string()),
    Value::Table(table) => {
      let pointer = table.to_pointer() as usize;
      if !seen.insert(pointer) {
        return Err("save value contains a table cycle".to_string());
      }
      let result = table_to_json(table, depth, max_depth, seen);
      seen.remove(&pointer);
      result
    }
    Value::Function(_) | Value::Thread(_) | Value::UserData(_) | Value::LightUserData(_) => {
      Err(format!(
        "save value contains unsupported Lua type '{}'",
        value.type_name()
      ))
    }
    Value::Error(error) => Err(format!("save value contains Lua error: {error}")),
    Value::Other(_) => Err("save value contains an unsupported Lua value".to_string()),
  }
}

fn table_to_json(
  table: Table,
  depth: usize,
  max_depth: usize,
  seen: &mut HashSet<usize>,
) -> Result<JsonValue, String> {
  let mut integer_values = BTreeMap::<i64, Value>::new();
  let mut string_values = BTreeMap::<String, Value>::new();

  for pair in table.pairs::<Value, Value>() {
    let (key, value) = pair.map_err(|error| error.to_string())?;
    match key {
      Value::Integer(index) if index > 0 => {
        integer_values.insert(index, value);
      }
      Value::String(key) => {
        let key = key
          .to_str()
          .map_err(|_| "save object contains a non-UTF-8 key".to_string())?
          .to_string();
        string_values.insert(key, value);
      }
      _ => return Err("save object keys must be strings or sequential integers".to_string()),
    }
  }

  if !integer_values.is_empty() && !string_values.is_empty() {
    return Err("save table cannot mix array and object keys".to_string());
  }
  if !integer_values.is_empty() {
    let expected_len = integer_values.len() as i64;
    if integer_values.keys().copied().ne(1..=expected_len) {
      return Err("save array keys must be contiguous and start at 1".to_string());
    }
    let values = integer_values
      .into_values()
      .map(|value| lua_to_json(value, depth + 1, max_depth, seen))
      .collect::<Result<Vec<_>, _>>()?;
    return Ok(JsonValue::Array(values));
  }

  let mut object = JsonMap::new();
  for (key, value) in string_values {
    object.insert(key, lua_to_json(value, depth + 1, max_depth, seen)?);
  }
  Ok(JsonValue::Object(object))
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
