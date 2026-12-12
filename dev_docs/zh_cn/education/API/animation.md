# `animation` 库使用教程

## 前言

看到 `animation` 这个名字，很多人第一反应会以为它是播 GIF 或矢量动画的工具——其实不是！TUI GAME 的 `animation` 是一个**通用插值轨道引擎**：你给它几个时间点上的「目标值」和一条变化曲线，它负责在播放过程中帮你算出任意时刻的中间值。

---

## 目录

| 章节                         | 说明                                     | 索引                                              |
| ---------------------------- | ---------------------------------------- | ------------------------------------------------- |
| 科普：它不是矢量动画，而是插值轨道 | 理解「关键帧 + 缓动曲线 + 采样」模型     | [科普：它不是矢量动画而是插值轨道](#科普它不是矢量动画而是插值轨道) |
| 6 种内置缓动曲线一览         | 直观对比 6 个内置常量的变化节奏          | [6-种内置缓动曲线一览](#6-种内置缓动曲线一览)     |
| 入门：让图标平滑来回滑动     | 搭一个两帧轨道并把采样结果喂给 `draw`    | [入门：让图标平滑来回滑动](#入门让图标平滑来回滑动) |
| 进阶：多参数同步轨道与自定义曲线 | 一条轨道同时驱动坐标和颜色 RGB，或手写函数 | [进阶：多参数同步轨道与自定义曲线](#进阶多参数同步轨道与自定义曲线) |
| 常见注意点                   | 记得调用 `play`、以及连续插值的数据要求  | [常见注意点](#常见注意点)                         |

## 链接

| 说明                        | 链接                                             |
| --------------------------- | ------------------------------------------------ |
| `animation` 库 API 使用文档 | [animation](../../api/animation.md)              |
| 插值轨道引擎参数规范        | [插值轨道引擎参数规范](../../format/ANIMATION.md) |
| 模组脚本开发安全限制        | [模组脚本开发安全限制](../../format/SAFE.md)      |

---

## 科普：它不是矢量动画，而是插值轨道

你可以把 `animation` 想象成视频剪辑软件里的**关键帧参数轨道**：

1. **它本身不画任何东西**：它只记录「0 秒时 `x = 0`，2 秒时 `x = 20`」这样的数值变化计划。
2. **你想驱动什么都可以**：把 `animation.sample()` 算出来的结果拿去当坐标（滑动弹窗）、当 RGB 分量（呼吸灯渐变）、当进度条比例（血条平滑扣血），甚至用 `animation.STEP` 切换字符帧（角色走路帧动画）！
3. **自动管时间**：播放、暂停、循环、往返（`ALTERNATE`）、起止延迟全都由引擎接管，你只需要在 `Render()` 里采样即可。

---

## 6 种内置缓动曲线一览

![animation 内置插值曲线示意图](../../image/edu_animation_curves.svg)

---

## 入门：让图标平滑来回滑动

下面创建一个 2 秒的轨道，让 `@` 在水平坐标 `2` 到 `22` 之间「慢-快-慢」来回平滑移动：

```lua
local slide_anim = nil

function Init(ctx)
  slide_anim = animation.create(2, {
    [1] = { timestamp = 0, values = { x = 2 } },
    [2] = { timestamp = 2, values = { x = 22 } },
  }, {
    easing = animation.EASE_IN_OUT_CUBIC,
    loop = true,
    direction = animation.ALTERNATE,
    interval = 0.3,
  })
  animation.play(slide_anim)
end

function HandleEvent(event) end
function Update(dt) end
function UpdateFrame(dt, alpha) end

function Render()
  local x = math.round(animation.sample(slide_anim, { key = "x" }))
  draw.text(x, 3, "@", { fg = color.BRIGHT_CYAN, bold = true })
end
```

---

## 进阶：多参数同步轨道与自定义曲线

一条轨道里可以同时放多个参数（比如 `x`、`r`、`frame`），还能为不同参数分别指定不同的缓动方式：

```lua
local anim = animation.create(1.5, {
  [1] = { timestamp = 0,   values = { y = 0,  r = 50,  icon = "o" } },
  [2] = { timestamp = 0.7, values = { y = 5,  r = 255, icon = "O" } },
  [3] = { timestamp = 1.5, values = { y = 10, r = 50,  icon = "@" } },
}, {
  easing = {
    y = animation.EASE_OUT_QUAD,
    r = animation.LINEAR,
    icon = animation.STEP, -- 字符串用步进切换，不做数学插值
  },
  loop = true,
})
animation.play(anim)

-- 在 Render() 中一次采样全部参数
local v = animation.sample(anim)
draw.text(10, math.round(v.y), v.icon, { fg = color.rgb(math.round(v.r), 120, 220) })
```

需要更特殊的弹跳或自定义公式时，直接把函数赋给 `easing` 即可，函数签名见文档⌊[插值轨道引擎参数规范-自定义插值函数](../../format/ANIMATION.md#自定义插值函数)⌉。

---

## 常见注意点

- `animation.create` 创建后默认处于待机状态，**必须调用 `animation.play(id)`** 才会开始播放。
- 非空 `keyframes` 的第一帧 `timestamp` 必须为 `0`，最后一帧必须等于 `duration`。
- `LINEAR` / `EASE_*` 等连续插值要求值能参与加减乘运算；如果放字符串或表，请搭配 `animation.STEP` 或自定义插值函数。
- 完整参数结构见文档⌊[插值轨道引擎参数规范](../../format/ANIMATION.md)⌉。
