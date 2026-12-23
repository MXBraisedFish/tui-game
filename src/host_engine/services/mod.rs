//! Host import boundary re-exporting service crates without owning their implementations.

mod preview_cache;

pub use preview_cache::{PackagePreviewCache, package_image_convert_mode};

pub(crate) use crate::host_engine::app::host_object::{HostAreaKind, HostObjectPool};
use tg_core_random as random;
use tg_core_version as version;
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
#[cfg(test)]
pub use input::KeyEvent;
pub use input::{
  ActionMapEntry, InputActionEvent, InputNotification, InputService, Key, KeyEventKind, KeyState,
  MouseButton, MouseEvent, MouseEventKind, SystemEvent, TerminalKeyCode, format_key_display,
  key_token, translate_action_map,
};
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
pub use tg_service_async::TaskId;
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
pub use file::FileTask;
#[cfg(test)]
pub use input::InputEventType;
#[cfg(test)]
pub use lua::LuaExecutionStats;
#[cfg(test)]
pub use package::PackageType;
#[cfg(test)]
pub use time::SleepTask;
