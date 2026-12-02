---@meta tui_game.base
-- Auto-generated from dev_docs/zh_cn/api/base.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.BaseNextOptions
---@field key? any 当前键（默认: `nil`）
---@class (exact) tg.BaseTonumberOptions
---@field base? integer 字符串数字的进制（默认: 自动识别）

---`base` 提供 Lua 的基础操作。
---@class tg.BaseLib
base = {}

---按从 1 开始的连续整数索引遍历表，遇到第一个 `nil` 值时结束。
---重定向自原版 Lua: `ipairs`
---@param table table 要遍历的表
---@return function iterator 获取下一项的迭代函数
---@return table state 被遍历的表
---@return integer control 初始控制值 `0`
function base.ipairs(table) end

---遍历表中的键值对。
---重定向自原版 Lua: `pairs`
---@param table table 要遍历的表
---@return function|any iterator 获取下一项的迭代函数; 若定义 `__pairs` 元方法: 自定义迭代函数
---@return any state 迭代状态; 若定义 `__pairs` 元方法: 自定义迭代状态
---@return any control 初始控制值; 若定义 `__pairs` 元方法: 自定义初始值
function base.pairs(table) end

---从指定键之后读取表中的下一个键值对。
---重定向自原版 Lua: `next`
---@param table table 要遍历的表
---@param options? tg.BaseNextOptions 可选配置表（可省略或传入空表 `{}`）
---@return any|nil key 找到下一项时: 下一项的键; 未找到下一项时: 没有下一项
---@return any|nil value 找到下一项时: 下一项的值
function base.next(table, options) end

---从变参中选择指定位置开始的所有值，或查询变参数量。
---重定向自原版 Lua: `select`
---@param index integer|"#" 起始位置；`"#"` 查询变参数量
---@param ... any 变参
---@return any|integer # 必填参数 `index` 为 `integer` 时: 从指定位置开始的数个变参; 必填参数 `index` 为 `"#"` 时: 变参数量
function base.select(index, ...) end

---比较两个值是否相等。
---重定向自原版 Lua: `rawequal`
---@param left any 左侧值
---@param right any 右侧值
---@return boolean # 两个值是否相等
function base.rawequal(left, right) end

---读取表中的原始键值。
---重定向自原版 Lua: `rawget`
---@param table table 要读取的表
---@param key any 要查询的键
---@return any|nil # 若键存在: 原始值; 若键不存在: 键不存在
function base.rawget(table, key) end

---直接设置表中的键值。
---重定向自原版 Lua: `rawset`
---@param table table 要修改的表
---@param key any 要设置的键
---@param value any|nil 要写入的值；`nil` 会移除该键
---@return table # 修改后的原表
function base.rawset(table, key, value) end

---获取字符串的 UTF-8 字节数或表的原始数组长度。
---重定向自原版 Lua: `rawlen`
---@param value string|table 要测量的字符串或表
---@return integer # 字节数或表边界
function base.rawlen(value) end

---尝试将值转换为数字。
---重定向自原版 Lua: `tonumber`
---@param value string|integer|number 要转换的值
---@param options? tg.BaseTonumberOptions 可选配置表（可省略或传入空表 `{}`）
---@return integer|number|nil # 转换成功: 转换结果; 转换失败: 转换失败
function base.tonumber(value, options) end

---将值转换为字符串。
---重定向自原版 Lua: `tostring`
---@param value any 要转换的值
---@return string # 转换结果
function base.tostring(value) end

---返回值的 Lua 类型名。
---重定向自原版 Lua: `type`
---@param value any 要查询的值
---@return string # 类型名称
function base.type(value) end

---为表设置或移除元表。
---重定向自原版 Lua: `setmetatable`
---@param table table 要设置元表的表
---@param metatable table|nil 新元表；`nil` 为移除元表
---@return table # 设置元表后的原表
function base.setmetatable(table, metatable) end

---获取表的元表，或获取它设置的保护值。
---重定向自原版 Lua: `getmetatable`
---@param value any 要查询的值
---@return table|any|nil # 若元表存在: 元表; 若元表受保护: 元表的保护值; 若元表不存在或参数不为表时: 元表不存在
function base.getmetatable(value) end

-- Global aliases registered directly into the TUI GAME Lua environment.

---按从 1 开始的连续整数索引遍历表，遇到第一个 `nil` 值时结束。
---重定向自原版 Lua: `ipairs`
---@generic T: table, V
---@param target T 要遍历的表
---@return fun(table: V[], i?: integer): integer, V
---@return T
---@return integer
function ipairs(target) end

---遍历表中的键值对。
---重定向自原版 Lua: `pairs`
---@generic T: table, K, V
---@param target T 要遍历的表
---@return fun(table: table<K, V>, index?: K): K, V
---@return T
function pairs(target) end

---从指定键之后读取表中的下一个键值对。
---重定向自原版 Lua: `next`
---@param table table 要遍历的表
---@param options? tg.BaseNextOptions 可选配置表（可省略或传入空表 `{}`）
---@return any|nil key 找到下一项时: 下一项的键; 未找到下一项时: 没有下一项
---@return any|nil value 找到下一项时: 下一项的值
function next(table, options) end

---从变参中选择指定位置开始的所有值，或查询变参数量。
---重定向自原版 Lua: `select`
---@param index integer|"#" 起始位置；`"#"` 查询变参数量
---@param ... any 变参
---@return any|integer # 必填参数 `index` 为 `integer` 时: 从指定位置开始的数个变参; 必填参数 `index` 为 `"#"` 时: 变参数量
function select(index, ...) end

---比较两个值是否相等。
---重定向自原版 Lua: `rawequal`
---@param left any 左侧值
---@param right any 右侧值
---@return boolean # 两个值是否相等
function rawequal(left, right) end

---读取表中的原始键值。
---重定向自原版 Lua: `rawget`
---@param table table 要读取的表
---@param key any 要查询的键
---@return any|nil # 若键存在: 原始值; 若键不存在: 键不存在
function rawget(table, key) end

---直接设置表中的键值。
---重定向自原版 Lua: `rawset`
---@param table table 要修改的表
---@param key any 要设置的键
---@param value any|nil 要写入的值；`nil` 会移除该键
---@return table # 修改后的原表
function rawset(table, key, value) end

---获取字符串的 UTF-8 字节数或表的原始数组长度。
---重定向自原版 Lua: `rawlen`
---@param value string|table 要测量的字符串或表
---@return integer # 字节数或表边界
function rawlen(value) end

---尝试将值转换为数字。
---重定向自原版 Lua: `tonumber`
---@param value string|integer|number 要转换的值
---@param options? tg.BaseTonumberOptions 可选配置表（可省略或传入空表 `{}`）
---@return integer|number|nil # 转换成功: 转换结果; 转换失败: 转换失败
function tonumber(value, options) end

---将值转换为字符串。
---重定向自原版 Lua: `tostring`
---@param value any 要转换的值
---@return string # 转换结果
function tostring(value) end

---返回值的 Lua 类型名。
---重定向自原版 Lua: `type`
---@param value any 要查询的值
---@return string # 类型名称
function type(value) end

---为表设置或移除元表。
---重定向自原版 Lua: `setmetatable`
---@param table table 要设置元表的表
---@param metatable table|nil 新元表；`nil` 为移除元表
---@return table # 设置元表后的原表
function setmetatable(table, metatable) end

---获取表的元表，或获取它设置的保护值。
---重定向自原版 Lua: `getmetatable`
---@param value any 要查询的值
---@return table|any|nil # 若元表存在: 元表; 若元表受保护: 元表的保护值; 若元表不存在或参数不为表时: 元表不存在
function getmetatable(value) end
