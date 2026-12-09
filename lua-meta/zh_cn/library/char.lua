---@meta tui_game.char
-- Auto-generated from dev_docs/zh_cn/api/char.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

--- `char` 提供常用的字符集常量。
---@class char
char = {}

--- 单线边框字符对象表。
---
--- ---
---
--- **可用于**：参数 `border_chars`
---
--- ---
---
--- **示例**
---
--- ```lua
--- draw.stroke_rect(15, 1, 12, 5, { border_chars = char.LINE })
--- ```
---@type tg.const.char
char.LINE = {}

--- 粗线边框字符对象表。
---
--- ---
---
--- **可用于**：参数 `border_chars`
---
--- ---
---
--- **示例**
---
--- ```lua
--- draw.stroke_rect(15, 1, 12, 5, { border_chars = char.BOLD_LINE })
--- ```
---@type tg.const.char
char.BOLD_LINE = {}

--- 双线边框字符对象表。
---
--- ---
---
--- **可用于**：参数 `border_chars`
---
--- ---
---
--- **示例**
---
--- ```lua
--- draw.stroke_rect(15, 1, 12, 5, { border_chars = char.DOUBLE_LINE })
--- ```
---@type tg.const.char
char.DOUBLE_LINE = {}

--- 圆角线边框字符对象表。
---
--- ---
---
--- **可用于**：参数 `border_chars`
---
--- ---
---
--- **示例**
---
--- ```lua
--- draw.stroke_rect(15, 1, 12, 5, { border_chars = char.ROUNDED_LINE })
--- ```
---@type tg.const.char
char.ROUNDED_LINE = {}

--- 数字字符数组表。
---
--- ---
---
--- **可用于**：任意
---
--- ---
---
--- **示例**
---
--- ```lua
--- local x, y = 0, 0
---
--- for i, item in ipairs(char.ASCII_NUMBER) do
---   x = x + 2
---   draw.text(x, y, item)
--- end
--- ```
---@type tg.const.char
char.ASCII_NUMBER = {}

--- 小写字母字符数组表。
---
--- ---
---
--- **可用于**：任意
---
--- ---
---
--- **示例**
---
--- ```lua
--- local x, y = 0, 0
---
--- for i, item in ipairs(char.ASCII_LOWERCASE) do
---   x = x + 2
---   if x >= 20 then
---     x = 2
---     y = y + 1
---   end
---   draw.text(x, y, item)
--- end
--- ```
---@type tg.const.char
char.ASCII_LOWERCASE = {}

--- 大写字母字符数组表。
---
--- ---
---
--- **可用于**：任意
---
--- ---
---
--- **示例**
---
--- ```lua
--- local x, y = 0, 0
---
--- for i, item in ipairs(char.ASCII_UPPERCASE) do
---   x = x + 2
---   if x >= 20 then
---     x = 2
---     y = y + 1
---   end
---   draw.text(x, y, item)
--- end
--- ```
---@type tg.const.char
char.ASCII_UPPERCASE = {}

--- 全部大小写字母字符数组表。
---
--- ---
---
--- **可用于**：任意
---
--- ---
---
--- **示例**
---
--- ```lua
--- local x, y = 0, 0
---
--- for i, item in ipairs(char.ASCII_LETTER) do
---   x = x + 2
---   if x >= 20 then
---     x = 2
---     y = y + 1
---   end
---   draw.text(x, y, item)
--- end
--- ```
---@type tg.const.char
char.ASCII_LETTER = {}

--- ASCII 符号字符数组表。
---
--- ---
---
--- **可用于**：任意
---
--- ---
---
--- **示例**
---
--- ```lua
--- local x, y = 0, 0
---
--- for i, item in ipairs(char.ASCII_CHARACTER) do
---   x = x + 2
---   if x >= 20 then
---     x = 2
---     y = y + 1
---   end
---   draw.text(x, y, item)
--- end
--- ```
---@type tg.const.char
char.ASCII_CHARACTER = {}

--- 全量可打印 ASCII 字符数组表。
---
--- ---
---
--- **可用于**：任意
---
--- ---
---
--- **示例**
---
--- ```lua
--- local x, y = 0, 0
---
--- for i, item in ipairs(char.ASCII) do
---   x = x + 2
---   if x >= 20 then
---     x = 2
---     y = y + 1
---   end
---   draw.text(x, y, item)
--- end
--- ```
---@type tg.const.char
char.ASCII = {}
