//! Compile loop-free shader expressions to bounded register bytecode.

use crate::native::{channel, color_to_rgb, finite};
use crate::region::{Region, style_cell};
use crate::{CanvasBuffer, ShaderCellFilter, TextColor};
use std::collections::HashMap;

const MAX_REGS: usize = 48;
const MAX_OPS: usize = 256;
const MAX_PARSE_DEPTH: usize = 128;
/// Maximum named uniforms in one compiled shader.
pub const MAX_SHADER_UNIFORMS: usize = 16;
const MAX_UNIFORMS: usize = MAX_SHADER_UNIFORMS;

/// The compiled shader's uniform values in register order.
pub type ShaderUniforms = [f32; MAX_SHADER_UNIFORMS];

const REG_LX: u8 = 0;
const REG_LY: u8 = 1;
const REG_U: u8 = 2;
const REG_V: u8 = 3;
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

/// A bounded, loop-free cell shader compiled to register bytecode.
///
/// Read-only inputs are `lx`, `ly`, `u`, `v`, `w`, `h`, and `written`. The
/// dimensions and coordinates refer to the clipped region. Normalized coordinates
/// reach one at the far edge and are zero on singleton axes. `rx` and `ry` are
/// aliases for `lx` and `ly`. Use `u.name` for a named uniform.
///
/// Assignments may write foreground and background RGB channels or the bold, dim,
/// italic, underline, reverse, strike, blink, and hidden flags. Local variables,
/// arithmetic, comparisons, and the built-in math functions compile without jumps.
/// Functions are `sqrt`, `abs`, `sin`, `cos`, `floor`, `clamp01`, `min`, `max`,
/// `clamp`, `lerp`, `smoothstep`, `select`, and `hash2d`.
#[derive(Clone, Debug)]
pub struct CompiledCellShader {
  ops: Vec<Op>,
  uniform_names: Vec<String>,
  write_mask: u16,
  read_mask: u32,
}

impl CompiledCellShader {
  /// Compile straight-line shader source into bytecode.
  ///
  /// # Errors
  ///
  /// Return a diagnostic for invalid syntax, unknown input, a read-only assignment,
  /// or instruction, register, uniform, source length, and nesting limits.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_effect::CompiledCellShader;
  /// let shader = CompiledCellShader::compile("fg_r = u * u.scale; bold = ly == 0;").unwrap();
  /// assert_eq!(shader.uniform_names(), ["scale"]);
  /// assert!(CompiledCellShader::compile("lx = 1").is_err());
  /// ```
  pub fn compile(source: &str) -> Result<Self, String> {
    if source.len() > 16_384 {
      return Err("shader source exceeds 16 KiB limit".into());
    }
    let mut compiler = Compiler::new(tokenize(source)?);
    compiler.compile_program()?;
    Ok(Self {
      ops: compiler.ops,
      uniform_names: compiler.uniform_names,
      write_mask: compiler.write_mask,
      read_mask: compiler.read_mask,
    })
  }

  /// Return the referenced uniform names in their binding order.
  pub fn uniform_names(&self) -> &[String] {
    &self.uniform_names
  }

  /// Bind a slice of named values. Missing uniforms read as zero.
  pub fn bind_uniforms(&self, values: &[(&str, f32)]) -> ShaderUniforms {
    self.bind(|name| {
      values
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| *value)
    })
  }

  /// Bind named values from a map. Missing uniforms read as zero.
  pub fn bind_uniform_map(&self, values: &HashMap<String, f32>) -> ShaderUniforms {
    self.bind(|name| values.get(name).copied())
  }

  fn bind(&self, value: impl Fn(&str) -> Option<f32>) -> ShaderUniforms {
    let mut bound = [0.0; MAX_UNIFORMS];
    for (slot, name) in self.uniform_names.iter().enumerate() {
      bound[slot] = value(name).map_or(0.0, finite);
    }
    bound
  }

  /// Return the maximum number of bytecode instructions executed for one cell.
  pub fn instruction_count(&self) -> usize {
    self.ops.len()
  }

  fn apply(
    &self,
    buffer: &mut CanvasBuffer,
    region: Region,
    filter: ShaderCellFilter,
    uniforms: &ShaderUniforms,
  ) {
    if self.write_mask == 0 {
      return;
    }
    let ops = self.ops.as_slice();
    let write_mask = self.write_mask;
    let read_fg = write_mask & WRITE_FG != 0 || self.read_mask & (7 << REG_FG_R) != 0;
    let read_bg = write_mask & WRITE_BG != 0 || self.read_mask & (7 << REG_BG_R) != 0;
    let read_flags = self.read_mask >> REG_BOLD != 0;
    let mut r = [0.0_f32; MAX_REGS];
    r[REG_W as usize] = region.width() as f32;
    r[REG_H as usize] = region.height() as f32;
    for ly in 0..region.height() {
      let mut dirty = false;
      r[REG_LY as usize] = ly as f32;
      r[REG_V as usize] = Region::normalized(ly, region.height());
      for lx in 0..region.width() {
        let idx = region.row(ly) + lx;
        let written = buffer.written_slice()[idx];
        let cell = &buffer.cells_slice()[idx];
        if !filter.accepts(cell, written) {
          continue;
        }
        let mut style = cell.style;
        r[REG_LX as usize] = lx as f32;
        r[REG_U as usize] = Region::normalized(lx, region.width());
        r[REG_WRITTEN as usize] = f32::from(written);
        if read_fg {
          let (red, green, blue) = color_to_rgb(style.foreground, (220, 220, 220));
          r[REG_FG_R as usize] = f32::from(red);
          r[REG_FG_G as usize] = f32::from(green);
          r[REG_FG_B as usize] = f32::from(blue);
        }
        if read_bg {
          let (red, green, blue) = color_to_rgb(style.background, (0, 0, 0));
          r[REG_BG_R as usize] = f32::from(red);
          r[REG_BG_G as usize] = f32::from(green);
          r[REG_BG_B as usize] = f32::from(blue);
        }
        if read_flags {
          r[REG_BOLD as usize] = f32::from(style.bold);
          r[REG_DIM as usize] = f32::from(style.dim);
          r[REG_ITALIC as usize] = f32::from(style.italic);
          r[REG_UNDERLINE as usize] = f32::from(style.underline);
          r[REG_REVERSE as usize] = f32::from(style.reverse);
          r[REG_STRIKE as usize] = f32::from(style.strike);
          r[REG_BLINK as usize] = f32::from(style.blink);
          r[REG_HIDDEN as usize] = f32::from(style.hidden);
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
              let lo = finite(r[lo as usize]);
              let hi = finite(r[hi as usize]);
              r[d as usize] = r[x as usize].clamp(lo.min(hi), lo.max(hi));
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
            r: channel(r[REG_FG_R as usize]),
            g: channel(r[REG_FG_G as usize]),
            b: channel(r[REG_FG_B as usize]),
          });
        }
        if (write_mask & WRITE_BG) != 0 {
          style.background = Some(TextColor::Rgb {
            r: channel(r[REG_BG_R as usize]),
            g: channel(r[REG_BG_G as usize]),
            b: channel(r[REG_BG_B as usize]),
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
        dirty |= style_cell(buffer, idx, style);
      }
      if dirty {
        buffer.mark_dirty_row(region.canvas_row(ly));
      }
    }
  }
}

/// A compiled shader with its filter and bound uniform values.
///
/// # Fields
///
/// * `shader` - Compiled program to run on selected cells.
/// * `filter` - Cell eligibility.
/// * `uniforms` - Values arranged using the shader's uniform binding methods.
#[derive(Clone, Debug)]
pub struct ShaderPass {
  /// The program executed once per selected cell.
  pub shader: CompiledCellShader,
  /// The selected cells.
  pub filter: ShaderCellFilter,
  /// Prebound values in compiler-assigned order.
  pub uniforms: ShaderUniforms,
}

impl ShaderPass {
  /// Create a pass over all available cells with zero-valued uniforms.
  pub fn new(shader: CompiledCellShader) -> Self {
    Self {
      shader,
      filter: ShaderCellFilter::All,
      uniforms: [0.0; MAX_UNIFORMS],
    }
  }

  pub(crate) fn apply(&self, buffer: &mut CanvasBuffer, region: Region) {
    self
      .shader
      .apply(buffer, region, self.filter, &self.uniforms);
  }
}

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
      ("lx", REG_LX),
      ("ly", REG_LY),
      ("rx", REG_LX),
      ("ry", REG_LY),
      ("u", REG_U),
      ("v", REG_V),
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
      if matches!(
        lhs.as_str(),
        "x" | "y" | "relative_x" | "relative_y" | "true" | "false"
      ) {
        return Err(format!("reserved shader variable '{lhs}'"));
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
        "lx" | "ly" | "rx" | "ry" | "u" | "v" | "w" | "h" | "written" => {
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
