# `measurement` 库使用教程

## 前言

在终端里，英文字母占 1 列，中文字符和大部分 Emoji 占 2 列，富文本标签（如 `<fg:red>`）本身不占宽度。`measurement` 库帮你提前算出一段文字真正占用的「列数」和「行数」，方便做边框包裹、气泡对话框和精确居中。

---

## 目录

| 章节                 | 说明                                     | 索引                                          |
| -------------------- | ---------------------------------------- | --------------------------------------------- |
| 三个测量方法         | 同时测宽高，或只测宽/高                  | [三个测量方法](#三个测量方法)                 |
| 入门：给动态文本包上贴合边框 | 根据实测宽度画刚好的对话框边框         | [入门：给动态文本包上贴合边框](#入门给动态文本包上贴合边框) |
| 进阶：测量富文本与自动换行高度 | 带 `rich_params` 与 `max_width` 的精准测量 | [进阶：测量富文本与自动换行高度](#进阶测量富文本与自动换行高度) |
| 常见注意点           | 测量参数须与绘制参数保持一致             | [常见注意点](#常见注意点)                     |

## 链接

| 说明                          | 链接                                    |
| ----------------------------- | --------------------------------------- |
| `measurement` 库 API 使用文档 | [measurement](../../api/measurement.md) |
| 富文本语法                    | [富文本语法](../../format/RICH_TEXT.md) |
| `align` 使用教程              | [align](./align.md)                     |
| `draw` 使用教程               | [draw](./draw.md)                       |

---

## 三个测量方法

- `measurement.get_text_size(text, ...)`：一次返回 `width, height`（最常用）。
- `measurement.get_text_width(text, ...)`：只返回占用的最大列数。
- `measurement.get_text_height(text, ...)`：只返回占用的总行数。

---

## 入门：给动态文本包上贴合边框

不管提示文字是英文还是中文，先测宽高再画边框，边框永远不会撑破或空出一大截：

```lua
function Render()
  local msg = "欢迎来到地下城！"
  local w, h = measurement.get_text_size(msg)

  -- 左右各留 1 格内边距 + 左右边框共 +4，上下边框 +2
  local box_w = w + 4
  local box_h = h + 2
  local x, y = align.resolve_rect(box_w, box_h, align.CENTER, align.CENTER)

  draw.stroke_rect(x, y, box_w, box_h, { border_chars = char.ROUNDED_LINE })
  draw.text(x + 2, y + 1, msg, { fg = color.BRIGHT_YELLOW })
end
```

---

## 进阶：测量富文本与自动换行高度

当文本里包含富文本标签、动态参数，或者限制了最大行宽（`max_width`）自动换行时，把同样的选项传给 `measurement`，就能提前知道换行后一共占几行：

```lua
local story = "f%<fg:bright_cyan>{value:hero}</fg> 推开了沉重的石门，前方传来低沉的轰鸣声。"
local opts = {
  max_width = 24,
  rich_params = { hero = "勇者" },
}

local w, h = measurement.get_text_size(story, opts)
draw.stroke_rect(2, 1, w + 4, h + 2)
draw.text(4, 2, story, opts)
```

---

## 常见注意点

- 想让测量结果和实际绘制严丝合缝，传给 `measurement.get_text_size` 的 `max_width`、`auto_wrap`、`rich_params`、`parse_mode` 应与 `draw.text` 保持一致。
- 如只想统计字符个数或字节数，请用 `utf8.len` / `utf8.byte_len`。
