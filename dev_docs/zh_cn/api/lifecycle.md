# lifecycle 库

`lifecycle` 用于脚本的生命周期。

---

# 目录

## 方法

| 方法          | 说明             | 定位                        |
| ------------- | ---------------- | --------------------------- |
| `Init`        | 初始化游戏或屏保 | [Init](#init)               |
| `HandleEvent` | 事件处理         | [HandleEvent](#handleevent) |
| `Update`      | 物理帧更新       | [Update](#update)           |
| `UpdateFrame` | 帧更新           | [UpdateFrame](#updateframe) |
| `Render`      | 绘制当前画面     | [Render](#render)           |
| `SaveGame`    | 保存游戏数据     | [SaveGame](#savegame)       |
| `SaveBest`    | 保存最佳记录数据 | [SaveBest](#savebest)       |

---

# 方法

## `Init`

初始化游戏或屏保。

### 声明

```lua
function Init(ctx)
end
```

### 回调参数

| 参数名 | 类型  | 说明       |
| ------ | ----- | ---------- |
| `ctx`  | table | 初始化信息 |

### 返回值

无。

### 示例

```lua
function Init(ctx)
  -- 初始化逻辑
end
```

### 额外说明

- 使用细节见文档⌊[脚本的生命周期循环与回调函数](../format/LIFECYCLE.md)⌉。

---

## `HandleEvent`

事件处理。

### 声明

```lua
function HandleEvent(event)
end
```

### 回调参数

| 参数名  | 类型  | 说明           |
| ------- | ----- | -------------- |
| `event` | table | 本次收到的事件 |

### 返回值

无。

### 示例

```lua
function HandleEvent(event)
  -- 事件处理逻辑
end
```

### 额外说明

- 使用细节见文档⌊[脚本的生命周期循环与回调函数](../format/LIFECYCLE.md)⌉。

---

## `Update`

物理帧更新。

### 声明

```lua
function Update(dt)
end
```

### 回调参数

| 参数名 | 类型   | 说明                     |
| ------ | ------ | ------------------------ |
| `dt`   | number | 固定更新的时间间隔（秒） |

### 返回值

无。

### 示例

```lua
function Update(dt)
  -- 物理帧更新逻辑
end
```

### 额外说明

- 使用细节见文档⌊[脚本的生命周期循环与回调函数](../format/LIFECYCLE.md)⌉。

---

## `UpdateFrame`

帧更新。

### 声明

```lua
function UpdateFrame(dt, alpha)
end
```

### 回调参数

| 参数名  | 类型   | 说明                         |
| ------- | ------ | ---------------------------- |
| `dt`    | number | 本次画面更新的时间间隔（秒） |
| `alpha` | number | 当次位于物理帧更新之间的进度 |

### 返回值

无。

### 示例

```lua
function UpdateFrame(dt, alpha)
  -- 帧更新逻辑
end
```

### 额外说明

- 使用细节见文档⌊[脚本的生命周期循环与回调函数](../format/LIFECYCLE.md)⌉。

---

## `Render`

绘制当前画面。

### 声明

```lua
function Render()
end
```

### 回调参数

无。

### 返回值

无。

### 示例

```lua
function Render()
  -- 绘制逻辑
end
```

### 额外说明

- 使用细节见文档⌊[脚本的生命周期循环与回调函数](../format/LIFECYCLE.md)⌉。

---

## `SaveGame`

保存游戏数据。

### 限制

- 仅游戏脚本可用。

### 声明

```lua
function SaveGame()
end
```

### 回调参数

无。

### 返回值

| 类型 | 说明     |
| ---- | -------- |
| any  | 保存的游戏数据 |

### 示例

```lua
function SaveGame()
  -- 保存前的数据处理
  local coin = 10
  return coin
end
```

### 额外说明

- 使用细节见文档⌊[脚本的生命周期循环与回调函数](../format/LIFECYCLE.md)⌉。

---

## `SaveBest`

保存最佳记录数据。

### 限制

- 仅游戏脚本可用。

### 声明

```lua
function SaveBest()
end
```

### 回调参数

无。

### 返回值

| 类型  | 说明         |
| ----- | ------------ |
| table | 保存的最佳记录数据对象表 |

### 示例

```lua
function SaveBest()
  -- 保存前的数据处理
  local coin = 10
  return {
    best_string = { type = "i18n", key = "coin", callback = "f%Coin: {value:coin}" },
    value = { coin = tostring(coin) },
    coin = coin
  }
end
```

### 额外说明

- 使用细节见文档⌊[脚本的生命周期循环与回调函数](../format/LIFECYCLE.md)⌉。
