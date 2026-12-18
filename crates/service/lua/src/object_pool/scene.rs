//! Frame scene collection, content measurement and hierarchical drawing replay.

use super::*;
use crate::{LuaDrawCommand, LuaDrawTarget};
use tg_service_canvas::{CanvasService, SliceId};
use tg_service_layout::Size;
use tg_service_render::RenderService;
use tg_service_text_layout::{self as text_layout, LayoutLine, TextAlign};
use tg_service_widget::{SliceLength, SliceService, clip_rect};

type Commands = HashMap<LuaDrawTarget, Vec<SceneCommand>>;

// Bound the temporary layout memory independently of the script's submission quota.
const MAX_RETAINED_LAYOUT_ITEMS: usize = 16_384;

struct SceneCommand {
  draw: LuaDrawCommand,
  layout: Option<Vec<LayoutLine>>,
}

/// A Rust-native L1 pipeline or L2 compiled bytecode shader step requiring zero Lua callbacks.
pub(crate) enum RustEffectStep {
  Native {
    scope: crate::LuaEffectScope,
    target: LuaDrawTarget,
    x: i32,
    y: i32,
    width: u16,
    height: u16,
    pass: crate::NativeEffectPass,
  },
  Compiled {
    scope: crate::LuaEffectScope,
    target: LuaDrawTarget,
    x: i32,
    y: i32,
    width: u16,
    height: u16,
    filter: crate::ShaderCellFilter,
    shader: Rc<crate::CompiledCellShader>,
    uniforms: [f32; 16],
  },
}

impl RustEffectStep {
  pub(crate) fn scope(&self) -> crate::LuaEffectScope {
    match self {
      Self::Native { scope, .. } | Self::Compiled { scope, .. } => *scope,
    }
  }

  pub(crate) fn target(&self) -> LuaDrawTarget {
    match self {
      Self::Native { target, .. } | Self::Compiled { target, .. } => *target,
    }
  }

  pub(crate) fn apply_to_buffer(
    &self,
    buffer: &mut tg_service_canvas::buffer::CanvasBuffer,
    offset: (i32, i32),
  ) {
    match self {
      Self::Native {
        x,
        y,
        width,
        height,
        pass,
        ..
      } => {
        pass.apply(
          buffer,
          x.saturating_sub(offset.0),
          y.saturating_sub(offset.1),
          *width,
          *height,
        );
      }
      Self::Compiled {
        x,
        y,
        width,
        height,
        filter,
        shader,
        uniforms,
        ..
      } => {
        shader.execute(
          buffer,
          x.saturating_sub(offset.0),
          y.saturating_sub(offset.1),
          *width,
          *height,
          *filter,
          uniforms,
        );
      }
    }
  }
}

// Keep commands inline to avoid one heap allocation per draw in the frame loop.
#[allow(clippy::large_enum_variant)]
pub(crate) enum ReplayStep {
  Draw(LuaDrawCommand),
  SliceText(SliceId, (i32, i32), TextAlign, Vec<LayoutLine>),
  Begin(SliceId),
  End(SliceId),
  Effect(crate::LuaEffectRequest),
  RustEffect(RustEffectStep),
}

impl LuaObjectPool {
  /// Replay one frame with ancestor clipping and container-local drawing order.
  ///
  /// Prepare the canvas from this pool before calling this method. Content submissions may
  /// precede their container's draw call; the last placement of each container wins.
  ///
  /// # Arguments
  ///
  /// * `render` - The drawing service used for text and geometry.
  /// * `canvas` - The current frame's prepared canvas.
  /// * `commands` - The ordered script submissions for this frame.
  ///
  /// # Errors
  ///
  /// Reject shader submissions, which require [`crate::LuaSession::replay_draw_commands`]
  /// to supervise Lua callbacks and release pool borrows before calling script code.
  pub fn replay_draw_commands(
    &mut self,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    commands: Vec<LuaDrawCommand>,
  ) -> mlua::Result<()> {
    if commands
      .iter()
      .any(|command| matches!(command, LuaDrawCommand::Effect(_)))
    {
      return Err(mlua::Error::RuntimeError(
        "cell shaders require LuaSession::replay_draw_commands".into(),
      ));
    }
    let steps = self.prepare_draw_commands(canvas, commands);
    let mut skipped = 0;
    let mut canvas_rust_effects = Vec::new();
    for step in steps {
      match step {
        ReplayStep::RustEffect(effect) => {
          if skipped > 0 {
            continue;
          }
          if effect.scope() == crate::LuaEffectScope::Canvas {
            canvas_rust_effects.push(effect);
          } else {
            let target = match effect.target() {
              LuaDrawTarget::Base => None,
              LuaDrawTarget::Slice(id) => Some(id),
            };
            if let Some((buffer, offset)) = canvas.cell_effect_buffer(target) {
              effect.apply_to_buffer(buffer, offset);
            }
          }
        }
        other => self.replay_step(render, canvas, other, &mut skipped),
      }
    }
    if !canvas_rust_effects.is_empty() {
      if canvas.is_base_only() && canvas.composed_canvas().is_none() {
        if let Some((buffer, offset)) = canvas.cell_effect_buffer(None) {
          for effect in &canvas_rust_effects {
            effect.apply_to_buffer(buffer, offset);
          }
        }
      } else {
        let mut buffer = tg_service_render_pipeline::FrameCompositor::new().compose_canvas(canvas);
        for effect in &canvas_rust_effects {
          effect.apply_to_buffer(&mut buffer, (0, 0));
        }
        canvas.set_composed_canvas(buffer);
      }
    }
    self.finish_pointer_frame();
    Ok(())
  }

  pub(crate) fn prepare_draw_commands(
    &mut self,
    canvas: &mut CanvasService,
    commands: Vec<LuaDrawCommand>,
  ) -> Vec<ReplayStep> {
    let mut grouped = Commands::new();
    let mut canvas_effects = Vec::new();
    for command in commands {
      let command = match command {
        LuaDrawCommand::Effect(request)
          if request.effect.scope == crate::LuaEffectScope::Canvas =>
        {
          canvas_effects.push(ReplayStep::Effect(request));
          continue;
        }
        LuaDrawCommand::NativeEffect {
          scope,
          target,
          x,
          y,
          width,
          height,
          pass,
        } if scope == crate::LuaEffectScope::Canvas => {
          canvas_effects.push(ReplayStep::RustEffect(RustEffectStep::Native {
            scope,
            target,
            x,
            y,
            width,
            height,
            pass,
          }));
          continue;
        }
        LuaDrawCommand::CompiledShader {
          scope,
          target,
          x,
          y,
          width,
          height,
          filter,
          shader,
          uniforms,
        } if scope == crate::LuaEffectScope::Canvas => {
          canvas_effects.push(ReplayStep::RustEffect(RustEffectStep::Compiled {
            scope,
            target,
            x,
            y,
            width,
            height,
            filter,
            shader,
            uniforms,
          }));
          continue;
        }
        command => command,
      };
      grouped
        .entry(command_target(&command))
        .or_default()
        .push(SceneCommand {
          draw: command,
          layout: None,
        });
    }
    for binding in self.scrollboxes.values_mut() {
      binding.widget.begin_frame();
    }
    let size = Size {
      width: canvas.viewport().width,
      height: canvas.viewport().height,
    };
    let mut measured = std::collections::HashSet::new();
    let mut layout_budget = MAX_RETAINED_LAYOUT_ITEMS;
    self.measure_surface(
      LuaDrawTarget::Base,
      size,
      &mut grouped,
      &mut measured,
      &mut layout_budget,
      0,
    );
    // Undrawn containers still retain the bounds of content submitted to them this frame.
    for surface in self
      .scrollboxes
      .values()
      .map(|binding| binding.surface)
      .collect::<Vec<_>>()
    {
      self.measure_surface(
        LuaDrawTarget::Slice(surface),
        size,
        &mut grouped,
        &mut measured,
        &mut layout_budget,
        0,
      );
    }
    for (id, placement) in &self.surface_placements {
      if placement.parent != LuaDrawTarget::Base {
        canvas.detach_slice(*id);
      }
    }
    self.ui.refresh_pointer_surfaces(canvas);
    let ordered_slices = SliceService::new().ids_by_layer(&self.ui);
    let mut steps = Vec::new();
    self.plan_surface(
      LuaDrawTarget::Base,
      &mut grouped,
      &ordered_slices,
      &mut steps,
      0,
    );
    for &id in &ordered_slices {
      if self
        .surface_placements
        .get(&id)
        .is_none_or(|placement| placement.parent == LuaDrawTarget::Base)
      {
        self.plan_surface(
          LuaDrawTarget::Slice(id),
          &mut grouped,
          &ordered_slices,
          &mut steps,
          0,
        );
      }
    }
    steps.extend(canvas_effects);
    steps
  }

  fn measure_surface(
    &mut self,
    target: LuaDrawTarget,
    parent_size: Size,
    commands: &mut Commands,
    measured: &mut std::collections::HashSet<SliceId>,
    layout_budget: &mut usize,
    depth: usize,
  ) -> Size {
    if depth > 32 {
      return Size::default();
    }
    let scrollbox = match target {
      LuaDrawTarget::Slice(id) => self.scrollbox_id_for_surface(id),
      _ => None,
    };
    if let LuaDrawTarget::Slice(id) = target
      && !measured.insert(id)
    {
      return scrollbox.map_or(Size::default(), |id| {
        self.scrollboxes[&id].widget.layout().outer
      });
    }
    let available = if let Some(id) = scrollbox {
      // Relative child sizes use the configured viewport, independent of measured overflow.
      let content = self.scrollboxes[&id]
        .widget
        .layout_for(Size::default())
        .content;
      Size {
        width: content.width,
        height: content.height,
      }
    } else if let LuaDrawTarget::Slice(id) = target {
      self.static_size(id, parent_size)
    } else {
      parent_size
    };
    let mut extent = Size::default();
    let mut local_commands = commands.remove(&target).unwrap_or_default();
    for command in &mut local_commands {
      let (x, y, size) = match &command.draw {
        LuaDrawCommand::Surface {
          id, x, y, sequence, ..
        } => {
          if self
            .surface_placements
            .get(id)
            .is_none_or(|placement| placement.sequence != *sequence)
          {
            continue;
          }
          (
            *x,
            *y,
            self.measure_surface(
              LuaDrawTarget::Slice(*id),
              available,
              commands,
              measured,
              layout_budget,
              depth + 1,
            ),
          )
        }
        LuaDrawCommand::Text { x, y, params, .. } if scrollbox.is_some() => {
          let layout = text_layout::layout_text_lines(params);
          let (width, height) = text_layout::measure_lines(&layout);
          let items = layout.len() + layout.iter().map(|line| line.items.len()).sum::<usize>();
          if items <= *layout_budget {
            *layout_budget -= items;
            command.layout = Some(layout);
          }
          (*x, *y, Size { width, height })
        }
        LuaDrawCommand::Text { .. } => continue,
        LuaDrawCommand::FillRect {
          x,
          y,
          width,
          height,
          ..
        }
        | LuaDrawCommand::StrokeRect {
          x,
          y,
          width,
          height,
          ..
        } => (
          *x,
          *y,
          Size {
            width: *width,
            height: *height,
          },
        ),
        LuaDrawCommand::Progressbar { id, x, y, .. } => {
          let Some(binding) = self.progressbars.get(id) else {
            continue;
          };
          (
            *x,
            *y,
            Size {
              width: binding.width,
              height: 1,
            },
          )
        }
        LuaDrawCommand::Table { id, x, y, .. } => {
          let Some(binding) = self.tables.get(id) else {
            continue;
          };
          (0, 0, binding.grid.extent_at((*x, *y)))
        }
        LuaDrawCommand::Hitbox { id, x, y, .. } => {
          let Some(binding) = self.hitboxes.get(id) else {
            continue;
          };
          (
            *x,
            *y,
            Size {
              width: binding.width,
              height: binding.height,
            },
          )
        }
        LuaDrawCommand::Input { id, x, y, .. } => {
          let Some(binding) = self.inputs.get(id) else {
            continue;
          };
          (
            *x,
            *y,
            Size {
              width: binding.params.rect.width,
              height: binding.params.rect.height,
            },
          )
        }
        LuaDrawCommand::Link { id, x, y, .. } => {
          let Some(binding) = self.links.get(id) else {
            continue;
          };
          let (width, height) = tg_service_text_layout::measure_draw_text(
            &tg_service_text_layout::DrawTextParams::new(0, 0, &binding.options.text),
          );
          (*x, *y, Size { width, height })
        }
        LuaDrawCommand::Grid { x, y, runs, .. } if scrollbox.is_some() => {
          let mut max_w = 0_u16;
          let mut max_h = 0_u16;
          for run in runs {
            let rx = i64::from(*x) + i64::from(run.dx);
            let ry = i64::from(*y) + i64::from(run.dy);
            let rw = tg_core_unicode::display_width(&run.text) as i64;
            if rw > 0 && rx + rw > 0 && ry + 1 > 0 {
              max_w = max_w.max((rx + rw).clamp(0, i64::from(u16::MAX)) as u16);
              max_h = max_h.max((ry + 1).clamp(0, i64::from(u16::MAX)) as u16);
            }
          }
          (
            0,
            0,
            Size {
              width: max_w,
              height: max_h,
            },
          )
        }
        LuaDrawCommand::Grid { .. }
        | LuaDrawCommand::EraseRect { .. }
        | LuaDrawCommand::Effect(_)
        | LuaDrawCommand::NativeEffect { .. }
        | LuaDrawCommand::CompiledShader { .. } => continue,
      };
      if size.width > 0
        && size.height > 0
        && i64::from(x) + i64::from(size.width) > 0
        && i64::from(y) + i64::from(size.height) > 0
      {
        extent.width = extent
          .width
          .max((i64::from(x) + i64::from(size.width)).clamp(0, i64::from(u16::MAX)) as u16);
        extent.height = extent
          .height
          .max((i64::from(y) + i64::from(size.height)).clamp(0, i64::from(u16::MAX)) as u16);
      }
    }
    if !local_commands.is_empty() {
      commands.insert(target, local_commands);
    }
    if let Some(markdown) = scrollbox.and_then(|id| self.scrollboxes[&id].markdown) {
      extent = self.prepare_markdown(markdown, extent);
    }
    if let Some(id) = scrollbox {
      let widget = &mut self.scrollboxes.get_mut(&id).unwrap().widget;
      widget.set_extent(extent);
      widget.layout().outer
    } else {
      available
    }
  }

  fn static_size(&self, id: SliceId, parent: Size) -> Size {
    let Some(rect) = SliceService::new().configured_rect(&self.ui, id) else {
      return Size::default();
    };
    let resolve = |length, available| match length {
      SliceLength::Fixed(value) => value,
      SliceLength::Auto => available,
      SliceLength::Percent(value) => (u32::from(available) * u32::from(value) / 100) as u16,
    };
    Size {
      width: resolve(rect.width, parent.width),
      height: resolve(rect.height, parent.height),
    }
  }

  fn configured_surface_size(&self, target: LuaDrawTarget, base: Size, depth: usize) -> Size {
    if depth > 32 {
      return Size::default();
    }
    let LuaDrawTarget::Slice(id) = target else {
      return base;
    };
    if let Some(lua_id) = self.scrollbox_id_for_surface(id) {
      let content = self.scrollboxes[&lua_id]
        .widget
        .layout_for(Size::default())
        .content;
      return Size {
        width: content.width,
        height: content.height,
      };
    }
    let parent = self
      .surface_placements
      .get(&id)
      .map_or(LuaDrawTarget::Base, |placement| placement.parent);
    self.static_size(id, self.configured_surface_size(parent, base, depth + 1))
  }

  fn plan_surface(
    &self,
    target: LuaDrawTarget,
    commands: &mut Commands,
    ordered_slices: &[SliceId],
    steps: &mut Vec<ReplayStep>,
    depth: usize,
  ) {
    if depth > 32 {
      return;
    }
    let mut effects = Vec::new();
    for SceneCommand { draw, layout } in commands.remove(&target).into_iter().flatten() {
      match (draw, layout) {
        (
          LuaDrawCommand::Text {
            target: LuaDrawTarget::Slice(id),
            x,
            y,
            params,
          },
          Some(lines),
        ) => {
          steps.push(ReplayStep::SliceText(id, (x, y), params.line_align, lines));
        }
        (LuaDrawCommand::Surface { id, sequence, .. }, _) => {
          if self.scrollbox_id_for_surface(id).is_some()
            && self
              .surface_placements
              .get(&id)
              .is_some_and(|placement| placement.sequence == sequence)
          {
            self.plan_embedded(id, commands, ordered_slices, steps, depth + 1);
          }
        }
        (LuaDrawCommand::Effect(request), _) => effects.push(ReplayStep::Effect(request)),
        (
          LuaDrawCommand::NativeEffect {
            scope,
            target,
            x,
            y,
            width,
            height,
            pass,
          },
          _,
        ) => effects.push(ReplayStep::RustEffect(RustEffectStep::Native {
          scope,
          target,
          x,
          y,
          width,
          height,
          pass,
        })),
        (
          LuaDrawCommand::CompiledShader {
            scope,
            target,
            x,
            y,
            width,
            height,
            filter,
            shader,
            uniforms,
          },
          _,
        ) => effects.push(ReplayStep::RustEffect(RustEffectStep::Compiled {
          scope,
          target,
          x,
          y,
          width,
          height,
          filter,
          shader,
          uniforms,
        })),
        (command, _) => steps.push(ReplayStep::Draw(command)),
      }
    }
    // User slices keep their explicit layer order above ordinary parent drawing.
    if target != LuaDrawTarget::Base {
      for &id in ordered_slices {
        if self
          .surface_placements
          .get(&id)
          .is_some_and(|placement| placement.parent == target)
        {
          self.plan_embedded(id, commands, ordered_slices, steps, depth + 1);
        }
      }
    }
    steps.extend(effects);
  }

  fn plan_embedded(
    &self,
    id: SliceId,
    commands: &mut Commands,
    ordered_slices: &[SliceId],
    steps: &mut Vec<ReplayStep>,
    depth: usize,
  ) {
    if depth > 32 {
      return;
    }
    steps.push(ReplayStep::Begin(id));
    self.plan_surface(
      LuaDrawTarget::Slice(id),
      commands,
      ordered_slices,
      steps,
      depth,
    );
    steps.push(ReplayStep::End(id));
  }

  pub(crate) fn finish_pointer_frame(&mut self) {
    self.ui.finish_pointer_frame(&mut self.text_input);
  }

  pub(crate) fn replay_step(
    &mut self,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    step: ReplayStep,
    skipped: &mut usize,
  ) {
    match step {
      ReplayStep::Begin(id) => {
        if *skipped > 0 || !self.begin_embedded(id, canvas) {
          *skipped += 1;
        }
      }
      ReplayStep::End(id) => {
        if *skipped > 0 {
          *skipped -= 1;
        } else {
          let parent =
            self
              .surface_placements
              .get(&id)
              .and_then(|placement| match placement.parent {
                LuaDrawTarget::Base => None,
                LuaDrawTarget::Slice(id) => Some(id),
              });
          canvas.composite_embedded_slice(id, parent);
          self.ui.end_pointer_scope();
        }
      }
      ReplayStep::SliceText(id, origin, align, lines) if *skipped == 0 => {
        canvas.text_layout_at_on(id, origin, align, || lines);
      }
      ReplayStep::Draw(command) if *skipped == 0 => self.replay_command(render, canvas, command),
      _ => {}
    }
  }

  fn begin_embedded(&mut self, id: SliceId, canvas: &mut CanvasService) -> bool {
    let Some(placement) = self.surface_placements.get(&id).copied() else {
      return false;
    };
    let parent = match placement.parent {
      LuaDrawTarget::Base => None,
      LuaDrawTarget::Slice(id) => Some(id),
    };
    if let Some(lua_id) = self.scrollbox_id_for_surface(id) {
      let binding = self.scrollboxes.get_mut(&lua_id).unwrap();
      let Some(view) = binding
        .widget
        .begin_draw(&mut self.ui, canvas, parent, placement.position)
      else {
        return false;
      };
      canvas.prepare_embedded_slice(id, view.clip, view.origin, view.rank, None, false);
    } else {
      let service = SliceService::new();
      if !service.is_visible(&self.ui, id) {
        return false;
      }
      let Some((parent_clip, parent_origin, rank)) = canvas.surface_geometry(parent) else {
        return false;
      };
      let size = self.configured_surface_size(
        LuaDrawTarget::Slice(id),
        Size {
          width: canvas.viewport().width,
          height: canvas.viewport().height,
        },
        0,
      );
      let origin = (
        i64::from(parent_origin.0) + i64::from(placement.position.0),
        i64::from(parent_origin.1) + i64::from(placement.position.1),
      );
      let clip = clip_rect(origin, size, parent_clip);
      if clip.width == 0 || clip.height == 0 {
        return false;
      }
      let scope = if let Some(scope) = self.slice_scopes.get(&id) {
        *scope
      } else {
        let scope = self.ui.allocate_pointer_scope();
        self.slice_scopes.insert(id, scope);
        scope
      };
      if !self.ui.begin_pointer_scope(scope, clip) {
        return false;
      }
      if !service.event_passthrough(&self.ui, id).unwrap_or(false) {
        self.ui.register_pointer_region(rank, clip);
      }
      canvas.prepare_embedded_slice(
        id,
        clip,
        (origin.0 as i32, origin.1 as i32),
        rank,
        service.background(&self.ui, id).flatten(),
        service.is_opaque(&self.ui, id),
      );
    }
    if let Some(markdown) = self
      .scrollbox_id_for_surface(id)
      .and_then(|id| self.scrollboxes[&id].markdown)
    {
      let binding = &self.markdowns[&markdown];
      tg_service_widget::MarkdownService::new().render_layout_on(
        &mut self.ui,
        binding.native,
        id,
        &binding.layout,
        canvas,
      );
    }
    true
  }

  fn replay_command(
    &mut self,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    command: LuaDrawCommand,
  ) {
    match command {
      LuaDrawCommand::Surface { .. }
      | LuaDrawCommand::Effect(_)
      | LuaDrawCommand::NativeEffect { .. }
      | LuaDrawCommand::CompiledShader { .. } => {}
      LuaDrawCommand::Grid { target, x, y, runs } => {
        let surface = match target {
          LuaDrawTarget::Base => None,
          LuaDrawTarget::Slice(id) => Some(id),
        };
        for run in &runs {
          canvas.styled_text_at(
            surface,
            x.saturating_add(run.dx),
            y.saturating_add(run.dy),
            &run.text,
            run.style,
          );
        }
      }
      LuaDrawCommand::Progressbar { id, target, x, y } => {
        self.draw_progressbar(id, target, (x, y), canvas)
      }
      LuaDrawCommand::Table { id, target, x, y } => {
        if let Some(binding) = self.tables.get(&id) {
          let slice = match target {
            LuaDrawTarget::Base => None,
            LuaDrawTarget::Slice(id) => Some(id),
          };
          binding.grid.draw(
            canvas,
            slice,
            (x, y),
            self.table_clock.saturating_sub(binding.started_at),
          );
        }
      }
      LuaDrawCommand::Link { id, target, x, y } => self.draw_link(id, target, (x, y), canvas),
      LuaDrawCommand::Input { id, target, x, y } => self.draw_input(id, target, (x, y), canvas),
      LuaDrawCommand::Hitbox { id, target, x, y } => self.draw_hitbox(id, target, (x, y), canvas),
      LuaDrawCommand::Text {
        target,
        x,
        y,
        params,
      } => match target {
        LuaDrawTarget::Base => render.draw_text_at(canvas, x, y, &params),
        LuaDrawTarget::Slice(id) => {
          render.draw_text_at_on(canvas, id, x, y, &params);
        }
      },
      LuaDrawCommand::FillRect {
        target,
        x,
        y,
        width,
        height,
        fill_char,
        fg,
        bg,
      } => match target {
        LuaDrawTarget::Base => {
          render.draw_filled_rect(canvas, x, y, width, height, fill_char, fg, bg)
        }
        LuaDrawTarget::Slice(id) => {
          render.draw_filled_rect_on(canvas, id, x, y, width, height, fill_char, fg, bg);
        }
      },
      LuaDrawCommand::StrokeRect {
        target,
        x,
        y,
        width,
        height,
        border,
        fg,
        bg,
      } => match target {
        LuaDrawTarget::Base => {
          render.draw_border_rect(canvas, x, y, width, height, &border, fg, bg, None, None)
        }
        LuaDrawTarget::Slice(id) => {
          render.draw_border_rect_on(canvas, id, x, y, width, height, &border, fg, bg, None, None);
        }
      },
      LuaDrawCommand::EraseRect {
        target,
        x,
        y,
        width,
        height,
      } => match target {
        LuaDrawTarget::Base => canvas.erase_rect(x, y, width, height),
        LuaDrawTarget::Slice(id) => {
          canvas.erase_rect_on(id, x, y, width, height);
        }
      },
    }
  }
}

fn command_target(command: &LuaDrawCommand) -> LuaDrawTarget {
  match command {
    LuaDrawCommand::Effect(request) => request.target,
    LuaDrawCommand::NativeEffect { target, .. }
    | LuaDrawCommand::CompiledShader { target, .. }
    | LuaDrawCommand::Grid { target, .. }
    | LuaDrawCommand::Progressbar { target, .. }
    | LuaDrawCommand::Table { target, .. }
    | LuaDrawCommand::Surface { target, .. }
    | LuaDrawCommand::Link { target, .. }
    | LuaDrawCommand::Input { target, .. }
    | LuaDrawCommand::Hitbox { target, .. }
    | LuaDrawCommand::Text { target, .. }
    | LuaDrawCommand::FillRect { target, .. }
    | LuaDrawCommand::StrokeRect { target, .. }
    | LuaDrawCommand::EraseRect { target, .. } => *target,
  }
}
