//! Schedule application units through one lifecycle, with scoped input and separate frame clocks.
//!
//! Use the same service instances for a shell's entire lifetime. Feed the action service
//! via `AppShell::sync_input_actions` before a tick, then execute the returned commands and present
//! the composed output when requested. Record actual presentations with `FrameService`.
//!
//! # Examples
//!
//! ```rust
//! use std::time::Instant;
//! use tg_service_app_shell::*;
//! struct Page;
//! impl AppUnit<Vec<&'static str>, (), ()> for Page {
//!   fn init(&mut self, ctx: &mut UnitContext<'_, Vec<&'static str>, ()>) {
//!     ctx.env_mut().push("init");
//!   }
//!   fn exit(&mut self, ctx: &mut UnitContext<'_, Vec<&'static str>, ()>) {
//!     ctx.env_mut().push("exit");
//!   }
//! }
//! let now = Instant::now();
//! let mut layout = LayoutService::new();
//! let region = layout.allocate_viewport();
//! layout.set_dock_tree(Some(tg_service_layout::DockNode::Slot {
//!   id: region, size: tg_service_layout::RegionSize::Fill(1), visible: true,
//! }));
//! let mut services = ShellServices {
//!   layout: &mut layout, layers: &mut LayerService::new(), actions: &mut ActionService::new(),
//!   frames: &mut FrameService::new(now),
//! };
//! let (mut shell, mut env) = (AppShell::new(), Vec::new());
//! let id = shell.spawn_unit(UnitSpec::new("page", region, LayerBand::Session, 0), Page, &mut services, &mut env);
//! assert_eq!(shell.focused_unit(), Some(id));
//! assert!(shell.step_tick(now, &mut services, &mut env, &[], vec![], &[]).should_present);
//! assert_eq!(shell.despawn_unit(id, &mut services, &mut env), Some(vec![]));
//! assert_eq!(env, ["init", "exit"]);
//! ```

mod shell;
mod tools;
mod unit;

pub use shell::AppShell;
pub use tools::{NavRepeater, TriggerRecorder};
pub use unit::{
  AppUnit, CursorAnchor, InputSubscription, RenderSurface, ShellServices, StepOutcome, UnitContext,
  UnitEvent, UnitId, UnitKeyEvent, UnitPointerEvent, UnitSpec, UnitTarget,
};

pub use tg_core_geometry::Rect;
pub use tg_core_input::{
  ActionTransitionReason, EventEnvelope, EventSeq, InputBackendKind, KeyState, KeyTransition,
  ModifiersState, PointerEvent, Sequenced, TextInputEvent, WindowEvent,
};
pub use tg_core_ui_nav::{EntryOcclusion, OcclusionPolicy, OcclusionScope};
pub use tg_service_action::{
  ActionBinding, ActionLayerId, ActionMaskPolicy, ActionService, LayeredActionEvent,
};
pub use tg_service_async::TaskId;
pub use tg_service_frame::{FixedRate, FrameClockId, FrameService, SessionTimingPolicy, TargetFps};
pub use tg_service_input::{InputFrameEvent, InputService};
pub use tg_service_layer::{LayerBand, LayerGroupId, LayerService};
pub use tg_service_layout::{LayoutService, ViewportId};

#[cfg(test)]
mod tests;
