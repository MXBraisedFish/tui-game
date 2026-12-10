# 脚本的生命周期循环与回调函数

## 前言

为保证脚本的运行可由程序稳定控制，需要通过特定的回调函数接收程序在循环中发送的相关信息。本文档将详细列出脚本的生命周期循环及回调函数的使用方法。

---

## 目录

| 章节               | 说明                                     | 索引                                      |
| ------------------ | ---------------------------------------- | ----------------------------------------- |
| 脚本的生命周期循环 | 游戏脚本与屏保脚本的运行流程与回调必需性 | [脚本的生命周期循环](#脚本的生命周期循环) |
| `Init`             | 初始化脚本状态               | [`Init`](#init)                           |
| `HandleEvent`      | 接收并处理程序投递的各类事件             | [`HandleEvent`](#handleevent)             |
| `Update`           | 按固定步长更新确定性逻辑                 | [`Update`](#update)                       |
| `UpdateFrame`      | 按真实帧间隔与插值进度更新画面状态       | [`UpdateFrame`](#updateframe)             |
| `Render`           | 提交当前可见画面的绘制命令               | [`Render`](#render)                       |
| `SaveGame`         | 返回用于继续游戏槽位的存档数据           | [`SaveGame`](#savegame)                   |
| `SaveBest`         | 返回最佳记录数据与游戏列表展示文本       | [`SaveBest`](#savebest)                   |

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

### 回调必需性与通用规则

| 回调函数                 | 游戏脚本 | 屏保脚本 | 说明                                                         |
| ------------------------ | -------- | -------- | ------------------------------------------------------------ |
| `Init(ctx)`              | 必需     | 必需     | 初始化脚本状态                               |
| `HandleEvent(event)`     | 必需     | 必需     | 事件处理    |
| `Update(dt)`             | 必需     | 必需     | 物理帧更新        |
| `UpdateFrame(dt, alpha)` | 必需     | 必需     | 帧更新        |
| `Render()`               | 必需     | 必需     | 帧绘制                  |
| `SaveGame()`             | 条件必需 | 不使用   | 保存游戏状态至系统存档槽                     |
| `SaveBest()`             | 条件必需 | 不使用   | 保存游戏最佳记录             |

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
- 运行时间上限为 **100 ms**。
- 单次指令上限为 **100 万**条。

### 回调参数

#### `ctx`

**结构**

```lua
{
  package_id = ...,    -- string（当前模组包的 mod_id）
  package_type = ...,  -- string（模组包类型）
  base = {             -- table（启动时的终端可用尺寸）
    width = ...,       -- integer（可用宽度）
    height = ...,      -- integer（可用高度）
  },
  start_mode = ...,    -- string（启动模式）
  api_version = ...,   -- float（当前系统 API 版本号）
  continue_data = ..., -- any / nil（继续游戏存档数据）
  best_data = ...,     -- table / nil（已有最佳记录数据）
}
```

**字段表**

| 字段            | 类型        | 说明                                                                         |
| --------------- | ----------- | ---------------------------------------------------------------------------- |
| `package_id`    | string      | 当前模组包的 `mod_id`                                                        |
| `package_type`  | string      | 模组包类型，固定为 `"game"` 或 `"screensaver"`                               |
| `base`          | table       | 启动时的 Base 画布尺寸快照（包含 `width` 与 `height`）                       |
| `base.width`    | integer     | Base 画布初始宽度（单位：单元格）                                            |
| `base.height`   | integer     | Base 画布初始高度（单位：单元格）                                            |
| `start_mode`    | string      | 启动方式：`"new"` 为普通启动，`"continue"` 为继续游戏启动（屏保恒为 `"new"`） |
| `api_version`   | float       | 当前 TUI GAME Lua API 版本号（当前为 `1.0`）                                 |
| `continue_data` | any / nil   | 从继续游戏启动时提供，为上一次 `SaveGame` 返回的数据；不存在时不出现该字段   |
| `best_data`     | table / nil | 已有最佳记录时提供，为上一次 `SaveBest` 返回的完整表；无记录时不出现该字段   |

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

每帧在 `Update` 之前按入队顺序逐条投递当前会话的待处理事件。本帧没有待处理事件时不会调用；回调执行期间产生的新事件会追加至队尾，最早于下一帧投递，不会递归调用 `HandleEvent`。

### 安全限制

- 单帧最多投递 **128** 条事件，剩余事件保留至后续帧；待处理事件队列上限为 **1024** 条，合并高频事件后仍溢出将触发会话故障。
- 单次调用运行时间上限为 **75 ms**（调试模式下超过 **20 ms** 记录慢调用警告），单次指令上限为 **20 万**条。
- 屏保会话不接收键盘、鼠标及交互控件事件；游戏会话被覆盖屏遮挡期间不接收交互事件。
- 程序忽略 `HandleEvent` 的返回值。

### 回调参数

#### `event`

**结构**

```lua
{
  type = ...,     -- string（事件类型）
  sequence = ..., -- integer（全局单调递增的事件序号）
  frame = ...,    -- integer（事件入队时的程序帧号）
  data = ...,     -- table（事件载荷表，无额外字段时为空表）
}
```

**字段表**

| 字段       | 类型    | 说明                                           |
| ---------- | ------- | ---------------------------------------------- |
| `type`     | string  | 事件类型，用于判断 `data` 的具体结构           |
| `sequence` | integer | 程序运行期间单调递增的事件序号（过滤后可能跳号） |
| `frame`    | integer | 事件进入队列时的程序帧号                       |
| `data`     | table   | 事件载荷表，无额外数据时为空表 `{}`            |

> 全部事件类型、接收条件及 `data` 字段结构查看⌊[事件协议规范](./EVENT.md)⌉。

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

每帧在 `HandleEvent` 之后、`UpdateFrame` 之前调用。程序以固定 **60 Hz** 频率驱动逻辑更新，通过时间累加器决定本帧调用次数：累计时间不足一个步长时调用 **0** 次；出现卡顿追帧时每帧最多追赶 **8** 次（达到上限后丢弃多余的完整步长，仅保留不足一步的余数）。被覆盖屏遮挡时仍会继续执行。

### 安全限制

- 每帧最多执行 **8** 次固定步长追赶。
- 单次调用运行时间上限为 **75 ms**（调试模式下超过 **20 ms** 记录慢调用警告），单次指令上限为 **20 万**条。
- 请勿在回调内编写死循环维持游戏循环；循环调度由程序统一控制。
- 程序忽略 `Update` 的返回值。

### 回调参数

#### `dt`

| 参数 | 类型  | 取值     | 说明                             |
| ---- | ----- | -------- | -------------------------------- |
| `dt` | float | `1 / 60` | 固定物理步长的时间间隔（单位：秒） |

### 示例

```lua
function Update(dt)
  player.previous_x = player.x
  player.x = player.x + player.speed * dt
end
```

---

## `UpdateFrame`

按真实帧间隔与插值进度更新每帧画面状态。

### 声明

```lua
function UpdateFrame(dt, alpha)
end
```

### 调用时机

会话存活期间，每帧在全部固定 `Update` 之后、`Render` 之前固定调用 **1** 次（即使本帧执行了 0 次 `Update` 仍会调用）。被覆盖屏遮挡时仍会继续执行。

### 安全限制

- 单次调用运行时间上限为 **75 ms**（调试模式下超过 **20 ms** 记录慢调用警告），单次指令上限为 **20 万**条。
- 实际调用频率受游戏 `target_fps`、玩家帧率设置与设备性能影响，不应用于替代 `Update` 中的确定性规则判定。
- 程序忽略 `UpdateFrame` 的返回值。

### 回调参数

#### `dt`

| 参数 | 类型  | 取值范围      | 说明                                                               |
| ---- | ----- | ------------- | ------------------------------------------------------------------ |
| `dt` | float | $[0, 0.25]$   | 本次画面更新经过的真实秒数，单帧最大钳制为 `0.25` 秒（250 ms）     |

#### `alpha`

| 参数    | 类型  | 取值范围    | 说明                                                                 |
| ------- | ----- | ----------- | -------------------------------------------------------------------- |
| `alpha` | float | $[0, 1)$    | 固定更新累加器剩余时间占步长 `1 / 60` 秒的比例，适合用于视觉插值计算 |

### 示例

```lua
function UpdateFrame(dt, alpha)
  player.render_x = player.previous_x + (player.x - player.previous_x) * alpha
end
```

---

## `Render`

提交当前可见画面的绘制命令。

### 声明

```lua
function Render()
end
```

### 调用时机

每帧在 `UpdateFrame` 之后调用，且**仅当前可见会话**每帧最多调用 **1** 次。游戏被任意覆盖屏遮挡时跳过游戏的 `Render`；屏保处于最顶层覆盖画面时调用屏保的 `Render`，被更高优先级覆盖屏遮挡时跳过。

### 安全限制

- 单次调用运行时间上限为 **75 ms**（调试模式下超过 **20 ms** 记录慢调用警告），单次指令上限为 **20 万**条。
- 单帧最多提交 **4096** 条绘制命令，单帧累计绘制文本字节数上限为 **1 MiB**（`draw.text`、`widget.table.draw`、`widget.link.draw` 共用额度），超限会触发致命错误并终止当前会话。
- 绘制坐标允许超出画布或为负数，超出部分由程序自动裁剪；被遮挡会话本帧提交的绘制命令不会显示并会在帧末回收。
- 程序忽略 `Render` 的返回值。

### 回调参数

无。直接在回调内调用 `draw`、`slice`、`effect`、`widget.*` 等绘制接口提交画面。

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

仅游戏脚本使用，且须在 `game.json` 中设置 `"save_game": true`（启用后为必需回调）。不属于每帧循环：当脚本调用 `game.save_game()` 后，程序在当前回调返回后调用 `SaveGame()` 并将结果写入全局唯一的“继续游戏”槽位。退出游戏或关闭程序不会自动触发保存，会话故障时也不会触发保存。

### 安全限制

- 仅游戏会话可用；屏保脚本不使用此回调。
- 不可在内再次调用 `game.save_game` 或调用 `game.exit_game`。
- 运行时间上限为 **100 ms**（调试模式下超过 **50 ms** 记录慢调用警告），单次指令上限为 **100 万**条。
- 返回值必须为非 `nil` 且可序列化为 JSON 的单值或表：最大嵌套深度 **32** 层，序列化后体积上限 **1 MiB**。仅读取第一个返回值，禁止 `function`、`thread`、`userdata`、`NaN`、正负无穷、非 UTF-8 字符串、循环引用、稀疏数组、数组与对象键混用表以及非字符串对象键。
- 返回值不合法时不会覆盖原有存档，并会触发当前会话故障。

### 回调参数

无。

### 返回值

返回单个可序列化的非 `nil` 值（`boolean`、有限 `integer` / `float`、UTF-8 `string`、连续数组表或纯字符串键对象表）。下次玩家选择“继续游戏”时，该数据将通过 `Init(ctx)` 的 `ctx.continue_data` 还原传入。

> “继续游戏”槽位由所有游戏共用，后保存的游戏会覆盖先前保存的槽位数据；如需长期多槽位存档，请配合 `file` 库自行管理。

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

仅游戏脚本使用，且须在 `game.json` 中设置 `"best_score": { "enable": true }`（启用后为必需回调）。不属于每帧循环：当脚本调用 `game.save_best()` 后，程序在当前回调返回后调用 `SaveBest()` 并持久化结果。退出游戏或关闭程序不会自动触发保存，会话故障时也不会触发保存。

### 安全限制

- 仅游戏会话可用；屏保脚本不使用此回调。
- 不可在内再次调用 `game.save_best` 或调用 `game.exit_game`。
- 运行时间上限为 **100 ms**（调试模式下超过 **50 ms** 记录慢调用警告），单次指令上限为 **100 万**条。
- 必须返回可序列化的对象表（不能返回非表单值），且须包含合法的 `best_string` 字段；序列化类型限制、最大嵌套深度（**32** 层）及最大体积（**1 MiB**）与 `SaveGame` 相同。仅读取第一个返回值，返回值不合法时不会覆盖原最佳记录并会触发当前会话故障。

### 回调参数

无。

### 返回值

**结构**

```lua
{
  best_string = ..., -- string / table（游戏列表展示的最佳记录文本，必填）
  value = {          -- table / nil（供 best_string 使用的 {value:名称} 替换参数表，选填）
    ["<名称>"] = ..., -- string / table（替换文本或语言配置表）
  },
  -- 可附加任意自定义可序列化字段，下次启动时通过 ctx.best_data 传回
}
```

**字段表**

| 字段          | 类型           | 是否必填 | 说明                                                                                      |
| ------------- | -------------- | -------- | ----------------------------------------------------------------------------------------- |
| `best_string` | string / table | 是       | 游戏列表展示的最佳记录文本，可直接写字符串或语言配置表（支持 `f%` 富文本与 `{value:...}`） |
| `value`       | table          | 否       | 名称到文本的对象表（不能为数组），每项为字符串或语言配置表；数值须先用 `tostring` 转字符串 |
| 自定义字段    | any            | 否       | 游戏自行保存的可序列化记录字段，连同 `best_string` 与 `value` 一并通过 `ctx.best_data` 传回 |

- `best_string` 与 `value` 中使用的语言配置表支持 `{ type = "text", text = "..." }` 与 `{ type = "i18n", key = "...", callback = "..." }`，固定读取当前包的 `assets/language/<语言代码>/package/best_string.json`（依次查找当前语言 → `en_us` → `callback`）。写法详情查看⌊[模组游戏包文件结构与配置文件规范](./PACKAGE_GAME.md#语言配置表)⌉与⌊[富文本语法](./RICH_TEXT.md)⌉。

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
