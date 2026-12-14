# `frame` 库使用教程

## 前言

本文档介绍 `frame` 库的渲染帧率控制与帧率监控用法，说明模组包 `target_fps`、脚本设置与玩家全局帧率上限的生效规则，并通过三个示例展示基础限帧、按场景动态切帧以及实时 FPS 面板的实现。

---

## 目录

| 章节                               | 说明                                           | 索引                                                              |
| ---------------------------------- | ---------------------------------------------- | ----------------------------------------------------------------- |
| 核心概念：三层帧率上限与物理帧分离 | 理解目标帧率、玩家上限与固定 60 Hz 逻辑更新    | [核心概念：三层帧率上限与物理帧分离](#核心概念三层帧率上限与物理帧分离) |
| 示例一：为低频画面降低目标帧率     | 逐步骤在 `Init` 中限帧并确认实际生效上限       | [示例一：为低频画面降低目标帧率](#示例一为低频画面降低目标帧率)   |
| 示例二：按场景动态切换与恢复帧率   | 暂停/菜单降帧节能，回到游玩恢复模组包默认帧率  | [示例二：按场景动态切换与恢复帧率](#示例二按场景动态切换与恢复帧率) |
| 示例三：绘制实时 FPS 与上限监控条  | 结合 `get_fps` 与 `get_effective_fps_limit` 展示帧率 | [示例三：绘制实时 FPS 与上限监控条](#示例三绘制实时-fps-与上限监控条) |
| 常见注意点                         | 调用阶段限制、整数校验与隐藏会话行为           | [常见注意点](#常见注意点)                                         |

## 链接

| 说明                             | 链接                                                            |
| -------------------------------- | --------------------------------------------------------------- |
| `frame` 库 API 使用文档          | [frame](../../api/frame.md)                                     |
| `lifecycle` 使用教程             | [lifecycle](./lifecycle.md)                                     |
| 脚本的生命周期循环与回调函数     | [脚本的生命周期循环与回调函数](../../format/LIFECYCLE.md)       |
| 模组游戏包文件结构与配置文件规范 | [模组游戏包文件结构与配置文件规范](../../format/PACKAGE_GAME.md) |
| 模组屏保包文件结构与配置文件规范 | [模组屏保包文件结构与配置文件规范](../../format/PACKAGE_SCREENSAVER.md) |

---

## 核心概念：三层帧率上限与物理帧分离

在 TUI GAME 中，脚本的**物理逻辑帧（`Update`）**与**画面呈现帧（`UpdateFrame` + `Render`）**相互解耦：

- `Update(dt)` 始终以固定 **60 Hz** 频率推进，不受 `frame` 库调节影响；
- `frame` 库控制的是当前会话**可见时的呈现帧率**（游戏与屏保会话各自独立）。

会话的最终生效帧率上限由以下三项共同决定：

| 配置来源                 | 说明                                                              |
| ------------------------ | ----------------------------------------------------------------- |
| 模组包 `target_fps`      | 在 `game.json` 或 `screensaver.json` 中预设的初始目标帧率（可选） |
| `frame.set_target_fps`   | 运行时覆盖当前会话的目标帧率；调用 `reset_target_fps` 恢复继承包配置 |
| 玩家全局帧率设置         | 玩家在程序设置中选定的硬上限，脚本只能调低而无法突破该上限        |

实际生效上限可理解为：

$$\text{effective\_limit} = \min(\text{会话目标帧率},\ \text{玩家全局帧率上限})$$

若双方均未设限，则 `frame.get_effective_fps_limit()` 返回 `math.POSITIVE_INFINITE`。

---

## 示例一：为低频画面降低目标帧率

棋盘、文字冒险或静态时钟屏保不需要高刷新率。本示例分两步在启动时将呈现帧率限制为 15 FPS，并检查最终生效的上限。

### 步骤 1：在 `Init` 中设置目标帧率

`frame` 库不能在脚本顶层加载阶段调用，必须写在生命周期回调内部：

```lua
local effective_cap = 0

function Init(ctx)
  -- 将当前会话的目标呈现帧率设为 15 FPS
  frame.set_target_fps(15)
  -- 读取与玩家全局设置取小值后的最终生效上限
  effective_cap = frame.get_effective_fps_limit()
end
```

### 步骤 2：按实际呈现间隔更新画面并渲染

降低呈现帧率后，`UpdateFrame(dt, alpha)` 收到的 `dt` 会对应真实呈现间隔（约 `1 / 15` 秒），而 `Update(dt)` 仍固定为 `1 / 60` 秒：

```lua
local blink_elapsed = 0
local show_cursor = true

function HandleEvent(event) end
function Update(dt) end

function UpdateFrame(dt, alpha)
  -- 累加真实呈现间隔，每 0.5 秒切换一次光标可见性
  blink_elapsed = blink_elapsed + dt
  if blink_elapsed >= 0.5 then
    blink_elapsed = blink_elapsed - 0.5
    show_cursor = not show_cursor
  end
end

function Render()
  local text = show_cursor and "WAITING FOR MOVE _" or "WAITING FOR MOVE  "
  draw.text(2, 2, text, { fg = color.BRIGHT_WHITE })
  draw.text(2, 4, "FPS Cap: " .. tostring(effective_cap), { fg = color.GRAY })
end
```

【需展示图】![示例一效果](../../image/edu_frame_example_1.gif)

---

## 示例二：按场景动态切换与恢复帧率

动作游戏在暂停菜单中通常画面静止，可在进入暂停时临时降帧以减少终端重绘开销，恢复游玩后再通过 `frame.reset_target_fps()` 回到模组包配置的默认帧率：

```lua
local paused = false
local player_x = 4

function Init(ctx)
  -- 初始沿用 game.json 的 target_fps 配置
end

function HandleEvent(event)
  if event.type == "action" and event.data.state == "pressed" then
    if event.data.action == "pause" then
      paused = not paused
      if paused then
        -- 暂停期间降至 10 FPS，仍可正常响应菜单按键
        frame.set_target_fps(10)
      else
        -- 恢复继承 game.json 中声明的 target_fps（未声明则跟随玩家设置）
        frame.reset_target_fps()
      end
    end
  end
end

function Update(dt)
  if not paused then
    player_x = (player_x + 15 * dt) % 40
  end
end

function UpdateFrame(dt, alpha) end

function Render()
  draw.text(math.floor(player_x), 4, "@", { fg = color.BRIGHT_CYAN })
  if paused then
    draw.text(4, 2, "[ PAUSED ]", { fg = color.BRIGHT_YELLOW, bold = true })
  end
end
```

【需展示图】![示例二效果](../../image/edu_frame_example_2.gif)

---

## 示例三：绘制实时 FPS 与上限监控条

开发或调试高帧率动效时，可以结合 `frame.get_fps()`、`frame.get_target_fps()` 与 `frame.get_effective_fps_limit()` 在画布角落显示帧率状态：

```lua
local canvas_w = 80

-- 将目标/上限值格式化为易读文本（处理 nil 与正无穷）
local function format_limit(limit)
  if limit == nil then
    return "inherit"
  end
  if limit == math.POSITIVE_INFINITE then
    return "unlimited"
  end
  return tostring(limit)
end

function Init(ctx)
  canvas_w = ctx.base.width
  -- 请求不限制脚本侧帧率，完全以玩家全局上限与终端速度为准
  frame.set_target_fps(math.POSITIVE_INFINITE)
end

function HandleEvent(event)
  if event.type == "resize" then
    canvas_w = event.data.width
  end
end

function Update(dt) end
function UpdateFrame(dt, alpha) end

function Render()
  -- 读取当前平滑实测 FPS 与生效上限
  local fps = frame.get_fps()
  local target = format_limit(frame.get_target_fps())
  local limit = format_limit(frame.get_effective_fps_limit())
  local hud = string.format("FPS: %5.1f | Target: %s | Cap: %s", fps, target, limit)

  local x = align.left_top(measurement.width(hud), 1, align.RIGHT_TOP).x
  draw.text(math.max({ 0, x }), 0, hud, { fg = color.BRIGHT_GREEN })
end
```

【需展示图】![示例三效果](../../image/edu_frame_example_3.gif)

---

## 常见注意点

- **阶段限制（`E_PHASE`）**：`frame` 库全部 5 个方法均不可在顶层加载阶段或非回调期间调用；其中 `set_target_fps` 与 `reset_target_fps` 亦禁止在 `effect` 着色器回调、`SaveGame` 和 `SaveBest` 中调用（3 个查询方法在这些回调中可用）。
- **参数严格校验**：`set_target_fps` 仅接受 $[1, 240]$ 整数或 `math.POSITIVE_INFINITE`，传入浮点数（如 `60.0`）会抛出类型错误。
- **实测 FPS 的冷启动与重置**：刚启动尚未完成 2 帧呈现前，或窗口/覆盖屏切换导致当前会话重新接管画面时，`frame.get_fps()` 会重置为 `0.0`，随后随新帧呈现逐步收敛。
- **不阻塞事件处理**：即使将呈现帧率调低至 `1` FPS，事件投递与 `Update` 仍按 60 Hz 节奏独立运行，不会造成按键吞丢。
