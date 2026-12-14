# `timer` 库使用教程

## 前言

本文档介绍 `timer` 库的计时器管理方式，通过三个由浅入深的示例，展示单次延迟、循环定时任务以及动态暂停、重置与剩余时间查询的常见用法。

---

## 目录

| 章节                       | 说明                                         | 索引                                              |
| -------------------------- | -------------------------------------------- | ------------------------------------------------- |
| 计时器的基本流程           | 创建、启动、监听事件与释放名额               | [计时器的基本流程](#计时器的基本流程)             |
| 示例一：单次延迟计时器     | 逐步骤实现 2 秒后自动隐藏提示文本            | [示例一：单次延迟计时器](#示例一单次延迟计时器)   |
| 示例二：带延迟与次数的循环计时 | 使用 `delay`、`loop`、`repeat` 实现分波刷怪  | [示例二：带延迟与次数的循环计时](#示例二带延迟与次数的循环计时) |
| 示例三：暂停、修改与技能冷却显示 | 结合 `pause`/`restart`/`get_info` 显示倒计时 | [示例三：暂停修改与技能冷却显示](#示例三暂停修改与技能冷却显示) |
| 常见注意点                 | 必须显式启动、`repeat` 键名与及时清理        | [常见注意点](#常见注意点)                         |

## 链接

| 说明                    | 链接                                         |
| ----------------------- | -------------------------------------------- |
| `timer` 库 API 使用文档 | [timer](../../api/timer.md)                  |
| 事件协议规范            | [事件协议规范](../../format/EVENT.md)        |
| 模组脚本开发安全限制    | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 计时器的基本流程

1. 调用 `timer.create(duration, options)` 创建计时器并获得 ID（此时处于未启动状态）。
2. 调用 `timer.start(id)` 开始计时。
3. 计时结束后，在 `HandleEvent(event)` 中监听 `event.type == "timer"` 并按 `event.data.id` 匹配。
4. 不再需要时调用 `timer.delete(id)` 释放对象名额。

---

## 示例一：单次延迟计时器

本示例分三步实现一条在 2 秒后自动消失的提示信息。

### 步骤 1：在 `Init` 中创建并启动计时器

```lua
local tip_timer = nil
local tip_visible = true

function Init(ctx)
  tip_timer = timer.create(2.0) -- 创建 2 秒单次计时器
  timer.start(tip_timer)        -- 必须调用 start 才会开始倒计时
end
```

### 步骤 2：在 `HandleEvent` 中接收结束事件并回收

```lua
function HandleEvent(event)
  if event.type == "timer" and event.data.id == tip_timer then
    tip_visible = false
    timer.delete(tip_timer) -- 一次性计时器用完后及时删除
    tip_timer = nil
  end
end
```

### 步骤 3：按状态绘制提示文本

```lua
function Update(dt) end
function UpdateFrame(dt, alpha) end

function Render()
  if tip_visible then
    draw.text(2, 1, "关卡开始！", { fg = color.BRIGHT_YELLOW })
  end
end
```

【需展示图】![示例一效果](../../image/edu_timer_example_1.gif)

---

## 示例二：带延迟与次数的循环计时

使用 `delay`、`loop`、`interval` 与 `["repeat"]` 可以精确控制周期事件（注意 `repeat` 是 Lua 关键字，在表中须写作 `["repeat"]`）：

```lua
local spawn_timer = nil
local current_wave = 0

function Init(ctx)
  -- 延迟 1 秒启动，每轮计时 3 秒，轮间间隔 0.5 秒，共触发 5 波
  spawn_timer = timer.create(3.0, {
    delay = 1.0,
    loop = true,
    interval = 0.5,
    ["repeat"] = 5,
  })
  timer.start(spawn_timer)
end

function HandleEvent(event)
  if event.type == "timer" and event.data.id == spawn_timer then
    -- executed_count 为累计已触发次数
    current_wave = event.data.executed_count
    debug.info("刷新第 " .. tostring(current_wave) .. " 波敌人")
  end
end
```

**输出：**

```lua
```

---

## 示例三：暂停、修改与技能冷却显示

借助 `timer.get_info` 读取剩余时间，可在界面中实时显示技能冷却秒数；暂停菜单打开时调用 `timer.pause`，再次施法时调用 `timer.restart`：

```lua
local skill_cd = nil
local skill_ready = true

function Init(ctx)
  skill_cd = timer.create(5.0) -- 5 秒冷却，初始不启动
end

local function cast_skill()
  if not skill_ready then return end
  skill_ready = false
  timer.restart(skill_cd) -- 清零并重新开始 5 秒倒计时
end

function HandleEvent(event)
  if event.type == "timer" and event.data.id == skill_cd then
    skill_ready = true
  end
end

function Render()
  if skill_ready then
    draw.text(2, 2, "技能：就绪", { fg = color.BRIGHT_GREEN })
  else
    local info = timer.get_info(skill_cd)
    draw.text(2, 2, string.format("技能冷却：%.1f s", info.remaining), { fg = color.GRAY })
  end
end
```

【需展示图】![示例三效果](../../image/edu_timer_example_3.gif)

---

## 常见注意点

- 单会话最多同时存在 **1024** 个计时器；达到上限时 `timer.create` 返回 `nil`。
- 修改（`set`）或删除（`delete`/`clear`）计时器后，尚未投递的旧事件会自动失效，不会误触发。
- 事件字段完整定义见文档⌊[事件协议规范-`timer` 事件](../../format/EVENT.md#timer-事件)⌉。
