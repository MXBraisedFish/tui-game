# `widget.hitbox` 库使用教程

## 前言

本文档介绍 `widget.hitbox` 鼠标响应区域的构成、层级规则与事件处理方式，通过三个示例展示悬停按钮、面板拖拽以及重叠区域事件穿透的常见用法。

---

## 目录

| 章节                       | 说明                                         | 索引                                              |
| -------------------------- | -------------------------------------------- | ------------------------------------------------- |
| 科普：组件构成与层级关系   | 认识三类组件构成与自顶向下的命中顺序         | [科普：组件构成与层级关系](#科普组件构成与层级关系) |
| 示例一：制作带悬停高亮的按钮 | 逐步骤组合边框绘制与 `hitbox` 悬停/点击事件  | [示例一：制作带悬停高亮的按钮](#示例一制作带悬停高亮的按钮) |
| 示例二：实现可拖拽的面板标题栏 | 开启 `drag_event` 并按 `dx`/`dy` 更新坐标   | [示例二：实现可拖拽的面板标题栏](#示例二实现可拖拽的面板标题栏) |
| 示例三：管理重叠区域与事件穿透 | 使用 `event_passthrough` 控制上下层共同响应 | [示例三：管理重叠区域与事件穿透](#示例三管理重叠区域与事件穿透) |
| 常见注意点                 | 当帧 `draw` 参与命中及屏保限制               | [常见注意点](#常见注意点)                         |

## 链接

| 说明                            | 链接                                           |
| ------------------------------- | ---------------------------------------------- |
| `widget.hitbox` 库 API 使用文档 | [widget.hitbox](../../../api/widget/hitbox.md) |
| 事件协议规范                    | [事件协议规范](../../../format/EVENT.md)       |
| `slice` 使用教程                | [slice](../slice.md)                           |

---

## 科普：组件构成与层级关系

TUI GAME 的 7 个组件由「绘制组件」「交互组件」「图层切片组件」三种基础能力组合而成。`widget.hitbox` 属于 **绘制组件 + 交互组件**：

![组件构成与层级交互示意图](../../../image/edu_widget_architecture.svg)

- 组件层级与裁剪边界随所属表面（画布 `"base"`、图层切片或滚动框）决定。
- 同一表面内，后调用 `draw` 的组件位于上层并优先命中鼠标。

---

## 示例一：制作带悬停高亮的按钮

本示例分三步将透明的 `hitbox` 区域与可见边框叠加，实现支持悬停高亮与左键点击的按钮。

### 步骤 1：在 `Init` 中创建与按钮同尺寸的响应区域

```lua
local start_btn = nil
local is_hover = false

function Init(ctx)
  -- 创建 14 列 × 3 行的透明鼠标响应区域
  start_btn = widget.hitbox.create(14, 3)
end
```

### 步骤 2：在 `HandleEvent` 中响应进入、离开与点击事件

```lua
function HandleEvent(event)
  if event.type == "hitbox" and event.data.id == start_btn then
    if event.data.kind == "hover_entered" then
      is_hover = true
    elseif event.data.kind == "hover_left" then
      is_hover = false
    elseif event.data.kind == "pressed" and event.data.button == "left" then
      debug.info("触发开始游戏")
    end
  end
end
```

### 步骤 3：在 `Render` 中同位置绘制外观与响应区

```lua
function Update(dt) end
function UpdateFrame(dt, alpha) end

function Render()
  local fg = is_hover and color.BRIGHT_YELLOW or color.WHITE
  draw.stroke_rect(4, 2, 14, 3, { fg = fg, border_chars = char.ROUNDED_LINE })
  draw.text(6, 3, "开始游戏", { fg = fg })
  -- 将响应区域绘制到与按钮完全重合的位置
  widget.hitbox.draw(start_btn, 4, 2)
end
```

【需展示图】![示例一效果](../../../image/edu_widget_hitbox_example_1.gif)

**输出：**

```lua
```

---

## 示例二：实现可拖拽的面板标题栏

开启 `drag_event = true` 后，按住鼠标拖动响应区时会收到带位移量 `dx`/`dy` 的 `dragged` 事件：

```lua
local panel_x, panel_y = 6, 3
local drag_bar = nil

function Init(ctx)
  -- 仅在需要拖拽时开启 drag_event，减少无关事件开销
  drag_bar = widget.hitbox.create(18, 1, { drag_event = true })
end

function HandleEvent(event)
  if event.type == "hitbox" and event.data.id == drag_bar and event.data.kind == "dragged" then
    panel_x = panel_x + event.data.dx
    panel_y = panel_y + event.data.dy
  end
end

function Render()
  draw.stroke_rect(panel_x, panel_y, 18, 6, { border_chars = char.LINE })
  draw.text(panel_x + 2, panel_y, "[ 拖动标题栏 ]", { fg = color.BRIGHT_CYAN })
  widget.hitbox.draw(drag_bar, panel_x, panel_y)
end
```

【需展示图】![示例二效果](../../../image/edu_widget_hitbox_example_2.gif)

---

## 示例三：管理重叠区域与事件穿透

当大区域（如整张卡牌）内部又叠了局部热区（如预览图标）时，给上层热区设置 `event_passthrough = true`，即可在响应自身的同时允许鼠标事件继续落到下层卡牌：

```lua
local card_zone = widget.hitbox.create(16, 8)
local badge_zone = widget.hitbox.create(4, 2, {
  hover_move_event = true,
  event_passthrough = true, -- 允许悬停与点击穿透到下方的 card_zone
})

function Render()
  widget.hitbox.draw(card_zone, 4, 2)
  -- 后绘制的 badge_zone 位于上层，命中后仍会向下传递给 card_zone
  widget.hitbox.draw(badge_zone, 15, 2)
end
```

【需展示图】![示例三效果](../../../image/edu_widget_hitbox_example_3.png)

---

## 常见注意点

- 只有当帧调用了 `widget.hitbox.draw` 的响应区域才会参与鼠标命中；停止绘制或窗口失焦时自动取消指针捕获。
- 屏保会话不接收 `hitbox` 事件；完整事件类型见文档⌊[事件协议规范-`hitbox` 事件](../../../format/EVENT.md#hitbox-事件)⌉。
