# `mouse` 库使用教程

## 前言

`mouse` 库用来开关原生鼠标事件（`mouse`）。游戏启动时原生鼠标事件默认就是开启的，你可以直接拿到点击、移动、拖拽与滚轮信息，也可以在不需要时随时关掉。

---

## 目录

| 章节                 | 说明                                     | 索引                                          |
| -------------------- | ---------------------------------------- | --------------------------------------------- |
| 什么时候用原生鼠标   | 原生 `mouse` 事件与 `widget.hitbox` 的区别 | [什么时候用原生鼠标](#什么时候用原生鼠标)     |
| 入门：跟随鼠标画光标 | 监听移动与点击事件，在画布上实时响应     | [入门：跟随鼠标画光标](#入门跟随鼠标画光标)   |
| 进阶：区分坐标与按需关闭 | 区分 `x`/`y`、`relative_x`/`relative_y` 与按需关闭 | [进阶：区分坐标与按需关闭](#进阶区分坐标与按需关闭) |
| 常见注意点           | 会话权限与图层遮挡关系                   | [常见注意点](#常见注意点)                     |

## 链接

| 说明                    | 链接                                              |
| ----------------------- | ------------------------------------------------- |
| `mouse` 库 API 使用文档 | [mouse](../../api/mouse.md)                       |
| 事件协议规范            | [事件协议规范](../../format/EVENT.md)             |
| `widget.hitbox` 使用教程 | [widget.hitbox](./widget/hitbox.md)              |

---

## 什么时候用原生鼠标

- **自由绘图、拖拽棋子、任意位置点击**：用原生 `mouse` 事件最灵活，画布上任何格子的鼠标动作都会直接发给你。
- **按钮、菜单项等固定区域交互**：更推荐用 `widget.hitbox`，它会自动帮你算悬停进入/离开和点击命中，省去手写矩形判断的麻烦。

---

## 入门：跟随鼠标画光标

游戏启动后不需要额外调用开启方法，直接在 `HandleEvent` 里监听 `event.type == "mouse"` 即可：

```lua
local cursor_x, cursor_y = 0, 0
local clicking = false

function Init(ctx)
end

function HandleEvent(event)
  if event.type == "mouse" and event.data.slice_id == "base" then
    cursor_x = event.data.x
    cursor_y = event.data.y
    if event.data.kind == "pressed" and event.data.button == "left" then
      clicking = true
    elseif event.data.kind == "released" and event.data.button == "left" then
      clicking = false
    end
  end
end

function Update(dt) end
function UpdateFrame(dt, alpha) end

function Render()
  local ch = clicking and "*" or "+"
  draw.text(cursor_x, cursor_y, ch, { fg = color.BRIGHT_YELLOW })
end
```

---

## 进阶：区分坐标与按需关闭

当画面上叠了多个图层切片时，鼠标一次点击可能同时命中切片和下方的画布（取决于切片是否开启穿透）：

- `event.data.slice_id`：告诉你是命中了画布（`"base"`）还是某个图层切片 ID。
- `event.data.x` / `event.data.y`：相对**当前命中目标左上角**的坐标。
- `event.data.relative_x` / `event.data.relative_y`：相对**画布左上角**的坐标。

如果当前处于纯键盘菜单阶段、不想处理任何鼠标事件，可以关闭原生鼠标（同时会丢弃尚未投递的鼠标事件）：

```lua
mouse.disable_mouse_event()
-- 需要恢复时：
mouse.enable_mouse_event()
```

---

## 常见注意点

- `mouse` 库**仅限游戏脚本使用**，屏保无法开启鼠标事件。
- 鼠标移动（`moved`）与按住（`held`）属于高频事件，程序会自动做同帧合并。
- `mouse` 事件全部字段与滚轮/拖拽说明见文档⌊[事件协议规范-`mouse` 事件](../../format/EVENT.md#mouse-事件)⌉。
