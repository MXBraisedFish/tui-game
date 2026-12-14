# `loader` 库使用教程

## 前言

本文档介绍 `loader` 库的模块拆分与加载方式，通过三个示例说明如何使用 `require`、`loadfile` 与 `dofile` 组织模组 `scripts/` 目录下的多文件脚本。

---

## 目录

| 章节                     | 说明                                     | 索引                                          |
| ------------------------ | ---------------------------------------- | --------------------------------------------- |
| 三个方法对比             | 根据是否缓存与是否立即执行选择合适的方法 | [三个方法对比](#三个方法对比)                 |
| 示例一：拆分并加载公共模块 | 逐步骤完成目录组织、模块导出与 `require` | [示例一：拆分并加载公共模块](#示例一拆分并加载公共模块) |
| 示例二：按需编译与传参执行 | 使用 `loadfile` 实现延迟加载与参数注入   | [示例二：按需编译与传参执行](#示例二按需编译与传参执行) |
| 示例三：每次重新执行脚本   | 使用 `dofile` 获取独立的新配置实例       | [示例三：每次重新执行脚本](#示例三每次重新执行脚本) |
| 常见注意点               | 路径沙箱、缓存共享与循环依赖             | [常见注意点](#常见注意点)                     |

## 链接

| 说明                     | 链接                                         |
| ------------------------ | -------------------------------------------- |
| `loader` 库 API 使用文档 | [loader](../../api/loader.md)                |
| Lua 模块基础             | [Lua 模块](../LUA/6_module.md)               |
| 模组脚本开发安全限制     | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 三个方法对比

| 方法              | 执行时机     | 是否缓存返回值 | 典型场景                         |
| ----------------- | ------------ | -------------- | -------------------------------- |
| `loader.require`  | 首次调用执行 | 是             | 拆分常规子模块（最常用）         |
| `loader.loadfile` | 手动调用函数 | 否             | 延迟执行、向模块传入初始化参数   |
| `loader.dofile`   | 每次调用执行 | 否             | 每次生成全新状态表或重复执行脚本 |

---

## 示例一：拆分并加载公共模块

本示例分三步将工具函数拆分到独立模块，并在入口脚本中复用。

### 步骤 1：规划 `scripts/` 目录结构

所有可加载模块均存放在模组的 `scripts/` 目录下：

```text
scripts/
├── main.lua
└── utils/
    └── grid.lua
```

### 步骤 2：编写并导出模块表

在 `scripts/utils/grid.lua` 中使用局部表 `M` 挂载需要公开的函数，并在文件末尾返回 `M`：

```lua
-- scripts/utils/grid.lua
local M = {}

-- 将坐标限制在 [0, max_val - 1] 范围内
function M.clamp_pos(value, max_val)
  if value < 0 then return 0 end
  if value >= max_val then return max_val - 1 end
  return value
end

return M
```

### 步骤 3：在入口脚本中使用 `loader.require` 引入

在 `scripts/main.lua` 中按相对 `scripts/` 的路径加载（`.lua` 扩展名可省略）：

```lua
-- scripts/main.lua
local grid = loader.require("utils/grid")

function Init(ctx)
  local x = grid.clamp_pos(120, ctx.base.width) -- 自动夹紧到画布右边界内
  debug.info("夹紧后的坐标：" .. tostring(x))
end
```

**输出：**

```lua
```

---

## 示例二：按需编译与传参执行

使用 `loader.loadfile` 可以先将文件编译为函数，等到真正需要时再传入参数执行（例如按玩家选择的难度生成关卡数据）：

```lua
-- scripts/levels/stage_1.lua
local difficulty = ... -- 接收调用时传入的参数
local enemy_hp = (difficulty == "hard") and 80 or 40
return { name = "第一关", enemy_hp = enemy_hp }
```

```lua
-- scripts/main.lua
local build_stage = loader.loadfile("levels/stage_1") -- 仅编译，此时尚未执行
local stage = build_stage("hard")                     -- 传入难度参数并执行
debug.info(stage.name .. " 敌人血量：" .. tostring(stage.enemy_hp))
```

**输出：**

```lua
```

---

## 示例三：每次重新执行脚本

`loader.require` 会缓存返回的表，如果两处修改了同一个表会互相影响；若希望每次都重新执行文件并拿到一份全新的初始数据，可以使用 `loader.dofile`：

```lua
-- 每次重新开局时调用，获取一份干净的初始关卡配置
local function reset_level()
  return loader.dofile("config/default_state")
end

local run_1 = reset_level()
run_1.score = 500
local run_2 = reset_level() -- 全新表，run_2.score 仍为初始值 0
```

---

## 常见注意点

- 路径严格限定在当前模组的 `scripts/` 内，仅接受 `.lua` UTF-8 文本源码，拒绝预编译字节码。
- 禁止循环依赖（`A` 加载 `B` 且 `B` 加载 `A`），共享数据应抽离至独立的第三个模块。
- 单模块源码上限 **1 MiB**、嵌套加载深度上限 **16** 层，详见文档⌊[模组脚本开发安全限制-模组包与入口脚本](../../format/SAFE.md#模组包与入口脚本)⌉。
