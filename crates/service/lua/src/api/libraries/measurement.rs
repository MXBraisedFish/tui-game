//! Lua measurement library bindings with validated arguments and session-owned host access.

use super::*;

/// Build and register the Lua measurement API in the supplied VM and host context.
///
/// # Errors
///
/// Propagate Lua allocation, table construction, or function registration errors while installing
/// this library.
pub(super) fn measurement(lua: &Lua, state: SharedApiState) -> mlua::Result<Table> {
  let source = lua.create_table()?;
  for (name, result) in [
    ("get_text_size", 0_u8),
    ("get_text_width", 1_u8),
    ("get_text_height", 2_u8),
  ] {
    let state = state.clone();
    source.raw_set(
      name,
      lua.create_function(move |_, values: MultiValue| {
        let method = match result {
          0 => "measurement.get_text_size",
          1 => "measurement.get_text_width",
          _ => "measurement.get_text_height",
        };
        let (_, _, _, params) = parse_draw_text_direct(method, values, &state, false)?;
        let (width, height) = tg_service_text_layout::measure_draw_text(&params);
        match result {
          0 => Ok(MultiValue::from_vec(vec![
            Value::Integer(width as i64),
            Value::Integer(height as i64),
          ])),
          1 => Ok(MultiValue::from_vec(vec![Value::Integer(width as i64)])),
          _ => Ok(MultiValue::from_vec(vec![Value::Integer(height as i64)])),
        }
      })?,
    )?;
  }
  readonly::proxy(lua, source)
}

/// Build validated draw parameters from the trailing Lua option table.
///
/// # Arguments
///
/// * `lua` - The Lua VM in which values and callbacks are created.
/// * `method` - The script-visible method name included in argument errors.
/// * `values` - The input values in their supplied order.
///
/// # Errors
///
/// Return a Lua argument error for unknown option fields, invalid positions, styles, wrapping, or
/// drawing destinations.
#[allow(dead_code)]
pub(super) fn draw_text_parameters(
  lua: &Lua,
  method: &str,
  values: MultiValue,
) -> mlua::Result<Table> {
  positional_table(
    lua,
    method,
    values,
    &["x", "y", "text"],
    &[
      "fg",
      "bg",
      "horizontal_align",
      "auto_wrap",
      "word_wrap",
      "max_height",
      "max_width",
      "overflow_marker",
      "rich_params",
      "bold",
      "italic",
      "underline",
      "strike",
      "blink",
      "reverse",
      "hidden",
      "dim",
      "parse_mode",
      "slice_id",
    ],
  )
}

/// Parse `draw.text` or `measurement.get_text_*` directly from Lua arguments in a single pass
/// without constructing intermediate Lua tables.
pub(super) fn parse_draw_text_direct(
  method: &str,
  values: MultiValue,
  state: &SharedApiState,
  include_position: bool,
) -> mlua::Result<(LuaDrawTarget, i32, i32, DrawTextParams)> {
  let mut args_vec = values.into_vec();
  let required_names: &[&str] = if include_position {
    &["x", "y", "text"]
  } else {
    &["text"]
  };
  let req = required_names.len();
  if args_vec.len() < req {
    let idx = args_vec.len();
    return Err(args::coded(
      method,
      args::Code::ArgCount,
      format!(
        "missing required parameter '{}' at position {}",
        required_names[idx],
        idx + 1
      ),
    ));
  }
  if args_vec.len() > req + 1 {
    return Err(args::coded(
      method,
      args::Code::ArgCount,
      format!(
        "expected {req} positional argument(s) and at most one trailing options table, got {} arguments",
        args_vec.len()
      ),
    ));
  }

  let opt_table = if args_vec.len() == req + 1 {
    match args_vec.pop().unwrap() {
      Value::Nil => None,
      Value::Table(table) => Some(table),
      other => return Err(args::invalid(method, "options", "table or nil", &other)),
    }
  } else {
    None
  };

  let (raw_x, raw_y, raw_text) = if include_position {
    let text = args_vec.pop().unwrap();
    let y = args_vec.pop().unwrap();
    let x = args_vec.pop().unwrap();
    (Some(x), Some(y), text)
  } else {
    (None, None, args_vec.pop().unwrap())
  };

  let (x_i64, y_i64) = if include_position {
    let xv = raw_x.unwrap();
    if matches!(xv, Value::Nil) {
      return Err(args::invalid(method, "x", "non-nil value", &xv));
    }
    let yv = raw_y.unwrap();
    if matches!(yv, Value::Nil) {
      return Err(args::invalid(method, "y", "non-nil value", &yv));
    }
    (
      args::integer(xv, method, "x")?,
      args::integer(yv, method, "y")?,
    )
  } else {
    (0, 0)
  };

  if matches!(raw_text, Value::Nil) {
    return Err(args::invalid(method, "text", "non-nil value", &raw_text));
  }
  let text = args::dynamic_text(raw_text, method, "text")?;

  let mut target = LuaDrawTarget::Base;
  let mut text_mode = TextMode::Auto;
  let mut line_align = TextAlign::Left;
  let mut wrap_mode = TextWrapMode::Auto;
  let mut word_wrap = true;
  let mut max_width: Option<u16> = None;
  let mut max_height: Option<u16> = None;
  let mut overflow_marker: Option<String> = Some("...".to_owned());
  let mut rich_params: Option<tg_service_rich_text::RichTextParams> = Some(Default::default());
  let mut fg = None;
  let mut bg = None;
  let mut bold = false;
  let mut italic = false;
  let mut underline = false;
  let mut strike = false;
  let mut blink = false;
  let mut reverse = false;
  let mut hidden = false;
  let mut dim = false;

  if let Some(opts) = opt_table {
    args::visit_options_raw(method, &opts, |key, key_str, value| {
      if matches!(value, Value::Nil) {
        // Still validate key is allowed even when value is nil.
        let allowed = if include_position {
          matches!(
            key,
            b"fg"
              | b"bg"
              | b"horizontal_align"
              | b"auto_wrap"
              | b"word_wrap"
              | b"max_height"
              | b"max_width"
              | b"overflow_marker"
              | b"rich_params"
              | b"bold"
              | b"italic"
              | b"underline"
              | b"strike"
              | b"blink"
              | b"reverse"
              | b"hidden"
              | b"dim"
              | b"parse_mode"
              | b"slice_id"
          )
        } else {
          matches!(
            key,
            b"horizontal_align"
              | b"auto_wrap"
              | b"word_wrap"
              | b"max_height"
              | b"max_width"
              | b"overflow_marker"
              | b"rich_params"
              | b"parse_mode"
          )
        };
        if !allowed {
          let name = key_str.to_str()?;
          return Err(args::coded(
            method,
            args::Code::ArgUnknown,
            format!("unknown option '{name}'"),
          ));
        }
        return Ok(());
      }
      match key {
        b"fg" if include_position => fg = parse_color(value, method, "fg", false)?,
        b"bg" if include_position => bg = parse_color(value, method, "bg", true)?,
        b"bold" if include_position => bold = args::boolean(value, method, "bold")?,
        b"italic" if include_position => italic = args::boolean(value, method, "italic")?,
        b"underline" if include_position => underline = args::boolean(value, method, "underline")?,
        b"strike" if include_position => strike = args::boolean(value, method, "strike")?,
        b"blink" if include_position => blink = args::boolean(value, method, "blink")?,
        b"reverse" if include_position => reverse = args::boolean(value, method, "reverse")?,
        b"hidden" if include_position => hidden = args::boolean(value, method, "hidden")?,
        b"dim" if include_position => dim = args::boolean(value, method, "dim")?,
        b"slice_id" if include_position => {
          target = parse_draw_target_value(value, method, state)?;
        }
        b"parse_mode" => {
          let Value::String(s) = value else {
            return Err(args::invalid(method, "parse_mode", "string", &value));
          };
          text_mode = match s.as_bytes().as_ref() {
            b"auto" => TextMode::Auto,
            b"plain_text" => TextMode::Plain,
            b"rich_text" => TextMode::Rich,
            _ => return Err(args::message(method, "invalid parse_mode constant")),
          };
        }
        b"horizontal_align" => {
          let Value::String(s) = value else {
            return Err(args::invalid(method, "horizontal_align", "string", &value));
          };
          line_align = match s.as_bytes().as_ref() {
            b"left" | b"auto" => TextAlign::Left,
            b"horizontal_center" | b"center" => TextAlign::Center,
            b"right" => TextAlign::Right,
            _ => return Err(args::message(method, "invalid horizontal_align constant")),
          };
        }
        b"auto_wrap" => {
          wrap_mode = match value {
            Value::Boolean(true) => TextWrapMode::Auto,
            Value::Boolean(false) => TextWrapMode::Normal,
            other => return Err(args::invalid(method, "auto_wrap", "boolean or nil", &other)),
          };
        }
        b"word_wrap" => word_wrap = args::boolean(value, method, "word_wrap")?,
        b"max_width" => {
          if let Value::Number(n) = value
            && n == f64::INFINITY
          {
            max_width = None;
          } else {
            max_width = Some(positive_u16_value(value, method, "max_width")?);
          }
        }
        b"max_height" => {
          if let Value::Number(n) = value
            && n == f64::INFINITY
          {
            max_height = None;
          } else {
            max_height = Some(positive_u16_value(value, method, "max_height")?);
          }
        }
        b"overflow_marker" => {
          overflow_marker = Some(args::dynamic_text(value, method, "overflow_marker")?);
        }
        b"rich_params" => {
          if matches!(value, Value::Table(_)) {
            rich_params = rich_text_params(value, method)?;
          } else {
            return Err(args::invalid(method, "rich_params", "table", &value));
          }
        }
        _ => {
          let name = key_str.to_str()?;
          return Err(args::coded(
            method,
            args::Code::ArgUnknown,
            format!("unknown option '{name}'"),
          ));
        }
      }
      Ok(())
    })?;
  }

  let parses_rich_text = rich_text_is_active(&text, text_mode);
  if parses_rich_text {
    let needs_user_keys = text.contains("{key:");
    let needs_default_keys = text.contains("{key_default:");
    if needs_user_keys || needs_default_keys {
      let context = &state.borrow().context;
      let params = rich_params.get_or_insert_with(Default::default);
      if needs_user_keys {
        params.key_actions.clone_from(&context.key_actions);
      }
      if needs_default_keys {
        params
          .key_default_actions
          .clone_from(&context.key_default_actions);
      }
    }
  }

  let x_i32 = if include_position {
    i32::try_from(x_i64).map_err(|_| args::message(method, "x is out of i32 range"))?
  } else {
    0
  };
  let y_i32 = if include_position {
    i32::try_from(y_i64).map_err(|_| args::message(method, "y is out of i32 range"))?
  } else {
    0
  };

  Ok((
    target,
    x_i32,
    y_i32,
    DrawTextParams {
      x: x_i64.clamp(0, u16::MAX as i64) as u16,
      y: y_i64.clamp(0, u16::MAX as i64) as u16,
      text,
      text_mode,
      params: rich_params,
      fg,
      bg,
      line_align,
      text_direction: Default::default(),
      wrap_mode,
      non_truncate_word_wrap: word_wrap,
      max_width,
      max_height,
      overflow_marker,
      bold,
      italic,
      underline,
      strike,
      blink,
      reverse,
      hidden,
      dim,
    },
  ))
}

/// Convert required Lua positions and strict options into the internal parameter table.
///
/// # Arguments
///
/// * `lua` - The Lua VM in which values and callbacks are created.
/// * `method` - The script-visible method name included in argument errors.
/// * `values` - The input values in their supplied order.
/// * `required_names` - Required positional parameter names in their call order.
/// * `option_fields` - The complete list of accepted trailing option keys.
///
/// # Errors
///
/// Return a Lua argument error for missing positions or an invalid strict trailing options table.
pub(super) fn positional_table(
  lua: &Lua,
  method: &str,
  values: MultiValue,
  required_names: &[&str],
  option_fields: &[&str],
) -> mlua::Result<Table> {
  let parsed = args::positional(lua, method, values, required_names, option_fields)?;
  let table = lua.create_table()?;
  for (index, name) in required_names.iter().enumerate() {
    table.raw_set(*name, parsed.required(index, method, name)?)?;
  }
  for pair in parsed.options().clone().pairs::<String, Value>() {
    let (name, value) = pair?;
    table.raw_set(name, value)?;
  }
  Ok(table)
}

fn rich_text_is_active(text: &str, mode: tg_service_rich_text::TextMode) -> bool {
  match mode {
    tg_service_rich_text::TextMode::Plain => false,
    tg_service_rich_text::TextMode::Rich => true,
    tg_service_rich_text::TextMode::Auto => text.starts_with("f%"),
  }
}

#[allow(dead_code)]
fn measurement_text_parameters(lua: &Lua, method: &str, values: MultiValue) -> mlua::Result<Table> {
  positional_table(
    lua,
    method,
    values,
    &["text"],
    &[
      "horizontal_align",
      "auto_wrap",
      "word_wrap",
      "max_height",
      "max_width",
      "overflow_marker",
      "rich_params",
      "parse_mode",
    ],
  )
}

/// Validate draw positions, alignment, wrapping, styles, and the destination surface.
///
/// # Arguments
///
/// * `table` - The Lua table to inspect or convert.
/// * `method` - The script-visible method name included in argument errors.
/// * `context` - The state and services needed for the operation.
/// * `include_position` - The include position.
///
/// # Errors
///
/// Return a Lua argument error when a draw parameter has an unsupported type, value, or
/// destination.
#[allow(dead_code)]
pub(super) fn parse_draw_text_params(
  table: &Table,
  method: &str,
  context: &super::LuaApiContext,
  include_position: bool,
) -> mlua::Result<DrawTextParams> {
  let text = args::dynamic_text(args::required(table, method, "text")?, method, "text")?;
  let mode_name = "parse_mode";
  let mode = args::optional_string(table, method, mode_name, Some("auto"))?.unwrap();
  let text_mode = match mode.as_str() {
    "auto" => TextMode::Auto,
    "plain_text" => TextMode::Plain,
    "rich_text" => TextMode::Rich,
    _ => {
      return Err(args::message(
        method,
        format!("invalid {mode_name} constant"),
      ));
    }
  };
  let horizontal = args::optional_string(table, method, "horizontal_align", Some("left"))?.unwrap();
  let line_align = match horizontal.as_str() {
    "left" | "auto" => TextAlign::Left,
    "horizontal_center" | "center" => TextAlign::Center,
    "right" => TextAlign::Right,
    _ => return Err(args::message(method, "invalid horizontal_align constant")),
  };
  let wrap_mode = match table.get::<Value>("auto_wrap")? {
    Value::Nil => TextWrapMode::Auto,
    Value::Boolean(true) => TextWrapMode::Auto,
    Value::Boolean(false) => TextWrapMode::Normal,
    value => return Err(args::invalid(method, "auto_wrap", "boolean or nil", &value)),
  };
  // The renderer represents unlimited dimensions as absent bounds.
  for name in ["max_width", "max_height"] {
    if let Value::Number(value) = table.raw_get::<Value>(name)?
      && value == f64::INFINITY
    {
      table.raw_set(name, Value::Nil)?;
    }
  }
  let max_width = optional_positive_u16(table, method, "max_width")?;
  let max_height = optional_positive_u16(table, method, "max_height")?;
  let mut rich_params = match table.get::<Value>("rich_params")? {
    Value::Nil => Some(Default::default()),
    value @ Value::Table(_) => rich_text_params(value, method)?,
    value => return Err(args::invalid(method, "rich_params", "table", &value)),
  };
  let parses_rich_text = rich_text_is_active(&text, text_mode);
  let needs_user_keys = parses_rich_text && text.contains("{key:");
  let needs_default_keys = parses_rich_text && text.contains("{key_default:");
  if needs_user_keys || needs_default_keys {
    let params = rich_params.get_or_insert_with(Default::default);
    if needs_user_keys {
      params.key_actions.clone_from(&context.key_actions);
    }
    if needs_default_keys {
      params
        .key_default_actions
        .clone_from(&context.key_default_actions);
    }
  }
  let (x, y) = if include_position {
    (
      args::integer(args::required(table, method, "x")?, method, "x")?,
      args::integer(args::required(table, method, "y")?, method, "y")?,
    )
  } else {
    (0, 0)
  };
  Ok(DrawTextParams {
    x: x.clamp(0, u16::MAX as i64) as u16,
    y: y.clamp(0, u16::MAX as i64) as u16,
    text,
    text_mode,
    params: rich_params,
    fg: parse_color(table.get::<Value>("fg")?, method, "fg", false)?,
    bg: parse_color(table.get::<Value>("bg")?, method, "bg", true)?,
    line_align,
    text_direction: Default::default(),
    wrap_mode,
    non_truncate_word_wrap: args::optional_bool(table, method, "word_wrap", true)?,
    max_width,
    max_height,
    overflow_marker: args::optional_dynamic_text(table, method, "overflow_marker", Some("..."))?,
    bold: args::optional_bool(table, method, "bold", false)?,
    italic: args::optional_bool(table, method, "italic", false)?,
    underline: args::optional_bool(table, method, "underline", false)?,
    strike: args::optional_bool(table, method, "strike", false)?,
    blink: args::optional_bool(table, method, "blink", false)?,
    reverse: args::optional_bool(table, method, "reverse", false)?,
    hidden: args::optional_bool(table, method, "hidden", false)?,
    dim: args::optional_bool(table, method, "dim", false)?,
  })
}

/// Validate and convert a Lua color argument into a terminal color.
///
/// # Arguments
///
/// * `value` - The value to store or convert.
/// * `method` - The script-visible method name included in argument errors.
/// * `name` - The name used to identify the object or field.
/// * `background` - The cell background color.
///
/// # Errors
///
/// Return a Lua argument error when the supplied value is not a supported color expression.
pub(super) fn parse_color(
  value: Value,
  method: &str,
  name: &str,
  background: bool,
) -> mlua::Result<Option<TextColor>> {
  if matches!(value, Value::Nil) {
    return Ok(None);
  }
  let Value::String(lua_str) = value else {
    return Err(args::invalid(method, name, "string", &value));
  };
  let bytes = lua_str.as_bytes();
  if bytes.len() > args::MAX_API_STRING_BYTES {
    return Err(args::coded(
      method,
      args::Code::Limit,
      format!("parameter '{name}' exceeds 1 MiB"),
    ));
  }
  match bytes.as_ref() {
    b"none" => return Ok(None),
    b"transparent" => {
      if background {
        return Ok(Some(TextColor::Transparent));
      }
      return Err(args::message(
        method,
        "transparent is only valid for background colors",
      ));
    }
    _ => {}
  }
  let text = lua_str
    .to_str()
    .map_err(|_| args::invalid(method, name, "valid UTF-8 string", &Value::Nil))?;
  parse_text_color(text.as_ref())
    .map(Some)
    .ok_or_else(|| args::message(method, format!("invalid color '{text}'")))
}

/// Read an optional positive terminal-cell dimension that fits in `u16`.
///
/// # Arguments
///
/// * `table` - The Lua table to inspect or convert.
/// * `method` - The script-visible method name included in argument errors.
/// * `name` - The name used to identify the object or field.
///
/// # Errors
///
/// Return a Lua argument error when a supplied dimension is non-integral, non-positive, or
/// exceeds `u16`.
#[allow(dead_code)]
pub(super) fn optional_positive_u16(
  table: &Table,
  method: &str,
  name: &str,
) -> mlua::Result<Option<u16>> {
  let value = args::optional_integer(table, method, name, None)?;
  value
    .map(|value| {
      u16::try_from(value)
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| {
          args::coded(
            method,
            args::Code::ArgRange,
            format!("{name} must be in 1..=65535"),
          )
        })
    })
    .transpose()
}

/// Validate a positive terminal-cell dimension that fits in `u16`.
///
/// # Arguments
///
/// * `table` - The Lua table to inspect or convert.
/// * `method` - The script-visible method name included in argument errors.
/// * `name` - The name used to identify the object or field.
///
/// # Errors
///
/// Return a Lua argument error when the dimension is non-integral, non-positive, or exceeds
/// `u16`.
pub(super) fn positive_u16_value(value: Value, method: &str, name: &str) -> mlua::Result<u16> {
  let value = args::integer(value, method, name)?;
  u16::try_from(value)
    .ok()
    .filter(|value| *value > 0)
    .ok_or_else(|| {
      args::coded(
        method,
        args::Code::ArgRange,
        format!("{name} must be in 1..=65535"),
      )
    })
}

pub(super) fn positive_u16(table: &Table, method: &str, name: &str) -> mlua::Result<u16> {
  positive_u16_value(args::required(table, method, name)?, method, name)
}

/// Resolve an optional Lua drawing destination into a base, slice, or scroll-box target.
///
/// # Arguments
///
/// * `table` - The Lua table to inspect or convert.
/// * `method` - The script-visible method name included in argument errors.
/// * `state` - The state.
///
/// # Errors
///
/// Return a Lua argument error when the target kind or identifier is invalid or does not belong
/// to the session.
pub(super) fn parse_draw_target_value(
  value: Value,
  method: &str,
  state: &SharedApiState,
) -> mlua::Result<LuaDrawTarget> {
  if matches!(value, Value::Nil) {
    return Ok(LuaDrawTarget::Base);
  }
  let slice_id = args::string(value, method, "slice_id")?;
  parse_draw_target_str(&slice_id, method, state)
}

pub(super) fn parse_draw_target(
  table: &Table,
  method: &str,
  state: &SharedApiState,
) -> mlua::Result<LuaDrawTarget> {
  let slice_id = args::optional_string(table, method, "slice_id", Some("base"))?.unwrap();
  parse_draw_target_str(&slice_id, method, state)
}

fn parse_draw_target_str(
  slice_id: &str,
  method: &str,
  state: &SharedApiState,
) -> mlua::Result<LuaDrawTarget> {
  if slice_id == "base" {
    return Ok(LuaDrawTarget::Base);
  }
  if let Some(id) = slice_id
    .strip_prefix("scrollbox_")
    .and_then(|id| id.parse::<u64>().ok())
  {
    return with_pool(state, method, |pool| {
      pool
        .scrollboxes
        .get(&id)
        .filter(|binding| binding.markdown.is_none())
        .map(|binding| LuaDrawTarget::Slice(binding.surface))
        .ok_or_else(|| args::message(method, "unknown scrollbox layer"))
    });
  }
  if let Some(id) = slice_id
    .strip_prefix("markdown_")
    .and_then(|id| id.parse::<u64>().ok())
  {
    return with_pool(state, method, |pool| {
      pool
        .markdowns
        .get(&id)
        .and_then(|binding| pool.scrollboxes.get(&binding.scrollbox))
        .map(|binding| LuaDrawTarget::Slice(binding.surface))
        .ok_or_else(|| args::message(method, "unknown markdown layer"))
    });
  }
  let id = slice::parse_id(slice_id, method, "slice_id")?;
  let objects = state.borrow().objects.upgrade().ok_or_else(|| {
    args::coded(
      method,
      args::Code::Unavailable,
      "session object pool is unavailable",
    )
  })?;
  let objects = objects.borrow();
  let pool = objects.as_ref().ok_or_else(|| {
    args::coded(
      method,
      args::Code::Unavailable,
      "session object pool is unavailable",
    )
  })?;
  if tg_service_widget::SliceService::new().exists(pool.ui(), id) {
    Ok(LuaDrawTarget::Slice(id))
  } else {
    Err(args::coded(
      method,
      args::Code::InvalidHandle,
      format!("unknown or inaccessible slice id '{slice_id}'"),
    ))
  }
}

/// Return the available terminal-cell dimensions of the validated drawing target.
///
/// # Arguments
///
/// * `state` - The state.
/// * `method` - The script-visible method name included in argument errors.
/// * `target` - The object or resource affected by the operation.
///
/// # Errors
///
/// Return a Lua argument error when the requested drawing target cannot be resolved in the
/// session pool.
///
pub(super) fn draw_target_size(
  state: &SharedApiState,
  method: &str,
  target: LuaDrawTarget,
) -> mlua::Result<tg_service_layout::Size> {
  if target == LuaDrawTarget::Base {
    return Ok(state.borrow().context.base_size);
  }
  let LuaDrawTarget::Slice(id) = target else {
    unreachable!();
  };
  let base = state.borrow().context.base_size;
  let objects = state.borrow().objects.upgrade().ok_or_else(|| {
    args::coded(
      method,
      args::Code::Unavailable,
      "session object pool is unavailable",
    )
  })?;
  let objects = objects.borrow();
  let pool = objects.as_ref().ok_or_else(|| {
    args::coded(
      method,
      args::Code::Unavailable,
      "session object pool is unavailable",
    )
  })?;
  if let Some(binding) = pool
    .scrollboxes
    .values()
    .find(|binding| binding.surface == id)
  {
    let content = binding.widget.layout().content;
    return Ok(tg_service_layout::Size {
      width: content.width,
      height: content.height,
    });
  }
  let rect = tg_service_widget::SliceService::new()
    .configured_rect(pool.ui(), id)
    .ok_or_else(|| args::message(method, "unknown or inaccessible slice layer"))?;
  Ok(tg_service_layout::Size {
    width: slice::resolve_length(rect.width, base.width),
    height: slice::resolve_length(rect.height, base.height),
  })
}
