//! Linear-time terminal cell post-processing, spatial snapshot passes, and compiled cell shaders.
//!
//! Effects operate in the local coordinates of the clipped target. The service reuses
//! its spatial scratch buffers between calls. A shader uses a fixed register array.
//! Each pass does linear work in the region area for a bounded program or command list.
//! Changes are recorded in the canvas row masks for subsequent presentation.
//!
//! # Examples
//!
//! ```rust
//! use tg_service_effect::{CanvasBuffer, CanvasCell, EffectPass, EffectService, NativeEffectPass, TextColor};
//! let mut buffer = CanvasBuffer::new(3, 2);
//! buffer.set(1, 0, CanvasCell::new("A"));
//! let pass = EffectPass::Native(NativeEffectPass { tint_fg: Some((220, 20, 40)), ..Default::default() });
//! EffectService::new().apply_pass_to_buffer(&mut buffer, None, &pass).unwrap();
//! assert_eq!(buffer.get(1, 0).unwrap().style.foreground, Some(TextColor::Rgb { r: 220, g: 20, b: 40 }));
//! ```

mod native;
mod region;
mod shader;
mod spatial;
#[cfg(test)]
mod tests;

pub use native::{
  CharMatrixPass, DiagonalNeonPass, NativeEffectPass, NativePattern, ShaderCellFilter,
};
pub use shader::{CompiledCellShader, MAX_SHADER_UNIFORMS, ShaderPass, ShaderUniforms};
pub use spatial::{
  ChromaticEdgePass, ChromaticPalette, CorruptionCommand, DistanceWavePass, ErrorCorruptionPass,
  MAX_SPATIAL_COMMANDS, RowShiftPass, SelectionBox, SelectionRevealPass,
};
pub use tg_core_geometry::Rect;
pub use tg_core_style::{CanvasCell, TextColor, TextStyle};
pub use tg_service_canvas::CanvasBuffer;
pub use tg_service_layer::{LayerId, LayerService};

use region::{Region, RegionSnapshot};

/// Red, green, and blue color channels.
pub type Rgb = (u8, u8, u8);

/// One stage of a terminal post-processing pipeline.
#[derive(Clone, Debug)]
pub enum EffectPass {
  /// Blend or invert colors and set attributes in place.
  Native(NativeEffectPass),
  /// Apply a diagonal rainbow to the written glyphs.
  DiagonalNeon(DiagonalNeonPass),
  /// Refresh a character matrix using a moving mask.
  CharMatrix(CharMatrixPass),
  /// Shift rows horizontally with whole-glyph clipping.
  RowShift(RowShiftPass),
  /// Color the ends and junctions of glyph runs.
  ChromaticEdge(ChromaticEdgePass),
  /// Render a wave using a two-sweep distance transform.
  DistanceWave(DistanceWavePass),
  /// Reveal template glyphs inside local selection boxes.
  SelectionReveal(SelectionRevealPass),
  /// Combine row and cell corruption commands.
  ErrorCorruption(ErrorCorruptionPass),
  /// Run bounded shader bytecode on each selected cell.
  Shader(ShaderPass),
}

/// A list of passes applied in order to one target region.
///
/// # Fields
///
/// * `passes` - The stages from input to final output.
#[derive(Clone, Debug, Default)]
pub struct EffectPipeline {
  /// Passes in execution order. Each pass reads the prior pass's output.
  pub passes: Vec<EffectPass>,
}

impl EffectPipeline {
  /// Create a pipeline from its ordered passes.
  pub fn new(passes: Vec<EffectPass>) -> Self {
    Self { passes }
  }
}

/// Explain why an effect was rejected before writing the target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectError {
  /// The layer was missing from the layer service.
  UnknownLayer(LayerId),
  /// A spatial pass exceeded [`MAX_SPATIAL_COMMANDS`].
  TooManySpatialCommands,
  /// The cell visit, instruction, or pass allowance was exhausted.
  BudgetExceeded,
}

impl std::fmt::Display for EffectError {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      Self::UnknownLayer(id) => write!(f, "effect layer {id:?} does not exist"),
      Self::TooManySpatialCommands => {
        write!(f, "effect exceeds {MAX_SPATIAL_COMMANDS} spatial commands")
      }
      Self::BudgetExceeded => f.write_str("effect work budget exceeded"),
    }
  }
}

impl std::error::Error for EffectError {}

/// Remaining deterministic allowances for cell visits, VM instructions, and passes.
///
/// The service charges the upper bound for the clipped area before execution.
/// Reuse a budget to bound several calls cumulatively.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShaderWorkBudget {
  cell_visits: u64,
  instructions: u64,
  passes: u32,
}

impl Default for ShaderWorkBudget {
  fn default() -> Self {
    Self::new(16_777_216, 268_435_456, 64)
  }
}

impl ShaderWorkBudget {
  /// Create a deterministic work budget.
  ///
  /// # Arguments
  ///
  /// * `cell_visits` - Maximum charged visits across the target cells.
  /// * `instructions` - Maximum charged bytecode instructions.
  /// * `passes` - Maximum passes across calls sharing the budget.
  pub const fn new(cell_visits: u64, instructions: u64, passes: u32) -> Self {
    Self {
      cell_visits,
      instructions,
      passes,
    }
  }

  fn charge(&mut self, cell_visits: u64, instructions: u64) -> Result<(), EffectError> {
    let remaining = Self::new(
      self
        .cell_visits
        .checked_sub(cell_visits)
        .ok_or(EffectError::BudgetExceeded)?,
      self
        .instructions
        .checked_sub(instructions)
        .ok_or(EffectError::BudgetExceeded)?,
      self
        .passes
        .checked_sub(1)
        .ok_or(EffectError::BudgetExceeded)?,
    );
    *self = remaining;
    Ok(())
  }
}

/// Apply local-coordinate visual effects with reusable spatial scratch storage.
#[derive(Default)]
pub struct EffectService {
  snapshot: RegionSnapshot,
}

impl EffectService {
  /// Create a service with empty scratch storage.
  pub fn new() -> Self {
    Self::default()
  }

  /// Apply a pass to a clipped buffer region or the whole buffer with None.
  ///
  /// # Arguments
  ///
  /// * `buffer` - The buffer to modify.
  /// * `region` - The optional buffer-local target rectangle.
  /// * `pass` - The effect to apply.
  ///
  /// # Errors
  ///
  /// Return a spatial-command or work-budget error before making any writes.
  pub fn apply_pass_to_buffer(
    &mut self,
    buffer: &mut CanvasBuffer,
    region: Option<Rect>,
    pass: &EffectPass,
  ) -> Result<(), EffectError> {
    self.apply_passes(buffer, region, std::slice::from_ref(pass))
  }

  /// Apply the pipeline to a clipped buffer region or the whole buffer with None.
  ///
  /// # Arguments
  ///
  /// * `buffer` - The buffer to modify.
  /// * `region` - The optional buffer-local target rectangle.
  /// * `pipeline` - The ordered effects to apply.
  ///
  /// # Errors
  ///
  /// Return a spatial-command or work-budget error before executing any pass.
  pub fn apply_pipeline_to_buffer(
    &mut self,
    buffer: &mut CanvasBuffer,
    region: Option<Rect>,
    pipeline: &EffectPipeline,
  ) -> Result<(), EffectError> {
    self.apply_passes(buffer, region, &pipeline.passes)
  }

  /// Apply a pass to a layer buffer using an optional layer-local rectangle.
  ///
  /// # Arguments
  ///
  /// * `layers` - The service that owns the layer.
  /// * `layer` - The layer to modify.
  /// * `region` - The optional layer-local target rectangle.
  /// * `pass` - The effect to apply.
  ///
  /// # Errors
  ///
  /// Return an error for a missing layer, too many spatial commands, or exhausted budget.
  pub fn apply_pass_to_layer(
    &mut self,
    layers: &mut LayerService,
    layer: LayerId,
    region: Option<Rect>,
    pass: &EffectPass,
  ) -> Result<(), EffectError> {
    self.apply_pass_to_buffer(layer_buffer(layers, layer)?, region, pass)
  }

  /// Apply a pipeline to a layer buffer using an optional layer-local rectangle.
  ///
  /// # Arguments
  ///
  /// * `layers` - The service that owns the layer.
  /// * `layer` - The layer to modify.
  /// * `region` - The optional layer-local target rectangle.
  /// * `pipeline` - The ordered effects to apply.
  ///
  /// # Errors
  ///
  /// Return an error for a missing layer, too many spatial commands, or exhausted budget.
  pub fn apply_pipeline_to_layer(
    &mut self,
    layers: &mut LayerService,
    layer: LayerId,
    region: Option<Rect>,
    pipeline: &EffectPipeline,
  ) -> Result<(), EffectError> {
    self.apply_pipeline_to_buffer(layer_buffer(layers, layer)?, region, pipeline)
  }

  /// Compile a cell shader against the region-local shader inputs.
  ///
  /// # Errors
  ///
  /// Return the compiler's diagnostic for invalid source or exhausted compiler limits.
  pub fn compile_shader(&self, source: &str) -> Result<CompiledCellShader, String> {
    CompiledCellShader::compile(source)
  }

  /// Run one shader directly on a clipped buffer region using a caller-owned budget.
  ///
  /// # Arguments
  ///
  /// * `buffer` - The buffer to modify.
  /// * `region` - The optional buffer-local target rectangle.
  /// * `pass` - The compiled shader, filter, and bound uniforms.
  /// * `budget` - The remaining allowances for this call and subsequent calls.
  ///
  /// # Errors
  ///
  /// Return a budget error without changing the buffer or budget.
  pub fn run_shader_on_buffer(
    &mut self,
    buffer: &mut CanvasBuffer,
    region: Option<Rect>,
    pass: &ShaderPass,
    budget: &mut ShaderWorkBudget,
  ) -> Result<(), EffectError> {
    let region = Region::new(buffer, region);
    if region.area() == 0 {
      return Ok(());
    }
    let area = region.area() as u64;
    budget.charge(area, area * pass.shader.instruction_count() as u64)?;
    pass.apply(buffer, region);
    Ok(())
  }

  /// Run one shader directly on a layer buffer using a caller-owned budget.
  ///
  /// # Arguments
  ///
  /// * `layers` - The service that owns the layer.
  /// * `layer` - The layer to modify.
  /// * `region` - The optional layer-local target rectangle.
  /// * `pass` - The compiled shader, filter, and bound uniforms.
  /// * `budget` - The remaining allowances for this call and subsequent calls.
  ///
  /// # Errors
  ///
  /// Return an error for a missing layer or an exhausted budget, before making any writes.
  pub fn run_shader_on_layer(
    &mut self,
    layers: &mut LayerService,
    layer: LayerId,
    region: Option<Rect>,
    pass: &ShaderPass,
    budget: &mut ShaderWorkBudget,
  ) -> Result<(), EffectError> {
    self.run_shader_on_buffer(layer_buffer(layers, layer)?, region, pass, budget)
  }

  fn apply_passes(
    &mut self,
    buffer: &mut CanvasBuffer,
    region: Option<Rect>,
    passes: &[EffectPass],
  ) -> Result<(), EffectError> {
    let region = Region::new(buffer, region);
    let area = region.area() as u64;
    if area == 0 {
      return Ok(());
    }
    let mut budget = ShaderWorkBudget::default();
    for pass in passes {
      let (visits, instructions) = match pass {
        EffectPass::SelectionReveal(pass) if pass.boxes.len() > MAX_SPATIAL_COMMANDS => {
          return Err(EffectError::TooManySpatialCommands);
        }
        EffectPass::ErrorCorruption(pass) if pass.commands.len() > MAX_SPATIAL_COMMANDS => {
          return Err(EffectError::TooManySpatialCommands);
        }
        EffectPass::Shader(pass) => (1, pass.shader.instruction_count() as u64),
        EffectPass::DistanceWave(_) => (5, 0),
        EffectPass::RowShift(_) | EffectPass::ChromaticEdge(_) => (3, 0),
        EffectPass::SelectionReveal(_) | EffectPass::ErrorCorruption(_) => (2, 0),
        _ => (1, 0),
      };
      budget.charge(area * visits, area * instructions)?;
    }
    let snapshot = &mut self.snapshot;
    for pass in passes {
      match pass {
        EffectPass::Native(pass) => pass.apply(buffer, region),
        EffectPass::DiagonalNeon(pass) => pass.apply(buffer, region),
        EffectPass::CharMatrix(pass) => pass.apply(buffer, region),
        EffectPass::RowShift(pass) => pass.apply(buffer, region, snapshot),
        EffectPass::ChromaticEdge(pass) => pass.apply(buffer, region, snapshot),
        EffectPass::DistanceWave(pass) => pass.apply(buffer, region, snapshot),
        EffectPass::SelectionReveal(pass) => pass.apply(buffer, region, snapshot),
        EffectPass::ErrorCorruption(pass) => pass.apply(buffer, region, snapshot),
        EffectPass::Shader(pass) => pass.apply(buffer, region),
      }
    }
    Ok(())
  }
}

fn layer_buffer(
  layers: &mut LayerService,
  layer: LayerId,
) -> Result<&mut CanvasBuffer, EffectError> {
  Ok(
    &mut layers
      .layer_mut(layer)
      .ok_or(EffectError::UnknownLayer(layer))?
      .buffer,
  )
}
