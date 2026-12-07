# mouse 库

`mouse` 用于控制原生鼠标事件。

---

# 目录

## 方法

| 方法                  | 说明                 | 定位                                        |
| --------------------- | -------------------- | ------------------------------------------- |
| `enable_mouse_event`  | 启用接收原生鼠标事件 | [enable_mouse_event](#enable_mouse_event)   |
| `disable_mouse_event` | 关闭接收原生鼠标事件 | [disable_mouse_event](#disable_mouse_event) |

---

# 方法

## `enable_mouse_event`

启用接收原生鼠标事件。

### 限制

- 仅游戏脚本可用。

### 调用

```lua
mouse.enable_mouse_event
```

### 返回值

返回一个值。

| 类型    | 说明         |
| ------- | ------------ |
| boolean | 设置是否成功 |

### 示例

```lua
local success = mouse.enable_mouse_event()
debug.print(success)
```

**输出：**

```lua
true
```

---

## `disable_mouse_event`

关闭接收原生鼠标事件，并丢弃尚未投递的 `mouse` 事件。

### 限制

- 仅游戏脚本可用。

### 调用

```lua
mouse.disable_mouse_event
```

### 返回值

返回一个值。

| 类型    | 说明         |
| ------- | ------------ |
| boolean | 设置是否成功 |

### 示例

```lua
local success = mouse.disable_mouse_event()
debug.print(success)
```

**输出：**

```lua
true
```
