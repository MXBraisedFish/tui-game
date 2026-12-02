---@meta tui_game.game
-- Auto-generated from dev_docs/zh_cn/api/game.md
-- Do not edit manually; regenerate with tools/generate_lua_meta.py.

---`game` 提供退出游戏、保存继续游戏数据和保存最佳记录的控制。
---@class tg.GameLib
game = {}

---请求结束当前游戏脚本。
---限制: 仅游戏脚本可用。
function game.exit_game() end

---请求执行一次 `SaveGame` 回调。
---限制: 仅游戏脚本可用。
---限制: 游戏包 `game.json` 配置文件字段 `save_game` 为 `true`。
function game.save_game() end

---请求执行一次 `SaveBest` 回调。
---限制: 仅游戏脚本可用。
---限制: 游戏包 `game.json` 配置文件字段 `best_score.enable` 为 `true`。
function game.save_best() end
