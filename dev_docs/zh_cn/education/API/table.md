# `table` 库使用教程

## 前言

本文档介绍 `table` 库的常用表操作与扩展工具，通过三个由浅入深的示例，展示列表增删排序拼接、深拷贝模板对象以及稀疏表统计与格式化打印的常见写法。

---

## 目录

| 章节                         | 说明                                         | 索引                                              |
| ---------------------------- | -------------------------------------------- | ------------------------------------------------- |
| 功能分组                     | 列表操作、变参打包、拷贝调试与准确计数       | [功能分组](#功能分组)                             |
| 示例一：列表增删、排序与拼接 | 逐步骤维护一份实时降序排行榜                 | [示例一：列表增删排序与拼接](#示例一列表增删排序与拼接) |
| 示例二：深拷贝实体模板       | 使用 `table.deepcopy` 避免共享引用篡改       | [示例二：深拷贝实体模板](#示例二深拷贝实体模板)   |
| 示例三：稀疏表统计、压实与打印 | 使用 `count_*`、`compact`、`pretty` 与 `pack`/`unpack` | [示例三：稀疏表统计压实与打印](#示例三稀疏表统计压实与打印) |
| 常见注意点                   | 选项表传参、只读保护与规模上限               | [常见注意点](#常见注意点)                         |

## 链接

| 说明                    | 链接                                         |
| ----------------------- | -------------------------------------------- |
| `table` 库 API 使用文档 | [table](../../api/table.md)                  |
| 模组脚本开发安全限制    | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 功能分组

- **列表操作**：`insert`、`remove`、`sort`、`concat`、`move`、`compact`
- **变参处理**：`pack`、`unpack`
- **拷贝与调试**：`deepcopy`（支持循环引用）、`pretty`（格式化为易读文本）
- **真实计数**：`count`（总元素）、`count_array`（数组项）、`count_hash`（哈希项）

---

## 示例一：列表增删、排序与拼接

本示例分三步演示如何维护并输出一份分数排行榜。

### 步骤 1：追加与指定位置插入元素

```lua
local scores = { 120, 80, 350 }

table.insert(scores, 200)                  -- 默认追加到末尾
table.insert(scores, 50, { position = 1 }) -- 通过选项表指定插入位置
```

### 步骤 2：自定义降序排序

> **比较函数（`comparator`）约定**：
> - **传入参数（固定 2 个）**：`(a, b)` —— 数组中待比较的两个元素。
> - **返回值（1 个）**：返回 `boolean`（`true` 表示 `a` 应严格排在 `b` 之前，`false` 表示不是）；当 `a` 与 `b` 相等时**必须返回 `false`**（不可写 `a >= b` 或 `a <= b`），否则会触发排序校验错误。

```lua
-- 比较函数放在选项表的 comparator 字段中：接收 2 个参数，返回 boolean
table.sort(scores, {
  comparator = function(a, b)
    return a > b -- 从高到低排列
  end,
})
```

### 步骤 3：裁掉末尾多余项并拼接展示

```lua
-- 仅保留前 3 名
while #scores > 3 do
  table.remove(scores) -- 默认移除末尾元素
end

local summary = table.concat(scores, { separator = " > " })
debug.info("前三名：" .. summary)
```

**输出：**

```lua
```

---

## 示例二：深拷贝实体模板

在 Lua 中直接赋值表只会复制引用；从一份共享配置生成多个独立怪物实例时，使用 `table.deepcopy` 可以完整拷贝嵌套子表：

```lua
local slime_template = {
  name = "史莱姆",
  hp = 30,
  drops = { "凝胶", "铜币" },
}

local enemy_a = table.deepcopy(slime_template)
local enemy_b = table.deepcopy(slime_template)

-- 修改 enemy_a 及其嵌套表，不会影响模板与 enemy_b
enemy_a.hp = 12
table.insert(enemy_a.drops, "宝石")

debug.info("模板血量=" .. tostring(slime_template.hp) .. ", 模板掉落数=" .. tostring(#slime_template.drops))
```

**输出：**

```lua
```

---

## 示例三：稀疏表统计、压实与打印

遇到存在空洞的表（例如清理中途死亡的敌人槽位）时，`#` 长度不可靠，应结合 `count_*` 与 `compact` 处理；调试时用 `table.pretty` 输出完整结构：

```lua
local slots = { [1] = "战士", [4] = "法师", [7] = "弓手", team = "A" }

-- 准确区分数组项与哈希项数量
debug.info(string.format(
  "总项=%d, 数组项=%d, 哈希项=%d",
  table.count(slots),
  table.count_array(slots),
  table.count_hash(slots)
)) -- 总项=4, 数组项=3, 哈希项=1

-- 压实正整数数组部分（[1], [4], [7] -> [1], [2], [3]）
table.compact(slots)
debug.print(table.pretty(slots), { title = "SLOTS" })

-- 变参打包与展开（常用于转发不定参数）
local args = table.pack("A", nil, "C")
local a, b, c = table.unpack(args, { start_index = 1, end_index = args.n })
debug.info(tostring(a) .. ", " .. tostring(b) .. ", " .. tostring(c))
```

**输出：**

```lua
```

---

## 常见注意点

- 选填参数全部放在末尾选项表内（如 `table.insert(t, val, { position = 1 })`），与原生 Lua 位置写法不同。
- 禁止对内置只读 API 表执行修改操作。
- `table.sort` 上限 **4096** 项，常规表操作与 `deepcopy`/`pretty` 节点上限 **16384** 项，详见文档⌊[模组脚本开发安全限制-文本与数据库](../../format/SAFE.md#文本与数据库)⌉。
