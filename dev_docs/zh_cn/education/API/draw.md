# `draw` 库使用教程

## 前言

本文档介绍 `draw` 库的五个基础绘制指令，通过四个由浅入深的示例，展示状态面板分层绘制、富文本与自动换行排版、局部擦除和切片绘制，以及 `draw.grid` 单指令批量绘图的常见用法。

---

## 目录

| 章节                       | 说明                                         | 索引                                              |
| -------------------------- | -------------------------------------------- | ------------------------------------------------- |
| 五个绘制指令                   | 文本、实心填充、边框描边、区域擦除与网格批量绘制 | [五个绘制指令](#五个绘制指令)                             |
| 示例一：分层绘制状态面板       | 逐步骤完成背景填充、边框描边与文字叠加           | [示例一：分层绘制状态面板](#示例一分层绘制状态面板)       |
| 示例二：富文本与限宽自动换行   | 使用 `f%` 样式标签、`rich_params` 与 `max_width` | [示例二：富文本与限宽自动换行](#示例二富文本与限宽自动换行) |
| 示例三：局部擦除与指定切片绘制 | 使用 `draw.erase_rect` 开窗及 `slice_id` 绘图    | [示例三：局部擦除与指定切片绘制](#示例三局部擦除与指定切片绘制) |
| 示例四：批量绘制网格与地图     | 用 `draw.grid` 在 1 条指令内绘制整片地图与高亮格 | [示例四：批量绘制网格与地图](#示例四批量绘制网格与地图)   |
| 常见注意点                     | 每帧重绘规则、单宽字符校验与每帧额度             | [常见注意点](#常见注意点)                                 |

## 链接

| 说明                   | 链接                                         |
| ---------------------- | -------------------------------------------- |
| `draw` 库 API 使用文档 | [draw](../../api/draw.md)                    |
| 富文本语法             | [富文本语法](../../format/RICH_TEXT.md)      |
| `slice` 使用教程       | [slice](./slice.md)                          |
| `color` 使用教程       | [color](./color.md)                          |

---

## 五个绘制指令

| 方法               | 作用                                                 |
| ------------------ | ---------------------------------------------------- |
| `draw.text`        | 绘制单行或多行文本，支持样式与富文本语法             |
| `draw.fill_rect`   | 用指定字符与颜色填充一块矩形区域                     |
| `draw.stroke_rect` | 绘制矩形边框（可配合 `char.*` 边框表）               |
| `draw.erase_rect`  | 擦除矩形区域内容，恢复为空白透明格                   |
| `draw.grid`        | 单条指令批量绘制多行字符串、紧凑元组或带样式文本条目 |

> 坐标系左上角为 `(0, 0)`，`x` 向右递增，`y` 向下递增；同一表面内后绘制的内容会覆盖先绘制的内容。

---

## 示例一：分层绘制状态面板

本示例分三步按「底色 → 边框 → 文字」顺序画出完整的角色信息面板。

### 步骤 1：填充面板底色

```lua
local function render_panel(x, y)
  -- 先铺设 24x6 的深蓝背景
  draw.fill_rect(x, y, 24, 6, { bg = color.BLUE })
```

### 步骤 2：绘制圆角外框

```lua
  -- 再在同一区域描边，保持 bg 一致避免边框四角露底
  draw.stroke_rect(x, y, 24, 6, {
    fg = color.BRIGHT_CYAN,
    bg = color.BLUE,
    border_chars = char.ROUNDED_LINE,
  })
```

### 步骤 3：叠加标题与状态文字

```lua
  -- 最后画内部文字
  draw.text(x + 2, y + 1, "角色状态", { fg = color.BRIGHT_YELLOW, bg = color.BLUE, bold = true })
  draw.text(x + 2, y + 3, "HP: 80 / 100", { fg = color.BRIGHT_GREEN, bg = color.BLUE })
end

function Render()
  render_panel(2, 1)
end
```

【需展示图】![示例一效果](../../image/edu_draw_example_1.png)

---

## 示例二：富文本与限宽自动换行

在文本前加上 `f%` 即可启用富文本样式标签与 `{value:...}` / `{key:...}` 动态替换；设置 `max_width` 与 `max_height` 可约束绘制区域，超出部分自动以 `overflow_marker` 省略：

```lua
function Render()
  draw.text(
    2, 2,
    "f%得分：<fg:bright_yellow><b>{value:score}</b></fg>  按 <fg:cyan>{key:jump}</fg> 跳跃，躲避前方障碍物！",
    {
      max_width = 28,
      max_height = 2,
      auto_wrap = true,
      overflow_marker = "...",
      rich_params = { score = 1280 },
    }
  )
end
```

【需展示图】![示例二效果](../../image/edu_draw_example_2.png)

---

## 示例三：局部擦除与指定切片绘制

在一片填充背景或图层切片中挖出透明“观察窗”时，可使用 `draw.erase_rect`；传入 `slice_id` 可将绘制目标切换为指定图层切片：

```lua
-- 1. 在画布铺满点状纹理后，中间挖出 12x4 的干净空白区
draw.fill_rect(2, 1, 24, 8, { char = ".", fg = color.GRAY })
draw.erase_rect(8, 3, 12, 4)
draw.stroke_rect(8, 3, 12, 4, { border_chars = char.LINE })

-- 2. 将内容绘制到指定图层切片 hud（坐标以 hud 左上角为 (0, 0)）
draw.text(1, 0, "SCORE: 900", { slice_id = hud, fg = color.BRIGHT_WHITE })
```

【需展示图】![示例三效果](../../image/edu_draw_example_3.png)

---

## 示例四：批量绘制网格与地图

绘制瓦片地图、棋盘或高密度界面时，逐格调用 `draw.text` 容易触碰每帧 4096 条绘制指令上限。改用 `draw.grid` 可将整块网格打包为 **1 条绘制指令**提交，并在同一顺序表中混用字符串行、紧凑元组与键值表：

```lua
function Render()
  -- 基准点为 (2, 1)，整次调用仅占 1 条绘制指令
  draw.grid(2, 1, {
    "#######",                                                        -- 1. 字符串行：按行号 (0, i - 1) 绘制
    { 0, 1, "#.....#", color.GRAY },                                  -- 2. 紧凑元组：{ dx, dy, text, fg, bg, bold }
    { 0, 2, "#.....#", color.GRAY },
    "#######",
    { x = 3, y = 1, text = "@", fg = color.BRIGHT_YELLOW, bold = true }, -- 3. 键值表：可覆盖完整样式字段
    { x = 5, y = 2, text = "$", fg = color.BRIGHT_GREEN },
  }, { fg = color.WHITE, bg = color.BLACK })
end
```

【需展示图】![示例四效果](../../image/edu_draw_example_4.png)

---

## 常见注意点

- 每一帧都会重新生成画面，所有需要显示的内容须在 `Render()` 中提交。
- `draw.fill_rect` 的 `char` 与 `draw.stroke_rect` 的边框字符均须为**显示宽度为 1 的单个 Unicode 字符**。
- 每帧绘制命令总数上限 **4096** 条、绘制文本总量上限 **1 MiB**；`draw.grid` 单次最多包含 **16384** 条目且仅占 1 条命令，但同样计入每帧 **1 MiB** 文本总量，详见文档⌊[模组脚本开发安全限制-单回调与帧渲染上限](../../format/SAFE.md#单回调与帧渲染上限)⌉。
