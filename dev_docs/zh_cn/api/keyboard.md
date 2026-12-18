# keyboard 库

`keyboard` 用于控制键盘动作事件。

---

# 目录

## 方法

| 方法                   | 说明                 | 定位                                          |
| ---------------------- | -------------------- | --------------------------------------------- |
| `set_action_event` | 设置是否接收动作事件         | [set_action_event](#set_action_event) |
| `get_action_event` | 获取是否开启接收动作事件     | [get_action_event](#get_action_event) |
| `set_key_event`    | 设置是否接收原始按键事件     | [set_key_event](#set_key_event)       |
| `get_key_event`    | 获取是否开启接收原始按键事件 | [get_key_event](#get_key_event)       |

---

# 方法

## `set_action_event`

设置是否接收动作事件。

### 限制

- 仅游戏脚本可用。

### 调用

```lua
keyboard.set_action_event
```

### 参数

#### 必填参数

| 参数名    | 类型    | 说明                 |
| --------- | ------- | -------------------- |
| `enabled` | boolean | 是否开启接收动作事件 |

### 返回值

返回一个值。

| 类型    | 说明         |
| ------- | ------------ |
| boolean | 设置是否成功 |

### 示例

```lua
local success = keyboard.set_action_event(false)
debug.print(success)
```

**输出：**

```lua
true
```

### 额外说明

- 默认值为 `true`。从开启切换为 `false` 时，会丢弃尚未投递的旧 `action` 事件，并为当前已按下的动作补发 `released` 事件；若当前回调命令队列已满则返回 `false` 且不修改状态。
- 迁移说明：原 `keyboard.enable_action_event()` / `keyboard.disable_action_event()` 已统一替换为 `keyboard.set_action_event(true)` / `keyboard.set_action_event(false)`。

---

## `get_action_event`

获取是否开启接收动作事件。

### 限制

- 仅游戏脚本可用。

### 调用

```lua
keyboard.get_action_event
```

### 返回值

返回一个值。

| 类型    | 说明                 |
| ------- | -------------------- |
| boolean | 当前是否开启动作事件 |

### 示例

```lua
local enabled = keyboard.get_action_event()
debug.print(enabled)
```

**输出：**

```lua
true
```

### 额外说明

- 只读查询，无副作用。

---

## `set_key_event`

设置是否接收原始按键事件。

### 限制

- 仅游戏脚本可用。

### 调用

```lua
keyboard.set_key_event
```

### 参数

#### 必填参数

| 参数名    | 类型    | 说明                     |
| --------- | ------- | ------------------------ |
| `enabled` | boolean | 是否开启接收原始按键事件 |

### 返回值

返回一个值。

| 类型    | 说明         |
| ------- | ------------ |
| boolean | 设置是否成功 |

### 示例

```lua
local success = keyboard.set_key_event(true)
debug.print(success)
```

**输出：**

```lua
true
```

### 额外说明

- 默认值为 `false`。从开启切换为 `false` 时，会丢弃尚未投递的旧 `key` 事件，并为当前已按下的按键补发 `released` 事件；若当前回调命令队列已满则返回 `false` 且不修改状态。
- 迁移说明：原 `keyboard.enable_key_event()` / `keyboard.disable_key_event()` 已统一替换为 `keyboard.set_key_event(true)` / `keyboard.set_key_event(false)`。

---

## `get_key_event`

获取是否开启接收原始按键事件。

### 限制

- 仅游戏脚本可用。

### 调用

```lua
keyboard.get_key_event
```

### 返回值

返回一个值。

| 类型    | 说明                     |
| ------- | ------------------------ |
| boolean | 当前是否开启原始按键事件 |

### 示例

```lua
local enabled = keyboard.get_key_event()
debug.print(enabled)
```

**输出：**

```lua
false
```

### 额外说明

- 只读查询，无副作用。
