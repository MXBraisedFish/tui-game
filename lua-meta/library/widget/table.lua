---@meta tui_game.widget.table
-- Auto-generated from dev_docs/zh_cn/api/widget/table.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.WidgetTableCreateOptions
---@field auto_wrap? boolean 是否自动换行（默认: `true`）
---@field overflow_scroll? boolean 越界内容是否左右滚动展示（默认: `true`）
---@field align? table 单元格对齐方式（默认: `{ default = { align.LEFT, align.TOP }}`）
---@field max_width? integer|table|tg.const.math 各列最大宽度（默认: `math.POSITIVE_INFINITE`）
---@field max_height? integer|table|tg.const.math 各行最大高度（默认: `math.POSITIVE_INFINITE`）
---@field fixed_width? boolean 固定列宽（默认: `true`）
---@field fixed_height? boolean 固定行高（默认: `true`）
---@class (exact) tg.WidgetTableDrawOptions
---@field slice_id? string 绘制目标图层切片（默认: `"base"`）
---@class (exact) tg.WidgetTableSetOptions
---@field content? table 表格内容（默认: 保持原值）
---@field auto_wrap? boolean 是否自动换行（默认: 保持原值）
---@field overflow_scroll? boolean 越界内容是否左右滚动展示（默认: 保持原值）
---@field align? table 单元格对齐方式（默认: 保持原值）
---@field max_width? integer|table|tg.const.math 各列最大宽度（默认: 保持原值）
---@field max_height? integer|table|tg.const.math 各行最大高度（默认: 保持原值）
---@field fixed_width? boolean 固定列宽（默认: 保持原值）
---@field fixed_height? boolean 固定行高（默认: 保持原值）

---`widget.table` 用于设置表格。
---@class tg.WidgetTableLib
widget.table = {}

---创建一个表格对象。
---@param content table 表格内容
---@param options? tg.WidgetTableCreateOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 表格 ID
function widget.table.create(content, options) end

---删除指定表格。
---@param id string 表格 ID
---@return boolean # 删除是否成功
function widget.table.delete(id) end

---删除所有表格。
---@return boolean # 删除是否成功
function widget.table.clear() end

---获取所有表格信息。
---@return table # 所有表格信息的混合表
function widget.table.list() end

---返回当前表格的总数。
---@return integer # 表格总数
function widget.table.count() end

---绘制表格。
---@param id string 表格 ID
---@param x integer 表格左上角位置的 x 坐标
---@param y integer 表格左上角位置的 y 坐标
---@param options? tg.WidgetTableDrawOptions 可选配置表（可省略或传入空表 `{}`）
function widget.table.draw(id, x, y, options) end

---修改表格的参数。
---@param id string 表格 ID
---@param options? tg.WidgetTableSetOptions 可选配置表（可省略或传入空表 `{}`）
---@return boolean # 修改是否成功
function widget.table.set(id, options) end

---获取表格的完整信息表。
---@param id string 表格 ID
---@return table # 该表格信息对象表
function widget.table.get_info(id) end

---检查表格是否存在。
---@param id string 表格 ID
---@return boolean # 该表格是否存在
function widget.table.exists(id) end
