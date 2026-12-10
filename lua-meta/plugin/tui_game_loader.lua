-- Lua Language Server plugin for TUI GAME `loader.require` and `loader.dofile`.
-- Mirrors `crates/core/sandbox_path/src/lib.rs` and `crates/service/lua/src/api/libraries/loader.rs`.

local furi = require 'file-uri'
local files = require 'files'

local MAX_VIRTUAL_PATH_BYTES = 8192

local RESERVED_WINDOWS_NAMES = {
  CON = true,
  PRN = true,
  AUX = true,
  NUL = true,
}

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
