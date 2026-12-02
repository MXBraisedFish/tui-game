---@meta tui_game.widget.scrollbox
-- Auto-generated from dev_docs/zh_cn/api/widget/scrollbox.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.WidgetScrollboxCreateOptions
---@field bg? string|tg.const.color 滚动框背景颜色（默认: `color.NONE`）
---@field mouse? boolean 是否允许鼠标操作（默认: `true`）
---@field wheel_vertical? boolean 是否接受垂直滚轮操作（默认: `true`）
---@field wheel_horizontal? boolean 是否接受水平滚轮操作（默认: `true`）
---@field scrollbar_swap_vertical? boolean 对调垂直滚动条位置（默认: `false`）
---@field scrollbar_swap_horizontal? boolean 对调水平滚动条位置（默认: `false`）
---@field track_shape_vertical? string 垂直滚动条轨道样式（默认: `│`）
---@field thumb_shape_vertical? string 垂直滚动条滑块样式（默认: `█`）
---@field track_shape_horizontal? string 水平滚动条轨道样式（默认: `─`）
---@field thumb_shape_horizontal? string 水平滚动条滑块样式（默认: `█`）
---@field include_scrollbar? boolean 滚动框尺寸设置是否将滚动条包含在内（默认: `true`）
---@field always_show_scrollbar? boolean 滚动条是否常驻显示（默认: `false`）
---@field scroll_step_vertical? integer 垂直滚动步长（默认: `2`）
---@field scroll_step_horizontal? integer 水平滚动步长（默认: `3`）
---@field event_passthrough? boolean 事件是否穿透到下方（默认: `false`）
---@class (exact) tg.WidgetScrollboxDrawOptions
---@field slice_id? string 绘制目标图层切片（默认: `"base"`）
---@class (exact) tg.WidgetScrollboxSetOptions
---@field width? integer 滚动框宽度（默认: 保持原值）
---@field height? integer 滚动框高度（默认: 保持原值）
---@field bg? string|tg.const.color 滚动框背景颜色（默认: 保持原值）
---@field mouse? boolean 是否允许鼠标操作（默认: 保持原值）
---@field wheel_vertical? boolean 是否接受垂直滚轮操作（默认: 保持原值）
---@field wheel_horizontal? boolean 是否接受水平滚轮操作（默认: 保持原值）
---@field scrollbar_swap_vertical? boolean 对调垂直滚动条位置（默认: 保持原值）
---@field scrollbar_swap_horizontal? boolean 对调水平滚动条位置（默认: 保持原值）
---@field track_shape_vertical? string 垂直滚动条轨道样式（默认: 保持原值）
---@field thumb_shape_vertical? string 垂直滚动条滑块样式（默认: 保持原值）
---@field track_shape_horizontal? string 水平滚动条轨道样式（默认: 保持原值）
---@field thumb_shape_horizontal? string 水平滚动条滑块样式（默认: 保持原值）
---@field include_scrollbar? boolean 滚动框尺寸设置是否将滚动条包含在内（默认: 保持原值）
---@field always_show_scrollbar? boolean 滚动条是否常驻显示（默认: 保持原值）
---@field scroll_step_vertical? integer 垂直滚动步长（默认: 保持原值）
---@field scroll_step_horizontal? integer 水平滚动步长（默认: 保持原值）
---@field scroll_offset_vertical? integer|tg.const.scrollbox 垂直已滚动距离（默认: 保持原值）
---@field scroll_offset_horizontal? integer|tg.const.scrollbox 水平已滚动距离（默认: 保持原值）
---@field event_passthrough? boolean 事件是否穿透到下方（默认: 保持原值）

---`widget.scrollbox` 用于设置滚动框。
---@class tg.WidgetScrollboxLib
---@field TO_TOP tg.const.scrollbox 垂直滚动到顶部。 等值: `"to_top"`
---@field TO_BOTTOM tg.const.scrollbox 垂直滚动到底部。 等值: `"to_bottom"`
---@field TO_LEFT tg.const.scrollbox 水平滚动到最左侧。 等值: `"to_left"`
---@field TO_RIGHT tg.const.scrollbox 水平滚动到最右侧。 等值: `"to_right"`
widget.scrollbox = {}

---创建一个滚动框对象。
---@param width integer 滚动框宽度
---@param height integer 滚动框高度
---@param options? tg.WidgetScrollboxCreateOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 滚动框图层切片 ID
function widget.scrollbox.create(width, height, options) end

---删除指定滚动框。
---@param id string 滚动框图层切片 ID
---@return boolean # 删除是否成功
function widget.scrollbox.delete(id) end

---删除所有滚动框。
---@return boolean # 删除是否成功
function widget.scrollbox.clear() end

---获取所有滚动框信息。
---@return table # 所有滚动框信息的混合表
function widget.scrollbox.list() end

---返回当前滚动框的总数。
---@return integer # 滚动框总数
function widget.scrollbox.count() end

---绘制滚动框。
---@param id string 滚动框图层切片 ID
---@param x integer 滚动框左上角位置的 x 坐标
---@param y integer 滚动框左上角位置的 y 坐标
---@param options? tg.WidgetScrollboxDrawOptions 可选配置表（可省略或传入空表 `{}`）
function widget.scrollbox.draw(id, x, y, options) end

---模拟滚动滚动框。
---@param id string 滚动框图层切片 ID
---@param scroll_times_vertical integer|tg.const.scrollbox 垂直滚动次数
---@param scroll_times_horizontal integer|tg.const.scrollbox 水平滚动次数
---@return boolean # 对象存在且滚动请求已受理
function widget.scrollbox.scroll(id, scroll_times_vertical, scroll_times_horizontal) end

---修改滚动框的参数。
---@param id string 滚动框 ID
---@param options? tg.WidgetScrollboxSetOptions 可选配置表（可省略或传入空表 `{}`）
---@return boolean # 修改是否成功
function widget.scrollbox.set(id, options) end

---获取滚动框的完整信息表。
---@param id string 滚动框图层切片 ID
---@return table # 该滚动框信息对象表
function widget.scrollbox.get_info(id) end

---检查滚动框是否存在。
---@param id string 滚动框图层切片 ID
---@return boolean # 该滚动框是否存在
function widget.scrollbox.exists(id) end
