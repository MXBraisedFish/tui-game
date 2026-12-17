//! Lua debug library bindings with validated arguments and session-owned host access.

use super::*;

/// Build and register the Lua debug API in the supplied VM and host context.
///
/// # Errors
///
/// Propagate Lua allocation, table construction, or function registration errors while installing
/// this library.
pub(super) fn debug(lua: &Lua, state: SharedApiState) -> mlua::Result<Table> {
  let source = lua.create_table()?;
  for method in [
    "debug.get_memory_used",
    "debug.get_memory_available",
    "debug.get_memory_limit",
    "debug.get_callback_time",
    "debug.get_callback_time_limit",
    "debug.get_callback_instructions",
    "debug.get_callback_instruction_limit",
  ] {
    let name = method.strip_prefix("debug.").unwrap();
    let state = state.clone();
    source.raw_set(
      name,
      lua.create_function(move |lua, args: MultiValue| {
        if !state.borrow().context.debug_enabled {
          ignore_once(&mut state.borrow_mut(), method, "debug mode is disabled");
          return Ok(Value::Nil);
        }
        super::super::debug_host_operation(&state, || {
          args::no_args(method, args)?;
          let api = state.borrow();
          let limit = api.context.memory_limit;
          match name {
            "get_memory_used" => return Ok(Value::Integer(lua.used_memory() as i64)),
            "get_memory_available" => {
              return Ok(Value::Integer(
                limit.saturating_sub(lua.used_memory()) as i64
              ));
            }
            "get_memory_limit" => return Ok(Value::Integer(limit as i64)),
            _ => {}
          }
          let (clock, budget, instructions) = api
            .active
            .as_ref()
            .filter(|_| !matches!(api.phase, LuaCallPhase::Idle | LuaCallPhase::Loading))
            .ok_or_else(|| {
              args::coded(method, args::Code::Phase, "an active callback is required")
            })?;
          Ok(match name {
            "get_callback_time" => Value::Number(clock.charged_elapsed().as_secs_f64() * 1000.),
            "get_callback_time_limit" => Value::Number(budget.hard_duration.as_secs_f64() * 1000.),
            "get_callback_instructions" => Value::Integer(instructions.get() as i64),
            _ => Value::Integer(budget.max_instructions as i64),
          })
        })
      })?,
    )?;
  }
  source.raw_set(
    "VERSION",
    format!(
      "Lua {} / TUI GAME API {}",
      crate::LUA_RELEASE,
      tg_core_version::HOST_API_RELEASE
    ),
  )?;
  for (name, value) in [
    ("TRACE", "trace"),
    ("DEBUG", "debug"),
    ("INFO", "info"),
    ("WARN", "warn"),
    ("ERROR", "error"),
    ("FATAL", "fatal"),
  ] {
    source.raw_set(name, value)?;
  }
  for (name, level) in [
    ("print", None),
    ("info", Some("info")),
    ("warn", Some("warn")),
    ("error", Some("error")),
  ] {
    let state = state.clone();
    source.raw_set(
      name,
      lua.create_function(move |_, values: MultiValue| {
        let method = match name {
          "print" => "debug.print",
          "info" => "debug.info",
          "warn" => "debug.warn",
          _ => "debug.error",
        };
        if !state.borrow().context.debug_enabled {
          ignore_once(&mut state.borrow_mut(), method, "debug mode is disabled");
          return Ok(());
        }
        super::super::debug_host_operation(&state, || {
          let (value, options) = debug_arguments(method, "message", values, name == "print")?;
          if matches!(value, Value::Nil) {
            return Err(args::invalid(method, "message", "non-nil value", &value));
          }
          let message = log_text(value, method, "message")?;
          let mut title = None;
          let mut show_time = name != "print";
          let mut show_session_type = name != "print";
          let mut level = level.map(str::to_owned);
          if let Some(options) = options {
            args::visit_options(
              method,
              &options,
              &["title", "level", "show_time", "show_session_type"],
              |name, value| {
                match name {
                  "title" => title = Some(log_text(value, method, name)?),
                  "show_time" => show_time = args::boolean(value, method, name)?,
                  "show_session_type" => show_session_type = args::boolean(value, method, name)?,
                  "level" => {
                    let Value::String(string) = &value else {
                      return Err(args::invalid(method, name, "string", &value));
                    };
                    let text = string.to_str()?;
                    let supplied = if text.len() <= 5 {
                      text.to_ascii_lowercase()
                    } else {
                      String::new()
                    };
                    if !matches!(
                      supplied.as_str(),
                      "trace" | "debug" | "info" | "warn" | "error" | "fatal"
                    ) {
                      return Err(args::message(
                        method,
                        "level must be trace, debug, info, warn, error, or fatal",
                      ));
                    }
                    level = Some(supplied);
                  }
                  _ => unreachable!("only validated debug log fields are visited"),
                }
                Ok(())
              },
            )?;
          }
          enqueue_debug_print(
            &mut state.borrow_mut(),
            message,
            title,
            show_time,
            level,
            show_session_type,
          );
          Ok(())
        })
      })?,
    )?;
  }

  for (name, method, set) in [
    (
      "get_protected_call_accounting",
      "debug.get_protected_call_accounting",
      false,
    ),
    (
      "set_protected_call_accounting",
      "debug.set_protected_call_accounting",
      true,
    ),
  ] {
    let state = state.clone();
    source.raw_set(
      name,
      lua.create_function(move |_, values: MultiValue| {
        if !state.borrow().context.debug_enabled {
          return Err(args::coded(
            method,
            args::Code::Permission,
            "debug mode is disabled",
          ));
        }
        super::super::debug_host_operation(&state, || {
          if set {
            let enabled = args::boolean(args::one(method, "enabled", values)?, method, "enabled")?;
            state.borrow_mut().protected_call_accounting = enabled;
            Ok(true)
          } else {
            args::no_args(method, values)?;
            Ok(state.borrow().protected_call_accounting)
          }
        })
      })?,
    )?;
  }

  let assert_state = state.clone();
  source.raw_set(
    "assert",
    lua.create_function(move |_, values: MultiValue| {
      let exempt = protected_wrapper_exempt(&assert_state);
      protected_host_operation(&assert_state, exempt, || {
        let method = "debug.assert";
        let (value, options) = debug_arguments(method, "value", values, true)?;
        let mut message = None;
        if let Some(options) = options {
          args::visit_options(method, &options, &["message"], |_, candidate| {
            message = Some(candidate);
            Ok(())
          })?;
        }
        if matches!(value, Value::Nil | Value::Boolean(false)) {
          Err(mlua::Error::RuntimeError(
            message
              .map(|value| args::dynamic_text(value, method, "message"))
              .transpose()?
              .unwrap_or_else(|| "assertion failed".to_string()),
          ))
        } else {
          Ok(value)
        }
      })
    })?,
  )?;
  source.raw_set("pcall", protected(lua, false, state.clone())?)?;
  source.raw_set("xpcall", protected(lua, true, state)?)?;
  readonly::proxy(lua, source)
}

fn debug_arguments(
  method: &str,
  name: &str,
  mut values: MultiValue,
  with_options: bool,
) -> mlua::Result<(Value, Option<Table>)> {
  let count = values.len();
  let value = values.pop_front().ok_or_else(|| {
    args::coded(
      method,
      args::Code::ArgCount,
      format!("missing required parameter '{name}' at position 1"),
    )
  })?;
  if !with_options && count > 1 {
    return Err(args::coded(
      method,
      args::Code::ArgCount,
      format!("expected 1 argument(s), got {count}"),
    ));
  }
  if count > 2 {
    return Err(args::coded(
      method,
      args::Code::ArgCount,
      format!(
        "expected 1 positional argument(s) and at most one trailing options table, got {count} arguments"
      ),
    ));
  }
  let table = match values.pop_front() {
    None | Some(Value::Nil) => None,
    Some(Value::Table(table)) => Some(table),
    Some(value) => return Err(args::invalid(method, "options", "table or nil", &value)),
  };
  Ok((value, table))
}

fn log_text(value: Value, method: &str, name: &str) -> mlua::Result<String> {
  const MAX_LOG_FIELD: usize = 4096;
  let Value::String(string) = &value else {
    return args::dynamic_text(value, method, name);
  };
  let text = string.to_str().map_err(|_| {
    args::invalid(
      method,
      name,
      "value convertible to a valid UTF-8 string",
      &value,
    )
  })?;
  if text.len() > 1024 * 1024 {
    return Err(args::coded(
      method,
      args::Code::Limit,
      format!("parameter '{name}' exceeds 1 MiB"),
    ));
  }
  let mut end = text.len().min(MAX_LOG_FIELD);
  while !text.is_char_boundary(end) {
    end -= 1;
  }
  Ok(text[..end].to_owned())
}

fn protected_wrapper_exempt(state: &SharedApiState) -> bool {
  let state = state.borrow();
  state.context.debug_enabled && !state.protected_call_accounting
}

fn protected_host_operation<T>(
  state: &SharedApiState,
  exempt: bool,
  operation: impl FnOnce() -> T,
) -> T {
  if exempt {
    super::super::debug_host_operation(state, operation)
  } else {
    operation()
  }
}

fn protected(lua: &Lua, extended: bool, state: SharedApiState) -> mlua::Result<Function> {
  lua.create_function(move |lua, values: MultiValue| {
    let method = if extended {
      "debug.xpcall"
    } else {
      "debug.pcall"
    };
    let required = if extended {
      &["func", "error_callback"][..]
    } else {
      &["func"][..]
    };
    let exempt = protected_wrapper_exempt(&state);
    let (function, error_callback, call_values) = protected_host_operation(&state, exempt, || {
      let values = args::variadic(method, values, required)?;
      let value = values[0].clone();
      let Value::Function(function) = value else {
        return Err(args::invalid(method, "func", "function", &value));
      };
      let error_callback = if extended {
        let value = values[1].clone();
        let Value::Function(function) = value else {
          return Err(args::invalid(method, "error_callback", "function", &value));
        };
        Some(function)
      } else {
        None
      };
      let call_values = values.into_iter().skip(required.len()).collect::<Vec<_>>();
      Ok::<_, mlua::Error>((function, error_callback, call_values))
    })?;
    match function.call::<MultiValue>(MultiValue::from_vec(call_values)) {
      Ok(mut result) => protected_host_operation(&state, exempt, || {
        if state.borrow().fatal_budget_exceeded || state.borrow().fatal_api_error {
          return Err(mlua::Error::RuntimeError(
            "fatal Lua API resource limit exceeded".to_string(),
          ));
        }
        result.push_front(Value::Boolean(true));
        Ok(result)
      }),
      Err(error) => {
        let mut error_value = protected_host_operation(&state, exempt, || {
          if state.borrow().fatal_budget_exceeded
            || state.borrow().fatal_api_error
            || is_memory_error(&error)
          {
            return Err(error);
          }
          let mut cause = &error;
          while let mlua::Error::CallbackError { cause: inner, .. } = cause {
            cause = inner;
          }
          let message = match cause {
            mlua::Error::RuntimeError(message) if message.contains(": [E_") => message.clone(),
            _ => error.to_string(),
          };
          Ok(Value::String(lua.create_string(message)?))
        })?;
        if let Some(handler) = error_callback {
          error_value = handler.call(error_value)?;
        }
        protected_host_operation(&state, exempt, || {
          if state.borrow().fatal_budget_exceeded || state.borrow().fatal_api_error {
            return Err(mlua::Error::RuntimeError(
              "fatal Lua API resource limit exceeded".to_string(),
            ));
          }
          Ok(MultiValue::from_vec(vec![
            Value::Boolean(false),
            error_value,
          ]))
        })
      }
    }
  })
}

fn is_memory_error(error: &mlua::Error) -> bool {
  match error {
    mlua::Error::MemoryError(_) => true,
    mlua::Error::BadArgument { cause, .. } | mlua::Error::CallbackError { cause, .. } => {
      is_memory_error(cause)
    }
    _ => false,
  }
}
