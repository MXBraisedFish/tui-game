//! Session-local event queues and generation-aware ownership of asynchronous work.

use std::collections::{HashMap, HashSet, VecDeque};

use tg_core_audio::{AudioAsyncEvent, AudioErrorCode, AudioId};
use tg_service_async::TaskId;
use tg_service_file::{FileErrorCode, FileEvent};
use tg_service_image::{ImageErrorCode, ImageEvent};
use tg_service_network::{
  NetworkError, NetworkErrorCode, NetworkEvent, NetworkMethod, NetworkResponseBody,
  NetworkResponseMode,
};
use tg_service_time::TimeAsyncEvent;

use super::super::LuaSessionKind;
use super::super::path::SafeRelativePath;
use super::{
  LuaAsyncErrorCode, LuaAsyncErrorEvent, LuaAsyncErrorSource, LuaAudioEvent, LuaAudioEventKind,
  LuaEventData, LuaEventError, LuaEventErrorCode, LuaFileEntry, LuaFileEvent, LuaFileOperation,
  LuaFileOutcome, LuaI18nEvent, LuaI18nEventKind, LuaImageEvent, LuaImageOutcome, LuaNetworkBody,
  LuaNetworkEvent, LuaNetworkOutcome, LuaRuntimeEvent, LuaTimerEvent, LuaTimerEventKind,
  LuaTimerKind, sanitize_network_error,
};

/// A borrowed service event that can be routed without depending on the application aggregate
/// event type.
#[derive(Clone, Copy, Debug)]
pub enum LuaRoutableEvent<'a> {
  /// A audio notification delivered to the owning consumer.
  Audio(&'a AudioAsyncEvent),

  /// A file notification delivered to the owning consumer.
  File(&'a FileEvent),

  /// A image notification delivered to the owning consumer.
  Image(&'a ImageEvent),

  /// A network notification delivered to the owning consumer.
  Network(&'a NetworkEvent),

  /// A time notification delivered to the owning consumer.
  Time(&'a TimeAsyncEvent),
}

/// The max Lua events per frame used by this module.
pub const MAX_LUA_EVENTS_PER_FRAME: usize = 128;
/// The max Lua pending events used by this module.
pub const MAX_LUA_PENDING_EVENTS: usize = 1_024;
/// The max Lua network tasks per session used by this module.
pub const MAX_LUA_NETWORK_TASKS_PER_SESSION: usize = 4;

/// A session kind and generation that reject completions from replaced sessions.
///
/// # Fields
///
/// * `kind` - The Lua session kind carried by this Lua session token.
/// * `generation` - The generation used to distinguish live handles from reused identifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LuaSessionToken {
  /// The Lua session kind carried by this Lua session token.
  pub kind: LuaSessionKind,
  /// The generation used to distinguish live handles from reused identifiers.
  pub generation: u64,
}

/// The identity of Lua event callback within its owning pool or session.
///
/// # Fields
///
/// * `0` - The wrapped u64 value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LuaEventCallbackId(
  /// The wrapped u64 value.
  pub u64,
);

/// Delivery through HandleEvent or a registered session-local callback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LuaEventRoute {
  /// The handle event setting for Lua event route.
  HandleEvent,
  /// A keyboard input captured under one subscription generation.
  Input { generation: u64 },
  /// A closing release that survives input rejection and ordinary queue cleanup.
  InputRelease,
  /// The callback setting for Lua event route.
  Callback(LuaEventCallbackId),
}

/// A script-visible event paired with its callback delivery route.
///
/// # Fields
///
/// * `event` - The event to apply or route.
/// * `route` - The route.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LuaEventDelivery {
  /// The event to apply or route.
  pub event: LuaRuntimeEvent,
  /// The route.
  pub route: LuaEventRoute,
}

/// The script-visible request metadata associated with a host asynchronous task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LuaTaskOperation {
  /// The file setting for Lua task operation.
  File {
    /// The identifier of the request.
    request_id: u64,
    /// The Lua file operation carried by this Lua task operation.
    kind: LuaFileOperation,
    /// The filesystem path for virtual.
    virtual_path: String,
  },
  /// The i18n setting for Lua task operation.
  I18n {
    /// The identifier of the request.
    request_id: u64,
    /// The Lua i18n event kind carried by this Lua task operation.
    kind: LuaI18nEventKind,
    /// The registered language code.
    language_code: String,
    /// The callback language code.
    callback_language_code: String,
  },
  /// The image convert setting for Lua task operation.
  ImageConvert {
    /// The identifier of the request.
    request_id: u64,
  },
  /// The network setting for Lua task operation.
  Network {
    /// The identifier of the request.
    request_id: u64,
    /// The method.
    method: NetworkMethod,
    /// The original url.
    original_url: String,
    /// The response mode.
    response_mode: NetworkResponseMode,
  },
  /// The sleep setting for Lua task operation.
  Sleep {
    /// The identifier of the owned object.
    id: u64,
  },
}

#[derive(Clone, Debug)]
struct LuaTaskRoute {
  token: LuaSessionToken,
  route: LuaEventRoute,
  operation: LuaTaskOperation,
}

#[derive(Clone, Debug)]
struct LuaAudioRoute {
  token: LuaSessionToken,
  local_id: u64,
  route: LuaEventRoute,
}

/// Failures reported by Lua enqueue operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LuaEnqueueError {
  /// The inactive session failure condition.
  InactiveSession(LuaSessionKind),
  /// The stale session failure condition.
  StaleSession(LuaSessionToken),
  /// The event not allowed failure condition.
  EventNotAllowed {
    /// The object or resource affected by the operation.
    target: LuaSessionKind,
    /// The event type.
    event_type: &'static str,
  },
  /// The queue overflow failure condition.
  QueueOverflow(LuaSessionToken),
  /// The task already registered failure condition.
  TaskAlreadyRegistered(TaskId),
  /// The audio already registered failure condition.
  AudioAlreadyRegistered(AudioId),
  /// The network task limit failure condition.
  NetworkTaskLimit(LuaSessionToken),
  /// The invalid virtual path failure condition.
  InvalidVirtualPath,
  /// The stale task completion failure condition.
  StaleTaskCompletion(TaskId),
  /// The stale audio event failure condition.
  StaleAudioEvent(AudioId),
}

#[derive(Default)]
struct SessionQueue {
  token: Option<LuaSessionToken>,
  events: VecDeque<LuaEventDelivery>,
  overflowed: bool,
  dispatch_window: Option<std::time::Instant>,
  dispatched: usize,
}

impl SessionQueue {
  fn synchronize(&mut self, token: Option<LuaSessionToken>) -> bool {
    if self.token == token {
      return false;
    }
    self.token = token;
    self.events.clear();
    self.overflowed = false;
    self.dispatch_window = None;
    self.dispatched = 0;
    true
  }

  fn push(&mut self, delivery: LuaEventDelivery) -> Result<(), LuaSessionToken> {
    let token = self.token.expect("active queue without a token");
    if let Some(index) = self
      .events
      .iter()
      .rposition(|queued| queued.event.data.is_coalescible_with(&delivery.event.data))
    {
      self.events.remove(index);
      self.events.push_back(delivery);
      return Ok(());
    }
    if self.events.len() >= MAX_LUA_PENDING_EVENTS {
      self.overflowed = true;
      return Err(token);
    }
    self.events.push_back(delivery);
    Ok(())
  }

  fn drain_frame(&mut self) -> Vec<LuaEventDelivery> {
    let count = self.events.len().min(MAX_LUA_EVENTS_PER_FRAME);
    self.events.drain(..count).collect()
  }
}

/// Host-thread routing state that exposes session-local identities while keeping host task IDs
/// and generations private.
pub struct LuaEventBroker {
  game: SessionQueue,
  screensaver: SessionQueue,
  tasks: HashMap<TaskId, LuaTaskRoute>,
  audio: HashMap<AudioId, LuaAudioRoute>,
  discarded_tasks: HashSet<TaskId>,
  discarded_audio: HashSet<AudioId>,
  orphaned_tasks: Vec<TaskId>,
  orphaned_audio: Vec<AudioId>,
  next_sequence: u64,
  current_frame: u64,
}

impl LuaEventBroker {
  /// Create a Lua event broker with its initial state.
  pub fn new() -> Self {
    Self {
      game: SessionQueue::default(),
      screensaver: SessionQueue::default(),
      tasks: HashMap::new(),
      audio: HashMap::new(),
      discarded_tasks: HashSet::new(),
      discarded_audio: HashSet::new(),
      orphaned_tasks: Vec::new(),
      orphaned_audio: Vec::new(),
      next_sequence: 1,
      current_frame: 0,
    }
  }

  /// Update active session generations and detach resources belonging to replaced sessions.
  pub fn synchronize_sessions(
    &mut self,
    game: Option<LuaSessionToken>,
    screensaver: Option<LuaSessionToken>,
  ) {
    let game_changed = self.game.synchronize(game);
    let screensaver_changed = self.screensaver.synchronize(screensaver);
    if game_changed || screensaver_changed {
      let game_token = self.game.token;
      let screensaver_token = self.screensaver.token;
      let discarded: Vec<TaskId> = self
        .tasks
        .iter()
        .filter_map(|(task_id, route)| {
          let active = match route.token.kind {
            LuaSessionKind::Game => game_token,
            LuaSessionKind::Screensaver => screensaver_token,
          };
          (!active.is_some_and(|active| active == route.token)).then_some(*task_id)
        })
        .collect();
      for task_id in discarded {
        self.tasks.remove(&task_id);
        self.discarded_tasks.insert(task_id);
        self.orphaned_tasks.push(task_id);
      }
      let discarded: Vec<AudioId> = self
        .audio
        .iter()
        .filter_map(|(audio_id, route)| {
          let active = match route.token.kind {
            LuaSessionKind::Game => game_token,
            LuaSessionKind::Screensaver => screensaver_token,
          };
          (!active.is_some_and(|active| active == route.token)).then_some(*audio_id)
        })
        .collect();
      for audio_id in discarded {
        self.audio.remove(&audio_id);
        self.discarded_audio.insert(audio_id);
        self.orphaned_audio.push(audio_id);
      }
    }
  }

  /// Set the host frame used by callback-generated input releases.
  pub fn set_current_frame(&mut self, frame: u64) {
    self.current_frame = frame;
  }

  /// Return the most recently selected host frame.
  pub fn current_frame(&self) -> u64 {
    self.current_frame
  }

  /// Queue a system event for sessions allowed to receive its category.
  ///
  /// # Errors
  ///
  /// Return an event-queue rejection when delivery violates the live session or queue-budget
  /// requirements.
  pub fn push_system(
    &mut self,
    frame: u64,
    data: LuaEventData,
  ) -> Result<Option<u64>, LuaEnqueueError> {
    let targets: &[LuaSessionKind] = match &data {
      LuaEventData::Action { .. }
      | LuaEventData::Key { .. }
      | LuaEventData::Input { .. }
      | LuaEventData::Mouse { .. } => {
        if self.screensaver.token.is_some() {
          &[]
        } else {
          &[LuaSessionKind::Game]
        }
      }
      LuaEventData::Resize { .. } | LuaEventData::Focus { .. } => {
        &[LuaSessionKind::Game, LuaSessionKind::Screensaver]
      }
      LuaEventData::Overlay { .. } => &[LuaSessionKind::Game],
      _ => {
        return Err(LuaEnqueueError::EventNotAllowed {
          target: LuaSessionKind::Game,
          event_type: data.event_type(),
        });
      }
    };
    self.enqueue_targets(frame, data, LuaEventRoute::HandleEvent, targets)
  }

  /// Queue an event only for the live session owning the referenced request or object.
  ///
  /// # Arguments
  ///
  /// * `token` - The token.
  /// * `frame` - The composed terminal-cell frame.
  /// * `data` - The data.
  /// * `route` - The route.
  ///
  /// # Errors
  ///
  /// Return an event-queue rejection when the owning session is stale, absent, or over its queue
  /// budget.
  pub fn push_owned(
    &mut self,
    token: LuaSessionToken,
    frame: u64,
    data: LuaEventData,
    route: LuaEventRoute,
  ) -> Result<Option<u64>, LuaEnqueueError> {
    let Some(active) = self.active_token(token.kind) else {
      return Err(LuaEnqueueError::InactiveSession(token.kind));
    };
    if active != token {
      return Err(LuaEnqueueError::StaleSession(token));
    }
    if token.kind == LuaSessionKind::Game
      && self.screensaver.token.is_some()
      && data.is_interactive()
      && route != LuaEventRoute::InputRelease
    {
      return Err(LuaEnqueueError::EventNotAllowed {
        target: token.kind,
        event_type: data.event_type(),
      });
    }
    if !data.allowed_for(token.kind) {
      return Err(LuaEnqueueError::EventNotAllowed {
        target: token.kind,
        event_type: data.event_type(),
      });
    }
    self.enqueue_targets(frame, data, route, &[token.kind])
  }

  /// Register the session-local request and callback owning an asynchronous task.
  ///
  /// # Arguments
  ///
  /// * `task_id` - The identifier of the asynchronous task.
  /// * `token` - The token.
  /// * `operation` - The operation to execute within the boundary.
  /// * `route` - The route.
  ///
  /// # Errors
  ///
  /// Return a broker error when request ownership conflicts with an existing task or the session
  /// is no longer valid.
  pub fn register_task(
    &mut self,
    task_id: TaskId,
    token: LuaSessionToken,
    operation: LuaTaskOperation,
    route: LuaEventRoute,
  ) -> Result<(), LuaEnqueueError> {
    let Some(active) = self.active_token(token.kind) else {
      return Err(LuaEnqueueError::InactiveSession(token.kind));
    };
    if active != token {
      return Err(LuaEnqueueError::StaleSession(token));
    }
    if let LuaTaskOperation::File {
      kind, virtual_path, ..
    } = &operation
    {
      if !valid_virtual_path(virtual_path) {
        return Err(LuaEnqueueError::InvalidVirtualPath);
      }
      if token.kind == LuaSessionKind::Screensaver && kind.is_write() {
        return Err(LuaEnqueueError::EventNotAllowed {
          target: token.kind,
          event_type: "file",
        });
      }
    }
    if matches!(operation, LuaTaskOperation::Network { .. })
      && self
        .tasks
        .values()
        .filter(|task| {
          task.token == token && matches!(task.operation, LuaTaskOperation::Network { .. })
        })
        .count()
        >= MAX_LUA_NETWORK_TASKS_PER_SESSION
    {
      return Err(LuaEnqueueError::NetworkTaskLimit(token));
    }
    if self.tasks.contains_key(&task_id) {
      return Err(LuaEnqueueError::TaskAlreadyRegistered(task_id));
    }
    self.tasks.insert(
      task_id,
      LuaTaskRoute {
        token,
        route,
        operation,
      },
    );
    Ok(())
  }

  /// Remove ownership routing for an asynchronous task.
  pub fn unregister_task(&mut self, task_id: TaskId) -> bool {
    let removed = self.tasks.remove(&task_id).is_some();
    if removed {
      self.discarded_tasks.insert(task_id);
    }
    removed
  }

  /// Register the live session and callback owning an audio object.
  ///
  /// # Arguments
  ///
  /// * `audio_id` - The playback object identifier.
  /// * `token` - The token.
  /// * `local_id` - The identifier of the local.
  /// * `route` - The route.
  ///
  /// # Errors
  ///
  /// Return a broker error when audio ownership conflicts with an existing registration or the
  /// session is no longer valid.
  pub fn register_audio(
    &mut self,
    audio_id: AudioId,
    token: LuaSessionToken,
    local_id: u64,
    route: LuaEventRoute,
  ) -> Result<(), LuaEnqueueError> {
    let Some(active) = self.active_token(token.kind) else {
      return Err(LuaEnqueueError::InactiveSession(token.kind));
    };
    if active != token {
      return Err(LuaEnqueueError::StaleSession(token));
    }
    if self.audio.contains_key(&audio_id) {
      return Err(LuaEnqueueError::AudioAlreadyRegistered(audio_id));
    }
    self.audio.insert(
      audio_id,
      LuaAudioRoute {
        token,
        local_id,
        route,
      },
    );
    Ok(())
  }

  /// Remove ownership routing for an audio object.
  pub fn unregister_audio(&mut self, audio_id: AudioId) -> bool {
    let removed = self.audio.remove(&audio_id).is_some();
    if removed {
      self.discarded_audio.insert(audio_id);
    }
    removed
  }

  /// Drain tasks detached from sessions so the host can cancel them.
  pub fn take_orphaned_tasks(&mut self) -> Vec<TaskId> {
    std::mem::take(&mut self.orphaned_tasks)
  }

  /// Drain audio identities detached from sessions so the host can release them.
  pub fn take_orphaned_audio(&mut self) -> Vec<AudioId> {
    std::mem::take(&mut self.orphaned_audio)
  }

  /// Resolve scheduler failures once, ignoring already settled business events.
  ///
  /// # Errors
  /// Return an error when the owning event queue overflows.
  pub fn fail_task(
    &mut self,
    id: TaskId,
    code: LuaAsyncErrorCode,
  ) -> Result<Option<u64>, LuaEnqueueError> {
    self.discarded_tasks.remove(&id);
    let Some(task) = self.tasks.remove(&id) else {
      return Ok(None);
    };
    let (source, request_id, i18n_kind) = match task.operation {
      LuaTaskOperation::File { request_id, .. } => (LuaAsyncErrorSource::File, request_id, None),
      LuaTaskOperation::ImageConvert { request_id } => {
        (LuaAsyncErrorSource::Image, request_id, None)
      }
      LuaTaskOperation::I18n {
        request_id, kind, ..
      } => (LuaAsyncErrorSource::I18n, request_id, Some(kind)),
      _ => return Ok(None),
    };
    self.push_owned(
      task.token,
      self.current_frame(),
      LuaEventData::Error(LuaAsyncErrorEvent {
        source,
        request_id,
        i18n_kind,
        code,
      }),
      task.route,
    )
  }
  /// Translate owned asynchronous completion events into session-local Lua events.
  ///
  /// # Errors
  ///
  /// Return an event-queue rejection when an owned terminal event cannot be queued for its live
  /// session.
  pub fn route_service_event(
    &mut self,
    frame: u64,
    event: LuaRoutableEvent<'_>,
  ) -> Result<Option<u64>, LuaEnqueueError> {
    if let LuaRoutableEvent::Audio(event) = event {
      if !event.has_valid_identity() {
        return Ok(None);
      }
      let Some(audio_id) = event.audio_id() else {
        return Ok(None);
      };
      let Some(owner) = self.audio.get(&audio_id).cloned() else {
        if self.discarded_audio.remove(&audio_id) {
          return Err(LuaEnqueueError::StaleAudioEvent(audio_id));
        }
        return Ok(None);
      };
      let Some(data) = translate_audio_event(owner.local_id, event) else {
        return Ok(None);
      };
      return self.push_owned(owner.token, frame, data, owner.route);
    }
    let Some(task_id) = service_event_task_id(event) else {
      return Ok(None);
    };
    let Some(task) = self.tasks.remove(&task_id) else {
      if self.discarded_tasks.remove(&task_id) {
        return Err(LuaEnqueueError::StaleTaskCompletion(task_id));
      }
      return Ok(None);
    };
    let data = translate_task_event(&task.operation, event);
    match data {
      Some(data) => self.push_owned(task.token, frame, data, task.route),
      None => Ok(None),
    }
  }

  /// Extract the current frame's event batch without including events produced by its callbacks.
  pub fn drain_frame(&mut self, kind: LuaSessionKind) -> Vec<LuaEventDelivery> {
    self.queue_mut(kind).drain_frame()
  }

  /// Return the remaining callback allowance in this session's current 60 Hz time window.
  pub fn event_allowance(&mut self, kind: LuaSessionKind, now: std::time::Instant) -> usize {
    let queue = self.queue_mut(kind);
    let window = std::time::Duration::from_secs_f64(1.0 / 60.0);
    if queue
      .dispatch_window
      .is_none_or(|start| now.saturating_duration_since(start) >= window)
    {
      queue.dispatch_window = Some(now);
      queue.dispatched = 0;
    }
    MAX_LUA_EVENTS_PER_FRAME.saturating_sub(queue.dispatched)
  }

  /// Charge one delivery to the active dispatch window.
  pub fn charge_event(&mut self, kind: LuaSessionKind) {
    self.queue_mut(kind).dispatched += 1;
  }

  /// Return an undelivered batch to the front of its session queue in delivery order.
  pub fn requeue_front(
    &mut self,
    kind: LuaSessionKind,
    deliveries: impl IntoIterator<Item = LuaEventDelivery>,
  ) {
    let mut deliveries = deliveries.into_iter().collect::<Vec<_>>();
    let queue = self.queue_mut(kind);
    let remaining = MAX_LUA_PENDING_EVENTS.saturating_sub(queue.events.len());
    if deliveries.len() > remaining {
      queue.overflowed = true;
      deliveries.truncate(remaining);
    }
    while let Some(delivery) = deliveries.pop() {
      queue.events.push_front(delivery);
    }
  }

  /// Discard queued action events when the script loses action input ownership.
  pub fn clear_pending_actions(&mut self, kind: LuaSessionKind) {
    self.queue_mut(kind).events.retain(|delivery| {
      delivery.route == LuaEventRoute::InputRelease
        || matches!(
          delivery.event.data,
          LuaEventData::Action {
            state: crate::LuaActionState::Released,
            ..
          }
        )
        || !matches!(delivery.event.data, LuaEventData::Action { .. })
    });
  }

  /// Discard queued interactive input when a host overlay takes ownership.
  pub fn clear_pending_interactive(&mut self, kind: LuaSessionKind) {
    self.queue_mut(kind).events.retain(|delivery| {
      delivery.route == LuaEventRoute::InputRelease
        || !matches!(
          delivery.event.data,
          LuaEventData::Action { .. }
            | LuaEventData::Key { .. }
            | LuaEventData::Input { .. }
            | LuaEventData::Mouse { .. }
            | LuaEventData::HitArea(_)
            | LuaEventData::Hyperlink(_)
            | LuaEventData::Markdown(_)
            | LuaEventData::TextInput(_)
            | LuaEventData::ScrollBox(_)
        )
    });
  }

  /// Remove stale raw keyboard input while preserving balanced closing releases.
  pub fn clear_pending_keys(&mut self, kind: LuaSessionKind) {
    self.queue_mut(kind).events.retain(|delivery| {
      delivery.route == LuaEventRoute::InputRelease
        || !matches!(delivery.event.data, LuaEventData::Key { .. })
    });
  }

  /// Extract closing releases before ordinary input or lifecycle boundaries.
  pub fn take_input_releases(&mut self, kind: LuaSessionKind) -> Vec<LuaEventDelivery> {
    let queue = self.queue_mut(kind);
    let mut releases = Vec::new();
    queue.events.retain(|delivery| {
      if delivery.route == LuaEventRoute::InputRelease {
        releases.push(delivery.clone());
        false
      } else {
        true
      }
    });
    releases
  }

  /// Return the number of pending events queued for the selected live session.
  pub fn pending_len(&self, kind: LuaSessionKind) -> usize {
    self.queue(kind).events.len()
  }

  /// Drain the sessions whose queues exceeded their allowed event budget.
  pub fn take_overflowed_sessions(&mut self) -> Vec<LuaSessionToken> {
    let mut tokens = Vec::new();
    for queue in [&mut self.game, &mut self.screensaver] {
      if queue.overflowed {
        queue.overflowed = false;
        if let Some(token) = queue.token {
          tokens.push(token);
        }
      }
    }
    tokens
  }

  fn enqueue_targets(
    &mut self,
    frame: u64,
    data: LuaEventData,
    route: LuaEventRoute,
    targets: &[LuaSessionKind],
  ) -> Result<Option<u64>, LuaEnqueueError> {
    let active_targets: Vec<LuaSessionKind> = targets
      .iter()
      .copied()
      .filter(|kind| self.active_token(*kind).is_some())
      .collect();
    if active_targets.is_empty() {
      return Ok(None);
    }
    let sequence = self.next_sequence;
    self.next_sequence = self.next_sequence.saturating_add(1);
    let delivery = LuaEventDelivery {
      event: LuaRuntimeEvent {
        sequence,
        frame,
        data,
      },
      route,
    };
    let mut first_overflow = None;
    for target in active_targets {
      if let Err(token) = self.queue_mut(target).push(delivery.clone()) {
        first_overflow.get_or_insert(token);
      }
    }
    match first_overflow {
      Some(token) => Err(LuaEnqueueError::QueueOverflow(token)),
      None => Ok(Some(sequence)),
    }
  }

  fn active_token(&self, kind: LuaSessionKind) -> Option<LuaSessionToken> {
    self.queue(kind).token
  }

  fn queue(&self, kind: LuaSessionKind) -> &SessionQueue {
    match kind {
      LuaSessionKind::Game => &self.game,
      LuaSessionKind::Screensaver => &self.screensaver,
    }
  }

  fn queue_mut(&mut self, kind: LuaSessionKind) -> &mut SessionQueue {
    match kind {
      LuaSessionKind::Game => &mut self.game,
      LuaSessionKind::Screensaver => &mut self.screensaver,
    }
  }
}

fn translate_audio_event(local_id: u64, event: &AudioAsyncEvent) -> Option<LuaEventData> {
  let (kind, duration, position, error) = match event {
    AudioAsyncEvent::Ready { duration, .. } => {
      (LuaAudioEventKind::Ready, Some(*duration), None, None)
    }
    AudioAsyncEvent::Started { position, .. } => {
      (LuaAudioEventKind::Started, None, Some(*position), None)
    }
    AudioAsyncEvent::Paused { position, .. } => {
      (LuaAudioEventKind::Paused, None, Some(*position), None)
    }
    AudioAsyncEvent::Resumed { position, .. } => {
      (LuaAudioEventKind::Resumed, None, Some(*position), None)
    }
    AudioAsyncEvent::Stopped { .. } => (LuaAudioEventKind::Stopped, None, None, None),
    AudioAsyncEvent::Finished { duration, .. } => (
      LuaAudioEventKind::Finished,
      Some(*duration),
      Some(*duration),
      None,
    ),
    AudioAsyncEvent::Failed { error, .. } => (
      LuaAudioEventKind::Failed,
      None,
      None,
      Some(sanitize_audio_error(error.code)),
    ),
    AudioAsyncEvent::BackendFailed { .. }
    | AudioAsyncEvent::CaptureSaved { .. }
    | AudioAsyncEvent::CaptureFailed { .. } => return None,
  };
  Some(LuaEventData::Audio(LuaAudioEvent {
    id: local_id,
    kind,
    duration_ms: duration.map(duration_millis),
    position_ms: position.map(duration_millis),
    error,
  }))
}

fn duration_millis(duration: std::time::Duration) -> u64 {
  duration.as_millis().min(u64::MAX as u128) as u64
}

fn sanitize_audio_error(code: AudioErrorCode) -> LuaEventError {
  let code = match code {
    AudioErrorCode::InvalidId
    | AudioErrorCode::InvalidVolume
    | AudioErrorCode::InvalidState
    | AudioErrorCode::TypeInUse
    | AudioErrorCode::InvalidPath => LuaEventErrorCode::InvalidRequest,
    AudioErrorCode::NotFound => LuaEventErrorCode::NotFound,
    AudioErrorCode::PermissionDenied => LuaEventErrorCode::PermissionDenied,
    AudioErrorCode::TooLarge => LuaEventErrorCode::TooLarge,
    AudioErrorCode::Unsupported => LuaEventErrorCode::Unsupported,
    AudioErrorCode::Decode => LuaEventErrorCode::Decode,
    AudioErrorCode::BackendUnavailable => LuaEventErrorCode::BackendUnavailable,
    AudioErrorCode::RuntimeClosed | AudioErrorCode::Internal => LuaEventErrorCode::Internal,
  };
  LuaEventError::sanitized(code)
}

impl Default for LuaEventBroker {
  fn default() -> Self {
    Self::new()
  }
}

fn valid_virtual_path(path: &str) -> bool {
  SafeRelativePath::is_normalized(path)
}

fn service_event_task_id(event: LuaRoutableEvent<'_>) -> Option<TaskId> {
  match event {
    LuaRoutableEvent::File(event) => Some(match event {
      FileEvent::ReadTextFinished { task_id, .. }
      | FileEvent::WriteTextFinished { task_id, .. }
      | FileEvent::ReadBytesFinished { task_id, .. }
      | FileEvent::WriteBytesFinished { task_id, .. }
      | FileEvent::LuaReadTextFinished { task_id, .. }
      | FileEvent::LuaWriteTextFinished { task_id, .. }
      | FileEvent::LuaListDirFinished { task_id, .. }
      | FileEvent::LuaCreateDirFinished { task_id, .. }
      | FileEvent::LuaRemoveFinished { task_id, .. }
      | FileEvent::LuaI18nFinished { task_id, .. }
      | FileEvent::Failed { task_id, .. } => *task_id,
    }),
    LuaRoutableEvent::Image(event) => Some(match event {
      ImageEvent::ConvertFinished { task_id, .. } | ImageEvent::Failed { task_id, .. } => *task_id,
    }),
    LuaRoutableEvent::Network(event) => match event {
      NetworkEvent::Started { .. } => None,
      NetworkEvent::Finished { task_id, .. }
      | NetworkEvent::Failed { task_id, .. }
      | NetworkEvent::Cancelled { task_id, .. } => Some(*task_id),
    },
    LuaRoutableEvent::Time(TimeAsyncEvent::SleepFinished { task_id, .. }) => Some(*task_id),
    _ => None,
  }
}

fn map_file_error(code: FileErrorCode) -> LuaAsyncErrorCode {
  match code {
    FileErrorCode::PermissionDenied => LuaAsyncErrorCode::PermissionDenied,
    FileErrorCode::NotFound => LuaAsyncErrorCode::NotFound,
    FileErrorCode::Timeout => LuaAsyncErrorCode::Timeout,
    FileErrorCode::Conflict => LuaAsyncErrorCode::Conflict,
    FileErrorCode::TooLarge => LuaAsyncErrorCode::TooLarge,
    FileErrorCode::Unsupported => LuaAsyncErrorCode::Unsupported,
    FileErrorCode::InvalidContent => LuaAsyncErrorCode::UnprocessableContent,
    FileErrorCode::Cancelled => LuaAsyncErrorCode::Cancelled,
    FileErrorCode::Io => LuaAsyncErrorCode::Io,
  }
}

fn map_image_error(code: ImageErrorCode) -> LuaAsyncErrorCode {
  match code {
    ImageErrorCode::PermissionDenied => LuaAsyncErrorCode::PermissionDenied,
    ImageErrorCode::NotFound => LuaAsyncErrorCode::NotFound,
    ImageErrorCode::Timeout => LuaAsyncErrorCode::Timeout,
    ImageErrorCode::Conflict => LuaAsyncErrorCode::Conflict,
    ImageErrorCode::TooLarge => LuaAsyncErrorCode::TooLarge,
    ImageErrorCode::Unsupported => LuaAsyncErrorCode::Unsupported,
    ImageErrorCode::DecodeFailed => LuaAsyncErrorCode::UnprocessableContent,
    ImageErrorCode::Cancelled => LuaAsyncErrorCode::Cancelled,
    ImageErrorCode::Io => LuaAsyncErrorCode::Io,
  }
}

fn translate_task_event(
  operation: &LuaTaskOperation,
  event: LuaRoutableEvent<'_>,
) -> Option<LuaEventData> {
  let failure = |request_id, source, code, i18n_kind| {
    Some(LuaEventData::Error(LuaAsyncErrorEvent {
      request_id,
      source,
      code,
      i18n_kind,
    }))
  };
  match (operation, event) {
    (
      LuaTaskOperation::I18n {
        request_id,
        kind,
        language_code: _,
        callback_language_code: _,
      },
      LuaRoutableEvent::File(FileEvent::LuaI18nFinished {
        language_code: actual_language_code,
        callback_language_code: actual_callback_language_code,
        namespaces,
        ..
      }),
    ) => Some(LuaEventData::I18n(LuaI18nEvent {
      request_id: *request_id,
      kind: *kind,
      language_code: actual_language_code.clone(),
      callback_language_code: actual_callback_language_code.clone(),
      namespaces: Some(namespaces.clone()),
    })),
    (
      LuaTaskOperation::I18n {
        request_id, kind, ..
      },
      event,
    ) => failure(
      *request_id,
      LuaAsyncErrorSource::I18n,
      match event {
        LuaRoutableEvent::File(FileEvent::Failed { code, .. }) => map_file_error(*code),
        _ => LuaAsyncErrorCode::Internal,
      },
      Some(*kind),
    ),
    (
      LuaTaskOperation::File {
        request_id,
        kind,
        virtual_path,
      },
      LuaRoutableEvent::File(event),
    ) => {
      let outcome = match (kind, event) {
        (LuaFileOperation::ReadText, FileEvent::ReadTextFinished { text, .. }) => {
          LuaFileOutcome::Text(text.clone())
        }
        (LuaFileOperation::ReadBytes, FileEvent::ReadBytesFinished { bytes, .. }) => {
          LuaFileOutcome::Bytes(bytes.clone())
        }
        (LuaFileOperation::WriteText, FileEvent::WriteTextFinished { .. })
        | (LuaFileOperation::WriteBytes, FileEvent::WriteBytesFinished { .. }) => {
          LuaFileOutcome::Written
        }
        (LuaFileOperation::ReadText, FileEvent::LuaReadTextFinished { text, .. }) => {
          LuaFileOutcome::Text(text.clone())
        }
        (LuaFileOperation::WriteText, FileEvent::LuaWriteTextFinished { .. }) => {
          LuaFileOutcome::Written
        }
        (LuaFileOperation::ListDir, FileEvent::LuaListDirFinished { entries, .. }) => {
          LuaFileOutcome::Entries(
            entries
              .iter()
              .map(|entry| LuaFileEntry {
                path: entry.path.clone(),
                file_type: entry.file_type.clone(),
              })
              .collect(),
          )
        }
        (LuaFileOperation::CreateDir, FileEvent::LuaCreateDirFinished { .. }) => {
          LuaFileOutcome::DirectoryCreated
        }
        (LuaFileOperation::Remove, FileEvent::LuaRemoveFinished { .. }) => LuaFileOutcome::Removed,
        (_, FileEvent::Failed { code, .. }) => {
          return failure(
            *request_id,
            LuaAsyncErrorSource::File,
            map_file_error(*code),
            None,
          );
        }
        _ => {
          return failure(
            *request_id,
            LuaAsyncErrorSource::File,
            LuaAsyncErrorCode::Internal,
            None,
          );
        }
      };
      Some(LuaEventData::File(LuaFileEvent {
        request_id: *request_id,
        kind: *kind,
        path: virtual_path.clone(),
        outcome,
      }))
    }
    (
      LuaTaskOperation::ImageConvert { request_id },
      LuaRoutableEvent::Image(ImageEvent::ConvertFinished { output, .. }),
    ) => Some(LuaEventData::Image(LuaImageEvent {
      request_id: *request_id,
      outcome: LuaImageOutcome::Converted(output.clone()),
    })),
    (LuaTaskOperation::File { request_id, .. }, _) => failure(
      *request_id,
      LuaAsyncErrorSource::File,
      LuaAsyncErrorCode::Internal,
      None,
    ),
    (LuaTaskOperation::ImageConvert { request_id }, event) => failure(
      *request_id,
      LuaAsyncErrorSource::Image,
      match event {
        LuaRoutableEvent::Image(ImageEvent::Failed { code, .. }) => map_image_error(*code),
        _ => LuaAsyncErrorCode::Internal,
      },
      None,
    ),
    (
      LuaTaskOperation::Network {
        request_id,
        method,
        original_url,
        response_mode,
      },
      LuaRoutableEvent::Network(NetworkEvent::Finished { response, .. }),
    ) => Some(LuaEventData::Network(LuaNetworkEvent {
      request_id: *request_id,
      method: *method,
      url: original_url.clone(),
      outcome: LuaNetworkOutcome::Response {
        final_url: response.final_url.clone(),
        status: response.status,
        headers: response.headers.clone(),
        body: match (&response.body, response_mode) {
          (NetworkResponseBody::Text(text), NetworkResponseMode::Text) => {
            LuaNetworkBody::Text(text.clone())
          }
          (NetworkResponseBody::Bytes(bytes), NetworkResponseMode::Bytes) => {
            LuaNetworkBody::Bytes(bytes.clone())
          }
          _ => {
            return Some(LuaEventData::Network(LuaNetworkEvent {
              request_id: *request_id,
              method: *method,
              url: original_url.clone(),
              outcome: LuaNetworkOutcome::Failed(LuaEventError::sanitized(
                LuaEventErrorCode::Internal,
              )),
            }));
          }
        },
      },
    })),
    (
      LuaTaskOperation::Network {
        request_id,
        method,
        original_url,
        ..
      },
      LuaRoutableEvent::Network(NetworkEvent::Failed { error, .. }),
    ) => Some(LuaEventData::Network(LuaNetworkEvent {
      request_id: *request_id,
      method: *method,
      url: original_url.clone(),
      outcome: LuaNetworkOutcome::Failed(sanitize_network_error(error)),
    })),
    (
      LuaTaskOperation::Network {
        request_id,
        method,
        original_url,
        ..
      },
      LuaRoutableEvent::Network(NetworkEvent::Cancelled { .. }),
    ) => Some(LuaEventData::Network(LuaNetworkEvent {
      request_id: *request_id,
      method: *method,
      url: original_url.clone(),
      outcome: LuaNetworkOutcome::Failed(sanitize_network_error(&NetworkError::at(
        NetworkErrorCode::Cancelled,
        "cancel",
      ))),
    })),
    (
      LuaTaskOperation::Sleep { id },
      LuaRoutableEvent::Time(TimeAsyncEvent::SleepFinished { .. }),
    ) => Some(LuaEventData::Timer(LuaTimerEvent {
      id: *id,
      timer_kind: LuaTimerKind::Sleep,
      kind: LuaTimerEventKind::Finished,
      executed_count: None,
      object_id: None,
      revision: None,
    })),
    _ => None,
  }
}

#[cfg(test)]
mod tests {
  use std::path::PathBuf;

  use super::*;
  use crate::{LuaActionState, LuaSessionKind};
  use tg_core_audio::{AudioError, AudioPoolId};
  use tg_core_input::{KeyState, MouseEvent, MouseEventKind};

  fn token(kind: LuaSessionKind, generation: u64) -> LuaSessionToken {
    LuaSessionToken { kind, generation }
  }

  #[test]
  fn system_routing_matches_game_and_screensaver_rules() {
    let game = token(LuaSessionKind::Game, 1);
    let screen = token(LuaSessionKind::Screensaver, 1);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(game), None);
    broker
      .push_system(
        1,
        LuaEventData::Action {
          action: "jump".to_string(),
          state: LuaActionState::from(KeyState::Pressed),
        },
      )
      .unwrap();
    assert_eq!(broker.pending_len(LuaSessionKind::Game), 1);

    broker.synchronize_sessions(Some(game), Some(screen));
    broker
      .push_system(
        2,
        LuaEventData::mouse(MouseEvent {
          kind: MouseEventKind::Move,
          button: None,
          scroll: None,
          x: 3,
          y: 4,
        }),
      )
      .unwrap();
    assert_eq!(broker.pending_len(LuaSessionKind::Game), 1);
    assert_eq!(broker.pending_len(LuaSessionKind::Screensaver), 0);

    broker
      .push_system(
        3,
        LuaEventData::Resize {
          width: 120,
          height: 40,
        },
      )
      .unwrap();
    assert_eq!(broker.pending_len(LuaSessionKind::Game), 2);
    assert_eq!(broker.pending_len(LuaSessionKind::Screensaver), 1);
  }

  #[test]
  fn requeued_input_keeps_the_pending_budget_and_reports_session_overflow() {
    let game = token(LuaSessionKind::Game, 1);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(game), None);
    broker
      .push_owned(
        game,
        1,
        LuaEventData::Focus { gained: true },
        LuaEventRoute::HandleEvent,
      )
      .unwrap();
    let old = broker.drain_frame(LuaSessionKind::Game);
    for i in 0..MAX_LUA_PENDING_EVENTS {
      broker
        .push_owned(
          game,
          2,
          LuaEventData::Action {
            action: format!("a{i}"),
            state: LuaActionState::Pressed,
          },
          LuaEventRoute::Input { generation: 0 },
        )
        .unwrap();
    }
    broker.requeue_front(LuaSessionKind::Game, old);
    assert_eq!(
      broker.pending_len(LuaSessionKind::Game),
      MAX_LUA_PENDING_EVENTS
    );
    assert_eq!(broker.take_overflowed_sessions(), [game]);
  }

  #[test]
  fn raw_key_tap_edges_are_not_coalesced_when_the_frame_budget_is_exceeded() {
    let game = token(LuaSessionKind::Game, 1);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(game), None);
    for i in 0..200 {
      let state = if i % 2 == 0 {
        LuaActionState::Pressed
      } else {
        LuaActionState::Released
      };
      broker
        .push_owned(
          game,
          1,
          LuaEventData::Key {
            key: "esc".into(),
            state,
          },
          LuaEventRoute::Input { generation: 0 },
        )
        .unwrap();
    }
    let mut batch = broker.drain_frame(LuaSessionKind::Game);
    assert_eq!(batch.len(), MAX_LUA_EVENTS_PER_FRAME);
    batch.extend(broker.drain_frame(LuaSessionKind::Game));
    assert_eq!(batch.len(), 200);
    for (i, delivery) in batch.iter().enumerate() {
      assert!(
        matches!(delivery.event.data,LuaEventData::Key {state,..} if state == if i % 2 == 0 {LuaActionState::Pressed} else {LuaActionState::Released})
      );
    }
  }

  #[test]
  fn closing_releases_survive_overlay_cleanup_and_session_replacement_discards_them() {
    let game = token(LuaSessionKind::Game, 1);
    let screen = token(LuaSessionKind::Screensaver, 1);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(game), Some(screen));
    let key = |state| LuaEventData::Key {
      key: "esc".into(),
      state,
    };
    assert!(matches!(
      broker.push_owned(
        game,
        1,
        key(LuaActionState::Pressed),
        LuaEventRoute::Input { generation: 0 }
      ),
      Err(LuaEnqueueError::EventNotAllowed { .. })
    ));
    broker
      .push_owned(
        game,
        1,
        key(LuaActionState::Released),
        LuaEventRoute::InputRelease,
      )
      .unwrap();
    broker.clear_pending_actions(LuaSessionKind::Game);
    broker.clear_pending_keys(LuaSessionKind::Game);
    broker.clear_pending_interactive(LuaSessionKind::Game);
    broker
      .push_system(1, LuaEventData::Overlay { started: true })
      .unwrap();
    let batch = broker.drain_frame(LuaSessionKind::Game);
    assert_eq!(batch.len(), 2);
    assert_eq!(batch[0].route, LuaEventRoute::InputRelease);
    assert!(matches!(
      batch[1].event.data,
      LuaEventData::Overlay { started: true }
    ));
    broker.requeue_front(LuaSessionKind::Game, batch);
    broker.synchronize_sessions(Some(token(LuaSessionKind::Game, 2)), None);
    assert!(broker.drain_frame(LuaSessionKind::Game).is_empty());
  }

  #[test]
  fn overlay_boundary_clears_pending_game_interactions_before_lifecycle_event() {
    let game = token(LuaSessionKind::Game, 1);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(game), None);
    broker
      .push_system(
        1,
        LuaEventData::Action {
          action: "jump".to_string(),
          state: LuaActionState::Pressed,
        },
      )
      .unwrap();
    broker.clear_pending_interactive(LuaSessionKind::Game);
    broker
      .push_system(1, LuaEventData::Overlay { started: true })
      .unwrap();

    let events = broker.drain_frame(LuaSessionKind::Game);
    assert_eq!(events.len(), 1);
    assert!(matches!(
      events[0].event.data,
      LuaEventData::Overlay { started: true }
    ));
  }

  #[test]
  fn clearing_script_actions_preserves_non_action_lua_events() {
    let game = token(LuaSessionKind::Game, 1);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(game), None);
    broker
      .push_system(
        1,
        LuaEventData::Action {
          action: "jump".to_string(),
          state: LuaActionState::Pressed,
        },
      )
      .unwrap();
    broker
      .push_system(
        1,
        LuaEventData::Resize {
          width: 100,
          height: 30,
        },
      )
      .unwrap();
    broker
      .push_system(1, LuaEventData::Overlay { started: true })
      .unwrap();

    broker.clear_pending_actions(LuaSessionKind::Game);

    let events = broker.drain_frame(LuaSessionKind::Game);
    assert_eq!(events.len(), 2);
    assert!(matches!(events[0].event.data, LuaEventData::Resize { .. }));
    assert!(matches!(
      events[1].event.data,
      LuaEventData::Overlay { started: true }
    ));
  }

  #[test]
  fn screensaver_filters_interaction_and_write_events_by_owner() {
    let game = token(LuaSessionKind::Game, 1);
    let screen = token(LuaSessionKind::Screensaver, 1);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(game), Some(screen));

    let game_ui = LuaEventData::ScrollBox(super::super::LuaScrollBoxEvent { id: 1, x: 2, y: 3 });
    assert!(matches!(
      broker.push_owned(game, 1, game_ui, LuaEventRoute::HandleEvent),
      Err(LuaEnqueueError::EventNotAllowed {
        target: LuaSessionKind::Game,
        event_type: "scrollbox"
      })
    ));
    assert!(matches!(
      broker.push_owned(
        screen,
        1,
        LuaEventData::File(LuaFileEvent {
          request_id: 1,
          kind: LuaFileOperation::WriteText,
          path: "storage/save.txt".to_string(),
          outcome: LuaFileOutcome::Written,
        }),
        LuaEventRoute::HandleEvent,
      ),
      Err(LuaEnqueueError::EventNotAllowed {
        target: LuaSessionKind::Screensaver,
        event_type: "file"
      })
    ));

    broker
      .push_owned(
        screen,
        1,
        LuaEventData::File(LuaFileEvent {
          request_id: 2,
          kind: LuaFileOperation::ReadText,
          path: "assets/story.txt".to_string(),
          outcome: LuaFileOutcome::Text("safe".to_string()),
        }),
        LuaEventRoute::HandleEvent,
      )
      .unwrap();
    broker
      .push_owned(
        game,
        1,
        LuaEventData::Network(LuaNetworkEvent {
          request_id: 3,
          method: NetworkMethod::Get,
          url: "https://example.invalid".to_string(),
          outcome: LuaNetworkOutcome::Response {
            final_url: "https://example.invalid".to_string(),
            status: 200,
            headers: std::collections::BTreeMap::new(),
            body: LuaNetworkBody::Text("background".to_string()),
          },
        }),
        LuaEventRoute::HandleEvent,
      )
      .unwrap();
    assert_eq!(broker.pending_len(LuaSessionKind::Game), 1);
    assert_eq!(broker.pending_len(LuaSessionKind::Screensaver), 1);
  }

  #[test]
  fn dispatch_budget_uses_time_and_resets_with_session_identity() {
    let game = LuaSessionKind::Game;
    let saver = LuaSessionKind::Screensaver;
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(token(game, 1)), Some(token(saver, 1)));
    let start = std::time::Instant::now();
    assert_eq!(broker.event_allowance(game, start), 128);
    for _ in 0..128 {
      broker.charge_event(game);
    }
    for ms in [1, 4, 8, 16] {
      assert_eq!(
        broker.event_allowance(game, start + std::time::Duration::from_millis(ms)),
        0
      );
    }
    assert_eq!(broker.event_allowance(saver, start), 128);
    assert_eq!(
      broker.event_allowance(game, start + std::time::Duration::from_millis(17)),
      128
    );
    broker.charge_event(game);
    broker.synchronize_sessions(Some(token(game, 2)), Some(token(saver, 1)));
    assert_eq!(
      broker.event_allowance(game, start + std::time::Duration::from_millis(18)),
      128
    );
  }

  #[test]
  fn frame_drain_is_limited_per_session_and_preserves_fifo() {
    let game = token(LuaSessionKind::Game, 1);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(game), None);
    for index in 0..(MAX_LUA_EVENTS_PER_FRAME + 5) {
      broker
        .push_system(
          index as u64,
          LuaEventData::Action {
            action: format!("action_{index}"),
            state: LuaActionState::Pressed,
          },
        )
        .unwrap();
    }

    let first = broker.drain_frame(LuaSessionKind::Game);
    assert_eq!(first.len(), MAX_LUA_EVENTS_PER_FRAME);
    assert!(
      first
        .windows(2)
        .all(|pair| pair[0].event.sequence < pair[1].event.sequence)
    );
    assert_eq!(broker.pending_len(LuaSessionKind::Game), 5);
  }

  #[test]
  fn queue_coalesces_high_frequency_events_and_faults_at_the_hard_limit() {
    let game = token(LuaSessionKind::Game, 1);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(game), None);

    for x in 0..100 {
      broker
        .push_system(
          1,
          LuaEventData::mouse(MouseEvent {
            kind: MouseEventKind::Move,
            button: None,
            scroll: None,
            x,
            y: 0,
          }),
        )
        .unwrap();
    }
    assert_eq!(broker.pending_len(LuaSessionKind::Game), 1);
    assert!(matches!(
      broker
        .drain_frame(LuaSessionKind::Game)
        .pop()
        .unwrap()
        .event
        .data,
      LuaEventData::Mouse { x: 99, .. }
    ));

    for index in 0..MAX_LUA_PENDING_EVENTS {
      broker
        .push_system(
          2,
          LuaEventData::Action {
            action: format!("action_{index}"),
            state: LuaActionState::Pressed,
          },
        )
        .unwrap();
    }
    assert!(matches!(
      broker.push_system(
        2,
        LuaEventData::Action {
          action: "overflow".to_string(),
          state: LuaActionState::Pressed,
        },
      ),
      Err(LuaEnqueueError::QueueOverflow(actual)) if actual == game
    ));
    assert_eq!(broker.take_overflowed_sessions(), vec![game]);
  }

  #[test]
  fn service_results_require_matching_session_ownership_and_hide_host_paths() {
    let game = token(LuaSessionKind::Game, 4);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(game), None);
    broker
      .register_task(
        TaskId(88),
        game,
        LuaTaskOperation::File {
          request_id: 3,
          kind: LuaFileOperation::ReadText,
          virtual_path: "assets/story.txt".to_string(),
        },
        LuaEventRoute::HandleEvent,
      )
      .unwrap();
    broker
      .route_service_event(
        7,
        LuaRoutableEvent::File(&FileEvent::ReadTextFinished {
          task_id: TaskId(88),
          path: PathBuf::from(r"C:\private\story.txt"),
          text: "hello".to_string(),
        }),
      )
      .unwrap();
    let event = broker
      .drain_frame(LuaSessionKind::Game)
      .pop()
      .unwrap()
      .event;
    assert!(matches!(
      event.data,
      LuaEventData::File(LuaFileEvent {
        request_id: 3,
        path,
        outcome: LuaFileOutcome::Text(text),
        ..
      }) if path == "assets/story.txt" && text == "hello"
    ));
  }

  #[test]
  fn async_failures_use_typed_codes_and_only_reach_the_owning_session() {
    let game = token(LuaSessionKind::Game, 1);
    let screen = token(LuaSessionKind::Screensaver, 1);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(game), Some(screen));
    let path = PathBuf::from(r"C:\private\assets\secret");
    let diagnostic = format!("internal task 99: {}", path.display());
    let file_operation = || LuaTaskOperation::File {
      request_id: 1,
      kind: LuaFileOperation::ReadText,
      virtual_path: "secret".into(),
    };
    let i18n_operation = LuaTaskOperation::I18n {
      request_id: 1,
      kind: LuaI18nEventKind::Reloaded,
      language_code: "zh_cn".into(),
      callback_language_code: "en_us".into(),
    };

    let mut cases = [
      (FileErrorCode::PermissionDenied, 403),
      (FileErrorCode::NotFound, 404),
      (FileErrorCode::Timeout, 408),
      (FileErrorCode::Conflict, 409),
      (FileErrorCode::TooLarge, 413),
      (FileErrorCode::Unsupported, 415),
      (FileErrorCode::InvalidContent, 422),
      (FileErrorCode::Cancelled, 499),
      (FileErrorCode::Io, 503),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (code, expected))| {
      let task_id = TaskId(index as u64 + 1);
      (
        task_id,
        file_operation(),
        FileEvent::Failed {
          task_id,
          path: path.clone(),
          code,
          error: diagnostic.clone(),
        },
        "file",
        expected,
      )
    })
    .collect::<Vec<_>>();
    cases.push((
      TaskId(10),
      i18n_operation,
      FileEvent::Failed {
        task_id: TaskId(10),
        path: path.clone(),
        code: FileErrorCode::InvalidContent,
        error: diagnostic.clone(),
      },
      "i18n",
      422,
    ));
    cases.push((
      TaskId(11),
      file_operation(),
      FileEvent::LuaRemoveFinished {
        task_id: TaskId(11),
        path,
      },
      "file",
      500,
    ));

    fn verify(
      broker: &mut LuaEventBroker,
      screen: LuaSessionToken,
      task_id: TaskId,
      operation: LuaTaskOperation,
      result: LuaRoutableEvent<'_>,
      source: &str,
      code: u16,
    ) {
      let lua = mlua::Lua::new();
      broker
        .register_task(task_id, screen, operation, LuaEventRoute::HandleEvent)
        .unwrap();
      assert!(broker.route_service_event(12, result).unwrap().is_some());
      assert!(broker.route_service_event(12, result).unwrap().is_none());
      assert!(broker.drain_frame(LuaSessionKind::Game).is_empty());
      let deliveries = broker.drain_frame(LuaSessionKind::Screensaver);
      assert_eq!(deliveries.len(), 1);
      let event = &deliveries[0].event.data;
      assert_eq!(event.event_type(), "error");
      let data = event.to_lua_table(&lua).unwrap();
      assert_eq!(data.get::<String>("type").unwrap(), source);
      assert_eq!(data.get::<String>("id").unwrap(), format!("{source}_001"));
      assert_eq!(data.get::<u16>("code").unwrap(), code);
      let message = data.get::<String>("message").unwrap();
      assert!(!message.contains("secret") && !message.contains("99"));
      if source == "i18n" {
        assert!(matches!(
          event,
          LuaEventData::Error(LuaAsyncErrorEvent {
            i18n_kind: Some(LuaI18nEventKind::Reloaded),
            ..
          })
        ));
      }
    }
    for (task_id, operation, event, source, code) in &cases {
      verify(
        &mut broker,
        screen,
        *task_id,
        operation.clone(),
        LuaRoutableEvent::File(event),
        *source,
        *code,
      );
    }
    for (code, expected) in [
      (ImageErrorCode::NotFound, 404),
      (ImageErrorCode::TooLarge, 413),
      (ImageErrorCode::DecodeFailed, 422),
    ] {
      let event = ImageEvent::Failed {
        task_id: TaskId(12),
        code,
        error: diagnostic.clone(),
      };
      verify(
        &mut broker,
        screen,
        TaskId(12),
        LuaTaskOperation::ImageConvert { request_id: 1 },
        LuaRoutableEvent::Image(&event),
        "image",
        expected,
      );
    }
  }

  #[test]
  fn directory_service_results_translate_to_file_terminal_events() {
    let game = token(LuaSessionKind::Game, 5);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(game), None);
    for (task_id, request_id, kind, event) in [
      (
        TaskId(89),
        4,
        LuaFileOperation::CreateDir,
        FileEvent::LuaCreateDirFinished {
          task_id: TaskId(89),
          path: PathBuf::from(r"C:\private\created"),
        },
      ),
      (
        TaskId(90),
        5,
        LuaFileOperation::Remove,
        FileEvent::LuaRemoveFinished {
          task_id: TaskId(90),
          path: PathBuf::from(r"C:\private\removed"),
        },
      ),
      (
        TaskId(91),
        6,
        LuaFileOperation::Remove,
        FileEvent::Failed {
          task_id: TaskId(91),
          path: PathBuf::from(r"C:\private\non-empty"),
          code: FileErrorCode::Conflict,
          error: "directory is not empty".to_string(),
        },
      ),
    ] {
      let route = if request_id == 6 {
        LuaEventRoute::Callback(LuaEventCallbackId(7))
      } else {
        LuaEventRoute::HandleEvent
      };
      broker
        .register_task(
          task_id,
          game,
          LuaTaskOperation::File {
            request_id,
            kind,
            virtual_path: format!("directory-{request_id}"),
          },
          route,
        )
        .unwrap();
      broker
        .route_service_event(8, LuaRoutableEvent::File(&event))
        .unwrap();
    }

    let events = broker.drain_frame(LuaSessionKind::Game);
    assert!(matches!(
      &events[0].event.data,
      LuaEventData::File(LuaFileEvent {
        request_id: 4,
        kind: LuaFileOperation::CreateDir,
        path,
        outcome: LuaFileOutcome::DirectoryCreated,
      }) if path == "directory-4"
    ));
    assert!(matches!(
      &events[1].event.data,
      LuaEventData::File(LuaFileEvent {
        request_id: 5,
        kind: LuaFileOperation::Remove,
        path,
        outcome: LuaFileOutcome::Removed,
      }) if path == "directory-5"
    ));
    assert!(matches!(
      &events[2].event.data,
      LuaEventData::Error(LuaAsyncErrorEvent {
        request_id: 6,
        source: LuaAsyncErrorSource::File,
        code: LuaAsyncErrorCode::Conflict,
        i18n_kind: None,
      })
    ));
    assert_eq!(
      events[2].route,
      LuaEventRoute::Callback(LuaEventCallbackId(7))
    );
  }

  #[test]
  fn task_registration_rejects_unsafe_virtual_paths_and_screensaver_writes() {
    let game = token(LuaSessionKind::Game, 1);
    let screen = token(LuaSessionKind::Screensaver, 1);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(game), Some(screen));

    for path in ["", "../secret.txt", "/absolute.txt", r"C:\secret.txt"] {
      assert!(matches!(
        broker.register_task(
          TaskId(10),
          game,
          LuaTaskOperation::File {
            request_id: 1,
            kind: LuaFileOperation::ReadText,
            virtual_path: path.to_string(),
          },
          LuaEventRoute::HandleEvent,
        ),
        Err(LuaEnqueueError::InvalidVirtualPath)
      ));
    }
    assert!(matches!(
      broker.register_task(
        TaskId(11),
        screen,
        LuaTaskOperation::File {
          request_id: 2,
          kind: LuaFileOperation::WriteText,
          virtual_path: "storage/save.txt".to_string(),
        },
        LuaEventRoute::HandleEvent,
      ),
      Err(LuaEnqueueError::EventNotAllowed {
        target: LuaSessionKind::Screensaver,
        event_type: "file"
      })
    ));
    for kind in [LuaFileOperation::CreateDir, LuaFileOperation::Remove] {
      assert!(matches!(
        broker.register_task(
          TaskId(12),
          screen,
          LuaTaskOperation::File {
            request_id: 3,
            kind,
            virtual_path: "storage/directory".to_string(),
          },
          LuaEventRoute::HandleEvent,
        ),
        Err(LuaEnqueueError::EventNotAllowed {
          target: LuaSessionKind::Screensaver,
          event_type: "file"
        })
      ));
    }
  }

  #[test]
  fn async_result_preserves_callback_route_and_is_delivered_once() {
    let game = token(LuaSessionKind::Game, 2);
    let callback = LuaEventCallbackId(9);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(game), None);
    broker
      .register_task(
        TaskId(41),
        game,
        LuaTaskOperation::Sleep { id: 5 },
        LuaEventRoute::Callback(callback),
      )
      .unwrap();
    let finished = TimeAsyncEvent::SleepFinished {
      task_id: TaskId(41),
      callback: None,
    };

    assert!(
      broker
        .route_service_event(3, LuaRoutableEvent::Time(&finished))
        .unwrap()
        .is_some()
    );
    assert!(
      broker
        .route_service_event(3, LuaRoutableEvent::Time(&finished))
        .unwrap()
        .is_none()
    );
    let delivery = broker.drain_frame(LuaSessionKind::Game).pop().unwrap();
    assert_eq!(delivery.route, LuaEventRoute::Callback(callback));
    assert!(matches!(
      delivery.event.data,
      LuaEventData::Timer(LuaTimerEvent {
        id: 5,
        timer_kind: LuaTimerKind::Sleep,
        kind: LuaTimerEventKind::Finished,
        ..
      })
    ));
  }

  fn network_operation(request_id: u64, response_mode: NetworkResponseMode) -> LuaTaskOperation {
    LuaTaskOperation::Network {
      request_id,
      method: NetworkMethod::Get,
      original_url: format!("https://example.com/{request_id}"),
      response_mode,
    }
  }

  #[test]
  fn network_task_limit_is_scoped_to_each_session() {
    let game = token(LuaSessionKind::Game, 1);
    let screen = token(LuaSessionKind::Screensaver, 1);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(game), Some(screen));

    for index in 0..MAX_LUA_NETWORK_TASKS_PER_SESSION {
      broker
        .register_task(
          TaskId(index as u64),
          game,
          network_operation(index as u64, NetworkResponseMode::Text),
          LuaEventRoute::HandleEvent,
        )
        .unwrap();
      broker
        .register_task(
          TaskId(100 + index as u64),
          screen,
          network_operation(index as u64, NetworkResponseMode::Text),
          LuaEventRoute::HandleEvent,
        )
        .unwrap();
    }
    assert!(matches!(
      broker.register_task(
        TaskId(999),
        game,
        network_operation(999, NetworkResponseMode::Text),
        LuaEventRoute::HandleEvent,
      ),
      Err(LuaEnqueueError::NetworkTaskLimit(actual)) if actual == game
    ));
  }

  #[test]
  fn network_terminal_event_preserves_callback_and_is_delivered_once() {
    let game = token(LuaSessionKind::Game, 2);
    let callback = LuaEventCallbackId(17);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(game), None);
    broker
      .register_task(
        TaskId(61),
        game,
        network_operation(8, NetworkResponseMode::Text),
        LuaEventRoute::Callback(callback),
      )
      .unwrap();
    let finished = NetworkEvent::Finished {
      task_id: TaskId(61),
      method: NetworkMethod::Get,
      response: tg_service_network::NetworkResponse {
        original_url: "https://example.com/8".to_string(),
        final_url: "https://example.com/final".to_string(),
        status: 404,
        headers: std::collections::BTreeMap::from([(
          "content-type".to_string(),
          "text/plain".to_string(),
        )]),
        body: NetworkResponseBody::Text("missing".to_string()),
      },
    };

    assert!(
      broker
        .route_service_event(3, LuaRoutableEvent::Network(&finished))
        .unwrap()
        .is_some()
    );
    assert!(
      broker
        .route_service_event(3, LuaRoutableEvent::Network(&finished))
        .unwrap()
        .is_none()
    );
    let delivery = broker.drain_frame(LuaSessionKind::Game).pop().unwrap();
    assert_eq!(delivery.route, LuaEventRoute::Callback(callback));
    assert!(matches!(
      delivery.event.data,
      LuaEventData::Network(LuaNetworkEvent {
        request_id: 8,
        outcome: LuaNetworkOutcome::Response {
          status: 404,
          body: LuaNetworkBody::Text(ref text),
          ..
        },
        ..
      }) if text == "missing"
    ));
  }

  #[test]
  fn network_failures_and_cancellation_are_sanitized_terminal_events() {
    let game = token(LuaSessionKind::Game, 3);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(game), None);
    broker
      .register_task(
        TaskId(71),
        game,
        network_operation(1, NetworkResponseMode::Text),
        LuaEventRoute::HandleEvent,
      )
      .unwrap();
    broker
      .register_task(
        TaskId(72),
        game,
        network_operation(2, NetworkResponseMode::Bytes),
        LuaEventRoute::HandleEvent,
      )
      .unwrap();

    broker
      .route_service_event(
        4,
        LuaRoutableEvent::Network(&NetworkEvent::Failed {
          task_id: TaskId(71),
          method: NetworkMethod::Get,
          url: "https://example.com/1".to_string(),
          error: NetworkError::at(NetworkErrorCode::PermissionDenied, "address_validation"),
        }),
      )
      .unwrap();
    broker
      .route_service_event(
        4,
        LuaRoutableEvent::Network(&NetworkEvent::Cancelled {
          task_id: TaskId(72),
          method: NetworkMethod::Get,
          url: "https://example.com/2".to_string(),
        }),
      )
      .unwrap();

    let deliveries = broker.drain_frame(LuaSessionKind::Game);
    assert!(matches!(
      deliveries[0].event.data,
      LuaEventData::Network(LuaNetworkEvent {
        outcome: LuaNetworkOutcome::Failed(LuaEventError {
          code: LuaEventErrorCode::PermissionDenied,
          ..
        }),
        ..
      })
    ));
    assert!(matches!(
      deliveries[1].event.data,
      LuaEventData::Network(LuaNetworkEvent {
        outcome: LuaNetworkOutcome::Failed(LuaEventError {
          code: LuaEventErrorCode::Cancelled,
          ..
        }),
        ..
      })
    ));
  }

  fn audio_id(index: u32, generation: u32) -> AudioId {
    AudioId {
      pool_id: AudioPoolId(7),
      index,
      generation,
    }
  }

  #[test]
  fn audio_events_keep_the_persistent_callback_and_hide_host_ids() {
    let game = token(LuaSessionKind::Game, 4);
    let host_id = audio_id(3, 8);
    let callback = LuaEventCallbackId(29);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(game), None);
    broker
      .register_audio(host_id, game, 12, LuaEventRoute::Callback(callback))
      .unwrap();

    for event in [
      AudioAsyncEvent::Ready {
        pool_id: host_id.pool_id,
        audio_id: host_id,
        duration: std::time::Duration::from_millis(1_250),
      },
      AudioAsyncEvent::Finished {
        pool_id: host_id.pool_id,
        audio_id: host_id,
        duration: std::time::Duration::from_millis(1_250),
      },
      AudioAsyncEvent::Started {
        pool_id: host_id.pool_id,
        audio_id: host_id,
        position: std::time::Duration::from_millis(25),
      },
    ] {
      broker
        .route_service_event(10, LuaRoutableEvent::Audio(&event))
        .unwrap();
    }

    let deliveries = broker.drain_frame(LuaSessionKind::Game);
    assert_eq!(deliveries.len(), 3);
    assert!(
      deliveries
        .iter()
        .all(|delivery| delivery.route == LuaEventRoute::Callback(callback))
    );
    assert!(matches!(
      deliveries[0].event.data,
      LuaEventData::Audio(LuaAudioEvent {
        id: 12,
        kind: LuaAudioEventKind::Ready,
        duration_ms: Some(1_250),
        ..
      })
    ));
    assert!(matches!(
      deliveries[2].event.data,
      LuaEventData::Audio(LuaAudioEvent {
        id: 12,
        kind: LuaAudioEventKind::Started,
        position_ms: Some(25),
        ..
      })
    ));
  }

  #[test]
  fn audio_failures_are_sanitized_and_stale_generations_are_removed() {
    let first = token(LuaSessionKind::Screensaver, 1);
    let second = token(LuaSessionKind::Screensaver, 2);
    let host_id = audio_id(4, 1);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(None, Some(first));
    broker
      .register_audio(host_id, first, 5, LuaEventRoute::HandleEvent)
      .unwrap();
    broker
      .route_service_event(
        11,
        LuaRoutableEvent::Audio(&AudioAsyncEvent::Failed {
          pool_id: host_id.pool_id,
          audio_id: host_id,
          error: AudioError::new(
            AudioErrorCode::Decode,
            r#"decoder failed at C:\private\secret.wav"#,
          ),
        }),
      )
      .unwrap();
    let delivery = broker
      .drain_frame(LuaSessionKind::Screensaver)
      .pop()
      .unwrap();
    assert!(matches!(
      delivery.event.data,
      LuaEventData::Audio(LuaAudioEvent {
        id: 5,
        kind: LuaAudioEventKind::Failed,
        error: Some(LuaEventError {
          code: LuaEventErrorCode::Decode,
          ref message,
        }),
        ..
      }) if !message.contains("private") && !message.contains("C:\\")
    ));

    broker.synchronize_sessions(None, Some(second));
    assert_eq!(broker.take_orphaned_audio(), vec![host_id]);
    assert!(matches!(
      broker.route_service_event(
        12,
        LuaRoutableEvent::Audio(&AudioAsyncEvent::Stopped {
          pool_id: host_id.pool_id,
          audio_id: host_id,
        }),
      ),
      Err(LuaEnqueueError::StaleAudioEvent(actual)) if actual == host_id
    ));
    assert!(
      broker
        .route_service_event(
          12,
          LuaRoutableEvent::Audio(&AudioAsyncEvent::BackendFailed {
            error: AudioError::sanitized(AudioErrorCode::BackendUnavailable),
          }),
        )
        .unwrap()
        .is_none()
    );
  }

  #[test]
  fn generation_change_drops_queued_events_and_old_task_routes() {
    let first = token(LuaSessionKind::Game, 1);
    let second = token(LuaSessionKind::Game, 2);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(first), None);
    broker
      .push_system(1, LuaEventData::Focus { gained: false })
      .unwrap();
    broker
      .register_task(
        TaskId(1),
        first,
        LuaTaskOperation::ImageConvert { request_id: 1 },
        LuaEventRoute::HandleEvent,
      )
      .unwrap();

    broker.synchronize_sessions(Some(second), None);
    assert_eq!(broker.pending_len(LuaSessionKind::Game), 0);
    assert_eq!(broker.take_orphaned_tasks(), vec![TaskId(1)]);
    assert!(matches!(
      broker.route_service_event(
        2,
        LuaRoutableEvent::Image(&ImageEvent::ConvertFinished {
          task_id: TaskId(1),
          output: "old".to_string(),
        }),
      ),
      Err(LuaEnqueueError::StaleTaskCompletion(TaskId(1)))
    ));
  }

  #[test]
  fn image_requests_can_wait_and_settle_once() {
    let game = token(LuaSessionKind::Game, 1);
    let saver = token(LuaSessionKind::Screensaver, 1);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(game), Some(saver));
    for index in 0..4 {
      broker
        .register_task(
          TaskId(index as u64 + 1),
          game,
          LuaTaskOperation::ImageConvert {
            request_id: index as u64 + 1,
          },
          LuaEventRoute::HandleEvent,
        )
        .unwrap();
    }
    broker
      .register_task(
        TaskId(98),
        game,
        LuaTaskOperation::ImageConvert { request_id: 98 },
        LuaEventRoute::HandleEvent,
      )
      .unwrap();
    assert!(
      broker
        .fail_task(TaskId(98), LuaAsyncErrorCode::Busy)
        .unwrap()
        .is_some()
    );
    assert!(
      broker
        .fail_task(TaskId(98), LuaAsyncErrorCode::Busy)
        .unwrap()
        .is_none()
    );
    broker
      .register_task(
        TaskId(99),
        saver,
        LuaTaskOperation::ImageConvert { request_id: 99 },
        LuaEventRoute::HandleEvent,
      )
      .expect("the image limit is isolated per session");
    broker
      .route_service_event(
        2,
        LuaRoutableEvent::Image(&ImageEvent::ConvertFinished {
          task_id: TaskId(1),
          output: "f%image".to_string(),
        }),
      )
      .unwrap();
    broker
      .register_task(
        TaskId(100),
        game,
        LuaTaskOperation::ImageConvert { request_id: 100 },
        LuaEventRoute::HandleEvent,
      )
      .expect("completed tasks release their slot");
  }

  #[test]
  fn i18n_task_completion_is_owned_and_exposes_no_host_path() {
    let game = token(LuaSessionKind::Game, 1);
    let mut broker = LuaEventBroker::new();
    broker.synchronize_sessions(Some(game), None);
    broker
      .register_task(
        TaskId(41),
        game,
        LuaTaskOperation::I18n {
          request_id: 57,
          kind: LuaI18nEventKind::Created,
          language_code: "zh_cn".to_string(),
          callback_language_code: "en_us".to_string(),
        },
        LuaEventRoute::HandleEvent,
      )
      .unwrap();
    broker
      .route_service_event(
        9,
        LuaRoutableEvent::File(&FileEvent::LuaI18nFinished {
          task_id: TaskId(41),
          language_code: "zh_cn".to_string(),
          callback_language_code: "en_us".to_string(),
          namespaces: HashMap::from([(
            "menu".to_string(),
            HashMap::from([("title".to_string(), "标题".to_string())]),
          )]),
        }),
      )
      .unwrap();

    let events = broker.drain_frame(LuaSessionKind::Game);
    assert_eq!(events.len(), 1);
    let LuaEventData::I18n(event) = &events[0].event.data else {
      panic!("expected i18n event");
    };
    assert_eq!(event.request_id, 57);
    assert_eq!(event.kind, LuaI18nEventKind::Created);
    assert_eq!(event.language_code, "zh_cn");
    let lua = mlua::Lua::new();
    let data = events[0].event.data.to_lua_table(&lua).unwrap();
    assert_eq!(data.pairs::<String, mlua::Value>().count(), 4);
    for field in ["message", "warning", "namespaces"] {
      assert_eq!(data.get::<mlua::Value>(field).unwrap(), mlua::Value::Nil);
    }
    assert_eq!(event.namespaces.as_ref().unwrap()["menu"]["title"], "标题");
  }
}
