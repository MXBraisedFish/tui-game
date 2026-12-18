//! Validate cell callback input, partial output, and independent coordinate updates.

use std::collections::HashMap;
use std::fmt::Write as _;

use super::super::*;
use crate::LuaEffectRequest;
use mlua::LuaString;
use tg_core_style::{TerminalColor, TextStyle};
use tg_service_canvas::{CellEffectCell, CellEffectChange, CellEffectRegion, buffer::CanvasBuffer};

const METHOD: &str = "effect.process";
const FIELD_COUNT: usize = 15;
const MAX_RGB_CACHE_ENTRIES: usize = 256;

struct EffectKeys {
  char_key: LuaString,
  x: LuaString,
  y: LuaString,
  relative_x: LuaString,
  relative_y: LuaString,
  fg: LuaString,
  bg: LuaString,
  bold: LuaString,
  italic: LuaString,
  underline: LuaString,
  strike: LuaString,
  blink: LuaString,
  reverse: LuaString,
  hidden: LuaString,
  dim: LuaString,
}

impl EffectKeys {
  fn new(lua: &Lua) -> mlua::Result<Self> {
    Ok(Self {
      char_key: lua.create_string("char")?,
      x: lua.create_string("x")?,
      y: lua.create_string("y")?,
      relative_x: lua.create_string("relative_x")?,
      relative_y: lua.create_string("relative_y")?,
      fg: lua.create_string("fg")?,
      bg: lua.create_string("bg")?,
      bold: lua.create_string("bold")?,
      italic: lua.create_string("italic")?,
      underline: lua.create_string("underline")?,
      strike: lua.create_string("strike")?,
      blink: lua.create_string("blink")?,
      reverse: lua.create_string("reverse")?,
      hidden: lua.create_string("hidden")?,
      dim: lua.create_string("dim")?,
    })
  }
}

struct EffectCache {
  keys: EffectKeys,
  named_colors: [Option<LuaString>; 18],
  rgb_colors: HashMap<(u8, u8, u8), LuaString>,
  ascii_chars: [Option<LuaString>; 129],
  last_fg_parse: Option<(Vec<u8>, Option<TextColor>)>,
  last_bg_parse: Option<(Vec<u8>, Option<TextColor>)>,
}

impl EffectCache {
  fn new(lua: &Lua) -> mlua::Result<Self> {
    Ok(Self {
      keys: EffectKeys::new(lua)?,
      named_colors: std::array::from_fn(|_| None),
      rgb_colors: HashMap::new(),
      ascii_chars: std::array::from_fn(|_| None),
      last_fg_parse: None,
      last_bg_parse: None,
    })
  }

  fn lua_color(&mut self, lua: &Lua, color: &Option<TextColor>) -> mlua::Result<LuaString> {
    if let Some((slot, name)) = named_color_slot(color) {
      if let Some(existing) = &self.named_colors[slot] {
        return Ok(existing.clone());
      }
      let created = lua.create_string(name)?;
      self.named_colors[slot] = Some(created.clone());
      return Ok(created);
    }
    let Some(TextColor::Rgb { r, g, b } | TextColor::ForceRgb { r, g, b }) = color else {
      unreachable!("all non-RGB colors map to named slots");
    };
    let rgb = (*r, *g, *b);
    if let Some(existing) = self.rgb_colors.get(&rgb) {
      return Ok(existing.clone());
    }
    let mut text = String::with_capacity(18);
    let _ = write!(&mut text, "rgb({},{},{})", rgb.0, rgb.1, rgb.2);
    let created = lua.create_string(text.as_str())?;
    if self.rgb_colors.len() < MAX_RGB_CACHE_ENTRIES {
      self.rgb_colors.insert(rgb, created.clone());
    }
    Ok(created)
  }

  fn set_char(&mut self, lua: &Lua, table: &Table, text: &str) -> mlua::Result<()> {
    let slot = match text.as_bytes() {
      [] => Some(0usize),
      [byte] if *byte < 128 => Some(usize::from(*byte) + 1),
      _ => None,
    };
    if let Some(slot) = slot {
      if self.ascii_chars[slot].is_none() {
        self.ascii_chars[slot] = Some(lua.create_string(text)?);
      }
      let cached = self.ascii_chars[slot].as_ref().expect("cached ascii char");
      return table.raw_set(&self.keys.char_key, cached);
    }
    table.raw_set(&self.keys.char_key, text)
  }

  fn parse_cached_color(
    &mut self,
    value: Value,
    name: &str,
    is_background: bool,
  ) -> mlua::Result<Option<TextColor>> {
    let cache = if is_background {
      &mut self.last_bg_parse
    } else {
      &mut self.last_fg_parse
    };
    if let Value::String(text) = &value {
      let bytes = text.as_bytes();
      if let Some((cached_bytes, cached_color)) = cache
        && cached_bytes.as_slice() == bytes.as_ref()
      {
        return Ok(cached_color.clone());
      }
      let raw = bytes.as_ref().to_vec();
      drop(bytes);
      let parsed = parse_color(value, METHOD, name, is_background)?;
      *cache = Some((raw, parsed.clone()));
      return Ok(parsed);
    }
    parse_color(value, METHOD, name, is_background)
  }
}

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
  let mut cache = EffectCache::new(lua)?;
  buffer.transform_region_with_sources(region, |original| {
    let x = original.x + offset.0;
    let y = original.y + offset.1;
    let relative_x = i64::from(x) - i64::from(request.x);
    let relative_y = i64::from(y) - i64::from(request.y);
    let input = build_input_table(lua, &mut cache, &original, x, y, relative_x, relative_y)?;
    let returned = request.effect.process.call::<Value>(input)?;
    let Value::Table(output) = returned else {
      return Err(args::invalid(METHOD, "return value", "table", &returned));
    };

    let mut cell = original.cell;
    let mut position_values = [Value::Nil, Value::Nil, Value::Nil, Value::Nil];
    let mut characters = Value::Nil;
    let mut foreground = Value::Nil;
    let mut background = Value::Nil;
    let mut touched_any = false;
    let mut touched_x = false;
    let mut touched_y = false;

    visit_effect_output(&output, |field, value| {
      touched_any = true;
      match field {
        OutputField::X => {
          position_values[0] = value;
          touched_x = true;
        }
        OutputField::RelativeX => {
          position_values[1] = value;
          touched_x = true;
        }
        OutputField::Y => {
          position_values[2] = value;
          touched_y = true;
        }
        OutputField::RelativeY => {
          position_values[3] = value;
          touched_y = true;
        }
        OutputField::Char => characters = value,
        OutputField::Fg => foreground = value,
        OutputField::Bg => background = value,
        OutputField::Bold => cell.style.bold = args::boolean(value, METHOD, "bold")?,
        OutputField::Italic => cell.style.italic = args::boolean(value, METHOD, "italic")?,
        OutputField::Underline => {
          cell.style.underline = args::boolean(value, METHOD, "underline")?;
        }
        OutputField::Strike => cell.style.strike = args::boolean(value, METHOD, "strike")?,
        OutputField::Blink => cell.style.blink = args::boolean(value, METHOD, "blink")?,
        OutputField::Reverse => cell.style.reverse = args::boolean(value, METHOD, "reverse")?,
        OutputField::Hidden => cell.style.hidden = args::boolean(value, METHOD, "hidden")?,
        OutputField::Dim => cell.style.dim = args::boolean(value, METHOD, "dim")?,
      }
      Ok(())
    })?;

    let (new_x, new_y) = if touched_any {
      let [absolute_x, relative_x_value, absolute_y, relative_y_value] = position_values;
      let new_x = if touched_x {
        position(
          (absolute_x, relative_x_value),
          ("x", "relative_x"),
          x,
          relative_x,
          request.x,
        )?
      } else {
        x
      };
      let new_y = if touched_y {
        position(
          (absolute_y, relative_y_value),
          ("y", "relative_y"),
          y,
          relative_y,
          request.y,
        )?
      } else {
        y
      };

      if !matches!(characters, Value::Nil) {
        let original_is_simple =
          cell.text.is_empty() || matches!(cell.text.as_bytes(), [b' '..=b'~']);
        let unchanged = original_is_simple && has_bytes(&characters, cell.text.as_bytes());
        if !unchanged {
          cell.text = args::string(characters, METHOD, "char")?.into();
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
      if !matches!(foreground, Value::Nil)
        && !matches_stored_color(&foreground, &cell.style.foreground)
      {
        cell.style.foreground = cache.parse_cached_color(foreground, "fg", false)?;
      }
      if !matches!(background, Value::Nil)
        && !matches_stored_color(&background, &cell.style.background)
      {
        cell.style.background = cache.parse_cached_color(background, "bg", true)?;
      }
      (new_x, new_y)
    } else {
      (x, y)
    };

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

#[derive(Clone, Copy)]
enum OutputField {
  Char,
  X,
  Y,
  RelativeX,
  RelativeY,
  Fg,
  Bg,
  Bold,
  Italic,
  Underline,
  Strike,
  Blink,
  Reverse,
  Hidden,
  Dim,
}

fn visit_effect_output(
  output: &Table,
  mut visit: impl FnMut(OutputField, Value) -> mlua::Result<()>,
) -> mlua::Result<()> {
  if output.metatable().is_some() {
    return Err(args::message(
      METHOD,
      "options table must not have a metatable",
    ));
  }
  let mut count = 0_usize;
  output.for_each::<Value, Value>(|key, value| {
    count = count.saturating_add(1);
    if count > args::MAX_API_TABLE_ENTRIES {
      return Err(args::message(METHOD, "options table exceeds 16384 entries"));
    }
    let Value::String(key) = key else {
      return Err(args::message(METHOD, "option names must be strings"));
    };
    let field = match key.as_bytes().as_ref() {
      b"char" => OutputField::Char,
      b"x" => OutputField::X,
      b"y" => OutputField::Y,
      b"relative_x" => OutputField::RelativeX,
      b"relative_y" => OutputField::RelativeY,
      b"fg" => OutputField::Fg,
      b"bg" => OutputField::Bg,
      b"bold" => OutputField::Bold,
      b"italic" => OutputField::Italic,
      b"underline" => OutputField::Underline,
      b"strike" => OutputField::Strike,
      b"blink" => OutputField::Blink,
      b"reverse" => OutputField::Reverse,
      b"hidden" => OutputField::Hidden,
      b"dim" => OutputField::Dim,
      _ => {
        let key = key.to_str()?;
        return Err(args::coded(
          METHOD,
          args::Code::ArgUnknown,
          format!("unknown option '{key}'"),
        ));
      }
    };
    visit(field, value)
  })
}

#[allow(clippy::too_many_arguments)]
fn build_input_table(
  lua: &Lua,
  cache: &mut EffectCache,
  original: &CellEffectCell,
  x: i32,
  y: i32,
  relative_x: i64,
  relative_y: i64,
) -> mlua::Result<Table> {
  let result = lua.create_table_with_capacity(0, FIELD_COUNT)?;
  cache.set_char(lua, &result, original.cell.text.as_str())?;
  let fg = cache.lua_color(lua, &original.cell.style.foreground)?;
  let bg = cache.lua_color(lua, &original.cell.style.background)?;
  let keys = &cache.keys;
  let style = &original.cell.style;
  result.raw_set(&keys.x, x)?;
  result.raw_set(&keys.y, y)?;
  result.raw_set(&keys.fg, fg)?;
  result.raw_set(&keys.bg, bg)?;
  result.raw_set(&keys.bold, style.bold)?;
  result.raw_set(&keys.italic, style.italic)?;
  result.raw_set(&keys.underline, style.underline)?;
  result.raw_set(&keys.strike, style.strike)?;
  result.raw_set(&keys.blink, style.blink)?;
  result.raw_set(&keys.reverse, style.reverse)?;
  result.raw_set(&keys.hidden, style.hidden)?;
  result.raw_set(&keys.dim, style.dim)?;
  result.raw_set(&keys.relative_x, relative_x)?;
  result.raw_set(&keys.relative_y, relative_y)?;
  Ok(result)
}

pub(super) fn cell_table(
  lua: &Lua,
  original: &CellEffectCell,
  offset: (i32, i32),
) -> mlua::Result<Table> {
  let result = lua.create_table_with_capacity(0, FIELD_COUNT)?;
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

fn named_color_slot(color: &Option<TextColor>) -> Option<(usize, &'static str)> {
  match color {
    None => Some((0, "none")),
    Some(TextColor::Transparent) => Some((1, "transparent")),
    Some(TextColor::Rgb { .. } | TextColor::ForceRgb { .. }) => None,
    Some(TextColor::Terminal(terminal)) => Some(match terminal {
      TerminalColor::Black => (2, "black"),
      TerminalColor::Red => (3, "red"),
      TerminalColor::Green => (4, "green"),
      TerminalColor::Yellow => (5, "yellow"),
      TerminalColor::Blue => (6, "blue"),
      TerminalColor::Magenta => (7, "magenta"),
      TerminalColor::Cyan => (8, "cyan"),
      TerminalColor::BrightBlack => (9, "gray"),
      TerminalColor::White => (10, "bright_gray"),
      TerminalColor::BrightRed => (11, "bright_red"),
      TerminalColor::BrightGreen => (12, "bright_green"),
      TerminalColor::BrightYellow => (13, "bright_yellow"),
      TerminalColor::BrightBlue => (14, "bright_blue"),
      TerminalColor::BrightMagenta => (15, "bright_magenta"),
      TerminalColor::BrightCyan => (16, "bright_cyan"),
      TerminalColor::BrightWhite => (17, "white"),
    }),
  }
}

fn matches_stored_color(value: &Value, stored: &Option<TextColor>) -> bool {
  let Value::String(text) = value else {
    return false;
  };
  let bytes = text.as_bytes();
  if let Some((_, name)) = named_color_slot(stored) {
    return bytes.as_ref() == name.as_bytes();
  }
  let Some(TextColor::Rgb { r, g, b } | TextColor::ForceRgb { r, g, b }) = stored else {
    return false;
  };
  let mut expected = [0u8; 20];
  let len = format_rgb_bytes(*r, *g, *b, &mut expected);
  bytes.as_ref() == &expected[..len]
}

fn format_rgb_bytes(r: u8, g: u8, b: u8, out: &mut [u8; 20]) -> usize {
  let mut pos = 0;
  for &byte in b"rgb(" {
    out[pos] = byte;
    pos += 1;
  }
  pos += write_u8_ascii(r, &mut out[pos..]);
  out[pos] = b',';
  pos += 1;
  pos += write_u8_ascii(g, &mut out[pos..]);
  out[pos] = b',';
  pos += 1;
  pos += write_u8_ascii(b, &mut out[pos..]);
  out[pos] = b')';
  pos += 1;
  pos
}

fn write_u8_ascii(value: u8, out: &mut [u8]) -> usize {
  if value >= 100 {
    out[0] = b'0' + (value / 100);
    out[1] = b'0' + ((value / 10) % 10);
    out[2] = b'0' + (value % 10);
    3
  } else if value >= 10 {
    out[0] = b'0' + (value / 10);
    out[1] = b'0' + (value % 10);
    2
  } else {
    out[0] = b'0' + value;
    1
  }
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
