# `widget.input` 库使用教程

## 前言

本文档介绍 `widget.input` 输入框组件的构成、焦点接管机制与事件处理方法，通过三个示例展示单行昵称输入、多行笔记编辑以及多输入框切换与实时输入校验的用法。

---

## 目录

| 章节                         | 说明                                         | 索引                                              |
| ---------------------------- | -------------------------------------------- | ------------------------------------------------- |
| 组件构成与焦点机制           | 绘制 + 交互组件及聚焦时的输入法与键盘接管    | [组件构成与焦点机制](#组件构成与焦点机制)         |
| 示例一：创建单行昵称输入框   | 逐步骤创建、聚焦、绘制并接收提交事件         | [示例一：创建单行昵称输入框](#示例一创建单行昵称输入框) |
| 示例二：多行输入与内容重置   | 使用 `MULTILINE` 模式及 `set` 更新文本       | [示例二：多行输入与内容重置](#示例二多行输入与内容重置) |
| 示例三：实时校验与多输入框切换 | 监听 `changed` 事件提示字数并在表单间切焦点  | [示例三：实时校验与多输入框切换](#示例三实时校验与多输入框切换) |
| 常见注意点                   | `widget_input` 事件名、单焦点与隐藏光标常量  | [常见注意点](#常见注意点)                         |

## 链接

| 说明                           | 链接                                         |
| ------------------------------ | -------------------------------------------- |
| `widget.input` 库 API 使用文档 | [widget.input](../../../api/widget/input.md) |
| 事件协议规范                   | [事件协议规范](../../../format/EVENT.md)     |
| `ime` 使用教程                 | [ime](../ime.md)                             |

---

## 组件构成与焦点机制

`widget.input` 由 **绘制组件 + 交互组件** 构成。当输入框获得焦点（鼠标点击或调用 `widget.input.focus`）时，程序会自动解锁输入法并暂时接管键盘，避免打字触发游戏动作；失焦（`widget.input.blur` 或窗口失焦）后自动恢复原状。

---

## 示例一：创建单行昵称输入框

本示例分三步完成一个带占位提示的昵称输入流程。

### 步骤 1：在 `Init` 中创建输入框并设为聚焦

```lua
local name_box = nil
local player_name = ""

function Init(ctx)
  name_box = widget.input.create(24, 1, {
    placeholder = "请输入昵称...",
    placeholder_fg = color.GRAY,
    fg = color.WHITE,
    bg = color.BLUE,
    max_chars = 16,
    cursor_shape = widget.input.LINE,
  })
  widget.input.focus(name_box) -- 主动聚焦，玩家可直接打字
end
```

### 步骤 2：在 `HandleEvent` 中监听 `widget_input` 提交与取消

```lua
function HandleEvent(event)
  -- 注意事件类型为 "widget_input"
  if event.type == "widget_input" and event.data.id == name_box then
    if event.data.kind == "submitted" then
      player_name = event.data.text
      widget.input.blur() -- 确认后取消聚焦，把键盘交还给游戏
    elseif event.data.kind == "cancelled" then
      widget.input.blur()
    end
  end
end
```

### 步骤 3：在 `Render` 中搭配边框绘制

```lua
function Update(dt) end
function UpdateFrame(dt, alpha) end

function Render()
  draw.stroke_rect(4, 2, 26, 3, { border_chars = char.ROUNDED_LINE })
  widget.input.draw(name_box, 5, 3)
end
```

【需展示图】![示例一效果](../../../image/edu_widget_input_example_1.png)

---

## 示例二：多行输入与内容重置

制作留言板或自定义关卡简介时，将 `input_mode` 设为 `widget.input.MULTILINE` 并增大高度，需要清空或预设内容时调用 `widget.input.set`：

```lua
local note_box = widget.input.create(32, 5, {
  input_mode = widget.input.MULTILINE,
  placeholder = "输入关卡说明（多行）...",
  cursor_shape = widget.input.UNDERLINE,
})

-- 点击“清空”按钮时通过 set 重置文本
local function clear_note()
  widget.input.set(note_box, { text = "" })
end
```

---

## 示例三：实时校验与多输入框切换

利用 `changed` 事件实时统计当前字数，并在提交第一个输入框后自动将焦点切换到下一个输入框：

```lua
local seed_box = widget.input.create(16, 1, { max_chars = 8, placeholder = "种子(最多8字)" })
local tag_box  = widget.input.create(16, 1, { max_chars = 12, placeholder = "备注标签" })
local seed_len = 0

function HandleEvent(event)
  if event.type == "widget_input" then
    if event.data.id == seed_box then
      if event.data.kind == "changed" then
        seed_len = utf8.len(event.data.text) -- 实时记录字符数用于界面显示
      elseif event.data.kind == "submitted" then
        widget.input.focus(tag_box)          -- 敲回车后自动跳到下一个输入框
      end
    elseif event.data.id == tag_box and event.data.kind == "submitted" then
      widget.input.blur()
    end
  end
end
```

---

## 常见注意点

- 事件类型为 **`"widget_input"`**，与终端原始提交事件 `"input"` 区分。
- 整个会话同一时刻最多只有 **1** 个输入框处于聚焦状态。
- 隐藏光标须传 `widget.input.EMPTY`，不接受 `false`；完整事件类型见文档⌊[事件协议规范-`widget_input` 事件](../../../format/EVENT.md#widget_input-事件)⌉。
