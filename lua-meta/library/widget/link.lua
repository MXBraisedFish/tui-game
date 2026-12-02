---@meta tui_game.widget.link
-- Auto-generated from dev_docs/zh_cn/api/widget/link.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.WidgetLinkCreateOptions
---@field fg? string|tg.const.color 前景色（默认: `color.BRIGHT_BLUE`）
---@field bg? string|tg.const.color 背景色（默认: `color.NONE`）
---@field hover_fg? string|tg.const.color 指针悬浮前景色（默认: `color.BRIGHT_BLUE`）
---@field hover_bg? string|tg.const.color 指针悬浮背景色（默认: `color.NONE`）
---@field mouse? boolean 是否允许鼠标操作（默认: `true`）
---@field copy_to_clipboard? boolean 执行后是否复制到剪贴板（默认: `false`）
---@field bold? boolean 粗体（默认: `false`）
---@field italic? boolean 斜体（默认: `false`）
---@field underline? boolean 下划线（默认: `true`）
---@field strike? boolean 删除线（默认: `false`）
---@field blink? boolean 闪烁（默认: `false`）
---@field reverse? boolean 反显（默认: `false`）
---@field hidden? boolean 隐藏（默认: `false`）
---@field dim? boolean 暗淡（默认: `false`）
---@field event_passthrough? boolean 事件是否穿透到下方（默认: `false`）
---@class (exact) tg.WidgetLinkDrawOptions
---@field slice_id? string 绘制目标图层切片（默认: `"base"`）
---@class (exact) tg.WidgetLinkSetOptions
---@field text? string 链接展示文本（默认: 保持原值）
---@field link? string 链接目标（默认: 保持原值）
---@field fg? string|tg.const.color 前景色（默认: 保持原值）
---@field bg? string|tg.const.color 背景色（默认: 保持原值）
---@field hover_fg? string|tg.const.color 指针悬浮前景色（默认: 保持原值）
---@field hover_bg? string|tg.const.color 指针悬浮背景色（默认: 保持原值）
---@field mouse? boolean 是否允许鼠标操作（默认: 保持原值）
---@field copy_to_clipboard? boolean 执行后是否复制到剪贴板（默认: 保持原值）
---@field bold? boolean 粗体（默认: 保持原值）
---@field italic? boolean 斜体（默认: 保持原值）
---@field underline? boolean 下划线（默认: 保持原值）
---@field strike? boolean 删除线（默认: 保持原值）
---@field blink? boolean 闪烁（默认: 保持原值）
---@field reverse? boolean 反显（默认: 保持原值）
---@field hidden? boolean 隐藏（默认: 保持原值）
---@field dim? boolean 暗淡（默认: 保持原值）
---@field event_passthrough? boolean 事件是否穿透到下方（默认: 保持原值）

---`widget.link` 用于设置链接内容。
---@class tg.WidgetLinkLib
widget.link = {}

---创建一个链接内容对象。
---@param text string 链接展示文本
---@param link string 链接目标
---@param options? tg.WidgetLinkCreateOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 链接内容 ID
function widget.link.create(text, link, options) end

---删除指定链接内容。
---@param id string 链接内容 ID
---@return boolean # 删除是否成功
function widget.link.delete(id) end

---删除所有链接内容。
---@return boolean # 删除是否成功
function widget.link.clear() end

---获取所有链接内容信息。
---@return table # 所有链接内容信息的混合表
function widget.link.list() end

---返回当前链接内容的总数。
---@return integer # 链接内容总数
function widget.link.count() end

---绘制链接内容。
---@param id string 链接内容 ID
---@param x integer 链接内容左上角位置的 x 坐标
---@param y integer 链接内容左上角位置的 y 坐标
---@param options? tg.WidgetLinkDrawOptions 可选配置表（可省略或传入空表 `{}`）
function widget.link.draw(id, x, y, options) end

---模拟点击链接内容。
---@param id string 链接内容 ID
---@return boolean # 点击请求是否受理
function widget.link.click(id) end

---修改链接内容的参数。
---@param id string 链接内容 ID
---@param options? tg.WidgetLinkSetOptions 可选配置表（可省略或传入空表 `{}`）
---@return boolean # 修改是否成功
function widget.link.set(id, options) end

---获取链接内容的完整信息表。
---@param id string 链接内容 ID
---@return table # 该链接内容信息对象表
function widget.link.get_info(id) end

---检查链接内容是否存在。
---@param id string 链接内容 ID
---@return boolean # 该链接内容是否存在
function widget.link.exists(id) end
