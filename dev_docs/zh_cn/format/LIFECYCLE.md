# 脚本的生命周期循环与回调函数

## 前言

本文档列出脚本的生命周期运行流程，以及各回调函数的参数、返回值与调用时机。

---

## 目录

| 章节               | 说明                                     | 索引                                      |
| ------------------ | ---------------------------------------- | ----------------------------------------- |
| 脚本的生命周期循环 | 游戏脚本与屏保脚本的运行流程与回调必需性 | [脚本的生命周期循环](#脚本的生命周期循环) |
| `Init`             | 初始化脚本状态                           | [`Init`](#init)                           |
| `HandleEvent`      | 接收并处理程序投递给当前会话的各类事件   | [`HandleEvent`](#handleevent)             |
| `Update`           | 按固定步长更新确定性逻辑                 | [`Update`](#update)                       |
| `UpdateFrame`      | 按真实帧间隔与插值进度更新画面状态       | [`UpdateFrame`](#updateframe)             |
| `Render`           | 提交当前可见画面的绘制命令               | [`Render`](#render)                       |
| `SaveGame`         | 返回用于继续游戏槽位的存档数据           | [`SaveGame`](#savegame)                   |
| `SaveBest`         | 返回最佳记录数据与游戏列表展示文本       | [`SaveBest`](#savebest)                   |

## 链接

| 说明                             | 链接                                                        |
| -------------------------------- | ----------------------------------------------------------- |
| `lifecycle` 库 API 使用文档      | [lifecycle](../api/lifecycle.md)                            |
| `frame` 库 API 使用文档          | [frame](../api/frame.md)                                    |
| 事件协议规范                     | [事件协议规范](./EVENT.md)                                  |
| 模组脚本开发安全限制             | [模组脚本开发安全限制](./SAFE.md)                           |
| 模组游戏包文件结构与配置文件规范 | [模组游戏包文件结构与配置文件规范](./PACKAGE_GAME.md)       |
| 模组屏保包文件结构与配置文件规范 | [模组屏保包文件结构与配置文件规范](./PACKAGE_SCREENSAVER.md) |
| `game` 库 API 使用文档           | [game](../api/game.md)                                      |

---

## 脚本的生命周期循环

### 游戏脚本

```mermaid
flowchart TD
  Start([启动脚本]) --> Init

  Init --> HandleEvent

  subgraph Runtime["脚本运行"]
    HandleEvent --> Update
    Update --> UpdateFrame
    UpdateFrame --> Render
    Render -->|下一帧| HandleEvent
  end

  Init -.->|按需调用| SaveGame
  Init -.->|按需调用| SaveBest

  Runtime -.->|按需调用| SaveGame
  Runtime -.->|按需调用| SaveBest

  SaveGame -.-> Resume["返回原调用处"]
  SaveBest -.-> Resume

  Runtime -.->|game.exit_game| End([结束脚本])

  classDef callback fill:#dae8fc,stroke:#6c8ebf,color:#304c75
  classDef terminal fill:#d5e8d4,stroke:#82b366,color:#31552c
  classDef exit fill:#f8cecc,stroke:#b85450,color:#803632

  class SaveGame,SaveBest,Resume callback
  class Start terminal
  class End exit
```

### 屏保脚本

```mermaid
flowchart TD
  Start([启动脚本]) --> Init

  subgraph Runtime["脚本运行"]
    Init --> HandleEvent
    HandleEvent --> Update
    Update --> UpdateFrame
    UpdateFrame --> Render
    Render -->|下一帧| HandleEvent
  end

  Runtime -.->|系统结束屏保| End([结束脚本])

  classDef terminal fill:#d5e8d4,stroke:#82b366,color:#31552c
  classDef exit fill:#f8cecc,stroke:#b85450,color:#803632

  class Start terminal
  class End exit
```

### 回调必需性

| 回调函数                 | 游戏脚本 | 屏保脚本 | 说明                     |
| ------------------------ | -------- | -------- | ------------------------ |
| `Init(ctx)`              | 必需     | 必需     | 初始化脚本状态           |
| `HandleEvent(event)`     | 必需     | 必需     | 事件处理                 |
| `Update(dt)`             | 必需     | 必需     | 物理帧更新               |
| `UpdateFrame(dt, alpha)` | 必需     | 必需     | 帧更新                   |
| `Render()`               | 必需     | 必需     | 帧绘制                   |
| `SaveGame()`             | 条件必需 | 不使用   | 保存游戏状态至系统存档槽 |
| `SaveBest()`             | 条件必需 | 不使用   | 保存游戏最佳记录         |

> 游戏包未启用对应功能时，可省略 `SaveGame` 或 `SaveBest`；但若全局环境中声明了同名标识符，其值必须为函数，否则脚本加载失败。
> 脚本顶层代码在进入 `Init` 之前执行（加载阶段），此阶段禁止调用 `frame.*` 及 `debug.get_callback_*` 等要求处于活动回调内的接口。

---

## `Init`

初始化脚本状态。

### 声明

```lua
function Init(ctx)
end
```

### 调用时机

启动开始时调用一次。

### 安全限制

- 不可在内调用 `game.exit_game`。
- `continue_data` 与 `best_data` 在进入 `Init` 前会校验格式，须满足 JSON 大小上限 **1 MiB**、最大嵌套深度 **32** 层。
- 运行时间上限为 **100 ms**。
- 单次指令上限为 **100 万**条。

### 回调参数

#### `ctx`

**结构**

```lua
{
  package_id = ...,    -- string（当前模组包的 mod_id）
  package_type = ...,  -- string（模组包类型）
  base = {             -- table（启动时的画布尺寸）
    width = ...,       -- integer（画布宽度）
    height = ...,      -- integer（画布高度）
  },
  start_mode = ...,    -- string（启动模式）
  api_version = ...,   -- float（当前系统 API 版本号）
  continue_data = ..., -- any / nil（继续游戏存档数据）
  best_data = ...,     -- table / nil（已有最佳记录数据）
}
```

**字段表**

| 字段            | 类型        | 限定值                      | 说明                  |
| --------------- | ----------- | --------------------------- | --------------------- |
| `package_id`    | string      | -                           | 当前模组包的 `mod_id` |
| `package_type`  | string      | `"game"` \| `"screensaver"` | 模组包类型            |
| `base`          | table       | -                           | 启动时的画布尺寸      |
| `base.width`    | integer     | -                           | 画布宽度              |
| `base.height`   | integer     | -                           | 画布高度              |
| `start_mode`    | string      | `"new"` \| `"continue"`     | 启动模式              |
| `api_version`   | float       | -                           | 当前系统 API 版本号   |
| `continue_data` | any / nil   | -                           | 继续游戏存档数据      |
| `best_data`     | table / nil | -                           | 已有最佳记录数据      |

### 限定值含义

**package_type**

| 值              | 类型   | 说明     |
| --------------- | ------ | -------- |
| `"game"`        | string | 游戏脚本 |
| `"screensaver"` | string | 屏保脚本 |

**start_mode**

| 值           | 类型   | 说明     |
| ------------ | ------ | -------- |
| `"new"`      | string | 新游戏   |
| `"continue"` | string | 继续游戏 |

### 示例

```lua
local state = {
  width = 0,
  height = 0,
  score = 0,
  best_score = 0,
}

function Init(ctx)
  state.width = ctx.base.width
  state.height = ctx.base.height

  if ctx.start_mode == "continue" and ctx.continue_data ~= nil then
    state.score = ctx.continue_data.score
  end

  if ctx.best_data ~= nil then
    state.best_score = ctx.best_data.score
  end
end
```

---

## `HandleEvent`

接收并处理程序投递给当前会话的各类事件。

### 声明

```lua
function HandleEvent(event)
end
```

### 调用时机

当事件队列仍有待处理事件且投递次数未达上限时调用。

### 安全限制

- 每个 60 Hz 时间窗口（`1 / 60` 秒）最多投递 **128** 条事件，不受呈现帧率下调影响。
- 运行时间上限为 **75 ms**。
- 单次指令上限为 **20 万**条。

### 回调参数

#### `event`

- 具体结构见文档⌊[事件协议规范](./EVENT.md)⌉。

### 示例

```lua
function HandleEvent(event)
  if event.type == "action" then
    if event.data.action == "jump" and event.data.state == "pressed" then
      -- 触发跳跃
    end
  elseif event.type == "resize" then
    state.width = event.data.width
    state.height = event.data.height
  end
end
```

---

## `Update`

按固定步长更新游戏或屏保的确定性逻辑。

### 声明

```lua
function Update(dt)
end
```

### 调用时机

以固定 60 Hz 频率运行且当前调用次数未达上限时调用；会话被界面或覆盖屏暂时遮挡时仍继续推进。

### 安全限制

- 每帧最多执行 **8** 次。
- 运行时间上限为 **75 ms**。
- 单次指令上限为 **20 万**条。

### 回调参数

#### `dt`

| 参数 | 类型  | 取值     | 说明                       |
| ---- | ----- | -------- | -------------------------- |
| `dt` | float | `1 / 60` | 物理帧的更新时间间隔（秒） |

### 示例

```lua
function Update(dt)
  player.previous_x = player.x
  player.x = player.x + player.speed * dt
end
```

---

## `UpdateFrame`

按当前生效的呈现帧率更新可见画面的状态。

### 声明

```lua
function UpdateFrame(dt, alpha)
end
```

### 调用时机

仅在当前会话可见时，按当前生效的渲染帧率上限在 `Render` 之前调用一次；会话被界面或覆盖屏遮挡时跳过。

### 安全限制

- 若在 `UpdateFrame` 中结束或隐藏当前会话（例如调用 `game.exit_game()`），本帧会跳过后续 `Render`。
- 运行时间上限为 **75 ms**。
- 单次指令上限为 **20 万**条。

### 回调参数

#### `dt`

| 参数 | 类型  | 取值范围 | 说明                                                                 |
| ---- | ----- | -------- | -------------------------------------------------------------------- |
| `dt` | float | $\ge 0$  | 距上一次呈现帧的真实时间间隔（秒）；首帧或画面归属切换后的首帧为 `0` |

#### `alpha`

| 参数    | 类型  | 取值范围 | 说明                                           |
| ------- | ----- | -------- | ---------------------------------------------- |
| `alpha` | float | $[0, 1)$ | 固定更新累加器剩余时间与步长 `1 / 60` 秒的比例 |

### 示例

```lua
function UpdateFrame(dt, alpha)
  player.render_x = player.previous_x + (player.x - player.previous_x) * alpha
end
```

---

## `Render`

绘制画面。

### 声明

```lua
function Render()
end
```

### 调用时机

仅在当前会话可见时，紧随 `UpdateFrame` 之后按当前生效渲染帧率上限调用一次；会话被界面或覆盖屏遮挡时跳过。

### 安全限制

- 同帧内延迟执行的 `effect` 字符着色器回调（`Effect` 阶段）共享 `Render` 执行预算，且在 `Effect` 阶段禁止调用 `frame.set_target_fps` 与 `frame.reset_target_fps`。
- 运行时间上限为 **75 ms**。
- 单次指令上限为 **20 万**条。

### 示例

```lua
function Render()
  draw.fill_rect(0, 0, state.width, state.height, { bg = color.BLACK })
  draw.text(1, 1, "Score: " .. tostring(state.score), { fg = color.WHITE })
end
```

---

## `SaveGame`

返回用于程序“继续游戏”槽位的游戏存档数据。

### 声明

```lua
function SaveGame()
  return data
end
```

### 调用时机

当脚本调用 `game.save_game()` 后调用。

### 安全限制

- 仅游戏会话可用。
- 不可在内调用 `game.exit_game`、`game.save_game`、`frame.set_target_fps` 或 `frame.reset_target_fps`。
- 返回值不可为 `nil`，须为可序列化 JSON 值，序列化体积上限 **1 MiB**、最大嵌套深度 **32** 层。
- 运行时间上限为 **100 ms**。
- 单次指令上限为 **100 万**条。

### 返回值

| 类型 | 说明     |
| ---- | -------- |
| any  | 保存的值 |

### 示例

```lua
function SaveGame()
  return {
    level = state.level,
    score = state.score,
    player = {
      x = player.x,
      y = player.y,
    },
  }
end
```

---

## `SaveBest`

返回当前游戏的最佳记录数据及游戏列表所需的展示文本。

### 声明

```lua
function SaveBest()
  return best_data
end
```

### 调用时机

当脚本调用 `game.save_best()` 后调用。

### 安全限制

- 仅游戏会话可用。
- 不可在内调用 `game.exit_game`、`game.save_best`、`frame.set_target_fps` 或 `frame.reset_target_fps`。
- 返回值须为包含合法 `best_string` 字段的可序列化对象表，序列化体积上限 **1 MiB**、最大嵌套深度 **32** 层。
- 运行时间上限为 **100 ms**。
- 单次指令上限为 **100 万**条。

### 返回值

| 类型  | 说明     |
| ----- | -------- |
| table | 展示信息 |

**结构**

```lua
{
  best_string = ..., -- string / table（展示文本）
  value = {          -- table / nil（替换参数表）
    ["<名称>"] = ..., -- string / table（替换内容）
  }
}
```

**字段表**

| 字段          | 类型           | 是否必填 | 说明       |
| ------------- | -------------- | -------- | ---------- |
| `best_string` | string / table | 是       | 展示文本（支持语言配置表）   |
| `value`       | table          | 否       | 替换参数表 |

### 示例

```lua
function SaveBest()
  return {
    best_string = {
      type = "i18n",
      key = "score",
      callback = "f%Best: {value:score} ({value:rank})",
    },
    value = {
      score = tostring(state.best_score),
      rank = {
        type = "i18n",
        key = "rank.gold",
        callback = "Gold",
      },
    },
    score = state.best_score,
  }
end
```

### 额外说明

- 语言配置表写法见文档⌊[模组游戏包文件结构与配置文件规范-附录-语言配置表](./PACKAGE_GAME.md#语言配置表)⌉。
