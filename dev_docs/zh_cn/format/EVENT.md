# 事件协议规范

## 前言

为保证脚本与外界输入进行统一交互，程序会将外界输入转换为固定结构的事件表，并传递给脚本的 `HandleEvent` 回调进行处理。本文档将详细说明各类事件表的结构及发送限制。

---

## 目录

| 章节                        | 说明                         | 索引                                              |
| --------------------------- | ---------------------------- | ------------------------------------------------- |
| 通用结构                    | 所有事件共用的外层结构       | [通用结构](#通用结构)                             |
| 错误                        | 失败事件共用的错误表结构     | [错误](#错误)                                     |
| `action` 事件               | 游戏动作触发事件             | [`action` 事件](#action-事件)                     |
| `key` 事件                  | 原始物理按键状态变化事件     | [`key` 事件](#key-事件)                           |
| `input` 事件（终端输入）    | 终端提交的文本输入事件       | [`input` 事件（终端输入）](#input-事件终端输入)   |
| `mouse` 事件                | 鼠标按键、移动与滚轮事件     | [`mouse` 事件](#mouse-事件)                       |
| `resize` 事件               | Base 画布尺寸变化事件        | [`resize` 事件](#resize-事件)                     |
| `focus` 事件                | 终端窗口焦点变化事件         | [`focus` 事件](#focus-事件)                       |
| `overlay_started` 事件      | 覆盖屏开始接管交互事件       | [`overlay_started` 事件](#overlay_started-事件)   |
| `overlay_stopped` 事件      | 覆盖屏结束接管交互事件       | [`overlay_stopped` 事件](#overlay_stopped-事件)   |
| `timer` 事件                | 计时器触发与结束事件         | [`timer` 事件](#timer-事件)                       |
| `file` 事件                 | 异步文件操作结果事件         | [`file` 事件](#file-事件)                         |
| `i18n` 事件                 | 国际化语言加载结果事件       | [`i18n` 事件](#i18n-事件)                         |
| `image` 事件                | 异步图片转换结果事件         | [`image` 事件](#image-事件)                       |
| `hitbox` 事件               | 点击区域组件交互事件         | [`hitbox` 事件](#hitbox-事件)                     |
| `link` 事件                 | 链接组件点击事件             | [`link` 事件](#link-事件)                         |
| `markdown` 事件             | Markdown 组件点击与滚动事件  | [`markdown` 事件](#markdown-事件)                 |
| `input` 事件（输入框组件）  | 输入框组件焦点与编辑事件     | [`input` 事件（输入框组件）](#input-事件输入框组件) |
| `scrollbox` 事件            | 滚动框组件滚动偏移变化事件   | [`scrollbox` 事件](#scrollbox-事件)               |

---

## 通用结构

所有传递给 `HandleEvent` 的事件表都遵循同一套外层结构：

```lua
{
  type = ...,     -- string（事件类型）
  sequence = ..., -- integer（全局单调递增的事件序号）
  frame = ...,    -- integer（事件入队时的程序帧号）
  data = ...,     -- table（事件载荷，无额外数据时为空表）
}
```

| 字段       | 类型    | 说明                             |
| ---------- | ------- | -------------------------------- |
| `type`     | string  | 事件类型，用于判断 `data` 的结构 |
| `sequence` | integer | 程序运行期间单调递增的事件序号   |
| `frame`    | integer | 事件进入事件队列时的程序帧号     |
| `data`     | table   | 事件数据表，无额外字段时为空表   |

### 额外说明

- 在文档后续的具体事件说明中，`sequence` 与 `frame` 字段将省略简写，但在实际使用中仍然包含。

---

## `error` 事件

带有 `error` 字段的事件（当前为 `file` 与 `image` 事件在 `ok == false` 时）共用统一的错误表结构。错误说明经过净化处理，不会包含绝对路径、系统调用栈或敏感信息。

```lua
{
  code = ...,    -- string（稳定错误码）
  message = ..., -- string（经过净化的通用错误说明）
}
```

**`error` 字段表：**

| 字段      | 类型   | 限定值                                                                                                                | 说明                   |
| --------- | ------ | --------------------------------------------------------------------------------------------------------------------- | ---------------------- |
| `code`    | string | `"not_found"` \| `"permission_denied"` \| `"invalid_utf8"` \| `"too_large"` \| `"cancelled"` \| `"timeout"` \| `"io"` \| `"internal"` | 稳定错误码             |
| `message` | string | -                                                                                                                     | 经过净化的通用错误说明 |

### 限定值含义

**code**

| 值                    | 类型   | 说明                                       |
| --------------------- | ------ | ------------------------------------------ |
| `"not_found"`         | string | 目标资源不存在                             |
| `"permission_denied"` | string | 权限不足或访问被拒绝                       |
| `"invalid_utf8"`      | string | 内容无法按目标文本编码解码或包含非法字符   |
| `"too_large"`         | string | 目标资源超过允许的体积上限                 |
| `"cancelled"`         | string | 请求已被取消                               |
| `"timeout"`           | string | 请求超时                                   |
| `"io"`                | string | 通用输入输出操作失败                       |
| `"internal"`          | string | 程序内部处理失败                           |

---

## `action` 事件

### 触发条件

当玩家按下、持续按住或释放按键且命中动作注册表时触发。默认开启接收，可通过 `keyboard.disable_action_event()` 关闭、`keyboard.enable_action_event()` 开启。覆盖屏接管或终端失焦期间不发送新动作；已处于按下状态的动作在开启收尾释放事件时会补发一次 `"released"`。

### 接收会话

- 游戏会话

### 结构

```lua
{
  type = "action",
  data = {
    action = ..., -- string（命中动作的 ID）
    state = ...,  -- string（按键状态）
  }
}
```

**`data` 字段表：**

| 字段     | 类型   | 限定值                                  | 说明          |
| -------- | ------ | --------------------------------------- | ------------- |
| `action` | string | -                                       | 命中动作的 ID |
| `state`  | string | `"pressed"` \| `"held"` \| `"released"` | 按键状态      |

### 限定值含义

**state**

| 值           | 类型   | 说明                                       |
| ------------ | ------ | ------------------------------------------ |
| `"pressed"`  | string | 按键按下                                   |
| `"held"`     | string | 按键持续按下（按下后下一帧发送一次，不逐帧重复） |
| `"released"` | string | 按键释放                                   |

### 示例

```lua
function HandleEvent(event)
  if event.type == "action" then
    debug.print(table.pretty(event))
  end
end
```

输出：

> X 为占位符

```lua
{
  type = "action",
  frame = X,
  sequence = X,
  data =
  {
    action = "jump",
    state = "pressed",
  },
}

{
  type = "action",
  frame = X,
  sequence = X,
  data =
  {
    action = "jump",
    state = "held",
  },
}

{
  type = "action",
  frame = X,
  sequence = X,
  data =
  {
    action = "jump",
    state = "released",
  },
}
```

---

## `key` 事件

### 触发条件

当玩家按下、持续按住或释放物理按键时触发。默认关闭，需调用 `keyboard.enable_key_event()` 开启接收，可通过 `keyboard.disable_key_event()` 关闭。同一次按键变化会先发送 `key` 事件，再发送对应的 `action` 事件。覆盖屏接管或终端失焦期间不发送新按键；已处于按下状态的按键在开启收尾释放事件时会补发一次 `"released"`。

### 接收会话

- 游戏会话

### 结构

```lua
{
  type = "key",
  data = {
    key = ...,   -- string（规范化物理按键名称）
    state = ..., -- string（按键状态）
  }
}
```

**`data` 字段表：**

| 字段    | 类型   | 限定值                                  | 说明                 |
| ------- | ------ | --------------------------------------- | -------------------- |
| `key`   | string | -                                       | 规范化物理按键名称   |
| `state` | string | `"pressed"` \| `"held"` \| `"released"` | 按键状态             |

### 限定值含义

**state**

| 值           | 类型   | 说明                                       |
| ------------ | ------ | ------------------------------------------ |
| `"pressed"`  | string | 按键按下                                   |
| `"held"`     | string | 按键持续按下（按下后下一帧发送一次，不逐帧重复） |
| `"released"` | string | 按键释放                                   |

### 示例

```lua
function Init(ctx)
  keyboard.enable_key_event()
end

function HandleEvent(event)
  if event.type == "key" then
    debug.print(table.pretty(event))
  end
end
```

输出：

> X 为占位符

```lua
{
  type = "key",
  frame = X,
  sequence = X,
  data =
  {
    key = "space",
    state = "pressed",
  },
}

{
  type = "key",
  frame = X,
  sequence = X,
  data =
  {
    key = "space",
    state = "held",
  },
}

{
  type = "key",
  frame = X,
  sequence = X,
  data =
  {
    key = "space",
    state = "released",
  },
}
```

---

## `input` 事件（终端输入）

### 触发条件

当玩家通过键盘或输入法向终端提交文本（含普通字符与粘贴内容，不含未提交的输入法候选词）时触发。默认关闭，需调用 `ime.enable_input_event()` 开启接收，可通过 `ime.disable_input_event()` 关闭。终端失焦、覆盖屏接管或输入框组件聚焦时不会发送。

> 该事件与输入框组件事件共用 `type = "input"`，可通过 `event.data.id == nil` 区分终端输入事件。

### 接收会话

- 游戏会话

### 结构

```lua
{
  type = "input",
  data = {
    text = ..., -- string（终端提交的文本内容）
  }
}
```

**`data` 字段表：**

| 字段   | 类型   | 限定值 | 说明               |
| ------ | ------ | ------ | ------------------ |
| `text` | string | -      | 终端提交的文本内容 |

### 示例

```lua
function Init(ctx)
  ime.enable_input_event()
end

function HandleEvent(event)
  if event.type == "input" and event.data.id == nil then
    debug.print(table.pretty(event))
  end
end
```

输出：

> X 为占位符

```lua
{
  type = "input",
  frame = X,
  sequence = X,
  data =
  {
    text = "你好",
  },
}
```

---

## `mouse` 事件

### 触发条件

当玩家在终端窗口内按下、释放、移动、拖动、持续按住鼠标键或滚动鼠标滚轮时触发。覆盖屏接管交互期间不发送。尚未处理的 `"moved"` 或 `"held"` 事件中，相同 `kind` 与 `button` 的事件仅保留最新坐标；按键、拖动与滚轮事件不会合并。

### 接收会话

- 游戏会话

### 结构

```lua
{
  type = "mouse",
  data = {
    kind = ...,   -- string（鼠标事件类型）
    button = ..., -- string / nil（鼠标按键名称）
    scroll = ..., -- string / nil（鼠标滚轮滚动方向）
    x = ...,      -- integer（指针相对 Base 画布左上角的水平坐标）
    y = ...,      -- integer（指针相对 Base 画布左上角的垂直坐标）
  }
}
```

**`data` 字段表：**

| 字段     | 类型         | 限定值                                                                       | 说明                                               |
| -------- | ------------ | ---------------------------------------------------------------------------- | -------------------------------------------------- |
| `kind`   | string       | `"pressed"` \| `"released"` \| `"moved"` \| `"dragged"` \| `"held"` \| `"scrolled"` | 鼠标事件类型                                       |
| `button` | string / nil | `"left"` \| `"middle"` \| `"right"`                                          | 鼠标按键名称，涉及按键操作时出现，其余情况为 `nil` |
| `scroll` | string / nil | `"up"` \| `"down"` \| `"left"` \| `"right"`                                  | 滚轮滚动方向，仅 `"scrolled"` 时出现，其余为 `nil` |
| `x`      | integer      | -                                                                            | 指针相对 Base 画布左上角的水平坐标（从 `0` 开始）  |
| `y`      | integer      | -                                                                            | 指针相对 Base 画布左上角的垂直坐标（从 `0` 开始）  |

### 限定值含义

**kind**

| 值           | 类型   | 说明             |
| ------------ | ------ | ---------------- |
| `"pressed"`  | string | 按下鼠标键       |
| `"released"` | string | 释放鼠标键       |
| `"moved"`    | string | 移动鼠标         |
| `"dragged"`  | string | 按住鼠标键并拖动 |
| `"held"`     | string | 持续按住鼠标键   |
| `"scrolled"` | string | 滚动鼠标滚轮     |

**button**

| 值         | 类型   | 说明     |
| ---------- | ------ | -------- |
| `"left"`   | string | 鼠标左键 |
| `"middle"` | string | 鼠标中键 |
| `"right"`  | string | 鼠标右键 |

**scroll**

| 值        | 类型   | 说明     |
| --------- | ------ | -------- |
| `"up"`    | string | 向上滚动 |
| `"down"`  | string | 向下滚动 |
| `"left"`  | string | 向左滚动 |
| `"right"` | string | 向右滚动 |

### 示例

```lua
function HandleEvent(event)
  if event.type == "mouse" then
    debug.print(table.pretty(event))
  end
end
```

输出：

> X 为占位符

```lua
{
  type = "mouse",
  frame = X,
  sequence = X,
  data =
  {
    kind = "pressed",
    button = "left",
    x = 12,
    y = 4,
  },
}

{
  type = "mouse",
  frame = X,
  sequence = X,
  data =
  {
    kind = "scrolled",
    scroll = "down",
    x = 12,
    y = 4,
  },
}
```

---

## `resize` 事件

### 触发条件

当终端尺寸变化并引起当前会话的 Base 画布尺寸更新时触发。覆盖屏接管交互期间仍会发送。尚未处理的多个 `resize` 事件仅保留最新尺寸。

### 接收会话

- 游戏会话
- 屏保会话

### 结构

```lua
{
  type = "resize",
  data = {
    width = ...,  -- integer（Base 画布宽度，单位：单元格）
    height = ..., -- integer（Base 画布高度，单位：单元格）
  }
}
```

**`data` 字段表：**

| 字段     | 类型    | 限定值 | 说明                                   |
| -------- | ------- | ------ | -------------------------------------- |
| `width`  | integer | -      | 当前会话的 Base 画布宽度（单位：单元格） |
| `height` | integer | -      | 当前会话的 Base 画布高度（单位：单元格） |

### 示例

```lua
function HandleEvent(event)
  if event.type == "resize" then
    debug.print(table.pretty(event))
  end
end
```

输出：

> X 为占位符

```lua
{
  type = "resize",
  frame = X,
  sequence = X,
  data =
  {
    width = 120,
    height = 40,
  },
}
```

---

## `focus` 事件

### 触发条件

当终端窗口获得或失去系统焦点时触发。覆盖屏接管交互期间仍会发送。失去焦点时，若开启了收尾释放事件，会先为已交付且尚未释放的 `action` 与 `key` 补发一次 `"released"`，再发送 `focus` 事件。

### 接收会话

- 游戏会话
- 屏保会话

### 结构

```lua
{
  type = "focus",
  data = {
    gained = ..., -- boolean（是否获得终端焦点）
  }
}
```

**`data` 字段表：**

| 字段     | 类型    | 限定值 | 说明                                       |
| -------- | ------- | ------ | ------------------------------------------ |
| `gained` | boolean | -      | `true` 表示获得终端焦点，`false` 表示失去焦点 |

### 示例

```lua
function HandleEvent(event)
  if event.type == "focus" then
    debug.print(table.pretty(event))
  end
end
```

输出：

> X 为占位符

```lua
{
  type = "focus",
  frame = X,
  sequence = X,
  data =
  {
    gained = false,
  },
}

{
  type = "focus",
  frame = X,
  sequence = X,
  data =
  {
    gained = true,
  },
}
```

---

## `overlay_started` 事件

### 触发条件

当覆盖屏栈从空变为非空（首个覆盖屏开始接管交互，如截屏模式、尺寸提醒或屏保启动）时触发。在已有覆盖屏之上叠加其他覆盖屏时不会重复发送。覆盖屏存在期间，游戏仍可更新并接收非交互事件，但不会接收键盘、鼠标或组件交互事件。

### 接收会话

- 游戏会话

### 结构

```lua
{
  type = "overlay_started",
  data = {}
}
```

**`data` 字段表：**

无，`data` 固定为空表 `{}`。

### 示例

```lua
function HandleEvent(event)
  if event.type == "overlay_started" then
    debug.print(table.pretty(event))
  end
end
```

输出：

> X 为占位符

```lua
{
  type = "overlay_started",
  frame = X,
  sequence = X,
  data = {},
}
```

---

## `overlay_stopped` 事件

### 触发条件

当覆盖屏栈从非空变为空（最后一个覆盖屏退出并归还交互控制权）时触发。若仅退出顶层覆盖屏而栈内仍存在其他覆盖屏，不会发送此事件。

### 接收会话

- 游戏会话

### 结构

```lua
{
  type = "overlay_stopped",
  data = {}
}
```

**`data` 字段表：**

无，`data` 固定为空表 `{}`。

### 示例

```lua
function HandleEvent(event)
  if event.type == "overlay_stopped" then
    debug.print(table.pretty(event))
  end
end
```

输出：

> X 为占位符

```lua
{
  type = "overlay_stopped",
  frame = X,
  sequence = X,
  data = {},
}
```

---

## `timer` 事件

### 触发条件

当通过 `timer.create` 创建并启动的计时器到达单次计时终点时触发。暂停、重置、重启、修改、删除或清空计时器会使尚未投递的旧事件失效。每次触发仅产生一条事件：非末次触发为 `"ticked"`，末次触发为 `"finished"`；无限循环计时器仅产生 `"ticked"`。

### 接收会话

- 游戏会话
- 屏保会话

### 结构

```lua
{
  type = "timer",
  data = {
    id = ...,             -- string（计时器 ID）
    timer_kind = ...,     -- string（计时器类型）
    kind = ...,           -- string（触发类型）
    executed_count = ..., -- integer（累计已触发次数，从 1 开始）
    tip = ...,            -- string（预留字段，当前固定为空字符串）
    callback = ...,       -- string（预留字段，当前固定为空字符串）
  }
}
```

**`data` 字段表：**

| 字段             | 类型    | 限定值                     | 说明                                             |
| ---------------- | ------- | -------------------------- | ------------------------------------------------ |
| `id`             | string  | -                          | 计时器 ID，与 `timer.create` 返回值一致          |
| `timer_kind`     | string  | `"timer"`                  | 计时器类型                                       |
| `kind`           | string  | `"ticked"` \| `"finished"` | 触发类型                                         |
| `executed_count` | integer | -                          | 累计已触发次数，从 `1` 开始                      |
| `tip`            | string  | -                          | 预留字段，当前固定为空字符串 `""`                |
| `callback`       | string  | -                          | 预留字段，当前固定为空字符串 `""`                |

### 限定值含义

**timer_kind**

| 值        | 类型   | 说明             |
| --------- | ------ | ---------------- |
| `"timer"` | string | 常规计划计时器   |

**kind**

| 值           | 类型   | 说明                     |
| ------------ | ------ | ------------------------ |
| `"ticked"`   | string | 循环计时器的非末次触发   |
| `"finished"` | string | 计时器完成最后一次触发   |

### 示例

```lua
function Init(ctx)
  local id = timer.create(1, { loop = true, ["repeat"] = 2 })
  timer.start(id)
end

function HandleEvent(event)
  if event.type == "timer" then
    debug.print(table.pretty(event))
  end
end
```

输出：

> X 为占位符

```lua
{
  type = "timer",
  frame = X,
  sequence = X,
  data =
  {
    id = "timer_001",
    timer_kind = "timer",
    kind = "ticked",
    executed_count = 1,
    tip = "",
    callback = "",
  },
}

{
  type = "timer",
  frame = X,
  sequence = X,
  data =
  {
    id = "timer_001",
    timer_kind = "timer",
    kind = "finished",
    executed_count = 2,
    tip = "",
    callback = "",
  },
}
```

---

## `file` 事件

### 触发条件

当异步文件操作（`file.read`、`file.write`、`file.list_dir`、`file.create_dir`、`file.remove`）完成或失败时触发。同步方法 `file.exists` 直接返回布尔值，不产生事件。`file.read` 与 `file.write` 默认按文本模式执行，传入 `binary_mode = true` 时按二进制模式执行。每个请求仅产生一条终态事件。

### 接收会话

- 游戏会话
- 屏保会话（仅支持 `file.read`，即 `"read_text_completed"` 与 `"read_bytes_completed"`）

### 结构

```lua
{
  type = "file",
  data = {
    request_id = ..., -- string（会话内请求 ID）
    kind = ...,       -- string（文件操作类型）
    path = ...,       -- string（相对 assets/ 的虚拟相对路径）
    tip = ...,        -- string（预留字段，当前固定为空字符串）
    ok = ...,         -- boolean（操作是否成功）
    text = ...,       -- string / nil（读取文本成功时出现）
    bytes = ...,      -- string / nil（读取二进制成功时出现）
    entries = ...,    -- table / nil（枚举目录成功时出现）
    error = ...,      -- table / nil（操作失败时出现，见“错误”）
  }
}
```

**`data` 字段表：**

| 字段         | 类型         | 限定值                                                                                                                                                              | 说明                                                                                                                  |
| ------------ | ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| `request_id` | string       | -                                                                                                                                                                   | 当前会话内的请求 ID，与发起请求时的返回值一致                                                                         |
| `kind`       | string       | `"read_text_completed"` \| `"read_bytes_completed"` \| `"write_text_completed"` \| `"write_bytes_completed"` \| `"list_dir_completed"` \| `"create_dir_completed"` \| `"remove_completed"` | 文件操作类型                                                                                                          |
| `path`       | string       | -                                                                                                                                                                   | 相对 `assets/` 目录的规范化虚拟相对路径                                                                               |
| `tip`        | string       | -                                                                                                                                                                   | 预留字段，当前固定为空字符串 `""`                                                                                     |
| `ok`         | boolean      | -                                                                                                                                                                   | 操作是否成功完成                                                                                                      |
| `text`       | string / nil | -                                                                                                                                                                   | `kind == "read_text_completed"` 且 `ok == true` 时出现，解码后的文本内容（换行统一为 `\n`）                           |
| `bytes`      | string / nil | -                                                                                                                                                                   | `kind == "read_bytes_completed"` 且 `ok == true` 时出现，类型为 Lua 二进制字符串                                      |
| `entries`    | table / nil  | -                                                                                                                                                                   | `kind == "list_dir_completed"` 且 `ok == true` 时出现，为文件条目数组，每项为 `{ path = string, file_type = string }` |
| `error`      | table / nil  | -                                                                                                                                                                   | `ok == false` 时出现，结构见⌊[错误](#错误)⌉                                                                           |

> `entries` 仅包含文件条目，目录仅用于递归扫描而不作为条目返回。每个条目包含 `path`（相对路径，例如 `"src/main.lua"`）与 `file_type`（不含点号的扩展名，例如 `"lua"`）。
> `text`、`bytes`、`entries`、`error` 互斥；写入、创建目录和删除操作成功时除基本字段外仅包含 `ok = true`。

### 限定值含义

**kind**

| 值                        | 类型   | 说明             |
| ------------------------- | ------ | ---------------- |
| `"read_text_completed"`   | string | 文本读取完成     |
| `"read_bytes_completed"`  | string | 二进制读取完成   |
| `"write_text_completed"`  | string | 文本写入完成     |
| `"write_bytes_completed"` | string | 二进制写入完成   |
| `"list_dir_completed"`    | string | 目录文件枚举完成 |
| `"create_dir_completed"`  | string | 目录创建完成     |
| `"remove_completed"`      | string | 文件或目录删除完成 |

### 示例

```lua
function Init(ctx)
  file.read("config/state.txt")
end

function HandleEvent(event)
  if event.type == "file" then
    debug.print(table.pretty(event))
  end
end
```

输出：

> X 为占位符

```lua
{
  type = "file",
  frame = X,
  sequence = X,
  data =
  {
    request_id = "1",
    kind = "read_text_completed",
    path = "config/state.txt",
    tip = "",
    ok = true,
    text = "content",
  },
}

{
  type = "file",
  frame = X,
  sequence = X,
  data =
  {
    request_id = "2",
    kind = "read_text_completed",
    path = "config/missing.txt",
    tip = "",
    ok = false,
    error =
    {
      code = "not_found",
      message = "resource not found",
    },
  },
}
```

---

## `i18n` 事件

### 触发条件

当 `i18n.create` 或 `i18n.reload` 发起的异步语言加载完成或失败时触发。事件进入 `HandleEvent` 前，成功加载的语言数据已提交生效，可直接调用 `i18n.get_value` 查询；`reload` 失败时会保留上一次成功加载的数据。

### 接收会话

- 游戏会话
- 屏保会话

### 结构

```lua
{
  type = "i18n",
  data = {
    request_id = ...,             -- string（会话内请求 ID）
    kind = ...,                   -- string（语言加载事件类型）
    ok = ...,                     -- boolean（加载是否成功）
    message = ...,                -- string（经过净化的结果说明）
    warning = ...,                -- string / nil（缺少语言资源时的警告提示）
    language_code = ...,          -- string（本次请求的首选语言代码）
    callback_language_code = ..., -- string（本次请求的回退语言代码）
  }
}
```

**`data` 字段表：**

| 字段                     | 类型         | 限定值                       | 说明                                                                 |
| ------------------------ | ------------ | ---------------------------- | -------------------------------------------------------------------- |
| `request_id`             | string       | -                            | 当前会话内的请求 ID，与 `i18n.create` 或 `i18n.reload` 返回值一致    |
| `kind`                   | string       | `"created"` \| `"reloaded"`  | 语言加载事件类型                                                     |
| `ok`                     | boolean      | -                            | 本次语言加载是否成功（缺少语言目录或 JSON 时仍为 `true` 并附带警告） |
| `message`                | string       | `"i18n instance created"` \| `"i18n instance reloaded"` \| `"failed to create i18n instance"` \| `"failed to reload i18n instance"` | 经过净化的加载结果说明 |
| `warning`                | string / nil | -                            | 缺少首选语言或回退语言目录、JSON 时的提示；无警告时为 `nil`          |
| `language_code`          | string       | -                            | 请求指定的首选语言代码                                               |
| `callback_language_code` | string       | -                            | 请求指定的回退语言代码                                               |

### 限定值含义

**kind**

| 值           | 类型   | 说明                 |
| ------------ | ------ | -------------------- |
| `"created"`  | string | `i18n.create` 完成   |
| `"reloaded"` | string | `i18n.reload` 完成   |

**message**

| 值                                 | 类型   | 说明                     |
| ---------------------------------- | ------ | ------------------------ |
| `"i18n instance created"`          | string | 语言实例创建成功         |
| `"i18n instance reloaded"`         | string | 语言实例重载成功         |
| `"failed to create i18n instance"` | string | 语言实例创建失败         |
| `"failed to reload i18n instance"` | string | 语言实例重载失败         |

### 示例

```lua
function Init(ctx)
  i18n.create()
end

function HandleEvent(event)
  if event.type == "i18n" then
    debug.print(table.pretty(event))
  end
end
```

输出：

> X 为占位符

```lua
{
  type = "i18n",
  frame = X,
  sequence = X,
  data =
  {
    request_id = "1",
    kind = "created",
    ok = true,
    message = "i18n instance created",
    language_code = "zh_cn",
    callback_language_code = "en_us",
  },
}
```

---

## `image` 事件

### 触发条件

当 `image.load` 发起的异步图片转换完成或失败时触发。每个请求仅产生一条终态事件。

### 接收会话

- 游戏会话
- 屏保会话

### 结构

```lua
{
  type = "image",
  data = {
    request_id = ..., -- string（会话内请求 ID）
    kind = ...,       -- string（图片操作类型）
    ok = ...,         -- boolean（转换是否成功）
    output = ...,     -- string / nil（转换成功时出现的富文本结果）
    error = ...,      -- table / nil（转换失败时出现，见“错误”）
  }
}
```

**`data` 字段表：**

| 字段         | 类型         | 限定值                   | 说明                                                               |
| ------------ | ------------ | ------------------------ | ------------------------------------------------------------------ |
| `request_id` | string       | -                        | 当前会话内的请求 ID，与 `image.load` 返回值一致                    |
| `kind`       | string       | `"conversion_completed"` | 图片操作类型                                                       |
| `ok`         | boolean      | -                        | 图片转换是否成功                                                   |
| `output`     | string / nil | -                        | `ok == true` 时出现，可直接交给 `draw.text` 绘制的富文本字符串     |
| `error`      | table / nil  | -                        | `ok == false` 时出现，结构见⌊[错误](#错误)⌉                        |

### 限定值含义

**kind**

| 值                       | 类型   | 说明         |
| ------------------------ | ------ | ------------ |
| `"conversion_completed"` | string | 图片转换完成 |

### 示例

```lua
function Init(ctx)
  image.load("banner.png", { block_width = 40, block_height = 20 })
end

function HandleEvent(event)
  if event.type == "image" then
    debug.print(table.pretty(event))
  end
end
```

输出：

> X 为占位符

```lua
{
  type = "image",
  frame = X,
  sequence = X,
  data =
  {
    request_id = "1",
    kind = "conversion_completed",
    ok = true,
    output = "f%<bg:#000000><fg:#ffffff>▅",
  },
}
```

---

## `hitbox` 事件

### 触发条件

当玩家鼠标在已绘制的 `widget.hitbox` 点击区域内悬停进入、移动、离开、按下、释放、点击或拖动时触发。覆盖屏接管交互期间不发送。同一对象尚未处理的 `"hover_moved"` 事件仅保留最新坐标，拖动事件不会合并。

### 接收会话

- 游戏会话

### 结构

```lua
{
  type = "hitbox",
  data = {
    id = ...,         -- string（点击区域 ID）
    kind = ...,       -- string（点击区域事件类型）
    x = ...,          -- integer（相对所属画布原始坐标系的水平坐标）
    y = ...,          -- integer（相对所属画布原始坐标系的垂直坐标）
    relative_x = ..., -- integer（相对点击区域未裁剪左上角的水平坐标）
    relative_y = ..., -- integer（相对点击区域未裁剪左上角的垂直坐标）
    button = ...,     -- string / nil（鼠标按键名称）
    dx = ...,         -- integer / nil（拖动时的水平位移）
    dy = ...,         -- integer / nil（拖动时的垂直位移）
  }
}
```

**`data` 字段表：**

| 字段         | 类型          | 限定值                                                                                             | 说明                                                               |
| ------------ | ------------- | -------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| `id`         | string        | -                                                                                                  | 点击区域 ID，格式如 `"hitbox_001"`                                 |
| `kind`       | string        | `"hover_entered"` \| `"hover_moved"` \| `"hover_left"` \| `"pressed"` \| `"released"` \| `"clicked"` \| `"dragged"` | 点击区域事件类型                                                   |
| `x`          | integer       | -                                                                                                  | 事件相对目标画布（Base 或切片）原始坐标系的水平坐标                |
| `y`          | integer       | -                                                                                                  | 事件相对目标画布（Base 或切片）原始坐标系的垂直坐标                |
| `relative_x` | integer       | -                                                                                                  | 相对点击区域未裁剪左上角的水平坐标                                 |
| `relative_y` | integer       | -                                                                                                  | 相对点击区域未裁剪左上角的垂直坐标                                 |
| `button`     | string / nil  | `"left"` \| `"middle"` \| `"right"`                                                                | 仅在 `"pressed"`、`"released"`、`"clicked"`、`"dragged"` 时出现    |
| `dx`         | integer / nil | -                                                                                                  | 仅在 `"dragged"` 时出现，本次拖动的水平位移                        |
| `dy`         | integer / nil | -                                                                                                  | 仅在 `"dragged"` 时出现，本次拖动的垂直位移                        |

### 限定值含义

**kind**

| 值                | 类型   | 说明               |
| ----------------- | ------ | ------------------ |
| `"hover_entered"` | string | 鼠标进入点击区域   |
| `"hover_moved"`   | string | 鼠标在点击区域移动 |
| `"hover_left"`    | string | 鼠标离开点击区域   |
| `"pressed"`       | string | 在区域内按下鼠标键 |
| `"released"`      | string | 释放鼠标键         |
| `"clicked"`       | string | 完成一次区域点击   |
| `"dragged"`       | string | 在区域上拖动鼠标   |

**button**

| 值         | 类型   | 说明     |
| ---------- | ------ | -------- |
| `"left"`   | string | 鼠标左键 |
| `"middle"` | string | 鼠标中键 |
| `"right"`  | string | 鼠标右键 |

### 示例

```lua
function HandleEvent(event)
  if event.type == "hitbox" then
    debug.print(table.pretty(event))
  end
end
```

输出：

> X 为占位符

```lua
{
  type = "hitbox",
  frame = X,
  sequence = X,
  data =
  {
    id = "hitbox_001",
    kind = "dragged",
    x = 30,
    y = 12,
    relative_x = 5,
    relative_y = 4,
    button = "left",
    dx = 2,
    dy = -1,
  },
}
```

---

## `link` 事件

### 触发条件

当玩家鼠标点击已绘制的 `widget.link` 链接组件，或脚本调用 `widget.link.click` 模拟点击时触发。覆盖屏接管交互期间不发送，对象删除后会丢弃尚未投递的事件。

### 接收会话

- 游戏会话

### 结构

```lua
{
  type = "link",
  data = {
    id = ...,   -- string（链接组件 ID）
    kind = ..., -- string（链接事件类型）
    link = ..., -- string（被点击链接的原始目标文本）
  }
}
```

**`data` 字段表：**

| 字段   | 类型   | 限定值      | 说明                             |
| ------ | ------ | ----------- | -------------------------------- |
| `id`   | string | -           | 链接组件 ID，格式如 `"link_001"` |
| `kind` | string | `"clicked"` | 链接事件类型                     |
| `link` | string | -           | 被点击链接的原始目标文本         |

### 限定值含义

**kind**

| 值          | 类型   | 说明       |
| ----------- | ------ | ---------- |
| `"clicked"` | string | 链接被点击 |

### 示例

```lua
function HandleEvent(event)
  if event.type == "link" then
    debug.print(table.pretty(event))
  end
end
```

输出：

> X 为占位符

```lua
{
  type = "link",
  frame = X,
  sequence = X,
  data =
  {
    id = "link_001",
    kind = "clicked",
    link = "./manual.txt",
  },
}
```

---

## `markdown` 事件

### 触发条件

当玩家点击已绘制的 `widget.markdown` 文档中的有效链接，或通过鼠标滚轮、拖拽滚动条及 `widget.markdown.scroll` 改变文档滚动位置时触发。覆盖屏接管交互期间不发送。同一对象尚未处理的 `"scrolled"` 事件仅保留最新滚动偏移量。

### 接收会话

- 游戏会话

### 结构

```lua
{
  type = "markdown",
  data = {
    id = ...,                       -- string（Markdown 组件 ID）
    kind = ...,                     -- string（Markdown 事件类型）
    link = ...,                     -- string / nil（点击链接时出现，链接目标）
    text = ...,                     -- string / nil（点击链接时出现，链接显示文本）
    scroll_offset_horizontal = ..., -- integer / nil（滚动时出现，当前水平滚动偏移量）
    scroll_offset_vertical = ...,   -- integer / nil（滚动时出现，当前垂直滚动偏移量）
  }
}
```

**`data` 字段表：**

| 字段                       | 类型          | 限定值                      | 说明                                                 |
| -------------------------- | ------------- | --------------------------- | ---------------------------------------------------- |
| `id`                       | string        | -                           | Markdown 组件 ID，格式如 `"markdown_001"`            |
| `kind`                     | string        | `"clicked"` \| `"scrolled"` | Markdown 事件类型                                    |
| `link`                     | string / nil  | -                           | 仅在 `kind == "clicked"` 时出现，被点击链接的目标    |
| `text`                     | string / nil  | -                           | 仅在 `kind == "clicked"` 时出现，被点击链接的显示文本 |
| `scroll_offset_horizontal` | integer / nil | -                           | 仅在 `kind == "scrolled"` 时出现，当前水平滚动偏移量 |
| `scroll_offset_vertical`   | integer / nil | -                           | 仅在 `kind == "scrolled"` 时出现，当前垂直滚动偏移量 |

### 限定值含义

**kind**

| 值           | 类型   | 说明                 |
| ------------ | ------ | -------------------- |
| `"clicked"`  | string | 文档中的链接被点击   |
| `"scrolled"` | string | 文档滚动偏移量变化   |

### 示例

```lua
function HandleEvent(event)
  if event.type == "markdown" then
    debug.print(table.pretty(event))
  end
end
```

输出：

> X 为占位符

```lua
{
  type = "markdown",
  frame = X,
  sequence = X,
  data =
  {
    id = "markdown_001",
    kind = "clicked",
    link = "guide.md",
    text = "Guide",
  },
}

{
  type = "markdown",
  frame = X,
  sequence = X,
  data =
  {
    id = "markdown_001",
    kind = "scrolled",
    scroll_offset_horizontal = 0,
    scroll_offset_vertical = 12,
  },
}
```

---

## `input` 事件（输入框组件）

### 触发条件

当玩家与已绘制的 `widget.input` 输入框组件交互（点击组件内外请求聚焦或失焦、编辑文本、提交或取消），或脚本调用 `widget.input.focus` / `widget.input.blur` 改变焦点状态时触发。覆盖屏接管交互期间不发送。

> 该事件与终端输入事件共用 `type = "input"`，可通过 `event.data.id ~= nil` 区分输入框组件事件。

### 接收会话

- 游戏会话

### 结构

```lua
{
  type = "input",
  data = {
    id = ...,   -- string（输入框组件 ID）
    kind = ..., -- string（输入框事件类型）
    text = ..., -- string / nil（文本变更、提交或取消时出现的完整文本）
  }
}
```

**`data` 字段表：**

| 字段   | 类型         | 限定值                                                                                                                    | 说明                                                                      |
| ------ | ------------ | ------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| `id`   | string       | -                                                                                                                         | 输入框组件 ID，格式如 `"input_001"`                                       |
| `kind` | string       | `"focus_requested"` \| `"blur_requested"` \| `"focused"` \| `"blurred"` \| `"changed"` \| `"submitted"` \| `"cancelled"` | 输入框事件类型                                                            |
| `text` | string / nil | -                                                                                                                         | 仅在 `"changed"`、`"submitted"`、`"cancelled"` 时出现，为输入框当前完整文本 |

### 限定值含义

**kind**

| 值                  | 类型   | 说明                                                               |
| ------------------- | ------ | ------------------------------------------------------------------ |
| `"focus_requested"` | string | 鼠标点击输入框内部，通知脚本决定是否调用 `widget.input.focus`      |
| `"blur_requested"`  | string | 鼠标点击输入框外部，通知脚本决定是否调用 `widget.input.blur`       |
| `"focused"`         | string | 输入框已获得焦点                                                   |
| `"blurred"`         | string | 输入框已失去焦点                                                   |
| `"changed"`         | string | 输入框文本内容发生变化                                             |
| `"submitted"`       | string | 玩家提交输入（不会自动清空文本或失焦）                             |
| `"cancelled"`       | string | 玩家取消输入（不会自动清空文本或失焦）                             |

### 示例

```lua
function HandleEvent(event)
  if event.type == "input" and event.data.id ~= nil then
    debug.print(table.pretty(event))
  end
end
```

输出：

> X 为占位符

```lua
{
  type = "input",
  frame = X,
  sequence = X,
  data =
  {
    id = "input_001",
    kind = "focus_requested",
  },
}

{
  type = "input",
  frame = X,
  sequence = X,
  data =
  {
    id = "input_001",
    kind = "submitted",
    text = "PlayerOne",
  },
}
```

---

## `scrollbox` 事件

### 触发条件

当已绘制的 `widget.scrollbox` 滚动框组件因鼠标滚轮、拖拽滚动条或 `widget.scrollbox.scroll` 调用导致滚动偏移变化时触发。覆盖屏接管交互期间不发送。同一对象尚未处理的滚动事件仅保留最新滚动偏移量。

### 接收会话

- 游戏会话

### 结构

```lua
{
  type = "scrollbox",
  data = {
    id = ...,                       -- string（滚动框组件 ID）
    kind = ...,                     -- string（滚动框事件类型）
    scroll_offset_horizontal = ..., -- integer（当前水平滚动偏移量）
    scroll_offset_vertical = ...,   -- integer（当前垂直滚动偏移量）
  }
}
```

**`data` 字段表：**

| 字段                       | 类型    | 限定值       | 说明                                     |
| -------------------------- | ------- | ------------ | ---------------------------------------- |
| `id`                       | string  | -            | 滚动框组件 ID，格式如 `"scrollbox_001"`  |
| `kind`                     | string  | `"scrolled"` | 滚动框事件类型                           |
| `scroll_offset_horizontal` | integer | -            | 当前水平滚动偏移量                       |
| `scroll_offset_vertical`   | integer | -            | 当前垂直滚动偏移量                       |

### 限定值含义

**kind**

| 值           | 类型   | 说明               |
| ------------ | ------ | ------------------ |
| `"scrolled"` | string | 滚动框偏移量变化   |

### 示例

```lua
function HandleEvent(event)
  if event.type == "scrollbox" then
    debug.print(table.pretty(event))
  end
end
```

输出：

> X 为占位符

```lua
{
  type = "scrollbox",
  frame = X,
  sequence = X,
  data =
  {
    id = "scrollbox_001",
    kind = "scrolled",
    scroll_offset_horizontal = 5,
    scroll_offset_vertical = 20,
  },
}
```
