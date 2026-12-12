# `widget.hitbox` 库使用教程

## 前言

想在终端里做可点击的按钮、卡牌或可拖拽的面板，自己算鼠标坐标是否落进矩形虽然可行，但一多起来非常繁琐。`widget.hitbox` 帮你创建一个透明的「鼠标响应区域」，悬停、点击、滚轮、拖拽都会自动转成干净的 `hitbox` 事件发给你。

---

## 目录

| 章节                   | 说明                                     | 索引                                            |
| ---------------------- | ---------------------------------------- | ----------------------------------------------- |
| 科普：组件构成与层级关系 | 认识绘制、交互、图层切片三类组件与命中顺序 | [科普：组件构成与层级关系](#科普组件构成与层级关系) |
| 入门：做一个带悬停高亮的按钮 | 结合 `draw` 与 `hitbox` 事件实现交互按钮 | [入门：做一个带悬停高亮的按钮](#入门做一个带悬停高亮的按钮) |
| 进阶：开启拖拽与事件穿透 | 使用 `drag_event` 与 `event_passthrough` | [进阶：开启拖拽与事件穿透](#进阶开启拖拽与事件穿透) |
| 常见注意点             | 每帧需调用 `draw` 才参与命中             | [常见注意点](#常见注意点)                       |

## 链接

| 说明                            | 链接                                               |
| ------------------------------- | -------------------------------------------------- |
| `widget.hitbox` 库 API 使用文档 | [widget.hitbox](../../../api/widget/hitbox.md)     |
| 事件协议规范                    | [事件协议规范](../../../format/EVENT.md)           |
| `slice` 使用教程                | [slice](../slice.md)                               |

---

## 科普：组件构成与层级关系

TUI GAME 的 7 个 `widget.*` 组件分别由「绘制组件」「交互组件」「图层切片组件」三种基础能力组合而成。`widget.hitbox` 属于 **绘制组件 + 交互组件**：

![组件构成与层级交互示意图](../../../image/edu_widget_architecture.svg)

记住两条层级规则：
- 组件没有独立 `layer`，它画在哪个表面（画布 `"base"`、某个 `slice` 或 `scrollbox`），层级与裁剪就跟谁走。
- 同一个表面内，后调用 `draw` 的交互组件显示在上层、也会更优先命中鼠标。

---

## 入门：做一个带悬停高亮的按钮

`widget.hitbox` 本身是透明不可见的，通常和 `draw.stroke_rect` / `draw.text` 叠在同一个位置使用：

```lua
local start_btn = nil
local is_hover = false

function Init(ctx)
  start_btn = widget.hitbox.create(14, 3)
end

function HandleEvent(event)
  if event.type == "hitbox" and event.data.id == start_btn then
    if event.data.kind == "hover_entered" then
      is_hover = true
    elseif event.data.kind == "hover_left" then
      is_hover = false
    elseif event.data.kind == "pressed" and event.data.button == "left" then
      debug.info("点击了开始按钮！")
    end
  end
end

function Update(dt) end
function UpdateFrame(dt, alpha) end

function Render()
  local fg = is_hover and color.BRIGHT_YELLOW or color.WHITE
  draw.stroke_rect(4, 2, 14, 3, { fg = fg, border_chars = char.ROUNDED_LINE })
  draw.text(6, 3, "开始游戏", { fg = fg })
  -- 叠上同样大小的鼠标响应区域
  widget.hitbox.draw(start_btn, 4, 2)
end
```

---

## 进阶：开启拖拽与事件穿透

如果想拖动一个面板，创建时开启 `drag_event = true`，在 `event.data.kind == "dragged"` 时累加 `dx`/`dy` 即可：

```lua
local panel_x, panel_y = 6, 3
local drag_zone = widget.hitbox.create(16, 1, { drag_event = true })

function HandleEvent(event)
  if event.type == "hitbox" and event.data.id == drag_zone and event.data.kind == "dragged" then
    panel_x = panel_x + event.data.dx
    panel_y = panel_y + event.data.dy
  end
end
```

如果两个响应区上下重叠，希望上面那个响应完后也让下面那个同时收到事件，给上层设置 `event_passthrough = true`。

---

## 常见注意点

- 只有**当帧调用了 `widget.hitbox.draw`** 的响应区才会参与鼠标命中；停止绘制后会自动退出交互。
- 屏保会话不接收 `hitbox` 事件。
- 完整事件类型与坐标说明见文档⌊[事件协议规范-`hitbox` 事件](../../../format/EVENT.md#hitbox-事件)⌉。
