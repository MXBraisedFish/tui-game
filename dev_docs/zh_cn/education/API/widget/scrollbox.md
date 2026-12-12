# `widget.scrollbox` 库使用教程

## 前言

当背包列表、日志面板或长菜单超出窗口高度时，需要一个能上下/左右滚动的容器。`widget.scrollbox` 不仅能显示滚动条和响应滚轮拖拽，还自带一块**独立的图层切片表面**，你可以把任意文字、图形和其他组件直接画进滚动框里！

---

## 目录

| 章节                   | 说明                                       | 索引                                            |
| ---------------------- | ------------------------------------------ | ----------------------------------------------- |
| 科普：滚动框也是图层切片容器 | 理解如何通过 `slice_id` 往滚动框内放子内容 | [科普：滚动框也是图层切片容器](#科普滚动框也是图层切片容器) |
| 入门：做一个可滚动的日志列表 | 把长列表画进滚动框，自动裁剪并显示滚动条   | [入门：做一个可滚动的日志列表](#入门做一个可滚动的日志列表) |
| 进阶：在滚动框内嵌套按钮与代码滚屏 | 放进 `hitbox` 子组件与 `scroll` 跳到顶部/底部 | [进阶：在滚动框内嵌套按钮与代码滚屏](#进阶在滚动框内嵌套按钮与代码滚屏) |
| 常见注意点             | 嵌套深度上限与内容动态测量                 | [常见注意点](#常见注意点)                       |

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

它的用法跟 `slice` 非常像：
1. 先用 `widget.scrollbox.create(w, h, ...)` 拿到一个滚动框 ID（如 `"scrollbox_001"`）；
2. 画内容时，把 `slice_id = scrollbox_id` 传给 `draw.*` 或任意子组件的 `draw`；
3. 超出滚动框宽高范围的内容会自动出现滚动条，并按滚动偏移量裁剪显示，你不用自己算哪些行该画、哪些行该隐藏！

---

## 入门：做一个可滚动的日志列表

```lua
local log_box = nil
local logs = {}

function Init(ctx)
  log_box = widget.scrollbox.create(32, 8, {
    bg = color.BLACK,
    always_show_scrollbar = true,
  })
  for i = 1, 25 do
    table.insert(logs, "第 " .. tostring(i) .. " 条战斗日志：造成 12 点伤害")
  end
end

function HandleEvent(event)
  if event.type == "scrollbox" and event.data.id == log_box then
    -- 可按需读取当前滚动偏移 event.data.scroll_offset_vertical
  end
end

function Update(dt) end
function UpdateFrame(dt, alpha) end

function Render()
  draw.stroke_rect(2, 1, 34, 10, { border_chars = char.ROUNDED_LINE })

  -- 把 25 行日志直接按顺序画进滚动框，滚动与裁剪全自动处理
  for i, line in ipairs(logs) do
    draw.text(1, i - 1, line, { slice_id = log_box, fg = color.WHITE })
  end

  -- 把滚动框摆放到画布上
  widget.scrollbox.draw(log_box, 3, 2)
end
```

---

## 进阶：在滚动框内嵌套按钮与代码滚屏

滚动框里不仅能画文字，还可以把 `widget.hitbox`、`widget.link`、`widget.table` 等子组件通过 `slice_id = log_box` 放进去——滚出可视区域外的子按钮会自动停止响应鼠标，不会穿帮误点！

```lua
-- 新日志到来时自动滚到最底部
widget.scrollbox.scroll(log_box, widget.scrollbox.TO_BOTTOM, 0)

-- 向上滚 2 步
widget.scrollbox.scroll(log_box, -2, 0)
```

---

## 常见注意点

- 滚动框和 Markdown 等动态容器支持嵌套，但最大嵌套深度为 **32** 层，禁止自己嵌套自己（循环嵌套）。
- 将选项 `mouse` 设为 `false` 只会关闭滚动框自身的鼠标滚动/拖拽，不会禁用里面子组件的交互。
- 完整滚动偏移事件见文档⌊[事件协议规范-`scrollbox` 事件](../../../format/EVENT.md#scrollbox-事件)⌉。
