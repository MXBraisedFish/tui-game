//! Script-visible event payloads and ownership-aware delivery.

mod broker;
pub(crate) mod translate;

use mlua::{Lua, Table};

use tg_core_input::{MouseButton, MouseEvent, MouseEventKind, ScrollDirection};
use tg_service_network::{NetworkError, NetworkErrorCode, NetworkMethod};

pub use broker::{
  LuaEnqueueError, LuaEventBroker, LuaEventCallbackId, LuaEventDelivery, LuaEventRoute,
  LuaRoutableEvent, LuaSessionToken, LuaTaskOperation, MAX_LUA_EVENTS_PER_FRAME,
  MAX_LUA_NETWORK_TASKS_PER_SESSION, MAX_LUA_PENDING_EVENTS,
};
/// The retained state of Lua action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LuaActionState {
  /// A transition into the pressed state.
  Pressed,
  /// The operation is held.
  Held,
  /// A transition out of the pressed state.
  Released,
}

impl From<tg_core_input::KeyState> for LuaActionState {
  fn from(value: tg_core_input::KeyState) -> Self {
    match value {
      tg_core_input::KeyState::Pressed => Self::Pressed,
      tg_core_input::KeyState::Held => Self::Held,
      tg_core_input::KeyState::Released => Self::Released,
    }
  }
}

impl LuaActionState {
  /// Return the stable string key for this Lua action state.
  pub fn as_str(self) -> &'static str {
    match self {
      Self::Pressed => "pressed",
      Self::Held => "held",
      Self::Released => "released",
    }
  }
}

/// The Lua timer kind representation used by this module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LuaTimerKind {
  /// The timer setting for Lua timer kind.
  Timer,
  /// The delay setting for Lua timer kind.
  Delay,
  /// The repeat setting for Lua timer kind.
  Repeat,
  /// The sleep setting for Lua timer kind.
  Sleep,
}

impl LuaTimerKind {
  fn as_str(self) -> &'static str {
    match self {
      Self::Timer => "timer",
      Self::Delay => "delay",
      Self::Repeat => "repeat",
      Self::Sleep => "sleep",
    }
  }
}

/// The Lua timer event kind representation used by this module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LuaTimerEventKind {
  /// A tick notification delivered to the owning consumer.
  Tick,
  /// The operation is finished.
  Finished,
}

impl LuaTimerEventKind {
  fn as_str(self) -> &'static str {
    match self {
      Self::Tick => "ticked",
      Self::Finished => "finished",
    }
  }
}

/// A Lua timer event payload queued for its owning consumer.
///
/// # Fields
///
/// * `id` - The identifier of the owned object.
/// * `timer_kind` - The timer kind.
/// * `kind` - The Lua timer event kind carried by this Lua timer event.
/// * `executed_count` - The executed count.
/// * `object_id` - The script timer handle, when available.
/// * `revision` - The internal revision rejecting stale deliveries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LuaTimerEvent {
  /// The identifier of the owned object.
  pub id: u64,
  /// The timer kind.
  pub timer_kind: LuaTimerKind,
  /// The Lua timer event kind carried by this Lua timer event.
  pub kind: LuaTimerEventKind,
  /// The executed count.
  pub executed_count: Option<u32>,
  /// The script object handle, when the event comes from the timer library.
  pub object_id: Option<String>,
  /// The internal schedule revision used to discard invalidated deliveries.
  pub revision: Option<u64>,
}

/// The Lua animation event kind representation used by this module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LuaAnimationEventKind {
  /// A started notification delivered to the owning consumer.
  Started,
  /// A marker notification delivered to the owning consumer.
  Marker {
    /// The name used to identify the object or field.
    name: String,
  },
  /// A loop notification delivered to the owning consumer.
  Loop {
    /// The completed.
    completed: u32,
  },
  /// The operation is finished.
  Finished,
  /// A cancelled notification delivered to the owning consumer.
  Cancelled,
}

impl LuaAnimationEventKind {
  fn as_str(&self) -> &'static str {
    match self {
      Self::Started => "started",
      Self::Marker { .. } => "marker_reached",
      Self::Loop { .. } => "looped",
      Self::Finished => "finished",
      Self::Cancelled => "cancelled",
    }
  }
}

/// A Lua animation event payload queued for its owning consumer.
///
/// # Fields
///
/// * `id` - The identifier of the owned object.
/// * `kind` - The Lua animation event kind carried by this Lua animation event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LuaAnimationEvent {
  /// The identifier of the owned object.
  pub id: u64,
  /// The Lua animation event kind carried by this Lua animation event.
  pub kind: LuaAnimationEventKind,
}

/// The Lua file operation representation used by this module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LuaFileOperation {
  /// The read text setting for Lua file operation.
  ReadText,
  /// The read bytes setting for Lua file operation.
  ReadBytes,
  /// The write text setting for Lua file operation.
  WriteText,
  /// The write bytes setting for Lua file operation.
  WriteBytes,
  /// The list dir setting for Lua file operation.
  ListDir,
  /// The create dir setting for Lua file operation.
  CreateDir,
  /// The remove setting for Lua file operation.
  Remove,
}

impl LuaFileOperation {
  /// Return the stable string key for this Lua file operation.
  pub fn as_str(self) -> &'static str {
    match self {
      Self::ReadText => "read_text",
      Self::ReadBytes => "read_bytes",
      Self::WriteText => "write_text",
      Self::WriteBytes => "write_bytes",
      Self::ListDir => "list_dir",
      Self::CreateDir => "create_dir",
      Self::Remove => "remove",
    }
  }

  /// Report whether this Lua file operation is write.
  pub fn is_write(self) -> bool {
    matches!(
      self,
      Self::WriteText | Self::WriteBytes | Self::ListDir | Self::CreateDir | Self::Remove
    )
  }
}

/// Failures reported by Lua event operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LuaEventErrorCode {
  /// The invalid request failure condition.
  InvalidRequest,
  /// The permission denied failure condition.
  PermissionDenied,
  /// The not found failure condition.
  NotFound,
  /// The too large failure condition.
  TooLarge,
  /// The invalid UTF-8 failure condition.
  InvalidUtf8,
  /// The cancelled failure condition.
  Cancelled,
  /// The timeout failure condition.
  Timeout,
  /// The io failure condition.
  Io,
  /// The network failure condition.
  Network,
  /// The unsupported failure condition.
  Unsupported,
  /// The decode failure condition.
  Decode,
  /// The backend unavailable failure condition.
  BackendUnavailable,
  /// The internal failure condition.
  Internal,
}

impl LuaEventErrorCode {
  /// Return the stable string key for this Lua event error code.
  pub fn as_str(self) -> &'static str {
    match self {
      Self::InvalidRequest => "invalid_request",
      Self::PermissionDenied => "permission_denied",
      Self::NotFound => "not_found",
      Self::TooLarge => "too_large",
      Self::InvalidUtf8 => "invalid_utf8",
      Self::Cancelled => "cancelled",
      Self::Timeout => "timeout",
      Self::Io => "io",
      Self::Network => "network",
      Self::Unsupported => "unsupported",
      Self::Decode => "decode",
      Self::BackendUnavailable => "backend_unavailable",
      Self::Internal => "internal",
    }
  }
}

/// Failures reported by Lua event operations.
///
/// # Fields
///
/// * `code` - The stable error or language code.
/// * `message` - The diagnostic or display message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LuaEventError {
  /// The stable error or language code.
  pub code: LuaEventErrorCode,
  /// The diagnostic or display message.
  pub message: String,
}

impl LuaEventError {
  /// Create a stable public error message from its code without exposing internal diagnostic
  /// detail.
  pub fn sanitized(code: LuaEventErrorCode) -> Self {
    Self {
      code,
      message: match code {
        LuaEventErrorCode::InvalidRequest => "invalid request",
        LuaEventErrorCode::PermissionDenied => "permission denied",
        LuaEventErrorCode::NotFound => "resource not found",
        LuaEventErrorCode::TooLarge => "resource exceeds its size limit",
        LuaEventErrorCode::InvalidUtf8 => "resource is not valid UTF-8",
        LuaEventErrorCode::Cancelled => "request was cancelled",
        LuaEventErrorCode::Timeout => "request timed out",
        LuaEventErrorCode::Io => "I/O operation failed",
        LuaEventErrorCode::Network => "network operation failed",
        LuaEventErrorCode::Unsupported => "operation is not supported",
        LuaEventErrorCode::Decode => "audio resource could not be decoded",
        LuaEventErrorCode::BackendUnavailable => "audio output is unavailable",
        LuaEventErrorCode::Internal => "internal operation failed",
      }
      .to_string(),
    }
  }
}

/// The library that owns an asynchronous failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LuaAsyncErrorSource {
  /// A file operation failed.
  File,
  /// An image conversion failed.
  Image,
  /// A language resource load failed.
  I18n,
}

impl LuaAsyncErrorSource {
  /// Return the script-visible request source.
  pub fn as_str(self) -> &'static str {
    match self {
      Self::File => "file",
      Self::Image => "image",
      Self::I18n => "i18n",
    }
  }

  /// Format the session-local sequence as a script-visible request ID.
  pub(crate) fn format_request_id(self, sequence: u64) -> String {
    format!("{}_{sequence:03}", self.as_str())
  }
}

/// The stable error categories for asynchronous Lua requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LuaAsyncErrorCode {
  /// The worker queue deadline expired.
  Busy,
  /// Access was denied.
  PermissionDenied,
  /// A required resource was missing.
  NotFound,
  /// The operation timed out.
  Timeout,
  /// The resource state conflicted with the operation.
  Conflict,
  /// A resource limit was exceeded.
  TooLarge,
  /// The format or mode is unsupported.
  Unsupported,
  /// The resource content could not be processed.
  UnprocessableContent,
  /// The operation was cancelled.
  Cancelled,
  /// The engine received an unexpected result.
  Internal,
  /// A system I/O operation failed.
  Io,
}

impl LuaAsyncErrorCode {
  /// Return the integer exposed in the Lua error event.
  pub fn code_number(self) -> u16 {
    match self {
      Self::PermissionDenied => 403,
      Self::NotFound => 404,
      Self::Busy => 429,
      Self::Timeout => 408,
      Self::Conflict => 409,
      Self::TooLarge => 413,
      Self::Unsupported => 415,
      Self::UnprocessableContent => 422,
      Self::Cancelled => 499,
      Self::Internal => 500,
      Self::Io => 503,
    }
  }

  /// Return a fixed diagnostic without host paths, request data, or task IDs.
  pub fn message(self) -> &'static str {
    match self {
      Self::PermissionDenied => "permission denied",
      Self::NotFound => "resource not found",
      Self::Busy => "worker pool is busy",
      Self::Timeout => "request timed out",
      Self::Conflict => "resource state conflict",
      Self::TooLarge => "resource exceeds size or count limit",
      Self::Unsupported => "unsupported format or mode",
      Self::UnprocessableContent => "resource content could not be decoded or parsed",
      Self::Cancelled => "request was cancelled",
      Self::Internal => "internal operation failed",
      Self::Io => "I/O operation failed",
    }
  }
}

/// The terminal failure of a request owned by a Lua session.
///
/// # Fields
///
/// * `request_id` - The request identifier returned to Lua on submission.
/// * `source` - The library that submitted the request.
/// * `code` - The stable failure category.
/// * `i18n_kind` - The language operation to settle, when applicable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LuaAsyncErrorEvent {
  /// The request identifier returned to Lua on submission.
  pub request_id: u64,
  /// The library that submitted the request.
  pub source: LuaAsyncErrorSource,
  /// The stable failure category.
  pub code: LuaAsyncErrorCode,
  /// The language operation to settle, when applicable.
  pub i18n_kind: Option<LuaI18nEventKind>,
}

/// The Lua file outcome representation used by this module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LuaFileOutcome {
  /// The text setting for Lua file outcome.
  Text(String),
  /// The bytes setting for Lua file outcome.
  Bytes(Vec<u8>),
  /// The written setting for Lua file outcome.
  Written,
  /// The directory created setting for Lua file outcome.
  DirectoryCreated,
  /// The removed setting for Lua file outcome.
  Removed,
  /// The entries setting for Lua file outcome.
  Entries(Vec<LuaFileEntry>),
}

/// The Lua file entry representation used by this module.
///
/// # Fields
///
/// * `path` - The filesystem path to read, write, or resolve.
/// * `file_type` - The file type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LuaFileEntry {
  /// The filesystem path to read, write, or resolve.
  pub path: String,
  /// The file type.
  pub file_type: String,
}

/// A Lua file event payload queued for its owning consumer.
///
/// # Fields
///
/// * `request_id` - The identifier of the request.
/// * `kind` - The Lua file operation carried by this Lua file event.
/// * `path` - The filesystem path to read, write, or resolve.
/// * `outcome` - The outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LuaFileEvent {
  /// The identifier of the request.
  pub request_id: u64,
  /// The Lua file operation carried by this Lua file event.
  pub kind: LuaFileOperation,
  /// The filesystem path to read, write, or resolve.
  pub path: String,
  /// The outcome.
  pub outcome: LuaFileOutcome,
}

/// The Lua i18n event kind representation used by this module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LuaI18nEventKind {
  /// A created notification delivered to the owning consumer.
  Created,
  /// A reloaded notification delivered to the owning consumer.
  Reloaded,
}

impl LuaI18nEventKind {
  /// Return the stable string key for this Lua i18n event kind.
  pub fn as_str(self) -> &'static str {
    match self {
      Self::Created => "created",
      Self::Reloaded => "reloaded",
    }
  }
}

/// A Lua i18n event payload queued for its owning consumer.
///
/// # Fields
///
/// * `request_id` - The identifier of the request.
/// * `kind` - The Lua i18n event kind carried by this Lua i18n event.
/// * `language_code` - The registered language code.
/// * `callback_language_code` - The callback language code.
/// * `namespaces` - The namespaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LuaI18nEvent {
  /// The identifier of the request.
  pub request_id: u64,
  /// The Lua i18n event kind carried by this Lua i18n event.
  pub kind: LuaI18nEventKind,
  /// The registered language code.
  pub language_code: String,
  /// The callback language code.
  pub callback_language_code: String,
  /// The namespaces.
  pub(crate) namespaces:
    Option<std::collections::HashMap<String, std::collections::HashMap<String, String>>>,
}

/// The Lua image outcome representation used by this module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LuaImageOutcome {
  /// The converted setting for Lua image outcome.
  Converted(String),
}

/// A Lua image event payload queued for its owning consumer.
///
/// # Fields
///
/// * `request_id` - The identifier of the request.
/// * `outcome` - The outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LuaImageEvent {
  /// The identifier of the request.
  pub request_id: u64,
  /// The outcome.
  pub outcome: LuaImageOutcome,
}

/// The Lua network outcome representation used by this module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LuaNetworkOutcome {
  /// The response setting for Lua network outcome.
  Response {
    /// The final url.
    final_url: String,
    /// The status.
    status: u16,
    /// The headers.
    headers: std::collections::BTreeMap<String, String>,
    /// The body.
    body: LuaNetworkBody,
  },
  /// The failed setting for Lua network outcome.
  Failed(LuaEventError),
}

/// The Lua network body representation used by this module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LuaNetworkBody {
  /// The text setting for Lua network body.
  Text(String),
  /// The bytes setting for Lua network body.
  Bytes(Vec<u8>),
}

/// A Lua network event payload queued for its owning consumer.
///
/// # Fields
///
/// * `request_id` - The identifier of the request.
/// * `method` - The method.
/// * `url` - The url.
/// * `outcome` - The outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LuaNetworkEvent {
  /// The identifier of the request.
  pub request_id: u64,
  /// The method.
  pub method: NetworkMethod,
  /// The url.
  pub url: String,
  /// The outcome.
  pub outcome: LuaNetworkOutcome,
}

/// A Lua hit area event payload queued for its owning consumer.
///
/// # Fields
///
/// * `id` - The identifier of the owned object.
/// * `kind` - The &'static str carried by this Lua hit area event.
/// * `x` - The horizontal coordinate in the original target surface.
/// * `y` - The vertical coordinate in the original target surface.
/// * `button` - The mouse button to query.
/// * `scroll` - The wheel direction for a scroll event.
/// * `dx` - The horizontal motion since the previous drag event.
/// * `dy` - The vertical motion since the previous drag event.
/// * `relative_x` - The coordinate relative to the original hitbox left edge.
/// * `relative_y` - The coordinate relative to the original hitbox top edge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LuaHitAreaEvent {
  /// The identifier of the owned object.
  pub id: u64,
  /// The &'static str carried by this Lua hit area event.
  pub kind: &'static str,
  /// The horizontal coordinate in the original target surface.
  pub x: i32,
  /// The vertical coordinate in the original target surface.
  pub y: i32,
  /// The mouse button to query.
  pub button: Option<&'static str>,
  /// The wheel direction for a scroll event.
  pub scroll: Option<&'static str>,
  /// The horizontal motion since the previous drag event.
  pub dx: Option<i32>,
  /// The vertical motion since the previous drag event.
  pub dy: Option<i32>,
  /// The horizontal coordinate relative to the original hitbox left edge.
  pub relative_x: i64,
  /// The vertical coordinate relative to the original hitbox top edge.
  pub relative_y: i64,
}

/// A Lua hyperlink event payload queued for its owning consumer.
///
/// # Fields
///
/// * `id` - The identifier of the owned object.
/// * `link` - The original link target.
/// * `text` - The display text captured when the click was queued.
/// * `simulated` - Whether the click came from a script call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LuaHyperlinkEvent {
  /// The identifier of the owned object.
  pub id: u64,
  /// The original link target.
  pub link: String,
  /// The display text captured when the click was queued.
  pub text: String,
  /// Whether the click came from a script call.
  pub simulated: bool,
}

/// A Lua markdown event payload queued for its owning consumer.
///
/// # Fields
///
/// * `id` - The identifier of the owned object.
/// * `href` - The href.
/// * `text` - The text to process or display.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LuaMarkdownEvent {
  /// The identifier of the owned object.
  pub id: u64,
  /// The href.
  pub href: String,
  /// The text to process or display.
  pub text: String,
  /// The horizontal and vertical offsets for a scroll event, or None for a link click.
  pub scroll_offset: Option<(u16, u16)>,
}

/// A Lua text input event payload queued for its owning consumer.
///
/// # Fields
///
/// * `id` - The identifier of the owned object.
/// * `kind` - The &'static str carried by this Lua text input event.
/// * `value` - The input text when the event was queued.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LuaTextInputEvent {
  /// The identifier of the owned object.
  pub id: u64,
  /// The &'static str carried by this Lua text input event.
  pub kind: &'static str,
  /// The input text when the event was queued.
  pub value: String,
}

/// A Lua scroll box event payload queued for its owning consumer.
///
/// # Fields
///
/// * `id` - The identifier of the owned object.
/// * `x` - The absolute horizontal scroll offset in terminal cells.
/// * `y` - The absolute vertical scroll offset in terminal cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LuaScrollBoxEvent {
  /// The identifier of the owned object.
  pub id: u64,
  /// The absolute horizontal scroll offset in terminal cells.
  pub x: u16,
  /// The absolute vertical scroll offset in terminal cells.
  pub y: u16,
}

/// The Lua audio event kind representation used by this module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LuaAudioEventKind {
  /// A ready notification delivered to the owning consumer.
  Ready,
  /// A started notification delivered to the owning consumer.
  Started,
  /// The operation is paused.
  Paused,
  /// A resumed notification delivered to the owning consumer.
  Resumed,
  /// The operation is stopped.
  Stopped,
  /// The operation is finished.
  Finished,
  /// A failed notification delivered to the owning consumer.
  Failed,
}

impl LuaAudioEventKind {
  /// Return the stable string key for this Lua audio event kind.
  pub fn as_str(self) -> &'static str {
    match self {
      Self::Ready => "prepared",
      Self::Started => "started",
      Self::Paused => "paused",
      Self::Resumed => "resumed",
      Self::Stopped => "stopped",
      Self::Finished => "finished",
      Self::Failed => "failed",
    }
  }
}

/// A Lua audio event payload queued for its owning consumer.
///
/// # Fields
///
/// * `id` - The identifier of the owned object.
/// * `kind` - The Lua audio event kind carried by this Lua audio event.
/// * `duration_ms` - The duration measured in milliseconds.
/// * `position_ms` - The position measured in milliseconds.
/// * `error` - The error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LuaAudioEvent {
  /// The identifier of the owned object.
  pub id: u64,
  /// The Lua audio event kind carried by this Lua audio event.
  pub kind: LuaAudioEventKind,
  /// The duration measured in milliseconds.
  pub duration_ms: Option<u64>,
  /// The position measured in milliseconds.
  pub position_ms: Option<u64>,
  /// The error.
  pub error: Option<LuaEventError>,
}

/// The Lua event data representation used by this module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LuaEventData {
  /// The action setting for Lua event data.
  Action {
    /// The action.
    action: String,
    /// The Lua action state carried by this Lua event data.
    state: LuaActionState,
  },
  /// A physical keyboard state transition using the canonical key token.
  Key {
    /// The portable key name, including left/right modifier distinctions.
    key: String,
    /// The transition into pressed, held, or released.
    state: LuaActionState,
  },
  /// Text committed by the terminal, including ordinary characters and pasted text.
  Input {
    /// The submitted text without preedit or candidate information.
    text: String,
  },
  /// A physical pointer transition delivered to one canvas.
  Mouse {
    /// The &'static str carried by this Lua event data.
    kind: &'static str,
    /// The mouse button to query.
    button: Option<&'static str>,
    /// The scroll.
    scroll: Option<&'static str>,
    /// The horizontal coordinate in the original target canvas.
    x: i32,
    /// The vertical coordinate in the original target canvas.
    y: i32,
    /// The horizontal coordinate in the base canvas.
    relative_x: u16,
    /// The vertical coordinate in the base canvas.
    relative_y: u16,
    /// The script-visible identity of the target canvas.
    slice_id: String,
    /// The horizontal movement since the preceding drag or press.
    dx: Option<i32>,
    /// The vertical movement since the preceding drag or press.
    dy: Option<i32>,
  },
  /// The resize setting for Lua event data.
  Resize {
    /// The width in terminal columns.
    width: u16,
    /// The height in terminal rows.
    height: u16,
  },
  /// The focus setting for Lua event data.
  Focus {
    /// Whether terminal focus was gained rather than lost.
    gained: bool,
  },
  /// A change in whether the overlay stack owns interaction.
  Overlay {
    /// Whether the overlay stack took ownership of interaction.
    started: bool,
  },
  /// The timer setting for Lua event data.
  Timer(LuaTimerEvent),
  /// The animation setting for Lua event data.
  Animation(LuaAnimationEvent),
  /// The terminal failure of an asynchronous request.
  Error(LuaAsyncErrorEvent),
  /// The file setting for Lua event data.
  File(LuaFileEvent),
  /// The i18n setting for Lua event data.
  I18n(LuaI18nEvent),
  /// The image setting for Lua event data.
  Image(LuaImageEvent),
  /// The network setting for Lua event data.
  Network(LuaNetworkEvent),
  /// The audio setting for Lua event data.
  Audio(LuaAudioEvent),
  /// The hit area setting for Lua event data.
  HitArea(LuaHitAreaEvent),
  /// The hyperlink setting for Lua event data.
  Hyperlink(LuaHyperlinkEvent),
  /// The markdown setting for Lua event data.
  Markdown(LuaMarkdownEvent),
  /// The text input setting for Lua event data.
  TextInput(LuaTextInputEvent),
  /// The scroll box setting for Lua event data.
  ScrollBox(LuaScrollBoxEvent),
}

impl LuaEventData {
  /// Return the current event type.
  pub fn event_type(&self) -> &'static str {
    match self {
      Self::Action { .. } => "action",
      Self::Key { .. } => "key",
      Self::Input { .. } => "input",
      Self::Mouse { .. } => "mouse",
      Self::Resize { .. } => "resize",
      Self::Focus { .. } => "focus",
      Self::Overlay { .. } => "overlay",
      Self::Timer(_) => "timer",
      Self::Animation(_) => "animation",
      Self::Error(_) => "error",
      Self::File(_) => "file",
      Self::I18n(_) => "i18n",
      Self::Image(_) => "image",
      Self::Network(_) => "network",
      Self::Audio(_) => "audio",
      Self::HitArea(_) => "hitbox",
      Self::Hyperlink(_) => "link",
      Self::Markdown(_) => "markdown",
      Self::TextInput(_) => "widget_input",
      Self::ScrollBox(_) => "scrollbox",
    }
  }

  /// Convert a pointer event already expressed in base canvas coordinates.
  pub fn mouse(event: MouseEvent) -> Self {
    Self::mouse_on_slice(
      event,
      "base".into(),
      (i32::from(event.x), i32::from(event.y)),
      (event.x, event.y),
      (event.kind == MouseEventKind::Drag).then_some((0, 0)),
    )
  }

  pub(crate) fn mouse_on_slice(
    event: MouseEvent,
    slice_id: String,
    point: (i32, i32),
    base_point: (u16, u16),
    delta: Option<(i32, i32)>,
  ) -> Self {
    Self::Mouse {
      kind: mouse_kind(event.kind),
      button: event.button.map(mouse_button),
      scroll: event.scroll.map(scroll_direction),
      x: point.0,
      y: point.1,
      relative_x: base_point.0,
      relative_y: base_point.1,
      slice_id,
      dx: delta.map(|(dx, _)| dx),
      dy: delta.map(|(_, dy)| dy),
    }
  }

  /// Report whether this event completes its one-shot operation or terminates its timer/animation callback.
  pub fn callback_is_terminal(&self) -> bool {
    match self {
      Self::Timer(event) => event.kind == LuaTimerEventKind::Finished,
      Self::Animation(event) => matches!(
        event.kind,
        LuaAnimationEventKind::Finished | LuaAnimationEventKind::Cancelled
      ),
      Self::Error(_) | Self::File(_) | Self::I18n(_) | Self::Image(_) | Self::Network(_) => true,
      _ => false,
    }
  }

  fn is_interactive(&self) -> bool {
    matches!(
      self,
      Self::Action { .. }
        | Self::Key { .. }
        | Self::Input { .. }
        | Self::Mouse { .. }
        | Self::HitArea(_)
        | Self::Hyperlink(_)
        | Self::Markdown(_)
        | Self::TextInput(_)
        | Self::ScrollBox(_)
    )
  }

  /// Report whether the addressed object is coalescible with.
  pub(super) fn is_coalescible_with(&self, newer: &Self) -> bool {
    match (self, newer) {
      (Self::Resize { .. }, Self::Resize { .. }) => true,
      (
        Self::Mouse {
          kind: left_kind,
          button: left_button,
          slice_id: left_slice,
          ..
        },
        Self::Mouse {
          kind: right_kind,
          button: right_button,
          slice_id: right_slice,
          ..
        },
      ) => {
        left_kind == right_kind
          && left_button == right_button
          && left_slice == right_slice
          && matches!(*left_kind, "moved" | "held")
      }
      (Self::HitArea(left), Self::HitArea(right)) => {
        left.id == right.id
          && left.kind == right.kind
          && left.button == right.button
          && matches!(left.kind, "hover_moved" | "moved" | "held")
      }
      (Self::ScrollBox(left), Self::ScrollBox(right)) => left.id == right.id,
      (Self::Markdown(left), Self::Markdown(right)) => {
        left.id == right.id && left.scroll_offset.is_some() && right.scroll_offset.is_some()
      }
      _ => false,
    }
  }

  /// Report whether this event category may be delivered to the specified session kind.
  pub(super) fn allowed_for(&self, kind: super::LuaSessionKind) -> bool {
    match kind {
      super::LuaSessionKind::Game => true,
      super::LuaSessionKind::Screensaver => match self {
        Self::Action { .. }
        | Self::Key { .. }
        | Self::Input { .. }
        | Self::Mouse { .. }
        | Self::HitArea(_)
        | Self::Hyperlink(_)
        | Self::Markdown(_)
        | Self::TextInput(_)
        | Self::ScrollBox(_) => false,
        Self::File(event) => !event.kind.is_write(),
        Self::Overlay { .. }
        | Self::Resize { .. }
        | Self::Focus { .. }
        | Self::Timer(_)
        | Self::Animation(_)
        | Self::Error(_)
        | Self::I18n(_)
        | Self::Image(_)
        | Self::Network(_) => true,
        Self::Audio(_) => true,
      },
    }
  }

  /// Build the script-visible event table without exposing host task identifiers or session
  /// generations.
  ///
  /// # Errors
  ///
  /// Propagate Lua allocation or field-conversion errors while constructing the event payload.
  pub(super) fn to_lua_table(&self, lua: &Lua) -> mlua::Result<Table> {
    let data = lua.create_table()?;
    match self {
      Self::Action { action, state } => {
        data.set("action", action.as_str())?;
        data.set("state", state.as_str())?;
      }
      Self::Key { key, state } => {
        data.set("key", key.as_str())?;
        data.set("state", state.as_str())?;
      }
      Self::Input { text } => data.set("text", text.as_str())?,
      Self::Mouse {
        kind,
        button,
        scroll,
        x,
        y,
        relative_x,
        relative_y,
        slice_id,
        dx,
        dy,
      } => {
        data.set("kind", *kind)?;
        data.set("button", *button)?;
        data.set("scroll", *scroll)?;
        data.set("x", *x)?;
        data.set("y", *y)?;
        data.set("relative_x", *relative_x)?;
        data.set("relative_y", *relative_y)?;
        data.set("slice_id", slice_id.as_str())?;
        data.set("dx", *dx)?;
        data.set("dy", *dy)?;
      }
      Self::Resize { width, height } => {
        data.set("width", *width)?;
        data.set("height", *height)?;
      }
      Self::Focus { gained } => data.set("gained", *gained)?,
      Self::Overlay { started } => data.set("started", *started)?,
      Self::Timer(event) => {
        if let Some(id) = &event.object_id {
          data.set("id", id.as_str())?;
        } else {
          data.set("id", event.id.to_string())?;
        }
        data.set("timer_kind", event.timer_kind.as_str())?;
        data.set("kind", event.kind.as_str())?;
        data.set("executed_count", event.executed_count)?;
      }
      Self::Animation(event) => {
        data.set("id", event.id.to_string())?;
        data.set("kind", event.kind.as_str())?;
        match &event.kind {
          LuaAnimationEventKind::Marker { name } => data.set("name", name.as_str())?,
          LuaAnimationEventKind::Loop { completed } => data.set("completed", *completed)?,
          _ => {}
        }
      }
      Self::Error(event) => {
        data.set("code", event.code.code_number())?;
        data.set("type", event.source.as_str())?;
        data.set("id", event.source.format_request_id(event.request_id))?;
        data.set("message", event.code.message())?;
      }
      Self::File(event) => {
        data.set(
          "request_id",
          LuaAsyncErrorSource::File.format_request_id(event.request_id),
        )?;
        data.set("kind", event.kind.as_str())?;
        data.set("path", event.path.as_str())?;
        match &event.outcome {
          LuaFileOutcome::Text(text) => {
            data.set("text", text.as_str())?;
          }
          LuaFileOutcome::Bytes(bytes) => {
            data.set("bytes", lua.create_string(bytes)?)?;
          }
          LuaFileOutcome::Written | LuaFileOutcome::DirectoryCreated | LuaFileOutcome::Removed => {}
          LuaFileOutcome::Entries(entries) => {
            let values = lua.create_table()?;
            for (index, entry) in entries.iter().enumerate() {
              let value = lua.create_table()?;
              value.set("path", entry.path.as_str())?;
              value.set("file_type", entry.file_type.as_str())?;
              values.raw_set(index + 1, value)?;
            }
            data.set("entries", values)?;
          }
        }
      }
      Self::I18n(event) => {
        data.set(
          "request_id",
          LuaAsyncErrorSource::I18n.format_request_id(event.request_id),
        )?;
        data.set("kind", event.kind.as_str())?;
        data.set("language_code", event.language_code.as_str())?;
        data.set(
          "callback_language_code",
          event.callback_language_code.as_str(),
        )?;
      }
      Self::Image(event) => {
        data.set(
          "request_id",
          LuaAsyncErrorSource::Image.format_request_id(event.request_id),
        )?;
        match &event.outcome {
          LuaImageOutcome::Converted(output) => {
            data.set("output", output.as_str())?;
          }
        }
      }
      Self::Network(event) => {
        data.set("request_id", event.request_id.to_string())?;
        data.set("kind", format!("{}_completed", event.method.as_str()))?;
        data.set("url", event.url.as_str())?;
        match &event.outcome {
          LuaNetworkOutcome::Response {
            final_url,
            status,
            headers,
            body,
          } => {
            data.set("ok", true)?;
            data.set("final_url", final_url.as_str())?;
            data.set("status", *status)?;
            let header_table = lua.create_table()?;
            for (name, value) in headers {
              header_table.set(name.as_str(), value.as_str())?;
            }
            data.set("headers", header_table)?;
            match body {
              LuaNetworkBody::Text(text) => data.set("text", text.as_str())?,
              LuaNetworkBody::Bytes(bytes) => {
                data.set("bytes", lua.create_string(bytes)?)?;
              }
            }
          }
          LuaNetworkOutcome::Failed(error) => {
            data.set("ok", false)?;
            data.set("error", error_table(lua, error)?)?;
          }
        }
      }
      Self::Audio(event) => {
        data.set("id", event.id.to_string())?;
        data.set("kind", event.kind.as_str())?;
        data.set("duration_ms", event.duration_ms)?;
        data.set("position_ms", event.position_ms)?;
        if let Some(error) = &event.error {
          data.set("error", error_table(lua, error)?)?;
        }
      }
      Self::HitArea(event) => {
        data.set("id", format!("hitbox_{:03}", event.id))?;
        data.set("relative_x", event.relative_x)?;
        data.set("relative_y", event.relative_y)?;
        data.set("kind", event.kind)?;
        data.set("x", event.x)?;
        data.set("y", event.y)?;
        data.set("button", event.button)?;
        data.set("scroll", event.scroll)?;
        data.set("dx", event.dx)?;
        data.set("dy", event.dy)?;
      }
      Self::Hyperlink(event) => {
        data.set("id", format!("link_{:03}", event.id))?;
        let kind = if event.simulated {
          "simulated_click"
        } else {
          "clicked"
        };
        data.set("kind", kind)?;
        data.set("link", event.link.as_str())?;
        data.set("text", event.text.as_str())?;
      }
      Self::Markdown(event) => {
        data.set("id", format!("markdown_{:03}", event.id))?;
        if let Some((x, y)) = event.scroll_offset {
          data.set("kind", "scrolled")?;
          data.set("scroll_offset_horizontal", x)?;
          data.set("scroll_offset_vertical", y)?;
        } else {
          data.set("kind", "clicked")?;
          data.set("link", event.href.as_str())?;
          data.set("text", event.text.as_str())?;
        }
      }
      Self::TextInput(event) => {
        data.set("id", format!("input_{:03}", event.id))?;
        data.set("kind", event.kind)?;
        data.set("text", event.value.as_str())?;
      }
      Self::ScrollBox(event) => {
        data.set("id", format!("scrollbox_{:03}", event.id))?;
        data.set("scroll_offset_horizontal", event.x)?;
        data.set("scroll_offset_vertical", event.y)?;
      }
    }
    Ok(data)
  }
}

/// A Lua runtime event payload queued for its owning consumer.
///
/// # Fields
///
/// * `sequence` - The sequence.
/// * `frame` - The composed terminal-cell frame.
/// * `data` - The data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LuaRuntimeEvent {
  /// The sequence.
  pub sequence: u64,
  /// The composed terminal-cell frame.
  pub frame: u64,
  /// The data.
  pub data: LuaEventData,
}

fn error_table(lua: &Lua, error: &LuaEventError) -> mlua::Result<Table> {
  let table = lua.create_table()?;
  table.set("code", error.code.as_str())?;
  table.set("message", error.message.as_str())?;
  Ok(table)
}

/// Map network failures to script-visible errors without leaking destination details.
pub(super) fn sanitize_network_error(error: &NetworkError) -> LuaEventError {
  let code = match error.code {
    NetworkErrorCode::InvalidRequest => LuaEventErrorCode::InvalidRequest,
    NetworkErrorCode::PermissionDenied => LuaEventErrorCode::PermissionDenied,
    NetworkErrorCode::TooLarge => LuaEventErrorCode::TooLarge,
    NetworkErrorCode::InvalidUtf8 => LuaEventErrorCode::InvalidUtf8,
    NetworkErrorCode::Cancelled => LuaEventErrorCode::Cancelled,
    NetworkErrorCode::Timeout => LuaEventErrorCode::Timeout,
    NetworkErrorCode::Network => LuaEventErrorCode::Network,
    NetworkErrorCode::Unsupported => LuaEventErrorCode::Unsupported,
    NetworkErrorCode::Internal => LuaEventErrorCode::Internal,
  };
  LuaEventError::sanitized(code)
}

fn mouse_kind(kind: MouseEventKind) -> &'static str {
  match kind {
    MouseEventKind::Press => "pressed",
    MouseEventKind::Release => "released",
    MouseEventKind::Move => "moved",
    MouseEventKind::Drag => "dragged",
    MouseEventKind::Hold => "held",
    MouseEventKind::Scroll => "scrolled",
  }
}

fn mouse_button(button: MouseButton) -> &'static str {
  match button {
    MouseButton::Left => "left",
    MouseButton::Middle => "middle",
    MouseButton::Right => "right",
  }
}

fn scroll_direction(direction: ScrollDirection) -> &'static str {
  match direction {
    ScrollDirection::Up => "up",
    ScrollDirection::Down => "down",
    ScrollDirection::Left => "left",
    ScrollDirection::Right => "right",
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use mlua::Value;

  #[test]
  fn async_error_data_exposes_only_the_four_protocol_fields() {
    let lua = Lua::new();
    let event = LuaEventData::Error(LuaAsyncErrorEvent {
      request_id: u64::MAX,
      source: LuaAsyncErrorSource::I18n,
      code: LuaAsyncErrorCode::UnprocessableContent,
      i18n_kind: Some(LuaI18nEventKind::Created),
    });
    assert_eq!(event.event_type(), "error");
    assert!(event.callback_is_terminal());
    assert!(!event.is_interactive() && !event.is_coalescible_with(&event));
    let table = event.to_lua_table(&lua).unwrap();
    assert_eq!(table.pairs::<String, Value>().count(), 4);
    assert_eq!(table.get::<Value>("code").unwrap(), Value::Integer(422));
    assert_eq!(table.get::<String>("type").unwrap(), "i18n");
    assert_eq!(
      table.get::<String>("id").unwrap(),
      format!("i18n_{}", u64::MAX)
    );
    assert_eq!(
      table.get::<String>("message").unwrap(),
      "resource content could not be decoded or parsed"
    );
  }

  #[test]
  fn binary_file_payload_is_a_lua_string() {
    let lua = Lua::new();
    let data = LuaEventData::File(LuaFileEvent {
      request_id: 7,
      kind: LuaFileOperation::ReadBytes,
      path: "assets/data.bin".to_string(),
      outcome: LuaFileOutcome::Bytes(vec![0, 1, 255]),
    })
    .to_lua_table(&lua)
    .unwrap();
    assert_eq!(data.get::<Value>("ok").unwrap(), Value::Nil);
    assert_eq!(
      data
        .get::<mlua::LuaString>("bytes")
        .unwrap()
        .as_bytes()
        .as_ref(),
      &[0, 1, 255]
    );
  }

  #[test]
  fn event_kinds_use_operation_names_for_file_results() {
    let lua = Lua::new();
    let assert_kind = |event: LuaEventData, expected: &str| {
      assert_eq!(
        event
          .to_lua_table(&lua)
          .unwrap()
          .get::<String>("kind")
          .unwrap(),
        expected
      );
    };
    for (operation, expected) in [
      (LuaFileOperation::ReadText, "read_text"),
      (LuaFileOperation::ReadBytes, "read_bytes"),
      (LuaFileOperation::WriteText, "write_text"),
      (LuaFileOperation::WriteBytes, "write_bytes"),
      (LuaFileOperation::ListDir, "list_dir"),
      (LuaFileOperation::CreateDir, "create_dir"),
      (LuaFileOperation::Remove, "remove"),
    ] {
      assert_kind(
        LuaEventData::File(LuaFileEvent {
          request_id: 1,
          kind: operation,
          path: "file.txt".into(),
          outcome: LuaFileOutcome::Written,
        }),
        expected,
      );
    }
    for (simulated, expected) in [(false, "clicked"), (true, "simulated_click")] {
      assert_kind(
        LuaEventData::Hyperlink(LuaHyperlinkEvent {
          id: 1,
          link: "https://example.com".into(),
          text: "Example".into(),
          simulated,
        }),
        expected,
      );
    }
    for (offset, expected) in [(None, "clicked"), (Some((2, 3)), "scrolled")] {
      assert_kind(
        LuaEventData::Markdown(LuaMarkdownEvent {
          id: 1,
          href: "https://example.com".into(),
          text: "Example".into(),
          scroll_offset: offset,
        }),
        expected,
      );
    }
    assert_kind(
      LuaEventData::Audio(LuaAudioEvent {
        id: 1,
        kind: LuaAudioEventKind::Ready,
        duration_ms: Some(1000),
        position_ms: None,
        error: None,
      }),
      "prepared",
    );
    for (kind, expected) in [
      (
        LuaAnimationEventKind::Marker {
          name: "impact".into(),
        },
        "marker_reached",
      ),
      (LuaAnimationEventKind::Loop { completed: 2 }, "looped"),
    ] {
      assert_kind(
        LuaEventData::Animation(LuaAnimationEvent { id: 1, kind }),
        expected,
      );
    }
    assert_kind(
      LuaEventData::Timer(LuaTimerEvent {
        id: 1,
        timer_kind: LuaTimerKind::Timer,
        kind: LuaTimerEventKind::Tick,
        executed_count: Some(1),
        object_id: None,
        revision: None,
      }),
      "ticked",
    );
  }

  #[test]
  fn directory_file_payloads_only_expose_success_metadata() {
    let lua = Lua::new();
    for (kind, outcome, expected_kind) in [
      (
        LuaFileOperation::CreateDir,
        LuaFileOutcome::DirectoryCreated,
        "create_dir",
      ),
      (LuaFileOperation::Remove, LuaFileOutcome::Removed, "remove"),
    ] {
      let data = LuaEventData::File(LuaFileEvent {
        request_id: 8,
        kind,
        path: "save/slot-a".to_string(),
        outcome,
      })
      .to_lua_table(&lua)
      .unwrap();
      assert_eq!(data.get::<String>("kind").unwrap(), expected_kind);
      assert_eq!(data.get::<String>("path").unwrap(), "save/slot-a");
      assert_eq!(data.get::<Value>("ok").unwrap(), Value::Nil);
      for field in ["text", "bytes", "entries", "error", "tip"] {
        assert!(matches!(data.get::<Value>(field).unwrap(), Value::Nil));
      }
    }
  }

  #[test]
  fn network_payload_exposes_exactly_one_response_body_field() {
    let lua = Lua::new();
    let text = LuaEventData::Network(LuaNetworkEvent {
      request_id: 11,
      method: NetworkMethod::Get,
      url: "https://example.com/request".to_string(),
      outcome: LuaNetworkOutcome::Response {
        final_url: "https://example.com/final".to_string(),
        status: 200,
        headers: std::collections::BTreeMap::from([(
          "content-type".to_string(),
          "text/plain".to_string(),
        )]),
        body: LuaNetworkBody::Text("hello".to_string()),
      },
    })
    .to_lua_table(&lua)
    .unwrap();
    assert_eq!(text.get::<String>("kind").unwrap(), "get_completed");
    assert_eq!(
      text.get::<String>("url").unwrap(),
      "https://example.com/request"
    );
    assert_eq!(
      text.get::<String>("final_url").unwrap(),
      "https://example.com/final"
    );
    assert_eq!(text.get::<u16>("status").unwrap(), 200);
    assert_eq!(text.get::<String>("text").unwrap(), "hello");
    assert!(matches!(text.get::<Value>("bytes").unwrap(), Value::Nil));
    let headers = text.get::<Table>("headers").unwrap();
    assert_eq!(headers.get::<String>("content-type").unwrap(), "text/plain");

    let bytes = LuaEventData::Network(LuaNetworkEvent {
      request_id: 12,
      method: NetworkMethod::Post,
      url: "https://example.com/upload".to_string(),
      outcome: LuaNetworkOutcome::Response {
        final_url: "https://example.com/upload".to_string(),
        status: 201,
        headers: std::collections::BTreeMap::new(),
        body: LuaNetworkBody::Bytes(vec![0, 1, 255]),
      },
    })
    .to_lua_table(&lua)
    .unwrap();
    assert_eq!(bytes.get::<String>("kind").unwrap(), "post_completed");
    assert!(matches!(bytes.get::<Value>("text").unwrap(), Value::Nil));
    assert_eq!(
      bytes
        .get::<mlua::LuaString>("bytes")
        .unwrap()
        .as_bytes()
        .as_ref(),
      &[0, 1, 255]
    );
  }

  #[test]
  fn network_failure_only_exposes_sanitized_error() {
    let lua = Lua::new();
    let data = LuaEventData::Network(LuaNetworkEvent {
      request_id: 13,
      method: NetworkMethod::Get,
      url: "https://example.com/private?token=secret".to_string(),
      outcome: LuaNetworkOutcome::Failed(sanitize_network_error(&NetworkError::at(
        NetworkErrorCode::Timeout,
        "response_body",
      ))),
    })
    .to_lua_table(&lua)
    .unwrap();
    assert!(!data.get::<bool>("ok").unwrap());
    assert!(matches!(data.get::<Value>("status").unwrap(), Value::Nil));
    assert!(matches!(data.get::<Value>("text").unwrap(), Value::Nil));
    assert!(matches!(data.get::<Value>("bytes").unwrap(), Value::Nil));
    let error = data.get::<Table>("error").unwrap();
    assert_eq!(error.get::<String>("code").unwrap(), "timeout");
    let message = error.get::<String>("message").unwrap();
    assert!(!message.contains("C:\\"));
    assert!(!message.contains("private"));
  }

  #[test]
  fn every_protocol_variant_builds_its_declared_lua_payload() {
    let lua = Lua::new();
    let cases = vec![
      (
        LuaEventData::Action {
          action: "jump".to_string(),
          state: LuaActionState::Held,
        },
        "action",
      ),
      (
        LuaEventData::mouse(MouseEvent {
          kind: MouseEventKind::Scroll,
          button: None,
          scroll: Some(ScrollDirection::Down),
          x: 4,
          y: 5,
        }),
        "mouse",
      ),
      (
        LuaEventData::Resize {
          width: 80,
          height: 24,
        },
        "resize",
      ),
      (LuaEventData::Focus { gained: true }, "focus"),
      (LuaEventData::Overlay { started: true }, "overlay"),
      (LuaEventData::Overlay { started: false }, "overlay"),
      (
        LuaEventData::Timer(LuaTimerEvent {
          id: 1,
          timer_kind: LuaTimerKind::Repeat,
          kind: LuaTimerEventKind::Tick,
          executed_count: Some(2),
          object_id: None,
          revision: None,
        }),
        "timer",
      ),
      (
        LuaEventData::Animation(LuaAnimationEvent {
          id: 2,
          kind: LuaAnimationEventKind::Marker {
            name: "middle".to_string(),
          },
        }),
        "animation",
      ),
      (
        LuaEventData::File(LuaFileEvent {
          request_id: 3,
          kind: LuaFileOperation::ReadText,
          path: "assets/file.txt".to_string(),
          outcome: LuaFileOutcome::Text("text".to_string()),
        }),
        "file",
      ),
      (
        LuaEventData::Image(LuaImageEvent {
          request_id: 4,
          outcome: LuaImageOutcome::Converted("image".to_string()),
        }),
        "image",
      ),
      (
        LuaEventData::Network(LuaNetworkEvent {
          request_id: 5,
          method: NetworkMethod::Get,
          url: "https://example.invalid".to_string(),
          outcome: LuaNetworkOutcome::Response {
            final_url: "https://example.invalid/final".to_string(),
            status: 404,
            headers: std::collections::BTreeMap::from([(
              "content-type".to_string(),
              "text/plain".to_string(),
            )]),
            body: LuaNetworkBody::Text("missing".to_string()),
          },
        }),
        "network",
      ),
      (
        LuaEventData::Audio(LuaAudioEvent {
          id: 6,
          kind: LuaAudioEventKind::Ready,
          duration_ms: Some(1_200),
          position_ms: None,
          error: None,
        }),
        "audio",
      ),
      (
        LuaEventData::HitArea(LuaHitAreaEvent {
          relative_x: 1,
          relative_y: 2,
          id: 6,
          kind: "dragged",
          x: 7,
          y: 8,
          button: Some("left"),
          scroll: None,
          dx: Some(-1),
          dy: Some(2),
        }),
        "hitbox",
      ),
      (
        LuaEventData::Hyperlink(LuaHyperlinkEvent {
          id: 7,
          link: "target".to_string(),
          text: "Example".to_string(),
          simulated: false,
        }),
        "link",
      ),
      (
        LuaEventData::Markdown(LuaMarkdownEvent {
          scroll_offset: None,
          id: 8,
          href: "target".to_string(),
          text: "label".to_string(),
        }),
        "markdown",
      ),
      (
        LuaEventData::TextInput(LuaTextInputEvent {
          id: 9,
          kind: "changed",
          value: "value".to_string(),
        }),
        "widget_input",
      ),
      (
        LuaEventData::ScrollBox(LuaScrollBoxEvent { id: 10, x: 2, y: 3 }),
        "scrollbox",
      ),
    ];

    for (event, expected_type) in cases {
      assert_eq!(event.event_type(), expected_type);
      let data = event.to_lua_table(&lua).unwrap();
      for field in ["id", "request_id"] {
        let value = data.get::<Value>(field).unwrap();
        assert!(
          matches!(value, Value::Nil | Value::String(_)),
          "{expected_type}.{field}"
        );
      }
    }
  }

  #[test]
  fn request_ids_keep_the_full_unsigned_range_as_strings() {
    let lua = Lua::new();
    for request_id in [1, i64::MAX as u64 + 1, u64::MAX] {
      let error = LuaEventError::sanitized(LuaEventErrorCode::Io);
      let cases = [
        LuaEventData::File(LuaFileEvent {
          request_id,
          kind: LuaFileOperation::ReadText,
          path: "missing.txt".into(),
          outcome: LuaFileOutcome::Text("text".into()),
        }),
        LuaEventData::Image(LuaImageEvent {
          request_id,
          outcome: LuaImageOutcome::Converted("output".into()),
        }),
        LuaEventData::I18n(LuaI18nEvent {
          request_id,
          kind: LuaI18nEventKind::Created,
          language_code: "zh_cn".into(),
          callback_language_code: "en_us".into(),
          namespaces: None,
        }),
        LuaEventData::Network(LuaNetworkEvent {
          request_id,
          method: NetworkMethod::Get,
          url: "https://example.invalid".into(),
          outcome: LuaNetworkOutcome::Failed(error),
        }),
      ];
      for event in cases {
        let data = event.to_lua_table(&lua).unwrap();
        let Value::String(id) = data.get::<Value>("request_id").unwrap() else {
          panic!("string request ID")
        };
        let expected = match event {
          LuaEventData::File(_) => format!("file_{request_id:03}"),
          LuaEventData::Image(_) => format!("image_{request_id:03}"),
          LuaEventData::I18n(_) => format!("i18n_{request_id:03}"),
          LuaEventData::Network(_) => request_id.to_string(),
          _ => unreachable!(),
        };
        assert_eq!(id.to_str().unwrap().as_ref(), expected);
      }
    }
  }

  #[test]
  fn overlay_and_focus_have_distinct_boolean_payloads() {
    let lua = Lua::new();
    for flag in [true, false] {
      for (event, event_type, key) in [
        (
          LuaEventData::Overlay { started: flag },
          "overlay",
          "started",
        ),
        (LuaEventData::Focus { gained: flag }, "focus", "gained"),
      ] {
        assert_eq!(event.event_type(), event_type);
        let payload = event.to_lua_table(&lua).unwrap();
        let fields = payload
          .pairs::<String, Value>()
          .collect::<mlua::Result<Vec<_>>>()
          .unwrap();
        assert_eq!(fields, vec![(key.to_string(), Value::Boolean(flag))]);
      }
    }
  }

  #[test]
  fn optional_protocol_fields_are_nil_when_not_applicable() {
    let lua = Lua::new();
    let mouse = LuaEventData::mouse(MouseEvent {
      kind: MouseEventKind::Move,
      button: None,
      scroll: None,
      x: 0,
      y: 0,
    })
    .to_lua_table(&lua)
    .unwrap();
    assert_eq!(mouse.get::<Value>("button").unwrap(), Value::Nil);
    assert_eq!(mouse.get::<Value>("scroll").unwrap(), Value::Nil);

    let timer = LuaEventData::Timer(LuaTimerEvent {
      id: 1,
      timer_kind: LuaTimerKind::Timer,
      kind: LuaTimerEventKind::Finished,
      executed_count: None,
      object_id: None,
      revision: None,
    })
    .to_lua_table(&lua)
    .unwrap();
    assert_eq!(timer.get::<Value>("executed_count").unwrap(), Value::Nil);
    assert_eq!(timer.get::<Value>("tip").unwrap(), Value::Nil);
    assert_eq!(timer.get::<Value>("callback").unwrap(), Value::Nil);

    let audio = LuaEventData::Audio(LuaAudioEvent {
      id: 9,
      kind: LuaAudioEventKind::Failed,
      duration_ms: None,
      position_ms: None,
      error: Some(LuaEventError::sanitized(
        LuaEventErrorCode::BackendUnavailable,
      )),
    })
    .to_lua_table(&lua)
    .unwrap();
    assert_eq!(audio.get::<String>("kind").unwrap(), "failed");
    assert_eq!(audio.get::<Value>("duration_ms").unwrap(), Value::Nil);
    assert_eq!(audio.get::<Value>("position_ms").unwrap(), Value::Nil);
    assert_eq!(
      audio
        .get::<Table>("error")
        .unwrap()
        .get::<String>("code")
        .unwrap(),
      "backend_unavailable"
    );
  }
}
