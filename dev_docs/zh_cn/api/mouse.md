# mouse 库

`mouse` 用于控制原生鼠标事件。

---

# 目录

## 方法

| 方法                  | 说明                 | 定位                                        |
| --------------------- | -------------------- | ------------------------------------------- |
| `set_mouse_event` | 设置是否接收原生鼠标事件     | [set_mouse_event](#set_mouse_event) |
| `get_mouse_event` | 获取是否开启接收原生鼠标事件 | [get_mouse_event](#get_mouse_event) |

---

# 方法

## `set_mouse_event`

设置是否接收原生鼠标事件。

### 限制

- 仅游戏脚本可用。

### 调用

```lua
mouse.set_mouse_event
```

### 参数

#### 必填参数

| 参数名    | 类型    | 说明                     |
| --------- | ------- | ------------------------ |
| `enabled` | boolean | 是否开启接收原生鼠标事件 |

### 返回值

返回一个值。

| 类型    | 说明         |
| ------- | ------------ |
| boolean | 设置是否成功 |

### 示例

```lua
local success = mouse.set_mouse_event(false)
debug.print(success)
```

**输出：**

```lua
true
```

### 额外说明

- 默认值为 `true`。从开启切换为 `false` 时，会丢弃尚未投递的旧 `mouse` 事件。
- 迁移说明：原 `mouse.enable_mouse_event()` / `mouse.disable_mouse_event()` 已统一替换为 `mouse.set_mouse_event(true)` / `mouse.set_mouse_event(false)`。

---

## `get_mouse_event`

获取是否开启接收原生鼠标事件。

### 限制

- 仅游戏脚本可用。

### 调用

```lua
mouse.get_mouse_event
```

### 返回值

返回一个值。

| 类型    | 说明                     |
| ------- | ------------------------ |
| boolean | 当前是否开启原生鼠标事件 |

### 示例

```lua
local enabled = mouse.get_mouse_event()
debug.print(enabled)
```

**输出：**

```lua
true
```

### 额外说明

- 只读查询，无副作用。
