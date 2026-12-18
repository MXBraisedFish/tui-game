# effect 库

`effect` 提供画布字符着色器。

---

# 目录

## 常量

| 常量     | 说明                         | 定位              |
| -------- | ---------------------------- | ----------------- |
| `CANVAS` | 着色器作用于合成后的完整画布 | [CANVAS](#canvas) |
| `SLICE`  | 着色器作用于指定图层切片     | [SLICE](#slice)   |

## 方法

| 方法       | 说明                             | 定位                  |
| ---------- | -------------------------------- | --------------------- |
| `cells`    | 获取指定区域的所有字符格信息     | [cells](#cells)       |
| `effect`   | 使用临时字符着色器作用于区域字符 | [effect](#effect)     |
| `create`   | 创建一个字符着色器对象           | [create](#create)     |
| `delete`   | 删除指定字符着色器               | [delete](#delete)     |
| `clear`    | 删除所有字符着色器               | [clear](#clear)       |
| `list`     | 获取所有字符着色器信息           | [list](#list)         |
| `count`    | 返回当前字符着色器的总数         | [count](#count)       |
| `apply`    | 应用字符着色器                   | [apply](#apply)       |
| `set`      | 修改字符着色器的参数             | [set](#set)           |
| `get_info` | 获取字符着色器的完整信息表       | [get_info](#get_info) |
| `exists`         | 检查字符着色器是否存在           | [exists](#exists)                 |
| `compile_shader` | 编译无循环字节码着色器           | [compile_shader](#compile_shader) |
| `delete_shader`  | 删除指定已编译着色器             | [delete_shader](#delete_shader)   |
| `run_shader`     | 运行已编译字节码着色器           | [run_shader](#run_shader)         |
| `run_pipeline`   | 运行原生声明式着色管线           | [run_pipeline](#run_pipeline)     |

---

# 常量

## `CANVAS`

着色器作用于合成后的完整画布。

### 调用

```lua
effect.CANVAS
```

### 可用于

- 参数 `scope`

### 示例

```lua
function Init(ctx)
  s1 = slice.create(5, 3, { bg = color.BRIGHT_BLUE })
  s2 = slice.create(5, 3, { bg = color.BRIGHT_RED })
end

function Render()
  draw.text(0, 1, "@@@@@", { slice_id = s1 })
  draw.text(0, 1, "$$$$$", { slice_id = s2 })

  slice.draw(s1, 0, 0)
  slice.draw(s2, 3, 0)

  effect.effect(0, 0, 8, 3, {
    process = function(char)
      char.fg = color.BRIGHT_GREEN
      return char
    end,
    scope = effect.CANVAS
  })
end
```

**输出：**

![effect_CANVAS_example](../image/effect_CANVAS_example.png)

### 等值

```text
"canvas"
```

---

## `SLICE`

着色器作用于指定图层切片。

### 调用

```lua
effect.SLICE
```

### 可用于

- 参数 `scope`

### 示例

```lua
function Init(ctx)
  s1 = slice.create(5, 3, { bg = color.BRIGHT_BLUE })
  s2 = slice.create(5, 3, { bg = color.BRIGHT_RED })
end

function Render()
  draw.text(0, 1, "@@@@@", { slice_id = s1 })
  draw.text(0, 1, "$$$$$", { slice_id = s2 })

  slice.draw(s1, 0, 0)
  slice.draw(s2, 3, 0)

  effect.effect(0, 0, 5, 3, {
    process = function(char)
      char.fg = color.BRIGHT_GREEN
      return char
    end,
    scope = effect.SLICE,
    slice_id = s1
  })
end
```

**输出：**

![effect_SLICE_example](../image/effect_SLICE_example.png)

### 等值

```text
"slice"
```

---

# 方法

## `cells`

获取指定区域的所有字符格信息。

### 调用

```lua
effect.cells
```

### 参数

#### 必填参数

| 参数名   | 类型    | 说明                    |
| -------- | ------- | ----------------------- |
| `x`      | integer | 作用区域左上角的 x 坐标 |
| `y`      | integer | 作用区域左上角的 y 坐标 |
| `width`  | integer | 作用区域宽度            |
| `height` | integer | 作用区域高度            |

#### 选填参数

| 参数                         | 类型         | 默认值          | 含义                   |
| ---------------------------- | ------------ | --------------- | ---------------------- |
| `include_continuation_cells` | boolean      | `false`         | 占位符是否命中宽字符   |
| `scope`                      | const-effect | `effect.CANVAS` | 作用层级               |
| `slice_id`                   | string       | `"base"`        | 作用目标画布或图层切片 |

### 返回值

返回一个值。

| 类型  | 说明                   |
| ----- | ---------------------- |
| table | 所选区域的所有字符信息 |

### 示例

```lua
local is_draw = false
local is_print = false

function Update()
  if is_draw and not is_print then
    local chars = effect.cells(5, 2, 2, 1)
    debug.print(table.pretty(chars))
    is_print = true
  end
end

function Render()
  draw.text(5, 2, "@", { fg = color.BRIGHT_BLUE })
  draw.text(6, 2, "@", { fg = color.BRIGHT_RED })
  is_draw = true
end
```

**输出：**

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
    dim = false
  },
  [2] = {
    char = "@",
    x = 6,
    y = 2,
    fg = "bright_red",
    bg = "none",
    bold = false,
    italic = false,
    underline = false,
    strike = false,
    blink = false,
    reverse = false,
    hidden = false,
    dim = false
  },
  n = 2
}
```

### 额外说明

- 返回值混合表结构如下：

```lua
{
  {
    char = "@",         -- string（字符）
    x = 5,              -- integer（当前字符起始 x 坐标）
    y = 2,              -- integer（当前字符起始 y 坐标）
    fg = "bright_blue", -- string（前景色）
    bg = "none",        -- string（背景色）
    bold = false,       -- boolean（加粗）
    italic = false,     -- boolean（斜体）
    underline = false,  -- boolean（下划线）
    strike = false,     -- boolean（删除线）
    blink = false,      -- boolean（闪烁）
    reverse = false,    -- boolean（反转）
    hidden = false,     -- boolean（隐藏）
    dim = false         -- boolean（暗淡）
  },
  n = 1,                -- integer（字符数量）
}
```

---

## `effect`

使用临时字符着色器作用于区域字符。

### 调用

```lua
effect.effect
```

### 参数

#### 必填参数

| 参数名   | 类型    | 说明                    |
| -------- | ------- | ----------------------- |
| `x`      | integer | 作用区域左上角的 x 坐标 |
| `y`      | integer | 作用区域左上角的 y 坐标 |
| `width`  | integer | 作用区域宽度            |
| `height` | integer | 作用区域高度            |

#### 选填参数

| 参数                         | 类型         | 默认值                           | 含义                   |
| ---------------------------- | ------------ | -------------------------------- | ---------------------- |
| `process`                    | function     | `function(char) return char end` | 处理函数               |
| `scope`                      | const-effect | `effect.CANVAS`                  | 作用层级               |
| `include_continuation_cells` | boolean      | `false`                          | 占位符是否命中宽字符   |
| `slice_id`                   | string       | `"base"`                         | 作用目标画布或图层切片 |

### 示例

```lua
draw.text(5, 2, "@@@@@\n@@@@@\n@@@@@")
effect.effect(5, 2, 5, 3, {
  process = function(char)
    local r, g, b = random.randint({ min = 0, max = 255 }), random.randint({ min = 0, max = 255 }), random.randint({ min = 0, max = 255 })
    char.fg = color.rgb(r, g, b)
    return char
  end
})
```

**输出：**

![effect_effect_example](../image/effect_effect_example.gif)

---

## `create`

创建一个字符着色器对象。

### 调用

```lua
effect.create
```

### 参数

#### 必填参数

| 参数名   | 类型    | 说明         |
| -------- | ------- | ------------ |
| `width`  | integer | 作用区域宽度 |
| `height` | integer | 作用区域高度 |

#### 选填参数

| 参数                         | 类型         | 默认值                           | 含义                 |
| ---------------------------- | ------------ | -------------------------------- | -------------------- |
| `process`                    | function     | `function(char) return char end` | 处理函数             |
| `scope`                      | const-effect | `effect.CANVAS`                  | 作用层级             |
| `include_continuation_cells` | boolean      | `false`                          | 占位符是否命中宽字符 |

### 返回值

返回一个值。

| 类型   | 说明          |
| ------ | ------------- |
| string | 字符着色器 ID |

### 示例

```lua
function Init(ctx)
  ef = effect.create(5, 3, {
  process = function(char)
    local r, g, b = random.randint({ min = 0, max = 255 }), random.randint({ min = 0, max = 255 }), random.randint({ min = 0, max = 255 })
    char.fg = color.rgb(r, g, b)
    return char
  end
})
end

function Render()
  draw.text(5, 2, "@@@@@\n@@@@@\n@@@@@")
  effect.apply(ef, 5, 2)
end
```

**输出：**

![effect_effect_example](../image/effect_effect_example.gif)

---

## `delete`

删除指定字符着色器。

### 调用

```lua
effect.delete
```

### 参数

#### 必填参数

| 参数名 | 类型   | 说明          |
| ------ | ------ | ------------- |
| `id`   | string | 字符着色器 ID |

### 返回值

返回一个值。

| 类型    | 说明         |
| ------- | ------------ |
| boolean | 删除是否成功 |

### 示例

```lua
local ef = effect.create(20, 10)
debug.print(ef)

debug.print(effect.delete(ef))

debug.print(table.pretty(effect.list()))
```

**输出：**

```lua
effect_001
true
{
  n = 0
}
```

---

## `clear`

删除所有字符着色器。

### 调用

```lua
effect.clear
```

### 返回值

返回一个值。

| 类型    | 说明         |
| ------- | ------------ |
| boolean | 删除是否成功 |

### 示例

```lua
effect.create(20, 10)
effect.create(30, 8)
effect.create(40, 6)
effect.create(50, 4)

debug.print(effect.clear())

debug.print(table.pretty(effect.list()))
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

获取所有字符着色器信息。

### 调用

```lua
effect.list
```

### 返回值

返回一个值。

| 类型  | 说明                       |
| ----- | -------------------------- |
| table | 所有字符着色器信息的混合表 |

### 示例

```lua
local ef = effect.create(20, 10)

debug.print(table.pretty(effect.list()))
```

**输出：**

```lua
{
  [1] = {
    id = "effect_001",
    width = 20,
    height = 10,
    process = <function>,
    scope = "canvas",
    include_continuation_cells = false
  },
  n = 1
}
```

### 额外说明

- 返回值混合表结构如下：

```lua
{
  {
    id = "effect_001",                 -- string（字符着色器 ID）
    width = 20,                        -- integer（作用区域宽度）
    height = 10,                       -- integer（作用区域高度）
    process = <function>,              -- function（处理函数）
    scope = "canvas",                  -- string（作用层级）
    include_continuation_cells = false -- boolean（占位符是否命中宽字符）
  },
  n = 1,                               -- integer（字符着色器数量）
}
```

---

## `count`

返回当前字符着色器的总数。

### 调用

```lua
effect.count
```

### 返回值

返回一个值。

| 类型    | 说明           |
| ------- | -------------- |
| integer | 字符着色器总数 |

### 示例

```lua
effect.create(20, 10)
effect.create(30, 8)

debug.print(effect.count())
```

**输出：**

```lua
2
```

---

## `apply`

应用字符着色器。

### 调用

```lua
effect.apply
```

### 参数

#### 必填参数

| 参数名 | 类型    | 说明                          |
| ------ | ------- | ----------------------------- |
| `id`   | string  | 字符着色器 ID                 |
| `x`    | integer | 字符着色器左上角位置的 x 坐标 |
| `y`    | integer | 字符着色器左上角位置的 y 坐标 |

#### 选填参数

| 参数名     | 类型   | 默认值   | 说明                   |
| ---------- | ------ | -------- | ---------------------- |
| `slice_id` | string | `"base"` | 作用目标画布或图层切片 |

### 示例

```lua
function Init(ctx)
  ef = effect.create(5, 3, {
  process = function(char)
    local r, g, b = random.randint({ min = 0, max = 255 }), random.randint({ min = 0, max = 255 }), random.randint({ min = 0, max = 255 })
    char.fg = color.rgb(r, g, b)
    return char
  end
})
end

function Render()
  draw.text(5, 2, "@@@@@\n@@@@@\n@@@@@")
  effect.apply(ef, 5, 2)
end
```

**输出：**

![effect_effect_example](../image/effect_effect_example.gif)

---

## `set`

修改字符着色器的参数。

### 调用

```lua
effect.set
```

### 参数

#### 必填参数

| 参数名 | 类型   | 说明          |
| ------ | ------ | ------------- |
| `id`   | string | 字符着色器 ID |

#### 选填参数

| 参数                         | 类型         | 默认值   | 含义                 |
| ---------------------------- | ------------ | -------- | -------------------- |
| `width`                      | integer      | 保持原值 | 作用区域宽度         |
| `height`                     | integer      | 保持原值 | 作用区域高度         |
| `process`                    | function     | 保持原值 | 处理函数             |
| `scope`                      | const-effect | 保持原值 | 作用层级             |
| `include_continuation_cells` | boolean      | 保持原值 | 占位符是否命中宽字符 |

### 返回值

返回一个值。

| 类型    | 说明         |
| ------- | ------------ |
| boolean | 修改是否成功 |

### 示例

```lua
local ef = effect.create(20, 10)

debug.print(effect.set(ef, { width = 25, height = 5 }))

debug.print(table.pretty(effect.get_info(ef)))
```

**输出：**

```lua
true
{
  id = "effect_001",
  width = 25,
  height = 5,
  process = <function>,
  scope = "canvas",
  include_continuation_cells = false
}
```

---

## `get_info`

获取字符着色器的完整信息表。

### 调用

```lua
effect.get_info
```

### 参数

#### 必填参数

| 参数名 | 类型   | 说明          |
| ------ | ------ | ------------- |
| `id`   | string | 字符着色器 ID |

### 返回值

返回一个值。

| 类型  | 说明                   |
| ----- | ---------------------- |
| table | 该字符着色器信息对象表 |

### 示例

```lua
local ef = effect.create(20, 10)

debug.print(table.pretty(effect.get_info(ef)))
```

**输出：**

```lua
{
  id = "effect_001",
  width = 20,
  height = 10,
  process = <function>,
  scope = "canvas",
  include_continuation_cells = false
}
```

### 额外说明

- 返回对象表包含以下字段：

```lua
{
  id = "effect_001",                 -- string（字符着色器 ID）
  width = 20,                        -- integer（作用区域宽度）
  height = 10,                       -- integer（作用区域高度）
  process = <function>,              -- function（处理函数）
  scope = "canvas",                  -- string（作用层级）
  include_continuation_cells = false -- boolean（占位符是否命中宽字符）
}
```

---

## `exists`

检查字符着色器是否存在。

### 调用

```lua
effect.exists
```

### 参数

#### 必填参数

| 参数名 | 类型   | 说明          |
| ------ | ------ | ------------- |
| `id`   | string | 字符着色器 ID |

### 返回值

返回一个值。

| 类型    | 说明                 |
| ------- | -------------------- |
| boolean | 该字符着色器是否存在 |

### 示例

```lua
local ef = effect.create(20, 10)
debug.print(effect.exists(ef))

effect.delete(ef)
debug.print(effect.exists(ef))
```

**输出：**

```lua
true
false
```

---

## `compile_shader`

编译无循环字节码着色器。

### 调用

```lua
effect.compile_shader
```

### 参数

#### 必填参数

| 参数名   | 类型   | 说明             |
| -------- | ------ | ---------------- |
| `source` | string | 着色器 DSL 源码  |

### 返回值

返回一个值。

| 类型   | 说明             |
| ------ | ---------------- |
| string | 已编译着色器 ID  |

### 示例

```lua
local shader = effect.compile_shader([[
  t = clamp01(1.0 - rx / w);
  fg_r = lerp(fg_r, u.r, t);
  bold = t >= 0.5;
]])
debug.print(shader)
```

**输出：**

```lua
shader_001
```

### 额外说明

- 源码为无循环赋值语句序列（分号 `;` 可选），支持 `//` 与 `--` 单行注释、算术运算（`+`、`-`、`*`、`/`，除数绝对值小于 $10^{-6}$ 时返回 `0`）、比较运算（`<`、`<=`、`>`、`>=`、`==`、`!=`、`~=`，结果为 `1.0` 或 `0.0`）以及布尔字面量 `true`（`1.0`）与 `false`（`0.0`）。
- **只读内置变量**（禁止赋值）：`x`、`y`（目标表面绝对坐标）、`rx`、`ry`（相对作用区域左上角坐标）、`w`、`h`（作用区域宽高）、`written`（该格是否已写入，`1.0` / `0.0`）。
- **可读写通道**：前景色 `fg_r`、`fg_g`、`fg_b`（$[0, 255]$，未设前景色时默认读入 `220, 220, 220`）；背景色 `bg_r`、`bg_g`、`bg_b`（$[0, 255]$，未设背景色时默认读入 `0, 0, 0`）；样式开关 `bold`、`dim`、`italic`、`underline`、`reverse`、`strike`、`blink`、`hidden`（读入为 `1.0` / `0.0`，写回时 $\ge 0.5$ 为 `true`）。仅当着色器赋值了某通道时才写回该通道。
- **Uniform 读取**：通过 `u.<名称>` 读取外部传入的统一参数（未传入时默认 `0.0`）。
- **内置函数**：
  - 单参：`sqrt(a)`、`abs(a)`、`sin(a)`、`cos(a)`、`floor(a)`、`clamp01(a)`
  - 双参：`min(a, b)`、`max(a, b)`、`hash2d(a, b)`
  - 三参：`clamp(x, lo, hi)`、`lerp(a, b, t)`、`smoothstep(e0, e1, x)`、`select(cond, a, b)`（`cond >= 0.5` 取 `a`，否则取 `b`）
- **资源上限**：源码上限 **16 KiB**、字节码上限 **256** 条指令、寄存器上限 **48** 个、uniform 上限 **16** 个、单会话最多保存 **256** 个已编译着色器。

---

## `delete_shader`

删除指定已编译着色器。

### 调用

```lua
effect.delete_shader
```

### 参数

#### 必填参数

| 参数名 | 类型   | 说明             |
| ------ | ------ | ---------------- |
| `id`   | string | 已编译着色器 ID  |

### 返回值

返回一个值。

| 类型    | 说明         |
| ------- | ------------ |
| boolean | 删除是否成功 |

### 示例

```lua
local shader = effect.compile_shader("bold = 1;")
debug.print(shader)
debug.print(effect.delete_shader(shader))
```

**输出：**

```lua
shader_001
true
```

### 额外说明

- `id` 格式无效或对应着色器不存在时抛出异常。

---

## `run_shader`

运行已编译字节码着色器。

### 调用

```lua
effect.run_shader
```

### 参数

#### 必填参数

| 参数名   | 类型    | 说明                    |
| -------- | ------- | ----------------------- |
| `id`     | string  | 已编译着色器 ID         |
| `x`      | integer | 作用区域左上角的 x 坐标 |
| `y`      | integer | 作用区域左上角的 y 坐标 |
| `width`  | integer | 作用区域宽度            |
| `height` | integer | 作用区域高度            |

#### 选填参数

| 参数名     | 类型         | 默认值          | 说明                   |
| ---------- | ------------ | --------------- | ---------------------- |
| `uniforms` | table        | `{}`            | 统一参数键值表         |
| `filter`   | string       | `"all"`         | 字符格过滤模式         |
| `scope`    | const-effect | `effect.CANVAS` | 作用层级               |
| `slice_id` | string       | `"base"`        | 作用目标画布或图层切片 |

### 示例

```lua
local spotlight = nil

function Init(ctx)
  spotlight = effect.compile_shader([[
    dx = rx - u.cx;
    dy = ry - u.cy;
    t = clamp01(1.0 - sqrt(dx * dx + dy * dy) / u.radius);
    fg_r = lerp(fg_r, 255, t);
    fg_g = lerp(fg_g, 220, t);
    fg_b = lerp(fg_b, 120, t);
    bold = t >= 0.5;
  ]])
end

function Render()
  draw.text(4, 2, "########\n########\n########", { fg = color.GRAY })
  effect.run_shader(spotlight, 4, 2, 8, 3, {
    uniforms = { cx = 4, cy = 1, radius = 5 },
    filter = "non_space",
  })
end
```

**输出：**

【需展示图】![effect_run_shader_example](../image/effect_run_shader_example.png)

### 额外说明

- 零 Lua 逐格回调执行，自动跳过宽字符延续格，整次调用计入单帧绘制指令队列。
- `filter` 可选值：`"all"`（区域内全部非延续格）、`"written"`（仅已写入格）、`"non_space"`（仅已写入且非空、非单个 ASCII 空格的字符格）。
- `uniforms` 表中的值仅接受有限数字或 `boolean`（`true` 映射为 `1.0`，`false` 映射为 `0.0`）；未提供的 uniform 默认取 `0.0`。
- `slice_id` 仅在 `scope = effect.SLICE` 时生效。

---

## `run_pipeline`

运行原生声明式着色管线。

### 调用

```lua
effect.run_pipeline
```

### 参数

#### 必填参数

| 参数名   | 类型    | 说明                    |
| -------- | ------- | ----------------------- |
| `x`      | integer | 作用区域左上角的 x 坐标 |
| `y`      | integer | 作用区域左上角的 y 坐标 |
| `width`  | integer | 作用区域宽度            |
| `height` | integer | 作用区域高度            |

#### 选填参数

| 参数名       | 类型                 | 默认值                     | 说明                       |
| ------------ | -------------------- | -------------------------- | -------------------------- |
| `pattern`    | string               | `"uniform"`                | 空间衰减模式               |
| `filter`     | string               | `"all"`                    | 字符格过滤模式             |
| `cx`         | number               | `width * 0.5`              | 径向衰减相对中心 x 坐标    |
| `cy`         | number               | `height * 0.5`             | 径向衰减相对中心 y 坐标    |
| `radius`     | number               | `min(width, height) * 0.5` | 径向衰减半径               |
| `progress`   | number               | `0.5`                      | 线性扫光进度               |
| `feather`    | number               | `4.0`                      | 线性扫光羽化宽度           |
| `tint_fg`    | string / const-color | `color.NONE`               | 前景色混合目标色           |
| `tint_bg`    | string / const-color | `color.NONE`               | 背景色混合目标色           |
| `intensity`  | number               | `1.0`                      | 全局混合强度系数           |
| `inner_bold` | number               | `nil`                      | 启用粗体的基础因子下限阈值 |
| `outer_dim`  | number               | `nil`                      | 启用暗淡的基础因子上限阈值 |
| `invert_rgb` | boolean              | `false`                    | 是否反转 RGB 前景色        |
| `scope`      | const-effect         | `effect.CANVAS`            | 作用层级                   |
| `slice_id`   | string               | `"base"`                   | 作用目标画布或图层切片     |

### 示例

```lua
function Render()
  draw.text(4, 2, "########\n########\n########", { fg = color.GRAY })
  effect.run_pipeline(4, 2, 8, 3, {
    pattern = "radial",
    filter = "non_space",
    cx = 4,
    cy = 1,
    radius = 5,
    tint_fg = color.rgb(255, 220, 120),
    intensity = 1.0,
    inner_bold = 0.55,
    outer_dim = 0.15,
  })
end
```

**输出：**

【需展示图】![effect_run_pipeline_example](../image/effect_run_pipeline_example.png)

### 额外说明

- 零 Lua 逐格回调单遍融合执行，自动跳过宽字符延续格，整次调用计入单帧绘制指令队列。
- `pattern` 可选值：
  - `"uniform"`：区域内基础因子恒为 `1.0`。
  - `"radial"`：以 `(cx, cy)` 为中心、`radius` 为半径的径向线性衰减（`clamp01(1 - dist / radius)`）。
  - `"linear_sweep"`：沿 x 轴扫光，配合 `progress` 与 `feather` 计算渐隐边缘。
  - `"checkerboard"`：棋盘格交替（`(rx + ry) % 2 == 0` 为 `1.0`，否则为 `0.0`）。
- `filter` 可选值：`"all"`、`"written"`、`"non_space"`（含义同 [`run_shader`](#run_shader)）。
- `intensity` 钳位至 $[0, 1]$，最终颜色混合因子为 `base_t * intensity`；`inner_bold` 与 `outer_dim` 按基础因子 `base_t` 判定（优先 `inner_bold`）；`invert_rgb` 仅作用于 RGB 前景色；`slice_id` 仅在 `scope = effect.SLICE` 时生效。
