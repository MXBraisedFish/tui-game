//! Render a home logo directly into terminal cells with animation and spatial effects.

use std::time::Duration;

use tg_core_geometry::Size;
use tg_core_random::{RandomGeneratorId, RandomGeneratorObjects, RandomSeed, RandomService};
use tg_service_animation::{
  AnimationClock, AnimationHandle, AnimationObjects, AnimationOwner, AnimationService,
  AnimationValue, AnimationValueId,
};
use tg_service_effect::{
  CanvasCell, CharMatrixPass, DiagonalNeonPass, DistanceWavePass, EffectError, EffectPass,
  EffectPipeline, EffectService, ErrorCorruptionPass, LayerId, LayerService, Rect, Rgb,
  RowShiftPass, TextColor, TextStyle,
};

use crate::host_engine::services::DisplayLogoMode;

mod error;
mod glitch;
mod select;
mod templates;

#[cfg(test)]
mod tests;

use self::{
  error::ErrorLogo,
  glitch::{GlitchLogo, chromatic_edges},
  select::{DOT, SelectLogo, selection_style},
  templates::{DYNAMIC_TEMPLATE, GLITCH_TEMPLATE, LOGO_LINES, PADDED_TEMPLATE, SELECT_TEMPLATE},
};

const ERROR_TEMPLATE: [&str; 7] = [
  "",
  DYNAMIC_TEMPLATE[0],
  DYNAMIC_TEMPLATE[1],
  DYNAMIC_TEMPLATE[2],
  DYNAMIC_TEMPLATE[3],
  DYNAMIC_TEMPLATE[4],
  "",
];

const DYNAMIC_MODES: [DisplayLogoMode; 6] = [
  DisplayLogoMode::Neon,
  DisplayLogoMode::Wave,
  DisplayLogoMode::Error,
  DisplayLogoMode::Glitch,
  DisplayLogoMode::Select,
  DisplayLogoMode::Char,
];

/// Select a dynamic logo in the order used by the home page.
pub(crate) fn dynamic_mode_for_cursor(cursor: u64) -> DisplayLogoMode {
  DYNAMIC_MODES[(cursor % DYNAMIC_MODES.len() as u64) as usize]
}

enum LogoState {
  Static,
  Neon,
  Wave,
  Char,
  Error(ErrorLogo),
  Glitch(GlitchLogo),
  Select(SelectLogo),
}

enum LogoEffect {
  None,
  Pass(EffectPass),
  Pipeline(EffectPipeline),
}

struct LogoClock {
  value: AnimationValueId,
  handle: AnimationHandle,
  period: Duration,
}

/// A seeded title renderer with a prebuilt cell template and reusable effect passes.
pub(crate) struct HomeLogoRenderer {
  mode: DisplayLogoMode,
  size: Size,
  template: Vec<CanvasCell>,
  clock: Option<LogoClock>,
  random: LogoRandom,
  state: LogoState,
  effect: LogoEffect,
  frame: u64,
}

impl HomeLogoRenderer {
  /// Build a seeded title and register its timeline in the supplied animation pool.
  ///
  /// Use a pool scoped to the logo so its UI clock advances once per host update.
  ///
  /// # Arguments
  ///
  /// * `configured_mode` - Title mode. Resolve the saved sequence cursor before passing order mode.
  /// * `seed` - Seed for mode selection and visual variation.
  /// * `animation` - Animation service used for the title timeline.
  /// * `animations` - Pool that owns the timeline and its phase value.
  pub(crate) fn new(
    configured_mode: DisplayLogoMode,
    seed: u64,
    animation: &AnimationService,
    animations: &mut AnimationObjects,
  ) -> Self {
    let mut random = LogoRandom::new(seed);
    let mode = if configured_mode == DisplayLogoMode::Random {
      dynamic_mode_for_cursor(random.usize_inclusive(0, DYNAMIC_MODES.len() - 1) as u64)
    } else {
      configured_mode
    };

    let (lines, state, effect): (&[&str], _, _) = match mode {
      DisplayLogoMode::Classic | DisplayLogoMode::Random | DisplayLogoMode::Order => {
        (LOGO_LINES, LogoState::Static, LogoEffect::None)
      }
      DisplayLogoMode::Neon => (
        &DYNAMIC_TEMPLATE,
        LogoState::Neon,
        LogoEffect::Pass(EffectPass::DiagonalNeon(DiagonalNeonPass::default())),
      ),
      DisplayLogoMode::Wave => (
        &PADDED_TEMPLATE,
        LogoState::Wave,
        LogoEffect::Pass(EffectPass::DistanceWave(DistanceWavePass {
          phase: 0.04,
          ..Default::default()
        })),
      ),
      DisplayLogoMode::Error => (
        &ERROR_TEMPLATE,
        LogoState::Error(ErrorLogo::new(&mut random)),
        LogoEffect::Pass(EffectPass::ErrorCorruption(ErrorCorruptionPass::default())),
      ),
      DisplayLogoMode::Glitch => (
        &GLITCH_TEMPLATE,
        LogoState::Glitch(GlitchLogo::new(&mut random)),
        LogoEffect::Pipeline(EffectPipeline::new(vec![
          EffectPass::ChromaticEdge(chromatic_edges()),
          EffectPass::RowShift(RowShiftPass::default()),
        ])),
      ),
      DisplayLogoMode::Select => (
        &SELECT_TEMPLATE,
        LogoState::Select(SelectLogo::new(&mut random)),
        LogoEffect::Pass(EffectPass::SelectionReveal(selection_style())),
      ),
      DisplayLogoMode::Char => (
        &PADDED_TEMPLATE,
        LogoState::Char,
        LogoEffect::Pass(EffectPass::CharMatrix(CharMatrixPass {
          sweep_diagonal: 0,
          seed,
          cell_refresh_range: (12, 36),
          ..Default::default()
        })),
      ),
    };

    let size = Size {
      width: lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0) as u16,
      height: lines.len() as u16,
    };
    let template = make_template(mode, lines, size);
    let clock = (!matches!(state, LogoState::Static)).then(|| {
      let period = if mode == DisplayLogoMode::Neon {
        Duration::from_secs(2)
      } else {
        Duration::from_secs(1)
      };
      let value = animation.create_value(animations, AnimationValue::Float(0.0));
      let handle = animation
        .play_looping_phase(
          animations,
          AnimationOwner::Host,
          value,
          period,
          Default::default(),
        )
        .expect("the logo timeline uses a positive period and a fresh scalar value");
      LogoClock {
        value,
        handle,
        period,
      }
    });
    let mut logo = Self {
      mode,
      size,
      template,
      clock,
      random,
      state,
      effect,
      frame: 0,
    };
    logo.sync_effect();
    logo
  }

  /// Return the selected title mode after resolving random mode.
  #[cfg(test)]
  pub(crate) fn mode(&self) -> DisplayLogoMode {
    self.mode
  }

  /// Report whether the title has an animation timeline.
  pub(crate) fn is_animated(&self) -> bool {
    self.clock.is_some()
  }

  /// Return the logical template size, including both error-mode padding rows.
  pub(crate) fn template_size(&self) -> Size {
    self.size
  }

  /// Shift the error mode above its layout origin to include the first padding row.
  pub(crate) fn render_y(&self, layout_y: u16) -> u16 {
    layout_y.saturating_sub(u16::from(self.mode == DisplayLogoMode::Error))
  }

  /// Advance the logo timeline and report whether its visible state may have changed.
  ///
  /// # Arguments
  ///
  /// * `dt` - Elapsed time for the current update.
  /// * `animation` - Animation service used to create the timeline.
  /// * `animations` - The same pool passed when constructing the renderer.
  pub(crate) fn update(
    &mut self,
    dt: Duration,
    animation: &AnimationService,
    animations: &mut AnimationObjects,
  ) -> bool {
    let Some(clock) = &self.clock else {
      return false;
    };
    animation.update(animations, AnimationClock::Ui, dt);
    let cycles = animation
      .completed_cycles(animations, clock.handle)
      .unwrap_or(0);
    let phase = animation.value_f64(animations, clock.value).unwrap_or(0.0);
    let seconds = (f64::from(cycles) + phase) * clock.period.as_secs_f64();

    let changed = match &mut self.state {
      LogoState::Static => false,
      LogoState::Error(state) => state.advance(seconds, &mut self.random),
      LogoState::Glitch(state) => state.advance(seconds, &mut self.random),
      LogoState::Select(state) => state.advance(seconds, &mut self.random),
      LogoState::Neon => self.set_frame(seconds, 20.0),
      LogoState::Wave => self.set_frame(seconds, 10.0),
      LogoState::Char => self.set_frame(seconds, 50.0 / 3.0),
    };
    if changed {
      self.sync_effect();
    }
    changed
  }

  /// Restore the cell template at the layer-local origin and apply the active effect.
  ///
  /// # Arguments
  ///
  /// * `layers` - Service that owns the target layer.
  /// * `layer` - Layer to receive the title.
  /// * `origin` - Upper-left cell of the title in backing-buffer coordinates.
  /// * `effect` - Service that executes the cached pass or pipeline.
  ///
  /// # Errors
  ///
  /// Return an error if the target layer is absent or the effect rejects the region.
  pub(crate) fn render(
    &self,
    layers: &mut LayerService,
    layer: LayerId,
    origin: (u16, u16),
    effect: &mut EffectService,
  ) -> Result<(), EffectError> {
    let buffer = &mut layers
      .layer_mut(layer)
      .ok_or(EffectError::UnknownLayer(layer))?
      .buffer;
    let (x, y) = origin;
    let region = Rect {
      x,
      y,
      width: self.size.width,
      height: self.size.height,
    };
    let width = self.size.width.min(buffer.width().saturating_sub(x));
    let height = self.size.height.min(buffer.height().saturating_sub(y));
    for (row, cells) in self
      .template
      .chunks_exact(self.size.width.into())
      .take(height.into())
      .enumerate()
    {
      for (column, cell) in cells.iter().take(width.into()).enumerate() {
        buffer.set(x + column as u16, y + row as u16, cell.clone());
      }
    }
    match &self.effect {
      LogoEffect::None => Ok(()),
      LogoEffect::Pass(pass) => effect.apply_pass_to_layer(layers, layer, Some(region), pass),
      LogoEffect::Pipeline(pipeline) => {
        effect.apply_pipeline_to_layer(layers, layer, Some(region), pipeline)
      }
    }
  }

  fn set_frame(&mut self, seconds: f64, frequency: f64) -> bool {
    let frame = (seconds * frequency + 1e-9).floor() as u64;
    let changed = self.frame != frame;
    self.frame = frame;
    changed
  }

  fn sync_effect(&mut self) {
    match (&self.state, &mut self.effect) {
      (LogoState::Neon, LogoEffect::Pass(EffectPass::DiagonalNeon(pass))) => {
        pass.phase = -((self.frame % 40) as f32) / 40.0;
      }
      (LogoState::Wave, LogoEffect::Pass(EffectPass::DistanceWave(pass))) => {
        pass.phase = (self.frame as f32 + 1.0) * 0.04;
      }
      (LogoState::Char, LogoEffect::Pass(EffectPass::CharMatrix(pass))) => {
        let diagonals = u64::from(self.size.width) + u64::from(self.size.height) - 1;
        let cycle = diagonals + 81;
        pass.frame = self.frame;
        pass.sweep_diagonal = (self.frame % cycle).min(diagonals - 1) as i32;
        pass.invert_mask = (self.frame / cycle).is_multiple_of(2);
      }
      (LogoState::Error(state), LogoEffect::Pass(EffectPass::ErrorCorruption(pass))) => {
        state.commands(&mut pass.commands);
      }
      (LogoState::Select(state), LogoEffect::Pass(EffectPass::SelectionReveal(pass))) => {
        state.boxes(&mut pass.boxes);
      }
      (LogoState::Glitch(state), LogoEffect::Pipeline(pipeline)) => {
        if let EffectPass::RowShift(pass) = &mut pipeline.passes[1] {
          state.offsets(&mut pass.row_offsets);
        }
      }
      _ => {}
    }
  }
}

fn make_template(mode: DisplayLogoMode, lines: &[&str], size: Size) -> Vec<CanvasCell> {
  let width = usize::from(size.width);
  let height = usize::from(size.height);
  let mut cells = Vec::with_capacity(width * height);
  for (y, line) in lines.iter().enumerate() {
    let chars = line.chars().chain(std::iter::repeat(' '));
    for (x, mut ch) in chars.take(width).enumerate() {
      let mut style = TextStyle::default();
      if mode == DisplayLogoMode::Classic && ch != ' ' {
        style.foreground = Some(if ch == '█' {
          rgb((255, 165, 0))
        } else {
          rgb((255, 255, 255))
        });
      }
      if mode == DisplayLogoMode::Select
        && ch == ' '
        && (x == 0
          || x + 1 == width
          || y == 0
          || y + 1 == height
          || y == height / 2
          || x.is_multiple_of(5)
          || (x == width / 2 && y.is_multiple_of(5)))
      {
        ch = '▪';
        style.foreground = Some(rgb(DOT));
        style.dim = true;
      }
      cells.push(CanvasCell::styled(ch, style));
    }
  }
  cells
}

fn rgb((r, g, b): Rgb) -> TextColor {
  TextColor::Rgb { r, g, b }
}

struct LogoRandom {
  service: RandomService,
  objects: RandomGeneratorObjects,
  id: RandomGeneratorId,
}

impl LogoRandom {
  fn new(seed: u64) -> Self {
    let service = RandomService::new();
    let mut objects = RandomGeneratorObjects::new();
    let id = service.create(&mut objects, RandomSeed::U64(seed));
    Self {
      service,
      objects,
      id,
    }
  }

  fn usize_inclusive(&mut self, min: usize, max: usize) -> usize {
    self
      .service
      .int_range(&mut self.objects, self.id, min as i64, max as i64 + 1)
      .unwrap_or(min as i64) as usize
  }

  fn f64(&mut self) -> f64 {
    self
      .service
      .float_01(&mut self.objects, self.id)
      .unwrap_or_default()
  }

  fn chance(&mut self, probability: f64) -> bool {
    self
      .service
      .bool(&mut self.objects, self.id, probability)
      .unwrap_or_default()
  }

  fn choose<T: Copy>(&mut self, values: &[T]) -> T {
    values[self.usize_inclusive(0, values.len() - 1)]
  }

  fn shuffle<T>(&mut self, values: &mut [T]) {
    for i in (1..values.len()).rev() {
      let j = self.usize_inclusive(0, i);
      values.swap(i, j);
    }
  }

  fn rgb(&mut self) -> Rgb {
    (
      self.usize_inclusive(0, 255) as u8,
      self.usize_inclusive(0, 255) as u8,
      self.usize_inclusive(0, 255) as u8,
    )
  }
}
