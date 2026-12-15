-- Lua Language Server plugin for TUI GAME:
-- 1. `ResolveRequire`: mirrors `crates/core/sandbox_path/src/lib.rs` and `loader.rs`
--    so `loader.require` and `loader.dofile` resolve optional `.lua`, `./`, and `\` under `scripts/`.
-- 2. `OnSetText`: injects virtual LuaCATS `---@param` annotations for official lifecycle callbacks
--    (`Init(ctx)`, `HandleEvent(event)`, `Update(dt)`, `UpdateFrame(dt, alpha)`) so callback
--    parameters provide full field completion, hover documentation, and type checking automatically.

local furi = require 'file-uri'
local files = require 'files'

local MAX_VIRTUAL_PATH_BYTES = 8192

local RESERVED_WINDOWS_NAMES = {
  CON = true,
  PRN = true,
  AUX = true,
  NUL = true,
}

local LIFECYCLE_PARAM_TYPES_GAME = {
  Init = { 'tg.InitContext' },
  HandleEvent = { 'tg.Event' },
  Update = { 'number' },
  UpdateFrame = { 'number', 'number' },
}

local LIFECYCLE_PARAM_TYPES_SCREENSAVER = {
  Init = { 'tg.ScreensaverInitContext' },
  HandleEvent = { 'tg.ScreensaverEvent' },
  Update = { 'number' },
  UpdateFrame = { 'number', 'number' },
}

--- Inspect ancestor `package.json` from a Lua file URI to detect `"type": "screensaver"`.
local function detect_package_type_for_uri(uri)
  if type(uri) ~= 'string' or #uri == 0 then
    return nil
  end
  local ok, file_path = pcall(furi.decode, uri)
  if not ok or type(file_path) ~= 'string' or #file_path == 0 then
    return nil
  end

  local sep = file_path:find('\\', 1, true) and '\\' or '/'
  local dir = file_path:match('^(.*)[/\\][^/\\]+$')
  for _ = 1, 8 do
    if not dir or #dir == 0 then
      break
    end
    local manifest_path = dir .. sep .. 'package.json'
    local f = io.open(manifest_path, 'r')
    if f then
      local content = f:read('*a')
      f:close()
      if type(content) == 'string' and content:find('"package"%s*:%s*"tui game"') then
        local pkg_type = content:match('"type"%s*:%s*"([a-z_]+)"')
        return pkg_type
      end
      return nil
    end
    local parent = dir:match('^(.*)[/\\][^/\\]+$')
    if parent == dir then
      break
    end
    dir = parent
  end
  return nil
end

local function is_valid_portable_segment(segment)
  if segment:find('[<>:"|%?%*]') then
    return false
  end
  local last_char = segment:sub(-1)
  if last_char == ' ' or last_char == '.' then
    return false
  end
  local stem = (segment:match('^([^%.]+)') or segment):upper()
  if RESERVED_WINDOWS_NAMES[stem] then
    return false
  end
  if #stem == 4 then
    local prefix = stem:sub(1, 3)
    local digit = stem:sub(4, 4)
    if (prefix == 'COM' or prefix == 'LPT') and digit >= '1' and digit <= '9' then
      return false
    end
  end
  return true
end

--- Parse and normalize a TUI GAME relative module path.
--- Returns normalized path relative to `scripts/` (with `.lua`), or `nil` if invalid.
local function resolve_loader_virtual_path(input)
  if type(input) ~= 'string' or #input == 0 or #input > MAX_VIRTUAL_PATH_BYTES then
    return nil
  end
  if input:find('\0', 1, true) then
    return nil
  end

  local portable = input:gsub('\\', '/')
  if portable:sub(1, 1) == '/' then
    return nil
  end

  local segments = {}
  for segment in portable:gmatch('[^/]+') do
    if segment == '.' then
      -- Redundant current-directory segment
    elseif segment == '..' then
      return nil
    elseif not is_valid_portable_segment(segment) then
      return nil
    else
      segments[#segments + 1] = segment
    end
  end

  if #segments == 0 then
    return nil
  end

  local last = segments[#segments]
  -- Match Rust `Path::extension()` semantics: leading dot alone (e.g. `.foo`) has no extension.
  local dot_pos = last:match('^.+()%.[^%.]+$')
  if not dot_pos then
    segments[#segments] = last .. '.lua'
  else
    local ext = last:sub(dot_pos + 1):lower()
    if ext ~= 'lua' then
      return nil
    end
  end

  return table.concat(segments, '/')
end

--- Parse comma-separated identifier names from a Lua parameter list string.
local function parse_param_names(param_str)
  local names = {}
  for token in param_str:gmatch('[^,]+') do
    local name = token:match('^%s*([A-Za-z_][A-Za-z0-9_]*)%s*$')
    if name then
      names[#names + 1] = name
    else
      -- Stop at vararg `...` or malformed syntax
      break
    end
  end
  return names
end

--- LuaLS `OnSetText` hook: inject virtual `---@param` annotations before global lifecycle
--- callback definitions so `ctx`, `event`, `dt`, `alpha` get full completion & hover hints.
---@param uri string
---@param text string
---@return table[]?
function OnSetText(uri, text)
  if type(text) ~= 'string' or #text == 0 then
    return nil
  end
  -- Skip LuaLS meta definition files
  if text:sub(1, 8) == '---@meta' or (type(uri) == 'string' and uri:lower():find('/lua%-meta/', 1, true)) then
    return nil
  end

  local pkg_type = detect_package_type_for_uri(uri)
  local param_table = (pkg_type == 'screensaver') and LIFECYCLE_PARAM_TYPES_SCREENSAVER or LIFECYCLE_PARAM_TYPES_GAME

  local diffs = {}
  local pos = 1
  local len = #text
  local prev_has_param_doc = false
  local in_long_comment_eq = nil

  while pos <= len do
    local nl = text:find('\n', pos, true)
    local line_end = nl or len
    local line = text:sub(pos, nl and (nl - 1) or len):gsub('\r$', '')

    if in_long_comment_eq ~= nil then
      local closing = ']' .. string.rep('=', in_long_comment_eq) .. ']'
      if line:find(closing, 1, true) then
        in_long_comment_eq = nil
      end
      prev_has_param_doc = false
    else
      local trimmed = line:match('^%s*(.-)%s*$')
      local long_eq = trimmed:match('^%-%-%[(=*)%[')
      if long_eq then
        local closing = ']' .. long_eq .. ']'
        if not trimmed:find(closing, 5 + #long_eq, true) then
          in_long_comment_eq = #long_eq
        end
        prev_has_param_doc = false
      elseif trimmed:sub(1, 2) == '--' then
        if trimmed:match('^%-%-%-@param%s') then
          prev_has_param_doc = true
        end
      elseif trimmed == '' then
        prev_has_param_doc = false
      else
        -- Only match unindented / top-level global callback definitions
        local cb_name, param_str = line:match('^%s*function%s+([A-Za-z_][A-Za-z0-9_]*)%s*%(([^%)]*)%)')
        if not cb_name then
          cb_name, param_str = line:match('^%s*([A-Za-z_][A-Za-z0-9_]*)%s*=%s*function%s*%(([^%)]*)%)')
        end

        local param_types = cb_name and param_table[cb_name]
        if param_types and not prev_has_param_doc then
          local names = parse_param_names(param_str or '')
          local injected = {}
          for idx, param_type in ipairs(param_types) do
            local pname = names[idx]
            if pname then
              injected[#injected + 1] = '---@param ' .. pname .. ' ' .. param_type .. '\n'
            end
          end
          if #injected > 0 then
            diffs[#diffs + 1] = {
              start = pos,
              finish = pos - 1,
              text = table.concat(injected),
            }
          end
        end
        prev_has_param_doc = false
      end
    end

    pos = line_end + 1
  end

  if #diffs == 0 then
    return nil
  end
  return diffs
end

--- LuaLS `ResolveRequire` hook: resolves `loader.require` / `loader.dofile` paths under `<root>/scripts/`.
---@param uri string Workspace root URI
---@param name string Module path literal
---@return string[]?
function ResolveRequire(uri, name)
  if type(uri) ~= 'string' or #uri == 0 or type(name) ~= 'string' then
    return nil
  end

  local virtual_path = resolve_loader_virtual_path(name)
  if not virtual_path then
    return {}
  end

  local root_path = furi.decode(uri)
  if not root_path or #root_path == 0 then
    return nil
  end

  local sep = root_path:find('\\', 1, true) and '\\' or '/'
  local clean_root = root_path:gsub('[/\\]+$', '')
  local full_path = clean_root .. sep .. 'scripts' .. sep .. virtual_path:gsub('/', sep)
  local target_uri = furi.encode(full_path)
  if files.exists(target_uri) then
    return { target_uri }
  end

  -- Case-insensitive fallback (e.g. `.LUA` on Windows) against indexed workspace files.
  local target_lower = target_uri:lower()
  for file_uri in files.eachFile(uri) do
    if file_uri:lower() == target_lower then
      return { file_uri }
    end
  end

  return {}
end
