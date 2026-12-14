# `debug` 库使用教程

## 前言

本文档介绍 `debug` 库提供的调试日志、断言校验、受保护调用与运行时性能监控能力，帮助开发者高效定位逻辑错误并排查性能瓶颈。

---

## 目录

| 章节                     | 说明                                         | 索引                                              |
| ------------------------ | -------------------------------------------- | ------------------------------------------------- |
| 科普：调试模式与监控机制 | 理解调试模式开关对各类接口的影响             | [科普：调试模式与监控机制](#科普调试模式与监控机制) |
| 示例一：分级日志与断言   | 逐步骤输出调试日志并使用 `debug.assert` 校验 | [示例一：分级日志与断言](#示例一分级日志与断言)   |
| 示例二：使用受保护调用兜底 | 通过 `debug.pcall` / `debug.xpcall` 拦截普通异常 | [示例二：使用受保护调用兜底](#示例二使用受保护调用兜底) |
| 示例三：监控内存与回调耗时 | 在调试模式下定位内存增长与慢回调             | [示例三：监控内存与回调耗时](#示例三监控内存与回调耗时) |
| 常见注意点               | 不可捕获的致命错误与日志限流                 | [常见注意点](#常见注意点)                         |

## 链接

| 说明                    | 链接                                         |
| ----------------------- | -------------------------------------------- |
| `debug` 库 API 使用文档 | [debug](../../api/debug.md)                  |
| 模组脚本开发安全限制    | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 科普：调试模式与监控机制

TUI GAME 将面向开发排错的日志与监控接口统一绑定到程序设置中的**调试模式**开关：

| 能力类别                                             | 调试模式关闭       | 调试模式开启           |
| ---------------------------------------------------- | ------------------ | ---------------------- |
| `debug.print` / `info` / `warn` / `error`            | 静默忽略，不写日志 | 写入调试日志           |
| `debug.get_memory_*` / `debug.get_callback_*`        | 静默返回 `nil`     | 返回当前实时统计数值   |
| `debug.assert` / `debug.pcall` / `debug.xpcall`      | **正常生效**       | **正常生效**           |

因此在读取内存或耗时查询结果前，应先判断返回值是否为 `nil`，以便在关闭调试模式时安全运行。

---

## 示例一：分级日志与断言

本示例分两步展示常用日志分级输出与关键参数断言。

### 步骤 1：按重要程度输出日志

常规信息可使用 `debug.info` / `debug.warn` / `debug.error`；需要自定义标题或时间戳时使用 `debug.print`：

```lua
-- 1. 快捷分级日志
debug.info("关卡初始化完成")
debug.warn("生命值低于阈值")
debug.error("缺少必需的配置字段")

-- 2. 带自定义标题、等级与时间戳的日志
debug.print("玩家进入区域 B2", {
  title = "MAP",
  level = debug.DEBUG,
  show_time = true,
  show_session_type = true,
})

-- 3. 搭配 table.pretty 打印复杂表结构
local player = { x = 10, y = 4, items = { "剑", "盾" } }
debug.print(table.pretty(player), { title = "STATE" })
```

### 步骤 2：使用 `debug.assert` 守住前置条件

在关键函数入口对输入做断言，一旦条件为 `false` 或 `nil` 会立刻抛出异常并提示原因：

```lua
local function apply_damage(hp, damage)
  debug.assert(type(hp) == "number" and type(damage) == "number", {
    message = "hp 与 damage 必须为数字",
  })
  debug.assert(damage >= 0, { message = "伤害值不能为负数" })
  return math.max({ 0, hp - damage })
end
```

---

## 示例二：使用受保护调用兜底

解析外部 JSON 或执行可能出错的第三方数据时，使用 `debug.pcall` 捕获普通异常，避免脚本直接中断：

```lua
local function safe_parse_config(raw_json)
  -- 第一个返回值 ok 表示是否成功；失败时 result 为错误信息
  local ok, result = debug.pcall(serialization.json_decode, raw_json)
  if ok then
    return result
  end
  debug.warn("配置解析失败，已回退默认值：" .. tostring(result))
  return { difficulty = "normal" }
end
```

若需要统一加工错误信息，可使用 `debug.xpcall` 指定错误处理回调：

```lua
local ok, data = debug.xpcall(
  function()
    return serialization.json_decode(raw_json)
  end,
  function(err)
    return "[ConfigError] " .. tostring(err)
  end
)
```

---

## 示例三：监控内存与回调耗时

在较重的物理更新或渲染逻辑末尾采样当前内存与回调消耗，当耗时接近预算时主动记录告警：

```lua
function Update(dt)
  -- ... 执行核心逻辑 ...

  -- 关闭调试模式时以下接口返回 nil，需先判空
  local elapsed_ms = debug.get_callback_time()
  local time_limit = debug.get_callback_time_limit()
  local used_bytes = debug.get_memory_used()
  local limit_bytes = debug.get_memory_limit()

  if elapsed_ms ~= nil and elapsed_ms > 10 then
    debug.warn(string.format(
      "Update 耗时 %.2f / %.0f ms，内存 %.1f / %.1f MiB",
      elapsed_ms,
      time_limit,
      used_bytes / (1024 * 1024),
      limit_bytes / (1024 * 1024)
    ))
  end
end
```

---

## 常见注意点

- `debug.pcall` / `debug.xpcall` **无法捕获致命安全错误**（内存超限、时间/指令预算超限、致命绘制或命令上限超限），此类错误会直接终止当前会话。
- 调试日志速率上限为每秒 **100** 条，应避免在每帧 `Render` 中无条件循环打印。
- 完整预算与同步错误码表见文档⌊[模组脚本开发安全限制-异常与错误边界](../../format/SAFE.md#异常与错误边界)⌉。
