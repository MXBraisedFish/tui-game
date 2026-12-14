# `measurement` 库使用教程

## 前言

本文档介绍 `measurement` 库的终端文本显示宽高测量方法，通过三个示例展示贴合文本框、带自动换行的富文本测量以及多行菜单项统一宽度计算的常见用法。

---

## 目录

| 章节                       | 说明                                         | 索引                                              |
| -------------------------- | -------------------------------------------- | ------------------------------------------------- |
| 三个测量方法               | 同步测量宽高或单测宽/高                      | [三个测量方法](#三个测量方法)                     |
| 示例一：绘制贴合内容的对话框 | 逐步骤测量宽高、计算居中位置并绘制边框       | [示例一：绘制贴合内容的对话框](#示例一绘制贴合内容的对话框) |
| 示例二：测量自动换行的富文本 | 传入 `max_width` 与 `rich_params` 预估总行数 | [示例二：测量自动换行的富文本](#示例二测量自动换行的富文本) |
| 示例三：计算多行菜单的最大列宽 | 遍历选项取最大显示宽度以统一菜单外框         | [示例三：计算多行菜单的最大列宽](#示例三计算多行菜单的最大列宽) |
| 常见注意点                 | 保持测量选项与绘制选项一致                   | [常见注意点](#常见注意点)                         |

## 链接

| 说明                          | 链接                                    |
| ----------------------------- | --------------------------------------- |
| `measurement` 库 API 使用文档 | [measurement](../../api/measurement.md) |
| 富文本语法                    | [富文本语法](../../format/RICH_TEXT.md) |
| `align` 使用教程              | [align](./align.md)                     |
| `draw` 使用教程               | [draw](./draw.md)                       |

---

## 三个测量方法

- `measurement.get_text_size(text, ...)`：返回 `width, height`（占用的最大列数与总行数）。
- `measurement.get_text_width(text, ...)`：仅返回占用的最大列数。
- `measurement.get_text_height(text, ...)`：仅返回占用的总行数。

---

## 示例一：绘制贴合内容的对话框

本示例分三步根据任意文本的实际显示宽度画出居中且大小刚好的边框。

### 步骤 1：测量文本显示宽高

```lua
local msg = "欢迎来到地下城！"
local text_w, text_h = measurement.get_text_size(msg)
```

### 步骤 2：加上内边距与边框厚度，算出外框尺寸与居中坐标

```lua
-- 左右边框各占 1 列 + 左右留白各 1 列 = +4；上下边框各占 1 行 = +2
local box_w = text_w + 4
local box_h = text_h + 2
local box_x, box_y = align.resolve_rect(box_w, box_h, align.CENTER, align.CENTER)
```

### 步骤 3：依次绘制边框与文本

```lua
function Render()
  draw.stroke_rect(box_x, box_y, box_w, box_h, { border_chars = char.ROUNDED_LINE })
  draw.text(box_x + 2, box_y + 1, msg, { fg = color.BRIGHT_YELLOW })
end
```

【需展示图】![示例一效果](../../image/edu_measurement_example_1.png)

---

## 示例二：测量自动换行的富文本

当文本包含 `f%` 样式标签、动态替换参数或限制了最大行宽 `max_width` 时，将同一份选项表分别传给 `measurement` 与 `draw.text`，即可准确获知换行后的高度：

```lua
local story = "f%<fg:bright_cyan>{value:hero}</fg> 推开石门，前方走廊深处传来低沉回响。"

-- 测量与绘制复用同一份选项表，确保结果一致
local text_opts = {
  max_width = 24,
  auto_wrap = true,
  rich_params = { hero = "勇者" },
}

local w, h = measurement.get_text_size(story, text_opts)
draw.stroke_rect(2, 1, w + 4, h + 2, { border_chars = char.LINE })
draw.text(4, 2, story, text_opts)
```

【需展示图】![示例二效果](../../image/edu_measurement_example_2.png)

---

## 示例三：计算多行菜单的最大列宽

制作垂直菜单时，先遍历所有菜单项找出最宽的一项，再按统一宽度绘制选中高亮条与外框：

```lua
local menu_items = { "开始新游戏", "继续冒险", "游戏设置", "退出" }

local function calc_menu_width(items)
  local max_w = 0
  for _, label in ipairs(items) do
    local w = measurement.get_text_width(label)
    if w > max_w then
      max_w = w
    end
  end
  return max_w
end

local item_w = calc_menu_width(menu_items)
local panel_w = item_w + 6 -- 预留光标前缀与右侧留白
```

---

## 常见注意点

- `measurement` 返回的是终端显示列数/行数；若只需统计字符个数或字节数，请使用 `utf8.len` / `utf8.byte_len`。
- 测量时传入的 `max_width`、`auto_wrap`、`parse_mode`、`rich_params` 应与后续 `draw.text` 保持一致。
