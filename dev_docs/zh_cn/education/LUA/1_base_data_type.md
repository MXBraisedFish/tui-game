# Lua 基本数据类型

> 该教程文档使用的是原生 Lua 语言，语法本身完全合规，但 TUI GAME 程序并非原生 Lua 运行器，因此无法直接运行该文档中的代码。

---

## 变量与作用域

Lua 是**动态类型**语言：变量本身没有固定类型，类型取决于当前赋给它的值。

在 Lua 中，**变量默认是全局的**；只有在前面加上 `local` 关键字，才会声明为**局部变量**（仅在当前代码块、函数或文件内有效）：

```lua
local hp = 100     -- 局部变量（推荐）
score = 0          -- 全局变量（不推荐，容易污染全局环境）

-- 支持多变量同时赋值，也常用于一行交换两个值
local x, y = 10, 20
x, y = y, x
print(x, y)        -- 20  10

-- 右侧值不足时自动补 nil，多余的值会被忽略
local a, b, c = 1, 2
print(a, b, c)     -- 1  2  nil
```

---

## 基本数据类型总览

Lua 共有 **8 种**基本数据类型（另有 `userdata` 供外部程序暴露底层对象、`thread` 用于协程），脚本开发最常用的是以下 **6 种**，可用 `type(x)` 查询值的类型名：

| 类型       | 说明   | 示例                |
| ---------- | ------ | ------------------- |
| `nil`      | 空值   | `nil`               |
| `boolean`  | 布尔   | `true`, `false`     |
| `number`   | 数字   | `3`, `3.14`, `0x1A` |
| `string`   | 字符串 | `"hello"`           |
| `table`    | 表     | `{ 1, 2, 3 }`       |
| `function` | 函数   | `function() end`    |

---

## `nil`

`nil` 是唯一的空值类型，表示“没有值”或“未定义”。访问从未声明过的变量时，结果也是 `nil`；给表中的某个键赋 `nil`，等价于**删除该键**。

```lua
local x
print(x)       -- nil
print(type(x)) -- nil

local info = { name = "Hero", title = "Knight" }
info.title = nil -- 删除 title 字段
print(info.title) -- nil
```

---

## `boolean`

布尔类型只有 `true` 和 `false` 两个值。

> **常见易错点**：在 Lua 中，**只有 `false` 和 `nil` 被视为假（falsy）**，其余所有值——包括数字 **`0`**、空字符串 **`""`** 和空表 **`{}`**——在条件判断中**全都是真（truthy）**。这与 C、Python、JavaScript 等语言有明显区别。

```lua
if 0 then
  print("0 是真值")
end

if "" then
  print("空字符串也是真值")
end
```

---

## `number`

Lua 5.3 起内部将数字细分为 **64 位整数（`integer`）** 和 **双精度浮点数（`float`）**，但 `type()` 统一返回 `"number"`，可用 `math.type()` 区分。TUI GAME 使用 Lua 5.4。

```lua
local i = 10      -- 整数
local f = 3.14    -- 浮点数
local h = 0xFF    -- 十六进制整数（255）
local e = 1e3     -- 科学计数法浮点数（1000.0）

print(type(i))        -- number
print(math.type(3))   -- integer
print(math.type(3.0)) -- float
print("10" + 5)       -- 15（原生算术运算会尝试将数字字符串转为数字）
```

> 在 TUI GAME 中，许多 API 参数严格区分整数与浮点数（例如坐标、帧率上限等要求严格整数，`60.0` 会触发类型错误），需要转换时可使用 `math.floor`、`math.round` 或 `math.tointeger`。

---

## `string`

字符串是**不可变**的字节序列（拼接或截取都会产生新字符串）。可用单引号 `''`、双引号 `""` 或长括号 `[[]]` 表示：

- 普通引号内支持常用转义字符：`\n`（换行）、`\t`（制表符）、`\\`（反斜杠）、`\"`（双引号）。
- 长字符串 `[[]]` 支持直接跨多行，且**不会解析反斜杠转义**，非常适合写多行文本或正则表达式；若内容本身包含 `]]`，可在方括号间对称添加等号 `[==[ ... ]==]`。

```lua
local s1 = 'hello'
local s2 = "第一行\n第二行"
local s3 = [[多行
字符串，\n 不会被转义]]
local s4 = [==[ 内含 ]] 的字符串 ]==]
```

---

## `table`

表（`table`）是 Lua **唯一**的复合数据结构，可以同时充当**数组（列表）**、**字典（哈希表）**、结构体、模块与对象：

- **数组索引默认从 `1` 开始**（不是 `0`），长度动态变化，允许出现空洞；
- 键可以是除 `nil` 和 `NaN` 以外的任意值，最常用的是正整数和字符串；
- 当键是合法标识符字符串时，`t.key` 是 `t["key"]` 的简写；当键是数字、含空格/连字符或与 Lua 关键字同名（如 `repeat`）时，必须使用方括号 `t["repeat"]`。

```lua
-- 1. 作为列表（索引从 1 开始）
local items = { "铁剑", "药水", "火把" }
print(items[1], items[3]) -- 铁剑  火把

-- 2. 作为字典（键值对）
local player = {
  name = "Alex",
  hp = 100,
  ["max-hp"] = 120, -- 含特殊字符的键必须用方括号
}
print(player.name, player["max-hp"]) -- Alex  120

-- 3. 混合使用与动态增删
local mixed = { 10, 20, tag = "bonus" }
mixed[3] = 30
mixed.tag = nil -- 删除键
```

> **引用传递**：给表赋值时传递的是**引用**而不是副本。修改新变量里的字段会同步影响原表；需要独立拷贝时请使用 TUI GAME 提供的 `table.deepcopy`。

```lua
local a = { hp = 100 }
local b = a      -- b 与 a 指向同一张表
b.hp = 50
print(a.hp)      -- 50（a 也被修改了）
```

---

## `function`

函数在 Lua 中是**第一类值**，可以像数字或表一样存入变量、放进表里、作为参数传递或作为返回值返回（详细用法见第 4 节[Lua 函数](./4_function.md)）：

```lua
-- 推荐：局部函数声明
local function add(a, b)
  return a + b
end

-- 等价的匿名函数赋值写法
local sub = function(a, b)
  return a - b
end

print(add(3, 5), sub(10, 4)) -- 8  6
```

---

## 注释

单行注释以 `--` 开头，多行注释使用 `--[[ ... ]]` 包裹（同样支持 `--[==[ ... ]==]` 避免与内容中的 `]]` 冲突）：

```lua
print("Hello Lua") -- 这是单行注释

--[[
  这是多行注释
  可用于临时屏蔽整段代码
]]
```

---

| 上一篇                            | 下一篇                        |
| --------------------------------- | ----------------------------- |
| [前言与 Lua 简介](./0_preface.md) | [Lua 运算符](./2_operator.md) |
