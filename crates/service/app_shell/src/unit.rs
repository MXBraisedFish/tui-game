//! Public application lifecycle types and buffered callback operations.

use crate::*;
use std::time::{Duration, Instant};

/// A shell-local arena identity invalidated when its unit exits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UnitId(pub(super) (u32, u32));

/// Independent input subscriptions for one unit.
///
/// # Fields
///
/// * `actions` - Receive matched actions from the unit's action layer.
/// * `raw_keys` - Receive device-independent key transitions.
/// * `mouse` - Receive routed pointer events.
/// * `text_input` - Receive committed text and editing commands.
/// * `ime_lock` - Request ASCII input while this unit owns keyboard focus without text input.
/// * `pointer_passthrough` - Let a transparent mouse subscriber pass unconsumed pointers through.
/// * `observe_keys` - Receive key transitions without claiming raw key focus.
///
/// # Examples
///
/// ```rust
/// use tg_service_app_shell::InputSubscription;
/// let subscription = InputSubscription::default().with_mouse(false).with_text_input(true);
/// assert!(subscription.actions && subscription.text_input);
/// assert!(!subscription.mouse && !subscription.raw_keys && !subscription.ime_lock);
/// assert!(!subscription.pointer_passthrough && !subscription.observe_keys);
/// let observer = InputSubscription::default().with_pointer_passthrough(true).with_observe_keys(true);
/// assert!(observer.pointer_passthrough && observer.observe_keys && !observer.raw_keys);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputSubscription {
  /// Receive matched actions from the unit's layer.
  pub actions: bool,
  /// Receive device-independent key transitions.
  pub raw_keys: bool,
  /// Receive routed pointer events.
  pub mouse: bool,
  /// Receive committed text and editing commands.
  pub text_input: bool,
  /// Request ASCII input while this unit owns keyboard focus without text input.
  pub ime_lock: bool,
  /// Let a transparent unit with mouse delivery pass unconsumed pointer events through.
  pub pointer_passthrough: bool,
  /// Observe key transitions independently of raw key ownership.
  pub observe_keys: bool,
}

impl Default for InputSubscription {
  fn default() -> Self {
    Self {
      actions: true,
      raw_keys: false,
      mouse: true,
      text_input: false,
      ime_lock: false,
      pointer_passthrough: false,
      observe_keys: false,
    }
  }
}

impl InputSubscription {
  /// Set whether a transparent unit lets unconsumed pointer events pass through.
  pub fn with_pointer_passthrough(mut self, enabled: bool) -> Self {
    self.pointer_passthrough = enabled;
    self
  }

  /// Set whether the unit observes key transitions independently of raw key ownership.
  pub fn with_observe_keys(mut self, enabled: bool) -> Self {
    self.observe_keys = enabled;
    self
  }

  /// Set action delivery.
  pub fn with_actions(mut self, enabled: bool) -> Self {
    self.actions = enabled;
    self
  }

  /// Set raw key delivery.
  pub fn with_raw_keys(mut self, enabled: bool) -> Self {
    self.raw_keys = enabled;
    self
  }

  /// Set pointer delivery.
  pub fn with_mouse(mut self, enabled: bool) -> Self {
    self.mouse = enabled;
    self
  }

  /// Set committed text and edit command delivery.
  pub fn with_text_input(mut self, enabled: bool) -> Self {
    self.text_input = enabled;
    self
  }

  /// Set the request to restrict the input method when text input is inactive.
  pub fn with_ime_lock(mut self, enabled: bool) -> Self {
    self.ime_lock = enabled;
    self
  }
}

/// The registration and scheduling properties of an application unit.
///
/// # Fields
///
/// * `tag` - The diagnostic name.
/// * `region` - The registered layout region.
/// * `band` - The visual stacking band.
/// * `priority` - The priority within the shell and layer band.
/// * `occlusion` - The policy applied to lower-priority units.
/// * `occlusion_scope` - The regions affected by occlusion.
/// * `timing` - The fixed and dynamic timing policies.
/// * `action_mask` - The optional override for the underlying action mask.
/// * `input` - The unit's independent input subscriptions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitSpec {
  /// The diagnostic name.
  pub tag: &'static str,
  /// The registered layout region.
  pub region: ViewportId,
  /// The visual stacking band.
  pub band: LayerBand,
  /// The priority within the shell and layer band.
  pub priority: i32,
  /// The policy applied to lower-priority units.
  pub occlusion: OcclusionPolicy,
  /// The regions affected by occlusion.
  pub occlusion_scope: OcclusionScope<ViewportId>,
  /// The fixed and dynamic timing policies.
  pub timing: SessionTimingPolicy,
  /// The explicit action mask. With None, global input-blocking units use Opaque,
  /// and all other units use Transparent.
  pub action_mask: Option<ActionMaskPolicy>,
  /// The unit's independent input subscriptions.
  pub input: InputSubscription,
}

impl UnitSpec {
  /// Create a transparent unit without raw key or text capture.
  ///
  /// # Arguments
  ///
  /// * `tag` - The diagnostic name.
  /// * `region` - The layout region.
  /// * `band` - The visual stacking band.
  /// * `priority` - The unit's relative priority.
  pub fn new(tag: &'static str, region: ViewportId, band: LayerBand, priority: i32) -> Self {
    Self {
      tag,
      region,
      band,
      priority,
      occlusion: OcclusionPolicy::Transparent,
      occlusion_scope: OcclusionScope::Global,
      timing: SessionTimingPolicy::new(),
      action_mask: None,
      input: InputSubscription::default(),
    }
  }

  /// Set the policy applied to lower-priority units.
  pub fn with_occlusion(mut self, value: OcclusionPolicy) -> Self {
    self.occlusion = value;
    self
  }

  /// Set the regions affected by occlusion.
  pub fn with_occlusion_scope(mut self, value: OcclusionScope<ViewportId>) -> Self {
    self.occlusion_scope = value;
    self
  }

  /// Set the fixed and dynamic timing policies.
  pub fn with_timing(mut self, value: SessionTimingPolicy) -> Self {
    self.timing = value;
    self
  }

  /// Set the optional override for the underlying action mask.
  pub fn with_action_mask(mut self, value: Option<ActionMaskPolicy>) -> Self {
    self.action_mask = value;
    self
  }

  /// Set whether this unit is a candidate for raw key delivery.
  pub fn with_raw_key_capture(mut self, value: bool) -> Self {
    self.input.raw_keys = value;
    self
  }

  /// Set whether this unit wants text input.
  pub fn with_text_input_focus(mut self, value: bool) -> Self {
    self.input.text_input = value;
    self
  }

  /// Replace the unit's input subscriptions.
  pub fn with_input(mut self, input: InputSubscription) -> Self {
    self.input = input;
    self
  }

  /// Set whether this unit receives routed pointer events.
  pub fn with_mouse_enabled(mut self, enabled: bool) -> Self {
    self.input.mouse = enabled;
    self
  }

  /// Set whether this transparent unit lets unconsumed pointer events pass through.
  pub fn with_pointer_passthrough(mut self, enabled: bool) -> Self {
    self.input.pointer_passthrough = enabled;
    self
  }

  /// Set whether this unit observes key transitions independently of raw key ownership.
  pub fn with_observe_keys(mut self, enabled: bool) -> Self {
    self.input.observe_keys = enabled;
    self
  }

  /// Set whether the unit requests ASCII input when text input is inactive.
  pub fn with_ime_lock(mut self, enabled: bool) -> Self {
    self.input.ime_lock = enabled;
    self
  }

  pub(super) fn effective_mask(self) -> ActionMaskPolicy {
    self.action_mask.unwrap_or_else(|| {
      if self.occlusion_scope == OcclusionScope::Global
        && self.occlusion != OcclusionPolicy::Transparent
      {
        ActionMaskPolicy::Opaque
      } else {
        ActionMaskPolicy::Transparent
      }
    })
  }
}

/// A pointer event projected into the recipient viewport.
///
/// # Fields
///
/// * `event` - The original physical event.
/// * `local` - The cell within the viewport when hit testing succeeds.
/// * `inside_viewport` - Whether a physical point hit the viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitPointerEvent {
  /// The original physical event.
  pub event: PointerEvent,
  /// The cell within the viewport when hit testing succeeds.
  pub local: Option<(u16, u16)>,
  /// Whether a physical point hit the viewport.
  pub inside_viewport: bool,
}

/// A key state delivered through a unit's raw key subscription.
///
/// # Fields
///
/// * `key` - The device-independent key.
/// * `state` - The pressed, held, or released state.
/// * `modifiers` - The effective modifiers at this transition.
/// * `source` - The backend that produced the key.
/// * `synthetic` - Whether the input or shell synthesized this transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitKeyEvent {
  /// The device-independent key.
  pub key: tg_core_input::Key,
  /// The pressed, held, or released state.
  pub state: KeyState,
  /// The effective modifiers at this transition.
  pub modifiers: ModifiersState,
  /// The backend that produced the key.
  pub source: InputBackendKind,
  /// Whether the input or shell synthesized this transition.
  pub synthetic: bool,
}

/// An event delivered to one application unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnitEvent<E> {
  /// An action emitted by the unit's own action layer.
  Action(LayeredActionEvent),
  /// A pointer event routed by hit testing or focus.
  Pointer(UnitPointerEvent),
  /// Committed text or a text editing command.
  Text(TextInputEvent),
  /// A keyboard transition delivered to a raw key owner or an eligible observer.
  Key(UnitKeyEvent),
  /// The unit acquired or lost interaction focus.
  FocusChanged {
    /// Whether the unit now owns interaction focus.
    focused: bool,
  },
  /// A window event broadcast to all active units.
  Window(WindowEvent),
  /// The registered region's geometry or visibility changed.
  ViewportChanged {
    /// The last reported viewport, if available.
    previous: Option<Rect>,
    /// The new viewport or an empty rectangle.
    current: Rect,
    /// Whether the viewport is visible.
    visible: bool,
  },
  /// Higher-priority units changed this unit's occlusion.
  OcclusionChanged {
    /// The previous input and render flags.
    previous: EntryOcclusion,
    /// The current input and render flags.
    current: EntryOcclusion,
  },
  /// A route was parked in history or restored to the top.
  RouteActiveChanged {
    /// Whether the route is now active.
    active: bool,
  },
  /// An application-defined message.
  Custom(E),
}

/// The delivery target of an application message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitTarget {
  /// Deliver to one live, active unit.
  Unit(UnitId),
  /// Deliver to all active units in priority order.
  Broadcast,
}

/// A cursor request to clamp within the rendering unit's viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorAnchor {
  /// A cursor relative to the viewport's top-left corner.
  Local {
    /// The local column.
    x: u16,
    /// The local row.
    y: u16,
  },
  /// A cursor in terminal coordinates.
  Physical {
    /// The terminal column.
    x: u16,
    /// The terminal row.
    y: u16,
  },
}

impl CursorAnchor {
  pub(super) fn resolve(self, viewport: Rect) -> Option<(u16, u16)> {
    let (max_x, max_y) = (
      viewport.width.checked_sub(1)?,
      viewport.height.checked_sub(1)?,
    );
    Some(match self {
      Self::Local { x, y } => (
        viewport.x.saturating_add(x.min(max_x)),
        viewport.y.saturating_add(y.min(max_y)),
      ),
      Self::Physical { x, y } => (
        x.clamp(viewport.x, viewport.x.saturating_add(max_x)),
        y.clamp(viewport.y, viewport.y.saturating_add(max_y)),
      ),
    })
  }
}

/// The group, coordinates, and frame metadata for a render callback.
///
/// # Fields
///
/// * `unit_id` - The rendering unit.
/// * `region` - The unit's registered viewport ID.
/// * `viewport` - The physical viewport rectangle.
/// * `layer_group` - The unit's visual group.
/// * `band` - The group's visual band.
/// * `priority` - The unit's current stacking priority.
/// * `frame_number` - The unit's dynamic frame number.
pub struct RenderSurface<'a> {
  pub(super) layers: &'a mut LayerService,
  /// The rendering unit.
  pub unit_id: UnitId,
  /// The unit's registered viewport ID.
  pub region: ViewportId,
  /// The physical viewport rectangle.
  pub viewport: Rect,
  /// The unit's visual group.
  pub layer_group: LayerGroupId,
  /// The group's visual band.
  pub band: LayerBand,
  /// The unit's current stacking priority.
  pub priority: i32,
  /// The unit's dynamic frame number.
  pub frame_number: u64,
}

impl RenderSurface<'_> {
  /// Borrow the live layer service for this render.
  pub fn layers(&self) -> &LayerService {
    self.layers
  }

  /// Borrow the live layer service for drawing.
  pub fn layers_mut(&mut self) -> &mut LayerService {
    self.layers
  }
}

/// The service instances borrowed for lifecycle operations.
///
/// # Fields
///
/// * `layout` - The authority for viewport geometry.
/// * `layers` - The owner of visual groups.
/// * `actions` - The owner of action bindings and transitions.
/// * `frames` - The owner of fixed and dynamic clocks.
pub struct ShellServices<'a> {
  /// The authority for viewport geometry.
  pub layout: &'a mut LayoutService,
  /// The owner of visual groups.
  pub layers: &'a mut LayerService,
  /// The owner of action bindings and transitions.
  pub actions: &'a mut ActionService,
  /// The owner of fixed and dynamic clocks.
  pub frames: &'a mut FrameService,
}

/// The application work and presentation requests produced by one tick.
///
/// # Fields
///
/// * `commands` - The commands in callback order, with their originating unit.
/// * `orphaned_tasks` - Unfinished tasks from units removed during the tick. Direct removals return their tasks separately.
/// * `should_present` - Whether to present the composed frame.
/// * `cursor` - The highest-ranked rendering unit's clipped cursor.
/// * `next_wakeup_deadline` - The earliest clock or external deadline.
/// * `text_input_active` - Whether the keyboard target subscribes to text input.
/// * `suppress_text_in_frame` - Whether a callback suppressed remaining text this tick.
/// * `raw_key_capture_active` - Whether the keyboard target accepts new raw key presses.
/// * `ime_locked` - Whether to restrict the input method for this tick.
#[derive(Debug)]
pub struct StepOutcome<Cmd> {
  /// The commands in callback order, with their originating unit.
  pub commands: Vec<(UnitId, Cmd)>,
  /// Unfinished tasks from units removed during the tick. Direct removals return their tasks separately.
  pub orphaned_tasks: Vec<TaskId>,
  /// Whether to present the composed frame.
  pub should_present: bool,
  /// The highest-ranked rendering unit's clipped cursor.
  pub cursor: Option<(u16, u16)>,
  /// The earliest clock or external deadline.
  pub next_wakeup_deadline: Option<Instant>,
  /// Whether the keyboard target subscribes to text input, independent of frame suppression.
  pub text_input_active: bool,
  /// Whether text activation or [`UnitContext::suppress_text_this_frame`] suppressed text this tick.
  pub suppress_text_in_frame: bool,
  /// Whether the keyboard target accepts new raw key presses.
  pub raw_key_capture_active: bool,
  /// Whether to restrict the input method for this tick.
  pub ime_locked: bool,
}

/// The common lifecycle for any hosted application unit.
///
/// Mutations requested through [`UnitContext`] take effect after the callback.
/// A covered unit can still receive events and advance both clocks. A parked route
/// is inactive until restored to the top of its region's route stack.
pub trait AppUnit<Ctx, E, Cmd> {
  /// Initialize the unit after its resources have been allocated.
  fn init(&mut self, _ctx: &mut UnitContext<'_, Ctx, Cmd>) {}
  /// Handle a routed event or lifecycle notification.
  fn handle_event(
    &mut self,
    _ctx: &mut UnitContext<'_, Ctx, Cmd>,
    _event: &EventEnvelope<UnitEvent<E>>,
  ) {
  }
  /// Advance one fixed simulation step.
  fn update(&mut self, _ctx: &mut UnitContext<'_, Ctx, Cmd>, _fixed_dt: Duration) {}
  /// Advance dynamic state for a frame, including when visually covered.
  ///
  /// # Arguments
  ///
  /// * `ctx` - The unit's operations and environment.
  /// * `frame_dt` - The elapsed dynamic frame time.
  /// * `alpha` - The fixed-step interpolation fraction.
  fn update_frame(
    &mut self,
    _ctx: &mut UnitContext<'_, Ctx, Cmd>,
    _frame_dt: Duration,
    _alpha: f64,
  ) {
  }
  /// Draw into the assigned group and optionally request a cursor.
  fn render(
    &mut self,
    _ctx: &mut UnitContext<'_, Ctx, Cmd>,
    _surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    None
  }
  /// Finish the unit before the shell releases its resources.
  fn exit(&mut self, _ctx: &mut UnitContext<'_, Ctx, Cmd>) {}
}

pub(super) struct Edits<Cmd> {
  pub pointer_consumed: Option<bool>,
  pub suppress_text: bool,
  pub spec: UnitSpec,
  pub actions: Option<Vec<ActionBinding>>,
  pub reset_fixed: bool,
  pub redraw: bool,
  pub tasks: Vec<(TaskId, bool)>,
  pub commands: Vec<Cmd>,
}

impl<Cmd> Edits<Cmd> {
  pub(super) fn new(spec: UnitSpec) -> Self {
    Self {
      pointer_consumed: None,
      suppress_text: false,
      spec,
      actions: None,
      reset_fixed: false,
      redraw: false,
      tasks: Vec::new(),
      commands: Vec::new(),
    }
  }
}

/// The unit's read-only registration snapshot, environment, and buffered operations.
///
/// Queries about the unit return its state at callback entry. Environment changes
/// are immediate. Unit operations are applied together after the callback.
///
/// # Examples
///
/// ```rust
/// use std::time::Instant;
/// use tg_core_input::{InputTrigger, Key, TriggerPattern};
/// use tg_service_app_shell::*;
/// struct Editor;
/// impl AppUnit<(), (), &'static str> for Editor {
///   fn init(&mut self, ctx: &mut UnitContext<'_, (), &'static str>) {
///     ctx.set_actions(vec![ActionBinding {
///       pattern: TriggerPattern::single(InputTrigger::Key(Key::A)),
///       action: "apply".into(), priority: 1,
///     }]);
///     ctx.set_text_input_focus(true);
///     ctx.request_render();
///     ctx.emit_command("ready");
///   }
/// }
/// let now = Instant::now();
/// let mut layout = LayoutService::new();
/// let region = layout.allocate_viewport();
/// let mut services = ShellServices {
///   layout: &mut layout, layers: &mut LayerService::new(),
///   actions: &mut ActionService::new(), frames: &mut FrameService::new(now),
/// };
/// let mut shell = AppShell::new();
/// let spec = UnitSpec::new("editor", region, LayerBand::Session, 0);
/// let id = shell.spawn_unit(spec, Editor, &mut services, &mut ());
/// let action = shell.unit_action_layer(id).unwrap();
/// assert_eq!(services.actions.layer_bindings(action).unwrap()[0].action, "apply");
/// let step = shell.step_tick(now, &mut services, &mut (), &[], vec![], &[]);
/// assert!(step.text_input_active);
/// assert_eq!(step.commands, [(id, "ready")]);
/// ```
pub struct UnitContext<'a, Ctx, Cmd> {
  pub(super) id: UnitId,
  pub(super) spec: UnitSpec,
  pub(super) viewport: Rect,
  pub(super) layer_group: LayerGroupId,
  pub(super) occlusion: EntryOcclusion,
  pub(super) route_active: bool,
  pub(super) layout: &'a LayoutService,
  pub(super) env: &'a mut Ctx,
  pub(super) edits: &'a mut Edits<Cmd>,
}

impl<Ctx, Cmd> UnitContext<'_, Ctx, Cmd> {
  /// Return the unit's identity.
  pub fn id(&self) -> UnitId {
    self.id
  }

  /// Return the unit's diagnostic name.
  pub fn tag(&self) -> &'static str {
    self.spec.tag
  }

  /// Return the unit's layout region.
  pub fn region(&self) -> ViewportId {
    self.spec.region
  }

  /// Return the unit's physical viewport.
  pub fn viewport(&self) -> Rect {
    self.viewport
  }

  /// Return the unit's group for visual layers.
  pub fn layer_group(&self) -> LayerGroupId {
    self.layer_group
  }

  /// Return the unit's priority.
  pub fn priority(&self) -> i32 {
    self.spec.priority
  }

  /// Return the unit's resolved occlusion state.
  pub fn occlusion(&self) -> EntryOcclusion {
    self.occlusion
  }

  /// Report whether the unit is active in its route stack.
  pub fn is_route_active(&self) -> bool {
    self.route_active
  }

  /// Borrow the authoritative layout for the duration of this callback.
  pub fn layout(&self) -> &LayoutService {
    self.layout
  }

  /// Borrow the shared application environment.
  pub fn env(&self) -> &Ctx {
    self.env
  }

  /// Mutably borrow the shared application environment.
  pub fn env_mut(&mut self) -> &mut Ctx {
    self.env
  }

  /// Borrow the layout and mutable application environment together.
  ///
  /// Use the disjoint borrows to construct a rendering context with the authoritative
  /// layout and services stored in the application environment.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use std::time::Instant;
  /// use tg_service_app_shell::*;
  ///
  /// struct StoreWidth;
  /// impl AppUnit<u16, (), ()> for StoreWidth {
  ///   fn init(&mut self, ctx: &mut UnitContext<'_, u16, ()>) {
  ///     let (layout, width) = ctx.layout_and_env_mut();
  ///     *width = layout.physical_size().width;
  ///   }
  /// }
  ///
  /// let mut layout = LayoutService::new();
  /// layout.resize_physical(120, 36);
  /// let region = layout.allocate_viewport();
  /// let mut services = ShellServices {
  ///   layout: &mut layout, layers: &mut LayerService::new(),
  ///   actions: &mut ActionService::new(), frames: &mut FrameService::new(Instant::now()),
  /// };
  /// let mut width = 0;
  /// AppShell::new().spawn_unit(
  ///   UnitSpec::new("width", region, LayerBand::Session, 0), StoreWidth, &mut services, &mut width,
  /// );
  /// assert_eq!(width, 120);
  /// ```
  pub fn layout_and_env_mut(&mut self) -> (&LayoutService, &mut Ctx) {
    (self.layout, self.env)
  }

  /// Replace the bindings in this unit's action layer.
  pub fn set_actions(&mut self, bindings: Vec<ActionBinding>) {
    self.edits.actions = Some(bindings);
  }

  /// Remove all bindings in this unit's action layer.
  pub fn clear_actions(&mut self) {
    self.set_actions(Vec::new());
  }

  /// Set the unit's action preference, subject to route state and input occlusion.
  pub fn set_actions_enabled(&mut self, enabled: bool) {
    self.edits.spec.input.actions = enabled;
  }

  /// Buffer the priority within the shell and layer band.
  pub fn set_priority(&mut self, value: i32) {
    self.edits.spec.priority = value;
  }

  /// Buffer the policy applied to lower-priority units.
  pub fn set_occlusion(&mut self, value: OcclusionPolicy) {
    self.edits.spec.occlusion = value;
  }

  /// Buffer the regions affected by occlusion.
  pub fn set_occlusion_scope(&mut self, value: OcclusionScope<ViewportId>) {
    self.edits.spec.occlusion_scope = value;
  }

  /// Buffer the optional override for the underlying action mask.
  pub fn set_action_mask(&mut self, value: Option<ActionMaskPolicy>) {
    self.edits.spec.action_mask = value;
  }

  /// Return the input subscriptions at callback entry.
  pub fn input_subscription(&self) -> InputSubscription {
    self.spec.input
  }

  /// Replace the buffered input subscriptions.
  pub fn set_input_subscription(&mut self, subscription: InputSubscription) {
    self.edits.spec.input = subscription;
  }

  /// Buffer the preference for pointer delivery.
  pub fn set_mouse_enabled(&mut self, enabled: bool) {
    self.edits.spec.input.mouse = enabled;
  }

  /// Buffer whether this transparent unit lets unconsumed pointer events pass through.
  pub fn set_pointer_passthrough(&mut self, enabled: bool) {
    self.edits.spec.input.pointer_passthrough = enabled;
  }

  /// Buffer whether this unit observes key transitions independently of raw key ownership.
  pub fn set_observe_keys(&mut self, enabled: bool) {
    self.edits.spec.input.observe_keys = enabled;
  }

  /// Stop this pointer event from reaching any lower unit.
  ///
  /// This only affects the current pointer callback. Action-layer transitions have
  /// already been routed by the time the callback runs.
  pub fn consume_pointer(&mut self) {
    if let Some(consumed) = &mut self.edits.pointer_consumed {
      *consumed = true;
    }
  }

  /// Buffer the request to restrict the input method when text input is inactive.
  pub fn set_ime_lock(&mut self, enabled: bool) {
    self.edits.spec.input.ime_lock = enabled;
  }

  /// Buffer the preference for raw key delivery.
  pub fn set_raw_key_capture(&mut self, value: bool) {
    self.edits.spec.input.raw_keys = value;
  }

  /// Buffer the preference for text input. Enabling it during a tick suppresses
  /// subsequent text and edit commands until the next tick.
  pub fn set_text_input_focus(&mut self, value: bool) {
    self.edits.spec.input.text_input = value;
  }

  /// Discard subsequent text and edit commands for all units in this tick.
  ///
  /// Use this when switching fields within an existing text subscription. The
  /// request takes effect after the callback and leaves earlier deliveries intact.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use std::time::Instant;
  /// use tg_service_app_shell::*;
  /// struct Editor;
  /// impl AppUnit<(), (), ()> for Editor {
  ///   fn handle_event(&mut self, ctx: &mut UnitContext<'_, (), ()>,
  ///                   event: &EventEnvelope<UnitEvent<()>>) {
  ///     if let UnitEvent::Custom(()) = event.payload {
  ///       ctx.suppress_text_this_frame();
  ///     }
  ///   }
  /// }
  /// let now = Instant::now();
  /// let mut layout = LayoutService::new();
  /// let region = layout.allocate_viewport();
  /// let mut services = ShellServices {
  ///   layout: &mut layout, layers: &mut LayerService::new(),
  ///   actions: &mut ActionService::new(), frames: &mut FrameService::new(now),
  /// };
  /// let mut shell = AppShell::new();
  /// let spec = UnitSpec::new("editor", region, LayerBand::Session, 0).with_text_input_focus(true);
  /// shell.spawn_unit(spec, Editor, &mut services, &mut ());
  /// let events = vec![(UnitTarget::Broadcast, ())];
  /// let step = shell.step_tick(now, &mut services, &mut (), &[], events, &[]);
  /// assert!(step.text_input_active && step.suppress_text_in_frame);
  /// assert!(!shell.step_tick(now, &mut services, &mut (), &[], vec![], &[]).suppress_text_in_frame);
  /// ```
  pub fn suppress_text_this_frame(&mut self) {
    self.edits.suppress_text = true;
  }

  /// Buffer the fixed update rate.
  pub fn set_fixed_rate(&mut self, value: Option<FixedRate>) {
    self.edits.spec.timing.fixed_rate = value;
  }

  /// Buffer the dynamic frame target.
  pub fn set_target_fps(&mut self, value: TargetFps) {
    self.edits.spec.timing.target_fps = value;
  }

  /// Discard accumulated fixed time after the callback.
  pub fn reset_fixed_accumulator(&mut self) {
    self.edits.reset_fixed = true;
  }

  /// Request an on-demand dynamic frame and a render when eligible.
  pub fn request_render(&mut self) {
    self.edits.redraw = true;
  }

  /// Track an unfinished task until it completes or ownership is returned.
  pub fn track_task(&mut self, task: TaskId) {
    self.edits.tasks.push((task, true));
  }

  /// Stop tracking a completed or transferred task.
  pub fn untrack_task(&mut self, task: TaskId) {
    self.edits.tasks.push((task, false));
  }

  /// Queue a command for the application after this tick.
  pub fn emit_command(&mut self, command: Cmd) {
    self.edits.commands.push(command);
  }
}
