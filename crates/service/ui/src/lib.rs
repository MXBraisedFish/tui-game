//! Per-unit UI hosting, rendering context, menus, and popup overlays.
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

mod host;
mod menu;
mod popup;
mod render;

#[cfg(test)]
mod tests;

pub use host::UiHost;
pub use menu::{MenuList, MenuListAlign, MenuListEvent, MenuListItem, MenuListStyle};
pub use popup::{PopupInteraction, PopupOverlay};
pub use render::UiRenderContext;
pub use tg_core_geometry::{Rect, Size};
pub use tg_core_input::{
  EventEnvelope, EventSeq, ModifiersState, MouseButton, MouseEventKind, PointerEvent,
  ScrollDirection,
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
pub use tg_service_render::RenderService;
pub use tg_service_text_layout::{DrawTextParams, TextAlign, TextDirection, TextMode};
