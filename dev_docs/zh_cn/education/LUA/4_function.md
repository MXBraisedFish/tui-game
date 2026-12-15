# Lua 函数

> 该教程文档使用的是原生 Lua 语言，语法本身完全合规，但 TUI GAME 程序并非原生 Lua 运行器，因此无法直接运行该文档中的代码。

---

## 定义与调用

使用 `function` 关键字定义函数。日常编写辅助函数时，优先加上 `local` 限制在当前文件或作用域内：

```lua
-- 局部函数（推荐）
local function add(a, b)
  return a + b
end

print(add(1, 3)) -- 4
```

- **先声明后使用**：局部函数必须在调用点之前定义；若两个局部函数需要互相递归调用，可先提前声明变量名：

```lua
local is_even, is_odd

is_even = function(n)
  if n == 0 then return true end
  return is_odd(n - 1)
end

is_odd = function(n)
  if n == 0 then return false end
  return is_even(n - 1)
end
```

---

## 参数传递与默认值

Lua 函数的实参数量不需要与形参严格一致：**缺少的形参自动补 `nil`，多传的实参会被自动忽略**。因此常用 `or` 为选填参数设置默认值：

```lua
local function greet(name, prefix)
  name = name or "玩家"
  prefix = prefix or "你好，"
  print(prefix .. name)
end

greet()                 -- 你好，玩家
greet("小新")            -- 你好，小新
greet("小新", "欢迎，")   -- 欢迎，小新
```

> 若某个布尔参数允许合法传入 `false`，不能用 `flag = flag or true`（否则 `false` 会被误覆写为 `true`），而应显式判 `nil`：`if flag == nil then flag = true end`。

---

## 多返回值与截断规则

Lua 函数支持通过 `return a, b, c` 一次性返回多个值，这在 TUI GAME 中非常常见（例如 `debug.pcall` 返回 `ok, result`、`string.gsub` 返回 `new_text, count`）：

```lua
local function minmax(t)
  local lo, hi = t[1], t[1]
  for _, v in ipairs(t) do
    if v < lo then lo = v end
    if v > hi then hi = v end
  end
  return lo, hi
end

local min_val, max_val = minmax({ 3, 1, 4, 1, 5 })
print(min_val, max_val) -- 1  5
```

多返回值有两个实用规则：
1. **只有出现在表达式列表最后一项时，才会全部展开**；放在中间位置只取第 1 个返回值：
   ```lua
   local a, b, c = minmax({ 3, 1, 5 }), 99 -- a = 1, b = 99, c = nil（第 2 个返回值 5 被截断）
   local x, y, z = 99, minmax({ 3, 1, 5 }) -- x = 99, y = 1, z = 5（在末尾全部展开）
   ```
2. 用一层额外圆括号 `(fn())` 包裹函数调用，可以强制只取第 1 个返回值。

---

## 可变参数（`...`）

在形参末尾写 `...` 表示接受任意数量的额外参数。处理变参时可以将其收集进表，或用 `select` 逐个读取（`select` 可保留中间的 `nil`）：

```lua
local function sum(...)
  local total = 0
  local count = select("#", ...) -- 实际传入的参数总个数
  for i = 1, count do
    total = total + select(i, ...)
  end
  return total
end

print(sum(1, 2, 3, 4)) -- 10
```

---

## 表方法语法：`.` 与 `:` 的区别

当函数存放在表里作为“方法”使用时，Lua 提供了**冒号 `:` 语法糖**来自动传递表自身（`self`）：

```lua
local counter = { value = 0 }

-- 使用 . 定义：需要显式写出 self 参数，调用时也要手动传入表本身
function counter.add(self, delta)
  self.value = self.value + delta
end
counter.add(counter, 5)

-- 使用 : 定义：自动隐藏第一个参数 self，调用时自动把冒号前的表作为 self 传入
function counter:sub(delta)
  self.value = self.value - delta
end
counter:sub(2)

print(counter.value) -- 3
```

> **TUI GAME 提示**：TUI GAME 的全部内置 API（如 `string.upper(s)`、`table.insert(t, v)`）统一采用**点号 `.` 函数调用**，不支持冒号 `:` 调用；但在你自己编写的模块或对象上可以自由使用 `:`。

---

## 第一类值、回调函数与闭包

在 Lua 中，函数与数字、表一样属于**第一类值**，可以赋给变量、作为参数传入另一个函数，或作为返回值返回：

### 1. 作为回调函数传入

把自定义逻辑包装成函数传给其他接口，在 TUI GAME 中随处可见（如 `table.sort` 的 `comparator`、`effect` 的 `process`、`debug.pcall` 的 `func`）：

```lua
local function apply(fn, x, y)
  return fn(x, y)
end

local result = apply(function(a, b)
  return a * b
end, 3, 4)
print(result) -- 12
```

### 2. 闭包（记住外层局部变量）

当一个内层函数引用了外层函数的局部变量，并被返回到外部继续使用时，这个外层变量不会销毁，而是被内层函数持续“记住”——这就是**闭包（Closure）**：

```lua
local function make_counter(start)
  local count = start or 0 -- 被内层函数捕获的外部局部变量
  return function()
    count = count + 1
    return count
  end
end

local next_id = make_counter(100)
print(next_id()) -- 101
print(next_id()) -- 102
```

---

| 上一篇                                   | 下一篇                       |
| ---------------------------------------- | ---------------------------- |
| [Lua 控制语句](./3_control_statement.md) | [Lua 关键字](./5_keyword.md) |
