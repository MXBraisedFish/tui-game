# `color` 库使用教程

## 前言

本文档介绍 `color` 库的基础终端色常量、特殊颜色常量与真彩色构造方法，通过三个示例展示面板配色、动态 RGB 渐变以及透明背景叠加与富文本颜色的搭配方式。

---

## 目录

| 章节                       | 说明                                         | 索引                                              |
| -------------------------- | -------------------------------------------- | ------------------------------------------------- |
| 三类颜色写法               | 基础终端色、特殊常量与自定义真彩色           | [三类颜色写法](#三类颜色写法)                     |
| 示例一：为面板与文字配色   | 逐步骤搭配前景色、背景色与文字粗体           | [示例一：为面板与文字配色](#示例一为面板与文字配色) |
| 示例二：绘制动态 RGB 渐变与透明叠加 | 用 `color.rgb` 画色带并用 `TRANSPARENT` 叠字 | [示例二：绘制动态-rgb-渐变与透明叠加](#示例二绘制动态-rgb-渐变与透明叠加) |
| 示例三：使用 `color.hex` 拼接富文本 | 将十六进制颜色字符串嵌入 `f%` 富文本标签     | [示例三：使用-colorhex-拼接富文本](#示例三使用-colorhex-拼接富文本) |
| 常见注意点                 | `TRANSPARENT` 仅限背景与分量范围校验         | [常见注意点](#常见注意点)                         |

## 链接

| 说明                    | 链接                                    |
| ----------------------- | --------------------------------------- |
| `color` 库 API 使用文档 | [color](../../api/color.md)             |
| 富文本语法              | [富文本语法](../../format/RICH_TEXT.md) |
| `draw` 使用教程         | [draw](./draw.md)                       |

---

## 三类颜色写法

- **16 种基础终端色**：如 `color.RED`、`color.BRIGHT_CYAN`、`color.WHITE`、`color.GRAY`，实际色值会跟随玩家终端主题自适应。
- **自定义真彩色**：`color.rgb(r, g, b)` 生成 `"rgb(r,g,b)"`，`color.hex(r, g, b)` 生成 `"#rrggbb"`。
- **特殊常量**：`color.NONE` 表示恢复终端默认色；`color.TRANSPARENT` 表示透明背景（透出下层内容，**仅限背景色参数**）。

---

## 示例一：为面板与文字配色

本示例分两步为一个状态卡片设置统一背景色与高对比度文字颜色。

### 步骤 1：用 `draw.fill_rect` 铺设底色

```lua
local function draw_card_bg(x, y)
  -- 先填充 22x5 的深蓝色背景块
  draw.fill_rect(x, y, 22, 5, { bg = color.BLUE })
end
```

### 步骤 2：在底色上绘制高亮标题与正文

```lua
function Render()
  draw_card_bg(2, 1)
  -- 文字 bg 同样设为 color.BLUE，保持与底板背景一致
  draw.text(4, 2, "TUI GAME", {
    fg = color.BRIGHT_YELLOW,
    bg = color.BLUE,
    bold = true,
  })
  draw.text(4, 4, "HP: 95 / 100", {
    fg = color.BRIGHT_GREEN,
    bg = color.BLUE,
  })
end
```

【需展示图】![示例一效果](../../image/edu_color_example_1.png)

---

## 示例二：绘制动态 RGB 渐变与透明叠加

利用 `color.rgb` 逐列插值绘制平滑色带；在渐变底色上叠写文字时将 `bg` 设为 `color.TRANSPARENT`，可保留下方每格各自的底色不被覆盖：

```lua
function Render()
  -- 1. 绘制从红 (255, 40, 40) 到黄 (255, 220, 40) 的 20 格色带
  for i = 0, 19 do
    local g = math.floor(40 + i * 180 / 19)
    draw.fill_rect(2 + i, 2, 1, 3, { bg = color.rgb(255, g, 40) })
  end

  -- 2. 使用透明背景叠加黑色粗体字，底下渐变背景完整透出
  draw.text(7, 3, "GRADIENT", {
    fg = color.BLACK,
    bg = color.TRANSPARENT,
    bold = true,
  })
end
```

【需展示图】![示例二效果](../../image/edu_color_example_2.gif)

---

## 示例三：使用 `color.hex` 拼接富文本

需要根据血量或稀有度动态决定一段富文本的局部颜色时，可用 `color.hex` 生成 `#rrggbb` 字符串拼入 `<fg:...>` 标签：

```lua
local function draw_hp_label(x, y, ratio)
  -- 血量高时偏绿，血量低时偏红
  local r = math.round((1 - ratio) * 240)
  local g = math.round(ratio * 220)
  local hex = color.hex(r, g, 60)

  local text = "f%生命值：<fg:" .. hex .. "><b>" .. tostring(math.round(ratio * 100)) .. "%</b></fg>"
  draw.text(x, y, text)
end
```

【需展示图】![示例三效果](../../image/edu_color_example_3.png)

---

## 常见注意点

- `color.TRANSPARENT` **只能用于背景色（如 `bg`）**，传入前景色（`fg`）会抛出同步异常。
- `color.rgb` 与 `color.hex` 的三个通道均须为 $[0, 255]$ 内的整数。
- 富文本支持的颜色标签写法见文档⌊[富文本语法-附录-颜色代码](../../format/RICH_TEXT.md#颜色代码)⌉。
