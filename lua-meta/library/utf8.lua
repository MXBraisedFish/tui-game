---@meta tui_game.utf8
-- Auto-generated from dev_docs/zh_cn/api/utf8.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.Utf8CharToCodepointOptions
---@field start? integer 起始 Unicode 标量位置（默认: `1`）
---@field finish? integer 结束 Unicode 标量位置（默认: Unicode 标量数量）
---@class (exact) tg.Utf8CharToAsciiOptions
---@field start? integer 起始 Unicode 标量位置（默认: `1`）
---@field finish? integer 结束 Unicode 标量位置（默认: Unicode 标量数量）
---@class (exact) tg.Utf8CharBytePositionOptions
---@field start? integer 起始 Unicode 标量位置（默认: `1`）
---@class (exact) tg.Utf8NextOptions
---@field position? integer|nil 当前一基 UTF-8 字节位置；省略或传入 `nil` 时从第一个 Unicode 标量开始（默认: `nil`）

---`utf8` 提供 UTF-8 字符串处理。
---@class tg.Utf8Lib
utf8 = {}

---返回字符串包含的 Unicode 标量数量。
---重定向自原版 Lua: `utf8.len`
---@param text string 目标字符串
---@return integer # Unicode 标量数量
function utf8.len(text) end

---返回字符串经过 UTF-8 编码后的字节数。
---@param text string 目标字符串
---@return integer # UTF-8 字节数
function utf8.byte_len(text) end

---判断字符串是否全部为 ASCII 字符。
---@param text string 目标字符串
---@return boolean # 是否全为 ASCII
function utf8.is_ascii(text) end

---将一组 Unicode 码点转换为字符串。
---重定向自原版 Lua: `utf8.char`
---@param values table 码点数组表
---@return string # 拼接后的字符串
function utf8.codepoint_to_char(values) end

---将一组 ASCII 码转换为字符串。
---@param values table ASCII 码数组
---@return string # 拼接后的字符串
function utf8.ascii_to_char(values) end

---将字符串指定区间的 Unicode 标量转换为 Unicode 码点。
---重定向自原版 Lua: `utf8.codepoint`
---@param text string 目标字符串
---@param options? tg.Utf8CharToCodepointOptions 可选配置表（可省略或传入空表 `{}`）
---@return table # 码点数组表
function utf8.char_to_codepoint(text, options) end

---将字符串指定区间的 Unicode 标量转换为 ASCII 码。
---@param text string 目标字符串
---@param options? tg.Utf8CharToAsciiOptions 可选配置表（可省略或传入空表 `{}`）
---@return table # ASCII 码数组表
function utf8.char_to_ascii(text, options) end

---定位文本中指定序号的 Unicode 标量的首个 UTF-8 字节位置。
---@param text string 目标字符串
---@param offset integer 从 `start` 开始计算的 Unicode 标量序号
---@param options? tg.Utf8CharBytePositionOptions 可选配置表（可省略或传入空表 `{}`）
---@return integer|nil # 找到字符时: 目标 Unicode 标量的一基 UTF-8 字节位置; 超出范围时: 超出索引范围
function utf8.char_byte_position(text, offset, options) end

---返回遍历字符串全部 Unicode 标量的迭代函数。
---重定向自原版 Lua: `utf8.codes`
---@param text string 目标字符串
---@return function # 迭代函数
function utf8.codepoints(text) end

---获取指定 UTF-8 字节位置之后，下一个 Unicode 标量的起始字节位置和码点。
---@param text string 目标字符串
---@param options? tg.Utf8NextOptions 可选配置表（可省略或传入空表 `{}`）
---@return integer|nil byte_position 找到下一个元素时: 下一个 Unicode 标量的一基 UTF-8 字节位置; 没有后续元素时: 无后续元素
---@return integer|nil codepoint 找到下一个元素时: 下一个 Unicode 标量对应的码点
function utf8.next(text, options) end
