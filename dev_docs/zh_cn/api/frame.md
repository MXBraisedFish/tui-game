# frame 库

`frame` 提供会话渲染帧率控制与实测帧率查询。

---

# 目录

## 方法

| 方法                      | 说明                                       | 定位                                              |
| ------------------------- | ------------------------------------------ | ------------------------------------------------- |
| `set_target_fps`          | 设置当前会话的期望渲染帧率上限             | [set_target_fps](#set_target_fps)                 |
| `reset_target_fps`        | 清除脚本自定义帧率并恢复继承模组包默认配置 | [reset_target_fps](#reset_target_fps)             |
| `get_target_fps`          | 获取当前会话的目标渲染帧率设置             | [get_target_fps](#get_target_fps)                 |
| `get_effective_fps_limit` | 获取当前会话实际生效的渲染帧率上限         | [get_effective_fps_limit](#get_effective_fps_limit) |
| `get_fps`                 | 获取当前会话的实测平滑渲染帧率             | [get_fps](#get_fps)                               |

---

# 方法

## `set_target_fps`

设置当前会话的期望渲染帧率上限。

### 调用

```lua
frame.set_target_fps
```

### 参数

#### 必填参数

| 参数名 | 类型                 | 说明             |
| ------ | -------------------- | ---------------- |
| `fps`  | integer / const-math | 目标渲染帧率上限 |

### 示例

```lua
function Init(ctx)
  frame.set_target_fps(30)
  debug.print(frame.get_target_fps())

  frame.set_target_fps(math.POSITIVE_INFINITE)
  debug.print(frame.get_target_fps())
end
```

**输出：**

```lua
```

### 额外说明

- `fps` 取值范围为 $[1, 240]$ 的整数，或 `math.POSITIVE_INFINITE`（不限制）。
- 不可在脚本加载阶段、`effect` 着色器回调、`SaveGame` 或 `SaveBest` 中调用。

---

## `reset_target_fps`

清除脚本自定义帧率并恢复继承模组包默认配置。

### 调用

```lua
frame.reset_target_fps
```

### 示例

```lua
function Init(ctx)
  frame.set_target_fps(30)
  debug.print(frame.get_target_fps())

  frame.reset_target_fps()
  debug.print(frame.get_target_fps())
end
```

**输出：**

```lua
```

### 额外说明

- 不可在脚本加载阶段、`effect` 着色器回调、`SaveGame` 或 `SaveBest` 中调用。

---

## `get_target_fps`

获取当前会话的目标渲染帧率设置。

### 调用

```lua
frame.get_target_fps
```

### 返回值

**已设置目标帧率时**，返回一个值。

| 类型                 | 说明         |
| -------------------- | ------------ |
| integer / const-math | 目标渲染帧率 |

**未设置目标帧率时**，返回一个值。

| 类型 | 说明       |
| ---- | ---------- |
| nil  | 无目标帧率 |

### 示例

```lua
function Init(ctx)
  debug.print(frame.get_target_fps())
  frame.set_target_fps(60)
  debug.print(frame.get_target_fps())
end
```

**输出：**

```lua
```

### 额外说明

- 返回值为 `math.POSITIVE_INFINITE` 时表示不限制。
- 不可在脚本加载阶段调用。

---

## `get_effective_fps_limit`

获取当前会话实际生效的渲染帧率上限。

### 调用

```lua
frame.get_effective_fps_limit
```

### 返回值

返回一个值。

| 类型                 | 说明             |
| -------------------- | ---------------- |
| integer / const-math | 实际渲染帧率上限 |

### 示例

```lua
function Init(ctx)
  frame.set_target_fps(120)
  debug.print(frame.get_effective_fps_limit())
end
```

**输出：**

```lua
```

### 额外说明

- 返回值为 `math.POSITIVE_INFINITE` 时表示不限制。
- 不可在脚本加载阶段调用。

---

## `get_fps`

获取当前会话的实测平滑渲染帧率。

### 调用

```lua
frame.get_fps
```

### 返回值

返回一个值。

| 类型  | 说明         |
| ----- | ------------ |
| float | 实测渲染帧率 |

### 示例

```lua
function Render()
  local fps = frame.get_fps()
  draw.text(0, 0, string.format("FPS: %.1f", fps))
end
```

**输出：**

```lua
```

### 额外说明

- 尚未完成 2 帧呈现或画面归属切换后返回 `0.0`。
- 不可在脚本加载阶段调用。
