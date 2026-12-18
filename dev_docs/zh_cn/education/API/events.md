# `events` 库使用教程

## 前言

本文档介绍 `events` 库的用途与使用方式，说明如何控制窗口失焦时的自动释放事件补发，以及如何在调试模式下管理待处理的动作事件队列。

---

## 目录

| 章节                         | 说明                                       | 索引                                              |
| ---------------------------- | ------------------------------------------ | ------------------------------------------------- |
| 适用场景                     | 失焦防卡键开关与调试期动作队列控制         | [适用场景](#适用场景)                             |
| 示例一：自定义失焦重置逻辑   | 逐步骤关闭自动释放补发并手动清理按键状态   | [示例一：自定义失焦重置逻辑](#示例一自定义失焦重置逻辑) |
| 示例二：调试期清理积压动作   | 在状态切换时清空或延后本帧剩余动作         | [示例二：调试期清理积压动作](#示例二调试期清理积压动作) |
| 常见注意点                   | 调试模式前提与收尾释放事件保护             | [常见注意点](#常见注意点)                         |

## 链接

| 说明                     | 链接                                         |
| ------------------------ | -------------------------------------------- |
| `events` 库 API 使用文档 | [events](../../api/events.md)                |
| 事件协议规范             | [事件协议规范](../../format/EVENT.md)        |
| 模组脚本开发安全限制     | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 适用场景

- **失焦释放事件开关（`set_focus_release_events` / `get_focus_release_events`）**：默认开启。窗口失焦时，程序会自动为仍处于按下状态的按键与动作补发释放事件以防卡键；若脚本希望在 `focus` 事件里自行重置全部输入状态，可传入 `false` 关闭，并可随时通过 `get_focus_release_events()` 查询当前状态。
- **动作队列控制（`clear_actions` / `skip_actions`，仅调试模式生效）**：用于调试时清空排队中的普通动作，或将本帧剩余动作延后至下一帧处理。

---

## 示例一：自定义失焦重置逻辑

本示例分两步关闭自动补发，并在窗口失去焦点时统一清空所有方向键状态。

### 步骤 1：在初始化时关闭自动补发

```lua
local held = { left = false, right = false } -- 记录当前按住的方向状态

function Init(ctx)
  -- 关闭程序在失焦时自动补发的释放事件
  events.set_focus_release_events(false)
end
```

### 步骤 2：在 `focus` 事件中统一重置状态

```lua
function HandleEvent(event)
  -- 窗口失焦时手动清空按住状态并暂停游戏
  if event.type == "focus" and not event.data.gained then
    held.left = false
    held.right = false
  elseif event.type == "action" then
    local is_down = (event.data.state == "pressed" or event.data.state == "held")
    if event.data.action == "move_left" then
      held.left = is_down
    elseif event.data.action == "move_right" then
      held.right = is_down
    end
  end
end
```

如需恢复默认防卡键行为，调用 `events.set_focus_release_events(true)` 即可；需要检查当前开关状态时，调用无副作用的 `events.get_focus_release_events()`。

---

## 示例二：调试期清理积压动作

在调试模式下切换游戏阶段（例如从主菜单进入战斗或过场）时，可清理队列中积压的普通动作事件，防止上一阶段的连续按键误触发新界面操作：

```lua
local scene = "menu"

local function enter_battle()
  scene = "battle"
  -- 仅在调试模式下生效：清空等待中的普通动作事件
  events.clear_actions()
end

local function defer_remaining_actions()
  -- 仅在调试模式下生效：将本帧剩余动作延后到后续帧处理
  events.skip_actions()
end
```

---

## 常见注意点

- `events` 库**仅限游戏脚本使用**，屏保调用会抛出 `E_PERMISSION`。
- `clear_actions` 与 `skip_actions` 在未开启调试模式时会被静默忽略，且不会清除由失焦、覆盖屏或关闭输入产生的收尾释放事件。
- 队列容量与失焦机制详情见文档⌊[模组脚本开发安全限制-事件队列与会话权限](../../format/SAFE.md#事件队列与会话权限)⌉。
