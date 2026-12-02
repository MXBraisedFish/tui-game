---@meta tui_game.timer
-- Auto-generated from dev_docs/zh_cn/api/timer.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.TimerCreateOptions
---@field delay? integer|number 首次启动延迟时长（秒）（默认: `0`）
---@field loop? boolean 是否循环（默认: `false`）
---@field interval? integer|number 循环之间间隔时长（秒）（默认: `0`）
---@field ["repeat"]? integer|tg.const.math 循环次数（默认: `math.POSITIVE_INFINITE`）
---@class (exact) tg.TimerSetOptions
---@field duration? integer|number 计时时长（秒）（默认: 保持原值）
---@field delay? integer|number 首次启动延迟时长（秒）（默认: 保持原值）
---@field loop? boolean 是否循环（默认: 保持原值）
---@field interval? integer|number 循环之间间隔时长（秒）（默认: 保持原值）
---@field ["repeat"]? integer|tg.const.math 循环次数（默认: 保持原值）

---`timer` 提供计时器管理。
---@class tg.TimerLib
timer = {}

---创建一个计时器。
---@param duration integer|number 计时时长（秒）
---@param options? tg.TimerCreateOptions 可选配置表（可省略或传入空表 `{}`）
---@return string # 计时器 ID
function timer.create(duration, options) end

---删除一个计时器。
---@param id string 计时器 ID
---@return boolean # 删除是否成功
function timer.delete(id) end

---删除所有计时器。
---@return boolean # 删除是否成功
function timer.clear() end

---查看所有计时器的信息。
---@return table # 所有计时器信息的混合表
function timer.list() end

---查看计时器总数。
---@return integer # 计时器总数
function timer.count() end

---开始或继续计时。
---@param id string 计时器 ID
---@return boolean # 开始或继续是否成功
function timer.start(id) end

---暂停计时，保留已经走过的时间。
---@param id string 计时器 ID
---@return boolean # 暂停是否成功
function timer.pause(id) end

---清零计时进度，回到未启动状态。
---@param id string 计时器 ID
---@return boolean # 设置是否成功
function timer.reset(id) end

---清零计时进度，然后重新开始。
---@param id string 计时器 ID
---@return boolean # 设置是否成功
function timer.restart(id) end

---修改一个计时器的参数。
---@param id string 计时器 ID
---@param options? tg.TimerSetOptions 可选配置表（可省略或传入空表 `{}`）
---@return boolean # 修改是否成功
function timer.set(id, options) end

---查看一个计时器的参数和状态。
---@param id string 计时器 ID
---@return table # 计时器配置信息对象表
function timer.get_info(id) end

---检查一个计时器是否还在。
---@param id string 计时器 ID
---@return boolean # 是否存在
function timer.exists(id) end
