//! Page scaffolds, menus, basic controls, text input, scroll views, data tables with
//! pagination, and popup overlays for hosted terminal UI units.
//!
//! Give each owner a [`UiHost`] and borrow the shared services through
//! [`UiRenderContext`] when drawing.
//!
//! # Examples
//!
//! ```rust
//! use tg_service_ui::{MenuList, MenuListItem, MenuListStyle, UiHost};
//!
//! let mut host = UiHost::new();
//! let mut menu = MenuList::new(&mut host, vec![MenuListItem::new("Play")], MenuListStyle::default());
//! assert_eq!(menu.activate_selected(), Some(0));
//! menu.dispose(&mut host);
//! assert!(host.hit_areas().is_empty());
//! ```

mod controls;
mod host;
mod menu;
mod popup;
mod render;
mod scaffold;
mod scroll_view;
mod table;
mod text_input;

#[cfg(test)]
mod tests;

pub use controls::{
  ActionButton, ActionButtonStyle, ActionButtonTone, ButtonRow, ButtonRowEvent, ProgressBar,
  ProgressBarStyle, ProgressFillOrigin, ProgressSegmentStyle, TabBar, TabBarEvent, TabBarItem,
  TabBarStyle,
};
pub use host::UiHost;
pub use menu::{MenuList, MenuListAlign, MenuListEvent, MenuListItem, MenuListStyle};
pub use popup::{PopupInteraction, PopupOverlay};
pub use render::{ChildSliceSpec, UiRenderContext};
pub use scaffold::{PageScaffold, PageScaffoldEvent, PageScaffoldLayout, PageScaffoldSpec};
pub use scroll_view::{
  ScrollView, ScrollViewEvent, ScrollViewFrame, ScrollViewOptions, ScrollViewStyle,
  ScrollbarPolicy, ScrollbarVisibility,
};
pub use table::{
  ColumnWidth, DataTable, DataTableColumn, DataTableEvent, DataTableRow, DataTableStyle,
  PaginationBar, PaginationBarEvent, PaginationBarStyle, TableOverflow, TableSelectionMode,
};
pub use text_input::{
  TextInput, TextInputAction, TextInputMode, TextInputOptions, TextInputOutcome, TextInputStyle,
};
pub use tg_core_geometry::{Rect, Size};
pub use tg_core_input::{
  EditCommand, EventEnvelope, EventSeq, ModifiersState, MouseButton, MouseEventKind, PointerEvent,
  ScrollDirection, TextInputEvent,
};
pub use tg_core_style::{TerminalColor, TextColor, TextStyle};
pub use tg_core_ui_nav::{FocusRing, GridSelection, ListSelection, PageWindow};
pub use tg_service_animation::{
  AnimationClock, AnimationObjects, AnimationService, AnimationUpdate,
};
pub use tg_service_effect::{EffectError, EffectPass, EffectPipeline, EffectService};
pub use tg_service_hit_area::{
  HitAreaEvent, HitAreaId, HitAreaOptions, HitAreaRegistry, PointerDispatchOutcome,
};
pub use tg_service_layer::{LayerBand, LayerGroupId, LayerId, LayerPointerPolicy, LayerService};
pub use tg_service_layout::LayoutService;
pub use tg_service_popup::{PopupDismissEvent, PopupId, PopupService, PopupSpec, PopupTone};
pub use tg_service_render::{BorderStyle, RenderService};
pub use tg_service_rich_text::RichTextParams;
pub use tg_service_text_layout::{
  DrawTextParams, TextAlign, TextDirection, TextMode, TextWrapMode,
};
