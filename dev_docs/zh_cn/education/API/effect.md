# `effect` 库使用教程

## 前言

本文档介绍 `effect` 库的字符着色器工作机制与适用边界，对比终端字符着色与图形界面像素着色器的差异，并通过三个示例展示临时区域特效、复用着色器对象与读取上一帧字符快照的用法。

---

## 目录

| 章节                           | 说明                                           | 索引                                                |
| ------------------------------ | ---------------------------------------------- | --------------------------------------------------- |
| 科普：终端着色器与图形着色器的区别 | 理解离散字符格与连续像素的本质差异及执行流程   | [科普：终端着色器与图形着色器的区别](#科普终端着色器与图形着色器的区别) |
| 示例一：制作复古扫描线临时特效 | 逐步骤用 `effect.effect` 对区域做隔行暗淡染色  | [示例一：制作复古扫描线临时特效](#示例一制作复古扫描线临时特效) |
| 示例二：复用着色器与局部切片着色 | 用 `effect.create` / `apply` 与 `effect.SLICE` | [示例二：复用着色器与局部切片着色](#示例二复用着色器与局部切片着色) |
| 示例三：字符位移与读取帧快照   | 偏移字符坐标并用 `effect.cells` 读取上一帧内容 | [示例三：字符位移与读取帧快照](#示例三字符位移与读取帧快照) |
| 常见注意点                     | Render 预算共享与返回字段校验                  | [常见注意点](#常见注意点)                           |

## 链接

| 说明                     | 链接                                         |
| ------------------------ | -------------------------------------------- |
| `effect` 库 API 使用文档 | [effect](../../api/effect.md)                |
| 字符着色器参数规范       | [字符着色器参数规范](../../format/EFFECT.md) |
| `slice` 使用教程         | [slice](./slice.md)                          |

---

## 科普：终端着色器与图形着色器的区别

在传统图形界面（GUI）游戏中，着色器运行在 GPU 上，可以对数百万个**连续像素**并行执行模糊、抗锯齿、漫反射光影等连续视觉运算。而终端字符界面（TUI）有两点根本限制：

| 对比维度 | 图形界面（GUI）像素着色器 | 终端界面（TUI）字符着色器（`effect`） |
| -------- | ------------------------- | ------------------------------------- |
| 最小单位 | 连续像素点，分辨率高      | 离散等宽字符格，每格仅能放 1 个字形与样式 |
| 执行方式 | GPU 大规模并行渲染        | 渲染阶段按区域逐格调用 Lua 回调函数   |
| 擅长效果 | 高斯模糊、光影、扭曲、抗锯齿 | 区域染色渐变、受击闪白、扫描线、字符抖动 |

因此 `effect` 不能实现像素级连续滤镜，它的设计目标是对终端里已经画好的字符格区域做批量后期处理：

![字符着色器作用域与批处理流程图](../../image/edu_effect_pipeline.svg)

核心机制：
1. **`effect.SLICE` 先于合成，`effect.CANVAS` 后于合成**：只影响单个弹窗就用 `SLICE`，影响整片最终画面就用 `CANVAS`（默认）。
2. **先全量读原格、算完统一写回**：修改某个字符的坐标不会把同一批里尚未处理到的邻居提前覆盖掉。
3. **`process` 自定义函数约定**：
   - **传入参数（固定 1 个）**：`(cell)` —— 当前字符格属性表（含 `char`、`x`、`y`、`relative_x`、`relative_y`、`fg`、`bg` 与 8 个样式布尔字段）。
   - **返回值（1 个）**：须返回 **1 个不带元表的纯表**（拒绝未知字段）；省略的字段自动保留原格内容，也可直接原地修改传入的 `cell` 后返回。

---

## 示例一：制作复古扫描线临时特效

本示例分两步用 `effect.effect` 给一块文本区域叠加隔行变暗的复古扫描线效果。

### 步骤 1：先在画布上绘制原始内容

```lua
local function draw_banner()
  draw.text(4, 2, "TUI GAME SHADER\nSCANLINE EFFECT\nTERMINAL GRAPHICS")
end
```

### 步骤 2：提交临时着色器按相对行号隔行着色

```lua
function Render()
  draw_banner()
  -- 选中 (4, 2) 起始、宽 18 高 3 的区域执行逐格处理
  effect.effect(4, 2, 18, 3, {
    process = function(cell)
      -- relative_y 为相对着色器区域顶部的行号（0, 1, 2...）
      if cell.relative_y % 2 == 1 then
        return { dim = true, fg = color.GRAY }
      end
      return { fg = color.BRIGHT_CYAN, bold = true }
    end,
  })
end
```

【需展示图】![示例一效果](../../image/edu_effect_example_1.png)

---

## 示例二：复用着色器与局部切片着色

需要每帧重复使用同一套效果（或仅对某个图层切片生效而不波及背景）时，在 `Init` 中通过 `effect.create` 预创建，再在 `Render` 中用 `effect.apply` 应用：

```lua
local panel_slice = nil
local hit_flash = nil
local flash_active = false

function Init(ctx)
  panel_slice = slice.create(14, 5, { bg = color.BLUE, layer = 5 })
  -- 创建仅作用于指定图层切片（effect.SLICE）的受击闪白着色器
  hit_flash = effect.create(14, 5, {
    scope = effect.SLICE,
    process = function(cell)
      if cell.char ~= "" then
        return { fg = color.WHITE, bg = color.RED, bold = true }
      end
      return cell
    end,
  })
end

function Render()
  draw.text(2, 2, "[ BOSS HP ]", { slice_id = panel_slice })
  slice.draw(panel_slice, 10, 4)

  -- 受击期间把着色器贴到 panel_slice 上，不会误染底层画布
  if flash_active then
    effect.apply(hit_flash, 0, 0, { slice_id = panel_slice })
  end
end
```

【需展示图】![示例二效果](../../image/edu_effect_example_2.png)

---

## 示例三：字符位移与读取帧快照

可以在 `process` 中通过调整 `relative_x` / `relative_y` 实现局部字符抖动；也可以用 `effect.cells` 读取上一完成帧中某片区域的字符格快照（只读）：

```lua
local shake_tick = 0

function Update(dt)
  shake_tick = shake_tick + 1
end

function Render()
  draw.text(6, 4, "WARNING!")
  -- 1. 仅对非空字符交替上下偏移 1 格（先全量读完原格再写回，互不覆盖）
  effect.effect(6, 4, 8, 1, {
    process = function(cell)
      if cell.char ~= "" then
        local offset = ((cell.relative_x + shake_tick) % 2 == 0) and 0 or 1
        return { relative_y = cell.relative_y + offset, fg = color.BRIGHT_RED }
      end
      return cell
    end,
  })

  -- 2. 读取上一完成帧中 (6, 4) 起 8x1 区域的最终字符快照
  local cells = effect.cells(6, 4, 8, 1)
  if cells.n > 0 then
    debug.print("首个快照字符：" .. cells[1].char)
  end
end
```

【需展示图】![示例三效果](../../image/edu_effect_example_3.gif)

**输出：**

```lua
```

> **坐标修改优先级**：在 `process` 返回字符格表时，x 轴（`x` / `relative_x`）与 y 轴（`y` / `relative_y`）会分别独立判定。若同一轴同时修改了绝对坐标和相对坐标，**以绝对坐标（`x` / `y`）的变化值为准**，该轴的 `relative_x` / `relative_y` 会被忽略；仅当对应轴的绝对坐标省略或保持原值未变时，相对坐标的改动才会生效。因此原地修改 `cell.relative_y` 而不改动 `cell.y` 时，`relative_y` 可以正常生效。

---

## 常见注意点

- **坐标优先级**：同一轴同时修改 `x`/`relative_x` 或 `y`/`relative_y` 时，一律以绝对坐标（`x` / `y`）的变化值为准；详尽规则见文档⌊[字符着色器参数规范-`char` 字符格表结构](../../format/EFFECT.md#char-字符格表结构)⌉。
- **执行阶段与预算**：同帧内所有着色器回调执行在独立的 `Effect` 阶段，**共享同一份 `Render` 执行预算**（75 ms / 20 万条指令），且不可在 `process` 内调用 `frame.set_target_fps` 或 `frame.reset_target_fps`。
- `process` 返回的 `char` 须为 `""` 或单个显示宽度 $> 0$ 的非控制字形；完整 15 个字段定义见文档⌊[字符着色器参数规范](../../format/EFFECT.md)⌉。
