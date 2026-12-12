# `timer` 库使用教程

## 前言

游戏里到处都需要定时逻辑：3 秒后刷怪、技能冷却 5 秒、每隔 1 秒倒计时减一。`timer` 库可以帮你管理这些倒计时对象，时间一到自动通过 `HandleEvent` 通知你，不用自己在 `Update` 里到处累加 `dt`。

---

## 目录

| 章节                 | 说明                                     | 索引                                          |
| -------------------- | ---------------------------------------- | --------------------------------------------- |
| 计时器的工作流程     | 创建 → 启动 → 在 `HandleEvent` 中接收    | [计时器的工作流程](#计时器的工作流程)         |
| 入门：单次延迟计时器 | 3 秒后触发一次效果                       | [入门：单次延迟计时器](#入门单次延迟计时器)   |
| 进阶：循环计时与动态控制 | 循环刷怪、暂停/恢复与查询剩余时间    | [进阶：循环计时与动态控制](#进阶循环计时与动态控制) |
| 常见注意点           | 记得启动与及时删除                       | [常见注意点](#常见注意点)                     |

## 链接

| 说明                    | 链接                                        |
| ----------------------- | ------------------------------------------- |
| `timer` 库 API 使用文档 | [timer](../../api/timer.md)                 |
| 事件协议规范            | [事件协议规范](../../format/EVENT.md)       |
| 模组脚本开发安全限制    | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 计时器的工作流程

1. `timer.create(...)`：创建计时器并拿到它的 ID（此时处于未启动状态，不会立刻开始计时）。
2. `timer.start(id)`：开始计时。
3. 到达时间后，程序会往 `HandleEvent(event)` 发送一条 `event.type == "timer"` 事件，用 `event.data.id` 区分是哪一个计时器触发了。

---

## 入门：单次延迟计时器

创建一个 2 秒后触发一次的提示计时器：

```lua
local tip_timer = nil
local show_tip = true

function Init(ctx)
  tip_timer = timer.create(2)
  timer.start(tip_timer)
end

function HandleEvent(event)
  if event.type == "timer" and event.data.id == tip_timer then
    show_tip = false
    timer.delete(tip_timer)
    tip_timer = nil
  end
end
```

---

## 进阶：循环计时与动态控制

通过选项表里的 `loop`、`repeat`、`interval`、`delay`，可以组合出各种周期任务；随时可以用 `timer.pause` / `timer.start` / `timer.restart` / `timer.get_info` 控制和查看进度：

```lua
local spawn_timer = nil
local wave = 0

function Init(ctx)
  -- 首次延迟 1 秒启动，每轮 2 秒，总共循环 5 次
  spawn_timer = timer.create(2, {
    delay = 1,
    loop = true,
    ["repeat"] = 5,
  })
  timer.start(spawn_timer)
end

function HandleEvent(event)
  if event.type == "timer" and event.data.id == spawn_timer then
    wave = event.data.executed_count
    debug.info("第 " .. tostring(wave) .. " 波敌人来袭！")
  end
end

-- 游戏暂停菜单打开时暂停计时器
local function on_pause(paused)
  if paused then
    timer.pause(spawn_timer)
  else
    timer.start(spawn_timer)
  end
end
```

> 注意：`repeat` 是 Lua 关键字，在表里作键名时必须写成 `["repeat"] = 5`。

---

## 常见注意点

- `timer.create` 只是创建对象，**必须调用 `timer.start(id)`** 才会开始走时。
- 单会话最多创建 **1024** 个计时器；用完的一次性计时器建议随手 `timer.delete(id)` 释放名额。
- 修改或删除计时器后，之前尚未投递的旧事件会自动作废，不会误触发。
- 事件字段详情见文档⌊[事件协议规范-`timer` 事件](../../format/EVENT.md#timer-事件)⌉。
