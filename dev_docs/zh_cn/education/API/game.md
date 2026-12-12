# `game` 库使用教程

## 前言

`game` 库用来向程序发起游戏会话级控制请求，一共只有三个方法：主动退出游戏、主动保存续玩存档、主动保存最佳记录。

---

## 目录

| 章节                   | 说明                                       | 索引                                            |
| ---------------------- | ------------------------------------------ | ----------------------------------------------- |
| 三个方法做什么         | 退出、续玩存档与最佳记录的触发方式         | [三个方法做什么](#三个方法做什么)               |
| 入门：通关退出与触发保存 | 在事件或结算阶段主动保存并退出             | [入门：通关退出与触发保存](#入门通关退出与触发保存) |
| 常见注意点             | 会话权限与防重入限制                       | [常见注意点](#常见注意点)                       |

## 链接

| 说明                             | 链接                                                        |
| -------------------------------- | ----------------------------------------------------------- |
| `game` 库 API 使用文档           | [game](../../api/game.md)                                   |
| 脚本的生命周期循环与回调函数     | [脚本的生命周期循环与回调函数](../../format/LIFECYCLE.md)   |
| 模组游戏包文件结构与配置文件规范 | [模组游戏包文件结构与配置文件规范](../../format/PACKAGE_GAME.md) |

---

## 三个方法做什么

| 方法               | 作用                                                         |
| ------------------ | ------------------------------------------------------------ |
| `game.save_game()` | 请求程序调用你的 `SaveGame()` 回调，将返回值存入继续游戏槽位 |
| `game.save_best()` | 请求程序调用你的 `SaveBest()` 回调，更新游戏列表的最佳记录   |
| `game.exit_game()` | 请求结束当前游戏会话并返回程序菜单                           |

> 调用 `game.save_game()` / `game.save_best()` 之前，记得在 `game.json` 中开启对应开关并实现相应回调函数。

---

## 入门：通关退出与触发保存

常见做法是在破纪录时立刻调用 `game.save_best()`，过关节点调用 `game.save_game()`，玩家选择「退出」菜单项时先保存再退出：

```lua
local state = { score = 0, best_score = 0 }

local function on_score_changed(new_score)
  state.score = new_score
  if state.score > state.best_score then
    state.best_score = state.score
    game.save_best()
  end
end

function HandleEvent(event)
  if event.type == "action" and event.data.state == "pressed" then
    if event.data.action == "quick_save" then
      game.save_game()
    elseif event.data.action == "quit_to_menu" then
      game.save_game()
      game.exit_game()
    end
  end
end
```

---

## 常见注意点

- `game` 库**仅限游戏脚本使用**，在屏保脚本中调用会直接报错。
- 注意不要在回调里自我重入：不能在 `Init`、`SaveGame`、`SaveBest` 中调用 `game.exit_game()`；不能在 `SaveGame` 中再调 `game.save_game()`；不能在 `SaveBest` 中再调 `game.save_best()`。
- 存档与最佳记录的数据格式要求见文档⌊[脚本的生命周期循环与回调函数](../../format/LIFECYCLE.md)⌉。
