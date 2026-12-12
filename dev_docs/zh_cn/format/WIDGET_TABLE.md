# 表格组件参数规范

## 前言

本文档列出 `widget.table` 库中各配置参数的结构定义与基本用法。

---

## 目录

| 章节                               | 说明                   | 索引                                                                |
| ---------------------------------- | ---------------------- | ------------------------------------------------------------------- |
| `content`                          | 表格二维内容结构       | [content](#content)                                                 |
| `align`                            | 单元格对齐配置结构     | [align](#align)                                                     |
| `max_width` 与 `max_height`        | 列宽与行高上限配置结构 | [max_width 与 max_height](#max_width-与-max_height)                 |
| `fixed_width` 与 `fixed_height`    | 固定宽高控制           | [fixed_width 与 fixed_height](#fixed_width-与-fixed_height)         |
| `auto_wrap` 与 `overflow_scroll`   | 自动换行与越界滚动控制 | [auto_wrap 与 overflow_scroll](#auto_wrap-与-overflow_scroll)       |

## 链接

| 说明                           | 链接                                     |
| ------------------------------ | ---------------------------------------- |
| `widget.table` 库 API 使用文档 | [widget.table](../api/widget/table.md)   |
| `align` 库 API 使用文档        | [align](../api/align.md)                 |
| 富文本语法                     | [富文本语法](./RICH_TEXT.md)             |

---

## `content`

二维数组表，按行组织单元格文本，可为空表 `{}`。

- 外层行数组须连续无空洞；行内单元格允许空洞（自动补 `""`）。
- 非字符串单元格值会自动转为字符串，文本支持富文本语法（`f%` 开头）。

### 示例

```lua
content = {
  { "NAME", "AGE", "JOB" },
  { [1] = "Alice", [3] = "Teacher" }, -- 等价于 { "Alice", "", "Teacher" }
}
```

---

## `align`

控制单元格在水平与垂直方向上的对齐方式。

### 字段结构

| 字段      | 类型                                      | 说明                                                                |
| --------- | ----------------------------------------- | ------------------------------------------------------------------- |
| `default` | `{ const-align, const-align }`            | 默认对齐，依次为水平、垂直方向（默认 `{ align.LEFT, align.TOP }`）  |
| `rows`    | `{ [行号] = const-align }`                | 按行指定对齐（从 `1` 开始，允许空洞）                               |
| `cols`    | `{ [列号] = const-align }`                | 按列指定对齐（从 `1` 开始，允许空洞）                               |
| `cells`   | `{ [行号] = { [列号] = const-align } }`   | 按单元格指定对齐（从 `1` 开始，允许空洞）                           |

> 水平与垂直方向独立生效，优先级：`cells > rows > cols > default`。

### 示例

```lua
align = {
  default = { align.LEFT, align.TOP },
  rows = {
    [1] = align.CENTER,
  },
  cols = {
    [2] = align.RIGHT,
  },
  cells = {
    [2] = {
      [3] = align.HORIZONTAL_CENTER,
    },
  },
}
```

---

## `max_width` 与 `max_height`

设置各列最大宽度（`max_width`）与各行最大高度（`max_height`）。

### 参数结构

| 写法          | 类型                               | 说明                                                        |
| ------------- | ---------------------------------- | ----------------------------------------------------------- |
| 统一上限      | integer                            | 所有列 / 行共用该上限，范围 $[1, 65535]$                    |
| 无限制        | const-math                         | `math.POSITIVE_INFINITE`，按内容自动撑开（默认）            |
| 按列 / 行指定 | `{ [编号] = integer / const-math }` | 按列号 / 行号单独指定（从 `1` 开始，允许空洞，未指定无限制） |

### 示例

```lua
-- 统一上限
max_width = 12

-- 按列指定
max_width = {
  [1] = 10,
  [2] = 6,
  [4] = math.POSITIVE_INFINITE,
}
```

---

## `fixed_width` 与 `fixed_height`

控制内容不足上限时的列宽 / 行高表现（对无限制项无效）。

| 值      | 说明                                 |
| ------- | ------------------------------------ |
| `true`  | 强制按上限宽度 / 高度渲染（默认）    |
| `false` | 未达上限时按实际内容宽度 / 高度收缩  |

---

## `auto_wrap` 与 `overflow_scroll`

控制单元格内容超出列宽或行高上限时的显示方式。

| 参数组合                                   | 表现                                         |
| ------------------------------------------ | -------------------------------------------- |
| `auto_wrap = true`                         | 在有限 `max_width` 内按词自动换行            |
| `auto_wrap = false`，`overflow_scroll = true`  | 超宽内容自动水平往返滚动                     |
| `auto_wrap = false`，`overflow_scroll = false` | 超宽内容以 `...` 省略显示；超高内容直接截断  |
