# `debug` 库使用教程

## 前言

`debug` 库是 TUI GAME 模组开发中极为重要的基础库。它不仅承担开发阶段的日志追踪、前置断言与性能监控，更通过异常捕获机制避免可恢复错误导致整局游戏意外中断，是开发排错与保障游戏稳定运行的核心要素之一。本文档详细介绍 `debug` 库的运行机制、自定义回调函数约定以及实战用法。

---

## 目录

| 章节                               | 说明                                           | 索引                                                              |
| ---------------------------------- | ---------------------------------------------- | ----------------------------------------------------------------- |
| 为什么 `debug` 库至关重要          | 开发排错与线上容错两大核心职责                 | [为什么-debug-库至关重要](#为什么-debug-库至关重要)               |
| 调试模式与开关机制                 | 调试模式开启与关闭时各接口的行为差异           | [调试模式与开关机制](#调试模式与开关机制)                         |
| 受保护调用的自定义函数约定         | `pcall` 与 `xpcall` 传入函数的参数与返回值规则 | [受保护调用的自定义函数约定](#受保护调用的自定义函数约定)         |
| 示例一：开发期分级日志与前置断言   | 逐步骤输出结构化日志并用 `debug.assert` 拦错   | [示例一：开发期分级日志与前置断言](#示例一开发期分级日志与前置断言) |
| 示例二：捕获异常并优雅回退         | 用 `pcall` / `xpcall` 防止单点错误导致会话崩溃 | [示例二：捕获异常并优雅回退](#示例二捕获异常并优雅回退)           |
| 示例三：监控回调耗时、指令与内存   | 及时发现慢回调、指令热点与内存持续增长         | [示例三：监控回调耗时指令与内存](#示例三监控回调耗时指令与内存)   |
| 错误边界与常见注意点               | 可捕获与不可捕获错误对照、日志限流与排错建议   | [错误边界与常见注意点](#错误边界与常见注意点)                     |

## 链接

| 说明                    | 链接                                         |
| ----------------------- | -------------------------------------------- |
| `debug` 库 API 使用文档 | [debug](../../api/debug.md)                  |
| `table` 使用教程        | [table](./table.md)                          |
| 模组脚本开发安全限制    | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 为什么 `debug` 库至关重要

在 TUI GAME 中，任何**未被捕获的 Lua 运行时错误**都会立即终止当前游戏或屏保会话。因此，`debug` 库在开发的两个阶段都处于关键地位：

1. **开发阶段（快速定位问题）**：
   - 使用分级日志（`debug.print` / `info` / `warn` / `error`）配合 `table.pretty` 追踪状态流转与事件内容；
   - 在函数入口用 `debug.assert` 守住前置条件，在逻辑刚出错时第一时间暴露具体位置，而不是把脏数据留到几帧后才爆发；
   - 通过 `debug.get_callback_*` 与 `debug.get_memory_*` 监控单帧开销与内存变化，在触及强制上限前定位瓶颈。
2. **运行阶段（保障稳定运行）**：
   - 面对外部文件读取、JSON/配置文件解析、历史存档兼容、用户输入计算等容易出现意外数据的环节，使用 `debug.pcall` 或 `debug.xpcall` 隔离异常；
   - 捕获失败后记录告警并切换到安全的默认值或降级路径，让游戏在遇到非致命错误时依然能够稳定运行，而不是直接闪退回主菜单。

---

## 调试模式与开关机制

TUI GAME 将面向开发排查的日志与性能查询接口绑定在程序设置的**调试模式**开关上，而**断言与错误捕获始终生效**：

| 能力类别                                      | 调试模式关闭       | 调试模式开启         |
| --------------------------------------------- | ------------------ | -------------------- |
| `debug.print` / `info` / `warn` / `error`     | 静默忽略，不写日志 | 写入调试日志         |
| `debug.get_memory_*` / `debug.get_callback_*` | 静默返回 `nil`     | 返回当前实时统计数值 |
| `debug.assert` / `debug.pcall` / `debug.xpcall` | **正常生效**     | **正常生效**         |

> 正式发布时玩家通常关闭调试模式：日志语句可以直接保留用于排错，但所有读取 `get_memory_*` / `get_callback_*` 返回值的代码**必须先判空（`~= nil`）**，避免在非调试模式下对 `nil` 做运算引发新错误。

---

## 受保护调用的自定义函数约定

`debug.pcall` 与 `debug.xpcall` 均接受开发者传入的自定义函数，调用时的参数传递与返回值规则如下：

| 接口与回调参数                          | 传入参数数量与含义                                     | 返回值要求                                                   |
| --------------------------------------- | ------------------------------------------------------ | ------------------------------------------------------------ |
| `debug.pcall(func, ...)` 中的 `func`    | 按顺序接收 `func` 之后的全部额外参数 `...`（$0$ 个或多个） | 可返回 **任意数量（$0$ 个或多个）** 的值；成功时作为 `true` 之后的返回值一并传出 |
| `debug.xpcall(func, error_callback, ...)` 中的 `func` | 按顺序接收 `error_callback` 之后的全部额外参数 `...`（$0$ 个或多个） | 可返回 **任意数量（$0$ 个或多个）** 的值；成功时作为 `true` 之后的返回值一并传出 |
| `debug.xpcall` 中的 `error_callback`    | 仅在 `func` 抛出可捕获异常时调用，**固定传入 1 个参数**（原始错误值 `err`） | **返回 1 个值**（加工后的错误信息或错误表），将作为 `xpcall` 失败时的第二个返回值（`false, processed_err`） |

---

## 示例一：开发期分级日志与前置断言

本示例分两步展示如何建立清晰的日志输出习惯，并在关键函数入口用 `debug.assert` 守住数据合法性。

### 步骤 1：分级记录日志与打印复杂表

日常排查时按严重程度区分 `info` / `warn` / `error`；需要按模块归类或查看完整表结构时，使用 `debug.print` 配合 `table.pretty`：

```lua
-- 1. 快捷分级日志
debug.info("关卡 1-1 初始化完成")
debug.warn("未找到可选音效配置，已使用默认参数")
debug.error("地图数据缺少出生点坐标")

-- 2. 带自定义模块标题、等级与时间戳的结构化日志
debug.print("玩家进入区域 B2", {
  title = "MAP",
  level = debug.DEBUG,
  show_time = true,
  show_session_type = true,
})

-- 3. 搭配 table.pretty 打印嵌套状态表，排查数据异常非常直观
local player = { x = 10, y = 4, hp = 85, items = { "铁剑", "药水" } }
debug.print(table.pretty(player), { title = "PLAYER_STATE" })
```

**输出：**

```lua
```

### 步骤 2：在关键入口使用 `debug.assert` 提前拦截错误

在计算伤害或切换状态前校验前置条件，一旦条件为 `false` 或 `nil` 会立刻抛出清晰报错：

```lua
local function apply_damage(hp, damage)
  debug.assert(type(hp) == "number" and type(damage) == "number", {
    message = "hp 与 damage 必须为数字",
  })
  debug.assert(damage >= 0, { message = "伤害值不能为负数" })
  return math.max({ 0, hp - damage })
end

debug.info("剩余生命值：" .. tostring(apply_damage(100, 35)))
```

**输出：**

```lua
```

---

## 示例二：捕获异常并优雅回退

读取外部配置、解析旧版存档或执行可能失败的操作时，用 `debug.pcall` 与 `debug.xpcall` 拦截异常并提供安全回退，保证游戏在遇到异常数据时仍能继续稳定运行：

```lua
-- 场景 1：使用 debug.pcall 解析外部 JSON 配置，失败时安全回退默认值
local function load_settings_safe(raw_json)
  -- serialization.json_decode 接收转发的 1 个参数 raw_json
  -- 成功时 ok = true 且 result 为解码表；失败时 ok = false 且 result 为错误文本
  local ok, result = debug.pcall(serialization.json_decode, raw_json)
  if ok and type(result) == "table" then
    return result
  end
  debug.warn("配置解析失败，已回退默认配置：" .. tostring(result))
  return { difficulty = "normal", volume = 80 }
end

local cfg = load_settings_safe("{ invalid json")
debug.info("最终生效难度：" .. cfg.difficulty)

-- 场景 2：使用 debug.xpcall 为异常补充统一上下文标签，便于上层展示与日志排查
local function parse_level_data(level_name, raw_text)
  local ok, data_or_err = debug.xpcall(
    -- 被保护函数：接收转发的 1 个参数 text，成功时返回 1 个解码结果
    function(text)
      local parsed = serialization.json_decode(text)
      debug.assert(type(parsed.width) == "number" and parsed.width > 0, {
        message = "缺少有效的 width 字段",
      })
      return parsed
    end,
    -- 错误处理函数：固定接收 1 个参数 err，返回 1 个带上下文说明的新错误信息
    function(err)
      return string.format("[关卡 %s 加载异常] %s", level_name, tostring(err))
    end,
    raw_text
  )

  if not ok then
    debug.error(data_or_err)
    return nil, data_or_err
  end
  return data_or_err, nil
end

local level, err = parse_level_data("stage_02", '{"width": -5}')
debug.info("关卡加载结果：" .. tostring(level) .. " | 错误：" .. tostring(err))
```

**输出：**

```lua
```

---

## 示例三：监控回调耗时、指令与内存

在逻辑较重的 `Update` 或 `Render` 末尾采样当前回调已用时间、指令数与内存占用，当开销逼近预算上限时提前记录告警，避免正式游玩时触发超限中断：

```lua
local warn_cooldown = 0

function Update(dt)
  -- ... 此处执行核心游戏逻辑 ...

  warn_cooldown = math.max({ 0, warn_cooldown - dt })
  if warn_cooldown > 0 then
    return
  end

  -- 调试模式关闭时以下查询均返回 nil，必须先判空
  local elapsed_ms = debug.get_callback_time()
  local time_limit = debug.get_callback_time_limit()
  local used_ins = debug.get_callback_instructions()
  local ins_limit = debug.get_callback_instruction_limit()
  local used_mem = debug.get_memory_used()
  local mem_limit = debug.get_memory_limit()

  if elapsed_ms ~= nil and elapsed_ms > time_limit * 0.5 then
    debug.warn(string.format(
      "Update 耗时偏高：%.2f / %.0f ms | 指令：%d / %d | 内存：%.1f / %.1f MiB",
      elapsed_ms,
      time_limit,
      used_ins,
      ins_limit,
      used_mem / (1024 * 1024),
      mem_limit / (1024 * 1024)
    ))
    warn_cooldown = 2.0 -- 限流输出，避免连续刷屏
  end
end
```

**输出：**

```lua
```

---

## 错误边界与常见注意点

### 可捕获与不可捕获错误边界

| 错误类别                                                     | `pcall` / `xpcall` 能否捕获 | 触发后果                 |
| ------------------------------------------------------------ | --------------------------- | ------------------------ |
| 普通 Lua 语法/类型错误、`debug.assert` 失败、常规同步 API 参数错误 | **可捕获**                  | 交由脚本自行降级处理     |
| 内存超限、回调时间/指令预算超限、致命命令/绘制上限、回调挂起 | **不可捕获（直接穿透）**    | 立即终止并清理当前会话   |

### 实用注意事项

- **不要静默吞掉异常**：使用 `debug.pcall` 捕获错误后，应至少通过 `debug.warn` / `debug.error` 记录原因并执行明确回退；完全忽略返回值会让真正的逻辑漏洞难以察觉。
- **合理控制日志频率**：调试日志限流为每秒 **100** 条、单条内容截断至 **4096 字节**；切勿在 `Update` / `Render` 中无条件逐帧打印，建议配合冷却计时器或仅在状态变化时输出。
- **阶段限制**：`debug.get_callback_*` 仅能在活动回调期间调用，不可在脚本顶层加载阶段调用。
- 完整预算上限与同步错误码表见文档⌊[模组脚本开发安全限制-异常与错误边界](../../format/SAFE.md#异常与错误边界)⌉。
