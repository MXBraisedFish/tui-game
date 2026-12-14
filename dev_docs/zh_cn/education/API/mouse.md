# `mouse` 库使用教程

## 前言

本文档介绍 `mouse` 库的原生鼠标事件开关与基本处理方式，说明 `mouse` 事件的坐标含义，以及在自由交互与纯键盘界面之间动态启停鼠标监听的方法。

---

## 目录

| 章节                     | 说明                                       | 索引                                              |
| ------------------------ | ------------------------------------------ | ------------------------------------------------- |
| 适用场景                 | 原生 `mouse` 事件与 `widget.hitbox` 的分工 | [适用场景](#适用场景)                             |
| 示例一：在画布上实时响应点击 | 逐步骤监听移动与左键按下，绘制跟随光标     | [示例一：在画布上实时响应点击](#示例一在画布上实时响应点击) |
| 示例二：按切片区分坐标与按需关闭 | 区分局部坐标与画布坐标，并在菜单中关闭鼠标 | [示例二：按切片区分坐标与按需关闭](#示例二按切片区分坐标与按需关闭) |
| 常见注意点               | 会话权限、高频合并与切片遮挡               | [常见注意点](#常见注意点)                         |

## 链接

| 说明                     | 链接                                        |
| ------------------------ | ------------------------------------------- |
| `mouse` 库 API 使用文档  | [mouse](../../api/mouse.md)                 |
| 事件协议规范             | [事件协议规范](../../format/EVENT.md)       |
| `widget.hitbox` 使用教程 | [widget.hitbox](./widget/hitbox.md)         |

---

## 适用场景

- **自由坐标交互**（画板涂鸦、任意格点选、自定义拖拽）：直接使用原生 `mouse` 事件（游戏默认已开启）。
- **固定矩形按钮交互**（菜单项、面板按钮）：优先使用 `widget.hitbox`，可自动获得悬停进入/离开与点击命中检测。

---

## 示例一：在画布上实时响应点击

本示例分三步监听鼠标移动与点击，并在画布上绘制实时指针。

### 步骤 1：定义指针位置与按下状态

```lua
local cursor_x, cursor_y = 0, 0 -- 鼠标当前所在格子坐标
local is_pressed = false        -- 左键是否处于按下状态
```

### 步骤 2：在 `HandleEvent` 中过滤画布鼠标事件

```lua
function HandleEvent(event)
  -- 仅处理命中画布（"base"）的鼠标事件
  if event.type == "mouse" and event.data.slice_id == "base" then
    cursor_x = event.data.x
    cursor_y = event.data.y
    if event.data.kind == "pressed" and event.data.button == "left" then
      is_pressed = true
    elseif event.data.kind == "released" and event.data.button == "left" then
      is_pressed = false
    end
  end
end
```

### 步骤 3：在 `Render` 中按状态绘制指针

```lua
function Init(ctx) end
function Update(dt) end
function UpdateFrame(dt, alpha) end

function Render()
  local glyph = is_pressed and "*" or "+"
  local fg = is_pressed and color.BRIGHT_RED or color.BRIGHT_YELLOW
  draw.text(cursor_x, cursor_y, glyph, { fg = fg, bold = true })
end
```

【需展示图】![示例一效果](../../image/edu_mouse_example_1.gif)

---

## 示例二：按切片区分坐标与按需关闭

画面存在多个图层切片时，可通过 `slice_id` 判断命中目标，并按需在纯键盘阶段关闭鼠标事件（关闭时会同时丢弃排队中的旧鼠标事件）：

```lua
local map_slice = nil

function HandleEvent(event)
  if event.type == "mouse" and event.data.kind == "scrolled" then
    -- x/y 相对命中目标左上角；relative_x/relative_y 始终相对画布左上角
    if event.data.slice_id == map_slice then
      debug.info("地图滚轮：" .. event.data.scroll .. " 切片坐标 (" ..
        tostring(event.data.x) .. "," .. tostring(event.data.y) .. ")")
    end
  end
end

-- 进入纯键盘菜单时关闭原生鼠标，返回游玩时再开启
local function set_mouse_enabled(enabled)
  if enabled then
    mouse.enable_mouse_event()
  else
    mouse.disable_mouse_event()
  end
end
```

**输出：**

```lua
```

---

## 常见注意点

- `mouse` 库**仅限游戏脚本使用**，屏保无法开启鼠标事件。
- 高频的 `moved` 与 `held` 事件在队列中会自动合并。
- 全部鼠标事件字段见文档⌊[事件协议规范-`mouse` 事件](../../format/EVENT.md#mouse-事件)⌉。
