---@meta tui_game.slice
-- Auto-generated from dev_docs/zh_cn/api/slice.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.SliceCreateOptions
---@field bg? string|tg.const.color 图层切片背景颜色（默认: `color.NONE`）
---@field layer? integer 图层切片层级（默认: 自动向上递增）
---@field event_passthrough? boolean 本层没有控件命中时，是否允许控件事件穿透到下层（默认: `false`）
---@class (exact) tg.SliceSetOptions
---@field width? integer 图层切片宽度（默认: 保持原值）
---@field height? integer 图层切片高度（默认: 保持原值）
---@field bg? string|tg.const.color 图层切片背景颜色（默认: 保持原值）
---@field layer? integer 图层切片层级（默认: 保持原值）
---@field event_passthrough? boolean 本层没有控件命中时，是否允许控件事件穿透到下层（默认: 保持原值）

---`slice` 用于创建和管理图层切片对象。
---@class tg.SliceLib
slice = {}

---创建一个图层切片对象。
---@param width integer 图层切片宽度
---@param height integer 图层切片高度
---@param options? tg.SliceCreateOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 图层切片 ID
function slice.create(width, height, options) end

---删除指定图层切片。
---@param id string 图层切片 ID
---@return boolean # 删除是否成功
function slice.delete(id) end

---删除所有图层切片。
---@return boolean # 删除是否成功
function slice.clear() end

---获取所有图层切片信息。
---@return table # 所有图层切片信息的混合表
function slice.list() end

---返回当前图层切片的总数。
---@return integer # 图层切片总数
function slice.count() end

---绘制图层切片。
---@param id string 图层切片 ID
---@param x integer 图层切片左上角位置的 x 坐标
---@param y integer 图层切片左上角位置的 y 坐标
function slice.draw(id, x, y) end

---修改图层切片的参数。
---@param id string 图层切片 ID
---@param options? tg.SliceSetOptions 可选配置表（可省略或传入空表 `{}`）
---@return boolean # 修改是否成功
function slice.set(id, options) end

---获取图层切片的完整信息表。
---@param id string 图层切片 ID
---@return table # 该图层切片信息对象表
function slice.get_info(id) end

---检查图层切片是否存在。
---@param id string 图层切片 ID
---@return boolean # 该图层切片是否存在
function slice.exists(id) end
