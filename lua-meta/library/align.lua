---@meta tui_game.align
-- Auto-generated from dev_docs/zh_cn/api/align.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.AlignResolveXOptions
---@field offset_x? integer 锚点上的水平偏移（默认: `0`）
---@field anchor_x? integer 自定义水平锚点（默认: 图层切片锚点）
---@field slice_id? string 目标图层切片（默认: `"base"`）
---@class (exact) tg.AlignResolveYOptions
---@field offset_y? integer 锚点上的垂直偏移（默认: `0`）
---@field anchor_y? integer 自定义垂直锚点（默认: 图层切片锚点）
---@field slice_id? string 目标图层切片（默认: `"base"`）
---@class (exact) tg.AlignResolveRectOptions
---@field offset_x? integer 锚点上的水平偏移（默认: `0`）
---@field offset_y? integer 锚点上的垂直偏移（默认: `0`）
---@field anchor_x? integer 自定义水平锚点（默认: 图层切片锚点）
---@field anchor_y? integer 自定义垂直锚点（默认: 图层切片锚点）
---@field slice_id? string 目标图层切片（默认: `"base"`）

---`align` 用于计算绘制坐标。
---@class tg.AlignLib
---@field AUTO tg.const.align 自动对齐模式。 等值: `"auto"`
---@field LEFT tg.const.align 左对齐模式。 等值: `"left"`
---@field HORIZONTAL_CENTER tg.const.align 水平居中模式。 等值: `"horizontal_center"`
---@field RIGHT tg.const.align 右对齐模式。 等值: `"right"`
---@field TOP tg.const.align 顶部对齐模式。 等值: `"top"`
---@field VERTICAL_CENTER tg.const.align 垂直居中模式。 等值: `"vertical_center"`
---@field BOTTOM tg.const.align 底部对齐模式。 等值: `"bottom"`
---@field CENTER tg.const.align 双向居中模式。 等值: `"center"`
align = {}

---根据元素宽度与水平对齐方式，计算文本左边缘的 x 坐标。
---@param width integer 文本宽度
---@param horizontal_align tg.const.align 水平对齐方式
---@param options? tg.AlignResolveXOptions 可选配置表（可省略或传入空表 `{}`）
---@return integer # 绘制起始水平坐标
function align.resolve_x(width, horizontal_align, options) end

---根据元素高度与垂直对齐方式，计算文本上边缘的 y 坐标。
---@param height integer 文本高度
---@param vertical_align tg.const.align 垂直对齐方式
---@param options? tg.AlignResolveYOptions 可选配置表（可省略或传入空表 `{}`）
---@return integer # 绘制起始垂直坐标
function align.resolve_y(height, vertical_align, options) end

---根据元素宽度与高度、水平对齐方式和垂直对齐方式，计算文本左边缘的 x 坐标、文本上边缘的 y 坐标。
---@param width integer 文本宽度
---@param height integer 文本高度
---@param horizontal_align tg.const.align 水平对齐方式
---@param vertical_align tg.const.align 垂直对齐方式
---@param options? tg.AlignResolveRectOptions 可选配置表（可省略或传入空表 `{}`）
---@return integer x 绘制起始水平坐标
---@return integer y 绘制起始垂直坐标
function align.resolve_rect(width, height, horizontal_align, vertical_align, options) end
