---@meta tui_game.widget.hitbox
-- Auto-generated from dev_docs/zh_cn/api/widget/hitbox.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.WidgetHitboxCreateOptions
---@field hover_move_event? boolean 鼠标在区域内移动时，是否产生 `hover_moved` 事件（默认: `false`）
---@field drag_event? boolean 按住鼠标拖动时，是否产生 `dragged` 事件（默认: `false`）
---@field event_passthrough? boolean 事件是否穿透到下方（默认: `false`）
---@class (exact) tg.WidgetHitboxDrawOptions
---@field slice_id? string 绘制目标图层切片（默认: `"base"`）
---@class (exact) tg.WidgetHitboxSetOptions
---@field width? integer 鼠标响应区域宽度（默认: 保持原值）
---@field height? integer 鼠标响应区域高度（默认: 保持原值）
---@field hover_move_event? boolean 鼠标在区域内移动时，是否产生 `hover_moved` 事件（默认: 保持原值）
---@field drag_event? boolean 按住鼠标拖动时，是否产生 `dragged` 事件（默认: 保持原值）
---@field event_passthrough? boolean 事件是否穿透到下方（默认: 保持原值）

---`widget.hitbox` 用于设置鼠标响应区域。
---@class tg.WidgetHitboxLib
widget.hitbox = {}

---创建一个鼠标响应区域对象。
---@param width integer 鼠标响应区域宽度
---@param height integer 鼠标响应区域高度
---@param options? tg.WidgetHitboxCreateOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 鼠标响应区域 ID
function widget.hitbox.create(width, height, options) end

---删除指定鼠标响应区域。
---@param id string 鼠标响应区域 ID
---@return boolean # 删除是否成功
function widget.hitbox.delete(id) end

---删除所有鼠标响应区域。
---@return boolean # 删除是否成功
function widget.hitbox.clear() end

---获取所有鼠标响应区域信息。
---@return table # 所有鼠标响应区域信息的混合表
function widget.hitbox.list() end

---返回当前鼠标响应区域的总数。
---@return integer # 鼠标响应区域总数
function widget.hitbox.count() end

---绘制鼠标响应区域。
---@param id string 鼠标响应区域 ID
---@param x integer 鼠标响应区域左上角位置的 x 坐标
---@param y integer 鼠标响应区域左上角位置的 y 坐标
---@param options? tg.WidgetHitboxDrawOptions 可选配置表（可省略或传入空表 `{}`）
function widget.hitbox.draw(id, x, y, options) end

---修改鼠标响应区域的参数。
---@param id string 鼠标响应区域 ID
---@param options? tg.WidgetHitboxSetOptions 可选配置表（可省略或传入空表 `{}`）
---@return boolean # 修改是否成功
function widget.hitbox.set(id, options) end

---获取鼠标响应区域的完整信息表。
---@param id string 鼠标响应区域 ID
---@return table # 该鼠标响应区域信息对象表
function widget.hitbox.get_info(id) end

---检查鼠标响应区域是否存在。
---@param id string 鼠标响应区域 ID
---@return boolean # 该鼠标响应区域是否存在
function widget.hitbox.exists(id) end
