# `base` 库使用教程

## 前言

`base` 库提供了 Lua 日常编程最常用的基础函数（遍历表、类型转换、元表操作等）。这些函数既可以直接全局调用（如 `pairs(t)`），也可以写成 `base.pairs(t)`，两种写法完全等价。

---

## 目录

| 章节                 | 说明                                     | 索引                                          |
| -------------------- | ---------------------------------------- | --------------------------------------------- |
| 它提供了哪些能力     | 按用途快速认识 13 个基础函数             | [它提供了哪些能力](#它提供了哪些能力)         |
| 入门：遍历与类型转换 | `pairs`/`ipairs`、`type`、`tostring`/`tonumber` | [入门：遍历与类型转换](#入门遍历与类型转换) |
| 进阶：元表与原始操作 | `setmetatable` 与绕过元表的 `raw*` 系列  | [进阶：元表与原始操作](#进阶元表与原始操作)   |
| 常见注意点           | 与原生 Lua 的几个关键差异                | [常见注意点](#常见注意点)                     |

## 链接

| 说明                           | 链接                                                      |
| ------------------------------ | --------------------------------------------------------- |
| `base` 库 API 使用文档         | [base](../../api/base.md)                                 |
| Lua 元方法使用规范             | [Lua 元方法使用规范](../../format/METAMETHOD.md)          |
| Lua 原生方法与常量重定向速查表 | [Lua 原生方法与常量重定向速查表](../../format/OVERRIDE.md) |

---

## 它提供了哪些能力

- **遍历与变参**：`ipairs`、`pairs`、`next`、`select`
- **类型检查与转换**：`type`、`tostring`、`tonumber`
- **元表操作**：`setmetatable`、`getmetatable`
- **绕过元表的原始操作**：`rawequal`、`rawget`、`rawset`、`rawlen`

---

## 入门：遍历与类型转换

写游戏时最常见的操作是遍历列表/配置表，以及把数值和字符串互相转换：

```lua
local bag = { "苹果", "药水", "钥匙" }
for index, item in ipairs(bag) do
  debug.print(tostring(index) .. ": " .. item)
end

local hero = { hp = 100, name = "勇者" }
for key, value in pairs(hero) do
  debug.print(key .. " (" .. type(value) .. ") = " .. tostring(value))
end

-- 字符串转数字，支持在末尾选项表中指定进制
local num = tonumber("42")
local hex = tonumber("FF", { base = 16 }) -- 255
```

---

## 进阶：元表与原始操作

如果想给表加默认值、运算符重载，可以用 `setmetatable` 搭配元表；如果在元方法内部不想再次触发 `__index` / `__newindex` 导致死循环，就用 `rawget` / `rawset`。

```lua
-- 给缺失的键返回默认值 0
local stats = setmetatable({ hp = 100 }, {
  __index = function()
    return 0
  end,
})

debug.print(stats.hp)           -- 100
debug.print(stats.mp)           -- 0（触发了 __index）
debug.print(tostring(rawget(stats, "mp"))) -- nil（绕过元表，读取真实值）
```

处理不定长参数时，可以用 `select` 获取参数个数或截取后半段：

```lua
local function log_all(...)
  local count = select("#", ...)
  for i = 1, count do
    local item = select(i, ...)
    debug.print(tostring(item))
  end
end
```

---

## 常见注意点

- 和原生 Lua 不同，`tonumber` 的进制与 `next` 的起始键都放在末尾选项表里，例如 `tonumber("1010", { base = 2 })`。
- `rawset` 不能用来修改内置的只读 API 表。
- 更多元方法写法见文档⌊[Lua 元方法使用规范](../../format/METAMETHOD.md)⌉；原版 `print`、`pcall`、`require` 等被迁移到了其他库，见文档⌊[Lua 原生方法与常量重定向速查表](../../format/OVERRIDE.md)⌉。
