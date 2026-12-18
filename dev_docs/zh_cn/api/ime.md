# ime 库

`ime` 用于控制输入法。

---

# 目录

## 方法

| 方法                  | 说明                 | 定位                                        |
| --------------------- | -------------------- | ------------------------------------------- |
| `lock`            | 锁定输入法                   | [lock](#lock)                       |
| `unlock`          | 解锁输入法                   | [unlock](#unlock)                   |
| `set_input_event` | 设置是否接收文字输入事件     | [set_input_event](#set_input_event) |
| `get_input_event` | 获取是否开启接收文字输入事件 | [get_input_event](#get_input_event) |
| `write_clipboard` | 将文字写入剪贴板             | [write_clipboard](#write_clipboard) |

---

# 方法

## `lock`

锁定输入法。

### 限制

- 仅游戏脚本可用。

### 调用

```lua
ime.lock
```

### 返回值

返回一个值。

| 类型    | 说明         |
| ------- | ------------ |
| boolean | 锁定是否成功 |

### 示例

```lua
local success = ime.lock()
debug.print(success)
```

**输出：**

```lua
true
```

---

## `unlock`

解锁输入法。

### 限制

- 仅游戏脚本可用。

### 调用

```lua
ime.unlock
```

### 参数

#### 选填参数

| 参数名    | 类型    | 默认值 | 说明                   |
| --------- | ------- | ------ | ---------------------- |
| `restore_ime` | boolean | `true` | 是否恢复锁定前的输入法 |

### 返回值

返回一个值。

| 类型    | 说明         |
| ------- | ------------ |
| boolean | 解锁是否成功 |

### 示例

```lua
local success = ime.unlock({ restore_ime = true })
debug.print(success)
```

**输出：**

```lua
true
```

---

## `set_input_event`

设置是否接收终端提交的文字。

### 限制

- 仅游戏脚本可用。

### 调用

```lua
ime.set_input_event
```

### 参数

#### 必填参数

| 参数名    | 类型    | 说明                     |
| --------- | ------- | ------------------------ |
| `enabled` | boolean | 是否开启接收文字输入事件 |

### 返回值

返回一个值。

| 类型    | 说明         |
| ------- | ------------ |
| boolean | 设置是否成功 |

### 示例

```lua
local success = ime.set_input_event(true)
debug.print(success)
```

**输出：**

```lua
true
```

### 额外说明

- 默认值为 `false`。从开启切换为 `false` 时，会丢弃尚未投递的旧 `input` 事件。
- 迁移说明：原 `ime.enable_input_event()` / `ime.disable_input_event()` 已统一替换为 `ime.set_input_event(true)` / `ime.set_input_event(false)`。

---

## `get_input_event`

获取是否开启接收终端提交的文字。

### 限制

- 仅游戏脚本可用。

### 调用

```lua
ime.get_input_event
```

### 返回值

返回一个值。

| 类型    | 说明                     |
| ------- | ------------------------ |
| boolean | 当前是否开启文字输入事件 |

### 示例

```lua
local enabled = ime.get_input_event()
debug.print(enabled)
```

**输出：**

```lua
false
```

### 额外说明

- 只读查询，无副作用。

---

## `write_clipboard`

将文字写入系统剪贴板。

### 限制

- 仅游戏脚本可用。

### 调用

```lua
ime.write_clipboard
```

### 参数

#### 必填参数

| 参数名 | 类型   | 说明             |
| ------ | ------ | ---------------- |
| `text` | string | 写入剪贴板的文字 |

### 返回值

返回一个值。

| 类型    | 说明         |
| ------- | ------------ |
| boolean | 写入是否成功 |

### 示例

```lua
local success = ime.write_clipboard("Hello Tui Game")
debug.print(success)
```

**输出：**

```lua
true
```
