# `lifecycle` 库使用教程

## 前言

`lifecycle` 不是通过 `lifecycle.xxx()` 调用的普通函数库，而是程序与脚本之间约定的「生命周期回调函数」。写任何游戏或屏保，第一步都是搭好这几个回调。

---

## 目录

| 章节               | 说明                                 | 索引                                      |
| ------------------ | ------------------------------------ | ----------------------------------------- |
| 为什么需要生命周期 | 认识五个核心回调各自的职责           | [为什么需要生命周期](#为什么需要生命周期) |
| 入门：最小可运行脚本 | 搭出一个能显示文字并移动的最小框架 | [入门：最小可运行脚本](#入门最小可运行脚本) |
| 进阶：区分逻辑帧与渲染帧 | 善用 `Update`、`UpdateFrame` 与存档回调 | [进阶：区分逻辑帧与渲染帧](#进阶区分逻辑帧与渲染帧) |
| 常见注意点         | 新手容易踩的几个小坑                 | [常见注意点](#常见注意点)                 |

## 链接

| 说明                         | 链接                                                     |
| ---------------------------- | -------------------------------------------------------- |
| `lifecycle` 库 API 使用文档  | [lifecycle](../../api/lifecycle.md)                      |
| 脚本的生命周期循环与回调函数 | [脚本的生命周期循环与回调函数](../../format/LIFECYCLE.md) |
| 事件协议规范                 | [事件协议规范](../../format/EVENT.md)                    |

---

## 为什么需要生命周期

在 TUI GAME 里，脚本不需要自己写 `while true` 死循环。程序会按固定节奏自动调用你在全局定义好的回调函数，你只需要把对应的代码放进对应的函数里：

| 回调函数                 | 什么时候被调用             | 适合放什么代码                         |
| ------------------------ | -------------------------- | -------------------------------------- |
| `Init(ctx)`              | 启动时调用一次             | 读取初始画布尺寸、初始化状态与存档数据 |
| `HandleEvent(event)`     | 收到输入或异步结果时调用   | 处理按键、鼠标、计时器、文件加载结果   |
| `Update(dt)`             | 固定 60 Hz 步长调用        | 物理移动、碰撞判定、得分计算等核心逻辑 |
| `UpdateFrame(dt, alpha)` | 每个渲染帧前调用           | 平滑插值、纯视觉状态更新               |
| `Render()`               | 每帧绘制时调用             | 调用 `draw.*`、组件绘制提交本帧画面    |
| `SaveGame()` / `SaveBest()` | 仅游戏脚本，触发保存时调用 | 返回要写入存档槽或最佳记录的数据       |

---

## 入门：最小可运行脚本

下面是一个完整的最小游戏脚本：启动时记住画布大小，收到动作时移动角色，每帧把角色画到画布上。

```lua
local player = { x = 5, y = 5 }
local canvas_w, canvas_h = 80, 24

function Init(ctx)
  canvas_w = ctx.base.width
  canvas_h = ctx.base.height
end

function HandleEvent(event)
  if event.type == "resize" then
    canvas_w = event.data.width
    canvas_h = event.data.height
  elseif event.type == "action" and event.data.state == "pressed" then
    if event.data.action == "move_right" then
      player.x = math.min({ canvas_w - 1, player.x + 1 })
    elseif event.data.action == "move_left" then
      player.x = math.max({ 0, player.x - 1 })
    end
  end
end

function Update(dt)
end

function UpdateFrame(dt, alpha)
end

function Render()
  draw.text(player.x, player.y, "@", { fg = color.BRIGHT_CYAN })
end
```

---

## 进阶：区分逻辑帧与渲染帧

- **把游戏规则放 `Update(dt)`**：它的 `dt` 稳定按 60 Hz 步进，哪怕玩家屏幕是 30 FPS 或 120 FPS，角色移动速度也完全一致。
- **把绘制全部放 `Render()`**：只负责把当前状态画出来，不要在 `Render()` 里改分数或扣血。
- **需要续玩和排行榜时实现 `SaveGame` / `SaveBest`**：

```lua
local state = { level = 1, score = 0 }

function Init(ctx)
  if ctx.start_mode == "continue" and ctx.continue_data ~= nil then
    state = ctx.continue_data
  end
end

function SaveGame()
  return state
end

function SaveBest()
  return {
    best_string = "最高分：" .. tostring(state.score),
    score = state.score,
  }
end
```

---

## 常见注意点

- `Init`、`HandleEvent`、`Update`、`UpdateFrame`、`Render` 这五个函数都必须定义（即使函数体留空），否则脚本无法启动。
- 屏保脚本不会调用 `SaveGame` 与 `SaveBest`。
- 完整回调流转图与 `ctx` 字段说明见文档⌊[脚本的生命周期循环与回调函数](../../format/LIFECYCLE.md)⌉。
