# `widget.scrollbox` 库使用教程

## 前言

本文档介绍 `widget.scrollbox` 滚动框容器的构成与图层切片特性，通过三个示例展示长文本日志滚动、嵌套可点击子组件列表以及使用代码控制滚屏与跳至顶底部的用法。

---

## 目录

| 章节                           | 说明                                         | 索引                                                |
| ------------------------------ | -------------------------------------------- | --------------------------------------------------- |
| 科普：滚动框也是图层切片容器   | 了解如何通过 `slice_id` 向滚动框内部添加内容 | [科普：滚动框也是图层切片容器](#科普滚动框也是图层切片容器) |
| 示例一：制作可滚动的战斗日志框 | 逐步骤创建滚动框、写入多行内容并自动裁剪     | [示例一：制作可滚动的战斗日志框](#示例一制作可滚动的战斗日志框) |
| 示例二：在滚动框内嵌套按钮列表 | 放进多个 `widget.hitbox` 并自动裁剪越界命中  | [示例二：在滚动框内嵌套按钮列表](#示例二在滚动框内嵌套按钮列表) |
| 示例三：代码控制滚屏与同步偏移 | 使用 `scroll` 跳至底部并监听 `scrollbox` 事件 | [示例三：代码控制滚屏与同步偏移](#示例三代码控制滚屏与同步偏移) |
| 常见注意点                     | 32 层嵌套上限、`mouse = false` 影响范围      | [常见注意点](#常见注意点)                           |

## 链接

| 说明                               | 链接                                                 |
| ---------------------------------- | ---------------------------------------------------- |
| `widget.scrollbox` 库 API 使用文档 | [widget.scrollbox](../../../api/widget/scrollbox.md) |
| 事件协议规范                       | [事件协议规范](../../../format/EVENT.md)             |
| `slice` 使用教程                   | [slice](../slice.md)                                 |

---

## 科普：滚动框也是图层切片容器

`widget.scrollbox` 由 **绘制组件 + 交互组件 + 图层切片组件** 构成：

![组件构成与层级交互示意图](../../../image/edu_widget_architecture.svg)

只需在绘制文字或子组件时把 `slice_id` 设为滚动框 ID，内部坐标就会自动归属该滚动框；超出视口尺寸的内容会自动生成滚动条并在渲染和鼠标命中时自动裁剪。

---

## 示例一：制作可滚动的战斗日志框

本示例分三步将 20 条战斗日志放进一个 8 行高的可视窗口中滚动展示。

### 步骤 1：在 `Init` 中创建滚动框并准备数据

```lua
local log_box = nil
local logs = {}

function Init(ctx)
  log_box = widget.scrollbox.create(34, 8, {
    bg = color.BLACK,
    always_show_scrollbar = true,
  })
  for i = 1, 20 do
    table.insert(logs, "日志 #" .. tostring(i) .. "：勇者攻击史莱姆，造成 12 伤害")
  end
end
```

### 步骤 2：在 `Render` 中把每行文本画进滚动框

```lua
function HandleEvent(event) end
function Update(dt) end
function UpdateFrame(dt, alpha) end

function Render()
  draw.stroke_rect(2, 1, 36, 10, { border_chars = char.ROUNDED_LINE })
  -- 传入 slice_id = log_box，无需自行计算哪些行可见
  for i, line in ipairs(logs) do
    draw.text(1, i - 1, line, { slice_id = log_box, fg = color.WHITE })
  end
```

### 步骤 3：把滚动框绘制到画布上

```lua
  widget.scrollbox.draw(log_box, 3, 2)
end
```

【需展示图】![示例一效果](../../../image/edu_widget_scrollbox_example_1.gif)

---

## 示例二：在滚动框内嵌套按钮列表

把 `widget.hitbox` 画进滚动框时，滚出可视区域外的按钮会自动裁剪且不再响应鼠标，不会穿帮误点：

```lua
local item_box = nil
local item_btns = {}

function Init(ctx)
  item_box = widget.scrollbox.create(24, 6, { bg = color.BLACK })
  for i = 1, 12 do
    item_btns[i] = widget.hitbox.create(20, 1)
  end
end

function Render()
  for i, btn_id in ipairs(item_btns) do
    local row_y = i - 1
    draw.text(1, row_y, "道具槽 #" .. tostring(i), { slice_id = item_box })
    -- 将按钮同样放进 item_box 表面内
    widget.hitbox.draw(btn_id, 1, row_y, { slice_id = item_box })
  end
  widget.scrollbox.draw(item_box, 4, 2)
end
```

【需展示图】![示例二效果](../../../image/edu_widget_scrollbox_example_2.gif)

---

## 示例三：代码控制滚屏与同步偏移

追加新消息后调用 `widget.scrollbox.scroll` 自动贴底，并监听 `scrollbox` 事件记录玩家当前的滚动位置：

```lua
local current_offset_y = 0

local function append_log(message)
  table.insert(logs, message)
  -- 立即滚动到内容最底部
  widget.scrollbox.scroll(log_box, widget.scrollbox.TO_BOTTOM, 0)
end

function HandleEvent(event)
  if event.type == "scrollbox" and event.data.id == log_box then
    current_offset_y = event.data.scroll_offset_vertical
  elseif event.type == "action" and event.data.state == "pressed" then
    if event.data.action == "scroll_up" then
      widget.scrollbox.scroll(log_box, -1, 0) -- 向上滚 1 个步长
    end
  end
end
```

---

## 常见注意点

- 滚动框与 Markdown 等动态容器支持嵌套，最大深度 **32** 层，禁止父子循环嵌套。
- 将 `mouse` 设为 `false` 仅关闭滚动框自身的滚轮与滚动条拖拽，不影响内部子组件的交互。
- 完整事件字段见文档⌊[事件协议规范-`scrollbox` 事件](../../../format/EVENT.md#scrollbox-事件)⌉。
