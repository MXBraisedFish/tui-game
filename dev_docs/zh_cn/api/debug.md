# debug 库

`debug` 提供调试日志、断言和受保护调用。

---

# 目录

## 常量

| 常量      | 说明                                        | 定位                |
| --------- | ------------------------------------------- | ------------------- |
| `VERSION` | 返回运行时的 Lua 和 TUI GAME API 的版本标识 | [VERSION](#version) |
| `TRACE`   | 跟踪日志等级字符串                          | [TRACE](#trace)     |
| `DEBUG`   | 调试日志等级字符串                          | [DEBUG](#debug)     |
| `INFO`    | 信息日志等级字符串                          | [INFO](#info)       |
| `WARN`    | 警告日志等级字符串                          | [WARN](#warn)       |
| `ERROR`   | 错误日志等级字符串                          | [ERROR](#error)     |
| `FATAL`   | 致命日志等级字符串                          | [FATAL](#fatal)     |

## 方法

| 方法                             | 说明                                       | 定位                                                              |
| -------------------------------- | ------------------------------------------ | ----------------------------------------------------------------- |
| `print`                          | 向调试日志输出一条消息                     | [print](#print)                                                   |
| `info`                           | 向调试日志输出一条信息                     | [info](#info-1)                                                   |
| `warn`                           | 向调试日志输出一条警告                     | [warn](#warn-1)                                                   |
| `error`                          | 向调试日志输出一条错误                     | [error](#error-1)                                                 |
| `assert`                         | 断言值                                     | [assert](#assert)                                                 |
| `pcall`                          | 受保护地调用函数                           | [pcall](#pcall)                                                   |
| `xpcall`                         | 受保护地调用函数，出现错误执行回调函数处理 | [xpcall](#xpcall)                                                 |
| `get_memory_used`                | 当前 Lua VM 已用字节数                     | [get_memory_used](#get_memory_used)                               |
| `get_memory_available`           | 当前 Lua VM 剩余预算字节数                 | [get_memory_available](#get_memory_available)                     |
| `get_memory_limit`               | 当前 Lua VM 内存上限                       | [get_memory_limit](#get_memory_limit)                             |
| `get_callback_time`              | 当前回调已执行的毫秒数                     | [get_callback_time](#get_callback_time)                           |
| `get_callback_time_limit`        | 当前回调强制时间上限                       | [get_callback_time_limit](#get_callback_time_limit)               |
| `get_callback_instructions`      | 当前回调最近一次采样的累计指令数           | [get_callback_instructions](#get_callback_instructions)           |
| `get_callback_instruction_limit` | 当前回调指令数上限                         | [get_callback_instruction_limit](#get_callback_instruction_limit) |

---

# 常量

## `VERSION`

返回运行时的 Lua 和 TUI GAME API 的版本标识。

### 调用

```lua
debug.VERSION
```

### 可用于

- 任意

### 示例

```lua
debug.print(debug.VERSION)
```

**输出：**

```lua
Lua 5.4 / TUI GAME API 1.0
```

### 等值

```text
"Lua 5.4 / TUI GAME API 1.0"
```

### 重定向

```lua
_VERSION
```

---

## `TRACE`

跟踪日志等级字符串。

### 调用

```lua
debug.TRACE
```

### 可用于

- 参数 `level`

### 示例

```lua
debug.print("trace message", { level = debug.TRACE })
```

**输出：**

```lua
[跟踪] trace message
```

### 等值

```text
"trace"
```

---

## `DEBUG`

调试日志等级字符串。

### 调用

```lua
debug.DEBUG
```

### 可用于

- 参数 `level`

### 示例

```lua
debug.print("debug message", { level = debug.DEBUG })
```

**输出：**

```lua
[调试] debug message
```

### 等值

```text
"debug"
```

---

## `INFO`

信息日志等级字符串。

### 调用

```lua
debug.INFO
```

### 可用于

- 参数 `level`

### 示例

```lua
debug.print("info message", { level = debug.INFO })
```

**输出：**

```lua
[信息] info message
```

### 等值

```text
"info"
```

---

## `WARN`

警告日志等级字符串。

### 调用

```lua
debug.WARN
```

### 可用于

- 参数 `level`

### 示例

```lua
debug.print("warning message", { level = debug.WARN })
```

**输出：**

```lua
[警告] warning message
```

### 等值

```text
"warn"
```

---

## `ERROR`

错误日志等级字符串。

### 调用

```lua
debug.ERROR
```

### 可用于

- 参数 `level`

### 示例

```lua
debug.print("error message", { level = debug.ERROR })
```

**输出：**

```lua
[错误] error message
```

### 等值

```text
"error"
```

---

## `FATAL`

致命日志等级字符串。

### 调用

```lua
debug.FATAL
```

### 可用于

- 参数 `level`

### 示例

```lua
debug.print("fatal message", { level = debug.FATAL })
```

**输出：**

```lua
[致命] fatal message
```

### 等值

```text
"fatal"
```

---

# 方法

## `print`

向调试日志输出一条消息。

### 限制

- 需开启调试模式。

### 调用

```lua
debug.print
```

### 参数

#### 必填参数

| 参数名    | 类型                     | 说明     |
| --------- | ------------------------ | -------- |
| `message` | string / integer / float | 输出信息 |

#### 选填参数

| 参数名              | 类型        | 默认值  | 说明             |
| ------------------- | ----------- | ------- | ---------------- |
| `title`             | string      | 无      | 日志标题         |
| `level`             | const-debug | 无      | 日志等级         |
| `show_time`         | boolean     | `false` | 是否显示时间     |
| `show_session_type` | boolean     | `false` | 是否显示会话类型 |

### 示例

```lua
debug.print("A message")
debug.print("A warning", { level = debug.WARN })
debug.print("A titled message", { title = "Game", show_time = true, show_session_type = true })
```

**输出：**

```lua
A message
[警告] A warning
[游戏][2026-10-05 00:54:12.209][Game] A titled message
```

### 重定向

```lua
print
```

---

## `info`

向调试日志输出一条信息。

### 限制

- 需开启调试模式。

### 调用

```lua
debug.info
```

### 参数

#### 必填参数

| 参数名    | 类型                     | 说明     |
| --------- | ------------------------ | -------- |
| `message` | string / integer / float | 输出信息 |

### 示例

```lua
debug.info("Saved")
```

**输出：**

```lua
[游戏][2026-10-05 01:03:05.690][信息] Saved
```

---

## `warn`

向调试日志输出一条警告。

### 限制

- 需开启调试模式。

### 调用

```lua
debug.warn
```

### 参数

#### 必填参数

| 参数名    | 类型                     | 说明     |
| --------- | ------------------------ | -------- |
| `message` | string / integer / float | 输出信息 |

### 示例

```lua
debug.warn("Low health")
```

**输出：**

```lua
[游戏][2026-10-05 01:03:25.573][警告] Low health
```

### 重定向

```lua
warn
```

---

## `error`

向调试日志输出一条错误。

### 限制

- 需开启调试模式。

### 调用

```lua
debug.error
```

### 参数

#### 必填参数

| 参数名    | 类型                     | 说明     |
| --------- | ------------------------ | -------- |
| `message` | string / integer / float | 输出信息 |

### 示例

```lua
debug.error("Could not load save")
```

**输出：**

```lua
[游戏][2026-10-05 01:03:41.814][错误] Could not load save
```

---

## `assert`

断言值。

### 调用

```lua
debug.assert
```

### 参数

#### 必填参数

| 参数名  | 类型 | 说明     |
| ------- | ---- | -------- |
| `value` | any  | 断言的值 |

#### 选填参数

| 参数名    | 类型                     | 默认值               | 说明                 |
| --------- | ------------------------ | -------------------- | -------------------- |
| `message` | string / integer / float | `"assertion failed"` | 断言失败时输出的信息 |

### 返回值

**断言成功时**，返回一个值。

| 类型 | 说明         |
| ---- | ------------ |
| any  | 断言成功的值 |

**断言失败时**，抛出错误。

### 示例

```lua
local score = debug.assert(100, { message = "score is required" })
debug.print(score)

debug.assert(nil, { message = "score is required" })
```

**输出：**

```lua
100
[脚本终止运行，抛出错误信息]
```

### 重定向

```lua
assert
```

---

## `pcall`

受保护地调用函数。

### 调用

```lua
debug.pcall
```

### 参数

#### 必填参数

| 参数名 | 类型     | 说明             |
| ------ | -------- | ---------------- |
| `func` | function | 要调用的函数     |
| `...`  | any...   | 传递给函数的变参 |

### 返回值

**函数成功时**，返回任意数量值。

| 值名  | 类型    | 说明                        |
| ----- | ------- | --------------------------- |
| `ok`  | boolean | 调用是否成功（必为 `true`） |
| `...` | any...  | 函数返回值                  |

**函数失败时**，返回两个值。

| 值名    | 类型    | 说明                         |
| ------- | ------- | ---------------------------- |
| `ok`    | boolean | 调用是否成功（必为 `false`） |
| `error` | string  | 错误信息                     |

### 示例

```lua
local ok, error = debug.pcall(function(a, b)
  return a + b
end, 10, "a")

debug.print(ok)
debug.print(error)

local ok, sum, label = debug.pcall(function(a, b)
  return a + b, "sum"
end, 10, 3)

debug.print(ok)
debug.print(sum)
debug.print(label)
```

**输出：**

```lua
false
[打印错误信息，脚本继续运行]
true
13
sum
```

### 重定向

```lua
pcall
```

---

## `xpcall`

受保护地调用函数，出现错误执行回调函数处理。

### 调用

```lua
debug.xpcall
```

### 参数

#### 必填参数

| 参数名           | 类型     | 说明                 |
| ---------------- | -------- | -------------------- |
| `func`           | function | 要调用的函数         |
| `error_callback` | function | 处理错误值的函数     |
| `...`            | any...   | 传递给调用函数的变参 |

### 返回值

**函数成功时**，返回任意数量值。

| 值名  | 类型    | 说明                        |
| ----- | ------- | --------------------------- |
| `ok`  | boolean | 调用是否成功（必为 `true`） |
| `...` | any...  | 调用函数返回值              |

**函数失败时**，返回两个值。

| 值名    | 类型    | 说明                         |
| ------- | ------- | ---------------------------- |
| `ok`    | boolean | 调用是否成功（必为 `false`） |
| `error` | any     | 处理函数返回值               |

### 示例

```lua
local ok, value = debug.xpcall(function(text)
  return string.upper(text)
end, function(err)
  return "failed: " .. tostring(err)
end, "hello")

debug.print(ok)
debug.print(value)

local ok, error, code = debug.xpcall(function(text)
  return string.upper(text)
end, function(err)
  return "failed: " .. tostring(err), 123
end, nil)

debug.print(ok)
debug.print(error)
debug.print(type(code))
```

**输出：**

```lua
true
HELLO
false
[打印处理后的错误信息，脚本继续运行]
nil
```

### 重定向

```lua
xpcall
```

---

## `get_memory_used`

当前 Lua VM 已用字节数。

### 调用

```lua
debug.get_memory_used
```

### 限制

- 需开启调试模式。

### 返回值

| 类型    | 说明                           |
| ------- | ------------------------------ |
| integer | 当前 Lua VM 已用字节数（字节） |

### 示例

```lua
local a = 1
local b = { 1, 2, 3 }

function Init(ctx)
  debug.print(debug.get_memory_used())
end
```

**输出：**

```lua
150728
```

---

## `get_memory_available`

当前 Lua VM 剩余预算字节数

### 调用

```lua
debug.get_memory_available
```

### 限制

- 需开启调试模式。

### 返回值

| 类型    | 说明                               |
| ------- | ---------------------------------- |
| integer | 当前 Lua VM 剩余预算字节数（字节） |

### 示例

```lua
local a = 1
local b = { 1, 2, 3 }

function Init(ctx)
  debug.print(debug.get_memory_available())
end
```

**输出：**

```lua
66958136
```

---

## `get_memory_limit`

当前 Lua VM 内存上限。

### 调用

```lua
debug.get_memory_limit
```

### 限制

- 需开启调试模式。

### 返回值

| 类型    | 说明                         |
| ------- | ---------------------------- |
| integer | 当前 Lua VM 内存上限（字节） |

### 示例

```lua
function Init(ctx)
  debug.print(debug.get_memory_limit())
end
```

**输出：**

```lua
67108864
```

---

## `get_callback_time`

当前回调已执行的毫秒数。

### 调用

```lua
debug.get_callback_time
```

### 限制

- 需开启调试模式。

### 返回值

| 类型  | 说明                   |
| ----- | ---------------------- |
| float | 当前回调已执行的毫秒数 |

### 示例

```lua
function Init(ctx)
  local a = 0
  for i = 0, 10 do
    a = a + i
  end

  debug.print(debug.get_callback_time())
end
```

**输出：**

```lua
0.0043
```

---

## `get_callback_time_limit`

当前回调强制时间上限。

### 调用

```lua
debug.get_callback_time_limit
```

### 限制

- 需开启调试模式。

### 返回值

| 类型  | 说明                         |
| ----- | ---------------------------- |
| float | 当前回调强制时间上限（毫秒） |

### 示例

```lua
function Init(ctx)
  debug.print(debug.get_callback_time_limit())
end
```

**输出：**

```lua
100
```


---

## `get_callback_instructions`

当前回调最近一次采样的累计指令数。

### 调用

```lua
debug.get_callback_instructions
```

### 限制

- 需开启调试模式。

### 返回值

| 类型    | 说明                             |
| ------- | -------------------------------- |
| integer | 当前回调最近一次采样的累计指令数 |

### 示例

```lua
function Init(ctx)
  local a = 0
  for i = 0, 2001 do
    a = a + i
  end

  debug.print(debug.get_callback_instructions())
end
```

**输出：**

```lua
4000
```

---

## `get_callback_instruction_limit`

当前回调指令数上限。

### 调用

```lua
debug.get_callback_instruction_limit
```

### 限制

- 需开启调试模式。

### 返回值

| 类型    | 说明               |
| ------- | ------------------ |
| integer | 当前回调指令数上限 |

### 示例

```lua
function Init(ctx)
  debug.print(debug.get_callback_instruction_limit())
end
```

**输出：**

```lua
1000000
```
