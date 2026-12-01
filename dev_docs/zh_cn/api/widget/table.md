# widget.table 库

`widget.table` 用于设置表格。

> 表格由绘制组件构成。

---

# 目录

## 方法

| 方法       | 说明                 | 定位                  |
| ---------- | -------------------- | --------------------- |
| `create`   | 创建一个表格对象     | [create](#create)     |
| `delete`   | 删除指定表格         | [delete](#delete)     |
| `clear`    | 删除所有表格         | [clear](#clear)       |
| `list`     | 获取所有表格信息     | [list](#list)         |
| `count`    | 返回当前表格的总数   | [count](#count)       |
| `draw`     | 绘制表格             | [draw](#draw)         |
| `set`      | 修改表格的参数       | [set](#set)           |
| `get_info` | 获取表格的完整信息表 | [get_info](#get_info) |
| `exists`   | 检查表格是否存在     | [exists](#exists)     |

---

# 方法

## `create`

创建一个表格对象。

### 调用

```lua
widget.table.create
```

### 参数

#### 必填参数

| 参数名    | 类型  | 说明     |
| --------- | ----- | -------- |
| `content` | table | 表格内容 |

#### 选填参数

| 参数名            | 类型                         | 默认值                                    | 说明                     |
| ----------------- | ---------------------------- | ----------------------------------------- | ------------------------ |
| `auto_wrap`       | boolean                      | `true`                                    | 是否自动换行             |
| `overflow_scroll` | boolean                      | `true`                                    | 越界内容是否左右滚动展示 |
| `align`           | table                        | `{ default = { align.LEFT, align.TOP }}` | 单元格对齐方式           |
| `max_width`       | integer / table / const-math | `math.POSITIVE_INFINITE`                  | 各列最大宽度             |
| `max_height`      | integer / table / const-math | `math.POSITIVE_INFINITE`                  | 各行最大高度             |
| `fixed_width`     | boolean                      | `true`                                    | 固定列宽                 |
| `fixed_height`    | boolean                      | `true`                                    | 固定行高                 |

### 返回值

返回一个值。

| 类型   | 说明    |
| ------ | ------- |
| string | 表格 ID |

### 示例

```lua
function Init(ctx)
  tb = widget.table.create({
    {"NAME", "AGE", "GENDER", "JOB"},
    {"Bob", 25, "Male", "Engineer"},
    {"Alice", 30, "Female", "Teacher"},
    {"Peter", 28, "Male", "Designer"}
  }, {
    align = {
      default = { align.CENTER, align.CENTER }
    },
    max_width = {
      [1] = 10,
      [2] = 6,
      [3] = 8,
      [4] = math.POSITIVE_INFINITE
    }
  })
end

function Render()
  widget.table.draw(tb, 5, 2)
end
```

**输出：**

![widget_table_create_example](../../image/widget_table_create_example.png)

---

## `delete`

删除指定表格。

### 调用

```lua
widget.table.delete
```

### 参数

#### 必填参数

| 参数名 | 类型   | 说明    |
| ------ | ------ | ------- |
| `id`   | string | 表格 ID |

### 返回值

返回一个值。

| 类型    | 说明         |
| ------- | ------------ |
| boolean | 删除是否成功 |

### 示例

```lua
local tb = widget.table.create({})
debug.print(tb)

debug.print(widget.table.delete(tb))

debug.print(table.pretty(widget.table.list()))
```

**输出：**

```lua
table_001
true
{
  n = 0
}
```

---

## `clear`

删除所有表格。

### 调用

```lua
widget.table.clear
```

### 返回值

返回一个值。

| 类型    | 说明         |
| ------- | ------------ |
| boolean | 删除是否成功 |

### 示例

```lua
widget.table.create({})
widget.table.create({})
widget.table.create({})
widget.table.create({})

debug.print(widget.table.clear())

debug.print(table.pretty(widget.table.list()))
```

**输出：**

```lua
true
{
  n = 0
}
```

---

## `list`

获取所有表格信息。

### 调用

```lua
widget.table.list
```

### 返回值

返回一个值。

| 类型  | 说明                 |
| ----- | -------------------- |
| table | 所有表格信息的混合表 |

### 示例

```lua
local tb = widget.table.create({})

debug.print(table.pretty(widget.table.list()))
```

**输出：**

```lua
{
  [1] = {
    id = "table_001",
    content = {},
    auto_wrap = true,
    overflow_scroll = true,
    align = {
      default = {
        [1] = "left", 
        [2] = "top"
      }
    },
    max_width = inf,
    max_height = inf,
    fixed_width = true,
    fixed_height = true
  },
  n = 1
}
```

### 额外说明

- 返回值混合表结构如下：

```lua
{
  [1] = {
    id = "table_001",       -- string（表格 ID）
    content = {},           -- table（表格内容）
    auto_wrap = true,       -- boolean（自动换行）
    overflow_scroll = true, -- boolean（越界内容是否左右滚动显示）
    align = {               -- table（单元格对齐方式）
      default = {
        [1] = "left", 
        [2] = "top"
      }
    },
    max_width = inf,        -- integer / table / const-math（列最大宽度）
    max_height = inf,       -- integer / table / const-math（行最大高度）
    fixed_width = true,     -- boolean（固定列宽）
    fixed_height = true     -- boolean（固定行高）
  },
  n = 1                     -- integer（表格数量）
}
```

---

## `count`

返回当前表格的总数。

### 调用

```lua
widget.table.count
```

### 返回值

返回一个值。

| 类型    | 说明     |
| ------- | -------- |
| integer | 表格总数 |

### 示例

```lua
widget.table.create({})
widget.table.create({})

debug.print(widget.table.count())
```

**输出：**

```lua
2
```

---

## `draw`

绘制表格。

### 调用

```lua
widget.table.draw
```

### 参数

#### 必填参数

| 参数名 | 类型    | 说明                    |
| ------ | ------- | ----------------------- |
| `id`   | string  | 表格 ID                 |
| `x`    | integer | 表格左上角位置的 x 坐标 |
| `y`    | integer | 表格左上角位置的 y 坐标 |

#### 选填参数

| 参数名     | 类型   | 默认值   | 说明             |
| ---------- | ------ | -------- | ---------------- |
| `slice_id` | string | `"base"` | 绘制目标图层切片 |

### 返回值

无返回值。

### 示例

```lua
function Init(ctx)
  tb = widget.table.create({
    {"NAME", "AGE", "GENDER", "JOB"},
    {"Bob", 25, "Male", "Engineer"},
    {"Alice", 30, "Female", "Teacher"},
    {"Peter", 28, "Male", "Designer"}
  }, {
    align = {
      default = { align.CENTER, align.CENTER }
    },
    max_width = {
      [1] = 10,
      [2] = 6,
      [3] = 8,
      [4] = math.POSITIVE_INFINITE
    }
  })
end

function Render()
  widget.table.draw(tb, 5, 2)
end
```

**输出：**

![widget_table_create_example](../../image/widget_table_create_example.png)

---

## `set`

修改表格的参数。

### 调用

```lua
widget.table.set
```

### 参数

#### 必填参数

| 参数名 | 类型   | 说明    |
| ------ | ------ | ------- |
| `id`   | string | 表格 ID |

#### 选填参数

| 参数名            | 类型                         | 默认值   | 说明                     |
| ----------------- | ---------------------------- | -------- | ------------------------ |
| `content`         | table                        | 保持原值 | 表格内容                 |
| `auto_wrap`       | boolean                      | 保持原值 | 是否自动换行             |
| `overflow_scroll` | boolean                      | 保持原值 | 越界内容是否左右滚动展示 |
| `align`           | table                        | 保持原值 | 单元格对齐方式           |
| `max_width`       | integer / table / const-math | 保持原值 | 各列最大宽度             |
| `max_height`      | integer / table / const-math | 保持原值 | 各行最大高度             |
| `fixed_width`     | boolean                      | 保持原值 | 固定列宽                 |
| `fixed_height`    | boolean                      | 保持原值 | 固定行高                 |

### 返回值

返回一个值。

| 类型    | 说明         |
| ------- | ------------ |
| boolean | 修改是否成功 |

### 示例

```lua
local tb = widget.table.create({})

debug.print(widget.table.set(tb, { content = {
        {"1", "2"},
        {"3", "4"}
      }
    }
  )
)

debug.print(table.pretty(widget.table.get_info(tb)))
```

**输出：**

```lua
true
{
  id = "table_001",       -- string（表格 ID）
  content = {             -- table（表格内容）
    { [1] = "1", [2] = "2"},
    { [1] = "3", [2] = "4"}
  },
  auto_wrap = true,       -- boolean（自动换行）
  overflow_scroll = true, -- boolean（越界内容是否左右滚动显示）
  align = {               -- table（单元格对齐方式）
    default = {
      [1] = "left", 
      [2] = "top"
    }
  },
  max_width = inf,        -- integer / table / const-math（列最大宽度）
  max_height = inf,       -- integer / table / const-math（行最大高度）
  fixed_width = true,     -- boolean（固定列宽）
  fixed_height = true     -- boolean（固定行高）
}
```

---

## `get_info`

获取表格的完整信息表。

### 调用

```lua
widget.table.get_info
```

### 参数

#### 必填参数

| 参数名 | 类型   | 说明    |
| ------ | ------ | ------- |
| `id`   | string | 表格 ID |

### 返回值

返回一个值。

| 类型  | 说明             |
| ----- | ---------------- |
| table | 该表格信息对象表 |

### 示例

```lua
local tb = widget.table.create({})

debug.print(table.pretty(widget.table.get_info(tb)))
```

**输出：**

```lua
{
  id = "table_001",
  content = {},
  auto_wrap = true,
  overflow_scroll = true,
  align = {
    default = {
      [1] = "left", 
      [2] = "top"
    }
  },
  max_width = inf,
  max_height = inf,
  fixed_width = true,
  fixed_height = true
}
```

### 额外说明

- 返回对象表包含以下字段：

```lua
{
  id = "table_001",       -- string（表格 ID）
  content = {},           -- table（表格内容）
  auto_wrap = true,       -- boolean（自动换行）
  overflow_scroll = true, -- boolean（越界内容是否左右滚动显示）
  align = {               -- table（单元格对齐方式）
    default = {
      [1] = "left", 
      [2] = "top"
    }
  },
  max_width = inf,        -- integer / table / const-math（列最大宽度）
  max_height = inf,       -- integer / table / const-math（行最大高度）
  fixed_width = true,     -- boolean（固定列宽）
  fixed_height = true     -- boolean（固定行高）
}
```

---

## `exists`

检查表格是否存在。

### 调用

```lua
widget.table.exists
```

### 参数

#### 必填参数

| 参数名 | 类型   | 说明    |
| ------ | ------ | ------- |
| `id`   | string | 表格 ID |

### 返回值

返回一个值。

| 类型    | 说明           |
| ------- | -------------- |
| boolean | 该表格是否存在 |

### 示例

```lua
local tb = widget.table.create({})
debug.print(widget.table.exists(tb))

widget.table.delete(tb)
debug.print(widget.table.exists(tb))
```

**输出：**

```lua
true
false
```
