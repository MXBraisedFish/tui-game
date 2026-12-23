//! Strict bindings for session-owned and immediate character shaders.

use std::collections::HashMap;
use std::rc::Rc;

use super::*;
use crate::{LuaCellEffect, LuaEffectRequest, LuaEffectScope};

mod process;
pub(crate) mod shader;
pub(crate) use process::process_buffer;
pub(crate) use shader::ShaderWorkBudget;
pub use shader::{CompiledCellShader, NativeEffectPass, NativePattern, ShaderCellFilter};

const MAX_COMPILED_SHADERS: usize = 256;

const OPTIONS: &[&str] = &["process", "scope", "include_continuation_cells"];
const FIELDS: &[&str] = &[
  "width",
  "height",
  "process",
  "scope",
  "include_continuation_cells",
];

/// Register the read-only character shader library.
///
/// # Errors
///
/// Propagate Lua allocation and function registration errors.
pub(super) fn effect(lua: &Lua, state: SharedApiState) -> mlua::Result<Table> {
  let source = lua.create_table()?;
  source.raw_set("CANVAS", "canvas")?;
  source.raw_set("SLICE", "slice")?;
  let cells_state = state.clone();
  source.raw_set(
    "cells",
    lua.create_function(move |lua, values: MultiValue| {
      let method = "effect.cells";
      let table = positional_table(
        lua,
        method,
        values,
        &["x", "y", "width", "height"],
        &["include_continuation_cells", "scope", "slice_id"],
      )?;
      let region = tg_service_canvas::CellEffectRegion {
        x: coordinate(&table, method, "x")?,
        y: coordinate(&table, method, "y")?,
        width: positive_u16(&table, method, "width")?,
        height: positive_u16(&table, method, "height")?,
        include_continuation: args::optional_bool(
          &table,
          method,
          "include_continuation_cells",
          false,
        )?,
      };
      let surface_target =
        if scope(&table, method, LuaEffectScope::Canvas)? == LuaEffectScope::Slice {
          Some(parse_draw_target(&table, method, &cells_state)?)
        } else {
          None
        };
      let (snapshot, surface) = {
        let borrowed = cells_state.borrow();
        let surface = surface_target.map(|target| {
          borrowed
            .completed_frame_layers
            .get(&target)
            .copied()
            .map(|layer| tg_service_canvas::CellSurface(layer.0))
        });
        (borrowed.completed_frame.clone(), surface)
      };
      let result = lua.create_table()?;
      let cells = match (snapshot, surface) {
        (Some(snapshot), None) => snapshot.cells(None, region),
        (Some(snapshot), Some(Some(surface))) => snapshot.cells(Some(surface), region),
        _ => Vec::new(),
      };
      result.raw_set("n", cells.len())?;
      for (index, cell) in cells.iter().enumerate() {
        result.raw_set(index + 1, process::cell_table(lua, cell, (0, 0))?)?;
      }
      Ok(result)
    })?,
  )?;
  let create_state = state.clone();
  source.raw_set(
    "create",
    lua.create_function(move |lua, values: MultiValue| {
      let method = "effect.create";
      let table = positional_table(lua, method, values, &["width", "height"], OPTIONS)?;
      let binding = configuration(lua, &table, method, None)?;
      with_pool_mut(&create_state, method, |pool| {
        if pool.effects.len() >= 1024 {
          return Err(args::message(method, "effect limit of 1024 was reached"));
        }
        pool.next_effect_id = pool
          .next_effect_id
          .checked_add(1)
          .ok_or_else(|| args::message(method, "effect identities exhausted"))?;
        let id = pool.next_effect_id;
        pool.effects.insert(id, binding);
        Ok(format_id(id))
      })
    })?,
  )?;
  let immediate_state = state.clone();
  source.raw_set(
    "effect",
    lua.create_function(move |lua, values: MultiValue| {
      let method = "effect.effect";
      let table = positional_table(
        lua,
        method,
        values,
        &["x", "y", "width", "height"],
        &["process", "scope", "include_continuation_cells", "slice_id"],
      )?;
      let binding = configuration(lua, &table, method, None)?;
      enqueue(&immediate_state, &table, method, binding)
    })?,
  )?;
  let apply_state = state.clone();
  source.raw_set(
    "apply",
    lua.create_function(move |lua, values: MultiValue| {
      let method = "effect.apply";
      let table = positional_table(lua, method, values, &["id", "x", "y"], &["slice_id"])?;
      let id = table_id(&table, method)?;
      let binding = with_pool(&apply_state, method, |pool| {
        pool
          .effects
          .get(&id)
          .cloned()
          .ok_or_else(|| missing_effect(method, id))
      })?;
      enqueue(&apply_state, &table, method, binding)
    })?,
  )?;
  let set_state = state.clone();
  source.raw_set(
    "set",
    lua.create_function(move |lua, values: MultiValue| {
      let method = "effect.set";
      let table = positional_table(lua, method, values, &["id"], FIELDS)?;
      let id = table_id(&table, method)?;
      with_pool_mut(&set_state, method, |pool| {
        let binding = pool
          .effects
          .get(&id)
          .cloned()
          .ok_or_else(|| missing_effect(method, id))?;
        let binding = configuration(lua, &table, method, Some(binding))?;
        pool.effects.insert(id, binding);
        Ok(true)
      })
    })?,
  )?;
  for name in ["delete", "clear", "list", "count", "get_info", "exists"] {
    let state = state.clone();
    source.raw_set(
      name,
      lua.create_function(move |lua, values: MultiValue| {
        let method = format!("effect.{name}");
        let id = if matches!(name, "delete" | "get_info" | "exists") {
          Some(table_id(
            &positional_table(lua, &method, values, &["id"], &[])?,
            &method,
          )?)
        } else {
          args::no_args(&method, values)?;
          None
        };
        with_pool_mut(&state, &method, |pool| match name {
          "delete" => pool
            .effects
            .remove(&id.unwrap())
            .map(|_| Value::Boolean(true))
            .ok_or_else(|| missing_effect(&method, id.unwrap())),
          "exists" => Ok(Value::Boolean(pool.effects.contains_key(&id.unwrap()))),
          "get_info" => pool
            .effects
            .get(&id.unwrap())
            .map(|binding| info(lua, id.unwrap(), binding).map(Value::Table))
            .unwrap_or_else(|| Err(missing_effect(&method, id.unwrap()))),
          "clear" => {
            pool.effects.clear();
            Ok(Value::Boolean(true))
          }
          "count" => Ok(Value::Integer(pool.effects.len() as i64)),
          _ => {
            let result = lua.create_table()?;
            for (index, (id, binding)) in pool.effects.iter().enumerate() {
              result.raw_set(index + 1, info(lua, *id, binding)?)?;
            }
            result.raw_set("n", pool.effects.len())?;
            Ok(Value::Table(result))
          }
        })
      })?,
    )?;
  }
  let compile_state = state.clone();
  source.raw_set(
    "compile_shader",
    lua.create_function(move |lua, values: MultiValue| {
      let method = "effect.compile_shader";
      let parsed = args::positional(lua, method, values, &["source"], &[])?;
      let src = args::string(parsed.required(0, method, "source")?, method, "source")?;
      let compiled = CompiledCellShader::compile(&src)
        .map_err(|err| args::message(method, format!("shader compile error: {err}")))?;
      let shader = Rc::new(compiled);
      with_pool_mut(&compile_state, method, |pool| {
        if pool.shaders.len() >= MAX_COMPILED_SHADERS {
          return Err(args::message(
            method,
            "compiled shader limit of 256 was reached",
          ));
        }
        pool.next_shader_id = pool
          .next_shader_id
          .checked_add(1)
          .ok_or_else(|| args::message(method, "shader identities exhausted"))?;
        let id = pool.next_shader_id;
        pool.shaders.insert(id, shader);
        Ok(format_shader_id(id))
      })
    })?,
  )?;
  let delete_shader_state = state.clone();
  source.raw_set(
    "delete_shader",
    lua.create_function(move |lua, values: MultiValue| {
      let method = "effect.delete_shader";
      let parsed = args::positional(lua, method, values, &["id"], &[])?;
      let id = parse_shader_id(parsed.required(0, method, "id")?, method)?;
      with_pool_mut(&delete_shader_state, method, |pool| {
        pool
          .shaders
          .remove(&id)
          .map(|_| true)
          .ok_or_else(|| missing_shader(method, id))
      })
    })?,
  )?;
  let run_shader_state = state.clone();
  source.raw_set(
    "run_shader",
    lua.create_function(move |lua, values: MultiValue| {
      let method = "effect.run_shader";
      let parsed = args::positional(
        lua,
        method,
        values,
        &["id", "x", "y", "width", "height"],
        &["uniforms", "filter", "scope", "slice_id"],
      )?;
      let id = parse_shader_id(parsed.required(0, method, "id")?, method)?;
      let x = i32::try_from(args::integer(
        parsed.required(1, method, "x")?,
        method,
        "x",
      )?)
      .map_err(|_| args::message(method, "x is out of i32 range"))?;
      let y = i32::try_from(args::integer(
        parsed.required(2, method, "y")?,
        method,
        "y",
      )?)
      .map_err(|_| args::message(method, "y is out of i32 range"))?;
      let width = positive_u16_value(parsed.required(3, method, "width")?, method, "width")?;
      let height = positive_u16_value(parsed.required(4, method, "height")?, method, "height")?;
      let shader = with_pool(&run_shader_state, method, |pool| {
        pool
          .shaders
          .get(&id)
          .cloned()
          .ok_or_else(|| missing_shader(method, id))
      })?;

      let mut effect_scope = LuaEffectScope::Canvas;
      let mut filter = ShaderCellFilter::All;
      let mut target = LuaDrawTarget::Base;
      let mut uniforms = [0.0_f32; 16];

      if parsed.has_options() {
        let opts = parsed.options();
        effect_scope = scope(opts, method, LuaEffectScope::Canvas)?;
        if effect_scope == LuaEffectScope::Slice {
          target = parse_draw_target(opts, method, &run_shader_state)?;
        }
        filter = parse_shader_filter(opts, method)?;
        match opts.raw_get::<Value>("uniforms")? {
          Value::Nil => {}
          Value::Table(tbl) => {
            let tbl = readonly::backing(&tbl)?;
            let mut map = HashMap::with_capacity(shader.uniform_names().len());
            for name in shader.uniform_names() {
              match tbl.raw_get::<Value>(name.as_str())? {
                Value::Nil => {}
                Value::Integer(v) => {
                  map.insert(name.clone(), v as f32);
                }
                Value::Number(v) if v.is_finite() => {
                  map.insert(name.clone(), v as f32);
                }
                Value::Boolean(v) => {
                  map.insert(name.clone(), if v { 1.0 } else { 0.0 });
                }
                other => {
                  return Err(args::invalid(method, name, "number", &other));
                }
              }
            }
            uniforms = shader.bind_uniforms(&map);
          }
          other => return Err(args::invalid(method, "uniforms", "table", &other)),
        }
      }

      draw::enqueue_draw(
        &run_shader_state,
        method,
        LuaDrawCommand::CompiledShader {
          scope: effect_scope,
          target,
          x,
          y,
          width,
          height,
          filter,
          shader,
          uniforms,
        },
      )
    })?,
  )?;
  let pipeline_state = state.clone();
  source.raw_set(
    "run_pipeline",
    lua.create_function(move |lua, values: MultiValue| {
      let method = "effect.run_pipeline";
      let parsed = args::positional(
        lua,
        method,
        values,
        &["x", "y", "width", "height"],
        &[
          "pattern",
          "filter",
          "cx",
          "cy",
          "radius",
          "progress",
          "feather",
          "tint_fg",
          "tint_bg",
          "intensity",
          "inner_bold",
          "outer_dim",
          "invert_rgb",
          "scope",
          "slice_id",
        ],
      )?;
      let x = i32::try_from(args::integer(
        parsed.required(0, method, "x")?,
        method,
        "x",
      )?)
      .map_err(|_| args::message(method, "x is out of i32 range"))?;
      let y = i32::try_from(args::integer(
        parsed.required(1, method, "y")?,
        method,
        "y",
      )?)
      .map_err(|_| args::message(method, "y is out of i32 range"))?;
      let width = positive_u16_value(parsed.required(2, method, "width")?, method, "width")?;
      let height = positive_u16_value(parsed.required(3, method, "height")?, method, "height")?;

      let mut effect_scope = LuaEffectScope::Canvas;
      let mut target = LuaDrawTarget::Base;
      let mut filter = ShaderCellFilter::All;
      let mut pattern_name = "uniform".to_owned();
      let mut cx = f32::from(width) * 0.5;
      let mut cy = f32::from(height) * 0.5;
      let mut radius = f32::from(width.min(height)) * 0.5;
      let mut progress = 0.5_f32;
      let mut feather = 4.0_f32;
      let mut tint_fg = None;
      let mut tint_bg = None;
      let mut intensity = 1.0_f32;
      let mut inner_bold = None;
      let mut outer_dim = None;
      let mut invert_rgb = false;

      if parsed.has_options() {
        let opts = parsed.options();
        effect_scope = scope(opts, method, LuaEffectScope::Canvas)?;
        if effect_scope == LuaEffectScope::Slice {
          target = parse_draw_target(opts, method, &pipeline_state)?;
        }
        filter = parse_shader_filter(opts, method)?;
        if let Some(p) = args::optional_string(opts, method, "pattern", None)? {
          pattern_name = p;
        }
        if let Some(v) = optional_f32(opts, method, "cx")? {
          cx = v;
        }
        if let Some(v) = optional_f32(opts, method, "cy")? {
          cy = v;
        }
        if let Some(v) = optional_f32(opts, method, "radius")? {
          radius = v;
        }
        if let Some(v) = optional_f32(opts, method, "progress")? {
          progress = v;
        }
        if let Some(v) = optional_f32(opts, method, "feather")? {
          feather = v;
        }
        if let Some(c) = parse_color(opts.raw_get::<Value>("tint_fg")?, method, "tint_fg", false)? {
          tint_fg = Some(shader::color_to_rgb(Some(c), (255, 255, 255)));
        }
        if let Some(c) = parse_color(opts.raw_get::<Value>("tint_bg")?, method, "tint_bg", false)? {
          tint_bg = Some(shader::color_to_rgb(Some(c), (0, 0, 0)));
        }
        if let Some(v) = optional_f32(opts, method, "intensity")? {
          intensity = v;
        }
        inner_bold = optional_f32(opts, method, "inner_bold")?;
        outer_dim = optional_f32(opts, method, "outer_dim")?;
        invert_rgb = args::optional_bool(opts, method, "invert_rgb", false)?;
      }

      let pattern = match pattern_name.as_str() {
        "uniform" => NativePattern::Uniform,
        "radial" => NativePattern::Radial { cx, cy, radius },
        "linear_sweep" => NativePattern::LinearSweep { progress, feather },
        "checkerboard" => NativePattern::Checkerboard,
        other => {
          return Err(args::message(
            method,
            format!("invalid native pattern '{other}'"),
          ));
        }
      };

      draw::enqueue_draw(
        &pipeline_state,
        method,
        LuaDrawCommand::NativeEffect {
          scope: effect_scope,
          target,
          x,
          y,
          width,
          height,
          pass: NativeEffectPass {
            pattern,
            filter,
            tint_fg,
            tint_bg,
            intensity,
            inner_bold,
            outer_dim,
            invert_rgb,
          },
        },
      )
    })?,
  )?;
  readonly::proxy(lua, source)
}

fn configuration(
  lua: &Lua,
  table: &Table,
  method: &str,
  previous: Option<LuaCellEffect>,
) -> mlua::Result<LuaCellEffect> {
  let mut binding = match previous {
    Some(binding) => binding,
    None => LuaCellEffect {
      width: positive_u16(table, method, "width")?,
      height: positive_u16(table, method, "height")?,
      process: lua.create_function(|_, cell: Table| Ok(cell))?,
      scope: LuaEffectScope::Canvas,
      include_continuation: false,
    },
  };
  for (name, stored) in [
    ("width", &mut binding.width),
    ("height", &mut binding.height),
  ] {
    if !matches!(table.raw_get::<Value>(name)?, Value::Nil) {
      *stored = positive_u16(table, method, name)?;
    }
  }
  match table.raw_get::<Value>("process")? {
    Value::Nil => {}
    Value::Function(function) => binding.process = function,
    value => return Err(args::invalid(method, "process", "function", &value)),
  }
  binding.scope = scope(table, method, binding.scope)?;
  binding.include_continuation = args::optional_bool(
    table,
    method,
    "include_continuation_cells",
    binding.include_continuation,
  )?;
  Ok(binding)
}

fn enqueue(
  state: &SharedApiState,
  table: &Table,
  method: &str,
  effect: LuaCellEffect,
) -> mlua::Result<()> {
  let target = if effect.scope == LuaEffectScope::Slice {
    parse_draw_target(table, method, state)?
  } else {
    LuaDrawTarget::Base
  };
  draw::enqueue_draw(
    state,
    method,
    LuaDrawCommand::Effect(LuaEffectRequest {
      effect,
      target,
      x: coordinate(table, method, "x")?,
      y: coordinate(table, method, "y")?,
    }),
  )
}

fn scope(table: &Table, method: &str, default: LuaEffectScope) -> mlua::Result<LuaEffectScope> {
  match args::optional_string(table, method, "scope", Some(default.as_str()))?
    .unwrap()
    .as_str()
  {
    "canvas" => Ok(LuaEffectScope::Canvas),
    "slice" => Ok(LuaEffectScope::Slice),
    _ => Err(args::message(method, "invalid scope constant")),
  }
}

fn coordinate(table: &Table, method: &str, name: &str) -> mlua::Result<i32> {
  i32::try_from(args::integer(
    args::required(table, method, name)?,
    method,
    name,
  )?)
  .map_err(|_| args::message(method, format!("{name} is out of i32 range")))
}

fn table_id(table: &Table, method: &str) -> mlua::Result<u64> {
  let id = args::string(args::required(table, method, "id")?, method, "id")?;
  id.strip_prefix("effect_")
    .and_then(|id| id.parse::<u64>().ok())
    .filter(|id| *id > 0)
    .ok_or_else(|| args::coded(method, args::Code::InvalidHandle, "invalid effect id"))
}

fn format_id(id: u64) -> String {
  format!("effect_{id:03}")
}

fn missing_effect(method: &str, id: u64) -> mlua::Error {
  args::coded(
    method,
    args::Code::NotFound,
    format!("effect '{}' does not exist", format_id(id)),
  )
}

fn info(lua: &Lua, id: u64, binding: &LuaCellEffect) -> mlua::Result<Table> {
  let result = lua.create_table()?;
  result.raw_set("id", format_id(id))?;
  result.raw_set("width", binding.width)?;
  result.raw_set("height", binding.height)?;
  result.raw_set("process", binding.process.clone())?;
  result.raw_set("scope", binding.scope.as_str())?;
  result.raw_set("include_continuation_cells", binding.include_continuation)?;
  Ok(result)
}

fn format_shader_id(id: u64) -> String {
  format!("shader_{id:03}")
}

fn parse_shader_id(value: Value, method: &str) -> mlua::Result<u64> {
  let id = args::string(value, method, "id")?;
  id.strip_prefix("shader_")
    .and_then(|s| s.parse::<u64>().ok())
    .filter(|id| *id > 0)
    .ok_or_else(|| args::coded(method, args::Code::InvalidHandle, "invalid shader id"))
}

fn missing_shader(method: &str, id: u64) -> mlua::Error {
  args::coded(
    method,
    args::Code::NotFound,
    format!("shader '{}' does not exist", format_shader_id(id)),
  )
}

fn parse_shader_filter(table: &Table, method: &str) -> mlua::Result<ShaderCellFilter> {
  match args::optional_string(table, method, "filter", Some("all"))?
    .unwrap()
    .as_str()
  {
    "all" => Ok(ShaderCellFilter::All),
    "written" => Ok(ShaderCellFilter::Written),
    "non_space" => Ok(ShaderCellFilter::NonSpace),
    other => Err(args::message(
      method,
      format!("invalid shader filter '{other}'"),
    )),
  }
}

fn optional_f32(table: &Table, method: &str, name: &str) -> mlua::Result<Option<f32>> {
  match table.raw_get::<Value>(name)? {
    Value::Nil => Ok(None),
    Value::Integer(v) => Ok(Some(v as f32)),
    Value::Number(v) if v.is_finite() => Ok(Some(v as f32)),
    other => Err(args::invalid(method, name, "number", &other)),
  }
}
