# Lua 元表与伪面向对象

> 该教程文档使用的是原生 Lua 语言，语法本身完全合规，但 TUI GAME 程序并非原生 Lua 运行器，因此无法直接运行该文档中的代码。

> **学习提示**：元表（Metatable）与面向对象属于**较难的进阶编程知识**。如果你刚接触 Lua 或正在编写中小型脚本，可以完全跳过本节，直接用普通表与模块就能写出清晰可靠的游戏代码；等后续需要管理大量同类实体、复写表行为时再按需回来学习即可。

---

## 什么是元表

在 Lua 中，普通表默认只能用来存取键值对，不能直接做 `t1 + t2`、不能在查不到键时自动回退默认值，也没有内置的 `class` 关键字。

**元表（Metatable）**本身也是一张普通的表，你可以把它理解为**附加在另一张表背后的“行为规则表”**。给表绑定元表后，当表遇到特殊操作时，Lua 会自动到元表里查找对应名称的**元方法（Metamethod）**来决定怎么执行。

通过两个内置函数操作元表：

- `setmetatable(t, mt)`：把 `mt` 设为 `t` 的元表，并返回 `t`。
- `getmetatable(t)`：读取 `t` 当前绑定的元表（没有则返回 `nil`）。

---

## 元表的常见作用

### 1. 读取缺失键时的回退（`__index`）

当访问 `t.key` 而 `t` 自身没有这个键时，Lua 会查看元表中的 `__index`：

- 若 `__index` 是一张表，就去那张表里继续查找；
- 若 `__index` 是一个函数，就调用 `fn(t, key)` 并返回结果。

```lua
local defaults = { speed = 5, hp = 100 }
local player = { hp = 80 }

setmetatable(player, { __index = defaults })

print(player.hp)    -- 80（自身已有，直接返回）
print(player.speed) -- 5（自身没有，从 defaults 中找到）
```

### 2. 自定义运算符（如 `__add`、`__eq`）

给二维坐标表绑定 `__add`，就可以直接用 `+` 运算：

```lua
local Vec2 = {}
Vec2.__add = function(a, b)
  return setmetatable({ x = a.x + b.x, y = a.y + b.y }, Vec2)
end

local p1 = setmetatable({ x = 2, y = 3 }, Vec2)
local p2 = setmetatable({ x = 4, y = -1 }, Vec2)
local p3 = p1 + p2

print(p3.x, p3.y) -- 6, 2
```

### 3. 自定义打印与调用（`__tostring`、`__call`）

- `__tostring(t)`：控制 `tostring(t)` 的输出文本，便于日志调试。
- `__call(t, ...)`：让表可以像函数一样用 `t(...)` 直接调用。

> 更多元方法（如 `__newindex`、`__len`、`__lt` 等）见文档⌊[Lua 元方法使用规范](../../format/METAMETHOD.md)⌉。

---

## 运用元表构建伪面向对象

Lua 没有原生的“类（Class）”语法，但借助 **`__index` 原型链** 与 **冒号 `:` 方法语法**，可以构造出轻量的伪面向对象结构：

- **类（原型表）**：存放所有实例共享的方法与默认值，并将自身的 `__index` 指向自己（`Class.__index = Class`）。
- **实例（普通表）**：只存放各自独立的数据字段，再通过 `setmetatable(instance, Class)` 指向类。

### 基本类与实例

```lua
local Enemy = {}
Enemy.__index = Enemy -- 实例找不到方法时，到 Enemy 表里找

-- 构造函数：创建新实例并绑定元表
function Enemy.new(name, hp)
  local self = {
    name = name,
    hp = hp,
  }
  return setmetatable(self, Enemy)
end

-- 成员方法：使用冒号自动接收 self（即调用者实例）
function Enemy:take_damage(amount)
  self.hp = self.hp - amount
  if self.hp < 0 then
    self.hp = 0
  end
end

function Enemy:is_alive()
  return self.hp > 0
end

-- 创建两个互不干扰的敌人实例
local slime = Enemy.new("史莱姆", 30)
local goblin = Enemy.new("哥布林", 50)

slime:take_damage(12)
print(slime.name, slime.hp, slime:is_alive())   -- 史莱姆  18  true
print(goblin.name, goblin.hp, goblin:is_alive()) -- 哥布林  50  true
```

执行 `slime:take_damage(12)` 时的查找过程：
1. `slime` 自身只有 `name` 和 `hp`，没有 `take_damage`；
2. Lua 读取 `slime` 的元表 `Enemy`，找到 `Enemy.__index`（正是 `Enemy` 自身），从中取出 `Enemy.take_damage`；
3. 冒号 `:` 把 `slime` 作为第一个参数 `self` 传给 `take_damage`，只修改 `slime.hp`，不会影响 `goblin`。

### 简单继承

如果想在 `Enemy` 的基础上扩展一个带护盾的 `Boss` 类，只需再串联一层 `__index`：

```lua
local Boss = setmetatable({}, { __index = Enemy }) -- Boss 找不到的方法去 Enemy 找
Boss.__index = Boss

function Boss.new(name, hp, shield)
  local self = Enemy.new(name, hp) -- 复用父类构造
  self.shield = shield
  return setmetatable(self, Boss)  -- 改挂子类元表
end

-- 重写受伤方法：优先扣除护盾
function Boss:take_damage(amount)
  if self.shield > 0 then
    local absorbed = amount < self.shield and amount or self.shield
    self.shield = self.shield - absorbed
    amount = amount - absorbed
  end
  -- 调用父类原始方法处理剩余伤害
  Enemy.take_damage(self, amount)
end

local dragon = Boss.new("红龙", 200, 40)
dragon:take_damage(60)
print(dragon.shield, dragon.hp, dragon:is_alive()) -- 0  180  true（is_alive 继承自 Enemy）
```

---

## 实用建议

- **按需使用，不必强套 OOP**：在 Lua 中，简单的「纯数据表 + 模块函数」往往比多层继承更直观、更好维护。
- **警惕共享可变字段**：不要把表（例如 `inventory = {}`）直接作为默认值放在类原型里，否则所有实例会共享同一个子表；可变子表应在 `new` 中为每个实例单独新建。
- **在 TUI GAME 中的注意事项**：`setmetatable`、`getmetatable`、`rawget`、`rawset` 均位于 `base` 库，用法见文档⌊[base 库](../../api/base.md)⌉；程序自带的内置 API 表均为只读代理，禁止修改其元表，且**带有元表的表不可直接作为 API 选项表或存档数据传入**。

---

| 上一篇                    | 下一篇                               |
| ------------------------- | ------------------------------------ |
| [Lua 模块](./6_module.md) | [Lua 好习惯建议](./8_good_habits.md) |
