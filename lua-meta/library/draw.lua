---@meta tui_game.draw
-- Auto-generated from dev_docs/zh_cn/api/draw.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.DrawTextOptions
---@field fg? string|tg.const.color 前景色（默认: `color.NONE`）
---@field bg? string|tg.const.color 背景色（默认: `color.NONE`）
---@field horizontal_align? tg.const.align 各行相对于最长显示行的水平对齐方式（默认: `align.LEFT`）
---@field auto_wrap? boolean 是否自动换行（默认: `true`）
---@field word_wrap? boolean 是否按完整单词换行（默认: `true`）
---@field max_width? integer|tg.const.math 最大绘制宽度（默认: `math.POSITIVE_INFINITE`）
---@field max_height? integer|tg.const.math 最大绘制高度（默认: `math.POSITIVE_INFINITE`）
---@field overflow_marker? string 文本溢出时使用的省略标记（默认: `"..."`）
---@field parse_mode? tg.const.string 文本解析模式（默认: `string.AUTO`）
---@field rich_params? table 富文本参数对象表（默认: `{}`）
---@field bold? boolean 粗体（默认: `false`）
---@field italic? boolean 斜体（默认: `false`）
---@field underline? boolean 下划线（默认: `false`）
---@field strike? boolean 删除线（默认: `false`）
---@field blink? boolean 闪烁（默认: `false`）
---@field reverse? boolean 反显（默认: `false`）
---@field hidden? boolean 隐藏（默认: `false`）
---@field dim? boolean 暗淡（默认: `false`）
---@field slice_id? string 绘制目标图层切片（默认: `"base"`）
---@class (exact) tg.DrawFillRectOptions
---@field char? string 填充字符（默认: `" "`）
---@field fg? string|tg.const.color 前景色（默认: `color.NONE`）
---@field bg? string|tg.const.color 背景色（默认: `color.NONE`）
---@field slice_id? string 绘制目标图层切片（默认: `"base"`）
---@class (exact) tg.DrawStrokeRectOptions
---@field fg? string|tg.const.color 边框前景色（默认: `color.NONE`）
---@field bg? string|tg.const.color 边框背景色（默认: `color.NONE`）
---@field border_chars? table|tg.const.char 边框字符对象表（默认: `char.LINE`）
---@field slice_id? string 绘制目标图层切片（默认: `"base"`）
---@class (exact) tg.DrawEraseRectOptions
---@field slice_id? string 绘制目标图层切片（默认: `"base"`）

---`draw` 提供终端画布绘制指令。
---@class tg.DrawLib
draw = {}

---在指定位置绘制文本。
---@param x integer 文本块左上角的 x 坐标
---@param y integer 文本块左上角的 y 坐标
---@param text string 要绘制的文本
---@param options? tg.DrawTextOptions 可选配置表（可省略或传入空表 `{}`）
function draw.text(x, y, text, options) end

---填充一个矩形区域。
---@param x integer 矩形左上角的 x 坐标
---@param y integer 矩形左上角的 y 坐标
---@param width integer 矩形宽度
---@param height integer 矩形高度
---@param options? tg.DrawFillRectOptions 可选配置表（可省略或传入空表 `{}`）
function draw.fill_rect(x, y, width, height, options) end

---绘制一个矩形边框。
---@param x integer 矩形左上角的 x 坐标
---@param y integer 矩形左上角的 y 坐标
---@param width integer 矩形宽度
---@param height integer 矩形高度
---@param options? tg.DrawStrokeRectOptions 可选配置表（可省略或传入空表 `{}`）
function draw.stroke_rect(x, y, width, height, options) end

---擦除指定矩形区域。
---@param x integer 矩形左上角的 x 坐标
---@param y integer 矩形左上角的 y 坐标
---@param width integer 矩形宽度
---@param height integer 矩形高度
---@param options? tg.DrawEraseRectOptions 可选配置表（可省略或传入空表 `{}`）
function draw.erase_rect(x, y, width, height, options) end
