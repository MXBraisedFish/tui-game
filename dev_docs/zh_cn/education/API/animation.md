# `animation` 库使用教程

## 前言

本文档介绍 `animation` 插值轨道引擎的工作原理与终端动画特点，对比图形界面动画与终端字符界面的差异，并通过三个示例展示基础位移动画、多参数同步轨道以及自定义缓动函数的用法。

---

## 目录

| 章节                               | 说明                                           | 索引                                                  |
| ---------------------------------- | ---------------------------------------------- | ----------------------------------------------------- |
| 科普：插值轨道与终端字符界面的限制 | 为什么它不是矢量动画，以及离散字符格的过渡特点 | [科普：插值轨道与终端字符界面的限制](#科普插值轨道与终端字符界面的限制) |
| 内置 6 种插值曲线                  | 直观对比 6 个内置缓动常量的变化趋势            | [内置-6-种插值曲线](#内置-6-种插值曲线)               |
| 示例一：让图标平滑往返滑动         | 逐步骤创建轨道、启动播放并在 `Render` 采样绘制 | [示例一：让图标平滑往返滑动](#示例一让图标平滑往返滑动) |
| 示例二：多参数同步驱动位置、颜色与字符帧 | 单条轨道按不同缓动同时驱动数值与离散符号     | [示例二：多参数同步驱动位置颜色与字符帧](#示例二多参数同步驱动位置颜色与字符帧) |
| 示例三：自定义弹跳曲线与动态控制   | 编写自定义缓动函数，结合 `pause`/`replay` 控制 | [示例三：自定义弹跳曲线与动态控制](#示例三自定义弹跳曲线与动态控制) |
| 常见注意点                         | 必须调用 `play`、首尾帧时间点与值类型约束      | [常见注意点](#常见注意点)                             |

## 链接

| 说明                        | 链接                                              |
| --------------------------- | ------------------------------------------------- |
| `animation` 库 API 使用文档 | [animation](../../api/animation.md)               |
| 插值轨道引擎参数规范        | [插值轨道引擎参数规范](../../format/ANIMATION.md) |
| 模组脚本开发安全限制        | [模组脚本开发安全限制](../../format/SAFE.md)      |

---

## 科普：插值轨道与终端字符界面的限制

`animation` 本质上是**参数插值轨道引擎**，而不是传统图形引擎里的矢量/骨骼动画系统：

| 对比维度 | 图形界面（GUI）动画 | 终端界面（TUI）动画（`animation`） |
| -------- | ------------------- | ---------------------------------- |
| 空间精度 | 亚像素连续位移、任意缩放与旋转 | 最小绘制单位为整格等宽字符，坐标必须取整 |
| 引擎职责 | 直接驱动精灵贴图或矢量图形变形 | 仅按时间轴与缓动曲线计算任意参数的中间值 |
| 细腻表现方式 | 高帧率像素补间 | 颜色 RGB 过渡、进度条比例、离散字符帧切换 |

也就是说：`animation` 内部虽然按连续时间高精度插值，但落到终端画布位移时，角色仍只能一格一格跳动，无法做到像 GUI 那样像素级丝滑补帧；不过把插值结果用于 **RGB 呼吸渐变色**、**进度条平滑扣血**、**切片滑入**，或者用 `animation.STEP` 切换字符造型时，依然能做出很有质感的终端动效。

---

## 内置 6 种插值曲线

![animation 内置插值曲线示意图](../../image/edu_animation_curves.svg)

---

## 示例一：让图标平滑往返滑动

本示例分三步创建一条 2 秒轨道，驱动 `@` 符号在水平坐标 `2` 与 `24` 之间往返运动。

### 步骤 1：在 `Init` 中定义关键帧并创建轨道

```lua
local slide_anim = nil

function Init(ctx)
  -- 非空 keyframes 首项 timestamp 须为 0，末项须等于总时长 duration (2)
  slide_anim = animation.create(2.0, {
    [1] = { timestamp = 0,   values = { x = 2 } },
    [2] = { timestamp = 2.0, values = { x = 24 } },
  }, {
    easing = animation.EASE_IN_OUT_CUBIC, -- 慢-快-慢缓动
    loop = true,                          -- 循环播放
    direction = animation.ALTERNATE,      -- 正反往返
    interval = 0.3,                       -- 每次折返停顿 0.3 秒
  })
```

### 步骤 2：显式启动播放

```lua
  -- 创建后默认处于待机状态，需调用 play 才会开始走时
  animation.play(slide_anim)
end
```

### 步骤 3：在 `Render` 中采样并取整绘制

```lua
function HandleEvent(event) end
function Update(dt) end
function UpdateFrame(dt, alpha) end

function Render()
  -- 单独采样 key = "x"，取整后作为终端列坐标
  local draw_x = math.round(animation.sample(slide_anim, { key = "x" }))
  draw.text(draw_x, 3, "@", { fg = color.BRIGHT_CYAN, bold = true })
end
```

【需展示图】![示例一效果](../../image/edu_animation_example_1.gif)

---

## 示例二：多参数同步驱动位置、颜色与字符帧

一条轨道可同时管理多个参数，并通过表形式的 `easing` 为每个参数分别指定缓动方式（字符串帧使用 `animation.STEP` 跳变，数值与 RGB 通道使用连续缓动）：

```lua
local glow_anim = nil

function Init(ctx)
  glow_anim = animation.create(1.6, {
    [1] = { timestamp = 0,   values = { r = 60,  g = 120, glyph = "·" } },
    [2] = { timestamp = 0.8, values = { r = 255, g = 220, glyph = "✦" } },
    [3] = { timestamp = 1.6, values = { r = 60,  g = 120, glyph = "·" } },
  }, {
    easing = {
      r = animation.EASE_IN_OUT_CUBIC, -- 红色通道平滑呼吸
      g = animation.LINEAR,            -- 绿色通道线性过渡
      glyph = animation.STEP,          -- 字符造型按关键帧阶梯切换
    },
    loop = true,
  })
  animation.play(glow_anim)
end

function Render()
  -- 不传 key 时一次返回包含全部参数的表
  local v = animation.sample(glow_anim)
  local fg = color.rgb(math.round(v.r), math.round(v.g), 255)
  draw.text(10, 4, v.glyph, { fg = fg, bold = true })
end
```

【需展示图】![示例二效果](../../image/edu_animation_example_2.gif)

---

## 示例三：自定义弹跳曲线与动态控制

可在 `easing`、`reverse_easing`、`callback_easing` 或 `callback_reverse_easing` 中传入自定义 Lua 函数，并在运行时通过 `pause`、`play`、`replay` 控制播放状态。

> **自定义插值函数约定**：
> - **传入参数（固定 5 个）**：`(current_time, start_time, end_time, start_value, end_value)`，依次为当前时间（秒）、当前区段起始时间（秒）、当前区段结束时间（秒）、区段起始值、区段结束值。
> - **返回值（1 个）**：返回当前时间点的插值结果（任意类型），该返回值将直接作为 `animation.sample` 中对应参数的值。

```lua
-- 自定义过冲（Ease Out Back）插值函数：接收固定 5 个参数，返回 1 个插值结果
local function ease_out_back(current_time, start_time, end_time, start_val, end_val)
  local denom = end_time - start_time
  local p = (denom == 0) and 1 or ((current_time - start_time) / denom)
  local c1 = 1.70158
  local c3 = c1 + 1
  local e = 1 + c3 * ((p - 1) ^ 3) + c1 * ((p - 1) ^ 2)
  return start_val + (end_val - start_val) * e
end

local pop_anim = animation.create(0.8, {
  [1] = { timestamp = 0,   values = { y = 12 } },
  [2] = { timestamp = 0.8, values = { y = 4 } },
}, {
  easing = ease_out_back,
})

-- 每次打开弹窗时调用 replay 重新播放一次入场动画
local function open_popup()
  animation.replay(pop_anim)
end
```

【需展示图】![示例三效果](../../image/edu_animation_example_3.gif)

---

## 常见注意点

- `animation.create` 后必须调用 `animation.play(id)` 才会开始推进时间。
- 连续插值常量（`LINEAR` / `EASE_*`）要求起始值与结束值支持加减乘运算；字符串或表须配合 `animation.STEP` 或自定义函数。
- 完整参数结构见文档⌊[插值轨道引擎参数规范](../../format/ANIMATION.md)⌉；单会话上限 **1024** 个动画对象。
