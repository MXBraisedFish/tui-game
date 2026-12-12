# `effect` 库使用教程

## 前言

想给一整片区域做彩虹文字、受击闪白、CRT 扫描线暗淡、或者水波字符抖动，一个个算每个字的颜色会写到怀疑人生。`effect` 库提供**字符着色器**，让你对一块已经画好的矩形区域统一做「后期处理」。

---

## 目录

| 章节                       | 说明                                     | 索引                                            |
| -------------------------- | ---------------------------------------- | ----------------------------------------------- |
| 科普：字符着色器是如何工作的 | 一图看懂 `SLICE`/`CANVAS` 顺序与批处理机制 | [科普：字符着色器是如何工作的](#科普字符着色器是如何工作的) |
| 入门：临时区域染色特效     | 用 `effect.effect` 给一块区域加闪烁/渐变 | [入门：临时区域染色特效](#入门临时区域染色特效) |
| 进阶：复用着色器与读取字符快照 | 用 `effect.create`/`apply` 与 `effect.cells` | [进阶：复用着色器与读取字符快照](#进阶复用着色器与读取字符快照) |
| 常见注意点                 | 性能预算与返回字段规则                   | [常见注意点](#常见注意点)                       |

## 链接

| 说明                     | 链接                                        |
| ------------------------ | ------------------------------------------- |
| `effect` 库 API 使用文档 | [effect](../../api/effect.md)               |
| 字符着色器参数规范       | [字符着色器参数规范](../../format/EFFECT.md) |
| `slice` 使用教程         | [slice](./slice.md)                         |

---

## 科普：字符着色器是如何工作的

可以把 `effect` 理解成给终端画面贴「滤镜」。你圈定一个矩形区域，提供一个 `process(char)` 函数，渲染结束前程序会把区域里的每个字符格依次交给你修改：

![字符着色器作用域与批处理流程图](../../image/edu_effect_pipeline.svg)

掌握这三点就不会踩坑：

1. **两个作用域（`scope`）**：
   - `effect.SLICE`：在图层合成**之前**，只对某一个指定的图层切片生效（不影响其他切片）。
   - `effect.CANVAS`（默认）：等所有切片都合成到画布**之后**，对最终看到的整片画面做后期处理。
2. **先全读完、再统一写回**：处理一块区域时，你在回调里移动某个字符的坐标（比如全部向下挪一行），**不会**把还没轮到的下一行字符提前盖掉。
3. **只改你想改的字段**：`process(char)` 既可以直接改传入的 `char` 再 `return char`，也可以只返回一个包含少数改动字段的新表（省略的字段自动保留原样）。

---

## 入门：临时区域染色特效

用 `effect.effect` 在 `Render()` 里对一块区域做一次性后期处理，例如按行交替变暗做出复古扫描线效果：

```lua
function Render()
  draw.text(4, 2, "TUI GAME SHADER\nSCANLINE DEMO\nPIXEL RETRO")

  effect.effect(4, 2, 16, 3, {
    process = function(cell)
      if cell.relative_y % 2 == 1 then
        return { dim = true, fg = color.GRAY }
      end
      return { fg = color.BRIGHT_CYAN }
    end,
  })
end
```

---

## 进阶：复用着色器与读取字符快照

### 复用同一个着色器对象

如果同一套特效要每帧复用，或贴到画布的多个不同位置，在 `Init` 里用 `effect.create` 创建一次，每帧用 `effect.apply(id, x, y)` 贴上去即可：

```lua
local hit_flash = nil

function Init(ctx)
  -- 创建一个 10x4 的受击闪白着色器
  hit_flash = effect.create(10, 4, {
    scope = effect.CANVAS,
    process = function(cell)
      if cell.char ~= "" then
        return { fg = color.WHITE, bg = color.RED, bold = true }
      end
      return cell
    end,
  })
end

function Render()
  draw.text(10, 5, "[ BOSS ]")
  -- 仅在受击瞬间套用特效
  effect.apply(hit_flash, 10, 5)
end
```

### 读取上一帧的字符快照

`effect.cells(x, y, w, h)` 可以读取最近一帧渲染完成后某个区域的字符格信息（只读快照，常用于做像素读取或残影效果）：

```lua
local snapshot = effect.cells(4, 2, 10, 1)
debug.print("读取到格子数：" .. tostring(snapshot.n))
```

---

## 常见注意点

- 一帧里所有着色器回调**共用一份 `Render` 时间/指令预算**（75 ms / 20 万条指令），大面积全屏着色时请尽量保持 `process` 内部逻辑轻巧，避免在回调里做复杂循环或频繁拼大表。
- `char` 表完整 15 个字段定义见文档⌊[字符着色器参数规范](../../format/EFFECT.md)⌉。
