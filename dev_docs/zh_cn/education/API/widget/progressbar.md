# `widget.progressbar` 库使用教程

## 前言

本文档介绍 `widget.progressbar` 纯绘制进度条组件的用法，通过三个示例展示基础血条、三段预览消耗效果以及结合 `animation` 实现平滑扣血过渡的常见写法。

---

## 目录

| 章节                         | 说明                                       | 索引                                              |
| ---------------------------- | ------------------------------------------ | ------------------------------------------------- |
| 组件构成                     | 纯绘制组件，固定单行且支持游戏与屏保       | [组件构成](#组件构成)                             |
| 示例一：绘制基础角色血条     | 逐步骤创建进度条、更新比例并绘制           | [示例一：绘制基础角色血条](#示例一绘制基础角色血条) |
| 示例二：预览段与自定义外观   | 使用 `preview_ratio`、`*_shape` 与填充方向 | [示例二：预览段与自定义外观](#示例二预览段与自定义外观) |
| 示例三：搭配动画做扣血残影条 | 结合 `animation` 让预览段平滑追上当前血量  | [示例三：搭配动画做扣血残影条](#示例三搭配动画做扣血残影条) |
| 常见注意点                   | 比例区间 $[0, 1]$ 与单宽填充字符           | [常见注意点](#常见注意点)                         |

## 链接

| 说明                                 | 链接                                                     |
| ------------------------------------ | -------------------------------------------------------- |
| `widget.progressbar` 库 API 使用文档 | [widget.progressbar](../../../api/widget/progressbar.md) |
| `animation` 使用教程                 | [animation](../animation.md)                             |

---

## 组件构成

`widget.progressbar` 为**纯绘制组件**（不产生交互事件），固定单行高度，在游戏与屏保会话中均可直接绘制。

---

## 示例一：绘制基础角色血条

本示例分三步创建一条宽 20 格的血条，并在受伤时同步更新显示比例。

### 步骤 1：在 `Init` 中创建进度条

```lua
local hp_bar = nil
local hp, max_hp = 80, 100

function Init(ctx)
  hp_bar = widget.progressbar.create(20, {
    completed_ratio = hp / max_hp, -- 当前占比 [0, 1]
    completed_fg = color.BRIGHT_GREEN,
    remaining_fg = color.GRAY,
  })
end
```

### 步骤 2：血量变化时通过 `set` 更新占比

```lua
local function set_hp(new_hp)
  hp = math.max({ 0, math.min({ max_hp, new_hp }) })
  widget.progressbar.set(hp_bar, { completed_ratio = hp / max_hp })
end
```

### 步骤 3：在 `Render` 中搭配数值标签绘制

```lua
function Render()
  draw.text(2, 2, "HP ")
  widget.progressbar.draw(hp_bar, 5, 2)
  draw.text(26, 2, string.format("%d/%d", hp, max_hp))
end
```

【需展示图】![示例一效果](../../../image/edu_widget_progressbar_example_1.png)

---

## 示例二：预览段与自定义外观

进度条由**已完成段**、**预览段**和**剩余段**组成。例如施法前用黄色预览段标出即将消耗的蓝量，并用 `fill_direction` 调整填充方向（如居中双向展开）：

```lua
local mp_bar = widget.progressbar.create(24, {
  completed_ratio = 0.55,          -- 施法后剩余 55%
  preview_ratio = 0.80,            -- 0.55 ~ 0.80 显示为即将消耗的预览段
  completed_fg = color.BRIGHT_BLUE,
  preview_fg = color.BRIGHT_YELLOW,
  remaining_fg = color.GRAY,
  completed_shape = "█",
  preview_shape = "▓",
  remaining_shape = "░",
  fill_direction = align.LEFT,     -- 也可设为 align.RIGHT 或 align.CENTER
})
```

---

## 示例三：搭配动画做扣血残影条

受伤时立即下调 `completed_ratio`，同时用一条 `animation` 轨道让 `preview_ratio` 在 0.5 秒内缓降到新血量，即可做出经典的白色扣血残影效果：

```lua
local boss_bar = nil
local trail_anim = nil
local boss_ratio = 1.0

function Init(ctx)
  boss_bar = widget.progressbar.create(30, {
    completed_ratio = 1.0,
    preview_ratio = 1.0,
    completed_fg = color.BRIGHT_RED,
    preview_fg = color.WHITE,
  })
end

local function damage_boss(delta_ratio)
  local old_ratio = boss_ratio
  boss_ratio = math.max({ 0, boss_ratio - delta_ratio })
  if trail_anim ~= nil then animation.delete(trail_anim) end
  -- 预览段在 0.5 秒内从旧血量平滑降至新血量
  trail_anim = animation.create(0.5, {
    [1] = { timestamp = 0,   values = { p = old_ratio } },
    [2] = { timestamp = 0.5, values = { p = boss_ratio } },
  }, { easing = animation.EASE_OUT_QUAD })
  animation.play(trail_anim)
end

function Render()
  local preview = (trail_anim ~= nil) and animation.sample(trail_anim, { key = "p" }) or boss_ratio
  widget.progressbar.set(boss_bar, {
    completed_ratio = boss_ratio,
    preview_ratio = preview,
  })
  widget.progressbar.draw(boss_bar, 4, 2)
end
```

【需展示图】![示例三效果](../../../image/edu_widget_progressbar_example_3.gif)

---

## 常见注意点

- `completed_ratio` 与 `preview_ratio` 均须为 $[0, 1]$ 内的有限数值。
- `completed_shape`、`preview_shape`、`remaining_shape` 须为显示宽度为 **1** 的单个 Unicode 字符。
