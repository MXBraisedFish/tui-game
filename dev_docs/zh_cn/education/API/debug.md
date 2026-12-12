# `debug` 库使用教程

## 前言

写脚本难免遇到变量值不对、偶发报错或画面卡顿。`debug` 库集合了调试日志、断言检查、受保护调用和性能监控四类工具，帮你快速定位问题，同时确保脚本更稳健。

---

## 目录

| 章节                 | 说明                                     | 索引                                          |
| -------------------- | ---------------------------------------- | --------------------------------------------- |
| 科普：调试模式与调试机制 | 先搞懂调试模式、日志分级与预算监控   | [科普：调试模式与调试机制](#科普调试模式与调试机制) |
| 入门：打印日志与断言 | 用 `debug.print`/`warn` 和 `debug.assert` 排错 | [入门：打印日志与断言](#入门打印日志与断言) |
| 进阶：受保护调用     | 用 `debug.pcall` / `debug.xpcall` 兜底风险操作 | [进阶：受保护调用](#进阶受保护调用)       |
| 进阶：观察内存与回调耗时 | 用监控接口排查卡顿与内存上涨         | [进阶：观察内存与回调耗时](#进阶观察内存与回调耗时) |
| 常见注意点           | 哪些错误无法被捕获                       | [常见注意点](#常见注意点)                     |

## 链接

| 说明                     | 链接                                        |
| ------------------------ | ------------------------------------------- |
| `debug` 库 API 使用文档  | [debug](../../api/debug.md)                 |
| 模组脚本开发安全限制     | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 科普：调试模式与调试机制

在 TUI GAME 里，面向开发排错的能力有一个总开关——**调试模式**（在程序设置中开启）：

- **开启调试模式时**：`debug.print`/`info`/`warn`/`error` 会把消息写入日志；`debug.get_memory_*` 与 `debug.get_callback_*` 会返回真实的内存和耗时数据；单次回调偏慢时也会收到慢回调提示。
- **关闭调试模式时**：日志输出会被静默忽略，监控查询返回 `nil`。这样你可以放心把调试日志留在代码里，普通玩家游玩时不会造成刷屏或额外干扰。
- **始终生效的能力**：`debug.assert`、`debug.pcall`、`debug.xpcall` 属于正常程序控制流，无论是否开启调试模式都会照常工作。

---

## 入门：打印日志与断言

### 分级输出日志

推荐根据重要程度选择 `debug.info`、`debug.warn`、`debug.error`，或者用 `debug.print` 自定义标题与日志等级：

```lua
debug.info("关卡加载完成")
debug.warn("玩家生命值低于 10%")
debug.error("存档字段缺失，已恢复默认值")

-- 带自定义标题、等级与时间戳
debug.print("当前坐标 (10, 5)", {
  title = "PLAYER",
  level = debug.DEBUG,
  show_time = true,
})
```

> 打印复杂表结构时，常搭配 `table.pretty(tbl)` 一起用：`debug.print(table.pretty(my_table))`。

### 用断言尽早暴露逻辑错误

`debug.assert` 在条件为 `false` 或 `nil` 时立刻抛错，适合在开发期守住关键假设：

```lua
local function set_hp(hp)
  debug.assert(type(hp) == "number" and hp >= 0, { message = "hp 必须为非负数" })
  return hp
end
```

---

## 进阶：受保护调用

解析外部 JSON、尝试加载可选配置文件或执行可能抛错的函数时，用 `debug.pcall` 可以避免整个游戏直接崩溃：

```lua
local ok, result = debug.pcall(serialization.json_decode, raw_text)
if ok then
  debug.info("解析成功：" .. tostring(result.name))
else
  -- 失败时 result 是错误信息字符串
  debug.warn("JSON 解析失败，改用默认配置：" .. tostring(result))
end
```

如果需要对错误做统一包装或格式化，可以用 `debug.xpcall` 指定一个错误处理函数：

```lua
local ok, data = debug.xpcall(
  function()
    return serialization.json_decode(raw_text)
  end,
  function(err)
    return "[配置加载异常] " .. tostring(err)
  end
)
```

---

## 进阶：观察内存与回调耗时

如果感觉画面偶尔掉帧，或者担心表对象越积越多，可以在调试模式下打印当前内存与回调消耗：

```lua
function Update(dt)
  -- ... 你的更新逻辑 ...
  local used = debug.get_memory_used()
  local limit = debug.get_memory_limit()
  local cost_ms = debug.get_callback_time()
  if used ~= nil and cost_ms ~= nil and cost_ms > 10 then
    debug.warn(
      "Update 耗时偏高：" .. tostring(cost_ms) .. " ms，内存 " ..
      tostring(used) .. " / " .. tostring(limit)
    )
  end
end
```

---

## 常见注意点

- `debug.pcall` 和 `debug.xpcall` **只能捕获普通运行时错误**；如果是内存超限、单次回调时间/指令预算超限、或每帧绘制命令超限等致命安全错误，会直接穿透并终止当前会话。
- 调试日志有速率限制（每秒最多 100 条），请不要在每帧 `Render()` 里无条件狂打日志。
- 详细安全预算与同步错误码见文档⌊[模组脚本开发安全限制-内存与执行预算](../../format/SAFE.md#内存与执行预算)⌉与文档⌊[模组脚本开发安全限制-异常与错误边界](../../format/SAFE.md#异常与错误边界)⌉。
