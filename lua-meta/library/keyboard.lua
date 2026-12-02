---@meta tui_game.keyboard
-- Auto-generated from dev_docs/zh_cn/api/keyboard.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---`keyboard` 用于控制键盘动作事件。
---@class tg.KeyboardLib
keyboard = {}

---启用接收动作事件。
---限制: 仅游戏脚本可用。
---@return boolean # 设置是否成功
function keyboard.enable_action_event() end

---关闭接收动作事件。
---限制: 仅游戏脚本可用。
---@return boolean # 设置是否成功
function keyboard.disable_action_event() end

---开始接收原始按键事件。
---限制: 仅游戏脚本可用。
---@return boolean # 设置是否成功
function keyboard.enable_key_event() end

---关闭接收原始按键事件。
---限制: 仅游戏脚本可用。
---@return boolean # 设置是否成功
function keyboard.disable_key_event() end
