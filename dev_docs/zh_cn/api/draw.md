# draw 库

`draw` 提供终端画布绘制指令。

---

# 目录

## 方法

| 方法          | 说明               | 定位                        |
| ------------- | ------------------ | --------------------------- |
| `text`        | 在指定位置绘制文本 | [text](#text)               |
| `fill_rect`   | 填充一个矩形区域   | [fill_rect](#fill_rect)     |
| `stroke_rect` | 绘制一个矩形边框   | [stroke_rect](#stroke_rect) |
| `erase_rect`  | 擦除指定矩形区域         | [erase_rect](#erase_rect)   |
| `grid`        | 批量绘制多行或多段样式文本 | [grid](#grid)               |

---

# 方法

## `text`

在指定位置绘制文本。

### 调用

```lua
draw.text
```

### 参数

#### 必填参数

| 参数名 | 类型    | 说明                  |
| ------ | ------- | --------------------- |
| `x`    | integer | 文本块左上角的 x 坐标 |
| `y`    | integer | 文本块左上角的 y 坐标 |
| `text` | string  | 要绘制的文本          |

#### 选填参数

| 参数名             | 类型                 | 默认值                   | 说明                               |
| ------------------ | -------------------- | ------------------------ | ---------------------------------- |
| `fg`               | string / const-color | `color.NONE`             | 前景色                             |
| `bg`               | string / const-color | `color.NONE`             | 背景色                             |
| `horizontal_align` | const-align          | `align.LEFT`             | 各行相对于最长显示行的水平对齐方式 |
| `auto_wrap`        | boolean              | `true`                   | 是否自动换行                       |
| `word_wrap`        | boolean              | `true`                   | 是否按完整单词换行                 |
| `max_width`        | integer / const-math | `math.POSITIVE_INFINITE` | 最大绘制宽度                       |
| `max_height`       | integer / const-math | `math.POSITIVE_INFINITE` | 最大绘制高度                       |
| `overflow_marker`  | string               | `"..."`                  | 文本溢出时使用的省略标记           |
| `parse_mode`       | const-string         | `string.AUTO`            | 文本解析模式                       |
| `rich_params`      | table                | `{}`                     | 富文本参数对象表                   |
| `bold`             | boolean              | `false`                  | 粗体                               |
| `italic`           | boolean              | `false`                  | 斜体                               |
| `underline`        | boolean              | `false`                  | 下划线                             |
| `strike`           | boolean              | `false`                  | 删除线                             |
| `blink`            | boolean              | `false`                  | 闪烁                               |
| `reverse`          | boolean              | `false`                  | 反显                               |
| `hidden`           | boolean              | `false`                  | 隐藏                               |
| `dim`              | boolean              | `false`                  | 暗淡                               |
| `slice_id`      | string               | `"base"`                 | 绘制目标画布或图层切片                   |

### 示例

```lua
draw.text(2, 1, "Hello TUI GAME", { fg = color.BRIGHT_RED })
draw.text(2, 2, "Hello TUI GAME", { fg = color.WHITE, italic = true })
```

**输出：**

![draw_text_example](../image/draw_text_example.png)

---

## `fill_rect`

填充一个矩形区域。

### 调用

```lua
draw.fill_rect
```

### 参数

#### 必填参数

| 参数名   | 类型    | 说明                |
| -------- | ------- | ------------------- |
| `x`      | integer | 矩形左上角的 x 坐标 |
| `y`      | integer | 矩形左上角的 y 坐标 |
| `width`  | integer | 矩形宽度            |
| `height` | integer | 矩形高度            |

#### 选填参数

| 参数名        | 类型                 | 默认值       | 说明             |
| ------------- | -------------------- | ------------ | ---------------- |
| `char`        | string               | `" "`         | 填充字符         |
| `fg`          | string / const-color | `color.NONE` | 前景色           |
| `bg`          | string / const-color | `color.NONE` | 背景色           |
| `slice_id` | string               | `"base"`     | 绘制目标画布或图层切片 |

### 示例

```lua
draw.fill_rect(2, 1, 10, 4, { bg = color.BLUE })
draw.fill_rect(13, 1, 10, 4, { char = "-", fg = color.GREEN })
```

**输出：**

![draw_fill_rect_example](../image/draw_fill_rect_example.png)

---

## `stroke_rect`

绘制一个矩形边框。

### 调用

```lua
draw.stroke_rect
```

### 参数

#### 必填参数

| 参数名   | 类型    | 说明                |
| -------- | ------- | ------------------- |
| `x`      | integer | 矩形左上角的 x 坐标 |
| `y`      | integer | 矩形左上角的 y 坐标 |
| `width`  | integer | 矩形宽度            |
| `height` | integer | 矩形高度            |

#### 选填参数

| 参数名        | 类型                 | 默认值       | 说明             |
| ------------- | -------------------- | ------------ | ---------------- |
| `fg`          | string / const-color | `color.NONE` | 边框前景色       |
| `bg`          | string / const-color | `color.NONE` | 边框背景色       |
| `border_chars` | table / const-char   | `char.LINE`  | 边框字符对象表   |
| `slice_id` | string               | `"base"`     | 绘制目标画布或图层切片 |

### 示例

```lua
local custom_border = {
  top = "-",
  top_left = "+",
  left = "|",
  bottom_left = "+",
  bottom = "-",
  bottom_right = "+",
  right = "|",
  top_right = "+",
}

draw.stroke_rect(2, 1, 12, 5, { fg = color.WHITE, border_chars = char.ROUNDED_LINE })
draw.stroke_rect(15, 1, 12, 5, { fg = color.YELLOW, border_chars = custom_border })
```

**输出：**

![draw_stroke_rect_example](../image/draw_stroke_rect_example.png)

### 额外说明

- 选填参数 `border_chars` 对象表结构：

```lua
{
  top = "─",          -- string / const-char（上边框字符）
  top_left = "┌",     -- string / const-char（左上角字符）
  left = "│",         -- string / const-char（左边框字符）
  bottom_left = "└",  -- string / const-char（左下角字符）
  bottom = "─",       -- string / const-char（下边框字符）
  bottom_right = "┘", -- string / const-char（右下角字符）
  right = "│",        -- string / const-char（右边框字符）
  top_right = "┐",    -- string / const-char（右上角字符）
}
```

---

## `erase_rect`

擦除指定矩形区域。

### 调用

```lua
draw.erase_rect
```

### 参数

#### 必填参数

| 参数名   | 类型    | 说明                |
| -------- | ------- | ------------------- |
| `x`      | integer | 矩形左上角的 x 坐标 |
| `y`      | integer | 矩形左上角的 y 坐标 |
| `width`  | integer | 矩形宽度            |
| `height` | integer | 矩形高度            |

#### 选填参数

| 参数名        | 类型   | 默认值   | 说明             |
| ------------- | ------ | -------- | ---------------- |
| `slice_id` | string | `"base"` | 绘制目标画布或图层切片 |

### 示例

```lua
draw.fill_rect(2, 1, 10, 4, { bg = color.BLUE })
draw.erase_rect(3, 2, 8, 2)
```

**输出：**

![draw_erase_rect_example](../image/draw_erase_rect_example.png)

---

## `grid`

批量绘制多行或多段样式文本。

### 调用

```lua
draw.grid
```

### 参数

#### 必填参数

| 参数名 | 类型    | 说明                  |
| ------ | ------- | --------------------- |
| `x`    | integer | 基准左上角的 x 坐标   |
| `y`    | integer | 基准左上角的 y 坐标   |
| `rows` | table   | 批量绘制条目顺序表    |

#### 选填参数

| 参数名     | 类型                 | 默认值       | 说明                   |
| ---------- | -------------------- | ------------ | ---------------------- |
| `fg`       | string / const-color | `color.NONE` | 默认前景色             |
| `bg`       | string / const-color | `color.NONE` | 默认背景色             |
| `bold`     | boolean              | `false`      | 默认粗体               |
| `italic`   | boolean              | `false`      | 默认斜体               |
| `underline`| boolean              | `false`      | 默认下划线             |
| `strike`   | boolean              | `false`      | 默认删除线             |
| `blink`    | boolean              | `false`      | 默认闪烁               |
| `reverse`  | boolean              | `false`      | 默认反显               |
| `hidden`   | boolean              | `false`      | 默认隐藏               |
| `dim`      | boolean              | `false`      | 默认暗淡               |
| `slice_id` | string               | `"base"`     | 绘制目标画布或图层切片 |

### 示例

```lua
draw.grid(2, 1, {
  "#####",
  { 0, 1, "#...#", color.GRAY },
  { x = 2, y = 1, text = "@", fg = color.BRIGHT_YELLOW, bold = true },
  { x = 0, y = 2, text = "#####" },
}, { fg = color.WHITE, bg = color.BLACK })
```

**输出：**

【需展示图】![draw_grid_example](../image/draw_grid_example.png)

### 额外说明

- 整次调用仅计入 **1 条**绘制指令；`rows` 最多包含 **16384** 条目，单帧累计绘制文本总量上限仍为 **1 MiB**。
- `rows` 顺序表的每一项支持以下 3 种格式（设当前索引为 `i`，从 1 开始）：
  - **字符串行**：`string`，绘制于 `(x, y + i - 1)`，继承选填参数中的默认样式。
  - **紧凑元组表**：`{ dx, dy, text [, fg [, bg [, bold]]] }`，绘制于 `(x + dx, y + dy)`，省略或为 `nil` 的样式字段继承默认样式。
  - **键值表**：必填 `text`（`string`）；选填 `x`（默认 `0`，相对偏移）、`y`（默认 `i - 1`，相对偏移）以及 `fg`、`bg`、`bold`、`italic`、`underline`、`strike`、`blink`、`reverse`、`hidden`、`dim`（覆盖默认样式，拒绝未知字段）。
