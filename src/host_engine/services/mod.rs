//! Host import boundary re-exporting service crates without owning their implementations.

#![allow(unused_imports, reason = "Shared service exports for hosted units")]

#[allow(dead_code, reason = "Package preview support for hosted pages")]
mod preview_cache;

pub use preview_cache::{PackagePreviewCache, package_image_convert_mode};

use tg_core_random as random;
use tg_core_version as version;
use tg_service_action as action;
pub(crate) use tg_service_animation as animation;
use tg_service_canvas as canvas;
use tg_service_compositor as compositor;
pub(crate) use tg_service_effect as effect;
pub(crate) use tg_service_export as export;
use tg_service_file as file;
pub(crate) use tg_service_hit_area as hit_area;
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
pub(crate) use tg_service_ui as ui;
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
pub use app_shell::{
  ActionTransitionReason, EventEnvelope, InputSubscription, TriggerRecorder, UnitKeyEvent,
};
pub use canvas::CanvasCell;
pub use compositor::{ComposedCell, ComposedFrame, FrameCompositor};
pub use effect::EffectService;
pub use export::{ExportAsyncEvent, ExportFormat, ExportScope, ExportService, ExportTask};
pub use file::FileEvent;
pub use i18n::{I18nService, LanguageLoadReport, LanguageRegistryEntry};
pub use image::{ImageConvertParams, ImageEvent, ImageService};
pub use input::{
  EditCommand, EventSeq, InputBackendKind, InputBackendStatus, InputFrameEvent, InputService,
  InputTrigger, Key, KeyState, KeyTransitionKind, ModifiersState, MouseButton, MouseEventKind,
  PointerEvent, Sequenced, TextInputEvent as FunnelTextInputEvent, WindowEvent, format_key_display,
  key_token,
};
pub use layer::{LayerBand, LayerGroupId, LayerId, LayerService, LayerSpec};
pub use layout::{
  DockNode, FloatingBase, FloatingPlacement, FloatingRegionSpec, LayoutService, Rect, RegionSize,
  Size, SplitAxis, ViewportId,
};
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
  StorageScan, StorageService, TerminalProfile, USAGE_PATHS,
};
pub use tg_service_app_shell as app_shell;
pub use tg_service_async::{TaskId, next_event_seq};
pub use tg_service_clipboard::ClipboardService;
pub use tg_service_copy_mode::{CopyModeService, CopyRect};
pub use tg_service_frame::FrameService;
pub use {tg_core_frame as frame, tg_core_ui_nav as ui_nav};

pub use tg_service_input_capture::{GlobalHookPolicy, InputCaptureService};
pub use tg_service_input_method::{ImCapabilityTier, ImPolicy, InputMethodService};
pub use tg_service_popup::{PopupDismissEvent, PopupRequest, PopupService, PopupSpec, PopupTone};
pub use tg_service_rich_text::{
  RichTextParams, RichTextSegment, RichTextService, TerminalColor, TextColor, TextMode, TextStyle,
};
pub use tg_service_terminal::{
  ForegroundFocusState, KeyboardEnhancementStatus, TerminalCapabilities, TerminalService,
};
pub use tg_service_text_layout::{DrawTextParams, TextAlign, TextDirection};

/// Measure localized or formatted text using the same layout rules as rendering.
#[allow(dead_code, reason = "Text measurement shared by hosted pages")]
pub fn measure_text_size(text: &str, params: Option<&RichTextParams>) -> Size {
  let mut draw = DrawTextParams::new(0, 0, text);
  draw.params = params.cloned();
  let (width, height) = text_layout::measure_draw_text(&draw);
  Size { width, height }
}

/// Return the rendered width of localized or formatted text.
#[allow(dead_code, reason = "Text measurement shared by hosted pages")]
pub fn measure_text_width(text: &str, params: Option<&RichTextParams>) -> u16 {
  measure_text_size(text, params).width
}

/// Measure text after applying draw parameters.
#[allow(dead_code, reason = "Text measurement shared by hosted pages")]
pub fn measure_draw_text_size(params: &DrawTextParams) -> Size {
  let (width, height) = text_layout::measure_draw_text(params);
  Size { width, height }
}

/// Return the rendered width after applying draw parameters.
#[allow(dead_code, reason = "Text measurement shared by hosted pages")]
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
pub use tg_core_input::InputEventType;
#[cfg(test)]
pub use time::SleepTask;
