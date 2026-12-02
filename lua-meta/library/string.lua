---@meta tui_game.string
-- Auto-generated from dev_docs/zh_cn/api/string.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.StringSubOptions
---@field finish? integer 结束字符位置（默认: 目标字符串长度）
---@class (exact) tg.StringRepOptions
---@field sep? string 相邻副本间的分隔符（默认: `""`）
---@class (exact) tg.StringFindOptions
---@field init? integer 起始搜索位置（默认: `1`）
---@field plain? boolean 是否按普通文本查找（默认: `false`）
---@class (exact) tg.StringMatchOptions
---@field init? integer 起始搜索位置（默认: `1`）
---@class (exact) tg.StringGsubOptions
---@field limit? integer 最大替换次数（默认: `-1`）
---@class (exact) tg.StringRegexFindOptions
---@field init? integer 起始搜索位置（默认: `1`）
---@class (exact) tg.StringRegexMatchOptions
---@field init? integer 起始搜索位置（默认: `1`）
---@class (exact) tg.StringRegexGsubOptions
---@field limit? integer 最大替换次数（默认: `-1`）
---@class (exact) tg.StringRichTextToPlainTextOptions
---@field rich_params? table 富文本参数表（默认: `{}`）
---@field key_params? boolean 是否解析按键参数（默认: `true`）
---@field strip_header? boolean 是否剥离 `f%` 头（默认: `true`）

---`string` 提供字符串处理。
---@class tg.StringLib
---@field AUTO tg.const.string 自动检查文本类型。 等值: `"auto"`
---@field PLAIN_TEXT tg.const.string 强制按普通文本解析 等值: `"plain_text"`
---@field RICH_TEXT tg.const.string 强制按富文本语法解析。 等值: `"rich_text"`
string = {}

---将字符串全部转为小写。
---重定向自原版 Lua: `string.lower`
---@param text string 目标字符串
---@return string # 小写结果
function string.lower(text) end

---将字符串全部转为大写。
---重定向自原版 Lua: `string.upper`
---@param text string 目标字符串
---@return string # 大写结果
function string.upper(text) end

---按字符反转字符串。
---重定向自原版 Lua: `string.reverse`
---@param text string 目标字符串
---@return string # 反转结果
function string.reverse(text) end

---按指定分隔串分割目标字符串。
---@param text string 目标字符串
---@param sep string 分隔串
---@return table # 分割结果的数组表
function string.split(text, sep) end

---按字符位置截取子串。
---重定向自原版 Lua: `string.sub`
---@param text string 目标字符串
---@param start integer 起始字符位置
---@param options? tg.StringSubOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 截取结果
function string.sub(text, start, options) end

---将字符串重复数次并按照指定分隔符拼接。
---重定向自原版 Lua: `string.rep`
---@param text string 要重复的字符串
---@param times integer 重复次数
---@param options? tg.StringRepOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 重复拼接结果
function string.rep(text, times, options) end

---按照模式字符串，从起始搜索位置开始，匹配目标字符串中首个满足要求的内容或捕获组。
---重定向自原版 Lua: `string.find`
---@param text string 目标字符串
---@param pattern string 模式字符串
---@param options? tg.StringFindOptions 可选配置表（可省略或传入空表 `{}`）
---@return integer|nil start 查找成功时: 匹配起点; 查找失败时: 无匹配值
---@return integer|nil finish 查找成功时: 匹配终点
---@return table|nil captures 查找成功时: 匹配到的字符串或捕获组混合表
function string.find(text, pattern, options) end

---按照模式字符串，匹配目标字符串中首个满足要求的内容或捕获组。
---重定向自原版 Lua: `string.match`
---@param text string 目标字符串
---@param pattern string 模式字符串
---@param options? tg.StringMatchOptions 可选配置表（可省略或传入空表 `{}`）
---@return table|nil # 若查找成功: 匹配结果的混合表; 若查找失败: 查找失败
function string.match(text, pattern, options) end

---按照模式字符串，遍历并匹配目标字符串中所有满足要求的内容或捕获组。
---重定向自原版 Lua: `string.gmatch`
---@param text string 目标字符串
---@param pattern string 模式字符串
---@return function # 迭代器函数
function string.gmatch(text, pattern) end

---全局替换匹配内容。
---重定向自原版 Lua: `string.gsub`
---@param text string 目标字符串
---@param pattern string 模式字符串
---@param repl string|table|function 替换内容
---@param options? tg.StringGsubOptions 可选配置表（可省略或传入空表 `{}`）
---@return string result 替换结果
---@return integer count 实际替换次数
function string.gsub(text, pattern, repl, options) end

---转义字符串中的正则特殊字符为普通文本。
---@param text string 目标字符串
---@return string # 转义后的字符串
function string.regex_escape(text) end

---按照正则表达式，从起始搜索位置开始，匹配目标字符串中首个满足要求的内容或捕获组。
---@param text string 目标字符串
---@param pattern string 正则表达式
---@param options? tg.StringRegexFindOptions 可选配置表（可省略或传入空表 `{}`）
---@return integer|nil start 查找成功时: 匹配起点; 查找失败时: 无匹配值
---@return integer|nil finish 查找成功时: 匹配终点
---@return table|nil captures 查找成功时: 匹配到的字符串或捕获组混合表
function string.regex_find(text, pattern, options) end

---按照正则表达式，匹配目标字符串中首个满足要求的内容或捕获组。
---@param text string 目标字符串
---@param pattern string 正则表达式
---@param options? tg.StringRegexMatchOptions 可选配置表（可省略或传入空表 `{}`）
---@return table|nil # 若查找成功: 匹配结果的混合表; 若查找失败: 查找失败
function string.regex_match(text, pattern, options) end

---返回用正则迭代全部匹配的迭代函数。
---@param text string 目标字符串
---@param pattern string 正则表达式
---@return function # 迭代器函数
function string.regex_gmatch(text, pattern) end

---全局替换匹配内容。
---@param text string 目标字符串
---@param pattern string 正则表达式
---@param repl string|table|function 替换内容
---@param options? tg.StringRegexGsubOptions 可选配置表（可省略或传入空表 `{}`）
---@return string result 替换结果
---@return integer count 实际替换次数
function string.regex_gsub(text, pattern, repl, options) end

---判断文本是否匹配给定的正则表达式。
---@param text string 目标字符串
---@param pattern string 正则表达式
---@return boolean # 是否存在匹配
function string.regex_test(text, pattern) end

---按正则表达式分割目标字符串。
---@param text string 目标字符串
---@param pattern string 正则表达式
---@return table # 分割结果的数组表
function string.regex_split(text, pattern) end

---按格式串格式化值列表。
---重定向自原版 Lua: `string.format`
---@param template string 格式串
---@param ... any 格式数据
---@return string # 格式化结果
function string.format(template, ...) end

---将富文本转换为普通文本。
---@param text string 富文本字符串
---@param options? tg.StringRichTextToPlainTextOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 转换后的普通文本
function string.rich_text_to_plain_text(text, options) end
