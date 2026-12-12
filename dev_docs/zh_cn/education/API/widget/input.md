# `widget.input` 库使用教程

## 前言

想让玩家输入角色昵称、地图种子、暗号指令或留言，不必自己手写光标和退格逻辑。`widget.input` 提供开箱即用的单行/多行文本框，支持占位提示、最大字数限制、鼠标点击聚焦与多语言输入法自动接管。

---

## 目录

| 章节                 | 说明                                     | 索引                                          |
| -------------------- | ---------------------------------------- | --------------------------------------------- |
| 组件构成与焦点机制   | 绘制 + 交互组件，以及聚焦时对键盘的接管  | [组件构成与焦点机制](#组件构成与焦点机制)     |
| 入门：做一个昵称输入框 | 创建、绘制并监听 `widget_input` 提交事件 | [入门：做一个昵称输入框](#入门做一个昵称输入框) |
| 进阶：多行输入与代码控制焦点 | `MULTILINE`、`focus`/`blur` 与字数限制 | [进阶：多行输入与代码控制焦点](#进阶多行输入与代码控制焦点) |
| 常见注意点           | `widget_input` 事件名与单焦点规则        | [常见注意点](#常见注意点)                     |

## 链接

| 说明                           | 链接                                             |
| ------------------------------ | ------------------------------------------------ |
| `widget.input` 库 API 使用文档 | [widget.input](../../../api/widget/input.md)     |
| 事件协议规范                   | [事件协议规范](../../../format/EVENT.md)         |
| `ime` 使用教程                 | [ime](../ime.md)                                 |

---

## 组件构成与焦点机制

`widget.input` 由 **绘制组件 + 交互组件** 构成。

当输入框获得焦点（玩家鼠标点击或脚本调用 `widget.input.focus`）时，程序会自动帮你做好两件事：
1. 临时接管键盘与输入法，方便玩家正常打字（此时普通游戏的 `action`/`key`/`input` 事件会暂停投递，避免打字时误触技能或退出键）；
2. 失焦（点击外部、按取消或调用 `widget.input.blur()`）后，立刻把键盘控制权还给游戏。

---

## 入门：做一个昵称输入框

```lua
local name_box = nil
local player_name = ""

function Init(ctx)
  name_box = widget.input.create(24, 1, {
    placeholder = "请输入你的昵称...",
    placeholder_fg = color.GRAY,
    fg = color.WHITE,
    bg = color.BLUE,
    max_chars = 16,
    cursor_shape = widget.input.LINE,
  })
  -- 进入命名页面时自动聚焦
  widget.input.focus(name_box)
end

function HandleEvent(event)
  if event.type == "widget_input" and event.data.id == name_box then
    if event.data.kind == "submitted" then
      player_name = event.data.text
      widget.input.blur()
      debug.info("昵称已确认：" .. player_name)
    elseif event.data.kind == "cancelled" then
      widget.input.blur()
    end
  end
end

function Update(dt) end
function UpdateFrame(dt, alpha) end

function Render()
  draw.stroke_rect(4, 2, 26, 3, { border_chars = char.ROUNDED_LINE })
  widget.input.draw(name_box, 5, 3)
end
```

---

## 进阶：多行输入与代码控制焦点

制作笔记或地图备注框时，将 `input_mode` 设为 `widget.input.MULTILINE`，高度设大即可支持多行换行：

```lua
local note_box = widget.input.create(30, 5, {
  input_mode = widget.input.MULTILINE,
  placeholder = "写下冒险笔记...",
})

-- 需要代码清空内容时用 set
widget.input.set(note_box, { text = "" })
```

---

## 常见注意点

- 注意事件类型名是 **`"widget_input"`**（不是 `"input"`，`"input"` 是终端原始文本提交事件）。
- 同一时刻整个会话最多只能有 **1** 个输入框处于聚焦状态；窗口失焦时会自动取消聚焦。
- 隐藏光标请使用 `widget.input.EMPTY`，不要传 `false`。
- 完整事件类型见文档⌊[事件协议规范-`widget_input` 事件](../../../format/EVENT.md#widget_input-事件)⌉。
