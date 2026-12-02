---@meta tui_game.random
-- Auto-generated from dev_docs/zh_cn/api/random.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.RandomRandintOptions
---@field min? integer 区间下界（含）（默认: `-2147483648`）
---@field max? integer 区间上界（含）（默认: `2147483647`）
---@class (exact) tg.RandomRandfloatOptions
---@field min? integer|number 区间下界（含）（默认: `0`）
---@field max? integer|number 区间上界（含）（默认: `1`）
---@class (exact) tg.RandomCreateOptions
---@field type? tg.const.random 生成器类型（默认: `random.INT`）
---@field min? integer|number 区间下界（含）（默认: 跟随生成器类型）
---@field max? integer|number 区间上界（含）（默认: 跟随生成器类型）
---@field seed? integer 随机种子（默认: 系统随机生成）
---@field offset? integer 初始序列偏移值（默认: `0`）
---@class (exact) tg.RandomSetOptions
---@field type? tg.const.random 生成器类型（默认: 保持原值）
---@field min? integer|number 区间下界（含）（默认: 保持原值）
---@field max? integer|number 区间上界（含）（默认: 保持原值）
---@field seed? integer 随机种子（默认: 保持原值）
---@field offset? integer 序列偏移值（默认: 保持原值）

---`random` 提供随机数生成和随机数生成器管理。
---@class tg.RandomLib
---@field INT tg.const.random 整数类型随机数生成器。 等值: `"int"`
---@field FLOAT tg.const.random 浮点数类型随机数生成器。 等值: `"float"`
random = {}

---随机生成指定区间的整数。
---@param options? tg.RandomRandintOptions 可选配置表（可省略或传入空表 `{}`）
---@return integer # 区间内的随机整数
function random.randint(options) end

---随机生成指定区间的浮点数。
---@param options? tg.RandomRandfloatOptions 可选配置表（可省略或传入空表 `{}`）
---@return number # 区间内的随机浮点数
function random.randfloat(options) end

---创建一个随机数生成器对象。
---@param options? tg.RandomCreateOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 生成器 ID
function random.create(options) end

---删除指定生成器。
---@param id string 生成器 ID
---@return boolean # 删除是否成功
function random.delete(id) end

---删除所有生成器。
---@return boolean # 删除是否成功
function random.clear() end

---获取所有生成器的信息。
---@return table # 所有生成器信息的混合表
function random.list() end

---返回当前生成器的总数。
---@return integer # 生成器总数
function random.count() end

---使用指定生成器生成一个随机数。
---@param id string 生成器 ID
---@return integer|number # 生成的随机数
function random.generate(id) end

---修改生成器的参数。
---@param id string 生成器 ID
---@param options? tg.RandomSetOptions 可选配置表（可省略或传入空表 `{}`）
---@return boolean # 修改是否成功
function random.set(id, options) end

---获取生成器的完整信息表。
---@param id string 生成器 ID
---@return table # 生成器配置信息对象表
function random.get_info(id) end

---检查生成器是否存在。
---@param id string 生成器 ID
---@return boolean # 是否存在
function random.exists(id) end
