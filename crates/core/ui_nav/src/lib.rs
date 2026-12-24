//! Dynamic priority stacking, multi-region route history, and navigation math primitives.
//!
//! This core crate has zero internal or third-party dependencies and contains only pure
//! data models and algorithms for UI stacking, routing, and interaction navigation.
//!
//! # Examples
//!
//! ```rust
//! use std::time::Duration;
//! use tg_core_ui_nav::{
//!   EntryOcclusion, FocusRing, GridSelection, ListSelection, OcclusionPolicy, OcclusionScope,
//!   PageWindow, PriorityEntrySpec, PriorityStack, RepeatClock, RouteStack,
//! };
//!
//! let mut stack = PriorityStack::new();
//! stack.insert(
//!   "page",
//!   PriorityEntrySpec {
//!     region: "main",
//!     priority: 10,
//!     occlusion: OcclusionPolicy::Opaque,
//!     scope: OcclusionScope::Region("main"),
//!     enabled: true,
//!   },
//! );
//! stack.insert(
//!   "modal",
//!   PriorityEntrySpec {
//!     region: "main",
//!     priority: 20,
//!     occlusion: OcclusionPolicy::InputOnly,
//!     scope: OcclusionScope::Global,
//!     enabled: true,
//!   },
//! );
//! assert_eq!(stack.focused(), Some("modal"));
//! assert_eq!(
//!   stack.occlusion(&"page"),
//!   Some(EntryOcclusion {
//!     input_blocked: true,
//!     render_occluded: false,
//!   })
//! );
//!
//! let mut routes = RouteStack::with_root("home");
//! routes.push("settings");
//! assert_eq!(routes.current(), Some(&"settings"));
//!
//! let mut focus = FocusRing::new(3, true);
//! assert_eq!(focus.prev(), Some(2));
//!
//! let mut list = ListSelection::new(10, 4);
//! assert_eq!(list.page_down(), Some(4));
//!
//! let mut pages = PageWindow::new(25, 10);
//! assert_eq!(pages.jump_to_item(22), 2);
//!
//! let mut grid = GridSelection::new(3, 7);
//! assert_eq!(grid.move_up(true), Some(6));
//!
//! let mut repeat = RepeatClock::new(Duration::from_millis(300), Duration::from_millis(50));
//! assert!(repeat.press("down"));
//! assert_eq!(repeat.advance(Duration::from_millis(350)), 2);
//! ```

mod focus_ring;
mod grid_selection;
mod list_selection;
mod page_window;
mod priority_stack;
mod repeat_clock;
mod route_stack;

pub use focus_ring::FocusRing;
pub use grid_selection::GridSelection;
pub use list_selection::ListSelection;
pub use page_window::PageWindow;
pub use priority_stack::{
  EntryOcclusion, OcclusionChange, OcclusionPolicy, OcclusionScope, PriorityEntrySpec,
  PriorityStack, StackDiff,
};
pub use repeat_clock::RepeatClock;
pub use route_stack::RouteStack;
