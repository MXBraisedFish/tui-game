---@meta tui_game.ime
-- Auto-generated from dev_docs/zh_cn/api/ime.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---@class (exact) tg.ImeUnlockOptions
---@field restore_ime? boolean 是否恢复锁定前的输入法（默认: `true`）

---`ime` 用于控制输入法。
---@class tg.ImeLib
ime = {}

---锁定输入法。
---限制: 仅游戏脚本可用。
---@return boolean # 锁定是否成功
function ime.lock() end

---解锁输入法。
---限制: 仅游戏脚本可用。
---@param options? tg.ImeUnlockOptions 可选配置表（可省略或传入空表 `{}`）
---@return boolean # 解锁是否成功
function ime.unlock(options) end

---启用接收终端提交的文字。
---限制: 仅游戏脚本可用。
---@return boolean # 设置是否成功
function ime.enable_input_event() end

---关闭接收终端提交的文字。
---限制: 仅游戏脚本可用。
---@return boolean # 设置是否成功
function ime.disable_input_event() end

---将文字写入系统剪贴板。
---限制: 仅游戏脚本可用。
---@param text string 写入剪贴板的文字
---@return boolean # 写入是否成功
function ime.write_clipboard(text) end
