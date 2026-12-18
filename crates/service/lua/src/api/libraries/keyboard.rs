//! Game keyboard subscriptions and current action binding queries.

use super::*;

/// Register keyboard subscriptions without changing host or widget input ownership.
///
/// # Errors
///
/// Return a Lua error when allocating the library or validating arguments.
pub(super) fn keyboard(lua: &Lua, state: SharedApiState) -> mlua::Result<Table> {
  let source = lua.create_table()?;
  for (set_name, get_name, actions) in [
    ("set_action_event", "get_action_event", true),
    ("set_key_event", "get_key_event", false),
  ] {
    let setter_state = state.clone();
    let setter = format!("keyboard.{set_name}");
    source.raw_set(
      set_name,
      lua.create_function(move |_, values: MultiValue| {
        require_game(&setter_state.borrow(), &setter)?;
        let enabled = args::boolean(args::one(&setter, "enabled", values)?, &setter, "enabled")?;
        let mut api = setter_state.borrow_mut();
        let current = if actions {
          api.input.actions
        } else {
          api.input.keys
        };
        if current == enabled {
          return Ok(true);
        }
        if !enabled && api.commands.len() >= MAX_HOST_COMMANDS_PER_CALLBACK {
          return Ok(false);
        }
        if actions {
          api.input.actions = enabled;
        } else {
          api.input.keys = enabled;
        }
        if !enabled {
          api.input.close(actions, !actions);
          push_host_command(
            &mut api,
            LuaHostCommand::InputRejected {
              actions,
              keys: !actions,
            },
          );
        }
        Ok(true)
      })?,
    )?;
    let getter_state = state.clone();
    let getter = format!("keyboard.{get_name}");
    source.raw_set(
      get_name,
      lua.create_function(move |_, values: MultiValue| {
        let api = getter_state.borrow();
        require_game(&api, &getter)?;
        args::no_args(&getter, values)?;
        Ok(if actions {
          api.input.actions
        } else {
          api.input.keys
        })
      })?,
    )?;
  }
  for (name, method, detailed) in [
    ("get_action_ids", "keyboard.get_action_ids", false),
    ("get_actions", "keyboard.get_actions", true),
  ] {
    let state = state.clone();
    source.raw_set(
      name,
      lua.create_function(move |lua, values: MultiValue| {
        let api = state.borrow();
        require_game(&api, method)?;
        args::no_args(method, values)?;
        let context = &api.context;
        let mut ids = context.key_default_actions.keys().collect::<Vec<_>>();
        ids.sort_unstable();
        if !detailed {
          return lua.create_sequence_from(ids.into_iter().map(String::as_str));
        }

        let result = lua.create_table_with_capacity(ids.len(), 0)?;
        for (index, id) in ids.into_iter().enumerate() {
          let record = lua.create_table_with_capacity(0, 6)?;
          let default = context.key_default_actions[id].as_slice();
          let effective = context.key_actions.get(id).map_or(default, Vec::as_slice);
          let player = context.keyboard.player.get(id);
          record.raw_set("id", id.as_str())?;
          record.raw_set("keys", key_combinations(lua, effective)?)?;
          record.raw_set("default_keys", key_combinations(lua, default)?)?;
          if let Some(player) = player {
            record.raw_set("player_keys", key_combinations(lua, player)?)?;
          }
          record.raw_set("locked", context.keyboard.locked.contains(id))?;
          record.raw_set("overridden", player.is_some())?;
          result.raw_set(index + 1, record)?;
        }
        Ok(result)
      })?,
    )?;
  }

  for (name, method) in [
    ("get_action_keys", "keyboard.get_action_keys"),
    ("get_player_keys", "keyboard.get_player_keys"),
    ("get_default_keys", "keyboard.get_default_keys"),
  ] {
    let state = state.clone();
    source.raw_set(
      name,
      lua.create_function(move |lua, values: MultiValue| {
        let api = state.borrow();
        require_game(&api, method)?;
        let id = args::string(args::one(method, "id", values)?, method, "id")?;
        let context = &api.context;
        let default = context
          .key_default_actions
          .get(&id)
          .ok_or_else(|| args::coded(method, args::Code::NotFound, "unknown game action ID"))?;
        let keys = match name {
          "get_default_keys" => Some(default),
          "get_player_keys" => context.keyboard.player.get(&id),
          _ => Some(context.key_actions.get(&id).unwrap_or(default)),
        };
        keys.map(|keys| key_combinations(lua, keys)).transpose()
      })?,
    )?;
  }
  readonly::proxy(lua, source)
}

fn key_combinations(lua: &Lua, keys: &[Vec<String>]) -> mlua::Result<Table> {
  let table = lua.create_table_with_capacity(keys.len(), 0)?;
  for (index, combination) in keys.iter().enumerate() {
    table.raw_set(
      index + 1,
      lua.create_sequence_from(combination.iter().map(String::as_str))?,
    )?;
  }
  Ok(table)
}
