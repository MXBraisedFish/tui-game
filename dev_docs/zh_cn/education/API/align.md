# `align` 库使用教程

## 前言

手写 `(canvas_width - text_width) // 2` 来算居中坐标虽然不难，但满屏都是这类算式很快就会眼花。`align` 库就是专门帮你按对齐方式自动算绘制左上角坐标的排版小助手。

---

## 目录

| 章节                 | 说明                                     | 索引                                          |
| -------------------- | ---------------------------------------- | --------------------------------------------- |
| 对齐常量与三个计算方法 | 快速认识水平/垂直对齐常量与 `resolve_*` | [对齐常量与三个计算方法](#对齐常量与三个计算方法) |
| 入门：把标题居中画到画布 | `measurement` + `align` 黄金搭档        | [入门：把标题居中画到画布](#入门把标题居中画到画布) |
| 进阶：在图层切片内排版与偏移 | 指定 `slice_id`、`offset_*` 与自定义锚点 | [进阶：在图层切片内排版与偏移](#进阶在图层切片内排版与偏移) |
| 常见注意点           | 水平与垂直常量不要传混                   | [常见注意点](#常见注意点)                     |

## 链接

| 说明                    | 链接                              |
| ----------------------- | --------------------------------- |
| `align` 库 API 使用文档 | [align](../../api/align.md)       |
| `measurement` 使用教程  | [measurement](./measurement.md)   |
| `slice` 使用教程        | [slice](./slice.md)               |

---

## 对齐常量与三个计算方法

- **水平方向**：`align.LEFT`、`align.HORIZONTAL_CENTER`、`align.RIGHT`、`align.CENTER`、`align.AUTO`
- **垂直方向**：`align.TOP`、`align.VERTICAL_CENTER`、`align.BOTTOM`、`align.CENTER`、`align.AUTO`
- **计算方法**：
  - `align.resolve_x(width, horizontal_align, ...)`：只算 x
  - `align.resolve_y(height, vertical_align, ...)`：只算 y
  - `align.resolve_rect(width, height, horizontal_align, vertical_align, ...)`：一次算出 `(x, y)`

---

## 入门：把标题居中画到画布

先用 `measurement.get_text_size` 量出文本宽高，再交给 `align.resolve_rect` 算坐标，哪怕窗口大小变化也能稳稳居中：

```lua
function Render()
  local title = "欢迎来到 TUI GAME"
  local w, h = measurement.get_text_size(title)
  local x, y = align.resolve_rect(w, h, align.CENTER, align.CENTER)
  draw.text(x, y, title, { fg = color.BRIGHT_YELLOW, bold = true })
end
```

---

## 进阶：在图层切片内排版与偏移

- 传 `slice_id` 可以直接按某个图层切片（或滚动框）的尺寸来算居中/右对齐。
- 传 `offset_x` / `offset_y` 可以在对齐结果上微调几格（比如底部往上留 1 行边距）。

```lua
-- 把版本号画在画布右下角，往左留 2 格、往上留 1 格边距
local ver = "v1.0"
local vw, vh = measurement.get_text_size(ver)
local vx, vy = align.resolve_rect(vw, vh, align.RIGHT, align.BOTTOM, {
  offset_x = -2,
  offset_y = -1,
})
draw.text(vx, vy, ver, { fg = color.GRAY })

-- 在弹窗图层切片 popup 内水平居中画按钮文字
local btn = "[ 确 认 ]"
local bw = measurement.get_text_width(btn)
local bx = align.resolve_x(bw, align.HORIZONTAL_CENTER, { slice_id = popup })
draw.text(bx, 6, btn, { slice_id = popup, fg = color.BRIGHT_GREEN })
```

---

## 常见注意点

- 传给 `resolve_x` / `resolve_y` 的 `width`、`height` 必须是 $[1, 65535]$ 内的正整数。
- 不要把垂直常量（如 `align.TOP`）传给水平参数，反之亦然（`align.CENTER` 与 `align.AUTO` 两个轴都可用）。
