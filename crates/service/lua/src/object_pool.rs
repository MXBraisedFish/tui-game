//! UI and runtime object pools owned by exactly one Lua session.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::{Rc, Weak};
use std::time::Duration;

mod animation;
mod input;
pub(crate) use animation::LuaAnimationBinding;
mod link;
mod markdown;
mod progressbar;
pub(crate) use markdown::LuaMarkdownBinding;
pub(crate) use progressbar::LuaProgressbarBinding;
mod scene;
pub(crate) use scene::{ReplayStep, RustEffectStep};
mod scrollbox;
pub(crate) use input::LuaInputBinding;
pub(crate) use link::LuaLinkBinding;
pub(crate) use scrollbox::{LuaScrollboxBinding, SurfacePlacement};

use crate::{LuaEventData, LuaTimerEvent, LuaTimerEventKind, LuaTimerKind};
use tg_core_input::{MouseButton, MouseEvent, MouseEventKind};
use tg_service_time::{ScheduledTimerId, TimeService};

/// Script-facing configuration owned by one timer.
///
/// # Fields
///
/// * `duration` - The active duration in seconds.
/// * `delay` - The initial wait in seconds.
/// * `interval` - The additional wait between executions.
/// * `looping` - Whether repeated executions are enabled.
/// * `repetitions` - The optional total execution limit.
#[derive(Clone)]
pub(crate) struct LuaTimerBinding {
  /// The active duration in seconds.
  pub duration: f64,
  /// The initial delay in seconds.
  pub delay: f64,
  /// The additional recurring gap in seconds.
  pub interval: f64,
  /// Whether more than one execution is enabled.
  pub looping: bool,
  /// The optional total number of executions when looping.
  pub repetitions: Option<u32>,
}

use tg_service_widget::{
  HitAreaId, HitAreaOptions, HitAreaService, RuntimeObjectPool, RuntimeObjectPoolOwner,
  SliceService, UiObjectPool, UiObjectPoolOwner,
};

/// Configuration retained by a session-owned script hitbox.
///
/// # Fields
///
/// * `width` - The configured width in terminal columns.
/// * `height` - The configured height in terminal rows.
/// * `options` - The hover and drag event switches.
/// * `placement` - The original origins retained by the latest drawing submission.
#[derive(Clone, Copy)]
pub(crate) struct LuaHitboxBinding {
  /// The configured width in terminal columns.
  pub width: u16,
  /// The configured height in terminal rows.
  pub height: u16,
  /// The hover and drag event switches.
  pub options: HitAreaOptions,
  /// The original coordinate origins retained from the last drawing submission.
  pub placement: Option<LuaHitboxPlacement>,
}

/// The original slice and hitbox origins used to report pointer coordinates after clipping.
#[derive(Clone, Copy)]
pub(crate) struct LuaHitboxPlacement {
  surface_origin: (i32, i32),
  position: (i32, i32),
}

/// A session-owned table grid and its scroll animation origin.
pub(crate) struct LuaTableBinding {
  pub grid: tg_service_widget::TableGrid,
  pub started_at: Duration,
  pub text_bytes: usize,
}

/// The shared type used for shared Lua object pool.
pub(crate) type SharedLuaObjectPool = Rc<RefCell<Option<LuaObjectPool>>>;
/// The shared type used for weak Lua object pool.
pub(crate) type WeakLuaObjectPool = Weak<RefCell<Option<LuaObjectPool>>>;

/// Create shared access to a new session-owned UI and runtime object pool.
pub(crate) fn shared_lua_object_pool() -> SharedLuaObjectPool {
  Rc::new(RefCell::new(Some(LuaObjectPool::new())))
}

/// UI and runtime objects owned by exactly one Lua session.
pub struct LuaObjectPool {
  scene: scene::SceneScratch,
  pub(crate) ui: UiObjectPool,
  runtime: RuntimeObjectPool,
  /// The timer parameters retained by this session.
  pub(crate) timers: BTreeMap<ScheduledTimerId, LuaTimerBinding>,
  /// The parameter animations using schedules separate from the public timer registry.
  pub(crate) animations: BTreeMap<u64, LuaAnimationBinding>,
  pub(crate) next_animation_id: u64,
  /// The hitbox configurations indexed by their pool-local native identity.
  pub(crate) hitboxes: BTreeMap<u64, LuaHitboxBinding>,
  /// The script input configurations and presentation options.
  pub(crate) inputs: BTreeMap<u64, LuaInputBinding>,
  /// The script links indexed by their pool-local native identities.
  pub(crate) links: BTreeMap<u64, LuaLinkBinding>,
  pub(crate) progressbars: BTreeMap<u64, LuaProgressbarBinding>,
  pub(crate) tables: BTreeMap<u64, LuaTableBinding>,
  pub(crate) next_table_id: u64,
  pub(crate) table_clock: Duration,
  /// The character shaders owned by this session.
  pub(crate) effects: BTreeMap<u64, crate::LuaCellEffect>,
  pub(crate) next_effect_id: u64,
  /// Compiled L2 loop-free register bytecode shaders owned by this session.
  pub(crate) shaders: BTreeMap<u64, Rc<crate::CompiledCellShader>>,
  pub(crate) next_shader_id: u64,
  pub(crate) scrollboxes: BTreeMap<u64, LuaScrollboxBinding>,
  pub(crate) next_scrollbox_id: u64,
  pub(crate) markdowns: BTreeMap<u64, LuaMarkdownBinding>,
  pub(crate) next_markdown_id: u64,
  pub(crate) surface_placements: HashMap<tg_service_widget::SliceId, SurfacePlacement>,
  pub(crate) surface_sequence: u64,
  pub(crate) slice_scopes: HashMap<tg_service_widget::SliceId, tg_service_widget::PointerScopeId>,
  /// The editing focus and pointer capture owned by this session.
  pub(crate) text_input: tg_service_widget::TextInputService,
  mouse_drag_positions: HashMap<MouseButton, (u16, u16)>,
}

impl LuaObjectPool {
  /// Create a Lua object pool with its initial state.
  pub fn new() -> Self {
    Self {
      ui: UiObjectPool::new(),
      scene: scene::SceneScratch::default(),
      runtime: RuntimeObjectPool::new(),
      timers: BTreeMap::new(),
      animations: BTreeMap::new(),
      next_animation_id: 0,
      hitboxes: BTreeMap::new(),
      inputs: BTreeMap::new(),
      links: BTreeMap::new(),
      progressbars: BTreeMap::new(),
      tables: BTreeMap::new(),
      next_table_id: 0,
      table_clock: Duration::ZERO,
      effects: BTreeMap::new(),
      next_effect_id: 0,
      shaders: BTreeMap::new(),
      next_shader_id: 0,
      scrollboxes: BTreeMap::new(),
      next_scrollbox_id: 0,
      markdowns: BTreeMap::new(),
      next_markdown_id: 0,
      surface_placements: HashMap::new(),
      surface_sequence: 0,
      slice_scopes: HashMap::new(),
      text_input: tg_service_widget::TextInputService::new(),
      mouse_drag_positions: HashMap::new(),
    }
  }

  /// Return the current ui.
  pub fn ui(&self) -> &UiObjectPool {
    &self.ui
  }

  /// Return mutable access to the owned ui.
  pub fn ui_mut(&mut self) -> &mut UiObjectPool {
    &mut self.ui
  }

  /// Return the current runtime.
  pub fn runtime(&self) -> &RuntimeObjectPool {
    &self.runtime
  }

  /// Return mutable access to the owned runtime.
  pub fn runtime_mut(&mut self) -> &mut RuntimeObjectPool {
    &mut self.runtime
  }

  /// Resolve a Lua draw target to the unified [`tg_service_layer::LayerId`] bound in this pool.
  pub(crate) fn resolve_target_layer(
    &self,
    target: crate::LuaDrawTarget,
  ) -> Option<tg_service_layer::LayerId> {
    match target {
      crate::LuaDrawTarget::Base => self.ui.primary_layer(),
      crate::LuaDrawTarget::Slice(id) => self.ui.slice_layer(id),
    }
  }

  /// Snapshot all active `LuaDrawTarget -> LayerId` bindings for completed-frame cell queries.
  pub(crate) fn snapshot_target_layers(
    &self,
  ) -> HashMap<crate::LuaDrawTarget, tg_service_layer::LayerId> {
    let mut map = HashMap::new();
    if let Some(primary) = self.ui.primary_layer() {
      map.insert(crate::LuaDrawTarget::Base, primary);
    }
    for (slice, layer) in self.ui.slice_layer_bindings() {
      map.insert(crate::LuaDrawTarget::Slice(slice), layer);
    }
    map
  }

  /// Register an existing hitbox in its owning surface for the current frame.
  ///
  /// # Arguments
  ///
  /// * `id` - The pool-local hitbox identity.
  /// * `target` - The owning base or slice surface.
  /// * `position` - The signed column and row in the original target surface.
  /// * `canvas` - The canvas supplying viewport clipping.
  pub fn draw_hitbox(
    &mut self,
    id: u64,
    target: crate::LuaDrawTarget,
    position: (i32, i32),
    canvas: &tg_service_layer::LayerService,
  ) {
    let layer = self.resolve_target_layer(target);
    if let Some(binding) = self.hitboxes.get_mut(&id) {
      let size = tg_service_layout::Size {
        width: binding.width,
        height: binding.height,
      };
      let origin = if let Some(layer) = layer {
        HitAreaService::new().render_at(&mut self.ui, HitAreaId(id), layer, position, size, canvas);
        canvas.layer_geometry(layer).map(|geom| geom.content_origin)
      } else {
        None
      };
      binding.placement = origin.map(|surface_origin| LuaHitboxPlacement {
        surface_origin,
        position,
      });
    }
  }

  /// Route a pointer through session widgets while retaining the original hitbox entry point.
  ///
  /// # Arguments
  ///
  /// * `canvas` - The canvas used to register this session's hit regions.
  /// * `event` - The physical terminal pointer event.
  pub fn route_hitbox_mouse(
    &mut self,
    canvas: &tg_service_layer::LayerService,
    event: tg_core_input::MouseEvent,
  ) -> Vec<LuaEventData> {
    self.route_widget_mouse(canvas, event)
  }

  /// Route a physical pointer event through the visible slices and the base canvas.
  ///
  /// Walk from front to back, including the first slice that stops propagation. Retain physical
  /// drag positions even outside the viewport so every target reports the same movement.
  pub fn route_canvas_mouse(
    &mut self,
    canvas: &tg_service_layer::LayerService,
    event: MouseEvent,
  ) -> Vec<LuaEventData> {
    let point = (event.x, event.y);
    let delta = match event.kind {
      MouseEventKind::Drag => {
        let previous = event
          .button
          .and_then(|button| self.mouse_drag_positions.insert(button, point))
          .unwrap_or(point);
        Some((
          i32::from(point.0) - i32::from(previous.0),
          i32::from(point.1) - i32::from(previous.1),
        ))
      }
      MouseEventKind::Press => {
        if let Some(button) = event.button {
          self.mouse_drag_positions.insert(button, point);
        }
        None
      }
      MouseEventKind::Release => {
        if let Some(button) = event.button {
          self.mouse_drag_positions.remove(&button);
        }
        None
      }
      _ => None,
    };
    let group = self.ui.layer_group();
    let viewport = canvas.group_viewport(group);
    let Some(base) = viewport
      .contains(event.x, event.y)
      .then(|| (event.x - viewport.x, event.y - viewport.y))
    else {
      return Vec::new();
    };
    let slices = SliceService::new();
    let primary = self.ui.primary_layer();
    let mut events = Vec::new();
    for layer in canvas.ordered_group_layers(group).into_iter().rev() {
      let Some(rect) = canvas.resolved_layer_clip(layer.id) else {
        continue;
      };
      if Some(layer.id) == primary || !rect.contains(event.x, event.y) {
        continue;
      }
      let Some(geometry) = canvas.layer_geometry(layer.id) else {
        continue;
      };
      let meta =
        self
          .ui
          .layer_pointer_meta(layer.id)
          .unwrap_or(tg_service_widget::LayerPointerMeta {
            hit_rank: 0,
            event_passthrough: false,
          });
      let Some(id) = self.ui.slice_for_layer(layer.id) else {
        continue;
      };
      if !slices.exists(&self.ui, id) {
        continue;
      }
      let local = (
        i32::from(event.x) - geometry.content_origin.0,
        i32::from(event.y) - geometry.content_origin.1,
      );
      events.push(LuaEventData::mouse_on_slice(
        event,
        format!("slice_{:03}", id.0),
        local,
        base,
        delta,
      ));
      if !meta.event_passthrough {
        return events;
      }
    }
    events.push(LuaEventData::mouse_on_slice(
      event,
      "base".into(),
      (i32::from(base.0), i32::from(base.1)),
      base,
      delta,
    ));
    events
  }

  /// Route a physical pointer event through this session's submitted hitboxes and inputs.
  pub fn route_widget_mouse(
    &mut self,
    canvas: &tg_service_layer::LayerService,
    event: tg_core_input::MouseEvent,
  ) -> Vec<LuaEventData> {
    let mut boxes = self
      .scrollboxes
      .values_mut()
      .map(|binding| &mut binding.widget)
      .collect::<Vec<_>>();
    self
      .ui
      .route_mouse_event(&mut self.text_input, canvas, &mut boxes, event);
    let event_point = (event.x, event.y);
    let mut events = Vec::new();
    while let Some(event) = self.ui.pop_event() {
      if let tg_service_widget::UiEvent::Hyperlink(event) = &event
        && let Some(translated) = self.translate_link_event(event.clone())
      {
        events.push(translated);
      }
      if let tg_service_widget::UiEvent::Markdown(event) = &event
        && let Some(event) = self.translate_markdown_event(event.clone())
      {
        events.push(event);
      }
      if let tg_service_widget::UiEvent::TextInput(event) = &event
        && let Some(translated) = self.translate_input_event(event.clone())
      {
        events.push(translated);
      }
      if let tg_service_widget::UiEvent::HitArea(event) = event
        && let Some(placement) = self
          .hitboxes
          .get(&event.id().0)
          .and_then(|binding| binding.placement)
        && let Some(LuaEventData::HitArea(mut data)) =
          crate::events::translate::translate_hit_area_event(event.id().0, &event)
      {
        data.x = i32::from(event_point.0) - placement.surface_origin.0;
        data.y = i32::from(event_point.1) - placement.surface_origin.1;
        data.relative_x = i64::from(data.x) - i64::from(placement.position.0);
        data.relative_y = i64::from(data.y) - i64::from(placement.position.1);
        events.push(LuaEventData::HitArea(data));
      }
    }
    events.extend(self.take_scrollbox_events());
    events
  }

  /// Drain timer completions for submission to the owning session's event broker.
  ///
  /// Advance the runtime time pool with [`TimeService::update`] before calling this method.
  /// Deliver returned events through [`crate::LuaSession::dispatch_event`] so callbacks use
  /// execution budgets and invalidated timer events are discarded.
  pub fn take_timer_events(&mut self) -> Vec<LuaEventData> {
    TimeService::new()
      .take_scheduled_timer_events(&mut self.runtime.time)
      .into_iter()
      .filter_map(|event| {
        self.timers.get(&event.id)?;
        Some(LuaEventData::Timer(LuaTimerEvent {
          id: event.id.0,
          timer_kind: LuaTimerKind::Timer,
          kind: if event.finished {
            LuaTimerEventKind::Finished
          } else {
            LuaTimerEventKind::Tick
          },
          executed_count: Some(event.executed_count),
          object_id: Some(format!("timer_{:03}", event.id.0)),
          revision: Some(event.revision),
        }))
      })
      .collect()
  }

  /// Prepare per-frame state and discard submissions or observations belonging to the previous
  /// frame.
  pub fn begin_frame(&mut self) {
    SliceService::new().begin_frame(&mut self.ui);
  }
}

impl Default for LuaObjectPool {
  fn default() -> Self {
    Self::new()
  }
}

impl UiObjectPoolOwner for LuaObjectPool {
  fn objects(&self) -> &UiObjectPool {
    self.ui()
  }

  fn objects_mut(&mut self) -> &mut UiObjectPool {
    self.ui_mut()
  }
}

impl RuntimeObjectPoolOwner for LuaObjectPool {
  fn runtime_objects(&self) -> &RuntimeObjectPool {
    self.runtime()
  }

  fn runtime_objects_mut(&mut self) -> &mut RuntimeObjectPool {
    self.runtime_mut()
  }
}
