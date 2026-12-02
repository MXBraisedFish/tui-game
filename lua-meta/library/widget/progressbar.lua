---@meta tui_game.widget.progressbar
-- Auto-generated from dev_docs/zh_cn/api/widget/progressbar.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.WidgetProgressbarCreateOptions
---@field completed_ratio? integer|number 已完成部分占比（默认: `0`）
---@field completed_shape? string 已完成部分进度条形状（默认: `"█"`）
---@field completed_fg? string|tg.const.color 已完成部分进度条颜色（默认: `color.GREEN`）
---@field preview_ratio? integer|number 预完成部分占比（默认: `0`）
---@field preview_shape? string 预完成部分进度条形状（默认: `"█"`）
---@field preview_fg? string|tg.const.color 预完成部分进度条颜色（默认: `color.BRIGHT_BLUE`）
---@field remaining_shape? string 未完成部分进度条形状（默认: `"─"`）
---@field remaining_fg? string|tg.const.color 未完成部分进度条颜色（默认: `color.WHITE`）
---@field fill_direction? tg.const.align 填充方向（默认: `align.LEFT`）
---@class (exact) tg.WidgetProgressbarDrawOptions
---@field slice_id? string 绘制目标图层切片（默认: `"base"`）
---@class (exact) tg.WidgetProgressbarSetOptions
---@field width? integer 进度条宽度（默认: 保持原值）
---@field completed_ratio? integer|number 已完成部分占比（默认: 保持原值）
---@field completed_shape? string 已完成部分进度条形状（默认: 保持原值）
---@field completed_fg? string|tg.const.color 已完成部分进度条颜色（默认: 保持原值）
---@field preview_ratio? integer|number 预完成部分占比（默认: 保持原值）
---@field preview_shape? string 预完成部分进度条形状（默认: 保持原值）
---@field preview_fg? string|tg.const.color 预完成部分进度条颜色（默认: 保持原值）
---@field remaining_shape? string 未完成部分进度条形状（默认: 保持原值）
---@field remaining_fg? string|tg.const.color 未完成部分进度条颜色（默认: 保持原值）
---@field fill_direction? tg.const.align 填充方向（默认: 保持原值）

---`widget.progressbar` 用于设置进度条。
---@class tg.WidgetProgressbarLib
widget.progressbar = {}

---创建一个进度条对象。
---@param width integer 进度条宽度
---@param options? tg.WidgetProgressbarCreateOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 进度条 ID
function widget.progressbar.create(width, options) end

---删除指定进度条。
---@param id string 进度条 ID
---@return boolean # 删除是否成功
function widget.progressbar.delete(id) end

---删除所有进度条。
---@return boolean # 删除是否成功
function widget.progressbar.clear() end

---获取所有进度条信息。
---@return table # 所有进度条信息的混合表
function widget.progressbar.list() end

---返回当前进度条的总数。
---@return integer # 进度条总数
function widget.progressbar.count() end

---绘制进度条。
---@param id string 进度条 ID
---@param x integer 进度条左上角位置的 x 坐标
---@param y integer 进度条左上角位置的 y 坐标
---@param options? tg.WidgetProgressbarDrawOptions 可选配置表（可省略或传入空表 `{}`）
function widget.progressbar.draw(id, x, y, options) end

---修改进度条的参数。
---@param id string 进度条 ID
---@param options? tg.WidgetProgressbarSetOptions 可选配置表（可省略或传入空表 `{}`）
---@return boolean # 修改是否成功
function widget.progressbar.set(id, options) end

---获取进度条的完整信息表。
---@param id string 进度条 ID
---@return table # 该进度条信息对象表
function widget.progressbar.get_info(id) end

---检查进度条是否存在。
---@param id string 进度条 ID
---@return boolean # 该进度条是否存在
function widget.progressbar.exists(id) end
