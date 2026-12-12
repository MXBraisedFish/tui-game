# 事件协议规范

## 前言

程序会将各类外部输入与异步结果转换为统一结构的事件表，传递给脚本的 `HandleEvent` 回调处理。本文档列出所有事件的结构与触发规则。

---

## 目录

| 章节                   | 说明            | 索引                                          |
| -------------------- | ------------- | ------------------------------------------- |
| 通用结构                 | 所有事件共用的外层结构   | [通用结构](#通用结构)                               |
| `error` 事件           | 异步任务失败事件      | [`error` 事件](#error-事件)                     |
| `action` 事件          | 游戏动作触发事件      | [`action` 事件](#action-事件)                   |
| `key` 事件             | 物理按键触发事件      | [`key` 事件](#key-事件)                         |
| `input` 事件           | 文本输入事件        | [`input` 事件](#input-事件)                     |
| `mouse` 事件           | 鼠标事件          | [`mouse` 事件](#mouse-事件)                     |
| `resize` 事件          | 画布尺寸变化事件      | [`resize` 事件](#resize-事件)                   |
| `focus` 事件           | 终端窗口焦点变化事件    | [`focus` 事件](#focus-事件)                     |
| `overlay_started` 事件 | 覆盖屏开始接管交互事件   | [`overlay_started` 事件](#overlay_started-事件) |
| `overlay_stopped` 事件 | 覆盖屏结束接管交互事件   | [`overlay_stopped` 事件](#overlay_stopped-事件) |
| `timer` 事件           | 计时器结束事件              | [`timer` 事件](#timer-事件)                     |
| `file` 事件            | 文件事件          | [`file` 事件](#file-事件)                       |
| `i18n` 事件            | 国际化语言事件       | [`i18n` 事件](#i18n-事件)                       |
| `image` 事件           | 图片事件          | [`image` 事件](#image-事件)                     |
| `hitbox` 事件          | 鼠标响应区域事件      | [`hitbox` 事件](#hitbox-事件)                   |
| `link` 事件            | 链接内容事件        | [`link` 事件](#link-事件)                       |
| `markdown` 事件        | Markdown 文档事件 | [`markdown` 事件](#markdown-事件)               |
| `widget_input` 事件    | 输入框事件         | [`widget_input` 事件](#widget_input-事件)       |
| `scrollbox` 事件       | 滚动框事件         | [`scrollbox` 事件](#scrollbox-事件)             |

## 链接

| 说明                            | 链接                                             |
| ------------------------------- | ------------------------------------------------ |
| 脚本的生命周期循环与回调函数    | [脚本的生命周期循环与回调函数](./LIFECYCLE.md)   |
| 物理按键与代码字符串对照表      | [物理按键与代码字符串对照表](./KEY.md)           |
| `lifecycle` 库 API 使用文档     | [lifecycle](../api/lifecycle.md)                 |
| `keyboard` 库 API 使用文档      | [keyboard](../api/keyboard.md)                   |
| `mouse` 库 API 使用文档         | [mouse](../api/mouse.md)                         |
| `ime` 库 API 使用文档           | [ime](../api/ime.md)                             |
| `timer` 库 API 使用文档         | [timer](../api/timer.md)                         |
| `file` 库 API 使用文档          | [file](../api/file.md)                           |
| `i18n` 库 API 使用文档          | [i18n](../api/i18n.md)                           |
| `image` 库 API 使用文档         | [image](../api/image.md)                         |
| `widget.hitbox` 库 API 使用文档 | [widget.hitbox](../api/widget/hitbox.md)         |
| `widget.link` 库 API 使用文档   | [widget.link](../api/widget/link.md)             |
| `widget.markdown` 库 API 使用文档 | [widget.markdown](../api/widget/markdown.md)   |
| `widget.input` 库 API 使用文档  | [widget.input](../api/widget/input.md)           |
| `widget.scrollbox` 库 API 使用文档 | [widget.scrollbox](../api/widget/scrollbox.md) |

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

### 触发条件

在异步任务进入后台处理失败后发送。

### 接收会话

- 游戏会话
- 屏保会话

### 结构

```lua
{
  type = "error",
  data = {
    code = ...,    -- integer（错误码）
    type = ...,    -- string（请求来源）
    id = ...,      -- string（事件请求 ID）
    message = ..., -- string（错误码说明）
  }
}
```

**`data` 字段表：**

| 字段        | 类型      | 限定值                                                                                    | 说明                                                          |
| --------- | ------- | -------------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| `code`    | integer | `403` \| `404` \| `408` \| `409` \| `413` \| `415` \| `422` \| `429` \| `499` \| `500` \| `503` | 错误码                                                         |
| `type`    | string  | `"file"` \| `"image"` \| `"i18n"`                                                      | 请求来源                                                        |
| `id`      | string  | -                                                                                      | 事件请求 ID，与提交时返回值一致，如 `"file_001"`、`"image_001"`、`"i18n_001"` |
| `message` | string  | 见下方 `code` 对应 `message`                                                                | 错误码说明                                                       |

### 限定值含义

**code**

| 值    | 类型    | 对应 `message`                                      | 说明               |
| ----- | ------- | --------------------------------------------------- | ------------------ |
| `403` | integer | `"permission denied"`                               | 权限或安全路径限制 |
| `404` | integer | `"resource not found"`                              | 目标资源不存在     |
| `408` | integer | `"request timed out"`                               | 操作超时           |
| `409` | integer | `"resource state conflict"`                         | 资源状态冲突       |
| `413` | integer | `"resource exceeds size or count limit"`            | 超出大小或数量限制 |
| `415` | integer | `"unsupported format or mode"`                      | 格式或模式不支持   |
| `422` | integer | `"resource content could not be decoded or parsed"` | 内容无法解码或解析 |
| `429` | integer | `"worker pool is busy"` | 工作线程等待超时，任务取消 |
| `499` | integer | `"request was cancelled"`                           | 操作被取消         |
| `500` | integer | `"internal operation failed"`                       | 内部状态异常       |
| `503` | integer | `"I/O operation failed"`                            | 底层 I/O 失败      |

**type**

| 值        | 类型   | 说明       |
| --------- | ------ | ---------- |
| `"file"`  | string | `file` 库  |
| `"image"` | string | `image` 库 |
| `"i18n"`  | string | `i18n` 库  |

### 示例

```lua
local request_id

function Init(ctx)
  request_id = file.read("config/state.txt")
end

function HandleEvent(event)
  if event.type == "error" and event.data.type == "file" and event.data.id == request_id then
    debug.print(table.pretty(event))
  end
end
```

输出：

> X 为占位符

```lua
{
  type = "error",
  frame = X,
  sequence = X,
  data =
  {
    code = 422,
    type = "file",
    id = "file_001",
    message = "resource content could not be decoded or parsed",
  },
}
```

---

## `action` 事件

### 触发条件

当玩家按下、持续按住或释放按键且命中动作注册表时发送，或在会话失去焦点后补发。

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

| 值           | 类型   | 说明         |
| ------------ | ------ | ------------ |
| `"pressed"`  | string | 按键按下     |
| `"held"`     | string | 按键持续按下 |
| `"released"` | string | 按键释放     |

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

当玩家按下、持续按住或释放物理按键时发送，或在会话失去焦点后补发。

### 接收会话

- 游戏会话

### 结构

```lua
{
  type = "key",
  data = {
    key = ...,   -- string（物理按键名称）
    state = ..., -- string（按键状态）
  }
}
```

**`data` 字段表：**

| 字段    | 类型   | 限定值                                  | 说明         |
| ------- | ------ | --------------------------------------- | ------------ |
| `key`   | string | -                                       | 物理按键名称 |
| `state` | string | `"pressed"` \| `"held"` \| `"released"` | 按键状态     |

### 限定值含义

**state**

| 值           | 类型   | 说明         |
| ------------ | ------ | ------------ |
| `"pressed"`  | string | 按键按下     |
| `"held"`     | string | 按键持续按下 |
| `"released"` | string | 按键释放     |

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

## `input` 事件

### 触发条件

当玩家通过键盘或输入法向终端提交文本时发送。

### 接收会话

- 游戏会话

### 结构

```lua
{
  type = "input",
  data = {
    text = ..., -- string（提交的文本内容）
  }
}
```

**`data` 字段表：**

| 字段   | 类型   | 限定值 | 说明               |
| ------ | ------ | ------ | ------------------ |
| `text` | string | -      | 提交的文本内容 |

### 示例

```lua
function Init(ctx)
  ime.enable_input_event()
end

function HandleEvent(event)
  if event.type == "input" then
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

当终端有焦点且玩家在画布可视范围内操作鼠标时触发。命中的图层切片从上到下各发送一次，遇到不允许穿透的图层切片时停止；若穿透到画布，画布也会发送一次。命中目标包含画布和通过 `slice` 创建的图层切片。游戏默认接收此事件，开关见文档⌊[mouse 库](../api/mouse.md)⌉。

### 接收会话

- 游戏会话

### 结构

```lua
{
  type = "mouse",
  data = {
    kind = ...,       -- string（鼠标事件类型）
    button = ...,     -- string / nil（鼠标按键名称）
    scroll = ...,     -- string / nil（鼠标滚轮滚动方向）
    x = ...,          -- integer（指针相对目标画布或图层切片左上角的水平坐标）
    y = ...,          -- integer（指针相对目标画布或图层切片左上角的垂直坐标）
    relative_x = ..., -- integer（指针相对画布左上角的水平坐标）
    relative_y = ..., -- integer（指针相对画布左上角的垂直坐标）
    slice_id = ...,   -- string（命中的目标 ID，画布为 "base"）
    dx = ...,         -- integer / nil（拖动时的水平位移）
    dy = ...,         -- integer / nil（拖动时的垂直位移）
  }
}
```

**`data` 字段表：**

| 字段           | 类型            | 限定值                                                                                 | 说明                   |
| ------------ | ------------- | ----------------------------------------------------------------------------------- | -------------------- |
| `kind`       | string        | `"pressed"` \| `"released"` \| `"moved"` \| `"dragged"` \| `"held"` \| `"scrolled"` | 鼠标事件类型               |
| `button`     | string / nil  | `"left"` \| `"middle"` \| `"right"`                                                 | 鼠标按键名称（仅按键操作包含）      |
| `scroll`     | string / nil  | `"up"` \| `"down"` \| `"left"` \| `"right"`                                         | 滚轮滚动方向（仅滚轮操作包含）      |
| `x`          | integer       | -                                                                                   | 指针相对目标画布或图层切片左上角的水平坐标 |
| `y`          | integer       | -                                                                                   | 指针相对目标画布或图层切片左上角的垂直坐标 |
| `relative_x` | integer       | -                                                                                   | 指针相对画布左上角的水平坐标               |
| `relative_y` | integer       | -                                                                                   | 指针相对画布左上角的垂直坐标               |
| `slice_id`   | string        | -                                                                                   | 命中的目标 ID（画布为 `"base"`）           |
| `dx`         | integer / nil | -                                                                                   | 拖动时的水平位移（仅拖动操作包含）    |
| `dy`         | integer / nil | -                                                                                   | 拖动时的垂直位移（仅拖动操作包含）    |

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
    relative_x = 12,
    relative_y = 4,
    slice_id = "base",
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
    relative_x = 12,
    relative_y = 4,
    slice_id = "base",
  },
}
```

---

## `resize` 事件

### 触发条件

当画布尺寸变化时发送。

### 接收会话

- 游戏会话
- 屏保会话

### 结构

```lua
{
  type = "resize",
  data = {
    width = ...,  -- integer（当前画布宽度）
    height = ..., -- integer（当前画布高度）
  }
}
```

**`data` 字段表：**

| 字段     | 类型    | 限定值 | 说明         |
| -------- | ------- | ------ | ------------ |
| `width`  | integer | -      | 当前画布宽度 |
| `height` | integer | -      | 当前画布高度 |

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

当终端窗口获得或失去系统焦点时触发。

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

| 字段     | 类型    | 限定值 | 说明                                          |
| -------- | ------- | ------ | --------------------------------------------- |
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

有覆盖屏开启时发送。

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

空表。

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

所有覆盖屏关闭后发送。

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

空表。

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

计时器倒计时结束后触发。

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
    executed_count = ..., -- integer（累计已触发次数）
  }
}
```

**`data` 字段表：**

| 字段               | 类型      | 限定值                        | 说明                  |
| ---------------- | ------- | -------------------------- | ------------------- |
| `id`             | string  | -                          | 计时器 ID              |
| `timer_kind`     | string  | `"timer"`                  | 计时器类型               |
| `kind`           | string  | `"ticked"` \| `"finished"` | 触发类型                |
| `executed_count` | integer | -                          | 累计已触发次数             |

### 限定值含义

**timer_kind**

| 值         | 类型     | 说明      |
| --------- | ------ | ------- |
| `"timer"` | string | 常规计划计时器 |

**kind**

| 值            | 类型     | 说明          |
| ------------ | ------ | ----------- |
| `"ticked"`   | string | 循环计时器的非末次触发 |
| `"finished"` | string | 计时器完成最后一次触发 |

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
  },
}
```

---

## `file` 事件

### 触发条件

当异步文件操作成功完成时发送。

### 接收会话

- 游戏会话
- 屏保会话

### 结构

```lua
{
  type = "file",
  data = {
    request_id = ..., -- string（事件请求 ID）
    kind = ...,       -- string（文件操作类型）
    path = ...,       -- string（相对 assets/ 的虚拟路径）
    text = ...,       -- string / nil（读取的文本内容）
    bytes = ...,      -- string / nil（读取的二进制数据）
    entries = ...,    -- table / nil（枚举目录表）
  }
}
```

**`data` 字段表：**

| 字段           | 类型           | 限定值                                                                                                                  | 说明                 |
| ------------ | ------------ | -------------------------------------------------------------------------------------------------------------------- | ------------------ |
| `request_id` | string       | -                                                                                                                    | 事件请求 ID            |
| `kind`       | string       | `"read_text"` \| `"read_bytes"` \| `"write_text"` \| `"write_bytes"` \| `"list_dir"` \| `"create_dir"` \| `"remove"` | 文件操作类型             |
| `path`       | string       | -                                                                                                                    | 相对 `assets/` 的虚拟路径   |
| `text`       | string / nil | -                                                                                                                    | 读取的文本内容（仅读取文本包含）   |
| `bytes`      | string / nil | -                                                                                                                    | 读取的二进制数据（仅读取二进制包含） |
| `entries`    | table / nil  | -                                                                                                                    | 枚举目录表（仅枚举目录包含）     |

### 限定值含义

**kind**

| 值              | 类型   | 说明               |
| --------------- | ------ | ------------------ |
| `"read_text"`   | string | 文本读取完成       |
| `"read_bytes"`  | string | 二进制读取完成     |
| `"write_text"`  | string | 文本写入完成       |
| `"write_bytes"` | string | 二进制写入完成     |
| `"list_dir"`    | string | 目录文件枚举完成   |
| `"create_dir"`  | string | 目录创建完成       |
| `"remove"`      | string | 文件或目录删除完成 |

### 表结构

**entries**

```lua
entries = {
  {
    path = "guide.txt", -- string（相对 assets/ 的虚拟路径）
    file_type = "txt"   -- string（扩展名）
  },
  ...
}
```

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
    request_id = "file_001",
    kind = "read_text",
    path = "config/state.txt",
    text = "content",
  },
}
```

---

## `i18n` 事件

### 触发条件

当异步 i18n 语言加载成功时发送。

### 接收会话

- 游戏会话
- 屏保会话

### 结构

```lua
{
  type = "i18n",
  data = {
    request_id = ...,             -- string（事件请求 ID）
    kind = ...,                   -- string（加载事件类型）
    language_code = ...,          -- string（首选语言代码）
    callback_language_code = ..., -- string（回退语言代码）
  }
}
```

**`data` 字段表：**

| 字段                       | 类型     | 限定值                         | 说明       |
| ------------------------ | ------ | --------------------------- | -------- |
| `request_id`             | string | -                           | 事件请求 ID |
| `kind`                   | string | `"created"` \| `"reloaded"` | 加载事件类型   |
| `language_code`          | string | -                           | 首选语言代码   |
| `callback_language_code` | string | -                           | 回退语言代码   |

### 限定值含义

**kind**

| 值           | 类型   | 说明               |
| ------------ | ------ | ------------------ |
| `"created"`  | string | `i18n.create` 完成 |
| `"reloaded"` | string | `i18n.reload` 完成 |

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
    request_id = "i18n_001",
    kind = "created",
    language_code = "zh_cn",
    callback_language_code = "en_us",
  },
}
```

---

## `image` 事件

### 触发条件

当异步图片转换成功完成时发送。

### 接收会话

- 游戏会话
- 屏保会话

### 结构

```lua
{
  type = "image",
  data = {
    request_id = ..., -- string（事件请求 ID）
    output = ...,     -- string（转换后的富文本结果）
  }
}
```

**`data` 字段表：**

| 字段           | 类型     | 限定值 | 说明        |
| ------------ | ------ | --- | --------- |
| `request_id` | string | -   | 事件请求 ID   |
| `output`     | string | -   | 转换后的富文本结果 |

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
    request_id = "image_001",
    output = X,
  },
}
```

---

## `hitbox` 事件

### 触发条件

当玩家在绘制的鼠标响应区域（`widget.hitbox`）内操作鼠标时触发。

### 接收会话

- 游戏会话

### 结构

```lua
{
  type = "hitbox",
  data = {
    id = ...,         -- string（鼠标响应区域 ID）
    kind = ...,       -- string（鼠标事件类型）
    x = ...,          -- integer（指针相对所属画布或图层切片左上角的水平坐标）
    y = ...,          -- integer（指针相对所属画布或图层切片左上角的垂直坐标）
    relative_x = ..., -- integer（指针相对鼠标响应区域左上角的水平坐标）
    relative_y = ..., -- integer（指针相对鼠标响应区域左上角的垂直坐标）
    button = ...,     -- string / nil（鼠标按键名称）
    scroll = ...,     -- string / nil（鼠标滚轮滚动方向）
    dx = ...,         -- integer / nil（拖动时的水平位移）
    dy = ...,         -- integer / nil（拖动时的垂直位移）
  }
}
```

**`data` 字段表：**

| 字段           | 类型            | 限定值                                                                                                                              | 说明                 |
| ------------ | ------------- | -------------------------------------------------------------------------------------------------------------------------------- | ------------------ |
| `id`         | string        | -                                                                                                                                | 鼠标响应区域 ID          |
| `kind`       | string        | `"hover_entered"` \| `"hover_moved"` \| `"hover_left"` \| `"pressed"` \| `"released"` \| `"held"` \| `"dragged"` \| `"scrolled"` | 鼠标事件类型             |
| `x`          | integer       | -                                                                                                                                | 指针相对所属画布或图层切片左上角的水平坐标 |
| `y`          | integer       | -                                                                                                                                | 指针相对所属画布或图层切片左上角的垂直坐标 |
| `relative_x` | integer       | -                                                                                                                                | 指针相对鼠标响应区域左上角的水平坐标 |
| `relative_y` | integer       | -                                                                                                                                | 指针相对鼠标响应区域左上角的垂直坐标 |
| `button`     | string / nil  | `"left"` \| `"middle"` \| `"right"`                                                                                              | 鼠标按键名称（仅按键操作包含）    |
| `scroll`     | string / nil  | `"up"` \| `"down"` \| `"left"` \| `"right"`                                                                                      | 鼠标滚轮滚动方向（仅滚动操作包含）  |
| `dx`         | integer / nil | -                                                                                                                                | 拖动时的水平位移（仅拖动操作包含）  |
| `dy`         | integer / nil | -                                                                                                                                | 拖动时的垂直位移（仅拖动操作包含）  |

### 限定值含义

**kind**

| 值                 | 类型     | 说明          |
| ----------------- | ------ | ----------- |
| `"hover_entered"` | string | 指针进入鼠标响应区域  |
| `"hover_moved"`   | string | 指针在鼠标响应区域移动 |
| `"hover_left"`    | string | 指针离开鼠标响应区域  |
| `"pressed"`       | string | 按下鼠标键       |
| `"released"`      | string | 释放鼠标键       |
| `"held"`          | string | 持续按住鼠标键     |
| `"dragged"`       | string | 按住鼠标键并拖动    |
| `"scrolled"`      | string | 滚动鼠标滚轮      |

**button**

| 值          | 类型     | 说明   |
| ---------- | ------ | ---- |
| `"left"`   | string | 鼠标左键 |
| `"middle"` | string | 鼠标中键 |
| `"right"`  | string | 鼠标右键 |

**scroll**

| 值         | 类型     | 说明   |
| --------- | ------ | ---- |
| `"up"`    | string | 向上滚动 |
| `"down"`  | string | 向下滚动 |
| `"left"`  | string | 向左滚动 |
| `"right"` | string | 向右滚动 |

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

点击链接内容时发送。

### 接收会话

- 游戏会话

### 结构

```lua
{
  type = "link",
  data = {
    id = ...,   -- string（链接内容 ID）
    kind = ..., -- string（链接内容事件类型）
    link = ..., -- string（链接内容的目标）
    text = ..., -- string（链接内容的展示文本）
  }
}
```

**`data` 字段表：**

| 字段     | 类型     | 限定值                                | 说明        |
| ------ | ------ | ---------------------------------- | --------- |
| `id`   | string | -                                  | 链接内容 ID   |
| `kind` | string | `"clicked"` \| `"simulated_click"` | 链接内容事件类型  |
| `link` | string | -                                  | 链接内容的目标   |
| `text` | string | -                                  | 链接内容的展示文本 |

### 限定值含义

**kind**

| 值                   | 类型     | 说明   |
| ------------------- | ------ | ---- |
| `"clicked"`         | string | 鼠标点击 |
| `"simulated_click"` | string | 模拟点击 |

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
    text = "菜单",
  },
}
```

---

## `markdown` 事件

### 触发条件

当玩家与 Markdown 文档交互时发送。

### 接收会话

- 游戏会话

### 结构

```lua
{
  type = "markdown",
  data = {
    id = ...,                       -- string（Markdown 文档 ID）
    kind = ...,                     -- string（Markdown 文档事件类型）
    link = ...,                     -- string / nil（链接内容的目标）
    text = ...,                     -- string / nil（链接内容的展示文本）
    scroll_offset_horizontal = ..., -- integer / nil（水平滚动偏移量）
    scroll_offset_vertical = ...,   -- integer / nil（垂直滚动偏移量）
  }
}
```

**`data` 字段表：**

| 字段                         | 类型            | 限定值                         | 说明                     |
| -------------------------- | ------------- | --------------------------- | ---------------------- |
| `id`                       | string        | -                           | Markdown 文档 ID         |
| `kind`                     | string        | `"clicked"` \| `"scrolled"` | Markdown 文档事件类型        |
| `link`                     | string / nil  | -                           | 链接内容的目标（仅在点击链接内容时包含）   |
| `text`                     | string / nil  | -                           | 链接内容的展示文本（仅在点击链接内容时包含） |
| `scroll_offset_horizontal` | integer / nil | -                           | 水平滚动偏移量（仅滚动操作包含）       |
| `scroll_offset_vertical`   | integer / nil | -                           | 垂直滚动偏移量（仅滚动操作包含）       |

### 限定值含义

**kind**

| 值            | 类型     | 说明        |
| ------------ | ------ | --------- |
| `"clicked"`  | string | 文档中的链接被点击 |
| `"scrolled"` | string | 文档滚动偏移量变化 |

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

## `widget_input` 事件

### 触发条件

当玩家与输入框交互时发送。

### 接收会话

- 游戏会话

### 结构

```lua
{
  type = "widget_input",
  data = {
    id = ...,   -- string（输入框 ID）
    kind = ..., -- string（输入框事件类型）
    text = ..., -- string（输入框当时的文本内容，空内容为 ""）
  }
}
```

**`data` 字段表：**

| 字段     | 类型     | 限定值                                                                                                                      | 说明       |
| ------ | ------ | ------------------------------------------------------------------------------------------------------------------------ | -------- |
| `id`   | string | -                                                                                                                        | 输入框 ID   |
| `kind` | string | `"focus_requested"` \| `"blur_requested"` \| `"focused"` \| `"blurred"` \| `"changed"` \| `"submitted"` \| `"cancelled"` | 输入框事件类型  |
| `text` | string | -                                                                                                                        | 输入框的文本内容 |

### 限定值含义

**kind**

| 值                   | 类型     | 说明          |
| ------------------- | ------ | ----------- |
| `"focus_requested"` | string | 鼠标点击输入框内部   |
| `"blur_requested"`  | string | 鼠标点击输入框外部   |
| `"focused"`         | string | 输入框已获得焦点    |
| `"blurred"`         | string | 输入框已失去焦点    |
| `"changed"`         | string | 输入框文本内容发生变化 |
| `"submitted"`       | string | 玩家提交输入      |
| `"cancelled"`       | string | 玩家取消输入      |

### 示例

```lua
function HandleEvent(event)
  if event.type == "widget_input" then
    debug.print(table.pretty(event))
  end
end
```

输出：

> X 为占位符

```lua
{
  type = "widget_input",
  frame = X,
  sequence = X,
  data =
  {
    id = "input_001",
    kind = "focus_requested",
    text = "",
  },
}

{
  type = "widget_input",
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

当玩家与滚动框交互时发送。

### 接收会话

- 游戏会话

### 结构

```lua
{
  type = "scrollbox",
  data = {
    id = ...,                       -- string（滚动框 ID）
    scroll_offset_horizontal = ..., -- integer（水平滚动偏移量）
    scroll_offset_vertical = ...,   -- integer（垂直滚动偏移量）
  }
}
```

**`data` 字段表：**

| 字段                         | 类型      | 限定值          | 说明      |
| -------------------------- | ------- | ------------ | ------- |
| `id`                       | string  | -            | 滚动框 ID  |
| `scroll_offset_horizontal` | integer | -            | 水平滚动偏移量 |
| `scroll_offset_vertical`   | integer | -            | 垂直滚动偏移量 |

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
    scroll_offset_horizontal = 5,
    scroll_offset_vertical = 20,
  },
}
```
