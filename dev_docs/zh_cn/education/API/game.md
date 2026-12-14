# `game` 库使用教程

## 前言

本文档介绍 `game` 库的三个会话控制方法，说明如何在游戏脚本中主动触发续玩存档、最佳记录更新与退出游戏。

---

## 目录

| 章节                         | 说明                                     | 索引                                              |
| ---------------------------- | ---------------------------------------- | ------------------------------------------------- |
| 三个控制方法                 | 续玩存档、最佳记录与退出的对应关系       | [三个控制方法](#三个控制方法)                     |
| 示例一：响应动作触发保存与退出 | 逐步骤实现快捷键保存与安全退出           | [示例一：响应动作触发保存与退出](#示例一响应动作触发保存与退出) |
| 示例二：破纪录时自动更新最佳成绩 | 结合得分判定与结算流程自动触发保存     | [示例二：破纪录时自动更新最佳成绩](#示例二破纪录时自动更新最佳成绩) |
| 常见注意点                   | 仅限游戏会话与回调阶段防重入             | [常见注意点](#常见注意点)                         |

## 链接

| 说明                             | 链接                                                             |
| -------------------------------- | ---------------------------------------------------------------- |
| `game` 库 API 使用文档           | [game](../../api/game.md)                                        |
| 脚本的生命周期循环与回调函数     | [脚本的生命周期循环与回调函数](../../format/LIFECYCLE.md)        |
| 模组游戏包文件结构与配置文件规范 | [模组游戏包文件结构与配置文件规范](../../format/PACKAGE_GAME.md) |

---

## 三个控制方法

| 方法               | 作用                                                   | 前置条件                           |
| ------------------ | ------------------------------------------------------ | ---------------------------------- |
| `game.save_game()` | 请求程序执行 `SaveGame()` 并写入续玩存档槽             | `game.json` 开启 `save_game`       |
| `game.save_best()` | 请求程序执行 `SaveBest()` 并更新游戏列表最佳记录       | `game.json` 开启 `best_score.enable` |
| `game.exit_game()` | 请求结束当前游戏会话并返回程序界面                     | 无                                 |

---

## 示例一：响应动作触发保存与退出

本示例分两步演示在玩家按下保存或退出动作时调用 `game` 库。

### 步骤 1：准备游戏状态与 `SaveGame` 回调

```lua
local state = { stage = 1, score = 120 }

function SaveGame()
  -- 程序响应 game.save_game() 时会调用此回调
  return state
end
```

### 步骤 2：在事件回调中发起保存与退出请求

```lua
function HandleEvent(event)
  if event.type == "action" and event.data.state == "pressed" then
    if event.data.action == "quick_save" then
      game.save_game() -- 仅保存当前进度
    elseif event.data.action == "quit_game" then
      game.save_game() -- 先请求保存，再请求退出
      game.exit_game()
    end
  end
end
```

---

## 示例二：破纪录时自动更新最佳成绩

在结算或得分刷新时比较历史最高分，仅当刷新纪录时调用 `game.save_best()`，避免每帧重复触发磁盘写入：

```lua
local current_score = 0
local best_score = 0

function Init(ctx)
  -- 读取历史最高分
  if ctx.best_data ~= nil and type(ctx.best_data.score) == "number" then
    best_score = ctx.best_data.score
  end
end

local function add_score(points)
  current_score = current_score + points
  if current_score > best_score then
    best_score = current_score
    game.save_best() -- 仅在破纪录时触发最佳记录保存
  end
end

function SaveBest()
  return {
    best_string = "最佳分数：" .. tostring(best_score),
    score = best_score,
  }
end
```

---

## 常见注意点

- `game` 库**仅限游戏脚本调用**，屏保会话调用会抛出 `E_PERMISSION`。
- 禁止在回调中自我重入：`exit_game` 不可在 `Init`/`SaveGame`/`SaveBest` 中调用；`save_game` 不可在 `SaveGame` 中调用；`save_best` 不可在 `SaveBest` 中调用。
- 完整存档校验规则见文档⌊[模组脚本开发安全限制-存档与回调数据校验](../../format/SAFE.md#存档与回调数据校验)⌉。
