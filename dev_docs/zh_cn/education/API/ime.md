# `ime` 库使用教程

## 前言

本文档介绍 `ime` 库提供的输入法控制、终端文本提交事件开关与系统剪贴板写入功能，通过三个示例展示剪贴板分享、自定义文本输入及输入态安全切换的常见用法。

---

## 目录

| 章节                     | 说明                                         | 索引                                              |
| ------------------------ | -------------------------------------------- | ------------------------------------------------- |
| 默认状态与适用场景       | 了解输入法默认锁定机制及与 `widget.input` 的关系 | [默认状态与适用场景](#默认状态与适用场景)     |
| 示例一：向系统剪贴板写入文本 | 逐步骤实现复制分享码并处理冷却返回值         | [示例一：向系统剪贴板写入文本](#示例一向系统剪贴板写入文本) |
| 示例二：接收终端文本提交事件 | 解锁输入法、开启 `input` 事件并拼接输入内容  | [示例二：接收终端文本提交事件](#示例二接收终端文本提交事件) |
| 示例三：在输入态与游玩态间切换 | 配合键盘动作与失焦事件安全恢复输入法锁定     | [示例三：在输入态与游玩态间切换](#示例三在输入态与游玩态间切换) |
| 常见注意点               | 只写剪贴板、冷却阈值与会话权限               | [常见注意点](#常见注意点)                         |

## 链接

| 说明                     | 链接                                         |
| ------------------------ | -------------------------------------------- |
| `ime` 库 API 使用文档    | [ime](../../api/ime.md)                      |
| 事件协议规范             | [事件协议规范](../../format/EVENT.md)        |
| `widget.input` 使用教程  | [widget.input](./widget/input.md)            |
| 模组脚本开发安全限制     | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 默认状态与适用场景

游戏会话启动时，程序默认**锁定输入法**并**关闭 `input` 文本提交事件**，以防止玩家操作方向键或快捷键时误触发各类输入法组合候选框。

- 如需标准单行/多行输入框，优先使用 `widget.input`（聚焦时自动管理输入法）。
- 如需自定义命令行/打字交互，或向玩家系统剪贴板写入分享文本，则直接调用 `ime` 库。

---

## 示例一：向系统剪贴板写入文本

本示例分两步实现复制种子码，并向玩家反馈复制结果。

### 步骤 1：封装带提示信息的复制函数

```lua
local tip_text = ""

local function copy_seed(seed_text)
  -- 写入剪贴板受 250 ms 冷却限制，成功返回 true，冷却中或不可用返回 false
  local ok = ime.write_clipboard(seed_text)
  if ok then
    tip_text = "已复制种子：" .. seed_text
  else
    tip_text = "操作过于频繁或系统剪贴板不可用"
  end
end
```

### 步骤 2：在按键动作中触发复制

```lua
function HandleEvent(event)
  if event.type == "action" and event.data.state == "pressed" then
    if event.data.action == "copy_seed" then
      copy_seed("SEED-2026-AB12")
    end
  end
end
```

---

## 示例二：接收终端文本提交事件

实现自定义文本录入（例如游戏内控制台指令行）时，先解锁输入法并开启 `input` 事件，再在 `HandleEvent` 中接收提交的文字：

```lua
local command_line = ""

function Init(ctx)
  ime.unlock({ restore_ime = true }) -- 允许输入法组合输入，并恢复玩家原先的输入法状态
  ime.enable_input_event()           -- 开启接收终端提交的文本
end

function HandleEvent(event)
  if event.type == "input" then
    -- event.data.text 包含本次提交的完整 UTF-8 字符串
    command_line = command_line .. event.data.text
  end
end
```

---

## 示例三：在输入态与游玩态间切换

在动作游戏里打开/关闭聊天栏时，将输入法解锁、开启文本事件与关闭游戏动作打包成切换函数，并在窗口失焦时主动退出输入态：

```lua
local typing = false
local draft = ""

local function set_typing_mode(active)
  typing = active
  if active then
    keyboard.disable_action_event()    -- 暂停常规游戏动作
    ime.unlock({ restore_ime = true }) -- 解锁输入法
    ime.enable_input_event()           -- 开始接收输入文本
  else
    ime.disable_input_event()          -- 停止接收输入文本
    ime.lock()                         -- 重新锁定输入法
    keyboard.enable_action_event()     -- 恢复常规游戏动作
  end
end

function HandleEvent(event)
  if event.type == "focus" and not event.data.gained and typing then
    set_typing_mode(false)
  elseif typing and event.type == "input" then
    draft = draft .. event.data.text
  end
end
```

---

## 常见注意点

- `ime` 库**仅限游戏脚本使用**，屏保调用会抛出 `E_PERMISSION`。
- 系统剪贴板为**只写接口**（不可读取），文本须为有效 UTF-8、不超过 **1 MiB** 且不含 `\0`，写入冷却 **250 ms**。
- `input` 事件结构见文档⌊[事件协议规范-`input` 事件](../../format/EVENT.md#input-事件)⌉。
