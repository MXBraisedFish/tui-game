//! L1 declarative native shader pipelines and L2 compiled loop-free Cell Shader DSL/VM.
//!
//! Both tiers execute directly over [`CanvasBuffer`] in Rust with zero per-cell Lua callbacks,
//! zero heap allocations per cell, and mathematically guaranteed bounded execution.

use std::collections::HashMap;
use std::time::Instant;

use tg_core_style::{TerminalColor, TextColor, TextStyle};
use tg_service_canvas::buffer::CanvasBuffer;
use tg_service_canvas::{CellEffectCell, CellEffectChange};

// Slice passes stage writes until all budget checks succeed. Canvas passes write directly.
#[inline]
fn write_style(
  buffer: &mut CanvasBuffer,
  changes: &mut Option<&mut Vec<CellEffectChange>>,
  index: usize,
  x: u16,
  y: u16,
  style: TextStyle,
) {
  let written = buffer.written_slice()[index];
  let output_written = written || style != TextStyle::default();
  let Some(changes) = changes else {
    buffer.cells_slice_mut()[index].style = style;
    if !written && output_written {
      buffer.written_slice_mut()[index] = true;
    }
    return;
  };
  let cell = &buffer.cells_slice()[index];
  if cell.style == style && written == output_written {
    return;
  }
  let original = CellEffectCell {
    x: i32::from(x),
    y: i32::from(y),
    cell: cell.clone(),
    written,
    source: buffer.cell_source(x, y),
  };
  let output = output_written.then(|| {
    let mut output = original.clone();
    output.cell.style = style;
    output.written = true;
    output
  });
  changes.push(CellEffectChange { original, output });
}

/// Filter controlling which cells inside a shader region are processed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShaderCellFilter {
  /// Process every non-continuation cell in the region.
  #[default]
  All,
  /// Process only explicitly written cells.
  Written,
  /// Process only written cells whose text is neither empty nor a single ASCII space.
  NonSpace,
}

/// Spatial pattern mapping cell coordinates to a normalized factor `t` in `[0.0, 1.0]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NativePattern {
  /// Constant factor `1.0` across the region.
  Uniform,
  /// Radial falloff `clamp01(1.0 - dist(rx, ry, cx, cy) / radius)`.
  Radial { cx: f32, cy: f32, radius: f32 },
  /// Linear sweep along X (`progress` in `0..=1`, `width` feather span).
  LinearSweep { progress: f32, feather: f32 },
  /// Checkerboard `(rx + ry) % 2 == 0 ? 1.0 : 0.0`.
  Checkerboard,
}

/// L1 declarative native effect pass (TachyonFX-inspired single-pass fused execution).
#[derive(Clone, Debug)]
pub struct NativeEffectPass {
  /// Spatial falloff pattern.
  pub pattern: NativePattern,
  /// Cell filter predicate.
  pub filter: ShaderCellFilter,
  /// Optional foreground RGB tint target `(r, g, b)`.
  pub tint_fg: Option<(u8, u8, u8)>,
  /// Optional background RGB tint target `(r, g, b)`.
  pub tint_bg: Option<(u8, u8, u8)>,
  /// Global blend intensity multiplier in `[0.0, 1.0]`.
  pub intensity: f32,
  /// Optional threshold `t >= thresh` enabling `bold`.
  pub inner_bold: Option<f32>,
  /// Optional threshold `t <= thresh` enabling `dim`.
  pub outer_dim: Option<f32>,
  /// Whether to invert RGB foreground channels.
  pub invert_rgb: bool,
}

impl NativeEffectPass {
  /// Apply this native effect pass directly over `buffer` in a single fused sweep.
  pub fn apply(
    &self,
    buffer: &mut CanvasBuffer,
    origin_x: i32,
    origin_y: i32,
    width: u16,
    height: u16,
  ) {
    let mut budget = ShaderWorkBudget::new(
      Instant::now() + std::time::Duration::from_secs(3600),
      u64::MAX,
      u32::MAX,
    );
    let _ = self.apply_with_budget(buffer, origin_x, origin_y, width, height, &mut budget, None);
  }

  #[allow(clippy::too_many_arguments)]
  pub(crate) fn apply_with_budget(
    &self,
    buffer: &mut CanvasBuffer,
    origin_x: i32,
    origin_y: i32,
    width: u16,
    height: u16,
    budget: &mut ShaderWorkBudget,
    mut changes: Option<&mut Vec<CellEffectChange>>,
  ) -> Result<(), String> {
    budget.begin_pass()?;
    let bw = i32::from(buffer.width());
    let bh = i32::from(buffer.height());
    let start_x = origin_x.clamp(0, bw) as u16;
    let start_y = origin_y.clamp(0, bh) as u16;
    let end_x = (i64::from(origin_x) + i64::from(width)).clamp(0, i64::from(bw)) as u16;
    let end_y = (i64::from(origin_y) + i64::from(height)).clamp(0, i64::from(bh)) as u16;
    if start_x >= end_x || start_y >= end_y {
      return Ok(());
    }

    let w_usize = usize::from(buffer.width());
    let rw = f32::from(width.max(1));
    let intensity = self.intensity.clamp(0.0, 1.0);

    for y in start_y..end_y {
      let ry = (i32::from(y) - origin_y) as f32;
      let row_base = usize::from(y) * w_usize;
      for x in start_x..end_x {
        budget.visit_cell()?;
        let idx = row_base + usize::from(x);
        let written = buffer.written_slice()[idx];
        let cell = &buffer.cells_slice()[idx];
        if cell.is_continuation() {
          continue;
        }
        match self.filter {
          ShaderCellFilter::All => {}
          ShaderCellFilter::Written if !written => continue,
          ShaderCellFilter::NonSpace
            if !written || cell.text.is_empty() || cell.text.as_str() == " " =>
          {
            continue;
          }
          _ => {}
        }

        let rx = (i32::from(x) - origin_x) as f32;
        let base_t = match self.pattern {
          NativePattern::Uniform => 1.0,
          NativePattern::Radial { cx, cy, radius } => {
            let dx = rx - cx;
            let dy = ry - cy;
            (1.0 - (dx * dx + dy * dy).sqrt() / radius.max(0.001)).clamp(0.0, 1.0)
          }
          NativePattern::LinearSweep { progress, feather } => {
            let edge = progress * rw;
            let f = feather.max(0.001);
            ((edge - rx) / f).clamp(0.0, 1.0)
          }
          NativePattern::Checkerboard => {
            if ((i32::from(x) - origin_x) + (i32::from(y) - origin_y)) & 1 == 0 {
              1.0
            } else {
              0.0
            }
          }
        };
        let t = (base_t * intensity).clamp(0.0, 1.0);

        let mut style = cell.style;
        if let Some((tr, tg, tb)) = self.tint_fg {
          let (br, bg, bb) = color_to_rgb(cell.style.foreground, (220, 220, 220));
          let nr = lerp_u8(br, tr, t);
          let ng = lerp_u8(bg, tg, t);
          let nb = lerp_u8(bb, tb, t);
          style.foreground = Some(TextColor::Rgb {
            r: nr,
            g: ng,
            b: nb,
          });
        }
        if let Some((tr, tg, tb)) = self.tint_bg {
          let (br, bg, bb) = color_to_rgb(cell.style.background, (0, 0, 0));
          let nr = lerp_u8(br, tr, t);
          let ng = lerp_u8(bg, tg, t);
          let nb = lerp_u8(bb, tb, t);
          style.background = Some(TextColor::Rgb {
            r: nr,
            g: ng,
            b: nb,
          });
        }
        if self.invert_rgb
          && t > 0.0
          && let Some(TextColor::Rgb { r, g, b } | TextColor::ForceRgb { r, g, b }) =
            &mut style.foreground
        {
          *r = lerp_u8(*r, 255 - *r, t);
          *g = lerp_u8(*g, 255 - *g, t);
          *b = lerp_u8(*b, 255 - *b, t);
        }
        if let Some(bold_th) = self.inner_bold {
          style.bold = base_t >= bold_th;
        }
        if let Some(dim_th) = self.outer_dim {
          let is_bold = self.inner_bold.is_some_and(|th| base_t >= th);
          style.dim = !is_bold && base_t <= dim_th;
        }
        write_style(buffer, &mut changes, idx, x, y, style);
      }
      if changes.is_none() {
        buffer.mark_dirty_row(y);
      }
    }
    Ok(())
  }
}

// ============================================================================
// L2 Compiled Loop-Free Register Bytecode Cell Shader DSL/VM
// ============================================================================

const MAX_REGS: usize = 48;
const MAX_UNIFORMS: usize = 16;
const MAX_OPS: usize = 256;
const MAX_PARSE_DEPTH: usize = 128;

pub(crate) struct ShaderWorkBudget {
  deadline: Instant,
  max_cell_visits: u64,
  max_passes: u32,
  cell_visits: u64,
  passes: u32,
}

impl ShaderWorkBudget {
  pub(crate) fn new(deadline: Instant, max_cell_visits: u64, max_passes: u32) -> Self {
    Self {
      deadline,
      max_cell_visits,
      max_passes,
      cell_visits: 0,
      passes: 0,
    }
  }

  pub(crate) fn begin_pass(&mut self) -> Result<(), String> {
    self.passes = self.passes.saturating_add(1);
    if self.passes > self.max_passes {
      return Err("native shader effect pass budget exceeded".into());
    }
    self.check()
  }

  pub(crate) fn visit_cell(&mut self) -> Result<(), String> {
    self.cell_visits = self.cell_visits.saturating_add(1);
    if self.cell_visits > self.max_cell_visits {
      return Err("native shader cell visit budget exceeded".into());
    }
    if self.cell_visits.is_multiple_of(256) {
      self.check()?;
    }
    Ok(())
  }

  fn check(&self) -> Result<(), String> {
    if Instant::now() >= self.deadline {
      return Err("native shader render deadline exceeded".into());
    }
    Ok(())
  }
}

// Fixed built-in register indices
const REG_X: u8 = 0;
const REG_Y: u8 = 1;
const REG_RX: u8 = 2;
const REG_RY: u8 = 3;
const REG_W: u8 = 4;
const REG_H: u8 = 5;
const REG_WRITTEN: u8 = 6;
const REG_FG_R: u8 = 7;
const REG_FG_G: u8 = 8;
const REG_FG_B: u8 = 9;
const REG_BG_R: u8 = 10;
const REG_BG_G: u8 = 11;
const REG_BG_B: u8 = 12;
const REG_BOLD: u8 = 13;
const REG_DIM: u8 = 14;
const REG_ITALIC: u8 = 15;
const REG_UNDERLINE: u8 = 16;
const REG_REVERSE: u8 = 17;
const REG_STRIKE: u8 = 18;
const REG_BLINK: u8 = 19;
const REG_HIDDEN: u8 = 20;
const FIRST_LOCAL_REG: u8 = 21;

const WRITE_FG: u16 = 1 << 0;
const WRITE_BG: u16 = 1 << 1;
const WRITE_BOLD: u16 = 1 << 2;
const WRITE_DIM: u16 = 1 << 3;
const WRITE_ITALIC: u16 = 1 << 4;
const WRITE_UNDERLINE: u16 = 1 << 5;
const WRITE_REVERSE: u16 = 1 << 6;
const WRITE_STRIKE: u16 = 1 << 7;
const WRITE_BLINK: u16 = 1 << 8;
const WRITE_HIDDEN: u16 = 1 << 9;

#[derive(Clone, Copy, Debug)]
enum Op {
  LoadConst(u8, f32),
  LoadUniform(u8, u8),
  Mov(u8, u8),
  Neg(u8, u8),
  Add(u8, u8, u8),
  Sub(u8, u8, u8),
  Mul(u8, u8, u8),
  Div(u8, u8, u8),
  Lt(u8, u8, u8),
  Le(u8, u8, u8),
  Gt(u8, u8, u8),
  Ge(u8, u8, u8),
  Eq(u8, u8, u8),
  Ne(u8, u8, u8),
  Sqrt(u8, u8),
  Abs(u8, u8),
  Sin(u8, u8),
  Cos(u8, u8),
  Floor(u8, u8),
  Clamp01(u8, u8),
  Min(u8, u8, u8),
  Max(u8, u8, u8),
  Clamp(u8, u8, u8, u8),
  Lerp(u8, u8, u8, u8),
  Smoothstep(u8, u8, u8, u8),
  Select(u8, u8, u8, u8),
  Hash2d(u8, u8, u8),
}

/// A compiled, loop-free register bytecode shader safe for sandboxed per-cell execution.
#[derive(Clone, Debug)]
pub struct CompiledCellShader {
  ops: Vec<Op>,
  uniform_names: Vec<String>,
  write_mask: u16,
  read_mask: u32,
}

impl CompiledCellShader {
  /// Compile a Cell Shader DSL string into bounded linear bytecode.
  ///
  /// # Errors
  ///
  /// Return a human-readable diagnostic for syntax errors, unknown symbols, or resource limits.
  pub fn compile(source: &str) -> Result<Self, String> {
    if source.len() > 16_384 {
      return Err("shader source exceeds 16 KiB limit".into());
    }
    let tokens = tokenize(source)?;
    let mut compiler = Compiler::new(tokens);
    compiler.compile_program()?;
    Ok(Self {
      ops: compiler.ops,
      uniform_names: compiler.uniform_names,
      write_mask: compiler.write_mask,
      read_mask: compiler.read_mask,
    })
  }

  /// Return the ordered uniform names referenced by `u.<name>` in this shader.
  pub fn uniform_names(&self) -> &[String] {
    &self.uniform_names
  }

  /// Bind named uniform floats into a fixed-size stack array.
  pub fn bind_uniforms(&self, values: &HashMap<String, f32>) -> [f32; MAX_UNIFORMS] {
    let mut bound = [0.0_f32; MAX_UNIFORMS];
    for (idx, name) in self.uniform_names.iter().enumerate() {
      if let Some(&v) = values.get(name) {
        bound[idx] = v;
      }
    }
    bound
  }

  /// Execute this compiled shader over a clipped region of `buffer` with zero allocations.
  #[allow(clippy::too_many_arguments)]
  pub fn execute(
    &self,
    buffer: &mut CanvasBuffer,
    origin_x: i32,
    origin_y: i32,
    width: u16,
    height: u16,
    filter: ShaderCellFilter,
    uniforms: &[f32; MAX_UNIFORMS],
  ) {
    let mut budget = ShaderWorkBudget::new(
      Instant::now() + std::time::Duration::from_secs(3600),
      u64::MAX,
      u32::MAX,
    );
    let _ = self.execute_with_budget(
      buffer,
      origin_x,
      origin_y,
      width,
      height,
      filter,
      uniforms,
      &mut budget,
      None,
    );
  }

  #[allow(clippy::too_many_arguments)]
  pub(crate) fn execute_with_budget(
    &self,
    buffer: &mut CanvasBuffer,
    origin_x: i32,
    origin_y: i32,
    width: u16,
    height: u16,
    filter: ShaderCellFilter,
    uniforms: &[f32; MAX_UNIFORMS],
    budget: &mut ShaderWorkBudget,
    mut changes: Option<&mut Vec<CellEffectChange>>,
  ) -> Result<(), String> {
    budget.begin_pass()?;
    let bw = i32::from(buffer.width());
    let bh = i32::from(buffer.height());
    let start_x = origin_x.clamp(0, bw) as u16;
    let start_y = origin_y.clamp(0, bh) as u16;
    let end_x = (i64::from(origin_x) + i64::from(width)).clamp(0, i64::from(bw)) as u16;
    let end_y = (i64::from(origin_y) + i64::from(height)).clamp(0, i64::from(bh)) as u16;
    if start_x >= end_x || start_y >= end_y {
      return Ok(());
    }

    let w_usize = usize::from(buffer.width());
    let rw = f32::from(width);
    let rh = f32::from(height);
    let ops = self.ops.as_slice();
    let write_mask = self.write_mask;
    // A partial RGB assignment preserves the two other input channels. Read-only
    // fields are also needed when an expression uses them to compute another output.
    let read_fg = write_mask & WRITE_FG != 0 || self.read_mask & (7 << REG_FG_R) != 0;
    let read_bg = write_mask & WRITE_BG != 0 || self.read_mask & (7 << REG_BG_R) != 0;
    let read_flags = self.read_mask >> REG_BOLD != 0;
    // All locals and temporaries are assigned before use in the straight-line program.
    let mut r = [0.0_f32; MAX_REGS];
    r[REG_W as usize] = rw;
    r[REG_H as usize] = rh;

    for y in start_y..end_y {
      r[REG_Y as usize] = f32::from(y);
      r[REG_RY as usize] = (i32::from(y) - origin_y) as f32;
      let row_base = usize::from(y) * w_usize;
      for x in start_x..end_x {
        budget.visit_cell()?;
        let idx = row_base + usize::from(x);
        let written = buffer.written_slice()[idx];
        let cell = &buffer.cells_slice()[idx];
        if cell.is_continuation() {
          continue;
        }
        match filter {
          ShaderCellFilter::All => {}
          ShaderCellFilter::Written if !written => continue,
          ShaderCellFilter::NonSpace
            if !written || cell.text.is_empty() || cell.text.as_str() == " " =>
          {
            continue;
          }
          _ => {}
        }

        let mut style = cell.style;
        r[REG_X as usize] = f32::from(x);
        r[REG_RX as usize] = (i32::from(x) - origin_x) as f32;
        r[REG_WRITTEN as usize] = if written { 1.0 } else { 0.0 };
        if read_fg {
          let (fr, fg, fb) = color_to_rgb(style.foreground, (220, 220, 220));
          r[REG_FG_R as usize] = f32::from(fr);
          r[REG_FG_G as usize] = f32::from(fg);
          r[REG_FG_B as usize] = f32::from(fb);
        }
        if read_bg {
          let (br, bg, bb) = color_to_rgb(style.background, (0, 0, 0));
          r[REG_BG_R as usize] = f32::from(br);
          r[REG_BG_G as usize] = f32::from(bg);
          r[REG_BG_B as usize] = f32::from(bb);
        }
        if read_flags {
          r[REG_BOLD as usize] = if cell.style.bold { 1.0 } else { 0.0 };
          r[REG_DIM as usize] = if cell.style.dim { 1.0 } else { 0.0 };
          r[REG_ITALIC as usize] = if cell.style.italic { 1.0 } else { 0.0 };
          r[REG_UNDERLINE as usize] = if cell.style.underline { 1.0 } else { 0.0 };
          r[REG_REVERSE as usize] = if cell.style.reverse { 1.0 } else { 0.0 };
          r[REG_STRIKE as usize] = if cell.style.strike { 1.0 } else { 0.0 };
          r[REG_BLINK as usize] = if cell.style.blink { 1.0 } else { 0.0 };
          r[REG_HIDDEN as usize] = if cell.style.hidden { 1.0 } else { 0.0 };
        }

        for &op in ops {
          match op {
            Op::LoadConst(d, v) => r[d as usize] = v,
            Op::LoadUniform(d, slot) => r[d as usize] = uniforms[slot as usize],
            Op::Mov(d, s) => r[d as usize] = r[s as usize],
            Op::Neg(d, s) => r[d as usize] = -r[s as usize],
            Op::Add(d, a, b) => r[d as usize] = r[a as usize] + r[b as usize],
            Op::Sub(d, a, b) => r[d as usize] = r[a as usize] - r[b as usize],
            Op::Mul(d, a, b) => r[d as usize] = r[a as usize] * r[b as usize],
            Op::Div(d, a, b) => {
              let denom = r[b as usize];
              r[d as usize] = if denom.abs() < 1e-6 {
                0.0
              } else {
                r[a as usize] / denom
              };
            }
            Op::Lt(d, a, b) => {
              r[d as usize] = if r[a as usize] < r[b as usize] {
                1.0
              } else {
                0.0
              }
            }
            Op::Le(d, a, b) => {
              r[d as usize] = if r[a as usize] <= r[b as usize] {
                1.0
              } else {
                0.0
              }
            }
            Op::Gt(d, a, b) => {
              r[d as usize] = if r[a as usize] > r[b as usize] {
                1.0
              } else {
                0.0
              }
            }
            Op::Ge(d, a, b) => {
              r[d as usize] = if r[a as usize] >= r[b as usize] {
                1.0
              } else {
                0.0
              }
            }
            Op::Eq(d, a, b) => {
              r[d as usize] = if (r[a as usize] - r[b as usize]).abs() < 1e-5 {
                1.0
              } else {
                0.0
              }
            }
            Op::Ne(d, a, b) => {
              r[d as usize] = if (r[a as usize] - r[b as usize]).abs() >= 1e-5 {
                1.0
              } else {
                0.0
              }
            }
            Op::Sqrt(d, s) => r[d as usize] = r[s as usize].max(0.0).sqrt(),
            Op::Abs(d, s) => r[d as usize] = r[s as usize].abs(),
            Op::Sin(d, s) => r[d as usize] = r[s as usize].sin(),
            Op::Cos(d, s) => r[d as usize] = r[s as usize].cos(),
            Op::Floor(d, s) => r[d as usize] = r[s as usize].floor(),
            Op::Clamp01(d, s) => r[d as usize] = r[s as usize].clamp(0.0, 1.0),
            Op::Min(d, a, b) => r[d as usize] = r[a as usize].min(r[b as usize]),
            Op::Max(d, a, b) => r[d as usize] = r[a as usize].max(r[b as usize]),
            Op::Clamp(d, x, lo, hi) => {
              r[d as usize] = r[x as usize].clamp(r[lo as usize], r[hi as usize])
            }
            Op::Lerp(d, a, b, t) => {
              let va = r[a as usize];
              r[d as usize] = va + (r[b as usize] - va) * r[t as usize];
            }
            Op::Smoothstep(d, e0, e1, x) => {
              let span = (r[e1 as usize] - r[e0 as usize]).max(1e-6);
              let t = ((r[x as usize] - r[e0 as usize]) / span).clamp(0.0, 1.0);
              r[d as usize] = t * t * (3.0 - 2.0 * t);
            }
            Op::Select(d, c, a, b) => {
              r[d as usize] = if r[c as usize] >= 0.5 {
                r[a as usize]
              } else {
                r[b as usize]
              };
            }
            Op::Hash2d(d, a, b) => {
              let h = (r[a as usize] * 12.9898 + r[b as usize] * 78.233).sin() * 43758.547;
              r[d as usize] = h - h.floor();
            }
          }
        }

        if (write_mask & WRITE_FG) != 0 {
          style.foreground = Some(TextColor::Rgb {
            r: clamp_u8(r[REG_FG_R as usize]),
            g: clamp_u8(r[REG_FG_G as usize]),
            b: clamp_u8(r[REG_FG_B as usize]),
          });
        }
        if (write_mask & WRITE_BG) != 0 {
          style.background = Some(TextColor::Rgb {
            r: clamp_u8(r[REG_BG_R as usize]),
            g: clamp_u8(r[REG_BG_G as usize]),
            b: clamp_u8(r[REG_BG_B as usize]),
          });
        }
        if (write_mask & WRITE_BOLD) != 0 {
          style.bold = r[REG_BOLD as usize] >= 0.5;
        }
        if (write_mask & WRITE_DIM) != 0 {
          style.dim = r[REG_DIM as usize] >= 0.5;
        }
        if (write_mask & WRITE_ITALIC) != 0 {
          style.italic = r[REG_ITALIC as usize] >= 0.5;
        }
        if (write_mask & WRITE_UNDERLINE) != 0 {
          style.underline = r[REG_UNDERLINE as usize] >= 0.5;
        }
        if (write_mask & WRITE_REVERSE) != 0 {
          style.reverse = r[REG_REVERSE as usize] >= 0.5;
        }
        if (write_mask & WRITE_STRIKE) != 0 {
          style.strike = r[REG_STRIKE as usize] >= 0.5;
        }
        if (write_mask & WRITE_BLINK) != 0 {
          style.blink = r[REG_BLINK as usize] >= 0.5;
        }
        if (write_mask & WRITE_HIDDEN) != 0 {
          style.hidden = r[REG_HIDDEN as usize] >= 0.5;
        }
        write_style(buffer, &mut changes, idx, x, y, style);
      }
      if changes.is_none() {
        buffer.mark_dirty_row(y);
      }
    }
    Ok(())
  }
}

#[inline]
fn clamp_u8(v: f32) -> u8 {
  if !v.is_finite() {
    0
  } else {
    v.round().clamp(0.0, 255.0) as u8
  }
}

#[inline]
fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
  let out = f32::from(a) + (f32::from(b) - f32::from(a)) * t;
  out.round().clamp(0.0, 255.0) as u8
}

#[inline]
pub(crate) fn color_to_rgb(color: Option<TextColor>, default_rgb: (u8, u8, u8)) -> (u8, u8, u8) {
  match color {
    Some(TextColor::Rgb { r, g, b } | TextColor::ForceRgb { r, g, b }) => (r, g, b),
    Some(TextColor::Terminal(t)) => match t {
      TerminalColor::Black => (0, 0, 0),
      TerminalColor::Red => (170, 0, 0),
      TerminalColor::Green => (0, 170, 0),
      TerminalColor::Yellow => (170, 85, 0),
      TerminalColor::Blue => (0, 0, 170),
      TerminalColor::Magenta => (170, 0, 170),
      TerminalColor::Cyan => (0, 170, 170),
      TerminalColor::White => (170, 170, 170),
      TerminalColor::BrightBlack => (85, 85, 85),
      TerminalColor::BrightRed => (255, 85, 85),
      TerminalColor::BrightGreen => (85, 255, 85),
      TerminalColor::BrightYellow => (255, 255, 85),
      TerminalColor::BrightBlue => (85, 85, 255),
      TerminalColor::BrightMagenta => (255, 85, 255),
      TerminalColor::BrightCyan => (85, 255, 255),
      TerminalColor::BrightWhite => (255, 255, 255),
    },
    None | Some(TextColor::Transparent) => default_rgb,
  }
}

// ============================================================================
// Minimal Tokenizer + Recursive-Descent Expression Compiler
// ============================================================================

#[derive(Clone, Debug, PartialEq)]
enum Tok {
  Ident(String),
  Num(f32),
  Dot,
  Comma,
  Semi,
  LParen,
  RParen,
  Assign,
  Plus,
  Minus,
  Star,
  Slash,
  Lt,
  Le,
  Gt,
  Ge,
  Eq,
  Ne,
}

fn tokenize(src: &str) -> Result<Vec<Tok>, String> {
  let bytes = src.as_bytes();
  let mut i = 0;
  let mut out = Vec::new();
  while i < bytes.len() {
    let b = bytes[i];
    if b.is_ascii_whitespace() {
      i += 1;
      continue;
    }
    if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
      while i < bytes.len() && bytes[i] != b'\n' {
        i += 1;
      }
      continue;
    }
    if b == b'-' && i + 1 < bytes.len() && bytes[i + 1] == b'-' {
      while i < bytes.len() && bytes[i] != b'\n' {
        i += 1;
      }
      continue;
    }
    if b.is_ascii_alphabetic() || b == b'_' {
      let start = i;
      i += 1;
      while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
        i += 1;
      }
      out.push(Tok::Ident(src[start..i].to_owned()));
      continue;
    }
    if b.is_ascii_digit() || (b == b'.' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit()) {
      let start = i;
      i += 1;
      while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
        i += 1;
      }
      let val: f32 = src[start..i]
        .parse()
        .map_err(|_| format!("invalid number '{}'", &src[start..i]))?;
      out.push(Tok::Num(val));
      continue;
    }
    let two = if i + 1 < bytes.len() {
      Some((b, bytes[i + 1]))
    } else {
      None
    };
    match two {
      Some((b'<', b'=')) => {
        out.push(Tok::Le);
        i += 2;
        continue;
      }
      Some((b'>', b'=')) => {
        out.push(Tok::Ge);
        i += 2;
        continue;
      }
      Some((b'=', b'=')) => {
        out.push(Tok::Eq);
        i += 2;
        continue;
      }
      Some((b'!', b'=')) | Some((b'~', b'=')) => {
        out.push(Tok::Ne);
        i += 2;
        continue;
      }
      _ => {}
    }
    let tok = match b {
      b'.' => Tok::Dot,
      b',' => Tok::Comma,
      b';' => Tok::Semi,
      b'(' => Tok::LParen,
      b')' => Tok::RParen,
      b'=' => Tok::Assign,
      b'+' => Tok::Plus,
      b'-' => Tok::Minus,
      b'*' => Tok::Star,
      b'/' => Tok::Slash,
      b'<' => Tok::Lt,
      b'>' => Tok::Gt,
      _ => return Err(format!("unexpected character '{}'", b as char)),
    };
    out.push(tok);
    i += 1;
  }
  Ok(out)
}

struct Compiler {
  tokens: Vec<Tok>,
  pos: usize,
  ops: Vec<Op>,
  vars: HashMap<String, u8>,
  next_reg: u8,
  uniform_names: Vec<String>,
  uniform_map: HashMap<String, u8>,
  write_mask: u16,
  read_mask: u32,
  parse_depth: usize,
}

impl Compiler {
  fn new(tokens: Vec<Tok>) -> Self {
    let mut vars = HashMap::new();
    for (name, reg) in [
      ("x", REG_X),
      ("y", REG_Y),
      ("rx", REG_RX),
      ("ry", REG_RY),
      ("w", REG_W),
      ("h", REG_H),
      ("written", REG_WRITTEN),
      ("fg_r", REG_FG_R),
      ("fg_g", REG_FG_G),
      ("fg_b", REG_FG_B),
      ("bg_r", REG_BG_R),
      ("bg_g", REG_BG_G),
      ("bg_b", REG_BG_B),
      ("bold", REG_BOLD),
      ("dim", REG_DIM),
      ("italic", REG_ITALIC),
      ("underline", REG_UNDERLINE),
      ("reverse", REG_REVERSE),
      ("strike", REG_STRIKE),
      ("blink", REG_BLINK),
      ("hidden", REG_HIDDEN),
    ] {
      vars.insert(name.to_owned(), reg);
    }
    Self {
      tokens,
      pos: 0,
      ops: Vec::new(),
      vars,
      next_reg: FIRST_LOCAL_REG,
      uniform_names: Vec::new(),
      uniform_map: HashMap::new(),
      write_mask: 0,
      read_mask: 0,
      parse_depth: 0,
    }
  }

  fn peek(&self) -> Option<&Tok> {
    self.tokens.get(self.pos)
  }

  fn next(&mut self) -> Option<Tok> {
    let tok = self.tokens.get(self.pos).cloned();
    if tok.is_some() {
      self.pos += 1;
    }
    tok
  }

  fn alloc_reg(&mut self) -> Result<u8, String> {
    if usize::from(self.next_reg) >= MAX_REGS {
      return Err(format!("shader exceeds {MAX_REGS} register limit"));
    }
    let reg = self.next_reg;
    self.next_reg += 1;
    Ok(reg)
  }

  fn emit(&mut self, op: Op) -> Result<(), String> {
    if self.ops.len() >= MAX_OPS {
      return Err(format!("shader exceeds {MAX_OPS} instruction limit"));
    }
    self.ops.push(op);
    Ok(())
  }

  fn uniform_slot(&mut self, name: &str) -> Result<u8, String> {
    if let Some(&slot) = self.uniform_map.get(name) {
      return Ok(slot);
    }
    if self.uniform_names.len() >= MAX_UNIFORMS {
      return Err(format!("shader exceeds {MAX_UNIFORMS} uniform limit"));
    }
    let slot = self.uniform_names.len() as u8;
    self.uniform_names.push(name.to_owned());
    self.uniform_map.insert(name.to_owned(), slot);
    Ok(slot)
  }

  fn compile_program(&mut self) -> Result<(), String> {
    while self.peek().is_some() {
      if matches!(self.peek(), Some(Tok::Semi)) {
        self.next();
        continue;
      }
      let Some(Tok::Ident(lhs)) = self.next() else {
        return Err("expected variable name on left-hand side of assignment".into());
      };
      if !matches!(self.next(), Some(Tok::Assign)) {
        return Err(format!("expected '=' after '{lhs}'"));
      }
      let temp_base = self.next_reg;
      let rhs_reg = self.compile_cmp()?;
      if matches!(self.peek(), Some(Tok::Semi)) {
        self.next();
      }
      let dst = if let Some(&existing) = self.vars.get(&lhs) {
        self.next_reg = temp_base;
        existing
      } else {
        self.next_reg = temp_base;
        let reg = self.alloc_reg()?;
        self.vars.insert(lhs.clone(), reg);
        reg
      };
      match lhs.as_str() {
        "fg_r" | "fg_g" | "fg_b" => self.write_mask |= WRITE_FG,
        "bg_r" | "bg_g" | "bg_b" => self.write_mask |= WRITE_BG,
        "bold" => self.write_mask |= WRITE_BOLD,
        "dim" => self.write_mask |= WRITE_DIM,
        "italic" => self.write_mask |= WRITE_ITALIC,
        "underline" => self.write_mask |= WRITE_UNDERLINE,
        "reverse" => self.write_mask |= WRITE_REVERSE,
        "strike" => self.write_mask |= WRITE_STRIKE,
        "blink" => self.write_mask |= WRITE_BLINK,
        "hidden" => self.write_mask |= WRITE_HIDDEN,
        "x" | "y" | "rx" | "ry" | "w" | "h" | "written" => {
          return Err(format!("cannot assign to read-only input '{lhs}'"));
        }
        _ => {}
      }
      if dst != rhs_reg {
        self.emit(Op::Mov(dst, rhs_reg))?;
      }
    }
    Ok(())
  }

  fn compile_cmp(&mut self) -> Result<u8, String> {
    let mut left = self.compile_add()?;
    while let Some(tok @ (Tok::Lt | Tok::Le | Tok::Gt | Tok::Ge | Tok::Eq | Tok::Ne)) =
      self.peek().cloned()
    {
      self.next();
      let right = self.compile_add()?;
      let dst = self.alloc_reg()?;
      let op = match tok {
        Tok::Lt => Op::Lt(dst, left, right),
        Tok::Le => Op::Le(dst, left, right),
        Tok::Gt => Op::Gt(dst, left, right),
        Tok::Ge => Op::Ge(dst, left, right),
        Tok::Eq => Op::Eq(dst, left, right),
        Tok::Ne => Op::Ne(dst, left, right),
        _ => unreachable!(),
      };
      self.emit(op)?;
      left = dst;
    }
    Ok(left)
  }

  fn compile_add(&mut self) -> Result<u8, String> {
    let mut left = self.compile_mul()?;
    while let Some(tok @ (Tok::Plus | Tok::Minus)) = self.peek().cloned() {
      self.next();
      let right = self.compile_mul()?;
      let dst = self.alloc_reg()?;
      self.emit(if tok == Tok::Plus {
        Op::Add(dst, left, right)
      } else {
        Op::Sub(dst, left, right)
      })?;
      left = dst;
    }
    Ok(left)
  }

  fn compile_mul(&mut self) -> Result<u8, String> {
    let mut left = self.compile_unary()?;
    while let Some(tok @ (Tok::Star | Tok::Slash)) = self.peek().cloned() {
      self.next();
      let right = self.compile_unary()?;
      let dst = self.alloc_reg()?;
      self.emit(if tok == Tok::Star {
        Op::Mul(dst, left, right)
      } else {
        Op::Div(dst, left, right)
      })?;
      left = dst;
    }
    Ok(left)
  }

  fn compile_unary(&mut self) -> Result<u8, String> {
    self.enter_parse_depth()?;
    let result = if matches!(self.peek(), Some(Tok::Minus)) {
      self.next();
      self.compile_unary().and_then(|src| {
        let dst = self.alloc_reg()?;
        self.emit(Op::Neg(dst, src))?;
        Ok(dst)
      })
    } else {
      self.compile_primary()
    };
    self.leave_parse_depth();
    result
  }

  fn enter_parse_depth(&mut self) -> Result<(), String> {
    if self.parse_depth >= MAX_PARSE_DEPTH {
      return Err(format!(
        "shader expression exceeds {MAX_PARSE_DEPTH} nesting levels"
      ));
    }
    self.parse_depth += 1;
    Ok(())
  }

  fn leave_parse_depth(&mut self) {
    self.parse_depth = self.parse_depth.saturating_sub(1);
  }

  fn compile_primary(&mut self) -> Result<u8, String> {
    match self.next() {
      Some(Tok::Num(v)) => {
        let dst = self.alloc_reg()?;
        self.emit(Op::LoadConst(dst, v))?;
        Ok(dst)
      }
      Some(Tok::LParen) => {
        self.enter_parse_depth()?;
        let result = self.compile_cmp().and_then(|reg| {
          if !matches!(self.next(), Some(Tok::RParen)) {
            Err("expected ')'".into())
          } else {
            Ok(reg)
          }
        });
        self.leave_parse_depth();
        result
      }
      Some(Tok::Ident(name)) => {
        if name == "true" {
          let dst = self.alloc_reg()?;
          self.emit(Op::LoadConst(dst, 1.0))?;
          return Ok(dst);
        }
        if name == "false" {
          let dst = self.alloc_reg()?;
          self.emit(Op::LoadConst(dst, 0.0))?;
          return Ok(dst);
        }
        if name == "u" && matches!(self.peek(), Some(Tok::Dot)) {
          self.next();
          let Some(Tok::Ident(uname)) = self.next() else {
            return Err("expected uniform name after 'u.'".into());
          };
          let slot = self.uniform_slot(&uname)?;
          let dst = self.alloc_reg()?;
          self.emit(Op::LoadUniform(dst, slot))?;
          return Ok(dst);
        }
        if matches!(self.peek(), Some(Tok::LParen)) {
          self.next();
          let mut args = Vec::new();
          if !matches!(self.peek(), Some(Tok::RParen)) {
            loop {
              args.push(self.compile_cmp()?);
              if matches!(self.peek(), Some(Tok::Comma)) {
                self.next();
              } else {
                break;
              }
            }
          }
          if !matches!(self.next(), Some(Tok::RParen)) {
            return Err(format!("expected ')' after call to '{name}'"));
          }
          let dst = self.alloc_reg()?;
          let op = match (name.as_str(), args.as_slice()) {
            ("sqrt", &[a]) => Op::Sqrt(dst, a),
            ("abs", &[a]) => Op::Abs(dst, a),
            ("sin", &[a]) => Op::Sin(dst, a),
            ("cos", &[a]) => Op::Cos(dst, a),
            ("floor", &[a]) => Op::Floor(dst, a),
            ("clamp01", &[a]) => Op::Clamp01(dst, a),
            ("min", &[a, b]) => Op::Min(dst, a, b),
            ("max", &[a, b]) => Op::Max(dst, a, b),
            ("hash2d", &[a, b]) => Op::Hash2d(dst, a, b),
            ("clamp", &[x, lo, hi]) => Op::Clamp(dst, x, lo, hi),
            ("lerp", &[a, b, t]) => Op::Lerp(dst, a, b, t),
            ("smoothstep", &[e0, e1, x]) => Op::Smoothstep(dst, e0, e1, x),
            ("select", &[c, a, b]) => Op::Select(dst, c, a, b),
            _ => {
              return Err(format!(
                "unknown shader function '{name}' with {} argument(s)",
                args.len()
              ));
            }
          };
          self.emit(op)?;
          return Ok(dst);
        }
        let reg = self
          .vars
          .get(&name)
          .copied()
          .ok_or_else(|| format!("unknown shader variable '{name}'"))?;
        if reg < FIRST_LOCAL_REG {
          self.read_mask |= 1 << reg;
        }
        Ok(reg)
      }
      other => Err(format!("unexpected token {other:?}")),
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use tg_core_style::{CanvasCell, TextStyle};

  #[test]
  fn l1_and_l2_radial_spotlight_produce_identical_cells() {
    let mut buf_l1 = CanvasBuffer::new(32, 16);
    let mut buf_l2 = CanvasBuffer::new(32, 16);
    let base_style = TextStyle {
      foreground: Some(TextColor::Rgb {
        r: 60,
        g: 90,
        b: 120,
      }),
      background: Some(TextColor::Rgb {
        r: 10,
        g: 12,
        b: 16,
      }),
      ..TextStyle::default()
    };
    for y in 0..16u16 {
      for x in 0..32u16 {
        let cell = CanvasCell::styled("#", base_style);
        buf_l1.set(x, y, cell.clone());
        buf_l2.set(x, y, cell);
      }
    }

    let pass = NativeEffectPass {
      pattern: NativePattern::Radial {
        cx: 16.0,
        cy: 8.0,
        radius: 12.0,
      },
      filter: ShaderCellFilter::All,
      tint_fg: Some((255, 220, 120)),
      tint_bg: Some((40, 28, 12)),
      intensity: 1.0,
      inner_bold: Some(0.55),
      outer_dim: Some(0.15),
      invert_rgb: false,
    };
    pass.apply(&mut buf_l1, 0, 0, 32, 16);

    let dsl = r#"
      dx = rx - u.cx;
      dy = ry - u.cy;
      t = clamp01(1.0 - sqrt(dx * dx + dy * dy) / u.radius);
      fg_r = lerp(fg_r, 255.0, t);
      fg_g = lerp(fg_g, 220.0, t);
      fg_b = lerp(fg_b, 120.0, t);
      bg_r = lerp(bg_r, 40.0, t);
      bg_g = lerp(bg_g, 28.0, t);
      bg_b = lerp(bg_b, 12.0, t);
      bold = t >= 0.55;
      dim = (1.0 - bold) * (t <= 0.15);
    "#;
    let shader = CompiledCellShader::compile(dsl).expect("shader compiles");
    let mut u = HashMap::new();
    u.insert("cx".to_owned(), 16.0);
    u.insert("cy".to_owned(), 8.0);
    u.insert("radius".to_owned(), 12.0);
    let uniforms = shader.bind_uniforms(&u);
    shader.execute(&mut buf_l2, 0, 0, 32, 16, ShaderCellFilter::All, &uniforms);

    assert_eq!(buf_l1, buf_l2);
  }

  #[test]
  fn shader_compiler_rejects_readonly_writes_and_unknown_symbols() {
    assert!(CompiledCellShader::compile("rx = 1.0;").is_err());
    assert!(CompiledCellShader::compile("fg_r = nope(1.0);").is_err());
    assert!(CompiledCellShader::compile("fg_r = unknown_var;").is_err());
  }

  #[test]
  fn shader_compiler_limits_recursive_expression_depth() {
    let nested = format!(
      "{}1.0{}",
      "(".repeat(MAX_PARSE_DEPTH),
      ")".repeat(MAX_PARSE_DEPTH)
    );
    assert!(CompiledCellShader::compile(&format!("fg_r = {nested};")).is_err());

    let unary = format!("{}1.0", "-".repeat(MAX_PARSE_DEPTH));
    assert!(CompiledCellShader::compile(&format!("fg_r = {unary};")).is_err());

    let shallow = format!("{}1.0{}", "(".repeat(32), ")".repeat(32));
    assert!(CompiledCellShader::compile(&format!("fg_r = {shallow};")).is_ok());
  }

  #[test]
  fn native_shader_work_budget_rejects_excess_cell_visits() {
    let mut budget =
      ShaderWorkBudget::new(Instant::now() + std::time::Duration::from_secs(1), 1, 1);
    assert!(budget.begin_pass().is_ok());
    assert!(budget.visit_cell().is_ok());
    assert!(budget.visit_cell().is_err());
  }
}
