//! Host import boundary re-exporting service crates without owning their implementations.

mod preview_cache;

pub use preview_cache::{PackagePreviewCache, package_image_convert_mode};

pub(crate) use crate::host_engine::app::host_object::{HostAreaKind, HostObjectPool};
use tg_core_random as random;
use tg_core_version as version;
use tg_service_action as action;
pub(crate) use tg_service_animation as animation;
use tg_service_canvas as canvas;
use tg_service_compositor as compositor;
pub(crate) use tg_service_export as export;
use tg_service_file as file;
use tg_service_i18n as i18n;
use tg_service_image as image;
use tg_service_input as input;
use tg_service_layer as layer;
use tg_service_layout as layout;
use tg_service_log as log;
use tg_service_lua as lua;
use tg_service_package as package;
use tg_service_presenter as presenter;
use tg_service_render as render;
use tg_service_storage as storage;
pub use tg_service_text_layout as text_layout;
use tg_service_time as time;
pub(crate) use tg_service_widget as widget;

pub use action::{
  ActionBinding, ActionEvent, ActionMapEntry, ActionScope, ActionService, translate_action_bindings,
};
pub use animation::{
  AnimationBinding, AnimationClock, AnimationEasing, AnimationHandle, AnimationInterpolation,
  AnimationOwner, AnimationPlaybackOptions, AnimationProperty, AnimationRepeatCount,
  AnimationRepeatMode, AnimationRepeatOptions, AnimationService, AnimationSource, AnimationTarget,
  AnimationValue, TweenDefinition,
};
pub use canvas::CanvasCell;
pub use compositor::{ComposedCell, ComposedFrame, FrameCompositor};
pub use export::{ExportAsyncEvent, ExportService, ExportTask};
pub use file::FileEvent;
pub use i18n::{I18nService, LanguageRegistryEntry};
pub use image::{ImageConvertParams, ImageEvent, ImageService};
pub use input::{
  EditCommand, EventSeq, InputBackendKind, InputFrameEvent, InputService, InputTrigger, Key,
  KeyState, KeyTransitionKind, ModifiersState, MouseButton, MouseEventKind, PointerEvent,
  Sequenced, TextInputEvent as FunnelTextInputEvent, WindowEvent, format_key_display, key_token,
};
// Legacy UI bridge; remove when pages are rebuilt.
pub use tg_core_input::{
  InputActionEvent, InputEventType, MouseEvent, TerminalKeyCode, TerminalKeyEvent,
};

// Legacy UI bridge; remove when pages are rebuilt.
/// Convert a scoped action event into the legacy UI action payload.
pub fn action_event_to_legacy(event: &ActionEvent) -> InputActionEvent {
  InputActionEvent {
    event_type: event.event_type,
    action: event.action.clone(),
    state: event.state,
  }
}

// Legacy UI bridge; remove when pages are rebuilt.
/// Project a normalized pointer event with cell coordinates into the legacy UI mouse payload.
pub fn pointer_event_to_legacy_mouse(pointer: PointerEvent) -> Option<MouseEvent> {
  let (x, y) = pointer.position?;
  Some(MouseEvent {
    kind: pointer.kind,
    button: pointer.button,
    scroll: pointer.scroll,
    x,
    y,
  })
}

// Legacy UI bridge; remove when pages are rebuilt.
/// Convert a normalized text editing command into the legacy terminal editing key payload.
pub fn edit_command_to_legacy_terminal_key(command: EditCommand) -> Option<TerminalKeyEvent> {
  let (code, ctrl, shift) = match command {
    EditCommand::Backspace => (TerminalKeyCode::Backspace, false, false),
    EditCommand::Delete => (TerminalKeyCode::Delete, false, false),
    EditCommand::Enter => (TerminalKeyCode::Enter, false, false),
    EditCommand::Escape => (TerminalKeyCode::Esc, false, false),
    EditCommand::MoveLeft { select, word } => (TerminalKeyCode::Left, word, select),
    EditCommand::MoveRight { select, word } => (TerminalKeyCode::Right, word, select),
    EditCommand::MoveUp { select } => (TerminalKeyCode::Up, false, select),
    EditCommand::MoveDown { select } => (TerminalKeyCode::Down, false, select),
    EditCommand::Home { select } => (TerminalKeyCode::Home, false, select),
    EditCommand::End { select } => (TerminalKeyCode::End, false, select),
    EditCommand::SelectAll => (TerminalKeyCode::Char('a'), true, false),
    EditCommand::Copy => (TerminalKeyCode::Char('c'), true, false),
    EditCommand::Cut => (TerminalKeyCode::Char('x'), true, false),
    EditCommand::Paste => (TerminalKeyCode::Char('v'), true, false),
    EditCommand::Tab => return None,
  };
  Some(TerminalKeyEvent { code, ctrl, shift })
}
pub use layer::{LayerBand, LayerGroupId, LayerId, LayerService, LayerSpec};
pub use layout::{LayoutService, Rect, Size};
pub use log::{
  HostLogMessage, LogLevel, LogPrintOptions, LogService, LogSessionId, LogSessionKind, LogSource,
};
pub use lua::{
  GameService, GameStartOptions, LuaActionState, LuaApiConfig, LuaEnqueueError, LuaErrorStage,
  LuaEventBroker, LuaEventData, LuaEventRoute, LuaHostCommand, LuaObjectPool, LuaRoutableEvent,
  LuaService, LuaSessionDiagnostics, LuaSessionError, LuaSessionKind, LuaSessionSpec,
  LuaSessionToken, LuaTaskOperation, ScreensaverService,
};
pub use package::{
  PackageAsset, PackageAsyncEvent, PackageEvent, PackageId, PackageInfo, PackageListEntry,
  PackageService, PackageSource,
};
pub use presenter::FramePresenter;
pub use random::{RandomGeneratorId, RandomSeed, RandomService};
pub use render::{BorderStyle, RenderService};
pub use storage::{
  ActionKeyMap, BestGameSave, DisplayFpsLimit, DisplayLogoMode, DisplayOrderMode,
  DisplaySettingsProfile, DisplaySourceMode, GamePackageState, GameSaveCapabilities,
  KeyBindingsProfile, PackageDefaultState, PackageStateProfile, ScreensaverPackageState,
  StorageScan, StorageService, USAGE_PATHS,
};
pub use tg_service_async::{TaskId, next_event_seq};
pub use tg_service_clipboard::ClipboardService;
pub use tg_service_copy_mode::{CopyModeService, CopyRect};

pub use tg_service_input_capture::{GlobalHookPolicy, InputCaptureService};
pub use tg_service_input_method::{ImPolicy, InputMethodService};
pub use tg_service_popup::{PopupDismissEvent, PopupRequest, PopupService, PopupSpec};
pub use tg_service_rich_text::{
  RichTextParams, RichTextSegment, RichTextService, TerminalColor, TextColor, TextMode, TextStyle,
};
pub use tg_service_terminal::TerminalService;
pub use tg_service_text_layout::{DrawTextParams, TextAlign};

/// Measure localized or formatted text using the same layout rules as rendering.
pub fn measure_text_size(text: &str, params: Option<&RichTextParams>) -> Size {
  let mut draw = DrawTextParams::new(0, 0, text);
  draw.params = params.cloned();
  let (width, height) = text_layout::measure_draw_text(&draw);
  Size { width, height }
}

/// Return the rendered width of localized or formatted text.
pub fn measure_text_width(text: &str, params: Option<&RichTextParams>) -> u16 {
  measure_text_size(text, params).width
}

/// Measure text after applying draw parameters.
pub fn measure_draw_text_size(params: &DrawTextParams) -> Size {
  let (width, height) = text_layout::measure_draw_text(params);
  Size { width, height }
}

/// Return the rendered width after applying draw parameters.
pub fn measure_draw_text_width(params: &DrawTextParams) -> u16 {
  measure_draw_text_size(params).width
}

pub use time::{TimeAsyncEvent, TimeService, TimerId};
pub use version::HOST_VERSION;
#[allow(unused_imports)]
pub use widget::LayerPointerMeta;
pub use widget::{
  HitAreaEvent, HitAreaId, HitAreaOptions, HitAreaService, Overflow, ProgressBarFillOrigin,
  ProgressBarId, ProgressBarOptions, ProgressBarSegmentStyle, ProgressBarService,
  RuntimeObjectPool, RuntimeObjectPoolOwner, ScrollBoxId, ScrollBoxOptions, ScrollBoxService,
  ScrollbarLayout, ScrollbarPolicy, ScrollbarVisibility, TableBorderMode, TableColumn,
  TableDrawParams, TableId, TableOptions, TableOverflow, TableRow, TableService, TableStyle,
  TextInputCursorShape, TextInputEvent, TextInputId, TextInputMode, TextInputOptions,
  TextInputRenderParams, TextInputService,
};
pub use widget::{UiEvent, UiObjectPool, UiObjectPoolOwner};

#[cfg(test)]
pub use action::TriggerPattern;
#[cfg(test)]
pub use file::FileTask;
#[cfg(test)]
pub use input::{FunnelInputEvent, KeyTransition};
#[cfg(test)]
pub use lua::LuaExecutionStats;
#[cfg(test)]
pub use package::PackageType;
#[cfg(test)]
pub use time::SleepTask;
