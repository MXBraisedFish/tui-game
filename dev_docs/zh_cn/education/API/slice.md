# `slice` 库使用教程

## 前言

画面元素一多——地图、状态栏、背包弹窗、伤害飘字叠在一起——全画在同一张画布上不仅坐标难算，还容易互相覆盖或点错按钮。`slice` 库让你像作图软件的「图层」一样，创建独立的**图层切片**来分层管理画面与交互。

---

## 目录

| 章节                       | 说明                                     | 索引                                            |
| -------------------------- | ---------------------------------------- | ----------------------------------------------- |
| 科普：画布、图层切片与层级 | 一图看懂画布 `"base"`、切片坐标与层级遮挡 | [科普：画布图层切片与层级](#科普画布图层切片与层级) |
| 入门：做一个居中的独立弹窗 | 创建切片、往切片里画内容、再把切片放到画布 | [入门：做一个居中的独立弹窗](#入门做一个居中的独立弹窗) |
| 进阶：多层叠加与事件穿透   | 控制 `layer` 顺序与 `event_passthrough`  | [进阶：多层叠加与事件穿透](#进阶多层叠加与事件穿透) |
| 常见注意点                 | 别忘每帧 `slice.draw` 与及时回收切片     | [常见注意点](#常见注意点)                       |

## 链接

| 说明                    | 链接                                        |
| ----------------------- | ------------------------------------------- |
| `slice` 库 API 使用文档 | [slice](../../api/slice.md)                 |
| `draw` 使用教程         | [draw](./draw.md)                           |
| `align` 使用教程        | [align](./align.md)                         |
| 模组脚本开发安全限制    | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 科普：画布、图层切片与层级

在 TUI GAME 的渲染体系里，有两个必须分清的概念：

- **画布（默认 ID `"base"`）**：程序提供的主绘制区域，位于所有图层最底层，尺寸随窗口变化，不可删除或移动。所有 `draw.*` / `widget.*.draw` 不传 `slice_id` 时，默认都画在画布上。
- **图层切片（`slice.create` 创建）**：由你创建的独立矩形小画布。它有自己固定的宽高、独立的 `(0, 0)` 局部坐标系、背景色和层级编号（`layer`）。

![画布与图层切片层级示意图](../../image/edu_slice_layers.svg)

记住三条核心规则就能彻底玩转图层切片：

1. **高层盖低层**：渲染时先画画布，再按 `layer` 从小到大依次叠加各个切片；超出画布边界的部分会被自动裁剪。
2. **局部坐标系**：往切片里画东西时传 `slice_id = my_slice`，坐标 `(0, 0)` 就是该切片自己的左上角。之后你想把整个弹窗挪到屏幕任何位置，只需改 `slice.draw(my_slice, x, y)` 这一行！
3. **默认遮挡鼠标**：上层切片的可见区域默认会拦住鼠标事件，防止点弹窗时误点到背后的地图按钮；如果这个切片只是纯装饰浮层（如飘字/水印），设 `event_passthrough = true` 即可放行事件。

---

## 入门：做一个居中的独立弹窗

```lua
local popup = nil
local show_popup = true

function Init(ctx)
  -- 创建一个 26x7、蓝底的弹窗图层切片
  popup = slice.create(26, 7, {
    bg = color.BLUE,
    layer = 10,
  })
end

function Render()
  -- 底层画布内容
  draw.text(2, 1, "这是底层游戏地图区域")

  if show_popup then
    -- 1. 往切片内部绘制（使用切片局部坐标）
    draw.stroke_rect(0, 0, 26, 7, {
      slice_id = popup,
      fg = color.BRIGHT_CYAN,
      bg = color.BLUE,
      border_chars = char.ROUNDED_LINE,
    })
    local title = "发现宝箱！"
    local tx = align.resolve_x(measurement.get_text_width(title), align.CENTER, { slice_id = popup })
    draw.text(tx, 3, title, { slice_id = popup, fg = color.BRIGHT_YELLOW, bg = color.BLUE })

    -- 2. 把整个切片居中摆放到画布上
    local px, py = align.resolve_rect(26, 7, align.CENTER, align.CENTER)
    slice.draw(popup, px, py)
  end
end
```

---

## 进阶：多层叠加与事件穿透

通过 `slice.set` 可以动态调整切片的 `layer`（置顶/置底）、大小或穿透状态：

```lua
-- 创建一个纯提示水印层，允许鼠标直接穿透到底层
local watermark = slice.create(20, 1, {
  bg = color.TRANSPARENT,
  layer = 100,
  event_passthrough = true,
})

-- 动态把某个窗口切片提到最上层
slice.set(popup, { layer = 50 })
```

---

## 常见注意点

- 创建切片后，**必须在每一帧 `Render()` 中调用 `slice.draw(id, x, y)`** 才会显示在画布上；哪一帧不调用，那一帧就自动隐藏。
- 画布（`"base"`）不是用户创建的切片，不会计入 `slice.count()` / `slice.list()`，也不能被 `slice.set` 或 `slice.delete`。
- 普通切片之间不支持互相嵌套；单会话最多创建 **1024** 个切片，不再使用的临时切片记得 `slice.delete(id)`。
