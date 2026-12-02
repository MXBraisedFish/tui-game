---@meta tui_game.widget.input
-- Auto-generated from dev_docs/zh_cn/api/widget/input.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.WidgetInputCreateOptions
---@field fg? string|tg.const.color 前景色（默认: `color.NONE`）
---@field bg? string|tg.const.color 背景色（默认: `color.NONE`）
---@field vertical_align? tg.const.align 文本内容垂直对齐方式（默认: `align.AUTO`）
---@field horizontal_align? tg.const.align 各行相对于最长显示行的水平对齐方式（默认: `align.AUTO`）
---@field text? string 已输入的文本（默认: `""`）
---@field max_chars? integer|tg.const.math 最大字符数（默认: `math.POSITIVE_INFINITE`）
---@field input_mode? tg.const.input 输入模式（默认: `widget.input.SINGLELINE`）
---@field mouse? boolean 是否允许鼠标操作（默认: `true`）
---@field enter_submit? boolean \[Enter] 提交（默认: 跟随选填参数 `input_mode`）
---@field placeholder? string 空内容提示文本（默认: `""`）
---@field placeholder_fg? string|tg.const.color 空内容提示文本前景色（默认: `color.NONE`）
---@field cursor_shape? string|tg.const.input 光标样式（默认: `widget.input.BLOCK`）
---@field cursor_blink? boolean 光标是否闪烁（默认: `true`）
---@field bold? boolean 粗体（默认: `false`）
---@field italic? boolean 斜体（默认: `false`）
---@field underline? boolean 下划线（默认: `false`）
---@field strike? boolean 删除线（默认: `false`）
---@field blink? boolean 闪烁（默认: `false`）
---@field reverse? boolean 反显（默认: `false`）
---@field hidden? boolean 隐藏（默认: `false`）
---@field dim? boolean 暗淡（默认: `false`）
---@field event_passthrough? boolean 事件是否穿透到下方（默认: `false`）
---@class (exact) tg.WidgetInputDrawOptions
---@field slice_id? string 绘制目标图层切片（默认: `"base"`）
---@class (exact) tg.WidgetInputSetOptions
---@field width? integer 输入框宽度（默认: 保持原值）
---@field height? integer 输入框高度（默认: 保持原值）
---@field fg? string|tg.const.color 前景色（默认: 保持原值）
---@field bg? string|tg.const.color 背景色（默认: 保持原值）
---@field vertical_align? tg.const.align 文本内容垂直对齐方式（默认: 保持原值）
---@field horizontal_align? tg.const.align 各行相对于最长显示行的水平对齐方式（默认: 保持原值）
---@field text? string 已输入的文本（默认: 保持原值）
---@field max_chars? integer|tg.const.math 最大字符数（默认: 保持原值）
---@field input_mode? tg.const.input 输入模式（默认: 保持原值）
---@field mouse? boolean 是否允许鼠标操作（默认: 保持原值）
---@field enter_submit? boolean \[Enter] 提交（默认: 保持原值）
---@field placeholder? string 空内容提示文本（默认: 保持原值）
---@field placeholder_fg? string|tg.const.color 空内容提示文本前景色（默认: 保持原值）
---@field cursor_shape? string|tg.const.input 光标样式（默认: 保持原值）
---@field cursor_blink? boolean 光标是否闪烁（默认: 保持原值）
---@field bold? boolean 粗体（默认: 保持原值）
---@field italic? boolean 斜体（默认: 保持原值）
---@field underline? boolean 下划线（默认: 保持原值）
---@field strike? boolean 删除线（默认: 保持原值）
---@field blink? boolean 闪烁（默认: 保持原值）
---@field reverse? boolean 反显（默认: 保持原值）
---@field hidden? boolean 隐藏（默认: 保持原值）
---@field dim? boolean 暗淡（默认: 保持原值）
---@field event_passthrough? boolean 事件是否穿透到下方（默认: 保持原值）

---`widget.input` 用于设置输入框。
---@class tg.WidgetInputLib
---@field SINGLELINE tg.const.input 单行输入模式。 等值: `"singleline"`
---@field MULTILINE tg.const.input 多行输入模式。 等值: `"multiline"`
---@field EMPTY tg.const.input 无光标样式。 等值: `" "`
---@field BLOCK tg.const.input 方形光标样式。 等值: `"█"`
---@field UNDERLINE tg.const.input 下划线光标样式。 等值: `"_"`
---@field LINE tg.const.input 竖线光标样式。 等值: `"▏"`
widget.input = {}

---创建一个输入框对象。
---@param width integer 输入框宽度
---@param height integer 输入框高度
---@param options? tg.WidgetInputCreateOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 输入框 ID
function widget.input.create(width, height, options) end

---删除指定输入框。
---@param id string 输入框 ID
---@return boolean # 删除是否成功
function widget.input.delete(id) end

---删除所有输入框。
---@return boolean # 删除是否成功
function widget.input.clear() end

---获取所有输入框信息。
---@return table # 所有输入框信息的混合表
function widget.input.list() end

---返回当前输入框的总数。
---@return integer # 输入框总数
function widget.input.count() end

---绘制输入框。
---@param id string 输入框 ID
---@param x integer 输入框左上角位置的 x 坐标
---@param y integer 输入框左上角位置的 y 坐标
---@param options? tg.WidgetInputDrawOptions 可选配置表（可省略或传入空表 `{}`）
function widget.input.draw(id, x, y, options) end

---聚焦于指定输入框。
---@param id string 输入框 ID
---@return boolean # 聚焦是否成功
function widget.input.focus(id) end

---所有输入框失焦。
---@return boolean # 失焦是否成功
function widget.input.blur() end

---修改输入框的参数。
---@param id string 输入框 ID
---@param options? tg.WidgetInputSetOptions 可选配置表（可省略或传入空表 `{}`）
---@return boolean # 修改是否成功
function widget.input.set(id, options) end

---获取输入框的完整信息表。
---@param id string 输入框 ID
---@return table|nil # 该输入框存在时: 该输入框信息对象表; 该输入框不存在时: 不存在该输入框
function widget.input.get_info(id) end

---检查输入框是否存在。
---@param id string 输入框 ID
---@return boolean # 该输入框是否存在
function widget.input.exists(id) end
