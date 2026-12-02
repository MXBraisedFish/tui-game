---@meta tui_game.animation
-- Auto-generated from dev_docs/zh_cn/api/animation.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.AnimationCreateOptions
---@field easing? table|function|tg.const.animation 插值函数（默认: `animation.STEP`）
---@field reverse_easing? table|function|tg.const.animation 反向插值函数（默认: `{}`）
---@field callback_easing? table|function|tg.const.animation 默认回退插值函数（默认: `animation.STEP`）
---@field callback_reverse_easing? table|function|tg.const.animation 反向回退插值函数（默认: `{}`）
---@field delay? integer|number 首次启动延迟时长（秒）（默认: `0`）
---@field loop? boolean 是否循环（默认: `false`）
---@field interval? integer|number 循环之间间隔时长（秒）（默认: `0`）
---@field ["repeat"]? integer|tg.const.math 循环次数（默认: `math.POSITIVE_INFINITE`）
---@field direction? tg.const.animation 播放方向（默认: `animation.NORMAL`）
---@field fill_mode? tg.const.animation 播放结束后的取值位置（默认: `animation.FORWARDS`）
---@class (exact) tg.AnimationSampleOptions
---@field key? string|nil 获取指定的参数插值结果（默认: `nil`）
---@class (exact) tg.AnimationSetOptions
---@field duration? integer|number 总时长（秒）（默认: 保持原值）
---@field keyframes? table 参数关键帧轨道（默认: 保持原值）
---@field easing? table|function|tg.const.animation 插值函数（默认: 保持原值）
---@field reverse_easing? table|function|tg.const.animation 反向插值函数（默认: 保持原值）
---@field callback_easing? table|function|tg.const.animation 默认回退插值函数（默认: 保持原值）
---@field callback_reverse_easing? table|function|tg.const.animation 反向回退插值函数（默认: 保持原值）
---@field delay? integer|number 首次启动延迟时长（秒）（默认: 保持原值）
---@field loop? boolean 是否循环（默认: 保持原值）
---@field interval? integer|number 循环之间间隔时长（秒）（默认: 保持原值）
---@field ["repeat"]? integer|tg.const.math 循环次数（默认: 保持原值）
---@field direction? tg.const.animation 播放方向（默认: 保持原值）
---@field fill_mode? tg.const.animation 播放结束后的取值位置（默认: 保持原值）

---`animation` 提供插值轨道引擎。
---@class tg.AnimationLib
---@field STEP tg.const.animation 步进插值函数。 等值: `"step"`
---@field LINEAR tg.const.animation 线性插值函数。 等值: `"linear"`
---@field EASE_IN_QUAD tg.const.animation 缓入快出插值函数。 等值: `"ease_in_quad"`
---@field EASE_OUT_QUAD tg.const.animation 快入缓出插值函数。 等值: `"ease_out_quad"`
---@field EASE_IN_OUT_CUBIC tg.const.animation 慢快慢插值函数。 等值: `"ease_in_out_cubic"`
---@field EASE_IN_OUT_REVERSE_CUBIC tg.const.animation 快慢快插值函数。 等值: `"ease_in_out_reverse_cubic"`
---@field NORMAL tg.const.animation 正向播放。 等值: `"normal"`
---@field REVERSE tg.const.animation 反向播放。 等值: `"reverse"`
---@field ALTERNATE tg.const.animation 正反交替播放。 等值: `"alternate"`
---@field ALTERNATE_REVERSE tg.const.animation 反正交替播放。 等值: `"alternate_reverse"`
---@field FORWARDS tg.const.animation 在间隔期间取当次播放尾帧值。 等值: `"forwards"`
---@field BACKWARDS tg.const.animation 在间隔期间取下次播放首帧值。 等值: `"backwards"`
animation = {}

---创建一个插值轨道引擎对象。
---@param duration integer|number 总时长（秒）
---@param keyframes table 参数关键帧轨道
---@param options? tg.AnimationCreateOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 插值轨道引擎 ID
function animation.create(duration, keyframes, options) end

---删除指定插值轨道引擎。
---@param id string 插值轨道引擎 ID
---@return boolean # 删除是否成功
function animation.delete(id) end

---删除所有插值轨道引擎。
---@return boolean # 删除是否成功
function animation.clear() end

---获取所有插值轨道引擎信息。
---@return table # 所有插值轨道引擎信息的混合表
function animation.list() end

---返回当前插值轨道引擎的总数。
---@return integer # 插值轨道引擎总数
function animation.count() end

---获取当前帧插值计算的结果。
---@param id string 插值计算器 ID
---@param options? tg.AnimationSampleOptions 可选配置表（可省略或传入空表 `{}`）
---@return table|any|nil # 所有参数在当前帧插值计算后的结果对象表; 若填写选填参数 `key`: 指定参数在当前帧插值计算后的结果; 若轨道无任何定义或指定不存在的键: 无插值计算结果
function animation.sample(id, options) end

---开始或继续插值计算。
---@param id string 插值计算器 ID
---@return boolean # 开始或继续是否成功
function animation.play(id) end

---暂停插值计算，保留已经走过的进度。
---@param id string 插值计算器 ID
---@return boolean # 暂停是否成功
function animation.pause(id) end

---清零插值计算进度，回到未启动状态。
---@param id string 插值计算器 ID
---@return boolean # 设置是否成功
function animation.reset(id) end

---清零插值计算进度，然后重新开始。
---@param id string 插值计算器 ID
---@return boolean # 设置是否成功
function animation.replay(id) end

---修改插值轨道引擎的参数。
---@param id string 插值轨道引擎 ID
---@param options? tg.AnimationSetOptions 可选配置表（可省略或传入空表 `{}`）
---@return boolean # 修改是否成功
function animation.set(id, options) end

---获取插值轨道引擎的完整信息表。
---@param id string 插值轨道引擎 ID
---@return table # 该插值轨道引擎信息对象表
function animation.get_info(id) end

---检查插值轨道引擎是否存在。
---@param id string 插值轨道引擎 ID
---@return boolean # 该插值轨道引擎是否存在
function animation.exists(id) end
