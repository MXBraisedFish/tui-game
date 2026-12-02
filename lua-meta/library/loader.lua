---@meta tui_game.loader
-- Auto-generated from dev_docs/zh_cn/api/loader.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---`loader` 用于加载并执行 Lua 模块。
---@class tg.LoaderLib
loader = {}

---加载并执行模块文件，结果缓存在内存中。
---重定向自原版 Lua: `require`
---@param path string 相对 `scripts/` 的 Lua 文件路径
---@return any # 模块返回值
function loader.require(path) end

---加载并执行模块文件，结果不缓存。
---重定向自原版 Lua: `dofile`
---@param path string 相对 `scripts/` 的 Lua 文件路径
---@return any # 模块返回值
function loader.dofile(path) end

---读取并编译模块文件。
---重定向自原版 Lua: `loadfile`
---@param path string 相对 `scripts/` 的 Lua 文件路径
---@return function # 已编译的 Lua 模块函数
function loader.loadfile(path) end
