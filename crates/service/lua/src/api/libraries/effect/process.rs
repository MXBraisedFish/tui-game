//! Validate cell callback input, partial output, and independent coordinate updates.

use super::super::*;
use crate::LuaEffectRequest;
use tg_core_style::TextStyle;
use tg_service_canvas::{CellEffectCell, CellEffectChange, CellEffectRegion, buffer::CanvasBuffer};

const METHOD: &str = "effect.process";
const FIELDS: &[&str] = &[
  "char",
  "x",
  "y",
  "relative_x",
  "relative_y",
  "fg",
  "bg",
  "bold",
  "italic",
  "underline",
  "strike",
  "blink",
  "reverse",
  "hidden",
  "dim",
];

pub(crate) fn process_buffer(
  lua: &Lua,
  request: &LuaEffectRequest,
  buffer: &mut CanvasBuffer,
  offset: (i32, i32),
) -> mlua::Result<Vec<CellEffectChange>> {
  let region = CellEffectRegion {
    x: request.x.saturating_sub(offset.0),
    y: request.y.saturating_sub(offset.1),
    width: request.effect.width,
    height: request.effect.height,
    include_continuation: request.effect.include_continuation,
  };
  buffer.transform_region_with_sources(region, |original| {
    let x = original.x + offset.0;
    let y = original.y + offset.1;
    let relative_x = i64::from(x) - i64::from(request.x);
    let relative_y = i64::from(y) - i64::from(request.y);
    let input = cell_table(lua, &original, offset)?;
    for (name, value) in [("relative_x", relative_x), ("relative_y", relative_y)] {
      input.raw_set(name, value)?;
    }
    let returned = request.effect.process.call::<Value>(input)?;
    let Value::Table(output) = returned else {
      return Err(args::invalid(METHOD, "return value", "table", &returned));
    };
    let mut position_values = [Value::Nil, Value::Nil, Value::Nil, Value::Nil];
    let mut cell = original.cell;
    let mut characters = Value::Nil;
    let mut foreground = Value::Nil;
    let mut background = Value::Nil;
    args::visit_options(METHOD, &output, FIELDS, |name, value| {
      match name {
        "x" => position_values[0] = value,
        "relative_x" => position_values[1] = value,
        "y" => position_values[2] = value,
        "relative_y" => position_values[3] = value,
        "char" => characters = value,
        "fg" => foreground = value,
        "bg" => background = value,
        _ => {
          let flag = match name {
            "bold" => &mut cell.style.bold,
            "italic" => &mut cell.style.italic,
            "underline" => &mut cell.style.underline,
            "strike" => &mut cell.style.strike,
            "blink" => &mut cell.style.blink,
            "reverse" => &mut cell.style.reverse,
            "hidden" => &mut cell.style.hidden,
            "dim" => &mut cell.style.dim,
            _ => unreachable!("validated effect field"),
          };
          *flag = args::boolean(value, METHOD, name)?;
        }
      }
      Ok(())
    })?;
    let [absolute_x, relative_x_value, absolute_y, relative_y_value] = position_values;
    let new_x = position(
      (absolute_x, relative_x_value),
      ("x", "relative_x"),
      x,
      relative_x,
      request.x,
    )?;
    let new_y = position(
      (absolute_y, relative_y_value),
      ("y", "relative_y"),
      y,
      relative_y,
      request.y,
    )?;

    if !matches!(characters, Value::Nil) {
      let original_is_simple =
        cell.text.is_empty() || matches!(cell.text.as_bytes(), [b' '..=b'~']);
      let unchanged = original_is_simple && has_bytes(&characters, cell.text.as_bytes());
      if !unchanged {
        cell.text = args::string(characters, METHOD, "char")?;
        let mut graphemes = tg_core_unicode::grapheme_columns(&cell.text);
        if !cell.text.is_empty()
          && (cell.text.chars().any(char::is_control)
            || graphemes.next().is_none_or(|(_, width)| width == 0)
            || graphemes.next().is_some())
        {
          return Err(args::message(
            METHOD,
            "char must be empty or contain one visible grapheme",
          ));
        }
      }
    }
    for (name, stored, value, is_background) in [
      ("fg", &mut cell.style.foreground, foreground, false),
      ("bg", &mut cell.style.background, background, true),
    ] {
      if !matches!(value, Value::Nil)
        && !has_bytes(&value, slice::background_name(stored.clone()).as_bytes())
      {
        *stored = parse_color(value, METHOD, name, is_background)?;
      }
    }
    // Transparent unwritten cells must not become opaque simply by passing through a shader.
    let written = original.written || !cell.text.is_empty() || cell.style != TextStyle::default();
    Ok(CellEffectCell {
      x: new_x.saturating_sub(offset.0),
      y: new_y.saturating_sub(offset.1),
      cell,
      written,
      source: original.source,
    })
  })
}

pub(super) fn cell_table(
  lua: &Lua,
  original: &CellEffectCell,
  offset: (i32, i32),
) -> mlua::Result<Table> {
  let result = lua.create_table_with_capacity(0, FIELDS.len())?;
  result.raw_set("char", original.cell.text.as_str())?;
  result.raw_set("x", original.x + offset.0)?;
  result.raw_set("y", original.y + offset.1)?;
  result.raw_set(
    "fg",
    slice::background_name(original.cell.style.foreground.clone()),
  )?;
  result.raw_set(
    "bg",
    slice::background_name(original.cell.style.background.clone()),
  )?;
  for (name, value) in flags(&original.cell.style) {
    result.raw_set(name, value)?;
  }
  Ok(result)
}

fn has_bytes(value: &Value, bytes: &[u8]) -> bool {
  matches!(value, Value::String(text) if text.as_bytes().as_ref() == bytes)
}

fn position(
  values: (Value, Value),
  names: (&str, &str),
  original: i32,
  original_relative: i64,
  origin: i32,
) -> mlua::Result<i32> {
  let (absolute_value, relative_value) = values;
  let (absolute, relative) = names;
  let absolute_value = if matches!(absolute_value, Value::Nil) {
    i64::from(original)
  } else {
    checked_coordinate(absolute_value, absolute)?
  };
  let relative_value = if matches!(relative_value, Value::Nil) {
    original_relative
  } else {
    checked_coordinate(relative_value, relative)?
  };
  let position = if absolute_value != i64::from(original) {
    absolute_value
  } else if relative_value != original_relative {
    i64::from(origin) + relative_value
  } else {
    i64::from(original)
  };
  i32::try_from(position)
    .map_err(|_| args::message(METHOD, format!("resolved {absolute} is out of i32 range")))
}

fn checked_coordinate(value: Value, name: &str) -> mlua::Result<i64> {
  let value = args::integer(value, METHOD, name)?;
  i32::try_from(value).map_err(|_| args::message(METHOD, format!("{name} is out of i32 range")))?;
  Ok(value)
}

fn flags(style: &TextStyle) -> [(&'static str, bool); 8] {
  [
    ("bold", style.bold),
    ("italic", style.italic),
    ("underline", style.underline),
    ("strike", style.strike),
    ("blink", style.blink),
    ("reverse", style.reverse),
    ("hidden", style.hidden),
    ("dim", style.dim),
  ]
}
