# `align` 库使用教程

## 前言

本文档介绍 `align` 库的对齐常量与坐标解析方法，通过三个示例展示画布居中排版、带边距的贴边布局以及图层切片内和自定义锚点的精确对齐方式。

---

## 目录

| 章节                       | 说明                                         | 索引                                              |
| -------------------------- | -------------------------------------------- | ------------------------------------------------- |
| 常量与三个计算方法         | 水平/垂直常量及 `resolve_x`/`y`/`rect`       | [常量与三个计算方法](#常量与三个计算方法)         |
| 示例一：将标题居中绘制到画布 | 逐步骤搭配 `measurement` 实现自适应居中      | [示例一：将标题居中绘制到画布](#示例一将标题居中绘制到画布) |
| 示例二：贴边布局与边距偏移 | 使用 `offset_x`/`offset_y` 摆放角落 HUD      | [示例二：贴边布局与边距偏移](#示例二贴边布局与边距偏移) |
| 示例三：在切片内对齐与自定义锚点 | 使用 `slice_id` 与 `anchor_x`/`anchor_y`   | [示例三：在切片内对齐与自定义锚点](#示例三在切片内对齐与自定义锚点) |
| 常见注意点                 | 尺寸正整数要求与轴向常量匹配                 | [常见注意点](#常见注意点)                         |

## 链接

| 说明                    | 链接                              |
| ----------------------- | --------------------------------- |
| `align` 库 API 使用文档 | [align](../../api/align.md)       |
| `measurement` 使用教程  | [measurement](./measurement.md)   |
| `slice` 使用教程        | [slice](./slice.md)               |

---

## 常量与三个计算方法

- **水平常量**：`align.LEFT`、`align.HORIZONTAL_CENTER`、`align.RIGHT`、`align.CENTER`、`align.AUTO`
- **垂直常量**：`align.TOP`、`align.VERTICAL_CENTER`、`align.BOTTOM`、`align.CENTER`、`align.AUTO`
- **方法**：`align.resolve_x`（仅算 x）、`align.resolve_y`（仅算 y）、`align.resolve_rect`（同时算 x 与 y）

---

## 示例一：将标题居中绘制到画布

本示例分两步实现窗口尺寸变化时依然自动居中的标题绘制。

### 步骤 1：测量文本的实际显示宽高

```lua
local title = "欢迎来到 TUI GAME"
-- 获取终端实际占用的列数与行数（宽字符自动按 2 列计）
local w, h = measurement.get_text_size(title)
```

### 步骤 2：调用 `align.resolve_rect` 算出左上角坐标并绘制

```lua
function Render()
  local w, h = measurement.get_text_size(title)
  -- 默认以画布（"base"）为参考容器，算出水平与垂直双居中的左上角坐标
  local x, y = align.resolve_rect(w, h, align.CENTER, align.CENTER)
  draw.text(x, y, title, { fg = color.BRIGHT_YELLOW, bold = true })
end
```

【需展示图】![示例一效果](../../image/edu_align_example_1.png)

---

## 示例二：贴边布局与边距偏移

将版本号或按键提示贴靠在画布右下角时，可以通过 `offset_x` 与 `offset_y` 往内回缩几格作为留白边距：

```lua
function Render()
  local hint = "ESC 暂停 | R 重开"
  local w, h = measurement.get_text_size(hint)

  -- 右下角对齐，再向左缩进 2 格、向上缩进 1 格
  local x, y = align.resolve_rect(w, h, align.RIGHT, align.BOTTOM, {
    offset_x = -2,
    offset_y = -1,
  })
  draw.text(x, y, hint, { fg = color.GRAY })
end
```

【需展示图】![示例二效果](../../image/edu_align_example_2.png)

---

## 示例三：在切片内对齐与自定义锚点

传入 `slice_id` 可直接按某个图层切片（或滚动框）的宽高计算对齐；若想围绕某个任意列坐标居中（例如角色头顶的血量文字），可传入 `anchor_x`：

```lua
-- 1. 在弹窗切片 popup 内部水平居中放置确认按钮
local btn_text = "[ 确 认 ]"
local bw = measurement.get_text_width(btn_text)
local bx = align.resolve_x(bw, align.HORIZONTAL_CENTER, { slice_id = popup })
draw.text(bx, 5, btn_text, { slice_id = popup, fg = color.BRIGHT_GREEN })

-- 2. 以角色中心列 player_x 为锚点，在头顶一行居中显示名字
local label = "勇者"
local lw = measurement.get_text_width(label)
local lx = align.resolve_x(lw, align.CENTER, { anchor_x = player_x })
draw.text(lx, player_y - 1, label, { fg = color.BRIGHT_CYAN })
```

【需展示图】![示例三效果](../../image/edu_align_example_3.png)

---

## 常见注意点

- `width` 与 `height` 须为 $[1, 65535]$ 内的正整数。
- 水平与垂直常量不可混传（例如不可将 `align.TOP` 传给 `resolve_x`）；`align.CENTER` 与 `align.AUTO` 在两个轴向上均可使用。
