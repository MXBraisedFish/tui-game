# events 库

`events` 提供对当前游戏输入动作队列的控制。

---

# 目录

## 方法

| 方法                    | 说明                                       | 定位                                            |
| ----------------------- | ------------------------------------------ | ----------------------------------------------- |
| `skip_actions`             | 将本帧剩余等待处理的输入动作留到后续帧处理 | [skip_actions](#skip_actions)                           |
| `clear_actions`            | 清除当前等待处理的输入动作                 | [clear_actions](#clear_actions)                         |
| `set_focus_release_events` | 设置游戏失焦时的释放事件补发开关           | [set_focus_release_events](#set_focus_release_events)   |
| `get_focus_release_events` | 获取游戏失焦时的释放事件补发开关状态       | [get_focus_release_events](#get_focus_release_events)   |

---

# 方法

## `skip_actions`

将本帧剩余等待处理的输入动作留到后续帧处理。

### 限制

- 仅游戏脚本可用。
- 需开启调试模式。

### 调用

```lua
events.skip_actions
```

### 示例

```lua
events.skip_actions()
```

### 额外说明

- 仅跳过玩家输入的 `action` 事件。

---

## `clear_actions`

清除当前等待处理的输入动作。

### 限制

- 仅游戏脚本可用。
- 需开启调试模式。

### 调用

```lua
events.clear_actions
```

### 示例

```lua
events.clear_actions()
```

### 额外说明

- 仅清除玩家输入的 `action` 事件。

---

## `set_focus_release_events`

设置游戏失焦时的释放事件补发开关。

### 限制

- 仅游戏脚本可用。

### 调用

```lua
events.set_focus_release_events
```

### 参数

#### 必填参数

| 参数名    | 类型    | 说明                             |
| --------- | ------- | -------------------------------- |
| `enabled` | boolean | 是否启用失焦时的释放事件自动补发 |

### 返回值

返回一个值。

| 类型    | 说明         |
| ------- | ------------ |
| boolean | 设置是否成功 |

### 示例

```lua
local success = events.set_focus_release_events(false)
debug.print(success)
```

**输出：**

```lua
true
```

### 额外说明

- 默认值为 `true`。设为 `false` 后，窗口失焦或覆盖屏接管时仅清空当前按住状态，不再补发 `released` 事件。
- 迁移说明：原 `events.enable_focus_release_events()` / `events.disable_focus_release_events()` 已统一替换为 `events.set_focus_release_events(true)` / `events.set_focus_release_events(false)`。

---

## `get_focus_release_events`

获取游戏失焦时的释放事件补发开关状态。

### 限制

- 仅游戏脚本可用。

### 调用

```lua
events.get_focus_release_events
```

### 返回值

返回一个值。

| 类型    | 说明                             |
| ------- | -------------------------------- |
| boolean | 当前是否启用失焦时的释放事件补发 |

### 示例

```lua
local enabled = events.get_focus_release_events()
debug.print(enabled)
```

**输出：**

```lua
true
```

### 额外说明

- 只读查询，无副作用。
