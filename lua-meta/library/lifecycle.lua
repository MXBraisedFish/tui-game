---@meta tui_game.lifecycle
-- TUI GAME script lifecycle callbacks and runtime context / event structures.

---@class tg.BaseSurfaceInfo
---@field width integer 基础图层切片宽度（终端字符格）
---@field height integer 基础图层切片高度（终端字符格）

---@class tg.InitContext
---@field package_id string 模组包 ID
---@field package_type "game"|"screensaver" 模组包类型
---@field base tg.BaseSurfaceInfo 基础图层切片状态信息
---@field api_version integer API 版本（当前为 1）
---@field start_mode "new"|"continue" 游戏启动模式
---@field continue_data? any 继续游戏数据（来自此前 `SaveGame` 保存的数据）
---@field best_data? table 最佳记录数据（来自此前 `SaveBest` 保存的数据）

---@alias tg.EventType
---| "action"
---| "key"
---| "input"
---| "mouse"
---| "resize"
---| "focus"
---| "overlay_started"
---| "overlay_stopped"
---| "timer"
---| "animation"
---| "file"
---| "image"
---| "i18n"
---| "hitbox"
---| "link"
---| "markdown"
---| "scroll_box"

---@class tg.Event
---@field type tg.EventType 事件类型
---@field sequence integer 事件全局序号
---@field frame integer 运行时系统帧序号
---@field data table<string, any> 事件数据

---@class tg.SaveBestResult
---@field best_string string|table 用于游戏列表展示的最佳记录文本（字符串或 text/i18n 文本对象表）
---@field [string] any 其余需要保存的 JSON 兼容字段

---初始化游戏或屏保（必需生命周期回调）。
---@type nil|fun(ctx: tg.InitContext)
Init = nil

---事件处理（必需生命周期回调）。
---@type nil|fun(event: tg.Event)
HandleEvent = nil

---物理帧更新，固定步长 1/60 秒调用（必需生命周期回调）。
---@type nil|fun(dt: number)
Update = nil

---帧更新，随系统渲染帧调用（必需生命周期回调）。
---@type nil|fun(dt: number, alpha: number)
UpdateFrame = nil

---绘制当前画面（必需生命周期回调）。
---@type nil|fun()
Render = nil

---保存游戏数据，仅当 `game.json` 中 `save_game` 为 `true` 时使用。
---@type nil|fun(): any
SaveGame = nil

---保存最佳记录数据，仅当 `game.json` 中 `best_score.enable` 为 `true` 时使用。
---@type nil|fun(): tg.SaveBestResult|nil
SaveBest = nil
