---@meta tui_game.effect
-- Auto-generated from dev_docs/zh_cn/api/effect.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.EffectCellsOptions
---@field include_continuation_cells? boolean 占位符是否命中宽字符（默认: `false`）
---@field scope? tg.const.effect 作用层级（默认: `effect.CANVAS`）
---@field slice_id? string 作用目标图层切片（默认: `"base"`）
---@class (exact) tg.EffectEffectOptions
---@field process? function 处理函数（默认: `function(char) return char end`）
---@field scope? tg.const.effect 作用层级（默认: `effect.CANVAS`）
---@field include_continuation_cells? boolean 占位符是否命中宽字符（默认: `false`）
---@field slice_id? string 作用目标图层切片（默认: `"base"`）
---@class (exact) tg.EffectCreateOptions
---@field process? function 处理函数（默认: `function(char) return char end`）
---@field scope? tg.const.effect 作用层级（默认: `effect.CANVAS`）
---@field include_continuation_cells? boolean 占位符是否命中宽字符（默认: `false`）
---@class (exact) tg.EffectApplyOptions
---@field slice_id? string 绘制目标图层切片（默认: `"base"`）
---@class (exact) tg.EffectSetOptions
---@field width? integer 作用区域宽度（默认: 保持原值）
---@field height? integer 作用区域高度（默认: 保持原值）
---@field process? function 处理函数（默认: 保持原值）
---@field scope? tg.const.effect 作用层级（默认: 保持原值）
---@field include_continuation_cells? boolean 占位符是否命中宽字符（默认: 保持原值）

---`effect` 提供对画布字符着色器。
---@class tg.EffectLib
---@field CANVAS tg.const.effect 着色器作用于合成后的完整画布。 等值: `"canvas"`
---@field SLICE tg.const.effect 着色器作用于指定图层切片。 等值: `"slice"`
effect = {}

---获取指定区域的所有字符格信息。
---@param x integer 作用区域左上角的 x 坐标
---@param y integer 作用区域左上角的 y 坐标
---@param width integer 作用区域宽度
---@param height integer 作用区域高度
---@param options? tg.EffectCellsOptions 可选配置表（可省略或传入空表 `{}`）
---@return table # 所选区域的所有字符信息
function effect.cells(x, y, width, height, options) end

---使用临时字符着色器作用于区域字符。
---@param x integer 作用区域左上角的 x 坐标
---@param y integer 作用区域左上角的 y 坐标
---@param width integer 作用区域宽度
---@param height integer 作用区域高度
---@param options? tg.EffectEffectOptions 可选配置表（可省略或传入空表 `{}`）
function effect.effect(x, y, width, height, options) end

---创建一个字符着色器对象。
---@param width integer 作用区域宽度
---@param height integer 作用区域高度
---@param options? tg.EffectCreateOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 字符着色器 ID
function effect.create(width, height, options) end

---删除指定字符着色器。
---@param id string 字符着色器 ID
---@return boolean # 删除是否成功
function effect.delete(id) end

---删除所有字符着色器。
---@return boolean # 删除是否成功
function effect.clear() end

---获取所有字符着色器信息。
---@return table # 所有字符着色器信息的混合表
function effect.list() end

---返回当前字符着色器的总数。
---@return integer # 字符着色器总数
function effect.count() end

---应用字符着色器。
---@param id string 字符着色器 ID
---@param x integer 字符着色器左上角位置的 x 坐标
---@param y integer 字符着色器左上角位置的 y 坐标
---@param options? tg.EffectApplyOptions 可选配置表（可省略或传入空表 `{}`）
function effect.apply(id, x, y, options) end

---修改字符着色器的参数。
---@param id string 字符着色器 ID
---@param options? tg.EffectSetOptions 可选配置表（可省略或传入空表 `{}`）
---@return boolean # 修改是否成功
function effect.set(id, options) end

---获取字符着色器的完整信息表。
---@param id string 字符着色器 ID
---@return table # 该字符着色器信息对象表
function effect.get_info(id) end

---检查字符着色器是否存在。
---@param id string 字符着色器 ID
---@return boolean # 该字符着色器是否存在
function effect.exists(id) end
