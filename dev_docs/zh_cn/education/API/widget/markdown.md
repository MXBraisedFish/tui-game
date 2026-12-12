# `widget.markdown` 库使用教程

## 前言

游戏里的帮助手册、更新日志、剧情图鉴通常内容很长，手写标题配色、加粗、列表缩进和滚屏逻辑会非常耗时。`widget.markdown` 可以直接把一段 Markdown 文本排版成自带滚动条与可点击链接的阅读框。

---

## 目录

| 章节                 | 说明                                     | 索引                                          |
| -------------------- | ---------------------------------------- | --------------------------------------------- |
| 组件构成             | 绘制 + 交互 + 图层切片三合一容器         | [组件构成](#组件构成)                         |
| 入门：展示一篇游戏帮助文档 | 创建、绘制并支持滚轮阅读               | [入门：展示一篇游戏帮助文档](#入门展示一篇游戏帮助文档) |
| 进阶：键盘翻页、事件与转富文本 | `scroll`、`markdown` 事件与 `markdown_to_rich_text` | [进阶：键盘翻页事件与转富文本](#进阶键盘翻页事件与转富文本) |
| 常见注意点           | 不支持图片语法与内嵌链接安全规则         | [常见注意点](#常见注意点)                     |

## 链接

| 说明                              | 链接                                               |
| --------------------------------- | -------------------------------------------------- |
| `widget.markdown` 库 API 使用文档 | [widget.markdown](../../../api/widget/markdown.md) |
| 事件协议规范                      | [事件协议规范](../../../format/EVENT.md)           |
| 富文本语法                        | [富文本语法](../../../format/RICH_TEXT.md)         |
| `widget.scrollbox` 使用教程       | [widget.scrollbox](./scrollbox.md)                 |

---

## 组件构成

`widget.markdown` 由 **绘制组件 + 交互组件 + 图层切片组件** 构成：内部自带独立滚动区域与视口裁剪，无需再手动套一层 `widget.scrollbox`。

---

## 入门：展示一篇游戏帮助文档

```lua
local help_doc = nil

function Init(ctx)
  local md = [[
# 操作指南

欢迎体验 **地下城冒险**！

- 使用方向键移动角色
- 点击 [查看图鉴](docs/wiki.md) 了解更多
]]
  help_doc = widget.markdown.create(44, 12, md, {
    bg = color.BLACK,
  })
end

function HandleEvent(event)
  if event.type == "markdown" and event.data.id == help_doc then
    if event.data.kind == "link_clicked" then
      debug.info("点击了文档内链接：" .. tostring(event.data.link))
    end
  end
end

function Update(dt) end
function UpdateFrame(dt, alpha) end

function Render()
  draw.stroke_rect(2, 1, 46, 14, { border_chars = char.ROUNDED_LINE })
  widget.markdown.draw(help_doc, 3, 2)
end
```

---

## 进阶：键盘翻页、事件与转富文本

除了鼠标滚轮，还可以响应上下动作调用 `widget.markdown.scroll` 实现键盘翻页：

```lua
-- 向下滚动 1 次步长，水平不滚
widget.markdown.scroll(help_doc, 1, 0)

-- 直接滚回顶部
widget.markdown.scroll(help_doc, widget.scrollbox.TO_TOP, 0)
```

如果你只想借用 Markdown 排版能力、把结果当普通富文本传给 `draw.text`，可以直接调用静态转换方法：

```lua
local rich = widget.markdown.markdown_to_rich_text("**加粗** 与 *斜体*")
draw.text(2, 2, rich)
```

---

## 常见注意点

- Markdown 组件支持标题、列表、代码块、加粗/斜体与链接，**不支持加载 Markdown 图片**（图片请用 `image` 库）。
- 文档内嵌链接遵守与 `widget.link` 相同的 `http://`/`https://` 或 `assets/` 安全白名单与 500 ms 冷却。
- 完整事件类型见文档⌊[事件协议规范-`markdown` 事件](../../../format/EVENT.md#markdown-事件)⌉。
