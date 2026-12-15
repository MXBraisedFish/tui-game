# Lua 模块

> 该教程文档使用的是原生 Lua 语言，语法本身完全合规，但 TUI GAME 程序并非原生 Lua 运行器，因此无法直接运行该文档中的代码。

---

## 什么是模块

当脚本功能变多（例如地图生成、敌人逻辑、UI 渲染各自有数百行代码）时，把全部代码堆在一个文件里会极难维护。

在 Lua 中，**模块本质上就是一个返回表的 `.lua` 文件**：
- 文件内部用 `local` 藏起私有变量与内部辅助函数；
- 把需要对外提供的函数与常量装进一张局部表 `M` 中，并在文件末尾 `return M`；
- 其他脚本通过 `require` 导入该文件，就能拿到这张表直接调用（类似其他语言的 `import`）。

---

## 基本写法与私有封装

模块名通常就是文件名（省略 `.lua` 后缀）。以下示范如何区分内部私有辅助函数与公开接口：

```lua
-- math_helper.lua
local M = {}

-- 仅模块内部可见的私有辅助函数（没有挂到 M 上，外部无法访问）
local function clamp_positive(n)
  return (n < 0) and 0 or n
end

-- 公开接口
function M.calc_damage(atk, def)
  return clamp_positive(atk - def)
end

function M.is_crit(rate, roll)
  return roll < rate
end

return M
```

在另一个文件中导入并使用：

```lua
-- main.lua
local helper = require("math_helper")

print(helper.calc_damage(25, 10)) -- 15
print(helper.calc_damage(5, 10))  -- 0
```

---

## 模块的几种常见组织方式

**写法一：声明局部表 `M` 并逐一挂载（最推荐，结构清晰）**

```lua
local M = {}

function M.foo() end
function M.bar() end

return M
```

**写法二：先写成局部函数，文末统一导出（适合需要明确导出清单的场景）**

```lua
local function foo() end
local function bar() end

return {
  foo = foo,
  bar = bar,
}
```

**写法三：模块表写成全局变量（不推荐）**

```lua
mymodule = {} -- 会污染全局环境，容易与其他文件重名冲突
function mymodule.foo() end
return mymodule
```

---

## 用 `:` 定义带状态的模块方法

如果模块本身维护状态，可以用冒号 `:` 定义方法操作 `self`：

```lua
-- counter.lua
local M = { count = 0 }

function M:inc(step)
  self.count = self.count + (step or 1)
end

function M:reset()
  self.count = 0
end

return M
```

调用：

```lua
local counter = require("counter")
counter:inc()
counter:inc(5)
print(counter.count) -- 6
```

---

## `require` 的缓存机制与循环依赖

理解 `require` 的两条核心行为能帮你避开很多莫名其妙的状态问题：

1. **只执行一次并缓存结果**：在同一次运行中，无论有多少个文件调用 `require("counter")`，`counter.lua` 的顶层代码**只会执行一次**，后续调用直接返回同一张缓存表。也就是说，上述 `counter` 模块里的 `count` 在多个引用方之间是**共享的**；如果需要多份互不干扰的状态，应提供一个 `M.new()` 工厂函数每次新建一张独立表。
2. **禁止循环依赖**：如果 `a.lua` 在顶层 `require("b")`，同时 `b.lua` 又在顶层 `require("a")`，会形成循环加载并直接报错。解决方法是把公共数据或公共工具抽到第三个模块 `common.lua` 中，让 `a` 和 `b` 都单向依赖 `common`。

---

## 在 TUI GAME 中加载模块

在 TUI GAME 模组包中，所有脚本放在 `scripts/` 目录下，并通过 `loader` 库加载（原生 `require` / `dofile` / `loadfile` 均已重定向）：

- `loader.require("core/math_helper")`：加载并缓存模块（支持子目录路径，无需写 `.lua` 后缀）；
- `loader.dofile("data/stage_1")`：每次调用都重新执行一次脚本文件并返回结果（不缓存）；
- `loader.loadfile("rules/custom")`：仅编译并返回可重复调用的函数。

详见文档⌊[`loader` 库 API 使用文档](../../api/loader.md)⌉与⌊[`loader` 库使用教程](../API/loader.md)⌉。

---

| 上一篇                       | 下一篇                                   |
| ---------------------------- | ---------------------------------------- |
| [Lua 关键字](./5_keyword.md) | [Lua 元表与伪面向对象](./7_metatable.md) |
