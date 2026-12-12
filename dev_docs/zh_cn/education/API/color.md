# `color` 库使用教程

## 前言

`color` 库用来给终端文字、背景、边框和组件配色。它既内置了 16 种基础终端色和特殊颜色常量，也支持用 `color.rgb` / `color.hex` 构造任意真彩色。

---

## 目录

| 章节                 | 说明                                     | 索引                                          |
| -------------------- | ---------------------------------------- | --------------------------------------------- |
| 三类颜色写法         | 基础常量、特殊常量与自定义真彩色         | [三类颜色写法](#三类颜色写法)                 |
| 入门：给文字和背景配色 | 搭配 `draw.text` 与 `draw.fill_rect`   | [入门：给文字和背景配色](#入门给文字和背景配色) |
| 进阶：动态渐变与透明背景 | 用 `color.rgb` 做渐变、分清 `NONE` 与 `TRANSPARENT` | [进阶：动态渐变与透明背景](#进阶动态渐变与透明背景) |
| 常见注意点           | `TRANSPARENT` 仅限背景色                 | [常见注意点](#常见注意点)                     |

## 链接

| 说明                    | 链接                                        |
| ----------------------- | ------------------------------------------- |
| `color` 库 API 使用文档 | [color](../../api/color.md)                 |
| 富文本语法              | [富文本语法](../../format/RICH_TEXT.md)     |
| `draw` 使用教程         | [draw](./draw.md)                           |

---

## 三类颜色写法

1. **16 种基础终端色**：`color.RED`、`color.BRIGHT_CYAN`、`color.WHITE`、`color.GRAY` 等，会随玩家终端主题自适应。
2. **自定义真彩色**：
   - `color.rgb(255, 128, 0)` → `"rgb(255,128,0)"`
   - `color.hex(255, 128, 0)` → `"#ff8000"`
3. **两个特殊常量**：
   - `color.NONE`：恢复终端默认前景色/背景色。
   - `color.TRANSPARENT`：背景完全透明，透出下层画布或切片的内容（**仅可用于背景 `bg`**）。

---

## 入门：给文字和背景配色

```lua
function Render()
  -- 画一个深蓝底色面板，上面写亮黄色标题
  draw.fill_rect(2, 1, 20, 5, { bg = color.BLUE })
  draw.text(4, 3, "TUI GAME", {
    fg = color.BRIGHT_YELLOW,
    bg = color.BLUE,
    bold = true,
  })
end
```

---

## 进阶：动态渐变与透明背景

利用 `color.rgb` 可以很轻松地在循环中画出彩色渐变条；在叠加文字到彩色背景上时，把 `bg` 设为 `color.TRANSPARENT` 可以保留底色不被抹掉：

```lua
function Render()
  -- 画一条红到黄的横向渐变色带
  for i = 0, 19 do
    local g = math.floor(i * 255 / 19)
    draw.fill_rect(2 + i, 2, 1, 3, { bg = color.rgb(255, g, 0) })
  end

  -- 使用透明背景叠加黑色文字，底下的渐变色不会被盖住
  draw.text(6, 3, "GRADIENT", {
    fg = color.BLACK,
    bg = color.TRANSPARENT,
    bold = true,
  })
end
```

---

## 常见注意点

- `color.TRANSPARENT` **只能传给背景色参数（如 `bg`）**，传给前景色（`fg`）会报错。
- `color.rgb` 与 `color.hex` 的三个分量都必须是 $[0, 255]$ 内的整数。
- 想在一段文字里混用多种颜色，可以直接在富文本字符串里写 `<fg:...>` 标签，见文档⌊[富文本语法](../../format/RICH_TEXT.md)⌉。
