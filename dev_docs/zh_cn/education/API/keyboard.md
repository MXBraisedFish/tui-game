# `keyboard` 库使用教程

## 前言

本文档介绍 `keyboard` 库中动作事件（`action`）与原始按键事件（`key`）的区别与开关方式，演示如何根据不同玩法按需切换键盘事件订阅。

---

## 目录

| 章节                       | 说明                                         | 索引                                              |
| -------------------------- | -------------------------------------------- | ------------------------------------------------- |
| 动作事件与原始按键事件对比 | 了解两套键盘事件的默认状态与适用场景         | [动作事件与原始按键事件对比](#动作事件与原始按键事件对比) |
| 示例一：控制语义动作事件   | 逐步骤演示常规动作监听及过场期临时屏蔽       | [示例一：控制语义动作事件](#示例一控制语义动作事件) |
| 示例二：开启原始物理按键   | 在打字挑战或按任意键继续场景中订阅 `key` 事件 | [示例二：开启原始物理按键](#示例二开启原始物理按键) |
| 常见注意点                 | 会话权限、输入框聚焦与全局快捷键优先级       | [常见注意点](#常见注意点)                         |

## 链接

| 说明                             | 链接                                                             |
| -------------------------------- | ---------------------------------------------------------------- |
| `keyboard` 库 API 使用文档       | [keyboard](../../api/keyboard.md)                                |
| 事件协议规范                     | [事件协议规范](../../format/EVENT.md)                            |
| 物理按键与代码字符串对照表       | [物理按键与代码字符串对照表](../../format/KEY.md)                |
| 模组游戏包文件结构与配置文件规范 | [模组游戏包文件结构与配置文件规范](../../format/PACKAGE_GAME.md) |

---

## 动作事件与原始按键事件对比

| 事件类型 | 默认状态 | 事件载体                           | 适用场景                                 |
| -------- | -------- | ---------------------------------- | ---------------------------------------- |
| `action` | **开启** | `actions.json` 中声明的语义动作 ID | 常规游戏操控（自动适配玩家自定义改键）   |
| `key`    | **关闭** | 物理按键代码字符串（如 `"a"`）     | 打字玩法、按任意键继续、自定义组合按键   |

---

## 示例一：控制语义动作事件

本示例分两步监听常规动作，并在播片或锁定状态时临时屏蔽动作输入。

### 步骤 1：在 `HandleEvent` 中响应动作状态

```lua
local player_y = 10

function HandleEvent(event)
  -- 仅在按下瞬间触发跳跃，避免按住期间每帧重复触发
  if event.type == "action" and event.data.state == "pressed" then
    if event.data.action == "jump" then
      player_y = player_y - 2
    end
  end
end
```

### 步骤 2：在锁定阶段临时关闭并在结束后恢复

```lua
local function set_input_locked(locked)
  if locked then
    -- 关闭订阅时，程序会为已按下的动作自动补发释放事件
    keyboard.disable_action_event()
  else
    keyboard.enable_action_event()
  end
end
```

---

## 示例二：开启原始物理按键

制作按指定字母键消除目标或“按任意键继续”界面时，可切换为订阅原始按键事件 `key`：

```lua
local waiting_any_key = true

function Init(ctx)
  keyboard.disable_action_event() -- 暂不需要动作事件
  keyboard.enable_key_event()     -- 开启原始按键事件
end

function HandleEvent(event)
  if event.type == "key" and event.data.state == "pressed" then
    if waiting_any_key then
      -- 收到任意键后切换回正常的动作事件模式
      waiting_any_key = false
      keyboard.disable_key_event()
      keyboard.enable_action_event()
    else
      debug.info("当前物理按键：" .. event.data.key)
    end
  end
end
```

**输出：**

```lua
```

---

## 常见注意点

- `keyboard` 库**仅限游戏脚本调用**，屏保无法订阅键盘事件。
- 程序全局快捷键始终优先于游戏动作，脚本无法屏蔽。
- 当 `widget.input` 获得焦点时，普通 `action` 与 `key` 事件会被暂时接管。
- 按键代码表见文档⌊[物理按键与代码字符串对照表](../../format/KEY.md)⌉；事件字段见文档⌊[事件协议规范-`action` 事件](../../format/EVENT.md#action-事件)⌉与文档⌊[事件协议规范-`key` 事件](../../format/EVENT.md#key-事件)⌉。
