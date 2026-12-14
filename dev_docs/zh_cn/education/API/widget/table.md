# `widget.table` 库使用教程

## 前言

本文档介绍 `widget.table` 纯绘制表格组件的用法，通过三个示例展示基础排行榜、多级对齐与限宽换行配置，以及超宽横向滚动与动态刷新表格数据的常见写法。

---

## 目录

| 章节                         | 说明                                         | 索引                                              |
| ---------------------------- | -------------------------------------------- | ------------------------------------------------- |
| 组件构成                     | 纯绘制组件，支持富文本单元格与自动排版       | [组件构成](#组件构成)                             |
| 示例一：绘制带富文本表头的排行榜 | 逐步骤构建二维数组并绘制表格               | [示例一：绘制带富文本表头的排行榜](#示例一绘制带富文本表头的排行榜) |
| 示例二：配置分级对齐与列宽换行 | 使用 `align` 优先级、`max_width` 与 `auto_wrap` | [示例二：配置分级对齐与列宽换行](#示例二配置分级对齐与列宽换行) |
| 示例三：超宽横向滚动与动态刷新 | 关闭换行启用 `overflow_scroll` 并用 `set` 更新 | [示例三：超宽横向滚动与动态刷新](#示例三超宽横向滚动与动态刷新) |
| 常见注意点                   | 纯表约束、空洞补全与单元格上限               | [常见注意点](#常见注意点)                         |

## 链接

| 说明                           | 链接                                                |
| ------------------------------ | --------------------------------------------------- |
| `widget.table` 库 API 使用文档 | [widget.table](../../../api/widget/table.md)        |
| 表格组件参数规范               | [表格组件参数规范](../../../format/WIDGET_TABLE.md) |
| 富文本语法                     | [富文本语法](../../../format/RICH_TEXT.md)          |

---

## 组件构成

`widget.table` 为**纯绘制组件**（不产生交互事件），单元格支持以 `f%` 开头的富文本标签，游戏与屏保会话中均可直接绘制。

---

## 示例一：绘制带富文本表头的排行榜

本示例分三步将二维数据数组渲染成带边框对齐的排行榜。

### 步骤 1：准备二维内容表

非字符串值会自动转为字符串，表头可直接写入 `f%` 富文本样式：

```lua
local rank_rows = {
  { "f%<fg:bright_yellow><b>排名</b></fg>", "f%<fg:bright_yellow><b>玩家</b></fg>", "f%<fg:bright_yellow><b>分数</b></fg>" },
  { 1, "Alice", 9800 },
  { 2, "Bob",   7450 },
  { 3, "Carol", 6120 },
}
```

### 步骤 2：在 `Init` 中创建表格对象

```lua
local rank_table = nil

function Init(ctx)
  rank_table = widget.table.create(rank_rows)
end
```

### 步骤 3：在 `Render` 中绘制

```lua
function HandleEvent(event) end
function Update(dt) end
function UpdateFrame(dt, alpha) end

function Render()
  widget.table.draw(rank_table, 4, 2)
end
```

【需展示图】![示例一效果](../../../image/edu_widget_table_example_1.png)

---

## 示例二：配置分级对齐与列宽换行

通过 `align` 分别控制默认、整行、整列与单个单元格的对齐方式（优先级：`cells > rows > cols > default`），并按列设置 `max_width` 限制过长说明的列宽：

```lua
local shop_table = widget.table.create({
  { "道具", "价格", "说明" },
  { "治疗药水", 50, "恢复 50 点生命值，战斗内外均可使用" },
  { "铁剑", 200, "攻击力 +12" },
}, {
  align = {
    default = { align.LEFT, align.CENTER }, -- 默认左对齐、垂直居中
    rows = { [1] = align.CENTER },          -- 第 1 行表头居中
    cols = { [2] = align.RIGHT },           -- 第 2 列价格右对齐
  },
  max_width = {
    [1] = 10,
    [2] = 6,
    [3] = 18,                               -- 第 3 列限宽 18 格并自动换行
  },
  auto_wrap = true,
  fixed_width = true,                       -- 内容不足时仍按上限列宽渲染
})
```

---

## 示例三：超宽横向滚动与动态刷新

若希望每行严格保持单行高度、超长文本自动左右往返滚动显示，可关闭 `auto_wrap` 并开启 `overflow_scroll`；数据更新时通过 `widget.table.set` 原地刷新：

```lua
local ticker_table = widget.table.create({
  { "频道", "最新公告" },
  { "系统", "欢迎参与本周末地下城双倍掉落活动，请提前整理背包！" },
}, {
  max_width = { [1] = 6, [2] = 16 },
  auto_wrap = false,      -- 禁止折行，保持单行高度
  overflow_scroll = true, -- 超宽内容自动水平往返滚动
})

-- 公告变更时调用 set 刷新表格内容
local function update_notice(new_text)
  widget.table.set(ticker_table, {
    content = {
      { "频道", "最新公告" },
      { "系统", new_text },
    },
  })
end
```

---

## 常见注意点

- `content`、`align` 以及按表传入的 `max_width`/`max_height` 均须为**不带元表的纯表**；行数组须连续，行内空洞自动补 `""`。
- 总单元格数与 `align.cells` 条目上限均为 **16384**，表格文本总量上限 **1 MiB**；完整参数结构见文档⌊[表格组件参数规范](../../../format/WIDGET_TABLE.md)⌉。
