# `lifecycle` 库使用教程

## 前言

本文档介绍 `lifecycle` 生命周期回调机制的作用与基本用法，通过三个由浅入深的示例，展示如何搭建最小脚本、分离逻辑帧与渲染帧，以及接入续玩存档和最佳记录。

---

## 目录

| 章节                   | 说明                                       | 索引                                            |
| ---------------------- | ------------------------------------------ | ----------------------------------------------- |
| 回调职责总览           | 认识各生命周期回调的调用时机与职责         | [回调职责总览](#回调职责总览)                   |
| 示例一：最小可运行脚本 | 逐步骤搭建具备输入与绘制能力的最小框架     | [示例一：最小可运行脚本](#示例一最小可运行脚本) |
| 示例二：分离逻辑帧与渲染帧 | 使用 `Update` 与 `UpdateFrame` 稳定控制移动 | [示例二：分离逻辑帧与渲染帧](#示例二分离逻辑帧与渲染帧) |
| 示例三：接入存档与最佳记录 | 实现 `SaveGame` 与 `SaveBest` 回调         | [示例三：接入存档与最佳记录](#示例三接入存档与最佳记录) |
| 常见注意点             | 必需回调与屏保脚本差异                     | [常见注意点](#常见注意点)                       |

## 链接

| 说明                         | 链接                                                      |
| ---------------------------- | --------------------------------------------------------- |
| `lifecycle` 库 API 使用文档  | [lifecycle](../../api/lifecycle.md)                       |
| `frame` 使用教程             | [frame](./frame.md)                                       |
| 脚本的生命周期循环与回调函数 | [脚本的生命周期循环与回调函数](../../format/LIFECYCLE.md) |
| 事件协议规范                 | [事件协议规范](../../format/EVENT.md)                     |

---

## 回调职责总览

在 TUI GAME 中，脚本不需要自行编写主循环，而是通过定义全局回调函数响应程序的调度：

| 回调函数                    | 调用时机                   | 常见职责                               |
| --------------------------- | -------------------------- | -------------------------------------- |
| `Init(ctx)`                 | 启动时调用一次             | 读取初始画布尺寸、恢复存档、初始化状态 |
| `HandleEvent(event)`        | 收到输入或异步结果时调用   | 处理动作、键鼠、计时器与资源加载事件   |
| `Update(dt)`                | 固定 60 Hz 步长调用        | 物理移动、碰撞判定、得分计算           |
| `UpdateFrame(dt, alpha)`    | 当前会话可见时，每个呈现帧的 `Render` 前调用 | 视觉平滑插值与画面状态更新             |
| `Render()`                  | 当前会话可见时，按生效帧率上限调用           | 提交本帧绘制与组件显示指令             |
| `SaveGame()` / `SaveBest()` | 仅游戏脚本，触发保存时调用 | 返回续玩存档数据或最佳记录表           |

---

## 示例一：最小可运行脚本

本示例分三步完成一个可用方向动作控制移动的最小游戏脚本。

### 步骤 1：定义状态与初始化画布尺寸

在 `Init(ctx)` 中记录启动时的画布宽高，并把角色放在画布中央：

```lua
local canvas_w, canvas_h = 80, 24 -- 记录当前画布尺寸
local player = { x = 10, y = 5 }  -- 角色在画布上的格子坐标

function Init(ctx)
  canvas_w = ctx.base.width
  canvas_h = ctx.base.height
  player.x = math.floor(canvas_w / 2)
  player.y = math.floor(canvas_h / 2)
end
```

### 步骤 2：在事件回调中响应尺寸变化与移动动作

在 `HandleEvent(event)` 中处理画布缩放事件，并响应在 `actions.json` 中声明的移动动作：

```lua
function HandleEvent(event)
  -- 窗口变化时同步更新画布尺寸
  if event.type == "resize" then
    canvas_w = event.data.width
    canvas_h = event.data.height
  -- 按下移动动作时更新角色坐标，并限制在画布范围内
  elseif event.type == "action" and event.data.state == "pressed" then
    if event.data.action == "move_right" then
      player.x = math.min({ canvas_w - 1, player.x + 1 })
    elseif event.data.action == "move_left" then
      player.x = math.max({ 0, player.x - 1 })
    end
  end
end
```

### 步骤 3：补齐更新与渲染回调

补全 `Update`、`UpdateFrame` 和 `Render`，在 `Render` 中将角色绘制到画布上：

```lua
function Update(dt)
end

function UpdateFrame(dt, alpha)
end

function Render()
  -- 在角色当前坐标绘制青色 "@" 符号
  draw.text(player.x, player.y, "@", { fg = color.BRIGHT_CYAN, bold = true })
end
```

【需展示图】![示例一效果](../../image/edu_lifecycle_example_1.gif)

---

## 示例二：分离逻辑帧与渲染帧

将位置推进放在固定 60 Hz 的 `Update(dt)` 中，再在 `UpdateFrame(dt, alpha)` 中根据插值进度 `alpha` 计算绘制坐标，可以在不同帧率下保持一致的移动速度：

```lua
local prev_x, curr_x = 2.0, 2.0 -- 上一物理帧与当前物理帧的逻辑位置
local draw_x = 2                -- 实际用于绘制的整数列坐标
local speed = 12.0              -- 每秒移动 12 格

function Init(ctx) end
function HandleEvent(event) end

function Update(dt)
  prev_x = curr_x
  curr_x = curr_x + speed * dt
  if curr_x > 40 then
    prev_x, curr_x = 2.0, 2.0 -- 超出右边界后回到起点
  end
end

function UpdateFrame(dt, alpha)
  -- 使用 alpha 在相邻两帧逻辑位置之间做线性插值
  local smooth_x = prev_x + (curr_x - prev_x) * alpha
  draw_x = math.round(smooth_x)
end

function Render()
  draw.text(draw_x, 4, ">>>", { fg = color.BRIGHT_GREEN })
end
```

【需展示图】![示例二效果](../../image/edu_lifecycle_example_2.gif)

---

## 示例三：接入存档与最佳记录

在 `game.json` 开启存档与最佳记录开关后，可在 `Init` 中读取历史数据，并通过 `SaveGame` 与 `SaveBest` 返回需要保存的表结构：

```lua
local state = { level = 1, score = 0 }
local best_score = 0

function Init(ctx)
  -- 若玩家选择“继续游戏”，从 continue_data 恢复进度
  if ctx.start_mode == "continue" and ctx.continue_data ~= nil then
    state = ctx.continue_data
  end
  -- 读取已有的历史最佳记录
  if ctx.best_data ~= nil and type(ctx.best_data.score) == "number" then
    best_score = ctx.best_data.score
  end
end

function SaveGame()
  -- 返回 JSON 兼容的表作为续玩存档
  return state
end

function SaveBest()
  best_score = math.max({ best_score, state.score })
  return {
    best_string = "最高分：" .. tostring(best_score), -- 展示在游戏列表中的文本
    score = best_score,                                -- 自定义保留字段，供下次 Init 读取
  }
end
```

---

## 常见注意点

- `Init`、`HandleEvent`、`Update`、`UpdateFrame`、`Render` 为必需回调，缺一不可。
- `UpdateFrame` 与 `Render` 仅在当前会话可见时按生效帧率上限调用，且 `dt` 为相邻呈现帧的真实间隔；当会话被覆盖屏遮挡时，仅 `Update` 继续按 60 Hz 推进。调整呈现帧率可见文档⌊[`frame` 库使用教程](./frame.md)⌉。
- 屏保脚本不会调用 `SaveGame` 与 `SaveBest`；游戏脚本在 `SaveGame`、`SaveBest` 与 `effect` 着色器回调中不可修改帧率或重入保存/退出接口。
- 完整回调流程、校验规则与 `ctx` 字段说明见文档⌊[脚本的生命周期循环与回调函数](../../format/LIFECYCLE.md)⌉。
