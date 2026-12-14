# 字符着色器参数规范

## 前言

本文档列出 `effect` 库中着色器回调函数及字符格数据的结构定义与基本用法。

---

## 目录

| 章节                                    | 说明                         | 索引                                                                        |
| --------------------------------------- | ---------------------------- | --------------------------------------------------------------------------- |
| `process` 着色器函数                    | 字符格处理回调签名与默认值   | [process 着色器函数](#process-着色器函数)                                   |
| `char` 字符格表结构                     | `process` 接收与返回的表字段 | [char 字符格表结构](#char-字符格表结构)                                     |
| `cells` 返回值结构                      | `effect.cells` 返回的混合表  | [cells 返回值结构](#cells-返回值结构)                                       |
| `scope` 与 `include_continuation_cells` | 作用层级与宽字符占位处理参数 | [scope 与 include_continuation_cells](#scope-与-include_continuation_cells) |

## 链接

| 说明                     | 链接                       |
| ------------------------ | -------------------------- |
| `effect` 库 API 使用文档 | [effect](../api/effect.md) |

---

## `process` 着色器函数

对选中区域内每个字符格执行的处理回调，接收字符格表并返回修改后的字符格表。

### 默认值

```lua
function(char)
  return char
end
```

### 示例

```lua
effect.effect(5, 2, 10, 3, {
  process = function(char)
    char.fg = color.BRIGHT_GREEN
    return char
  end,
})
```

---

## `char` 字符格表结构

`process` 接收与返回的 `char` 表使用相同的字段定义。

### 字段结构

| 字段         | 类型    | 说明                                                 |
| ------------ | ------- | ---------------------------------------------------- |
| `char`       | string  | 字符格内容，空单元格为 `""`                          |
| `x`          | integer | 目标层绝对 x 坐标（`CANVAS` 为画布，`SLICE` 为切片） |
| `y`          | integer | 目标层绝对 y 坐标                                    |
| `relative_x` | integer | 相对着色器区域左上角的 x 坐标                        |
| `relative_y` | integer | 相对着色器区域左上角的 y 坐标                        |
| `fg`         | string  | 前景色（颜色字符串或 `"none"`）                      |
| `bg`         | string  | 背景色（颜色字符串或 `"none"`）                      |
| `bold`       | boolean | 是否加粗                                             |
| `italic`     | boolean | 是否斜体                                             |
| `underline`  | boolean | 是否有下划线                                         |
| `strike`     | boolean | 是否有删除线                                         |
| `blink`      | boolean | 是否闪烁                                             |
| `reverse`    | boolean | 是否反色                                             |
| `hidden`     | boolean | 是否隐藏                                             |
| `dim`        | boolean | 是否暗淡                                             |

> 返回表中省略的字段保留原单元格的值；`char` 须为 `""` 或单个可见字形。

### 坐标修改优先级

返回表中的坐标按 **x 轴**（`x` 与 `relative_x`）和 **y 轴**（`y` 与 `relative_y`）**分别独立判定**，**以绝对坐标的变化值为准**：

| 返回表坐标变化情况                         | 生效结果                                    |
| ------------------------------------------ | ------------------------------------------- |
| 仅修改 `x`（或 `y`）                       | 使用新的绝对坐标 `x`（或 `y`）              |
| 仅修改 `relative_x`（或 `relative_y`）     | 使用区域原点加上新的相对坐标                |
| 同时修改 `x` 与 `relative_x`（或 `y` 与 `relative_y`） | **以绝对坐标 `x`（或 `y`）的变化值为准**，忽略同轴相对坐标 |

> 直接修改传入的 `char` 表时（例如 `char.relative_x = char.relative_x + 1; return char`），若未改动 `char.x`，其值仍等于原始绝对坐标，因此 `relative_x` 的变化会正常生效；只有当 `x` 相对原值也发生了变化时，才会覆盖 `relative_x`。

### 示例

```lua
process = function(char)
  return {
    fg = color.BRIGHT_YELLOW,
    bold = true,
  }
end
```

---

## `cells` 返回值结构

`effect.cells` 返回包含 `n` 计数的混合表，每个元素的字段与 `char` 表相同，但不包含 `relative_x` 与 `relative_y`。

### 结构示例

```lua
{
  [1] = {
    char = "@",
    x = 5,
    y = 2,
    fg = "bright_blue",
    bg = "none",
    bold = false,
    italic = false,
    underline = false,
    strike = false,
    blink = false,
    reverse = false,
    hidden = false,
    dim = false,
  },
  n = 1,
}
```

---

## `scope` 与 `include_continuation_cells`

### `scope`

| 常量            | 说明                                           |
| --------------- | ---------------------------------------------- |
| `effect.CANVAS` | 作用于图层合成后的完整画布（默认）             |
| `effect.SLICE`  | 作用于指定图层切片（通过 `slice_id` 指定目标） |

### `include_continuation_cells`

| 值      | 说明                                 |
| ------- | ------------------------------------ |
| `false` | 区域仅覆盖宽字符占位格时跳过（默认） |
| `true`  | 区域覆盖宽字符占位格时一并选中该字符 |
