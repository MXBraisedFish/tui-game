# `widget.markdown` 库使用教程

## 前言

本文档介绍 `widget.markdown` 组件的构成与排版滚动用法，通过三个示例展示内置帮助文档阅读器、键盘翻页与链接回调，以及静态转换为普通富文本的常见方式。

---

## 目录

| 章节                           | 说明                                           | 索引                                                |
| ------------------------------ | ---------------------------------------------- | --------------------------------------------------- |
| 组件构成                       | 绘制 + 交互 + 图层切片三合一阅读容器           | [组件构成](#组件构成)                               |
| 示例一：展示游戏帮助文档       | 逐步骤创建 Markdown 阅读框并套上外框绘制       | [示例一：展示游戏帮助文档](#示例一展示游戏帮助文档) |
| 示例二：响应文档内链接与键盘翻页 | 处理 `markdown` 事件并调用 `scroll` 上下翻页   | [示例二：响应文档内链接与键盘翻页](#示例二响应文档内链接与键盘翻页) |
| 示例三：将 Markdown 转为富文本 | 使用 `markdown_to_rich_text` 配合 `draw.text`  | [示例三：将-markdown-转为富文本](#示例三将-markdown-转为富文本) |
| 常见注意点                     | 不支持图片语法、链接白名单与嵌套深度           | [常见注意点](#常见注意点)                           |

## 链接

| 说明                              | 链接                                               |
| --------------------------------- | -------------------------------------------------- |
| `widget.markdown` 库 API 使用文档 | [widget.markdown](../../../api/widget/markdown.md) |
| 事件协议规范                      | [事件协议规范](../../../format/EVENT.md)           |
| 富文本语法                        | [富文本语法](../../../format/RICH_TEXT.md)         |
| `widget.scrollbox` 使用教程       | [widget.scrollbox](./scrollbox.md)                 |

---

## 组件构成

`widget.markdown` 由 **绘制组件 + 交互组件 + 图层切片组件** 构成，内部自带独立可滚动表面与视口裁剪，无需额外套一层 `widget.scrollbox`。

---

## 示例一：展示游戏帮助文档

本示例分三步创建一个支持滚轮浏览的 Markdown 说明面板。

### 步骤 1：准备 Markdown 文本内容

```lua
local guide_md = [[
# 操作说明

欢迎体验 **地下城冒险**！

- 使用方向动作移动角色
- 查看 [完整图鉴](docs/wiki.md)
]]
```

### 步骤 2：在 `Init` 中创建 Markdown 组件

```lua
local help_doc = nil

function Init(ctx)
  -- 宽 44 列、高 12 行，默认 allow_overflow = false 自动换行
  help_doc = widget.markdown.create(44, 12, guide_md, {
    bg = color.BLACK,
    scroll_step_vertical = 2,
  })
end
```

### 步骤 3：在 `Render` 中搭配外框绘制

```lua
function HandleEvent(event) end
function Update(dt) end
function UpdateFrame(dt, alpha) end

function Render()
  draw.stroke_rect(2, 1, 46, 14, { border_chars = char.ROUNDED_LINE })
  widget.markdown.draw(help_doc, 3, 2)
end
```

【需展示图】![示例一效果](../../../image/edu_widget_markdown_example_1.png)

---

## 示例二：响应文档内链接与键盘翻页

监听 `event.type == "markdown"` 捕获文档内嵌链接点击或滚动偏移变化，同时响应上下动作调用 `widget.markdown.scroll` 实现键盘翻页：

```lua
function HandleEvent(event)
  if event.type == "markdown" and event.data.id == help_doc then
    if event.data.kind == "link_clicked" then
      debug.info("点击了文档链接：" .. tostring(event.data.link))
    elseif event.data.kind == "scrolled" then
      debug.print("当前垂直滚动偏移：" .. tostring(event.data.scroll_offset_vertical))
    end
  elseif event.type == "action" and event.data.state == "pressed" then
    if event.data.action == "page_down" then
      widget.markdown.scroll(help_doc, 1, 0) -- 向下滚 1 个步长
    elseif event.data.action == "to_top" then
      widget.markdown.scroll(help_doc, widget.scrollbox.TO_TOP, 0) -- 回到顶部
    end
  end
end
```

**输出：**

```lua
```

---

## 示例三：将 Markdown 转为富文本

若仅想在简短提示或对话框中复用 Markdown 样式（无需滚动框容器），可直接调用静态方法 `markdown_to_rich_text`，把转换结果交给 `draw.text`：

```lua
local rich_tip = widget.markdown.markdown_to_rich_text("获得 **史诗宝剑**（攻击力 *+25*）")

function Render()
  draw.text(4, 3, rich_tip, { max_width = 36 })
end
```

【需展示图】![示例三效果](../../../image/edu_widget_markdown_example_3.png)

---

## 常见注意点

- 不支持也不加载 Markdown 图片语法（展示图片请使用 `image` 库）。
- 文档内嵌链接遵守与 `widget.link` 相同的安全白名单与 500 ms 打开冷却。
- 完整事件类型见文档⌊[事件协议规范-`markdown` 事件](../../../format/EVENT.md#markdown-事件)⌉。
