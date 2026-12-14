# `base` 库使用教程

## 前言

本文档介绍 `base` 库提供的 Lua 基础能力与常见用法，涵盖表遍历、类型转换、元表定制以及绕过元表的原始操作。该库中的函数既可直接全局调用，也可通过 `base.xxx` 调用。

---

## 目录

| 章节                       | 说明                                          | 索引                                            |
| -------------------------- | --------------------------------------------- | ----------------------------------------------- |
| 功能分组                   | 快速浏览 13 个基础函数的用途分类              | [功能分组](#功能分组)                           |
| 示例一：遍历表与安全类型转换 | 逐步骤演示 `ipairs`/`pairs`、`type` 与 `tonumber` | [示例一：遍历表与安全类型转换](#示例一遍历表与安全类型转换) |
| 示例二：使用元表提供默认值 | 通过 `setmetatable` 与 `rawget`/`rawset` 避免递归 | [示例二：使用元表提供默认值](#示例二使用元表提供默认值) |
| 示例三：使用 `select` 处理变参 | 编写可接收任意数量参数的聚合工具函数          | [示例三：使用-select-处理变参](#示例三使用-select-处理变参) |
| 常见注意点                 | 与原生 Lua 的参数差异及只读表保护             | [常见注意点](#常见注意点)                       |

## 链接

| 说明                           | 链接                                                       |
| ------------------------------ | ---------------------------------------------------------- |
| `base` 库 API 使用文档         | [base](../../api/base.md)                                  |
| Lua 元方法使用规范             | [Lua 元方法使用规范](../../format/METAMETHOD.md)           |
| Lua 原生方法与常量重定向速查表 | [Lua 原生方法与常量重定向速查表](../../format/OVERRIDE.md) |

---

## 功能分组

- **遍历与变参**：`ipairs`、`pairs`、`next`、`select`
- **类型检查与转换**：`type`、`tostring`、`tonumber`
- **元表管理**：`setmetatable`、`getmetatable`
- **原始表操作**：`rawequal`、`rawget`、`rawset`、`rawlen`

---

## 示例一：遍历表与安全类型转换

本示例分两步演示日常脚本中最常用的表遍历与字符串转数字操作。

### 步骤 1：按场景区分 `ipairs` 与 `pairs`

连续数组优先使用 `ipairs` 保证按索引顺序遍历；键值对字典使用 `pairs` 遍历全部字段：

```lua
-- 1. 遍历连续列表（按 1, 2, 3 顺序）
local bag = { "药水", "钥匙", "火把" }
for index, item in ipairs(bag) do
  debug.print(tostring(index) .. ". " .. item)
end

-- 2. 遍历键值对象表，并用 type 查看字段类型
local hero = { name = "勇者", hp = 100, alive = true }
for key, value in pairs(hero) do
  debug.print(key .. " [" .. type(value) .. "] = " .. tostring(value))
end
```

### 步骤 2：解析文本数字与指定进制

`tonumber` 支持将十进制字符串或带进制的文本转换为数字，转换失败时返回 `nil`：

```lua
local level = tonumber("12")                       -- 12
local color_r = tonumber("FF", { base = 16 })      -- 255（十六进制通过选项表指定）
local invalid = tonumber("abc")                    -- nil

-- 结合默认值避免后续数学计算报错
local final_level = level or 1
debug.info("解析结果：" .. tostring(final_level) .. ", R=" .. tostring(color_r))
```

**输出：**

```lua
```

---

## 示例二：使用元表提供默认值

在角色属性表上挂载 `__index` 元方法，可让未配置的字段自动回落到默认值；若想读取或写入表本身而不触发元方法，则使用 `rawget` / `rawset`：

```lua
local defaults = { hp = 100, mp = 50, atk = 10 }

-- 为角色表绑定元表：缺失的键自动从 defaults 中查找
local player = setmetatable({ hp = 80 }, {
  __index = defaults,
})

debug.print(player.hp) -- 80（来自 player 自身）
debug.print(player.mp) -- 50（来自 defaults 元表）

-- rawget 绕过 __index，直接检查 player 表里是否真正存了 mp
debug.print(tostring(rawget(player, "mp"))) -- nil

-- rawset 绕过 __newindex，直接写入原始键值
rawset(player, "mp", 30)
debug.print(rawget(player, "mp")) -- 30
```

**输出：**

```lua
```

---

## 示例三：使用 `select` 处理变参

当需要编写接收不定数量参数的工具函数（例如求和或拼接日志）时，用 `select("#", ...)` 获取参数总数，用 `select(i, ...)` 取出第 `i` 个参数：

```lua
-- 计算任意数量数字的总和（自动跳过 nil）
local function sum_all(...)
  local count = select("#", ...) -- 参数总个数（包含中间的 nil）
  local total = 0
  for i = 1, count do
    local val = select(i, ...)   -- 取出第 i 个实参
    if type(val) == "number" then
      total = total + val
    end
  end
  return total
end

debug.print(sum_all(10, 20, nil, 5)) -- 35
```

**输出：**

```lua
```

---

## 常见注意点

- `tonumber` 的 `base` 与 `next` 的起始 `key` 均放在末尾选项表中（例如 `tonumber("1010", { base = 2 })`），与原生 Lua 位置参数写法不同。
- `rawset` 无法绕过内置 API 表的只读保护。
- 更多元方法说明见文档⌊[Lua 元方法使用规范](../../format/METAMETHOD.md)⌉；原生重定向对照见文档⌊[Lua 原生方法与常量重定向速查表](../../format/OVERRIDE.md)⌉。
