# `loader` 库使用教程

## 前言

项目代码一多，全都塞在一个入口文件里会非常难维护。`loader` 库专门用来拆分和加载模组 `scripts/` 目录下的多个 Lua 模块文件，替代原生 Lua 的 `require` / `dofile` / `loadfile`。

---

## 目录

| 章节                 | 说明                                     | 索引                                          |
| -------------------- | ---------------------------------------- | --------------------------------------------- |
| 三个方法怎么选       | `require`、`dofile`、`loadfile` 的区别   | [三个方法怎么选](#三个方法怎么选)             |
| 入门：拆分第一个模块 | 用 `loader.require` 组织公共工具函数     | [入门：拆分第一个模块](#入门拆分第一个模块)   |
| 进阶：动态执行与延迟加载 | 什么时候用 `dofile` 和 `loadfile`    | [进阶：动态执行与延迟加载](#进阶动态执行与延迟加载) |
| 常见注意点           | 路径规则与防循环依赖                     | [常见注意点](#常见注意点)                     |

## 链接

| 说明                     | 链接                                        |
| ------------------------ | ------------------------------------------- |
| `loader` 库 API 使用文档 | [loader](../../api/loader.md)               |
| Lua 模块基础             | [Lua 模块](../LUA/6_module.md)              |
| 模组脚本开发安全限制     | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 三个方法怎么选

| 方法              | 做什么                         | 是否缓存结果 | 常见场景                             |
| ----------------- | ------------------------------ | ------------ | ------------------------------------ |
| `loader.require`  | 加载、执行并返回模块（最常用） | 是           | 拆分子系统：角色、地图、UI、工具函数 |
| `loader.dofile`   | 每次调用都重新读取并执行文件   | 否           | 需要重复执行的独立脚本片段           |
| `loader.loadfile` | 只编译不执行，返回函数由你决定何时调用 | 否   | 延迟执行、或给脚本传参再运行         |

---

## 入门：拆分第一个模块

假设你的模组 `scripts/` 目录结构如下：

```text
scripts/
├── main.lua
└── utils/
    └── clamp.lua
```

在 `scripts/utils/clamp.lua` 中导出一个表：

```lua
local M = {}

function M.clamp(value, min_val, max_val)
  if value < min_val then return min_val end
  if value > max_val then return max_val end
  return value
end

return M
```

在 `scripts/main.lua` 中加载使用（`.lua` 后缀可以省略）：

```lua
local clamp_util = loader.require("utils/clamp")

function Init(ctx)
  debug.print(clamp_util.clamp(15, 0, 10)) -- 10
end
```

---

## 进阶：动态执行与延迟加载

如果你希望把某个文件编译成一个函数，之后再传参调用，可以使用 `loader.loadfile`：

```lua
local chunk = loader.loadfile("levels/level_1")
local level_data = chunk("hard") -- 传入难度参数再执行
```

如果文件每次被调用都需要重新运行一遍（不缓存上一次的返回值），则改用 `loader.dofile("scripts_sub/reset_state")`。

---

## 常见注意点

- 所有路径都是**相对于模组 `scripts/` 目录**的，不能用 `..` 跳出 `scripts/`，也只支持 `.lua` 文本源码（不支持预编译字节码）。
- 不要写出循环依赖（例如 `a.lua` `require` `b.lua`，同时 `b.lua` 又 `require` `a.lua`），会直接报错；把共用数据抽到第三个模块里即可。
- 模块嵌套深度与大小限制见文档⌊[模组脚本开发安全限制-模组包与入口脚本](../../format/SAFE.md#模组包与入口脚本)⌉。
