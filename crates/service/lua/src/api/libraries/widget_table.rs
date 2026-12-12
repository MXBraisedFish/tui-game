//! Lua configuration and lifecycle for content-sized table grids.

use std::{collections::BTreeMap, num::NonZeroU16};

use tg_service_widget::{GridAlign, GridAlignment, GridLimit, TableGrid, TableGridOptions};

use super::*;
use crate::object_pool::LuaTableBinding;

const MAX_TABLES: usize = 1024;
const OPTIONS: &[&str] = &[
  "content",
  "auto_wrap",
  "overflow_scroll",
  "align",
  "max_width",
  "max_height",
  "fixed_width",
  "fixed_height",
];

/// Register the session-owned table widget library.
///
/// # Errors
///
/// Propagate Lua allocation or method registration errors.
pub(super) fn table_widget(lua: &Lua, state: SharedApiState) -> mlua::Result<Table> {
  let library = lua.create_table()?;
  let create_state = state.clone();
  library.raw_set(
    "create",
    lua.create_function(move |lua, values: MultiValue| {
      let method = "widget.table.create";
      let fields = positional_table(lua, method, values, &["content"], &OPTIONS[1..])?;
      with_pool_mut(&create_state, method, |pool| {
        if pool.tables.len() >= MAX_TABLES {
          return Err(args::message(method, "table limit of 1024 was reached"));
        }
        let id = pool
          .next_table_id
          .checked_add(1)
          .ok_or_else(|| args::message(method, "table identifiers exhausted"))?;
        let binding = build_grid(&fields, None, pool.table_clock, method)?;
        pool.tables.insert(id, binding);
        pool.next_table_id = id;
        Ok(format_id(id))
      })
    })?,
  )?;

  let set_state = state.clone();
  library.raw_set(
    "set",
    lua.create_function(move |lua, values: MultiValue| {
      let method = "widget.table.set";
      let fields = positional_table(lua, method, values, &["id"], OPTIONS)?;
      let id = parse_id(fields.raw_get("id")?, method)?;
      with_pool_mut(&set_state, method, |pool| {
        let prior = grid_for(pool, id, method)?;
        let binding = build_grid(&fields, Some(prior), pool.table_clock, method)?;
        pool.tables.insert(id, binding);
        Ok(true)
      })
    })?,
  )?;

  let draw_state = state.clone();
  library.raw_set(
    "draw",
    lua.create_function(move |lua, values: MultiValue| {
      let method = "widget.table.draw";
      let fields = positional_table(lua, method, values, &["id", "x", "y"], &["slice_id"])?;
      let id = parse_id(fields.raw_get("id")?, method)?;
      with_pool(&draw_state, method, |pool| {
        grid_for(pool, id, method).map(|_| ())
      })?;
      draw::enqueue_draw(
        &draw_state,
        method,
        LuaDrawCommand::Table {
          id,
          target: parse_draw_target(&fields, method, &draw_state)?,
          x: widget_scrollbox::coordinate(&fields, method, "x")?,
          y: widget_scrollbox::coordinate(&fields, method, "y")?,
        },
      )
    })?,
  )?;

  for name in ["delete", "get_info", "exists"] {
    let state = state.clone();
    library.raw_set(
      name,
      lua.create_function(move |lua, values: MultiValue| {
        let method = format!("widget.table.{name}");
        let id = parse_id(args::one(&method, "id", values)?, &method)?;
        match name {
          "delete" => with_pool_mut(&state, &method, |pool| {
            pool
              .tables
              .remove(&id)
              .map(|_| Value::Boolean(true))
              .ok_or_else(|| missing_id(&method, id))
          }),
          "exists" => with_pool(&state, &method, |pool| {
            Ok(Value::Boolean(pool.tables.contains_key(&id)))
          }),
          _ => with_pool(&state, &method, |pool| {
            Ok(Value::Table(info(lua, id, grid_for(pool, id, &method)?)?))
          }),
        }
      })?,
    )?;
  }
  for name in ["clear", "count", "list"] {
    let state = state.clone();
    library.raw_set(
      name,
      lua.create_function(move |lua, values: MultiValue| {
        let method = format!("widget.table.{name}");
        args::no_args(&method, values)?;
        match name {
          "clear" => with_pool_mut(&state, &method, |pool| {
            pool.tables.clear();
            Ok(Value::Boolean(true))
          }),
          "count" => with_pool(&state, &method, |pool| {
            Ok(Value::Integer(pool.tables.len() as i64))
          }),
          _ => with_pool(&state, &method, |pool| {
            let result = lua.create_table()?;
            for (index, (&id, binding)) in pool.tables.iter().enumerate() {
              result.raw_set(index + 1, info(lua, id, binding)?)?;
            }
            result.raw_set("n", pool.tables.len())?;
            Ok(Value::Table(result))
          }),
        }
      })?,
    )?;
  }
  readonly::proxy(lua, library)
}

fn grid_for<'a>(
  pool: &'a crate::LuaObjectPool,
  id: u64,
  method: &str,
) -> mlua::Result<&'a LuaTableBinding> {
  pool.tables.get(&id).ok_or_else(|| missing_id(method, id))
}

fn parse_id(value: Value, method: &str) -> mlua::Result<u64> {
  args::string(value, method, "id")?
    .strip_prefix("table_")
    .and_then(|suffix| suffix.parse::<u64>().ok())
    .filter(|id| *id > 0)
    .ok_or_else(|| args::message(method, "invalid table ID"))
}

fn format_id(id: u64) -> String {
  format!("table_{id:03}")
}

fn missing_id(method: &str, id: u64) -> mlua::Error {
  args::coded(
    method,
    args::Code::NotFound,
    format!("table '{}' does not exist", format_id(id)),
  )
}

fn build_grid(
  fields: &Table,
  prior: Option<&LuaTableBinding>,
  clock: Duration,
  method: &str,
) -> mlua::Result<LuaTableBinding> {
  let mut options = prior.map_or_else(TableGridOptions::default, |table| {
    table.grid.options().clone()
  });
  options.auto_wrap = args::optional_bool(fields, method, "auto_wrap", options.auto_wrap)?;
  options.overflow_scroll =
    args::optional_bool(fields, method, "overflow_scroll", options.overflow_scroll)?;
  options.fixed_width = args::optional_bool(fields, method, "fixed_width", options.fixed_width)?;
  options.fixed_height = args::optional_bool(fields, method, "fixed_height", options.fixed_height)?;
  let alignment = fields.raw_get::<Value>("align")?;
  if !alignment.is_nil() {
    options.align = parse_alignment(alignment, method)?;
  }
  for (name, limit) in [
    ("max_width", &mut options.max_width),
    ("max_height", &mut options.max_height),
  ] {
    let value = fields.raw_get::<Value>(name)?;
    if !value.is_nil() {
      *limit = if matches!(value, Value::Table(_)) {
        GridLimit::Indexed(indexed(value, method, name, |value| {
          finite_limit(value, method, name)
        })?)
      } else {
        GridLimit::Uniform(finite_limit(value, method, name)?)
      };
    }
  }
  let content = fields.raw_get::<Value>("content")?;
  let (content, text_bytes) = if let (Value::Nil, Some(prior)) = (&content, prior) {
    (prior.grid.content().to_vec(), prior.text_bytes)
  } else {
    parse_content(content, method)?
  };
  Ok(LuaTableBinding {
    grid: TableGrid::new(content, options),
    started_at: clock,
    text_bytes,
  })
}

fn plain_table(value: Value, method: &str, name: &str) -> mlua::Result<Table> {
  match value {
    Value::Table(table) if table.metatable().is_none() => Ok(table),
    value => Err(args::invalid(
      method,
      name,
      "table without metatable",
      &value,
    )),
  }
}

fn indexed<T>(
  value: Value,
  method: &str,
  name: &str,
  mut parse: impl FnMut(Value) -> mlua::Result<T>,
) -> mlua::Result<BTreeMap<usize, T>> {
  let table = plain_table(value, method, name)?;
  let mut output = BTreeMap::new();
  for pair in table.pairs::<Value, Value>() {
    let (key, value) = pair?;
    let Value::Integer(index) = key else {
      return Err(args::coded(
        method,
        args::Code::ArgRange,
        format!("{name} indices must be integers"),
      ));
    };
    if !(1..=args::MAX_API_TABLE_ENTRIES as i64).contains(&index) {
      return Err(args::coded(
        method,
        args::Code::ArgRange,
        format!("{name} indices must be in 1..=16384"),
      ));
    }
    output.insert(index as usize - 1, parse(value)?);
  }
  Ok(output)
}

fn parse_content(value: Value, method: &str) -> mlua::Result<(Vec<Vec<String>>, usize)> {
  let mut bytes = 0;
  let mut count = 0;
  let rows = indexed(value, method, "content", |row| {
    indexed(row, method, "content row", |value| {
      count += 1;
      if count > args::MAX_API_TABLE_ENTRIES {
        return Err(args::coded(
          method,
          args::Code::Limit,
          "content exceeds 16384 cells",
        ));
      }
      let text = args::dynamic_text(value, method, "content cell")?;
      bytes += text.len();
      if bytes > args::MAX_API_STRING_BYTES {
        return Err(args::coded(
          method,
          args::Code::Limit,
          "table content exceeds 1 MiB",
        ));
      }
      Ok(text)
    })
  })?;
  if rows
    .last_key_value()
    .is_some_and(|(index, _)| *index + 1 != rows.len())
  {
    return Err(args::message(
      method,
      "content must be a dense array of rows",
    ));
  }
  let columns = rows
    .values()
    .filter_map(|row| row.last_key_value().map(|(index, _)| index + 1))
    .max()
    .unwrap_or(0);
  if rows.len().saturating_mul(columns) > args::MAX_API_TABLE_ENTRIES {
    return Err(args::message(method, "table dimensions exceed 16384 cells"));
  }
  let content = rows
    .into_values()
    .map(|row| {
      let mut cells = vec![String::new(); columns];
      for (index, value) in row {
        cells[index] = value;
      }
      cells
    })
    .collect();
  Ok((content, bytes))
}

fn finite_limit(value: Value, method: &str, name: &str) -> mlua::Result<Option<NonZeroU16>> {
  if matches!(value, Value::Number(number) if number == f64::INFINITY) {
    return Ok(None);
  }
  u16::try_from(args::integer(value, method, name)?)
    .ok()
    .and_then(NonZeroU16::new)
    .map(Some)
    .ok_or_else(|| {
      args::coded(
        method,
        args::Code::ArgRange,
        format!("{name} must be in 1..=65535 or positive infinity"),
      )
    })
}

const ALIGNMENTS: [(&str, GridAlign); 8] = [
  ("auto", GridAlign::Auto),
  ("left", GridAlign::Left),
  ("right", GridAlign::Right),
  ("center", GridAlign::Center),
  ("horizontal_center", GridAlign::HorizontalCenter),
  ("top", GridAlign::Top),
  ("vertical_center", GridAlign::VerticalCenter),
  ("bottom", GridAlign::Bottom),
];

fn parse_align(value: Value, method: &str) -> mlua::Result<GridAlign> {
  let name = args::string(value, method, "align")?;
  ALIGNMENTS
    .into_iter()
    .find(|(key, _)| *key == name)
    .map(|(_, align)| align)
    .ok_or_else(|| args::message(method, "invalid alignment constant"))
}

fn parse_alignment(value: Value, method: &str) -> mlua::Result<GridAlignment> {
  let table = plain_table(value, method, "align")?;
  let mut alignment = GridAlignment::default();
  for pair in table.pairs::<Value, Value>() {
    let (key, value) = pair?;
    let key = args::string(key, method, "alignment field")?;
    match key.as_str() {
      "default" => {
        let axes = indexed(value, method, "align.default", |value| {
          parse_align(value, method)
        })?;
        let horizontal = axes.get(&0).copied();
        let vertical = axes.get(&1).copied();
        if axes.len() != 2
          || !matches!(
            horizontal,
            Some(
              GridAlign::Auto
                | GridAlign::Left
                | GridAlign::HorizontalCenter
                | GridAlign::Right
                | GridAlign::Center
            )
          )
          || !matches!(
            vertical,
            Some(
              GridAlign::Auto
                | GridAlign::Top
                | GridAlign::VerticalCenter
                | GridAlign::Bottom
                | GridAlign::Center
            )
          )
        {
          return Err(args::message(
            method,
            "align.default requires horizontal and vertical constants in that order",
          ));
        }
        alignment.default = (horizontal.unwrap(), vertical.unwrap());
      }
      "rows" => {
        alignment.rows = indexed(value, method, "align.rows", |value| {
          parse_align(value, method)
        })?
      }
      "cols" => {
        alignment.cols = indexed(value, method, "align.cols", |value| {
          parse_align(value, method)
        })?
      }
      "cells" => {
        let mut count = 0;
        alignment.cells = indexed(value, method, "align.cells", |value| {
          indexed(value, method, "align.cells row", |value| {
            count += 1;
            if count > args::MAX_API_TABLE_ENTRIES {
              return Err(args::coded(
                method,
                args::Code::Limit,
                "align.cells exceeds 16384 entries",
              ));
            }
            parse_align(value, method)
          })
        })?;
      }
      _ => {
        return Err(args::message(
          method,
          format!("unknown alignment field '{key}'"),
        ));
      }
    }
  }
  Ok(alignment)
}

fn align_name(alignment: GridAlign) -> &'static str {
  ALIGNMENTS
    .into_iter()
    .find(|(_, value)| *value == alignment)
    .unwrap()
    .0
}

fn info(lua: &Lua, id: u64, binding: &LuaTableBinding) -> mlua::Result<Table> {
  let grid = &binding.grid;
  let options = grid.options();
  let result = lua.create_table()?;
  result.raw_set("id", format_id(id))?;
  let content = lua.create_table()?;
  for (index, row) in grid.content().iter().enumerate() {
    content.raw_set(
      index + 1,
      lua.create_sequence_from(row.iter().map(String::as_str))?,
    )?;
  }
  result.raw_set("content", content)?;
  result.raw_set("auto_wrap", options.auto_wrap)?;
  result.raw_set("overflow_scroll", options.overflow_scroll)?;
  result.raw_set("fixed_width", options.fixed_width)?;
  result.raw_set("fixed_height", options.fixed_height)?;
  let align = lua.create_table()?;
  align.raw_set(
    "default",
    lua.create_sequence_from([
      align_name(options.align.default.0),
      align_name(options.align.default.1),
    ])?,
  )?;
  for (name, entries) in [("rows", &options.align.rows), ("cols", &options.align.cols)] {
    if !entries.is_empty() {
      align.raw_set(
        name,
        lua.create_table_from(
          entries
            .iter()
            .map(|(&index, &alignment)| (index + 1, align_name(alignment))),
        )?,
      )?;
    }
  }
  if !options.align.cells.is_empty() {
    let cells = lua.create_table()?;
    for (&row, entries) in &options.align.cells {
      cells.raw_set(
        row + 1,
        lua.create_table_from(
          entries
            .iter()
            .map(|(&index, &alignment)| (index + 1, align_name(alignment))),
        )?,
      )?;
    }
    align.raw_set("cells", cells)?;
  }
  result.raw_set("align", align)?;
  for (name, limit) in [
    ("max_width", &options.max_width),
    ("max_height", &options.max_height),
  ] {
    let number = |limit: Option<NonZeroU16>| {
      limit.map_or(Value::Number(f64::INFINITY), |limit| {
        Value::Integer(i64::from(limit.get()))
      })
    };
    let value = match limit {
      GridLimit::Uniform(limit) => number(*limit),
      GridLimit::Indexed(entries) => Value::Table(
        lua.create_table_from(
          entries
            .iter()
            .map(|(&index, &limit)| (index + 1, number(limit))),
        )?,
      ),
    };
    result.raw_set(name, value)?;
  }
  Ok(result)
}
