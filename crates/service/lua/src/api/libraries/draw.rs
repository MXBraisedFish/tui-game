//! Lua draw library bindings with validated arguments and session-owned host access.

use super::*;

/// Submit the component's configured drawing state to the current canvas frame.
///
/// # Errors
///
/// Propagate Lua allocation, table construction, or function registration errors while installing
/// this library.
pub(super) fn draw(lua: &Lua, state: SharedApiState) -> mlua::Result<Table> {
  let source = lua.create_table()?;
  let text_state = state.clone();
  source.raw_set(
    "text",
    lua.create_function(move |_, values: MultiValue| {
      let method = "draw.text";
      let (target, x, y, params) = parse_draw_text_direct(method, values, &text_state, true)?;
      enqueue_draw(
        &text_state,
        method,
        LuaDrawCommand::Text {
          target,
          x,
          y,
          params,
        },
      )
    })?,
  )?;
  let fill_state = state.clone();
  source.raw_set(
    "fill_rect",
    lua.create_function(move |lua, values: MultiValue| {
      let method = "draw.fill_rect";
      let parsed = args::positional(
        lua,
        method,
        values,
        &["x", "y", "width", "height"],
        &["char", "fg", "bg", "slice_id"],
      )?;
      let x = checked_i32(
        args::integer(parsed.required(0, method, "x")?, method, "x")?,
        method,
        "x",
      )?;
      let y = checked_i32(
        args::integer(parsed.required(1, method, "y")?, method, "y")?,
        method,
        "y",
      )?;
      let width = positive_u16_value(parsed.required(2, method, "width")?, method, "width")?;
      let height = positive_u16_value(parsed.required(3, method, "height")?, method, "height")?;
      let mut target = LuaDrawTarget::Base;
      let mut fill_char = " ".to_owned();
      let mut fg = None;
      let mut bg = None;
      if parsed.has_options() {
        let opts = parsed.options();
        target = parse_draw_target(opts, method, &fill_state)?;
        fill_char = fill_character(opts, method, "char")?;
        fg = parse_color(opts.raw_get::<Value>("fg")?, method, "fg", false)?;
        bg = parse_color(opts.raw_get::<Value>("bg")?, method, "bg", true)?;
      }
      enqueue_draw(
        &fill_state,
        method,
        LuaDrawCommand::FillRect {
          target,
          x,
          y,
          width,
          height,
          fill_char: Some(fill_char),
          fg,
          bg,
        },
      )
    })?,
  )?;
  let stroke_state = state.clone();
  source.raw_set(
    "stroke_rect",
    lua.create_function(move |lua, values: MultiValue| {
      let method = "draw.stroke_rect";
      let parsed = args::positional(
        lua,
        method,
        values,
        &["x", "y", "width", "height"],
        &["fg", "bg", "border_chars", "slice_id"],
      )?;
      let x = checked_i32(
        args::integer(parsed.required(0, method, "x")?, method, "x")?,
        method,
        "x",
      )?;
      let y = checked_i32(
        args::integer(parsed.required(1, method, "y")?, method, "y")?,
        method,
        "y",
      )?;
      let width = positive_u16_value(parsed.required(2, method, "width")?, method, "width")?;
      let height = positive_u16_value(parsed.required(3, method, "height")?, method, "height")?;
      let mut target = LuaDrawTarget::Base;
      let mut border = BorderStyle::Line;
      let mut fg = None;
      let mut bg = None;
      if parsed.has_options() {
        let opts = parsed.options();
        target = parse_draw_target(opts, method, &stroke_state)?;
        border = parse_border(opts.raw_get::<Value>("border_chars")?, method)?;
        fg = parse_color(opts.raw_get::<Value>("fg")?, method, "fg", false)?;
        bg = parse_color(opts.raw_get::<Value>("bg")?, method, "bg", true)?;
      }
      enqueue_draw(
        &stroke_state,
        method,
        LuaDrawCommand::StrokeRect {
          target,
          x,
          y,
          width,
          height,
          border,
          fg,
          bg,
        },
      )
    })?,
  )?;
  let erase_state = state.clone();
  source.raw_set(
    "erase_rect",
    lua.create_function(move |lua, values: MultiValue| {
      let method = "draw.erase_rect";
      let parsed = args::positional(
        lua,
        method,
        values,
        &["x", "y", "width", "height"],
        &["slice_id"],
      )?;
      let x = checked_i32(
        args::integer(parsed.required(0, method, "x")?, method, "x")?,
        method,
        "x",
      )?;
      let y = checked_i32(
        args::integer(parsed.required(1, method, "y")?, method, "y")?,
        method,
        "y",
      )?;
      let width = positive_u16_value(parsed.required(2, method, "width")?, method, "width")?;
      let height = positive_u16_value(parsed.required(3, method, "height")?, method, "height")?;
      let target = if parsed.has_options() {
        parse_draw_target(parsed.options(), method, &erase_state)?
      } else {
        LuaDrawTarget::Base
      };
      enqueue_draw(
        &erase_state,
        method,
        LuaDrawCommand::EraseRect {
          target,
          x,
          y,
          width,
          height,
        },
      )
    })?,
  )?;
  let grid_state = state;
  source.raw_set(
    "grid",
    lua.create_function(move |lua, values: MultiValue| {
      let method = "draw.grid";
      let parsed = args::positional(
        lua,
        method,
        values,
        &["x", "y", "rows"],
        &[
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
          "slice_id",
        ],
      )?;
      let x = checked_i32(
        args::integer(parsed.required(0, method, "x")?, method, "x")?,
        method,
        "x",
      )?;
      let y = checked_i32(
        args::integer(parsed.required(1, method, "y")?, method, "y")?,
        method,
        "y",
      )?;
      let rows_val = parsed.required(2, method, "rows")?;
      let Value::Table(rows_tbl) = rows_val else {
        return Err(args::invalid(method, "rows", "table", &rows_val));
      };
      let rows_tbl = readonly::backing(&rows_tbl)?;

      let mut target = LuaDrawTarget::Base;
      let mut base_style = tg_core_style::TextStyle::default();
      if parsed.has_options() {
        let opts = parsed.options();
        target = parse_draw_target(opts, method, &grid_state)?;
        base_style.foreground = parse_color(opts.raw_get::<Value>("fg")?, method, "fg", false)?;
        base_style.background = parse_color(opts.raw_get::<Value>("bg")?, method, "bg", true)?;
        base_style.bold = args::optional_bool(opts, method, "bold", false)?;
        base_style.italic = args::optional_bool(opts, method, "italic", false)?;
        base_style.underline = args::optional_bool(opts, method, "underline", false)?;
        base_style.strike = args::optional_bool(opts, method, "strike", false)?;
        base_style.blink = args::optional_bool(opts, method, "blink", false)?;
        base_style.reverse = args::optional_bool(opts, method, "reverse", false)?;
        base_style.hidden = args::optional_bool(opts, method, "hidden", false)?;
        base_style.dim = args::optional_bool(opts, method, "dim", false)?;
      }

      let count = rows_tbl.raw_len();
      if count > args::MAX_API_TABLE_ENTRIES {
        return Err(args::coded(
          method,
          args::Code::Limit,
          "draw.grid exceeds 16384 entries",
        ));
      }
      let mut runs = Vec::with_capacity(count);
      let mut total_bytes = 0_usize;
      for idx in 1..=count {
        match rows_tbl.raw_get::<Value>(idx)? {
          Value::String(s) => {
            let text = s.to_str()?.to_owned();
            total_bytes = total_bytes.saturating_add(text.len());
            if total_bytes > args::MAX_API_STRING_BYTES {
              return Err(args::coded(
                method,
                args::Code::Limit,
                "draw text exceeds 1 MiB in one frame",
              ));
            }
            runs.push(crate::LuaGridRun {
              dx: 0,
              dy: (idx - 1) as i32,
              text,
              style: base_style,
            });
          }
          Value::Table(entry) => {
            let entry = readonly::backing(&entry)?;
            let mut dx = 0_i32;
            let mut dy = (idx - 1) as i32;
            let mut style = base_style;
            let text = match entry.raw_get::<Value>(1)? {
              Value::Nil => {
                let mut found_text: Option<String> = None;
                args::visit_options_raw(method, &entry, |bytes, key_str, value| {
                  match bytes {
                    b"x" => dx = checked_i32(args::integer(value, method, "x")?, method, "x")?,
                    b"y" => dy = checked_i32(args::integer(value, method, "y")?, method, "y")?,
                    b"text" => found_text = Some(args::string(value, method, "text")?),
                    b"fg" => style.foreground = parse_color(value, method, "fg", false)?,
                    b"bg" => style.background = parse_color(value, method, "bg", true)?,
                    b"bold" => style.bold = args::boolean(value, method, "bold")?,
                    b"italic" => style.italic = args::boolean(value, method, "italic")?,
                    b"underline" => {
                      style.underline = args::boolean(value, method, "underline")?;
                    }
                    b"strike" => style.strike = args::boolean(value, method, "strike")?,
                    b"blink" => style.blink = args::boolean(value, method, "blink")?,
                    b"reverse" => style.reverse = args::boolean(value, method, "reverse")?,
                    b"hidden" => style.hidden = args::boolean(value, method, "hidden")?,
                    b"dim" => style.dim = args::boolean(value, method, "dim")?,
                    _ => {
                      let name = key_str.to_str()?;
                      return Err(args::coded(
                        method,
                        args::Code::ArgUnknown,
                        format!("unknown grid run field '{name}'"),
                      ));
                    }
                  }
                  Ok(())
                })?;
                found_text
                  .ok_or_else(|| args::message(method, "grid run entry missing required 'text'"))?
              }
              v1 => {
                // Compact tuple form: { dx, dy, text [, fg [, bg [, bold]]] }
                dx = checked_i32(args::integer(v1, method, "x")?, method, "x")?;
                dy = checked_i32(
                  args::integer(entry.raw_get::<Value>(2)?, method, "y")?,
                  method,
                  "y",
                )?;
                let t = args::string(entry.raw_get::<Value>(3)?, method, "text")?;
                if let Some(c) = parse_color(entry.raw_get::<Value>(4)?, method, "fg", false)? {
                  style.foreground = Some(c);
                }
                if let Some(c) = parse_color(entry.raw_get::<Value>(5)?, method, "bg", true)? {
                  style.background = Some(c);
                }
                match entry.raw_get::<Value>(6)? {
                  Value::Nil => {}
                  Value::Boolean(b) => style.bold = b,
                  other => return Err(args::invalid(method, "bold", "boolean", &other)),
                }
                t
              }
            };
            total_bytes = total_bytes.saturating_add(text.len());
            if total_bytes > args::MAX_API_STRING_BYTES {
              return Err(args::coded(
                method,
                args::Code::Limit,
                "draw text exceeds 1 MiB in one frame",
              ));
            }
            runs.push(crate::LuaGridRun {
              dx,
              dy,
              text,
              style,
            });
          }
          other => {
            return Err(args::invalid(method, "rows[]", "string or table", &other));
          }
        }
      }

      enqueue_draw_with_bytes(
        &grid_state,
        method,
        LuaDrawCommand::Grid { target, x, y, runs },
        total_bytes,
      )
    })?,
  )?;
  readonly::proxy(lua, source)
}

pub(super) fn enqueue_draw(
  state: &SharedApiState,
  method: &str,
  command: LuaDrawCommand,
) -> mlua::Result<()> {
  let text_bytes = match &command {
    LuaDrawCommand::Text { params, .. } => params.text.len(),
    LuaDrawCommand::Grid { .. } => unreachable!("grid parsing supplies its validated byte count"),
    LuaDrawCommand::Table { id, .. } => with_pool(state, method, |pool| {
      Ok(pool.tables.get(id).map_or(0, |binding| binding.text_bytes))
    })?,
    LuaDrawCommand::Link { id, .. } => with_pool(state, method, |pool| {
      Ok(
        pool
          .links
          .get(id)
          .map_or(0, |binding| binding.options.text.len()),
      )
    })?,
    _ => 0,
  };
  enqueue_draw_with_bytes(state, method, command, text_bytes)
}

fn enqueue_draw_with_bytes(
  state: &SharedApiState,
  method: &str,
  command: LuaDrawCommand,
  text_bytes: usize,
) -> mlua::Result<()> {
  let mut state = state.borrow_mut();
  if state.draw_command_count >= 4096 {
    state.fatal_api_error = true;
    return Err(args::coded(
      method,
      args::Code::Limit,
      "draw command buffer exceeds 4096 commands",
    ));
  }
  if text_bytes > 0 {
    state.draw_text_bytes = state.draw_text_bytes.saturating_add(text_bytes);
    if state.draw_text_bytes > args::MAX_API_STRING_BYTES {
      state.fatal_api_error = true;
      return Err(args::coded(
        method,
        args::Code::Limit,
        "draw text exceeds 1 MiB in one frame",
      ));
    }
  }
  state.draw_command_count += 1;
  push_host_command(&mut state, LuaHostCommand::Draw(command));
  Ok(())
}

fn checked_i32(value: i64, method: &str, name: &str) -> mlua::Result<i32> {
  i32::try_from(value).map_err(|_| args::message(method, format!("{name} is out of i32 range")))
}

fn fill_character(table: &Table, method: &str, name: &str) -> mlua::Result<String> {
  let text = args::optional_string(table, method, name, Some(" "))?.unwrap();
  let mut chars = text.chars();
  let Some(ch) = chars.next() else {
    return Err(args::message(
      method,
      format!("{name} must contain one display cell"),
    ));
  };
  if chars.next().is_some() || tg_core_unicode::char_width(ch) != 1 {
    return Err(args::message(
      method,
      format!("{name} must contain one display-cell character"),
    ));
  }
  Ok(ch.to_string())
}

fn parse_border(value: Value, method: &str) -> mlua::Result<BorderStyle> {
  if matches!(value, Value::Nil) {
    return Ok(BorderStyle::Line);
  }
  let Value::Table(table) = value else {
    return Err(args::invalid(method, "border_chars", "table", &value));
  };
  let table = readonly::backing(&table)?;
  let get = |name: &str| -> mlua::Result<BorderCharacter> {
    let value = table.get::<Value>(name)?;
    if matches!(value, Value::Nil) {
      return Ok(BorderCharacter::default());
    }
    let text = args::string(value, method, "border_chars")?;
    let mut chars = text.chars();
    let Some(ch) = chars.next() else {
      return Ok(BorderCharacter::default());
    };
    if chars.next().is_some() || tg_core_unicode::char_width(ch) != 1 {
      return Err(args::message(
        method,
        "border characters must occupy one display cell",
      ));
    }
    Ok(BorderCharacter {
      char: Some(ch),
      ..Default::default()
    })
  };
  Ok(BorderStyle::Custom(CustomBorder {
    top: get("top")?,
    left_top: get("top_left")?,
    left: get("left")?,
    left_bottom: get("bottom_left")?,
    bottom: get("bottom")?,
    right_bottom: get("bottom_right")?,
    right: get("right")?,
    right_top: get("top_right")?,
  }))
}
