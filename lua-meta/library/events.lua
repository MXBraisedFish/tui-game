---@meta tui_game.events
-- Auto-generated from dev_docs/zh_cn/api/events.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---`events` 提供对当前游戏输入动作队列的控制。
---@class tg.EventsLib
events = {}

---将本帧剩余等待处理的输入动作留到后续帧处理。
---限制: 仅游戏脚本可用。
---限制: 需开启调试模式。
function events.skip_actions() end

---清除当前等待处理的输入动作。
---限制: 仅游戏脚本可用。
---限制: 需开启调试模式。
function events.clear_actions() end

---启用游戏失焦时的释放事件补发。
---限制: 仅游戏脚本可用。
---@return boolean # 设置是否成功
function events.enable_focus_release_events() end

---关闭游戏失焦时的释放事件补发。
---限制: 仅游戏脚本可用。
---@return boolean # 设置是否成功
function events.disable_focus_release_events() end
