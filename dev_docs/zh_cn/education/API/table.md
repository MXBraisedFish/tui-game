# `table` 库使用教程

## 前言

表（`table`）是 Lua 里唯一的数据结构——数组、字典、背包、地图、存档全都靠它。`table` 库除了提供插入、删除、排序、拼接等常见操作，还额外内置了**深拷贝（`deepcopy`）**、**格式化打印（`pretty`）**与**真实计数（`count`）**等实用工具。

---

## 目录

| 章节                 | 说明                                     | 索引                                          |
| -------------------- | ---------------------------------------- | --------------------------------------------- |
| 常用功能分组         | 增删改排 + 实用扩展一眼看全              | [常用功能分组](#常用功能分组)                 |
| 入门：列表增删、排序与拼接 | 管理排行榜、背包或菜单列表             | [入门：列表增删排序与拼接](#入门列表增删排序与拼接) |
| 进阶：深拷贝、美化打印与压实 | `deepcopy`、`pretty`、`count`、`compact` | [进阶：深拷贝美化打印与压实](#进阶深拷贝美化打印与压实) |
| 常见注意点           | 选项表传参、别用 `#` 算稀疏表长度        | [常见注意点](#常见注意点)                     |

## 链接

| 说明                    | 链接                                        |
| ----------------------- | ------------------------------------------- |
| `table` 库 API 使用文档 | [table](../../api/table.md)                 |
| 模组脚本开发安全限制    | [模组脚本开发安全限制](../../format/SAFE.md) |

---

## 常用功能分组

- **列表操作**：`insert`、`remove`、`sort`、`concat`、`move`、`compact`
- **变参工具**：`pack`、`unpack`
- **调试与拷贝**：`deepcopy`（安全深拷贝，支持循环引用）、`pretty`（转成易读字符串）
- **准确统计**：`count`（总项数）、`count_array`（数组项数）、`count_hash`（哈希项数）

---

## 入门：列表增删、排序与拼接

```lua
local scores = { 120, 80, 350 }

-- 末尾追加，或在指定位置插入
table.insert(scores, 200)
table.insert(scores, 50, { position = 1 })

-- 按从高到低排序（比较函数写在选项表 comparator 中）
table.sort(scores, {
  comparator = function(a, b)
    return a > b
  end,
})

-- 拼接成一行排行榜文字
local line = table.concat(scores, { separator = " > " })
debug.print(line) -- "350 > 200 > 120 > 80 > 50"

-- 移除最后一名
table.remove(scores)
```

---

## 进阶：深拷贝、美化打印与压实

### 深拷贝模板对象

在 Lua 里直接写 `local b = a` 只是复制引用，改 `b` 会顺手把 `a` 也改掉。用 `table.deepcopy` 可以从一份怪物/道具模板克隆出完全独立的新实例：

```lua
local goblin_template = { name = "哥布林", hp = 30, drops = { "金币", "短剑" } }
local enemy_1 = table.deepcopy(goblin_template)
enemy_1.hp = 10
debug.print(goblin_template.hp) -- 仍然是 30
```

### 打印调试与处理稀疏表

```lua
-- 格式化输出复杂表，排错神器
debug.print(table.pretty(enemy_1))

-- 有空洞的表用 count 统计真实元素数，用 compact 压实成连续数组
local sparse = { [1] = "a", [4] = "b", [7] = "c" }
debug.print(table.count_array(sparse)) -- 3
table.compact(sparse) -- 变成 { "a", "b", "c" }
```

---

## 常见注意点

- 选填参数全部放在末尾选项表里，例如 `table.insert(t, val, { position = 1 })`、`table.sort(t, { comparator = fn })`，与原生 Lua 位置参数写法不同。
- 不要对内置只读 API 表执行修改操作。
- 单次排序上限 **4096** 项，其余常规操作与深拷贝节点上限 **16384** 项，详见文档⌊[模组脚本开发安全限制-文本与数据库](../../format/SAFE.md#文本与数据库)⌉。
