# Lua 控制语句

> 该教程文档使用的是原生 Lua 语言，语法本身完全合规，但 TUI GAME 程序并非原生 Lua 运行器，因此无法直接运行该文档中的代码。

---

## 条件分支（`if` / `elseif` / `else`）

Lua 不使用大括号 `{}` 划分代码块，而是通过 `then` ... `end` 包裹分支体。记住两点：
- `elseif` 是一个**连续单词**，不能拆写成 `else if`；
- 只有 `false` 和 `nil` 为假，`0`、空字符串 `""` 和空表 `{}` 均为真。

```lua
local score = 85

if score >= 90 then
  print("S")
elseif score >= 60 then
  print("B")
else
  print("C")
end
-- 输出：B
```

> Lua 没有原生的 `switch / case` 语句。分支不多时用 `if / elseif`；分支很多时，通常会用“键值映射到函数”的表来代替（详见第 8 节[Lua 好习惯建议](./8_good_habits.md)）。

---

## 循环

Lua 提供四类常用循环写法（`while`、`repeat ... until`、数值 `for` 与泛型 `for`）。

### `while`（先判断，再执行）

条件为真时反复执行 `do ... end` 之间的语句；如果一开始条件就不满足，循环体一次也不会执行：

```lua
local i = 1
while i <= 5 do
  print(i)
  i = i + 1
end
-- 依次输出：1, 2, 3, 4, 5
```

### `repeat ... until`（先执行，再判断）

与 `while` 相反：`repeat` **至少执行一次**，且在 `until` 条件变为**真**时结束循环。此外，`until` 后面的表达式可以直接访问循环体内部声明的 `local` 变量：

```lua
local step = 0
repeat
  step = step + 1
  local finished = (step >= 3)
  print("第 " .. step .. " 步")
until finished -- 可直接读取循环体内的局部变量 finished
```

### 数值 `for`（固定步长计数）

语法为 `for 变量 = 初值, 终值, 步长 do ... end`（步长省略时默认为 `1`，步长为 `0` 会报错）。区间为**双闭区间**（包含初值与终值）：

```lua
-- 正序：1 到 5
for i = 1, 5 do
  print(i)
end

-- 倒序：10, 8, 6, 4, 2
for i = 10, 1, -2 do
  print(i)
end
```

关于数值 `for` 的三个重要细节：
1. 初值、终值、步长只在循环开始前求值**一次**；
2. 循环变量 `i` 自动是循环体内的局部变量，循环结束后外部无法访问；
3. **不要在循环体内部手动修改 `i`**，改写计数变量会带来难以排查的逻辑混乱。

### 泛型 `for`（遍历表与迭代器）

泛型 `for` 通过迭代器逐项取值，当迭代器返回 `nil` 时自动结束。最常搭配的两个内置迭代器是 `ipairs` 与 `pairs`：

| 迭代器   | 遍历范围                             | 遍历顺序             | 适用场景                 |
| -------- | ------------------------------------ | -------------------- | ------------------------ |
| `ipairs` | 从 `1` 开始的连续正整数键，遇 `nil` 停止 | 严格按 `1, 2, 3...`  | 有序列表、数组           |
| `pairs`  | 表中全部键值对（含数组与哈希键）     | **不保证顺序**       | 字典、配置表、稀疏表     |

```lua
-- 1. ipairs 按顺序遍历列表（用 _ 占位表示忽略索引）
local items = { "铁剑", "盾牌", "药水" }
for index, name in ipairs(items) do
  print(index, name)
end

for _, name in ipairs(items) do
  print("物品：" .. name)
end

-- 2. pairs 遍历所有键值对
local hero = { name = "Alice", hp = 100, lv = 5 }
for key, value in pairs(hero) do
  print(key, value)
end
```

> **遍历删除的常见坑**：不要在 `ipairs` 正序遍历时直接用 `table.remove` 删除元素，因为后续元素前移会导致漏掉紧邻的下一项。需要边遍历边移除列表元素时，应使用**倒序数值 `for`**：

```lua
local enemies = { { hp = 10 }, { hp = 0 }, { hp = 0 }, { hp = 5 } }
for i = #enemies, 1, -1 do
  if enemies[i].hp <= 0 then
    table.remove(enemies, i)
  end
end
```

---

## 跳转语句

### `break`

立即跳出**当前所在的最内层**循环（嵌套循环中不会跳出外层循环）：

```lua
for i = 1, 10 do
  if i == 5 then
    break
  end
  print(i) -- 仅输出 1, 2, 3, 4
end
```

### `goto` 与标签（模拟 `continue`）

Lua **没有 `continue` 关键字**。想跳过本轮循环剩余语句时，可以在循环末尾放一个标签 `::continue::`，配合 `goto continue` 跳转：

```lua
for i = 1, 5 do
  if i % 2 == 0 then
    goto continue
  end
  print(i) -- 仅输出奇数：1, 3, 5
  ::continue::
end
```

使用 `goto` 的约束：
- 只能在同一函数内部跳转，且不能跳入代码块内部或跨过局部变量的作用域初始化；
- 同名标签按词法作用域由内向外查找最近的标签。

---

| 上一篇                        | 下一篇                      |
| ----------------------------- | --------------------------- |
| [Lua 运算符](./2_operator.md) | [Lua 函数](./4_function.md) |
