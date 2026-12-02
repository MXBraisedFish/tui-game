---@meta tui_game.color
-- Auto-generated from dev_docs/zh_cn/api/color.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---`color` 提供基础颜色与标准颜色字符串构造。
---@class tg.ColorLib
---@field GRAY tg.const.color 灰色。 等值: `"gray"`
---@field BRIGHT_GRAY tg.const.color 亮灰。 等值: `"bright_gray"`
---@field BLACK tg.const.color 黑色。 等值: `"black"`
---@field RED tg.const.color 红色。 等值: `"red"`
---@field GREEN tg.const.color 绿色。 等值: `"green"`
---@field YELLOW tg.const.color 黄色。 等值: `"yellow"`
---@field BLUE tg.const.color 蓝色。 等值: `"blue"`
---@field MAGENTA tg.const.color 品红。 等值: `"magenta"`
---@field CYAN tg.const.color 青色。 等值: `"cyan"`
---@field BRIGHT_RED tg.const.color 亮红。 等值: `"bright_red"`
---@field BRIGHT_GREEN tg.const.color 亮绿。 等值: `"bright_green"`
---@field BRIGHT_YELLOW tg.const.color 亮黄。 等值: `"bright_yellow"`
---@field BRIGHT_BLUE tg.const.color 亮蓝。 等值: `"bright_blue"`
---@field BRIGHT_MAGENTA tg.const.color 亮品红。 等值: `"bright_magenta"`
---@field BRIGHT_CYAN tg.const.color 亮青。 等值: `"bright_cyan"`
---@field WHITE tg.const.color 白色。 等值: `"white"`
---@field NONE tg.const.color 默认颜色。 等值: `"none"`
---@field TRANSPARENT tg.const.color 透明背景。 等值: `"transparent"`
---@field GREY tg.const.color 灰色（`color.GRAY` 别名）。 等值: `"gray"`
---@field BRIGHT_GREY tg.const.color 亮灰（`color.BRIGHT_GRAY` 别名）。 等值: `"bright_gray"`
color = {}

---根据 RGB 分量构造颜色字符串 `rgb(r,g,b)`。
---@param red integer 红色分量
---@param green integer 绿色分量
---@param blue integer 蓝色分量
---@return string # 格式化后的 rgb 字符串
function color.rgb(red, green, blue) end

---根据 RGB 分量构造十六进制颜色字符串 `#rrggbb`。
---@param red integer 红色分量
---@param green integer 绿色分量
---@param blue integer 蓝色分量
---@return string # 格式化后的 hex 字符串
function color.hex(red, green, blue) end
