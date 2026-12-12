# `widget.table` 库使用教程

## 前言

做排行榜、背包属性对比、商店价目表时，手动拿空格拼对齐既累又容易被中文宽字符撑歪。`widget.table` 专门用来把二维数组自动排成带边框、列对齐、支持换行与超宽跑马灯滚动的精美表格。

---

## 目录

| 章节                 | 说明                                     | 索引                                          |
| -------------------- | ---------------------------------------- | --------------------------------------------- |
| 组件构成             | 纯绘制组件，支持富文本与自动排版         | [组件构成](#组件构成)                         |
| 入门：画一张排行榜表格 | 传入二维数组，自动计算列宽并绘制         | [入门：画一张排行榜表格](#入门画一张排行榜表格) |
| 进阶：精细对齐、限宽换行与动态更新 | `align`、`max_width` 与 `widget.table.set` | [进阶：精细对齐限宽换行与动态更新](#进阶精细对齐限宽换行与动态更新) |
| 常见注意点           | 纯表要求与单元格上限                     | [常见注意点](#常见注意点)                     |

## 链接

| 说明                           | 链接                                             |
| ------------------------------ | ------------------------------------------------ |
| `widget.table` 库 API 使用文档 | [widget.table](../../../api/widget/table.md)     |
| 表格组件参数规范               | [表格组件参数规范](../../../format/WIDGET_TABLE.md) |
| 富文本语法                     | [富文本语法](../../../format/RICH_TEXT.md)       |

---

## 组件构成

`widget.table` 是**纯绘制组件**（不产生交互事件），支持在单元格里直接使用 `f%` 富文本给表头或数值上色，游戏与屏保均可直接使用。

---

## 入门：画一张排行榜表格

```lua
local rank_table = nil

function Init(ctx)
  rank_table = widget.table.create({
    { "f%<fg:bright_yellow><b>排名</b></fg>", "f%<fg:bright_yellow><b>玩家</b></fg>", "f%<fg:bright_yellow><b>分数</b></fg>" },
    { 1, "Alice", 9800 },
    { 2, "Bob",   7450 },
    { 3, "Carol", 6120 },
  })
end

function Update(dt) end
function UpdateFrame(dt, alpha) end

function Render()
  widget.table.draw(rank_table, 4, 2)
end
```

---

## 进阶：精细对齐、限宽换行与动态更新

通过 `align` 可以分别设置全局、某一行、某一列或单个单元格的对齐方式（优先级 `cells > rows > cols > default`）；通过 `max_width` 限制某些列的宽度，既可以自动换行（`auto_wrap = true`），也可以关掉换行让超长文字自动水平滚动（`overflow_scroll = true`）：

```lua
local shop_table = widget.table.create({
  { "道具", "价格", "效果说明" },
  { "治疗药水", 50, "恢复 50 点生命值，战斗内外均可使用" },
  { "铁剑", 200, "攻击力 +12" },
}, {
  align = {
    default = { align.LEFT, align.CENTER },
    rows = { [1] = align.CENTER },
    cols = { [2] = align.RIGHT }, -- 价格列右对齐
  },
  max_width = {
    [1] = 10,
    [2] = 6,
    [3] = 18,
  },
  auto_wrap = true,
  fixed_width = true,
})

-- 数据变化时用 set 更新表格内容
widget.table.set(shop_table, {
  content = {
    { "道具", "价格", "效果说明" },
    { "治疗药水", 40, "限时八折！" },
  },
})
```

---

## 常见注意点

- 传给 `content`、`align` 与表形式 `max_width`/`max_height` 的表都必须是**不带元表的纯表**；行数组须连续，单行单元格允许空洞（自动补 `""`）。
- 单张表格总格数上限为 **16384** 格、总文本上限 **1 MiB**。
- 全部参数结构详情见文档⌊[表格组件参数规范](../../../format/WIDGET_TABLE.md)⌉。
