# `widget.progressbar` 库使用教程

## 前言

血条、蓝条、经验条、蓄力条、资源加载条……几乎每个游戏都离不开进度条。`widget.progressbar` 提供开箱即用的单行进度条，还贴心地支持**预览段（`preview_ratio`）**，轻松做出「扣血残影」或「预计消耗」效果。

---

## 目录

| 章节                 | 说明                                     | 索引                                          |
| -------------------- | ---------------------------------------- | --------------------------------------------- |
| 组件构成             | 纯绘制组件，游戏与屏保均可直接用         | [组件构成](#组件构成)                         |
| 入门：画一条基础血条 | 创建、动态更新 `completed_ratio` 并绘制  | [入门：画一条基础血条](#入门画一条基础血条)   |
| 进阶：预览段与自定义外观 | 做出受伤残影条、自定义填充符号与对齐方向 | [进阶：预览段与自定义外观](#进阶预览段与自定义外观) |
| 常见注意点           | 比例范围与填充字符宽度                   | [常见注意点](#常见注意点)                     |

## 链接

| 说明                                 | 链接                                                     |
| ------------------------------------ | -------------------------------------------------------- |
| `widget.progressbar` 库 API 使用文档 | [widget.progressbar](../../../api/widget/progressbar.md) |
| `animation` 使用教程                 | [animation](../animation.md)                             |

---

## 组件构成

`widget.progressbar` 是**纯绘制组件**（不产生交互事件），固定单行高度，游戏与屏保会话中都可以自由绘制。

---

## 入门：画一条基础血条

```lua
local hp_bar = nil
local hp, max_hp = 75, 100

function Init(ctx)
  hp_bar = widget.progressbar.create(20, {
    completed_ratio = hp / max_hp,
    completed_fg = color.BRIGHT_GREEN,
    remaining_fg = color.GRAY,
  })
end

local function set_hp(new_hp)
  hp = math.max({ 0, math.min({ max_hp, new_hp }) })
  widget.progressbar.set(hp_bar, { completed_ratio = hp / max_hp })
end

function Render()
  draw.text(2, 2, "HP ")
  widget.progressbar.draw(hp_bar, 5, 2)
end
```

---

## 进阶：预览段与自定义外观

进度条分为三段：**已完成段（`completed`）**、**预览段（`preview`）**和**剩余段（`remaining`）**。例如玩家正准备释放一个消耗 20% 蓝量的技能，可以把即将扣掉的区间设成黄色预览段，或者搭配 `animation` 做平滑缓降的掉血白条：

```lua
local mp_bar = widget.progressbar.create(24, {
  completed_ratio = 0.6,
  preview_ratio = 0.8, -- 0.6 ~ 0.8 区间显示为预览段
  completed_fg = color.BRIGHT_BLUE,
  preview_fg = color.BRIGHT_YELLOW,
  remaining_fg = color.GRAY,
  completed_shape = "█",
  preview_shape = "▓",
  remaining_shape = "░",
})
```

还可以用 `fill_direction` 指定从左向右（`align.LEFT`）、从右向左（`align.RIGHT`）或从中间向两边展开（`align.CENTER`）。

---

## 常见注意点

- `completed_ratio` 与 `preview_ratio` 必须是 $[0, 1]$ 区间内的有限数字。
- 三个段落的形状字符（`*_shape`）都必须是**显示宽度为 1 的单个 Unicode 字符**。
