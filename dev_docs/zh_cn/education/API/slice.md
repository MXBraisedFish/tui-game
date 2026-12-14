# `slice` 库使用教程

## 前言

本文档介绍画布与图层切片的核心概念，以及 `slice` 库的创建、绘制、层级管理与事件穿透用法，通过三个示例展示弹窗构建、多图层叠放与动态移动切换。

---

## 目录

| 章节                       | 说明                                         | 索引                                              |
| -------------------------- | -------------------------------------------- | ------------------------------------------------- |
| 科普：画布、图层切片与层级 | 分清画布 `"base"`、图层切片、局部坐标与遮挡  | [科普：画布图层切片与层级](#科普画布图层切片与层级) |
| 示例一：构建居中的独立弹窗 | 逐步骤创建切片、局部绘制并居中摆放           | [示例一：构建居中的独立弹窗](#示例一构建居中的独立弹窗) |
| 示例二：多层界面叠加与置顶 | 管理地图、HUD 与浮层的 `layer` 顺序与穿透    | [示例二：多层界面叠加与置顶](#示例二多层界面叠加与置顶) |
| 示例三：动态移动与显隐控制 | 不重画切片内容，仅靠改坐标与条件 `draw` 控场 | [示例三：动态移动与显隐控制](#示例三动态移动与显隐控制) |
| 常见注意点                 | 每帧需调用 `slice.draw` 及对象名额回收       | [常见注意点](#常见注意点)                         |

## 链接

| 说明                    | 链接                                         |
| ----------------------- | -------------------------------------------- |
| `slice` 库 API 使用文档 | [slice](../../api/slice.md)                  |
| `draw` 使用教程         | [draw](./draw.md)                            |
| `align` 使用教程        | [align](./align.md)                          |
| 模组脚本开发安全限制    | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 科普：画布、图层切片与层级

在 TUI GAME 中，绘制目标分为两类：

- **画布（默认 ID `"base"`）**：程序提供的主绘制区域，固定处于最底层，尺寸随窗口变化，不可删除或移动。未传 `slice_id` 的绘制与组件默认落在画布上。
- **图层切片（由 `slice.create` 创建）**：开发者创建的独立矩形绘制表面，拥有固定宽高、独立的 `(0, 0)` 局部坐标系、背景色与层级号（`layer`）。

![画布与图层切片层级示意图](../../image/edu_slice_layers.svg)

核心规则：
1. **合成顺序**：先画画布，再按 `layer` 从小到大依次叠加各图层切片，越出画布边界的部分自动裁剪。
2. **局部坐标**：向切片内部绘图时传入 `slice_id = id`，只需关心切片内部 `(0, 0)` 坐标；整体移动时仅修改 `slice.draw(id, x, y)` 即可。
3. **交互遮挡**：切片可见区域默认拦截下方鼠标与组件事件；纯装饰浮层可设置 `event_passthrough = true` 放行事件。

---

## 示例一：构建居中的独立弹窗

本示例分三步创建一个独立弹窗图层切片，并将其居中显示在画布上。

### 步骤 1：在 `Init` 中创建图层切片

```lua
local popup = nil
local show_popup = true

function Init(ctx)
  -- 创建 26x7、蓝底、层级为 10 的弹窗图层切片
  popup = slice.create(26, 7, {
    bg = color.BLUE,
    layer = 10,
  })
end
```

### 步骤 2：向切片内部绘制边框与居中标题

```lua
local function draw_popup_content()
  -- 注意：以下坐标均相对 popup 自身左上角 (0, 0)
  draw.stroke_rect(0, 0, 26, 7, {
    slice_id = popup,
    fg = color.BRIGHT_CYAN,
    bg = color.BLUE,
    border_chars = char.ROUNDED_LINE,
  })
  local title = "发现宝箱！"
  local tx = align.resolve_x(measurement.get_text_width(title), align.CENTER, { slice_id = popup })
  draw.text(tx, 3, title, { slice_id = popup, fg = color.BRIGHT_YELLOW, bg = color.BLUE })
end
```

### 步骤 3：在 `Render` 中将切片居中放到画布上

```lua
function Render()
  draw.text(2, 1, "底层游戏画布内容")
  if show_popup then
    draw_popup_content()
    -- 计算弹窗在画布上的居中坐标并提交显示
    local px, py = align.resolve_rect(26, 7, align.CENTER, align.CENTER)
    slice.draw(popup, px, py)
  end
end
```

【需展示图】![示例一效果](../../image/edu_slice_example_1.png)

---

## 示例二：多层界面叠加与置顶

通过不同的 `layer` 数值区分 HUD、弹窗与穿透装饰层，并在运行时使用 `slice.set` 动态调整层级：

```lua
local hud_slice = nil
local bag_slice = nil
local badge_slice = nil

function Init(ctx)
  hud_slice = slice.create(30, 3, { bg = color.BLACK, layer = 1 })
  bag_slice = slice.create(24, 10, { bg = color.BLUE, layer = 5 })
  -- 透明背景 + 允许事件穿透的纯文字水印层
  badge_slice = slice.create(16, 1, {
    bg = color.TRANSPARENT,
    layer = 100,
    event_passthrough = true,
  })
end

-- 将背包窗口动态提到 HUD 与其他面板上方
local function bring_bag_to_front()
  slice.set(bag_slice, { layer = 50 })
end
```

---

## 示例三：动态移动与显隐控制

因为切片内部坐标与画布位置解耦，制作侧边栏滑入/滑出或按开关显示界面时，只需要调整 `slice.draw` 的坐标或决定是否调用它：

```lua
local sidebar = nil
local sidebar_x = -20 -- 初始隐藏在画布左侧之外（越界部分自动裁剪）
local target_x = 0

function Init(ctx)
  sidebar = slice.create(20, 14, { bg = color.BLACK, layer = 20 })
end

function Update(dt)
  -- 每帧向目标位置平滑逼近
  if sidebar_x < target_x then
    sidebar_x = math.min({ target_x, sidebar_x + 40 * dt })
  end
end

function Render()
  draw.stroke_rect(0, 0, 20, 14, { slice_id = sidebar, fg = color.CYAN })
  draw.text(2, 2, "快捷菜单", { slice_id = sidebar, fg = color.BRIGHT_WHITE })
  -- 即使 x 为负数也合法，位于画布外的部分会自动裁剪
  slice.draw(sidebar, math.round(sidebar_x), 2)
end
```

【需展示图】![示例三效果](../../image/edu_slice_example_3.gif)

---

## 常见注意点

- 图层切片须在每一帧 `Render()` 中调用 `slice.draw(id, x, y)` 才会显示；未调用的帧自动隐藏。
- 画布（`"base"`）不属于用户创建的切片，不计入 `slice.count()` / `slice.list()`，也不可被 `slice.set` 或 `slice.delete`。
- 普通图层切片不支持互相嵌套；单会话上限 **1024** 个切片。
