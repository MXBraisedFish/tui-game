---@meta tui_game.widget.markdown
-- Auto-generated from dev_docs/zh_cn/api/widget/markdown.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.WidgetMarkdownCreateOptions
---@field scroll_step_vertical? integer 垂直滚动步长（默认: `2`）
---@field scroll_step_horizontal? integer 水平滚动步长（默认: `3`）
---@field allow_overflow? boolean 是否允许超宽内容保持原行宽并横向滚动（默认: `false`）
---@field event_passthrough? boolean 事件是否穿透到下方（默认: `false`）
---@class (exact) tg.WidgetMarkdownDrawOptions
---@field slice_id? string 绘制目标图层切片（默认: `"base"`）
---@class (exact) tg.WidgetMarkdownScrollOptions
---@field scroll_times_horizontal? integer|tg.const.scrollbox 水平滚动次数（默认: `0`）
---@class (exact) tg.WidgetMarkdownSetOptions
---@field width? integer Markdown 文档宽度（默认: 保持原值）
---@field height? integer Markdown 文档高度（默认: 保持原值）
---@field markdown? string Markdown 文档内容（默认: 保持原值）
---@field scroll_step_vertical? integer 垂直滚动步长（默认: 保持原值）
---@field scroll_step_horizontal? integer 水平滚动步长（默认: 保持原值）
---@field scroll_offset_vertical? integer|tg.const.scrollbox 垂直绝对偏移（默认: 保持原值）
---@field scroll_offset_horizontal? integer|tg.const.scrollbox 水平绝对偏移（默认: 保持原值）
---@field allow_overflow? boolean 是否允许超宽内容保持原行宽并横向滚动（默认: 保持原值）
---@field event_passthrough? boolean 事件是否穿透到下方（默认: 保持原值）

---`widget.markdown` 用于设置 Markdown 文档。
---@class tg.WidgetMarkdownLib
widget.markdown = {}

---将 Markdown 文档内容转换为富文本。
---@param markdown string Markdown 文档内容
---@return string # 转换后的富文本内容
function widget.markdown.markdown_to_rich_text(markdown) end

---创建一个 Markdown 文档对象。
---@param width integer Markdown 文档宽度
---@param height integer Markdown 文档高度
---@param markdown string Markdown 文档内容
---@param options? tg.WidgetMarkdownCreateOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # Markdown 文档 ID
function widget.markdown.create(width, height, markdown, options) end

---删除指定 Markdown 文档。
---@param id string Markdown 文档 ID
---@return boolean # 删除是否成功
function widget.markdown.delete(id) end

---删除所有 Markdown 文档。
---@return boolean # 删除是否成功
function widget.markdown.clear() end

---获取所有 Markdown 文档信息。
---@return table # 所有 Markdown 文档信息的混合表
function widget.markdown.list() end

---返回当前 Markdown 文档的总数。
---@return integer # Markdown 文档总数
function widget.markdown.count() end

---绘制 Markdown 文档。
---@param id string Markdown 文档 ID
---@param x integer Markdown 文档左上角位置的 x 坐标
---@param y integer Markdown 文档左上角位置的 y 坐标
---@param options? tg.WidgetMarkdownDrawOptions 可选配置表（可省略或传入空表 `{}`）
function widget.markdown.draw(id, x, y, options) end

---模拟滚动 Markdown 文档。
---@param id string Markdown 文档 ID
---@param scroll_times_vertical integer|tg.const.scrollbox 垂直滚动次数
---@param options? tg.WidgetMarkdownScrollOptions 可选配置表（可省略或传入空表 `{}`）
---@return boolean # 对象存在且滚动请求已受理
function widget.markdown.scroll(id, scroll_times_vertical, options) end

---修改 Markdown 文档的参数。
---@param id string Markdown 文档 ID
---@param options? tg.WidgetMarkdownSetOptions 可选配置表（可省略或传入空表 `{}`）
---@return boolean # 修改是否成功
function widget.markdown.set(id, options) end

---获取 Markdown 文档的完整信息表。
---@param id string Markdown 文档 ID
---@return table|nil # 该 Markdown 文档存在时: 该 Markdown 文档信息对象表; 该 Markdown 文档不存在时: 不存在该 Markdown 文档
function widget.markdown.get_info(id) end

---检查 Markdown 文档是否存在。
---@param id string Markdown 文档 ID
---@return boolean # 该 Markdown 文档是否存在
function widget.markdown.exists(id) end
