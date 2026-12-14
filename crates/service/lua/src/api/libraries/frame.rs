//! Frame rate configuration and presentation statistics for the calling session.

use super::*;
use crate::frame::TargetFps;

pub(super) fn frame(lua: &Lua, state: SharedApiState) -> mlua::Result<Table> {
  let source = lua.create_table()?;
  for (name, method) in [
    ("set_target_fps", "frame.set_target_fps"),
    ("reset_target_fps", "frame.reset_target_fps"),
    ("get_target_fps", "frame.get_target_fps"),
    ("get_effective_fps_limit", "frame.get_effective_fps_limit"),
    ("get_fps", "frame.get_fps"),
  ] {
    let state = state.clone();
    source.raw_set(
      name,
      lua.create_function(move |_, arguments: MultiValue| {
        let mut api = state.borrow_mut();
        let modifying = matches!(name, "set_target_fps" | "reset_target_fps");
        if api.active.is_none()
          || matches!(api.phase, LuaCallPhase::Loading | LuaCallPhase::Idle)
          || modifying
            && matches!(
              api.phase,
              LuaCallPhase::Effect | LuaCallPhase::SaveGame | LuaCallPhase::SaveBest
            )
        {
          return Err(args::coded(
            method,
            args::Code::Phase,
            "frame rate control is unavailable during this phase",
          ));
        }
        if name == "set_target_fps" {
          if arguments.len() != 1 {
            return Err(args::coded(
              method,
              args::Code::ArgCount,
              "expected exactly one argument",
            ));
          }
          let fps = arguments.into_iter().next().unwrap();
          let target = match fps {
            Value::Integer(fps @ 1..=240) => TargetFps::Limited(fps as u16),
            Value::Number(fps) if fps == f64::INFINITY => TargetFps::Unlimited,
            Value::Number(fps) if fps.is_nan() => {
              return Err(args::coded(
                method,
                args::Code::ArgValue,
                "parameter 'fps' must not be NaN",
              ));
            }
            Value::Integer(_) | Value::Number(f64::NEG_INFINITY) => {
              return Err(args::coded(
                method,
                args::Code::ArgRange,
                "parameter 'fps' must be between 1 and 240 or positive infinity",
              ));
            }
            fps => {
              return Err(args::invalid(
                method,
                "fps",
                "an integer or positive infinity",
                &fps,
              ));
            }
          };
          api.frame_rate.requested = Some(target);
          return Ok(MultiValue::new());
        }
        args::no_args(method, arguments)?;
        let value = match name {
          "reset_target_fps" => {
            api.frame_rate.requested = None;
            Value::Nil
          }
          "get_target_fps" => match api.frame_rate.target() {
            Some(TargetFps::Limited(fps)) => Value::Integer(i64::from(fps)),
            Some(TargetFps::Unlimited) => Value::Number(f64::INFINITY),
            None => Value::Nil,
          },
          "get_effective_fps_limit" => api
            .frame_rate
            .effective_limit()
            .map_or(Value::Number(f64::INFINITY), |fps| {
              Value::Integer(i64::from(fps))
            }),
          _ => Value::Number(api.frame_rate.fps()),
        };
        Ok(if name == "reset_target_fps" {
          MultiValue::new()
        } else {
          MultiValue::from_vec(vec![value])
        })
      })?,
    )?;
  }
  readonly::proxy(lua, source)
}
