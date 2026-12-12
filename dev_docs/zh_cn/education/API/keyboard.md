# `keyboard` 库使用教程

## 前言

在 TUI GAME 里，键盘输入分为两套独立的事件：**动作事件（`action`）**和**原始按键事件（`key`）**。`keyboard` 库就是用来按需开启或关闭这两套事件的。

---

## 目录

| 章节                     | 说明                                       | 索引                                                |
| ------------------------ | ------------------------------------------ | --------------------------------------------------- |
| 动作事件 vs 原始按键事件 | 理解两套事件的区别与推荐场景               | [动作事件 vs 原始按键事件](#动作事件-vs-原始按键事件) |
| 入门：默认使用动作事件   | 推荐的常规玩法控制方式                     | [入门：默认使用动作事件](#入门默认使用动作事件)     |
| 进阶：按需切换原始按键   | 在打字小游戏或自定义按键场景开启 `key` 事件 | [进阶：按需切换原始按键](#进阶按需切换原始按键)     |
| 常见注意点               | 默认状态、焦点冲突与全局快捷键             | [常见注意点](#常见注意点)                           |

## 链接

| 说明                             | 链接                                                        |
| -------------------------------- | ----------------------------------------------------------- |
| `keyboard` 库 API 使用文档       | [keyboard](../../api/keyboard.md)                           |
| 事件协议规范                     | [事件协议规范](../../format/EVENT.md)                       |
| 物理按键与代码字符串对照表       | [物理按键与代码字符串对照表](../../format/KEY.md)           |
| 模组游戏包文件结构与配置文件规范 | [模组游戏包文件结构与配置文件规范](../../format/PACKAGE_GAME.md) |

---

## 动作事件 vs 原始按键事件

| 事件类型 | 默认状态 | 收到的是什么                                 | 适合什么场景                                 |
| -------- | -------- | -------------------------------------------- | -------------------------------------------- |
| `action` | **开启** | `actions.json` 中定义的语义动作（如 `"jump"`） | 绝大多数游戏操控（自动支持玩家自定义改键！） |
| `key`    | **关闭** | 具体物理按键代码（如 `"w"`、`"enter"`）      | 音游/打字小游戏、按任意键继续、自定义热键    |

> 日常玩法优先使用 `action` 事件：玩家在设置里改键后，你的脚本无需改一行代码就能自动适配。

---

## 入门：默认使用动作事件

游戏启动时 `action` 默认就是开启的，直接在 `HandleEvent` 里判断即可；如果过场动画期间不想响应玩家操作，可以临时关闭，结束后再打开：

```lua
local function set_controls_enabled(enabled)
  if enabled then
    keyboard.enable_action_event()
  else
    keyboard.disable_action_event()
  end
end

function HandleEvent(event)
  if event.type == "action" and event.data.state == "pressed" then
    if event.data.action == "jump" then
      debug.info("角色跳跃")
    end
  end
end
```

---

## 进阶：按需切换原始按键

假设你在做一个「按对应字母键消除方块」的打字小游戏，需要在 `Init` 中开启原始按键事件（如不需要动作事件，也可顺手关闭避免重复响应）：

```lua
function Init(ctx)
  keyboard.disable_action_event()
  keyboard.enable_key_event()
end

function HandleEvent(event)
  if event.type == "key" and event.data.state == "pressed" then
    debug.print("按下了物理键：" .. event.data.key)
  end
end
```

所有合法按键代码见文档⌊[物理按键与代码字符串对照表](../../format/KEY.md)⌉。

---

## 常见注意点

- `keyboard` 库**仅限游戏脚本使用**，屏保无法订阅键盘事件。
- 程序本身的全局快捷键始终优先级最高，游戏无法屏蔽。
- 当 `widget.input` 输入框处于聚焦状态时，普通 `action` 和 `key` 事件会暂时被输入框接管。
- 事件字段完整定义见文档⌊[事件协议规范-`action` 事件](../../format/EVENT.md#action-事件)⌉与文档⌊[事件协议规范-`key` 事件](../../format/EVENT.md#key-事件)⌉。
