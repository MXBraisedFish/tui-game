---@meta tui_game.measurement
-- Auto-generated from dev_docs/zh_cn/api/measurement.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.MeasurementGetTextSizeOptions
---@field horizontal_align? tg.const.align 各行相对于最长显示行的水平对齐方式（默认: `align.LEFT`）
---@field auto_wrap? boolean 是否自动换行（默认: `true`）
---@field word_wrap? boolean 是否按完整单词换行（默认: `true`）
---@field max_height? integer|tg.const.math 最大绘制高度（默认: `math.POSITIVE_INFINITE`）
---@field max_width? integer|tg.const.math 最大绘制宽度（默认: `math.POSITIVE_INFINITE`）
---@field overflow_marker? string 文本溢出时使用的省略标记（默认: `"..."`）
---@field rich_params? table 富文本参数对象表（默认: `{}`）
---@field parse_mode? tg.const.string 文本解析模式（默认: `string.AUTO`）
---@class (exact) tg.MeasurementGetTextWidthOptions
---@field horizontal_align? tg.const.align 各行相对于最长显示行的水平对齐方式（默认: `align.LEFT`）
---@field auto_wrap? boolean 是否自动换行（默认: `true`）
---@field word_wrap? boolean 是否按完整单词换行（默认: `true`）
---@field max_height? integer|tg.const.math 最大绘制高度（默认: `math.POSITIVE_INFINITE`）
---@field max_width? integer|tg.const.math 最大绘制宽度（默认: `math.POSITIVE_INFINITE`）
---@field overflow_marker? string 文本溢出时使用的省略标记（默认: `"..."`）
---@field rich_params? table 富文本参数对象表（默认: `{}`）
---@field parse_mode? tg.const.string 文本解析模式（默认: `string.AUTO`）
---@class (exact) tg.MeasurementGetTextHeightOptions
---@field horizontal_align? tg.const.align 各行相对于最长显示行的水平对齐方式（默认: `align.LEFT`）
---@field auto_wrap? boolean 是否自动换行（默认: `true`）
---@field word_wrap? boolean 是否按完整单词换行（默认: `true`）
---@field max_height? integer|tg.const.math 最大绘制高度（默认: `math.POSITIVE_INFINITE`）
---@field max_width? integer|tg.const.math 最大绘制宽度（默认: `math.POSITIVE_INFINITE`）
---@field overflow_marker? string 文本溢出时使用的省略标记（默认: `"..."`）
---@field rich_params? table 富文本参数对象表（默认: `{}`）
---@field parse_mode? tg.const.string 文本解析模式（默认: `string.AUTO`）

---`measurement` 用于测量文本占用的终端显示列数与行数。
---@class tg.MeasurementLib
measurement = {}

---测量给定文本占用的终端显示列数与行数。
---@param text string 要测量的文本
---@param options? tg.MeasurementGetTextSizeOptions 可选配置表（可省略或传入空表 `{}`）
---@return integer width 文本占用的终端显示列数
---@return integer height 文本占用的终端显示行数
function measurement.get_text_size(text, options) end

---测量给定文本占用的终端显示列数。
---@param text string 要测量的文本
---@param options? tg.MeasurementGetTextWidthOptions 可选配置表（可省略或传入空表 `{}`）
---@return integer # 文本占用的终端显示列数
function measurement.get_text_width(text, options) end

---测量给定文本占用的终端显示行数。
---@param text string 要测量的文本
---@param options? tg.MeasurementGetTextHeightOptions 可选配置表（可省略或传入空表 `{}`）
---@return integer # 文本占用的终端显示行数
function measurement.get_text_height(text, options) end
