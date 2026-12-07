---@meta tui_game.mouse
-- Auto-generated from dev_docs/zh_cn/api/mouse.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---`mouse` 用于控制原生鼠标事件。
---@class tg.MouseLib
mouse = {}

---启用接收原生鼠标事件。
---限制: 仅游戏脚本可用。
---@return boolean # 设置是否成功
function mouse.enable_mouse_event() end

---关闭接收原生鼠标事件，并丢弃尚未投递的 `mouse` 事件。
---限制: 仅游戏脚本可用。
---@return boolean # 设置是否成功
function mouse.disable_mouse_event() end
