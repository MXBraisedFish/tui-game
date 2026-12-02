---@meta tui_game.debug
-- Auto-generated from dev_docs/zh_cn/api/debug.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.DebugPrintOptions
---@field title? string 日志标题（默认: 无）
---@field level? tg.const.debug 日志等级（默认: 无）
---@field show_time? boolean 是否显示时间（默认: `false`）
---@field show_session_type? boolean 是否显示会话类型（默认: `false`）
---@class (exact) tg.DebugAssertOptions
---@field message? string|integer|number 断言失败时输出的信息（默认: `"assertion failed"`）

---`debug` 提供调试日志、断言和受保护调用。
---@class tg.DebugLib
---@field VERSION tg.const.debug 返回运行时的 Lua 和 TUI GAME API 的版本标识。 等值: `"Lua 5.4 / TUI GAME API 1"`
---@field TRACE tg.const.debug 跟踪日志等级字符串。 等值: `"trace"`
---@field DEBUG tg.const.debug 调试日志等级字符串。 等值: `"debug"`
---@field INFO tg.const.debug 信息日志等级字符串。 等值: `"info"`
---@field WARN tg.const.debug 警告日志等级字符串。 等值: `"warn"`
---@field ERROR tg.const.debug 错误日志等级字符串。 等值: `"error"`
---@field FATAL tg.const.debug 致命日志等级字符串。 等值: `"fatal"`
debug = {}

---向调试日志输出一条消息。
---限制: 需开启调试模式。
---重定向自原版 Lua: `print`
---@param message string|integer|number 输出信息
---@param options? tg.DebugPrintOptions 可选配置表（可省略或传入空表 `{}`）
function debug.print(message, options) end

---向调试日志输出一条信息。
---限制: 需开启调试模式。
---@param message string|integer|number 输出信息
function debug.info(message) end

---向调试日志输出一条警告。
---限制: 需开启调试模式。
---重定向自原版 Lua: `warn`
---@param message string|integer|number 输出信息
function debug.warn(message) end

---向调试日志输出一条错误。
---限制: 需开启调试模式。
---@param message string|integer|number 输出信息
function debug.error(message) end

---断言值。
---重定向自原版 Lua: `assert`
---@param value any 断言的值
---@param options? tg.DebugAssertOptions 可选配置表（可省略或传入空表 `{}`）
---@return any # 断言成功的值
function debug.assert(value, options) end

---受保护地调用函数。
---重定向自原版 Lua: `pcall`
---@param func function 要调用的函数
---@param ... any 传递给函数的变参
---@return boolean ok 函数成功时: 调用是否成功（必为 `true`）; 函数失败时: 调用是否成功（必为 `false`）
---@return any|string # 函数成功时: 函数返回值; 函数失败时: 错误信息
function debug.pcall(func, ...) end

---受保护地调用函数，出现错误执行回调函数处理。
---重定向自原版 Lua: `xpcall`
---@param func function 要调用的函数
---@param error_callback function 处理错误值的函数
---@param ... any 传递给调用函数的变参
---@return boolean ok 函数成功时: 调用是否成功（必为 `true`）; 函数失败时: 调用是否成功（必为 `false`）
---@return any # 函数成功时: 调用函数返回值; 函数失败时: 处理函数返回值
function debug.xpcall(func, error_callback, ...) end
